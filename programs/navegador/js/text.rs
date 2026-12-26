//! Os textos do JavaScript. Contam-se em bocados de 16 bits, mas quase todos só têm ASCII e
//! esses guardam-se com um byte por letra.
//!
//! Cada texto é uma parte de uma folha que pode ser de vários. Juntar algo ao fim de um texto
//! que acaba onde a folha acaba só escreve o que é novo: fazer um texto grande letra a letra
//! não o copia de cada vez.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::cmp::Ordering;

pub enum Sheet {
    Narrow(Vec<u8>),
    Wide(Vec<u16>),
}

#[derive(Clone)]
pub struct Text {
    sheet: Rc<RefCell<Sheet>>,
    start: u32,
    len: u32,
}

impl From<&str> for Text {
    fn from(text: &str) -> Self {
        if text.is_ascii() { Self::whole(Sheet::Narrow(text.as_bytes().to_vec())) } else { Self::whole(Sheet::Wide(text.encode_utf16().collect())) }
    }
}

impl From<String> for Text {
    fn from(text: String) -> Self {
        if text.is_ascii() { Self::whole(Sheet::Narrow(text.into_bytes())) } else { Self::from(&text[..]) }
    }
}

impl Text {
    fn whole(sheet: Sheet) -> Self {
        let len = match &sheet {
            Sheet::Narrow(bytes) => bytes.len(),
            Sheet::Wide(units) => units.len(),
        };
        Self { sheet: Rc::new(RefCell::new(sheet)), start: 0, len: len as u32 }
    }

    pub fn from_units(units: &[u16]) -> Self {
        if units.iter().all(|unit| *unit < 128) {
            return Self::whole(Sheet::Narrow(units.iter().map(|unit| *unit as u8).collect()));
        }
        Self::whole(Sheet::Wide(units.to_vec()))
    }

    /// É o mesmo bocado da mesma folha? Se for, o que lá está é igual.
    pub fn is_same_slice(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.sheet, &other.sheet) && self.start == other.start && self.len == other.len
    }

    pub fn len(&self) -> usize {
        self.len as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn range(&self) -> core::ops::Range<usize> {
        self.start as usize..(self.start + self.len) as usize
    }

    /// `at` tem de estar dentro do texto.
    pub fn unit(&self, at: usize) -> u16 {
        match &*self.sheet.borrow() {
            Sheet::Narrow(bytes) => bytes[self.start as usize + at].into(),
            Sheet::Wide(units) => units[self.start as usize + at],
        }
    }

    pub fn get(&self, at: usize) -> Option<u16> {
        (at < self.len()).then(|| self.unit(at))
    }

    pub fn units(&self) -> Vec<u16> {
        match &*self.sheet.borrow() {
            Sheet::Narrow(bytes) => bytes[self.range()].iter().map(|byte| u16::from(*byte)).collect(),
            Sheet::Wide(units) => units[self.range()].to_vec(),
        }
    }

    /// De `from` até `to`, que não conta. Não copia nada.
    pub fn slice(&self, from: usize, to: usize) -> Self {
        let to = to.min(self.len());
        let from = from.min(to);
        // Um bocadinho não deve segurar uma folha enorme.
        if self.sheet_len() > 4096 && to - from < 64 {
            return match &*self.sheet.borrow() {
                Sheet::Narrow(bytes) => Self::whole(Sheet::Narrow(bytes[self.start as usize + from..self.start as usize + to].to_vec())),
                Sheet::Wide(units) => Self::from_units(&units[self.start as usize + from..self.start as usize + to]),
            };
        }
        Self { sheet: self.sheet.clone(), start: self.start + from as u32, len: (to - from) as u32 }
    }

    fn sheet_len(&self) -> usize {
        match &*self.sheet.borrow() {
            Sheet::Narrow(bytes) => bytes.len(),
            Sheet::Wide(units) => units.len(),
        }
    }

    pub fn concat(&self, other: &Self) -> Self {
        if other.is_empty() {
            return self.clone();
        }
        if self.is_empty() {
            return other.clone();
        }
        let is_last = self.range().end == self.sheet_len();
        if Rc::ptr_eq(&self.sheet, &other.sheet) {
            let mut sheet = self.sheet.borrow_mut();
            let joined = |start| Self { sheet: self.sheet.clone(), start, len: self.len + other.len };
            return match &mut *sheet {
                Sheet::Narrow(bytes) if is_last => {
                    bytes.extend_from_within(other.range());
                    joined(self.start)
                }
                Sheet::Wide(units) if is_last => {
                    units.extend_from_within(other.range());
                    joined(self.start)
                }
                Sheet::Narrow(bytes) => Self::whole(Sheet::Narrow([&bytes[self.range()], &bytes[other.range()]].concat())),
                Sheet::Wide(units) => Self::whole(Sheet::Wide([&units[self.range()], &units[other.range()]].concat())),
            };
        }
        let mut sheet = self.sheet.borrow_mut();
        let joined = || Self { sheet: self.sheet.clone(), start: self.start, len: self.len + other.len };
        match (&mut *sheet, &*other.sheet.borrow()) {
            (Sheet::Narrow(left), Sheet::Narrow(right)) if is_last => {
                left.extend_from_slice(&right[other.range()]);
                joined()
            }
            (Sheet::Wide(left), Sheet::Wide(right)) if is_last => {
                left.extend_from_slice(&right[other.range()]);
                joined()
            }
            (Sheet::Wide(left), Sheet::Narrow(right)) if is_last => {
                left.extend(right[other.range()].iter().map(|byte| u16::from(*byte)));
                joined()
            }
            (Sheet::Narrow(left), Sheet::Narrow(right)) => Self::whole(Sheet::Narrow([&left[self.range()], &right[other.range()]].concat())),
            (left, right) => {
                let mut units = Vec::with_capacity(self.len() + other.len());
                copy(left, self.range(), &mut units);
                copy(right, other.range(), &mut units);
                Self::whole(Sheet::Wide(units))
            }
        }
    }

    /// Chama `action` com o texto, sem o copiar se for ASCII.
    pub fn with<T>(&self, action: impl FnOnce(&str) -> T) -> T {
        if let Sheet::Narrow(bytes) = &*self.sheet.borrow() {
            // Só lá entra ASCII.
            return action(core::str::from_utf8(&bytes[self.range()]).unwrap_or_default());
        }
        action(&String::from_utf16_lossy(&self.units()))
    }

    pub fn show(&self) -> String {
        self.with(|text| text.into())
    }

    pub fn is(&self, other: &str) -> bool {
        self.len() <= other.len() && self.with(|text| text == other)
    }

    pub fn hash(&self) -> u32 {
        let mix = |hash: u32, unit: u16| (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193);
        match &*self.sheet.borrow() {
            Sheet::Narrow(bytes) => bytes[self.range()].iter().fold(0x811c_9dc5, |hash, byte| mix(hash, (*byte).into())),
            Sheet::Wide(units) => units[self.range()].iter().fold(0x811c_9dc5, |hash, unit| mix(hash, *unit)),
        }
    }

    /// Onde aparece `wanted`, a partir de `from`.
    pub fn find(&self, wanted: &Self, from: usize) -> Option<usize> {
        let last = self.len().checked_sub(wanted.len())?;
        if wanted.is_empty() {
            return Some(from.min(self.len()));
        }
        if let (Sheet::Narrow(all), Sheet::Narrow(some)) = (&*self.sheet.borrow(), &*wanted.sheet.borrow()) {
            let (all, some) = (&all[self.range()], &some[wanted.range()]);
            let mut at = from;
            while at <= last {
                at += all[at..=last].iter().position(|byte| *byte == some[0])?;
                if all[at..].starts_with(some) {
                    return Some(at);
                }
                at += 1;
            }
            return None;
        }
        (from..=last).find(|at| self.starts_at(wanted, *at))
    }

    pub fn starts_at(&self, wanted: &Self, at: usize) -> bool {
        at + wanted.len() <= self.len() && (0..wanted.len()).all(|index| self.unit(at + index) == wanted.unit(index))
    }

    /// O carácter inteiro que começa aqui, e quantos bocados ocupa.
    pub fn letter(&self, at: usize) -> (u32, usize) {
        let first = u32::from(self.unit(at));
        if (0xd800..0xdc00).contains(&first) {
            if let Some(second @ 0xdc00..0xe000) = self.get(at + 1).map(u32::from) {
                return (0x1_0000 + ((first - 0xd800) << 10 | (second - 0xdc00)), 2);
            }
        }
        (first, 1)
    }

    /// O número da posição se isto for `0`, `1`, `2`... tal como se escreve.
    pub fn index(&self) -> Option<u32> {
        if self.is_empty() || self.len() > 10 || !(48..58).contains(&self.unit(0)) {
            return None;
        }
        self.with(|text| {
            let is_plain = text.bytes().all(|byte| byte.is_ascii_digit()) && (text.len() == 1 || !text.starts_with('0'));
            text.parse().ok().filter(|number| is_plain && *number < u32::MAX)
        })
    }
}

fn copy(sheet: &Sheet, range: core::ops::Range<usize>, out: &mut Vec<u16>) {
    match sheet {
        Sheet::Narrow(bytes) => out.extend(bytes[range].iter().map(|byte| u16::from(*byte))),
        Sheet::Wide(units) => out.extend_from_slice(&units[range]),
    }
}

impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool {
        if self.len != other.len {
            return false;
        }
        if Rc::ptr_eq(&self.sheet, &other.sheet) && self.start == other.start {
            return true;
        }
        match (&*self.sheet.borrow(), &*other.sheet.borrow()) {
            (Sheet::Narrow(left), Sheet::Narrow(right)) => left[self.range()] == right[other.range()],
            (Sheet::Wide(left), Sheet::Wide(right)) => left[self.range()] == right[other.range()],
            _ => (0..self.len()).all(|at| self.unit(at) == other.unit(at)),
        }
    }
}

impl Eq for Text {}

impl Ord for Text {
    fn cmp(&self, other: &Self) -> Ordering {
        let both = self.len().min(other.len());
        let different = (0..both).map(|at| self.unit(at).cmp(&other.unit(at))).find(|order| order.is_ne());
        different.unwrap_or(self.len.cmp(&other.len))
    }
}

impl PartialOrd for Text {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Junta bocados de 16 bits, para fazer um texto de uma vez.
#[derive(Default)]
pub struct Builder(Vec<u16>);

impl Builder {
    pub fn len(&self) -> usize {
        self.0.len()
    }
}

impl Builder {
    pub fn push(&mut self, unit: u16) {
        self.0.push(unit);
    }

    pub fn letter(&mut self, code: u32) {
        match code.checked_sub(0x1_0000) {
            Some(high) => self.0.extend([0xd800 + (high >> 10) as u16, 0xdc00 + (high & 0x3ff) as u16]),
            None => self.0.push(code as u16),
        }
    }

    pub fn add(&mut self, text: &Text) {
        copy(&text.sheet.borrow(), text.range(), &mut self.0);
    }

    pub fn str(&mut self, text: &str) {
        self.0.extend(text.encode_utf16());
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn finish(self) -> Text {
        Text::from_units(&self.0)
    }
}
