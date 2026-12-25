//! Os pedidos que um programa pode fazer ao kernel. Tudo o que vem dele pode ser
//! mentira: cada endereço é confirmado antes de se lhe tocar.

use alloc::string::String;
use alloc::vec::Vec;
use core::mem::ManuallyDrop;

use crate::abi::*;
use crate::canvas::{Canvas, Rect, Style};
use crate::desktop::{self, Event, Window};
use crate::fs;
use crate::keys::Key;
use crate::line::History;
use crate::program::{self, Frame, Program};
use crate::terminal::{self, Keyboard};
use crate::{clock, files, scheduler};

/// O maior texto, nome ou bocado de ficheiro que se aceita de uma vez.
const MAX_TEXT: usize = 64 << 10;
const MAX_FILE: usize = 16 << 20;

type Answer = Result<i64, i64>;

/// Um erro dos ficheiros, no número que os programas conhecem.
fn code(error: fs::Error) -> i64 {
    match error {
        fs::Error::NotFound => NOT_FOUND,
        fs::Error::Full | fs::Error::TooBig => NO_ROOM,
        _ => REFUSED,
    }
}

pub fn answer(frame: &mut Frame) -> i64 {
    let Some(program) = scheduler::program() else { return REFUSED };
    let [a, b, c, d, e, f, ..] = frame.x;
    let result = match frame.x[8] {
        EXIT => {
            program.exit(a as i64);
            program.close_window();
            scheduler::unprotect();
            scheduler::task_exit()
        }
        WRITE => program.text(a, b).map(|text| {
            terminal::write_str(&text);
            0
        }),
        READ_LINE => read_line(program, a, b),
        SLEEP => {
            let deadline = scheduler::deadline(a.min(1 << 40));
            while !scheduler::is_doomed() && scheduler::wait_until(deadline) {}
            Ok(0)
        }
        TIME => Ok(clock::milliseconds() as i64),
        MEMORY => program.grow(a as usize).map(|address| address as i64).ok_or(NO_ROOM),
        ARGUMENTS => program.arguments.clone().pipe(|text| program.give(text.as_bytes(), a, b)),
        FILE_READ => program.path(a, b).and_then(|path| {
            let data = files::with(|fs| {
                if fs.stat(&path)?.size > MAX_FILE as u64 {
                    return Err(fs::Error::TooBig);
                }
                fs.read(&path)
            });
            program.give(&data.map_err(code)?, c, d)
        }),
        FILE_WRITE => program.path(a, b).and_then(|path| {
            let data = program.copy(c, d, MAX_FILE)?;
            files::with(|fs| fs.write(&path, &data)).map_err(code)?;
            Ok(0)
        }),
        WINDOW_OPEN => window_open(program, a, b, c, d),
        WINDOW_EVENT => window_event(program, a),
        WINDOW_SHOW => program.window().map(|window| {
            window.show();
            0
        }),
        DRAW => draw(program, a, (b as i32, (b >> 32) as i32), (c as i32, (c >> 32) as i32), d as u32 & 0xff_ffff, e, f),
        RANDOM => Ok((clock::random() >> 1) as i64),
        CODE => program.copy(a, b, MAX_FILE).and_then(|code| {
            program.add_code(&code).map(|address| address as i64).ok_or(NO_ROOM)
        }),
        STACK_LIMIT => Ok(program::STACK_BOTTOM as i64),
        DATE => Ok(clock::date() as i64),
        _ => Err(BAD_ARGUMENT),
    };
    result.unwrap_or_else(|error| error)
}

/// Para escrever contas da esquerda para a direita.
trait Pipe: Sized {
    fn pipe<T>(self, action: impl FnOnce(Self) -> T) -> T {
        action(self)
    }
}
impl Pipe for String {}

impl Program {
    /// Copia memória do programa para o kernel.
    fn copy(&self, address: u64, len: u64, limit: usize) -> Result<Vec<u8>, i64> {
        let len = len as usize;
        if len > limit {
            return Err(BAD_ARGUMENT);
        }
        let mut data = Vec::new();
        data.try_reserve_exact(len).map_err(|_| NO_ROOM)?;
        self.space.read(address as usize, len, |part| data.extend_from_slice(part)).ok_or(BAD_ARGUMENT)?;
        Ok(data)
    }

    fn text(&self, address: u64, len: u64) -> Result<String, i64> {
        String::from_utf8(self.copy(address, len, MAX_TEXT)?).map_err(|_| BAD_ARGUMENT)
    }

    /// O nome de um ficheiro, a contar da pasta do programa.
    fn path(&self, address: u64, len: u64) -> Result<String, i64> {
        let name = self.text(address, len)?;
        Ok(fs::clean(&if name.starts_with('/') { name } else { alloc::format!("{}/{name}", self.directory) }))
    }

    /// Entrega ao programa o que couber de `data`. Devolve o tamanho de tudo.
    fn give(&mut self, data: &[u8], address: u64, room: u64) -> Answer {
        let count = data.len().min(room as usize);
        self.space.write(address as usize, &data[..count]).ok_or(BAD_ARGUMENT)?;
        Ok(data.len() as i64)
    }

    fn window(&mut self) -> Result<&mut Window, i64> {
        self.window.as_deref_mut().ok_or(REFUSED)
    }
}

fn read_line(program: &mut Program, address: u64, room: u64) -> Answer {
    let line = Keyboard::default().read_line("", &History::EMPTY);
    match line {
        Some(line) => program.give(line.as_bytes(), address, room),
        None => Err(INTERRUPTED),
    }
}

fn window_open(program: &mut Program, title: u64, len: u64, width: u64, height: u64) -> Answer {
    let title = program.text(title, len)?;
    if program.window.is_some() || !desktop::is_running() {
        return Err(REFUSED);
    }
    if !(40..=4096).contains(&width) || !(40..=4096).contains(&height) {
        return Err(BAD_ARGUMENT);
    }
    let title: String = title.chars().filter(|letter| !letter.is_control()).take(80).collect();
    let window = Window::open(&title, width as i32, height as i32).ok_or(REFUSED)?;
    program.window = Some(ManuallyDrop::new(window));
    Ok(0)
}

fn window_event(program: &mut Program, timeout: u64) -> Answer {
    let window = program.window()?;
    let event = match window.wait_unless(Some(timeout.min(1 << 40)), scheduler::is_doomed) {
        None => 0,
        Some(Event::Key(key, shift)) => event(EVENT_KEY, key_number(key) as i32, shift.into()),
        Some(Event::Press(x, y)) => event(EVENT_PRESS, x, y),
        Some(Event::Drag(x, y)) => event(EVENT_DRAG, x, y),
        Some(Event::Release(x, y)) => event(EVENT_RELEASE, x, y),
        Some(Event::Wheel(steps)) => event(EVENT_WHEEL, steps, 0),
        Some(Event::Resized) => {
            let size = window.canvas.bounds();
            event(EVENT_RESIZED, size.w, size.h)
        }
        Some(Event::Close) => event(EVENT_CLOSE, 0, 0),
    };
    Ok(event as i64)
}

fn key_number(key: Key) -> u32 {
    match key {
        Key::Char(letter) => letter.into(),
        Key::Ctrl(letter) => KEY_CTRL + letter as u32,
        Key::Enter => KEY_ENTER,
        Key::Tab => KEY_TAB,
        Key::Backspace => KEY_BACKSPACE,
        Key::Delete => KEY_DELETE,
        Key::Escape => KEY_ESCAPE,
        Key::Up => KEY_UP,
        Key::Down => KEY_DOWN,
        Key::Left => KEY_LEFT,
        Key::Right => KEY_RIGHT,
        Key::Home => KEY_HOME,
        Key::End => KEY_END,
        Key::PageUp => KEY_PAGE_UP,
        Key::PageDown => KEY_PAGE_DOWN,
    }
}

fn draw(program: &mut Program, shape: u64, (x, y): (i32, i32), (w, h): (i32, i32), color: u32, data: u64, len: u64) -> Answer {
    // Números enormes fariam as contas do desenho dar a volta.
    if [x, y, w, h].iter().any(|value| value.unsigned_abs() > 1 << 15) {
        return Err(BAD_ARGUMENT);
    }
    let area = Rect::new(x, y, w, h);
    match shape {
        TEXT => {
            let text = program.text(data, len)?;
            if !(6..=200).contains(&h) {
                return Err(BAD_ARGUMENT);
            }
            let mut glyphs = desktop::glyphs();
            program.window()?.canvas.text(&mut glyphs, x, y, &text, Style::new(h as usize, color));
        }
        PIXELS => {
            if area.is_empty() || len != w as u64 * h as u64 {
                return Err(BAD_ARGUMENT);
            }
            let data = program.copy(data, len * 4, MAX_FILE)?;
            let mut pixels = Vec::new();
            pixels.try_reserve_exact(len as usize).map_err(|_| NO_ROOM)?;
            pixels.extend(data.chunks_exact(4).map(|dot| u32::from_le_bytes([dot[0], dot[1], dot[2], 0])));
            program.window()?.canvas.copy(&Canvas::from_pixels(w, h, pixels), x, y);
        }
        FILL => program.window()?.canvas.fill(area, color),
        ROUNDED => program.window()?.canvas.rounded(area, 8, color, 255),
        CIRCLE if w >= 0 => program.window()?.canvas.circle(x, y, w, color),
        LINE => program.window()?.canvas.line((x, y), (w, h), color),
        _ => return Err(BAD_ARGUMENT),
    }
    Ok(0)
}
