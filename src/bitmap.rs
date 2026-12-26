//! Imagens em ficheiros BMP de 24 ou 32 bits sem compressão, que qualquer
//! computador abre.

use alloc::vec::Vec;

pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    /// 0xRRGGBB, de cima para baixo.
    pub pixels: Vec<u32>,
}

const HEADER: usize = 54;
const MAX_SIDE: usize = 4_096;

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

pub fn decode(data: &[u8]) -> Option<Bitmap> {
    if !data.starts_with(b"BM") {
        return None;
    }
    let start = u32_at(data, 10)? as usize;
    let (width, height) = (u32_at(data, 18)? as i32, u32_at(data, 22)? as i32);
    let bytes = match (u16_at(data, 28)?, u32_at(data, 30)?) {
        (24, 0) => 3,
        (32, 0 | 3) => 4,
        _ => return None,
    };
    // Uma altura negativa quer dizer que a primeira linha é a de cima.
    let upside_down = height > 0;
    let (width, height) = (usize::try_from(width).ok()?, height.unsigned_abs() as usize);
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    let stride = (width * bytes).next_multiple_of(4);
    // Antes de pedir memória, confirmar que os pontos existem mesmo.
    let body = data.get(start..start.checked_add(stride * height)?)?;
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let row = if upside_down { height - 1 - y } else { y };
        let row = &body[row * stride..][..width * bytes];
        pixels.extend(row.chunks_exact(bytes).map(|dot| u32::from_le_bytes([dot[0], dot[1], dot[2], 0])));
    }
    Some(Bitmap { width, height, pixels })
}

pub fn encode(image: &Bitmap) -> Vec<u8> {
    let stride = (image.width * 3).next_multiple_of(4);
    let size = HEADER + stride * image.height;
    let mut data = Vec::with_capacity(size);
    data.extend(b"BM");
    for value in [size as u32, 0, HEADER as u32, 40, image.width as u32, image.height as u32, 1 | 24 << 16, 0] {
        data.extend(value.to_le_bytes());
    }
    // O resto do cabeçalho: tamanho dos pontos, resolução e paleta.
    for value in [(stride * image.height) as u32, 2_835, 2_835, 0, 0] {
        data.extend(value.to_le_bytes());
    }
    for row in image.pixels.chunks_exact(image.width).rev() {
        let end = data.len() + stride;
        row.iter().for_each(|color| data.extend(&color.to_le_bytes()[..3]));
        data.resize(end, 0);
    }
    data
}
