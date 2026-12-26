//! Imprime uma página: segue o programa que a desenha, ordem a ordem, e pinta no papel. Se
//! só interessar o que está escrito, anda-se da mesma maneira mas sem pintar.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use super::book::{orders, Book, Page};
use super::fades::Fade;
use super::ink::{around, is_empty, meet, soaked, thinned, Area, Clip, Cover, Dye, Mode, Paper};
use super::inks::{cmyk, rgb, Inks};
use super::letters::{Letters, Mark, Shelf};
use super::photos::{tinted, Album, Photo};
use super::things::{is_space, Flow, Map, Piece, Scanner, Thing};
use crate::maths::floor32;
use crate::shapes::{Cap, Join, Lines, Matrix, Nib, Point, Tracer};

/// Quantos desenhos podem estar uns dentro dos outros, e quantas ordens tem uma página.
const MAX_DEPTH: usize = 16;
const MAX_STATES: usize = 200;
/// Quantas letras pintadas se guardam, e até que altura.
const MAX_STAMPS: usize = 4_000;
const BIG: f32 = 120.0;
/// Entre dois pontos do ecrã, uma letra pode começar em quatro sítios.
const STEPS: f32 = 4.0;
/// O traço mais fino que se desenha.
const THIN: f32 = 0.7;

type Key = (u32, u16, [i32; 4], u8);

/// O que se guarda de umas páginas para as outras.
pub struct Desk {
    pub shelf: Shelf,
    pub album: Album,
    stamps: BTreeMap<Key, Option<Rc<Cover>>>,
}

impl Desk {
    pub fn new() -> Self {
        Desk { shelf: Shelf::new(), album: Album::default(), stamps: BTreeMap::new() }
    }
}

/// Um bocado de texto da página, com o sítio dele em pontos, a contar de cima e da esquerda.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub area: [f32; 4],
    /// Para que lado se escreve.
    pub way: Point,
}

/// Com que se pinta: uma cor, ou um padrão.
#[derive(Clone)]
struct Coat {
    inks: Rc<Inks>,
    color: u32,
    pattern: Option<Rc<Pattern>>,
}

enum Pattern {
    Fade(Fade, Matrix),
    Tiles { flow: Rc<Flow>, matrix: Matrix, area: [f32; 4], step: Point, is_colored: bool },
}

#[derive(Clone)]
struct State {
    matrix: Matrix,
    clip: Clip,
    /// Uma máscara com transparências, feita com outro desenho.
    soft: Option<Rc<Cover>>,
    fill: Coat,
    stroke: Coat,
    fill_alpha: f32,
    stroke_alpha: f32,
    mode: Mode,
    width: f32,
    nib: Nib,
    dashes: Rc<[f32]>,
    dash_start: f32,
    letters: Option<Rc<Letters>>,
    size: f32,
    /// Quanto se afastam as letras, e quanto mais se alargam os espaços.
    apart: f32,
    gap: f32,
    stretch: f32,
    leading: f32,
    rise: f32,
    way: i64,
}

pub struct Press<'a> {
    book: &'a Book,
    desk: &'a mut Desk,
    paper: Paper,
    now: State,
    states: Vec<State>,
    stock: Rc<Map>,
    /// Onde começam as medidas da página, ou do desenho em que se está.
    base: Matrix,
    text: Matrix,
    line: Matrix,
    /// As letras que vão servir de recorte.
    cut: Option<Lines>,
    depth: usize,
    /// Quantas marcas se abriram, e a partir de qual está tudo escondido.
    marks: usize,
    hidden: Option<usize>,
    /// Numa letra desenhada como uma página, a cor é a do texto.
    is_colorless: bool,
    words: Option<Vec<Word>>,
    pulse: &'a mut dyn FnMut(Option<&Paper>) -> bool,
    ticks: usize,
    /// Quantas folhas à parte há por cima da página.
    sheets: usize,
    is_stopped: bool,
}

/// O tamanho de uma página em pontos, já rodada.
pub fn size(page: &Page) -> (f32, f32) {
    let [left, low, right, top] = page.area;
    if page.turns % 2 == 0 { (right - left, top - low) } else { (top - low, right - left) }
}

/// Leva das medidas da página para o ecrã, em que se conta de cima para baixo. A página fica
/// deste tamanho certo, para não sobrar meio ponto na beira.
pub fn placed(page: &Page, (width, height): (f32, f32)) -> Matrix {
    let [left, low, right, top] = page.area;
    let (own_width, own_height) = size(page);
    let (s, t) = (width / own_width, height / own_height);
    Matrix(match page.turns {
        0 => [s, 0.0, 0.0, -t, -left * s, top * t],
        1 => [0.0, t, s, 0.0, -low * s, -left * t],
        2 => [-s, 0.0, 0.0, t, right * s, -low * t],
        _ => [0.0, -t, -s, 0.0, top * s, right * t],
    })
}

fn plain(color: u32) -> Coat {
    Coat { inks: Rc::new(Inks::Gray), color, pattern: None }
}

impl State {
    fn new(matrix: Matrix, area: Area) -> State {
        State {
            matrix,
            clip: Clip { area, mask: None },
            soft: None,
            fill: plain(0xff00_0000),
            stroke: plain(0xff00_0000),
            fill_alpha: 1.0,
            stroke_alpha: 1.0,
            mode: Mode::Normal,
            width: 1.0,
            nib: Nib { miter: 10.0, ..Nib::default() },
            dashes: Rc::new([]),
            dash_start: 0.0,
            letters: None,
            size: 0.0,
            apart: 0.0,
            gap: 0.0,
            stretch: 1.0,
            leading: 0.0,
            rise: 0.0,
            way: 0,
        }
    }
}

/// Pinta a parte `area` de uma página que mede isto em pontos do ecrã. De vez em quando chama `pulse` com o que já está feito, se não
/// estiver a meio de uma folha à parte;
/// se ele disser que não, para-se por ali e não há resposta.
pub fn print(book: &Book, desk: &mut Desk, page: &Page, (width, height): (i32, i32), area: Area, pulse: &mut dyn FnMut(Option<&Paper>) -> bool) -> Option<Paper> {
    let mut press = Press::new(book, desk, page, (width as f32, height as f32), Paper::new(area, 0xffff_ffff)?, None, pulse);
    press.all(page);
    (!press.is_stopped).then_some(press.paper)
}

/// O texto de uma página, pela ordem em que lá está.
pub fn read(book: &Book, desk: &mut Desk, page: &Page) -> Vec<Word> {
    let mut pulse = |_: Option<&Paper>| true;
    let Some(paper) = Paper::new((0, 0, 0, 0), 0) else { return Vec::new() };
    let mut press = Press::new(book, desk, page, size(page), paper, Some(Vec::new()), &mut pulse);
    press.all(page);
    press.words.unwrap_or_default()
}

impl<'a> Press<'a> {
    fn new(book: &'a Book, desk: &'a mut Desk, page: &Page, size: (f32, f32), paper: Paper, words: Option<Vec<Word>>, pulse: &'a mut dyn FnMut(Option<&Paper>) -> bool) -> Self {
        let base = placed(page, size);
        // Ao ler, nada fica de fora.
        let area = if words.is_some() { (-100_000, -100_000, 100_000, 100_000) } else { paper.area };
        Press {
            book,
            desk,
            paper,
            now: State::new(base, area),
            states: Vec::new(),
            stock: page.stock.clone(),
            base,
            text: Matrix::SAME,
            line: Matrix::SAME,
            cut: None,
            depth: 0,
            marks: 0,
            hidden: None,
            is_colorless: false,
            words,
            pulse,
            ticks: 0,
            sheets: 0,
            is_stopped: false,
        }
    }

    fn all(&mut self, page: &Page) {
        let start = self.now.clone();
        self.run(&self.book.content(page));
        (self.now, self.stock) = (start, page.stock.clone());
        self.states.clear();
        (self.marks, self.hidden) = (0, None);
        self.notes(page);
    }

    /// O que se acrescentou por cima da página: campos preenchidos, carimbos, sublinhados.
    fn notes(&mut self, page: &Page) {
        let book = self.book;
        let notes = book.look(&page.map, "Annots");
        for note in notes.list().map_or(&[][..], |list| &list[..]) {
            let note = book.get(note);
            let Some(map) = note.map() else { continue };
            let flags = book.look(map, "F").whole().unwrap_or(0);
            if flags & 0b10_0010 != 0 || book.look(map, "Subtype").name() == Some("Popup") {
                continue;
            }
            let normal = book.look(map, "AP").map().map_or(Thing::Nothing, |looks| book.look(looks, "N"));
            let normal = match &normal {
                // Um botão tem uma cara para cada estado.
                Thing::Map(states) => book.look(map, "AS").name().map_or(Thing::Nothing, |state| book.look(states, state)),
                other => other.clone(),
            };
            let (Some(flow), Ok([a, b, c, d])) = (normal.flow(), <[f32; 4]>::try_from(book.numbers(map.raw("Rect")))) else { continue };
            let own = Matrix(book.numbers(flow.map.raw("Matrix")).try_into().unwrap_or(Matrix::SAME.0));
            let Ok(limits) = <[f32; 4]>::try_from(book.numbers(flow.map.raw("BBox"))) else { continue };
            // Estica-se até caber no sítio dela.
            let corners = [(limits[0], limits[1]), (limits[2], limits[1]), (limits[0], limits[3]), (limits[2], limits[3])].map(|corner| own.at(corner));
            let (low, high) = corners.iter().fold((corners[0], corners[0]), |(low, high), at| ((low.0.min(at.0), low.1.min(at.1)), (high.0.max(at.0), high.1.max(at.1))));
            let (wide, tall) = (high.0 - low.0, high.1 - low.1);
            if wide <= 0.0 || tall <= 0.0 {
                continue;
            }
            let (sx, sy) = ((c - a).abs() / wide, (d - b).abs() / tall);
            let fit = Matrix([sx, 0.0, 0.0, sy, a.min(c) - low.0 * sx, b.min(d) - low.1 * sy]);
            let old = self.now.clone();
            self.now.matrix = self.now.matrix.with(fit);
            self.form(flow);
            self.now = old;
        }
    }

    fn run(&mut self, data: &[u8]) {
        if self.depth >= MAX_DEPTH {
            return;
        }
        self.depth += 1;
        let deep = self.states.len();
        let mut tracer = Tracer::new(self.now.matrix);
        // O recorte só vale depois de se pintar a forma que o faz.
        let mut cut: Option<bool> = None;
        orders(data, |word, stack, scanner| {
            self.beat(1);
            if self.is_stopped {
                return false;
            }
            let get = |at: usize| stack.get(at).and_then(Thing::number).unwrap_or(0.0);
            // Os últimos números, que alguns programas deixam lixo antes.
            let last = |count: usize, at: usize| get((stack.len().max(count) - count) + at);
            match word {
                b"m" => tracer.go((last(2, 0), last(2, 1))),
                b"l" => tracer.line((last(2, 0), last(2, 1))),
                b"c" => tracer.curve((last(6, 0), last(6, 1)), (last(6, 2), last(6, 3)), (last(6, 4), last(6, 5))),
                b"v" => tracer.curve(tracer.at, (last(4, 0), last(4, 1)), (last(4, 2), last(4, 3))),
                b"y" => tracer.curve((last(4, 0), last(4, 1)), (last(4, 2), last(4, 3)), (last(4, 2), last(4, 3))),
                b"h" => tracer.close(),
                b"re" => {
                    let (x, y, w, h) = (last(4, 0), last(4, 1), last(4, 2), last(4, 3));
                    tracer.go((x, y));
                    [(x + w, y), (x + w, y + h), (x, y + h)].into_iter().for_each(|to| tracer.line(to));
                    tracer.close();
                }
                b"W" => cut = Some(false),
                b"W*" => cut = Some(true),
                b"n" | b"f" | b"F" | b"f*" | b"S" | b"s" | b"B" | b"B*" | b"b" | b"b*" => {
                    if matches!(word, b"s" | b"b" | b"b*") {
                        tracer.close();
                    }
                    let lines = core::mem::take(&mut tracer.lines);
                    let is_even_odd = word.ends_with(b"*");
                    if !lines.0.is_empty() && self.is_seen() {
                        if matches!(word[0], b'f' | b'F' | b'B' | b'b') {
                            self.fill(&lines, is_even_odd);
                        }
                        if matches!(word[0], b'S' | b's' | b'B' | b'b') {
                            self.stroke(&lines);
                        }
                    }
                    if let Some(is_even_odd) = cut.take() {
                        self.now.clip = if lines.0.is_empty() { Clip { area: (0, 0, 0, 0), mask: None } } else { self.now.clip.met(&lines, is_even_odd) };
                    }
                }
                b"q" => {
                    if self.states.len() < MAX_STATES {
                        self.states.push(self.now.clone());
                    }
                }
                b"Q" => {
                    if self.states.len() > deep {
                        self.now = self.states.pop().unwrap_or_else(|| self.now.clone());
                        tracer.matrix = self.now.matrix;
                    }
                }
                b"cm" => {
                    self.now.matrix = self.now.matrix.with(Matrix(core::array::from_fn(|at| last(6, at))));
                    tracer.matrix = self.now.matrix;
                }
                b"BI" => {
                    if let Some(flow) = inline(self.book, scanner) {
                        self.photo(&flow);
                    }
                }
                b"Do" => {
                    if let Some(name) = stack.last().and_then(Thing::name) {
                        self.put(name);
                    }
                }
                _ => self.order(word, stack),
            }
            true
        });
        // Quem se esqueceu de repor o que mudou.
        if let Some(first) = self.states.drain(deep..).next() {
            self.now = first;
        }
        self.depth -= 1;
    }

    /// Conta o trabalho feito, e de vez em quando pergunta se é para continuar.
    fn beat(&mut self, work: usize) {
        self.ticks += work;
        if self.ticks >= 32 {
            self.ticks = 0;
            self.is_stopped |= !(self.pulse)(Some(&self.paper).filter(|_| self.sheets == 0));
        }
    }

    fn is_seen(&self) -> bool {
        self.hidden.is_none() && self.words.is_none() && !is_empty(self.now.clip.area)
    }

    fn order(&mut self, word: &[u8], stack: &[Thing]) {
        let get = |at: usize| stack.get(at).and_then(Thing::number).unwrap_or(0.0);
        let numbers = || -> Vec<f32> { stack.iter().filter_map(Thing::number).collect() };
        match word {
            b"w" => self.now.width = get(0).abs(),
            b"J" => self.now.nib.cap = cap(get(0)),
            b"j" => self.now.nib.join = join(get(0)),
            b"M" => self.now.nib.miter = get(0).max(1.0),
            b"d" => self.dash(stack.first().unwrap_or(&Thing::Nothing), get(1)),
            b"gs" => {
                let all = self.book.look(&self.stock, "ExtGState");
                let own = stack.first().and_then(Thing::name).map(|name| all.map().map_or(Thing::Nothing, |all| self.book.look(all, name)));
                if let Some(map) = own.as_ref().and_then(Thing::map) {
                    self.change(map);
                }
            }
            b"g" | b"G" | b"rg" | b"RG" | b"k" | b"K" if !self.is_colorless => {
                let (inks, color) = match word {
                    b"g" | b"G" => (Inks::Gray, rgb(get(0), get(0), get(0))),
                    b"rg" | b"RG" => (Inks::Rgb, rgb(get(0), get(1), get(2))),
                    _ => (Inks::Cmyk, cmyk([get(0), get(1), get(2), get(3)].map(|value| value.clamp(0.0, 1.0)))),
                };
                *self.coat(word[0].is_ascii_uppercase()) = Coat { inks: Rc::new(inks), color, pattern: None };
            }
            b"cs" | b"CS" if !self.is_colorless => {
                let inks = Inks::read(self.book, stack.first().unwrap_or(&Thing::Nothing), &self.stock);
                let color = inks.color(&inks.first());
                *self.coat(word == b"CS") = Coat { inks: Rc::new(inks), color, pattern: None };
            }
            b"sc" | b"scn" | b"SC" | b"SCN" if !self.is_colorless => {
                let is_stroke = word[0] == b'S';
                let values = numbers();
                let pattern = stack.last().and_then(Thing::name).and_then(|name| self.pattern(name));
                let coat = self.coat(is_stroke);
                if !values.is_empty() || pattern.is_none() {
                    coat.color = coat.inks.color(&values);
                }
                coat.pattern = pattern;
            }
            b"sh" => {
                let all = self.book.look(&self.stock, "Shading");
                let fade = stack.first().and_then(Thing::name).and_then(|name| Fade::read(self.book, all.map()?.raw(name), &self.stock));
                if let Some(mut fade) = fade.filter(|_| self.is_seen()) {
                    // Aqui o fundo não conta.
                    fade.back = None;
                    let matrix = self.now.matrix;
                    let coat = Coat { pattern: Some(Rc::new(Pattern::Fade(fade, matrix))), ..plain(0) };
                    let area = meet(self.now.clip.area, self.paper.area);
                    self.lay(&Cover::full(area), (0, 0), &coat, self.now.fill_alpha);
                }
            }
            b"BT" => (self.text, self.line) = (Matrix::SAME, Matrix::SAME),
            b"ET" => {
                if let Some(lines) = self.cut.take() {
                    self.now.clip = self.now.clip.met(&lines, false);
                }
            }
            b"Tc" => self.now.apart = get(0),
            b"Tw" => self.now.gap = get(0),
            b"Tz" => self.now.stretch = get(0) / 100.0,
            b"TL" => self.now.leading = get(0),
            b"Ts" => self.now.rise = get(0),
            b"Tr" => self.now.way = get(0) as i64,
            b"Tf" => {
                let all = self.book.look(&self.stock, "Font");
                let raw = stack.first().and_then(Thing::name).and_then(|name| Some(all.map()?.raw(name).clone()));
                self.now.letters = raw.and_then(|raw| self.desk.shelf.open(self.book, &raw));
                self.now.size = get(1);
            }
            b"Td" => self.next_line(get(0), get(1)),
            b"TD" => {
                self.now.leading = -get(1);
                self.next_line(get(0), get(1));
            }
            b"T*" => self.next_line(0.0, -self.now.leading),
            b"Tm" => {
                self.line = Matrix(core::array::from_fn(get));
                self.text = self.line;
            }
            b"Tj" => self.write(stack.last()),
            b"'" => {
                self.next_line(0.0, -self.now.leading);
                self.write(stack.last());
            }
            b"\"" => {
                (self.now.gap, self.now.apart) = (get(0), get(1));
                self.next_line(0.0, -self.now.leading);
                self.write(stack.last());
            }
            b"TJ" => {
                let list = stack.last().and_then(Thing::list).cloned();
                for thing in list.iter().flat_map(|list| list.iter()) {
                    match thing {
                        Thing::Number(back) => {
                            let by = -*back as f32 / 1000.0 * self.now.size;
                            let is_down = self.now.letters.as_ref().is_some_and(|letters| letters.is_down);
                            self.walk(if is_down { (0.0, by) } else { (by * self.now.stretch, 0.0) });
                        }
                        text => self.write(Some(text)),
                    }
                }
            }
            b"d1" => self.is_colorless = true,
            b"BMC" => self.marks += 1,
            b"BDC" => {
                self.marks += 1;
                if stack.first().and_then(Thing::name) == Some("OC") && self.hidden.is_none() {
                    let all = self.book.look(&self.stock, "Properties");
                    let own = stack.get(1).and_then(Thing::name).and_then(|name| Some(all.map()?.raw(name).clone()));
                    if own.is_some_and(|own| !self.book.is_shown(&own)) {
                        self.hidden = Some(self.marks);
                    }
                }
            }
            b"EMC" => {
                if self.hidden == Some(self.marks) {
                    self.hidden = None;
                }
                self.marks = self.marks.saturating_sub(1);
            }
            _ => {}
        }
    }

    fn coat(&mut self, is_stroke: bool) -> &mut Coat {
        if is_stroke { &mut self.now.stroke } else { &mut self.now.fill }
    }

    fn dash(&mut self, list: &Thing, start: f32) {
        let list = self.book.numbers(list);
        // Todos a zero é o mesmo que nenhum.
        let is_good = list.iter().all(|value| *value >= 0.0) && list.iter().sum::<f32>() > 0.0;
        self.now.dashes = if is_good { list.into() } else { Rc::new([]) };
        self.now.dash_start = start;
    }

    /// O que um `ExtGState` muda.
    fn change(&mut self, map: &Map) {
        let book = self.book;
        for (name, raw) in &map.0 {
            let thing = book.get(raw);
            let number = thing.number();
            match (&**name, number) {
                ("LW", Some(width)) => self.now.width = width.abs(),
                ("LC", Some(kind)) => self.now.nib.cap = cap(kind),
                ("LJ", Some(kind)) => self.now.nib.join = join(kind),
                ("ML", Some(miter)) => self.now.nib.miter = miter.max(1.0),
                ("ca", Some(alpha)) => self.now.fill_alpha = alpha.clamp(0.0, 1.0),
                ("CA", Some(alpha)) => self.now.stroke_alpha = alpha.clamp(0.0, 1.0),
                ("D", _) => {
                    if let Some([list, start]) = thing.list().map(|list| &list[..]) {
                        self.dash(list, book.get(start).number().unwrap_or(0.0));
                    }
                }
                ("Font", _) => {
                    if let Some([letters, size]) = thing.list().map(|list| &list[..]) {
                        self.now.letters = self.desk.shelf.open(book, letters);
                        self.now.size = book.get(size).number().unwrap_or(0.0);
                    }
                }
                ("BM", _) => {
                    let named = |thing: &Thing| book.get(thing).name().and_then(Mode::named);
                    let mode = thing.list().map_or_else(|| named(&thing), |list| list.iter().find_map(named));
                    self.now.mode = mode.unwrap_or(Mode::Normal);
                }
                ("SMask", _) => self.now.soft = thing.map().and_then(|map| self.soft(map)),
                _ => {}
            }
        }
    }

    /// Faz uma máscara com o desenho que ela traz.
    fn soft(&mut self, map: &Map) -> Option<Rc<Cover>> {
        let book = self.book;
        if !self.is_seen() {
            return None;
        }
        let group = book.look(map, "G");
        let flow = group.flow()?;
        let is_light = book.look(map, "S").name() == Some("Luminosity");
        let area = meet(self.now.clip.area, self.paper.area);
        let back = if is_light {
            let inks = book.look(&flow.map, "Group").map().map(|about| Inks::read(book, about.raw("CS"), &self.stock));
            let back = book.numbers(map.raw("BC"));
            match inks {
                Some(inks) if back.len() == inks.count() => inks.color(&back),
                _ => 0xff00_0000,
            }
        } else {
            0
        };
        let sum = super::sums::Sum::read(book, map.raw("TR"));
        let table: Vec<u8> = (0..256u32).map(|value| sum.as_ref().map_or(value as u8, |sum| (sum.at(&[value as f32 / 255.0]).first().copied().unwrap_or(0.0).clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
        let light = |dot: u32| (77 * (dot >> 16 & 255) + 151 * (dot >> 8 & 255) + 28 * (dot & 255) + 128) >> 8;
        let level = |dot: u32| table[if is_light { light(dot) } else { dot >> 24 } as usize];
        // Se à volta do desenho não se vê nada, a máscara pode ser só do tamanho dele.
        let limits: Option<[f32; 4]> = book.numbers(flow.map.raw("BBox")).try_into().ok().filter(|_| level(back) == 0);
        let own = Matrix(book.numbers(flow.map.raw("Matrix")).try_into().unwrap_or(Matrix::SAME.0));
        let area = limits.map_or(area, |limits| meet(area, around(&self.now.matrix.with(own), limits)));
        if is_empty(area) {
            return Some(Rc::new(Cover { area: (0, 0, 0, 0), ink: Vec::new() }));
        }
        let old = self.now.clone();
        self.now = State { clip: Clip { area, mask: None }, ..State::new(old.matrix, area) };
        let paper = self.aside(area, back, |press| press.form_inside(flow));
        self.now = old;
        let ink = paper?.dots.into_iter().map(level).collect();
        Some(Rc::new(Cover { area, ink }))
    }

    /// Pinta numa folha à parte e devolve-a.
    fn aside(&mut self, area: Area, color: u32, draw: impl FnOnce(&mut Self)) -> Option<Paper> {
        let paper = Paper::new(area, color)?;
        let old = core::mem::replace(&mut self.paper, paper);
        self.sheets += 1;
        draw(self);
        self.sheets -= 1;
        Some(core::mem::replace(&mut self.paper, old))
    }

    fn pattern(&mut self, name: &str) -> Option<Rc<Pattern>> {
        let book = self.book;
        let all = book.look(&self.stock, "Pattern");
        let thing = book.look(all.map()?, name);
        let map = thing.map()?;
        let matrix = self.base.with(Matrix(book.numbers(map.raw("Matrix")).try_into().unwrap_or(Matrix::SAME.0)));
        if book.look(map, "PatternType").whole() == Some(2) {
            return Some(Rc::new(Pattern::Fade(Fade::read(book, map.raw("Shading"), &self.stock)?, matrix)));
        }
        let area: [f32; 4] = book.numbers(map.raw("BBox")).try_into().ok()?;
        let step = |name: &str, usual: f32| book.look(map, name).number().map(f32::abs).filter(|step| *step > 0.0).unwrap_or(usual);
        Some(Rc::new(Pattern::Tiles {
            flow: thing.flow()?.clone(),
            matrix,
            area,
            step: (step("XStep", area[2] - area[0]), step("YStep", area[3] - area[1])),
            is_colored: book.look(map, "PaintType").whole() != Some(2),
        }))
    }

    fn fill(&mut self, lines: &Lines, is_even_odd: bool) {
        let limits = meet(self.now.clip.area, self.paper.area);
        if let Some(cover) = Cover::of(lines, is_even_odd, limits) {
            let coat = self.now.fill.clone();
            self.lay(&cover, (0, 0), &coat, self.now.fill_alpha);
        }
    }

    /// O contorno de uma forma, em medidas do ecrã.
    fn outline(&self, lines: &Lines) -> Lines {
        let matrix = self.now.matrix;
        let scale = matrix.scale();
        let [a, b, c, d, ..] = matrix.0;
        let (across, down) = (a * a + b * b, c * c + d * d);
        let dashes: Vec<f32> = self.now.dashes.iter().map(|dash| dash * scale).collect();
        let dashed;
        let lines = if dashes.is_empty() || dashes.iter().sum::<f32>() < 0.2 {
            lines
        } else {
            dashed = lines.dashed(&dashes, self.now.dash_start * scale);
            &dashed
        };
        let width = self.now.width * scale;
        // Um traço esticado só para um lado engrossa-se antes de o esticar.
        match matrix.undone() {
            Some(undo) if width > 1.0 && (across > 1.2 * down || down > 1.2 * across) => {
                let turned = |lines: &Lines, matrix: &Matrix| Lines(lines.0.iter().map(|(points, is_closed)| (points.iter().map(|point| matrix.at(*point)).collect(), *is_closed)).collect());
                turned(&turned(lines, &undo).stroked(self.now.width, &self.now.nib), &matrix)
            }
            _ => lines.stroked(width.max(THIN), &self.now.nib),
        }
    }

    fn stroke(&mut self, lines: &Lines) {
        let lines = self.outline(lines);
        let limits = meet(self.now.clip.area, self.paper.area);
        if let Some(cover) = Cover::of(&lines, false, limits) {
            let coat = self.now.stroke.clone();
            self.lay(&cover, (0, 0), &coat, self.now.stroke_alpha);
        }
    }

    /// Pinta o que está tapado, com a cor ou o padrão deste casaco.
    fn lay(&mut self, cover: &Cover, by: (i32, i32), coat: &Coat, alpha: f32) {
        let part = (alpha * 255.0 + 0.5) as u32;
        let (clip, soft, mode) = (self.now.clip.clone(), self.now.soft.clone(), self.now.mode);
        let paint = |paper: &mut Paper, dye: &Dye| paper.paint(cover, by, &clip, soft.as_deref(), dye, mode);
        let Some(pattern) = &coat.pattern else { return paint(&mut self.paper, &Dye::Plain(thinned(soaked(coat.color), part))) };
        let own = (cover.area.0 + by.0, cover.area.1 + by.1, cover.area.2 + by.0, cover.area.3 + by.1);
        let area = meet(meet(own, clip.area), self.paper.area);
        if is_empty(area) {
            return;
        }
        self.beat(((area.2 - area.0) * (area.3 - area.1)) as usize / 1000);
        let paint = |paper: &mut Paper, dye: &Dye| paper.paint(cover, by, &clip, soft.as_deref(), dye, mode);
        match &**pattern {
            Pattern::Fade(fade, matrix) => {
                let Some(undo) = matrix.undone() else { return };
                let cloth = fade.cloth(matrix, area);
                let row = |x: i32, y: i32, out: &mut [u32]| {
                    fade.row(&undo, cloth.as_ref(), x, y, out);
                    if part < 255 {
                        out.iter_mut().for_each(|dot| *dot = thinned(*dot, part));
                    }
                };
                paint(&mut self.paper, &Dye::Row(&row));
            }
            Pattern::Tiles { flow, matrix, area: limits, step, is_colored } => {
                let Some((tile, to_tile)) = self.tile(flow, matrix, *limits, *step, *is_colored, coat.color, area) else { return };
                let (width, height) = (tile.width(), tile.dots.len() / tile.width().max(1));
                let row = |x: i32, y: i32, out: &mut [u32]| {
                    for (step, dot) in out.iter_mut().enumerate() {
                        let (u, v) = to_tile.at(((x + step as i32) as f32 + 0.5, y as f32 + 0.5));
                        let own = |value: f32, size: usize| ((value - floor32(value)) * size as f32) as usize % size;
                        *dot = thinned(tile.dots[own(v, height) * width + own(u, width)], part);
                    }
                };
                paint(&mut self.paper, &Dye::Row(&row));
            }
        }
    }

    /// Pinta um azulejo de um padrão, e diz como se vai do ecrã para ele, de zero a um.
    #[allow(clippy::too_many_arguments)]
    fn tile(&mut self, flow: &Rc<Flow>, matrix: &Matrix, limits: [f32; 4], step: Point, is_colored: bool, color: u32, seen: Area) -> Option<(Paper, Matrix)> {
        let [a, b, c, d, ..] = matrix.0;
        let long = |x: f32, y: f32| crate::maths::sqrt32(x * x + y * y);
        // Tantos pontos como vai ter no ecrã, mas nunca muito mais do que o que se vê.
        let most = 2 * (seen.2 - seen.0).max(seen.3 - seen.1).max(64);
        let dots = |size: f32| ((size + 0.5) as i32).clamp(1, most.min(3000));
        let (width, height) = (dots(step.0 * long(a, b)), dots(step.1 * long(c, d)));
        let (sx, sy) = (width as f32 / step.0, height as f32 / step.1);
        let place = Matrix([sx, 0.0, 0.0, sy, -limits[0] * sx, -limits[1] * sy]);
        let area = (0, 0, width, height);
        let old = (self.now.clone(), self.base, self.stock.clone(), self.is_colorless);
        if let Some(own) = self.book.look(&flow.map, "Resources").map() {
            self.stock = own.clone();
        }
        let data = self.book.unpack(flow);
        // O desenho pode sair do azulejo e entrar nos do lado.
        let more = |size: f32, step: f32| (-floor32(-(size / step - 0.001)) as i32 - 1).clamp(0, 4);
        let (across, down) = (more(limits[2] - limits[0], step.0), more(limits[3] - limits[1], step.1));
        let paper = self.aside(area, 0, |press| {
            for row in -down..=0 {
                for column in -across..=0 {
                    let shift = Matrix([1.0, 0.0, 0.0, 1.0, column as f32 * step.0, row as f32 * step.1]);
                    let own = place.with(shift);
                    press.now = State { fill: plain(color), stroke: plain(color), ..State::new(own, area) };
                    press.is_colorless = !is_colored;
                    press.base = own;
                    let mut frame = Tracer::new(own);
                    let [left, low, right, top] = limits;
                    frame.go((left, low));
                    [(right, low), (right, top), (left, top)].into_iter().for_each(|to| frame.line(to));
                    press.now.clip = press.now.clip.met(&frame.lines, false);
                    press.run(&data);
                }
            }
        });
        (self.now, self.base, self.stock, self.is_colorless) = old;
        let undo = matrix.undone()?;
        Some((paper?, Matrix([1.0 / step.0, 0.0, 0.0, 1.0 / step.1, -limits[0] / step.0, -limits[1] / step.1]).with(undo)))
    }

    /// Põe uma imagem ou outro desenho.
    fn put(&mut self, name: &str) {
        let all = self.book.look(&self.stock, "XObject");
        let thing = all.map().map_or(Thing::Nothing, |all| self.book.look(all, name));
        let Some(flow) = thing.flow() else { return };
        if self.hidden.is_some() || !flow.map.raw("OC").is_nothing() && !self.book.is_shown(flow.map.raw("OC")) {
            return;
        }
        match self.book.look(&flow.map, "Subtype").name() {
            Some("Image") => self.photo(flow),
            _ => self.form(flow),
        }
    }

    /// Um desenho dentro do desenho. Se tiver de se juntar todo de uma vez, vai numa folha à parte.
    fn form(&mut self, flow: &Rc<Flow>) {
        let book = self.book;
        let group = book.look(&flow.map, "Group");
        let is_group = group.map().is_some_and(|group| book.look(group, "S").name() == Some("Transparency"));
        let is_whole = self.now.fill_alpha == 1.0 && self.now.mode == Mode::Normal && self.now.soft.is_none();
        // Sem isolamento, as misturas lá de dentro veem o que está por baixo, como se não houvesse folha.
        let is_alone = group.map().is_some_and(|group| book.look(group, "I") == Thing::Yes(true));
        if !is_group || self.words.is_some() || is_whole && !(is_alone && self.has_modes(flow)) {
            return self.form_inside(flow);
        }
        let area = meet(self.now.clip.area, self.paper.area);
        if is_empty(area) {
            return;
        }
        let limits: Option<[f32; 4]> = book.numbers(flow.map.raw("BBox")).try_into().ok();
        let own = Matrix(book.numbers(flow.map.raw("Matrix")).try_into().unwrap_or(Matrix::SAME.0));
        let area = limits.map_or(area, |limits| meet(area, around(&self.now.matrix.with(own), limits)));
        let old = self.now.clone();
        self.now = State { clip: Clip { area, mask: None }, fill_alpha: 1.0, stroke_alpha: 1.0, mode: Mode::Normal, soft: None, ..old.clone() };
        let paper = if is_empty(area) { None } else { self.aside(area, 0, |press| press.form_inside(flow)) };
        self.now = old;
        if let Some(paper) = paper {
            self.merge(&paper, self.now.fill_alpha);
        }
    }

    /// Junta uma folha à parte ao papel.
    fn merge(&mut self, paper: &Paper, alpha: f32) {
        let part = (alpha * 255.0 + 0.5) as u32;
        let row = |x: i32, y: i32, out: &mut [u32]| {
            let to = x + out.len() as i32;
            out.iter_mut().zip(paper.row(y, x, to)).for_each(|(out, dot)| *out = if part == 255 { *dot } else { thinned(*dot, part) });
        };
        let (clip, soft, mode) = (self.now.clip.clone(), self.now.soft.clone(), self.now.mode);
        self.paper.paint(&Cover::full(paper.area), (0, 0), &clip, soft.as_deref(), &Dye::Row(&row), mode);
    }

    /// Lá dentro há misturas de cores que não podem ver o que está por baixo?
    fn has_modes(&self, flow: &Flow) -> bool {
        let states = self.book.look(&flow.map, "Resources").map().map(|stock| self.book.look(stock, "ExtGState"));
        let states = states.as_ref().and_then(Thing::map);
        states.is_some_and(|all| {
            all.0.values().any(|state| {
                let state = self.book.get(state);
                state.map().is_some_and(|state| !matches!(self.book.look(state, "BM"), Thing::Nothing) && self.book.look(state, "BM").name() != Some("Normal"))
            })
        })
    }

    fn form_inside(&mut self, flow: &Rc<Flow>) {
        let book = self.book;
        let old = (self.now.clone(), self.stock.clone(), self.base, self.text, self.line);
        let own = Matrix(book.numbers(flow.map.raw("Matrix")).try_into().unwrap_or(Matrix::SAME.0));
        self.now.matrix = self.now.matrix.with(own);
        self.base = self.now.matrix;
        if let Ok([left, low, right, top]) = <[f32; 4]>::try_from(book.numbers(flow.map.raw("BBox"))) {
            let mut frame = Tracer::new(self.now.matrix);
            frame.go((left, low));
            [(right, low), (right, top), (left, top)].into_iter().for_each(|to| frame.line(to));
            self.now.clip = self.now.clip.met(&frame.lines, false);
        }
        if let Some(stock) = book.look(&flow.map, "Resources").map() {
            self.stock = stock.clone();
        }
        if !is_empty(self.now.clip.area) {
            self.run(&book.unpack(flow));
        }
        (self.now, self.stock, self.base, self.text, self.line) = old;
    }

    fn photo(&mut self, flow: &Flow) {
        if !self.is_seen() {
            return;
        }
        let matrix = self.now.matrix;
        let limits = around(&matrix, [0.0, 0.0, 1.0, 1.0]);
        let area = meet(meet(limits, self.now.clip.area), self.paper.area);
        if is_empty(area) {
            return;
        }
        let [a, b, c, d, ..] = matrix.0;
        let long = |x: f32, y: f32| crate::maths::sqrt32(x * x + y * y);
        let want = (long(a, b), long(c, d));
        let Some(photo) = self.desk.album.get(self.book, flow, &self.stock, want) else { return };
        let Some(undo) = matrix.undone() else { return };
        let (width, height) = (photo.width as f32, photo.height as f32);
        // Do ecrã para os pontos da imagem, que se contam de cima.
        let undo = Matrix([width, 0.0, 0.0, -height, 0.0, height]).with(undo);
        let is_straight = b == 0.0 && c == 0.0 || a == 0.0 && d == 0.0;
        let cover = if is_straight {
            Cover::full(area)
        } else {
            let mut frame = Tracer::new(matrix);
            frame.go((0.0, 0.0));
            [(1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].into_iter().for_each(|to| frame.line(to));
            let Some(cover) = Cover::of(&frame.lines, false, area) else { return };
            cover
        };
        // Muito aumentada, veem-se os quadrados: pode ser um desenho feito ponto a ponto.
        let is_smooth = photo.is_smooth || want.0 / width < 4.0 && want.1 / height < 4.0;
        if photo.is_mask {
            return self.stencil(&photo, &cover, undo, is_smooth);
        }
        let part = (self.now.fill_alpha * 255.0 + 0.5) as u32;
        let row = |x: i32, y: i32, out: &mut [u32]| {
            sample(&photo, &undo, is_smooth, x, y, out);
            if part < 255 {
                out.iter_mut().for_each(|dot| *dot = thinned(*dot, part));
            }
        };
        let (clip, soft, mode) = (self.now.clip.clone(), self.now.soft.clone(), self.now.mode);
        self.paper.paint(&cover, (0, 0), &clip, soft.as_deref(), &Dye::Row(&row), mode);
    }

    /// Uma imagem que só diz onde se pinta: a cor é a que estiver escolhida.
    fn stencil(&mut self, photo: &Photo, cover: &Cover, undo: Matrix, is_smooth: bool) {
        let coat = self.now.fill.clone();
        let mut cover = cover.clone();
        let width = cover.width();
        let mut line = alloc::vec![0; width];
        for (y, row) in cover.ink.chunks_exact_mut(width).enumerate() {
            sample(photo, &undo, is_smooth, cover.area.0, cover.area.1 + y as i32, &mut line);
            row.iter_mut().zip(&line).for_each(|(ink, dot)| *ink = (tinted(*dot, u32::from(*ink) << 24) >> 24) as u8);
        }
        self.lay(&cover, (0, 0), &coat, self.now.fill_alpha);
    }

    fn next_line(&mut self, x: f32, y: f32) {
        self.line = self.line.with(Matrix([1.0, 0.0, 0.0, 1.0, x, y]));
        self.text = self.line;
    }

    fn walk(&mut self, (x, y): Point) {
        self.text = self.text.with(Matrix([1.0, 0.0, 0.0, 1.0, x, y]));
    }

    fn write(&mut self, text: Option<&Thing>) {
        let (Some(text), Some(letters)) = (text.and_then(Thing::text), self.now.letters.clone()) else { return };
        let mut marks = Vec::new();
        letters.marks(text, |mark| marks.push(mark));
        for mark in marks {
            if self.is_stopped {
                return;
            }
            let now = &self.now;
            let place = now.matrix.with(self.text).with(Matrix([now.size * now.stretch, 0.0, 0.0, now.size, 0.0, now.rise]));
            let by = mark.step * now.size + now.apart + if mark.is_space { now.gap } else { 0.0 };
            let by = if letters.is_down { (0.0, by) } else { (by * now.stretch, 0.0) };
            if self.words.is_some() {
                self.note(&letters, &mark, &place);
            } else if self.is_seen() {
                self.letter(&letters, &mark, place);
            }
            self.walk(by);
        }
    }

    /// Toma nota do que está escrito, e onde.
    fn note(&mut self, letters: &Letters, mark: &Mark, place: &Matrix) {
        let Some(text) = letters.word(mark.code).filter(|_| self.hidden.is_none()) else { return };
        let (from, to) = if letters.is_down { ((-0.5, mark.step), (0.5, 0.0)) } else { ((0.0, -0.22), (mark.step, 0.78)) };
        let corners = [from, (to.0, from.1), to, (from.0, to.1)].map(|corner| place.at(corner));
        let (low, high) = corners.iter().fold((corners[0], corners[0]), |(low, high), at| ((low.0.min(at.0), low.1.min(at.1)), (high.0.max(at.0), high.1.max(at.1))));
        let (zero, along) = (place.at((0.0, 0.0)), place.at(if letters.is_down { (0.0, -1.0) } else { (1.0, 0.0) }));
        let long = crate::maths::sqrt32((along.0 - zero.0) * (along.0 - zero.0) + (along.1 - zero.1) * (along.1 - zero.1)).max(1e-6);
        if let Some(words) = self.words.as_mut().filter(|words| words.len() < 200_000) {
            words.push(Word { text, area: [low.0, low.1, high.0, high.1], way: ((along.0 - zero.0) / long, (along.1 - zero.1) / long) });
        }
    }

    fn letter(&mut self, letters: &Rc<Letters>, mark: &Mark, place: Matrix) {
        if letters.is_drawn() {
            return self.drawn(letters, mark, place);
        }
        let stretch = letters.stretch(mark);
        let mut matrix = place.with(Matrix([stretch, 0.0, 0.0, 1.0, mark.from.0, mark.from.1])).with(letters.matrix);
        let way = self.now.way;
        let tall = crate::maths::sqrt32(place.0[2] * place.0[2] + place.0[3] * place.0[3]);
        if way == 0 && tall <= BIG {
            // As pequenas repetem-se muito: pintam-se uma vez, em quatro sítios entre dois pontos.
            let (x, y) = (matrix.0[4], matrix.0[5]);
            let (left, top) = (floor32(x), floor32(y));
            let (part_x, part_y) = (((x - left) * STEPS) as u8, ((y - top) * STEPS) as u8);
            let key = (letters.id, mark.glyph, core::array::from_fn(|at| (matrix.0[at] * letters.fine()) as i32), part_x * 4 + part_y);
            if x.abs() > 1.0e6 || y.abs() > 1.0e6 {
                return;
            }
            if !self.desk.stamps.contains_key(&key) {
                (matrix.0[4], matrix.0[5]) = ((f32::from(part_x) + 0.5) / STEPS, (f32::from(part_y) + 0.5) / STEPS);
                let mut tracer = Tracer::new(matrix);
                letters.trace(mark.glyph, &self.desk.shelf.names, &mut tracer);
                let cover = Cover::of(&tracer.lines, false, (-1000, -1000, 1000, 1000)).map(Rc::new);
                if self.desk.stamps.len() >= MAX_STAMPS {
                    self.desk.stamps.clear();
                }
                self.desk.stamps.insert(key, cover);
            }
            if let Some(Some(cover)) = self.desk.stamps.get(&key).cloned() {
                let coat = self.now.fill.clone();
                self.lay(&cover, (left as i32, top as i32), &coat, self.now.fill_alpha);
            }
            return;
        }
        let mut tracer = Tracer::new(matrix);
        letters.trace(mark.glyph, &self.desk.shelf.names, &mut tracer);
        if matches!(way, 0 | 2 | 4 | 6) {
            self.fill(&tracer.lines, false);
        }
        if matches!(way, 1 | 2 | 5 | 6) {
            self.stroke(&tracer.lines);
        }
        if way >= 4 {
            self.cut.get_or_insert_default().0.extend(tracer.lines.0);
        }
    }

    /// Uma letra que é um pequeno desenho.
    fn drawn(&mut self, letters: &Rc<Letters>, mark: &Mark, place: Matrix) {
        let Some(flow) = letters.drawing(mark.code).filter(|_| self.now.way != 3) else { return };
        let old = (self.now.clone(), self.stock.clone(), self.is_colorless, self.text, self.line);
        self.now.matrix = place.with(letters.matrix);
        self.now.stroke = self.now.fill.clone();
        if let Some(stock) = &letters.stock {
            self.stock = stock.clone();
        }
        self.run(&self.book.unpack(flow));
        (self.now, self.stock, self.is_colorless, self.text, self.line) = old;
    }
}

fn sample(photo: &Photo, undo: &Matrix, is_smooth: bool, x: i32, y: i32, out: &mut [u32]) {
    let [a, b, ..] = undo.0;
    let (from_x, from_y) = undo.at((x as f32 + 0.5, y as f32 + 0.5));
    for (step, dot) in out.iter_mut().enumerate() {
        *dot = photo.at(from_x + a * step as f32, from_y + b * step as f32, is_smooth);
    }
}

fn cap(kind: f32) -> Cap {
    match kind as i32 {
        1 => Cap::Round,
        2 => Cap::Square,
        _ => Cap::Flat,
    }
}

fn join(kind: f32) -> Join {
    match kind as i32 {
        1 => Join::Round,
        2 => Join::Bevel,
        _ => Join::Miter,
    }
}

/// Uma imagem escrita no meio do programa, entre `BI` e `EI`.
fn inline(book: &Book, scanner: &mut Scanner) -> Option<Flow> {
    let mut map = Map::default();
    loop {
        match scanner.piece()? {
            Piece::Thing(Thing::Name(name)) => {
                if let Some(value) = scanner.thing() {
                    map.0.insert(name, value);
                }
            }
            Piece::Word(b"ID") => break,
            _ => {}
        }
    }
    let start = scanner.at + 1;
    let data = scanner.data.get(start..)?;
    let get = |names: &[&str]| book.look_any(&map, names);
    let is_bare = get(&["Filter", "F"]).is_nothing();
    let len = if is_bare {
        // Sem compressão sabe-se quantos bytes são.
        let count = match get(&["ColorSpace", "CS"]).name() {
            Some("DeviceRGB" | "RGB") => 3,
            Some("DeviceCMYK" | "CMYK") => 4,
            _ => 1,
        };
        let bits = if get(&["ImageMask", "IM"]) == Thing::Yes(true) { 1 } else { get(&["BitsPerComponent", "BPC"]).size().unwrap_or(8) };
        (get(&["Width", "W"]).size()?.checked_mul(count * bits)?).div_ceil(8).checked_mul(get(&["Height", "H"]).size()?)?.min(data.len())
    } else {
        0
    };
    // `EI` entre espaços, e a seguir só coisas que se podem ler.
    let is_end = |at: usize| {
        let after = &data[at + 2..data.len().min(at + 12)];
        (at == 0 || is_space(data[at - 1]) || is_bare) && after.first().is_none_or(|byte| is_space(*byte)) && after.iter().all(|byte| matches!(byte, 9..=13 | 32..=126 | 0))
    };
    let end = (len..data.len().saturating_sub(1)).find(|at| data[*at..].starts_with(b"EI") && is_end(*at)).unwrap_or(data.len());
    scanner.at = (start + end + 2).min(scanner.data.len());
    Some(Flow { map: Rc::new(map), id: 0, data: data[..end].into() })
}
