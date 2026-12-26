//! As imagens que um programa desenha pelo nome do ficheiro. Só se leem uma vez, e
//! ficam guardadas também nos tamanhos em que já se desenharam.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use super::picture::reel::Reel;
use super::picture::{self, Picture};

/// A maior imagem que se abre, e quantos pontos podem ficar guardados noutros tamanhos.
const MAX_DOTS: usize = 4 << 20;
const MAX_KEPT: usize = 2 << 20;

#[derive(Default)]
pub struct Sprites {
    originals: BTreeMap<String, Picture>,
    /// As que se mexem, e quando é que cada uma muda.
    reels: BTreeMap<String, (Reel, u64)>,
    /// Por nome, largura e altura; negativas, viram a imagem ao contrário.
    sized: BTreeMap<(String, i32, i32), Sprite>,
    kept: usize,
}

/// Pronta a ir para o ecrã.
pub struct Sprite {
    pub width: usize,
    pub pixels: Vec<u32>,
    /// Não deixa ver nada do que está por baixo.
    pub is_solid: bool,
}

impl Sprites {
    /// A imagem tal como está no ficheiro, que `read` vai buscar.
    /// Uma que se mexe vem como está neste momento, `now` em milésimos.
    pub fn original(&mut self, name: &str, now: u64, read: impl FnOnce() -> Result<Vec<u8>, &'static str>) -> Result<&Picture, &'static str> {
        if !self.originals.contains_key(name) {
            let data = read()?;
            let picture = picture::decode(&data, MAX_DOTS).ok_or("não é uma imagem que se perceba")?;
            self.originals.insert(name.into(), picture);
            if let Some(mut reel) = Reel::open(&data, MAX_DOTS) {
                let wait = reel.advance().unwrap_or(0);
                self.reels.insert(name.into(), (reel, now + u64::from(wait)));
            }
        }
        if self.reels.get(name).is_some_and(|(_, due)| *due <= now) {
            self.roll(name, now);
        }
        Ok(&self.originals[name])
    }

    /// Passa uma das que se mexem para a imagem que se devia estar a ver.
    fn roll(&mut self, name: &str, now: u64) {
        let Some((reel, due)) = self.reels.get_mut(name) else { return };
        // Se esteve muito tempo sem se desenhar, continua de onde ficou.
        if now - *due > 1_000 {
            *due = now;
        }
        while *due <= now {
            let Some(wait) = reel.advance() else {
                self.reels.remove(name);
                return;
            };
            *due += u64::from(wait);
        }
        self.originals.insert(name.into(), reel.picture().clone());
        let kept = &mut self.kept;
        self.sized.retain(|(other, ..), sprite| {
            let stays = other != name;
            *kept -= if stays { 0 } else { sprite.pixels.len() };
            stays
        });
    }

    /// Uma imagem que já se leu, neste tamanho.
    pub fn sized(&mut self, name: &str, width: i32, height: i32) -> &Sprite {
        let key = (name.into(), width, height);
        if !self.sized.contains_key(&key) {
            let pixels = resize(&self.originals[name], width, height);
            if self.kept + pixels.len() > MAX_KEPT {
                self.sized.clear();
                self.kept = 0;
            }
            self.kept += pixels.len();
            let is_solid = pixels.iter().all(|dot| dot >> 24 == 255);
            self.sized.insert(key.clone(), Sprite { width: width.unsigned_abs() as usize, pixels, is_solid });
        }
        &self.sized[&key]
    }
}

/// A imagem noutro tamanho, sem perder o que tem de transparente. A crescer, os pontos
/// ficam quadrados, como nos jogos antigos; a encolher, cada um é a média dos que lhe
/// calham.
pub fn resize(picture: &Picture, width: i32, height: i32) -> Vec<u32> {
    let span = |at: i32, new: i32, old: usize| {
        let size = new.unsigned_abs() as usize;
        let at = if new < 0 { size - 1 - at as usize } else { at as usize };
        if size >= old {
            let start = (2 * at + 1) * old / (2 * size);
            start..start + 1
        } else {
            at * old / size..((at + 1) * old).div_ceil(size)
        }
    };
    let mut out = Vec::with_capacity((width.unsigned_abs() * height.unsigned_abs()) as usize);
    for y in 0..height.abs() {
        let rows = span(y, height, picture.height);
        for x in 0..width.abs() {
            let columns = span(x, width, picture.width);
            if rows.len() * columns.len() == 1 {
                out.push(picture.pixels[rows.start * picture.width + columns.start]);
                continue;
            }
            // Um ponto transparente não tem cor: não pode contar para a média dela.
            let (mut color, mut alpha, mut count) = ([0u64; 3], 0, 0);
            for row in rows.clone() {
                for dot in &picture.pixels[row * picture.width..][columns.clone()] {
                    let weight = u64::from(dot >> 24);
                    color.iter_mut().zip([16, 8, 0]).for_each(|(sum, shift)| *sum += u64::from(dot >> shift & 255) * weight);
                    alpha += weight;
                    count += 1;
                }
            }
            let color = color.iter().fold(0, |all, sum| all << 8 | sum.checked_div(alpha).unwrap_or(0) as u32);
            out.push(((alpha / count) as u32) << 24 | color);
        }
    }
    out
}
