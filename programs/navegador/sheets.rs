//! O que uma página vai buscar para se vestir: as folhas de estilo e as imagens dos fundos.

use super::rounds::Corners;
use super::shades::{round_off, Shades};
use super::css::look::{Art, Fit};
use super::grounds::Kept;
use super::css::{self, Sheet, View};
use super::easel::Easel;
use super::faces::{self, Face};
use super::selector::{Now, Touch};
use super::*;

/// Quantas folhas ficam guardadas, que as páginas de um site usam quase sempre as mesmas.
const MAX_KEPT: usize = 12;
/// E quantos ficheiros de letras.
const MAX_FACES: usize = 8;
/// Quantas folhas pode uma pedir, umas atrás das outras.
const MAX_IMPORTS: usize = 24;
/// Quantos pontos podem ter os fundos todos de uma página, e as imagens já no tamanho certo.
const MAX_BACKDROP_DOTS: usize = 6 << 20;
const MAX_READY_DOTS: usize = 3 << 20;

/// Um fundo já no tamanho em que se vê: o endereço da imagem na memória e o tamanho.
type Key = (usize, i32, i32);

#[derive(Default)]
pub struct Ready(RefCell<BTreeMap<Key, Rc<Shown>>>, pub RefCell<Vec<Kept>>, pub Shades);

impl Ready {
    /// Esta imagem vai deixar de existir, e o endereço dela pode ser de outra a seguir.
    pub fn forget(&self, picture: &Rc<Image>) {
        self.0.borrow_mut().retain(|(address, ..), _| *address != Rc::as_ptr(picture) as usize);
    }
}

impl Place {
    /// O contrário de `show`.
    fn known(address: &str) -> Option<Self> {
        if address.starts_with("data:") {
            return Some(Place::Data(address.to_string()));
        }
        if address.starts_with('/') { Some(Place::File(address.to_string())) } else { Url::parse(address).filter(|_| address.contains("://")).map(Place::Web) }
    }
}

/// O navegador não lê os formatos mais novos.
pub fn is_readable(link: &str) -> bool {
    let name = link.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    link.starts_with("data:") || ![".avif", ".ico"].iter().any(|end| name.ends_with(end))
}

/// Das várias versões de uma imagem que a página oferece em `srcset`, a que serve para esta
/// largura: a mais pequena que chegue, ou então a maior.
pub fn offered(set: &str, width: i32) -> Option<&str> {
    let mut best: Option<(&str, f32)> = None;
    for part in set.split(", ").flat_map(|part| part.split(",\n")) {
        let mut words = part.trim().trim_end_matches(',').split_ascii_whitespace();
        let Some(link) = words.next().filter(|link| is_readable(link)) else { continue };
        // Os tamanhos vêm em pontos ("640w"), ou em vezes o tamanho normal ("2x").
        let size = words.next().map_or(Some(1.0), |size| match size.strip_suffix('w') {
            Some(dots) => dots.parse::<f32>().ok().map(|dots| dots / width.max(1) as f32),
            None => size.strip_suffix('x')?.parse().ok(),
        });
        let Some(size) = size else { continue };
        let is_better = best.is_none_or(|(_, other)| if size >= 1.0 { other < 1.0 || size < other } else { size > other });
        if is_better {
            best = Some((link, size));
        }
    }
    best.map(|(link, _)| link)
}

/// Num `<picture>`, as versões que vêm antes da imagem e que servem para esta janela.
pub fn sources<'a>(document: &'a Document, image: usize, view: &'a View) -> impl Iterator<Item = usize> + 'a {
    let parent = document.nodes[image].parent;
    let kids = parent.filter(|parent| document.nodes[*parent].name == "picture").map_or(&[][..], |parent| &document.nodes[parent].children);
    kids.iter().copied().take_while(move |kid| *kid != image).filter(move |kid| {
        let node = &document.nodes[*kid];
        let kind = node.attribute("type").unwrap_or("").trim();
        node.name == "source" && ["", "image/webp", "image/png", "image/apng", "image/jpeg", "image/gif", "image/svg+xml"].contains(&kind) && node.attribute("media").is_none_or(|wanted| css::media(wanted, view))
    })
}

impl Page {
    /// Onde vai dar uma ligação desta página, a contar com o que ela diz em `<base>`.
    pub fn join(&self, link: &str) -> Option<Place> {
        if link.starts_with("blob:") {
            return self.lent.get(link).cloned().map(Place::Data);
        }
        self.base().as_ref().unwrap_or(&self.place).join(link)
    }

    pub fn base(&self) -> Option<Place> {
        let base = self.document.nodes.iter().find(|node| node.name == "base")?.attribute("href")?;
        self.place.join(base.trim())
    }

    /// Arruma a página numa janela deste tamanho.
    pub fn arrange(&mut self, view: View, [focus, hover, active]: Touch) {
        let now = Now { focus, hover, active, values: Some(&self.values), time: system::time(), places: None };
        self.layout = page::arrange(&self.document, &self.sizes, &mut self.styles, now, view);
        self.settle();
    }

    /// Mexe o que se estiver a mexer. Falso se ficou tudo na mesma.
    pub fn step(&mut self, view: View, [focus, hover, active]: Touch) -> bool {
        let now = Now { focus, hover, active, values: Some(&self.values), time: system::time(), places: None };
        let is_changed = page::step(&self.document, &self.sizes, &mut self.styles, now, view, &mut self.layout);
        if is_changed {
            self.settle();
        }
        is_changed
    }

    fn settle(&mut self) {
        self.layout.hold(self.scroll);
        self.seek_backdrops();
        self.draw_shapes();
    }

    /// Pinta os desenhos que a página traz escritos nela, se mudaram.
    /// Diz onde estão os que foram pintados por programas e mudaram.
    pub fn draw_shapes(&mut self) -> Option<Area> {
        let layout = &self.layout;
        let mut wet: Option<Area> = None;
        for item in &layout.items {
            let Kind::Picture(node) = item.kind else { continue };
            if let Some(easel) = self.easels.get(&node).filter(|_| item.w > 0 && item.h > 0) {
                let mut easel = easel.borrow_mut();
                let is_same = self.drawn.get(&node) == Some(&(0, item.w, item.h)) && self.pictures.contains_key(&node);
                if easel.is_wet || !is_same {
                    let look = layout.looks.get(node).and_then(Option::as_ref);
                    let corners = look.map_or_else(Default::default, |look| layout::corners_within(look, (item.w, item.h)));
                    let old = self.pictures.remove(&node).and_then(|old| Rc::try_unwrap(old).ok());
                    let old = old.map_or(Vec::new(), |old| old.pixels);
                    let shown = Shown::easel(&easel, (item.w, item.h), corners, old);
                    self.pictures.insert(node, Rc::new(shown));
                    self.drawn.insert(node, (0, item.w, item.h));
                    easel.is_wet = false;
                    let place = layout.seen(Area { x: item.x, y: item.y, w: item.w, h: item.h }, bend::NEAR, item.bend, 0);
                    wet = Some(wet.map_or(place, |wet| wet.join(place)));
                }
                continue;
            }
            if self.document.nodes[node].name != "svg" || item.w <= 0 || item.h <= 0 || item.w as usize * item.h as usize > MAX_DOTS {
                continue;
            }
            // Os ficheiros de fora que já cá estão também fazem o desenho ser o que é.
            let others: Vec<(&str, &svg::Drawing)> = self.used_files(node).filter_map(|(file, address)| match self.backdrops.get(&address)?.as_deref()? {
                Image::Drawing(drawing) => Some((file, drawing)),
                Image::Dots(_) => None,
            }).collect();
            let sum = others.iter().fold(svg::sum(&self.document, &layout.looks, node), |sum, (_, other)| sum.rotate_left(7) ^ core::ptr::from_ref(*other) as u64);
            if self.drawn.get(&node) == Some(&(sum, item.w, item.h)) && self.pictures.contains_key(&node) {
                continue;
            }
            self.pictures.insert(node, Rc::new(Shown::new(item.w, svg::draw_with(&self.document, &layout.looks, node, (item.w, item.h), &others))));
            self.drawn.insert(node, (sum, item.w, item.h));
        }
        wet
    }

    /// As folhas de estilo que a página pede e ainda cá não estão.
    fn missing_sheets(&self, view: &View) -> Vec<(usize, Place)> {
        let document = &self.document;
        let base = self.base();
        let join = |link: &str| base.as_ref().unwrap_or(&self.place).join(link);
        let is_missing = |node: usize| {
            let place = join(css::wanted(document, node)?)?;
            let element = &document.nodes[node];
            // As que são só para imprimir não fazem falta, a não ser que mudem quando chegam.
            let is_used = element.attribute("media").is_none_or(|wanted| wanted.trim().is_empty() || css::media(wanted, view)) || element.attribute("onload").is_some();
            // Um site não tem nada que ler do disco.
            let is_allowed = !matches!(place, Place::File(_)) || matches!(self.place, Place::File(_));
            (is_used && is_allowed && self.styles.known(node) != Some(&place.show()[..])).then_some((node, place))
        };
        (0..document.nodes.len()).filter(|node| document.nodes[*node].name == "link").filter_map(is_missing).collect()
    }

    /// O endereço da imagem de um fundo.
    pub fn backdrop_address(&self, from: &str, link: &str) -> Option<String> {
        let place = match Place::known(from) {
            Some(sheet) => sheet.join(link),
            None => self.join(link),
        };
        place.filter(|_| is_readable(link)).map(|place| place.show())
    }

    /// Os endereços das imagens que estão no fundo disto.
    pub fn backdrops_of<'a>(&'a self, item: &'a Item) -> impl Iterator<Item = String> + 'a {
        let panels: Vec<&page::Panel> = match &item.kind {
            Kind::Panel(panel) => Vec::from([&**panel]),
            Kind::Field(dress) => dress.panels().collect(),
            Kind::Text { dip: page::Dip::From(panel, _), .. } => Vec::from([&**panel]),
            _ => Vec::new(),
        };
        panels.into_iter().flat_map(|panel| &panel.layers).filter_map(|layer| match &layer.art {
            Art::Link { from, link } => self.backdrop_address(from, link),
            Art::Gradient(_) => None,
        })
    }

    /// Os ficheiros que os `<use>` deste desenho pedem: como o escrevem, e o endereço deles.
    /// Como num navegador, só servem os do mesmo sítio da página.
    fn used_files(&self, node: usize) -> impl Iterator<Item = (&str, String)> {
        self.document.inside(node).into_iter().filter_map(|node| {
            let element = &self.document.nodes[node];
            let link = element.attribute("href").or(element.attribute("xlink:href")).filter(|_| element.name == "use")?;
            let (file, _) = link.trim().split_once('#').filter(|(file, _)| !file.is_empty())?;
            let place = self.join(file).filter(|place| is_readable(file) && super::scripts::origin(place) == super::scripts::origin(&self.place))?;
            Some((file, place.show()))
        })
    }

    /// Põe na lista os fundos novos.
    fn seek_backdrops(&mut self) {
        let mut found: Vec<String> = self.layout.items.iter().flat_map(|item| self.backdrops_of(item)).collect();
        let masks = self.layout.bends.iter().filter_map(|bend| bend.panel.as_ref()).flat_map(|panel| &panel.layers);
        found.extend(masks.filter_map(|layer| match &layer.art {
            Art::Link { from, link } => self.backdrop_address(from, link),
            Art::Gradient(_) => None,
        }));
        let drawings = self.layout.items.iter().filter_map(|item| match item.kind {
            Kind::Picture(node) if self.document.nodes[node].name == "svg" => Some(node),
            _ => None,
        });
        found.extend(drawings.flat_map(|node| self.used_files(node).map(|(_, address)| address)));
        found.sort_unstable();
        found.dedup();
        found.retain(|address| !self.backdrops.contains_key(address) && !self.waiting_backdrops.contains(address));
        self.waiting_backdrops.extend(found);
    }

    /// A imagem de um fundo no tamanho em que se vê.
    pub fn shown_backdrop(&self, picture: &Rc<Image>, (w, h): (i32, i32)) -> Rc<Shown> {
        let key = (Rc::as_ptr(picture) as usize, w, h);
        let mut ready = self.ready.0.borrow_mut();
        if let Some(shown) = ready.get(&key) {
            return shown.clone();
        }
        let pixels = match &**picture {
            Image::Dots(picture) => stretched(picture, (0, 0, picture.width as i32, picture.height as i32), (w, h), true),
            Image::Drawing(drawing) => drawing.draw((w, h)),
        };
        let shown = Rc::new(Shown::new(w, pixels));
        if ready.values().map(|shown| shown.pixels.len()).sum::<usize>() > MAX_READY_DOTS {
            ready.clear();
        }
        ready.insert(key, shown.clone());
        shown
    }
}

/// Uma imagem que veio de fora: feita de pontos ou de traços.
pub enum Image {
    Dots(Picture),
    Drawing(svg::Drawing),
}

impl Image {
    /// Nada se não prestar, ou se tiver pontos a mais.
    pub fn read(data: &[u8], limit: usize) -> Option<Self> {
        match picture::decode(data, limit) {
            Some(picture) => Some(Image::Dots(picture)),
            None => svg::Drawing::read(data).map(Image::Drawing),
        }
    }

    pub fn size(&self) -> (i32, i32) {
        match self {
            Image::Dots(picture) => (picture.width as i32, picture.height as i32),
            Image::Drawing(drawing) => drawing.size(),
        }
    }

    /// Todos os pontos dela, para quem a quiser pintar noutro lado.
    pub fn whole(self) -> Rc<Picture> {
        Rc::new(match self {
            Image::Dots(picture) => picture,
            Image::Drawing(drawing) => {
                let (w, h) = drawing.size();
                let (w, h) = (w.clamp(1, 4096), h.clamp(1, 4096));
                Picture { width: w as usize, height: h as usize, pixels: drawing.draw((w, h)) }
            }
        })
    }

    fn weight(&self) -> usize {
        match self {
            Image::Dots(picture) => picture.pixels.len(),
            Image::Drawing(_) => 0,
        }
    }

    /// A imagem no tamanho em que se vê.
    pub fn fitted(&self, (w, h): (i32, i32), fit: Fit, corners: Corners, zoom: f32, is_blocky: bool) -> Shown {
        let drawing = match self {
            Image::Dots(picture) => return Shown::fitted(picture, (w, h), fit, corners, zoom, is_blocky),
            Image::Drawing(drawing) => drawing,
        };
        // Um desenho pinta-se logo com os pontos que são precisos.
        let (real_w, real_h) = drawing.size();
        let scale = (w as f32 / real_w.max(1) as f32).max(h as f32 / real_h.max(1) as f32);
        let size = |real: i32| ((real as f32 * scale + 0.5) as i32).clamp(1, 4096);
        let (wide, tall) = if matches!(fit, Fit::Cover) { (size(real_w), size(real_h)) } else { (w, h) };
        let picture = Picture { width: wide as usize, height: tall as usize, pixels: drawing.draw((wide, tall)) };
        Shown::fitted(&picture, (w, h), if matches!(fit, Fit::Cover) { fit } else { Fit::Fill }, corners, zoom, false)
    }
}

/// Um bocado de uma imagem noutro tamanho. Aumentada, passa-se aos poucos de um ponto para o outro,
/// a não ser que a página queira ver os quadrados.
fn stretched(picture: &Picture, from: (i32, i32, i32, i32), (w, h): (i32, i32), is_smooth: bool) -> Vec<u32> {
    if !is_smooth || w <= from.2 && h <= from.3 {
        return picture.part(from, w as usize, h as usize);
    }
    let mut easel = Easel::new(w as usize, h as usize);
    let from = [from.0 as f32, from.1 as f32, from.2 as f32, from.3 as f32];
    easel.draw(&picture.pixels, (picture.width, picture.height), from, [0.0, 0.0, w as f32, h as f32]);
    easel.dots
}

impl Shown {
    pub fn new(width: i32, pixels: Vec<u32>) -> Self {
        Shown { width, is_clear: pixels.iter().any(|dot| dot >> 24 != 255), pixels }
    }

    /// Uma folha de um `<canvas>`, no tamanho em que se vê. `pixels` é a memória da
    /// imagem anterior, que se aproveita: um jogo pinta uma destas a cada instante.
    pub fn easel(easel: &Easel, (w, h): (i32, i32), corners: Corners, mut pixels: Vec<u32>) -> Self {
        let is_same = (easel.width, easel.height) == (w as usize, h as usize);
        if is_same {
            pixels.clear();
            pixels.extend_from_slice(&easel.dots);
        } else {
            let mut other = Easel::new(w as usize, h as usize);
            other.draw(&easel.dots, (easel.width, easel.height), [0.0, 0.0, easel.width as f32, easel.height as f32], [0.0, 0.0, w as f32, h as f32]);
            pixels = other.dots;
        }
        pixels.resize((w * h) as usize, 0);
        round_off(&mut pixels, (w, h), corners);
        Shown::new(w, pixels)
    }

    /// Uma imagem da página, no tamanho em que se vê e com os cantos que a página quer.
    pub fn fitted(picture: &Picture, (w, h): (i32, i32), fit: Fit, corners: Corners, zoom: f32, is_blocky: bool) -> Self {
        let (real_w, real_h) = (picture.width as f32, picture.height as f32);
        // Quantos pontos da imagem cabem em cada ponto da janela.
        let scale = match fit {
            Fit::Fill => 0.0,
            Fit::Cover => (real_w / w as f32).min(real_h / h as f32),
            Fit::Contain => (real_w / w as f32).max(real_h / h as f32),
            Fit::None => 1.0 / zoom,
        };
        let (wide, tall) = if fit == Fit::Fill { (real_w as i32, real_h as i32) } else { ((w as f32 * scale + 0.5) as i32, (h as f32 * scale + 0.5) as i32) };
        let from = ((real_w as i32 - wide) / 2, (real_h as i32 - tall) / 2, wide.max(1), tall.max(1));
        let mut pixels = stretched(picture, from, (w, h), !is_blocky);
        round_off(&mut pixels, (w, h), corners);
        Shown::new(w, pixels)
    }
}

impl Browser {
    pub fn view(&self) -> View {
        if let Some(paper) = self.paper {
            return paper;
        }
        View { width: self.window.width - SCROLL, height: self.window.height - BAR, size: self.size, is_paper: false }
    }

    /// Arruma a página que se vê.
    pub fn lay(&mut self) {
        self.felt = self.touched();
        self.look_again = true;
        self.page.arrange(self.view(), self.felt);
    }

    /// Vai buscar as folhas de estilo que faltam a esta página.
    pub fn load_sheets(&mut self, page: &mut Page) {
        let missing = page.missing_sheets(&self.view());
        self.fetch_sheets(missing).into_iter().for_each(|(node, address, sheet)| page.styles.add(node, &address, sheet));
    }

    /// As folhas, com o endereço de cada uma. As que não vieram também, vazias, para não se
    /// pedirem outra vez.
    fn fetch_sheets(&mut self, missing: Vec<(usize, Place)>) -> Vec<(usize, String, Rc<css::Sheet>)> {
        if missing.is_empty() {
            return Vec::new();
        }
        self.status = String::from("A carregar o aspeto da página. Escape para a ver sem ele.");
        self.draw();
        // Vêm todas a caminho antes de se esperar pela primeira.
        for (_, place) in &missing {
            self.hold_new_sheet(place);
        }
        let mut gave_up = false;
        let sheets = missing.into_iter().map(|(node, place)| {
            let sheet = if gave_up { None } else { self.find_sheet(&place, &mut gave_up) };
            (node, place.show(), sheet.unwrap_or_default())
        }).collect();
        self.status.clear();
        self.is_old = true;
        sheets
    }

    /// Falso se já se tem a folha, e não há nada que ir buscar.
    fn hold_new_sheet(&mut self, place: &Place) -> bool {
        let address = place.show();
        !self.sheets.iter().any(|(known, _)| *known == address) && self.hold_place(place)
    }

    /// As folhas que os programas pediram já cá estão todas?
    pub fn are_sheets_here(&mut self) -> bool {
        let missing = self.page.missing_sheets(&self.view());
        missing.iter().fold(true, |all, (_, place)| !self.hold_new_sheet(place) && all)
    }

    /// Começa a ir buscar o que a página diz que vai precisar.
    pub fn preload_page(&mut self, page: &Page) {
        if self.depth > 0 {
            return;
        }
        let home = if let Place::Web(url) = &page.place { Some(url.clone()) } else { None };
        self.preload.clear(home);
        for (_, place) in page.missing_sheets(&self.view()) {
            self.hold_new_sheet(&place);
        }
        let base = page.base();
        let document = &page.document;
        for node in document.inside(0) {
            let element = &document.nodes[node];
            let kind = element.attribute("type").map(|kind| kind.trim().to_ascii_lowercase()).unwrap_or_default();
            let link = match &element.name[..] {
                "script" if element.attribute("nomodule").is_none() && (kind.is_empty() || kind == "module" || kind.ends_with("javascript")) => element.attribute("src"),
                "link" => {
                    let wanted = element.attribute("rel").unwrap_or("").to_ascii_lowercase();
                    let is_wanted = wanted.split_ascii_whitespace().any(|one| one == "modulepreload" || one == "preload" && matches!(element.attribute("as"), Some("script" | "style" | "font")));
                    element.attribute("href").filter(|_| is_wanted)
                }
                _ => None,
            };
            if let Some(place) = link.and_then(|link| base.as_ref().unwrap_or(&page.place).join(link)) {
                self.hold_place(&place);
            }
        }
    }

    fn face_place(&self, key: &faces::Key) -> Option<Place> {
        Place::known(&key.0).map_or_else(|| self.page.join(&key.1), |sheet| sheet.join(&key.1))
    }

    /// Verdadeiro enquanto estas letras vêm a caminho.
    pub fn hold_face(&mut self, key: &faces::Key) -> bool {
        let Some(place) = self.face_place(key) else { return false };
        let address = place.show();
        !self.faces.iter().any(|(other, _)| *other == address) && self.hold_place(&place)
    }

    /// O primeiro fundo que já cá está. Começa a ir buscar os outros.
    pub fn ready_backdrop(&mut self) -> Option<usize> {
        let all: Vec<String> = self.page.waiting_backdrops.iter().cloned().collect();
        let mut ready = None;
        for (at, address) in all.iter().enumerate() {
            let is_coming = Place::known(address).is_some_and(|place| self.hold_place(&place));
            if !is_coming && ready.is_none() {
                ready = Some(at);
            }
        }
        ready
    }

    pub(super) fn find_sheet(&mut self, place: &Place, gave_up: &mut bool) -> Option<Rc<Sheet>> {
        let address = place.show();
        if let Some((_, sheet)) = self.sheets.iter().find(|(known, _)| *known == address) {
            return Some(sheet.clone());
        }
        let text = self.sheet_text(place, gave_up, &mut MAX_IMPORTS.clone(), 0)?;
        let sheet = Rc::new(Sheet::parse(&text, &address));
        if self.sheets.len() >= MAX_KEPT {
            self.sheets.remove(0);
        }
        self.sheets.push((address, sheet.clone()));
        Some(sheet)
    }

    /// O texto de uma folha, já com as que ela pede no princípio.
    fn sheet_text(&mut self, place: &Place, gave_up: &mut bool, left: &mut usize, depth: usize) -> Option<String> {
        if *left == 0 || depth > 4 || self.closed {
            return None;
        }
        *left -= 1;
        let response = match place {
            Place::File(path) => Response { status: 200, body: system::read_file(path).ok()?, ..Response::default() },
            Place::Web(url) => match self.ask(url.clone(), None, Errand::Program) {
                Ok((_, response)) => response,
                Err(error) => {
                    self.closed |= matches!(error, http::Error::Network(CLOSED));
                    *gave_up |= self.closed || matches!(error, http::Error::Network(GAVE_UP));
                    return None;
                }
            },
            Place::Data(link) => Response { status: 200, body: page::unpack(link)?, ..Response::default() },
            Place::Home | Place::Internal(_) | Place::Vibe(_) => return None,
        };
        if response.status >= 400 {
            return None;
        }
        let (wanted, rest) = css::imports(&response.text());
        let mut all = String::new();
        for (link, conditions) in wanted {
            if *gave_up {
                break;
            }
            let Some(other) = place.join(&link).filter(|other| other != place) else { continue };
            if let Some(text) = self.sheet_text(&other, gave_up, left, depth + 1) {
                all.push_str(&css::wrap_import(text, &conditions));
                all.push('\n');
            }
        }
        all.push_str(&rest);
        Some(all)
    }

    /// Os programas da página podem ter pedido folhas novas.
    pub fn add_sheets(&mut self) {
        // A página fica onde está: enquanto se espera, ainda se desenha.
        let missing = self.page.missing_sheets(&self.view());
        let sheets = self.fetch_sheets(missing);
        if !sheets.is_empty() {
            let nodes = sheets.iter().map(|(node, ..)| *node).collect();
            sheets.into_iter().for_each(|(node, address, sheet)| self.page.styles.add(node, &address, sheet));
            self.arrange_around(self.page.scroll);
            self.tell_sheets(nodes);
        }
    }

    /// Vai buscar umas letras que a página apresenta. Até chegarem lê-se com as do vibeOS.
    pub fn load_face(&mut self, key: faces::Key) {
        let place = self.face_place(&key);
        let address = place.as_ref().map(|place| place.show());
        let known = address.as_ref().and_then(|address| self.faces.iter().find(|(other, _)| other == address));
        let face = match known {
            Some((_, face)) => Some(face.clone()),
            None => {
                let data = match place {
                    Some(Place::Data(link)) => page::unpack(&link),
                    Some(Place::File(path)) if matches!(self.page.place, Place::File(_)) => system::read_file(&path).ok(),
                    Some(Place::Web(url)) => match self.ask(url, None, Errand::Shy) {
                        Err(http::Error::Network(GAVE_UP)) => return,
                        answer => answer.ok().filter(|(_, response)| response.status < 400).map(|(_, response)| response.body),
                    },
                    _ => None,
                };
                let face = data.and_then(|data| Face::open(&data)).map(Rc::new);
                if let (Some(face), Some(address)) = (&face, address.filter(|address| address.len() < 1024)) {
                    if self.faces.len() >= MAX_FACES {
                        self.faces.remove(0);
                    }
                    self.faces.push((address, face.clone()));
                }
                face
            }
        };
        self.page.styles.book.add(key, face);
        // Arruma-se tudo de uma vez, com as que faltavam já todas cá.
        if self.page.styles.book.next().is_none() {
            self.arrange_around(self.page.scroll);
            self.is_old = true;
        }
    }

    /// Vai buscar o próximo fundo que falta.
    pub fn load_backdrop(&mut self) {
        let Some(at) = self.ready_backdrop() else { return };
        let Some(address) = self.page.waiting_backdrops.remove(at) else { return };
        let data = match Place::known(&address) {
            Some(Place::Data(link)) => page::unpack(&link),
            Some(Place::File(path)) if matches!(self.page.place, Place::File(_)) => system::read_file(&path).ok(),
            Some(Place::Web(url)) => match self.ask(url, None, Errand::Shy) {
                Err(http::Error::Network(GAVE_UP)) => return self.page.waiting_backdrops.push_front(address),
                answer => answer.ok().map(|(_, response)| response.body),
            },
            _ => None,
        };
        let used: usize = self.page.backdrops.values().flatten().map(|image| image.weight()).sum();
        let image = data.as_ref().and_then(|data| Image::read(data, MAX_BACKDROP_DOTS.saturating_sub(used).max(1)));
        if let (Some(Image::Dots(_)), Some(data)) = (&image, &data) {
            self.page.watch(data, &[], Some(address.clone()));
        }
        let is_drawing = matches!(image, Some(Image::Drawing(_)));
        self.page.backdrops.insert(address, image.map(Rc::new));
        // Pode haver um `<use>` à espera dele.
        if is_drawing {
            self.page.draw_shapes();
        }
    }
}
