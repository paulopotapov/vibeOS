//! As notas: texto que se vê já arranjado enquanto se escreve, com ligações de umas para as
//! outras e bocados de código que correm ali mesmo. Só a linha onde está o cursor mostra as
//! marcas. O que cada marca quer dizer está em `crate::notes`.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::Range;
use core::sync::atomic::{AtomicBool, Ordering};

use super::editor::draw_scroll_bar;
use super::field::{Answer, Field};
use super::{draw_button, draw_status, draw_toolbar, ink_color, store, take_path, toolbar_hit, Clicks, STATUS, TOOLBAR};
use crate::calendar::Date;
use crate::canvas::{Canvas, Color, Glyphs, Rect, Style};
use crate::desktop::{self, theme, Event, Window, WindowId};
use crate::editor::{self, Editor, Ink, Place};
use crate::fs::{self, Error, Kind as FileKind, Node};
use crate::keys::Key;
use crate::line::Line;
use crate::notes::{self, Block, Kind, Letter, Target};
use crate::sync::Mutex;
use crate::terminal::{self, Number};
use crate::{clipboard, clock, files, font, picture, rights, scheduler, share, shell};

const BUTTONS: [&str; 11] = ["←", "Nova", "Hoje", "Mudar nome", "Apagar", "Título", "Lista", "Tarefa", "Negrito", "Código", "Exportar HTML"];
/// A pasta das notas, e onde ficam os programas que se correm a partir delas.
const HOME: &str = "/notas";
const PROGRAMS: &str = "codigo";
/// Por onde se começa, quando ainda não há nenhuma. Abre-se a última.
const FIRST: [(&str, &[u8]); 3] = [
    ("Aprender a programar", include_bytes!("../../programs/exemplos/aprender.md")),
    ("Aprender Assembly", include_bytes!("../../programs/exemplos/aprender-assembly.md")),
    ("Bem-vindo", include_bytes!("../../programs/exemplos/bem-vindo.md")),
];
/// A coluna da esquerda, com as notas todas.
const PANEL: i32 = 216;
const ENTRY: i32 = 26;
const SEARCH: i32 = 38;
const MARGIN: i32 = 30;
/// Linhas mais compridas do que isto cansam a ler.
const WIDEST: i32 = 760;
const TALLEST_PICTURE: i32 = 280;
const MAX_DOTS: usize = 16 << 20;
const OUTPUT_LINE: i32 = 18;
const MAX_OUTPUT: usize = 24;
/// Quanto tempo sem escrever até se guardar sozinho, em milissegundos.
const PAUSE: u64 = 1_500;
const LINK: Color = 0xa99cff;
const CODE: Color = 0x1f2330;

struct Note {
    name: String,
    node: Node,
    text: String,
    /// As notas para onde esta tem ligações.
    links: Vec<String>,
    /// Tarefas feitas e no total.
    progress: (usize, usize),
}

enum Asking {
    New,
    Rename,
}

/// Partilhado com a tarefa que corre o programa.
struct Job {
    path: String,
    number: Number,
    window: WindowId,
    done: AtomicBool,
    result: Mutex<(String, bool)>,
}

/// Um bocado de código que se correu, e o que mostrou.
struct Run {
    code: String,
    /// Enquanto corre: o que se partilha com a tarefa, e o número dela.
    live: Option<(Arc<Job>, scheduler::Id)>,
    lines: Vec<String>,
    good: bool,
}

/// Uma linha da nota, já com sítio no ecrã.
struct Row {
    line: usize,
    y: i32,
    height: i32,
    content: notes::Line,
    /// Os bocados em que se partiu, por não caber na largura.
    parts: Vec<Range<usize>>,
    raw: bool,
}

struct Photo {
    path: String,
    width: i32,
    /// `None` se não se conseguiu ler.
    canvas: Option<Canvas>,
}

struct State {
    folder: String,
    notes: Vec<Note>,
    /// Como estava o disco quando se leram.
    generation: Option<u32>,
    editor: Editor,
    /// A nota aberta.
    name: Option<String>,
    known: Option<Node>,
    /// Ainda não se tocou no texto: não há cursor nem marcas à vista.
    reading: bool,
    /// Quando se mexeu no texto pela última vez.
    touched: u64,
    /// As notas por onde se passou, para voltar.
    trail: Vec<String>,
    filter: Line<'static>,
    filtering: bool,
    asking: Option<(Asking, Field)>,
    message: Option<(String, bool)>,
    /// Já se avisou que se ia perder algo; à segunda faz-se mesmo.
    warned: bool,
    runs: Vec<Run>,
    photos: Vec<Photo>,
    window: WindowId,
}

pub fn draw_icon(canvas: &mut Canvas, area: Rect) {
    let paper = Rect::new(area.x + 11, area.y + 9, area.w - 22, area.h - 18);
    canvas.rounded(paper, 4, 0xfffdf2, 255);
    canvas.fill(Rect::new(paper.x + 5, paper.y, 2, paper.h), 0xf0a93a);
    for (row, width) in [13, 9, 12].into_iter().enumerate() {
        canvas.rounded(Rect::new(paper.x + 10, paper.y + 7 + row as i32 * 7, width, 2), 1, 0x9a7a2c, 255);
    }
}

fn letter_height(kind: &Kind) -> usize {
    match kind {
        Kind::Title(1) => 28,
        Kind::Title(2) => 22,
        Kind::Title(_) => 18,
        _ => 16,
    }
}

fn file_name(name: &str) -> String {
    alloc::format!("{name}.md")
}

/// Largura do texto, em pontos.
fn text_width(bounds: Rect) -> i32 {
    (bounds.w - PANEL - 2 * MARGIN).clamp(80, WIDEST)
}

/// O que se vê do texto.
fn text_area(bounds: Rect) -> Rect {
    Rect::new(PANEL, TOOLBAR, bounds.w - PANEL, bounds.h - TOOLBAR - STATUS)
}

extern "C" fn run_code(job: usize) {
    let job = unsafe { Arc::from_raw(job as *const Job) };
    scheduler::set_terminal(job.number);
    *job.result.lock() = shell::run_quietly(&job.path);
    job.done.store(true, Ordering::Release);
    desktop::wake_window(job.window);
}

impl Run {
    /// Manda parar o que estiver a correr.
    fn stop(&self) {
        if let Some((job, task)) = &self.live {
            // Acabando o programa, a tarefa conta como ele acabou e acaba também.
            scheduler::kill(terminal::command(job.number).unwrap_or(*task));
        }
    }

    /// Fica com o que o programa mostrou, se já acabou. Falso se ainda não.
    fn finish(&mut self) -> bool {
        let Some((job, task)) = &self.live else { return true };
        if scheduler::is_alive(*task) && !job.done.load(Ordering::Acquire) {
            return false;
        }
        while scheduler::is_alive(*task) {
            scheduler::sleep_ms(1);
        }
        terminal::close(job.number);
        let (text, good) = core::mem::take(&mut *job.result.lock());
        let clean = |line: &str| line.chars().filter(|letter| !letter.is_control()).collect::<String>();
        self.lines = text.lines().take(MAX_OUTPUT).map(clean).collect();
        match text.lines().count().checked_sub(MAX_OUTPUT) {
            Some(more @ 1..) => self.lines.push(alloc::format!("… e mais {more} linhas")),
            _ if !job.done.load(Ordering::Acquire) => self.lines = alloc::vec!["alguém o parou a meio".to_string()],
            _ => {}
        }
        (self.good, self.live) = (good, None);
        true
    }
}

impl State {
    fn new(window: WindowId, path: Option<String>) -> Self {
        let path = path.map(|path| fs::clean(&path));
        let (folder, name) = match path.as_deref().and_then(|path| path.rsplit_once('/')) {
            Some((folder, name)) => (if folder.is_empty() { "/" } else { folder }.to_string(), Some(name.trim_end_matches(".md").to_string())),
            None => (HOME.to_string(), None),
        };
        let mut state = Self {
            folder,
            notes: Vec::new(),
            generation: None,
            editor: Editor::new(""),
            name: None,
            known: None,
            reading: true,
            touched: 0,
            trail: Vec::new(),
            filter: Line::with_text(""),
            filtering: false,
            asking: None,
            message: None,
            warned: false,
            runs: Vec::new(),
            photos: Vec::new(),
            window,
        };
        if name.is_none() {
            let ready = files::with(|fs| {
                if fs.stat(HOME).is_err() {
                    fs.make_directory(HOME)?;
                    for (name, text) in FIRST {
                        fs.write(&alloc::format!("{HOME}/{}", file_name(name)), text)?;
                    }
                }
                Ok(())
            });
            if let Err(error) = ready {
                state.complain(files::explain(error));
            }
        }
        state.refresh();
        // Sem nome, abre-se a última em que se mexeu.
        let latest = state.notes.iter().max_by_key(|note| note.node.modified).map(|note| note.name.clone());
        if let Some(name) = name.or(latest) {
            state.load(&name);
        }
        state
    }

    fn complain(&mut self, text: &str) {
        self.message = Some((text.to_string(), true));
    }

    fn say(&mut self, text: &str) {
        self.message = Some((text.to_string(), false));
    }

    fn path(&self, name: &str) -> String {
        fs::clean(&alloc::format!("{}/{}", self.folder, file_name(name)))
    }

    /// Lê outra vez as notas que mudaram no disco.
    fn refresh(&mut self) {
        let generation = files::generation();
        if self.generation == Some(generation) {
            return;
        }
        self.generation = Some(generation);
        let mut old = core::mem::take(&mut self.notes);
        let entries = files::with(|fs| fs.list(&self.folder)).unwrap_or_default();
        for entry in entries {
            let Some(name) = entry.name.strip_suffix(".md").filter(|_| entry.node.kind == FileKind::File) else { continue };
            if let Some(at) = old.iter().position(|note| note.name == name && note.node == entry.node) {
                self.notes.push(old.swap_remove(at));
                continue;
            }
            let data = files::with(|fs| fs.read(&self.path(name))).unwrap_or_default();
            let text = String::from_utf8_lossy(&data).into_owned();
            let (links, progress) = (notes::linked(&text), notes::progress(&text));
            self.notes.push(Note { name: name.to_string(), node: entry.node, text, links, progress });
        }
        // As imagens também podem ter mudado.
        self.photos.clear();
        let Some(name) = self.name.clone() else { return };
        let node = self.note(&name).map(|note| note.node);
        if node != self.known && node.is_some() && !self.editor.is_changed() {
            let (top, cursor, reading) = (self.editor.top, self.editor.cursor(), self.reading);
            self.load(&name);
            self.editor.point(cursor.line, cursor.column, false);
            (self.editor.top, self.reading) = (top.min(self.editor.lines().len() - 1), reading);
        }
    }

    fn note(&self, name: &str) -> Option<&Note> {
        self.notes.iter().find(|note| note.name == name).or_else(|| self.notes.iter().find(|note| notes::same_name(&note.name, name)))
    }

    /// Abre uma nota sem querer saber da que lá está.
    fn load(&mut self, name: &str) {
        match files::with(|fs| Ok((fs.read(&self.path(name))?, fs.stat(&self.path(name))?))).map(|(data, node)| (String::from_utf8(data), node)) {
            Ok((Ok(text), node)) => {
                self.editor = Editor::new(&text);
                (self.name, self.known, self.reading, self.warned) = (Some(name.to_string()), Some(node), true, false);
            }
            Ok((Err(_), _)) => self.complain("Este ficheiro não é texto."),
            Err(error) => self.complain(files::explain(error)),
        }
    }

    /// Guarda a nota aberta. Falso se não se conseguiu, e nesse caso já se disse porquê.
    fn save(&mut self) -> bool {
        let Some(path) = self.name.as_deref().filter(|_| self.editor.is_changed()).map(|name| self.path(name)) else { return true };
        // Daqui a nada tenta-se outra vez, mas não a cada letra.
        self.touched = clock::milliseconds();
        match store(&path, self.editor.text().as_bytes(), self.known, core::mem::take(&mut self.warned)) {
            Ok(Some(node)) => {
                self.known = Some(node);
                self.editor.mark_saved();
                return true;
            }
            Ok(None) => {
                self.warned = true;
                self.complain("Esta nota mudou no disco entretanto. Ctrl+S grava por cima.");
            }
            Err(error) => self.complain(files::explain(error)),
        }
        false
    }

    /// Muda para outra nota, a guardar a que lá está.
    fn go_to(&mut self, name: &str) {
        let before = self.name.clone();
        if !self.save() {
            return;
        }
        self.refresh();
        let name = self.note(name).map_or_else(|| name.to_string(), |note| note.name.clone());
        self.load(&name);
        if self.name != before {
            self.trail.extend(before);
        }
        // Vê-se logo onde está o que se procurava.
        if self.filter.text().split_whitespace().next().is_some_and(|word| self.editor.find(word)) {
            self.reading = false;
        }
    }

    fn go_back(&mut self) {
        while let Some(name) = self.trail.pop() {
            if self.note(&name).is_some() && self.save() {
                self.load(&name);
                return;
            }
        }
    }

    /// Abre a nota com este nome, e cria-a se ainda não existir.
    fn create(&mut self, name: &str, text: &str) {
        let name = name.trim().trim_end_matches(".md");
        if name.is_empty() || name.contains('/') {
            return self.complain(files::explain(Error::BadName));
        }
        self.refresh();
        if self.note(name).is_some() {
            return self.go_to(name);
        }
        let path = self.path(name);
        match files::with(|fs| fs.write(&path, text.as_bytes())) {
            Ok(()) => {
                self.go_to(name);
                if self.name.as_deref() == Some(name) {
                    self.editor.point(usize::MAX, usize::MAX, false);
                    self.reading = false;
                }
            }
            Err(error) => self.complain(files::explain(error)),
        }
    }

    /// Muda o nome da nota aberta, e o de todas as ligações para ela.
    fn rename(&mut self, new: &str) {
        let new = new.trim().trim_end_matches(".md").to_string();
        let Some(old) = self.name.clone().filter(|old| *old != new) else { return };
        if new.is_empty() || new.contains(['/', '[', ']']) {
            return self.complain(files::explain(Error::BadName));
        }
        if !self.save() {
            return;
        }
        self.refresh();
        let (from, to) = (self.path(&old), self.path(&new));
        let changed: Vec<(String, String)> = self
            .notes
            .iter()
            .filter_map(|note| Some((self.path(if note.name == old { &new } else { &note.name }), notes::renamed(&note.text, &old, &new)?)))
            .collect();
        let done = files::with(|fs| {
            fs.ensure_version(&alloc::format!("antes de {old} passar a {new}"))?;
            fs.rename(&from, &to)?;
            changed.iter().try_for_each(|(path, text)| fs.write(path, text.as_bytes()))
        });
        match done {
            Ok(()) => {
                self.trail.iter_mut().filter(|name| **name == old).for_each(|name| name.clone_from(&new));
                self.load(&new);
                if !changed.is_empty() {
                    self.say(&alloc::format!("Acertei as ligações em {} nota{}.", changed.len(), if changed.len() == 1 { "" } else { "s" }));
                }
            }
            Err(error) => self.complain(files::explain(error)),
        }
    }

    fn delete(&mut self) {
        let Some(name) = self.name.clone() else { return };
        let path = self.path(&name);
        let done = files::with(|fs| {
            fs.ensure_version(&alloc::format!("antes de apagar {name}"))?;
            fs.remove(&path, false)
        });
        if let Err(error) = done {
            return self.complain(files::explain(error));
        }
        let place = self.notes.iter().position(|note| note.name == name).unwrap_or(0);
        (self.name, self.known, self.editor) = (None, None, Editor::new(""));
        self.trail.retain(|other| *other != name);
        self.refresh();
        // Fica-se na seguinte da lista.
        if let Some(next) = self.notes.get(place.min(self.notes.len().saturating_sub(1))).map(|note| note.name.clone()) {
            self.load(&next);
        }
        self.say(&alloc::format!("Apaguei {name}. Em Ficheiros, Versões, podes voltar atrás."));
    }

    /// As notas da coluna da esquerda, já filtradas.
    fn listed(&self) -> Vec<&Note> {
        let wanted = self.filter.text();
        self.notes.iter().filter(|note| notes::matches(&note.name, wanted) || notes::matches(&note.text, wanted)).collect()
    }

    /// As notas que têm uma ligação para a que está aberta.
    fn backlinks(&self) -> Vec<&Note> {
        let Some(name) = self.name.as_deref() else { return Vec::new() };
        self.notes.iter().filter(|note| note.name != name && note.links.iter().any(|link| notes::same_name(link, name))).take(6).collect()
    }

    /// A lista de notas: onde está cada uma na coluna da esquerda.
    fn entries(&self, bounds: Rect) -> Vec<(Rect, String)> {
        let back = self.backlinks();
        let bottom = bounds.h - STATUS - 8;
        let below = if back.is_empty() { bottom } else { bottom - (back.len() as i32 + 1) * ENTRY - 8 };
        let top = TOOLBAR + SEARCH + 8;
        let area = |y: i32| Rect::new(8, y, PANEL - 16, ENTRY);
        let listed = self.listed();
        let room = ((below - top) / ENTRY).max(1) as usize;
        // A que está aberta nunca fica de fora.
        let open = listed.iter().position(|note| Some(&note.name) == self.name.as_ref()).unwrap_or(0);
        let first = (open + 1).saturating_sub(room);
        let shown = listed.iter().skip(first).take(room).enumerate().map(|(row, note)| (area(top + row as i32 * ENTRY), note.name.clone()));
        let links = back.iter().enumerate().map(|(row, note)| (area(below + 8 + (row as i32 + 1) * ENTRY), note.name.clone()));
        shown.chain(links).collect()
    }

    /// Se esta linha mostra as marcas.
    fn is_raw(&self, line: usize) -> bool {
        !self.reading && line == self.editor.cursor().line
    }

    fn run_of(&self, lines: &Range<usize>) -> Option<&Run> {
        let code = self.code(lines);
        self.runs.iter().find(|run| run.code == code)
    }

    /// O código entre as duas marcas.
    fn code(&self, lines: &Range<usize>) -> String {
        let all = self.editor.lines();
        let closed = all[lines.end - 1].trim_start().starts_with("```") && lines.len() > 1;
        all[lines.start + 1..if closed { lines.end - 1 } else { lines.end }].join("\n")
    }

    /// Onde fica cada linha no ecrã, a partir de `top` e até encher `height`.
    fn layout(&mut self, bounds: Rect, top: usize, height: i32) -> Vec<Row> {
        let width = text_width(bounds);
        let blocks = notes::blocks(self.editor.lines());
        let mut rows = Vec::new();
        let mut y = TOOLBAR + 14;
        for line in top..blocks.len() {
            let raw = self.is_raw(line);
            let content = notes::read(&self.editor.lines()[line], blocks[line], raw);
            let letters = letter_height(&content.kind);
            let mut parts = notes::wrap(&content.letters, (width / font::width(letters) as i32) as usize - content.indent.min(40));
            let mut tall = parts.len() as i32 * (letters as i32 + 5);
            match &content.kind {
                Kind::Title(_) => tall += if line == 0 { 6 } else { 14 },
                Kind::Picture(path) => {
                    let path = self.resolve(path);
                    if let Some(canvas) = self.photo(&path, width) {
                        tall = canvas.bounds().h + 12;
                        parts.clear();
                    }
                }
                _ => {}
            }
            // Por baixo da última linha do código vê-se o que ele mostrou.
            if let Some((lines, _)) = notes::program_at(self.editor.lines(), &blocks, line).filter(|(lines, _)| line + 1 == lines.end) {
                tall += self.run_of(&lines).map_or(0, |run| run.lines.len().max(1) as i32 * OUTPUT_LINE + 18);
            }
            rows.push(Row { line, y, height: tall, content, parts, raw });
            y += tall;
            if y > TOOLBAR + height {
                break;
            }
        }
        rows
    }

    /// O caminho inteiro de um ficheiro de que a nota fala.
    fn resolve(&self, path: &str) -> String {
        fs::clean(&if path.starts_with('/') { path.to_string() } else { alloc::format!("{}/{path}", self.folder) })
    }

    fn photo(&mut self, path: &str, width: i32) -> Option<&Canvas> {
        if let Some(at) = self.photos.iter().position(|photo| photo.path == path && photo.width == width) {
            return self.photos[at].canvas.as_ref();
        }
        let read = || {
            let data = files::with(|fs| fs.read(path)).ok()?;
            let picture = picture::decode(&data, MAX_DOTS)?;
            let (wide, tall) = (picture.width as i32, picture.height as i32);
            // Só se encolhe, nunca se estica.
            let new_width = wide.min(width).min((i64::from(wide) * i64::from(TALLEST_PICTURE) / i64::from(tall)).max(1) as i32);
            let new_height = (i64::from(tall) * i64::from(new_width) / i64::from(wide)).max(1) as i32;
            Some(Canvas::from_pixels(new_width, new_height, picture.scaled(new_width as usize, new_height as usize, theme::PAPER)))
        };
        self.photos.push(Photo { path: path.to_string(), width, canvas: read() });
        self.photos.last()?.canvas.as_ref()
    }

    /// Anda com a vista até se ver a linha do cursor.
    fn follow(&mut self, bounds: Rect) {
        let line = self.editor.cursor().line;
        if line <= self.editor.top {
            self.editor.top = line;
            return;
        }
        let view = text_area(bounds);
        // Nenhuma linha é mais baixa do que 21 pontos: antes disto não vale a pena procurar.
        self.editor.top = self.editor.top.max(line.saturating_sub((view.h / 21) as usize));
        while self.editor.top < line {
            let rows = self.layout(bounds, self.editor.top, view.h);
            if rows.iter().find(|row| row.line == line).is_some_and(|row| row.y + row.height <= view.bottom()) {
                break;
            }
            self.editor.top += 1;
        }
    }

    fn draw(&mut self, window: &mut Window) {
        window.set_title(&alloc::format!("Notas · {}", self.name.as_deref().unwrap_or("nenhuma")));
        let bounds = window.canvas.bounds();
        let view = text_area(bounds);
        let rows = self.layout(bounds, self.editor.top, view.h);
        let mut glyphs = desktop::glyphs();
        let canvas = &mut window.canvas;
        canvas.fill(bounds, theme::PAPER);
        canvas.set_clip(view);
        self.draw_text(canvas, &mut glyphs, &rows);
        canvas.set_clip(bounds);
        let visible = rows.iter().filter(|row| row.y + row.height <= view.bottom()).count().max(1);
        draw_scroll_bar(canvas, canvas.bounds().w, self.editor.top, visible, self.editor.lines().len());
        self.draw_panel(canvas, &mut glyphs);
        draw_toolbar(canvas, &mut glyphs, &BUTTONS);
        match (&self.asking, &self.message) {
            (Some((_, field)), _) => field.draw(canvas, &mut glyphs),
            (None, Some((text, bad))) => draw_status(canvas, &mut glyphs, text, "", if *bad { theme::WARNING } else { theme::GOOD }),
            (None, None) => {
                let words = self.editor.lines().iter().map(|line| line.split_whitespace().filter(|word| word.contains(char::is_alphanumeric)).count()).sum::<usize>();
                let right = alloc::format!("{words} palavras{}", if self.editor.is_changed() { " •" } else { "" });
                let path = self.name.as_deref().map_or_else(|| "Nova cria uma nota.".to_string(), |name| self.path(name));
                draw_status(canvas, &mut glyphs, &path, &right, theme::DIM);
            }
        }
        drop(glyphs);
        window.show();
    }

    fn draw_panel(&self, canvas: &mut Canvas, glyphs: &mut Glyphs) {
        let bounds = canvas.bounds();
        canvas.fill(Rect::new(0, TOOLBAR, PANEL, bounds.h - TOOLBAR), theme::WINDOW);
        let search = Rect::new(8, TOOLBAR + 6, PANEL - 16, SEARCH - 10);
        if self.filtering {
            canvas.rounded(search.grow(1), 8, theme::ACCENT, 255);
        }
        canvas.rounded(search, 7, theme::PAPER, 255);
        let room = (search.w / 8 - 3) as usize;
        let text = self.filter.text();
        let skip = text.chars().count().saturating_sub(room);
        let shown: String = text.chars().skip(skip).collect();
        let empty = text.is_empty() && !self.filtering;
        let end = canvas.text(glyphs, search.x + 10, search.y + 6, if empty { "Procurar" } else { &shown }, Style::new(16, if empty { theme::DIM } else { theme::TEXT }));
        if self.filtering {
            canvas.fill(Rect::new(end, search.y + 6, 2, 16), theme::ACCENT);
        }
        let entries = self.entries(bounds);
        let back = self.backlinks().len();
        let (listed, links) = entries.split_at(entries.len() - back);
        for (area, name) in listed.iter().chain(links) {
            let open = Some(name) == self.name.as_ref();
            if open {
                canvas.rounded(*area, 6, 0x3f3a78, 255);
            }
            let (done, all) = self.note(name).map_or((0, 0), |note| note.progress);
            let count = if all == 0 { String::new() } else { alloc::format!("{done}/{all}") };
            let style = Style::new(16, if done == all { theme::GOOD } else { theme::DIM });
            canvas.text(glyphs, area.right() - 8 - style.width(&count), area.y + 5, &count, style);
            let room = (area.w - 20 - style.width(&count)) / 8;
            draw_name(canvas, glyphs, area.x + 10, area.y + 5, name, room as usize, if open { 0xffffff } else { theme::TEXT });
        }
        if let Some((first, _)) = links.first() {
            canvas.fill(Rect::new(16, first.y - ENTRY - 4, PANEL - 32, 1), theme::BUTTON);
            canvas.text(glyphs, 18, first.y - ENTRY + 5, "Falam desta", Style::new(16, theme::DIM));
        }
        if listed.is_empty() {
            canvas.text(glyphs, 18, TOOLBAR + SEARCH + 13, "Não há nenhuma.", Style::new(16, theme::DIM));
        }
    }

    fn draw_text(&mut self, canvas: &mut Canvas, glyphs: &mut Glyphs, rows: &[Row]) {
        let bounds = canvas.bounds();
        let width = text_width(bounds);
        let left = PANEL + MARGIN;
        let blocks = notes::blocks(self.editor.lines());
        let selection = self.editor.selection().filter(|_| !self.reading);
        for row in rows {
            let Row { line, content, .. } = row;
            let letters = letter_height(&content.kind);
            let step = font::width(letters) as i32;
            let program = notes::program_at(self.editor.lines(), &blocks, *line);
            let mut y = row.y + if matches!(content.kind, Kind::Title(_)) && *line > 0 { 8 } else { 0 };
            let start = left + content.indent as i32 * step;
            if program.is_some() || content.kind == Kind::Code {
                let tall = row.parts.len() as i32 * (letters as i32 + 5);
                canvas.fill(Rect::new(left - 12, row.y, width + 24, tall), CODE);
            }
            match &content.kind {
                Kind::Item if !row.raw => canvas.circle(start - step * 2 + 4, y + 8, 3, theme::ACCENT),
                Kind::Task(done) if !row.raw => draw_box(canvas, check_box(start, y), *done),
                Kind::Quote if !row.raw => canvas.rounded(Rect::new(left, y, 3, row.height), 1, theme::ACCENT, 255),
                Kind::Rule if !row.raw => canvas.fill(Rect::new(left, y + 10, width, 1), 0x555b72),
                Kind::Picture(path) if row.parts.is_empty() => {
                    let path = self.resolve(path);
                    if let Some(photo) = self.photo(&path, width) {
                        canvas.copy(photo, left, y + 6);
                    }
                }
                _ => {}
            }
            // Num programa, as cores são as do Editor.
            let colored = program.as_ref().and_then(|(_, language)| ending(language)).filter(|_| blocks[*line] == Block::Code);
            let inks = colored.map_or_else(Vec::new, |ending| editor::inks(ending, &self.editor.lines()[*line]));
            let part_of = |place: Place| selection.is_some_and(|(from, to)| from <= place && place < to);
            for part in &row.parts {
                for (index, letter) in content.letters[part.clone()].iter().enumerate() {
                    let x = start + index as i32 * step;
                    if part_of(Place { line: *line, column: letter.column }) {
                        canvas.fill(Rect::new(x, y - 1, step, letters as i32 + 4), 0x3f3a78);
                    }
                    self.draw_letter(canvas, glyphs, (x, y), letters, content, letter, inks.get(letter.column).copied());
                }
                y += letters as i32 + 5;
            }
            if row.raw && !self.filtering && self.asking.is_none() {
                let (part, column) = position(&row.parts, self.editor.cursor().column);
                let top = y - (row.parts.len() - part) as i32 * (letters as i32 + 5);
                canvas.fill(Rect::new(start + column as i32 * step - 1, top - 1, 2, letters as i32 + 4), LINK);
            }
            if let Some((lines, language)) = program {
                let run = self.run_of(&lines);
                if *line == lines.start && ending(&language).is_some() {
                    let live = run.is_some_and(|run| run.live.is_some());
                    let (label, color) = if live { ("Parar", theme::BAD) } else { ("Correr", theme::ACCENT) };
                    draw_button(canvas, glyphs, run_button(row.y, width), label, color, false, 16);
                }
                if let Some(run) = run.filter(|_| line + 1 == lines.end) {
                    let area = Rect::new(left - 12, y, width + 24, row.y + row.height - y - 6);
                    canvas.fill(area, 0x0e1017);
                    canvas.fill(Rect::new(area.x, area.y, 3, area.h), if run.live.is_some() { theme::WARNING } else if run.good { theme::GOOD } else { theme::BAD });
                    let style = Style::new(16, if run.good { theme::TEXT } else { theme::BAD });
                    let quiet = [if run.live.is_some() { "a correr…" } else { "acabou sem mostrar nada" }.to_string()];
                    let (lines, style) = if run.lines.is_empty() { (&quiet[..], Style::new(16, theme::DIM)) } else { (&run.lines[..], style) };
                    for (index, line) in lines.iter().enumerate() {
                        draw_name(canvas, glyphs, left, area.y + 6 + index as i32 * OUTPUT_LINE, line, (width / 8) as usize, style.color);
                    }
                }
            }
        }
    }

    fn draw_letter(&self, canvas: &mut Canvas, glyphs: &mut Glyphs, (x, y): (i32, i32), height: usize, content: &notes::Line, letter: &Letter, ink: Option<Ink>) {
        let look = letter.look;
        let step = font::width(height) as i32;
        let link = look.link.map(|link| &content.links[link]);
        let missing = matches!(link, Some(Target::Note(name)) if self.note(name).is_none());
        let color = match content.kind {
            _ if look.faint => 0x5f667f,
            _ if missing => theme::WARNING,
            _ if link.is_some() => LINK,
            Kind::Task(true) | Kind::Quote => theme::DIM,
            Kind::Title(_) => 0xffffff,
            Kind::Code => ink.map_or(theme::TEXT, ink_color),
            _ if look.code => 0x8fd6a0,
            _ => theme::TEXT,
        };
        if look.code && !matches!(content.kind, Kind::Code | Kind::Fence) {
            canvas.fill(Rect::new(x, y - 1, step, height as i32 + 3), CODE);
        }
        let (shown, _) = editor::shown(letter.letter);
        let style = Style { height, bold: look.bold, color };
        canvas.text(glyphs, x, y, shown.encode_utf8(&mut [0; 4]), style);
        if link.is_some() {
            canvas.fill(Rect::new(x, y + height as i32 + 1, step, 1), color);
        }
        if content.kind == Kind::Task(true) && !look.faint {
            canvas.fill(Rect::new(x, y + height as i32 / 2 + 1, step, 1), color);
        }
    }

    fn follow_link(&mut self, target: &Target) {
        let path = match target {
            Target::Note(name) => return self.create(name, &alloc::format!("# {name}\n\n")),
            Target::Address(address) => return super::open_address(address),
            Target::Pdf(path, page) => return super::open_pdf(&self.resolve(&path), *page),
            Target::File(path) => self.resolve(path),
        };
        // Outra nota desta pasta abre-se aqui.
        let here = path.rsplit_once('/').is_some_and(|(folder, _)| fs::clean(folder) == self.folder);
        match files::with(|fs| fs.stat(&path)) {
            Ok(_) if here && path.ends_with(".md") => self.go_to(share::last_name(&path).trim_end_matches(".md")),
            Ok(node) if node.kind == FileKind::Directory => super::open_folder(&path),
            Ok(_) if rights::language(&path).is_some() => super::run_program(&path),
            Ok(_) => super::open_file(&path),
            Err(error) => self.complain(&alloc::format!("{path}: {}", files::explain(error))),
        }
    }

    /// Corre o bocado de código desta linha, ou para-o se já estiver a correr.
    fn run(&mut self, line: usize) {
        let lines = self.editor.lines();
        let Some((range, language)) = notes::program_at(lines, &notes::blocks(lines), line) else {
            return self.complain("Põe o cursor num bocado de código. O botão Código escreve um.");
        };
        let Some(ending) = ending(&language) else {
            return self.complain("Só corro código marcado com ```vibe, ```asm, ```python ou ```py.");
        };
        let code = self.code(&range);
        if let Some(run) = self.runs.iter().find(|run| run.code == code && run.live.is_some()) {
            return run.stop();
        }
        let folder = fs::clean(&alloc::format!("{}/{PROGRAMS}", self.folder));
        let path = alloc::format!("{folder}/{}{ending}", self.name.as_deref().unwrap_or("nota"));
        let written = files::with(|fs| {
            if fs.stat(&folder).is_err() {
                fs.make_directory(&folder)?;
            }
            fs.write(&path, code.as_bytes())
        });
        if let Err(error) = written {
            return self.complain(files::explain(error));
        }
        let Some(number) = terminal::open(80, 2, self.window) else { return self.complain("Já há terminais a mais a correr.") };
        let job = Arc::new(Job { path, number, window: self.window, done: AtomicBool::new(false), result: Mutex::new((String::new(), false)) });
        let shared = Arc::into_raw(job.clone());
        let Some(task) = scheduler::spawn("código de uma nota", run_code, shared as usize) else {
            drop(unsafe { Arc::from_raw(shared) });
            terminal::close(number);
            return self.complain("Não cabem mais tarefas.");
        };
        self.runs.retain(|run| run.code != code);
        self.runs.push(Run { code, live: Some((job, task)), lines: Vec::new(), good: true });
    }

    /// Troca a linha do cursor por outra.
    fn change_line(&mut self, new: &str) {
        let Place { line, column } = self.editor.cursor();
        let old = self.editor.lines()[line].chars().count();
        let after = old - column;
        self.editor.point(line, 0, false);
        self.editor.point(line, old, true);
        self.editor.insert(new);
        // O cursor fica à mesma distância do fim.
        self.editor.point(line, new.chars().count().saturating_sub(after), false);
    }

    fn tick(&mut self, line: usize) {
        let Some((column, new)) = notes::tick(&self.editor.lines()[line]) else { return };
        let before = self.editor.cursor();
        self.editor.point(line, column, false);
        self.editor.point(line, column + 1, true);
        self.editor.insert(new);
        self.editor.point(before.line, before.column, false);
        self.touched = clock::milliseconds();
    }

    fn export_html(&mut self) {
        let Some(name) = self.name.clone() else { return self.complain("Primeiro cria uma nota."); };
        if !self.save() { return; }
        let html = html_note(&name, &self.editor.text());
        let path = alloc::format!("{}.html", self.path(&name));
        match files::with(|fs| fs.write(&path, html.as_bytes())) {
            Ok(()) => self.say(&alloc::format!("HTML exportado como {}.", share::last_name(&path))),
            Err(error) => self.complain(&alloc::format!("Não exportei: {}", files::explain(error))),
        }
    }

    fn button(&mut self, label: &str) {
        self.asking = None;
        self.message = None;
        match label {
            "←" => self.go_back(),
            "Nova" => self.asking = Some((Asking::New, Field::new("Nome da nota", ""))),
            "Hoje" => {
                let stamp = Date(clock::local()).stamp();
                let day = &stamp[..stamp.len() - 7];
                self.create(day, &alloc::format!("# {day}\n\n"));
            }
            _ if self.name.is_none() => self.complain("Primeiro cria uma nota."),
            "Mudar nome" => self.asking = Some((Asking::Rename, Field::new("Nome novo", self.name.as_deref().unwrap_or_default()))),
            "Apagar" => self.delete(),
            "Exportar HTML" => self.export_html(),
            label => {
                self.reading = false;
                self.touched = clock::milliseconds();
                let line = self.editor.lines()[self.editor.cursor().line].clone();
                match label {
                    "Título" => self.change_line(&notes::with_mark(&line, "# ")),
                    "Lista" => self.change_line(&notes::with_mark(&line, "- ")),
                    "Tarefa" => self.change_line(&notes::with_mark(&line, "- [ ] ")),
                    "Negrito" => {
                        let inside = self.editor.selected().unwrap_or_default();
                        self.editor.insert(&alloc::format!("**{inside}**"));
                        if inside.is_empty() {
                            let Place { line, column } = self.editor.cursor();
                            self.editor.point(line, column - 2, false);
                        }
                    }
                    _ => {
                        let Place { line: at, .. } = self.editor.cursor();
                        self.editor.point(at, usize::MAX, false);
                        self.editor.insert(if line.is_empty() { "```vibe\n\n```\n" } else { "\n```vibe\n\n```\n" });
                        let end = self.editor.cursor().line;
                        self.editor.point(end - 2, 0, false);
                    }
                }
            }
        }
    }

    /// Sobe ou desce uma linha das que se veem, que podem ser várias da mesma.
    fn move_rows(&mut self, down: bool, shift: bool, bounds: Rect) {
        let Place { line, column } = self.editor.cursor();
        let width = text_width(bounds);
        let blocks = notes::blocks(self.editor.lines());
        let parts = |line: usize| {
            let content = notes::read(&self.editor.lines()[line], blocks[line], true);
            notes::wrap(&content.letters, (width / font::width(letter_height(&content.kind)) as i32) as usize)
        };
        let here = parts(line);
        let (part, inside) = position(&here, column);
        let (line, part) = match (down, part) {
            (true, part) if part + 1 < here.len() => (line, here[part + 1].clone()),
            (false, 1..) => (line, here[part - 1].clone()),
            (true, _) if line + 1 < blocks.len() => (line + 1, parts(line + 1)[0].clone()),
            (false, _) if line > 0 => (line - 1, parts(line - 1).pop().unwrap_or(0..0)),
            _ => return,
        };
        // O fim de um bocado que continua é já o princípio do seguinte.
        let last = if part.end < self.editor.lines()[line].chars().count() { part.end - 1 } else { part.end };
        self.editor.point(line, (part.start + inside).min(last), shift);
    }

    fn key(&mut self, key: Key, shift: bool, bounds: Rect) {
        if let Some((asking, mut field)) = self.asking.take() {
            match (field.press(key), asking) {
                (Answer::Waiting, asking) => self.asking = Some((asking, field)),
                (Answer::Done(name), Asking::New) => self.create(&name, &alloc::format!("# {}\n\n", name.trim())),
                (Answer::Done(name), Asking::Rename) => self.rename(&name),
                (Answer::GivenUp, _) => {}
            }
            return;
        }
        self.message = None;
        match key {
            Key::Ctrl('n') => return self.button("Nova"),
            Key::Ctrl('d') => return self.button("Hoje"),
            Key::Ctrl('b') => return self.button("Negrito"),
            Key::Ctrl('t') => return self.button("Tarefa"),
            Key::Ctrl('s') => {
                self.save();
                return;
            }
            Key::Ctrl('r') => return self.run(self.editor.cursor().line),
            Key::Ctrl('f') => {
                self.filtering = true;
                return;
            }
            _ => {}
        }
        if self.filtering {
            match key {
                Key::Escape => (self.filtering, self.filter) = (false, Line::with_text("")),
                Key::Enter => {
                    self.filtering = false;
                    if let Some(name) = self.listed().first().map(|note| note.name.clone()) {
                        self.go_to(&name);
                    }
                }
                key => drop(self.filter.press(key)),
            }
            return;
        }
        if self.name.is_none() {
            return;
        }
        match key {
            Key::Escape if self.reading => self.go_back(),
            Key::Escape => self.reading = true,
            // Enquanto só se lê, as setas andam com o texto.
            Key::Up | Key::Down if self.reading => self.editor.scroll(if key == Key::Up { -1 } else { 1 }),
            Key::PageUp | Key::PageDown if self.reading => self.editor.scroll(if key == Key::PageUp { -15 } else { 15 }),
            Key::Up | Key::Down => self.move_rows(key == Key::Down, shift, bounds),
            key => {
                self.reading = false;
                let revision = self.editor.revision();
                let Place { line, column } = self.editor.cursor();
                let text = &self.editor.lines()[line];
                let blocks = notes::blocks(self.editor.lines());
                let ends = column == text.chars().count() && self.editor.selection().is_none() && blocks[line] == Block::Text;
                match notes::next_mark(text).filter(|_| key == Key::Enter && ends) {
                    // Numa lista, Enter começa outro ponto; num ponto vazio acaba-a.
                    Some(mark) if mark.is_empty() => self.change_line(""),
                    Some(mark) => self.editor.insert(&alloc::format!("\n{mark}")),
                    None => drop(self.editor.press(key, shift, (bounds.h / 24) as usize, &mut clipboard::open())),
                }
                if self.editor.revision() != revision {
                    (self.touched, self.warned) = (clock::milliseconds(), false);
                }
            }
        }
        if !self.reading {
            self.follow(bounds);
        }
    }

    /// Um clique no texto. `select` se é para esticar a seleção até ali.
    fn point(&mut self, x: i32, y: i32, select: bool, bounds: Rect) {
        let rows = self.layout(bounds, self.editor.top, text_area(bounds).h);
        let left = PANEL + MARGIN;
        let Some(row) = rows.iter().find(|row| y < row.y + row.height).or(rows.last()) else { return };
        let letters = letter_height(&row.content.kind) as i32;
        let step = font::width(letters as usize) as i32;
        let start = left + row.content.indent as i32 * step;
        let title = if matches!(row.content.kind, Kind::Title(_)) && row.line > 0 { 8 } else { 0 };
        if !select {
            let blocks = notes::blocks(self.editor.lines());
            if run_button(row.y, text_width(bounds)).contains(x, y) && notes::program_at(self.editor.lines(), &blocks, row.line).is_some_and(|(lines, language)| lines.start == row.line && ending(&language).is_some()) {
                return self.run(row.line);
            }
            if matches!(row.content.kind, Kind::Task(_)) && !row.raw && check_box(start, row.y).grow(4).contains(x, y) {
                return self.tick(row.line);
            }
        }
        let part = ((y - row.y - title) / (letters + 5)).clamp(0, row.parts.len().max(1) as i32 - 1) as usize;
        let range = row.parts.get(part).cloned().unwrap_or(0..0);
        let inside = row.content.letters[range.clone()].get(((x - start) / step).max(0) as usize).filter(|_| x >= start && y < rows.last().map_or(0, |row| row.y + row.height));
        if let Some(target) = inside.and_then(|letter| row.content.links.get(letter.look.link?)).filter(|_| !row.raw && !select) {
            return self.follow_link(&target.clone());
        }
        // Entre duas letras conta a mais perto. Depois da última, é o fim da linha.
        let index = range.start + ((x - start + step / 2) / step).max(0) as usize;
        let column = match row.content.letters.get(index).filter(|_| index < range.end) {
            Some(letter) => letter.column,
            None if range.end < row.content.letters.len() => row.content.letters[range.end - 1].column,
            None if row.content.kind == Kind::Fence => 0,
            None => usize::MAX,
        };
        self.reading = false;
        self.editor.point(row.line, column, select);
    }

    fn press(&mut self, x: i32, y: i32, bounds: Rect) {
        self.message = None;
        if y < TOOLBAR {
            if let Some(label) = toolbar_hit(&BUTTONS, x, y) {
                self.button(label);
                if !self.reading {
                    self.follow(bounds);
                }
            }
            return;
        }
        if y >= bounds.h - STATUS {
            return;
        }
        if x < PANEL {
            self.filtering = y < TOOLBAR + SEARCH;
            if let Some((_, name)) = self.entries(bounds).into_iter().find(|(area, _)| area.contains(x, y)) {
                self.go_to(&name);
            }
            return;
        }
        self.filtering = false;
        if self.name.is_some() {
            self.point(x, y, false, bounds);
        }
    }

    /// Quanto se pode dormir.
    fn pause(&self) -> u64 {
        if self.editor.is_changed() { (self.touched + PAUSE).saturating_sub(clock::milliseconds()).max(10) } else { 1_000 }
    }
}

/// Em que bocado está esta coluna, e a quantas letras do princípio dele.
fn position(parts: &[Range<usize>], column: usize) -> (usize, usize) {
    let part = parts.iter().rposition(|part| part.start <= column).unwrap_or(0);
    (part, column - parts[part].start)
}

fn check_box(start: i32, y: i32) -> Rect {
    Rect::new(start - 24, y, 16, 16)
}

fn draw_box(canvas: &mut Canvas, area: Rect, done: bool) {
    canvas.rounded(area, 4, if done { theme::GOOD } else { 0x6b7290 }, 255);
    if !done {
        canvas.rounded(area.grow(-2), 3, theme::PAPER, 255);
        return;
    }
    for offset in 0..2 {
        canvas.line((area.x + 3, area.y + 7 + offset), (area.x + 6, area.y + 10 + offset), 0x0e1017);
        canvas.line((area.x + 6, area.y + 10 + offset), (area.x + 12, area.y + 4 + offset), 0x0e1017);
    }
}

/// Como acaba o nome de um ficheiro com um bocado de código desta língua, se for das que se correm.
fn ending(language: &str) -> Option<&'static str> {
    match language {
        "vibe" => Some(".vibe"),
        "asm" => Some(".s"),
        "python" | "py" => Some(".py"),
        _ => None,
    }
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn html_inline(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        out.push_str(&escape_html(&rest[..start]));
        let Some(middle) = rest[start + 1..].find("](") else { out.push_str(&escape_html(&rest[start..])); break };
        let middle = start + 1 + middle;
        let Some(close) = rest[middle + 2..].find(')').map(|at| middle + 2 + at) else { out.push_str(&escape_html(&rest[start..])); break };
        let label = escape_html(&rest[start + 1..middle]);
        let target = escape_html(&rest[middle + 2..close]);
        out.push_str(&alloc::format!("<a href=\"{target}\">{label}</a>"));
        rest = &rest[close + 1..];
    }
    if !rest.is_empty() { out.push_str(&escape_html(rest)); }
    out
}

fn html_note(title: &str, text: &str) -> String {
    let mut html = alloc::format!("<!doctype html><html><meta charset=\"utf-8\"><title>{}</title><body>", escape_html(title));
    let lines = text.lines().collect::<Vec<_>>();
    let mut index = 0;
    let mut in_list = false;
    let mut in_code = false;
    while index < lines.len() {
        let line = lines[index];
        let trim = line.trim();
        if trim.starts_with("```") {
            if in_code {
                html.push_str("</code></pre>");
                in_code = false;
            } else {
                if in_list { html.push_str("</ul>"); in_list = false; }
                html.push_str("<pre><code>");
                in_code = true;
            }
            index += 1;
            continue;
        }
        if in_code {
            html.push_str(&escape_html(line));
            html.push('\n');
            index += 1;
            continue;
        }
        if let Some(text) = trim.strip_prefix("# ").or_else(|| trim.strip_prefix("## ")) {
            if in_list { html.push_str("</ul>"); in_list = false; }
            html.push_str(&alloc::format!("<h1>{}</h1>", html_inline(text)));
        } else if let Some(text) = trim.strip_prefix("### ") {
            if in_list { html.push_str("</ul>"); in_list = false; }
            html.push_str(&alloc::format!("<h3>{}</h3>", html_inline(text)));
        } else if let Some(text) = trim.strip_prefix("- [ ] ").or_else(|| trim.strip_prefix("- [x] ")) {
            if !in_list { html.push_str("<ul>"); in_list = true; }
            html.push_str(&alloc::format!("<li>{}</li>", html_inline(text)));
        } else if let Some(text) = trim.strip_prefix("- ") {
            if !in_list { html.push_str("<ul>"); in_list = true; }
            html.push_str(&alloc::format!("<li>{}</li>", html_inline(text)));
        } else if !trim.is_empty() {
            if in_list { html.push_str("</ul>"); in_list = false; }
            html.push_str(&alloc::format!("<p>{}</p>", html_inline(trim)));
        }
        index += 1;
    }
    if in_list { html.push_str("</ul>"); }
    if in_code { html.push_str("</code></pre>"); }
    html.push_str("</body></html>");
    html
}

fn run_button(y: i32, width: i32) -> Rect {
    Rect::new(PANEL + MARGIN + width - 60, y, 66, 21)
}

/// Texto cortado para caber, com reticências.
fn draw_name(canvas: &mut Canvas, glyphs: &mut Glyphs, x: i32, y: i32, text: &str, room: usize, color: Color) {
    let long = text.chars().count() > room;
    let mut shown: String = text.chars().take(if long { room.saturating_sub(1) } else { room }).collect();
    if long {
        shown.push('…');
    }
    canvas.text(glyphs, x, y, &shown, Style::new(16, color));
}

pub extern "C" fn run(argument: usize) {
    let path = take_path(argument);
    let Some(mut window) = Window::open("Notas", 920, 600) else { return };
    let mut state = State::new(window.id(), path);
    let mut clicks = Clicks::default();
    let mut dragging = false;
    loop {
        state.refresh();
        for run in &mut state.runs {
            run.finish();
        }
        state.draw(&mut window);
        let bounds = window.canvas.bounds();
        let jobs: Vec<Arc<Job>> = state.runs.iter().filter_map(|run| run.live.as_ref()).map(|(job, _)| job.clone()).collect();
        let event = window.wait_unless(Some(state.pause()), || jobs.iter().any(|job| job.done.load(Ordering::Acquire)));
        match event {
            None => {}
            Some(Event::Close) => {
                if state.save() || state.name.is_none() {
                    break;
                }
                window.stay_open();
                state.complain("Não consegui guardar a nota. Fechar outra vez deita fora o que mudou.");
                state.draw(&mut window);
                if window.wait(None) == Some(Event::Close) {
                    break;
                }
            }
            Some(Event::Key(key, shift)) => state.key(key, shift, bounds),
            Some(Event::Menu(x, y)) => window.menu(x, y, &desktop::TEXT_MENU),
            Some(Event::Press(x, y)) => {
                state.press(x, y, bounds);
                dragging = x >= PANEL && y >= TOOLBAR && !state.reading;
                if dragging && clicks.is_double(x, y) {
                    state.editor.select_word();
                    dragging = false;
                }
            }
            Some(Event::Drag(x, y)) if dragging => {
                state.point(x, y, true, bounds);
                state.follow(bounds);
            }
            Some(Event::Wheel(steps)) => state.editor.scroll(steps as isize * -3),
            _ => {}
        }
        if state.editor.is_changed() && !state.warned && clock::milliseconds() >= state.touched + PAUSE {
            state.save();
        }
    }
    // Só se desfaz dos terminais quando já ninguém lá puder escrever.
    for run in &mut state.runs {
        while !run.finish() {
            run.stop();
            scheduler::sleep_ms(10);
        }
    }
}
