//! Alisar as junções entre os quadrados, que de outra maneira se notavam.

use super::lossy::Plane;

/// Quanto se alisa um bloco.
pub struct Strength {
    /// As diferenças a partir das quais já deve ser mesmo um risco da fotografia: na
    /// junção com outro bloco, nas de dentro, e entre os pontos ao lado.
    outside: i32,
    inside: i32,
    beside: i32,
    /// A partir de que diferença se mexe só nos pontos encostados à junção.
    sharp: i32,
    /// Se há junções dentro do bloco que se possam notar.
    is_full: bool,
}

impl Strength {
    pub fn new(level: i32, sharpness: i32, is_full: bool) -> Self {
        let mut beside = level;
        if sharpness > 0 {
            beside = (beside >> if sharpness > 4 { 2 } else { 1 }).min(9 - sharpness);
        }
        let beside = beside.max(1);
        let sharp = match level {
            40.. => 2,
            15.. => 1,
            _ => 0,
        };
        // Com zero não se mexe em nada.
        let limit = |extra: i32| if level == 0 { -1 } else { 2 * (level + extra) + beside };
        Self { outside: limit(2), inside: limit(0), beside, sharp, is_full }
    }
}

/// Uma junção: onde começa, quanto se anda para a atravessar, quanto se anda ao longo dela
/// e quantos pontos tem.
struct Seam {
    start: usize,
    across: usize,
    along: usize,
    len: usize,
}

pub fn blocks(planes: &mut [Plane; 3], strengths: &[Strength], columns: usize, is_simple: bool) {
    for (at, strength) in strengths.iter().enumerate().filter(|(_, strength)| strength.outside >= 0) {
        let (row, column) = (at / columns, at % columns);
        // As cores só se alisam na maneira completa.
        for (plane, size) in planes.iter_mut().zip([16, 8, 8]).take(if is_simple { 1 } else { 3 }) {
            let line = plane.line;
            let corner = row * size * line + column * size;
            for (across, along, is_edge) in [(1, line, column == 0), (line, 1, row == 0)] {
                let seam = |at: usize| Seam { start: corner + at * across, across, along, len: size };
                if !is_edge {
                    if is_simple { simple(&mut plane.dots, seam(0), strength.outside) } else { full(&mut plane.dots, seam(0), strength, true) }
                }
                for at in (4..size).step_by(4).filter(|_| strength.is_full) {
                    if is_simple { simple(&mut plane.dots, seam(at), strength.inside) } else { full(&mut plane.dots, seam(at), strength, false) }
                }
            }
        }
    }
}

fn clip(value: i32) -> i32 {
    value.clamp(-128, 127)
}

/// Os pontos à volta de uma junção, do quarto antes ao quarto depois, com o zero no meio.
type Around = [i32; 8];

fn walk(dots: &mut [u8], seam: Seam, reach: usize, work: impl Fn(&mut Around)) {
    for at in 0..seam.len {
        let first = seam.start + at * seam.along - reach * seam.across;
        let mut around = [0; 8];
        for place in 4 - reach..4 + reach {
            around[place] = i32::from(dots[first + (place + reach - 4) * seam.across]) - 128;
        }
        let old = around;
        work(&mut around);
        for place in 4 - reach..4 + reach {
            if around[place] != old[place] {
                dots[first + (place + reach - 4) * seam.across] = (clip(around[place]) + 128) as u8;
            }
        }
    }
}

/// Quanto salta a imagem na junção.
fn jump(p: &Around) -> i32 {
    (p[3] - p[4]).abs() * 2 + (p[2] - p[5]).abs() / 2
}

/// Aproxima os dois pontos da junção. Diz quanto mexeu.
fn pull(p: &mut Around, has_outer: bool) -> i32 {
    let far = if has_outer { clip(p[2] - p[5]) } else { 0 };
    let change = clip(far + 3 * (p[4] - p[3]));
    let (before, after) = (clip(change + 3) >> 3, clip(change + 4) >> 3);
    p[3] += before;
    p[4] -= after;
    after
}

fn simple(dots: &mut [u8], seam: Seam, limit: i32) {
    walk(dots, seam, 2, |p| {
        if jump(p) <= limit {
            pull(p, true);
        }
    });
}

#[cfg(not(target_os = "none"))]
fn is_smooth(p: &Around, limit: i32, strength: &Strength) -> bool {
    jump(p) <= limit && [0, 1, 2, 4, 5, 6].iter().all(|at| (p[*at] - p[at + 1]).abs() <= strength.beside)
}

#[cfg(not(target_os = "none"))]
fn is_sharp(p: &Around, strength: &Strength) -> bool {
    (p[2] - p[3]).abs() > strength.sharp || (p[5] - p[4]).abs() > strength.sharp
}

/// A maneira completa, que olha para quatro pontos de cada lado.
#[cfg(target_os = "none")]
fn full(dots: &mut [u8], seam: Seam, strength: &Strength, is_outer: bool) {
    unsafe extern "C" {
        fn photo_seam(dots: *mut u8, line: usize, limits: *const u8, how: usize);
    }
    let is_upright = seam.across == 1;
    let line = seam.across.max(seam.along);
    let limits = [if is_outer { strength.outside } else { strength.inside } as u8, strength.beside as u8, strength.sharp as u8];
    let how = usize::from(is_upright) | usize::from(is_outer) << 1 | usize::from(seam.len == 8) << 2;
    // Os pontos em que se mexe, do primeiro ao último.
    let first = seam.start - 4 * seam.across;
    let all = &mut dots[first..=first + 7 * seam.across + (seam.len - 1) * seam.along];
    unsafe { photo_seam(all.as_mut_ptr().add(4 * seam.across), line, limits.as_ptr(), how) }
}

/// O mesmo que `photo.s`, para os testes que correm noutros computadores.
#[cfg(not(target_os = "none"))]
fn full(dots: &mut [u8], seam: Seam, strength: &Strength, is_outer: bool) {
    if is_outer { outer(dots, seam, strength) } else { inner(dots, seam, strength) }
}

/// As junções dentro de um bloco.
#[cfg(not(target_os = "none"))]
fn inner(dots: &mut [u8], seam: Seam, strength: &Strength) {
    walk(dots, seam, 4, |p| {
        if !is_smooth(p, strength.inside, strength) {
            return;
        }
        let is_sharp = is_sharp(p, strength);
        let change = pull(p, is_sharp) + 1 >> 1;
        if !is_sharp {
            p[2] += change;
            p[5] -= change;
        }
    });
}

/// As junções entre blocos, onde se mexe em mais pontos.
#[cfg(not(target_os = "none"))]
fn outer(dots: &mut [u8], seam: Seam, strength: &Strength) {
    walk(dots, seam, 4, |p| {
        if !is_smooth(p, strength.outside, strength) {
            return;
        }
        if is_sharp(p, strength) {
            pull(p, true);
            return;
        }
        let change = clip(clip(p[2] - p[5]) + 3 * (p[4] - p[3]));
        for (at, share) in [27, 18, 9].into_iter().enumerate() {
            let part = clip(share * change + 63 >> 7);
            p[3 - at] += part;
            p[4 + at] -= part;
        }
    });
}
