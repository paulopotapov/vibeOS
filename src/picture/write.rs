//! Escreve imagens PNG. A compressão, que também serve aos .zip, procura bocados repetidos
//! (LZ77) e dá códigos mais curtos ao que aparece mais vezes (Huffman).

use alloc::vec::Vec;

use crate::crc::crc32;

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
}

/// O que se escreve: uma letra, ou "volta `distance` atrás e copia `len`".
#[derive(Clone, Copy)]
enum Token {
    Letter(u8),
    Repeat { len: u16, distance: u16 },
}

/// Um número grande vai num grupo, e o resto em bits à parte: o grupo, os bits e quantos.
type Group = (usize, u32, u32);

fn len_group(len: u16) -> Group {
    match u32::from(len) - 3 {
        255 => (285, 0, 0),
        len @ 0..=7 => (257 + len as usize, 0, 0),
        len => {
            let extra = len.ilog2() - 2;
            ((257 + 4 * extra + (len >> extra)) as usize, len & ((1 << extra) - 1), extra)
        }
    }
}

/// `distance` já vem com menos um, para caber.
fn distance_group(distance: u16) -> Group {
    let distance = u32::from(distance);
    if distance < 4 {
        return (distance as usize, 0, 0);
    }
    let extra = distance.ilog2() - 1;
    ((2 * extra + (distance >> extra)) as usize, distance & ((1 << extra) - 1), extra)
}

/// O fim de um bloco.
const END: usize = 256;

/// Um código para cada símbolo: quantos bits tem, e quais, já pela ordem em que se escrevem.
struct Codes {
    lens: Vec<u8>,
    codes: Vec<u32>,
}

impl Codes {
    /// Os melhores para estas contas, sem nenhum passar de `longest` bits.
    fn new(counts: &[u32], longest: u8) -> Self {
        let mut counts = counts.to_vec();
        // Quem lê conta com pelo menos dois códigos.
        for index in 0..2 {
            if counts.iter().filter(|count| **count > 0).count() < 2 {
                counts[index] = counts[index].max(1);
            }
        }
        loop {
            let lens = lengths(&counts);
            if lens.iter().all(|len| *len <= longest) {
                return Self::from_lengths(lens);
            }
            // Com as contas mais parecidas umas com as outras, os códigos ficam mais iguais.
            counts.iter_mut().filter(|count| **count > 0).for_each(|count| *count = *count / 2 + 1);
        }
    }

    fn from_lengths(lens: Vec<u8>) -> Self {
        let mut next = [0u32; 17];
        for len in 1..16 {
            next[len + 1] = next[len] + lens.iter().filter(|other| usize::from(**other) == len).count() as u32;
            next[len + 1] <<= 1;
        }
        let codes = lens.iter().map(|len| match u32::from(*len) {
            0 => 0,
            len => {
                let code = next[len as usize];
                next[len as usize] += 1;
                // Escrevem-se a começar pelo bit de cima.
                code.reverse_bits() >> (32 - len)
            }
        });
        let codes = codes.collect();
        Self { lens, codes }
    }

    fn put(&self, bits: &mut Bits, symbol: usize) {
        bits.put(self.codes[symbol], self.lens[symbol].into());
    }

    /// Quantos bits se gastam a escrever isto tudo.
    fn cost(&self, counts: &[u32]) -> u64 {
        counts.iter().zip(&self.lens).map(|(count, len)| u64::from(*count) * u64::from(*len)).sum()
    }
}

/// Junta sempre os dois que aparecem menos, até só haver um: cada junção põe mais um bit em
/// tudo o que está lá dentro.
fn lengths(counts: &[u32]) -> Vec<u8> {
    let mut leaves: Vec<(u32, usize)> = counts.iter().copied().zip(0..).filter(|(count, _)| *count > 0).collect();
    leaves.sort_unstable();
    let count = leaves.len();
    let mut weights: Vec<u32> = leaves.iter().map(|(count, _)| *count).collect();
    let mut parents = alloc::vec![0; 2 * count - 1];
    // As junções nascem já por ordem, por isso o menor está sempre à frente de uma das filas.
    let (mut leaf, mut joined) = (0, count);
    for new in count..2 * count - 1 {
        let mut weight = 0;
        for _ in 0..2 {
            let take_leaf = leaf < count && (joined >= new || weights[leaf] <= weights[joined]);
            let smallest = if take_leaf { &mut leaf } else { &mut joined };
            weight += weights[*smallest];
            parents[*smallest] = new;
            *smallest += 1;
        }
        weights.push(weight);
    }
    let mut depths = alloc::vec![0u8; 2 * count - 1];
    for node in (0..2 * count - 2).rev() {
        depths[node] = depths[parents[node]].saturating_add(1);
    }
    let mut lens = alloc::vec![0; counts.len()];
    leaves.iter().zip(depths).for_each(|((_, symbol), depth)| lens[*symbol] = depth);
    lens
}

const LONGEST: usize = 258;
const WINDOW: usize = 1 << 15;
const HASH_BITS: u32 = 15;
/// Quantos sítios se experimentam à procura da maior repetição.
const TRIES: usize = 24;
/// Uma repetição deste tamanho já é tão boa que não se procura outra.
const GOOD: usize = 64;
/// De quantos em quantos se fazem códigos novos.
const BLOCK: usize = 40_000;

/// Onde apareceu cada grupo de quatro letras.
struct Finder<'a> {
    data: &'a [u8],
    /// O último sítio de cada grupo, mais um, e a partir de cada sítio o anterior.
    last: Vec<u32>,
    before: Vec<u32>,
}

impl Finder<'_> {
    fn hash(&self, at: usize) -> Option<usize> {
        let four = u32::from_le_bytes(self.data.get(at..at + 4)?.try_into().ok()?);
        Some((four.wrapping_mul(0x9e37_79b1) >> (32 - HASH_BITS)) as usize)
    }

    fn note(&mut self, at: usize) {
        if let Some(hash) = self.hash(at) {
            self.before[at % WINDOW] = core::mem::replace(&mut self.last[hash], at as u32 + 1);
        }
    }

    /// A maior repetição do que começa aqui: o tamanho e onde está.
    fn find(&self, at: usize) -> (usize, usize) {
        let mut best = (0, 0);
        let Some(hash) = self.hash(at) else { return best };
        let here = &self.data[at..self.data.len().min(at + LONGEST)];
        let mut next = self.last[hash] as usize;
        for _ in 0..TRIES {
            if next == 0 || at + 1 - next > WINDOW {
                break;
            }
            let from = next - 1;
            // Se nem a letra que faria a diferença é igual, não vale a pena ver o resto.
            if best.0 < here.len() && self.data[from + best.0] == here[best.0] {
                let len = here.iter().zip(&self.data[from..]).take_while(|(a, b)| a == b).count();
                if len > best.0 {
                    best = (len, from);
                }
            }
            if best.0 >= GOOD {
                break;
            }
            let older = self.before[from % WINDOW] as usize;
            // Os sítios já esquecidos foram trocados por outros mais novos.
            next = if older < next { older } else { 0 };
        }
        if best.0 < 4 { (0, 0) } else { best }
    }
}

/// Comprime sem mais nada à volta, como nos .zip.
pub fn deflate(data: &[u8]) -> Vec<u8> {
    let mut bits = Bits { out: Vec::new(), waiting: 0, count: 0 };
    pack(&mut bits, data, true);
    bits.put(0, 7);
    bits.out
}

fn pack(bits: &mut Bits, data: &[u8], is_last: bool) {
    let mut finder = Finder { data, last: alloc::vec![0; 1 << HASH_BITS], before: alloc::vec![0; WINDOW] };
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let (mut len, mut from) = finder.find(at);
        finder.note(at);
        // Às vezes, deixando passar uma letra, encontra-se uma repetição maior.
        while len > 0 && len < GOOD {
            let (longer, place) = finder.find(at + 1);
            if longer <= len {
                break;
            }
            tokens.push(Token::Letter(data[at]));
            at += 1;
            finder.note(at);
            (len, from) = (longer, place);
        }
        if len == 0 {
            tokens.push(Token::Letter(data[at]));
            at += 1;
        } else {
            tokens.push(Token::Repeat { len: len as u16, distance: (at - from - 1) as u16 });
            (at + 1..at + len).for_each(|inside| finder.note(inside));
            at += len;
        }
        if tokens.len() >= BLOCK && at < data.len() {
            write_block(bits, &tokens, false);
            tokens.clear();
        }
    }
    write_block(bits, &tokens, is_last);
}

fn write_block(bits: &mut Bits, tokens: &[Token], is_last: bool) {
    let (mut letters, mut distances) = ([0u32; 286], [0u32; 30]);
    let mut extras = 0;
    letters[END] = 1;
    for token in tokens {
        match *token {
            Token::Letter(letter) => letters[usize::from(letter)] += 1,
            Token::Repeat { len, distance } => {
                let (len, distance) = (len_group(len), distance_group(distance));
                letters[len.0] += 1;
                distances[distance.0] += 1;
                extras += u64::from(len.2 + distance.2);
            }
        }
    }
    let ours = (Codes::new(&letters, 15), Codes::new(&distances, 15));
    let table = Table::new(&ours);
    // Num bloco pequeno, a tabela dos códigos pode ocupar mais do que o que se ganha com ela.
    let known = known_codes();
    let cost = |codes: &(Codes, Codes)| codes.0.cost(&letters) + codes.1.cost(&distances) + extras;
    let (letters, distances) = if cost(&ours) + table.cost() < cost(&known) {
        bits.put(u32::from(is_last) | 2 << 1, 3);
        table.put(bits);
        ours
    } else {
        bits.put(u32::from(is_last) | 1 << 1, 3);
        known
    };
    for token in tokens {
        match *token {
            Token::Letter(letter) => letters.put(bits, letter.into()),
            Token::Repeat { len, distance } => {
                for (codes, (group, rest, count)) in [(&letters, len_group(len)), (&distances, distance_group(distance))] {
                    codes.put(bits, group);
                    bits.put(rest, count);
                }
            }
        }
    }
    letters.put(bits, END);
}

/// Os códigos que a norma já traz combinados.
fn known_codes() -> (Codes, Codes) {
    let letters = [(144, 8), (112, 9), (24, 7), (8, 8)].map(|(count, len)| alloc::vec![len; count]).concat();
    (Codes::from_lengths(letters), Codes::from_lengths(alloc::vec![5; 30]))
}

/// Os tamanhos dos códigos de um bloco, eles próprios comprimidos.
struct Table {
    /// Símbolo, e os bits a mais que leva.
    symbols: Vec<(usize, u32, u32)>,
    codes: Codes,
    counts: [u32; 19],
    /// Quantos tamanhos há de letras, e de distâncias.
    sizes: (usize, usize),
}

/// Por esta ordem, os que se usam menos ficam no fim e nem se escrevem.
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

impl Table {
    fn new((letters, distances): &(Codes, Codes)) -> Self {
        let used = |lens: &[u8], least: usize| lens.iter().rposition(|len| *len > 0).map_or(least, |last| (last + 1).max(least));
        let sizes = (used(&letters.lens, 257), used(&distances.lens, 1));
        let all: Vec<u8> = letters.lens[..sizes.0].iter().chain(&distances.lens[..sizes.1]).copied().collect();
        let mut symbols = Vec::new();
        for run in all.chunk_by(|a, b| a == b) {
            let (len, mut left) = (usize::from(run[0]), run.len() as u32);
            if len > 0 {
                symbols.push((len, 0, 0));
                left -= 1;
            }
            while left > 0 {
                let (symbol, times) = match (len, left) {
                    (_, 1 | 2) => ((len, 0, 0), 1),
                    (0, 3..=10) => ((17, left - 3, 3), left),
                    (0, _) => ((18, left.min(138) - 11, 7), left.min(138)),
                    _ => ((16, left.min(6) - 3, 2), left.min(6)),
                };
                symbols.push(symbol);
                left -= times;
            }
        }
        let mut counts = [0; 19];
        symbols.iter().for_each(|(symbol, ..)| counts[*symbol] += 1);
        Self { codes: Codes::new(&counts, 7), symbols, counts, sizes }
    }

    fn shown(&self) -> usize {
        ORDER.iter().rposition(|symbol| self.codes.lens[*symbol] > 0).map_or(4, |last| (last + 1).max(4))
    }

    fn cost(&self) -> u64 {
        14 + 3 * self.shown() as u64 + self.codes.cost(&self.counts) + self.symbols.iter().map(|(.., count)| u64::from(*count)).sum::<u64>()
    }

    fn put(&self, bits: &mut Bits) {
        bits.put(self.sizes.0 as u32 - 257, 5);
        bits.put(self.sizes.1 as u32 - 1, 5);
        bits.put(self.shown() as u32 - 4, 4);
        ORDER[..self.shown()].iter().for_each(|symbol| bits.put(self.codes.lens[*symbol].into(), 3));
        for (symbol, rest, count) in &self.symbols {
            self.codes.put(bits, *symbol);
            bits.put(*rest, *count);
        }
    }
}

/// Comprime no formato zlib: um cabeçalho e uma soma de controlo.
pub fn zlib(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::from([0x78, 0x01]);
    out.extend(deflate(data));
    out.extend(joined(control((1, 0), data)).to_be_bytes());
    out
}

/// A soma de controlo, a continuar da que se dá.
fn control(sum: (u32, u32), data: &[u8]) -> (u32, u32) {
    data.chunks(5000).fold(sum, |(mut a, mut b), part| {
        for byte in part {
            a += u32::from(*byte);
            b += a;
        }
        (a % 65_521, b % 65_521)
    })
}

/// O mesmo que `zlib`, para o que chega aos bocados e não cabia todo na memória.
#[allow(dead_code)] // Nem todos os que escrevem imagens precisam disto.
pub struct Squeezer {
    bits: Bits,
    waiting: Vec<u8>,
    sum: (u32, u32),
}

#[allow(dead_code)]
impl Squeezer {
    /// Quanto se junta antes de comprimir: com menos, não se acham tantas repetições.
    const PART: usize = 256 << 10;

    pub fn new() -> Self {
        Squeezer { bits: Bits { out: Vec::from([0x78, 0x01]), waiting: 0, count: 0 }, waiting: Vec::new(), sum: (1, 0) }
    }

    pub fn push(&mut self, data: &[u8]) {
        self.waiting.extend_from_slice(data);
        if self.waiting.len() >= Self::PART {
            self.sum = control(self.sum, &self.waiting);
            pack(&mut self.bits, &self.waiting, false);
            self.waiting.clear();
        }
    }

    pub fn end(mut self) -> Vec<u8> {
        self.sum = control(self.sum, &self.waiting);
        pack(&mut self.bits, &self.waiting, true);
        self.bits.put(0, 7);
        self.bits.out.extend(joined(self.sum).to_be_bytes());
        self.bits.out
    }
}

fn joined((a, b): (u32, u32)) -> u32 {
    b << 16 | a
}

/// Uma parte do ficheiro: tamanho, nome, conteúdo e uma soma de controlo.
fn part(out: &mut Vec<u8>, name: &[u8; 4], content: &[u8]) {
    out.extend((content.len() as u32).to_be_bytes());
    out.extend(name);
    out.extend(content);
    out.extend(crc32(&[name, content]).to_be_bytes());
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
