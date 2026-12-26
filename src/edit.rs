//! O editor dentro de um terminal. Funciona também pela porta série.

use alloc::borrow::ToOwned;
use alloc::string::String;
use core::fmt::Write;

use crate::editor::{self, Editor, Ink};
use crate::fs::Error;
use crate::keys::Key;
use crate::line::{Change, Line};
use crate::terminal::{self, Keyboard};
use crate::{clipboard, files, scheduler, show};

/// Abre um ficheiro, que pode ainda não existir. O erro é `None` se não for texto.
pub fn run(path: &str) -> Result<(), Option<Error>> {
    let text = match files::with(|fs| fs.read(path)) {
        Ok(data) => String::from_utf8(data).map_err(|_| None)?,
        Err(Error::NotFound) => String::new(),
        Err(error) => return Err(Some(error)),
    };
    terminal::set_raw();
    let mut view = View {
        editor: Editor::new(&text),
        path,
        size: terminal::size(),
        message: "Ctrl+S guarda  Ctrl+Q sai  Ctrl+F procura  Ctrl+Z desfaz".to_owned(),
        asking: false,
    };
    terminal::write_str("\x1b[?1049h");
    view.edit();
    terminal::write_str("\x1b[0m\x1b[?1049l");
    Ok(())
}

struct View<'a> {
    editor: Editor,
    path: &'a str,
    size: (usize, usize),
    message: String,
    /// `message` é uma pergunta: ocupa a linha toda.
    asking: bool,
}

impl View<'_> {
    fn edit(&mut self) {
        let mut keyboard = Keyboard::default();
        let mut wanted = String::new();
        let mut leaving = false;
        loop {
            // Uma janela pode mudar de tamanho a meio.
            if let Some(size) = terminal::with_screen(scheduler::terminal(), |screen| (screen.columns, screen.rows)) {
                self.size = size;
            }
            self.draw();
            let key = keyboard.read();
            self.message.clear();
            let sure = core::mem::take(&mut leaving);
            match key {
                Key::Ctrl('q') if self.editor.is_changed() && !sure => {
                    leaving = true;
                    self.message.push_str("Ha coisas por guardar. Ctrl+S guarda; Ctrl+Q outra vez deita fora.");
                }
                Key::Ctrl('q') => return,
                Key::Ctrl('s') => {
                    let text = self.editor.text();
                    self.message.push_str(match files::with(|fs| fs.write(self.path, text.as_bytes())) {
                        Ok(()) => {
                            self.editor.mark_saved();
                            "Guardado."
                        }
                        Err(error) => files::explain(error),
                    });
                }
                Key::Ctrl('f') => {
                    if let Some(text) = self.ask(&mut keyboard, "Procurar: ", &wanted) {
                        wanted = text;
                        self.find(&wanted);
                    }
                }
                Key::Ctrl('g') => self.find(&wanted),
                key => {
                    let page = self.size.1 - 1;
                    self.editor.press(key, keyboard.shift(), page, &mut clipboard::open());
                }
            }
        }
    }

    fn find(&mut self, wanted: &str) {
        self.message.push_str(if self.editor.find(wanted) { "Ctrl+G procura o seguinte." } else { "Nao encontrei." });
    }

    /// Faz uma pergunta na última linha. `None` se desistirem.
    fn ask(&mut self, keyboard: &mut Keyboard, question: &str, before: &str) -> Option<String> {
        let mut line = Line::with_text(before);
        self.asking = true;
        let answer = loop {
            self.message = alloc::format!("{question}{}", line.text());
            self.draw();
            let column = question.chars().count() + line.text().chars().count() - line.after_cursor();
            show!("\x1b[{};{}H", self.size.1, column + 2);
            match keyboard.read() {
                Key::Escape => break None,
                key => match line.press(key) {
                    Change::Done => break Some(line.finish()),
                    Change::Cancel => break None,
                    _ => {}
                },
            }
        };
        self.asking = false;
        self.message.clear();
        answer
    }

    fn draw(&mut self) {
        let (columns, rows) = (self.size.0, self.size.1 - 1);
        self.editor.follow(columns, rows);
        let editor = &self.editor;
        let selection = editor.selection();
        let colorful = editor::is_program(self.path);
        // Tudo de uma vez, para não se ver a meio.
        let mut out = String::from("\x1b[?25l\x1b[H");
        for row in editor.top..editor.top + rows {
            let mut style = (Ink::Plain, false);
            out.push_str("\x1b[0m");
            match editor.lines().get(row) {
                None => out.push_str("\x1b[90m~"),
                Some(line) => {
                    let inks = if colorful { editor::inks(self.path, line) } else { alloc::vec::Vec::new() };
                    for (column, letter) in line.chars().enumerate().skip(editor.left).take(columns) {
                        let place = editor::Place { line: row, column };
                        let new = (
                            inks.get(column).copied().unwrap_or(Ink::Plain),
                            selection.is_some_and(|(from, to)| from <= place && place < to),
                        );
                        if new != style {
                            style = new;
                            let _ = write!(out, "\x1b[0;{}m{}", color(new.0), if new.1 { "\x1b[7m" } else { "" });
                        }
                        out.push(editor::shown(letter).0);
                    }
                }
            }
            out.push_str("\x1b[0m\x1b[K\r\n");
        }
        let cursor = editor.cursor();
        let changed = if editor.is_changed() { " *" } else { "" };
        let status = if self.asking {
            alloc::format!(" {}", self.message)
        } else {
            alloc::format!(" {}{changed}  {}:{}  {}", self.path, cursor.line + 1, cursor.column + 1, self.message)
        };
        let status: String = status.chars().take(columns - 1).collect();
        let _ = write!(
            out,
            "\x1b[7m{status:0$}\x1b[0m\x1b[{1};{2}H\x1b[?25h",
            columns - 1,
            cursor.line - editor.top + 1,
            cursor.column - editor.left + 1,
        );
        terminal::write_str(&out);
    }
}

fn color(ink: Ink) -> u8 {
    match ink {
        Ink::Plain => 39,
        Ink::Comment => 90,
        Ink::Text => 32,
        Ink::Number => 33,
        Ink::Word => 35,
    }
}
