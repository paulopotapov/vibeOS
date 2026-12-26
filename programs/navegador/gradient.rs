//! Pinta os degradês, uma linha de cada vez. As contas de cada ponto estão em Assembly, em
//! `gradient.s`.

use alloc::vec::Vec;

use super::css::gradient::{Ready, Way};

/// O que há entre duas cores seguidas. É assim que `tint_row` a espera na memória.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    from: f32,
    to: f32,
    /// Onde a cor é `color`.
    zero: f32,
    /// As cores estão já apagadas pelo A delas.
    is_dim: u32,
    /// Azul, verde, vermelho e quanto tapa, de 0 a 255.
    color: [f32; 4],
    slope: [f32; 4],
}

/// Um degradê pronto a pintar, para uma caixa de um tamanho certo.
pub struct Brush {
    way: Way,
    bands: Vec<Band>,
    /// Onde começa e quanto mede, se recomeçar.
    loops: Option<(f32, f32)>,
    /// Não deixa ver nada do que está por trás.
    pub is_solid: bool,
}

impl Brush {
    /// `alpha` é quanto se vê do degradê todo, de 0 a 1.
    pub fn new(ready: Ready, alpha: f32) -> Brush {
        let stops: Vec<(f32, [f32; 4])> = ready.stops.iter().map(|(at, [red, green, blue, own])| (*at, [blue * 255.0, green * 255.0, red * 255.0, own * alpha * 255.0])).collect();
        let is_solid = stops.iter().all(|(_, color)| color[3] >= 254.99);
        let flat = |from: f32, to: f32, color: [f32; 4]| Band { from, to, zero: 0.0, is_dim: 0, color, slope: [0.0; 4] };
        let (Some(first), Some(last)) = (stops.first().copied(), stops.last().copied()) else {
            return Brush { way: ready.way, bands: Vec::from([flat(f32::NEG_INFINITY, f32::INFINITY, [0.0; 4])]), loops: None, is_solid: false };
        };
        let loops = (first.0, last.0 - first.0);
        // As voltas mais pequenas do que um ponto não se distinguem.
        let is_tiny = loops.1 < 1e-5;
        let mut bands = Vec::new();
        if ready.repeats && is_tiny {
            bands.push(flat(f32::NEG_INFINITY, f32::INFINITY, last.1));
            return Brush { way: ready.way, bands, loops: None, is_solid };
        }
        bands.push(flat(f32::NEG_INFINITY, first.0, first.1));
        for pair in stops.windows(2) {
            let ((from, mut a), (to, mut b)) = (pair[0], pair[1]);
            if to <= from {
                continue;
            }
            // Uma cor que não se vê não suja a outra.
            if a[3] <= 0.0 {
                a = [b[0], b[1], b[2], 0.0];
            } else if b[3] <= 0.0 {
                b = [a[0], a[1], a[2], 0.0];
            }
            let is_dim = a[3] != b[3] && a[..3] != b[..3];
            if is_dim {
                for color in [&mut a, &mut b] {
                    let part = color[3] / 255.0;
                    color[..3].iter_mut().for_each(|value| *value *= part);
                }
            }
            let slope = [0, 1, 2, 3].map(|at| (b[at] - a[at]) / (to - from));
            bands.push(Band { from, to, zero: from, is_dim: is_dim.into(), color: a, slope });
        }
        bands.push(flat(last.0, f32::INFINITY, last.1));
        Brush { way: ready.way, bands, loops: ready.repeats.then_some(loops), is_solid }
    }

    /// Todas as linhas são iguais.
    pub fn is_upright(&self) -> bool {
        matches!(self.way, Way::Line { down: 0.0, .. })
    }

    /// Pinta um bocado da linha `y`, a começar em `x`. `places` é só para não pedir memória em
    /// cada linha.
    pub fn row(&self, (x, y): (i32, i32), dots: &mut [u32], places: &mut Vec<f32>) {
        // Uma cor vale o que vale no meio do ponto.
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let is_even = matches!(self.way, Way::Line { across: 0.0, .. });
        let count = if is_even { 1 } else { dots.len() };
        places.clear();
        places.resize(count.next_multiple_of(4), 0.0);
        match self.way {
            Way::Line { start, across, down } => line_row(places, start + x * across + y * down, across),
            Way::Ring { center, across, down } => {
                let away = (y - center.1) * down;
                ring_row(places, (x - center.0) * across, across, away * away);
            }
            Way::Turn { center, from } => turn_row(places, x - center.0, y - center.1, from),
        }
        if let Some((first, long)) = self.loops {
            wrap_row(places, first, long);
        }
        let mut done = 0;
        while done < count {
            let place = places[done];
            let after = self.bands.partition_point(|band| band.to <= place).min(self.bands.len() - 1);
            let left = tint_row(&mut dots[done..count], &places[done..count], &self.bands[after]);
            // Só um número que não é número nenhum é que não está em nenhuma faixa.
            done = if count - left == done { done + 1 } else { count - left };
        }
        if is_even {
            let color = dots[0];
            dots.fill(color);
        }
    }
}

#[cfg(target_os = "none")]
pub use fast::*;
#[cfg(not(target_os = "none"))]
pub use slow::*;

#[cfg(target_os = "none")]
mod fast {
    use super::Band;

    core::arch::global_asm!(include_str!("gradient.s"), options(raw));

    mod raw {
        use super::Band;

        unsafe extern "C" {
            pub fn line_row(places: *mut f32, count: usize, start: f32, step: f32);
            pub fn ring_row(places: *mut f32, count: usize, start: f32, step: f32, rest: f32);
            pub fn turn_row(places: *mut f32, count: usize, x: f32, y: f32, from: f32);
            pub fn wrap_row(places: *mut f32, count: usize, first: f32, long: f32);
            pub fn tint_row(dots: *mut u32, places: *const f32, count: usize, band: *const Band) -> usize;
        }
    }

    // As primeiras quatro escrevem de quatro em quatro, e param quando já não falta nenhum.
    pub fn line_row(places: &mut [f32], start: f32, step: f32) {
        assert!(!places.is_empty() && places.len() % 4 == 0);
        unsafe { raw::line_row(places.as_mut_ptr(), places.len(), start, step) };
    }

    pub fn ring_row(places: &mut [f32], start: f32, step: f32, rest: f32) {
        assert!(!places.is_empty() && places.len() % 4 == 0);
        unsafe { raw::ring_row(places.as_mut_ptr(), places.len(), start, step, rest) };
    }

    pub fn turn_row(places: &mut [f32], x: f32, y: f32, from: f32) {
        assert!(!places.is_empty() && places.len() % 4 == 0);
        unsafe { raw::turn_row(places.as_mut_ptr(), places.len(), x, y, from) };
    }

    pub fn wrap_row(places: &mut [f32], first: f32, long: f32) {
        assert!(!places.is_empty() && places.len() % 4 == 0);
        unsafe { raw::wrap_row(places.as_mut_ptr(), places.len(), first, long) };
    }

    pub fn tint_row(dots: &mut [u32], places: &[f32], band: &Band) -> usize {
        unsafe { raw::tint_row(dots.as_mut_ptr(), places.as_ptr(), dots.len().min(places.len()), band) }
    }
}

/// O mesmo que `gradient.s`, para os testes que correm noutros computadores.
#[cfg(not(target_os = "none"))]
mod slow {
    use super::super::maths::{floor32, sqrt32};
    use super::Band;

    pub fn line_row(places: &mut [f32], start: f32, step: f32) {
        places.iter_mut().enumerate().for_each(|(at, place)| *place = start + at as f32 * step);
    }

    pub fn ring_row(places: &mut [f32], start: f32, step: f32, rest: f32) {
        line_row(places, start, step);
        places.iter_mut().for_each(|place| *place = sqrt32(rest + *place * *place));
    }

    pub fn turn_row(places: &mut [f32], x: f32, y: f32, from: f32) {
        for (at, place) in places.iter_mut().enumerate() {
            let (side, up) = (x + at as f32, -y);
            let (least, most) = (side.abs().min(up.abs()), side.abs().max(up.abs()));
            let lean = if most == 0.0 { 0.0 } else { least / most };
            let square = lean * lean;
            let mut turn = lean * (0.159_133_67 + square * (-0.052_569_64 + square * (0.028_673_235 + square * (-0.013_553_042 + square * 0.003_317_596_5))));
            turn = if side.abs() > up.abs() { 0.25 - turn } else { turn };
            turn = if up < 0.0 { 0.5 - turn } else { turn };
            turn = if side < 0.0 { 1.0 - turn } else { turn };
            *place = turn - from - floor32(turn - from);
        }
    }

    pub fn wrap_row(places: &mut [f32], first: f32, long: f32) {
        places.iter_mut().for_each(|place| *place -= floor32((*place - first) * (1.0 / long)) * long);
    }

    pub fn tint_row(dots: &mut [u32], places: &[f32], band: &Band) -> usize {
        for (at, (dot, place)) in dots.iter_mut().zip(places).enumerate() {
            if !(*place >= band.from && *place < band.to) {
                return places.len() - at;
            }
            let color = [0, 1, 2, 3].map(|at| band.color[at] + (*place - band.zero) * band.slope[at]);
            let back = if band.is_dim != 0 { 255.0 / color[3].max(0.000_488_281_25) } else { 1.0 };
            let byte = |value: f32| ((value.max(0.0) + 0.5) as u32).min(255);
            *dot = byte(color[3]) << 24 | byte(color[2] * back) << 16 | byte(color[1] * back) << 8 | byte(color[0] * back);
        }
        0
    }
}
