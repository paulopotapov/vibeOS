//! A janela do leitor: onde fica cada página, o que já está pintado, e a barra por cima.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::pdf::book::Chapter;
use crate::pdf::ink::{Area, Paper};
use crate::line::Line;
use crate::system::{self, abi, Event, Window};
use crate::typed::draw_line;

pub const BAR: i32 = 46;
const SCROLL: i32 = 12;
/// A largura da lista de capítulos, e a altura de cada um.
const SIDE: i32 = 270;
const ROW: i32 = 24;
/// Entre as páginas, e à volta delas.
const GAP: i32 = 12;
const STEP: i32 = 70;

const PANEL: u32 = 0x282c3a;
const BUTTON: u32 = 0x363b4e;
const DARK: u32 = 0x14161f;
const DESK: u32 = 0x1b1e29;
const LIGHT: u32 = 0xe6e8f0;
const DIM: u32 = 0x8b91a7;
const ACCENT: u32 = 0x7c6cff;
const WARNING: u32 = 0xf2b84b;

/// Com cem por cento, um ponto de um PDF são estes pontos do ecrã.
pub const WHOLE: f32 = 96.0 / 72.0;
const LEAST: f32 = 0.1 * WHOLE;
const MOST: f32 = 8.0 * WHOLE;
/// Quantos pontos já pintados se guardam, e o tamanho a partir do qual uma página se pinta aos
/// bocados.
const MAX_KEPT: usize = 5 << 20;
const MAX_WHOLE: i32 = 2_500_000;
/// Os milésimos entre duas espreitadelas ao que se passa na janela, enquanto se pinta.
const PEEK: u64 = 12;
const SHOW: u64 = 150;

#[derive(Clone, Copy, PartialEq)]
pub enum Fit {
    Width,
    Page,
    Free,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Focus {
    Pages,
    Number,
    Find,
    Password,
}

/// Uma página já pintada, ou parte dela.
pub struct Sheet {
    pub page: usize,
    pub paper: Paper,
}

/// Um retângulo por cima de uma página, em pontos dela.
pub struct Stain {
    pub page: usize,
    pub area: [f32; 4],
    pub color: u32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Button {
    Chapters,
    Before,
    After,
    Number,
    Smaller,
    Bigger,
    Width,
    Page,
    Find,
}

pub struct View {
    pub window: Window,
    /// O tamanho de cada página em pontos.
    sizes: Vec<(f32, f32)>,
    tops: Vec<i32>,
    /// A largura da maior, e a altura de todas.
    total: (i32, i32),
    pub scale: f32,
    pub fit: Fit,
    scroll: (i32, i32),
    sheets: Vec<Sheet>,
    /// As de antes de se mudar o tamanho, para se ver alguma coisa enquanto não há melhor.
    stale: Vec<(f32, Sheet)>,
    pub stains: Vec<Stain>,
    pub chapters: Vec<Chapter>,
    pub shows_chapters: bool,
    side_scroll: i32,
    pub focus: Focus,
    pub line: Line<'static>,
    /// Quantos se encontraram, e em qual se vai.
    pub count: Option<(usize, usize)>,
    pub is_searching: bool,
    pub status: String,
    pub hint: String,
    /// No meio da janela, quando não há páginas.
    pub notice: String,
    /// O que aconteceu enquanto se pintava.
    pub waiting: VecDeque<Event>,
    pub pointer: Option<(i32, i32)>,
    pub is_old: bool,
    next_peek: u64,
    next_show: u64,
    /// De que lado se pegou na barra, e a que distância do princípio.
    pub grip: Option<(bool, i32)>,
}

fn round(value: f32) -> i32 {
    crate::maths::floor32(value + 0.5) as i32
}

impl View {
    pub fn new(window: Window) -> Self {
        View {
            window,
            sizes: Vec::new(),
            tops: Vec::new(),
            total: (0, 0),
            scale: WHOLE,
            fit: Fit::Width,
            scroll: (0, 0),
            sheets: Vec::new(),
            stale: Vec::new(),
            stains: Vec::new(),
            chapters: Vec::new(),
            shows_chapters: false,
            side_scroll: 0,
            focus: Focus::Pages,
            line: Line::with_text(""),
            count: None,
            is_searching: false,
            status: String::new(),
            hint: String::new(),
            notice: String::new(),
            waiting: VecDeque::new(),
            pointer: None,
            is_old: true,
            next_peek: 0,
            next_show: 0,
            grip: None,
        }
    }

    /// Outras páginas, ou as mesmas mas rodadas.
    pub fn set_pages(&mut self, sizes: Vec<(f32, f32)>) {
        self.sizes = sizes;
        self.sheets.clear();
        self.stale.clear();
        self.arrange();
    }

    pub fn count_pages(&self) -> usize {
        self.sizes.len()
    }

    /// Onde se veem as páginas.
    fn room(&self) -> Area {
        let left = if self.shows_chapters { SIDE } else { 0 };
        (left, BAR, (self.window.width - SCROLL).max(left + 1), self.window.height.max(BAR + 1))
    }

    fn seen(&self) -> (i32, i32) {
        let (left, top, right, low) = self.room();
        (right - left, low - top)
    }

    /// O tamanho de uma página no ecrã.
    pub fn size(&self, page: usize) -> (i32, i32) {
        let (width, height) = self.sizes[page];
        (round(width * self.scale).max(1), round(height * self.scale).max(1))
    }

    /// Volta a contar onde fica cada página.
    fn place(&mut self) {
        self.tops.clear();
        let (mut top, mut widest) = (GAP, 0);
        for page in 0..self.sizes.len() {
            let (width, height) = self.size(page);
            self.tops.push(top);
            top += height + GAP;
            widest = widest.max(width);
        }
        self.total = (widest + 2 * GAP, top);
    }

    /// O tamanho da janela ou da letra mudou: fica à vista o que já lá estava.
    pub fn arrange(&mut self) {
        let page = self.page();
        let (wide, tall) = self.seen();
        if let Some((width, height)) = self.sizes.get(page).copied().filter(|size| size.0 > 0.0 && size.1 > 0.0) {
            let across = (wide - 2 * GAP).max(20) as f32 / width;
            let down = (tall - 2 * GAP).max(20) as f32 / height;
            match self.fit {
                Fit::Width => self.zoom_to(across.min(2.0 * WHOLE)),
                Fit::Page => self.zoom_to(across.min(down)),
                Fit::Free => {}
            }
        }
        self.place();
        self.scroll_by(0, 0);
        self.is_old = true;
    }

    fn zoom_to(&mut self, scale: f32) {
        self.zoom_around(scale, (self.seen().0 / 2, 0));
    }

    /// Muda o tamanho sem que o que está neste ponto da janela saia do sítio.
    fn zoom_around(&mut self, scale: f32, (x, y): (i32, i32)) {
        let scale = scale.clamp(LEAST, MOST);
        if (scale - self.scale).abs() < 1e-4 && !self.tops.is_empty() {
            return;
        }
        let old = self.scale;
        let anchor = self.page_near(self.scroll.1 + y).map(|page| {
            let top = self.tops[page];
            (page, (self.scroll.1 + y - top) as f32 / old, (self.scroll.0 + x) as f32 / self.total.0.max(1) as f32)
        });
        self.stale.clear();
        self.stale.extend(self.sheets.drain(..).map(|sheet| (old, sheet)));
        self.scale = scale;
        self.place();
        if let Some((page, down, across)) = anchor {
            self.scroll = (round(across * self.total.0 as f32) - x, self.tops[page] + round(down * scale) - y);
        }
        self.scroll_by(0, 0);
        self.is_old = true;
    }

    pub fn zoom(&mut self, is_bigger: bool) {
        // Tamanhos redondos, por esta ordem.
        const SIZES: [i32; 18] = [10, 15, 25, 33, 50, 67, 75, 90, 100, 110, 125, 150, 175, 200, 300, 400, 600, 800];
        let now = round(self.scale / WHOLE * 100.0);
        let next = if is_bigger { SIZES.into_iter().find(|size| *size > now) } else { SIZES.into_iter().rev().find(|size| *size < now) };
        if let Some(next) = next {
            self.set_zoom(next as f32 / 100.0 * WHOLE);
        }
    }

    pub fn set_zoom(&mut self, scale: f32) {
        self.fit = Fit::Free;
        let (wide, tall) = self.seen();
        self.zoom_around(scale, (wide / 2, tall / 3));
    }

    pub fn set_fit(&mut self, fit: Fit) {
        self.fit = fit;
        self.arrange();
        if fit == Fit::Page {
            self.go(self.page(), None);
        }
    }

    /// A página que passa por esta altura, ou a que fica logo a seguir.
    fn page_near(&self, y: i32) -> Option<usize> {
        let after = self.tops.partition_point(|top| *top <= y);
        (!self.tops.is_empty()).then(|| after.saturating_sub(1))
    }

    /// A que se está a ver.
    pub fn page(&self) -> usize {
        self.page_near(self.scroll.1 + self.seen().1 / 3).unwrap_or(0)
    }

    /// As que têm alguma parte à vista.
    pub fn visible(&self) -> core::ops::Range<usize> {
        let Some(first) = self.page_near(self.scroll.1) else { return 0..0 };
        let end = self.tops.partition_point(|top| *top < self.scroll.1 + self.seen().1);
        first..end.max(first + 1)
    }

    /// Onde está na janela o canto de uma página.
    pub fn corner(&self, page: usize) -> (i32, i32) {
        let (left, top, ..) = self.room();
        let (wide, _) = self.seen();
        let (width, _) = self.size(page);
        // As que cabem ficam ao meio.
        let x = if self.total.0 <= wide { (wide - width) / 2 } else { (self.total.0 - width) / 2 - self.scroll.0 };
        (left + x, top + self.tops[page] - self.scroll.1)
    }

    pub fn scroll_by(&mut self, x: i32, y: i32) {
        let (wide, tall) = self.seen();
        let next = ((self.scroll.0 + x).clamp(0, (self.total.0 - wide).max(0)), (self.scroll.1 + y).clamp(0, (self.total.1 - tall).max(0)));
        if next != self.scroll {
            self.scroll = next;
            self.is_old = true;
        }
    }

    /// Vai para uma página, e para esta altura nela.
    pub fn go(&mut self, page: usize, down: Option<f32>) {
        let Some(top) = self.tops.get(page).copied() else { return };
        let extra = down.map_or(-GAP, |down| round(down * self.scale) - 40);
        let to = top + extra.max(-GAP);
        self.scroll_by(0, to - self.scroll.1);
    }

    /// Anda o que for preciso para isto ficar à vista.
    pub fn reveal(&mut self, page: usize, area: [f32; 4]) {
        let (wide, tall) = self.seen();
        let (x, y) = self.corner(page);
        let (left, top, ..) = self.room();
        let [from_x, from_y, to_x, to_y] = area.map(|value| round(value * self.scale));
        let (from, to) = (y + from_y - top, y + to_y - top);
        if from < 50 || to > tall - 30 {
            self.scroll_by(0, from - tall / 3);
        }
        if x + from_x < left || x + to_x > left + wide {
            self.scroll_by(x + from_x - left - wide / 3, 0);
        }
    }

    /// A página debaixo deste ponto da janela, e o sítio nela, em pontos dela.
    pub fn page_at(&self, x: i32, y: i32) -> Option<(usize, (f32, f32))> {
        let (left, top, right, low) = self.room();
        if x < left || x >= right || y < top || y >= low {
            return None;
        }
        self.page_nearest(x, y)
    }

    /// Igual, mas serve também um ponto fora das páginas.
    pub fn page_nearest(&self, x: i32, y: i32) -> Option<(usize, (f32, f32))> {
        let page = self.page_near(y - BAR + self.scroll.1)?;
        let (from_x, from_y) = self.corner(page);
        Some((page, ((x - from_x) as f32 / self.scale, (y - from_y) as f32 / self.scale)))
    }

    /// A próxima página que falta pintar, e que parte dela.
    pub fn next_work(&self) -> Option<(usize, Area)> {
        let (left, top, right, low) = self.room();
        let visible = self.visible();
        let (_, tall) = self.seen();
        // A seguir às que se veem, a que vem depois, para já lá estar.
        let more = visible.end..(visible.end + 1).min(self.sizes.len());
        for page in visible.clone().chain(more) {
            let (width, height) = self.size(page);
            let is_whole = width.saturating_mul(height) <= MAX_WHOLE;
            if is_whole {
                if self.sheets.iter().any(|sheet| sheet.page == page) {
                    continue;
                }
                return Some((page, (0, 0, width, height)));
            }
            if !visible.contains(&page) {
                break;
            }
            let (x, y) = self.corner(page);
            let needed = ((left - x).max(0), (top - y).max(0), (right - x).min(width), (low - y).min(height));
            if needed.0 >= needed.2 || needed.1 >= needed.3 || self.sheets.iter().any(|sheet| sheet.page == page && holds(sheet.paper.area, needed)) {
                continue;
            }
            return Some((page, (needed.0, (needed.1 - tall / 2).max(0), needed.2, (needed.3 + tall / 2).min(height))));
        }
        None
    }

    /// Falta pintar alguma coisa das que se veem?
    pub fn is_painting(&self) -> bool {
        self.next_work().is_some_and(|(page, _)| self.visible().contains(&page))
    }

    pub fn keep(&mut self, page: usize, paper: Paper) {
        self.sheets.retain(|sheet| sheet.page != page);
        let mut dots = paper.dots.len() + self.sheets.iter().map(|sheet| sheet.paper.dots.len()).sum::<usize>();
        self.sheets.push(Sheet { page, paper });
        let now = self.page();
        while dots > MAX_KEPT && self.sheets.len() > 2 {
            // Sai a que está mais longe do que se vê.
            let Some(far) = (0..self.sheets.len()).max_by_key(|at| self.sheets[*at].page.abs_diff(now)) else { break };
            dots -= self.sheets.remove(far).paper.dots.len();
        }
        self.stale.retain(|(_, sheet)| sheet.page != page);
        self.is_old = true;
    }

    /// Falta memória: ficam só as que se estão a ver.
    pub fn drop_far(&mut self) -> bool {
        let visible = self.visible();
        let before = self.sheets.len() + self.stale.len();
        self.stale.clear();
        self.sheets.retain(|sheet| visible.contains(&sheet.page));
        self.sheets.len() < before
    }

    /// Chama-se a meio de pintar uma página: mostra o que já está feito, e diz se vale a pena
    /// continuar.
    pub fn go_on(&mut self, page: usize, paper: Option<&Paper>) -> bool {
        let now = system::time();
        if now < self.next_peek {
            return true;
        }
        self.next_peek = now + PEEK;
        while let Some(event) = self.window.wait(0) {
            match event.0 {
                // Nada passa à frente do que já está à espera.
                _ if !self.waiting.is_empty() => self.waiting.push_back(event),
                abi::EVENT_POINT => self.pointer = pointer(event),
                abi::EVENT_LIFT => {}
                abi::EVENT_WHEEL if self.wheel(event.1) => {}
                abi::EVENT_KEY if self.focus == Focus::Pages && self.move_key(event.1 as u32) => {}
                _ => self.waiting.push_back(event),
            }
        }
        if !self.waiting.is_empty() || !self.visible().contains(&page) && self.is_painting() {
            return false;
        }
        if self.is_old || now >= self.next_show && paper.is_some() && self.visible().contains(&page) {
            self.draw(paper.map(|paper| (page, paper)));
        }
        true
    }

    /// A roda do rato: por cima dos capítulos, andam eles.
    pub fn wheel(&mut self, steps: i32) -> bool {
        if self.shows_chapters && self.pointer.is_some_and(|(x, y)| x < SIDE && y >= BAR) {
            let most = (self.chapters.len() as i32 * ROW + 16 - (self.window.height - BAR)).max(0);
            self.side_scroll = (self.side_scroll - steps * STEP).clamp(0, most);
            self.is_old = true;
        } else {
            self.scroll_by(0, -steps * STEP);
        }
        true
    }

    /// As teclas que andam pela folha.
    pub fn move_key(&mut self, key: u32) -> bool {
        let tall = self.seen().1;
        let page = self.page();
        match key {
            abi::KEY_DOWN => self.scroll_by(0, STEP),
            abi::KEY_UP => self.scroll_by(0, -STEP),
            abi::KEY_LEFT if self.total.0 > self.seen().0 => self.scroll_by(-STEP, 0),
            abi::KEY_RIGHT if self.total.0 > self.seen().0 => self.scroll_by(STEP, 0),
            abi::KEY_LEFT => self.go(page.saturating_sub(1), None),
            abi::KEY_RIGHT => self.go(page + 1, None),
            abi::KEY_PAGE_DOWN | 0x20 => self.scroll_by(0, tall - 50),
            abi::KEY_PAGE_UP => self.scroll_by(0, 50 - tall),
            abi::KEY_HOME => self.scroll_by(0, -self.scroll.1),
            abi::KEY_END => self.scroll_by(0, self.total.1),
            _ => return false,
        }
        true
    }

    /// Os puxadores: onde começa e quanto mede o de cima para baixo, e o da esquerda para a
    /// direita.
    fn thumb(&self, is_across: bool) -> Option<(i32, i32)> {
        let ((wide, tall), (left, top, ..)) = (self.seen(), self.room());
        let (view, whole, at, from) = if is_across { (wide, self.total.0, self.scroll.0, left) } else { (tall, self.total.1, self.scroll.1, top) };
        if whole <= view || view < 40 {
            return None;
        }
        let long = (i64::from(view) * i64::from(view) / i64::from(whole)).max(30) as i32;
        Some((from + (i64::from(view - long) * i64::from(at) / i64::from(whole - view)) as i32, long))
    }

    /// Carregou-se numa barra de deslizar?
    pub fn grab(&mut self, x: i32, y: i32) -> bool {
        let (left, top, right, low) = self.room();
        let is_across = if x >= right && y >= top {
            false
        } else if y >= low - 10 && x >= left && self.thumb(true).is_some() {
            true
        } else {
            return false;
        };
        let place = if is_across { x } else { y };
        if let Some((from, long)) = self.thumb(is_across) {
            // Fora do puxador, ele vem ter com o rato.
            let grip = if (from..from + long).contains(&place) { place - from } else { long / 2 };
            self.grip = Some((is_across, grip));
            self.pull(x, y);
        }
        true
    }

    pub fn pull(&mut self, x: i32, y: i32) {
        let Some((is_across, grip)) = self.grip else { return };
        let Some((_, long)) = self.thumb(is_across) else { return };
        let ((wide, tall), (left, top, ..)) = (self.seen(), self.room());
        let (view, whole, at) = if is_across { (wide, self.total.0, x - left) } else { (tall, self.total.1, y - top) };
        let to = (i64::from((at - grip).clamp(0, view - long)) * i64::from(whole - view) / i64::from((view - long).max(1))) as i32;
        if is_across { self.scroll_by(to - self.scroll.0, 0) } else { self.scroll_by(0, to - self.scroll.1) }
    }

    /// Os botões da barra: onde começam, quanto medem e o que dizem.
    fn buttons(&self) -> Vec<(Button, i32, i32, String)> {
        let mut out = Vec::new();
        let mut x = 8;
        let mut add = |button: Button, text: String, wide: i32, more: i32| {
            out.push((button, x, wide, text));
            x += wide + more;
        };
        if !self.chapters.is_empty() {
            add(Button::Chapters, String::from("Capítulos"), 88, 12);
        }
        add(Button::Before, String::from("↑"), 30, 4);
        add(Button::After, String::from("↓"), 30, 8);
        let count = format!("{} de {}", self.page() + 1, self.sizes.len());
        add(Button::Number, count, 104, 12);
        add(Button::Smaller, String::from("-"), 30, 4);
        add(Button::Bigger, String::from("+"), 30, 8);
        add(Button::Width, String::from("Largura"), 72, 4);
        add(Button::Page, String::from("Página"), 64, 12);
        add(Button::Find, String::from("Procurar"), 80, 0);
        out
    }

    pub fn button_at(&self, x: i32, y: i32) -> Option<Button> {
        if self.sizes.is_empty() || !(8..38).contains(&y) {
            return None;
        }
        self.buttons().into_iter().find(|(_, from, wide, _)| (*from..from + wide).contains(&x)).map(|(button, ..)| button)
    }

    /// O capítulo debaixo deste ponto da janela. `None` também se for fora da lista.
    pub fn chapter_at(&self, x: i32, y: i32) -> Option<usize> {
        let at = (y - BAR - 8 + self.side_scroll).div_euclid(ROW);
        (self.is_side(x, y) && at >= 0 && (at as usize) < self.chapters.len()).then_some(at as usize)
    }

    pub fn is_side(&self, x: i32, y: i32) -> bool {
        self.shows_chapters && x < SIDE && y >= BAR
    }

    pub fn draw(&mut self, unfinished: Option<(usize, &Paper)>) {
        let window = &self.window;
        let (left, top, right, low) = self.room();
        window.clip(left, top, right - left, low - top);
        window.fill(left, top, right - left, low - top, DESK);
        for page in self.visible() {
            self.draw_page(page, unfinished.filter(|(other, _)| *other == page).map(|(_, paper)| paper));
        }
        for stain in self.stains.iter().filter(|stain| self.visible().contains(&stain.page)) {
            let (x, y) = self.corner(stain.page);
            let [a, b, c, d] = stain.area.map(|value| round(value * self.scale));
            window.panel((x + a - 1, y + b), (c - a + 2, d - b), (2, 0), 0, stain.color, None);
        }
        if self.sizes.is_empty() {
            self.draw_notice();
        }
        if let Some((from, long)) = self.thumb(true) {
            window.panel((from, low - 9), (long, 6), (3, 0), 0, 0xd0_8b91a7, None);
        }
        window.clip(0, 0, window.width, window.height);
        window.fill(right, top, SCROLL, low - top, DARK);
        if let Some((from, long)) = self.thumb(false) {
            window.rounded(right + 2, from, SCROLL - 4, long, if self.grip.is_some() { DIM } else { 0x4a5068 });
        }
        if self.shows_chapters {
            self.draw_chapters();
        }
        self.draw_bar();
        if self.focus == Focus::Find {
            self.draw_find();
        }
        let text = if self.status.is_empty() { &self.hint } else { &self.status };
        if !text.is_empty() {
            let shown: String = text.chars().take((window.width / 8 - 4).max(0) as usize).collect();
            window.fill(0, low - 26, shown.chars().count() as i32 * 8 + 20, 26, PANEL);
            window.text(10, low - 21, 16, LIGHT, &shown);
        }
        window.show();
        self.is_old = false;
        self.next_show = system::time() + SHOW;
    }

    fn draw_page(&self, page: usize, unfinished: Option<&Paper>) {
        let ((x, y), (width, height)) = (self.corner(page), self.size(page));
        let (left, top, right, low) = self.room();
        let seen = ((left - x).max(0), (top - y).max(0), (right - x).min(width), (low - y).min(height));
        let window = &self.window;
        if seen.0 >= seen.2 || seen.1 >= seen.3 {
            return;
        }
        let ready = self.sheets.iter().find(|sheet| sheet.page == page).map(|sheet| &sheet.paper);
        if ready.is_none_or(|paper| !holds(paper.area, seen)) {
            window.fill(x, y, width, height, 0xffffff);
            match self.stale.iter().find(|(_, sheet)| sheet.page == page) {
                Some((scale, sheet)) if ready.is_none() => return blit_scaled(window, &sheet.paper, (x, y), seen, scale / self.scale),
                _ => {}
            }
        }
        for paper in ready.into_iter().chain(unfinished) {
            blit(window, paper, (x, y), seen);
        }
    }

    fn draw_notice(&self) {
        let window = &self.window;
        let middle = BAR + (window.height - BAR) / 2;
        for (at, line) in self.notice.lines().enumerate() {
            let x = (window.width - line.chars().count() as i32 * 8) / 2;
            window.text(x, middle - 60 + at as i32 * 24, 16, if at == 0 { LIGHT } else { DIM }, line);
        }
        if self.focus == Focus::Password {
            let x = (window.width - 300) / 2;
            window.rounded(x, middle, 300, 34, DARK);
            let hidden: String = self.line.text().chars().map(|_| '•').collect();
            draw_line(window, (x + 12, middle + 9), 34, 16, LIGHT, &hidden, Some(self.line.after_cursor()));
        }
    }

    fn draw_chapters(&self) {
        let window = &self.window;
        let low = window.height;
        window.fill(0, BAR, SIDE, low - BAR, 0x232733);
        window.clip(0, BAR, SIDE - 1, low - BAR);
        // Em qual se vai: o último que começa antes do meio da janela.
        let (page, down) = (self.page(), self.scroll.1 + self.seen().1 / 3);
        let now = self.chapters.iter().rposition(|chapter| {
            chapter.goal.is_some_and(|goal| goal.page < page || goal.page == page && self.tops.get(page).is_some_and(|top| top + round(goal.top.unwrap_or(0.0) * self.scale) <= down))
        });
        for (at, chapter) in self.chapters.iter().enumerate() {
            let y = BAR + 8 + at as i32 * ROW - self.side_scroll;
            if y + ROW < BAR || y > low {
                continue;
            }
            let x = 12 + 14 * chapter.level.min(8) as i32;
            if Some(at) == now {
                window.panel((4, y), (SIDE - 10, ROW), (6, 0), 0, 0x50_7c6cff, None);
            }
            let room = ((SIDE - 12 - x) / 8).max(1) as usize;
            let mut title: String = chapter.title.chars().take(room).collect();
            if chapter.title.chars().count() > room {
                title.pop();
                title.push('…');
            }
            window.styled(x, y + 4, 16, if chapter.goal.is_some() { LIGHT } else { DIM }, chapter.level == 0, &title);
        }
        window.clip(0, 0, window.width, low);
    }

    fn draw_bar(&self) {
        let window = &self.window;
        window.fill(0, 0, window.width, BAR, PANEL);
        if self.sizes.is_empty() {
            return;
        }
        for (button, x, wide, text) in self.buttons() {
            let is_on = match button {
                Button::Chapters => self.shows_chapters,
                Button::Width => self.fit == Fit::Width,
                Button::Page => self.fit == Fit::Page,
                Button::Find => self.focus == Focus::Find,
                _ => false,
            };
            if button == Button::Number {
                window.rounded(x, 8, wide, 30, DARK);
                if self.focus == Focus::Number {
                    draw_line(window, (x + 12, 15), 10, 16, LIGHT, self.line.text(), Some(self.line.after_cursor()));
                    continue;
                }
            } else {
                window.rounded(x, 8, wide, 30, if is_on { ACCENT } else { BUTTON });
            }
            window.text(x + (wide - text.chars().count() as i32 * 8) / 2, 15, 16, LIGHT, &text);
        }
        let is_painting = if self.is_painting() { "a desenhar…  " } else { "" };
        let size = format!("{is_painting}{}%", round(self.scale / WHOLE * 100.0));
        window.text(window.width - 14 - size.chars().count() as i32 * 8, 15, 16, DIM, &size);
    }

    fn draw_find(&self) {
        let window = &self.window;
        const WIDTH: i32 = 420;
        let (x, y) = (window.width - SCROLL - WIDTH - 8, BAR + 8);
        window.rounded(x, y, WIDTH, 36, PANEL);
        window.rounded(x + 6, y + 5, 270, 26, DARK);
        draw_line(window, (x + 14, y + 10), 31, 16, LIGHT, self.line.text(), Some(self.line.after_cursor()));
        let (text, color) = match self.count {
            None => (String::from("Procurar"), DIM),
            Some((0, _)) if self.is_searching => (String::from("a procurar…"), DIM),
            Some((0, _)) => (String::from("não encontrei"), WARNING),
            Some((count, now)) => (format!("{} de {count}{}", now + 1, if self.is_searching { "…" } else { "" }), LIGHT),
        };
        window.text(x + 286, y + 10, 16, color, &text);
    }
}

pub fn pointer((_, x, y): Event) -> Option<(i32, i32)> {
    (x != -1 || y != -1).then_some((x, y))
}

fn holds(outer: Area, inner: Area) -> bool {
    outer.0 <= inner.0 && outer.1 <= inner.1 && outer.2 >= inner.2 && outer.3 >= inner.3
}

/// Mostra a parte `seen` de um papel; `(x, y)` é onde fica o canto da página.
fn blit(window: &Window, paper: &Paper, (x, y): (i32, i32), seen: Area) {
    let area = crate::pdf::ink::meet(paper.area, seen);
    if crate::pdf::ink::is_empty(area) {
        return;
    }
    if (area.0, area.2) == (paper.area.0, paper.area.2) {
        let row = |y: i32| (y - paper.area.1) as usize * paper.width();
        window.pixels(x + area.0, y + area.1, area.2 - area.0, &paper.dots[row(area.1)..row(area.3)]);
        return;
    }
    let mut dots = Vec::new();
    if dots.try_reserve_exact(((area.2 - area.0) * (area.3 - area.1)) as usize).is_ok() {
        (area.1..area.3).for_each(|y| dots.extend_from_slice(paper.row(y, area.0, area.2)));
        window.pixels(x + area.0, y + area.1, area.2 - area.0, &dots);
    }
}

/// Igual, mas com o papel pintado noutro tamanho. É à pressa: só fica assim um instante.
fn blit_scaled(window: &Window, paper: &Paper, (x, y): (i32, i32), seen: Area, by: f32) {
    let mut dots: Vec<u32> = Vec::new();
    if dots.try_reserve_exact(((seen.2 - seen.0) * (seen.3 - seen.1)) as usize).is_err() {
        return;
    }
    for line in seen.1..seen.3 {
        let from = ((line as f32 + 0.5) * by) as i32;
        if from < paper.area.1 || from >= paper.area.3 {
            dots.resize(dots.len() + (seen.2 - seen.0) as usize, 0xffffff);
            continue;
        }
        let row = paper.row(from, paper.area.0, paper.area.2);
        dots.extend((seen.0..seen.2).map(|x| row.get((((x as f32 + 0.5) * by) as i32 - paper.area.0) as usize).copied().unwrap_or(0xffffff)));
    }
    window.pixels(x + seen.0, y + seen.1, seen.2 - seen.0, &dots);
}
