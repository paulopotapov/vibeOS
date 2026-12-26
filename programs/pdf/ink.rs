//! Onde se pinta uma página: enche formas com as pontas lisas e junta cores, talvez meio
//! transparentes. As partes que passam por todos os pontos estão em Assembly (`ink.s`).

use alloc::rc::Rc;
use alloc::vec::Vec;

use crate::maths::floor32;
use crate::shapes::{Lines, Matrix};

/// Um retângulo: esquerda, cima, direita, baixo.
pub type Area = (i32, i32, i32, i32);

/// Quanto vale um ponto todo tapado, enquanto se fazem as contas.
const WHOLE: f32 = 65536.0;

pub fn meet(a: Area, b: Area) -> Area {
    (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3))
}

pub fn is_empty(area: Area) -> bool {
    area.0 >= area.2 || area.1 >= area.3
}

/// `a × b`, com 255 a valer um.
pub fn part(a: u32, b: u32) -> u32 {
    let whole = a * b;
    whole + (whole + 128 >> 8) + 128 >> 8
}

/// Multiplica uma cor toda, transparência incluída.
pub fn thinned(color: u32, by: u32) -> u32 {
    [24, 16, 8, 0].into_iter().fold(0, |out, shift| out | part(color >> shift & 255, by) << shift)
}

/// Uma cor em que o vermelho, o verde e o azul já contam com a transparência.
pub fn soaked(color: u32) -> u32 {
    let alpha = color >> 24;
    color & 0xff00_0000 | thinned(color & 0xff_ffff, alpha) & 0xff_ffff
}

pub fn dried(color: u32) -> u32 {
    match color >> 24 {
        0 => 0,
        255 => color,
        alpha => [16, 8, 0].into_iter().fold(alpha << 24, |out, shift| out | (((color >> shift & 255) * 255 + alpha / 2) / alpha).min(255) << shift),
    }
}

/// `top` por cima de `under`.
pub fn over(under: u32, top: u32) -> u32 {
    thinned(under, 255 - (top >> 24)) + top
}

mod slow {
    #![cfg_attr(target_os = "none", allow(dead_code))]
    use super::{over, part, thinned};

    /// Passa das diferenças entre pontos seguidos para quanto se tapa cada um.
    pub fn rows(cells: &[i32], out: &mut [u8], is_even_odd: bool) {
        let mut sum = 0i32;
        for (cell, out) in cells.iter().zip(out) {
            sum = sum.wrapping_add(*cell);
            let all = sum.unsigned_abs();
            let all = if is_even_odd { (all & 0x1ffff).min(0x20000 - (all & 0x1ffff)) } else { all.min(0x10000) };
            *out = (all * 255 + 0x8000 >> 16) as u8;
        }
    }

    pub fn blend(dots: &mut [u32], cover: &[u8], color: u32) {
        for (dot, cover) in dots.iter_mut().zip(cover) {
            *dot = over(*dot, thinned(color, u32::from(*cover)));
        }
    }

    pub fn lay(dots: &mut [u32], cover: &[u8], colors: &[u32]) {
        for ((dot, cover), color) in dots.iter_mut().zip(cover).zip(colors) {
            *dot = over(*dot, thinned(*color, u32::from(*cover)));
        }
    }

    pub fn meet(cover: &mut [u8], other: &[u8]) {
        for (cover, other) in cover.iter_mut().zip(other) {
            *cover = part(u32::from(*cover), u32::from(*other)) as u8;
        }
    }
}

#[cfg(target_os = "none")]
mod fast {
    core::arch::global_asm!(include_str!("ink.s"), options(raw));

    unsafe extern "C" {
        fn ink_rows(cells: *const i32, out: *mut u8, count: usize, is_even_odd: usize);
        fn ink_blend(dots: *mut u32, cover: *const u8, count: usize, color: u32);
        fn ink_lay(dots: *mut u32, cover: *const u8, count: usize, colors: *const u32);
        fn ink_meet(cover: *mut u8, other: *const u8, count: usize);
    }

    pub fn rows(cells: &[i32], out: &mut [u8], is_even_odd: bool) {
        unsafe { ink_rows(cells.as_ptr(), out.as_mut_ptr(), cells.len().min(out.len()), is_even_odd.into()) }
    }

    pub fn blend(dots: &mut [u32], cover: &[u8], color: u32) {
        unsafe { ink_blend(dots.as_mut_ptr(), cover.as_ptr(), dots.len().min(cover.len()), color) }
    }

    pub fn lay(dots: &mut [u32], cover: &[u8], colors: &[u32]) {
        unsafe { ink_lay(dots.as_mut_ptr(), cover.as_ptr(), dots.len().min(cover.len()).min(colors.len()), colors.as_ptr()) }
    }

    pub fn meet(cover: &mut [u8], other: &[u8]) {
        unsafe { ink_meet(cover.as_mut_ptr(), other.as_ptr(), cover.len().min(other.len())) }
    }
}

#[cfg(target_os = "none")]
use fast as quick;
#[cfg(not(target_os = "none"))]
use slow as quick;

/// Quanto se tapa de cada ponto de uma área.
#[derive(Clone, Default)]
pub struct Cover {
    pub area: Area,
    pub ink: Vec<u8>,
}

impl Cover {
    pub fn width(&self) -> usize {
        (self.area.2 - self.area.0).max(0) as usize
    }

    /// Tudo tapado.
    pub fn full(area: Area) -> Cover {
        if is_empty(area) {
            return Cover::default();
        }
        Cover { area, ink: alloc::vec![255; ((area.2 - area.0) * (area.3 - area.1)) as usize] }
    }

    /// O que uma forma tapa, dentro destes limites.
    pub fn of(lines: &Lines, is_even_odd: bool, limits: Area) -> Option<Cover> {
        let ((left, top), (right, low)) = lines.bounds()?;
        let whole = |value: f32| floor32(value.clamp(-1.0e6, 1.0e6)) as i32;
        let area = meet((whole(left), whole(top), whole(right) + 1, whole(low) + 1), limits);
        if is_empty(area) {
            return None;
        }
        let (width, height) = ((area.2 - area.0) as usize, (area.3 - area.1) as usize);
        // Mais uma casa por linha, para o que sai pela direita.
        let line = width + 2;
        let mut cells = Vec::new();
        cells.try_reserve_exact(line * height).ok()?;
        cells.resize(line * height, 0i32);
        let (x, y) = (area.0 as f32, area.1 as f32);
        for (points, _) in &lines.0 {
            for at in 0..points.len() {
                let (p, q) = (points[at], points[(at + 1) % points.len()]);
                edge(&mut cells, line, width as f32, height as f32, (p.0 - x, p.1 - y), (q.0 - x, q.1 - y));
            }
        }
        let mut ink = Vec::new();
        ink.try_reserve_exact(width * height).ok()?;
        ink.resize(width * height, 0);
        for (cells, out) in cells.chunks_exact(line).zip(ink.chunks_exact_mut(width)) {
            quick::rows(&cells[..width], out, is_even_odd);
        }
        Some(Cover { area, ink })
    }

    /// A linha `y`, de `from` a `to`. Tem de estar dentro da área.
    pub fn row(&self, y: i32, from: i32, to: i32) -> &[u8] {
        let start = (y - self.area.1) as usize * self.width();
        &self.ink[start + (from - self.area.0) as usize..start + (to - self.area.0) as usize]
    }

    /// Fica só o que está nas duas.
    pub fn met(&self, other: &Cover) -> Cover {
        let area = meet(self.area, other.area);
        if is_empty(area) {
            return Cover::default();
        }
        let mut ink = Vec::with_capacity(((area.2 - area.0) * (area.3 - area.1)) as usize);
        for y in area.1..area.3 {
            let start = ink.len();
            ink.extend_from_slice(self.row(y, area.0, area.2));
            quick::meet(&mut ink[start..], other.row(y, area.0, area.2));
        }
        Cover { area, ink }
    }
}

/// Junta um lado da forma: em cada linha, quanto muda o que está tapado daí para a direita.
fn edge(cells: &mut [i32], line: usize, width: f32, height: f32, p: (f32, f32), q: (f32, f32)) {
    if p.1 == q.1 {
        return;
    }
    let (way, p, q) = if p.1 < q.1 { (1.0, p, q) } else { (-1.0, q, p) };
    let slope = (q.0 - p.0) / (q.1 - p.1);
    let (from, to) = (p.1.max(0.0), q.1.min(height));
    if from >= to {
        return;
    }
    let mut x = p.0 + (from - p.1) * slope;
    let mut y = from;
    let mut row = from as usize;
    while y < to {
        let next = ((row + 1) as f32).min(to);
        let tall = next - y;
        let after = x + slope * tall;
        let (low, high) = if x < after { (x, after) } else { (after, x) };
        let (low, high) = (low.clamp(0.0, width), high.clamp(0.0, width));
        let cells = &mut cells[row * line..(row + 1) * line];
        let whole = (way * tall * WHOLE) as i32;
        let first = low as usize;
        let last = high as usize;
        if first == last {
            // Cabe num ponto só: a parte à esquerda dele fica para o seguinte.
            let rest = (((low + high) / 2.0 - first as f32) * whole as f32) as i32;
            cells[first] += whole - rest;
            cells[first + 1] += rest;
        } else {
            // Atravessa vários: o que fica tapado cresce como uma rampa.
            let each = whole as f32 / (high - low);
            let mut given = 0;
            let mut covered = 0.0;
            for at in first..=last {
                let end = ((at + 1) as f32).min(high);
                let start = (at as f32).max(low);
                // A parte da altura que passa por este ponto, e quanto dele tapa.
                let mine = (end - start) * each;
                let filled = covered + mine * ((at + 1) as f32 - (start + end) / 2.0);
                let filled = filled as i32;
                cells[at] += filled - given;
                given = filled;
                covered += mine;
            }
            cells[last + 1] += whole - given;
        }
        (x, y) = (after, next);
        row += 1;
    }
}

/// Até onde se pode pintar: um retângulo e, se for preciso, uma forma.
#[derive(Clone)]
pub struct Clip {
    pub area: Area,
    pub mask: Option<Rc<Cover>>,
}

impl Clip {
    pub fn met(&self, lines: &Lines, is_even_odd: bool) -> Clip {
        if let Some(area) = straight(lines) {
            return Clip { area: meet(self.area, area), mask: self.mask.clone() };
        }
        let Some(mut cover) = Cover::of(lines, is_even_odd, self.area) else { return Clip { area: (0, 0, 0, 0), mask: None } };
        if let Some(mask) = &self.mask {
            cover = cover.met(mask);
        }
        Clip { area: meet(self.area, cover.area), mask: Some(Rc::new(cover)) }
    }
}

/// O retângulo que esta forma é, se for um bem direito, com os lados no ponto mais próximo.
fn straight(lines: &Lines) -> Option<Area> {
    let mut full = lines.0.iter().filter(|(points, _)| points.len() > 1);
    let (points, _) = full.next().filter(|(points, _)| points.len() == 4 || points.len() == 5 && points[0] == points[4])?;
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    let is_square = |shift: usize| {
        (0..4).all(|at| {
            let (p, q) = (points[at], points[(at + 1) % 4]);
            if (at + shift) % 2 == 0 { near(p.1, q.1) } else { near(p.0, q.0) }
        })
    };
    if full.next().is_some() || !is_square(0) && !is_square(1) {
        return None;
    }
    let (a, b) = (points[0], points[2]);
    let round = |value: f32| floor32(value.clamp(-1.0e6, 1.0e6) + 0.5) as i32;
    let (left, top, right, low) = (round(a.0.min(b.0)), round(a.1.min(b.1)), round(a.0.max(b.0)), round(a.1.max(b.1)));
    // Um risco muito fino não desaparece.
    Some((left, top, right.max(left + 1), low.max(top + 1)))
}

/// Como uma cor se junta com a que já lá está.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Dodge,
    Burn,
    Hard,
    Soft,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl Mode {
    pub fn named(name: &str) -> Option<Mode> {
        Some(match name {
            "Normal" | "Compatible" => Mode::Normal,
            "Multiply" => Mode::Multiply,
            "Screen" => Mode::Screen,
            "Overlay" => Mode::Overlay,
            "Darken" => Mode::Darken,
            "Lighten" => Mode::Lighten,
            "ColorDodge" => Mode::Dodge,
            "ColorBurn" => Mode::Burn,
            "HardLight" => Mode::Hard,
            "SoftLight" => Mode::Soft,
            "Difference" => Mode::Difference,
            "Exclusion" => Mode::Exclusion,
            "Hue" => Mode::Hue,
            "Saturation" => Mode::Saturation,
            "Color" => Mode::Color,
            "Luminosity" => Mode::Luminosity,
            _ => return None,
        })
    }

    /// Junta `top` a `under`, as duas já com a transparência nas contas.
    fn mix(self, under: u32, top: u32) -> u32 {
        let (a, b) = (top >> 24, under >> 24);
        if a == 0 || b == 0 {
            return over(under, top);
        }
        let split = |color: u32| [16, 8, 0].map(|shift| (dried(color) >> shift & 255) as f32 / 255.0);
        let (s, d) = (split(top), split(under));
        let light = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
        let spread = |c: [f32; 3]| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
        let with_light = |c: [f32; 3], wanted: f32| {
            let by = wanted - light(c);
            let c = c.map(|value| value + by);
            let (low, high) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
            c.map(|value| match () {
                _ if low < 0.0 => wanted + (value - wanted) * wanted / (wanted - low),
                _ if high > 1.0 => wanted + (value - wanted) * (1.0 - wanted) / (high - wanted),
                _ => value,
            })
        };
        let with_spread = |c: [f32; 3], wanted: f32| {
            let (low, all) = (c[0].min(c[1]).min(c[2]), spread(c));
            c.map(|value| if all > 0.0 { (value - low) * wanted / all } else { 0.0 })
        };
        let mixed: [f32; 3] = match self {
            Mode::Hue => with_light(with_spread(s, spread(d)), light(d)),
            Mode::Saturation => with_light(with_spread(d, spread(s)), light(d)),
            Mode::Color => with_light(s, light(d)),
            Mode::Luminosity => with_light(d, light(s)),
            _ => core::array::from_fn(|at| self.each(d[at], s[at])),
        };
        // Onde não havia nada por baixo, fica a cor como é.
        let (alpha, below) = (a as f32 / 255.0, b as f32 / 255.0);
        let mut out = part(b, 255 - a) + a << 24;
        for (at, shift) in [16, 8, 0].into_iter().enumerate() {
            let value = (1.0 - alpha) * below * d[at] + alpha * ((1.0 - below) * s[at] + below * mixed[at]);
            out |= ((value.clamp(0.0, 1.0) * 255.0 + 0.5) as u32).min(out >> 24) << shift;
        }
        out
    }

    fn each(self, d: f32, s: f32) -> f32 {
        let hard = |d: f32, s: f32| if s <= 0.5 { 2.0 * d * s } else { d + (2.0 * s - 1.0) - d * (2.0 * s - 1.0) };
        match self {
            Mode::Multiply => d * s,
            Mode::Screen => d + s - d * s,
            Mode::Overlay => hard(s, d),
            Mode::Hard => hard(d, s),
            Mode::Darken => d.min(s),
            Mode::Lighten => d.max(s),
            Mode::Dodge => if d == 0.0 { 0.0 } else if s >= 1.0 { 1.0 } else { (d / (1.0 - s)).min(1.0) },
            Mode::Burn => if d >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - d) / s).min(1.0) },
            Mode::Soft => {
                if s <= 0.5 {
                    d - (1.0 - 2.0 * s) * d * (1.0 - d)
                } else {
                    let root = if d <= 0.25 { ((16.0 * d - 12.0) * d + 4.0) * d } else { crate::maths::sqrt32(d) };
                    d + (2.0 * s - 1.0) * (root - d)
                }
            }
            Mode::Difference => (d - s).abs(),
            Mode::Exclusion => d + s - 2.0 * d * s,
            _ => s,
        }
    }
}

/// Com que se pinta: uma cor só, ou uma para cada ponto, dada linha a linha.
pub enum Dye<'a> {
    /// Já com a transparência nas contas.
    Plain(u32),
    /// Enche a linha que começa em `(x, y)`.
    Row(&'a dyn Fn(i32, i32, &mut [u32])),
}

/// O papel: um bocado da página, ou uma folha à parte.
pub struct Paper {
    pub area: Area,
    pub dots: Vec<u32>,
}

impl Paper {
    pub fn new(area: Area, color: u32) -> Option<Paper> {
        let count = ((area.2 - area.0).max(0) as usize).checked_mul((area.3 - area.1).max(0) as usize)?;
        let mut dots = Vec::new();
        dots.try_reserve_exact(count).ok()?;
        dots.resize(count, color);
        Some(Paper { area, dots })
    }

    pub fn width(&self) -> usize {
        (self.area.2 - self.area.0).max(0) as usize
    }

    pub fn row(&self, y: i32, from: i32, to: i32) -> &[u32] {
        let start = (y - self.area.1) as usize * self.width();
        &self.dots[start + (from - self.area.0) as usize..start + (to - self.area.0) as usize]
    }

    /// Pinta o que `cover` tapa, com o canto dele deslocado de `by`, dentro de `clip`.
    pub fn paint(&mut self, cover: &Cover, by: (i32, i32), clip: &Clip, soft: Option<&Cover>, dye: &Dye, mode: Mode) {
        let own = (cover.area.0 + by.0, cover.area.1 + by.1, cover.area.2 + by.0, cover.area.3 + by.1);
        let mut area = meet(meet(own, clip.area), self.area);
        let masks = [clip.mask.as_deref(), soft];
        for mask in masks.into_iter().flatten() {
            area = meet(area, mask.area);
        }
        if is_empty(area) {
            return;
        }
        let width = self.width();
        let count = (area.2 - area.0) as usize;
        let (mut ink, mut colors) = (Vec::new(), Vec::new());
        for y in area.1..area.3 {
            let mut row = cover.row(y - by.1, area.0 - by.0, area.2 - by.0);
            if masks.iter().any(Option::is_some) {
                ink.clear();
                ink.extend_from_slice(row);
                masks.into_iter().flatten().for_each(|mask| quick::meet(&mut ink, mask.row(y, area.0, area.2)));
                row = &ink;
            }
            let start = (y - self.area.1) as usize * width + (area.0 - self.area.0) as usize;
            let dots = &mut self.dots[start..start + count];
            match (dye, mode) {
                (Dye::Plain(color), Mode::Normal) => quick::blend(dots, row, *color),
                (Dye::Plain(color), _) => dots.iter_mut().zip(row).filter(|(_, ink)| **ink > 0).for_each(|(dot, ink)| *dot = mode.mix(*dot, thinned(*color, (*ink).into()))),
                (Dye::Row(fill), _) => {
                    // Só se pede a parte onde há tinta.
                    let Some(first) = row.iter().position(|ink| *ink > 0) else { continue };
                    let last = row.iter().rposition(|ink| *ink > 0).unwrap_or(first) + 1;
                    colors.clear();
                    colors.resize(last - first, 0);
                    fill(area.0 + first as i32, y, &mut colors);
                    if mode == Mode::Normal {
                        quick::lay(&mut dots[first..last], &row[first..last], &colors);
                    } else {
                        for ((dot, ink), color) in dots[first..last].iter_mut().zip(&row[first..last]).zip(&colors) {
                            *dot = mode.mix(*dot, thinned(*color, (*ink).into()));
                        }
                    }
                }
            }
        }
    }
}

/// O retângulo de pontos à volta de um quadrado de lado um levado por esta conta.
pub fn around(matrix: &Matrix, [left, low, right, top]: [f32; 4]) -> Area {
    let corners = [(left, low), (right, low), (left, top), (right, top)].map(|corner| matrix.at(corner));
    let edge = |pick: fn(&(f32, f32)) -> f32, more: bool| {
        let values = corners.iter().map(pick);
        let value = if more { values.fold(f32::MIN, f32::max) } else { values.fold(f32::MAX, f32::min) };
        value.clamp(-1.0e6, 1.0e6)
    };
    (floor32(edge(|p| p.0, false)) as i32, floor32(edge(|p| p.1, false)) as i32, -floor32(-edge(|p| p.0, true)) as i32, -floor32(-edge(|p| p.1, true)) as i32)
}
