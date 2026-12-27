//! Procurar em todo o lado a partir de uma linha só: apps, ficheiros, o que está escrito
//! neles e contas. Abre-se com Ctrl+Espaço.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::{app_for, launch, open_address, open_file, open_folder, pinned, small_icon, start, APPS, CALCULATOR, EDITOR, FILES, INTERNET, TERMINAL};
use crate::calc::Calculator;
use crate::canvas::{Canvas, Rect, Style};
use crate::desktop::{self, theme, Event, Window};
use crate::fs::Kind;
use crate::keys::Key;
use crate::line::{Change, Line};
use crate::{clipboard, files, search};

const WIDTH: i32 = 640;
const INPUT: i32 = 58;
const ROW: i32 = 46;
const MAX_ROWS: usize = 8;
const ICON: i32 = 32;
/// Só se procura dentro dos ficheiros quando se para de escrever, em milissegundos.
const PAUSE: u64 = 120;
const MAX_FILES: usize = 5_000;
/// O maior ficheiro onde se procura, e quanto se guarda ao todo.
const MAX_TEXT: u64 = 64 << 10;
const MAX_TEXTS: usize = 4 << 20;
const TEXTS: [&str; 8] = [".md", ".txt", ".vibe", ".py", ".csv", ".html", ".rs", ".s"];

#[derive(Clone)]
enum Action {
    App(usize),
    File(String),
    Folder(String),
    Run(String),
    Address(String),
    Copy(String),
}

struct Found {
    score: u32,
    title: String,
    detail: String,
    /// A app que mostra o ícone.
    app: usize,
    action: Action,
}

struct State {
    line: Line<'static>,
    /// Tudo o que há no disco: o caminho, e se é uma pasta.
    paths: Vec<(String, bool)>,
    /// O que está escrito nos ficheiros de texto. Só se lê quando faz falta.
    texts: Option<Vec<(String, String)>>,
    found: Vec<Found>,
    chosen: usize,
}

/// Todos os ficheiros e pastas, sem prender o disco mais do que uma pasta de cada vez.
fn walk() -> Vec<(String, bool)> {
    let mut paths = Vec::new();
    let mut waiting = alloc::vec![String::new()];
    while let Some(directory) = waiting.pop() {
        let entries = files::with(|fs| fs.list(if directory.is_empty() { "/" } else { &directory })).unwrap_or_default();
        for entry in entries {
            if paths.len() == MAX_FILES {
                return paths;
            }
            let path = alloc::format!("{directory}/{}", entry.name);
            let is_directory = entry.node.kind == Kind::Directory;
            if is_directory {
                waiting.push(path.clone());
            }
            paths.push((path, is_directory));
        }
    }
    paths
}

fn read_texts(paths: &[(String, bool)]) -> Vec<(String, String)> {
    let mut size = 0;
    let mut texts = Vec::new();
    for (path, _) in paths.iter().filter(|(path, is_directory)| !is_directory && TEXTS.iter().any(|end| path.ends_with(end))) {
        let read = files::with(|fs| if fs.stat(path)?.size > MAX_TEXT { Ok(Vec::new()) } else { fs.read(path) });
        let Some(text) = read.ok().and_then(|data| String::from_utf8(data).ok()) else { continue };
        size += text.len();
        if size > MAX_TEXTS {
            break;
        }
        texts.push((path.clone(), text));
    }
    texts
}

/// A pasta e o nome.
fn parts(path: &str) -> (&str, &str) {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    (if folder.is_empty() { "/" } else { folder }, name)
}

impl State {
    fn content_detail(path: &str, text: &str, wanted: &str) -> Option<String> {
        let wanted: String = wanted.trim().chars().map(crate::search::plain).collect();
        for (index, line) in text.lines().enumerate() {
            let plain: String = line.chars().map(crate::search::plain).collect();
            if plain.contains(&wanted) {
                let (_, name) = parts(path);
                let excerpt = line.trim();
                return Some(alloc::format!("{name}:{}, {}", index + 1, excerpt));
            }
        }
        None
    }

    fn file(path: &str, score: u32, detail: Option<&str>) -> Found {
        let (folder, name) = parts(path);
        let program = path.ends_with(".vibe");
        Found {
            score,
            title: name.to_string(),
            detail: detail.map_or_else(|| if program { alloc::format!("correr · {folder}") } else { folder.to_string() }, String::from),
            app: if program { TERMINAL } else { app_for(path) },
            action: if program { Action::Run(path.to_string()) } else { Action::File(path.to_string()) },
        }
    }

    fn find(&mut self) {
        let wanted = self.line.text().trim();
        self.found.clear();
        self.chosen = 0;
        if wanted.is_empty() {
            return;
        }
        if wanted.starts_with('>') {
            let query = wanted.trim_start_matches('>').trim();
            for (index, app) in APPS.iter().enumerate() {
                if query.is_empty() || search::score(app.name, query).is_some() {
                    let score = query.is_empty().then_some(500).or_else(|| search::score(app.name, query));
                    if let Some(score) = score {
                        self.found.push(Found { score: score + 1_000, title: app.name.to_string(), detail: "ação rápida · Enter abre".to_string(), app: index, action: Action::App(index) });
                    }
                }
            }
            self.found.sort_by(|a, b| b.score.cmp(&a.score));
            self.found.truncate(MAX_ROWS);
            return;
        }
        // Só um número não é uma conta.
        let is_sum = wanted.contains(|letter: char| letter.is_ascii_digit()) && wanted.parse::<f64>().is_err();
        if let Some(result) = is_sum.then(|| Calculator::default().evaluate(wanted).ok()).flatten() {
            let result = result.to_string();
            self.found.push(Found { score: 2_000, title: alloc::format!("= {result}"), detail: "Enter copia".to_string(), app: CALCULATOR, action: Action::Copy(result) });
        }
        for (index, app) in APPS.iter().enumerate() {
            if let Some(score) = search::score(app.name, wanted) {
                self.found.push(Found { score: score + 100, title: app.name.to_string(), detail: "app".to_string(), app: index, action: Action::App(index) });
            }
        }
        for (path, is_directory) in &self.paths {
            let (folder, name) = parts(path);
            let Some(score) = search::score(name, wanted) else { continue };
            self.found.push(if *is_directory {
                Found { score, title: alloc::format!("{name}/"), detail: folder.to_string(), app: FILES, action: Action::Folder(path.clone()) }
            } else {
                Self::file(path, score, None)
            });
        }
        if search::is_address(wanted) {
            let address = if wanted.contains("://") { wanted.to_string() } else { alloc::format!("https://{wanted}") };
            self.found.push(Found { score: 450, title: wanted.to_string(), detail: "abrir no Navegador".to_string(), app: INTERNET, action: Action::Address(address) });
        }
        if let Some(texts) = self.texts.as_ref().filter(|_| wanted.chars().count() > 2) {
            for (path, text) in texts {
                let known = self.found.iter().any(|found| matches!(&found.action, Action::File(other) | Action::Run(other) if other == path));
                if let Some(detail) = Self::content_detail(path, text, wanted).filter(|_| !known) {
                    self.found.push(Self::file(path, 50, Some(&detail)));
                }
            }
        }
        self.found.sort_by(|a, b| b.score.cmp(&a.score));
        self.found.truncate(MAX_ROWS);
    }

    /// Com `edit`, um programa abre-se no Editor em vez de correr.
    fn open(&self, index: usize, edit: bool) -> bool {
        let Some(found) = self.found.get(index) else { return false };
        match &found.action {
            Action::App(app) => launch(*app),
            Action::Run(path) if edit => start(EDITOR, Some(path)),
            Action::Run(path) => pinned::launch(path),
            Action::File(path) => open_file(path),
            Action::Folder(path) => open_folder(path),
            Action::Address(address) => open_address(address),
            Action::Copy(result) => {
                clipboard::open().clone_from(result);
                desktop::notify(format_args!("Copiei {result}"));
            }
        }
        true
    }

    fn height(&self) -> i32 {
        INPUT + if self.found.is_empty() { 0 } else { self.found.len() as i32 * ROW + 10 }
    }

    fn draw(&self, window: &mut Window) {
        let bounds = window.canvas.bounds();
        {
            let mut glyphs = desktop::glyphs();
            let canvas = &mut window.canvas;
            canvas.fill(bounds, theme::PANEL);
            // Uma lupa.
            canvas.circle(28, 27, 9, theme::DIM);
            canvas.circle(28, 27, 7, theme::PANEL);
            for offset in 0..3 {
                canvas.line((34 + offset, 34), (40 + offset, 40), theme::DIM);
            }
            let style = Style::new(24, theme::TEXT);
            let room = ((bounds.w - 80) / style.width("0")) as usize;
            let before = self.line.text().chars().count() - self.line.after_cursor();
            let skip = before.saturating_sub(room);
            if self.line.text().is_empty() {
                canvas.text(&mut glyphs, 58, 17, "Procurar apps, ficheiros ou contas", Style { color: 0x5f667f, ..style });
            }
            let shown: String = self.line.text().chars().skip(skip).take(room).collect();
            canvas.text(&mut glyphs, 58, 17, &shown, style);
            canvas.fill(Rect::new(57 + (before - skip) as i32 * style.width("0"), 15, 2, 28), theme::ACCENT);
            for (index, found) in self.found.iter().enumerate() {
                let area = row(index, bounds.w);
                let paper = if index == self.chosen { 0x4a4680 } else { theme::PANEL };
                if index == self.chosen {
                    canvas.rounded(area, 8, paper, 255);
                }
                let icon: Canvas = small_icon(&mut glyphs, found.app, ICON, paper);
                canvas.copy(&icon, area.x + 8, area.y + (ROW - 2 - ICON) / 2);
                let room = ((area.w - 72) / 8) as usize;
                let title: String = found.title.chars().take(room).collect();
                let end = canvas.text(&mut glyphs, area.x + 52, area.y + 14, &title, Style::new(16, theme::TEXT)) + 24;
                let detail: String = found.detail.chars().take(((area.right() - 14 - end) / 8).max(0) as usize).collect();
                let dim = Style::new(16, theme::DIM);
                canvas.text(&mut glyphs, area.right() - 14 - dim.width(&detail), area.y + 14, &detail, dim);
            }
        }
        window.show();
    }
}

fn row(index: usize, width: i32) -> Rect {
    Rect::new(6, INPUT + 2 + index as i32 * ROW, width - 12, ROW - 2)
}

pub fn run() {
    let Some(mut window) = Window::open_bare("Procurar", WIDTH, INPUT) else { return };
    let mut state = State { line: Line::with_text(""), paths: Vec::new(), texts: None, found: Vec::new(), chosen: 0 };
    state.draw(&mut window);
    state.paths = walk();
    // Pode já se ter escrito algo enquanto se lia o disco.
    state.find();
    loop {
        if window.canvas.bounds().h != state.height() {
            window.resize(WIDTH, state.height());
        }
        state.draw(&mut window);
        let count = state.found.len();
        let idle = state.texts.is_none() && state.line.text().trim().chars().count() > 2;
        match window.wait(idle.then_some(PAUSE)) {
            None => {
                state.texts = Some(read_texts(&state.paths));
                let chosen = state.chosen;
                state.find();
                state.chosen = chosen;
            }
            Some(Event::Close | Event::Key(Key::Escape, _)) => return,
            Some(Event::Key(Key::Down | Key::Tab, _)) if count > 0 => state.chosen = (state.chosen + 1) % count,
            Some(Event::Key(Key::Up, _)) if count > 0 => state.chosen = (state.chosen + count - 1) % count,
            Some(Event::Key(Key::Enter, shift)) => {
                // Quem escreve depressa não espera que se leiam os ficheiros.
                if count == 0 && idle {
                    state.texts = Some(read_texts(&state.paths));
                    state.find();
                }
                if state.open(state.chosen, shift) {
                    return;
                }
            }
            Some(Event::Key(Key::Ctrl('v'), _)) => {
                let text = clipboard::get();
                text.chars().filter(|letter| !letter.is_control()).for_each(|letter| drop(state.line.press(Key::Char(letter))));
                state.find();
            }
            Some(Event::Key(key, _)) => match state.line.press(key) {
                Change::Nothing => {}
                Change::Cancel => return,
                _ => state.find(),
            },
            Some(Event::Press(x, y)) => {
                if (0..count).any(|index| row(index, WIDTH).contains(x, y) && state.open(index, false)) {
                    return;
                }
            }
            _ => {}
        }
    }
}
