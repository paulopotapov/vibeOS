//! O texto que se está a editar: cursor, seleção, desfazer e procurar. Não sabe
//! onde é mostrado; o editor do terminal e o da janela usam os dois isto.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::keys::Key;

/// Um sítio entre duas letras. A coluna conta letras, não bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Place {
    pub line: usize,
    pub column: usize,
}

/// Uma troca de texto, com o que é preciso para a desfazer.
struct Edit {
    at: Place,
    removed: String,
    inserted: String,
    /// Onde estava o cursor antes.
    before: Place,
}

const INDENT: usize = 4;
/// Quantas trocas se podem desfazer.
const MAX_UNDO: usize = 2_000;

pub struct Editor {
    lines: Vec<String>,
    cursor: Place,
    /// Onde começou a seleção; o outro lado é o cursor.
    anchor: Option<Place>,
    /// Coluna a que o cursor tenta voltar quando sobe e desce.
    wanted: usize,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// O que se escrever a seguir junta-se à última troca.
    typing: bool,
    /// Quantas trocas havia quando se guardou; `None` se já não dá para lá voltar.
    saved: Option<usize>,
    /// Muda sempre que o texto muda.
    revision: u64,
    /// A primeira linha e a primeira coluna que se veem.
    pub top: usize,
    pub left: usize,
}

/// Onde começa, em bytes, a letra com este número.
fn byte(line: &str, column: usize) -> usize {
    line.char_indices().nth(column).map_or(line.len(), |(at, _)| at)
}

fn length(line: &str) -> usize {
    line.chars().count()
}

fn is_word(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

impl Editor {
    /// Uma tabulação ou um `\r` fica como está, a contar como uma letra: guardar um
    /// ficheiro só muda o que se editou.
    pub fn new(text: &str) -> Self {
        Self {
            lines: text.split('\n').map(String::from).collect(),
            cursor: Place::default(),
            anchor: None,
            wanted: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            typing: false,
            saved: Some(0),
            revision: 0,
            top: 0,
            left: 0,
        }
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn cursor(&self) -> Place {
        self.cursor
    }

    pub fn is_changed(&self) -> bool {
        self.saved != Some(self.undo.len())
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn mark_saved(&mut self) {
        self.saved = Some(self.undo.len());
        self.typing = false;
    }

    /// Princípio e fim do que está selecionado.
    pub fn selection(&self) -> Option<(Place, Place)> {
        let anchor = self.anchor.filter(|anchor| *anchor != self.cursor)?;
        Some((anchor.min(self.cursor), anchor.max(self.cursor)))
    }

    pub fn selected(&self) -> Option<String> {
        self.selection().map(|(from, to)| self.part(from, to))
    }

    fn part(&self, from: Place, to: Place) -> String {
        let cut = |line: usize, from: usize, to: usize| {
            let line = &self.lines[line];
            &line[byte(line, from)..byte(line, to)]
        };
        if from.line == to.line {
            return cut(from.line, from.column, to.column).to_string();
        }
        let mut text = cut(from.line, from.column, usize::MAX).to_string();
        for line in &self.lines[from.line + 1..to.line] {
            text.push('\n');
            text.push_str(line);
        }
        text.push('\n');
        text.push_str(cut(to.line, 0, to.column));
        text
    }

    fn end(&self) -> Place {
        let line = self.lines.len() - 1;
        Place { line, column: length(&self.lines[line]) }
    }

    /// O sítio mais perto deste que existe mesmo.
    fn nearest(&self, place: Place) -> Place {
        let line = place.line.min(self.lines.len() - 1);
        Place { line, column: place.column.min(length(&self.lines[line])) }
    }

    /// Onde acaba `text` se começar em `at`.
    fn after(at: Place, text: &str) -> Place {
        match text.rsplit_once('\n') {
            None => Place { line: at.line, column: at.column + length(text) },
            Some((before, last)) => Place { line: at.line + before.matches('\n').count() + 1, column: length(last) },
        }
    }

    /// Troca o que está entre os dois sítios por `text`. Não fica no desfazer.
    fn swap(&mut self, from: Place, to: Place, text: &str) {
        self.revision += 1;
        let tail_line = &self.lines[to.line];
        let tail = tail_line[byte(tail_line, to.column)..].to_string();
        let start = byte(&self.lines[from.line], from.column);
        self.lines[from.line].truncate(start);
        let mut parts = text.split('\n');
        self.lines[from.line].push_str(parts.next().unwrap_or(""));
        let mut new: Vec<String> = parts.map(String::from).collect();
        new.last_mut().unwrap_or(&mut self.lines[from.line]).push_str(&tail);
        self.lines.splice(from.line + 1..to.line + 1, new);
    }

    fn replace(&mut self, from: Place, to: Place, text: &str) {
        let removed = self.part(from, to);
        if removed.is_empty() && text.is_empty() {
            return;
        }
        self.swap(from, to, text);
        // Se o que se guardou ficou num caminho que se abandona, perde-se.
        if self.saved.is_some_and(|saved| saved > self.undo.len()) {
            self.saved = None;
        }
        self.redo.clear();
        let single = removed.is_empty() && length(text) == 1 && text != "\n";
        let joined = match self.undo.last_mut() {
            // Escrever uma palavra desfaz-se de uma vez, não letra a letra.
            Some(last) if self.typing && single && Self::after(last.at, &last.inserted) == from && text != " " => {
                last.inserted.push_str(text);
                true
            }
            _ => false,
        };
        if joined && self.saved == Some(self.undo.len()) {
            self.saved = None;
        }
        if !joined {
            if self.undo.len() == MAX_UNDO {
                self.undo.remove(0);
                self.saved = self.saved.and_then(|saved| saved.checked_sub(1));
            }
            self.undo.push(Edit { at: from, removed, inserted: text.to_string(), before: self.cursor });
        }
        self.typing = single;
        self.go_to(Self::after(from, text));
    }

    fn go_to(&mut self, place: Place) {
        self.cursor = place;
        self.anchor = None;
        self.wanted = place.column;
    }

    /// Escreve no sítio do cursor, por cima do que estiver selecionado.
    pub fn insert(&mut self, text: &str) {
        let (from, to) = self.selection().unwrap_or((self.cursor, self.cursor));
        self.replace(from, to, text);
    }

    /// Troca o texto todo de uma vez: um só desfazer volta atrás.
    pub fn replace_all(&mut self, text: &str) {
        self.typing = false;
        self.replace(Place::default(), self.end(), text);
        self.typing = false;
    }

    /// Troca umas letras de uma linha por outras. Com `again`, a última troca nunca existiu:
    /// quem puxa por um número faz muitas e quer desfazê-las de uma vez.
    pub fn adjust(&mut self, line: usize, from: usize, to: usize, text: &str, again: bool) {
        if again {
            self.undo_once();
        }
        self.typing = false;
        self.replace(self.nearest(Place { line, column: from }), self.nearest(Place { line, column: to }), text);
        self.typing = false;
    }

    fn undo_once(&mut self) {
        let Some(edit) = self.undo.pop() else { return };
        self.swap(edit.at, Self::after(edit.at, &edit.inserted), &edit.removed);
        self.go_to(edit.before);
        self.redo.push(edit);
    }

    fn redo_once(&mut self) {
        let Some(edit) = self.redo.pop() else { return };
        self.swap(edit.at, Self::after(edit.at, &edit.removed), &edit.inserted);
        self.go_to(Self::after(edit.at, &edit.inserted));
        self.undo.push(edit);
    }

    fn previous(&self, place: Place) -> Place {
        match (place.line, place.column) {
            (0, 0) => place,
            (line, 0) => Place { line: line - 1, column: length(&self.lines[line - 1]) },
            (line, column) => Place { line, column: column - 1 },
        }
    }

    fn next(&self, place: Place) -> Place {
        if place.column < length(&self.lines[place.line]) {
            Place { column: place.column + 1, ..place }
        } else if place.line + 1 < self.lines.len() {
            Place { line: place.line + 1, column: 0 }
        } else {
            place
        }
    }

    /// Quantos espaços tem uma linha antes da primeira letra.
    fn indent(&self, line: usize) -> usize {
        self.lines[line].chars().take_while(|letter| *letter == ' ').count()
    }

    fn move_to(&mut self, place: Place, select: bool) {
        self.typing = false;
        let anchor = if select { self.anchor.or(Some(self.cursor)) } else { None };
        self.go_to(place);
        self.anchor = anchor;
    }

    fn move_lines(&mut self, lines: isize, select: bool) {
        let wanted = self.wanted;
        let line = self.cursor.line.saturating_add_signed(lines);
        self.move_to(self.nearest(Place { line, column: wanted }), select);
        self.wanted = wanted;
    }

    /// Põe o cursor num sítio, por exemplo onde se carregou com o rato.
    pub fn point(&mut self, line: usize, column: usize, select: bool) {
        self.move_to(self.nearest(Place { line, column }), select);
    }

    /// Seleciona a palavra debaixo do cursor.
    pub fn select_word(&mut self) {
        let letters: Vec<char> = self.lines[self.cursor.line].chars().collect();
        let at = self.cursor.column.min(letters.len());
        let from = letters[..at].iter().rposition(|letter| !is_word(*letter)).map_or(0, |index| index + 1);
        let to = letters[at..].iter().position(|letter| !is_word(*letter)).map_or(letters.len(), |index| at + index);
        self.move_to(Place { column: from, ..self.cursor }, false);
        self.move_to(Place { column: to, ..self.cursor }, true);
    }

    /// Avança ou recua as linhas selecionadas.
    fn shift_lines(&mut self, from: Place, to: Place, back: bool) {
        // Uma linha onde só chega o fim da seleção não conta.
        let last = if to.column == 0 && to.line > from.line { to.line - 1 } else { to.line };
        let shifted: Vec<String> = (from.line..=last)
            .map(|line| {
                let text = &self.lines[line];
                if back {
                    text[self.indent(line).min(INDENT)..].to_string()
                } else if text.is_empty() {
                    String::new()
                } else {
                    alloc::format!("{:INDENT$}{text}", "")
                }
            })
            .collect();
        let start = Place { line: from.line, column: 0 };
        let end = Place { line: last, column: length(&self.lines[last]) };
        self.replace(start, end, &shifted.join("\n"));
        self.anchor = Some(start);
    }

    /// `page` é quantas linhas se veem. Devolve falso se a tecla não lhe diz nada.
    pub fn press(&mut self, key: Key, shift: bool, page: usize, clipboard: &mut String) -> bool {
        // O Ctrl+Backspace chega como Ctrl+W, e aqui apaga como o Backspace.
        let key = if key == Key::Ctrl('w') { Key::Backspace } else { key };
        let Place { line, column } = self.cursor;
        match key {
            Key::Char(letter) => self.insert(letter.encode_utf8(&mut [0; 4])),
            Key::Enter => {
                // A linha nova começa alinhada com esta, e mais dentro a seguir a `{`.
                let (from, _) = self.selection().unwrap_or((self.cursor, self.cursor));
                let text = &self.lines[from.line];
                let opens = text[..byte(text, from.column)].trim_end().ends_with(['{', '(', '[', ':']);
                let indent = self.indent(from.line).min(from.column) + if opens { INDENT } else { 0 };
                self.insert(&alloc::format!("\n{:indent$}", ""));
            }
            Key::Tab => match self.selection() {
                Some((from, to)) if shift || from.line != to.line => self.shift_lines(from, to, shift),
                None if shift => self.shift_lines(self.cursor, self.cursor, true),
                _ => {
                    let spaces = INDENT - column % INDENT;
                    self.insert(&"    "[..spaces]);
                }
            },
            Key::Backspace | Key::Delete => {
                let (from, to) = self.selection().unwrap_or_else(|| match key {
                    // Nos espaços do princípio da linha, apaga um avanço de cada vez.
                    Key::Backspace if column > 0 && column <= self.indent(line) => {
                        (Place { line, column: (column - 1) / INDENT * INDENT }, self.cursor)
                    }
                    Key::Backspace => (self.previous(self.cursor), self.cursor),
                    _ => (self.cursor, self.next(self.cursor)),
                });
                self.replace(from, to, "");
            }
            Key::Left => match self.selection() {
                Some((from, _)) if !shift => self.move_to(from, false),
                _ => self.move_to(self.previous(self.cursor), shift),
            },
            Key::Right => match self.selection() {
                Some((_, to)) if !shift => self.move_to(to, false),
                _ => self.move_to(self.next(self.cursor), shift),
            },
            Key::Up => self.move_lines(-1, shift),
            Key::Down => self.move_lines(1, shift),
            Key::PageUp => self.move_lines(-(page.max(2) as isize - 1), shift),
            Key::PageDown => self.move_lines(page.max(2) as isize - 1, shift),
            Key::Home => {
                // Primeiro ao princípio do texto, depois ao princípio da linha.
                let indent = self.indent(line);
                self.move_to(Place { line, column: if column == indent { 0 } else { indent } }, shift);
            }
            Key::End => self.move_to(Place { line, column: length(&self.lines[line]) }, shift),
            Key::Ctrl('z') if shift => self.redo_once(),
            Key::Ctrl('z') => self.undo_once(),
            Key::Ctrl('y') => self.redo_once(),
            Key::Ctrl('a') => {
                self.move_to(Place::default(), false);
                self.move_to(self.end(), true);
            }
            Key::Ctrl('c') => match self.selected() {
                Some(text) => *clipboard = text,
                None => return false,
            },
            Key::Ctrl('x') => match self.selected() {
                Some(text) => {
                    *clipboard = text;
                    self.insert("");
                }
                None => return false,
            },
            Key::Ctrl('v') => self.insert(&clipboard.clone()),
            // Apaga a linha toda.
            Key::Ctrl('k') => {
                let start = Place { line, column: 0 };
                let to = self.next(Place { line, column: length(&self.lines[line]) });
                self.replace(start, to, "");
            }
            _ => return false,
        }
        if matches!(key, Key::Ctrl('z' | 'y')) {
            self.typing = false;
        }
        true
    }

    /// Seleciona o próximo sítio, a seguir ao cursor, onde está `wanted`. Depois
    /// do fim continua no princípio. Não liga a maiúsculas.
    pub fn find(&mut self, wanted: &str) -> bool {
        let lower = |text: &str| text.chars().map(|letter| letter.to_lowercase().next().unwrap_or(letter)).collect::<Vec<char>>();
        let wanted = lower(wanted);
        if wanted.is_empty() {
            return false;
        }
        let start = self.selection().map_or(self.cursor, |(from, _)| self.next(from));
        for step in 0..=self.lines.len() {
            let line = (start.line + step) % self.lines.len();
            let letters = lower(&self.lines[line]);
            let from = if step == 0 { start.column } else { 0 };
            let found = (from..letters.len()).find(|at| letters[*at..].starts_with(&wanted));
            if let Some(column) = found {
                self.move_to(Place { line, column }, false);
                self.move_to(Place { line, column: column + wanted.len() }, true);
                return true;
            }
        }
        false
    }

    /// Anda com a vista até o cursor caber nela.
    pub fn follow(&mut self, columns: usize, rows: usize) {
        let Place { line, column } = self.cursor;
        self.top = self.top.clamp((line + 1).saturating_sub(rows), line);
        self.left = self.left.clamp((column + 1).saturating_sub(columns), column);
    }

    /// Anda com a vista sem mexer no cursor.
    pub fn scroll(&mut self, lines: isize) {
        self.top = self.top.saturating_add_signed(lines).min(self.lines.len() - 1);
    }
}

/// O que é cada letra de um programa, para lhe dar cor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Plain,
    Comment,
    Text,
    Number,
    Word,
}

const WORDS: &[&str] = &[
    // Rust
    "as", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn", "for", "if", "impl", "in",
    "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super",
    "trait", "true", "type", "unsafe", "use", "where", "while",
    // A linguagem do vibeOS
    "bool", "float", "int", "not", "or", "text",
];

const PYTHON_WORDS: &[&str] = &[
    "and", "as", "assert", "break", "class", "continue", "def", "del", "elif", "else", "except", "False", "finally",
    "for", "from", "global", "if", "import", "in", "is", "lambda", "None", "not", "or", "pass", "raise", "return",
    "True", "try", "while", "with", "yield",
];

/// Se vale a pena dar cor a um ficheiro com este nome.
pub fn is_program(name: &str) -> bool {
    [".rs", ".s", ".S", ".asm", ".vibe", ".py"].iter().any(|end| name.ends_with(end))
}

/// A cor de cada letra de uma linha. Olha só para a linha, por isso não sabe de
/// comentários que ocupam várias.
pub fn inks(name: &str, line: &str) -> Vec<Ink> {
    let letters: Vec<char> = line.chars().collect();
    let is_vibe = name.ends_with(".vibe");
    let is_python = name.ends_with(".py");
    // Em Assembly o que conta é o sítio: a instrução é a primeira palavra, ou a que vem
    // depois do nome desse sítio.
    let is_assembly = crate::assembly::is_assembly(name);
    let mut fresh = true;
    let mut inks = Vec::with_capacity(letters.len());
    while inks.len() < letters.len() {
        let at = inks.len();
        let rest = &letters[at..];
        let (len, ink) = match rest[0] {
            '/' if !is_python && rest.get(1) == Some(&'/') => (rest.len(), Ink::Comment),
            '#' if is_vibe || is_python => (rest.len(), Ink::Comment),
            '#' if letters[..at].iter().all(|letter| *letter == ' ') && rest.get(1) == Some(&' ') => (rest.len(), Ink::Comment),
            '"' => {
                let mut end = 1;
                while end < rest.len() && rest[end] != '"' {
                    end += if rest[end] == '\\' { 2 } else { 1 };
                }
                ((end + 1).min(rest.len()), Ink::Text)
            }
            '\'' if is_python => {
                let mut end = 1;
                while end < rest.len() && rest[end] != '\'' {
                    end += if rest[end] == '\\' { 2 } else { 1 };
                }
                ((end + 1).min(rest.len()), Ink::Text)
            }
            '\'' if rest.get(2) == Some(&'\'') => (3, Ink::Text),
            letter if is_word(letter) => {
                let len = rest.iter().position(|letter| !is_word(*letter)).unwrap_or(rest.len());
                let word: String = rest[..len].iter().collect();
                let ink = if letter.is_ascii_digit() {
                    Ink::Number
                } else if is_assembly {
                    // `volta:`, `conta .req x19` e `LARGURA = 80` dão um nome a uma coisa.
                    let after: String = rest[len..].iter().skip_while(|letter| **letter == ' ').take(4).collect();
                    let is_name = after.starts_with([':', '=']) || after == ".req";
                    let ink = if fresh && !is_name { Ink::Word } else { Ink::Plain };
                    fresh = fresh && is_name;
                    ink
                } else if is_python {
                    if PYTHON_WORDS.contains(&word.as_str()) { Ink::Word } else { Ink::Plain }
                } else if WORDS.contains(&word.as_str()) {
                    Ink::Word
                } else {
                    Ink::Plain
                };
                (len, ink)
            }
            // `.text` e `b.eq` são uma palavra só.
            '.' if is_assembly && fresh => (1, Ink::Word),
            '.' if is_assembly && at > 0 && inks[at - 1] == Ink::Word && is_word(letters[at - 1]) => {
                fresh = true;
                (1, Ink::Word)
            }
            ';' if is_assembly => {
                fresh = true;
                (1, Ink::Plain)
            }
            _ => (1, Ink::Plain),
        };
        inks.resize(at + len, ink);
    }
    inks
}

/// Como se mostra uma letra, e se está ali em vez de outra que não se vê.
pub fn shown(letter: char) -> (char, bool) {
    match letter {
        '\t' => ('→', true),
        letter if letter.is_control() => ('·', true),
        letter => (letter, false),
    }
}
