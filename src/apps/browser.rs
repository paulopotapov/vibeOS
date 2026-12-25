//! Os ficheiros do disco, e as versões guardadas para onde se pode voltar.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::editor::draw_scroll_bar;
use super::field::{Answer, Field};
use super::{draw_status, draw_toolbar, open_file, toolbar_hit, Clicks, STATUS, TOOLBAR};
use crate::calendar::Date;
use crate::canvas::{Canvas, Glyphs, Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::files;
use crate::fs::{self, Entry, Error, Kind, Version};
use crate::keys::Key;

const BUTTONS: [&str; 6] = ["↑", "Nova pasta", "Novo ficheiro", "Mudar nome", "Apagar", "Versões"];
const VERSION_BUTTONS: [&str; 3] = ["Ficheiros", "Guardar agora", "Voltar a esta"];
const ROW: i32 = 28;

enum Asking {
    NewDirectory,
    NewFile,
    Rename(String),
    SaveVersion,
}

struct State {
    directory: String,
    entries: Vec<Entry>,
    versions: Vec<Version>,
    /// Está a mostrar as versões em vez dos ficheiros.
    past: bool,
    selected: Option<usize>,
    top: usize,
    asking: Option<(Asking, Field)>,
    /// Um aviso para a faixa do fundo, e se é mau.
    message: Option<(String, bool)>,
    /// Como estava o disco quando se leu isto.
    generation: u32,
}

pub fn draw_icon(canvas: &mut Canvas, area: Rect) {
    canvas.rounded(Rect::new(area.x + 10, area.y + 12, 15, 10), 3, 0xdcebff, 255);
    canvas.rounded(Rect::new(area.x + 10, area.y + 16, area.w - 20, area.h - 28), 4, 0xffffff, 255);
}

/// Uma pasta ou uma folha, pequenas, ao lado do nome.
fn draw_kind(canvas: &mut Canvas, kind: Kind, x: i32, y: i32) {
    match kind {
        Kind::Directory => {
            canvas.rounded(Rect::new(x, y + 1, 9, 6), 2, 0x4f86d9, 255);
            canvas.rounded(Rect::new(x, y + 3, 18, 12), 3, 0x6fb1ff, 255);
        }
        Kind::File => {
            canvas.rounded(Rect::new(x + 2, y, 13, 16), 2, 0xc9cede, 255);
            for row in 0..3 {
                canvas.fill(Rect::new(x + 5, y + 4 + row * 3, 7, 1), 0x6b7188);
            }
        }
    }
}

fn size(bytes: u64) -> String {
    match bytes {
        0..=1023 => alloc::format!("{bytes} B"),
        1024..=1_048_575 => alloc::format!("{} KiB", bytes.div_ceil(1024)),
        _ => alloc::format!("{} MiB", bytes.div_ceil(1 << 20)),
    }
}

fn rows(bounds: Rect) -> usize {
    ((bounds.h - TOOLBAR - STATUS - 8) / ROW).max(1) as usize
}

impl State {
    fn count(&self) -> usize {
        if self.past { self.versions.len() } else { self.entries.len() }
    }

    fn say(&mut self, text: &str) {
        self.message = Some((text.to_string(), false));
    }

    /// Faz algo aos ficheiros e lê a pasta outra vez. Devolve se correu bem.
    fn change(&mut self, action: impl FnOnce() -> Result<(), Error>) -> bool {
        let result = action();
        self.message = result.err().map(|error| (files::explain(error).to_string(), true));
        self.reload();
        result.is_ok()
    }

    fn reload(&mut self) {
        let before = self.name();
        self.generation = files::generation();
        let read = files::with(|fs| Ok((fs.list(&self.directory)?, fs.versions().cloned().collect::<Vec<_>>())));
        match read {
            Ok((entries, versions)) => (self.entries, self.versions) = (entries, versions),
            Err(error) => {
                self.entries.clear();
                self.message = Some((files::explain(error).to_string(), true));
                // A pasta pode ter desaparecido: volta-se ao princípio.
                if self.directory != "/" {
                    self.directory = "/".to_string();
                    return self.reload();
                }
            }
        }
        self.versions.reverse();
        match before {
            Some(name) if !self.past => self.select_name(&name),
            _ => self.selected = self.selected.filter(|index| *index < self.count()),
        }
    }

    /// Nome do que está selecionado.
    fn name(&self) -> Option<String> {
        let index = self.selected.filter(|_| !self.past)?;
        self.entries.get(index).map(|entry| entry.name.clone())
    }

    fn select_name(&mut self, name: &str) {
        self.selected = self.entries.iter().position(|entry| entry.name == name);
    }

    fn path(&self, name: &str) -> String {
        alloc::format!("{}/{name}", self.directory.trim_end_matches('/'))
    }

    fn go_to(&mut self, directory: String) {
        self.directory = directory;
        (self.selected, self.top, self.message) = (None, 0, None);
        self.reload();
    }

    fn go_up(&mut self) {
        let parts = fs::split(&self.directory);
        if let Some((last, parents)) = parts.split_last() {
            let (last, parent) = (last.to_string(), alloc::format!("/{}", parents.join("/")));
            self.go_to(parent);
            self.select_name(&last);
        }
    }

    fn open(&mut self) {
        let Some(entry) = self.selected.and_then(|index| self.entries.get(index)) else { return };
        let path = self.path(&entry.name);
        match entry.node.kind {
            Kind::Directory => self.go_to(path),
            Kind::File => open_file(&path),
        }
    }

    fn show_past(&mut self, past: bool) {
        self.past = past;
        (self.selected, self.top, self.message) = (None, 0, None);
        self.reload();
    }

    fn button(&mut self, label: &str) {
        self.asking = None;
        self.message = None;
        match label {
            "↑" => self.go_up(),
            "Nova pasta" => self.asking = Some((Asking::NewDirectory, Field::new("Nome da pasta", ""))),
            "Novo ficheiro" => self.asking = Some((Asking::NewFile, Field::new("Nome do ficheiro", ""))),
            "Mudar nome" => match self.name() {
                Some(name) => self.asking = Some((Asking::Rename(name.clone()), Field::new("Nome novo", &name))),
                None => self.say("Escolhe primeiro o que queres mudar."),
            },
            "Apagar" => match self.name() {
                Some(name) => {
                    let path = self.path(&name);
                    let done = self.change(|| {
                        files::with(|fs| {
                            fs.ensure_version(&alloc::format!("antes de apagar {name}"))?;
                            fs.remove(&path, true)
                        })
                    });
                    if done {
                        self.say(&alloc::format!("Apaguei {name}. Em Versões podes voltar atrás."));
                    }
                }
                None => self.say("Escolhe primeiro o que queres apagar."),
            },
            "Versões" => self.show_past(true),
            "Ficheiros" => self.show_past(false),
            "Guardar agora" => self.asking = Some((Asking::SaveVersion, Field::new("Nome da versão", ""))),
            "Voltar a esta" => match self.selected.and_then(|index| self.versions.get(index)) {
                Some(version) => {
                    let (number, label) = (version.generation, version.label.clone());
                    if self.change(|| files::with(|fs| fs.restore(number))) {
                        self.selected = None;
                        self.say(&alloc::format!("O disco voltou a \"{label}\". O que havia antes também ficou guardado."));
                    }
                }
                None => self.say("Escolhe primeiro uma versão."),
            },
            _ => {}
        }
    }

    fn answered(&mut self, asking: Asking, text: &str) {
        let text = text.trim();
        if matches!(asking, Asking::SaveVersion) {
            let label = if text.is_empty() { "guardada à mão" } else { text };
            self.change(|| files::with(|fs| fs.save_version(label)));
            return;
        }
        // Um nome só: com uma barra, iria parar a outra pasta.
        if text.is_empty() || text.contains('/') {
            self.message = Some((files::explain(Error::BadName).to_string(), true));
            return;
        }
        let path = self.path(text);
        let done = match asking {
            Asking::NewDirectory => self.change(|| files::with(|fs| fs.make_directory(&path))),
            Asking::NewFile => self.change(|| {
                files::with(|fs| match fs.stat(&path) {
                    Err(Error::NotFound) => fs.write(&path, b""),
                    Err(error) => Err(error),
                    Ok(_) => Err(Error::AlreadyExists),
                })
            }),
            Asking::Rename(old) if old == text => true,
            Asking::Rename(old) => {
                let old = self.path(&old);
                self.change(|| files::with(|fs| fs.rename(&old, &path)))
            }
            Asking::SaveVersion => true,
        };
        if done {
            self.select_name(text);
        }
    }

    fn key(&mut self, key: Key, page: usize) {
        if let Some((asking, mut field)) = self.asking.take() {
            match field.press(key) {
                Answer::Waiting => self.asking = Some((asking, field)),
                Answer::Done(text) => self.answered(asking, &text),
                Answer::GivenUp => {}
            }
            return;
        }
        let step = |selected: Option<usize>, by: isize, count: usize| match selected {
            _ if count == 0 => None,
            None => Some(if by > 0 { 0 } else { count - 1 }),
            Some(index) => Some(index.saturating_add_signed(by).min(count - 1)),
        };
        match key {
            Key::Up => self.selected = step(self.selected, -1, self.count()),
            Key::Down => self.selected = step(self.selected, 1, self.count()),
            Key::PageUp => self.selected = step(self.selected, -(page as isize), self.count()),
            Key::PageDown => self.selected = step(self.selected, page as isize, self.count()),
            Key::Home => self.selected = step(None, 1, self.count()),
            Key::End => self.selected = step(None, -1, self.count()),
            Key::Escape if self.past => self.show_past(false),
            Key::Enter if !self.past => self.open(),
            Key::Backspace | Key::Left if !self.past => self.go_up(),
            Key::Delete if !self.past => self.button("Apagar"),
            // Uma letra salta para o próximo nome que comece por ela.
            Key::Char(letter) if !self.past => {
                let starts = |entry: &Entry| entry.name.chars().next().is_some_and(|first| first.to_lowercase().eq(letter.to_lowercase()));
                let from = self.selected.map_or(0, |index| index + 1);
                let found = (from..self.entries.len()).chain(0..from.min(self.entries.len())).find(|index| starts(&self.entries[*index]));
                self.selected = found.or(self.selected);
            }
            _ => {}
        }
        if let Some(index) = self.selected {
            self.top = self.top.clamp((index + 1).saturating_sub(page), index);
        }
    }

    fn draw(&mut self, window: &mut Window) {
        let title = if self.past { "Ficheiros · versões".to_string() } else { alloc::format!("Ficheiros · {}", self.directory) };
        window.set_title(&title);
        let bounds = window.canvas.bounds();
        let rows = rows(bounds);
        self.top = self.top.min(self.count().saturating_sub(rows));
        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(bounds, theme::WINDOW);
            for index in self.top..self.count().min(self.top + rows) {
                let y = TOOLBAR + 4 + (index - self.top) as i32 * ROW;
                if self.selected == Some(index) {
                    canvas.rounded(Rect::new(6, y, bounds.w - 18, ROW), 7, theme::ACCENT, 120);
                }
                if self.past {
                    draw_version(canvas, &mut glyphs, &self.versions[index], y);
                } else {
                    draw_entry(canvas, &mut glyphs, &self.entries[index], y);
                }
            }
            if self.count() == 0 {
                let middle = Rect::new(0, TOOLBAR, bounds.w, bounds.h - TOOLBAR - STATUS);
                canvas.centered(&mut glyphs, middle, "Não há nada nesta pasta.", Style::new(16, theme::DIM));
            }
            draw_scroll_bar(canvas, self.top, rows, self.count());
            draw_toolbar(canvas, &mut glyphs, if self.past { &VERSION_BUTTONS } else { &BUTTONS });
            let space = files::with(|fs| Ok(fs.usage())).map_or(String::new(), |(used, total)| alloc::format!("{} livres", size(total - used)));
            match (&self.asking, &self.message) {
                (Some((_, field)), _) => field.draw(canvas, &mut glyphs),
                (None, Some((text, bad))) => draw_status(canvas, &mut glyphs, text, "", if *bad { theme::WARNING } else { theme::GOOD }),
                (None, None) => {
                    let what = if self.past { "versões guardadas" } else { "coisas aqui" };
                    draw_status(canvas, &mut glyphs, &alloc::format!("{} {what}", self.count()), &space, theme::DIM);
                }
            }
        }
        window.show();
    }
}

fn draw_entry(canvas: &mut Canvas, glyphs: &mut Glyphs, entry: &Entry, y: i32) {
    let (text, dim) = (Style::new(16, theme::TEXT), Style::new(16, theme::DIM));
    let width = canvas.bounds().w;
    draw_kind(canvas, entry.node.kind, 18, y + 6);
    let date = Date(entry.node.modified).to_string();
    let date_x = width - dim.width(&date) - 24;
    let room = ((date_x - 100 - 48) / 8).max(4) as usize;
    let name: String = entry.name.chars().take(room).collect();
    canvas.text(glyphs, 48, y + 6, &name, text);
    if entry.node.kind == Kind::File {
        let size = size(entry.node.size);
        canvas.text(glyphs, date_x - dim.width(&size) - 20, y + 6, &size, dim);
    }
    canvas.text(glyphs, date_x, y + 6, &date, dim);
}

fn draw_version(canvas: &mut Canvas, glyphs: &mut Glyphs, version: &Version, y: i32) {
    let x = canvas.text(glyphs, 18, y + 6, &Date(version.time).to_string(), Style::new(16, theme::DIM));
    canvas.text(glyphs, x + 20, y + 6, &version.label, Style::new(16, theme::TEXT));
}

pub extern "C" fn run(_: usize) {
    let Some(mut window) = Window::open("Ficheiros", 700, 460) else { return };
    let mut state = State {
        directory: "/".to_string(),
        entries: Vec::new(),
        versions: Vec::new(),
        past: false,
        selected: None,
        top: 0,
        asking: None,
        message: None,
        generation: 0,
    };
    state.reload();
    let mut clicks = Clicks::default();
    loop {
        state.draw(&mut window);
        let bounds = window.canvas.bounds();
        // Uma vez por segundo vê se alguém mexeu no disco.
        let event = loop {
            match window.wait(Some(1_000)) {
                None if state.generation == files::generation() => {}
                event => break event,
            }
        };
        match event {
            Some(Event::Close) => return,
            None => state.reload(),
            Some(Event::Key(key, _)) => state.key(key, rows(bounds)),
            Some(Event::Press(x, y)) if y < TOOLBAR => {
                let buttons: &[&str] = if state.past { &VERSION_BUTTONS } else { &BUTTONS };
                if let Some(label) = toolbar_hit(buttons, x, y) {
                    state.button(label);
                }
            }
            Some(Event::Press(x, y)) if y < bounds.h - STATUS => {
                let index = state.top + ((y - TOOLBAR - 4).max(0) / ROW) as usize;
                state.selected = (index < state.count()).then_some(index);
                state.message = None;
                if clicks.is_double(x, y) && !state.past {
                    state.open();
                }
            }
            Some(Event::Wheel(steps)) => state.top = state.top.saturating_add_signed(steps as isize * -2),
            _ => {}
        }
    }
}
