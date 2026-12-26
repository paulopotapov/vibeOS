//! O que se pinta à volta das caixas: os cantos, as bordas, as linhas de fora e as sombras.

use alloc::vec;

use super::css::look::{Outline, Shadow, Stroke};
use super::maths::{atan2, floor32, sqrt32};
use super::painter::Painter;
use super::rounds::Round;
use super::shades::{blurred, veil_row, mask_row, reach};
use super::*;

/// Quantas linhas se pintam de cada vez.
const ROWS: i32 = 32;
const TURN: f32 = core::f32::consts::TAU;

/// Uma borda pronta a pintar: por fora, a grossura, a cor e o traço de cada lado.
#[derive(Clone, Copy)]
pub struct Frame {
    pub own: Round,
    pub sides: [i32; 4],
    pub colors: [u32; 4],
    pub lines: [Stroke; 4],
}

/// Um traço partido em bocados: quanto mede cada um, de quanto em quanto se repete, e se são bolas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dash {
    pub long: f32,
    pub step: f32,
    pub is_dots: bool,
}

impl Dash {
    /// O que cabe certo neste comprimento, com a distância entre eles o mais perto possível da que
    /// devia ser. Numa volta completa o último encontra o primeiro.
    pub fn new(line: Stroke, width: f32, length: f32, is_loop: bool) -> Self {
        let is_dots = line == Stroke::Dotted && width > 3.0;
        let (long, gap) = match line {
            Stroke::Dotted => (width, width),
            _ if width >= 3.0 => (2.0 * width, width),
            _ => (3.0 * width, 2.0 * width),
        };
        // As bolas contam-se de meio a meio.
        let length = if is_dots && !is_loop { length - width } else { length };
        let used = if is_dots { 0.0 } else { long };
        let whole = |step: f32| Dash { long, step, is_dots };
        if is_dots && length < 2.0 * width || !is_dots && length <= long {
            return whole(1e6);
        }
        if !is_dots && length <= 2.0 * long + gap {
            let scale = length / (2.0 * long + gap);
            return Dash { long: long * scale, step: (long + gap) * scale, is_dots };
        }
        let count = floor32(if is_loop { length } else { length + gap } / (long + gap)).max(1.0);
        let spare = |count: f32| {
            let gaps = if is_loop { count } else { count - 1.0 };
            if gaps > 0.0 { (length - count * long) / gaps } else { f32::MAX }
        };
        let (few, many) = (spare(count), spare(count + 1.0));
        let best = if many <= 0.0 || (few - gap).abs() < (many - gap).abs() { few } else { many };
        // Entre bolas falta contar uma, que fica metade em cada ponta.
        if is_dots && !is_loop {
            let gaps = floor32(length / (2.0 * width) + 0.5).max(1.0);
            return whole(length / gaps);
        }
        whole(best + if is_dots { width } else { used })
    }

    /// Quanto se vê do traço a esta distância do princípio, e do meio da linha.
    pub fn part(&self, along: f32, away: f32, width: f32) -> f32 {
        let at = along - floor32(along / self.step) * self.step;
        if self.is_dots {
            let near = at.min(self.step - at);
            return (width / 2.0 - sqrt32(near * near + away * away) + 0.5).clamp(0.0, 1.0);
        }
        let first = (at + 0.5).min(self.long) - (at - 0.5).max(0.0);
        let next = at + 0.5 - self.step;
        first.max(0.0) + next.max(0.0).min(self.long)
    }
}

/// Uma cor mais escura ou mais clara, para as bordas que fazem de conta que têm altura.
fn shaded(color: u32, is_dark: bool) -> u32 {
    let parts = [16, 8, 0].map(|shift| (color >> shift & 255) as f32 / 255.0);
    let most = parts.iter().fold(0.0f32, |most, part| most.max(*part));
    if most == 0.0 {
        return if is_dark { color } else { color & 0xff00_0000 | 0x54_5454 };
    }
    let scale = if is_dark { (most - 0.33).max(0.0) } else { (most + 0.33).min(1.0) } / most;
    parts.iter().fold(color >> 24, |color, part| color << 8 | (part * scale * 255.0 + 0.5) as u32)
}

/// A cor de um lado que faz de conta que está à sombra ou à luz.
fn lit(color: u32, side: usize, is_sunk: bool) -> u32 {
    let is_dark = matches!(side, 0 | 3) == is_sunk;
    // Num preto não se notava a sombra: clareiam-se os dois.
    let is_near_black = [16, 8, 0].iter().map(|shift| (color >> shift & 255).pow(2)).sum::<u32>() <= 3 * 32 * 32;
    let color = if is_near_black { shaded(color, false) } else { color };
    if is_dark && is_near_black { color } else { shaded(color, is_dark) }
}

/// À volta de um buraco: em cima, em baixo, à esquerda e à direita.
fn around(area: Area, hole: Area) -> [Area; 4] {
    let hole = hole.meet(area);
    if hole.w <= 0 || hole.h <= 0 {
        return [area, Area::default(), Area::default(), Area::default()];
    }
    let (right, bottom) = (hole.x + hole.w, hole.y + hole.h);
    [
        Area { h: hole.y - area.y, ..area },
        Area { y: bottom, h: area.y + area.h - bottom, ..area },
        Area { x: area.x, w: hole.x - area.x, ..hole },
        Area { x: right, w: area.x + area.w - right, ..hole },
    ]
}

fn ceil(x: f32) -> i32 {
    -floor32(-x) as i32
}

/// Um canto de uma borda: que lados se encontram lá, e para que lado fica o de fora.
struct Tile {
    corner: usize,
    /// O da esquerda ou o da direita, e o de cima ou o de baixo.
    sides: (usize, usize),
    area: Area,
}

impl Frame {
    /// A mesma coisa a toda a volta.
    pub fn even(own: Round, side: i32, color: u32, line: Stroke) -> Self {
        Frame { own, sides: [side; 4], colors: [color; 4], lines: [line; 4] }
    }

    fn is_even(&self) -> bool {
        (1..4).all(|side| (self.sides[side], self.colors[side], self.lines[side]) == (self.sides[0], self.colors[0], self.lines[0]))
    }

    fn is_seen(&self, side: usize) -> bool {
        self.sides[side] > 0 && self.colors[side] >> 24 != 0 && self.lines[side] != Stroke::None
    }

    /// Os cantos, com tudo o que não é a direito.
    fn tiles(&self) -> [Tile; 4] {
        let own = self.own.area();
        let size = |corner: usize, (across, down): (usize, usize)| {
            let [x, y] = self.own.corners[corner];
            (ceil(x).max(self.sides[across]).min(own.w), ceil(y).max(self.sides[down]).min(own.h))
        };
        let [a, b, c, d] = [(3, 0), (1, 0), (1, 2), (3, 2)];
        let ((aw, ah), (bw, bh), (cw, ch), (dw, dh)) = (size(0, a), size(1, b), size(2, c), size(3, d));
        let (bw, cw) = (bw.min(own.w - aw), cw.min(own.w - dw));
        let (ch, dh) = (ch.min(own.h - bh), dh.min(own.h - ah));
        let (right, bottom) = (own.x + own.w, own.y + own.h);
        [
            Tile { corner: 0, sides: a, area: Area { x: own.x, y: own.y, w: aw, h: ah } },
            Tile { corner: 1, sides: b, area: Area { x: right - bw, y: own.y, w: bw, h: bh } },
            Tile { corner: 2, sides: c, area: Area { x: right - cw, y: bottom - ch, w: cw, h: ch } },
            Tile { corner: 3, sides: d, area: Area { x: own.x, y: bottom - dh, w: dw, h: dh } },
        ]
    }
}

/// O caminho pelo meio de uma borda redonda, igual a toda a volta. Começa em cima, a seguir ao
/// primeiro canto, e vai para a direita.
struct Path {
    round: Round,
    /// Onde começa cada bocado: cima, canto, direita, canto, baixo, canto, esquerda, canto.
    starts: [f32; 8],
    length: f32,
}

impl Path {
    fn new(round: Round) -> Self {
        let [a, b, c, d] = round.corners;
        let bend = |[across, down]: [f32; 2]| TURN / 4.0 * sqrt32((across * across + down * down) / 2.0);
        let (w, h) = (round.right - round.left, round.bottom - round.top);
        let parts = [w - a[0] - b[0], bend(b), h - b[1] - c[1], bend(c), w - c[0] - d[0], bend(d), h - d[1] - a[1], bend(a)];
        let mut length = 0.0;
        let starts = parts.map(|part| {
            length += part.max(0.0);
            length - part.max(0.0)
        });
        Path { round, starts, length }
    }

    /// A que distância do princípio está este ponto, e quanto se afasta do meio.
    fn place(&self, x: f32, y: f32) -> (f32, f32) {
        let (round, [a, b, c, d]) = (&self.round, self.round.corners);
        let (left, right) = (x - round.left, round.right - x);
        let (up, down) = (y - round.top, round.bottom - y);
        // O canto, o centro dele, e o ângulo contado no sentido em que se anda.
        let bend = |at: usize, [across, tall]: [f32; 2], x: f32, y: f32| {
            let (x, y) = (across - x, tall - y);
            let (near_x, near_y) = (x / across, y / tall);
            let part = atan2(near_x.into(), near_y.into()) as f32 / (TURN / 4.0);
            let part = if at % 4 == 3 { 1.0 - part } else { part };
            let next = self.starts.get(at + 1).copied().unwrap_or(self.length);
            let far = sqrt32(near_x * near_x + near_y * near_y).max(1e-3);
            (self.starts[at] + part * (next - self.starts[at]), (1.0 - 1.0 / far) * sqrt32(x * x + y * y))
        };
        if left < a[0] && up < a[1] {
            return bend(7, a, left, up);
        }
        if right < b[0] && up < b[1] {
            return bend(1, b, right, up);
        }
        if right < c[0] && down < c[1] {
            return bend(3, c, right, down);
        }
        if left < d[0] && down < d[1] {
            return bend(5, d, left, down);
        }
        let nearest = left.abs().min(right.abs()).min(up.abs()).min(down.abs());
        if nearest == left.abs() {
            (self.starts[6] + down - d[1], left)
        } else if nearest == up.abs() {
            (left - a[0], up)
        } else if nearest == right.abs() {
            (self.starts[2] + up - b[1], right)
        } else {
            (self.starts[4] + right - c[0], down)
        }
    }
}

impl Painter<'_> {
    /// Pinta uma área da janela, uma linha de cada vez: `row` recebe a altura e os pontos dela.
    pub fn film(&self, area: Area, mut row: impl FnMut(i32, &mut [u32])) {
        let mut y = area.y;
        while area.w > 0 && y < area.y + area.h {
            let count = ROWS.min(area.y + area.h - y);
            let mut dots = vec![0u32; (area.w * count) as usize];
            dots.chunks_mut(area.w as usize).zip(y..).for_each(|(dots, y)| row(y, dots));
            self.window.sprite(area.x, y, area.w, &dots);
            y += count;
        }
    }

    /// Enche uma caixa, com os cantos que tiver.
    pub fn round(&self, round: &Round, color: u32, clip: Area) {
        if let Some(mut press) = self.window.press() {
            return press.fill(round, color);
        }
        let (own, belt) = (round.area(), round.belt());
        if color >> 24 == 0 || own.w <= 0 || own.h <= 0 {
            return;
        }
        if round.is_square() {
            return self.tint((own.x, own.y), (own.w, own.h), color);
        }
        if belt.h > 0 {
            self.tint((belt.x, belt.y), (belt.w, belt.h), color);
        }
        let [_, right, _, left] = round.reach();
        let first = own.x + ceil(left);
        let last = (own.x + own.w - ceil(right)).max(first);
        for (y, h) in [(own.y, belt.y - own.y), (belt.y + belt.h, own.y + own.h - belt.y - belt.h)] {
            if h <= 0 {
                continue;
            }
            if last > first {
                self.tint((first, y), (last - first, h), color);
            }
            for (x, w) in [(own.x, first - own.x), (last, own.x + own.w - last)] {
                let area = Area { x, y, w, h }.meet(clip);
                let mut cover = vec![0u8; area.w.max(0) as usize];
                self.film(area, |y, dots| {
                    round.row(y, area.x, &mut cover);
                    veil_row(dots, &cover, color);
                });
            }
        }
    }

    /// Uma sombra por fora da caixa. Por baixo dela não se pinta, mesmo que ela deixe ver.
    pub fn shadow(&self, own: &Round, shadow: &Shadow, clip: Area) {
        let round = own.grown(shadow.spread).moved(shadow.x, shadow.y);
        let cast = self.page.ready.2.cast(round, shadow.blur / 2.0);
        if self.window.desk().is_some() {
            return self.developed(cast.area, &|| self.shadow(own, shadow, cast.area));
        }
        for area in around(cast.area.meet(clip), own.belt()) {
            let mut cover = vec![0u8; area.w.max(0) as usize];
            let mut other = cover.clone();
            self.film(area, |y, dots| {
                cast.row(y, area.x, &mut cover);
                own.row(y, area.x, &mut other);
                mask_row(&mut cover, &other, true);
                veil_row(dots, &cover, shadow.color);
            });
        }
    }

    /// Uma sombra por dentro: a caixa é um buraco, e vê-se a sombra da beira dele. `own` já não
    /// tem as bordas.
    pub fn sunk(&self, own: &Round, shadow: &Shadow, clip: Area) {
        if self.window.desk().is_some() {
            return self.developed(own.area(), &|| self.sunk(own, shadow, own.area()));
        }
        let hole = own.grown(-shadow.spread).moved(shadow.x, shadow.y);
        let cast = self.page.ready.2.cast(hole, shadow.blur / 2.0);
        let far = if shadow.blur < 0.2 { 0 } else { reach(shadow.blur / 2.0) };
        let light = if hole.is_empty() { Area::default() } else { hole.belt() };
        let light = Area { x: light.x + far, y: light.y + far, w: (light.w - 2 * far).max(0), h: (light.h - 2 * far).max(0) };
        for area in around(own.area().meet(clip), light) {
            let mut cover = vec![0u8; area.w.max(0) as usize];
            let mut other = cover.clone();
            self.film(area, |y, dots| {
                cast.row(y, area.x, &mut other);
                own.row(y, area.x, &mut cover);
                mask_row(&mut cover, &other, true);
                veil_row(dots, &cover, shadow.color);
            });
        }
    }

    /// As sombras de um texto, por baixo dele. `write` escreve-o desta cor, tantos pontos ao lado.
    pub fn glows(&self, shadows: &[Shadow], (x, y, w, h): (i32, i32, i32, i32), clip: Area, write: impl Fn(u32, (i32, i32))) {
        for shadow in shadows.iter().rev().filter(|shadow| shadow.color >> 24 != 0) {
            let away = (floor32(shadow.x + 0.5) as i32, floor32(shadow.y + 0.5) as i32);
            let sigma = (shadow.blur / 2.0).min(40.0);
            // No papel vai sempre como imagem: escrito outra vez, copiava-se a dobrar.
            if sigma < 0.2 && shadow.color >> 24 == 255 && self.window.desk().is_none() {
                write(shadow.color & 0xff_ffff, away);
                continue;
            }
            let far = if sigma < 0.2 { 0 } else { reach(sigma) };
            // As letras podem sair um bocadinho do lugar delas.
            let more = far + h / 3 + 2;
            let seen = Area { x: x + away.0 - more, y: y + away.1 - more, w: w + 2 * more, h: h + 2 * more }.meet(clip);
            let area = Area { x: seen.x - far, y: seen.y - far, w: seen.w + 2 * far, h: seen.h + 2 * far };
            if seen.w <= 0 || seen.h <= 0 {
                continue;
            }
            let Some(ink) = self.window.layer((area.x, area.y), (area.w, area.h), 0, || write(0xffffff, away)) else { return };
            self.window.clip(clip.x, clip.y, clip.w, clip.h);
            let mut cover: Vec<u8> = ink.iter().map(|dot| *dot as u8).collect();
            if far > 0 {
                cover = blurred(&cover, area.w as usize, sigma);
            }
            self.film(seen, |y, dots| {
                let start = ((y - area.y) * area.w + seen.x - area.x) as usize;
                veil_row(dots, &cover[start..start + seen.w as usize], shadow.color);
            });
        }
    }

    /// Uma linha à volta da caixa, por fora dela.
    pub fn outline(&self, own: &Round, outline: &Outline, clip: Area) {
        let width = (floor32(outline.width + 0.5) as i32).max(1);
        let round = own.grown(floor32(outline.away + 0.5) + width as f32);
        self.frame(&Frame::even(round, width, outline.color.unwrap_or(0), outline.line), clip);
    }

    /// Uma borda. Os cantos pintam-se ponto a ponto, e o que é a direito de uma vez.
    pub fn frame(&self, frame: &Frame, clip: Area) {
        if !(0..4).any(|side| frame.is_seen(side)) {
            return;
        }
        let own = frame.own.area();
        if let Some(mut press) = self.window.press() {
            if frame.is_even() && frame.lines[0] == Stroke::Solid {
                return press.ring(&frame.own, &frame.own.inside(frame.sides.map(|side| side as f32)), frame.colors[0]);
            }
            drop(press);
            return self.developed(own, &|| self.frame(frame, own));
        }
        let path = (frame.is_even() && !frame.own.is_square() && matches!(frame.lines[0], Stroke::Dashed | Stroke::Dotted)).then(|| Path::new(frame.own.inside([frame.sides[0] as f32 / 2.0; 4])));
        let round_dash = path.as_ref().map(|path| Dash::new(frame.lines[0], frame.sides[0] as f32, path.length, true));
        let dashes = [own.w, own.h, own.w, own.h].map(|length| length as f32);
        let dashes = [0, 1, 2, 3].map(|side| Dash::new(frame.lines[side], frame.sides[side] as f32, dashes[side], false));
        // Quanto se vê de um traço partido neste ponto, que é deste lado.
        let broken = |side: usize, x: f32, y: f32| {
            let width = frame.sides[side] as f32;
            if let (Some(path), Some(dash)) = (&path, &round_dash) {
                let (along, away) = path.place(x, y);
                return dash.part(along, away, width);
            }
            let (along, deep) = match side {
                0 => (x - frame.own.left, y - frame.own.top),
                1 => (y - frame.own.top, frame.own.right - x),
                2 => (x - frame.own.left, frame.own.bottom - y),
                _ => (y - frame.own.top, x - frame.own.left),
            };
            let along = if dashes[side].is_dots { along - width / 2.0 } else { along };
            dashes[side].part(along, deep - width / 2.0, width)
        };
        let tiles = frame.tiles();
        for tile in &tiles {
            self.corner(frame, tile, &broken, clip);
        }
        let [a, b, c, d] = tiles.map(|tile| tile.area);
        let (right, bottom) = (own.x + own.w, own.y + own.h);
        let sides = frame.sides;
        let straight = [
            Area { x: a.x + a.w, y: own.y, w: own.w - a.w - b.w, h: sides[0] },
            Area { x: right - sides[1], y: b.y + b.h, w: sides[1], h: own.h - b.h - c.h },
            Area { x: d.x + d.w, y: bottom - sides[2], w: own.w - c.w - d.w, h: sides[2] },
            Area { x: own.x, y: a.y + a.h, w: sides[3], h: own.h - a.h - d.h },
        ];
        for (side, area) in straight.into_iter().enumerate() {
            if !frame.is_seen(side) || area.w <= 0 || area.h <= 0 {
                continue;
            }
            let color = frame.colors[side];
            // Uma parte da grossura, a contar de fora.
            let strip = |from: i32, to: i32| match side {
                0 => Area { y: area.y + from, h: to - from, ..area },
                1 => Area { x: area.x + area.w - to, w: to - from, ..area },
                2 => Area { y: area.y + area.h - to, h: to - from, ..area },
                _ => Area { x: area.x + from, w: to - from, ..area },
            };
            let paint = |area: Area, color: u32| if area.w > 0 && area.h > 0 { self.tint((area.x, area.y), (area.w, area.h), color) };
            let (whole, line) = (sides[side], frame.lines[side]);
            match line {
                Stroke::Double if whole >= 3 => {
                    let third = (whole + 1) / 3;
                    paint(strip(0, third), color);
                    paint(strip(whole - third, whole), color);
                }
                Stroke::Groove | Stroke::Ridge => {
                    let half = (whole + 1) / 2;
                    paint(strip(0, half), lit(color, side, line == Stroke::Groove));
                    paint(strip(half, whole), lit(color, side, line == Stroke::Ridge));
                }
                Stroke::Dashed | Stroke::Dotted => self.film(area.meet(clip), |y, dots| {
                    let x = area.meet(clip).x;
                    for (dot, x) in dots.iter_mut().zip(x..) {
                        let part = broken(side, x as f32 + 0.5, y as f32 + 0.5);
                        *dot = ((color >> 24) as f32 * part + 0.5) as u32 * (1 << 24) | color & 0xff_ffff;
                    }
                }),
                Stroke::Inset | Stroke::Outset => paint(area, lit(color, side, line == Stroke::Inset)),
                _ => paint(area, color),
            }
        }
    }

    fn corner(&self, frame: &Frame, tile: &Tile, broken: &impl Fn(usize, f32, f32) -> f32, clip: Area) {
        let (upright, flat) = tile.sides;
        let area = tile.area.meet(clip);
        if area.w <= 0 || area.h <= 0 || !frame.is_seen(upright) && !frame.is_seen(flat) {
            return;
        }
        let inside = |part: &dyn Fn(i32) -> i32| frame.own.inside(frame.sides.map(|side| part(side) as f32));
        let is_line = |line: Stroke| frame.lines[upright] == line || frame.lines[flat] == line;
        // As beiras de cada bocado, de fora para dentro.
        let outer = frame.own;
        let inner = inside(&|side| side);
        let thirds = is_line(Stroke::Double).then(|| (inside(&|side| (side + 1) / 3), inside(&|side| side - (side + 1) / 3)));
        let half = (is_line(Stroke::Groove) || is_line(Stroke::Ridge)).then(|| inside(&|side| (side + 1) / 2));
        let width = area.w as usize;
        let mut covers = [(); 5].map(|()| vec![0u8; width]);
        let (across, down) = (frame.sides[upright] as f32, frame.sides[flat] as f32);
        let long = sqrt32(across * across + down * down).max(1e-3);
        let is_same = (frame.colors[upright], frame.lines[upright]) == (frame.colors[flat], frame.lines[flat]) && across > 0.0 && down > 0.0;
        let is_simple = is_same && frame.lines[flat] == Stroke::Solid;
        let is_right = tile.corner == 1 || tile.corner == 2;
        let is_low = tile.corner >= 2;
        self.film(area, |y, dots| {
            outer.row(y, area.x, &mut covers[0]);
            inner.row(y, area.x, &mut covers[1]);
            if is_simple {
                let (outer, inner) = covers.split_at_mut(1);
                outer[0].iter_mut().zip(&inner[0]).for_each(|(outer, inner)| *outer = outer.saturating_sub(*inner));
                return veil_row(dots, &covers[0], frame.colors[flat]);
            }
            if let Some((one, two)) = &thirds {
                one.row(y, area.x, &mut covers[2]);
                two.row(y, area.x, &mut covers[3]);
            }
            if let Some(half) = &half {
                half.row(y, area.x, &mut covers[4]);
            }
            for (at, dot) in dots.iter_mut().enumerate() {
                let [outer, inner, one, two, half] = [0, 1, 2, 3, 4].map(|which| f32::from(covers[which][at]) / 255.0);
                let (x, y) = ((area.x + at as i32) as f32 + 0.5, y as f32 + 0.5);
                if outer <= 0.0 && frame.lines[flat] != Stroke::Dotted && frame.lines[upright] != Stroke::Dotted {
                    continue;
                }
                // Quanto deste ponto é do lado de cima ou de baixo: a divisão é a diagonal.
                let deep_x = if is_right { frame.own.right - x } else { x - frame.own.left };
                let deep_y = if is_low { frame.own.bottom - y } else { y - frame.own.top };
                let share = match (across > 0.0, down > 0.0) {
                    (true, true) if !is_same || broken_line(frame.lines[flat]) => (0.5 - (deep_y * across - deep_x * down) / long).clamp(0.0, 1.0),
                    (true, true) => if deep_y * across < deep_x * down { 1.0 } else { 0.0 },
                    (_, down) => if down { 1.0 } else { 0.0 },
                };
                // A cor vai já multiplicada pelo que tapa, para se poderem juntar.
                let (mut sum, mut alpha) = ([0.0f32; 3], 0.0f32);
                let mut add = |part: f32, color: u32| {
                    let part = part.max(0.0) * (color >> 24) as f32 / 255.0;
                    alpha += part;
                    sum.iter_mut().zip([16, 8, 0]).for_each(|(sum, shift)| *sum += part * (color >> shift & 255) as f32);
                };
                for (side, share) in [(flat, share), (upright, 1.0 - share)] {
                    if share <= 0.0 || !frame.is_seen(side) {
                        continue;
                    }
                    let (color, line) = (frame.colors[side], frame.lines[side]);
                    match line {
                        Stroke::Double if frame.sides[side] >= 3 => add(share * (outer - one + two - inner), color),
                        Stroke::Groove | Stroke::Ridge => {
                            add(share * (outer - half), lit(color, side, line == Stroke::Groove));
                            add(share * (half - inner), lit(color, side, line == Stroke::Ridge));
                        }
                        Stroke::Dotted if frame.sides[side] > 3 => add(share * broken(side, x, y), color),
                        Stroke::Dashed | Stroke::Dotted => add(share * (outer - inner) * broken(side, x, y), color),
                        Stroke::Inset | Stroke::Outset => add(share * (outer - inner), lit(color, side, line == Stroke::Inset)),
                        _ => add(share * (outer - inner), color),
                    }
                }
                if alpha > 0.0 {
                    let one = |sum: f32| (sum / alpha + 0.5).min(255.0) as u32;
                    *dot = ((alpha.min(1.0) * 255.0 + 0.5) as u32) << 24 | one(sum[0]) << 16 | one(sum[1]) << 8 | one(sum[2]);
                }
            }
        });
    }
}

fn broken_line(line: Stroke) -> bool {
    matches!(line, Stroke::Dashed | Stroke::Dotted)
}
