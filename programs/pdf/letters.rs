//! As letras de um PDF. Quase sempre vêm dentro dele, num de quatro formatos; se não
//! vierem, usam-se as nossas mais parecidas, esticadas para ocuparem o mesmo.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use super::book::Book;
use super::codes::Codes;
use super::names::{spelled, Names};
use super::things::{Flow, Map, Thing};
use super::type1::Old;
use crate::faces::cff::{Pens, Titles};
use crate::faces::maps::look_up;
use crate::faces::woff::{self, Reader, Tables};
use crate::faces::outline;
use crate::shapes::{Matrix, Tracer};

/// Um desenho com este bit é da folha dos sinais, e não das letras.
const SIGN: u16 = 0x8000;
/// Quantas letras diferentes de um PDF ficam abertas.
const MAX_OPEN: usize = 60;

/// De onde vêm os desenhos.
enum Quill {
    True(Rc<Tables>),
    Pens(Rc<[u8]>, Box<Pens>),
    Old(Box<Old>),
    /// Cada letra é um pequeno desenho, como uma página.
    Drawn(Vec<Option<Rc<Flow>>>),
    /// As nossas, e os sinais que lhes faltam.
    Spare(Rc<Tables>, Rc<Tables>),
    Nothing,
}

pub struct Letters {
    pub id: u32,
    quill: Quill,
    /// Do tamanho em que estão desenhadas para o do texto.
    pub matrix: Matrix,
    /// Para as que têm mais de um byte por letra.
    codes: Option<Codes>,
    /// Que desenho é o de cada letra. Nas que têm muitas, só se não for o mesmo número.
    glyphs: Option<Vec<u16>>,
    widths: BTreeMap<u32, f32>,
    usual: f32,
    /// Quando se escreve para baixo: quanto se desce, e onde fica o meio da letra.
    falls: BTreeMap<u32, [f32; 3]>,
    fall: [f32; 2],
    words: Option<Codes>,
    /// O que vale cada letra de um byte, se o ficheiro não o disser.
    plain: Vec<String>,
    pub stock: Option<Rc<Map>>,
    pub is_down: bool,
}

/// Uma letra de um texto.
pub struct Mark {
    pub code: u32,
    pub glyph: u16,
    /// Quanto se anda depois dela, em partes do tamanho da letra.
    pub step: f32,
    /// Onde se começa a desenhar, quando se escreve para baixo.
    pub from: (f32, f32),
    /// É um espaço, dos que se podem alargar.
    pub is_space: bool,
}

/// As letras já abertas, e as listas de nomes.
pub struct Shelf {
    pub names: Names,
    spare: RefCell<BTreeMap<&'static str, Rc<Tables>>>,
    open: RefCell<BTreeMap<u32, Rc<Letters>>>,
    /// Cada letras abertas têm um número só delas.
    count: Cell<u32>,
}

impl Shelf {
    pub fn new() -> Self {
        Shelf { names: Names::read(), spare: RefCell::default(), open: RefCell::default(), count: Cell::new(0) }
    }

    fn spare(&self, name: &'static str) -> Rc<Tables> {
        let data: &[u8] = match name {
            "sans" => include_bytes!("letras/sans.woff"),
            "mono-bold" => include_bytes!("letras/mono-bold.woff"),
            "sans-bold" => include_bytes!("letras/sans-bold.woff"),
            "serif" => include_bytes!("letras/serif.woff"),
            "serif-bold" => include_bytes!("letras/serif-bold.woff"),
            "serif-italic" => include_bytes!("letras/serif-italic.woff"),
            "mono" => include_bytes!("letras/mono.woff"),
            _ => include_bytes!("letras/signs.woff"),
        };
        self.spare.borrow_mut().entry(name).or_insert_with(|| Rc::new(woff::open(data).unwrap_or_default())).clone()
    }

    /// As letras que este dicionário descreve.
    pub fn open(&self, book: &Book, thing: &Thing) -> Option<Rc<Letters>> {
        let id = if let Thing::Link(id) = thing { *id } else { 0 };
        if let Some(known) = self.open.borrow().get(&id).filter(|_| id > 0) {
            return Some(known.clone());
        }
        let map = book.get(thing).map()?.clone();
        self.count.set(self.count.get() + 1);
        let letters = Rc::new(Letters::read(self, book, &map, self.count.get()));
        if id > 0 {
            let mut open = self.open.borrow_mut();
            if open.len() >= MAX_OPEN {
                open.clear();
            }
            open.insert(id, letters.clone());
        }
        Some(letters)
    }
}

fn glyph_in(tables: &Tables, platform: (u16, u16), code: u32) -> Option<u16> {
    let data = tables.get(b"cmap")?;
    let count = Reader::new(data, 2).u16()?;
    (0..usize::from(count)).find_map(|index| {
        let mut entry = Reader::new(data, 4 + 8 * index);
        if (entry.u16()?, entry.u16()?) != platform {
            return None;
        }
        let at = entry.u32()? as usize;
        look_up(data, at, Reader::new(data, at).u16()?, code).filter(|glyph| *glyph != 0)
    })
}

fn glyph_of(tables: &Tables, letter: char) -> Option<u16> {
    [(3, 10), (3, 1), (0, 3), (0, 4), (0, 1), (0, 0)].into_iter().find_map(|platform| glyph_in(tables, platform, letter.into()))
}

/// Quantas partes tem a altura de uma letra.
fn units(tables: &Tables) -> f32 {
    tables.get(b"head").and_then(|head| Reader::new(head, 18).u16()).filter(|units| *units > 0).map_or(1000.0, f32::from)
}

fn width_in(tables: &Tables, glyph: u16) -> Option<f32> {
    let count = Reader::new(tables.get(b"hhea")?, 34).u16()?.max(1);
    Reader::new(tables.get(b"hmtx")?, 4 * usize::from(glyph.min(count - 1))).u16().map(|width| f32::from(width) / units(tables))
}

/// As letras de um TrueType pelo nome, para os que não têm mais nenhuma lista.
fn titles(tables: &Tables, names: &Names) -> BTreeMap<String, u16> {
    let mut out = BTreeMap::new();
    let Some(data) = tables.get(b"post").filter(|data| data.starts_with(&[0, 2, 0, 0])) else { return out };
    let count = usize::from(Reader::new(data, 32).u16().unwrap_or(0));
    let mut words = Vec::new();
    let mut reader = Reader::new(data, 34 + 2 * count);
    while let Some(word) = reader.u8().and_then(|len| reader.take(len.into())) {
        words.push(word);
    }
    // Os primeiros 258 são os do Mac; os que se usam mais vêm logo a seguir aos espaços.
    let _ = names;
    for glyph in 0..count {
        let index = usize::from(Reader::new(data, 34 + 2 * glyph).u16().unwrap_or(0));
        if let Some(word) = index.checked_sub(258).and_then(|index| words.get(index)) {
            out.insert(String::from_utf8_lossy(word).into_owned(), glyph as u16);
        }
    }
    out
}

impl Letters {
    fn read(shelf: &Shelf, book: &Book, map: &Map, id: u32) -> Letters {
        let kind = book.look(map, "Subtype");
        let mut letters = Letters {
            id,
            quill: Quill::Nothing,
            matrix: Matrix([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]),
            codes: None,
            glyphs: None,
            widths: BTreeMap::new(),
            usual: 0.0,
            falls: BTreeMap::new(),
            fall: [0.88, -1.0],
            words: book.look(map, "ToUnicode").flow().map(|flow| Codes::read(&book.unpack(flow))),
            plain: Vec::new(),
            stock: None,
            is_down: false,
        };
        match kind.name() {
            Some("Type0") => letters.read_many(shelf, book, map),
            Some("Type3") => letters.read_drawn(shelf, book, map),
            _ => letters.read_few(shelf, book, map),
        }
        letters
    }

    /// Os desenhos que vêm no ficheiro, se vierem.
    fn read_quill(&mut self, book: &Book, about: &Map) -> Option<Rc<[u8]>> {
        let file = book.look_any(about, &["FontFile3", "FontFile2", "FontFile"]);
        let data: Rc<[u8]> = book.unpack(file.flow()?).into();
        let is_table = matches!(data.get(..4), Some([0, 1, 0, 0] | b"true" | b"OTTO"));
        if is_table {
            let tables = woff::open(&data)?;
            if let Some(inner) = tables.get(b"CFF ") {
                let inner: Rc<[u8]> = inner.as_slice().into();
                let pens = Pens::read(&inner)?;
                let scale = pens.scale.unwrap_or(0.001);
                self.matrix = Matrix([scale, 0.0, 0.0, scale, 0.0, 0.0]);
                self.quill = Quill::Pens(inner.clone(), Box::new(pens));
                return Some(inner);
            }
            let scale = 1.0 / units(&tables);
            self.matrix = Matrix([scale, 0.0, 0.0, scale, 0.0, 0.0]);
            self.quill = Quill::True(Rc::new(tables));
        } else if data.first() == Some(&1) {
            let pens = Pens::read(&data)?;
            let scale = pens.scale.unwrap_or(0.001);
            self.matrix = Matrix([scale, 0.0, 0.0, scale, 0.0, 0.0]);
            self.quill = Quill::Pens(data.clone(), Box::new(pens));
        } else {
            let old = Old::read(&data)?;
            if let Some(matrix) = old.matrix.filter(|matrix| matrix[0] != 0.0) {
                self.matrix = Matrix(matrix);
            }
            self.quill = Quill::Old(Box::new(old));
        }
        Some(data)
    }

    /// Escolhe umas nossas, pelo nome e pelo que se diz delas.
    fn borrow(&mut self, shelf: &Shelf, name: &str, flags: i64) {
        // `ABCDEF+Nome` quer dizer que só vinham algumas.
        let name = name.rsplit_once('+').map_or(name, |(_, name)| name).to_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        let is_bold = has(&["bold", "black", "heavy", "demi"]) || flags & 1 << 18 != 0;
        let is_leaning = has(&["italic", "oblique"]) || flags & 1 << 6 != 0;
        let is_mono = has(&["courier", "mono", "consol", "typewriter"]) || flags & 1 != 0;
        let is_sans = has(&["helvetica", "arial", "sans", "verdana", "calibri", "tahoma"]);
        let is_serif = !is_sans && (flags & 2 != 0 || has(&["times", "serif", "roman", "georgia", "garamond", "palatino", "book", "minion", "cambria", "symbol"]));
        let (kind, must_lean) = match (is_mono, is_serif, is_bold, is_leaning) {
            (true, _, true, _) => ("mono-bold", is_leaning),
            (true, ..) => ("mono", is_leaning),
            (_, true, false, true) => ("serif-italic", false),
            (_, true, true, _) => ("serif-bold", is_leaning),
            (_, true, false, _) => ("serif", false),
            (_, _, true, _) => ("sans-bold", is_leaning),
            _ => ("sans", is_leaning),
        };
        let tables = shelf.spare(kind);
        let scale = 1.0 / units(&tables);
        self.matrix = Matrix([scale, 0.0, if must_lean { 0.21 * scale } else { 0.0 }, scale, 0.0, 0.0]);
        self.quill = Quill::Spare(tables, shelf.spare("signs"));
    }

    fn spare_glyph(&self, letter: char) -> u16 {
        let Quill::Spare(tables, signs) = &self.quill else { return 0 };
        glyph_of(tables, letter).or_else(|| glyph_of(signs, letter).map(|glyph| glyph | SIGN)).unwrap_or(0)
    }

    /// Um byte por letra.
    fn read_few(&mut self, shelf: &Shelf, book: &Book, map: &Map) {
        let names = &shelf.names;
        let base = book.look(map, "BaseFont").name().map(String::from).unwrap_or_default();
        let about = book.look(map, "FontDescriptor").map().cloned().unwrap_or_default();
        let flags = book.look(&about, "Flags").whole().unwrap_or(0);
        let data = self.read_quill(book, &about);
        if data.is_none() {
            self.borrow(shelf, &base, flags);
        }
        let encoding = book.look(map, "Encoding");
        let usual = encoding.name().map(String::from).or_else(|| book.look(encoding.map()?, "BaseEncoding").name().map(String::from));
        let is_symbol = flags & 4 != 0;
        let mut list: Vec<Rc<str>> = Vec::new();
        list.resize(256, "".into());
        let fill = |list: &mut Vec<Rc<str>>, name: &str| {
            for (own, name) in list.iter_mut().zip(names.list(name)) {
                *own = (*name).into();
            }
        };
        let plain = base.rsplit_once('+').map_or(&*base, |(_, name)| name);
        let is_spare = matches!(self.quill, Quill::Spare(..));
        // Primeiro o que as próprias letras dizem, depois o que diz o PDF.
        match (&self.quill, &usual) {
            (_, Some(name)) => fill(&mut list, name),
            (Quill::Old(old), _) if !old.codes.is_empty() => old.codes.iter().for_each(|(code, name)| list[usize::from(*code)] = name.as_str().into()),
            (Quill::Spare(..), _) if plain.starts_with("Symbol") => fill(&mut list, "Symbol"),
            (Quill::Spare(..), _) if plain.contains("Dingbats") => fill(&mut list, "Dingbats"),
            _ => fill(&mut list, "Standard"),
        }
        let titles = if let (Quill::Pens(..), Some(data)) = (&self.quill, &data) { Titles::read(data) } else { None };
        let own_codes = titles.as_ref().and_then(|titles| titles.codes.as_ref()).filter(|_| usual.is_none());
        if let (Some(codes), Some(titles)) = (own_codes, &titles) {
            for (code, glyph) in codes {
                let number = titles.numbers.get(usize::from(*glyph)).copied().unwrap_or(0);
                list[usize::from(*code)] = names.usual(number, &titles.words).into();
            }
        }
        let mut changed = [false; 256];
        if let Some(changes) = encoding.map().and_then(|map| book.look(map, "Differences").list().cloned()) {
            let mut code = 0;
            for change in changes.iter() {
                match book.get(change) {
                    Thing::Number(value) => code = value as usize,
                    Thing::Name(name) => {
                        if let Some(own) = list.get_mut(code) {
                            *own = name;
                            changed[code] = true;
                        }
                        code += 1;
                    }
                    _ => {}
                }
            }
        }
        let has_list = usual.is_some() || !encoding.is_nothing();
        let glyphs: Vec<u16> = match &self.quill {
            Quill::Old(old) => list.iter().map(|name| old.glyph(name).unwrap_or(0)).collect(),
            Quill::Pens(..) => {
                let numbers = titles.as_ref().map_or(&[][..], |titles| &titles.numbers);
                let words = titles.as_ref().map_or(&[][..], |titles| &titles.words);
                let places: BTreeMap<&str, u16> = numbers.iter().enumerate().rev().map(|(glyph, number)| (names.usual(*number, words), glyph as u16)).collect();
                let has_places = titles.as_ref().is_some_and(|titles| titles.has_places);
                // Umas letras feitas para muitas, usadas como se fossem poucas.
                list.iter().enumerate().map(|(code, name)| if has_places { code as u16 } else { places.get(&**name).copied().unwrap_or(0) }).collect()
            }
            Quill::True(tables) => {
                let titles = titles_if_needed(tables, names);
                let mac = names.list("Mac");
                (0..256u32).map(|code| {
                    let name = &list[code as usize];
                    let by_name = || {
                        let letter = names.letter(name);
                        letter
                            .and_then(|letter| glyph_of(tables, letter))
                            .or_else(|| mac.iter().position(|other| *other == &**name && !name.is_empty()).and_then(|code| glyph_in(tables, (1, 0), code as u32)))
                            .or_else(|| titles.get(&**name).copied())
                    };
                    let by_code = || {
                        [0xf000, 0, 0xf100, 0xf200].into_iter().find_map(|more| glyph_in(tables, (3, 0), more + code)).or_else(|| glyph_in(tables, (1, 0), code))
                    };
                    let found = if has_list && (!is_symbol || changed[code as usize]) { by_name().or_else(by_code) } else { by_code().or_else(by_name) };
                    // Sem lista nenhuma, o número é o do desenho.
                    found.unwrap_or(if tables.contains_key(b"cmap") { 0 } else { code as u16 })
                }).collect()
            }
            Quill::Spare(..) => list.iter().map(|name| names.letter(name).map_or(0, |letter| self.spare_glyph(letter))).collect(),
            _ => Vec::new(),
        };
        self.plain = list.iter().map(|name| names.text(name).unwrap_or_default()).collect();
        // As larguras vêm quase sempre; as nossas são iguais às das letras do costume.
        self.usual = book.look(&about, "MissingWidth").number().unwrap_or(0.0) / 1000.0;
        let first = book.look(map, "FirstChar").whole().unwrap_or(0) as u32;
        let widths = book.numbers(map.raw("Widths"));
        self.widths = widths.iter().zip(first..).map(|(width, code)| (code, width / 1000.0)).collect();
        if widths.is_empty() {
            let own = |glyph: u16| match &self.quill {
                Quill::True(tables) => width_in(tables, glyph),
                Quill::Spare(tables, signs) => if glyph & SIGN != 0 { width_in(signs, glyph & !SIGN) } else { width_in(tables, glyph) },
                _ => Some(0.5),
            };
            self.widths = glyphs.iter().zip(0..).filter(|(glyph, _)| **glyph != 0).filter_map(|(glyph, code)| Some((code, own(*glyph)?))).collect();
        }
        let _ = is_spare;
        self.glyphs = Some(glyphs);
    }

    /// Letras de línguas com muitas, ou quaisquer, com dois bytes cada uma.
    fn read_many(&mut self, shelf: &Shelf, book: &Book, map: &Map) {
        let encoding = book.look(map, "Encoding");
        let codes = match &encoding {
            Thing::Flow(flow) => Codes::read(&book.unpack(flow)),
            other => Codes::named(other.name().unwrap_or("Identity-H")),
        };
        self.is_down = codes.is_down;
        let inner = book.look(map, "DescendantFonts").list().and_then(|list| book.get(list.first()?).map().cloned()).unwrap_or_default();
        let about = book.look(&inner, "FontDescriptor").map().cloned().unwrap_or_default();
        let data = self.read_quill(book, &about);
        if data.is_none() {
            let base = book.look(&inner, "BaseFont").name().map(String::from).unwrap_or_default();
            self.borrow(shelf, &base, book.look(&about, "Flags").whole().unwrap_or(0));
        }
        match (&self.quill, &data) {
            // As que se dizem TTF trazem a lista à parte, mesmo quando por dentro são OTF.
            (Quill::Pens(..), Some(data)) if book.look(&inner, "CIDToGIDMap").flow().is_none() => {
                if let Some(titles) = Titles::read(data).filter(|titles| titles.has_places) {
                    // O número de cada letra é um lugar, e o ficheiro diz que desenho está nele.
                    let most = titles.numbers.iter().max().copied().unwrap_or(0);
                    let mut glyphs = alloc::vec![0; usize::from(most) + 1];
                    titles.numbers.iter().enumerate().for_each(|(glyph, place)| glyphs[usize::from(*place)] = glyph as u16);
                    self.glyphs = Some(glyphs);
                }
            }
            _ => {
                if let Some(flow) = book.look(&inner, "CIDToGIDMap").flow() {
                    self.glyphs = Some(book.unpack(flow).chunks_exact(2).map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect());
                }
            }
        }
        self.usual = book.look(&inner, "DW").number().unwrap_or(1000.0) / 1000.0;
        // `10 [500 600] 20 30 700`: a partir de uma, uma a uma, ou de qual a qual.
        let each = |name: &str, size: usize, act: &mut dyn FnMut(u32, &[f32])| {
            let list = book.look(&inner, name);
            let list = list.list().map_or(&[][..], |list| &list[..]);
            let mut at = 0;
            while let Some(first) = list.get(at).and_then(|first| book.get(first).whole()) {
                match list.get(at + 1).map(|next| book.get(next)) {
                    Some(Thing::List(own)) => {
                        let own: Vec<f32> = own.iter().map(|value| book.get(value).number().unwrap_or(0.0)).collect();
                        own.chunks_exact(size).zip(first as u32..).for_each(|(values, letter)| act(letter, values));
                        at += 2;
                    }
                    Some(last) => {
                        let values: Vec<f32> = (0..size).filter_map(|more| book.get(list.get(at + 2 + more)?).number()).collect();
                        if values.len() == size {
                            (first..=last.whole().unwrap_or(0).min(first + 0xffff)).for_each(|letter| act(letter as u32, &values));
                        }
                        at += 2 + size;
                    }
                    None => break,
                }
            }
        };
        let mut widths = BTreeMap::new();
        each("W", 1, &mut |letter, values| _ = widths.insert(letter, values[0] / 1000.0));
        let mut falls = BTreeMap::new();
        each("W2", 3, &mut |letter, values| _ = falls.insert(letter, [values[0], values[1], values[2]].map(|value| value / 1000.0)));
        (self.widths, self.falls) = (widths, falls);
        if let [middle, step] = book.numbers(inner.raw("DW2"))[..] {
            self.fall = [middle / 1000.0, step / 1000.0];
        }
        self.codes = Some(codes);
    }

    fn read_drawn(&mut self, shelf: &Shelf, book: &Book, map: &Map) {
        let own = book.numbers(map.raw("FontMatrix"));
        self.matrix = Matrix(own.try_into().unwrap_or([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]));
        let procs = book.look(map, "CharProcs");
        let encoding = book.look(map, "Encoding");
        let mut all: Vec<Option<Rc<Flow>>> = Vec::new();
        all.resize(256, None);
        self.plain.resize(256, String::new());
        let changes = encoding.map().and_then(|map| book.look(map, "Differences").list().cloned());
        let mut code = 0;
        for change in changes.iter().flat_map(|changes| changes.iter()) {
            match book.get(change) {
                Thing::Number(value) => code = value as usize,
                Thing::Name(name) if code < 256 => {
                    all[code] = procs.map().and_then(|procs| book.look(procs, &name).flow().cloned());
                    self.plain[code] = shelf.names.text(&name).unwrap_or_default();
                    code += 1;
                }
                _ => {}
            }
        }
        self.stock = book.look(map, "Resources").map().cloned();
        let first = book.look(map, "FirstChar").whole().unwrap_or(0) as u32;
        let across = self.matrix.0[0].abs();
        self.widths = book.numbers(map.raw("Widths")).iter().zip(first..).map(|(width, code)| (code, width * across)).collect();
        self.quill = Quill::Drawn(all);
    }

    /// As letras de um texto, uma a uma.
    pub fn marks(&self, text: &[u8], mut act: impl FnMut(Mark)) {
        let mut at = 0;
        while at < text.len() {
            let Some(codes) = &self.codes else {
                let code = u32::from(text[at]);
                let glyph = self.glyphs.as_ref().and_then(|glyphs| glyphs.get(code as usize)).copied().unwrap_or(0);
                let step = self.widths.get(&code).copied().unwrap_or(self.usual);
                act(Mark { code, glyph, step, from: (0.0, 0.0), is_space: code == 32 });
                at += 1;
                continue;
            };
            let (code, size) = codes.next(&text[at..]);
            at += size;
            let letter = codes.letter(code).unwrap_or(0);
            let glyph = match (&self.quill, &self.glyphs) {
                (Quill::Spare(..), _) => self.word(code).and_then(|word| word.chars().next()).map_or(0, |letter| self.spare_glyph(letter)),
                (_, Some(glyphs)) => glyphs.get(letter as usize).copied().unwrap_or(0),
                _ => letter as u16,
            };
            let width = self.widths.get(&letter).copied().unwrap_or(self.usual);
            let (step, from) = if self.is_down {
                let [step, x, y] = self.falls.get(&letter).copied().unwrap_or([self.fall[1], width / 2.0, self.fall[0]]);
                (step, (-x, -y))
            } else {
                (width, (0.0, 0.0))
            };
            act(Mark { code, glyph, step, from, is_space: size == 1 && code == 32 });
        }
    }

    /// O que se lê nesta letra.
    pub fn word(&self, code: u32) -> Option<String> {
        let own = self.words.as_ref().and_then(|words| words.word(code)).filter(|word| !word.is_empty() && *word != "\0");
        let own = own.map(|word| if let (Some(letter), 1) = (word.chars().next(), word.chars().count()) { spelled(letter) } else { word.clone() });
        own.or_else(|| self.plain.get(code as usize).filter(|word| !word.is_empty()).cloned())
    }

    /// O programa que desenha esta letra, nas que são pequenos desenhos.
    pub fn drawing(&self, code: u32) -> Option<&Rc<Flow>> {
        if let Quill::Drawn(all) = &self.quill { all.get(code as usize)?.as_ref() } else { None }
    }

    pub fn is_drawn(&self) -> bool {
        matches!(self.quill, Quill::Drawn(_))
    }

    /// Quanto é preciso alargar uma letra nossa para ocupar o que a verdadeira ocupava.
    pub fn stretch(&self, mark: &Mark) -> f32 {
        let Quill::Spare(tables, signs) = &self.quill else { return 1.0 };
        if self.is_down || mark.step <= 0.0 {
            return 1.0;
        }
        let own = if mark.glyph & SIGN != 0 { width_in(signs, mark.glyph & !SIGN) } else { width_in(tables, mark.glyph) };
        let part = mark.step / own.filter(|own| *own > 0.0).unwrap_or(mark.step);
        // Uma diferença pequena não se nota, e uma enorme é porque a letra é outra.
        if (0.98..=1.02).contains(&part) { 1.0 } else { part.clamp(0.5, 1.3) }
    }

    /// Quanto tem de mudar o tamanho para ser outro, na chave das letras já pintadas.
    pub fn fine(&self) -> f32 {
        // Uma letra de mil partes não pode mudar mais do que um oitavo de ponto.
        8.0 / self.matrix.0[0].abs().max(1e-6)
    }

    pub fn trace(&self, glyph: u16, names: &Names, tracer: &mut Tracer) {
        let draw = |tables: &Tables, glyph: u16, tracer: &mut Tracer| {
            if let Some(shape) = outline::read(tables, &[], glyph, 0, &mut 0.0) {
                shape.trace(tracer);
            }
        };
        match &self.quill {
            Quill::True(tables) => draw(tables, glyph, tracer),
            Quill::Pens(data, pens) => _ = pens.trace(data, glyph, tracer),
            Quill::Old(old) => old.trace(glyph, names, tracer),
            Quill::Spare(_, signs) if glyph & SIGN != 0 => draw(signs, glyph & !SIGN, tracer),
            Quill::Spare(tables, ..) if glyph != 0 => draw(tables, glyph, tracer),
            _ => {}
        }
    }
}

fn titles_if_needed(tables: &Tables, names: &Names) -> BTreeMap<String, u16> {
    // Com uma lista em Unicode, os nomes não fazem falta.
    if glyph_of(tables, ' ').is_some() || glyph_of(tables, 'a').is_some() { BTreeMap::new() } else { titles(tables, names) }
}
