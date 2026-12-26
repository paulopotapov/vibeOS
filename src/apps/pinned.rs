//! Os programas que o utilizador pôs na barra de baixo, ao pé das apps. Correm sem
//! terminal à vista, como elas.

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::run_program;
use crate::canvas::{Canvas, Glyphs, Rect, Style};
use crate::fs::Error;
use crate::picture::{self, Picture};
use crate::scheduler::{self, Id};
use crate::{desktop, files, log, pins, profile, settings, shell, terminal};

const SETTING: &str = "barra";
/// O tamanho da imagem dentro do ícone, e quantos pontos pode ter a original.
const PICTURE: i32 = 34;
const MAX_DOTS: usize = 1 << 20;
const PAPER: u32 = 0x2f3550;

pub struct Pin {
    pub path: String,
    pub name: String,
    picture: Option<Canvas>,
    /// As vezes que se abriu e que ainda podem estar a correr.
    pub tasks: Vec<Id>,
}

impl Pin {
    fn new(path: String) -> Self {
        let (folder, file) = path.rsplit_once('/').unwrap_or(("", &path));
        let source = read(&path).unwrap_or_default();
        let file = file.trim_end_matches(".vibe").trim_end_matches(".s");
        let name = pins::title(&source).unwrap_or(file).chars().take(24).collect();
        // Uma imagem com o mesmo nome do programa ganha às que ele usa.
        let own = alloc::format!("{file}.png");
        let picture = [Some(own.as_str()), pins::picture(&source)].into_iter().flatten().find_map(|name| {
            let path = if name.starts_with('/') { name.to_string() } else { alloc::format!("{folder}/{name}") };
            small(&picture::decode(&files::with(|fs| fs.read(&path)).ok()?, MAX_DOTS)?)
        });
        Self { path, name, picture, tasks: Vec::new() }
    }

    pub fn draw_icon(&self, canvas: &mut Canvas, glyphs: &mut Glyphs, area: Rect) {
        match &self.picture {
            Some(picture) => {
                let size = picture.bounds();
                canvas.rounded(area, 12, PAPER, 255);
                canvas.copy(picture, area.x + (area.w - size.w) / 2, area.y + (area.h - size.h) / 2);
            }
            None => {
                let (top, bottom) = pins::colors(&self.name);
                canvas.rounded_gradient(area, 12, top, bottom);
                canvas.centered(glyphs, area, &pins::letters(&self.name), Style::new(26, 0xffffff).bold());
            }
        }
    }

    pub fn is_running(&self) -> bool {
        self.tasks.iter().any(|task| scheduler::is_alive(*task))
    }
}

/// A imagem à medida do ícone, sem a esticar.
fn small(picture: &Picture) -> Option<Canvas> {
    let (width, height) = (picture.width as i32, picture.height as i32);
    let longest = width.max(height);
    let (w, h) = ((width * PICTURE / longest).max(1), (height * PICTURE / longest).max(1));
    Some(Canvas::from_pixels(w, h, picture.scaled(w as usize, h as usize, PAPER)))
}

fn read(path: &str) -> Result<String, Error> {
    files::with(|fs| fs.read(path)).map(|data| String::from_utf8_lossy(&data).into_owned())
}

/// Vai buscar às definições os que lá estão.
pub fn load() {
    show(&pins::read(&settings::get(SETTING).unwrap_or_default()));
}

fn show(paths: &[String]) {
    desktop::set_pins(paths.iter().cloned().map(Pin::new).collect());
}

fn keep(paths: &[String]) -> Result<(), &'static str> {
    settings::set(SETTING, &pins::written(paths)).map_err(files::explain)?;
    show(paths);
    Ok(())
}

pub fn is_pinned(path: &str) -> bool {
    desktop::pins().iter().any(|other| other == path)
}

pub fn pin(path: &str) -> Result<(), &'static str> {
    let mut paths = desktop::pins();
    if !pins::is_fine(path) {
        return Err("só dá para programas .vibe ou .s");
    }
    files::with(|fs| fs.stat(path)).map_err(files::explain)?;
    if is_pinned(path) {
        return Ok(());
    }
    if paths.len() == pins::MAX {
        return Err("a barra já está cheia; tira de lá outro primeiro");
    }
    paths.push(path.to_string());
    keep(&paths)
}

pub fn unpin(path: &str) -> Result<(), &'static str> {
    let mut paths = desktop::pins();
    let before = paths.len();
    paths.retain(|other| other != path);
    if paths.len() == before {
        return Err("esse programa não está na barra");
    }
    keep(&paths)
}

/// Guarda os programas pela ordem em que estão agora na barra.
pub fn arrange() -> Result<(), &'static str> {
    settings::set(SETTING, &pins::written(&desktop::pins())).map_err(files::explain)
}

/// Um ficheiro ou uma pasta mudou de nome: quem está na barra vai atrás.
pub fn renamed(from: &str, to: &str) {
    let old = desktop::pins();
    let new: Vec<String> = old.iter().map(|path| pins::renamed(path, from, to).unwrap_or_else(|| path.clone())).collect();
    if new != old {
        // Se não der para guardar, ao abri-lo diz-se que já não existe.
        let _ = keep(&new);
    }
}

/// Corre um programa como se fosse uma app.
pub fn launch(path: &str) {
    let source = match read(path) {
        Ok(source) => source,
        Err(error) => return desktop::notify(format_args!("{path}: {}", files::explain(error))),
    };
    if !pins::has_window(&source) {
        return run_program(path);
    }
    let request = Box::into_raw(Box::new(path.to_string()));
    match scheduler::spawn("programa da barra", run, request as usize) {
        Some(task) => desktop::pin_started(path, task),
        None => {
            drop(unsafe { Box::from_raw(request) });
            let event = log::begin(format_args!("abrir {path}"));
            log::finish(event, Err((log::Error::NoRoom, format_args!("nao cabem mais tarefas"))));
        }
    }
}

extern "C" fn run(request: usize) {
    let path = *unsafe { Box::from_raw(request as *mut String) };
    let Some(number) = terminal::open(80, 2, 0) else {
        return desktop::notify(format_args!("Já há programas a mais a correr."));
    };
    scheduler::set_terminal(number);
    let (text, good) = shell::run_quietly(&path);
    terminal::close(number);
    desktop::pin_ended(scheduler::current_id());
    if !good {
        let name = path.rsplit('/').next().unwrap_or(&path);
        let known = files::with(|fs| fs.stat(&path)).ok();
        match profile::of(&path).and_then(|profile| profile.failure(&path, known)) {
            Some((line, reason)) => desktop::notify(format_args!("{name}, linha {}: {}", line + 1, reason.lines().next().unwrap_or(""))),
            None => {
                let reason = text.lines().map(str::trim).rfind(|line| !line.is_empty()).unwrap_or("parou");
                desktop::notify(format_args!("{name}: {reason}"));
            }
        }
    }
}
