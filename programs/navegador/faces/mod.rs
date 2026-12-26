//! As letras próprias dos sites. Uma folha de estilo diz que letras há (`@font-face`) e onde
//! estão; aqui abrem-se (`woff`, `brotli`), medem-se, chegam-se umas às outras (`pairs`) e
//! desenham-se (`outline`, `cff`). Enquanto não chegam, ou se não prestarem, usam-se as do
//! vibeOS.

pub mod brotli;
pub mod cff;
pub mod maps;
pub mod outline;
pub mod own;
mod pairs;
pub mod woff;

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, OnceCell, RefCell};

use crate::font;
use crate::maths::floor32;
use crate::shapes::{Cap, Join, Lines, Matrix, Nib, Point, Sheet, Tracer};
use cff::Pens;
use maps::{best_map, look_up};
use own::Kind;
use pairs::Rule;
use woff::{Reader, Tables};

/// Quantos textos medidos e quantas letras pintadas se guardam de cada vez.
const MAX_LINES: usize = 3_000;
const MAX_STAMPS: usize = 1_500;
/// As maiores do que isto não se guardam, e as maiores do que isto nem se pintam.
const BIG: f32 = 96.0;
const HUGE: f32 = 600.0;
/// Entre dois pontos da janela, uma letra pode começar em quatro sítios.
const STEPS: f32 = 4.0;

/// Uma coisa que muda numa letra que se pode mudar, como a grossura.
struct Axis {
    tag: [u8; 4],
    least: f32,
    usual: f32,
    most: f32,
}

/// Um ficheiro de letras, já aberto.
pub struct Face {
    tables: Tables,
    /// Quantas partes tem a altura de uma letra.
    units: f32,
    /// Quanto sobem e descem, e o que querem entre as linhas, em partes.
    pub above: f32,
    pub below: f32,
    pub gap: f32,
    /// Onde está a lista que diz que desenho é de cada letra, e de que espécie ela é.
    map: (usize, u16),
    widths: usize,
    pens: Option<Pens>,
    kerns: Vec<Rule>,
    axes: Vec<Axis>,
}

impl Face {
    pub fn open(data: &[u8]) -> Option<Face> {
        let tables = woff::open(data)?;
        let units = f32::from(Reader::new(tables.get(b"head")?, 18).u16()?).max(1.0);
        let mut heights = Reader::new(tables.get(b"hhea")?, 4);
        let (mut above, mut below, mut gap) = (f32::from(heights.i16()?), -f32::from(heights.i16()?), f32::from(heights.i16()?));
        let widths = Reader::new(tables.get(b"hhea")?, 34).u16()?.into();
        // Há duas maneiras de dizer quanto sobem, e um bit que diz qual vale.
        if let Some(other) = tables.get(b"OS/2") {
            let is_better = Reader::new(other, 62).u16().is_some_and(|flags| flags & 1 << 7 != 0) || above == 0.0 && below == 0.0;
            let mut own = Reader::new(other, 68);
            if let (true, Some(up), Some(down), Some(line)) = (is_better, own.i16(), own.i16(), own.i16()) {
                (above, below, gap) = (up.into(), -f32::from(down), line.into());
            }
        }
        let map = best_map(tables.get(b"cmap")?)?;
        let pens = match tables.get(b"CFF ") {
            Some(data) => Some(Pens::read(data)?),
            None => tables.get(b"glyf").map(|_| None)?,
        };
        let kerns = tables.get(b"GPOS").map_or(Vec::new(), |data| pairs::rules(data, &[b"kern"], &[]));
        let axes = axes(&tables).unwrap_or_default();
        Some(Face { units, above, below, gap: gap.max(0.0), map, widths, pens, kerns, axes, tables })
    }

    /// O número do desenho desta letra. Nada se não a tiver.
    pub fn glyph(&self, letter: char) -> Option<u16> {
        let data = &self.tables[b"cmap"];
        let (at, kind) = self.map;
        let code = u32::from(letter);
        let is_symbol = kind & 0x100 != 0;
        let found = look_up(data, at, kind & 0xff, code).filter(|glyph| *glyph != 0);
        // As letras feitas só de símbolos têm-nos todos num canto à parte.
        found.or_else(|| look_up(data, at, kind & 0xff, 0xf000 + code).filter(|glyph| *glyph != 0 && is_symbol && code < 256))
    }

    /// Onde fica esta grossura, para as que a podem mudar: de -1 a 1, com o zero na normal.
    fn coords(&self, weight: f32) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.axes.len());
        let mut curves = self.tables.get(b"avar").map(|data| Reader::new(data, 8));
        for axis in &self.axes {
            let wanted = if &axis.tag == b"wght" { weight.clamp(axis.least, axis.most) } else { axis.usual };
            let mut place = match wanted - axis.usual {
                0.0 => 0.0,
                less if less < 0.0 => less / (axis.usual - axis.least),
                more => more / (axis.most - axis.usual),
            };
            // Uma tabela pode dizer que o caminho não é a direito.
            if let Some(curve) = &mut curves {
                place = bend(curve, place).unwrap_or(place);
            }
            out.push(floor32(place * 16384.0 + 0.5) / 16384.0);
        }
        out
    }

    fn width(&self, glyph: u16, coords: &[f32]) -> f32 {
        let own = usize::from(glyph).min(self.widths.max(1) - 1);
        let width = self.tables.get(b"hmtx").and_then(|data| Reader::new(data, 4 * own).u16()).map_or(0.0, f32::from);
        let mut wider = 0.0;
        if self.pens.is_none() && coords.iter().any(|coord| *coord != 0.0) {
            outline::read(&self.tables, coords, glyph, 0, &mut wider);
        }
        width + wider
    }

    fn kern(&self, coords: &[f32], a: u16, b: u16) -> f32 {
        if self.kerns.is_empty() { pairs::old_kern(&self.tables, a, b) } else { pairs::kern(&self.tables, coords, &self.kerns, a, b) }
    }

    fn trace(&self, glyph: u16, coords: &[f32], tracer: &mut Tracer) {
        match (&self.pens, self.tables.get(b"CFF ")) {
            (Some(pens), Some(data)) => _ = pens.trace(data, glyph, tracer),
            _ => {
                if let Some(shape) = outline::read(&self.tables, coords, glyph, 0, &mut 0.0) {
                    shape.trace(tracer);
                }
            }
        }
    }

    /// De quantas partes é feito o desenho, que pode não ser o mesmo das larguras.
    fn scale(&self) -> f32 {
        self.pens.as_ref().and_then(|pens| pens.scale).unwrap_or(1.0 / self.units)
    }
}

fn axes(tables: &Tables) -> Option<Vec<Axis>> {
    let data = tables.get(b"fvar")?;
    let mut head = Reader::new(data, 4);
    let (at, _, count, size) = (usize::from(head.u16()?), head.u16()?, usize::from(head.u16()?), usize::from(head.u16()?));
    let one = |index: usize| {
        let mut reader = Reader::new(data, at + index * size);
        let tag = reader.take(4)?.try_into().ok()?;
        let mut value = || reader.u32().map(|value| value as i32 as f32 / 65536.0);
        let (least, usual, most) = (value()?, value()?, value()?);
        Some(Axis { tag, least, usual, most }).filter(|_| least <= usual && usual <= most)
    };
    (0..count).map(one).collect()
}

/// Lê a curva de um eixo e diz para onde vai este sítio.
fn bend(reader: &mut Reader<'_>, place: f32) -> Option<f32> {
    let count = reader.u16()?;
    let mut value = || reader.i16().map(|value| f32::from(value) / 16384.0);
    let points = (0..count).map(|_| Some((value()?, value()?))).collect::<Option<Vec<_>>>()?;
    let after = points.iter().position(|(from, _)| *from >= place)?;
    let (from, to) = points[after];
    if after == 0 || from == place {
        return Some(to);
    }
    let (old_from, old_to) = points[after - 1];
    Some(old_to + (to - old_to) * (place - old_from) / (from - old_from))
}

/// Uma letra pintada: onde fica o canto dela, a contar de onde começa e da linha, e quanta
/// tinta leva cada ponto.
#[derive(Default)]
pub struct Stamp {
    pub x: i32,
    pub y: i32,
    pub width: usize,
    pub ink: Vec<u8>,
}

/// Umas letras numa certa grossura.
pub struct Voice {
    face: Rc<Face>,
    coords: Vec<f32>,
    /// As que trocam umas letras por outras.
    swaps: Vec<Rule>,
    /// Se é preciso engrossá-las ou incliná-las à mão, por o site não ter trazido outras.
    is_fat: bool,
    is_leaning: bool,
    widths: RefCell<BTreeMap<u16, f32>>,
    kerns: RefCell<BTreeMap<(u16, u16), f32>>,
    stamps: RefCell<BTreeMap<(u16, u32, u8), Rc<Stamp>>>,
}

impl Voice {
    pub fn new(face: Rc<Face>, weight: f32, is_fat: bool, is_leaning: bool) -> Self {
        let coords = face.coords(weight);
        let swaps = face.tables.get(b"GSUB").map_or(Vec::new(), |data| pairs::rules(data, &[b"ccmp", b"rlig", b"liga", b"clig", b"rvrn"], &coords));
        Voice { face, coords, swaps, is_fat, is_leaning, widths: RefCell::default(), kerns: RefCell::default(), stamps: RefCell::default() }
    }

    /// A largura de um desenho, em partes da altura da letra.
    pub fn width(&self, glyph: u16) -> f32 {
        *self.widths.borrow_mut().entry(glyph).or_insert_with(|| self.face.width(glyph, &self.coords) / self.face.units)
    }

    fn kern(&self, a: u16, b: u16) -> f32 {
        *self.kerns.borrow_mut().entry((a, b)).or_insert_with(|| self.face.kern(&self.coords, a, b) / self.face.units)
    }

    fn matrix(&self, size: f32, x: f32) -> Matrix {
        let scale = size * self.face.scale();
        Matrix([scale, 0.0, if self.is_leaning { 0.25 * scale } else { 0.0 }, -scale, x, 0.0])
    }

    /// A conta que põe uma letra com `size` de altura e o cimo para cima.
    pub fn upright(&self, size: f32) -> Matrix {
        let Matrix([scale, _, lean, ..]) = self.matrix(size, 0.0);
        Matrix([scale, 0.0, lean, scale, 0.0, 0.0])
    }

    /// Tem de se engrossar à mão.
    pub fn is_fat(&self) -> bool {
        self.is_fat
    }

    /// Desenha uma letra que começa neste sítio, com a linha no zero.
    pub fn trace(&self, glyph: u16, tracer: &mut Tracer) {
        self.face.trace(glyph, &self.coords, tracer);
    }

    fn stamp(&self, glyph: u16, size: f32, part: u8) -> Rc<Stamp> {
        let key = (glyph, size.to_bits(), part);
        if let Some(stamp) = self.stamps.borrow().get(&key) {
            return stamp.clone();
        }
        let stamp = Rc::new(self.paint(glyph, size, f32::from(part) / STEPS).unwrap_or_default());
        if size <= BIG {
            let mut stamps = self.stamps.borrow_mut();
            if stamps.len() >= MAX_STAMPS {
                stamps.clear();
            }
            stamps.insert(key, stamp.clone());
        }
        stamp
    }

    fn paint(&self, glyph: u16, size: f32, x: f32) -> Option<Stamp> {
        if size > HUGE {
            return None;
        }
        let mut tracer = Tracer::new(self.matrix(size, x));
        self.trace(glyph, &mut tracer);
        let mut lines = tracer.lines;
        if self.is_fat {
            // O contorno também conta: fica mais grossa por igual.
            let more = lines.stroked(size / 24.0, &Nib::default());
            lines.0.extend(more.0);
        }
        let ((left, top), (right, low)) = lines.bounds()?;
        let (left, top) = (floor32(left), floor32(top));
        let (width, height) = ((-floor32(-right) - left).max(1.0) as usize, (-floor32(-low) - top).max(1.0) as usize);
        if width * height > 1 << 20 {
            return None;
        }
        lines.0.iter_mut().flat_map(|line| &mut line.0).for_each(|point| *point = (point.0 - left, point.1 - top));
        let mut ink = alloc::vec![0; width * height];
        let sheet = Sheet { width, height, dots: Vec::new() };
        sheet.cover_finely(&lines, false, 16, |x, y, covered| ink[y * width + x] = (covered * 255.0 + 0.5) as u8);
        Some(Stamp { x: left as i32, y: top as i32, width, ink })
    }
}

/// De onde vem um ficheiro de letras: a folha que o pede e a ligação como lá está.
pub type Key = (Rc<str>, Rc<str>);

/// Umas letras que uma folha de estilo apresenta.
#[derive(Clone, Debug, PartialEq)]
pub struct Kit {
    pub family: String,
    /// A grossura que têm, ou de qual a qual.
    pub weight: (f32, f32),
    pub is_slanted: bool,
    /// Os ficheiros que servem, por ordem.
    pub links: Vec<Key>,
    /// Que letras traz. Vazio são todas.
    pub ranges: Vec<(u32, u32)>,
}

/// Um dos ficheiros por onde se procura cada letra.
struct Slot {
    ranges: Vec<(u32, u32)>,
    key: Key,
    /// Nada se ainda não chegou, ou se é das do vibeOS e ainda ninguém precisou dela.
    voice: OnceCell<Rc<Voice>>,
    /// Das do vibeOS: qual, e se é preciso engrossá-la ou incliná-la.
    own: Option<Wanted>,
}

/// Um dos nossos ficheiros, e se é preciso engrossá-lo ou incliná-lo.
type Wanted = (&'static str, bool, bool);

/// As letras que vêm com o vibeOS e já foram precisas.
#[derive(Default)]
struct Spare {
    faces: RefCell<BTreeMap<&'static str, Rc<Face>>>,
    voices: RefCell<BTreeMap<Wanted, Rc<Voice>>>,
}

impl Spare {
    fn voice(&self, (name, is_fat, is_leaning): Wanted) -> Option<Rc<Voice>> {
        if let Some(voice) = self.voices.borrow().get(&(name, is_fat, is_leaning)) {
            return Some(voice.clone());
        }
        let known = self.faces.borrow().get(name).cloned();
        let face = match known {
            Some(face) => face,
            None => Rc::new(Face::open(own::data(name))?),
        };
        self.faces.borrow_mut().insert(name, face.clone());
        let voice = Rc::new(Voice::new(face, 400.0, is_fat, is_leaning));
        self.voices.borrow_mut().insert((name, is_fat, is_leaning), voice.clone());
        Some(voice)
    }
}

/// Uma letra já no seu lugar, ou várias que viraram uma só.
struct Spot {
    /// De que ficheiro é. Nada se for das do vibeOS.
    slot: Option<usize>,
    glyph: u16,
    letter: char,
    /// Onde começa, a contar do princípio do texto.
    x: f32,
    count: usize,
}

/// Um texto medido.
pub struct Line {
    spots: Vec<Spot>,
    pub width: f32,
}

/// As letras que uma etiqueta usa: por ordem, os ficheiros onde se procura cada uma.
#[derive(Default)]
pub struct Hand {
    slots: Vec<Slot>,
    spare: Rc<Spare>,
    wanted: Rc<RefCell<BTreeSet<Key>>>,
    lines: RefCell<BTreeMap<(u32, u32), BTreeMap<Box<str>, Rc<Line>>>>,
    count: Cell<usize>,
}

impl PartialEq for Hand {
    fn eq(&self, other: &Self) -> bool {
        core::ptr::eq(self, other)
    }
}

impl core::fmt::Debug for Hand {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(out, "Hand({})", self.slots.len())
    }
}

/// As letras com que se escreve um texto: quais, de que tamanho, e quanto se afastam a mais.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub hand: Rc<Hand>,
    pub size: f32,
    pub track: f32,
}

impl Set {
    pub fn width(&self, text: &str) -> f32 {
        self.hand.line(text, self.size, self.track).width
    }

    /// Onde acaba a letra número `count` do texto.
    pub fn reach(&self, text: &str, count: usize) -> f32 {
        let line = self.hand.line(text, self.size, self.track);
        let mut left = count;
        for (index, spot) in line.spots.iter().enumerate() {
            if left < spot.count {
                let next = line.spots.get(index + 1).map_or(line.width, |next| next.x);
                return spot.x + (next - spot.x) * left as f32 / spot.count as f32;
            }
            left -= spot.count;
        }
        line.width
    }

    /// Entre que letras fica este sítio.
    pub fn nearest(&self, text: &str, x: f32) -> usize {
        let away = |at: usize| (self.reach(text, at) - x).abs();
        (0..=text.chars().count()).min_by(|a, b| away(*a).total_cmp(&away(*b))).unwrap_or(0)
    }

    /// Pinta um texto numa folha pequena, com a linha em `y` da janela. Devolve o canto, a
    /// largura e os pontos.
    pub fn paint(&self, text: &str, at: (i32, i32), color: u32, is_bold: bool) -> Option<(i32, i32, usize, Vec<u32>)> {
        self.hand.paint(&self.hand.line(text, self.size, self.track), self.size, at, color, is_bold)
    }

    /// Só a tinta, sem cor nenhuma e com a linha no zero: o canto, a largura e os pontos.
    pub fn ink(&self, text: &str, is_bold: bool) -> Option<(i32, i32, usize, Vec<u8>)> {
        self.hand.ink(&self.hand.line(text, self.size, self.track), self.size, is_bold)
    }

    /// Os desenhos de que é feito um texto, por ordem: de que letras são (nada se forem as de
    /// riscos do vibeOS), qual, o que lá se lê, e onde começa.
    pub fn spots(&self, text: &str) -> Vec<(Option<Rc<Voice>>, u16, String, f32)> {
        let line = self.hand.line(text, self.size, self.track);
        let mut letters = text.chars();
        line.spots.iter().map(|spot| (spot.slot.and_then(|slot| self.hand.voice(slot).cloned()), spot.glyph, letters.by_ref().take(spot.count).collect(), spot.x)).collect()
    }

    /// Os contornos de um texto que começa no zero, postos no sítio e à maneira de `matrix`.
    pub fn trace(&self, text: &str, matrix: Matrix, is_bold: bool) -> Lines {
        let mut out = Lines::default();
        let scale = matrix.scale().max(1e-6);
        let place = |lines: &mut Lines, matrix: Matrix| lines.0.iter_mut().flat_map(|(points, _)| points).for_each(|point| *point = matrix.at(*point));
        let small = matrix.with(Matrix([1.0 / scale, 0.0, 0.0, 1.0 / scale, 0.0, 0.0]));
        for spot in &self.hand.line(text, self.size, self.track).spots {
            let mut lines = match spot.slot.and_then(|slot| self.hand.voice(slot)) {
                Some(voice) => {
                    let mut tracer = Tracer::new(Matrix([scale, 0.0, 0.0, scale, 0.0, 0.0]).with(voice.matrix(self.size, spot.x)));
                    voice.trace(spot.glyph, &mut tracer);
                    if voice.is_fat {
                        let more = tracer.lines.stroked(self.size * scale / 24.0, &Nib::default());
                        tracer.lines.0.extend(more.0);
                    }
                    tracer.lines
                }
                // As do vibeOS são riscos de uma caneta redonda.
                None => {
                    let grid = self.size * scale / 20.0;
                    let dot = |(x, y): Point| (spot.x * scale + x * grid, (y - 15.0) * grid);
                    let drawn = Lines(font::lines(spot.letter).into_iter().map(|(from, to)| (Vec::from([dot(from), dot(to)]), false)).collect());
                    drawn.stroked(font::pen(self.size * scale, is_bold), &Nib { cap: Cap::Round, join: Join::Round, ..Nib::default() })
                }
            };
            place(&mut lines, small);
            out.0.extend(lines.0);
        }
        out
    }

    /// Quanto sobem e descem estas letras, e quanto querem entre as linhas.
    pub fn heights(&self) -> (f32, f32, f32) {
        self.hand.heights(self.size).unwrap_or((self.size * 0.75, self.size * 0.25, self.size * 0.2))
    }

    /// Quanto medem uma letra média e a mais larga.
    pub fn typical(&self) -> (f32, f32) {
        self.hand.typical(self.size)
    }
}

/// A largura de uma letra das do vibeOS.
fn own_width(size: f32) -> f32 {
    ((size + 0.5) as i32 / 2) as f32
}

impl Hand {
    fn voice(&self, slot: usize) -> Option<&Rc<Voice>> {
        let slot = &self.slots[slot];
        if let (None, Some(own)) = (slot.voice.get(), slot.own) {
            let _ = slot.voice.set(self.spare.voice(own)?);
        }
        slot.voice.get()
    }

    /// Em que ficheiro está uma letra. Pede os que ainda não chegaram.
    fn find(&self, letter: char) -> Option<(usize, u16)> {
        let code = u32::from(letter);
        for (index, slot) in self.slots.iter().enumerate() {
            if !slot.ranges.is_empty() && !slot.ranges.iter().any(|(from, to)| (*from..=*to).contains(&code)) {
                continue;
            }
            match self.voice(index) {
                Some(voice) => {
                    if let Some(glyph) = voice.face.glyph(letter) {
                        return Some((index, glyph));
                    }
                }
                None if slot.own.is_some() => {}
                None => _ = self.wanted.borrow_mut().insert(slot.key.clone()),
            }
        }
        None
    }

    pub fn line(&self, text: &str, size: f32, track: f32) -> Rc<Line> {
        let key = (size.to_bits(), track.to_bits());
        if let Some(line) = self.lines.borrow().get(&key).and_then(|lines| lines.get(text)) {
            return line.clone();
        }
        let line = Rc::new(self.measure(text, size, track));
        if self.count.replace(self.count.get() + 1) >= MAX_LINES {
            self.lines.borrow_mut().clear();
            self.count.set(1);
        }
        self.lines.borrow_mut().entry(key).or_default().insert(text.into(), line.clone());
        line
    }

    fn measure(&self, text: &str, size: f32, track: f32) -> Line {
        let found: Vec<(char, Option<(usize, u16)>)> = text.chars().map(|letter| (letter, self.find(letter))).collect();
        let mut line = Line { spots: Vec::with_capacity(found.len()), width: 0.0 };
        let mut from = 0;
        while from < found.len() {
            let (letter, place) = found[from];
            let Some((slot, voice)) = place.and_then(|(slot, _)| Some((slot, self.voice(slot)?))) else {
                line.spots.push(Spot { slot: None, glyph: 0, letter, x: line.width, count: 1 });
                line.width += own_width(size) + track;
                from += 1;
                continue;
            };
            let same = found[from..].iter().map_while(|(_, place)| place.filter(|(other, _)| *other == slot));
            let mut glyphs: Vec<(u16, usize)> = same.map(|(_, glyph)| (glyph, 1)).collect();
            let first = from;
            from += glyphs.len();
            // Com as letras afastadas, duas não podem ser uma só.
            if let Some(data) = voice.face.tables.get(b"GSUB").filter(|_| track == 0.0) {
                pairs::swap(data, &voice.swaps, &mut glyphs);
            }
            let mut at = first;
            for (index, (glyph, count)) in glyphs.iter().enumerate() {
                line.spots.push(Spot { slot: Some(slot), glyph: *glyph, letter: found[at].0, x: line.width, count: *count });
                at += count;
                // Cada palavra mede o mesmo sozinha ou no meio das outras.
                let is_apart = |at: usize| found.get(at).is_none_or(|(letter, _)| *letter == ' ');
                let next = glyphs.get(index + 1).filter(|_| !is_apart(at) && !is_apart(at - 1));
                let kern = next.map_or(0.0, |next| voice.kern(*glyph, next.0));
                line.width += (voice.width(*glyph) + kern) * size + track;
            }
        }
        line
    }

    /// O primeiro ficheiro que serve para as letras mais normais. Nada se forem as dos menus.
    fn main(&self) -> Option<&Rc<Face>> {
        let has_space = |slot: &usize| self.slots[*slot].ranges.is_empty() || self.slots[*slot].ranges.iter().any(|(from, to)| (*from..=*to).contains(&32));
        (0..self.slots.len()).filter(has_space).find_map(|slot| self.voice(slot)).map(|voice| &voice.face)
    }

    /// Quanto medem uma letra média e a mais larga. É por elas que se fazem os campos de escrever.
    fn typical(&self, size: f32) -> (f32, f32) {
        let typical = |face: &Rc<Face>| {
            let part = |tag: &[u8; 4], at: usize| Some(f32::from(Reader::new(face.tables.get(tag)?, at).i16()?) / face.units * size);
            Some((part(b"OS/2", 2)?, part(b"head", 40)? - part(b"head", 36)?))
        };
        let (average, widest) = self.main().and_then(typical).unwrap_or((own_width(size), own_width(size)));
        (floor32(average + 0.5), floor32(widest + 0.5))
    }

    /// Quanto sobem e descem estas letras, e quanto querem entre as linhas.
    fn heights(&self, size: f32) -> Option<(f32, f32, f32)> {
        let face = self.main()?;
        let round = |part: f32| floor32(part / face.units * size + 0.5);
        Some((round(face.above), round(face.below), round(face.gap)))
    }

    /// O mesmo que `Set::paint`.
    fn paint(&self, line: &Line, size: f32, (x, y): (i32, i32), color: u32, is_bold: bool) -> Option<(i32, i32, usize, Vec<u32>)> {
        let (left, top, width, ink) = self.ink(line, size, is_bold)?;
        let color = color & 0xff_ffff;
        Some((x + left, y + top, width, ink.into_iter().map(|dot| u32::from(dot) << 24 | color).collect()))
    }

    fn ink(&self, line: &Line, size: f32, is_bold: bool) -> Option<(i32, i32, usize, Vec<u8>)> {
        let whole = (size + 0.5) as i32;
        let mut stamps: Vec<(i32, i32, Rc<Stamp>)> = Vec::with_capacity(line.spots.len());
        for spot in &line.spots {
            let voice = spot.slot.and_then(|slot| self.voice(slot));
            let Some(voice) = voice else {
                if whole > 3 && !spot.letter.is_whitespace() {
                    let glyph = font::draw(spot.letter, whole as usize, is_bold);
                    stamps.push((floor32(spot.x + 0.5) as i32, -whole * 3 / 4, Rc::new(Stamp { x: 0, y: 0, width: glyph.width, ink: glyph.ink })));
                }
                continue;
            };
            let step = floor32(spot.x * STEPS + 0.5) as i32;
            let stamp = voice.stamp(spot.glyph, size, (step.rem_euclid(STEPS as i32)) as u8);
            if stamp.width > 0 {
                stamps.push((step.div_euclid(STEPS as i32) + stamp.x, stamp.y, stamp));
            }
        }
        let left = stamps.iter().map(|one| one.0).min()?;
        let top = stamps.iter().map(|one| one.1).min()?;
        let right = stamps.iter().map(|one| one.0 + one.2.width as i32).max()?;
        let low = stamps.iter().map(|one| one.1 + (one.2.ink.len() / one.2.width.max(1)) as i32).max()?;
        let (width, height) = ((right - left) as usize, (low - top) as usize);
        if width * height > 1 << 21 {
            return None;
        }
        let mut ink = alloc::vec![0u8; width * height];
        for (x, y, stamp) in &stamps {
            for (row, dots) in stamp.ink.chunks(stamp.width).enumerate() {
                let from = (row + (y - top) as usize) * width + (x - left) as usize;
                ink[from..from + dots.len()].iter_mut().zip(dots).for_each(|(under, dot)| *under = under.saturating_add(*dot));
            }
        }
        Some((left, top, width, ink))
    }
}

/// Que letras quer uma etiqueta: as famílias, a grossura e se vão inclinadas.
type Wish = (Rc<str>, u16, bool);

/// Todas as letras que a página trouxe.
#[derive(Default)]
pub struct Book {
    kits: Vec<Kit>,
    /// Os ficheiros que já chegaram. Nada se não prestarem.
    faces: BTreeMap<Key, Option<Rc<Face>>>,
    voices: RefCell<BTreeMap<(Key, u32, bool, bool), Rc<Voice>>>,
    hands: RefCell<BTreeMap<Wish, Rc<Hand>>>,
    wanted: Rc<RefCell<BTreeSet<Key>>>,
    spare: Rc<Spare>,
}

/// Quão longe fica uma grossura da que se quer, pela ordem em que se devem experimentar.
fn far((least, most): (f32, f32), wanted: f32) -> (u8, f32) {
    match wanted {
        _ if least <= wanted && wanted <= most => (0, 0.0),
        400.0..=500.0 if least > wanted && least <= 500.0 => (1, least),
        400.0..=500.0 if most < wanted => (2, wanted - most),
        400.0..=500.0 => (3, least),
        _ if wanted < 400.0 => if most < wanted { (1, wanted - most) } else { (2, least) },
        _ => if least > wanted { (1, least) } else { (2, wanted - most) },
    }
}

impl Book {
    /// Quantos ficheiros já chegaram.
    pub fn arrived(&self) -> usize {
        self.faces.len()
    }

    /// O que as folhas de estilo apresentam agora.
    pub fn set(&mut self, kits: Vec<Kit>) {
        if kits != self.kits {
            self.kits = kits;
            self.hands.borrow_mut().clear();
        }
    }

    /// Chegou um ficheiro. Nada se não prestar.
    pub fn add(&mut self, key: Key, face: Option<Rc<Face>>) {
        self.wanted.borrow_mut().remove(&key);
        self.faces.insert(key, face);
        self.hands.borrow_mut().clear();
    }

    /// Um ficheiro que faz falta para o que se está a ver.
    pub fn next(&self) -> Option<Key> {
        self.wanted.borrow().iter().find(|key| !self.faces.contains_key(*key)).cloned()
    }

    /// As letras para uma lista de famílias.
    pub fn hand(&self, families: &Rc<str>, weight: u16, is_slanted: bool) -> Rc<Hand> {
        let wish = (families.clone(), weight, is_slanted);
        if let Some(hand) = self.hands.borrow().get(&wish) {
            return hand.clone();
        }
        let hand = Rc::new(self.make(families, f32::from(weight), is_slanted));
        self.hands.borrow_mut().insert(wish, hand.clone());
        hand
    }

    fn make(&self, families: &str, weight: f32, is_slanted: bool) -> Hand {
        let mut slots = Vec::new();
        let mut own = Kind::Sans;
        for family in families.split(',') {
            let family = family.trim().trim_matches(['"', '\'']).to_lowercase();
            let same: Vec<&Kit> = self.kits.iter().filter(|kit| kit.family == family).collect();
            if let Some(kind) = own::kind(&family).filter(|_| same.is_empty()) {
                own = kind;
                break;
            }
            let has_way = same.iter().any(|kit| kit.is_slanted == is_slanted);
            let same = same.into_iter().filter(|kit| !has_way || kit.is_slanted == is_slanted);
            let Some(best) = same.clone().min_by(|a, b| { let (a, b) = (far(a.weight, weight), far(b.weight, weight)); a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)) }) else { continue };
            // As que só mudam nas letras que trazem completam-se. As últimas mandam mais.
            let chosen: Vec<Kit> = same.filter(|kit| kit.weight == best.weight && kit.is_slanted == best.is_slanted).cloned().collect();
            for kit in chosen.into_iter().rev() {
                let Some(key) = kit.links.iter().find(|key| !matches!(self.faces.get(*key), Some(None))) else { continue };
                let own = weight.clamp(kit.weight.0, kit.weight.1);
                let (is_fat, is_leaning) = (weight >= 600.0 && kit.weight.1 < 600.0, is_slanted && !kit.is_slanted);
                let voice = self.faces.get(key).cloned().flatten().map(|face| {
                    let make = || Rc::new(Voice::new(face, own, is_fat, is_leaning));
                    self.voices.borrow_mut().entry((key.clone(), own.to_bits(), is_fat, is_leaning)).or_insert_with(make).clone()
                });
                slots.push(Slot { ranges: kit.ranges, key: key.clone(), voice: voice.map_or_else(OnceCell::new, OnceCell::from), own: None });
            }
        }
        if own != Kind::Lines {
            let (name, is_fat, is_leaning) = own::choose(own, weight >= 600.0, is_slanted);
            let own = [(name, is_fat, is_leaning), ("signs", weight >= 600.0, is_slanted)];
            slots.extend(own.map(|own| Slot { ranges: Vec::new(), key: ("".into(), own.0.into()), voice: OnceCell::new(), own: Some(own) }));
        }
        Hand { slots, spare: self.spare.clone(), wanted: self.wanted.clone(), ..Hand::default() }
    }
}

#[cfg(test)]
impl Face {
    pub fn count(&self) -> u32 {
        Reader::new(&self.tables[b"maxp"], 4).u16().unwrap_or(0).into()
    }

    /// A área e a largura de um desenho, e o que a caixa dele ocupa, em partes.
    pub fn facts(&self, glyph: u16, weight: f32) -> (f32, f32, [f32; 4]) {
        let coords = self.coords(weight);
        let mut tracer = Tracer::new(Matrix::SAME);
        self.trace(glyph, &coords, &mut tracer);
        let mut area = 0.0;
        for (points, _) in &tracer.lines.0 {
            for (at, p) in points.iter().enumerate() {
                let q = points[(at + 1) % points.len()];
                area += (p.0 * q.1 - q.0 * p.1) / 2.0;
            }
        }
        let ((a, b), (c, d)) = tracer.lines.bounds().unwrap_or_default();
        (self.width(glyph, &coords), area, [a, b, c, d])
    }
}

#[cfg(test)]
impl Line {
    pub fn show(&self) -> String {
        self.spots.iter().map(|spot| alloc::format!("{}:{:.2} ", spot.glyph, spot.x)).collect::<String>() + &alloc::format!("{:.2}", self.width)
    }
}
