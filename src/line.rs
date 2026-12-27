//! Uma linha a ser escrita: o cursor anda, as setas trazem as linhas anteriores.

use alloc::string::String;
use alloc::vec::Vec;

use crate::keys::Key;

const MAX_LINE: usize = 1000;
const MAX_HISTORY: usize = 50;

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

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn clear(&mut self) {
        self.lines.clear();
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

struct Search {
    query: String,
    saved_text: String,
    saved_cursor: usize,
    found: Option<usize>,
}

pub struct Line<'a> {
    text: String,
    /// Em bytes, sempre entre dois caracteres.
    cursor: usize,
    history: &'a History,
    /// Posição no histórico; no fim dele está a linha nova.
    position: usize,
    draft: String,
    search: Option<Search>,
}

impl<'a> Line<'a> {
    pub fn new(history: &'a History) -> Self {
        Self { text: String::new(), cursor: 0, history, position: history.lines.len(), draft: String::new(), search: None }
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

    pub fn searching(&self) -> bool {
        self.search.is_some()
    }

    pub fn search_query(&self) -> Option<&str> {
        self.search.as_ref().map(|search| search.query.as_str())
    }

    /// A palavra acabada no cursor: onde começa, o texto, e se é a primeira.
    pub fn word(&self) -> (usize, &str, bool) {
        let before = &self.text[..self.cursor];
        let start = before.rfind(char::is_whitespace).map_or(0, |at| {
            at + before[at..].chars().next().map_or(0, char::len_utf8)
        });
        let first = self.text[..start].trim().is_empty();
        (start, &self.text[start..self.cursor], first)
    }

    /// Substitui a palavra acabada no cursor por uma das sugestões.
    pub fn complete(&mut self, candidates: &[String]) -> Change {
        let (start, word, _) = self.word();
        let matching: Vec<&String> = candidates.iter().filter(|candidate| candidate.starts_with(word)).collect();
        if matching.is_empty() {
            return Change::Nothing;
        }
        let chosen = if matching.len() == 1 {
            matching[0].clone()
        } else {
            let mut prefix = matching[0].clone();
            for candidate in &matching[1..] {
                while !candidate.starts_with(&prefix) {
                    if prefix.pop().is_none() {
                        break;
                    }
                }
            }
            if prefix.len() <= word.len() || prefix == word {
                return Change::Nothing;
            }
            prefix
        };
        if chosen == word {
            return Change::Nothing;
        }
        self.text.replace_range(start..self.cursor, &chosen);
        self.cursor = start + chosen.len();
        Change::Redraw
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

    fn history_match(&self, query: &str, before: usize) -> Option<usize> {
        let wanted = query.to_lowercase();
        let limit = before.min(self.history.lines.len());
        (0..limit).rev().find(|index| {
            let line = &self.history.lines[*index];
            wanted.is_empty() || line.to_lowercase().contains(&wanted)
        })
    }

    fn preview_search(&mut self) -> Change {
        let Some(search) = self.search.as_ref() else { return Change::Nothing };
        if let Some(line) = search.found.and_then(|index| self.history.lines.get(index)).cloned() {
            self.text = line;
            self.cursor = self.text.len();
        } else {
            self.text = search.saved_text.clone();
            self.cursor = search.saved_cursor;
        }
        Change::Redraw
    }

    fn set_search_query(&mut self, query: String) -> Change {
        let found = self.history_match(&query, self.history.lines.len());
        if let Some(search) = self.search.as_mut() {
            search.query = query;
            search.found = found;
        }
        self.preview_search()
    }

    fn start_search(&mut self) -> Change {
        let saved_text = core::mem::take(&mut self.text);
        let saved_cursor = self.cursor;
        let found = self.history_match("", self.history.lines.len());
        self.search = Some(Search { query: String::new(), saved_text, saved_cursor, found });
        self.preview_search()
    }

    fn press_search(&mut self, key: Key) -> Change {
        match key {
            Key::Enter => {
                let search = self.search.take().unwrap();
                let matched = search.found.and_then(|index| self.history.lines.get(index)).cloned();
                if let Some(line) = matched {
                    self.text = line;
                    self.cursor = self.text.len();
                } else {
                    self.text = search.saved_text;
                    self.cursor = search.saved_cursor;
                }
                Change::Done
            }
            Key::Escape => {
                let search = self.search.take().unwrap();
                self.text = search.saved_text;
                self.cursor = search.saved_cursor;
                Change::Redraw
            }
            Key::Ctrl('c') => Change::Cancel,
            Key::Char(letter) => {
                let mut query = self.search.as_ref().unwrap().query.clone();
                if query.chars().count() >= 200 {
                    return Change::Nothing;
                }
                query.push(letter);
                self.set_search_query(query)
            }
            Key::Backspace => {
                let mut query = self.search.as_ref().unwrap().query.clone();
                if query.pop().is_none() {
                    return Change::Nothing;
                }
                self.set_search_query(query)
            }
            Key::Ctrl('r') | Key::Up => {
                let query = self.search.as_ref().unwrap().query.clone();
                let before = match self.search.as_ref().unwrap().found {
                    Some(index) => index,
                    None => self.history.lines.len(),
                };
                if let Some(found) = self.history_match(&query, before) {
                    self.search.as_mut().unwrap().found = Some(found);
                }
                self.preview_search()
            }
            Key::Down => {
                let query = self.search.as_ref().unwrap().query.clone();
                let current = self.search.as_ref().unwrap().found;
                if let Some(current) = current {
                    let next = (current + 1..self.history.lines.len()).find(|index| {
                        let wanted = query.to_lowercase();
                        wanted.is_empty() || self.history.lines[*index].to_lowercase().contains(&wanted)
                    });
                    self.search.as_mut().unwrap().found = next.or(Some(current));
                }
                self.preview_search()
            }
            _ => Change::Nothing,
        }
    }

    pub fn press(&mut self, key: Key) -> Change {
        if self.search.is_some() {
            return self.press_search(key);
        }
        let next = self.cursor + self.text[self.cursor..].chars().next().map_or(0, char::len_utf8);
        let previous = self.cursor - self.before().map_or(0, char::len_utf8);
        match key {
            Key::Enter => Change::Done,
            Key::Ctrl('c') => Change::Cancel,
            Key::Ctrl('r') => self.start_search(),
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
