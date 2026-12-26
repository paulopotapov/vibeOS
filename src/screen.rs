//! O ecrã de um terminal: uma grelha de letras que obedece aos códigos ESC
//! mais usados. Não sabe onde vai ser desenhado.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

/// Quantas linhas que já saíram por cima se podem voltar a ver.
const HISTORY: usize = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub letter: char,
    /// De 0 a 15, como nos terminais; `None` é a cor normal.
    pub ink: Option<u8>,
    pub paper: Option<u8>,
    pub bold: bool,
    pub inverse: bool,
}

const BLANK: Cell = Cell { letter: ' ', ink: None, paper: None, bold: false, inverse: false };

enum Parser {
    Text,
    Escape,
    /// Os números de um código `ESC [`, por ordem, e se começou por `?`.
    Code { values: [u16; 8], count: usize, private: bool },
}

pub struct Screen {
    pub columns: usize,
    pub rows: usize,
    lines: Vec<Vec<Cell>>,
    history: VecDeque<Vec<Cell>>,
    /// Coluna e linha. A coluna pode ser igual a `columns`: a linha está cheia, e
    /// só a próxima letra é que passa para baixo.
    column: usize,
    row: usize,
    style: Cell,
    /// O que estava no ecrã, e onde, quando um programa pediu um só para si.
    behind: Option<(Vec<Vec<Cell>>, usize, usize)>,
    parser: Parser,
    pub cursor_visible: bool,
    /// Mudou desde a última vez que alguém o desenhou.
    pub changed: bool,
}

impl Screen {
    pub fn new(columns: usize, rows: usize) -> Self {
        let (columns, rows) = (columns.max(1), rows.max(1));
        Self {
            columns,
            rows,
            lines: vec![vec![BLANK; columns]; rows],
            history: VecDeque::new(),
            column: 0,
            row: 0,
            style: BLANK,
            behind: None,
            parser: Parser::Text,
            cursor_visible: true,
            changed: true,
        }
    }

    pub fn cursor(&self) -> (usize, usize) {
        (self.column.min(self.columns - 1), self.row)
    }

    /// Quantas linhas há para trás.
    pub fn past(&self) -> usize {
        self.history.len()
    }

    /// A linha `row` do que se vê quando se anda `back` linhas para trás.
    pub fn line(&self, row: usize, back: usize) -> &[Cell] {
        let back = back.min(self.history.len());
        if row < back { &self.history[self.history.len() - back + row] } else { &self.lines[row - back] }
    }

    /// Muda o tamanho. O que se vê continua encostado ao fundo.
    pub fn resize(&mut self, columns: usize, rows: usize) {
        let (columns, rows) = (columns.max(1), rows.max(1));
        while self.lines.len() > rows {
            // Tirar primeiro as linhas vazias abaixo do cursor.
            if self.row + 1 < self.lines.len() {
                self.lines.pop();
            } else {
                self.push_out();
                self.row -= 1;
            }
        }
        while self.lines.len() < rows {
            match self.history.pop_back() {
                Some(line) => {
                    self.lines.insert(0, line);
                    self.row += 1;
                }
                None => self.lines.push(Vec::new()),
            }
        }
        for line in &mut self.lines {
            line.resize(columns, BLANK);
        }
        self.columns = columns;
        self.rows = rows;
        self.column = self.column.min(columns);
        self.changed = true;
    }

    /// A primeira linha vai para o histórico.
    fn push_out(&mut self) {
        let line = self.lines.remove(0);
        if self.history.len() == HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(line);
    }

    fn new_line(&mut self) {
        if self.row + 1 < self.rows {
            self.row += 1;
        } else {
            self.push_out();
            self.lines.push(vec![BLANK; self.columns]);
        }
    }

    pub fn write(&mut self, text: &str) {
        self.changed = true;
        for letter in text.chars() {
            self.push(letter);
        }
    }

    fn push(&mut self, letter: char) {
        match (&mut self.parser, letter) {
            (Parser::Text, '\x1b') => self.parser = Parser::Escape,
            (Parser::Text, letter) => self.put(letter),
            (Parser::Escape, '[') => self.parser = Parser::Code { values: [0; 8], count: 0, private: false },
            (Parser::Escape, _) => self.parser = Parser::Text,
            (Parser::Code { private, .. }, '?') => *private = true,
            (Parser::Code { values, count, .. }, '0'..='9') => {
                let value = &mut values[*count];
                *value = value.saturating_mul(10).saturating_add(letter as u16 - '0' as u16);
            }
            (Parser::Code { count, .. }, ';') => *count = (*count + 1).min(7),
            (Parser::Code { values, count, private }, command) => {
                let (values, count, private) = (*values, *count, *private);
                self.parser = Parser::Text;
                self.obey(command, &values[..=count], private);
            }
        }
    }

    fn put(&mut self, letter: char) {
        match letter {
            '\n' => {
                // As tarefas escrevem só "\n"; o "\r" fica implícito.
                self.column = 0;
                self.new_line();
            }
            '\r' => self.column = 0,
            '\u{8}' => self.column = self.column.min(self.columns - 1).saturating_sub(1),
            '\t' => self.column = (self.column / 4 * 4 + 4).min(self.columns - 1),
            letter if letter.is_control() => {}
            letter => {
                if self.column >= self.columns {
                    self.column = 0;
                    self.new_line();
                }
                self.lines[self.row][self.column] = Cell { letter, ..self.style };
                self.column += 1;
            }
        }
    }

    fn obey(&mut self, command: char, values: &[u16], private: bool) {
        let first = usize::from(values[0]);
        let count = first.max(1);
        let column = self.column.min(self.columns - 1);
        match command {
            'A' => self.row = self.row.saturating_sub(count),
            'B' => self.row = (self.row + count).min(self.rows - 1),
            'C' => self.column = (column + count).min(self.columns - 1),
            'D' => self.column = column.saturating_sub(count),
            'H' | 'f' => {
                self.row = (count - 1).min(self.rows - 1);
                self.column = usize::from(values.get(1).copied().unwrap_or(1).max(1) - 1).min(self.columns - 1);
            }
            'J' => {
                self.erase_line(first);
                let rows = match first {
                    0 => self.row + 1..self.rows,
                    1 => 0..self.row,
                    _ => 0..self.rows,
                };
                self.lines[rows].iter_mut().for_each(|line| line.fill(BLANK));
            }
            'K' => self.erase_line(first),
            'm' => values.iter().for_each(|value| self.set_style(*value)),
            'h' | 'l' if private && first == 25 => self.cursor_visible = command == 'h',
            'h' if private && first == 1049 && self.behind.is_none() => {
                let blank = vec![vec![BLANK; self.columns]; self.rows];
                self.behind = Some((core::mem::replace(&mut self.lines, blank), self.row, self.column));
            }
            'l' if private && first == 1049 => {
                if let Some((lines, row, column)) = self.behind.take() {
                    // O tamanho pode ter mudado entretanto.
                    let (columns, rows) = (self.columns, self.rows);
                    (self.rows, self.columns) = (lines.len(), lines[0].len());
                    (self.lines, self.row, self.column) = (lines, row, column);
                    self.resize(columns, rows);
                }
            }
            _ => {}
        }
    }

    fn erase_line(&mut self, which: usize) {
        let column = self.column.min(self.columns);
        let part = match which {
            0 => column..self.columns,
            1 => 0..(column + 1).min(self.columns),
            _ => 0..self.columns,
        };
        self.lines[self.row][part].fill(BLANK);
    }

    fn set_style(&mut self, value: u16) {
        let color = (value % 10) as u8;
        match value {
            0 => self.style = BLANK,
            1 => self.style.bold = true,
            7 => self.style.inverse = true,
            22 => self.style.bold = false,
            27 => self.style.inverse = false,
            30..=37 => self.style.ink = Some(color),
            39 => self.style.ink = None,
            40..=47 => self.style.paper = Some(color),
            49 => self.style.paper = None,
            90..=97 => self.style.ink = Some(color + 8),
            100..=107 => self.style.paper = Some(color + 8),
            _ => {}
        }
    }
}
