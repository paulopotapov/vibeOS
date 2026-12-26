//! Bits soltos, e códigos de Huffman: os símbolos que aparecem mais gastam menos bits.

use alloc::vec::Vec;

/// Os códigos até este tamanho leem-se de uma vez, numa tabela.
const QUICK: usize = 9;

pub struct Codes {
    /// Para cada começo possível: símbolo << 4 | tamanho. Zero se for mais comprido.
    quick: Vec<u16>,
    /// Quantos códigos há de cada tamanho, e os símbolos por ordem.
    counts: [u16; 17],
    symbols: Vec<u16>,
}

impl Codes {
    /// `counts[n]` são quantos códigos têm n bits, e `symbols` vêm por essa ordem.
    pub fn new(counts: [u16; 17], symbols: Vec<u16>) -> Option<Self> {
        let mut quick = Vec::from([0; 1 << QUICK]);
        let (mut code, mut index) = (0usize, 0);
        for len in 1..=16 {
            code <<= 1;
            for _ in 0..counts[len] {
                // Mais códigos do que cabem neste tamanho.
                if code >> len != 0 {
                    return None;
                }
                let symbol = *symbols.get(index)?;
                if len <= QUICK {
                    let spare = QUICK - len;
                    quick[code << spare..(code + 1) << spare].fill(symbol << 4 | len as u16);
                }
                code += 1;
                index += 1;
            }
        }
        (index == symbols.len()).then_some(Self { quick, counts, symbols })
    }

    /// O mesmo, a partir do tamanho do código de cada símbolo.
    pub fn from_lengths(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0; 17];
        for len in lengths.iter().filter(|len| **len > 0) {
            counts[usize::from(*len)] += 1;
        }
        let symbols = (1..=16).flat_map(|wanted| {
            lengths.iter().enumerate().filter(move |(_, len)| **len == wanted).map(|(symbol, _)| symbol as u16)
        });
        Self::new(counts, symbols.collect())
    }

    /// Procura o código com que começam estes 16 bits. Devolve o símbolo e o tamanho.
    pub fn find(&self, bits: u16) -> Option<(u16, u32)> {
        let entry = self.quick[usize::from(bits) >> (16 - QUICK)];
        if entry != 0 {
            return Some((entry >> 4, u32::from(entry & 15)));
        }
        let (mut first, mut index) = (0u32, 0u32);
        for len in 1..=16 {
            let count = u32::from(self.counts[len]);
            let code = u32::from(bits) >> (16 - len);
            if code < first + count {
                let symbol = self.symbols[(index + code - first) as usize];
                return Some((symbol, len as u32));
            }
            index += count;
            first = (first + count) << 1;
        }
        None
    }
}

/// Bits lidos a começar pelos de baixo de cada byte. Depois do fim só há zeros.
pub struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    bits: u64,
    count: u32,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0, bits: 0, count: 0 }
    }

    /// Ficam sempre pelo menos 32 à mão.
    fn fill(&mut self) {
        if self.count > 32 {
            return;
        }
        if let Some(four) = self.data.get(self.at..).and_then(|rest| rest.first_chunk::<4>()) {
            self.bits |= u64::from(u32::from_le_bytes(*four)) << self.count;
            self.at += 4;
            self.count += 32;
            return;
        }
        while self.count <= 56 {
            self.bits |= u64::from(self.data.get(self.at).copied().unwrap_or(0)) << self.count;
            self.at += 1;
            self.count += 8;
        }
    }

    pub fn take(&mut self, count: u32) -> usize {
        self.fill();
        let value = self.bits & ((1 << count) - 1);
        self.bits >>= count;
        self.count -= count;
        value as usize
    }

    pub fn symbol(&mut self, codes: &Codes) -> Option<usize> {
        self.fill();
        // Aqui os códigos vêm ao contrário do resto dos números.
        let (symbol, len) = codes.find((self.bits as u16).reverse_bits())?;
        self.bits >>= len;
        self.count -= len;
        Some(symbol.into())
    }

    /// Quantos bits já se leram.
    #[allow(dead_code)] // Só para o que chega aos bocados.
    pub fn consumed(&self) -> usize {
        self.at * 8 - self.count as usize
    }

    /// Salta o que falta do byte em que vai.
    pub fn finish_byte(&mut self) {
        self.take(self.count % 8);
    }

    /// Verdade se já se leram mais bits do que havia.
    pub fn is_past_the_end(&self) -> bool {
        self.at * 8 > self.data.len() * 8 + self.count as usize
    }
}
