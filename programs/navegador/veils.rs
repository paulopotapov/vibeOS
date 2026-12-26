//! O que se faz a uma folha já pintada: desfocar, mudar as cores, recortar e misturar. As contas de
//! cada linha estão em Assembly, em `veil.s`.
//!
//! Cada ponto é 0xAARRGGBB, e nas folhas as cores já estão misturadas com o A.

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

use super::css::look::Shadow;
use super::css::values::Length;
use super::css::veil::{Blend, Cut, Dye, Filter, Reach};
use super::maths::{floor32, sqrt32};
use super::page::Area;
use super::rounds::Round;
use super::shades::{blurred, reach, Curve, MAX_SIGMA};
use super::shapes::{Lines, Matrix, Sheet, Tracer};

/// O que vale a soma dos pesos de um borrão.
const WHOLE: u32 = 1 << 15;

/// O que está para lá das beiras de uma folha, para quem a desfoca.
#[derive(Clone, Copy, PartialEq)]
pub enum Beyond {
    Nothing,
    /// O mesmo que está para cá, como num espelho.
    Mirror,
}

/// Desfoca uma folha. Um borrão largo faz-se numa mais pequena, que dá o mesmo e é muito mais
/// depressa, e as mudanças de cor que houver antes e depois dele também se fazem nessa.
pub fn fog(pixels: &mut Vec<u32>, (w, h): (usize, usize), sigma: f32, beyond: Beyond, [before, after]: [&[Dye]; 2]) {
    let sigma = sigma.min(MAX_SIGMA);
    let dye = |dots: &mut [u32], dyes: &[Dye]| dyes.iter().for_each(|dye| dye_row(dots, dye));
    if sigma < 0.1 || w == 0 || h == 0 {
        dye(pixels, before);
        return dye(pixels, after);
    }
    let mut times = 1;
    while sigma >= 4.0 * times as f32 {
        times *= 2;
    }
    if times == 1 {
        dye(pixels, before);
        *pixels = smeared(pixels, w, h, sigma, beyond);
        return dye(pixels, after);
    }
    let (mut small, mut wide, mut tall) = (Vec::new(), w, h);
    let mut done = 1;
    while done < times {
        small = halved(if done == 1 { &pixels[..] } else { &small }, wide, tall, beyond);
        (wide, tall) = (wide.div_ceil(2), tall.div_ceil(2));
        done *= 2;
    }
    // Encolher e voltar a aumentar também desfoca um bocadinho, que se desconta.
    let part = sigma / times as f32;
    dye(&mut small, before);
    let mut small = smeared(&small, wide, tall, sqrt32(part * part - 0.25), beyond);
    dye(&mut small, after);
    // Cada ponto fica entre quatro da folha pequena, e contam mais os que estão mais perto.
    let whole = 2 * times;
    let place = |at: usize, count: usize| match (2 * at + 1).checked_sub(times) {
        None => (0, 0),
        Some(at) if at / whole + 1 >= count => (count.saturating_sub(2), if count > 1 { whole } else { 0 }),
        Some(at) => (at / whole, at % whole),
    };
    let places: Vec<u32> = (0..w).map(|x| place(x, wide)).map(|(first, part)| (first << 16 | part) as u32).collect();
    // Com um ponto a mais no fim, para se poder ler sempre dois.
    let mut line = vec![0u16; 4 * (wide + 1)];
    let mut last = None;
    for (row, y) in pixels.chunks_mut(w).zip(0..) {
        let (first, down) = place(y, tall);
        if last.replace((first, down)) != Some((first, down)) {
            let upper = &small[first * wide..][..wide];
            let lower = &small[(first + 1).min(tall - 1) * wide..][..wide];
            join_rows(&mut line, upper, lower, (whole - down) as u32, down as u32);
        }
        spread_row(row, &line, &places, whole as u32);
    }
}

/// Metade do tamanho, com cada quatro pontos juntos num.
fn halved(pixels: &[u32], w: usize, h: usize, beyond: Beyond) -> Vec<u32> {
    let (wide, tall) = (w.div_ceil(2), h.div_ceil(2));
    let mut out = vec![0u32; wide * tall];
    let mut rows = [vec![0u32; 2 * wide], vec![0u32; 2 * wide]];
    for (y, out) in out.chunks_mut(wide).enumerate() {
        for (at, row) in rows.iter_mut().enumerate() {
            // Se faltar uma linha ou uma coluna, repete-se a última ou não há nada.
            let from = match pixels.get((2 * y + at) * w..(2 * y + at + 1) * w) {
                Some(from) => from,
                None if beyond == Beyond::Mirror => &pixels[(h - 1) * w..],
                None => {
                    row.fill(0);
                    continue;
                }
            };
            row[..w].copy_from_slice(from);
            if w % 2 == 1 {
                row[w] = if beyond == Beyond::Mirror { from[w - 1] } else { 0 };
            }
        }
        halve_row(out, &rows[0], &rows[1]);
    }
    out
}

/// Quanto conta cada ponto num borrão, do meio para fora. A soma é `WHOLE`.
fn weights(sigma: f32) -> Vec<u32> {
    let curve = Curve::new();
    let mut all: Vec<u32> = (0..=reach(sigma)).map(|at| {
        let part = curve.at((at as f32 + 0.5) / sigma) - curve.at((at as f32 - 0.5) / sigma);
        (part * WHOLE as f32 + 0.5) as u32
    }).collect();
    let others: u32 = all[1..].iter().sum::<u32>() * 2;
    all[0] = WHOLE - others.min(WHOLE);
    while all.len() > 1 && all.last() == Some(&0) {
        all.pop();
    }
    all
}

/// Desfoca com a folha do tamanho que tem: só para baixo, e vira-se. Duas vezes dá os dois lados.
fn smeared(pixels: &[u32], w: usize, h: usize, sigma: f32, beyond: Beyond) -> Vec<u32> {
    let weights = weights(sigma);
    let pass = |from: &[u32], w: usize, h: usize| {
        let mut out = vec![0u32; w * h];
        let mut sum = vec![0u32; 4 * w];
        let mut turned = vec![0u32; w];
        for y in 0..h {
            sum.fill(0);
            for (at, weight) in weights.iter().enumerate() {
                let rows = [y as i64 - at as i64, y as i64 + at as i64];
                for row in &rows[..if at == 0 { 1 } else { 2 }] {
                    let row = match beyond {
                        Beyond::Nothing => usize::try_from(*row).ok().filter(|row| *row < h),
                        Beyond::Mirror => {
                            let row = row.rem_euclid(2 * h as i64) as usize;
                            Some(if row < h { row } else { 2 * h - 1 - row })
                        }
                    };
                    if let Some(row) = row {
                        gather_row(&mut sum, &from[row * w..][..w], *weight);
                    }
                }
            }
            settle_row(&mut turned, &sum);
            turned.iter().enumerate().for_each(|(x, dot)| out[x * h + y] = *dot);
        }
        out
    };
    pass(&pass(pixels, w, h), h, w)
}

/// Até onde sai para fora o que estes filtros pintam.
pub fn spill(filters: &[Filter]) -> i32 {
    let one = |filter: &Filter| match filter {
        Filter::Blur(sigma) => reach(sigma.min(MAX_SIGMA)),
        Filter::Drop(shadow) => shadow.x.abs().max(shadow.y.abs()).min(1e4) as i32 + 1 + reach(shadow.blur.min(MAX_SIGMA)),
        _ => 0,
    };
    filters.iter().map(one).fold(0, |sum, more| (sum + more).min(1 << 13))
}

/// Faz uma lista de filtros a uma folha, pela ordem.
pub fn filter(pixels: &mut Vec<u32>, (w, h): (usize, usize), filters: &[Filter], beyond: Beyond) {
    // As mudanças de cor seguidas, a partir desta.
    let dyes = |from: usize| filters[from..].iter().map_while(Filter::dye).collect::<Vec<Dye>>();
    let mut at = 0;
    while at < filters.len() {
        let before = dyes(at);
        at += before.len();
        let filter = filters.get(at);
        at += 1;
        if let Some(Filter::Blur(sigma)) = filter {
            let after = dyes(at);
            at += after.len();
            fog(pixels, (w, h), *sigma, beyond, [&before, &after]);
            continue;
        }
        before.iter().for_each(|dye| dye_row(pixels, dye));
        match filter {
            Some(Filter::Opacity(part)) => {
                let cover = vec![(part * 255.0 + 0.5) as u8; w];
                pixels.chunks_mut(w.max(1)).for_each(|row| thin_row(row, &cover));
            }
            Some(Filter::Drop(shadow)) => drop_shadow(pixels, (w, h), shadow),
            _ => {}
        }
    }
}

/// Põe por baixo do que está pintado a sombra dele.
fn drop_shadow(pixels: &mut [u32], (w, h): (usize, usize), shadow: &Shadow) {
    let mut cover: Vec<u8> = pixels.iter().map(|dot| (dot >> 24) as u8).collect();
    let sigma = shadow.blur.min(MAX_SIGMA);
    if sigma >= 0.1 {
        cover = blurred(&cover, w, sigma);
    }
    let (across, down) = (floor32(shadow.x + 0.5) as i64, floor32(shadow.y + 0.5) as i64);
    let alpha = shadow.color >> 24;
    for (row, y) in pixels.chunks_mut(w.max(1)).zip(0i64..) {
        let Some(from) = usize::try_from(y - down).ok().filter(|from| *from < h) else { continue };
        let line = &cover[from * w..][..w];
        for (dot, x) in row.iter_mut().zip(0i64..) {
            let Some(cover) = usize::try_from(x - across).ok().and_then(|x| line.get(x)).filter(|cover| **cover > 0) else { continue };
            let rest = 255 - (*dot >> 24);
            if rest == 0 {
                continue;
            }
            let share = part(part(u32::from(*cover), alpha), rest);
            let one = |shift: u32| part(shadow.color >> shift & 255, share) << shift;
            *dot += share << 24 | one(16) | one(8) | one(0);
        }
    }
}

/// `a * b / 255`, arredondado.
fn part(a: u32, b: u32) -> u32 {
    let sum = a * b + 128;
    (sum + (sum >> 8)) >> 8
}

/// A forma por onde se recorta uma caixa, já no sítio dela.
pub enum Outline {
    Round(Round),
    Lines(Lines, bool),
}

impl Outline {
    /// `own` é a caixa de que contam as medidas.
    pub fn new(cut: &Rc<Cut>, own: &Round) -> Self {
        let (w, h) = (own.right - own.left, own.bottom - own.top);
        let point = |[x, y]: &[Length; 2]| (own.left + x.or_zero(w), own.top + y.or_zero(h));
        let mut tracer = Tracer::new(Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
        let is_even_odd = match &**cut {
            Cut::Whole => return Outline::Round(*own),
            Cut::Inset(sides, corners) => {
                let [top, right, bottom, left] = [0, 1, 2, 3].map(|side| sides[side].or_zero(if side % 2 == 0 { h } else { w }));
                let (from_x, from_y) = (own.left + left, own.top + top);
                let (to_x, to_y) = ((own.right - right).max(from_x), (own.bottom - bottom).max(from_y));
                let corners = [0, 1, 2, 3].map(|at| [corners[at][0].or_zero(w), corners[at][1].or_zero(h)].map(|size| size.max(0.0)));
                return Outline::Round(Round::between((from_x, from_y), (to_x, to_y), corners));
            }
            Cut::Oval([across, down], at) => {
                let center = point(at);
                let sides = [center.0 - own.left, own.right - center.0, center.1 - own.top, own.bottom - center.1].map(f32::abs);
                // Num círculo contam os quatro lados, numa elipse só os dois dela.
                let is_circle = down == &Reach::Size(Length::Auto);
                let size = |reach: &Reach, sides: &[f32], whole: f32| match reach {
                    Reach::Near => sides.iter().copied().fold(f32::MAX, f32::min),
                    Reach::Far => sides.iter().copied().fold(0.0, f32::max),
                    Reach::Size(size) => size.or_zero(whole).max(0.0),
                };
                let radii = if is_circle {
                    let one = size(across, &sides, sqrt32((w * w + h * h) / 2.0));
                    (one, one)
                } else {
                    (size(across, &sides[..2], w), size(down, &sides[2..], h))
                };
                if radii.0 > 0.0 && radii.1 > 0.0 {
                    tracer.ellipse(center, radii);
                }
                false
            }
            Cut::Polygon(is_even_odd, points) => {
                tracer.go(point(&points[0]));
                points[1..].iter().for_each(|one| tracer.line(point(one)));
                tracer.close();
                *is_even_odd
            }
            Cut::Path(is_even_odd, path) => {
                tracer.matrix = Matrix([1.0, 0.0, 0.0, 1.0, own.left, own.top]);
                tracer.follow(path);
                *is_even_odd
            }
        };
        Outline::Lines(tracer.lines, is_even_odd)
    }

    pub fn has(&self, (x, y): (f32, f32)) -> bool {
        match self {
            Outline::Round(round) => {
                let (left, right) = round.span(y);
                y >= round.top && y < round.bottom && x >= left && x < right
            }
            Outline::Lines(lines, is_even_odd) => {
                // Contam-se os lados que estão à esquerda, e para que lado vão.
                let mut count = 0;
                for (points, _) in &lines.0 {
                    for at in 0..points.len() {
                        let (p, q) = (points[at], points[(at + 1) % points.len()]);
                        if (p.1 <= y) != (q.1 <= y) && p.0 + (y - p.1) * (q.0 - p.0) / (q.1 - p.1) <= x {
                            count += if p.1 < q.1 { 1 } else { -1 };
                        }
                    }
                }
                if *is_even_odd { count % 2 != 0 } else { count != 0 }
            }
        }
    }

    /// Quanto de cada ponto desta área está lá dentro, de 0 a 255.
    pub fn cover(&self, area: Area) -> Vec<u8> {
        let (w, h) = (area.w.max(0) as usize, area.h.max(0) as usize);
        let mut cover = vec![0u8; w * h];
        match self {
            Outline::Round(round) => cover.chunks_mut(w.max(1)).zip(area.y..).for_each(|(row, y)| round.row(y, area.x, row)),
            Outline::Lines(lines, is_even_odd) => {
                let shift = |(points, is_closed): &(Vec<(f32, f32)>, bool)| (points.iter().map(|(x, y)| (x - area.x as f32, y - area.y as f32)).collect(), *is_closed);
                let lines = Lines(lines.0.iter().map(shift).collect());
                let sheet = Sheet { width: w, height: h, dots: Vec::new() };
                sheet.cover(&lines, *is_even_odd, |x, y, part| cover[y * w + x] = (part * 255.0 + 0.5) as u8);
            }
        }
        cover
    }
}

/// Mistura uma linha com o que está por trás. As cores das duas já têm o A lá dentro.
pub fn blend_row(top: &[u32], under: &mut [u32], blend: Blend) {
    for (top, under) in top.iter().zip(under) {
        let alpha = (top >> 24) as f32 / 255.0;
        if alpha == 0.0 {
            continue;
        }
        let split = |dot: u32| [16, 8, 0].map(|shift| (dot >> shift & 255) as f32 / 255.0);
        let clear = |dot: u32, alpha: f32| split(dot).map(|one| if alpha > 0.0 { (one / alpha).min(1.0) } else { 0.0 });
        let below = (*under >> 24) as f32 / 255.0;
        let (source, back) = (clear(*top, alpha), split(*under));
        // Onde não há nada por trás fica a cor como é.
        let mixed = mixed(blend, clear(*under, below), source);
        let mixed = [0, 1, 2].map(|at| source[at] * (1.0 - below) + mixed[at] * below);
        // Uma destas junta luz em vez de tapar.
        let kept = if blend == Blend::Plus { 1.0 } else { 1.0 - alpha };
        let whole = |part: f32| (part.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        let one = |at: usize| whole(back[at] * kept + mixed[at] * alpha);
        *under = whole(below * kept + alpha) << 24 | one(0) << 16 | one(1) << 8 | one(2);
    }
}

fn light([red, green, blue]: [f32; 3]) -> f32 {
    0.3 * red + 0.59 * green + 0.11 * blue
}

/// A mesma cor com esta luz, sem sair do que se pode mostrar.
fn lit(color: [f32; 3], to: f32) -> [f32; 3] {
    let more = to - light(color);
    let color = color.map(|one| one + more);
    let (least, most) = (color.into_iter().fold(1.0, f32::min), color.into_iter().fold(0.0, f32::max));
    let own = light(color);
    let color = if least < 0.0 { color.map(|one| own + (one - own) * own / (own - least)) } else { color };
    if most > 1.0 { color.map(|one| own + (one - own) * (1.0 - own) / (most - own)) } else { color }
}

fn range(color: [f32; 3]) -> f32 {
    color.into_iter().fold(0.0, f32::max) - color.into_iter().fold(1.0, f32::min)
}

/// A mesma cor tão viva como isto.
fn vivid(color: [f32; 3], to: f32) -> [f32; 3] {
    let (least, own) = (color.into_iter().fold(1.0, f32::min), range(color));
    if own > 0.0 { color.map(|one| (one - least) * to / own) } else { [0.0; 3] }
}

/// As contas de cada maneira de misturar, que são as que a norma do CSS manda.
fn mixed(blend: Blend, back: [f32; 3], source: [f32; 3]) -> [f32; 3] {
    let hard = |b: f32, s: f32| if s <= 0.5 { b * 2.0 * s } else { b + (2.0 * s - 1.0) - b * (2.0 * s - 1.0) };
    let each = |mix: &dyn Fn(f32, f32) -> f32| [0, 1, 2].map(|at| mix(back[at], source[at]));
    match blend {
        Blend::Normal | Blend::Plus => source,
        Blend::Multiply => each(&|b, s| b * s),
        Blend::Screen => each(&|b, s| b + s - b * s),
        Blend::Overlay => each(&|b, s| hard(s, b)),
        Blend::Darken => each(&f32::min),
        Blend::Lighten => each(&f32::max),
        Blend::Dodge => each(&|b, s| if b == 0.0 { 0.0 } else if s >= 1.0 { 1.0 } else { (b / (1.0 - s)).min(1.0) }),
        Blend::Burn => each(&|b, s| if b >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - b) / s).min(1.0) }),
        Blend::Hard => each(&hard),
        Blend::Soft => each(&|b, s| {
            if s <= 0.5 {
                return b - (1.0 - 2.0 * s) * b * (1.0 - b);
            }
            let deep = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { sqrt32(b) };
            b + (2.0 * s - 1.0) * (deep - b)
        }),
        Blend::Difference => each(&|b, s| (b - s).abs()),
        Blend::Exclusion => each(&|b, s| b + s - 2.0 * b * s),
        Blend::Hue => lit(vivid(source, range(back)), light(back)),
        Blend::Saturation => lit(vivid(back, range(source)), light(back)),
        Blend::Color => lit(source, light(back)),
        Blend::Luminosity => lit(back, light(source)),
    }
}

#[cfg(target_os = "none")]
pub use fast::*;
#[cfg(not(target_os = "none"))]
pub use slow::*;

#[cfg(target_os = "none")]
mod fast {
    use super::Dye;

    core::arch::global_asm!(include_str!("veil.s"), options(raw));

    mod raw {
        unsafe extern "C" {
            pub fn halve_row(out: *mut u32, upper: *const u32, lower: *const u32, count: usize);
            pub fn gather_row(sum: *mut u32, row: *const u32, count: usize, weight: u32);
            pub fn settle_row(out: *mut u32, sum: *const u32, count: usize);
            pub fn join_rows(line: *mut u16, upper: *const u32, lower: *const u32, count: usize, up: u32, down: u32);
            pub fn spread_row(out: *mut u32, line: *const u16, places: *const u32, count: usize, whole: u32);
            pub fn dye_row(dots: *mut u32, count: usize, dye: *const f32);
            pub fn thin_row(dots: *mut u32, cover: *const u8, count: usize);
            pub fn mix_row(new: *mut u32, old: *const u32, cover: *const u8, count: usize);
        }
    }

    pub fn halve_row(out: &mut [u32], upper: &[u32], lower: &[u32]) {
        let count = out.len().min(upper.len() / 2).min(lower.len() / 2);
        unsafe { raw::halve_row(out.as_mut_ptr(), upper.as_ptr(), lower.as_ptr(), count) };
    }

    pub fn gather_row(sum: &mut [u32], row: &[u32], weight: u32) {
        unsafe { raw::gather_row(sum.as_mut_ptr(), row.as_ptr(), row.len().min(sum.len() / 4), weight) };
    }

    pub fn settle_row(out: &mut [u32], sum: &[u32]) {
        unsafe { raw::settle_row(out.as_mut_ptr(), sum.as_ptr(), out.len().min(sum.len() / 4)) };
    }

    pub fn join_rows(line: &mut [u16], upper: &[u32], lower: &[u32], up: u32, down: u32) {
        let count = upper.len().min(lower.len()).min(line.len() / 4);
        unsafe { raw::join_rows(line.as_mut_ptr(), upper.as_ptr(), lower.as_ptr(), count, up, down) };
    }

    /// Cada sítio diz o primeiro ponto da linha (nos 16 bits de cima) e quanto conta o seguinte.
    pub fn spread_row(out: &mut [u32], line: &[u16], places: &[u32], whole: u32) {
        debug_assert!(places.iter().all(|place| (*place >> 16) as usize * 4 + 8 <= line.len()));
        unsafe { raw::spread_row(out.as_mut_ptr(), line.as_ptr(), places.as_ptr(), out.len().min(places.len()), whole) };
    }

    pub fn dye_row(dots: &mut [u32], dye: &Dye) {
        let whole = dots.len() / 8 * 8;
        unsafe { raw::dye_row(dots.as_mut_ptr(), whole, dye.as_ptr().cast()) };
        // O que sobra faz-se numa folha de oito.
        let rest = &mut dots[whole..];
        if !rest.is_empty() {
            let mut eight = [0u32; 8];
            eight[..rest.len()].copy_from_slice(rest);
            unsafe { raw::dye_row(eight.as_mut_ptr(), 8, dye.as_ptr().cast()) };
            rest.copy_from_slice(&eight[..rest.len()]);
        }
    }

    pub fn thin_row(dots: &mut [u32], cover: &[u8]) {
        unsafe { raw::thin_row(dots.as_mut_ptr(), cover.as_ptr(), dots.len().min(cover.len())) };
    }

    pub fn mix_row(new: &mut [u32], old: &[u32], cover: &[u8]) {
        unsafe { raw::mix_row(new.as_mut_ptr(), old.as_ptr(), cover.as_ptr(), new.len().min(old.len()).min(cover.len())) };
    }
}

/// O mesmo que `veil.s`, para os testes que correm noutros computadores.
#[cfg(not(target_os = "none"))]
mod slow {
    use super::{part, Dye, WHOLE};

    const SHIFTS: [u32; 4] = [0, 8, 16, 24];

    /// Cada ponto de saída é a média de quatro.
    pub fn halve_row(out: &mut [u32], upper: &[u32], lower: &[u32]) {
        for (out, (upper, lower)) in out.iter_mut().zip(upper.chunks(2).zip(lower.chunks(2))) {
            let one = |shift: u32| (upper.iter().chain(lower).map(|dot| dot >> shift & 255).sum::<u32>() + 2) / 4 << shift;
            *out = SHIFTS.into_iter().map(one).sum();
        }
    }

    pub fn gather_row(sum: &mut [u32], row: &[u32], weight: u32) {
        for (sum, dot) in sum.chunks_mut(4).zip(row) {
            sum.iter_mut().zip(SHIFTS).for_each(|(sum, shift)| *sum += (dot >> shift & 255) * weight);
        }
    }

    pub fn settle_row(out: &mut [u32], sum: &[u32]) {
        for (out, sum) in out.iter_mut().zip(sum.chunks(4)) {
            *out = sum.iter().zip(SHIFTS).map(|(sum, shift)| ((sum + WHOLE / 2) / WHOLE).min(255) << shift).sum();
        }
    }

    pub fn join_rows(line: &mut [u16], upper: &[u32], lower: &[u32], up: u32, down: u32) {
        for (line, (upper, lower)) in line.chunks_mut(4).zip(upper.iter().zip(lower)) {
            line.iter_mut().zip(SHIFTS).for_each(|(sum, shift)| *sum = ((upper >> shift & 255) * up + (lower >> shift & 255) * down) as u16);
        }
    }

    pub fn spread_row(out: &mut [u32], line: &[u16], places: &[u32], whole: u32) {
        for (out, place) in out.iter_mut().zip(places) {
            let (at, part) = ((place >> 16) as usize * 4, place & 0xffff);
            let one = |(at, shift): (usize, u32)| (u32::from(line[at]) * (whole - part) + u32::from(line[at + 4]) * part + whole * whole / 2) / (whole * whole) << shift;
            *out = (at..).zip(SHIFTS).map(one).sum();
        }
    }

    pub fn dye_row(dots: &mut [u32], dye: &Dye) {
        for dot in dots {
            let [blue, green, red, alpha] = SHIFTS.map(|shift| (*dot >> shift & 255) as f32);
            let one = |[from_red, from_green, from_blue, more]: [f32; 4]| ((red * from_red + green * from_green + blue * from_blue + alpha * more).clamp(0.0, alpha) + 0.5) as u32;
            *dot = *dot & 0xff00_0000 | one(dye[0]) << 16 | one(dye[1]) << 8 | one(dye[2]);
        }
    }

    pub fn thin_row(dots: &mut [u32], cover: &[u8]) {
        for (dot, cover) in dots.iter_mut().zip(cover) {
            *dot = SHIFTS.into_iter().map(|shift| part(*dot >> shift & 255, u32::from(*cover)) << shift).sum();
        }
    }

    pub fn mix_row(new: &mut [u32], old: &[u32], cover: &[u8]) {
        for (new, (old, cover)) in new.iter_mut().zip(old.iter().zip(cover)) {
            let cover = u32::from(*cover);
            let one = |shift: u32| {
                let sum = (*new >> shift & 255) * cover + (old >> shift & 255) * (255 - cover) + 128;
                (sum + (sum >> 8)) >> 8 << shift
            };
            *new = SHIFTS.into_iter().map(one).sum();
        }
    }
}
