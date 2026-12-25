//! Escreve imagens PNG. A compressão procura bocados repetidos (LZ77) e usa os códigos
//! já combinados na norma: não é a que mais aperta, mas é curta e rápida, e um ecrã
//! tem muito que se repete.

use alloc::vec::Vec;

struct Bits {
    out: Vec<u8>,
    waiting: u64,
    count: u32,
}

impl Bits {
    fn put(&mut self, value: u32, count: u32) {
        self.waiting |= u64::from(value) << self.count;
        self.count += count;
        while self.count >= 8 {
            self.out.push(self.waiting as u8);
            self.waiting >>= 8;
            self.count -= 8;
        }
    }

    /// Um código de Huffman escreve-se a começar pelo bit de cima.
    fn code(&mut self, code: u32, count: u32) {
        self.put(code.reverse_bits() >> (32 - count), count);
    }

    /// Uma letra, o fim (256) ou um tamanho (de 257 em diante).
    fn symbol(&mut self, symbol: u32) {
        match symbol {
            0..=143 => self.code(0x30 + symbol, 8),
            144..=255 => self.code(0x190 + symbol - 144, 9),
            256..=279 => self.code(symbol - 256, 7),
            _ => self.code(0xc0 + symbol - 280, 8),
        }
    }

    /// "Volta `distance` atrás e copia `len`."
    fn repeat(&mut self, len: usize, distance: usize) {
        // Tamanhos e distâncias vão em grupos que duplicam; o resto são bits à parte.
        let len = len as u32 - 3;
        if len == 255 {
            self.symbol(285);
        } else if len < 8 {
            self.symbol(257 + len);
        } else {
            let extra = len.ilog2() - 2;
            self.symbol(257 + 4 * extra + (len >> extra));
            self.put(len & ((1 << extra) - 1), extra);
        }
        let distance = distance as u32 - 1;
        if distance < 4 {
            self.code(distance, 5);
        } else {
            let extra = distance.ilog2() - 1;
            self.code(2 * extra + (distance >> extra), 5);
            self.put(distance & ((1 << extra) - 1), extra);
        }
    }
}

const LONGEST: usize = 258;
const WINDOW: usize = 1 << 15;
const HASH_BITS: u32 = 14;

/// Comprime no formato zlib.
pub fn zlib(data: &[u8]) -> Vec<u8> {
    let mut bits = Bits { out: Vec::from([0x78, 0x01]), waiting: 0, count: 0 };
    // Um só bloco, o último, com os códigos da norma.
    bits.put(0b011, 3);
    // Onde apareceu da última vez cada grupo de 4 bytes, mais um.
    let mut seen = alloc::vec![0u32; 1 << HASH_BITS];
    let hash = |at: usize| {
        let four = u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        (four.wrapping_mul(0x9e37_79b1) >> (32 - HASH_BITS)) as usize
    };
    let mut at = 0;
    while at < data.len() {
        let mut len = 0;
        let mut from = 0;
        if at + 4 <= data.len() {
            let last = core::mem::replace(&mut seen[hash(at)], at as u32 + 1) as usize;
            if last > 0 && at + 1 - last <= WINDOW {
                from = last - 1;
                len = data[at..].iter().zip(&data[from..]).take(LONGEST).take_while(|(a, b)| a == b).count();
            }
        }
        if len < 4 {
            bits.symbol(data[at].into());
            at += 1;
            continue;
        }
        bits.repeat(len, at - from);
        // Tomar nota de alguns do meio chega para apanhar o que se repete a seguir.
        for inside in (at + 1..at + len).step_by(8) {
            if inside + 4 <= data.len() {
                seen[hash(inside)] = inside as u32 + 1;
            }
        }
        at += len;
    }
    bits.symbol(256);
    bits.put(0, 7);
    let (mut a, mut b) = (1u32, 0u32);
    for part in data.chunks(5000) {
        for byte in part {
            a += u32::from(*byte);
            b += a;
        }
        (a, b) = (a % 65_521, b % 65_521);
    }
    bits.out.extend((b << 16 | a).to_be_bytes());
    bits.out
}

/// Uma parte do ficheiro: tamanho, nome, conteúdo e uma soma de controlo.
fn part(out: &mut Vec<u8>, name: &[u8; 4], content: &[u8]) {
    out.extend((content.len() as u32).to_be_bytes());
    out.extend(name);
    out.extend(content);
    let mut table = [0u32; 256];
    for (index, entry) in table.iter_mut().enumerate() {
        *entry = (0..8).fold(index as u32, |value, _| if value & 1 == 1 { value >> 1 ^ 0xedb8_8320 } else { value >> 1 });
    }
    let sum = name.iter().chain(content).fold(!0u32, |sum, byte| sum >> 8 ^ table[usize::from(sum as u8 ^ byte)]);
    out.extend((!sum).to_be_bytes());
}

/// Só guarda o que está pintado: o que tiver a cor do papel e estiver ligado à beira da
/// folha fica transparente. Dá pontos 0xAARRGGBB, para `png` com `see_through`.
pub fn without_paper(width: usize, pixels: &[u32], paper: u32) -> Vec<u32> {
    let mut out: Vec<u32> = pixels.iter().map(|dot| dot | 0xff00_0000).collect();
    let last = pixels.len() - width;
    let sides = (0..pixels.len()).step_by(width).flat_map(|start| [start, start + width - 1]);
    let mut waiting: Vec<usize> = (0..width).chain(last..pixels.len()).chain(sides).collect();
    while let Some(at) = waiting.pop() {
        if out[at] != paper | 0xff00_0000 {
            continue;
        }
        out[at] = 0;
        let x = at % width;
        let around = [(x > 0, at.wrapping_sub(1)), (x + 1 < width, at + 1), (at >= width, at.wrapping_sub(width)), (at < last, at + width)];
        waiting.extend(around.into_iter().filter(|(inside, next)| *inside && out[*next] >> 24 != 0).map(|(_, next)| next));
    }
    out
}

/// Os pontos são 0xRRGGBB, linha a linha, ou 0xAARRGGBB se tiver partes transparentes.
pub fn png(width: usize, pixels: &[u32], see_through: bool) -> Vec<u8> {
    let height = pixels.len() / width;
    let channels: &[u32] = if see_through { &[16, 8, 0, 24] } else { &[16, 8, 0] };
    let mut raw = Vec::with_capacity((width * channels.len() + 1) * height);
    for y in 0..height {
        // Cada linha é a diferença para a de cima: onde nada muda, fica tudo a zeros.
        raw.push(2);
        for x in 0..width {
            let here = pixels[y * width + x];
            let above = if y > 0 { pixels[(y - 1) * width + x] } else { 0 };
            raw.extend(channels.iter().map(|shift| ((here >> shift) as u8).wrapping_sub((above >> shift) as u8)));
        }
    }
    let mut out = Vec::from(*b"\x89PNG\r\n\x1a\n");
    let mut head = Vec::new();
    head.extend((width as u32).to_be_bytes());
    head.extend((height as u32).to_be_bytes());
    head.extend([8, if see_through { 6 } else { 2 }, 0, 0, 0]);
    part(&mut out, b"IHDR", &head);
    part(&mut out, b"IDAT", &zlib(&raw));
    part(&mut out, b"IEND", &[]);
    out
}
