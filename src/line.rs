//! Uma linha a ser escrita: o cursor anda, as setas trazem as linhas anteriores.

use alloc::string::String;
use alloc::vec::Vec;

use crate::keys::Key;

const MAX_LINE: usize = 1000;
const MAX_HISTORY: usize = 100;

#[derive(Default)]
pub struct History {
    lines: Vec<String>,
}

impl History {
    pub const EMPTY: Self = Self { lines: Vec::new() };

    /// Guarda a linha, a não ser que seja igual à última.
    pub fn add(&mut self, line: &str) {
        if line.trim().is_empty() || self.lines.last().is_some_and(|last| last == line) {
            return;
        }
        if self.lines.len() == MAX_HISTORY {
            self.lines.remove(0);
        }
        self.lines.push(String::from(line));
    }
}

/// O que fazer depois de uma tecla.
#[derive(Debug, PartialEq)]
pub enum Change {
    Nothing,
    /// O carácter entrou no fim: basta mostrá-lo.
    Append(char),
    /// Mostrar a linha outra vez.
    Redraw,
    Done,
    /// Ctrl+C: deitar a linha fora.
    Cancel,
}

pub struct Line<'a> {
    text: String,
    /// Em bytes, sempre entre dois caracteres.
    cursor: usize,
    history: &'a History,
    /// Posição no histórico; no fim dele está a linha nova.
    position: usize,
    draft: String,
}

impl<'a> Line<'a> {
    pub fn new(history: &'a History) -> Self {
        Self { text: String::new(), cursor: 0, history, position: history.lines.len(), draft: String::new() }
    }

    /// Uma linha que já começa com texto, sem histórico.
    pub fn with_text(text: &str) -> Line<'static> {
        static NO_HISTORY: History = History::EMPTY;
        Line { text: String::from(text), cursor: text.len(), ..Line::new(&NO_HISTORY) }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn finish(self) -> String {
        self.text
    }

    /// Quantos caracteres há depois do cursor.
    pub fn after_cursor(&self) -> usize {
        self.text[self.cursor..].chars().count()
    }

    /// Põe o cursor antes das últimas `after` letras.
    #[allow(dead_code)] // Só o navegador deixa pôr o cursor com o rato.
    pub fn place(&mut self, after: usize) {
        let count = self.text.chars().count().saturating_sub(after);
        self.cursor = self.text.char_indices().nth(count).map_or(self.text.len(), |(at, _)| at);
    }

    fn before(&self) -> Option<char> {
        self.text[..self.cursor].chars().next_back()
    }

    fn go_to(&mut self, position: usize) -> Change {
        if position > self.history.lines.len() || position == self.position {
            return Change::Nothing;
        }
        if self.position == self.history.lines.len() {
            self.draft = core::mem::take(&mut self.text);
        }
        self.position = position;
        self.text = self.history.lines.get(position).unwrap_or(&self.draft).clone();
        self.cursor = self.text.len();
        Change::Redraw
    }

    fn move_to(&mut self, cursor: usize) -> Change {
        if cursor == self.cursor {
            return Change::Nothing;
        }
        self.cursor = cursor;
        Change::Redraw
    }

    fn delete(&mut self, from: usize, to: usize) -> Change {
        if from == to {
            return Change::Nothing;
        }
        self.text.replace_range(from..to, "");
        self.cursor = from;
        Change::Redraw
    }

    pub fn press(&mut self, key: Key) -> Change {
        let next = self.cursor + self.text[self.cursor..].chars().next().map_or(0, char::len_utf8);
        let previous = self.cursor - self.before().map_or(0, char::len_utf8);
        match key {
            Key::Enter => Change::Done,
            Key::Ctrl('c') => Change::Cancel,
            Key::Char(letter) if self.text.len() + letter.len_utf8() <= MAX_LINE => {
                self.text.insert(self.cursor, letter);
                self.cursor += letter.len_utf8();
                if self.cursor == self.text.len() { Change::Append(letter) } else { Change::Redraw }
            }
            Key::Backspace => self.delete(previous, self.cursor),
            Key::Delete | Key::Ctrl('d') => self.delete(self.cursor, next),
            Key::Left | Key::Ctrl('b') => self.move_to(previous),
            Key::Right | Key::Ctrl('f') => self.move_to(next),
            Key::Home | Key::Ctrl('a') => self.move_to(0),
            Key::End | Key::Ctrl('e') => self.move_to(self.text.len()),
            Key::Ctrl('u') => self.delete(0, self.cursor),
            Key::Ctrl('k') => self.delete(self.cursor, self.text.len()),
            Key::Ctrl('w') => {
                let before = self.text[..self.cursor].trim_end();
                let word = before.char_indices().rev().find(|(_, letter)| letter.is_whitespace());
                self.delete(word.map_or(0, |(at, space)| at + space.len_utf8()), self.cursor)
            }
            Key::Up | Key::Ctrl('p') => self.go_to(self.position.wrapping_sub(1)),
            Key::Down | Key::Ctrl('n') => self.go_to(self.position + 1),
            _ => Change::Nothing,
        }
    }
}
