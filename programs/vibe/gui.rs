//! Botões, campos e o resto do que uma app costuma ter. Um programa pede-os outra vez em
//! cada imagem, por ordem, e eles arrumam-se sozinhos de cima para baixo. Aqui só fica o que
//! tem de durar de uma imagem para a seguinte: o que está a ser usado e onde.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::system::{self, Window};

const MARGIN: i32 = 16;
const GAP: i32 = 10;
const HEIGHT: i32 = 34;
const LETTER: i32 = 8;
/// Altura de cada linha de uma lista.
const ITEM: i32 = 26;

const PAPER: u32 = 0x1e212c;
const ACCENT: u32 = 0x7c6cff;
const BUTTON: u32 = 0x363b4e;
const HOLLOW: u32 = 0x14161f;
const TEXT: u32 = 0xe6e8f0;
const DIM: u32 = 0x8b91a7;

/// O rato e o teclado, tal como o programa os vê nesta imagem.
pub struct Hands<'a> {
    pub x: i32,
    pub y: i32,
    pub down: bool,
    pub clicked: bool,
    pub wheel: i64,
    pub keys: &'a mut Vec<String>,
}

#[derive(Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Area {
    fn has(&self, hands: &Hands) -> bool {
        (self.x..self.x + self.w).contains(&hands.x) && (self.y..self.y + self.h).contains(&hands.y)
    }
}

pub struct Gui {
    /// O programa já pintou nesta imagem, e a última cor com que limpou a janela.
    pub touched: bool,
    pub paper: u32,
    /// Já se pôs alguma coisa nesta imagem.
    begun: bool,
    /// Onde vai a seguinte, e quantas faltam na mesma linha das que lá cabem.
    y: i32,
    row: (usize, usize),
    /// O número da próxima. É por ele que se conhecem de uma imagem para a outra.
    next: usize,
    /// As que se podem escolher com Tab: as da imagem anterior e as desta.
    before: Vec<usize>,
    stops: Vec<usize>,
    focus: Option<usize>,
    /// Aquela onde o botão do rato desceu.
    held: Option<usize>,
    /// No campo escolhido, quantas letras há antes do cursor.
    cursor: usize,
    /// Carregou-se em Enter num campo: vale para o botão que vier a seguir.
    submitted: bool,
    /// O primeiro campo desde o último botão: depois de Enter, volta-se a ele.
    form: Option<usize>,
    /// As teclas que têm de esperar pela próxima imagem, porque antes delas veio um Tab ou um
    /// Enter e só então se sabe para onde vão.
    later: Vec<String>,
    /// A primeira linha à vista de cada lista.
    scrolls: Vec<(usize, usize)>,
}

fn is_light(color: u32) -> bool {
    let part = |shift: u32| color >> shift & 255;
    part(16) * 3 + part(8) * 6 + part(0) > 1_280
}

fn width_of(text: &str) -> i32 {
    text.chars().count() as i32 * LETTER
}

/// O texto cortado para caber em tantos pontos.
fn cut(text: &str, room: i32) -> String {
    text.chars().map(|letter| if letter.is_control() { ' ' } else { letter }).take((room / LETTER).max(0) as usize).collect()
}

impl Gui {
    pub const fn new() -> Self {
        Self {
            touched: false,
            paper: PAPER,
            begun: false,
            y: MARGIN,
            row: (0, 0),
            next: 0,
            before: Vec::new(),
            stops: Vec::new(),
            focus: None,
            held: None,
            cursor: 0,
            submitted: false,
            form: None,
            later: Vec::new(),
            scrolls: Vec::new(),
        }
    }

    /// A imagem acabou. O rato vem como o programa o viu nela.
    pub fn new_frame(&mut self, mouse_down: bool, keys: &mut Vec<String>) {
        if self.begun {
            // O que ninguém quis não fica à espera do próximo campo.
            keys.clear();
            keys.append(&mut self.later);
        }
        self.before = core::mem::take(&mut self.stops);
        (self.touched, self.begun, self.next, self.submitted) = (false, false, 0, false);
        (self.y, self.row, self.form) = (MARGIN, (0, 0), None);
        // Quem já não existe não fica com o teclado.
        self.focus = self.focus.filter(|focus| self.before.contains(focus));
        if !mouse_down {
            self.held = None;
        }
    }

    fn ink(&self) -> u32 {
        if is_light(self.paper) { 0x1b1e2a } else { TEXT }
    }

    /// A primeira coisa de cada imagem.
    fn begin(&mut self, window: &Window, hands: &mut Hands) {
        if self.begun {
            return;
        }
        self.begun = true;
        if !self.touched {
            self.paper = PAPER;
            window.fill(0, 0, window.width, window.height, PAPER);
        }
        // O Tab é para andar de umas para as outras.
        if !self.before.is_empty() {
            if hands.keys.first().is_some_and(|key| key == "tab") {
                hands.keys.remove(0);
                let now = self.focus.and_then(|focus| self.before.iter().position(|stop| *stop == focus));
                self.focus = Some(self.before[now.map_or(0, |now| (now + 1) % self.before.len())]);
                self.cursor = usize::MAX;
            }
            if let Some(at) = hands.keys.iter().position(|key| key == "tab") {
                self.later = hands.keys.split_off(at);
            }
        }
        if hands.clicked {
            self.focus = None;
        }
    }

    /// O sítio da próxima coisa, com esta altura. A largura é a que houver.
    fn place(&mut self, window: &Window, hands: &mut Hands, height: i32) -> (usize, Area) {
        self.begin(window, hands);
        let number = self.next;
        self.next += 1;
        let whole = (window.width - 2 * MARGIN).max(40);
        let (count, done) = self.row;
        if count == 0 {
            let area = Area { x: MARGIN, y: self.y, w: whole, h: height };
            self.y += height + GAP;
            return (number, area);
        }
        let width = (whole - GAP * (count as i32 - 1)) / count as i32;
        let area = Area { x: MARGIN + done as i32 * (width + GAP), y: self.y, w: width, h: height };
        self.row.1 += 1;
        if self.row.1 == count {
            self.row = (0, 0);
            self.y += height + GAP;
        }
        (number, area)
    }

    /// As próximas `count` coisas ficam lado a lado.
    pub fn row(&mut self, count: usize) {
        if self.begun && self.row.1 > 0 {
            self.y += HEIGHT + GAP;
        }
        self.row = (count, 0);
    }

    /// Um espaço entre o que está em cima e o que vier a seguir.
    pub fn gap(&mut self, height: i32) {
        self.y += height;
    }

    fn outline(&self, window: &Window, area: Area, number: usize) {
        if self.focus == Some(number) {
            window.rounded(area.x - 2, area.y - 2, area.w + 4, area.h + 4, ACCENT);
        }
    }

    /// Se se acabou de carregar aqui, com o rato ou com o teclado.
    fn pressed(&mut self, area: Area, number: usize, hands: &mut Hands) -> bool {
        self.stops.push(number);
        if hands.clicked && area.has(hands) {
            self.held = Some(number);
        }
        let mouse = self.held == Some(number) && !hands.down && area.has(hands);
        if mouse {
            self.held = None;
        }
        let key = (self.focus == Some(number)).then(|| hands.keys.iter().position(|key| key == "enter" || key == " ")).flatten();
        if let Some(at) = key {
            hands.keys.remove(at);
        }
        mouse || key.is_some()
    }

    pub fn title(&mut self, window: &Window, hands: &mut Hands, text: &str) {
        let (_, area) = self.place(window, hands, 34);
        window.styled(area.x, area.y + 2, 28, self.ink(), true, &cut(text, area.w * 8 / 14));
    }

    /// Um parágrafo, partido onde for preciso.
    pub fn say(&mut self, window: &Window, hands: &mut Hands, text: &str) {
        let room = |width: i32| (width / LETTER).max(1) as usize;
        let whole = room(if self.row.0 > 0 { (window.width - 2 * MARGIN) / self.row.0 as i32 - GAP } else { window.width - 2 * MARGIN });
        let mut lines: Vec<String> = Vec::new();
        for paragraph in text.split('\n') {
            let mut line = String::new();
            for word in paragraph.split(' ') {
                let mut word = word;
                if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > whole {
                    lines.push(core::mem::take(&mut line));
                } else if !line.is_empty() {
                    line.push(' ');
                }
                // Uma palavra que nem sozinha cabe parte-se ao meio.
                while word.chars().count() > whole {
                    let end = word.char_indices().nth(whole).map_or(word.len(), |(at, _)| at);
                    lines.push(word[..end].to_string());
                    word = &word[end..];
                }
                line.push_str(word);
            }
            lines.push(line);
        }
        // Ao lado de um botão só cabe uma linha, à altura do texto dele.
        let beside = self.row.0 > 0;
        if beside {
            lines.truncate(1);
        }
        let height = if beside { HEIGHT } else { lines.len() as i32 * 22 };
        let (_, area) = self.place(window, hands, height);
        let top = area.y + if beside { 9 } else { 3 };
        for (index, line) in lines.iter().enumerate() {
            window.text(area.x, top + index as i32 * 22, 16, self.ink(), line);
        }
    }

    fn draw_button(&self, window: &Window, area: Area, text: &str, down: bool, chosen: bool) {
        let color = match (down, chosen) {
            (true, _) => 0x4a3fb8,
            (_, true) => ACCENT,
            _ => BUTTON,
        };
        window.rounded(area.x, area.y, area.w, area.h, color);
        let shown = cut(text, area.w - 8);
        window.text(area.x + (area.w - width_of(&shown)) / 2, area.y + (area.h - 16) / 2, 16, 0xffffff, &shown);
    }

    pub fn button(&mut self, window: &Window, hands: &mut Hands, text: &str) -> bool {
        let alone = self.row.0 == 0;
        let (number, mut area) = self.place(window, hands, HEIGHT);
        if alone {
            area.w = area.w.min(width_of(text) + 40);
        }
        let pressed = self.press_button(window, hands, number, area, text);
        // Enter num campo é como carregar no botão que lhe segue.
        let form = self.form.take();
        if core::mem::take(&mut self.submitted) {
            (self.focus, self.cursor) = (form, usize::MAX);
            return true;
        }
        pressed
    }

    /// Um botão num sítio certo, para quem prefere arrumar as coisas à mão.
    pub fn button_at(&mut self, window: &Window, hands: &mut Hands, (x, y, w, h): (i32, i32, i32, i32), text: &str) -> bool {
        self.begin(window, hands);
        let number = self.next;
        self.next += 1;
        self.press_button(window, hands, number, Area { x, y, w, h }, text)
    }

    fn press_button(&mut self, window: &Window, hands: &mut Hands, number: usize, area: Area, text: &str) -> bool {
        let pressed = self.pressed(area, number, hands);
        self.outline(window, area, number);
        self.draw_button(window, area, text, self.held == Some(number) && area.has(hands), false);
        pressed
    }

    pub fn check(&mut self, window: &Window, hands: &mut Hands, text: &str, on: bool) -> bool {
        let (number, area) = self.place(window, hands, HEIGHT);
        let on = on != self.pressed(area, number, hands);
        let square = Area { x: area.x, y: area.y + 7, w: 20, h: 20 };
        self.outline(window, square, number);
        window.rounded(square.x, square.y, 20, 20, if on { ACCENT } else { 0x6b7290 });
        if on {
            for offset in 0..2 {
                window.line((square.x + 5, square.y + 9 + offset), (square.x + 8, square.y + 12 + offset), 0xffffff);
                window.line((square.x + 8, square.y + 12 + offset), (square.x + 14, square.y + 6 + offset), 0xffffff);
            }
        } else {
            window.rounded(square.x + 2, square.y + 2, 16, 16, HOLLOW);
        }
        window.text(area.x + 30, area.y + 9, 16, self.ink(), &cut(text, area.w - 30));
        on
    }

    /// Uma barra que se puxa. `shown` é como se escreve o valor; anda aos passos de `step`.
    pub fn slider(&mut self, window: &Window, hands: &mut Hands, text: &str, value: f64, (from, to): (f64, f64), step: f64, shown: impl Fn(f64) -> String) -> f64 {
        let (number, area) = self.place(window, hands, HEIGHT);
        self.stops.push(number);
        if hands.clicked && area.has(hands) {
            (self.held, self.focus) = (Some(number), Some(number));
        }
        let inside = |value: f64| if value > from { if value < to { value } else { to } } else { from };
        let mut value = inside(value);
        let range = (area.w - 16).max(1);
        if self.held == Some(number) {
            value = from + f64::from((hands.x - area.x - 8).clamp(0, range)) / f64::from(range) * (to - from);
        }
        if self.focus == Some(number) {
            hands.keys.retain(|key| {
                match key.as_str() {
                    "left" => value -= step,
                    "right" => value += step,
                    _ => return true,
                }
                false
            });
        }
        let value = inside(value);
        let part = if to > from { (value - from) / (to - from) } else { 0.0 };
        let label = shown(value);
        window.text(area.x, area.y, 16, self.ink(), &cut(text, area.w - width_of(&label) - 10));
        window.text(area.x + area.w - width_of(&label), area.y, 16, DIM, &label);
        let knob = area.x + 8 + (part * f64::from(range)) as i32;
        window.rounded(area.x, area.y + 23, area.w, 6, 0x4a5068);
        window.rounded(area.x, area.y + 23, knob - area.x, 6, ACCENT);
        window.circle(knob, area.y + 26, 8, if self.focus == Some(number) { ACCENT } else { 0xffffff });
        if self.focus == Some(number) {
            window.circle(knob, area.y + 26, 5, 0xffffff);
        }
        value
    }

    /// Um campo de texto. Devolve o que lá ficou, se mudou.
    pub fn field(&mut self, window: &Window, hands: &mut Hands, name: &str, value: &str) -> Option<String> {
        let (number, area) = self.place(window, hands, HEIGHT);
        self.stops.push(number);
        self.form.get_or_insert(number);
        let mut letters: Vec<char> = value.chars().collect();
        let label = if name.is_empty() { String::new() } else { cut(name, area.w / 2) + " " };
        let left = area.x + 10 + width_of(&label);
        let room = ((area.x + area.w - 10 - left) / LETTER).max(1) as usize;
        let mut changed = false;
        if hands.clicked && area.has(hands) {
            self.focus = Some(number);
            let skip = letters.len().saturating_sub(room);
            self.cursor = skip + ((hands.x - left + LETTER / 2) / LETTER).max(0) as usize;
        }
        let active = self.focus == Some(number);
        if active {
            self.cursor = self.cursor.min(letters.len());
            let mut keys = core::mem::take(hands.keys).into_iter();
            while let Some(key) = keys.next() {
                let mut typed = key.chars();
                match (key.as_str(), typed.next(), typed.next()) {
                    ("escape", ..) => {
                        self.focus = None;
                        hands.keys.push(key);
                    }
                    ("enter", ..) => {
                        self.submitted = true;
                        self.later.splice(0..0, keys);
                        break;
                    }
                    ("left", ..) => self.cursor = self.cursor.saturating_sub(1),
                    ("right", ..) => self.cursor = (self.cursor + 1).min(letters.len()),
                    ("home", ..) => self.cursor = 0,
                    ("end", ..) => self.cursor = letters.len(),
                    ("backspace", ..) if self.cursor > 0 => {
                        self.cursor -= 1;
                        letters.remove(self.cursor);
                        changed = true;
                    }
                    ("delete", ..) if self.cursor < letters.len() => {
                        letters.remove(self.cursor);
                        changed = true;
                    }
                    ("ctrl+v", ..) => {
                        for letter in system::clipboard().chars().filter(|letter| !letter.is_control()) {
                            letters.insert(self.cursor, letter);
                            self.cursor += 1;
                        }
                        changed = true;
                    }
                    (_, Some(letter), None) => {
                        letters.insert(self.cursor, letter);
                        self.cursor += 1;
                        changed = true;
                    }
                    ("backspace" | "delete", ..) => {}
                    // O resto é para o programa.
                    _ => hands.keys.push(key),
                }
            }
        }
        self.outline(window, area, number);
        window.rounded(area.x, area.y, area.w, area.h, HOLLOW);
        window.text(area.x + 10, area.y + 9, 16, DIM, &label);
        // Se não couber, vê-se o fim, ou a parte à volta do cursor.
        let skip = if active { self.cursor.saturating_sub(room).max(letters.len().saturating_sub(room).min(self.cursor)) } else { letters.len().saturating_sub(room) };
        let shown: String = letters[skip..].iter().take(room).collect();
        window.text(left, area.y + 9, 16, TEXT, &shown);
        if active {
            window.fill(left - 1 + (self.cursor - skip) as i32 * LETTER, area.y + 8, 2, 18, ACCENT);
        }
        changed.then(|| letters.into_iter().collect())
    }

    /// Uma de várias opções, lado a lado se couberem.
    pub fn choose(&mut self, window: &Window, hands: &mut Hands, options: &[&str], chosen: i64) -> i64 {
        let count = options.len().max(1) as i32;
        let widest = options.iter().map(|option| width_of(option)).max().unwrap_or(0) + 20;
        let whole = if self.row.0 > 0 { (window.width - 2 * MARGIN) / self.row.0 as i32 - GAP } else { window.width - 2 * MARGIN };
        if widest * count > whole {
            return self.list(window, hands, options, chosen, count.min(6) as usize);
        }
        let (number, area) = self.place(window, hands, HEIGHT);
        let each = area.w / count;
        let mut chosen = chosen;
        self.stops.push(number);
        if hands.clicked && area.has(hands) {
            chosen = i64::from(((hands.x - area.x) / each).min(count - 1));
        }
        self.arrows(hands, number, ("left", "right"), options.len(), &mut chosen);
        self.outline(window, area, number);
        window.rounded(area.x, area.y, area.w, area.h, BUTTON);
        for (index, option) in options.iter().enumerate() {
            let part = Area { x: area.x + index as i32 * each, w: each, ..area };
            self.draw_button(window, part, option, false, index as i64 == chosen);
        }
        chosen
    }

    fn arrows(&self, hands: &mut Hands, number: usize, (back, forward): (&str, &str), count: usize, chosen: &mut i64) {
        if self.focus != Some(number) || count == 0 {
            return;
        }
        hands.keys.retain(|key| {
            let by = if key == back { -1 } else if key == forward { 1 } else { return true };
            *chosen = (*chosen + by).clamp(0, count as i64 - 1);
            false
        });
    }

    /// Uma lista de que se veem `rows` linhas. Devolve o lugar da escolhida, ou o que recebeu.
    pub fn list(&mut self, window: &Window, hands: &mut Hands, items: &[&str], chosen: i64, rows: usize) -> i64 {
        let rows = rows.clamp(1, 100);
        let (number, area) = self.place(window, hands, rows as i32 * ITEM + 8);
        let mut chosen = chosen;
        self.stops.push(number);
        let place = match self.scrolls.iter().position(|(other, _)| *other == number) {
            Some(place) => place,
            None => {
                self.scrolls.push((number, 0));
                self.scrolls.len() - 1
            }
        };
        let last = items.len().saturating_sub(rows);
        let mut top = self.scrolls[place].1.min(last);
        if area.has(hands) && hands.wheel != 0 {
            top = top.saturating_add_signed(-hands.wheel as isize * 2).min(last);
        }
        if hands.clicked && area.has(hands) {
            self.focus = Some(number);
            let row = top + ((hands.y - area.y - 4) / ITEM).clamp(0, rows as i32 - 1) as usize;
            if row < items.len() {
                chosen = row as i64;
            }
        }
        let before = chosen;
        self.arrows(hands, number, ("up", "down"), items.len(), &mut chosen);
        if let Ok(row) = usize::try_from(chosen).map(|row| row.min(items.len())) {
            if chosen != before {
                top = top.clamp((row + 1).saturating_sub(rows), row);
            }
        }
        self.scrolls[place].1 = top;
        self.outline(window, area, number);
        window.rounded(area.x, area.y, area.w, area.h, HOLLOW);
        for (index, item) in items.iter().enumerate().skip(top).take(rows) {
            let y = area.y + 4 + (index - top) as i32 * ITEM;
            if index as i64 == chosen {
                window.rounded(area.x + 4, y, area.w - 8, ITEM, 0x4a4680);
            }
            window.text(area.x + 12, y + 5, 16, TEXT, &cut(item, area.w - 32));
        }
        if last > 0 {
            let track = area.h - 8;
            let height = (track * rows as i32 / items.len() as i32).max(16);
            let y = (track - height) * top as i32 / last as i32;
            window.rounded(area.x + area.w - 8, area.y + 4 + y, 4, height, 0x555b72);
        }
        chosen
    }
}
