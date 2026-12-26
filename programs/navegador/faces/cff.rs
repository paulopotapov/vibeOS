//! As letras dos ficheiros OTF: cada uma é um pequeno programa que diz por onde anda a caneta.

use alloc::vec::Vec;
use core::ops::Range;

use super::woff::Reader;
use crate::shapes::{Point, Tracer};

/// Quantos passos pode dar o programa de uma letra.
const MAX_STEPS: usize = 40_000;
const MAX_DEPTH: usize = 10;
const MAX_STACK: usize = 192;

/// Uma lista de bocados: onde está cada um na tabela.
#[derive(Default)]
struct List {
    count: usize,
    /// O tamanho dos números que dizem onde acaba cada um.
    size: usize,
    at: usize,
    end: usize,
}

impl List {
    fn read(data: &[u8], at: usize) -> Option<Self> {
        let mut reader = Reader::new(data, at);
        let count = usize::from(reader.u16()?);
        if count == 0 {
            return Some(List { end: at + 2, ..List::default() });
        }
        let size = usize::from(reader.u8()?);
        if !(1..=4).contains(&size) {
            return None;
        }
        let mut list = List { count, size, at: at + 3, end: 0 };
        list.end = list.edge(data, count)?;
        Some(list)
    }

    fn edge(&self, data: &[u8], index: usize) -> Option<usize> {
        let at = self.at + index * self.size;
        let value = data.get(at..at + self.size)?.iter().fold(0usize, |value, byte| value << 8 | usize::from(*byte));
        Some(self.at + (self.count + 1) * self.size - 1 + value)
    }

    fn get(&self, data: &[u8], index: usize) -> Option<Range<usize>> {
        if index >= self.count {
            return None;
        }
        let range = self.edge(data, index)?..self.edge(data, index + 1)?;
        (range.start <= range.end && range.end <= data.len()).then_some(range)
    }

    /// Os números pequenos são os mais usados, por isso contam a partir do meio.
    fn called(&self, data: &[u8], number: f32) -> Option<Range<usize>> {
        let middle = match self.count {
            0..=1239 => 107,
            1240..=33899 => 1131,
            _ => 32768,
        };
        self.get(data, usize::try_from(number as i32 + middle).ok()?)
    }
}

/// O que se precisa de saber da tabela `CFF` para desenhar uma letra.
#[derive(Default)]
pub struct Pens {
    letters: List,
    common: List,
    /// Os bocados de programa de cada grupo de letras.
    own: Vec<List>,
    /// Onde diz a que grupo pertence cada letra. Zero se só houver um.
    groups: usize,
    /// De quantas partes é feito o tamanho da letra, se não for das que a `head` diz.
    pub scale: Option<f32>,
}

/// Como se chama cada letra. Só os PDF o perguntam.
#[allow(dead_code)]
pub struct Titles {
    /// O nome de cada desenho, em números, ou o lugar dele numa língua com muitas letras.
    pub numbers: Vec<u16>,
    pub has_places: bool,
    /// Os nomes que não são dos do costume, a partir do 391.
    pub words: Vec<Vec<u8>>,
    /// Que desenho é o de cada código, se o ficheiro o disser.
    pub codes: Option<Vec<(u8, u16)>>,
}

#[allow(dead_code)]
impl Titles {
    pub fn read(data: &[u8]) -> Option<Titles> {
        let names = List::read(data, usize::from(*data.get(2)?))?;
        let tops = List::read(data, names.end)?;
        let words = List::read(data, tops.end)?;
        let top = entries(&data[tops.get(data, 0)?]);
        let at = |name: u16| first(&top, name).unwrap_or(0);
        let count = List::read(data, at(17))?.count;
        let mut numbers = Vec::from([0]);
        match at(15) {
            // As três listas que não vêm escritas. A segunda e a terceira quase ninguém usa.
            0..=2 => numbers.extend(1..=228),
            list => {
                let mut reader = Reader::new(data, list);
                let kind = reader.u8()?;
                while numbers.len() < count {
                    let Some(first) = reader.u16() else { break };
                    let more = match kind {
                        0 => 0,
                        1 => u16::from(reader.u8()?),
                        _ => reader.u16()?,
                    };
                    numbers.extend((0..=more).map(|step| first.wrapping_add(step)));
                }
            }
        }
        numbers.truncate(count);
        let codes = match at(16) {
            0 | 1 => None,
            list => {
                let mut reader = Reader::new(data, list);
                let kind = reader.u8()?;
                let (mut codes, mut glyph) = (Vec::new(), 1);
                for _ in 0..reader.u8()? {
                    let first = reader.u8()?;
                    let more = if kind & 0x7f == 0 { 0 } else { reader.u8()? };
                    for step in 0..=more {
                        codes.push((first.wrapping_add(step), glyph));
                        glyph += 1;
                    }
                }
                // Mais alguns códigos para letras que já têm um.
                if kind & 0x80 != 0 {
                    for _ in 0..reader.u8()? {
                        let (code, name) = (reader.u8()?, reader.u16()?);
                        codes.extend(numbers.iter().position(|other| *other == name).map(|glyph| (code, glyph as u16)));
                    }
                }
                Some(codes)
            }
        };
        let words = (0..words.count).map(|index| words.get(data, index).map_or(Vec::new(), |range| data[range].to_vec())).collect();
        Some(Titles { numbers, has_places: top.iter().any(|(name, _)| *name == 0x0c1e), words, codes })
    }
}

/// Um dicionário: uma lista de números e, a seguir, o que eles são.
fn entries(data: &[u8]) -> Vec<(u16, Vec<f32>)> {
    let mut reader = Reader::new(data, 0);
    let (mut all, mut stack) = (Vec::new(), Vec::new());
    while let Some(byte) = reader.u8() {
        let value = match byte {
            0..=21 => {
                let name = if byte == 12 { 0x0c00 | u16::from(reader.u8().unwrap_or(0)) } else { byte.into() };
                all.push((name, core::mem::take(&mut stack)));
                continue;
            }
            28 => reader.i16().map(f32::from),
            29 => reader.u32().map(|value| value as i32 as f32),
            30 => decimal(&mut reader),
            32..=246 => Some(f32::from(byte) - 139.0),
            247..=250 => reader.u8().map(|low| (f32::from(byte) - 247.0) * 256.0 + f32::from(low) + 108.0),
            251..=254 => reader.u8().map(|low| (251.0 - f32::from(byte)) * 256.0 - f32::from(low) - 108.0),
            _ => return all,
        };
        let Some(value) = value.filter(|_| stack.len() < MAX_STACK) else { return all };
        stack.push(value);
    }
    all
}

/// Um número com vírgula, com um algarismo em cada quatro bits.
fn decimal(reader: &mut Reader<'_>) -> Option<f32> {
    let mut text = alloc::string::String::new();
    loop {
        let byte = reader.u8()?;
        for four in [byte >> 4, byte & 15] {
            match four {
                0..=9 => text.push(char::from(b'0' + four)),
                10 => text.push('.'),
                11 => text.push('e'),
                12 => text.push_str("e-"),
                14 => text.push('-'),
                _ => return text.parse().ok(),
            }
        }
        if text.len() > 40 {
            return None;
        }
    }
}

impl Pens {
    pub fn read(data: &[u8]) -> Option<Self> {
        let names = List::read(data, usize::from(*data.get(2)?))?;
        let tops = List::read(data, names.end)?;
        let words = List::read(data, tops.end)?;
        let common = List::read(data, words.end)?;
        let top = entries(&data[tops.get(data, 0)?]);
        let find = |all: &[(u16, Vec<f32>)], name: u16| all.iter().find(|(other, _)| *other == name).map(|(_, values)| values.clone());
        let at = |all: &[(u16, Vec<f32>)], name: u16| find(all, name)?.first().map(|value| *value as usize);
        let inner = |all: &[(u16, Vec<f32>)]| -> List {
            let own = find(all, 18).and_then(|values| {
                let (size, at) = (*values.first()? as usize, *values.get(1)? as usize);
                let more = entries(data.get(at..at.checked_add(size)?)?);
                List::read(data, at + self::first(&more, 19)?)
            });
            own.unwrap_or_default()
        };
        let mut pens = Pens { letters: List::read(data, at(&top, 17)?)?, common, scale: find(&top, 0x0c07).and_then(|all| all.first().copied()), ..Pens::default() };
        match at(&top, 0x0c24) {
            Some(list) => {
                let list = List::read(data, list)?;
                pens.own = (0..list.count.min(256)).map(|index| list.get(data, index).map_or_else(List::default, |range| inner(&entries(&data[range])))).collect();
                pens.groups = at(&top, 0x0c25)?;
            }
            None => pens.own.push(inner(&top)),
        }
        Some(pens)
    }

    fn group(&self, data: &[u8], glyph: u16) -> Option<usize> {
        if self.groups == 0 {
            return Some(0);
        }
        let mut reader = Reader::new(data, self.groups);
        if reader.u8()? == 0 {
            return data.get(self.groups + 1 + usize::from(glyph)).map(|group| usize::from(*group));
        }
        let count = reader.u16()?;
        let mut found = 0;
        for _ in 0..count {
            let (first, group) = (reader.u16()?, reader.u8()?);
            if first > glyph {
                break;
            }
            found = usize::from(group);
        }
        Some(found)
    }

    pub fn trace(&self, data: &[u8], glyph: u16, tracer: &mut Tracer) -> Option<()> {
        let program = self.letters.get(data, glyph.into())?;
        let mut hand = Hand { data, pens: self, own: self.own.get(self.group(data, glyph)?)?, stack: Vec::new(), at: (0.0, 0.0), hints: 0, is_open: false, has_width: false, steps: 0 };
        hand.run(program, tracer, 0)?;
        if hand.is_open {
            tracer.close();
        }
        Some(())
    }
}

fn first(all: &[(u16, Vec<f32>)], name: u16) -> Option<usize> {
    all.iter().find(|(other, _)| *other == name)?.1.first().map(|value| *value as usize)
}

struct Hand<'a> {
    data: &'a [u8],
    pens: &'a Pens,
    own: &'a List,
    stack: Vec<f32>,
    at: Point,
    hints: usize,
    is_open: bool,
    /// Já se tirou a largura, que pode vir antes do primeiro passo.
    has_width: bool,
    steps: usize,
}

impl Hand<'_> {
    /// Quantos números a mais traz o primeiro passo: se for um, é a largura.
    fn drop_width(&mut self, is_more: bool) {
        if !core::mem::replace(&mut self.has_width, true) && is_more && !self.stack.is_empty() {
            self.stack.remove(0);
        }
    }

    fn go(&mut self, tracer: &mut Tracer, dx: f32, dy: f32) {
        if core::mem::replace(&mut self.is_open, true) {
            tracer.close();
        }
        self.at = (self.at.0 + dx, self.at.1 + dy);
        tracer.go(self.at);
    }

    fn line(&mut self, tracer: &mut Tracer, dx: f32, dy: f32) {
        self.at = (self.at.0 + dx, self.at.1 + dy);
        tracer.line(self.at);
    }

    fn curve(&mut self, tracer: &mut Tracer, by: [f32; 6]) {
        let a = (self.at.0 + by[0], self.at.1 + by[1]);
        let b = (a.0 + by[2], a.1 + by[3]);
        self.at = (b.0 + by[4], b.1 + by[5]);
        tracer.curve(a, b, self.at);
    }

    /// Diz se a letra já acabou.
    fn run(&mut self, program: Range<usize>, tracer: &mut Tracer, depth: usize) -> Option<bool> {
        let mut reader = Reader::new(self.data.get(..program.end)?, program.start);
        while let Some(byte) = reader.u8() {
            self.steps += 1;
            if self.steps > MAX_STEPS || self.stack.len() > MAX_STACK {
                return None;
            }
            let number = match byte {
                28 => reader.i16()?.into(),
                32..=246 => f32::from(byte) - 139.0,
                247..=250 => (f32::from(byte) - 247.0) * 256.0 + f32::from(reader.u8()?) + 108.0,
                251..=254 => (251.0 - f32::from(byte)) * 256.0 - f32::from(reader.u8()?) - 108.0,
                255 => reader.u32()? as i32 as f32 / 65536.0,
                _ => {
                    match byte {
                        10 | 29 => {
                            let list = if byte == 10 { self.own } else { &self.pens.common };
                            let inner = list.called(self.data, self.stack.pop()?)?;
                            if depth >= MAX_DEPTH {
                                return None;
                            }
                            if self.run(inner, tracer, depth + 1)? {
                                return Some(true);
                            }
                            continue;
                        }
                        11 => return Some(false),
                        14 => return Some(true),
                        12 => {
                            let kind = reader.u8()?;
                            self.flex(tracer, kind)?;
                        }
                        1 | 3 | 18 | 23 | 19 | 20 => {
                            self.drop_width(self.stack.len() % 2 == 1);
                            self.hints += self.stack.len() / 2;
                            if matches!(byte, 19 | 20) {
                                reader.take(self.hints.div_ceil(8))?;
                            }
                        }
                        _ => self.draw(tracer, byte)?,
                    }
                    self.stack.clear();
                    continue;
                }
            };
            self.stack.push(number);
        }
        Some(false)
    }

    fn draw(&mut self, tracer: &mut Tracer, order: u8) -> Option<()> {
        match order {
            21 => self.drop_width(self.stack.len() > 2),
            4 | 22 => self.drop_width(self.stack.len() > 1),
            _ => {}
        }
        let stack = core::mem::take(&mut self.stack);
        let all = &stack[..];
        match order {
            21 => self.go(tracer, *all.first()?, *all.get(1)?),
            22 => self.go(tracer, *all.first()?, 0.0),
            4 => self.go(tracer, 0.0, *all.first()?),
            5 => all.chunks_exact(2).for_each(|by| self.line(tracer, by[0], by[1])),
            6 | 7 => {
                for (at, by) in all.iter().enumerate() {
                    let is_across = (at % 2 == 0) == (order == 6);
                    if is_across { self.line(tracer, *by, 0.0) } else { self.line(tracer, 0.0, *by) }
                }
            }
            8 | 24 => {
                let curves = if order == 24 { all.len().checked_sub(2)? } else { all.len() };
                for by in all[..curves].chunks_exact(6) {
                    self.curve(tracer, by.try_into().ok()?);
                }
                if order == 24 {
                    self.line(tracer, all[curves], all[curves + 1]);
                }
            }
            25 => {
                let lines = all.len().checked_sub(6)?;
                all[..lines].chunks_exact(2).for_each(|by| self.line(tracer, by[0], by[1]));
                self.curve(tracer, all[lines..].try_into().ok()?);
            }
            26 | 27 => {
                // Quase sempre a direito para cima, ou para o lado: o que foge disso vem primeiro.
                let mut aside = if all.len() % 4 == 1 { all[0] } else { 0.0 };
                for by in all[all.len() % 4..].chunks_exact(4) {
                    let own = core::mem::take(&mut aside);
                    self.curve(tracer, if order == 26 { [own, by[0], by[1], by[2], 0.0, by[3]] } else { [by[0], own, by[1], by[2], by[3], 0.0] });
                }
            }
            30 | 31 => {
                let count = all.len() / 4;
                for (at, by) in all.chunks_exact(4).take(count).enumerate() {
                    // A última pode acabar torta.
                    let last = if at + 1 == count && all.len() % 4 == 1 { all[all.len() - 1] } else { 0.0 };
                    let is_across = (at % 2 == 0) == (order == 31);
                    self.curve(tracer, if is_across { [by[0], 0.0, by[1], by[2], last, by[3]] } else { [0.0, by[0], by[1], by[2], by[3], last] });
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// Duas curvas quase direitas, umas a seguir às outras.
    fn flex(&mut self, tracer: &mut Tracer, kind: u8) -> Option<()> {
        let all = core::mem::take(&mut self.stack);
        let (one, two) = match (kind, all.len()) {
            (34, 7..) => ([all[0], 0.0, all[1], all[2], all[3], 0.0], [all[4], 0.0, all[5], -all[2], all[6], 0.0]),
            (35, 12..) => (all[..6].try_into().ok()?, all[6..12].try_into().ok()?),
            (36, 9..) => ([all[0], all[1], all[2], all[3], all[4], 0.0], [all[5], 0.0, all[6], all[7], all[8], -(all[1] + all[3] + all[7])]),
            (37, 11..) => {
                let (x, y) = (all[..10].iter().step_by(2).sum::<f32>(), all[1..10].iter().step_by(2).sum::<f32>());
                let end = if x.abs() > y.abs() { (all[10], -y) } else { (-x, all[10]) };
                (all[..6].try_into().ok()?, [all[6], all[7], all[8], all[9], end.0, end.1])
            }
            _ => return None,
        };
        self.curve(tracer, one);
        self.curve(tracer, two);
        Some(())
    }
}
