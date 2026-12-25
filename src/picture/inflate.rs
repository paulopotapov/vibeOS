//! Descomprime dados "deflate", os das imagens PNG e dos ficheiros zip (RFC 1951).

use alloc::vec::Vec;

use super::bits::Codes;

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    bits: u64,
    count: u32,
}

impl Reader<'_> {
    /// Depois do fim só há zeros. Quem passar muito disso está estragado.
    fn fill(&mut self) {
        while self.count <= 56 {
            self.bits |= u64::from(self.data.get(self.at).copied().unwrap_or(0)) << self.count;
            self.at += 1;
            self.count += 8;
        }
    }

    fn take(&mut self, count: u32) -> usize {
        self.fill();
        let value = self.bits & ((1 << count) - 1);
        self.bits >>= count;
        self.count -= count;
        value as usize
    }

    fn symbol(&mut self, codes: &Codes) -> Option<usize> {
        self.fill();
        // Aqui os códigos vêm ao contrário do resto dos números.
        let (symbol, len) = codes.find((self.bits as u16).reverse_bits())?;
        self.bits >>= len;
        self.count -= len;
        Some(symbol.into())
    }

    fn is_past_the_end(&self) -> bool {
        self.at > self.data.len() + 8
    }
}

/// Com o cabeçalho "zlib", como nas PNG.
pub fn zlib(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let (head, rest) = data.split_first_chunk::<2>()?;
    let good = head[0] & 15 == 8 && u16::from_be_bytes(*head) % 31 == 0 && head[1] & 0x20 == 0;
    if good { inflate(rest, limit) } else { None }
}

/// Se os dados acabarem antes do tempo, devolve o que conseguiu.
pub fn inflate(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut reader = Reader { data, at: 0, bits: 0, count: 0 };
    let mut out = Vec::new();
    loop {
        let last = reader.take(1) == 1;
        match reader.take(2) {
            0 => {
                // Bytes tal e qual, a começar num byte certo.
                reader.take(reader.count % 8);
                let len = reader.take(16);
                if reader.take(16) != len ^ 0xffff {
                    return None;
                }
                for _ in 0..len {
                    if reader.is_past_the_end() || out.len() == limit {
                        return Some(out);
                    }
                    out.push(reader.take(8) as u8);
                }
            }
            1 => {
                let mut lengths = [8; 288];
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                block(&mut reader, &Codes::from_lengths(&lengths)?, &Codes::from_lengths(&[5; 30])?, &mut out, limit)?;
            }
            2 => {
                let (letters, distances) = read_codes(&mut reader)?;
                block(&mut reader, &letters, &distances, &mut out, limit)?;
            }
            _ => return None,
        }
        if last || reader.is_past_the_end() || out.len() >= limit {
            return Some(out);
        }
    }
}

/// Os códigos deste bloco também vêm comprimidos.
fn read_codes(reader: &mut Reader) -> Option<(Codes, Codes)> {
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let (letters, distances) = (reader.take(5) + 257, reader.take(5) + 1);
    let count = reader.take(4) + 4;
    let mut small = [0; 19];
    ORDER[..count].iter().for_each(|place| small[*place] = reader.take(3) as u8);
    let small = Codes::from_lengths(&small)?;
    let mut lengths = Vec::new();
    while lengths.len() < letters + distances {
        let (value, times) = match reader.symbol(&small)? {
            16 => (*lengths.last()?, 3 + reader.take(2)),
            17 => (0, 3 + reader.take(3)),
            18 => (0, 11 + reader.take(7)),
            len => (len as u8, 1),
        };
        lengths.resize(lengths.len() + times, value);
    }
    if lengths.len() != letters + distances {
        return None;
    }
    Some((Codes::from_lengths(&lengths[..letters])?, Codes::from_lengths(&lengths[letters..])?))
}

/// Letras soltas e repetições do que já se escreveu.
fn block(reader: &mut Reader, letters: &Codes, distances: &Codes, out: &mut Vec<u8>, limit: usize) -> Option<()> {
    loop {
        if reader.is_past_the_end() || out.len() >= limit {
            return Some(());
        }
        let symbol = reader.symbol(letters)?;
        let len = match symbol {
            0..=255 => {
                out.push(symbol as u8);
                continue;
            }
            256 => return Some(()),
            257..=264 => symbol - 254,
            265..=284 => {
                let extra = (symbol - 261) / 4;
                (4 + (symbol - 265) % 4 << extra) + 3 + reader.take(extra as u32)
            }
            285 => 258,
            _ => return None,
        };
        let distance = match reader.symbol(distances)? {
            code @ 0..=3 => code + 1,
            code @ 4..=29 => {
                let extra = code / 2 - 1;
                (2 + code % 2 << extra) + 1 + reader.take(extra as u32)
            }
            _ => return None,
        };
        let start = out.len().checked_sub(distance)?;
        // Pode repetir-se a si próprio, por isso vai byte a byte.
        for index in start..start + len.min(limit - out.len()) {
            out.push(out[index]);
        }
    }
}
