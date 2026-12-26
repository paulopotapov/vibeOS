//! O fundo das caixas: a cor, as imagens e os degradês, uns por cima dos outros, cortados pelos
//! cantos redondos ou só onde há letras.

use super::css::values::Length;
use super::css::look::{Art, Edge, Fit, Layer, Repeat, Spread};
use super::gradient::Brush;
use super::maths::{floor32, sqrt32};
use super::page::Panel;
use super::painter::Painter;
use alloc::vec;

use super::*;

/// Quantas linhas se pintam de cada vez.
const ROWS: i32 = 32;
/// Os degradês pequenos, como os que se repetem, guardam-se já pintados.
const MAX_KEPT_DOTS: i32 = 1 << 16;
const MAX_KEPT: usize = 24;

/// Um degradê já pintado: qual é, o tamanho e quanto se vê dele.
pub struct Kept {
    gradient: Rc<css::gradient::Gradient>,
    size: (i32, i32),
    alpha: f32,
    shown: Rc<Shown>,
}

/// Uma imagem maior do que isto não se prepara toda: vão-se buscar os pontos que se veem.
const MAX_SHOWN_DOTS: i32 = 2 << 20;

enum Source {
    Shown(Rc<Shown>),
    /// Uma imagem muito esticada, e os desenhos já pintados que façam falta.
    Wide(Rc<Image>, Option<Rc<Shown>>),
    Brush(Brush),
}

/// Uma imagem ou um degradê, já com o tamanho e o sítio.
struct Tile {
    source: Source,
    /// Quanto se vê, se ainda não estiver contado.
    alpha: f32,
    /// Onde está o primeiro, na janela, e o tamanho.
    at: Area,
    /// De quanto em quanto se repete, para cada lado.
    steps: [Option<f32>; 2],
    /// Fora daqui não se pinta, e estes são os cantos.
    clip: Area,
    corners: (i32, u8),
}

/// Uma caixa sem as bordas, ou sem as bordas e o espaço de dentro, e os cantos com que fica.
fn inside(panel: &Panel, area: Area, (radius, square): (i32, u8), edge: Edge) -> (Area, (i32, u8)) {
    let side = |side: usize| match edge {
        Edge::Border | Edge::Text => 0,
        Edge::Padding => panel.border[side],
        Edge::Content => panel.border[side] + panel.padding[side],
    };
    let [top, right, bottom, left] = [0, 1, 2, 3].map(side);
    let area = Area { x: area.x + left, y: area.y + top, w: (area.w - left - right).max(0), h: (area.h - top - bottom).max(0) };
    let less = (top + right + bottom + left) / 4;
    (area, ((radius - less).clamp(0, area.w.min(area.h) / 2), square))
}

/// Quanto deste ponto fica dentro de uma caixa com os cantos redondos. São as contas que o
/// vibeOS faz para as outras caixas, para as beiras darem certo umas com as outras.
fn cover(area: Area, (radius, square): (i32, u8), x: i32, y: i32) -> f32 {
    let (dx, dy) = ((x - area.x).min(area.x + area.w - 1 - x), (y - area.y).min(area.y + area.h - 1 - y));
    if dx >= radius || dy >= radius {
        return 1.0;
    }
    let corner = match (x >= area.x + area.w / 2, y >= area.y + area.h / 2) {
        (false, false) => 1,
        (true, false) => 2,
        (true, true) => 4,
        (false, true) => 8,
    };
    if square & corner != 0 {
        return 1.0;
    }
    let (dx, dy) = (radius as f32 - 0.5 - dx as f32, radius as f32 - 0.5 - dy as f32);
    (radius as f32 + 0.5 - sqrt32(dx * dx + dy * dy)).clamp(0.0, 1.0)
}

fn dim(dot: &mut u32, part: f32) {
    *dot = ((*dot >> 24) as f32 * part + 0.5) as u32 * (1 << 24) | *dot & 0xff_ffff;
}

/// `top` por cima de `under`, que também pode deixar ver o que tem por trás.
fn over(under: u32, top: u32) -> u32 {
    let (a, b) = (top >> 24, under >> 24);
    if a == 255 || b == 0 {
        return top;
    }
    let rest = b * (255 - a);
    let whole = a * 255 + rest;
    let one = |shift: u32| (((top >> shift & 255) * a * 255 + (under >> shift & 255) * rest + whole / 2) / whole) << shift;
    ((whole + 127) / 255) << 24 | one(16) | one(8) | one(0)
}

impl Tile {
    /// Pinta um bocado da janela numa folha, transparente onde não chega.
    fn part(&self, area: Area) -> Vec<u32> {
        let mut dots = vec![0u32; (area.w * area.h) as usize];
        let seen = area.meet(self.clip);
        let (wide, tall) = (self.at.w, self.at.h);
        if seen.w <= 0 || seen.h <= 0 || wide <= 0 || tall <= 0 {
            return dots;
        }
        let is_tight = self.steps.iter().zip([wide, tall]).all(|(step, size)| step.is_none_or(|step| step == size as f32));
        if !is_tight {
            self.loose(area, seen, &mut dots);
        }
        let mut places = Vec::new();
        let mut last = None;
        for y in seen.y..seen.y + if is_tight { seen.h } else { 0 } {
            let mut row = y - self.at.y;
            if self.steps[1].is_some() {
                row = row.rem_euclid(tall);
            } else if !(0..tall).contains(&row) {
                continue;
            }
            // Onde começa e acaba, contado do princípio da linha.
            let start = ((y - area.y) * area.w + seen.x - area.x) as usize;
            let mut from = seen.x - self.at.x;
            let is_same = last.is_some_and(|(_, other)| other == row || matches!(&self.source, Source::Brush(brush) if brush.is_upright()));
            if let (true, Some((before, _))) = (is_same, last) {
                dots.copy_within(before..before + seen.w as usize, start);
                continue;
            }
            last = Some((start, row));
            let line = &mut dots[start..start + seen.w as usize];
            if self.steps[0].is_some() {
                from = from.rem_euclid(wide);
                let mut done = 0;
                while done < line.len() {
                    // Já com uma volta inteira feita, o resto é igual ao que está para trás.
                    if done >= wide as usize {
                        let count = (done / wide as usize * wide as usize).min(line.len() - done);
                        let before = done % wide as usize;
                        line.copy_within(before..before + count, done);
                        done += count;
                        continue;
                    }
                    let count = ((wide - from) as usize).min(line.len() - done);
                    self.line((from, row), &mut line[done..done + count], &mut places);
                    (done, from) = (done + count, 0);
                }
            } else {
                let (first, end) = ((-from).clamp(0, seen.w), (wide - from).clamp(0, seen.w));
                if first < end {
                    self.line((from + first, row), &mut line[first as usize..end as usize], &mut places);
                }
            }
        }
        if self.alpha < 1.0 {
            dots.iter_mut().for_each(|dot| dim(dot, self.alpha));
        }
        self.round(area, &mut dots);
        dots
    }

    /// O mesmo, quando há espaço entre elas ou não dão certo com os pontos.
    fn loose(&self, area: Area, seen: Area, dots: &mut [u32]) {
        // Que linha ou coluna da imagem está aqui, e daí até onde vai essa imagem.
        let find = |place: i32, axis: usize, size: i32| match self.steps[axis] {
            None if place < 0 => (None, -place),
            None if place < size => (Some(place), size - place),
            None => (None, i32::MAX),
            Some(step) => {
                let number = floor32((place as f32 + 0.5) / step);
                let [start, next] = [number, number + 1.0].map(|number| floor32(number * step + 0.5) as i32);
                let own = place - start;
                if own < size { (Some(own.max(0)), (size - own).min(next - place).max(1)) } else { (None, (next - place).max(1)) }
            }
        };
        let mut places = Vec::new();
        for y in seen.y..seen.y + seen.h {
            let (Some(row), _) = find(y - self.at.y, 1, self.at.h) else { continue };
            let line = &mut dots[((y - area.y) * area.w + seen.x - area.x) as usize..][..seen.w as usize];
            let mut done = 0;
            while done < line.len() {
                let (column, count) = find(seen.x + done as i32 - self.at.x, 0, self.at.w);
                let end = line.len().min(done + count as usize);
                if let Some(column) = column {
                    self.line((column, row), &mut line[done..end], &mut places);
                }
                done = end;
            }
        }
    }

    fn line(&self, (x, y): (i32, i32), dots: &mut [u32], places: &mut Vec<f32>) {
        match &self.source {
            Source::Shown(shown) => {
                let start = (y * shown.width + x) as usize;
                dots.copy_from_slice(&shown.pixels[start..start + dots.len()]);
            }
            Source::Wide(image, drawn) => {
                let (width, height, pixels) = match (&**image, drawn) {
                    (Image::Dots(picture), _) => (picture.width as i64, picture.height as i64, &picture.pixels),
                    (_, Some(shown)) => (i64::from(shown.width), shown.pixels.len() as i64 / i64::from(shown.width.max(1)), &shown.pixels),
                    _ => return,
                };
                let row = (i64::from(y) * height / i64::from(self.at.h)).clamp(0, height - 1) * width;
                for (dot, x) in dots.iter_mut().zip(i64::from(x)..) {
                    *dot = pixels[(row + (x * width / i64::from(self.at.w)).clamp(0, width - 1)) as usize];
                }
            }
            Source::Brush(brush) => brush.row((x, y), dots, places),
        }
    }

    fn round(&self, area: Area, dots: &mut [u32]) {
        let (radius, clip) = (self.corners.0, self.clip);
        for y in area.y..area.y + if radius > 0 { area.h } else { 0 } {
            if (y - clip.y).min(clip.y + clip.h - 1 - y) >= radius {
                continue;
            }
            let row = &mut dots[((y - area.y) * area.w) as usize..][..area.w as usize];
            for x in (clip.x..clip.x + radius).chain(clip.x + clip.w - radius..clip.x + clip.w).filter(|x| (area.x..area.x + area.w).contains(x)) {
                dim(&mut row[(x - area.x) as usize], cover(clip, self.corners, x, y));
            }
        }
    }

    /// Tapa tudo o que está dentro de `area`.
    fn is_solid(&self, area: Area) -> bool {
        let is_source = match &self.source {
            Source::Shown(shown) => !shown.is_clear,
            Source::Wide(..) => false,
            Source::Brush(brush) => brush.is_solid,
        };
        let is_tight = |axis: bool| self.steps[usize::from(axis)].is_some_and(|step| step <= if axis { self.at.h } else { self.at.w } as f32);
        let reach = |axis: bool| is_tight(axis) || self.steps[usize::from(axis)].is_none() && if axis { self.at.y <= area.y && self.at.y + self.at.h >= area.y + area.h } else { self.at.x <= area.x && self.at.x + self.at.w >= area.x + area.w };
        let is_round = self.corners.0 > 0 && (area.y < self.clip.y + self.corners.0 || area.y + area.h > self.clip.y + self.clip.h - self.corners.0);
        is_source && self.alpha >= 1.0 && reach(false) && reach(true) && !is_round && area.meet(self.clip) == area
    }
}

impl Painter<'_> {
    /// Uma das camadas do fundo de uma caixa, com as medidas todas. Nada se a imagem ainda não chegou.
    fn tile(&self, panel: &Panel, layer: &Layer, own: Area, corners: (i32, u8)) -> Option<Tile> {
        let way = &layer.way;
        let (clip, corners) = inside(panel, own, corners, way.clip);
        let base = if way.is_fixed {
            Area { x: 0, y: BAR, w: self.window.width - SCROLL, h: self.window.height - BAR }
        } else {
            inside(panel, Area { h: panel.tall.unwrap_or(own.h), ..own }, (0, 0), way.origin).0
        };
        let picture = match &layer.art {
            Art::Link { from, link } => Some(self.page.backdrops.get(&self.page.backdrop_address(from, link)?)?.as_ref()?),
            Art::Gradient(_) => None,
        };
        let (mut wide, mut tall) = fitted(way, picture.map(|picture| picture.size()), (base.w, base.h));
        if wide <= 0 || tall <= 0 {
            return None;
        }
        let before = (wide, tall);
        let mut steps = [None; 2];
        for (axis, size, room) in [(0, &mut wide, base.w), (1, &mut tall, base.h)] {
            steps[axis] = match way.repeats[axis] {
                Repeat::Again => Some(*size as f32),
                Repeat::Round => {
                    let step = (room as f32 / floor32(room as f32 / *size as f32 + 0.5).max(1.0)).max(1.0);
                    *size = -(floor32(-step) as i32);
                    Some(step)
                }
                Repeat::Space if room / *size >= 2 => Some(*size as f32 + (room % *size) as f32 / (room / *size - 1) as f32),
                Repeat::Once | Repeat::Space => None,
            };
        }
        // Uma imagem que mudou só de um lado muda também do outro, se ninguém disse a medida dele.
        if picture.is_some() && way.fit == Fit::Fill {
            match (way.repeats, &way.size) {
                ([Repeat::Round, other], [_, Length::Auto]) if other != Repeat::Round => {
                    tall = (tall * wide / before.0).max(1);
                    steps[1] = steps[1].filter(|_| other != Repeat::Again).or((other == Repeat::Again).then_some(tall as f32));
                }
                ([other, Repeat::Round], [Length::Auto, _]) if other != Repeat::Round => {
                    wide = (wide * tall / before.1).max(1);
                    steps[0] = steps[0].filter(|_| other != Repeat::Again).or((other == Repeat::Again).then_some(wide as f32));
                }
                _ => {}
            }
        }
        // Com espaço entre elas, a primeira encosta sempre à ponta.
        let at = |axis: usize, room: i32| match (way.repeats[axis], steps[axis]) {
            (Repeat::Space, Some(_)) => 0,
            _ => css::measure(&way.at[axis], Some(room)).unwrap_or(0),
        };
        let at = Area { x: base.x + at(0, base.w - wide), y: base.y + at(1, base.h - tall), w: wide, h: tall };
        let (source, alpha) = match (&layer.art, picture) {
            (Art::Gradient(gradient), _) => (self.brush(gradient, (wide, tall), panel.alpha), 1.0),
            (_, Some(picture)) if wide.saturating_mul(tall) <= MAX_SHOWN_DOTS => (Source::Shown(self.page.shown_backdrop(picture, (wide, tall))), panel.alpha),
            (_, Some(picture)) => {
                let is_drawing = matches!(&**picture, Image::Drawing(_));
                (Source::Wide(picture.clone(), is_drawing.then(|| self.page.shown_backdrop(picture, (wide.min(1 << 10), tall.min(1 << 10))))), panel.alpha)
            }
            _ => return None,
        };
        Some(Tile { source, alpha, at, steps, clip, corners })
    }

    fn brush(&self, gradient: &Rc<css::gradient::Gradient>, (w, h): (i32, i32), alpha: f32) -> Source {
        let new = || Brush::new(gradient.ready((w as f32, h as f32)), alpha);
        if w.saturating_mul(h) > MAX_KEPT_DOTS {
            return Source::Brush(new());
        }
        let mut kept = self.page.ready.1.borrow_mut();
        if let Some(one) = kept.iter().find(|one| one.size == (w, h) && one.alpha == alpha && (Rc::ptr_eq(&one.gradient, gradient) || one.gradient == *gradient)) {
            return Source::Shown(one.shown.clone());
        }
        let (brush, mut places) = (new(), Vec::new());
        let mut pixels = vec![0u32; (w * h) as usize];
        pixels.chunks_mut(w as usize).zip(0..).for_each(|(row, y)| brush.row((0, y), row, &mut places));
        let shown = Rc::new(Shown::new(w, pixels));
        if kept.len() >= MAX_KEPT {
            kept.remove(0);
        }
        kept.push(Kept { gradient: gradient.clone(), size: (w, h), alpha, shown: shown.clone() });
        Source::Shown(shown)
    }

    /// Pinta o fundo de uma caixa, que está em `own`.
    pub fn ground(&self, panel: &Panel, own: Area, corners: (i32, u8), clip: Area) {
        if panel.paper >> 24 != 0 {
            let (area, corners) = inside(panel, own, corners, panel.paper_edge);
            match corners.0 {
                0 => self.tint((area.x, area.y), (area.w, area.h), panel.paper),
                _ => self.window.panel((area.x, area.y), (area.w, area.h), corners, 0, panel.paper, None),
            }
        }
        for layer in panel.layers.iter().rev() {
            let Some(tile) = self.tile(panel, layer, own, corners) else { continue };
            let mut seen = tile.clip.meet(clip);
            // Sem se repetir, só é preciso pintar onde ela está.
            if tile.steps[0].is_none() {
                seen = seen.meet(Area { x: tile.at.x, w: tile.at.w, ..seen });
            }
            if tile.steps[1].is_none() {
                seen = seen.meet(Area { y: tile.at.y, h: tile.at.h, ..seen });
            }
            let mut y = seen.y;
            while seen.w > 0 && y < seen.y + seen.h {
                let part = Area { y, h: ROWS.min(seen.y + seen.h - y), ..seen };
                let dots = tile.part(part);
                if tile.is_solid(part) {
                    self.window.pixels(part.x, part.y, part.w, &dots);
                } else {
                    self.window.sprite(part.x, part.y, part.w, &dots);
                }
                y += part.h;
            }
        }
    }

    /// Escreve com o fundo de uma caixa em vez de uma cor. `write` pinta o texto da cor que lhe
    /// derem.
    pub fn dipped(&self, panel: &Panel, own: Area, clip: Area, (x, y, w, h): (i32, i32, i32, i32), write: impl FnOnce(u32)) {
        // As letras podem sair um bocadinho do lugar delas.
        let more = h / 3 + 2;
        let area = Area { x: x - more, y: y - more, w: w + 2 * more, h: h + 2 * more }.meet(clip);
        if area.w <= 0 || area.h <= 0 {
            return;
        }
        // Branco sobre preto, para se saber onde estão.
        let Some(ink) = self.window.layer((area.x, area.y), (area.w, area.h), 0, || write(0xffffff)) else { return };
        let (paper_area, _) = inside(panel, own, (0, 0), Edge::Text);
        let mut dots = vec![0u32; ink.len()];
        if panel.paper >> 24 != 0 {
            let seen = paper_area.meet(area);
            for y in seen.y..seen.y + seen.h.max(0) {
                let start = ((y - area.y) * area.w + seen.x - area.x) as usize;
                dots[start..start + seen.w.max(0) as usize].fill(panel.paper);
            }
        }
        for layer in panel.layers.iter().rev() {
            if let Some(tile) = self.tile(panel, layer, own, (0, 0)) {
                dots.iter_mut().zip(tile.part(area)).for_each(|(under, top)| *under = over(*under, top));
            }
        }
        dots.iter_mut().zip(ink).for_each(|(dot, ink)| dim(dot, (ink & 255) as f32 / 255.0));
        self.window.clip(clip.x, clip.y, clip.w, clip.h);
        self.window.sprite(area.x, area.y, area.w, &dots);
    }
}

/// O tamanho com que se pinta uma imagem num sítio destes. Um degradê não tem tamanho seu.
fn fitted(way: &Spread, real: Option<(i32, i32)>, (w, h): (i32, i32)) -> (i32, i32) {
    let asked = |axis: usize, room: i32| {
        // Menos de um ponto ainda se vê: é um ponto.
        let is_some = matches!(way.size[axis], Length::Sum(points, part) if points + part * room as f32 > 0.0);
        css::measure(&way.size[axis], Some(room)).map(|size| if is_some { size.max(1) } else { size })
    };
    let asked = (asked(0, w), asked(1, h));
    let Some((real_w, real_h)) = real else {
        return if way.fit == Fit::Fill { (asked.0.unwrap_or(w), asked.1.unwrap_or(h)) } else { (w, h) };
    };
    let scaled = |scale: f32| ((real_w as f32 * scale) as i32, (real_h as f32 * scale) as i32);
    let (by_w, by_h) = (w as f32 / real_w.max(1) as f32, h as f32 / real_h.max(1) as f32);
    let (wide, tall) = match way.fit {
        Fit::Cover => scaled(by_w.max(by_h) + 0.001),
        Fit::Contain => scaled(by_w.min(by_h)),
        _ => match asked {
            (Some(wide), Some(tall)) => (wide, tall),
            (Some(wide), None) => scaled(wide as f32 / real_w.max(1) as f32),
            (None, Some(tall)) => scaled(tall as f32 / real_h.max(1) as f32),
            (None, None) => (real_w, real_h),
        },
    };
    (wide.clamp(1, 1 << 20), tall.clamp(1, 1 << 20))
}
