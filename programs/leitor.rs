//! O leitor de PDF. É um programa como os outros, e só pode ler ficheiros: um PDF com más
//! intenções não estraga nada.
#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod system;
#[path = "../src/crc.rs"]
#[allow(dead_code)]
mod crc;
#[path = "pdf/faces.rs"]
mod faces;
#[path = "../src/crypto/hash.rs"]
#[allow(dead_code)]
mod hash;
#[path = "../src/keys.rs"]
#[allow(dead_code)]
mod keys;
#[path = "../src/line.rs"]
#[allow(dead_code)]
mod line;
#[path = "../src/maths.rs"]
#[allow(dead_code)]
mod maths;
#[path = "pdf/mod.rs"]
mod pdf;
#[path = "../src/picture/mod.rs"]
#[allow(dead_code)]
mod picture;
#[path = "../src/search.rs"]
#[allow(dead_code)]
mod search;
#[path = "navegador/shapes.rs"]
#[allow(dead_code)]
mod shapes;
#[path = "navegador/typed.rs"]
mod typed;
#[path = "pdf/view.rs"]
mod view;

core::arch::global_asm!(include_str!("../crc.s"));

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use keys::Key;
use line::{Change, Line};
use pdf::book::{Aim, Book, Failure, Goal};
use pdf::press::{self, Desk};
use pdf::text::Text;
use system::{abi, Window};
use view::{pointer, Button, Fit, Focus, Stain, View};

const TITLE: &str = "Leitor";
/// De quantas páginas se guarda onde está cada letra.
const MAX_TEXTS: usize = 12;
/// Quantos sítios se mostram do que se procura.
const MAX_FOUND: usize = 5_000;
/// Os milésimos entre dois cliques que fazem um clique duplo.
const DOUBLE: u64 = 400;

const FOUND: u32 = 0x60_ffc000;
const FOUND_NOW: u32 = 0x90_ff7a00;
const CHOSEN: u32 = 0x55_5a6cff;

mod choice {
    pub const OPEN: &str = "Abrir a ligação";
    pub const COPY_LINK: &str = "Copiar a ligação";
    pub const COPY: &str = "Copiar";
    pub const COPY_REFERENCE: &str = "Copiar referência da página";
    pub const ALL: &str = "Selecionar a página";
    pub const FIND: &str = "Procurar";
    pub const WIDTH: &str = "Ajustar à largura";
    pub const PAGE: &str = "Página inteira";
    pub const TURN: &str = "Rodar";
    pub const BOOKMARK: &str = "Marcar página";
    pub const UNBOOKMARK: &str = "Desmarcar página";
    pub const PREVIOUS_BOOKMARK: &str = "Marcador anterior";
    pub const NEXT_BOOKMARK: &str = "Marcador seguinte";
}

/// Uma página e um lugar entre as letras dela.
type Spot = (usize, usize);

/// Uma ligação, no sítio dela da página como se vê.
type Place = ([f32; 4], Aim);

struct Reader {
    view: View,
    path: String,
    book: Option<Book>,
    desk: Desk,
    texts: BTreeMap<usize, Rc<Text>>,
    links: BTreeMap<usize, Rc<Vec<Place>>>,
    /// O texto de cada página já pronto para se procurar nele.
    plain: Vec<Option<String>>,
    wanted: String,
    found: BTreeSet<Spot>,
    current: Option<Spot>,
    /// A página onde se começou a procurar, e quantas já se viram.
    search: (usize, usize),
    /// De onde até onde se escolheu.
    chosen: Option<(Spot, Spot)>,
    is_choosing: bool,
    /// O último clique: quando e onde.
    pressed: Option<(u64, i32, i32)>,
    is_felt: bool,
    /// Os retângulos por cima das páginas estão certos para estas.
    stained: Option<core::ops::Range<usize>>,
    menu: Vec<&'static str>,
    pointed: Option<Aim>,
    start_page: Option<usize>,
    bookmarks: BTreeSet<usize>,
    closed: bool,
}

impl Reader {
    fn new(window: Window, path: String) -> Self {
        Reader {
            view: View::new(window),
            path,
            book: None,
            desk: Desk::new(),
            texts: BTreeMap::new(),
            links: BTreeMap::new(),
            plain: Vec::new(),
            wanted: String::new(),
            found: BTreeSet::new(),
            current: None,
            search: (0, 0),
            chosen: None,
            is_choosing: false,
            pressed: None,
            is_felt: true,
            stained: None,
            menu: Vec::new(),
            pointed: None,
            start_page: None,
            bookmarks: BTreeSet::new(),
            closed: false,
        }
    }

    fn set_start_page(&mut self, page: usize) {
        self.start_page = (page > 0).then_some(page);
    }

    fn bookmark_path(&self) -> String {
        format!("{}.bookmarks", self.path)
    }

    fn load_bookmarks(&mut self) {
        self.bookmarks.clear();
        if let Ok(data) = system::read_file(&self.bookmark_path()) {
            if let Ok(text) = String::from_utf8(data) {
                for page in text.split_whitespace().filter_map(|page| page.parse::<usize>().ok()) {
                    self.bookmarks.insert(page.saturating_sub(1));
                }
            }
        }
    }

    fn save_bookmarks(&mut self) {
        let text = self.bookmarks.iter().map(|page| format!("{}", page + 1)).collect::<Vec<_>>().join("\n");
        let _ = system::write_file(&self.bookmark_path(), text.as_bytes());
    }

    fn toggle_bookmark(&mut self) {
        let page = self.view.page();
        if self.bookmarks.remove(&page) {
        } else {
            self.bookmarks.insert(page);
        }
        self.save_bookmarks();
        self.view.status = if self.bookmarks.contains(&page) { String::from("Página marcada") } else { String::from("Marcador removido") };
        self.view.is_old = true;
    }

    fn jump_bookmark(&mut self, forward: bool) {
        let now = self.view.page();
        let next = if forward {
            self.bookmarks.range((now + 1)..).next().copied().or_else(|| self.bookmarks.first().copied())
        } else {
            self.bookmarks.range(..now).next_back().copied().or_else(|| self.bookmarks.last().copied())
        };
        if let Some(page) = next {
            self.view.go(page, None);
            self.view.status = format!("Marcador: página {}", page + 1);
            self.view.is_old = true;
        }
    }

    fn open(&mut self, password: &str) {
        self.view.is_old = true;
        if self.path.is_empty() {
            self.view.notice = String::from("Aqui lêem-se ficheiros PDF.\nAbre um nos Ficheiros.");
            return;
        }
        let name = self.path.rsplit('/').next().unwrap_or("").to_string();
        self.view.window.set_title(&format!("{name} - {TITLE}"));
        self.view.notice = format!("A abrir {name}…");
        self.view.draw(None);
        let Ok(data) = system::read_file(&self.path) else {
            self.view.notice = format!("Não consegui ler {}.", self.path);
            return;
        };
        match Book::open(data, password.as_bytes()) {
            Ok(book) => {
                self.view.focus = Focus::Pages;
                self.view.notice.clear();
                self.view.chapters = book.chapters();
                // As alturas dos capítulos vêm contadas de baixo.
                for chapter in &mut self.view.chapters {
                    chapter.goal = chapter.goal.map(|goal| turned(&book, goal));
                }
                if let Some(title) = book.title() {
                    self.view.window.set_title(&format!("{title} - {TITLE}"));
                }
                self.plain.resize(book.pages.len(), None);
                self.view.set_pages(book.pages.iter().map(press::size).collect());
                self.load_bookmarks();
                if let Some(page) = self.start_page.take() {
                    self.view.go(page.saturating_sub(1).min(book.pages.len().saturating_sub(1)), None);
                }
                self.book = Some(book);
            }
            Err(Failure::Password) => {
                let again = if password.is_empty() { "" } else { "Não é essa. " };
                self.view.notice = format!("{name} está fechado com uma palavra-passe.\n{again}Escreve-a e carrega em Enter.");
                self.view.focus = Focus::Password;
                self.view.line = Line::with_text("");
            }
            Err(Failure::Lock) => self.view.notice = format!("{name} está fechado de uma maneira que não conheço."),
            Err(Failure::Broken) => self.view.notice = format!("{name} não é um PDF, ou está estragado."),
        }
    }

    fn text(&mut self, page: usize) -> Rc<Text> {
        if let Some(text) = self.texts.get(&page) {
            return text.clone();
        }
        let Some(book) = &self.book else { return Rc::default() };
        let text = Rc::new(Text::new(&press::read(book, &mut self.desk, &book.pages[page])));
        self.plain[page].get_or_insert_with(|| text.plain());
        while self.texts.len() >= MAX_TEXTS {
            let Some(far) = self.texts.keys().copied().max_by_key(|other| other.abs_diff(page)) else { break };
            self.texts.remove(&far);
        }
        self.texts.insert(page, text.clone());
        text
    }

    fn links(&mut self, page: usize) -> Rc<Vec<Place>> {
        if let Some(links) = self.links.get(&page) {
            return links.clone();
        }
        let Some(book) = &self.book else { return Rc::default() };
        let sheet = &book.pages[page];
        let matrix = press::placed(sheet, press::size(sheet));
        let all = book.links(sheet).into_iter().map(|link| {
            let (a, b) = (matrix.at((link.area[0], link.area[1])), matrix.at((link.area[2], link.area[3])));
            let aim = match link.aim {
                Aim::Inside(goal) => Aim::Inside(turned(book, goal)),
                other => other,
            };
            ([a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)], aim)
        });
        let links = Rc::new(all.collect::<Vec<_>>());
        self.links.insert(page, links.clone());
        links
    }

    fn link_at(&mut self, x: i32, y: i32) -> Option<Aim> {
        let (page, (x, y)) = self.view.page_at(x, y)?;
        let links = self.links(page);
        links.iter().rev().find(|([left, top, right, low], _)| x >= *left && x < *right && y >= *top && y < *low).map(|(_, aim)| aim.clone())
    }

    /// Pinta mais uma página. Falso se já não faltar nenhuma.
    fn paint(&mut self) -> bool {
        let (Some(book), Some((page, area))) = (&self.book, self.view.next_work()) else { return false };
        let (scale, size) = (self.view.scale, self.view.size(page));
        let view = &mut self.view;
        let paper = press::print(book, &mut self.desk, &book.pages[page], size, area, &mut |paper| view.go_on(page, paper));
        match paper {
            Some(paper) => self.view.keep(page, paper),
            // Ou se parou a meio, ou não coube.
            None if self.view.waiting.is_empty() && !self.view.is_old && self.view.visible().contains(&page) => {
                if !self.view.drop_far() {
                    self.view.status = String::from("Não há memória que chegue para esta página tão grande.");
                    self.view.set_zoom(scale / 2.0);
                }
            }
            None => {}
        }
        true
    }

    /// O que está por cima das páginas que se veem: o que se encontrou e o que se escolheu.
    fn stain(&mut self) {
        let visible = self.view.visible();
        if self.stained.as_ref() == Some(&visible) {
            return;
        }
        self.view.stains.clear();
        for page in visible.clone() {
            let long = self.wanted.chars().count();
            let found: Vec<Spot> = self.found.range((page, 0)..(page + 1, 0)).copied().collect();
            let chosen = self.chosen_on(page);
            if found.is_empty() && chosen.is_none() {
                continue;
            }
            let text = self.text(page);
            let current = self.current;
            let marks = found.iter().map(|spot| (spot.1, spot.1 + long, if Some(*spot) == current { FOUND_NOW } else { FOUND })).chain(chosen.map(|(from, to)| (from, to, CHOSEN)));
            for (from, to, color) in marks {
                self.view.stains.extend(text.areas(from, to).into_iter().map(|area| Stain { page, area, color }));
            }
        }
        self.stained = Some(visible);
        self.view.is_old = true;
    }

    fn sorted(&self) -> Option<(Spot, Spot)> {
        self.chosen.map(|(a, b)| (a.min(b), a.max(b))).filter(|(from, to)| from != to)
    }

    /// Que letras desta página estão escolhidas.
    fn chosen_on(&self, page: usize) -> Option<(usize, usize)> {
        let (from, to) = self.sorted()?;
        (from.0..=to.0).contains(&page).then(|| (if page == from.0 { from.1 } else { 0 }, if page == to.0 { to.1 } else { usize::MAX }))
    }

    fn copy_reference(&mut self) {
        let page = self.view.page() + 1;
        let source = if self.path.starts_with("http://") || self.path.starts_with("https://") {
            self.path.clone()
        } else {
            self.path.clone()
        };
        let reference = if source.is_empty() {
            format!("página {page}")
        } else if source.contains('#') {
            format!("{source}&page={page}")
        } else if source.starts_with("http://") || source.starts_with("https://") {
            format!("{source}#page={page}")
        } else {
            format!("{source} — página {page}")
        };
        self.view.status = String::from(if system::copy(&reference).is_ok() { "Referência copiada" } else { "Isso é grande demais para copiar." });
        self.view.is_old = true;
    }

    fn copy(&mut self) {
        let Some((from, to)) = self.sorted() else { return };
        let mut all = String::new();
        for page in from.0..=to.0 {
            let Some((from, to)) = self.chosen_on(page) else { continue };
            if !all.is_empty() {
                all.push('\n');
            }
            all.push_str(&self.text(page).between(from, to));
        }
        self.view.status = String::from(if system::copy(&all).is_ok() { "Copiado." } else { "Isso é grande demais para copiar." });
        self.view.is_old = true;
    }

    fn choose(&mut self, chosen: Option<(Spot, Spot)>) {
        if self.chosen != chosen {
            self.chosen = chosen;
            self.stained = None;
        }
    }

    /// O lugar no texto mais perto deste ponto da janela.
    fn spot_at(&mut self, x: i32, y: i32) -> Option<(Spot, f32)> {
        let (page, (x, y)) = self.view.page_nearest(x, y)?;
        let (at, far) = self.text(page).nearest(x, y)?;
        Some(((page, at), far))
    }

    /// Começa a procurar o que está escrito, a partir da página que se vê.
    fn look_for(&mut self, wanted: &str) {
        let wanted: String = wanted.chars().map(search::plain).collect();
        if wanted == self.wanted {
            return;
        }
        self.wanted = wanted;
        self.found.clear();
        self.current = None;
        self.stained = None;
        self.search = (self.view.page(), 0);
        self.count();
    }

    fn is_searching(&self) -> bool {
        !self.wanted.trim().is_empty() && self.search.1 < self.plain.len() && self.found.len() < MAX_FOUND
    }

    fn count(&mut self) {
        let now = self.current.map_or(0, |current| self.found.range(..current).count());
        self.view.count = (!self.wanted.trim().is_empty()).then_some((self.found.len(), now));
        self.view.is_searching = self.is_searching();
        self.view.is_old = true;
    }

    /// Procura em mais uma página.
    fn search_more(&mut self) {
        let page = (self.search.0 + self.search.1) % self.plain.len();
        self.search.1 += 1;
        if self.plain[page].is_none() {
            // Não se guarda onde está cada letra: só faz falta nas que se veem.
            if let Some(book) = &self.book {
                self.plain[page] = Some(Text::new(&press::read(book, &mut self.desk, &book.pages[page])).plain());
            }
        }
        let text = self.plain[page].as_deref().unwrap_or("");
        let (mut from, mut letters) = (0, 0);
        let mut new = false;
        while let Some(at) = text[from..].find(&self.wanted) {
            letters += text[from..from + at].chars().count();
            new |= self.found.insert((page, letters));
            from += at + self.wanted.len();
            letters += self.wanted.chars().count();
        }
        if new {
            self.stained = None;
            if self.current.is_none() {
                self.show_found((page, 0));
            }
        }
        if new || !self.is_searching() || self.search.1 % 16 == 0 {
            self.count();
        }
    }

    /// Salta para o primeiro a partir daqui, ou para o primeiro de todos.
    fn show_found(&mut self, from: Spot) {
        let next = self.found.range(from..).next().or(self.found.first()).copied();
        self.go_found(next);
    }

    fn go_found(&mut self, to: Option<Spot>) {
        let Some(spot) = to else { return };
        self.current = Some(spot);
        self.stained = None;
        let text = self.text(spot.0);
        if let Some(area) = text.areas(spot.1, spot.1 + self.wanted.chars().count()).first() {
            self.view.reveal(spot.0, *area);
        }
        self.count();
    }

    fn next_found(&mut self, forward: bool) {
        let Some(now) = self.current else { return };
        if forward {
            self.show_found((now.0, now.1 + 1));
        } else {
            let before = self.found.range(..now).next_back().or(self.found.last()).copied();
            self.go_found(before);
        }
    }

    /// O rato mudou de sítio: a forma dele, e para onde leva a ligação que está por baixo.
    fn feel(&mut self) {
        self.is_felt = true;
        let mut shape = abi::POINTER_ARROW;
        let mut hint = String::new();
        if let Some((x, y)) = self.view.pointer.filter(|(_, y)| *y >= view::BAR) {
            if let Some(at) = self.view.chapter_at(x, y) {
                shape = abi::POINTER_HAND;
                if let Some(goal) = self.view.chapters[at].goal {
                    hint = format!("{} (página {})", self.view.chapters[at].title, goal.page + 1);
                }
            } else if let Some(aim) = self.link_at(x, y) {
                shape = abi::POINTER_HAND;
                hint = match aim {
                    Aim::Inside(goal) => format!("Página {}", goal.page + 1),
                    Aim::Address(address) => address,
                };
            } else if let Some((page, (x, y))) = self.view.page_at(x, y) {
                if self.texts.get(&page).and_then(|text| text.nearest(x, y)).is_some_and(|(_, far)| far == 0.0) {
                    shape = abi::POINTER_BEAM;
                }
            }
        }
        self.view.window.point(shape);
        if hint != self.view.hint {
            self.view.hint = hint;
            self.view.is_old = true;
        }
    }

    fn follow(&mut self, aim: &Aim) {
        match aim {
            Aim::Inside(goal) => self.view.go(goal.page, goal.top),
            Aim::Address(address) => {
                if system::open(address).is_err() {
                    self.view.status = format!("Não sei abrir {address}");
                    self.view.is_old = true;
                }
            }
        }
    }

    fn focus_on(&mut self, focus: Focus) {
        self.view.focus = focus;
        self.view.line = Line::with_text(if focus == Focus::Find { &self.wanted } else { "" });
        if focus == Focus::Pages && !self.wanted.is_empty() {
            self.look_for("");
        }
        self.view.is_old = true;
    }

    fn turn(&mut self) {
        let Some(book) = &mut self.book else { return };
        let page = self.view.page();
        book.pages.iter_mut().for_each(|page| page.turns = (page.turns + 1) % 4);
        let sizes = book.pages.iter().map(press::size).collect();
        (self.chosen, self.stained) = (None, None);
        self.texts.clear();
        self.links.clear();
        self.view.set_pages(sizes);
        self.view.go(page, None);
    }

    fn press(&mut self, x: i32, y: i32) {
        self.view.status.clear();
        self.view.is_old = true;
        let last = self.pressed.replace((system::time(), x, y));
        if let Some(button) = self.view.button_at(x, y) {
            return self.push(button);
        }
        if self.view.grab(x, y) {
            return;
        }
        if self.view.focus == Focus::Number {
            self.focus_on(Focus::Pages);
        }
        if self.view.is_side(x, y) {
            if let Some(goal) = self.view.chapter_at(x, y).and_then(|at| self.view.chapters[at].goal) {
                self.view.go(goal.page, goal.top);
            }
            return;
        }
        if self.view.page_at(x, y).is_none() {
            return;
        }
        if let Some(aim) = self.link_at(x, y) {
            return self.follow(&aim);
        }
        let Some((spot, far)) = self.spot_at(x, y) else { return self.choose(None) };
        let is_double = last.is_some_and(|(when, a, b)| system::time() < when + DOUBLE && a.abs_diff(x) + b.abs_diff(y) < 6);
        if is_double && far == 0.0 {
            let (from, to) = self.text(spot.0).word(spot.1);
            self.pressed = None;
            return self.choose(Some(((spot.0, from), (spot.0, to))));
        }
        self.is_choosing = true;
        self.choose(Some((spot, spot)));
    }

    fn drag(&mut self, x: i32, y: i32) {
        if self.view.grip.is_some() {
            return self.view.pull(x, y);
        }
        if !self.is_choosing {
            return;
        }
        // Perto da beira, a folha vai atrás do rato.
        if y > self.view.window.height - 12 {
            self.view.scroll_by(0, 30);
        } else if y < view::BAR + 6 {
            self.view.scroll_by(0, -30);
        }
        if let (Some((start, _)), Some((spot, _))) = (self.chosen, self.spot_at(x, y)) {
            self.choose(Some((start, spot)));
        }
    }

    fn push(&mut self, button: Button) {
        let page = self.view.page();
        match button {
            Button::Chapters => {
                self.view.shows_chapters ^= true;
                self.view.arrange();
            }
            Button::Before => self.view.go(page.saturating_sub(1), None),
            Button::After => self.view.go(page + 1, None),
            Button::Number => self.focus_on(Focus::Number),
            Button::Smaller => self.view.zoom(false),
            Button::Bigger => self.view.zoom(true),
            Button::Width => self.view.set_fit(Fit::Width),
            Button::Page => self.view.set_fit(Fit::Page),
            Button::Find if self.view.focus == Focus::Find => self.focus_on(Focus::Pages),
            Button::Find => self.focus_on(Focus::Find),
        }
    }

    fn open_menu(&mut self, x: i32, y: i32) {
        use choice::*;
        if self.book.is_none() || self.view.page_at(x, y).is_none() {
            return;
        }
        self.pointed = self.link_at(x, y);
        let mut names = Vec::new();
        match &self.pointed {
            Some(Aim::Address(_)) => names.extend([OPEN, COPY_LINK, ""]),
            Some(Aim::Inside(_)) => names.extend([OPEN, ""]),
            None => {}
        }
        names.extend(self.sorted().map(|_| COPY));
        names.push(COPY_REFERENCE);
        names.extend([ALL, FIND, "", WIDTH, PAGE, TURN, "", if self.bookmarks.contains(&self.view.page()) { UNBOOKMARK } else { BOOKMARK }, PREVIOUS_BOOKMARK, NEXT_BOOKMARK]);
        self.view.window.menu(x, y, &names);
        self.menu = names;
    }

    fn pick(&mut self, index: usize) {
        use choice::*;
        match self.menu.get(index).copied().unwrap_or("") {
            OPEN => {
                if let Some(aim) = self.pointed.take() {
                    self.follow(&aim);
                }
            }
            COPY_LINK => {
                if let Some(Aim::Address(address)) = &self.pointed {
                    let _ = system::copy(address);
                }
            }
            COPY => self.copy(),
            COPY_REFERENCE => self.copy_reference(),
            ALL => self.choose_page(),
            FIND => self.focus_on(Focus::Find),
            WIDTH => self.view.set_fit(Fit::Width),
            PAGE => self.view.set_fit(Fit::Page),
            TURN => self.turn(),
            BOOKMARK | UNBOOKMARK => self.toggle_bookmark(),
            PREVIOUS_BOOKMARK => self.jump_bookmark(false),
            NEXT_BOOKMARK => self.jump_bookmark(true),
            _ => {}
        }
    }

    fn choose_page(&mut self) {
        let page = self.view.page();
        let end = self.text(page).letters.len();
        self.choose(Some(((page, 0), (page, end))));
    }

    fn key(&mut self, code: u32) {
        let Some(key) = typed::key_of(code) else { return };
        if self.book.is_none() {
            if self.view.focus == Focus::Password && self.view.line.press(key) == Change::Done {
                let password = self.view.line.text().to_string();
                self.open(&password);
            }
            self.view.is_old = true;
            return;
        }
        self.view.status.clear();
        match key {
            Key::Ctrl('f') => return self.focus_on(Focus::Find),
            Key::Ctrl('g') => return self.focus_on(Focus::Number),
            Key::Ctrl('c') => return self.copy(),
            Key::Ctrl('d') => return self.toggle_bookmark(),
            Key::Escape if self.view.focus != Focus::Pages => return self.focus_on(Focus::Pages),
            Key::Escape => return self.choose(None),
            _ => {}
        }
        match self.view.focus {
            Focus::Find => match key {
                Key::Enter | Key::Down => self.next_found(true),
                Key::Up => self.next_found(false),
                Key::PageUp | Key::PageDown => _ = self.view.move_key(code),
                key => {
                    self.view.line.press(key);
                    self.view.is_old = true;
                    let wanted = self.view.line.text().to_string();
                    self.look_for(&wanted);
                }
            },
            Focus::Number => {
                let is_digit = !matches!(key, Key::Char(letter) if !letter.is_ascii_digit());
                if key == Key::Enter {
                    if let Some(page) = self.view.line.text().parse::<usize>().ok().filter(|page| *page > 0) {
                        self.view.go(page.min(self.view.count_pages()) - 1, None);
                    }
                    self.focus_on(Focus::Pages);
                } else if is_digit {
                    self.view.line.press(key);
                    self.view.is_old = true;
                }
            }
            _ => match key {
                Key::Ctrl('a') => self.choose_page(),
                Key::Ctrl('r') => self.turn(),
                Key::Char('+' | '=') => self.view.zoom(true),
                Key::Char('-') => self.view.zoom(false),
                Key::Char('0') => self.view.set_zoom(view::WHOLE),
                _ => _ = self.view.move_key(code),
            },
        }
    }

    fn run(&mut self) {
        while !self.closed {
            let event = self.view.waiting.pop_front().or_else(|| self.view.window.wait(0));
            if let Some(event) = event {
                self.happen(event);
                continue;
            }
            // Não há nada à espera: primeiro mostra-se, depois adianta-se trabalho.
            self.stain();
            if self.view.is_old {
                self.view.draw(None);
            } else if self.view.is_painting() {
                self.paint();
            } else if !self.is_felt {
                self.feel();
            } else if self.is_searching() {
                self.search_more();
            } else if let Some(page) = self.view.visible().find(|page| self.book.is_some() && !self.texts.contains_key(page)) {
                self.text(page);
                self.is_felt = false;
            } else if !self.paint() {
                if let Some(event) = self.view.window.wait(60_000) {
                    self.happen(event);
                }
            }
        }
    }

    fn happen(&mut self, (kind, a, b): system::Event) {
        match kind {
            abi::EVENT_CLOSE => self.closed = true,
            abi::EVENT_KEY => self.key(a as u32),
            abi::EVENT_PRESS => self.press(a, b),
            abi::EVENT_DRAG => self.drag(a, b),
            abi::EVENT_RELEASE => {
                self.is_choosing = false;
                self.view.grip = None;
                self.view.is_old = true;
            }
            abi::EVENT_WHEEL => _ = self.view.wheel(a),
            abi::EVENT_RESIZED => self.view.arrange(),
            abi::EVENT_MENU => self.open_menu(a, b),
            abi::EVENT_CHOSEN => self.pick(a as usize),
            abi::EVENT_POINT => (self.view.pointer, self.is_felt) = (pointer((kind, a, b)), false),
            _ => {}
        }
    }
}

/// A altura numa página, contada de cima e com ela já rodada.
fn turned(book: &Book, goal: Goal) -> Goal {
    let page = &book.pages[goal.page];
    let top = goal.top.filter(|_| page.turns == 0).map(|top| page.area[3] - top);
    Goal { top, ..goal }
}

#[no_mangle]
fn main() {
    let Ok(window) = Window::open(TITLE, 960, 640) else {
        println!("O leitor precisa do ambiente de trabalho.");
        return;
    };
    window.point(abi::POINTER_ARROW);
    let argument = system::arguments().trim().to_string();
    let (path, start_page) = if let Some((path, page)) = argument.split_once("#page=") {
        (path.to_string(), page.parse::<usize>().ok())
    } else if let Some((path, page)) = argument.split_once('\n') {
        (path.to_string(), page.trim().parse::<usize>().ok())
    } else {
        (argument, None)
    };
    let mut reader = Reader::new(window, path);
    if let Some(page) = start_page {
        reader.set_start_page(page);
    }
    reader.open("");
    reader.run();
}
