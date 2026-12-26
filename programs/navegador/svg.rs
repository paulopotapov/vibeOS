//! Os desenhos feitos de traços (SVG): segue as formas que a página descreve e pinta-as no
//! tamanho em que se veem.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use super::css::look::{Display, Ink, Look, Pen};
use super::css::{Styles, View};
use super::html::Document;
use super::selector::Now;
use super::shapes::{number, numbers, Lines, Matrix, Paint, Point, Sheet, Tracer};

/// Quantas coisas se desenham, no máximo, e a que fundura.
const MAX_SHAPES: u32 = 20_000;
const MAX_DEPTH: usize = 30;
/// O que se sabe a meio do desenho, e passa para o que está dentro.
#[derive(Clone)]
struct State {
    matrix: Matrix,
    pen: Pen,
    /// A cor a que o desenho chama `currentColor`.
    color: u32,
    alpha: f32,
    clip: Option<Rc<Vec<u8>>>,
    /// O tamanho do que se está a ver, para as medidas em percentagem.
    view: Point,
    /// Veio de um `<use>`: a cor é a de lá, e não a do sítio onde a forma está escrita.
    is_used: bool,
}

struct Artist<'a> {
    document: &'a Document,
    looks: &'a [Option<Rc<Look>>],
    ids: BTreeMap<&'a str, usize>,
    sheet: Sheet,
    left: u32,
    files: &'a Files<'a>,
}

/// Os ficheiros de onde um `<use>` vai buscar formas, pelo que se escreve antes do `#`.
pub type Files<'a> = [(&'a str, &'a Drawing)];

/// Os nomes das coisas de um desenho.
fn names(document: &Document) -> BTreeMap<&str, usize> {
    let mut ids = BTreeMap::new();
    for node in 0..document.nodes.len() {
        if let Some(id) = document.nodes[node].attribute("id") {
            ids.entry(id).or_insert(node);
        }
    }
    ids
}

/// O `viewBox` de um desenho: onde começa e o que mede.
fn view_box(document: &Document, node: usize) -> Option<[f32; 4]> {
    let element = &document.nodes[node];
    let list = numbers(element.attribute("viewbox").or(element.attribute("viewBox"))?);
    <[f32; 4]>::try_from(list).ok().filter(|[_, _, w, h]| *w > 0.0 && *h > 0.0)
}

/// Uma medida escrita num atributo.
fn measure(text: &str, whole: f32) -> Option<f32> {
    let mut rest = text;
    let value = number(&mut rest)?;
    Some(match rest.trim() {
        "%" => value / 100.0 * whole,
        "em" | "rem" => value * 16.0,
        "ex" | "ch" => value * 8.0,
        "pt" => value * 4.0 / 3.0,
        "pc" => value * 16.0,
        "in" => value * 96.0,
        "cm" => value * 96.0 / 2.54,
        "mm" => value * 96.0 / 25.4,
        _ => value,
    })
}

/// A forma de um desenho: a largura e a altura que ele diz ter, ou só a proporção.
pub fn natural(document: &Document, node: usize) -> (Option<f32>, Option<f32>, Option<f32>) {
    let element = &document.nodes[node];
    let side = |name: &str| element.attribute(name).filter(|text| !text.contains('%')).and_then(|text| measure(text, 0.0)).filter(|size| *size >= 0.0);
    let (w, h) = (side("width"), side("height"));
    let shape = view_box(document, node).map(|[_, _, w, h]| w / h);
    (w, h, shape.or_else(|| Some(w? / h.filter(|h| *h > 0.0)?)))
}

/// Encaixa um `viewBox` num retângulo com este tamanho.
fn fit(document: &Document, node: usize, (w, h): Point) -> (Matrix, Point) {
    let Some([x, y, wide, tall]) = view_box(document, node) else { return (Matrix::SAME, (w, h)) };
    let element = &document.nodes[node];
    let way = element.attribute("preserveaspectratio").or(element.attribute("preserveAspectRatio")).unwrap_or("").to_ascii_lowercase();
    let (mut sx, mut sy) = (w / wide, h / tall);
    if !way.contains("none") {
        let one = if way.contains("slice") { sx.max(sy) } else { sx.min(sy) };
        (sx, sy) = (one, one);
    }
    let part = |low: &str, high: &str| if way.contains(low) { 0.0 } else if way.contains(high) { 1.0 } else { 0.5 };
    let (dx, dy) = ((w - wide * sx) * part("xmin", "xmax"), (h - tall * sy) * part("ymin", "ymax"));
    (Matrix([sx, 0.0, 0.0, sy, dx - x * sx, dy - y * sy]), (wide, tall))
}

/// Pinta o desenho que está neste nó, com esta largura e altura.
pub fn draw(document: &Document, looks: &[Option<Rc<Look>>], node: usize, size: (i32, i32)) -> Vec<u32> {
    draw_with(document, looks, node, size, &[])
}

/// O mesmo, com os outros ficheiros de que o desenho se serve.
pub fn draw_with<'a>(document: &'a Document, looks: &'a [Option<Rc<Look>>], node: usize, (width, height): (i32, i32), files: &'a Files<'a>) -> Vec<u32> {
    let (width, height) = (width.max(1) as usize, height.max(1) as usize);
    let sheet = Sheet { width, height, dots: alloc::vec![0; width * height] };
    let mut artist = Artist { document, looks, ids: names(document), sheet, left: MAX_SHAPES, files };
    let (matrix, view) = fit(document, node, (width as f32, height as f32));
    let look = looks.get(node).and_then(Option::as_ref);
    let state = State {
        matrix,
        pen: look.map_or_else(Pen::default, |look| (*look.letters.pen).clone()),
        color: look.map_or(0xff00_0000, |look| look.letters.color),
        alpha: 1.0,
        clip: None,
        view,
        is_used: false,
    };
    for child in &document.nodes[node].children {
        artist.node(*child, &state, 0);
    }
    artist.sheet.dots
}

impl Artist<'_> {
    /// O nó de que fala um `#nome`.
    fn named(&self, link: &str) -> Option<usize> {
        self.ids.get(link.trim().trim_matches(['"', '\'']).strip_prefix('#')?).copied()
    }

    fn node(&mut self, node: usize, outer: &State, depth: usize) {
        let document = self.document;
        let element = &document.nodes[node];
        if element.name.is_empty() || element.name.starts_with('#') || depth > MAX_DEPTH || self.left == 0 {
            return;
        }
        self.left -= 1;
        let Some(look) = self.looks.get(node).and_then(Option::as_ref) else { return };
        if look.display == Display::None {
            return;
        }
        let mut state = outer.clone();
        state.pen = look.letters.pen.over(&outer.pen);
        state.alpha *= look.opacity;
        if !outer.is_used {
            state.color = look.letters.color;
        }
        if let Some(text) = element.attribute("transform") {
            state.matrix = state.matrix.with(Matrix::read(text));
        }
        if let Some(clip) = element.attribute("clip-path").and_then(|text| self.named(text.trim().strip_prefix("url(")?.strip_suffix(')')?)) {
            state.clip = Some(self.clip(clip, &state, depth));
        }
        let size = |name: &str, whole: f32| element.attribute(name).and_then(|text| measure(text, whole));
        let (wide, tall) = state.view;
        match &element.name[..] {
            "g" | "a" | "switch" => {
                for child in &element.children {
                    self.node(*child, &state, depth + 1);
                }
            }
            "svg" => {
                let (x, y) = (size("x", wide).unwrap_or(0.0), size("y", tall).unwrap_or(0.0));
                self.inner(node, (x, y), (size("width", wide).unwrap_or(wide), size("height", tall).unwrap_or(tall)), &state, depth);
            }
            "use" => {
                let link = element.attribute("href").or(element.attribute("xlink:href"));
                let Some(link) = link.map(str::trim) else { return };
                let place = (size("x", wide).unwrap_or(0.0), size("y", tall).unwrap_or(0.0));
                let room = (size("width", wide).unwrap_or(wide), size("height", tall).unwrap_or(tall));
                state.is_used = true;
                let Some((file, name)) = link.split_once('#').filter(|(file, _)| !file.is_empty()) else {
                    if let Some(target) = self.named(link) {
                        self.used(target, place, room, state, depth);
                    }
                    return;
                };
                // A forma está noutro ficheiro: enquanto se desenha, os nomes são os de lá.
                let files = self.files;
                let Some(&(_, other)) = files.iter().find(|(known, _)| *known == file) else { return };
                let Some(&target) = names(&other.document).get(name) else { return };
                let mine = (self.document, self.looks, core::mem::replace(&mut self.ids, names(&other.document)));
                (self.document, self.looks) = (&other.document, &other.looks);
                self.used(target, place, room, state, depth);
                (self.document, self.looks, self.ids) = mine;
            }
            _ => {
                if let Some(lines) = self.shape(node, &state).filter(|_| look.letters.is_visible) {
                    self.paint(&lines, &state);
                }
            }
        }
    }

    /// Desenha aqui o que um `<use>` aponta.
    fn used(&mut self, target: usize, (x, y): Point, room: Point, mut state: State, depth: usize) {
        if matches!(&self.document.nodes[target].name[..], "symbol" | "svg") {
            if let Some(look) = self.looks.get(target).and_then(Option::as_ref) {
                state.pen = look.letters.pen.over(&state.pen);
            }
            self.inner(target, (x, y), room, &state, depth);
        } else {
            state.matrix = state.matrix.with(Matrix([1.0, 0.0, 0.0, 1.0, x, y]));
            self.node(target, &state, depth + 1);
        }
    }

    /// Um desenho dentro do outro.
    fn inner(&mut self, node: usize, (x, y): Point, room: Point, outer: &State, depth: usize) {
        let (inside, view) = fit(self.document, node, room);
        let state = State { matrix: outer.matrix.with(Matrix([1.0, 0.0, 0.0, 1.0, x, y])).with(inside), view, ..outer.clone() };
        for child in &self.document.nodes[node].children {
            self.node(*child, &state, depth + 1);
        }
    }

    /// As linhas de uma forma, já no sítio.
    fn shape(&self, node: usize, state: &State) -> Option<Lines> {
        let element = &self.document.nodes[node];
        let (wide, tall) = state.view;
        let across = |name: &str| element.attribute(name).and_then(|text| measure(text, wide));
        let down = |name: &str| element.attribute(name).and_then(|text| measure(text, tall));
        let mut tracer = Tracer::new(state.matrix);
        match &element.name[..] {
            "path" => {
                tracer.follow(element.attribute("d")?);
            }
            "rect" => {
                let (x, y) = (across("x").unwrap_or(0.0), down("y").unwrap_or(0.0));
                let (w, h) = (across("width").filter(|w| *w > 0.0)?, down("height").filter(|h| *h > 0.0)?);
                let (rx, ry) = (across("rx").or(down("ry")).unwrap_or(0.0).clamp(0.0, w / 2.0), down("ry").or(across("rx")).unwrap_or(0.0).clamp(0.0, h / 2.0));
                tracer.go((x + rx, y));
                for (line, corner) in [((x + w - rx, y), (x + w, y + ry)), ((x + w, y + h - ry), (x + w - rx, y + h)), ((x + rx, y + h), (x, y + h - ry)), ((x, y + ry), (x + rx, y))] {
                    tracer.line(line);
                    if rx > 0.0 && ry > 0.0 {
                        tracer.arc((rx, ry), 0.0, false, true, corner);
                    }
                }
                tracer.close();
            }
            "circle" => {
                let radius = across("r").filter(|r| *r > 0.0)?;
                tracer.ellipse((across("cx").unwrap_or(0.0), down("cy").unwrap_or(0.0)), (radius, radius));
            }
            "ellipse" => {
                let (rx, ry) = (across("rx").or(down("ry"))?, down("ry").or(across("rx"))?);
                tracer.ellipse((across("cx").unwrap_or(0.0), down("cy").unwrap_or(0.0)), (rx, ry));
            }
            "line" => {
                tracer.go((across("x1").unwrap_or(0.0), down("y1").unwrap_or(0.0)));
                tracer.line((across("x2").unwrap_or(0.0), down("y2").unwrap_or(0.0)));
            }
            name @ ("polyline" | "polygon") => {
                let points = numbers(element.attribute("points")?);
                for (at, pair) in points.chunks_exact(2).enumerate() {
                    if at == 0 { tracer.go((pair[0], pair[1])) } else { tracer.line((pair[0], pair[1])) }
                }
                if name == "polygon" {
                    tracer.close();
                }
            }
            _ => return None,
        }
        Some(tracer.lines)
    }

    fn paint(&mut self, lines: &Lines, state: &State) {
        let pen = &state.pen;
        let fill = pen.fill.clone().unwrap_or(Ink::Color(0xff00_0000));
        if let Some(paint) = self.ink(&fill, lines, state) {
            self.sheet.fill(lines, pen.is_even_odd.unwrap_or(false), &paint, state.alpha * pen.fill_alpha.unwrap_or(1.0), state.clip.as_ref().map(|clip| &clip[..]));
        }
        let Some(paint) = pen.stroke.as_ref().and_then(|ink| self.ink(ink, lines, state)) else { return };
        let scale = state.matrix.scale();
        let width = pen.width.unwrap_or(1.0) * scale;
        if width <= 0.0 {
            return;
        }
        // Um traço muito fino não fica mais fino do que isto: fica mais claro.
        let faint = width.min(0.6) / 0.6;
        let dashes: Vec<f32> = pen.dashes.iter().flat_map(|dashes| dashes.iter()).map(|dash| dash * scale).collect();
        let stroke = if dashes.is_empty() { lines.stroked(width.max(0.6), &pen.nib()) } else { lines.dashed(&dashes, pen.dash_start.unwrap_or(0.0) * scale).stroked(width.max(0.6), &pen.nib()) };
        self.sheet.fill(&stroke, false, &paint, state.alpha * faint * pen.stroke_alpha.unwrap_or(1.0), state.clip.as_ref().map(|clip| &clip[..]));
    }

    /// A parte do que se pinta que se vê, com o que já se via antes.
    fn clip(&mut self, node: usize, state: &State, depth: usize) -> Rc<Vec<u8>> {
        let mut seen = alloc::vec![0u8; self.sheet.dots.len()];
        let element = &self.document.nodes[node];
        let mut matrix = state.matrix;
        if let Some(text) = element.attribute("transform") {
            matrix = matrix.with(Matrix::read(text));
        }
        for child in &element.children {
            let mut own = State { matrix, clip: None, ..state.clone() };
            let mut target = *child;
            if self.document.nodes[target].name == "use" && depth < MAX_DEPTH {
                let link = self.document.nodes[target].attribute("href").or(self.document.nodes[target].attribute("xlink:href"));
                target = link.and_then(|link| self.named(link)).unwrap_or(target);
            }
            if let Some(text) = self.document.nodes[target].attribute("transform") {
                own.matrix = own.matrix.with(Matrix::read(text));
            }
            let Some(lines) = self.shape(target, &own) else { continue };
            let is_even_odd = self.document.nodes[target].attribute("clip-rule") == Some("evenodd");
            let width = self.sheet.width;
            self.sheet.cover(&lines, is_even_odd, |x, y, covered| {
                let dot = &mut seen[y * width + x];
                *dot = (*dot).max((covered * 255.0 + 0.5) as u8);
            });
        }
        if let Some(old) = &state.clip {
            seen.iter_mut().zip(old.iter()).for_each(|(dot, old)| *dot = (u32::from(*dot) * u32::from(*old) / 255) as u8);
        }
        Rc::new(seen)
    }

    /// Com que cor se pinta: uma só, ou a mudança que está noutro sítio do desenho.
    fn ink(&self, ink: &Ink, lines: &Lines, state: &State) -> Option<Paint<'static>> {
        let (name, other) = match ink {
            Ink::None => return None,
            Ink::Color(color) => return (color >> 24 != 0).then_some(Paint::Plain(*color)),
            Ink::Current => return Some(Paint::Plain(state.color)),
            Ink::Link(name, other) => (name, other),
        };
        let Some(node) = self.named(name) else { return other.map(Paint::Plain) };
        // Uma pode ir buscar a outra o que não diz.
        let mut chain = Vec::from([node]);
        while let Some(next) = chain.last().and_then(|node| {
            let element = &self.document.nodes[*node];
            self.named(element.attribute("href").or(element.attribute("xlink:href"))?)
        }) {
            if chain.contains(&next) {
                break;
            }
            chain.push(next);
        }
        let find = |names: [&str; 2]| chain.iter().find_map(|node| names.iter().find_map(|name| self.document.nodes[*node].attribute(name)));
        let is_round = match &self.document.nodes[node].name[..] {
            "lineargradient" | "linearGradient" => false,
            "radialgradient" | "radialGradient" => true,
            _ => return other.map(Paint::Plain),
        };
        let mut stops: Vec<(f32, u32)> = Vec::new();
        for node in &chain {
            for child in self.document.nodes[*node].children.iter().filter(|child| self.document.nodes[**child].name == "stop") {
                let at = self.document.nodes[*child].attribute("offset").and_then(|text| measure(text, 1.0)).unwrap_or(0.0).clamp(0.0, 1.0);
                let look = self.looks.get(*child).and_then(Option::as_ref);
                let pen = look.map_or_else(Pen::default, |look| (*look.letters.pen).clone());
                let color = match pen.stop {
                    Some(Ink::Color(color)) => color,
                    Some(Ink::Current) => look.map_or(state.color, |look| look.letters.color),
                    _ => 0xff00_0000,
                };
                let color = super::css::values::fade(color, pen.stop_alpha.unwrap_or(1.0));
                let least = stops.last().map_or(0.0, |(at, _)| *at);
                stops.push((at.max(least), color));
            }
            if !stops.is_empty() {
                break;
            }
        }
        if stops.is_empty() {
            return None;
        }
        // As medidas contam-se na caixa da forma, ou no desenho.
        let is_own = find(["gradientunits", "gradientUnits"]).is_some_and(|units| units.eq_ignore_ascii_case("userSpaceOnUse"));
        let (wide, tall) = if is_own { state.view } else { (1.0, 1.0) };
        let get = |name: &'static str, whole: f32, usual: f32| find([name, name]).and_then(|text| measure(text, whole)).unwrap_or(usual * whole);
        let mut matrix = state.matrix;
        if !is_own {
            let back = state.matrix.undone()?;
            let bounds = Lines(lines.0.iter().map(|(points, is_closed)| (points.iter().map(|point| back.at(*point)).collect(), *is_closed)).collect()).bounds();
            let (low, high) = bounds.filter(|(low, high)| high.0 - low.0 > 1e-4 && high.1 - low.1 > 1e-4)?;
            matrix = matrix.with(Matrix([high.0 - low.0, 0.0, 0.0, high.1 - low.1, low.0, low.1]));
        }
        if let Some(text) = find(["gradienttransform", "gradientTransform"]) {
            matrix = matrix.with(Matrix::read(text));
        }
        let own = if is_round {
            let radius = get("r", (wide + tall) / 2.0, 0.5);
            Matrix([radius, 0.0, 0.0, radius, get("cx", wide, 0.5), get("cy", tall, 0.5)])
        } else {
            let (from, to) = ((get("x1", wide, 0.0), get("y1", tall, 0.0)), (get("x2", wide, 1.0), get("y2", tall, 0.0)));
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            Matrix([dx, dy, -dy, dx, from.0, from.1])
        };
        match matrix.with(own).undone() {
            Some(back) => Some(Paint::Fade { back, is_round, stops }),
            None => stops.last().map(|(_, color)| Paint::Plain(*color)),
        }
    }
}

/// Tudo o que faz um desenho ser o que é, numa soma: se não mudar, não é preciso pintá-lo outra vez.
pub fn sum(document: &Document, looks: &[Option<Rc<Look>>], node: usize) -> u64 {
    let mut sum = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |bytes: &[u8]| bytes.iter().for_each(|byte| sum = (sum ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3));
    for node in document.inside(node) {
        let element = &document.nodes[node];
        add(element.name.as_bytes());
        for (name, value) in &element.attributes {
            add(name.as_bytes());
            add(value.as_bytes());
        }
        if let Some(look) = looks.get(node).and_then(Option::as_ref) {
            add(alloc::format!("{:?}{}{}{:?}", look.letters.pen, look.letters.color, look.opacity, look.display).as_bytes());
        }
    }
    sum
}

/// Um desenho que está num ficheiro só dele.
pub struct Drawing {
    document: Document,
    root: usize,
    looks: Vec<Option<Rc<Look>>>,
}

impl Drawing {
    /// Nada se isto não for um desenho.
    pub fn read(data: &[u8]) -> Option<Self> {
        let text = String::from_utf8_lossy(data);
        let start = text.find("<svg")?;
        // Antes dele só pode haver o que os ficheiros XML costumam trazer.
        if !text[..start].trim_start_matches('\u{feff}').trim_start().is_empty() && !text[..start].trim_start_matches('\u{feff}').trim_start().starts_with('<') || text[..start].to_ascii_lowercase().contains("<html") {
            return None;
        }
        let document = Document::parse(&text[start..].replace("<![CDATA[", "").replace("]]>", ""));
        let root = document.find("svg")?;
        let looks = Styles::default().looks(&document, Now::default(), View { width: 800, height: 600, size: 16, ..View::default() }).own;
        Some(Drawing { document, root, looks })
    }

    /// O tamanho dele, se nada disser outro.
    pub fn size(&self) -> (i32, i32) {
        let (w, h, shape) = natural(&self.document, self.root);
        let shape = shape.unwrap_or(2.0);
        let (w, h) = match (w, h) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w / shape),
            (None, Some(h)) => (h * shape, h),
            // Só se sabe a forma: o maior que cabe onde costumam caber.
            (None, None) if shape > 2.0 => (300.0, 300.0 / shape),
            (None, None) => (150.0 * shape, 150.0),
        };
        ((w + 0.5) as i32, (h + 0.5) as i32)
    }

    pub fn draw(&self, size: (i32, i32)) -> Vec<u32> {
        draw(&self.document, &self.looks, self.root, size)
    }
}
