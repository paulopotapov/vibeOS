//! O fundo das caixas: a cor, as imagens e os degradês, uns por cima dos outros, cortados pelos
//! cantos redondos ou só onde há letras.

use super::css::look::{Art, Edge, Fit, Layer, Spread};
use super::gradient::Brush;
use super::maths::sqrt32;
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

enum Source {
    Shown(Rc<Shown>),
    Brush(Brush),
}

/// Uma imagem ou um degradê, já com o tamanho e o sítio.
struct Tile {
    source: Source,
    /// Quanto se vê, se ainda não estiver contado.
    alpha: f32,
    /// Onde está o primeiro, na janela, e o tamanho.
    at: Area,
    repeats: [bool; 2],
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
        let mut places = Vec::new();
        let mut last = None;
        for y in seen.y..seen.y + seen.h {
            let mut row = y - self.at.y;
            if self.repeats[1] {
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
            if self.repeats[0] {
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

    fn line(&self, (x, y): (i32, i32), dots: &mut [u32], places: &mut Vec<f32>) {
        match &self.source {
            Source::Shown(shown) => {
                let start = (y * shown.width + x) as usize;
                dots.copy_from_slice(&shown.pixels[start..start + dots.len()]);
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
            Source::Brush(brush) => brush.is_solid,
        };
        let reach = |axis: bool| self.repeats[usize::from(axis)] || if axis { self.at.y <= area.y && self.at.y + self.at.h >= area.y + area.h } else { self.at.x <= area.x && self.at.x + self.at.w >= area.x + area.w };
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
        let (wide, tall) = fitted(way, picture.map(|picture| picture.size()), (base.w, base.h));
        if wide <= 0 || tall <= 0 {
            return None;
        }
        let at = |axis: usize, room: i32| css::measure(&way.at[axis], Some(room)).unwrap_or(0);
        let at = Area { x: base.x + at(0, base.w - wide), y: base.y + at(1, base.h - tall), w: wide, h: tall };
        let (source, alpha) = match (&layer.art, picture) {
            (Art::Gradient(gradient), _) => (self.brush(gradient, (wide, tall), panel.alpha), 1.0),
            (_, Some(picture)) => (Source::Shown(self.page.shown_backdrop(picture, (wide, tall))), panel.alpha),
            _ => return None,
        };
        Some(Tile { source, alpha, at, repeats: way.repeats, clip, corners })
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
            if !tile.repeats[0] {
                seen = seen.meet(Area { x: tile.at.x, w: tile.at.w, ..seen });
            }
            if !tile.repeats[1] {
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
    let asked = (css::measure(&way.size[0], Some(w)), css::measure(&way.size[1], Some(h)));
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
    (wide.clamp(1, 4000), tall.clamp(1, 4000))
}
