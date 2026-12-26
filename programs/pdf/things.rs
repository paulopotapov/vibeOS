//! As peças de que é feito um PDF: números, textos, nomes, listas, dicionários e bocados
//! de dados. Vêm escritas como num programa, e aqui leem-se.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

/// Quantas listas e dicionários podem estar uns dentro dos outros.
const MAX_DEPTH: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub enum Thing {
    Nothing,
    Yes(bool),
    Number(f64),
    Text(Rc<[u8]>),
    Name(Rc<str>),
    List(Rc<Vec<Thing>>),
    Map(Rc<Map>),
    Flow(Rc<Flow>),
    /// Está noutro sítio do ficheiro, com este número.
    Link(u32),
}

/// Um dicionário.
#[derive(Debug, Default, PartialEq)]
pub struct Map(pub BTreeMap<Rc<str>, Thing>);

/// Um bocado de dados, talvez comprimidos: onde estão no ficheiro, ou os próprios.
#[derive(Debug, PartialEq)]
pub struct Flow {
    pub map: Rc<Map>,
    /// O número dele, para guardar o que se fizer com isto. Zero se não tiver.
    pub id: u32,
    pub data: Rc<[u8]>,
}

impl Map {
    /// O que lá está, sem ir buscar o que estiver noutro sítio.
    pub fn raw(&self, name: &str) -> &Thing {
        self.0.get(name).unwrap_or(&Thing::Nothing)
    }
}

impl Thing {
    pub fn number(&self) -> Option<f32> {
        if let Thing::Number(value) = self { Some(*value as f32) } else { None }
    }

    pub fn whole(&self) -> Option<i64> {
        if let Thing::Number(value) = self { Some(*value as i64) } else { None }
    }

    /// Um número que serve para contar.
    pub fn size(&self) -> Option<usize> {
        self.whole().and_then(|value| usize::try_from(value).ok())
    }

    pub fn name(&self) -> Option<&str> {
        if let Thing::Name(name) = self { Some(name) } else { None }
    }

    pub fn text(&self) -> Option<&[u8]> {
        if let Thing::Text(text) = self { Some(text) } else { None }
    }

    pub fn list(&self) -> Option<&Rc<Vec<Thing>>> {
        if let Thing::List(list) = self { Some(list) } else { None }
    }

    /// O dicionário, ou o que vem com um bocado de dados.
    pub fn map(&self) -> Option<&Rc<Map>> {
        match self {
            Thing::Map(map) => Some(map),
            Thing::Flow(flow) => Some(&flow.map),
            _ => None,
        }
    }

    pub fn flow(&self) -> Option<&Rc<Flow>> {
        if let Thing::Flow(flow) = self { Some(flow) } else { None }
    }

    pub fn is_nothing(&self) -> bool {
        *self == Thing::Nothing
    }
}

/// O que se lê a seguir: uma peça, ou uma palavra que não é nenhuma, como `obj` ou `Tj`.
pub enum Piece<'a> {
    Thing(Thing),
    Word(&'a [u8]),
}

pub struct Scanner<'a> {
    pub data: &'a [u8],
    pub at: usize,
    /// Nas páginas não há ligações: `1 0 R` seria outra coisa.
    pub has_links: bool,
}

pub fn is_space(byte: u8) -> bool {
    matches!(byte, 0 | 9 | 10 | 12 | 13 | 32)
}

fn is_mark(byte: u8) -> bool {
    matches!(byte, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

pub fn hex(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).map(|digit| digit as u8)
}

impl<'a> Scanner<'a> {
    pub fn new(data: &'a [u8], at: usize) -> Self {
        Scanner { data, at: at.min(data.len()), has_links: true }
    }

    fn peek(&self) -> Option<u8> {
        self.data.get(self.at).copied()
    }

    pub fn skip_spaces(&mut self) {
        while let Some(byte) = self.peek() {
            if byte == b'%' {
                // Um comentário vai até ao fim da linha.
                while self.peek().is_some_and(|byte| !matches!(byte, 10 | 13)) {
                    self.at += 1;
                }
            } else if is_space(byte) {
                self.at += 1;
            } else {
                return;
            }
        }
    }

    /// Uma palavra, até ao próximo espaço ou sinal.
    pub fn word(&mut self) -> &'a [u8] {
        let start = self.at;
        while self.peek().is_some_and(|byte| !is_space(byte) && !is_mark(byte)) {
            self.at += 1;
        }
        self.data.get(start..self.at).unwrap_or(&[])
    }

    /// Só um número inteiro sem sinal; se não for, fica tudo como estava.
    pub fn count(&mut self) -> Option<u64> {
        let start = self.at;
        self.skip_spaces();
        let found = whole(self.word());
        if found.is_none() {
            self.at = start;
        }
        found
    }

    /// Salta esta palavra, se for a que vem a seguir.
    pub fn eat(&mut self, word: &[u8]) -> bool {
        let start = self.at;
        self.skip_spaces();
        if self.word() == word {
            return true;
        }
        self.at = start;
        false
    }

    /// Uma peça inteira. As palavras soltas não contam.
    pub fn thing(&mut self) -> Option<Thing> {
        self.piece_in(0).and_then(|piece| if let Piece::Thing(thing) = piece { Some(thing) } else { None })
    }

    pub fn piece(&mut self) -> Option<Piece<'a>> {
        self.piece_in(0)
    }

    fn piece_in(&mut self, depth: usize) -> Option<Piece<'a>> {
        self.skip_spaces();
        let thing = match self.peek()? {
            b'/' => {
                self.at += 1;
                Thing::Name(self.name())
            }
            b'(' => Thing::Text(self.text().into()),
            b'<' if self.data.get(self.at + 1) == Some(&b'<') => {
                self.at += 2;
                Thing::Map(Rc::new(self.map(depth)?))
            }
            b'<' => Thing::Text(self.hex_text().into()),
            b'[' => {
                self.at += 1;
                let mut list = Vec::new();
                loop {
                    self.skip_spaces();
                    match self.peek() {
                        None => break,
                        Some(b']') => {
                            self.at += 1;
                            break;
                        }
                        Some(_) if depth >= MAX_DEPTH => return None,
                        Some(_) => {}
                    }
                    let start = self.at;
                    match self.piece_in(depth + 1) {
                        Some(Piece::Thing(thing)) => list.push(thing),
                        // Uma palavra que não devia estar aqui: faltou fechar a lista.
                        Some(Piece::Word(word)) if word.len() > 1 => {
                            self.at = start;
                            break;
                        }
                        Some(Piece::Word(_)) => {}
                        None => break,
                    }
                }
                Thing::List(Rc::new(list))
            }
            b')' | b'>' | b']' | b'{' | b'}' => {
                self.at += 1;
                return Some(Piece::Word(&self.data[self.at - 1..self.at]));
            }
            _ => {
                let word = self.word();
                match word {
                    b"true" => Thing::Yes(true),
                    b"false" => Thing::Yes(false),
                    b"null" => Thing::Nothing,
                    _ => match number(word) {
                        Some(value) => self.link(word).unwrap_or(Thing::Number(value)),
                        None => return Some(Piece::Word(word)),
                    },
                }
            }
        };
        Some(Piece::Thing(thing))
    }

    /// `12 0 R`, se for isso que aqui está.
    fn link(&mut self, first: &[u8]) -> Option<Thing> {
        if !self.has_links {
            return None;
        }
        let id = whole(first)?;
        let start = self.at;
        if self.count().is_some() && self.eat(b"R") {
            return Some(u32::try_from(id).map_or(Thing::Nothing, Thing::Link));
        }
        self.at = start;
        None
    }

    fn name(&mut self) -> Rc<str> {
        let word = self.word();
        if !word.contains(&b'#') && word.is_ascii() {
            return core::str::from_utf8(word).unwrap_or("").into();
        }
        let mut out = Vec::with_capacity(word.len());
        let mut at = 0;
        while at < word.len() {
            let code = (word[at] == b'#').then(|| Some(hex(*word.get(at + 1)?)? << 4 | hex(*word.get(at + 2)?)?)).flatten();
            out.push(code.unwrap_or(word[at]));
            at += if code.is_some() { 3 } else { 1 };
        }
        match core::str::from_utf8(&out) {
            Ok(text) => text.into(),
            // Nem todos escrevem os nomes em UTF-8: cada byte fica uma letra.
            Err(_) => out.iter().map(|byte| char::from(*byte)).collect::<String>().into(),
        }
    }

    fn text(&mut self) -> Vec<u8> {
        self.at += 1;
        let (mut out, mut depth) = (Vec::new(), 1);
        while let Some(byte) = self.peek() {
            self.at += 1;
            match byte {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                b'\\' => {
                    let Some(next) = self.peek() else { break };
                    self.at += 1;
                    match next {
                        b'n' => out.push(10),
                        b'r' => out.push(13),
                        b't' => out.push(9),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut value = u32::from(next - b'0');
                            for _ in 0..2 {
                                let Some(digit @ b'0'..=b'7') = self.peek() else { break };
                                value = value * 8 + u32::from(digit - b'0');
                                self.at += 1;
                            }
                            out.push(value as u8);
                        }
                        // A linha continua na seguinte.
                        13 => self.at += usize::from(self.peek() == Some(10)),
                        10 => {}
                        other => out.push(other),
                    }
                    continue;
                }
                13 => {
                    self.at += usize::from(self.peek() == Some(10));
                    out.push(10);
                    continue;
                }
                _ => {}
            }
            out.push(byte);
        }
        out
    }

    fn hex_text(&mut self) -> Vec<u8> {
        self.at += 1;
        let mut digits = Vec::new();
        while let Some(byte) = self.peek() {
            self.at += 1;
            if byte == b'>' {
                break;
            }
            digits.extend(hex(byte));
        }
        digits.chunks(2).map(|pair| pair[0] << 4 | pair.get(1).copied().unwrap_or(0)).collect()
    }

    /// O que está entre `<<` e `>>`.
    fn map(&mut self, depth: usize) -> Option<Map> {
        if depth >= MAX_DEPTH {
            return None;
        }
        let mut map = Map::default();
        loop {
            self.skip_spaces();
            match self.peek() {
                Some(b'/') => self.at += 1,
                Some(b'>') => {
                    self.at += 1 + usize::from(self.data.get(self.at + 1) == Some(&b'>'));
                    return Some(map);
                }
                // Está cortado: fica o que se leu.
                None => return Some(map),
                Some(_) => {
                    let start = self.at;
                    if let Some(Piece::Word(b"endobj" | b"stream")) = self.piece_in(depth + 1) {
                        self.at = start;
                        return Some(map);
                    }
                    continue;
                }
            }
            let name = self.name();
            self.skip_spaces();
            // Um nome sem valor nenhum a seguir.
            if self.peek() == Some(b'>') && self.data.get(self.at + 1) == Some(&b'>') {
                continue;
            }
            if let Some(Piece::Thing(thing)) = self.piece_in(depth + 1) {
                map.0.insert(name, thing);
            }
        }
    }
}

fn whole(word: &[u8]) -> Option<u64> {
    if word.is_empty() || word.len() > 15 {
        return None;
    }
    word.iter().try_fold(0, |value, byte| byte.is_ascii_digit().then(|| value * 10 + u64::from(byte - b'0')))
}

/// Como os programas os escrevem, que nem sempre é bem: `--5`, `.5`, `4.`, `1.2-3`.
pub fn number(word: &[u8]) -> Option<f64> {
    let (mut at, mut is_less) = (0, false);
    while let Some(sign @ (b'+' | b'-')) = word.get(at) {
        is_less |= *sign == b'-';
        at += 1;
    }
    let (mut value, mut part, mut seen) = (0.0, 0.0, false);
    for byte in &word[at..] {
        match byte {
            b'0'..=b'9' if part == 0.0 => value = value * 10.0 + f64::from(byte - b'0'),
            b'0'..=b'9' => {
                value += f64::from(byte - b'0') * part;
                part /= 10.0;
            }
            b'.' if part == 0.0 => {
                part = 0.1;
                continue;
            }
            b'-' if seen => break,
            _ => return None,
        }
        seen = true;
    }
    (seen || part > 0.0 && word.len() == 1).then_some(if is_less { -value } else { value })
}

/// Um texto para se ler: em UTF-16 ou UTF-8 se o disser, senão uma letra por byte.
pub fn readable(text: &[u8]) -> String {
    match text {
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => text.iter().map(|byte| super::names::PLAIN.get(usize::from(byte.wrapping_sub(0x80))).copied().filter(|_| *byte >= 0x80 && *byte < 0xa0).unwrap_or(char::from(*byte))).collect(),
    }
}

pub fn wide(text: &[u8], join: fn([u8; 2]) -> u16) -> String {
    let codes = text.chunks_exact(2).map(|pair| join([pair[0], pair[1]]));
    char::decode_utf16(codes).map(|letter| letter.unwrap_or('\u{fffd}')).collect()
}
