//! Lê música em MP3 (MPEG 1, 2 e 2.5, camada III).
//!
//! Um MP3 são pedacinhos de 26 milésimos, cada um com as notas que se ouvem e não com o som em
//! si. Abrir um pedacinho é ler essas notas, que vêm em códigos de comprimentos diferentes, e
//! voltar a fazer delas um som. Só se abre o que se está a ouvir: uma música de cinco minutos
//! aberta ocupava mais de cem megabytes.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::f64::consts::PI;

use super::codes::{BOOKS, CURVE, QUADS};
use crate::maths::{cos, pow, sin, sqrt};

/// As notas de cada metade de um pedacinho (o MPEG 2 só tem uma), e as faixas em que se dividem.
const NOTES: usize = 576;
const BANDS: usize = 32;
const PART: usize = NOTES / BANDS;
/// O que um pedacinho pode ir buscar aos de antes.
const BEFORE: usize = 511;
/// Quantos pedacinhos é preciso abrir antes daquele a que se salta.
const WARM_UP: usize = 10;

/// As larguras das zonas em que as notas vêm arrumadas, por frequência: 44 100, 48 000 e 32 000,
/// depois as metades e os quartos.
const LONG: [[u8; 22]; 9] = [
    [4, 4, 4, 4, 4, 4, 6, 6, 8, 8, 10, 12, 16, 20, 24, 28, 34, 42, 50, 54, 76, 158],
    [4, 4, 4, 4, 4, 4, 6, 6, 6, 8, 10, 12, 16, 18, 22, 28, 34, 40, 46, 54, 54, 192],
    [4, 4, 4, 4, 4, 4, 6, 6, 8, 10, 12, 16, 20, 24, 30, 38, 46, 56, 68, 84, 102, 26],
    [6, 6, 6, 6, 6, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 38, 46, 52, 60, 68, 58, 54],
    [6, 6, 6, 6, 6, 6, 8, 10, 12, 14, 16, 18, 22, 26, 32, 38, 46, 54, 62, 70, 76, 36],
    [6, 6, 6, 6, 6, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 38, 46, 52, 60, 68, 58, 54],
    [6, 6, 6, 6, 6, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 38, 46, 52, 60, 68, 58, 54],
    [6, 6, 6, 6, 6, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 38, 46, 52, 60, 68, 58, 54],
    [12, 12, 12, 12, 12, 12, 16, 20, 24, 28, 32, 40, 48, 56, 64, 76, 90, 2, 2, 2, 2, 2],
];
/// As mesmas quando o som muda depressa e se corta em três.
const SHORT: [[u8; 13]; 9] = [
    [4, 4, 4, 4, 6, 8, 10, 12, 14, 18, 22, 30, 56],
    [4, 4, 4, 4, 6, 6, 10, 12, 14, 16, 20, 26, 66],
    [4, 4, 4, 4, 6, 8, 12, 16, 20, 26, 34, 42, 12],
    [4, 4, 4, 6, 6, 8, 10, 14, 18, 26, 32, 42, 18],
    [4, 4, 4, 6, 8, 10, 12, 14, 18, 24, 32, 44, 12],
    [4, 4, 4, 6, 8, 10, 12, 14, 18, 24, 30, 40, 18],
    [4, 4, 4, 6, 8, 10, 12, 14, 18, 24, 30, 40, 18],
    [4, 4, 4, 6, 8, 10, 12, 14, 18, 24, 30, 40, 18],
    [8, 8, 8, 12, 16, 20, 24, 28, 36, 2, 2, 2, 26],
];
/// O que se soma às zonas agudas quando o ficheiro o pede.
const LIFT: [u8; 22] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3, 3, 3, 2, 0];
/// Quantos bits a mais têm os números grandes, e que livro de códigos é o de cada tabela.
const EXTRA: [u8; 32] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 6, 8, 10, 13, 4, 5, 6, 7, 8, 9, 11, 13];
const BOOK: [u8; 16] = [0, 1, 2, 3, 0, 4, 5, 6, 7, 8, 9, 10, 11, 12, 0, 13];

/// O princípio de cada pedacinho diz como ele é.
#[derive(Clone, Copy, PartialEq)]
struct Header {
    is_first: bool,
    has_check: bool,
    size: usize,
    /// O lugar em `LONG` e `SHORT`.
    tuning: usize,
    rate: u32,
    count: usize,
    /// Os dois lados vêm como soma e diferença, ou como um só som e para onde pende.
    is_sum: bool,
    is_leaning: bool,
}

impl Header {
    fn read(bytes: &[u8]) -> Option<Self> {
        let &[0xff, b, c, d, ..] = bytes else { return None };
        // Os três bits seguintes também têm de ser uns, e a camada a III.
        if b & 0xe6 != 0xe2 || b >> 3 & 3 == 1 || c >> 2 & 3 == 3 {
            return None;
        }
        let version = match b >> 3 & 3 {
            3 => 0,
            2 => 1,
            _ => 2,
        };
        let speed = usize::from(c >> 4);
        let speeds: [u32; 15] = match version {
            0 => [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
            _ => [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
        };
        let speed = *speeds.get(speed).filter(|speed| **speed > 0)?;
        let place = usize::from(c >> 2 & 3);
        let rate = [44_100, 48_000, 32_000][place] >> version;
        let is_joint = d >> 6 == 1;
        Some(Header {
            is_first: version == 0,
            has_check: b & 1 == 0,
            size: ((if version == 0 { 144_000 } else { 72_000 }) * speed / rate + u32::from(c >> 1 & 1)) as usize,
            tuning: version * 3 + place,
            rate,
            count: if d >> 6 == 3 { 1 } else { 2 },
            is_sum: is_joint && d & 0x20 != 0,
            is_leaning: is_joint && d & 0x10 != 0,
        })
    }

    /// Onde acaba o que explica o pedacinho.
    fn side(&self) -> usize {
        let side = match (self.is_first, self.count) {
            (true, 1) | (false, 2) => 17,
            (true, _) => 32,
            (false, _) => 9,
        };
        4 + 2 * usize::from(self.has_check) + side
    }

    fn length(&self) -> usize {
        if self.is_first { 2 * NOTES } else { NOTES }
    }
}

/// Um ficheiro, e onde começa cada pedacinho.
pub struct Song {
    file: Vec<u8>,
    places: Vec<u32>,
    pub rate: u32,
    pub count: usize,
    pub length: usize,
    /// As amostras do princípio que não são da música: sobraram de quem gravou.
    skip: usize,
    each: usize,
}

impl Song {
    pub fn read(file: &[u8]) -> Option<Self> {
        let mut at = 0;
        // Antes da música pode vir o nome dela, a capa e o resto.
        while let Some(&[b'I', b'D', b'3', _, _, _, a, b, c, d]) = file.get(at..at + 10) {
            at += 10 + [a, b, c, d].iter().fold(0, |size, byte| size << 7 | usize::from(byte & 127));
        }
        let mut first: Option<Header> = None;
        let mut places = Vec::new();
        let (mut skip, mut spare) = (0, 0);
        while at + 4 <= file.len() {
            let is_alike = |header: &Header| first.is_none_or(|first| (first.rate, first.is_first) == (header.rate, header.is_first));
            let header = Header::read(&file[at..]).filter(is_alike).filter(|header| {
                // Dois uns seguidos aparecem por acaso: o pedacinho de a seguir tira as dúvidas.
                let next = at + header.size;
                next + 4 > file.len() || !places.is_empty() || Header::read(&file[next..]).is_some_and(|next| next.rate == header.rate)
            });
            let Some(header) = header else {
                // Ao fim de tanto sem nada, isto não é um MP3.
                if places.is_empty() && at > 1 << 20 {
                    return None;
                }
                at += 1;
                continue;
            };
            if at + header.size > file.len() {
                break;
            }
            if first.is_none() {
                first = Some(header);
                // O primeiro pode não ter som: diz só como é que o ficheiro foi feito.
                let tag = &file[at + header.side() - 2 * usize::from(header.has_check)..at + header.size];
                if tag.starts_with(b"Xing") || tag.starts_with(b"Info") || tag.starts_with(b"VBRI") {
                    let flags = tag.get(7).copied().unwrap_or(0);
                    let more = 8 + 4 * usize::from(flags & 1) + 4 * usize::from(flags >> 1 & 1) + 100 * usize::from(flags >> 2 & 1) + 4 * usize::from(flags >> 3 & 1);
                    if let Some(&[a, b, c]) = tag.get(more + 21..more + 24).filter(|_| tag.get(more).is_some_and(|byte| *byte != 0)) {
                        skip = (usize::from(a) << 4 | usize::from(b >> 4)) + 529;
                        spare = (usize::from(b & 15) << 8 | usize::from(c)).saturating_sub(529);
                    }
                    at += header.size;
                    continue;
                }
            }
            places.push(at as u32);
            at += header.size;
        }
        let first = first?;
        let each = first.length();
        let length = (places.len() * each).saturating_sub(skip + spare);
        let end = places.last().map_or(0, |last| (*last as usize + 1441 + 4).min(file.len()));
        Some(Song { file: file[..end].into(), places, rate: first.rate, count: first.count, length, skip, each })
    }
}

/// Lê um a um os bits de um pedaço.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn one(&mut self) -> usize {
        let byte = self.data.get(self.at / 8).copied().unwrap_or(0);
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        bit.into()
    }

    fn take(&mut self, count: usize) -> usize {
        (0..count).fold(0, |value, _| value << 1 | self.one())
    }

    fn flag(&mut self) -> bool {
        self.one() == 1
    }
}

/// Um livro de códigos posto em árvore: em cada nó, para onde se vai com um zero e com um um. Os
/// negativos são o fim: o número que o código quer dizer.
struct Tree(Vec<[i16; 2]>);

impl Tree {
    fn grow(book: &[u16]) -> Self {
        let mut nodes = Vec::from([[0i16; 2]]);
        let mut code = 0u32;
        for entry in book {
            let (size, value) = (u32::from(entry >> 8), entry & 255);
            let mut node = 0;
            for depth in 1..=size {
                let bit = (code >> (24 - depth) & 1) as usize;
                if depth == size {
                    nodes[node][bit] = -1 - value as i16;
                } else {
                    if nodes[node][bit] == 0 {
                        nodes[node][bit] = nodes.len() as i16;
                        nodes.push([0; 2]);
                    }
                    node = nodes[node][bit] as usize;
                }
            }
            code += 1 << (24 - size);
        }
        Tree(nodes)
    }

    fn read(&self, bits: &mut Bits) -> usize {
        let mut node = 0;
        loop {
            let next = self.0[node][bits.one()];
            if next < 0 {
                return (-1 - next) as usize;
            }
            node = next as usize;
        }
    }
}

/// O que explica uma metade de um pedacinho, para um lado.
#[derive(Clone, Copy, Default)]
struct Half {
    bits: usize,
    pairs: usize,
    gain: i32,
    packing: usize,
    /// 0 é o normal, 1 e 3 são a entrada e a saída de um 2, que é o que se corta em três.
    shape: usize,
    is_mixed: bool,
    books: [usize; 3],
    quiet: [i32; 3],
    zones: [usize; 2],
    is_lifted: bool,
    is_strong: bool,
    quad: usize,
}

impl Half {
    fn read(bits: &mut Bits, is_first: bool) -> Self {
        let mut half = Half { bits: bits.take(12), pairs: bits.take(9).min(NOTES / 2), gain: bits.take(8) as i32, ..Half::default() };
        half.packing = bits.take(if is_first { 4 } else { 9 });
        if bits.flag() {
            (half.shape, half.is_mixed) = (bits.take(2), bits.flag());
            half.books = [bits.take(5), bits.take(5), 0];
            half.quiet = [0; 3].map(|_| bits.take(3) as i32);
            half.zones = [if half.shape == 2 && !half.is_mixed { 9 } else { 8 }, 99];
        } else {
            half.books = [0; 3].map(|_| bits.take(5));
            half.zones[0] = bits.take(4) + 1;
            half.zones[1] = half.zones[0] + bits.take(3) + 1;
        }
        half.is_lifted = if is_first { bits.flag() } else { half.packing >= 500 };
        (half.is_strong, half.quad) = (bits.flag(), bits.one());
        half
    }
}

/// Uma zona: quantas notas, e de qual das três partes, se for cortada.
#[derive(Clone, Copy)]
struct Zone {
    width: usize,
    third: Option<usize>,
}

/// O que fica de um lado de um pedacinho para o outro.
struct Side {
    /// Quanto se multiplica cada zona, tal como veio escrito.
    scales: [u8; 40],
    /// O fim do som da metade de antes, que se junta ao princípio desta.
    tail: [[f32; PART]; BANDS],
    /// O que a última conta ainda precisa de ouvir.
    heard: [f32; 1024],
    at: usize,
}

/// Abre uma música aos pedacinhos.
pub struct Mp3 {
    song: Rc<Song>,
    books: Vec<Tree>,
    quads: [Tree; 2],
    /// x elevado a quatro terços, que é como os números vêm encolhidos.
    powers: Vec<f32>,
    /// As curvas com que se cose cada metade à seguinte, e as ondas de que são feitas.
    windows: [[f32; 36]; 4],
    long: Box<[[f32; PART]; 36]>,
    short: [[f32; 6]; 12],
    curve: Vec<f32>,
    /// O que os pedacinhos de antes deixaram por ler.
    before: Vec<u8>,
    sides: Box<[Side; 2]>,
    /// O pedacinho aberto, e o seu som.
    open: usize,
    sound: Vec<[f32; 2]>,
    /// O de antes, para quem anda sempre a olhar um bocadinho para trás.
    old: Vec<[f32; 2]>,
}

impl Mp3 {
    pub fn new(song: Rc<Song>) -> Self {
        let turn = |of: usize, at: usize| sin(PI / of as f64 * (at as f64 + 0.5)) as f32;
        let mut windows = [[0.0; 36]; 4];
        for at in 0..36 {
            windows[0][at] = turn(36, at);
            windows[1][at] = match at {
                0..=17 => turn(36, at),
                18..=23 => 1.0,
                24..=29 => turn(12, at - 18),
                _ => 0.0,
            };
            windows[2][at] = if at < 12 { turn(12, at) } else { 0.0 };
        }
        windows[3] = core::array::from_fn(|at| windows[1][35 - at]);
        let wave = |size: f64, at: usize, note: usize| cos(PI / (2.0 * size) * (2.0 * at as f64 + 1.0 + size / 2.0) * (2.0 * note as f64 + 1.0)) as f32;
        let full = |at: usize| {
            let half = CURVE[if at > 256 { 512 - at } else { at }] as f32 / 65_536.0;
            if at / 64 % 2 == 1 { -half } else { half }
        };
        Mp3 {
            song,
            books: BOOKS.iter().map(|book| Tree::grow(book)).collect(),
            quads: QUADS.map(Tree::grow),
            powers: (0..256).map(|x| pow(x.into(), 4.0 / 3.0) as f32).collect(),
            windows,
            long: Box::new(core::array::from_fn(|at| core::array::from_fn(|note| wave(36.0, at, note)))),
            short: core::array::from_fn(|at| core::array::from_fn(|note| wave(12.0, at, note))),
            curve: (0..512).map(full).collect(),
            before: Vec::new(),
            sides: Box::new([0; 2].map(|_| Side { scales: [0; 40], tail: [[0.0; PART]; BANDS], heard: [0.0; 1024], at: 0 })),
            open: usize::MAX,
            sound: Vec::new(),
            old: Vec::new(),
        }
    }

    /// Os dois lados de uma amostra.
    pub fn at(&mut self, index: usize) -> [f32; 2] {
        let index = index + self.song.skip;
        let place = index / self.song.each;
        if place + 1 == self.open && self.old.len() == self.song.each {
            return self.old[index % self.song.each];
        }
        if place != self.open {
            if place >= self.song.places.len() {
                return [0.0; 2];
            }
            // Para saltar é preciso apanhar balanço.
            let from = if self.open < place && place - self.open <= WARM_UP { self.open + 1 } else { place.saturating_sub(WARM_UP) };
            if from != self.open.wrapping_add(1) {
                self.before.clear();
                self.sound.clear();
                for side in self.sides.iter_mut() {
                    (side.tail, side.heard) = ([[0.0; PART]; BANDS], [0.0; 1024]);
                }
            }
            for place in from..=place {
                self.step(place);
            }
            self.open = place;
        }
        self.sound[index % self.song.each]
    }

    /// Abre um pedacinho. Se vier estragado, fica em silêncio.
    fn step(&mut self, place: usize) {
        core::mem::swap(&mut self.sound, &mut self.old);
        self.sound.clear();
        self.sound.resize(self.song.each, [0.0; 2]);
        let song = self.song.clone();
        let start = song.places[place] as usize;
        let Some(header) = Header::read(&song.file[start..]) else { return };
        let frame = &song.file[start..(start + header.size).min(song.file.len())];
        let Some(body) = frame.get(header.side()..) else { return };
        let mut bits = Bits { data: frame, at: 32 + 16 * usize::from(header.has_check) };
        let back = bits.take(if header.is_first { 9 } else { 8 });
        bits.take(match (header.is_first, header.count) {
            (true, 1) => 5,
            (true, _) => 3,
            (false, count) => count,
        });
        // Que zonas valem também para a segunda metade.
        let mut same = [[false; 4]; 2];
        if header.is_first {
            same.iter_mut().take(header.count).flatten().for_each(|same| *same = bits.flag());
        }
        let halves: Vec<Half> = (0..header.length() / NOTES * header.count).map(|_| Half::read(&mut bits, header.is_first)).collect();
        // O som pode começar em pedacinhos de antes.
        let old = self.before.len();
        let is_whole = old >= back;
        let mut data = core::mem::take(&mut self.before);
        data.drain(..old.saturating_sub(back));
        data.extend_from_slice(body);
        if is_whole {
            let mut bits = Bits { data: &data, at: 0 };
            for (at, halves) in halves.chunks(header.count).enumerate() {
                self.half(&header, halves, if at == 1 { same } else { [[false; 4]; 2] }, &mut bits, at * NOTES);
            }
        }
        data.drain(..data.len().saturating_sub(BEFORE));
        self.before = data;
    }

    fn half(&mut self, header: &Header, halves: &[Half], same: [[bool; 4]; 2], bits: &mut Bits, start: usize) {
        let mut notes = [[0.0f32; NOTES]; 2];
        let zones: Vec<Vec<Zone>> = halves.iter().map(|half| zones(header, half)).collect();
        let mut leans = [None; 40];
        for (side, half) in halves.iter().enumerate() {
            let end = bits.at + half.bits;
            let is_leaning = side == 1 && header.is_leaning;
            let most = self.scales(header, half, same[side], is_leaning, side, bits);
            if is_leaning {
                for (at, lean) in leans.iter_mut().enumerate().take(zones[side].len()) {
                    *lean = Some(self.sides[1].scales[at]).filter(|scale| *scale < most[at]);
                }
            }
            self.notes(half, &zones[side], side, bits, end, &mut notes[side]);
            bits.at = end;
        }
        if header.count == 2 {
            let [left, right] = &mut notes;
            join(header, &halves[1], &zones[1], &mut leans, left, right);
        }
        for (side, half) in halves.iter().enumerate() {
            let notes = &mut notes[side];
            // Quantas faixas não se cortam em três.
            let whole = if half.shape != 2 { BANDS } else if half.is_mixed { zones[side].iter().take_while(|zone| zone.third.is_none()).map(|zone| zone.width).sum::<usize>() / PART } else { 0 };
            sort(&zones[side], notes);
            smooth(notes, whole.min(BANDS));
            self.build(half, notes, side, start, whole);
        }
        if header.count == 1 {
            self.sound[start..start + NOTES].iter_mut().for_each(|pair| pair[1] = pair[0]);
        }
    }

    /// Lê quanto se multiplica cada zona. Devolve, para cada uma, o número que quer dizer "nada".
    fn scales(&mut self, header: &Header, half: &Half, same: [bool; 4], is_leaning: bool, side: usize, bits: &mut Bits) -> [u8; 40] {
        let scales = &mut self.sides[side].scales;
        let mut most = [7; 40];
        let kind = if half.shape != 2 { 0 } else if half.is_mixed { 2 } else { 1 };
        let (counts, sizes): ([usize; 4], [usize; 4]) = if header.is_first {
            let sizes = [(0, 0), (0, 1), (0, 2), (0, 3), (3, 0), (1, 1), (1, 2), (1, 3), (2, 1), (2, 2), (2, 3), (3, 1), (3, 2), (3, 3), (4, 2), (4, 3)];
            let (low, high) = sizes[half.packing & 15];
            ([[6, 5, 5, 5], [9, 9, 9, 9], [8, 9, 9, 9]][kind], [low, low, high, high])
        } else if is_leaning {
            match half.packing >> 1 {
                x @ 0..=179 => ([[7, 7, 7, 0], [12, 12, 12, 0], [6, 15, 12, 0]][kind], [x / 36, x % 36 / 6, x % 6, 0]),
                x @ 180..=243 => ([[6, 6, 6, 3], [12, 9, 9, 6], [6, 12, 9, 6]][kind], [(x - 180) >> 4, (x - 180) >> 2 & 3, (x - 180) & 3, 0]),
                x => ([[8, 8, 5, 0], [15, 12, 9, 0], [6, 18, 9, 0]][kind], [(x - 244) / 3, (x - 244) % 3, 0, 0]),
            }
        } else {
            match half.packing {
                x @ 0..=399 => ([[6, 5, 5, 5], [9, 9, 9, 9], [6, 9, 9, 9]][kind], [(x >> 4) / 5, (x >> 4) % 5, x >> 2 & 3, x & 3]),
                x @ 400..=499 => ([[6, 5, 7, 3], [9, 9, 12, 6], [6, 9, 12, 6]][kind], [((x - 400) >> 2) / 5, ((x - 400) >> 2) % 5, (x - 400) & 3, 0]),
                x => ([[11, 10, 0, 0], [18, 18, 0, 0], [15, 18, 0, 0]][kind], [(x - 500) / 3, (x - 500) % 3, 0, 0]),
            }
        };
        let mut at = 0;
        for part in 0..4 {
            for _ in 0..counts[part] {
                if !(same[part] && half.shape != 2) {
                    scales[at] = bits.take(sizes[part]) as u8;
                }
                if !header.is_first {
                    most[at] = if sizes[part] == 0 { 64 } else { (1 << sizes[part]) - 1 };
                }
                at += 1;
            }
        }
        scales[at..].fill(0);
        most
    }

    /// Lê as notas.
    fn notes(&self, half: &Half, zones: &[Zone], side: usize, bits: &mut Bits, end: usize, out: &mut [f32; NOTES]) {
        let step = if half.is_strong { 4 } else { 2 };
        let mut gains = zones.iter().enumerate().map(|(at, zone)| {
            let lift = if half.is_lifted && zone.third.is_none() { LIFT[at.min(21)] } else { 0 };
            let much = half.gain - 210 - step * i32::from(self.sides[side].scales[at] + lift) - zone.third.map_or(0, |third| 8 * half.quiet[third]);
            (zone.width, pow(2.0, f64::from(much) / 4.0) as f32)
        });
        let (mut left, mut gain, mut zone) = (0, 0.0, 0);
        let mut at = 0;
        // Os números grandes vêm aos pares, em três partes com livros diferentes.
        while at < half.pairs * 2 && bits.at < end {
            if left == 0 {
                let Some(next) = gains.next() else { return };
                (left, gain) = next;
                zone += 1;
            }
            let table = half.books[half.zones.iter().filter(|start| zone > **start).count()];
            if table != 0 {
                let book = if table < 16 { BOOK[table] } else { 14 + u8::from(table >= 24) };
                let pair = if book == 0 { 0 } else { self.books[usize::from(book) - 1].read(bits) };
                for (at, value) in [(at, pair >> 4), (at + 1, pair & 15)] {
                    let value = if value == 15 { value + bits.take(EXTRA[table].into()) } else { value };
                    if value != 0 {
                        let much = self.powers.get(value).copied().unwrap_or_else(|| pow(value as f64, 4.0 / 3.0) as f32) * gain;
                        out[at] = if bits.flag() { -much } else { much };
                    }
                }
            }
            at += 2;
            left -= 2;
        }
        // Os fraquinhos vão até acabarem os bits.
        while at + 4 <= NOTES && bits.at < end {
            let quad = self.quads[half.quad].read(bits);
            let mut four = [0.0; 4];
            for (index, value) in four.iter_mut().enumerate() {
                if quad >> (3 - index) & 1 == 1 {
                    *value = if bits.flag() { -1.0 } else { 1.0 };
                }
            }
            if bits.at > end {
                return;
            }
            for value in four {
                if left == 0 {
                    let Some(next) = gains.next() else { return };
                    (left, gain) = next;
                }
                out[at] = value * gain;
                at += 1;
                left -= 1;
            }
        }
    }

    /// Das notas faz o som.
    fn build(&mut self, half: &Half, notes: &[f32; NOTES], side: usize, start: usize, whole: usize) {
        let state = &mut self.sides[side];
        let mut bands = [[0.0f32; BANDS]; PART];
        for (band, notes) in notes.as_chunks::<PART>().0.iter().enumerate() {
            let mut wave = [0.0f32; 36];
            if notes.iter().all(|note| *note == 0.0) {
                // Os agudos estão quase sempre calados.
            } else if band < whole {
                let window = &self.windows[if half.is_mixed && band < 2 { 0 } else { half.shape }];
                let sum = |at: usize| self.long[at].iter().zip(notes).map(|(wave, note)| wave * note).sum::<f32>();
                // Metade das contas é igual à outra metade, ao espelho.
                for at in 0..9 {
                    let (first, second) = (sum(at), sum(18 + at));
                    (wave[at], wave[17 - at]) = (first * window[at], -first * window[17 - at]);
                    (wave[18 + at], wave[35 - at]) = (second * window[18 + at], second * window[35 - at]);
                }
            } else {
                for third in 0..3 {
                    for at in 0..12 {
                        let sum: f32 = self.short[at].iter().enumerate().map(|(note, wave)| wave * notes[note * 3 + third]).sum();
                        wave[6 + 6 * third + at] += sum * self.windows[2][at];
                    }
                }
            }
            let tail = &mut state.tail[band];
            for at in 0..PART {
                let value = wave[at] + tail[at];
                bands[at][band] = if at % 2 == 1 && band % 2 == 1 { -value } else { value };
                tail[at] = wave[PART + at];
            }
        }
        for (at, bands) in bands.iter_mut().enumerate() {
            state.at = (state.at + 1024 - 64) % 1024;
            spread(bands);
            let (heard, from) = (&mut state.heard, state.at);
            // Das 64 que são precisas, metade são as outras com o sinal trocado.
            for index in 0..16 {
                heard[from + index] = bands[16 + index];
                heard[from + 17 + index] = -bands[31 - index];
                heard[from + 33 + index] = -bands[15 - index];
            }
            heard[from + 16] = 0.0;
            for index in 1..16 {
                heard[from + 48 + index] = -bands[index];
            }
            for (index, pair) in self.sound[start + at * BANDS..][..BANDS].iter_mut().enumerate() {
                let mut sum = 0.0;
                for turn in 0..8 {
                    sum += heard[(from + turn * 128 + index) % 1024] * self.curve[turn * 64 + index];
                    sum += heard[(from + turn * 128 + 96 + index) % 1024] * self.curve[turn * 64 + 32 + index];
                }
                pair[side] = sum;
            }
        }
    }
}

/// As zonas de uma metade.
fn zones(header: &Header, half: &Half) -> Vec<Zone> {
    let (long, short) = (&LONG[header.tuning], &SHORT[header.tuning]);
    let whole = |width: &u8| Zone { width: usize::from(*width), third: None };
    if half.shape != 2 {
        return long.iter().map(whole).collect();
    }
    let mut zones = Vec::new();
    if half.is_mixed {
        zones.extend(long.iter().take(if header.is_first { 8 } else { 6 }).map(whole));
    }
    for width in &short[if half.is_mixed { 3 } else { 0 }..] {
        zones.extend((0..3).map(|third| Zone { width: usize::from(*width), third: Some(third) }));
    }
    zones
}

/// Desfaz a maneira como os dois lados foram juntos.
fn join(header: &Header, half: &Half, zones: &[Zone], leans: &mut [Option<u8>; 40], left: &mut [f32; NOTES], right: &mut [f32; NOTES]) {
    // Onde o lado direito se cala, o esquerdo vale pelos dois. Cada terço tem o seu sítio.
    let mut last = [None; 3];
    if header.is_leaning {
        let mut at = 0;
        for (index, zone) in zones.iter().enumerate() {
            if right[at..at + zone.width].iter().any(|note| *note != 0.0) {
                match zone.third {
                    Some(third) => last[third] = Some(index),
                    None => last = [Some(index); 3],
                }
            }
            at += zone.width;
        }
        // A última zona não traz para onde pende: faz como a de antes.
        let step = if half.shape == 2 { 3 } else { 1 };
        for index in zones.len() - step..zones.len() {
            let is_heard = last[zones[index].third.unwrap_or(0)].is_some_and(|last| last >= index - step);
            leans[index] = if is_heard { Some(if header.is_first { 3 } else { 0 }) } else { leans[index - step] };
        }
    }
    let mut at = 0;
    for (index, zone) in zones.iter().enumerate() {
        let range = at..at + zone.width;
        at = range.end;
        let pairs = left[range.clone()].iter_mut().zip(&mut right[range]);
        let is_quiet = header.is_leaning && last[zone.third.unwrap_or(0)].is_none_or(|last| index > last);
        if let Some(lean) = leans[index].filter(|_| is_quiet) {
            let (one, other) = if header.is_first {
                let (up, down) = (sin(f64::from(lean) * PI / 12.0), cos(f64::from(lean) * PI / 12.0));
                ((up / (up + down)) as f32, (down / (up + down)) as f32)
            } else {
                let step = if half.packing & 1 == 1 { 2.0 } else { 4.0 };
                let less = pow(2.0, -f64::from(lean.div_ceil(2)) / step) as f32;
                if lean % 2 == 1 { (less, 1.0) } else { (1.0, less) }
            };
            pairs.for_each(|(left, right)| (*left, *right) = (*left * one, *left * other));
        } else if header.is_sum {
            let half = core::f32::consts::FRAC_1_SQRT_2;
            pairs.for_each(|(left, right)| (*left, *right) = ((*left + *right) * half, (*left - *right) * half));
        }
    }
}

/// As notas cortadas em três vêm uma parte de cada vez; as contas querem-nas entrelaçadas.
fn sort(zones: &[Zone], notes: &mut [f32; NOTES]) {
    let mut at = 0;
    let old = *notes;
    for zone in zones {
        if let Some(third) = zone.third {
            for index in 0..zone.width {
                notes[at - third * zone.width + index * 3 + third] = old[at + index];
            }
        }
        at += zone.width;
    }
}

/// Tira o que uma faixa deixou passar para a do lado.
fn smooth(notes: &mut [f32; NOTES], whole: usize) {
    const LEAKS: [f64; 8] = [0.6, 0.535, 0.33, 0.185, 0.095, 0.041, 0.0142, 0.0037];
    let turns = LEAKS.map(|leak| ((1.0 / sqrt(1.0 + leak * leak)) as f32, (leak / sqrt(1.0 + leak * leak)) as f32));
    for band in 1..whole {
        let edge = band * PART;
        for (at, (keep, leak)) in turns.iter().enumerate() {
            let (down, up) = (notes[edge - 1 - at], notes[edge + at]);
            notes[edge - 1 - at] = down * keep + up * leak;
            notes[edge + at] = up * keep - down * leak;
        }
    }
}

/// Uma transformada de cossenos de 32 pontos, feita de duas de 16, e essas de quatro de 8.
fn spread(values: &mut [f32]) {
    let size = values.len();
    if size == 1 {
        return;
    }
    let half = size / 2;
    let (mut sums, mut rest) = ([0.0f32; 16], [0.0f32; 16]);
    let turns = &TURNS[half - 1..size - 1];
    for at in 0..half {
        let (a, b) = (values[at], values[size - 1 - at]);
        (sums[at], rest[at]) = (a + b, (a - b) * turns[at]);
    }
    spread(&mut sums[..half]);
    spread(&mut rest[..half]);
    for at in 0..half {
        values[2 * at] = sums[at];
        values[2 * at + 1] = rest[at] + if at + 1 < half { rest[at + 1] } else { 0.0 };
    }
}

/// 1 / (2 cos(pi (2 i + 1) / 2 n)) para n = 2, 4, 8, 16 e 32, umas a seguir às outras.
const TURNS: [f32; 31] = [
    0.707106781, 0.5411961, 1.306562965, 0.509795579, 0.601344887, 0.899976223, 2.562915448, 0.502419286,
    0.522498615, 0.566944035, 0.646821783, 0.788154623, 1.060677686, 1.722447098, 5.101148619, 0.500602998,
    0.50547096, 0.51544731, 0.531042591, 0.553103896, 0.582934968, 0.622504123, 0.674808341, 0.744536271,
    0.839349645, 0.972568238, 1.169439933, 1.484164616, 2.05778101, 3.407608418, 10.190008124,
];
