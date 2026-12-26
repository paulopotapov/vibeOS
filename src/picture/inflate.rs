//! Descomprime dados "deflate", os das imagens PNG e dos ficheiros zip (RFC 1951).

use alloc::vec::Vec;

use super::bits::{Codes, Reader};

/// Com o cabeçalho "zlib", como nas PNG.
pub fn zlib(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let (head, rest) = data.split_first_chunk::<2>()?;
    let good = head[0] & 15 == 8 && u16::from_be_bytes(*head) % 31 == 0 && head[1] & 0x20 == 0;
    if good { inflate(rest, limit) } else { None }
}

/// Se os dados acabarem antes do tempo, devolve o que conseguiu.
pub fn inflate(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    inflate_into(data, limit, &mut out)?;
    Some(out)
}

/// O mesmo, mas se a meio vier um erro o que já se leu fica em `out`.
pub fn inflate_into(data: &[u8], limit: usize, out: &mut Vec<u8>) -> Option<()> {
    let mut reader = Reader::new(data);
    loop {
        let last = one_block(&mut reader, out, limit)?;
        if last || reader.is_past_the_end() || out.len() >= limit {
            return Some(());
        }
    }
}

/// Um bloco. Diz se era o último.
fn one_block(reader: &mut Reader, out: &mut Vec<u8>, limit: usize) -> Option<bool> {
    let last = reader.take(1) == 1;
    match reader.take(2) {
        0 => {
            // Bytes tal e qual, a começar num byte certo.
            reader.finish_byte();
            let len = reader.take(16);
            if reader.take(16) != len ^ 0xffff {
                return None;
            }
            for _ in 0..len {
                if reader.is_past_the_end() || out.len() == limit {
                    break;
                }
                out.push(reader.take(8) as u8);
            }
        }
        1 => {
            let mut lengths = [8; 288];
            lengths[144..256].fill(9);
            lengths[256..280].fill(7);
            block(reader, &Codes::from_lengths(&lengths)?, &Codes::from_lengths(&[5; 30])?, out, limit)?;
        }
        2 => {
            let (letters, distances) = read_codes(reader)?;
            block(reader, &letters, &distances, out, limit)?;
        }
        _ => return None,
    }
    Some(last)
}

#[allow(dead_code)] // Só o navegador.
/// Descomprime o que vai chegando, bloco a bloco: um bloco que ainda não veio inteiro tenta-se
/// outra vez quando houver mais.
#[derive(Default)]
pub struct Inflater {
    /// O que falta, a partir do byte em que vai o próximo bloco, e quantos bits dele já foram.
    data: Vec<u8>,
    skip: u32,
    /// O que já saiu, de que os blocos seguintes podem repetir bocados.
    past: Vec<u8>,
    pub is_done: bool,
}

/// Quanto se pode ir buscar atrás.
#[allow(dead_code)] // Só o navegador.
const WINDOW: usize = 32 << 10;

#[allow(dead_code)] // Só o navegador.
impl Inflater {
    pub fn push(&mut self, data: &[u8]) {
        self.data.extend_from_slice(data);
    }

    /// Junta a `out` o que já se consegue ler. `None` se vier estragado.
    pub fn pull(&mut self, out: &mut Vec<u8>, limit: usize) -> Option<()> {
        let start = self.past.len();
        let mut used = 0;
        while !self.is_done {
            let rest = &self.data[used..];
            let mut reader = Reader::new(rest);
            reader.take(self.skip);
            let before = self.past.len();
            let result = one_block(&mut reader, &mut self.past, before + limit);
            let taken = reader.consumed();
            if result.is_none() || taken > rest.len() * 8 {
                self.past.truncate(before);
                // Perto do fim, um erro ainda pode ser só o que falta.
                if result.is_none() && taken + 64 < rest.len() * 8 {
                    return None;
                }
                break;
            }
            self.is_done = result == Some(true);
            used += taken / 8;
            self.skip = (taken % 8) as u32;
        }
        self.data.drain(..used);
        out.extend_from_slice(&self.past[start..]);
        if self.past.len() > WINDOW {
            self.past.drain(..self.past.len() - WINDOW);
        }
        Some(())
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
