//! As letras Type 1, as mais antigas dos PDF. O ficheiro é um programa, metade às claras e
//! metade baralhado, e cada letra é outro programa pequeno, que diz por onde anda a caneta.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use super::names::Names;
use super::things::{hex, is_space, number, Scanner};
use crate::shapes::{Matrix, Point, Tracer};

const MAX_DEPTH: usize = 10;
const MAX_STEPS: usize = 40_000;

#[derive(Default)]
pub struct Old {
    letters: Vec<(String, Vec<u8>)>,
    places: BTreeMap<String, u16>,
    parts: Vec<Vec<u8>>,
    /// O nome da letra de cada número, se o ficheiro o disser.
    pub codes: Vec<(u8, String)>,
    pub matrix: Option<[f32; 6]>,
}

/// Desbaralha: cada byte depende de todos os anteriores.
fn clear(data: &[u8], mut key: u16, skip: usize) -> Vec<u8> {
    let open = |byte: &u8| {
        let out = byte ^ (key >> 8) as u8;
        key = u16::from(*byte).wrapping_add(key).wrapping_mul(52845).wrapping_add(22719);
        out
    };
    let mut out: Vec<u8> = data.iter().map(open).collect();
    out.drain(..skip.min(out.len()));
    out
}

fn after<'a>(data: &'a [u8], what: &[u8]) -> Option<&'a [u8]> {
    data.windows(what.len()).position(|part| part == what).map(|at| &data[at + what.len()..])
}

impl Old {
    pub fn read(data: &[u8]) -> Option<Old> {
        // Num ficheiro .pfb há um cabeçalho de seis bytes antes de cada parte.
        let mut joined = Vec::new();
        let mut rest = data;
        while let [0x80, 1 | 2, a, b, c, d, more @ ..] = rest {
            let len = (u32::from_le_bytes([*a, *b, *c, *d]) as usize).min(more.len());
            joined.extend(&more[..len]);
            rest = &more[len..];
        }
        let data = if joined.is_empty() { data } else { &joined };
        let hidden = after(data, b"eexec")?;
        let open = &data[..data.len() - hidden.len()];
        let hidden = &hidden[hidden.iter().take(4).take_while(|byte| is_space(**byte)).count()..];
        // A parte baralhada também pode vir escrita em hexadecimal.
        let hidden = if hidden.iter().take(4).all(|byte| hex(*byte).is_some()) {
            let digits: Vec<u8> = hidden.iter().filter_map(|byte| hex(*byte)).collect();
            clear(&digits.chunks_exact(2).map(|pair| pair[0] << 4 | pair[1]).collect::<Vec<_>>(), 55665, 4)
        } else {
            clear(hidden, 55665, 4)
        };
        let mut old = Old::default();
        old.read_open(open);
        old.read_hidden(&hidden);
        old.places = old.letters.iter().enumerate().map(|(at, (name, _))| (name.clone(), at as u16)).collect();
        (!old.letters.is_empty()).then_some(old)
    }

    fn read_open(&mut self, data: &[u8]) {
        if let Some(rest) = after(data, b"/FontMatrix") {
            let end = rest.iter().position(|byte| matches!(byte, b']' | b'}')).unwrap_or(0);
            let words = rest[..end].split(|byte| is_space(*byte) || matches!(byte, b'[' | b'{'));
            let values: Vec<f32> = words.filter_map(|word| power(word)).collect();
            self.matrix = values.try_into().ok();
        }
        let Some(rest) = after(data, b"/Encoding") else { return };
        // `dup 65 /A put`, uma por cada letra, até `def`.
        let mut scanner = Scanner::new(rest, 0);
        while scanner.at < rest.len() {
            scanner.skip_spaces();
            match scanner.word() {
                b"dup" => {
                    let Some(code) = scanner.count() else { continue };
                    scanner.skip_spaces();
                    if rest.get(scanner.at) == Some(&b'/') {
                        scanner.at += 1;
                        let name = String::from_utf8_lossy(scanner.word()).into_owned();
                        self.codes.push((code as u8, name));
                    }
                }
                b"def" | b"readonly" => return,
                b"" => scanner.at += 1,
                _ => {}
            }
        }
    }

    fn read_hidden(&mut self, data: &[u8]) {
        let skip = after(data, b"/lenIV").and_then(|rest| Scanner::new(rest, 0).count()).unwrap_or(4) as usize;
        let mut scanner = Scanner::new(data, 0);
        let mut last: Option<(bool, String)> = None;
        // Há sempre um tamanho, uma palavra (`RD` ou `-|`) e, depois de um espaço, os bytes.
        while scanner.at < data.len() {
            let start = scanner.at;
            match data[start] {
                b'/' => {
                    scanner.at += 1;
                    let name = String::from_utf8_lossy(scanner.word()).into_owned();
                    last = Some((true, name));
                }
                byte if byte.is_ascii_digit() => {
                    let Some(len) = scanner.count() else {
                        scanner.word();
                        continue;
                    };
                    let after_len = scanner.at;
                    scanner.skip_spaces();
                    let word = scanner.word();
                    if matches!(word, b"RD" | b"-|") {
                        let from = scanner.at + 1;
                        let Some(own) = from.checked_add(len as usize).and_then(|end| data.get(from..end)) else { return };
                        let own = clear(own, 4330, skip);
                        match last.take() {
                            Some((true, name)) => self.letters.push((name, own)),
                            Some((false, index)) => {
                                let index: usize = index.parse().unwrap_or(usize::MAX);
                                if index < 65_536 {
                                    self.parts.resize(self.parts.len().max(index + 1), Vec::new());
                                    self.parts[index] = own;
                                }
                            }
                            None => {}
                        }
                        scanner.at = from + len as usize;
                    } else {
                        scanner.at = after_len;
                        last = Some((false, alloc::format!("{len}")));
                    }
                }
                _ => {
                    scanner.word();
                    scanner.at = scanner.at.max(start + 1);
                }
            }
        }
    }

    pub fn glyph(&self, name: &str) -> Option<u16> {
        self.places.get(name).copied()
    }

    pub fn trace(&self, glyph: u16, names: &Names, tracer: &mut Tracer) {
        let mut hand = Hand { old: self, names, stack: Vec::new(), given: Vec::new(), at: (0.0, 0.0), left: 0.0, flex: None, steps: 0 };
        if let Some((_, program)) = self.letters.get(usize::from(glyph)) {
            hand.run(program, tracer, 0);
        }
    }
}

/// Um número que pode vir como `1e-3`.
fn power(word: &[u8]) -> Option<f32> {
    number(word).map(|value| value as f32).or_else(|| core::str::from_utf8(word).ok()?.parse().ok())
}

struct Hand<'a> {
    old: &'a Old,
    names: &'a Names,
    stack: Vec<f32>,
    /// O que uma função de fora devolveu, à espera de `pop`.
    given: Vec<f32>,
    at: Point,
    left: f32,
    /// Os pontos de duas curvas quase direitas, que vêm como se fossem saltos.
    flex: Option<Vec<Point>>,
    steps: usize,
}

impl Hand<'_> {
    fn go(&mut self, tracer: &mut Tracer, dx: f32, dy: f32) {
        self.at = (self.at.0 + dx, self.at.1 + dy);
        match &mut self.flex {
            Some(points) => points.push(self.at),
            None => tracer.go(self.at),
        }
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

    /// Diz se a letra já acabou, ou nada se não se perceber.
    fn run(&mut self, program: &[u8], tracer: &mut Tracer, depth: usize) -> Option<bool> {
        let mut bytes = program.iter().copied();
        while let Some(byte) = bytes.next() {
            self.steps += 1;
            if self.steps > MAX_STEPS || self.stack.len() > 200 {
                return None;
            }
            let get = |stack: &[f32], at: usize| stack.get(at).copied().unwrap_or(0.0);
            match byte {
                32..=246 => self.stack.push(f32::from(byte) - 139.0),
                247..=250 => self.stack.push((f32::from(byte) - 247.0) * 256.0 + f32::from(bytes.next()?) + 108.0),
                251..=254 => self.stack.push((251.0 - f32::from(byte)) * 256.0 - f32::from(bytes.next()?) - 108.0),
                255 => self.stack.push(i32::from_be_bytes([bytes.next()?, bytes.next()?, bytes.next()?, bytes.next()?]) as f32),
                10 => {
                    let index = self.stack.pop()? as usize;
                    if depth >= MAX_DEPTH {
                        return None;
                    }
                    let old = self.old;
                    if self.run(old.parts.get(index)?, tracer, depth + 1)? {
                        return Some(true);
                    }
                }
                11 => return Some(false),
                14 => return Some(true),
                12 => match bytes.next()? {
                    12 => {
                        let (below, above) = (self.stack.pop()?, self.stack.pop()?);
                        self.stack.push(if below == 0.0 { 0.0 } else { above / below });
                    }
                    16 => self.call()?,
                    17 => self.stack.push(self.given.pop().unwrap_or(0.0)),
                    6 => {
                        // Uma letra com acento, feita de outras duas.
                        let [side, x, y, base, accent] = self.stack[..].try_into().ok()?;
                        self.stack.clear();
                        let (names, old, left) = (self.names, self.old, self.left);
                        for (code, dx, dy) in [(base, 0.0, 0.0), (accent, left - side + x, y)] {
                            let name = names.list("Standard").get(code as usize).copied()?;
                            let program = &old.letters.get(usize::from(old.glyph(name)?))?.1;
                            let mut inner = Tracer::new(tracer.matrix.with(Matrix([1.0, 0.0, 0.0, 1.0, dx, dy])));
                            if depth >= MAX_DEPTH {
                                return None;
                            }
                            let mut hand = Hand { old, names, stack: Vec::new(), given: Vec::new(), at: (0.0, 0.0), left: 0.0, flex: None, steps: self.steps };
                            hand.run(program, &mut inner, depth + 1);
                            self.steps = hand.steps;
                            tracer.lines.0.extend(inner.lines.0);
                        }
                        return Some(true);
                    }
                    7 => {
                        self.left = get(&self.stack, 0);
                        self.at = (self.left, get(&self.stack, 1));
                        self.stack.clear();
                    }
                    33 => {
                        self.at = (get(&self.stack, 0), get(&self.stack, 1));
                        self.stack.clear();
                    }
                    _ => self.stack.clear(),
                },
                _ => {
                    let stack = core::mem::take(&mut self.stack);
                    let own = |at: usize| get(&stack, at);
                    match byte {
                        13 => {
                            self.left = own(0);
                            self.at = (self.left, 0.0);
                        }
                        21 => self.go(tracer, own(0), own(1)),
                        22 => self.go(tracer, own(0), 0.0),
                        4 => self.go(tracer, 0.0, own(0)),
                        5 => self.line(tracer, own(0), own(1)),
                        6 => self.line(tracer, own(0), 0.0),
                        7 => self.line(tracer, 0.0, own(0)),
                        8 => self.curve(tracer, core::array::from_fn(own)),
                        30 => self.curve(tracer, [0.0, own(0), own(1), own(2), own(3), 0.0]),
                        31 => self.curve(tracer, [own(0), 0.0, own(1), own(2), 0.0, own(3)]),
                        9 => {
                            // Fechar não muda onde está a caneta.
                            let at = self.at;
                            tracer.close();
                            self.at = at;
                        }
                        _ => {}
                    }
                }
            }
            if let Some(points) = self.flex.take_if(|points| points.len() == 7) {
                // O primeiro é só de referência; os outros seis são as duas curvas.
                tracer.curve(points[1], points[2], points[3]);
                tracer.curve(points[4], points[5], points[6]);
            }
        }
        Some(false)
    }

    /// As funções de fora que toda a gente usa.
    fn call(&mut self) -> Option<()> {
        let (kind, count) = (self.stack.pop()? as i32, self.stack.pop()? as usize);
        let from = self.stack.len().checked_sub(count)?;
        let mut values = self.stack.split_off(from);
        match kind {
            1 => self.flex = Some(Vec::new()),
            2 => {}
            0 => {
                self.flex = None;
                self.given = Vec::from([self.at.1, self.at.0]);
            }
            // Trocar as ajudas, que aqui não se usam: a resposta é o bocado de programa a correr.
            3 => self.given = Vec::from([3.0]),
            _ => {
                values.reverse();
                self.given = values;
            }
        }
        Some(())
    }
}
