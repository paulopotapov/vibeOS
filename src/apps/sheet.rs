//! A folha de cálculo em janela.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::field::{Answer, Field};
use super::{draw_status, draw_toolbar, store, take_path, toolbar_hit, Clicks, STATUS, TOOLBAR};
use crate::canvas::{Canvas, Color, Glyphs, Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::fs::{self, Node};
use crate::keys::Key;
use crate::line::{Change, Line};
use crate::sheet::{self, corners, Place, Sheet, Value, COLUMNS, ROWS};
use crate::{clipboard, files};

const BUTTONS: [&str; 7] = ["Novo", "Guardar", "Guardar como", "Desfazer", "Refazer", "Ordenar", "Gráfico"];
const LETTER: i32 = 8;
/// A faixa com o que está escrito na célula, por baixo dos botões.
const BAR: i32 = 30;
const HEADER: i32 = 22;
const ROW: i32 = 24;
const GUTTER: i32 = 48;
const CHART: i32 = 190;
/// Letras que cabem numa coluna.
const NARROW: usize = 9;
const WIDE: usize = 28;
/// Espaço para o resultado de uma conta, que pode ter muitas casas decimais.
const RESULT: usize = 12;
const LINES: Color = 0x2a2e3b;
const SELECTED: Color = 0x3f3a78;
const BARS: [Color; 2] = [0x7c6cff, 0x5a4dd0];

struct State {
    sheet: Sheet,
    path: Option<String>,
    /// Como estava o ficheiro quando se leu ou guardou.
    known: Option<Node>,
    cursor: Place,
    /// O outro canto do que está selecionado.
    anchor: Place,
    top: usize,
    left: usize,
    /// Largura de cada coluna usada, em letras.
    widths: Vec<usize>,
    editing: Option<Line<'static>>,
    /// Na conta que se está a escrever, a célula em que se carregou e quantas letras ocupa.
    picked: Option<(Place, usize)>,
    asking: Option<Field>,
    message: Option<(String, bool)>,
    /// O que se copiou daqui e de onde, para as contas se acertarem ao colar.
    copied: Option<(String, Place)>,
    chart: bool,
    /// Já se avisou que se ia perder algo; à segunda faz-se mesmo.
    warned: bool,
    closing: bool,
}

pub fn draw_icon(canvas: &mut Canvas, area: Rect) {
    let paper = Rect::new(area.x + 9, area.y + 11, area.w - 18, area.h - 22);
    canvas.rounded(paper, 4, 0xffffff, 255);
    canvas.fill(Rect::new(paper.x, paper.y + 7, paper.w, 1), 0x2c8a3a);
    canvas.fill(Rect::new(paper.x, paper.y + 16, paper.w, 1), 0x9fd6a4);
    for x in [10, 20] {
        canvas.fill(Rect::new(paper.x + x, paper.y + 1, 1, paper.h - 2), 0x9fd6a4);
    }
}

fn sheet_error(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::Error(error)) => Some(error),
        _ => None,
    }
}

impl State {
    fn new(path: Option<String>) -> Self {
        let mut state = Self {
            sheet: Sheet::new(),
            path: None,
            known: None,
            cursor: (0, 0),
            anchor: (0, 0),
            top: 0,
            left: 0,
            widths: Vec::new(),
            editing: None,
            picked: None,
            asking: None,
            message: None,
            copied: None,
            chart: false,
            warned: false,
            closing: false,
        };
        if let Some(path) = path {
            match files::with(|fs| Ok((fs.read(&path)?, fs.stat(&path)?))).map(|(data, node)| (String::from_utf8(data), node)) {
                Ok((Ok(text), node)) => {
                    state.sheet = Sheet::read(&text);
                    (state.path, state.known) = (Some(path), Some(node));
                }
                Ok((Err(_), _)) => state.complain("Este ficheiro não é texto."),
                Err(error) => state.complain(files::explain(error)),
            }
        }
        state.measure();
        state
    }

    fn complain(&mut self, text: &str) {
        self.message = Some((text.to_string(), true));
    }

    fn say(&mut self, text: &str) {
        self.message = Some((text.to_string(), false));
    }

    fn title(&self) -> String {
        let name = self.path.as_deref().unwrap_or("sem nome");
        alloc::format!("Folha · {name}{}", if self.sheet.is_changed() { " •" } else { "" })
    }

    /// Cada coluna fica com o tamanho do que tem dentro.
    fn measure(&mut self) {
        let (rows, columns) = self.sheet.size();
        self.widths = alloc::vec![NARROW; columns];
        if rows == 0 {
            return;
        }
        for place in self.sheet.inside((0, 0), (rows - 1, columns - 1)) {
            let len = self.sheet.shown(place, RESULT).chars().count();
            self.widths[place.1] = self.widths[place.1].max(len.min(WIDE));
        }
    }

    fn letters(&self, column: usize) -> usize {
        self.widths.get(column).copied().unwrap_or(NARROW)
    }

    fn width(&self, column: usize) -> i32 {
        self.letters(column) as i32 * LETTER + 16
    }

    /// A parte da janela com as células.
    fn grid(&self, bounds: Rect) -> Rect {
        let top = TOOLBAR + BAR + HEADER;
        let chart = if self.chart { CHART } else { 0 };
        Rect::new(GUTTER, top, bounds.w - GUTTER, (bounds.h - STATUS - top - chart).max(ROW))
    }

    fn rows(&self, bounds: Rect) -> usize {
        (self.grid(bounds).h / ROW).max(1) as usize
    }

    /// As colunas à vista, com a posição de cada uma.
    fn columns(&self, bounds: Rect) -> Vec<(usize, i32)> {
        let mut x = GUTTER;
        let mut columns = Vec::new();
        for column in self.left..COLUMNS {
            if x >= bounds.w {
                break;
            }
            columns.push((column, x));
            x += self.width(column);
        }
        columns
    }

    /// Anda com a folha até se ver o cursor.
    fn follow(&mut self, bounds: Rect) {
        let rows = self.rows(bounds);
        self.top = self.top.clamp((self.cursor.0 + 1).saturating_sub(rows), self.cursor.0);
        self.left = self.left.min(self.cursor.1);
        while self.left < self.cursor.1 && (self.left..=self.cursor.1).map(|column| self.width(column)).sum::<i32>() > bounds.w - GUTTER {
            self.left += 1;
        }
    }

    fn place(&self, bounds: Rect, x: i32, y: i32) -> Place {
        let grid = self.grid(bounds);
        let row = self.top as i32 + (y - grid.y).div_euclid(ROW);
        let column = self.columns(bounds).iter().rev().find(|(_, left)| *left <= x).map_or(self.left.saturating_sub(1), |(column, _)| *column);
        (row.clamp(0, ROWS as i32 - 1) as usize, column)
    }

    fn go_to(&mut self, place: Place, extend: bool) {
        self.cursor = (place.0.min(ROWS - 1), place.1.min(COLUMNS - 1));
        if !extend {
            self.anchor = self.cursor;
        }
    }

    fn step(&mut self, rows: isize, columns: isize, extend: bool) {
        let (row, column) = self.cursor;
        self.go_to((row.saturating_add_signed(rows), column.saturating_add_signed(columns)), extend);
    }

    fn change(&mut self, action: impl FnOnce(&mut Sheet)) {
        action(&mut self.sheet);
        self.measure();
        self.message = None;
    }

    /// Acaba de escrever e guarda na célula.
    fn commit(&mut self) {
        self.picked = None;
        if let Some(line) = self.editing.take() {
            let place = self.cursor;
            self.change(|sheet| sheet.change(alloc::vec![(place, line.finish())]));
        }
    }

    fn clear(&mut self) {
        let empty = self.sheet.inside(self.cursor, self.anchor).map(|place| (place, String::new())).collect();
        self.change(|sheet| sheet.change(empty));
    }

    fn copy(&mut self) {
        let text = self.sheet.copy(self.cursor, self.anchor);
        self.copied = Some((text.clone(), corners(self.cursor, self.anchor).0));
        *clipboard::open() = text;
    }

    fn paste(&mut self) {
        let text = clipboard::get();
        if text.is_empty() {
            return;
        }
        let from = self.copied.as_ref().filter(|(copied, _)| *copied == text).map(|(_, from)| *from);
        let at = corners(self.cursor, self.anchor).0;
        self.anchor = self.sheet.paste(at, &text, from);
        self.cursor = at;
        self.change(|_| {});
    }

    fn undo(&mut self, back: bool) {
        match if back { self.sheet.undo() } else { self.sheet.redo() } {
            Some(place) => {
                self.go_to(place, false);
                self.change(|_| {});
            }
            None => self.say(if back { "Não há mais nada para desfazer." } else { "Não há nada para refazer." }),
        }
    }

    fn sort(&mut self) {
        let (from, to) = corners(self.cursor, self.anchor);
        if from.0 == to.0 {
            return self.say("Seleciona as linhas a ordenar. A coluna onde o cursor está é a que manda.");
        }
        let by = self.cursor.1;
        self.change(|sheet| sheet.sort(from, to, by));
        self.say(&alloc::format!("Ordenei pela coluna {}.", sheet::column_name(by)));
    }

    fn save(&mut self) {
        let Some(path) = self.path.clone() else {
            self.asking = Some(Field::new("Guardar como", "/folha.csv"));
            return;
        };
        let sure = core::mem::take(&mut self.warned);
        match store(&path, self.sheet.write().as_bytes(), self.known, sure) {
            Ok(Some(node)) => {
                self.known = Some(node);
                self.sheet.saved();
                self.say("Guardado.");
            }
            Ok(None) => {
                self.warned = true;
                let what = if self.known.is_some() { "O ficheiro mudou entretanto." } else { "Já existe um ficheiro com esse nome." };
                self.complain(&alloc::format!("{what} Ctrl+S outra vez grava por cima."));
            }
            Err(error) => self.complain(files::explain(error)),
        }
    }

    fn button(&mut self, label: &str) {
        self.commit();
        self.asking = None;
        match label {
            "Novo" if self.sheet.is_changed() && !self.warned => {
                self.warned = true;
                return self.complain("Há coisas por guardar. Novo outra vez deita-as fora.");
            }
            "Novo" => *self = Self::new(None),
            "Guardar" => return self.save(),
            "Guardar como" => self.asking = Some(Field::new("Guardar como", self.path.as_deref().unwrap_or("/folha.csv"))),
            "Desfazer" => self.undo(true),
            "Refazer" => self.undo(false),
            "Ordenar" => self.sort(),
            "Gráfico" => self.chart = !self.chart,
            _ => {}
        }
        self.warned = false;
    }

    fn key(&mut self, key: Key, shift: bool, rows: usize) {
        if let Some(mut field) = self.asking.take() {
            match field.press(key) {
                Answer::Waiting => self.asking = Some(field),
                Answer::Done(name) if !name.trim().is_empty() => {
                    let mut path = fs::clean(name.trim());
                    if !fs::split(&path).last().is_some_and(|name| name.contains('.')) {
                        path.push_str(".csv");
                    }
                    if self.path.as_ref() != Some(&path) {
                        (self.path, self.known) = (Some(path), None);
                    }
                    self.save();
                }
                _ => {}
            }
            return;
        }
        if key == Key::Ctrl('s') {
            self.commit();
            return self.save();
        }
        self.warned = false;
        if self.editing.is_some() {
            return self.write(key, shift);
        }
        let page = rows as isize;
        match key {
            Key::Up => self.step(-1, 0, shift),
            Key::Down => self.step(1, 0, shift),
            Key::Left => self.step(0, -1, shift),
            Key::Right => self.step(0, 1, shift),
            Key::Tab => self.step(0, if shift { -1 } else { 1 }, false),
            Key::PageUp => self.step(-page, 0, shift),
            Key::PageDown => self.step(page, 0, shift),
            Key::Home => self.go_to((self.cursor.0, 0), shift),
            Key::End => self.go_to((self.cursor.0, self.sheet.size().1.saturating_sub(1)), shift),
            Key::Enter => self.edit(None),
            Key::Delete | Key::Backspace => self.clear(),
            Key::Ctrl('a') => {
                let (rows, columns) = self.sheet.size();
                (self.anchor, self.cursor) = ((0, 0), (rows.max(1) - 1, columns.max(1) - 1));
            }
            Key::Ctrl('c') => self.copy(),
            Key::Ctrl('x') => {
                self.copy();
                self.clear();
            }
            Key::Ctrl('v') => self.paste(),
            Key::Ctrl('z') => self.undo(true),
            Key::Ctrl('y') => self.undo(false),
            Key::Ctrl('d') => {
                let (from, to) = (self.cursor, self.anchor);
                self.change(|sheet| sheet.fill_down(from, to));
            }
            Key::Escape => self.anchor = self.cursor,
            Key::Char(letter) => self.edit(Some(letter)),
            _ => {}
        }
    }

    /// Começa a escrever na célula: do zero com uma letra, ou no que já lá está.
    fn edit(&mut self, letter: Option<char>) {
        self.message = None;
        self.anchor = self.cursor;
        let text = letter.map_or_else(|| self.sheet.text(self.cursor).to_string(), |letter| letter.to_string());
        self.editing = Some(Line::with_text(&text));
    }

    fn write(&mut self, key: Key, shift: bool) {
        let Some(line) = &mut self.editing else { return };
        let (rows, columns) = match key {
            Key::Up => (-1, 0),
            Key::Down | Key::Enter => (1, 0),
            Key::Tab => (0, if shift { -1 } else { 1 }),
            Key::Escape => {
                (self.editing, self.picked) = (None, None);
                return;
            }
            Key::Ctrl('v') => {
                clipboard::get().chars().filter(|letter| !letter.is_control()).for_each(|letter| drop(line.press(Key::Char(letter))));
                return;
            }
            key => {
                self.picked = None;
                if line.press(key) == Change::Cancel {
                    self.editing = None;
                }
                return;
            }
        };
        self.commit();
        self.step(rows, columns, false);
    }

    /// Carregar numa célula a meio de uma conta escreve o nome dela. Falso se não fizer
    /// sentido ali.
    fn pick(&mut self, place: Place, dragging: bool) -> bool {
        let Some(line) = &mut self.editing else { return false };
        let start = match self.picked {
            Some((start, len)) => {
                (0..len).for_each(|_| drop(line.press(Key::Backspace)));
                if dragging { start } else { place }
            }
            None => {
                let before = &line.text()[..line.text().char_indices().rev().nth(line.after_cursor()).map_or(0, |(at, last)| at + last.len_utf8())];
                let fits = before.starts_with('=') && before.trim_end().ends_with(['=', '(', ';', '+', '-', '*', '/', '^', '%', '<', '>', ':']);
                if dragging || !fits {
                    return false;
                }
                place
            }
        };
        let (from, to) = corners(start, place);
        let name = if from == to { sheet::name(from) } else { alloc::format!("{}:{}", sheet::name(from), sheet::name(to)) };
        name.chars().for_each(|letter| drop(line.press(Key::Char(letter))));
        self.picked = Some((start, name.len()));
        true
    }

    fn press(&mut self, bounds: Rect, x: i32, y: i32, double: bool) {
        let grid = self.grid(bounds);
        let (rows, columns) = self.sheet.size();
        if y < TOOLBAR + BAR {
            if self.editing.is_none() {
                self.edit(None);
            }
        } else if y >= grid.y + grid.h {
        } else if y < grid.y {
            // O nome de uma coluna seleciona-a toda, e o de uma linha também.
            self.commit();
            let column = self.place(bounds, x, grid.y).1;
            (self.anchor, self.cursor) = ((rows.max(1) - 1, column), (0, column));
        } else if x < GUTTER {
            self.commit();
            let row = self.place(bounds, GUTTER, y).0;
            (self.anchor, self.cursor) = ((row, columns.max(1) - 1), (row, 0));
        } else {
            let place = self.place(bounds, x, y);
            if self.pick(place, false) {
                return;
            }
            self.commit();
            self.go_to(place, false);
            if double {
                self.edit(None);
            }
        }
    }

    fn drag(&mut self, bounds: Rect, x: i32, y: i32) {
        let grid = self.grid(bounds);
        if !grid.contains(x, y) {
            return;
        }
        let place = self.place(bounds, x, y);
        if self.editing.is_none() {
            self.go_to(place, true);
        } else {
            self.pick(place, true);
        }
    }

    /// O que diz a faixa do fundo quando não há avisos.
    fn summary(&self) -> String {
        if let Some(error) = sheet_error(self.sheet.value(self.cursor)).filter(|_| self.editing.is_none()) {
            return error.to_string();
        }
        match self.sheet.total(self.cursor, self.anchor) {
            _ if self.cursor == self.anchor => "Escreve =soma(A1:A9) para fazer contas. Enter muda a célula.".to_string(),
            (0, _) => "Não há números aqui.".to_string(),
            (count, total) => {
                let mean = crate::calc::Number::Real(total.real() / count as f64);
                alloc::format!("{count} números   soma {}   média {}", sheet::show(total, 20), sheet::show(mean, RESULT))
            }
        }
    }

    fn draw(&mut self, window: &mut Window) {
        window.set_title(&self.title());
        let bounds = window.canvas.bounds();
        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(bounds, theme::PAPER);
            self.draw_cells(canvas, &mut glyphs);
            self.draw_bar(canvas, &mut glyphs);
            if self.chart {
                let area = Rect::new(0, bounds.h - STATUS - CHART, bounds.w, CHART);
                draw_chart(canvas, &mut glyphs, area, &self.sheet.series(self.cursor, self.anchor, self.cursor.1));
            }
            draw_toolbar(canvas, &mut glyphs, &BUTTONS);
            let bad = sheet_error(self.sheet.value(self.cursor)).is_some();
            match (&self.asking, &self.message) {
                (Some(field), _) => field.draw(canvas, &mut glyphs),
                (None, Some((text, bad))) => draw_status(canvas, &mut glyphs, text, "", if *bad { theme::WARNING } else { theme::GOOD }),
                (None, None) => draw_status(canvas, &mut glyphs, &self.summary(), "", if bad { theme::WARNING } else { theme::DIM }),
            }
        }
        window.show();
    }

    fn draw_cells(&self, canvas: &mut Canvas, glyphs: &mut Glyphs) {
        let bounds = canvas.bounds();
        let grid = self.grid(bounds);
        let (from, to) = corners(self.cursor, self.anchor);
        let columns = self.columns(bounds);
        let rows = self.top..(self.top + (grid.h + ROW - 1) as usize / ROW as usize).min(ROWS);
        let y = |row: usize| grid.y + (row - self.top) as i32 * ROW;
        for &(column, x) in &columns {
            let width = self.width(column);
            for row in rows.clone() {
                let area = Rect::new(x, y(row), width, ROW);
                let selected = (from.0..=to.0).contains(&row) && (from.1..=to.1).contains(&column);
                if selected && (row, column) != self.cursor {
                    canvas.fill(area, SELECTED);
                }
                canvas.fill(Rect::new(area.right() - 1, area.y, 1, ROW), LINES);
                canvas.fill(Rect::new(x, area.bottom() - 1, width, 1), LINES);
                if let Some(line) = self.editing.as_ref().filter(|_| (row, column) == self.cursor) {
                    // Do que se está a escrever vê-se sempre o fim.
                    let skip = line.text().chars().count().saturating_sub(self.letters(column));
                    let text: String = line.text().chars().skip(skip).collect();
                    canvas.text(glyphs, x + 8, area.y + 4, &text, Style::new(16, theme::DIM));
                    continue;
                }
                let color = match self.sheet.value((row, column)) {
                    None => continue,
                    Some(Value::Error(_)) => theme::BAD,
                    Some(_) => theme::TEXT,
                };
                let style = Style::new(16, color);
                let text: String = self.sheet.shown((row, column), self.letters(column)).chars().take(self.letters(column)).collect();
                // O texto encosta-se à esquerda e os números à direita.
                let left = if matches!(self.sheet.value((row, column)), Some(Value::Number(_))) { width - 8 - style.width(&text) } else { 8 };
                canvas.text(glyphs, x + left, area.y + 4, &text, style);
            }
        }
        let cursor = columns.iter().find(|(column, _)| *column == self.cursor.1).filter(|_| rows.contains(&self.cursor.0));
        if let Some(&(column, x)) = cursor {
            let area = Rect::new(x - 1, y(self.cursor.0) - 1, self.width(column) + 1, ROW + 1);
            for edge in [Rect { h: 2, ..area }, Rect { w: 2, ..area }, Rect { y: area.bottom() - 2, h: 2, ..area }, Rect { x: area.right() - 2, w: 2, ..area }] {
                canvas.fill(edge, 0xa99cff);
            }
        }
        // Os nomes das linhas e das colunas, por cima do que tiver ficado de fora.
        let head = Rect::new(0, grid.y - HEADER, bounds.w, HEADER);
        canvas.fill(head, theme::PANEL);
        canvas.fill(Rect::new(0, grid.y, GUTTER, grid.h), theme::PANEL);
        let ink = |active: bool| Style::new(16, if active { theme::TEXT } else { theme::DIM });
        for &(column, x) in &columns {
            canvas.centered(glyphs, Rect::new(x, head.y, self.width(column), HEADER), &sheet::column_name(column), ink((from.1..=to.1).contains(&column)));
        }
        canvas.fill(Rect::new(0, head.y, GUTTER, HEADER), theme::PANEL);
        for row in rows {
            canvas.centered(glyphs, Rect::new(0, y(row), GUTTER, ROW), &(row + 1).to_string(), ink((from.0..=to.0).contains(&row)));
        }
    }

    /// A célula onde se está e o que lá está mesmo escrito.
    fn draw_bar(&self, canvas: &mut Canvas, glyphs: &mut Glyphs) {
        let bounds = canvas.bounds();
        canvas.fill(Rect::new(0, TOOLBAR, bounds.w, BAR), theme::PANEL);
        let style = Style::new(16, theme::TEXT);
        canvas.centered(glyphs, Rect::new(0, TOOLBAR - 2, GUTTER, BAR - 4), &sheet::name(self.cursor), style.bold());
        let field = Rect::new(GUTTER, TOOLBAR, bounds.w - GUTTER - 10, BAR - 6);
        canvas.rounded(field, 6, theme::PAPER, 255);
        let room = ((field.w - 20) / LETTER).max(1) as usize;
        let text = self.editing.as_ref().map_or_else(|| self.sheet.text(self.cursor), Line::text);
        let cursor = self.editing.as_ref().map(|line| text.chars().count() - line.after_cursor());
        let skip = cursor.unwrap_or(0).saturating_sub(room);
        let shown: String = text.chars().skip(skip).take(room).collect();
        canvas.text(glyphs, field.x + 8, field.y + 4, &shown, style);
        if let Some(cursor) = cursor {
            canvas.fill(Rect::new(field.x + 7 + (cursor - skip) as i32 * LETTER, field.y + 4, 2, 16), theme::ACCENT);
        }
    }
}

fn draw_chart(canvas: &mut Canvas, glyphs: &mut Glyphs, area: Rect, series: &[(String, f64)]) {
    canvas.fill(area, theme::WINDOW);
    canvas.fill(Rect { h: 1, ..area }, 0x3d4359);
    let style = Style::new(16, theme::DIM);
    if series.is_empty() {
        return canvas.centered(glyphs, area, "Seleciona as células com os números que queres ver.", style);
    }
    let shown = series.len().min((area.w as usize - 24) / 6);
    let series = &series[..shown];
    // O zero está sempre no gráfico, senão as barras enganavam.
    let most = series.iter().fold(0.0, |most: f64, (_, value)| most.max(*value));
    let least = series.iter().fold(0.0, |least: f64, (_, value)| least.min(*value));
    let span = if most > least { most - least } else { 1.0 };
    let step = ((area.w - 24) / shown as i32).min(120);
    let (top, height) = (area.y + 26, area.h - 26 - 24);
    let level = |value: f64| top + ((most - value) / span * f64::from(height)) as i32;
    let start = area.x + (area.w - step * shown as i32) / 2;
    canvas.fill(Rect::new(area.x + 12, level(0.0), area.w - 24, 1), 0x555b72);
    for (index, (label, value)) in series.iter().enumerate() {
        let x = start + index as i32 * step;
        let (from, to) = (level(value.max(0.0)), level(value.min(0.0)));
        let bar = Rect::new(x + (step / 8).max(1), from, step - 2 * (step / 8).max(1), (to - from).max(2));
        canvas.rounded_gradient(bar, 3.min(bar.h / 2), BARS[0], BARS[1]);
        // Só se escreve o que cabe.
        let room = (step / LETTER) as usize;
        let value = sheet::show(crate::calc::Number::Real(*value), room.max(1));
        if room >= 3 && !value.starts_with('#') {
            canvas.centered(glyphs, Rect::new(x, from - 20, step, 18), &value, Style::new(16, theme::TEXT));
        }
        let label: String = label.chars().take(room.saturating_sub(1)).collect();
        if room >= 3 {
            canvas.centered(glyphs, Rect::new(x, area.bottom() - 22, step, 20), &label, style);
        }
    }
}

pub extern "C" fn run(argument: usize) {
    let mut state = State::new(take_path(argument));
    let Some(mut window) = Window::open(&state.title(), 800, 560) else { return };
    let mut clicks = Clicks::default();
    loop {
        state.draw(&mut window);
        let bounds = window.canvas.bounds();
        match window.wait(None) {
            Some(Event::Close) => {
                state.commit();
                if !state.sheet.is_changed() || state.closing {
                    return;
                }
                window.stay_open();
                state.closing = true;
                state.complain("Há coisas por guardar. Ctrl+S guarda; fechar outra vez deita-as fora.");
                continue;
            }
            Some(Event::Key(key, shift)) => {
                state.key(key, shift, state.rows(bounds));
                state.follow(bounds);
            }
            Some(Event::Menu(x, y)) => window.menu(x, y, &desktop::TEXT_MENU),
            Some(Event::Press(x, y)) if y < TOOLBAR => {
                if let Some(label) = toolbar_hit(&BUTTONS, x, y) {
                    state.button(label);
                    state.follow(bounds);
                }
            }
            Some(Event::Press(x, y)) if y < bounds.h - STATUS => {
                let double = clicks.is_double(x, y);
                state.press(bounds, x, y, double);
            }
            Some(Event::Drag(x, y)) => state.drag(bounds, x, y),
            Some(Event::Wheel(steps)) => {
                let most = state.sheet.size().0.max(state.rows(bounds));
                state.top = state.top.saturating_add_signed(steps as isize * -3).min(most);
            }
            Some(Event::Resized) => {
                state.follow(window.canvas.bounds());
                continue;
            }
            _ => {}
        }
        state.closing = false;
    }
}
