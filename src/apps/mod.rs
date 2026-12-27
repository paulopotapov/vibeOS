//! As apps que vêm com o sistema. Cada uma é uma função que corre na sua tarefa,
//! abre uma janela e acaba quando a fecham.

mod browser;
mod calculator;
mod checker;
mod editor;
mod field;
mod knob;
mod internet;
mod monitor;
mod music;
mod notes;
mod paint;
mod peek;
pub mod pinned;
mod preferences;
pub mod projects;
pub mod question;
mod reader;
mod search;
mod sheet;
mod snake;
mod terminal;
mod walker;

pub use paint::read_picture;
pub use pinned::Pin;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::canvas::{Canvas, Color, Glyphs, Rect, Style};
use crate::desktop::theme;
use crate::editor::Ink;
use crate::fs::{Error, Node};
use crate::picture::Picture;
use crate::{files, log, scheduler};

/// O desenho de um ícone: letras ou uma função que o pinta.
enum Symbol {
    Letters(&'static str),
    Drawing(fn(&mut Canvas, Rect)),
}

pub struct App {
    /// O título das janelas dela começa por isto.
    pub name: &'static str,
    /// Recebe o que lhe pedem para abrir, tal como `start` o embrulha.
    run: extern "C" fn(usize),
    /// Fundo do ícone, em cima e em baixo.
    colors: (Color, Color),
    symbol: Symbol,
}

pub const APPS: [App; 13] = [
    App { name: "Ficheiros", run: browser::run, colors: (0x6fb1ff, 0x2f6fe0), symbol: Symbol::Drawing(browser::draw_icon) },
    App { name: "Navegador", run: internet::run, colors: (0x63d8e8, 0x1f7fc4), symbol: Symbol::Drawing(internet::draw_icon) },
    App { name: "Editor", run: editor::run, colors: (0xa58bff, 0x6a4be0), symbol: Symbol::Drawing(editor::draw_icon) },
    App { name: "Terminal", run: terminal::run, colors: (0x454b66, 0x1c1f2d), symbol: Symbol::Letters(">_") },
    App { name: "Calculadora", run: calculator::run, colors: (0xffab5c, 0xe5632b), symbol: Symbol::Letters("+=") },
    App { name: "Folha", run: sheet::run, colors: (0x7fd65c, 0x2c8a3a), symbol: Symbol::Drawing(sheet::draw_icon) },
    App { name: "Notas", run: notes::run, colors: (0xffe08a, 0xe8a020), symbol: Symbol::Drawing(notes::draw_icon) },
    App { name: "Desenho", run: paint::run, colors: (0xfdfdff, 0xc3cae0), symbol: Symbol::Drawing(paint::draw_icon) },
    App { name: "Música", run: music::run, colors: (0xff7eb6, 0xb8327f), symbol: Symbol::Drawing(music::draw_icon) },
    App { name: "Cobra", run: snake::run, colors: (0x3aa66c, 0x14532f), symbol: Symbol::Drawing(snake::draw_icon) },
    App { name: "Tarefas", run: monitor::run, colors: (0x4fdc9b, 0x178a63), symbol: Symbol::Letters("%") },
    App { name: "Definições", run: preferences::run, colors: (0x9aa3bd, 0x4c546e), symbol: Symbol::Drawing(preferences::draw_icon) },
    App { name: "Projetos", run: projects::run, colors: (0xf08c55, 0xc84b31), symbol: Symbol::Drawing(projects::draw_icon) },
];
/// Fora da barra, porque sem um ficheiro não serve para nada.
static READER_APP: App = App { name: "Leitor", run: reader::run, colors: (0xf4f5fa, 0xc9cfe0), symbol: Symbol::Drawing(reader::draw_icon) };

/// As da barra, e a seguir a elas o leitor.
fn app(index: usize) -> &'static App {
    static ALL: [App; APPS.len()] = APPS;
    ALL.get(index).unwrap_or(&READER_APP)
}

const FILES: usize = 0;
const INTERNET: usize = 1;
const EDITOR: usize = 2;
pub const PROJECTS: usize = APPS.len() - 1;
const TERMINAL: usize = 3;
const CALCULATOR: usize = 4;
const SHEET: usize = 5;
const NOTES: usize = 6;
const PAINT: usize = 7;
const MUSIC: usize = 8;
const READER: usize = APPS.len();

impl App {
    pub fn draw_icon(&self, canvas: &mut Canvas, glyphs: &mut Glyphs, area: Rect) {
        canvas.rounded_gradient(area, 12, self.colors.0, self.colors.1);
        match self.symbol {
            Symbol::Letters(text) => {
                let height = if text.chars().count() > 1 { 26 } else { 34 };
                canvas.centered(glyphs, area, text, Style::new(height, 0xffffff).bold());
            }
            Symbol::Drawing(draw) => draw(canvas, area),
        }
    }
}

/// As cores dos programas, nas apps que os mostram.
fn ink_color(ink: Ink) -> Color {
    match ink {
        Ink::Plain => theme::TEXT,
        Ink::Comment => 0x727a93,
        Ink::Text => 0x8fd6a0,
        Ink::Number => 0xf2b84b,
        Ink::Word => 0xb7a5ff,
    }
}

/// O ícone de uma app noutro tamanho, sobre um fundo desta cor.
fn small_icon(glyphs: &mut Glyphs, index: usize, size: i32, paper: Color) -> Canvas {
    const FULL: i32 = 48;
    let mut canvas = Canvas::new(FULL, FULL);
    canvas.fill(canvas.bounds(), paper);
    app(index).draw_icon(&mut canvas, glyphs, Rect::new(0, 0, FULL, FULL));
    let pixels = canvas.into_pixels().into_iter().map(|dot| dot | 0xff00_0000).collect();
    let picture = Picture { width: FULL as usize, height: FULL as usize, pixels };
    Canvas::from_pixels(size, size, picture.scaled(size as usize, size as usize, paper))
}

/// Abre a app com este número na lista.
pub fn launch(index: usize) {
    start(index, None);
}

/// Abre a janela que procura em todo o lado.
pub fn search() {
    scheduler::spawn("Procurar", run_search, 0);
}

extern "C" fn run_search(_: usize) {
    scheduler::set_expendable();
    search::run();
}

/// Abre a app com este nome, sem ligar a maiúsculas. Falso se não houver.
pub fn launch_named(name: &str) -> bool {
    let index = APPS.iter().position(|app| app.name.to_lowercase() == name.to_lowercase());
    index.map(launch).is_some()
}

/// A app que entende um ficheiro com este nome.
fn app_for(path: &str) -> usize {
    let name = path.to_lowercase();
    match name.rsplit_once('.') {
        Some((_, "bmp")) => PAINT,
        Some((_, "csv" | "tsv")) => SHEET,
        Some((_, "md")) => NOTES,
        Some((_, "html" | "htm" | "png" | "jpg" | "jpeg" | "gif" | "webp")) => INTERNET,
        Some((_, "musica")) => MUSIC,
        Some((_, "pdf")) => READER,
        Some((_, "wav")) => TERMINAL,
        _ => EDITOR,
    }
}

/// Abre um ficheiro na app que o entende.
pub fn open_file(path: &str) {
    start(app_for(path), Some(path));
}

/// Abre no Editor mesmo quando a extensão costuma abrir noutra app.
pub fn open_editor(path: &str) {
    start(EDITOR, Some(path));
}

pub fn open_pdf(path: &str, page: usize) {
    start(READER, Some(&alloc::format!("{path}\n{page}")));
}

/// Mostra uma pasta nos Ficheiros.
pub fn open_folder(path: &str) {
    start(FILES, Some(path));
}

/// Abre uma página local numa janela de pré-visualização.
pub fn preview_html(path: &str) {
    start(INTERNET, Some(&alloc::format!("--preview\n{path}")));
}

pub(crate) const TERMINAL_DIRECTORY: &str = "\u{001e}diretorio:";

/// Abre o Terminal já dentro desta pasta.
pub fn open_terminal_folder(path: &str) {
    start(TERMINAL, Some(&alloc::format!("{TERMINAL_DIRECTORY}{path}")));
}

/// Abre um endereço no navegador.
pub fn open_address(url: &str) {
    start(INTERNET, Some(url));
}

/// Corre um programa num terminal novo.
fn run_program(path: &str) {
    start(TERMINAL, Some(path));
}

pub fn start(index: usize, path: Option<&str>) {
    let app = app(index);
    // A tarefa nova fica com o texto; zero quer dizer que não há nenhum.
    let argument = path.map_or(0, |path| Box::into_raw(Box::new(String::from(path))) as usize);
    // Quem abre a app dá-lhe o número dela e o que há para abrir.
    let request = Box::into_raw(Box::new((index, argument))) as usize;
    if scheduler::spawn(app.name, run, request).is_none() {
        drop(unsafe { Box::from_raw(request as *mut (usize, usize)) });
        drop(take_path(argument));
        let event = log::begin(format_args!("abrir {}", app.name));
        log::finish(event, Err((log::Error::NoRoom, format_args!("nao cabem mais tarefas"))));
    }
}

extern "C" fn run(request: usize) {
    let (index, argument) = *unsafe { Box::from_raw(request as *mut (usize, usize)) };
    scheduler::set_expendable();
    (app(index).run)(argument);
}

/// O que `start` mandou. Só se pode chamar uma vez.
fn take_path(argument: usize) -> Option<String> {
    (argument != 0).then(|| *unsafe { Box::from_raw(argument as *mut String) })
}

/// Guarda um ficheiro e devolve como ele ficou. `None`, sem o guardar, se o que lá está não
/// for o que se conhecia e não se tiver a certeza de o querer trocar.
fn store(path: &str, data: &[u8], known: Option<Node>, sure: bool) -> Result<Option<Node>, Error> {
    files::with(|fs| {
        let now = match fs.stat(path) {
            Ok(node) => Some(node),
            Err(Error::NotFound) => None,
            Err(error) => return Err(error),
        };
        if now.is_some() && now != known && !sure {
            return Ok(None);
        }
        fs.write(path, data)?;
        fs.stat(path).map(Some)
    })
}

/// Um botão com texto. `pressed` escurece-o.
fn draw_button(canvas: &mut Canvas, glyphs: &mut Glyphs, area: Rect, label: &str, color: Color, pressed: bool, height: usize) {
    canvas.rounded(area, 9, color, 255);
    if pressed {
        canvas.rounded(area, 9, 0x000000, 90);
    }
    canvas.centered(glyphs, area, label, Style::new(height, theme::TEXT));
}

const TOOLBAR: i32 = 44;

/// Onde ficam os botões de uma barra no cimo da janela, da esquerda para a direita.
fn toolbar(labels: &[&'static str]) -> Vec<(Rect, &'static str)> {
    let mut x = 10;
    labels
        .iter()
        .map(|label| {
            let area = Rect::new(x, 8, label.chars().count() as i32 * 8 + 24, TOOLBAR - 16);
            x = area.right() + 8;
            (area, *label)
        })
        .collect()
}

fn draw_toolbar(canvas: &mut Canvas, glyphs: &mut Glyphs, labels: &[&'static str]) {
    canvas.fill(Rect::new(0, 0, canvas.bounds().w, TOOLBAR), theme::PANEL);
    for (area, label) in toolbar(labels) {
        draw_button(canvas, glyphs, area, label, theme::BUTTON, false, 16);
    }
}

/// O botão da barra neste sítio.
fn toolbar_hit(labels: &[&'static str], x: i32, y: i32) -> Option<&'static str> {
    toolbar(labels).into_iter().find(|(area, _)| area.contains(x, y)).map(|(_, label)| label)
}

const STATUS: i32 = 28;

/// A faixa do fundo da janela.
fn status_area(bounds: Rect) -> Rect {
    Rect::new(0, bounds.h - STATUS, bounds.w, STATUS)
}

fn draw_status(canvas: &mut Canvas, glyphs: &mut Glyphs, left: &str, right: &str, color: Color) {
    let area = status_area(canvas.bounds());
    let style = Style::new(16, theme::DIM);
    canvas.fill(area, theme::PANEL);
    // O canto da direita é por onde se agarra a janela.
    let end = area.w - style.width(right) - 24;
    let room = ((end - 28) / 8).max(0) as usize;
    let left: String = left.chars().take(room).collect();
    canvas.text(glyphs, 12, area.y + 6, &left, Style { color, ..style });
    canvas.text(glyphs, end, area.y + 6, right, style);
}

/// Dois cliques seguidos no mesmo sítio contam como um duplo clique.
#[derive(Default)]
struct Clicks {
    last: Option<(u64, i32, i32)>,
}

impl Clicks {
    fn is_double(&mut self, x: i32, y: i32) -> bool {
        let now = crate::clock::milliseconds();
        let near = |(time, old_x, old_y): (u64, i32, i32)| now - time < 400 && (old_x - x).abs() < 5 && (old_y - y).abs() < 5;
        if self.last.take().is_some_and(near) {
            return true;
        }
        self.last = Some((now, x, y));
        false
    }
}
