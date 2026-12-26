//! Espreitar: mostra um ficheiro por cima da lista dos Ficheiros, sem abrir nenhuma app.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::ink_color;
use crate::bitmap::{self, Bitmap};
use crate::canvas::{Canvas, Glyphs, Rect, Style};
use crate::desktop::theme;
use crate::editor::{self, Ink};
use crate::fs::Kind;
use crate::picture::reel::Reel;
use crate::picture::{self, Picture};
use crate::{archives, clock, files};

const LINE: i32 = 18;
const LETTER: i32 = 8;
const MARGIN: i32 = 14;
/// Do que for maior do que isto não se mostra nada: demorava.
const MAX_BYTES: u64 = 8 << 20;
const MAX_DOTS: usize = 4_000_000;
/// Uma imagem pequena estica-se até este número de vezes, para se verem os pontos.
const MAX_ZOOM: i32 = 8;

enum Content {
    Picture(Canvas),
    /// Só os programas têm cor, e as linhas deles não se partem.
    Text(Vec<String>, bool),
    Nothing(&'static str),
}

pub struct Peek {
    path: String,
    /// O tamanho para que foi feito e como estava o disco: se mudarem, faz-se outra vez.
    size: (i32, i32),
    generation: u32,
    content: Content,
    details: String,
    /// A imagem, se for das que se mexem, e quando passa à seguinte.
    reel: Option<(Reel, u64)>,
}

impl Peek {
    pub fn new(path: &str, area: Rect) -> Self {
        let generation = files::generation();
        let inside = area.grow(-MARGIN);
        let (content, details) = match look(path, inside) {
            Ok(found) => found,
            Err(reason) => (Content::Nothing(reason), String::new()),
        };
        let mut reel = None;
        if let Content::Picture(_) = content {
            let data = files::with(|fs| fs.read(path)).ok();
            reel = data.and_then(|data| Reel::open(&data, MAX_DOTS)).and_then(|mut reel| {
                let wait = reel.advance()?;
                Some((reel, clock::milliseconds() + u64::from(wait)))
            });
        }
        Self { path: path.to_string(), size: (area.w, area.h), generation, content, details, reel }
    }

    /// Quantos milésimos faltam para a imagem mudar.
    pub fn pause(&self) -> u64 {
        self.reel.as_ref().map_or(u64::MAX, |(_, due)| due.saturating_sub(clock::milliseconds()))
    }

    /// Passa à imagem seguinte, se já for altura. Verdade se mudou.
    pub fn roll(&mut self) -> bool {
        let now = clock::milliseconds();
        let Some((reel, due)) = self.reel.as_mut().filter(|(_, due)| *due <= now) else { return false };
        let Some(wait) = reel.advance() else {
            self.reel = None;
            return false;
        };
        *due = now + u64::from(wait);
        let inside = Rect::new(0, 0, self.size.0, self.size.1).grow(-MARGIN);
        self.content = Content::Picture(fitted(reel.picture(), inside));
        true
    }

    pub fn is_fresh(&self, path: &str, area: Rect) -> bool {
        self.path == path && self.size == (area.w, area.h) && self.generation == files::generation()
    }

    /// O que se diz na faixa do fundo.
    pub fn details(&self) -> &str {
        &self.details
    }

    pub fn draw(&self, canvas: &mut Canvas, glyphs: &mut Glyphs, area: Rect) {
        canvas.fill(area, theme::PAPER);
        let inside = area.grow(-MARGIN);
        match &self.content {
            Content::Picture(picture) => {
                let size = picture.bounds();
                canvas.copy(picture, area.x + (area.w - size.w) / 2, area.y + (area.h - size.h) / 2);
            }
            Content::Text(lines, is_program) => {
                for (line, y) in lines.iter().zip((inside.y..).step_by(LINE as usize)) {
                    let inks = if *is_program { editor::inks(&self.path, line) } else { Vec::new() };
                    for (column, letter) in line.chars().enumerate().take((inside.w / LETTER) as usize) {
                        let (letter, _) = editor::shown(letter);
                        let color = ink_color(inks.get(column).copied().unwrap_or(Ink::Plain));
                        let x = inside.x + column as i32 * LETTER;
                        canvas.text(glyphs, x, y, letter.encode_utf8(&mut [0; 4]), Style::new(16, color));
                    }
                }
            }
            Content::Nothing(reason) => canvas.centered(glyphs, area, reason, Style::new(16, theme::DIM)),
        }
    }
}

fn look(path: &str, inside: Rect) -> Result<(Content, String), &'static str> {
    let rows = (inside.h / LINE).max(1) as usize;
    let node = files::with(|fs| fs.stat(path)).map_err(files::explain)?;
    if node.kind == Kind::Directory {
        let entries = files::with(|fs| fs.list(path)).map_err(files::explain)?;
        let names = entries.iter().map(|entry| match entry.node.kind {
            Kind::Directory => alloc::format!("{}/", entry.name),
            Kind::File => entry.name.clone(),
        });
        return Ok(listed(names, entries.len(), rows, "Esta pasta está vazia."));
    }
    if node.size > MAX_BYTES {
        return Err("É demasiado grande para espreitar.");
    }
    let lower = path.to_lowercase();
    if lower.ends_with(".zip") {
        let entries = archives::list(path)?;
        return Ok(listed(entries.iter().map(|entry| entry.path.clone()), entries.len(), rows, "Este .zip está vazio."));
    }
    let data = files::with(|fs| fs.read(path)).map_err(files::explain)?;
    let bitmap = |Bitmap { width, height, pixels }| {
        // Um BMP não tem partes transparentes.
        let pixels = pixels.into_iter().map(|dot| dot | 0xff00_0000).collect();
        Picture { width, height, pixels }
    };
    if let Some(picture) = picture::decode(&data, MAX_DOTS).or_else(|| bitmap::decode(&data).map(bitmap)) {
        let details = alloc::format!("{} × {}", picture.width, picture.height);
        return Ok((Content::Picture(fitted(&picture, inside)), details));
    }
    let text = core::str::from_utf8(&data).ok().filter(|text| !text.contains('\0')).ok_or("Isto não é texto nem uma imagem que eu conheça.")?;
    if text.is_empty() {
        return Err("Este ficheiro está vazio.");
    }
    let count = text.lines().count();
    let is_program = editor::is_program(path);
    let columns = if is_program { usize::MAX } else { (inside.w / LETTER).max(1) as usize };
    let lines = text.lines().flat_map(|line| broken(line, columns)).take(rows).collect();
    Ok((Content::Text(lines, is_program), alloc::format!("{count} {}", if count == 1 { "linha" } else { "linhas" })))
}

fn listed(names: impl Iterator<Item = String>, count: usize, rows: usize, empty: &'static str) -> (Content, String) {
    if count == 0 {
        return (Content::Nothing(empty), String::new());
    }
    (Content::Text(names.take(rows).collect(), false), alloc::format!("{count} {}", if count == 1 { "coisa" } else { "coisas" }))
}

/// Parte uma linha em bocados com esta largura, se puder ser num espaço.
fn broken(line: &str, columns: usize) -> Vec<String> {
    let letters: Vec<char> = line.chars().collect();
    let mut pieces = Vec::new();
    let mut rest = &letters[..];
    while rest.len() > columns {
        let end = rest[..=columns].iter().rposition(|letter| *letter == ' ').filter(|end| *end > 0).unwrap_or(columns);
        pieces.push(rest[..end].iter().collect());
        rest = &rest[end..];
        rest = rest.strip_prefix(&[' ']).unwrap_or(rest);
    }
    pieces.push(rest.iter().collect());
    pieces
}

/// A imagem no tamanho em que cabe. As pequenas esticam-se um número certo de vezes, para
/// os pontos ficarem todos iguais.
fn fitted(picture: &Picture, inside: Rect) -> Canvas {
    let (width, height) = (picture.width as i32, picture.height as i32);
    let zoom = (inside.w / width).min(inside.h / height).min(MAX_ZOOM);
    let (width, height) = if zoom >= 1 {
        (width * zoom, height * zoom)
    } else if i64::from(width) * i64::from(inside.h) > i64::from(height) * i64::from(inside.w) {
        (inside.w, (height * inside.w / width).max(1))
    } else {
        ((width * inside.h / height).max(1), inside.h)
    };
    Canvas::from_pixels(width, height, picture.scaled(width as usize, height as usize, theme::PAPER))
}
