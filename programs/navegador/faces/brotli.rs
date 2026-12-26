//! Descomprime dados "brotli" (RFC 7932), os de dentro das letras WOFF2. É parecido com o
//! "deflate" das PNG, mas traz um dicionário de palavras já feito (`brotli.bin`) e muda de
//! códigos conforme o que vem antes.

use alloc::vec::Vec;

use crate::picture::bits::Codes;

/// As palavras do dicionário, das de 4 letras às de 24, todas encostadas.
static WORDS: &[u8; 122_784] = include_bytes!("brotli.bin");
/// Quantas palavras há de cada tamanho: 1 << isto.
const COUNTS: [u8; 25] = [0, 0, 0, 0, 10, 10, 11, 11, 10, 10, 10, 10, 10, 9, 9, 8, 7, 7, 8, 7, 7, 6, 6, 5, 5];

/// As voltas que se dão a uma palavra do dicionário: o que leva antes, o que lhe acontece, e o
/// que leva depois. Um número tira letras do princípio, um negativo tira-as do fim, e estes
/// dois põem maiúsculas.
const FIRST_UP: i8 = 10;
const ALL_UP: i8 = 11;
#[rustfmt::skip]
const TURNS: [(&str, i8, &str); 121] = [
    ("", 0, ""), ("", 0, " "), (" ", 0, " "), ("", 1, ""), ("", 10, " "), ("", 0, " the "), (" ", 0, ""), ("s ", 0, " "), ("", 0, " of "),
    ("", 10, ""), ("", 0, " and "), ("", 2, ""), ("", -1, ""), (", ", 0, " "), ("", 0, ", "), (" ", 10, " "), ("", 0, " in "), ("", 0, " to "),
    ("e ", 0, " "), ("", 0, "\""), ("", 0, "."), ("", 0, "\">"), ("", 0, "\n"), ("", -3, ""), ("", 0, "]"), ("", 0, " for "), ("", 3, ""),
    ("", -2, ""), ("", 0, " a "), ("", 0, " that "), (" ", 10, ""), ("", 0, ". "), (".", 0, ""), (" ", 0, ", "), ("", 4, ""), ("", 0, " with "),
    ("", 0, "'"), ("", 0, " from "), ("", 0, " by "), ("", 5, ""), ("", 6, ""), (" the ", 0, ""), ("", -4, ""), ("", 0, ". The "), ("", 11, ""),
    ("", 0, " on "), ("", 0, " as "), ("", 0, " is "), ("", -7, ""), ("", -1, "ing "), ("", 0, "\n\t"), ("", 0, ":"), (" ", 0, ". "), ("", 0, "ed "),
    ("", 9, ""), ("", 7, ""), ("", -6, ""), ("", 0, "("), ("", 10, ", "), ("", -8, ""), ("", 0, " at "), ("", 0, "ly "), (" the ", 0, " of "),
    ("", -5, ""), ("", -9, ""), (" ", 10, ", "), ("", 10, "\""), (".", 0, "("), ("", 11, " "), ("", 10, "\">"), ("", 0, "=\""), (" ", 0, "."),
    (".com/", 0, ""), (" the ", 0, " of the "), ("", 10, "'"), ("", 0, ". This "), ("", 0, ","), (".", 0, " "), ("", 10, "("), ("", 10, "."),
    ("", 0, " not "), (" ", 0, "=\""), ("", 0, "er "), (" ", 11, " "), ("", 0, "al "), (" ", 11, ""), ("", 0, "='"), ("", 11, "\""), ("", 10, ". "),
    (" ", 0, "("), ("", 0, "ful "), (" ", 10, ". "), ("", 0, "ive "), ("", 0, "less "), ("", 11, "'"), ("", 0, "est "), (" ", 10, "."),
    ("", 11, "\">"), (" ", 0, "='"), ("", 10, ","), ("", 0, "ize "), ("", 11, "."), ("\u{a0}", 0, ""), (" ", 0, ","), ("", 10, "=\""),
    ("", 11, "=\""), ("", 0, "ous "), ("", 11, ", "), ("", 10, "='"), (" ", 10, ","), (" ", 11, "=\""), (" ", 11, ", "), ("", 11, ","),
    ("", 11, "("), ("", 11, ". "), (" ", 11, "."), ("", 11, "='"), (" ", 11, ". "), (" ", 10, "=\""), (" ", 11, "='"), (" ", 10, "='"),
];

/// Os tamanhos: a partir de que número, e quantos bits se somam.
#[rustfmt::skip]
const INSERTS: [(u32, u32); 24] = [
    (0, 0), (1, 0), (2, 0), (3, 0), (4, 0), (5, 0), (6, 1), (8, 1), (10, 2), (14, 2), (18, 3), (26, 3), (34, 4), (50, 4), (66, 5), (98, 5),
    (130, 6), (194, 7), (322, 8), (578, 9), (1090, 10), (2114, 12), (6210, 14), (22594, 24),
];
#[rustfmt::skip]
const COPIES: [(u32, u32); 24] = [
    (2, 0), (3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0), (10, 1), (12, 1), (14, 2), (18, 2), (22, 3), (30, 3), (38, 4), (54, 4),
    (70, 5), (102, 5), (134, 6), (198, 7), (326, 8), (582, 9), (1094, 10), (2118, 24),
];
#[rustfmt::skip]
const RUNS: [(u32, u32); 26] = [
    (1, 2), (5, 2), (9, 2), (13, 2), (17, 3), (25, 3), (33, 3), (41, 3), (49, 4), (65, 4), (81, 4), (97, 4), (113, 5), (145, 5), (177, 5),
    (209, 5), (241, 6), (305, 6), (369, 7), (497, 8), (753, 9), (1265, 10), (2289, 11), (4337, 12), (8433, 13), (16625, 24),
];

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    bits: u64,
    count: u32,
}

/// Um código, ou o único símbolo que há, que então não gasta bits nenhuns.
enum Code {
    One(u16),
    Many(Codes),
}

impl Reader<'_> {
    fn fill(&mut self) {
        while self.count <= 56 {
            self.bits |= u64::from(self.data.get(self.at).copied().unwrap_or(0)) << self.count;
            self.at += 1;
            self.count += 8;
        }
    }

    fn take(&mut self, count: u32) -> u32 {
        self.fill();
        let value = self.bits & ((1 << count) - 1);
        self.bits >>= count;
        self.count -= count;
        value as u32
    }

    fn sized(&mut self, (from, extra): (u32, u32)) -> usize {
        (from + self.take(extra)) as usize
    }

    fn symbol(&mut self, code: &Code) -> Option<usize> {
        let codes = match code {
            Code::One(symbol) => return Some((*symbol).into()),
            Code::Many(codes) => codes,
        };
        self.fill();
        let (symbol, len) = codes.find((self.bits as u16).reverse_bits())?;
        self.bits >>= len;
        self.count -= len;
        Some(symbol.into())
    }

    fn is_past_the_end(&self) -> bool {
        self.at > self.data.len() + 8
    }

    /// Um número de 1 a 256.
    fn small(&mut self) -> usize {
        if self.take(1) == 0 {
            return 1;
        }
        let bits = self.take(3);
        1 + (1 << bits) + self.take(bits) as usize
    }

    /// O código de um alfabeto deste tamanho.
    fn code(&mut self, size: usize) -> Option<Code> {
        let kind = self.take(2);
        let mut lengths = alloc::vec![0u8; size];
        if kind == 1 {
            // Até quatro símbolos, ditos um a um.
            let count = self.take(2) as usize + 1;
            let bits = usize::BITS - (size - 1).leading_zeros();
            let mut symbols = [0usize; 4];
            for symbol in &mut symbols[..count] {
                *symbol = self.take(bits) as usize;
            }
            let sizes = match count {
                1 => return (symbols[0] < size).then_some(Code::One(symbols[0] as u16)),
                2 => [1, 1, 0, 0],
                3 => [1, 2, 2, 0],
                _ if self.take(1) == 0 => [2, 2, 2, 2],
                _ => [1, 2, 3, 3],
            };
            for (symbol, len) in symbols[..count].iter().zip(sizes) {
                let place = lengths.get_mut(*symbol).filter(|place| **place == 0)?;
                *place = len;
            }
            return Codes::from_lengths(&lengths).map(Code::Many);
        }
        // Os tamanhos dos códigos também vêm em código, e os desse vêm nestes quatro bits.
        const ORDER: [usize; 18] = [1, 2, 3, 4, 0, 5, 17, 6, 16, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        const STEPS: [(u8, u32); 16] =
            [(0, 2), (4, 2), (3, 2), (2, 3), (0, 2), (4, 2), (3, 2), (1, 4), (0, 2), (4, 2), (3, 2), (2, 3), (0, 2), (4, 2), (3, 2), (5, 4)];
        let mut small = [0u8; 18];
        let mut room = 32i32;
        for place in &ORDER[kind as usize..] {
            if room <= 0 {
                break;
            }
            self.fill();
            let (len, used) = STEPS[self.bits as usize & 15];
            self.take(used);
            small[*place] = len;
            room -= if len > 0 { 32 >> len } else { 0 };
        }
        let mut used = small.iter().enumerate().filter(|(_, len)| **len > 0).map(|(at, _)| at);
        let code = match (used.next()?, used.next()) {
            (one, None) => Code::One(one as u16),
            _ if room == 0 => Code::Many(Codes::from_lengths(&small)?),
            _ => return None,
        };
        let (mut at, mut room, mut before) = (0, 32768i32, 8u8);
        // Repetições seguidas juntam-se numa só, maior.
        let (mut repeat, mut repeated) = (0usize, 0u8);
        while at < size && room > 0 {
            let symbol = self.symbol(&code)?;
            if symbol < 16 {
                repeat = 0;
                lengths[at] = symbol as u8;
                at += 1;
                if symbol > 0 {
                    before = symbol as u8;
                    room -= 32768 >> symbol;
                }
                continue;
            }
            let (len, extra) = if symbol == 16 { (before, 2) } else { (0, 3) };
            if len != repeated {
                (repeat, repeated) = (0, len);
            }
            let old = repeat;
            if repeat > 0 {
                repeat = (repeat - 2) << extra;
            }
            repeat += 3 + self.take(extra) as usize;
            let more = repeat - old;
            lengths.get_mut(at..at + more)?.fill(len);
            at += more;
            room -= if len > 0 { (more as i32) << (15 - len) } else { 0 };
        }
        let mut used = lengths.iter().enumerate().filter(|(_, len)| **len > 0).map(|(at, _)| at);
        match (used.next()?, used.next()) {
            (one, None) => Some(Code::One(one as u16)),
            _ if room == 0 => Codes::from_lengths(&lengths).map(Code::Many),
            _ => None,
        }
    }

    /// Que código se usa em cada situação.
    fn map(&mut self, size: usize) -> Option<(Vec<u8>, usize)> {
        let codes = self.small();
        if codes == 1 {
            return Some((alloc::vec![0; size], 1));
        }
        let longest = if self.take(1) == 1 { self.take(4) as usize + 1 } else { 0 };
        let code = self.code(codes + longest)?;
        let mut map = Vec::with_capacity(size);
        while map.len() < size {
            match self.symbol(&code)? {
                0 => map.push(0),
                run if run <= longest => map.resize(map.len() + (1 << run) + self.take(run as u32) as usize, 0),
                symbol => map.push((symbol - longest) as u8),
            }
        }
        if map.len() != size {
            return None;
        }
        if self.take(1) == 1 {
            // Cada um diz quão recente é, e passa para a frente da fila.
            let mut line: Vec<u8> = (0..=255).collect();
            for one in &mut map {
                let at = usize::from(*one);
                *one = line[at];
                line[..=at].rotate_right(1);
            }
        }
        Some((map, codes))
    }
}

/// Os bocados em que muda o código: qual se usa agora e quanto falta para mudar.
struct Turns {
    count: usize,
    codes: Option<(Code, Code)>,
    now: usize,
    before: usize,
    left: usize,
}

impl Turns {
    fn read(reader: &mut Reader<'_>) -> Option<Self> {
        let count = reader.small();
        let mut turns = Turns { count, codes: None, now: 0, before: 1, left: usize::MAX };
        if count > 1 {
            let codes = (reader.code(count + 2)?, reader.code(26)?);
            turns.left = reader.symbol(&codes.1).map(|run| reader.sized(RUNS[run]))?;
            turns.codes = Some(codes);
        }
        Some(turns)
    }

    /// Mais um. Se este bocado já acabou, passa ao seguinte.
    fn step(&mut self, reader: &mut Reader<'_>) -> Option<()> {
        if self.left == 0 {
            let codes = self.codes.as_ref()?;
            let next = match reader.symbol(&codes.0)? {
                0 => self.before,
                1 => (self.now + 1) % self.count,
                code => code - 2,
            };
            (self.before, self.now) = (self.now, next);
            self.left = reader.symbol(&codes.1).map(|run| reader.sized(RUNS[run]))?;
        }
        self.left -= 1;
        Some(())
    }
}

/// O que as duas letras de trás dizem da que aí vem, em cada uma das quatro maneiras de ver.
fn context(way: u32, last: u8, other: u8) -> usize {
    /// Do espaço ao til: que espécie de letra é.
    const KINDS: &[u8; 96] = b"2343353467338393;;;;;;;;;;886:733<===<===<=====<=====<=====637333>???>???>?????>?????>?????63730";
    let signed = |byte: u8| match byte {
        0 => 0,
        1..=15 => 1,
        16..=63 => 2,
        64..=127 => 3,
        128..=191 => 4,
        192..=239 => 5,
        240..=254 => 6,
        255 => 7,
    };
    let context = match way {
        0 => last & 63,
        1 => last >> 2,
        2 => {
            let first = match last {
                b'\t' | b'\n' | b'\r' => 4,
                32..=127 => (KINDS[usize::from(last) - 32] - b'0') * 4,
                128..=191 => last & 1,
                192..=255 => 2 + (last & 1),
                _ => 0,
            };
            first
                | match other {
                    b'0'..=b'9' | b'A'..=b'Z' | 224..=255 => 2,
                    b'a'..=b'z' => 3,
                    33..=126 => 1,
                    _ => 0,
                }
        }
        _ => signed(last) << 3 | signed(other),
    };
    context.into()
}

/// Uma palavra do dicionário, com a volta que lhe dão.
fn word(len: usize, number: usize, out: &mut Vec<u8>) -> Option<()> {
    let bits = u32::from(*COUNTS.get(len).filter(|_| len >= 4)?);
    let first: usize = (4..len).map(|len| len << COUNTS[len]).sum();
    let at = first + (number & ((1 << bits) - 1)) * len;
    let mut word = WORDS.get(at..at + len)?;
    let (before, turn, after) = TURNS.get(number >> bits)?;
    out.extend_from_slice(before.as_bytes());
    match *turn {
        FIRST_UP | ALL_UP => {}
        less @ 0.. => word = &word[(less as usize).min(len)..],
        less => word = &word[..len.saturating_sub(usize::from(less.unsigned_abs()))],
    }
    let start = out.len();
    out.extend_from_slice(word);
    if matches!(*turn, FIRST_UP | ALL_UP) {
        let letters = &mut out[start..];
        let mut at = 0;
        while at < letters.len() {
            let (step, change) = match letters[at] {
                b'a'..=b'z' => (1, 32),
                0..=0xbf => (1, 0),
                0xc0..=0xdf => (2, 32),
                _ => (3, 5),
            };
            if let Some(letter) = letters.get_mut(at + step - 1) {
                *letter ^= change;
            }
            at += step;
            if *turn == FIRST_UP {
                break;
            }
        }
    }
    out.extend_from_slice(after.as_bytes());
    Some(())
}

/// Nada se vier estragado, ou se der mais do que `limit`.
pub fn unpack(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut reader = Reader { data, at: 0, bits: 0, count: 0 };
    let window = window(&mut reader)?;
    let mut out = Vec::new();
    let mut recent = [4, 11, 15, 16];
    while !meta_block(&mut reader, &mut out, limit, window, &mut recent)? {}
    Some(out)
}

/// Até onde se pode ir buscar atrás.
fn window(reader: &mut Reader<'_>) -> Option<usize> {
    let bits = match reader.take(1) {
        0 => 16,
        _ => match reader.take(3) {
            0 => match reader.take(3) {
                0 => 17,
                1 => return None,
                more => 8 + more,
            },
            more => 17 + more,
        },
    };
    Some((1 << bits) - 16)
}

/// Um dos grandes blocos. Diz se era o último.
fn meta_block(reader: &mut Reader<'_>, out: &mut Vec<u8>, limit: usize, window: usize, recent: &mut [usize; 4]) -> Option<bool> {
    let is_last = reader.take(1) == 1;
    if is_last && reader.take(1) == 1 {
        return Some(true);
    }
    let size = match reader.take(2) {
        3 => {
            // Um bocado que não é para aqui.
            if reader.take(1) != 0 {
                return None;
            }
            let bytes = reader.take(2);
            let skip = if bytes > 0 { reader.take(8 * bytes) as usize + 1 } else { 0 };
            reader.take(reader.count % 8);
            for _ in 0..skip {
                if reader.is_past_the_end() {
                    return None;
                }
                reader.take(8);
            }
            return Some(is_last);
        }
        more => reader.take(16 + 4 * more) as usize + 1,
    };
    let end = out.len() + size;
    if end > limit {
        return None;
    }
    if !is_last && reader.take(1) == 1 {
        reader.take(reader.count % 8);
        for _ in 0..size {
            if reader.is_past_the_end() {
                return None;
            }
            out.push(reader.take(8) as u8);
        }
        return Some(false);
    }
    block(reader, out, end, window, recent)?;
    Some(is_last)
}

/// Descomprime o que vai chegando, um grande bloco de cada vez: o que ainda não veio inteiro
/// tenta-se outra vez quando houver mais.
pub struct Unpacker {
    data: Vec<u8>,
    skip: u32,
    /// Zero enquanto não se souber.
    window: usize,
    past: Vec<u8>,
    recent: [usize; 4],
    pub is_done: bool,
}

impl Default for Unpacker {
    fn default() -> Self {
        Self { data: Vec::new(), skip: 0, window: 0, past: Vec::new(), recent: [4, 11, 15, 16], is_done: false }
    }
}

impl Unpacker {
    pub fn push(&mut self, data: &[u8]) {
        self.data.extend_from_slice(data);
    }

    /// Junta a `out` o que já se consegue ler. `None` se vier estragado.
    pub fn pull(&mut self, out: &mut Vec<u8>, limit: usize) -> Option<()> {
        let start = self.past.len();
        let mut used = 0;
        while !self.is_done {
            let rest = &self.data[used..];
            let mut reader = Reader { data: rest, at: 0, bits: 0, count: 0 };
            reader.take(self.skip);
            let (before, recent) = (self.past.len(), self.recent);
            let result = if self.window == 0 {
                window(&mut reader).map(|window| {
                    self.window = window;
                    false
                })
            } else {
                meta_block(&mut reader, &mut self.past, before + limit, self.window, &mut self.recent)
            };
            let taken = reader.at * 8 - reader.count as usize;
            if result.is_none() || taken > rest.len() * 8 {
                self.past.truncate(before);
                self.recent = recent;
                if before == 0 && taken > rest.len() * 8 && self.skip == 0 {
                    self.window = 0;
                }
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
        if self.window > 0 && self.past.len() > self.window + (1 << 20) {
            self.past.drain(..self.past.len() - self.window);
        }
        Some(())
    }
}

fn block(reader: &mut Reader<'_>, out: &mut Vec<u8>, end: usize, window: usize, recent: &mut [usize; 4]) -> Option<()> {
    let mut letters = Turns::read(reader)?;
    let mut orders = Turns::read(reader)?;
    let mut distances = Turns::read(reader)?;
    let low = reader.take(2);
    let direct = (reader.take(4) << low) as usize;
    let ways: Vec<u32> = (0..letters.count).map(|_| reader.take(2)).collect();
    let (letter_map, letter_codes) = reader.map(64 * letters.count)?;
    let (distance_map, distance_codes) = reader.map(4 * distances.count)?;
    let mut codes = |count: usize, size: usize| (0..count).map(|_| reader.code(size)).collect::<Option<Vec<Code>>>();
    let letter_codes = codes(letter_codes, 256)?;
    let order_codes = codes(orders.count, 704)?;
    let distance_codes = codes(distance_codes, 16 + direct + (48 << low))?;
    while out.len() < end {
        if reader.is_past_the_end() {
            return None;
        }
        orders.step(reader)?;
        let order = reader.symbol(&order_codes[orders.now])?;
        // Oito a oito: em que linha de cada tabela se está.
        const ROWS: [(usize, usize); 11] = [(0, 0), (0, 8), (0, 0), (0, 8), (8, 0), (8, 8), (0, 16), (16, 0), (8, 16), (16, 8), (16, 16)];
        let (insert, copy) = ROWS[order >> 6];
        let insert = reader.sized(INSERTS[insert + (order >> 3 & 7)]);
        let copy = reader.sized(COPIES[copy + (order & 7)]);
        if insert > end - out.len() {
            return None;
        }
        for _ in 0..insert {
            letters.step(reader)?;
            let behind = |back: usize| out.len().checked_sub(back).map_or(0, |at| out[at]);
            let place = 64 * letters.now + context(ways[letters.now], behind(1), behind(2));
            let letter = reader.symbol(&letter_codes[usize::from(letter_map[place])])?;
            out.push(letter as u8);
        }
        if out.len() == end {
            return Some(());
        }
        let mut code = 0;
        if order >= 128 {
            distances.step(reader)?;
            let place = 4 * distances.now + copy.min(5) - 2;
            code = reader.symbol(&distance_codes[usize::from(distance_map[place])])?;
        }
        let distance = match code {
            0..=3 => recent[code],
            4..=15 => {
                let near = [1, 1, 2, 2, 3, 3][(code - 4) % 6];
                let from = recent[usize::from(code > 9)];
                if code % 2 == 0 { from.checked_sub(near).filter(|distance| *distance > 0)? } else { from + near }
            }
            _ if code < 16 + direct => code - 15,
            _ => {
                let code = code - direct - 16;
                let (high, bits) = (code >> low, 1 + (code >> (low + 1)));
                let from = (2 + (high & 1) << bits) - 4;
                ((from + reader.take(bits as u32) as usize) << low) + (code & ((1 << low) - 1)) + direct + 1
            }
        };
        let far = out.len().min(window);
        if distance > far {
            word(copy, distance - far - 1, out)?;
            if out.len() > end {
                return None;
            }
            continue;
        }
        if code != 0 {
            recent.copy_within(0..3, 1);
            recent[0] = distance;
        }
        if copy > end - out.len() {
            return None;
        }
        let start = out.len() - distance;
        for index in start..start + copy {
            out.push(out[index]);
        }
    }
    Some(())
}
