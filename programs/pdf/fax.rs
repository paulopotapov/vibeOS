//! Páginas digitalizadas a preto e branco, guardadas como os faxes: cada linha diz quantos
//! pontos seguidos são brancos e quantos pretos, ou só o que mudou da linha de cima.

use alloc::vec::Vec;

use super::things::{Map, Thing};

/// Os códigos de cada quantidade: de 0 a 63, depois de 64 em 64 até 1728.
const WHITE: &str = "00110101 000111 0111 1000 1011 1100 1110 1111 10011 10100 00111 01000 001000 000011 110100 110101 101010 101011 0100111 0001100 0001000 0010111 0000011 0000100 0101000 0101011 0010011 0100100 0011000 00000010 00000011 00011010 00011011 00010010 00010011 00010100 00010101 00010110 00010111 00101000 00101001 00101010 00101011 00101100 00101101 00000100 00000101 00001010 00001011 01010010 01010011 01010100 01010101 00100100 00100101 01011000 01011001 01011010 01011011 01001010 01001011 00110010 00110011 00110100 11011 10010 010111 0110111 00110110 00110111 01100100 01100101 01101000 01100111 011001100 011001101 011010010 011010011 011010100 011010101 011010110 011010111 011011000 011011001 011011010 011011011 010011000 010011001 010011010 011000 010011011";
const BLACK: &str = "0000110111 010 11 10 011 0011 0010 00011 000101 000100 0000100 0000101 0000111 00000100 00000111 000011000 0000010111 0000011000 0000001000 00001100111 00001101000 00001101100 00000110111 00000101000 00000010111 00000011000 000011001010 000011001011 000011001100 000011001101 000001101000 000001101001 000001101010 000001101011 000011010010 000011010011 000011010100 000011010101 000011010110 000011010111 000001101100 000001101101 000011011010 000011011011 000001010100 000001010101 000001010110 000001010111 000001100100 000001100101 000001010010 000001010011 000000100100 000000110111 000000111000 000000100111 000000101000 000001011000 000001011001 000000101011 000000101100 000001011010 000001100110 000001100111 0000001111 000011001000 000011001001 000001011011 000000110011 000000110100 000000110101 0000001101100 0000001101101 0000001001010 0000001001011 0000001001100 0000001001101 0000001110010 0000001110011 0000001110100 0000001110101 0000001110110 0000001110111 0000001010010 0000001010011 0000001010100 0000001010101 0000001011010 0000001011011 0000001100100 0000001100101";
/// De 1792 a 2560, para as duas cores.
const LONG: &str = "00000001000 00000001100 00000001101 000000010010 000000010011 000000010100 000000010101 000000010110 000000010111 000000011100 000000011101 000000011110 000000011111";
const MOST: usize = 13;

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    /// Os próximos `count` bits, sem os gastar.
    fn peek(&self, count: usize) -> usize {
        let byte = |at: usize| usize::from(self.data.get(self.at / 8 + at).copied().unwrap_or(0));
        let four = byte(0) << 24 | byte(1) << 16 | byte(2) << 8 | byte(3);
        four >> (32 - count - self.at % 8) & ((1 << count) - 1)
    }

    fn eat(&mut self, code: usize, count: usize) -> bool {
        let is = self.peek(count) == code;
        self.at += if is { count } else { 0 };
        is
    }

    /// Salta uma marca de fim de linha: onze zeros, ou mais, e um.
    fn mark(&mut self) -> bool {
        if self.is_over() || self.peek(11) != 0 {
            return false;
        }
        while !self.is_over() && self.peek(1) == 0 {
            self.at += 1;
        }
        self.at += 1;
        true
    }

    fn is_over(&self) -> bool {
        self.at >= 8 * self.data.len()
    }
}

/// Para cada treze bits: quantos pontos são, e quantos bits se gastam.
fn table(codes: &str) -> Vec<(u16, u8)> {
    let mut out = alloc::vec![(0, 0); 1 << MOST];
    let runs = |at: usize| if at < 64 { at } else { (at - 63) * 64 };
    let long = LONG.split(' ').enumerate().map(|(at, code)| (1792 + 64 * at, code));
    for (run, code) in codes.split(' ').enumerate().map(|(at, code)| (runs(at), code)).chain(long) {
        let value = usize::from_str_radix(code, 2).unwrap_or(0) << (MOST - code.len());
        out[value..value + (1 << (MOST - code.len()))].fill((run as u16, code.len() as u8));
    }
    out
}

/// Quantos pontos seguidos da mesma cor.
fn run(bits: &mut Bits, table: &[(u16, u8)]) -> Option<usize> {
    let mut all = 0;
    loop {
        let (run, len) = table[bits.peek(MOST)];
        if len == 0 {
            return None;
        }
        bits.at += usize::from(len);
        all += usize::from(run);
        if run < 64 {
            return Some(all);
        }
    }
}

/// Um bit por ponto, com as linhas a começar num byte certo.
pub fn open(data: &[u8], options: &Map, height: usize) -> Vec<u8> {
    let whole = |name: &str, usual: i64| options.raw(name).whole().unwrap_or(usual);
    let is_on = |name: &str| *options.raw(name) == Thing::Yes(true);
    let (kind, columns) = (whole("K", 0), whole("Columns", 1728).clamp(1, 1 << 16) as usize);
    let rows = if whole("Rows", 0) > 0 { whole("Rows", 0) as usize } else { height };
    let (is_black_one, is_aligned) = (is_on("BlackIs1"), is_on("EncodedByteAlign"));
    let (white, black) = (table(WHITE), table(BLACK));
    let mut bits = Bits { data, at: 0 };
    let line = columns.div_ceil(8);
    let mut out: Vec<u8> = Vec::new();
    // Onde muda a cor na linha de cima, e nesta. A primeira de cima é toda branca.
    let mut above: Vec<usize> = Vec::new();
    while out.len() < rows.min(1 << 16) * line && !bits.is_over() {
        if is_aligned {
            bits.at = bits.at.next_multiple_of(8);
        }
        // Uma marca no princípio de cada linha; duas seguidas são o fim de tudo. Com K
        // positivo, a seguir vem um bit que diz se a linha se conta a partir da de cima.
        let (mut marks, mut is_flat) = (0, kind == 0);
        while bits.mark() {
            marks += 1;
            if kind > 0 {
                is_flat = bits.eat(1, 1) || !bits.eat(0, 1);
            }
        }
        if marks >= 2 || kind < 0 && marks > 0 {
            break;
        }
        let mut here: Vec<usize> = Vec::new();
        let is_good = if is_flat { flat(&mut bits, &white, &black, columns, &mut here) } else { from_above(&mut bits, &white, &black, columns, &above, &mut here) };
        let row = out.len();
        out.resize(row + line, if is_black_one { 0 } else { 255 });
        for pair in here.chunks(2) {
            let (from, to) = (pair[0].min(columns), pair.get(1).copied().unwrap_or(columns).min(columns));
            for x in from..to {
                out[row + x / 8] ^= 0x80 >> (x % 8);
            }
        }
        above = here;
        if is_good.is_none() {
            if kind < 0 {
                break;
            }
            // Salta para a marca seguinte.
            while !bits.is_over() && bits.peek(12) != 1 {
                bits.at += 1;
            }
        }
    }
    // O que faltar fica branco.
    if height > 0 {
        out.resize(height * line, if is_black_one { 0 } else { 255 });
    }
    out
}

fn flat(bits: &mut Bits, white: &[(u16, u8)], black: &[(u16, u8)], columns: usize, here: &mut Vec<usize>) -> Option<()> {
    let (mut x, mut is_black) = (0, false);
    while x < columns {
        x += run(bits, if is_black { black } else { white })?;
        here.push(x);
        is_black = !is_black;
    }
    Some(())
}

fn from_above(bits: &mut Bits, white: &[(u16, u8)], black: &[(u16, u8)], columns: usize, above: &[usize], here: &mut Vec<usize>) -> Option<()> {
    let (mut x, mut is_black, mut is_first) = (0, false, true);
    while x < columns {
        // A primeira mudança de cima depois daqui, para a cor contrária a esta, e a seguinte.
        let mut at = above.partition_point(|change| if is_first { *change < x } else { *change <= x });
        if (at % 2 == 1) != is_black {
            at += 1;
        }
        let one = above.get(at).copied().unwrap_or(columns);
        let two = above.get(at + 1).copied().unwrap_or(columns);
        let shift = if bits.eat(1, 1) {
            0
        } else if bits.eat(0b001, 3) {
            let first = run(bits, if is_black { black } else { white })?;
            let second = run(bits, if is_black { white } else { black })?;
            here.push(x + first);
            x += first + second;
            here.push(x);
            is_first = false;
            continue;
        } else if bits.eat(0b0001, 4) {
            // Continua com a mesma cor.
            x = two;
            is_first = false;
            continue;
        } else {
            let codes = [(0b011, 3, 1), (0b010, 3, -1), (0b000011, 6, 2), (0b000010, 6, -2), (0b0000011, 7, 3), (0b0000010, 7, -3)];
            codes.into_iter().find(|(code, count, _)| bits.eat(*code, *count))?.2
        };
        x = one.checked_add_signed(shift)?;
        if here.last().is_some_and(|last| x < *last) {
            return None;
        }
        here.push(x);
        is_black = !is_black;
        is_first = false;
    }
    Some(())
}
