//! As sombras: uma caixa redonda desfocada, ou um texto. As contas de cada linha estão em Assembly,
//! em `shade.s`.

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::css::look::Shadow;
use super::maths::{exp, floor32, sqrt32};
use super::page::Area;
use super::rounds::{Corners, Round};

/// A partir de quantos desvios é que já não se nota.
const FAR: f32 = 3.0;
/// Em quantos bocados se parte um desvio, na tabela da curva.
const PARTS: usize = 64;
const TABLE: usize = FAR as usize * PARTS;
/// Quanto se pode desfocar.
pub const MAX_SIGMA: f32 = 150.0;
/// As sombras já feitas que se guardam, e quantos pontos podem ter ao todo.
const MAX_KEPT: usize = 32;
const MAX_KEPT_DOTS: usize = 2 << 20;
/// Uma sombra maior do que isto não se guarda: fazem-se só as linhas que se veem.
const MAX_DOTS: i64 = 1 << 20;

/// Quanto da curva de um borrão já passou neste sítio, de 0 a 1, contado em desvios do meio.
pub struct Curve([f32; TABLE + 1]);

impl Curve {
    pub fn new() -> Self {
        let mut sums = [0.0; TABLE + 1];
        let mut sum = 0.0;
        for at in 0..TABLE {
            let x = (at as f64 + 0.5) / PARTS as f64;
            sum += exp(-x * x / 2.0) as f32;
            sums[at + 1] = sum;
        }
        // Só há metade, e a outra é igual ao contrário. Acaba mesmo em 1.
        Curve(sums.map(|one| 0.5 * one / sum))
    }

    pub fn at(&self, x: f32) -> f32 {
        let place = x.abs().min(FAR) * PARTS as f32;
        let index = (place as usize).min(TABLE - 1);
        let half = self.0[index] + (self.0[index + 1] - self.0[index]) * (place - index as f32);
        if x < 0.0 { 0.5 - half } else { 0.5 + half }
    }
}

/// Parte uma caixa em bocados de linhas em que ela tem quase sempre a mesma largura, só os que chegam
/// a estas alturas.
fn slices(round: &Round, sigma: f32, (low, high): (f32, f32)) -> Vec<(f32, f32)> {
    let [up, _, down, _] = round.reach();
    let step = (sigma / 4.0).max(0.25);
    let mut parts = Vec::new();
    let mut split = |from: f32, to: f32| {
        let count = -floor32(-(to - from) / step);
        if count < 1.0 {
            return;
        }
        let place = |y: f32| ((y - from) / (to - from) * count).clamp(0.0, count);
        let edge = |at: usize| from + (to - from) * at as f32 / count;
        parts.extend((floor32(place(low)) as usize..-floor32(-place(high)) as usize).map(|at| (edge(at), edge(at + 1))));
    };
    // Cantos opostos podem chegar os dois à mesma altura, e aí não há meio.
    let (first, last) = (round.top + up, (round.bottom - down).max(round.top + up));
    split(round.top, first.min(round.bottom));
    split(last, round.bottom);
    if last > first && last > low && first < high {
        parts.push((first, last));
    }
    parts
}

/// Quanto há de cada ponto numa altura em que a caixa vai daqui até ali.
fn across(curve: &Curve, (left, right): (f32, f32), sigma: f32, from: f32, row: &mut [f32]) {
    for (x, dot) in row.iter_mut().enumerate() {
        let x = from + x as f32 + 0.5;
        *dot = curve.at((x - left) / sigma) - curve.at((x - right) / sigma);
    }
}

/// Uma caixa desfocada. As que são grandes têm o meio todo igual, e desse só se guarda uma linha e
/// uma coluna.
pub struct Shade {
    round: Round,
    sigma: f32,
    /// O tamanho do que está guardado.
    wide: i32,
    tall: i32,
    /// Onde estão a coluna e a linha que se repetem, e quantas vezes mais.
    cut: (i32, i32),
    more: (i32, i32),
    dots: Vec<u8>,
}

/// Até onde chega um borrão destes.
pub fn reach(sigma: f32) -> i32 {
    -floor32(-FAR * sigma) as i32 + 1
}

/// Até onde chega uma sombra, para o lado em que chega mais longe.
pub fn cast_reach(shadow: &Shadow) -> i32 {
    (shadow.x.abs().max(shadow.y.abs()) + shadow.spread.max(0.0)) as i32 + 1 + reach(shadow.blur / 2.0)
}

impl Shade {
    /// `round` já está encolhida, e a contar do canto da folha. `sigma` é maior do que zero.
    fn new(round: Round, sigma: f32, (wide, tall): (i32, i32), cut: (i32, i32), more: (i32, i32)) -> Self {
        let curve = Curve::new();
        let parts = slices(&round, sigma, (round.top, round.bottom));
        let columns = wide.max(0) as usize;
        let mut rows = vec![0f32; parts.len() * columns];
        for ((from, to), row) in parts.iter().zip(rows.chunks_mut(columns.max(1))) {
            across(&curve, round.span((from + to) / 2.0), sigma, 0.0, row);
        }
        let mut dots = vec![0u8; columns * tall.max(0) as usize];
        let mut sum = vec![0f32; columns];
        for (y, out) in dots.chunks_mut(columns.max(1)).enumerate() {
            sum.fill(0.0);
            let y = y as f32 + 0.5;
            for ((from, to), row) in parts.iter().zip(rows.chunks(columns.max(1))) {
                let weight = curve.at((to - y) / sigma) - curve.at((from - y) / sigma);
                if weight > 1e-5 {
                    add_row(&mut sum, row, weight);
                }
            }
            pack_row(out, &sum);
        }
        Shade { round, sigma, wide, tall, cut, more, dots }
    }

    /// Quanto há de sombra em cada ponto desta linha, a contar do canto dela.
    fn row(&self, y: i32, from: i32, out: &mut [u8]) {
        out.fill(0);
        let place = |at: i32, cut: i32, more: i32| if at <= cut { at } else { (at - more).max(cut) };
        let y = place(y, self.cut.1, self.more.1);
        if !(0..self.tall).contains(&y) {
            return;
        }
        let row = &self.dots[(y * self.wide) as usize..][..self.wide as usize];
        let end = from + out.len() as i32;
        // O que está antes do meio, o meio e o que está depois.
        let (cut, more) = (self.cut.0.clamp(0, self.wide), self.more.0);
        let mut copy = |first: i32, last: i32, less: i32| {
            let (first, last) = (first.max(from), last.min(end));
            if first < last {
                out[(first - from) as usize..(last - from) as usize].copy_from_slice(&row[(first - less) as usize..(last - less) as usize]);
            }
        };
        copy(0, cut, 0);
        copy(cut + more, self.wide + more, more);
        let (first, last) = (cut.max(from), (cut + more).min(end));
        if first < last {
            out[(first - from) as usize..(last - from) as usize].fill(row[cut.min(self.wide - 1) as usize]);
        }
    }
}

/// De onde vem uma sombra.
enum Origin {
    /// Não está desfocada: é a própria caixa.
    Sharp,
    Kept(Rc<Shade>),
    /// Grande de mais para se guardar.
    Live(Curve, f32),
}

/// Uma sombra no sítio dela.
pub struct Cast {
    origin: Origin,
    round: Round,
    corner: (i32, i32),
    /// Até onde chega.
    pub area: Area,
}

impl Cast {
    pub fn row(&self, y: i32, from: i32, out: &mut [u8]) {
        match &self.origin {
            Origin::Kept(shade) => shade.row(y - self.corner.1, from - self.corner.0, out),
            Origin::Live(curve, sigma) => {
                let y = y as f32 + 0.5;
                let (mut sum, mut row) = (vec![0f32; out.len()], vec![0f32; out.len()]);
                for (top, bottom) in slices(&self.round, *sigma, (y - FAR * sigma, y + FAR * sigma)) {
                    across(curve, self.round.span((top + bottom) / 2.0), *sigma, from as f32, &mut row);
                    add_row(&mut sum, &row, curve.at((bottom - y) / sigma) - curve.at((top - y) / sigma));
                }
                pack_row(out, &sum);
            }
            Origin::Sharp if self.round.is_empty() => out.fill(0),
            Origin::Sharp => self.round.row(y, from, out),
        }
    }
}

/// As sombras já feitas: uma página tem muitas iguais, e volta a pintá-las quando desliza.
#[derive(Default)]
pub struct Shades(RefCell<Vec<Rc<Shade>>>);

impl Shades {
    /// A sombra desta caixa. `sigma` é o desvio do borrão: metade do que as páginas escrevem.
    pub fn cast(&self, round: Round, sigma: f32) -> Cast {
        let sigma = sigma.clamp(0.0, MAX_SIGMA);
        let area = round.area();
        if sigma < 0.1 || round.is_empty() {
            return Cast { origin: Origin::Sharp, round, corner: (area.x, area.y), area };
        }
        let far = reach(sigma);
        let corner = (area.x - far, area.y - far);
        // Encolhe-se o meio, onde já não há diferença nenhuma.
        let [up, right, down, left] = round.reach().map(|corner| -floor32(-corner) as i32 + far);
        let shrink = |size: i32, before: i32, after: i32| (size - before - after - 2).max(0);
        let more = (shrink(area.w, left, right), shrink(area.h, up, down));
        let cut = (far + left + 1, far + up + 1);
        let mut small = round.moved(-corner.0 as f32, -corner.1 as f32);
        small.right -= more.0 as f32;
        small.bottom -= more.1 as f32;
        let whole = Area { x: corner.0, y: corner.1, w: area.w + 2 * far, h: area.h + 2 * far };
        let (wide, tall) = (whole.w - more.0, whole.h - more.1);
        if i64::from(wide) * i64::from(tall) > MAX_DOTS {
            return Cast { origin: Origin::Live(Curve::new(), sigma), round, corner, area: whole };
        }
        let mut kept = self.0.borrow_mut();
        let found = kept.iter().position(|one| one.round == small && one.sigma == sigma && one.more == more);
        let shade = match found {
            Some(at) => kept.remove(at),
            None => Rc::new(Shade::new(small, sigma, (wide, tall), cut, more)),
        };
        // A última que se usou fica no fim, e deitam-se fora as do princípio.
        kept.push(shade.clone());
        while kept.len() > MAX_KEPT || kept.len() > 1 && kept.iter().map(|one| one.dots.len()).sum::<usize>() > MAX_KEPT_DOTS {
            kept.remove(0);
        }
        Cast { origin: Origin::Kept(shade), round, corner, area: whole }
    }
}

/// Desfoca uma folha, que tem de ter à volta espaço que chegue. Cada ponto é quanto lá há. Um
/// borrão largo faz-se numa folha mais pequena, que dá o mesmo e é muito mais depressa.
pub fn blurred(dots: &[u8], wide: usize, sigma: f32) -> Vec<u8> {
    let tall = dots.len() / wide.max(1);
    let mut times = 1;
    while sigma >= 4.0 * times as f32 {
        times *= 2;
    }
    if times == 1 {
        return smeared(dots, wide, sigma);
    }
    // Com um ponto livre a toda a volta, para as contas do fim não saírem da folha.
    let (w, h) = (wide.div_ceil(times) + 2, tall.div_ceil(times) + 2);
    let mut sums = vec![0u32; w * h];
    for (row, y) in dots.chunks(wide.max(1)).zip(0..) {
        let sums = &mut sums[(y / times + 1) * w + 1..];
        row.chunks(times).zip(sums).for_each(|(dots, sum)| *sum += dots.iter().map(|dot| u32::from(*dot)).sum::<u32>());
    }
    let count = (times * times) as u32;
    let small: Vec<u8> = sums.iter().map(|sum| ((sum + count / 2) / count) as u8).collect();
    // Encolher e voltar a aumentar também desfoca um bocadinho, que se desconta.
    let part = sigma / times as f32;
    let small = smeared(&small, w, sqrt32(part * part - 0.25));
    // Cada ponto fica entre quatro da folha pequena: contam mais os que estão mais perto.
    let place = |at: usize| {
        let at = 2 * at + 1 + times;
        (at / (2 * times), (at % (2 * times)) as u32)
    };
    let whole = 2 * times as u32;
    let mut out = vec![0u8; dots.len()];
    let mut line = vec![0u32; w];
    for (row, y) in out.chunks_mut(wide.max(1)).zip(0..) {
        let (first, down) = place(y);
        let (upper, lower) = (&small[first * w..][..w], &small[(first + 1) * w..][..w]);
        line.iter_mut().zip(upper.iter().zip(lower)).for_each(|(sum, (a, b))| *sum = u32::from(*a) * (whole - down) + u32::from(*b) * down);
        for (dot, x) in row.iter_mut().zip(0..) {
            let (first, across) = place(x);
            *dot = ((line[first] * (whole - across) + line[first + 1] * across + whole * whole / 2) / (whole * whole)) as u8;
        }
    }
    out
}

/// O mesmo, com a folha do tamanho que tem.
fn smeared(dots: &[u8], wide: usize, sigma: f32) -> Vec<u8> {
    let tall = dots.len() / wide.max(1);
    let curve = Curve::new();
    let far = reach(sigma);
    let weights: Vec<f32> = (-far..=far).map(|at| curve.at((at as f32 + 0.5) / sigma) - curve.at((at as f32 - 0.5) / sigma)).collect();
    // Desfoca-se só para baixo, e vira-se a folha: duas vezes dá as duas direções.
    let pass = |from: &[f32], wide: usize, tall: usize| {
        let mut out = vec![0f32; wide * tall];
        let mut sum = vec![0f32; wide];
        for y in 0..tall {
            sum.fill(0.0);
            for (at, weight) in weights.iter().enumerate() {
                let row = y as i32 + at as i32 - far;
                if (0..tall as i32).contains(&row) {
                    add_row(&mut sum, &from[row as usize * wide..][..wide], *weight);
                }
            }
            sum.iter().enumerate().for_each(|(x, dot)| out[x * tall + y] = *dot);
        }
        out
    };
    let whole: Vec<f32> = dots.iter().map(|dot| f32::from(*dot) / 255.0).collect();
    let turned = pass(&pass(&whole, wide, tall), tall, wide);
    let mut out = vec![0u8; dots.len()];
    if !out.is_empty() {
        pack_row(&mut out, &turned);
    }
    out
}

/// Apaga os cantos de uma folha com estas medidas.
pub fn round_off(pixels: &mut [u32], (w, h): (i32, i32), corners: Corners) {
    let round = Round::new(Area { x: 0, y: 0, w, h }, corners);
    if round.is_square() || w <= 0 {
        return;
    }
    let belt = round.belt();
    let mut cover = vec![0u8; w as usize];
    for (row, y) in pixels.chunks_mut(w as usize).zip(0..) {
        if !(belt.y..belt.y + belt.h).contains(&y) {
            round.row(y, 0, &mut cover);
            dim_row(row, &cover);
        }
    }
}

#[cfg(target_os = "none")]
pub use fast::*;
#[cfg(not(target_os = "none"))]
pub use slow::*;

#[cfg(target_os = "none")]
mod fast {
    core::arch::global_asm!(include_str!("shade.s"), options(raw));

    mod raw {
        unsafe extern "C" {
            pub fn add_row(sum: *mut f32, row: *const f32, count: usize, weight: f32);
            pub fn pack_row(out: *mut u8, sum: *const f32, count: usize);
            pub fn mask_row(cover: *mut u8, other: *const u8, count: usize, flip: u32);
            pub fn veil_row(dots: *mut u32, cover: *const u8, count: usize, color: u32);
            pub fn dim_row(dots: *mut u32, cover: *const u8, count: usize);
        }
    }

    pub fn add_row(sum: &mut [f32], row: &[f32], weight: f32) {
        unsafe { raw::add_row(sum.as_mut_ptr(), row.as_ptr(), sum.len().min(row.len()), weight) };
    }

    pub fn pack_row(out: &mut [u8], sum: &[f32]) {
        unsafe { raw::pack_row(out.as_mut_ptr(), sum.as_ptr(), out.len().min(sum.len())) };
    }

    pub fn mask_row(cover: &mut [u8], other: &[u8], is_outside: bool) {
        unsafe { raw::mask_row(cover.as_mut_ptr(), other.as_ptr(), cover.len().min(other.len()), if is_outside { 255 } else { 0 }) };
    }

    pub fn veil_row(dots: &mut [u32], cover: &[u8], color: u32) {
        unsafe { raw::veil_row(dots.as_mut_ptr(), cover.as_ptr(), dots.len().min(cover.len()), color) };
    }

    pub fn dim_row(dots: &mut [u32], cover: &[u8]) {
        unsafe { raw::dim_row(dots.as_mut_ptr(), cover.as_ptr(), dots.len().min(cover.len())) };
    }
}

/// O mesmo que `shade.s`, para os testes que correm noutros computadores.
#[cfg(not(target_os = "none"))]
mod slow {
    /// `a * b / 255`, arredondado como deve ser.
    pub fn part(a: u8, b: u8) -> u8 {
        let whole = u32::from(a) * u32::from(b) + 128;
        ((whole + (whole >> 8)) >> 8) as u8
    }

    /// Soma a uma linha outra, com o peso dela.
    pub fn add_row(sum: &mut [f32], row: &[f32], weight: f32) {
        sum.iter_mut().zip(row).for_each(|(sum, dot)| *sum += dot * weight);
    }

    /// De 0 a 1 para 0 a 255.
    pub fn pack_row(out: &mut [u8], sum: &[f32]) {
        out.iter_mut().zip(sum).for_each(|(out, dot)| *out = (dot * 255.0 + 0.5).clamp(0.0, 255.0) as u8);
    }

    /// Deixa só o que está dentro da outra, ou fora dela.
    pub fn mask_row(cover: &mut [u8], other: &[u8], is_outside: bool) {
        cover.iter_mut().zip(other).for_each(|(dot, other)| *dot = part(*dot, if is_outside { 255 - other } else { *other }));
    }

    /// Uma cor 0xAARRGGBB, tapada só onde a máscara diz.
    pub fn veil_row(dots: &mut [u32], cover: &[u8], color: u32) {
        dots.iter_mut().zip(cover).for_each(|(dot, cover)| *dot = u32::from(part((color >> 24) as u8, *cover)) << 24 | color & 0xff_ffff);
    }

    /// Apaga cada ponto no que a máscara disser.
    pub fn dim_row(dots: &mut [u32], cover: &[u8]) {
        dots.iter_mut().zip(cover).for_each(|(dot, cover)| *dot = u32::from(part((*dot >> 24) as u8, *cover)) << 24 | *dot & 0xff_ffff);
    }
}
