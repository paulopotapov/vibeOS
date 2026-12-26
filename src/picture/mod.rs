//! Lê imagens: PNG, JPEG, GIF e WebP. As imagens vêm da internet, por isso tudo o que dizem
//! é confirmado, e uma estragada dá `None` ou só a parte que se aproveita.

use alloc::vec::Vec;

pub mod bits;
mod gif;
pub mod inflate;
#[allow(dead_code)] // Só os PDF abrem as fotografias mais pequenas.
pub mod jpeg;
mod png;
pub mod reel;
mod webp;

/// Cada ponto é 0xAARRGGBB; com A a zero não se vê.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

impl Picture {
    /// Uma folha toda transparente. `None` se for maior do que `limit` pontos.
    fn new(width: usize, height: usize, limit: usize) -> Option<Self> {
        let count = width.checked_mul(height).filter(|count| (1..=limit).contains(count))?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count).ok()?;
        pixels.resize(count, 0);
        Some(Self { width, height, pixels })
    }

    /// Um bocado da imagem noutro tamanho, ainda com o que se vê através dela. O bocado é
    /// (x, y, largura, altura), e pode sair pelas pontas: aí não há nada.
    #[allow(dead_code)]
    pub fn part(&self, (left, top, wide, tall): (i32, i32, i32, i32), width: usize, height: usize) -> Vec<u32> {
        let mut out = Vec::with_capacity(width * height);
        let span = |at: usize, new: usize, from: i32, old: i32| {
            let start = from + (at as i64 * i64::from(old) / new as i64) as i32;
            let end = from + ((at as i64 + 1) * i64::from(old) + new as i64 - 1).div_euclid(new as i64) as i32;
            (start, end.max(start + 1))
        };
        for y in 0..height {
            let (first_row, last_row) = span(y, height, top, tall);
            let rows = first_row.clamp(0, self.height as i32)..last_row.clamp(0, self.height as i32);
            for x in 0..width {
                let (first, last) = span(x, width, left, wide);
                let columns = first.clamp(0, self.width as i32)..last.clamp(0, self.width as i32);
                if rows.is_empty() || columns.is_empty() {
                    out.push(0);
                    continue;
                }
                let (skip_x, skip_y) = (columns.len().div_ceil(4), rows.len().div_ceil(4));
                let (mut sum, mut all, mut count) = ([0u32; 3], 0, 0);
                for row in rows.clone().step_by(skip_y) {
                    for column in columns.clone().step_by(skip_x) {
                        let dot = self.pixels[row as usize * self.width + column as usize];
                        let alpha = dot >> 24;
                        for (channel, shift) in sum.iter_mut().zip([16, 8, 0]) {
                            *channel += (dot >> shift & 255) * alpha;
                        }
                        all += alpha;
                        count += 1;
                    }
                }
                let color = sum.iter().fold(0, |color, sum| color << 8 | if all > 0 { sum / all } else { 0 });
                out.push(all / count << 24 | color);
            }
        }
        out
    }

    /// A mesma imagem noutro tamanho e sobre um fundo desta cor. Cada ponto novo é a
    /// média dos que lhe calham.
    #[allow(dead_code)]
    pub fn scaled(&self, width: usize, height: usize, paper: u32) -> Vec<u32> {
        let (width, height) = (width.max(1), height.max(1));
        let mut out = Vec::with_capacity(width * height);
        let paper = [16, 8, 0].map(|shift| paper >> shift & 255);
        let span = |at: usize, new: usize, old: usize| {
            let start = at * old / new;
            start..((at + 1) * old).div_ceil(new).min(old).max(start + 1)
        };
        for y in 0..height {
            let rows = span(y, height, self.height);
            for x in 0..width {
                let columns = span(x, width, self.width);
                // As muito maiores vão aos saltos: não se nota e poupa muito tempo.
                let (skip_x, skip_y) = (columns.len().div_ceil(4), rows.len().div_ceil(4));
                let (mut sum, mut count) = ([0; 3], 0);
                for row in rows.clone().step_by(skip_y) {
                    for column in columns.clone().step_by(skip_x) {
                        let dot = self.pixels[row * self.width + column];
                        let alpha = dot >> 24;
                        for (channel, shift) in [16, 8, 0].into_iter().enumerate() {
                            sum[channel] += ((dot >> shift & 255) * alpha + paper[channel] * (255 - alpha)) / 255;
                        }
                        count += 1;
                    }
                }
                out.push(sum.iter().fold(0, |color, sum| color << 8 | sum / count));
            }
        }
        out
    }
}

/// Descobre o formato pelos primeiros bytes. Nunca devolve mais do que `limit` pontos.
pub fn decode(data: &[u8], limit: usize) -> Option<Picture> {
    match data {
        [0x89, b'P', b'N', b'G', ..] => png::decode(data, limit),
        [0xff, 0xd8, ..] => jpeg::decode(data, limit),
        [b'G', b'I', b'F', b'8', ..] => reel::first(data, limit),
        [b'R', b'I', b'F', b'F', ..] => webp::decode(data, limit).or_else(|| reel::first(data, limit)),
        _ => None,
    }
}
