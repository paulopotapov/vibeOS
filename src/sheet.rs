//! Uma folha de cálculo: células com texto, números ou contas como `=soma(A1:A9)*2`.
//! Guarda-se em CSV, que as outras folhas também abrem.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::calc::{self, Answer, Names, Number};

/// Linha e coluna, a contar do zero.
pub type Place = (usize, usize);

pub const ROWS: usize = 9_999;
pub const COLUMNS: usize = 26 * 27;
const MAX_UNDO: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Number(Number),
    Error(String),
}

type Changes = Vec<(Place, String)>;

pub struct Sheet {
    /// O que está escrito em cada célula. As vazias não estão cá.
    cells: BTreeMap<Place, String>,
    values: BTreeMap<Place, Value>,
    undo: Vec<Changes>,
    redo: Vec<Changes>,
    /// O que separa as colunas no ficheiro.
    separator: char,
    changed: bool,
}

/// O nome de uma célula, como `B3`.
pub fn name((row, column): Place) -> String {
    alloc::format!("{}{}", column_name(column), row + 1)
}

pub fn column_name(column: usize) -> String {
    let letter = |index: usize| char::from(b'A' + (index % 26) as u8);
    match column {
        0..26 => letter(column).to_string(),
        _ => [letter(column / 26 - 1), letter(column)].iter().collect(),
    }
}

/// A célula com este nome.
fn place(name: &str) -> Option<Place> {
    let digits = name.find(|letter: char| !letter.is_ascii_alphabetic())?;
    let (letters, row) = name.split_at(digits);
    if !(1..=2).contains(&letters.len()) || row.len() > 4 || !row.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    let column = letters.bytes().fold(0, |column, letter| column * 26 + usize::from(letter.to_ascii_uppercase() - b'A') + 1) - 1;
    let row: usize = row.parse().ok()?;
    (row > 0).then(|| (row - 1, column))
}

/// Um número escrito à mão, com ponto ou com vírgula.
fn number(text: &str) -> Option<Number> {
    let text = text.trim();
    let good = text.bytes().all(|letter| b"0123456789+-.,eE".contains(&letter)) && text.bytes().any(|letter| letter.is_ascii_digit());
    if !good || text.starts_with(['e', 'E']) {
        return None;
    }
    let text = text.replacen(',', ".", 1);
    text.parse().map(Number::Whole).ok().or_else(|| text.parse().ok().filter(|value: &f64| value.is_finite()).map(Number::Real))
}

/// Escreve um número com vírgula em até `room` letras, com as casas decimais que couberem.
pub fn show(number: Number, room: usize) -> String {
    let whole = number.to_string();
    let text = if whole.len() <= room || whole.contains('e') {
        whole
    } else {
        let decimals = whole.split_once('.').map_or(0, |(_, decimals)| decimals.len());
        let fits = (0..decimals).rev().map(|decimals| alloc::format!("{:.decimals$}", number.real())).find(|text| text.len() <= room);
        fits.unwrap_or(whole)
    };
    if text.len() > room { "#".repeat(room) } else { text.replace('.', ",") }
}

/// A mesma conta escrita noutro sítio: as células de que fala andam com ela, menos as que
/// têm um `$`.
pub fn shifted(text: &str, rows: isize, columns: isize) -> String {
    if !text.starts_with('=') {
        return text.to_string();
    }
    let is_part = |letter: char| letter.is_alphanumeric() || letter == '$' || letter == '_';
    let mut moved = String::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let end = rest.find(|letter| !is_part(letter)).unwrap_or(rest.len());
        if end == 0 {
            moved.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        }
        let (word, after) = rest.split_at(end);
        moved.push_str(&shifted_name(word, rows, columns).unwrap_or_else(|| word.to_string()));
        rest = after;
    }
    moved
}

/// `None` se não for o nome de uma célula.
fn shifted_name(word: &str, rows: isize, columns: isize) -> Option<String> {
    let (row, column) = place(&word.replace('$', ""))?;
    let still_column = word.starts_with('$');
    let still_row = word[1..].contains('$');
    let row = if still_row { Some(row) } else { row.checked_add_signed(rows).filter(|row| *row < ROWS) };
    let column = if still_column { Some(column) } else { column.checked_add_signed(columns).filter(|column| *column < COLUMNS) };
    let (Some(row), Some(column)) = (row, column) else { return Some("#fora".to_string()) };
    let sign = |still| if still { "$" } else { "" };
    Some(alloc::format!("{}{}{}{}", sign(still_column), column_name(column), sign(still_row), row + 1))
}

/// Os valores já sabidos, para uma conta. Guarda os que lhe fizeram falta.
struct Known<'a> {
    sheet: &'a Sheet,
    missing: RefCell<Vec<Place>>,
}

impl Known<'_> {
    /// `None` se a célula não tiver um número.
    fn number(&self, place: Place) -> Result<Option<Number>, String> {
        if !self.sheet.cells.contains_key(&place) {
            return Ok(None);
        }
        match self.sheet.values.get(&place) {
            Some(Value::Number(number)) => Ok(Some(*number)),
            Some(Value::Text(_)) => Ok(None),
            Some(Value::Error(_)) => Err(alloc::format!("{} tem um erro", name(place))),
            None => {
                self.missing.borrow_mut().push(place);
                Ok(None)
            }
        }
    }
}

impl Names for Known<'_> {
    fn get(&self, name: &str) -> Option<Answer> {
        let place = place(name)?;
        Some(match self.number(place) {
            Ok(Some(number)) => Ok(number),
            // Uma célula vazia vale zero.
            Ok(None) if !matches!(self.sheet.values.get(&place), Some(Value::Text(_))) => Ok(Number::Whole(0)),
            Ok(None) => Err(alloc::format!("{} nao e um numero", self::name(place))),
            Err(error) => Err(error),
        })
    }

    fn range(&self, from: &str, to: &str) -> Result<Vec<Number>, String> {
        let (Some(from), Some(to)) = (place(from), place(to)) else {
            return Err(alloc::format!("{from}:{to} nao e um intervalo"));
        };
        let mut numbers = Vec::new();
        for place in self.sheet.inside(from, to) {
            numbers.extend(self.number(place)?);
        }
        Ok(numbers)
    }
}

/// Os cantos de um retângulo, primeiro o de cima à esquerda.
pub fn corners(a: Place, b: Place) -> (Place, Place) {
    ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)))
}

impl Sheet {
    pub fn new() -> Self {
        Self { cells: BTreeMap::new(), values: BTreeMap::new(), undo: Vec::new(), redo: Vec::new(), separator: ';', changed: false }
    }

    pub fn text(&self, place: Place) -> &str {
        self.cells.get(&place).map_or("", String::as_str)
    }

    pub fn value(&self, place: Place) -> Option<&Value> {
        self.values.get(&place)
    }

    pub fn is_changed(&self) -> bool {
        self.changed
    }

    pub fn saved(&mut self) {
        self.changed = false;
    }

    /// Quantas linhas e colunas estão a uso.
    pub fn size(&self) -> (usize, usize) {
        let rows = self.cells.last_key_value().map_or(0, |((row, _), _)| row + 1);
        (rows, self.cells.keys().map(|(_, column)| column + 1).max().unwrap_or(0))
    }

    /// As células escritas dentro de um retângulo, linha a linha.
    pub fn inside(&self, a: Place, b: Place) -> impl Iterator<Item = Place> + '_ {
        let (from, to) = corners(a, b);
        self.cells.range(from..=to).map(|(place, _)| *place).filter(move |place| (from.1..=to.1).contains(&place.1))
    }

    /// O texto que se vê numa célula com espaço para `room` letras.
    pub fn shown(&self, place: Place, room: usize) -> String {
        match self.value(place) {
            None => String::new(),
            Some(Value::Text(text)) => text.clone(),
            Some(Value::Error(_)) => "erro".to_string(),
            // Um número escrito à mão fica como o escreveram, se couber.
            Some(Value::Number(_)) if !self.text(place).starts_with('=') && self.text(place).trim().len() <= room => self.text(place).trim().to_string(),
            Some(Value::Number(number)) => show(*number, room),
        }
    }

    /// Muda várias células de uma vez, que se desfazem também de uma vez.
    pub fn change(&mut self, changes: Changes) {
        let old = self.swap(changes);
        if !old.is_empty() {
            if self.undo.len() == MAX_UNDO {
                self.undo.remove(0);
            }
            self.undo.push(old);
            self.redo.clear();
        }
    }

    /// Faz as mudanças e devolve as que as desfazem.
    fn swap(&mut self, changes: Changes) -> Changes {
        let mut old = Vec::new();
        for (place, text) in changes {
            if place.0 >= ROWS || place.1 >= COLUMNS || self.text(place) == text {
                continue;
            }
            let before = if text.is_empty() { self.cells.remove(&place) } else { self.cells.insert(place, text) };
            old.push((place, before.unwrap_or_default()));
        }
        // Se a mesma célula mudou duas vezes, o que vale é como estava ao princípio.
        old.reverse();
        if !old.is_empty() {
            self.changed = true;
            self.compute();
        }
        old
    }

    /// Volta atrás e diz onde mexeu.
    pub fn undo(&mut self) -> Option<Place> {
        let changes = self.undo.pop()?;
        let place = changes.last().map(|(place, _)| *place);
        let back = self.swap(changes);
        self.redo.push(back);
        place
    }

    pub fn redo(&mut self) -> Option<Place> {
        let changes = self.redo.pop()?;
        let place = changes.last().map(|(place, _)| *place);
        let back = self.swap(changes);
        self.undo.push(back);
        place
    }

    /// Faz as contas todas, cada uma depois das que lhe fazem falta.
    fn compute(&mut self) {
        self.values.clear();
        let mut formulas = Vec::new();
        for (place, text) in &self.cells {
            let value = match text.strip_prefix('=') {
                Some(_) => {
                    formulas.push(*place);
                    continue;
                }
                None => number(text).map_or_else(|| Value::Text(text.strip_prefix('\'').unwrap_or(text).to_string()), Value::Number),
            };
            self.values.insert(*place, value);
        }
        for formula in formulas {
            // Uma pilha à parte: uma coluna comprida em que cada célula usa a de cima
            // não caberia na da tarefa.
            let mut waiting = Vec::from([formula]);
            let mut open = BTreeSet::new();
            while let Some(place) = waiting.last().copied() {
                if self.values.contains_key(&place) {
                    waiting.pop();
                    continue;
                }
                let text = self.text(place)[1..].replace('$', "").replace(',', ".");
                let known = Known { sheet: self, missing: RefCell::new(Vec::new()) };
                let result = calc::evaluate(&text, &known);
                let missing = known.missing.into_inner();
                open.insert(place);
                let value = if missing.iter().any(|other| open.contains(other)) {
                    Value::Error("esta conta precisa do resultado dela propria".to_string())
                } else if !missing.is_empty() {
                    waiting.extend(missing);
                    continue;
                } else {
                    result.map_or_else(Value::Error, Value::Number)
                };
                self.values.insert(place, value);
                open.remove(&place);
                waiting.pop();
            }
        }
    }

    /// Um retângulo em texto, com tabulações e linhas, como se copia para outros programas.
    pub fn copy(&self, a: Place, b: Place) -> String {
        let (from, to) = corners(a, b);
        let row = |row| (from.1..=to.1).map(|column| self.text((row, column))).collect::<Vec<_>>().join("\t");
        (from.0..=to.0).map(row).collect::<Vec<_>>().join("\n")
    }

    /// Cola em `at`. Se veio daqui, `from` diz de onde, e as contas acertam-se.
    pub fn paste(&mut self, at: Place, text: &str, from: Option<Place>) -> Place {
        let by = from.map_or((0, 0), |from| (at.0 as isize - from.0 as isize, at.1 as isize - from.1 as isize));
        let mut changes = Vec::new();
        let mut last = at;
        for (row, line) in text.trim_end_matches(['\r', '\n']).split('\n').enumerate() {
            for (column, cell) in line.trim_end_matches('\r').split('\t').enumerate() {
                let place = (at.0 + row, at.1 + column);
                last = (last.0.max(place.0), last.1.max(place.1));
                changes.push((place, if from.is_some() { shifted(cell, by.0, by.1) } else { cell.to_string() }));
            }
        }
        self.change(changes);
        (last.0.min(ROWS - 1), last.1.min(COLUMNS - 1))
    }

    /// Repete a primeira linha do retângulo nas de baixo.
    pub fn fill_down(&mut self, a: Place, b: Place) {
        let (from, to) = corners(a, b);
        let cell = |(row, column)| ((row, column), shifted(self.text((from.0, column)), (row - from.0) as isize, 0));
        let changes = (from.0 + 1..=to.0).flat_map(|row| (from.1..=to.1).map(move |column| (row, column))).map(cell).collect();
        self.change(changes);
    }

    /// Põe as linhas do retângulo por ordem do que têm na coluna `by`: primeiro os números,
    /// depois o texto, e no fim o que está vazio.
    pub fn sort(&mut self, a: Place, b: Place, by: usize) {
        let (from, to) = corners(a, b);
        let mut rows: Vec<usize> = (from.0..=to.0).collect();
        let rank = |row: &usize| match self.value((*row, by)) {
            Some(Value::Number(_)) => 0,
            Some(Value::Text(_)) => 1,
            Some(Value::Error(_)) => 2,
            None => 3,
        };
        rows.sort_by(|a, b| match (self.value((*a, by)), self.value((*b, by))) {
            (Some(Value::Number(a)), Some(Value::Number(b))) => a.real().total_cmp(&b.real()),
            (Some(Value::Text(a)), Some(Value::Text(b))) => a.to_lowercase().cmp(&b.to_lowercase()),
            _ => rank(a).cmp(&rank(b)),
        });
        let mut changes = Vec::new();
        for (to_row, from_row) in (from.0..=to.0).zip(rows) {
            for column in from.1..=to.1 {
                changes.push(((to_row, column), shifted(self.text((from_row, column)), to_row as isize - from_row as isize, 0)));
            }
        }
        self.change(changes);
    }

    /// Os números do retângulo, em `(quantos, soma)`.
    pub fn total(&self, a: Place, b: Place) -> (usize, Number) {
        let names = Known { sheet: self, missing: RefCell::new(Vec::new()) };
        let numbers = self.inside(a, b).filter_map(|place| names.number(place).ok().flatten());
        numbers.fold((0, Number::Whole(0)), |(count, total), number| (count + 1, calc::add(total, number)))
    }

    /// O que se põe num gráfico: um nome e um número por linha, o da coluna `by` se lá houver
    /// algum. Se for só uma linha, um por coluna.
    pub fn series(&self, a: Place, b: Place, by: usize) -> Vec<(String, f64)> {
        let (from, to) = corners(a, b);
        let mut series: Vec<(String, f64)> = Vec::new();
        let (mut label, mut row, mut used) = (String::new(), usize::MAX, false);
        for place in self.inside(from, to) {
            if place.0 != row {
                (label, row, used) = (String::new(), place.0, false);
            }
            match self.value(place) {
                Some(Value::Text(text)) => label = text.clone(),
                Some(Value::Number(number)) if used && from.0 != to.0 => {
                    if place.1 == by {
                        series.last_mut().expect("já há um desta linha").1 = number.real();
                    }
                }
                Some(Value::Number(number)) => {
                    series.push((core::mem::take(&mut label), number.real()));
                    used = true;
                }
                _ => {}
            }
        }
        series
    }

    /// Lê um ficheiro CSV. Percebe sozinho se as colunas vêm separadas por `;`, `,` ou tabulações.
    pub fn read(text: &str) -> Self {
        let text = text.trim_start_matches('\u{feff}');
        let mut sheet = Self { separator: separator(text), ..Self::new() };
        let mut cell = String::new();
        let (mut row, mut column, mut quoted) = (0, 0, false);
        let mut letters = text.chars().chain(['\n']).peekable();
        while let Some(letter) = letters.next() {
            match letter {
                '"' if quoted && letters.peek() == Some(&'"') => cell.extend(letters.next()),
                '"' if quoted => quoted = false,
                '"' if cell.is_empty() => quoted = true,
                '\n' if quoted && letters.peek().is_some() => cell.push(' '),
                '\r' => {}
                _ if letter == '\n' || letter == sheet.separator && !quoted => {
                    let done = core::mem::take(&mut cell);
                    if !done.is_empty() && row < ROWS && column < COLUMNS {
                        sheet.cells.insert((row, column), done);
                    }
                    column += 1;
                    if letter == '\n' {
                        (row, column) = (row + 1, 0);
                    }
                }
                _ => cell.push(letter),
            }
        }
        sheet.compute();
        sheet
    }

    pub fn write(&self) -> String {
        let mut text = String::new();
        let mut at = (0, 0);
        for ((row, column), cell) in &self.cells {
            while at.0 < *row {
                text.push('\n');
                at = (at.0 + 1, 0);
            }
            while at.1 < *column {
                text.push(self.separator);
                at.1 += 1;
            }
            if cell.contains([self.separator, '"', '\n']) {
                text.push_str(&alloc::format!("\"{}\"", cell.replace('"', "\"\"")));
            } else {
                text.push_str(cell);
            }
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text
    }
}

/// O sinal que mais aparece na primeira linha, fora das aspas.
fn separator(text: &str) -> char {
    let mut quoted = false;
    let mut counts = [(';', 0), ('\t', 0), (',', 0)];
    for letter in text.chars() {
        match letter {
            '"' => quoted = !quoted,
            '\n' if !quoted => break,
            _ if !quoted => counts.iter_mut().filter(|(sign, _)| *sign == letter).for_each(|(_, count)| *count += 1),
            _ => {}
        }
    }
    // Entre iguais ganha o primeiro da lista.
    counts.iter().rev().max_by_key(|(_, count)| *count).filter(|(_, count)| *count > 0).map_or(';', |(sign, _)| *sign)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(text: &str) -> Sheet {
        Sheet::read(text)
    }

    fn at(sheet: &Sheet, name: &str) -> String {
        match sheet.value(place(name).unwrap()) {
            Some(Value::Error(error)) => error.clone(),
            _ => sheet.shown(place(name).unwrap(), 12),
        }
    }

    #[test]
    fn names_go_both_ways() {
        for (text, wanted) in [("A1", (0, 0)), ("z9999", (9998, 25)), ("AA2", (1, 26)), ("ZZ1", (0, COLUMNS - 1))] {
            assert_eq!(place(text), Some(wanted));
            assert_eq!(name(wanted), text.to_uppercase());
        }
        for text in ["A", "1", "A0", "AAA1", "A10000", "A1b", "", "é1"] {
            assert_eq!(place(text), None, "{text}");
        }
    }

    #[test]
    fn sums_follow_the_cells() {
        let mut sheet = sheet("maçãs;1,5;=B1*2\nperas;2;=B2*2\n;=soma(B1:B2);=soma(C1:C2)\n;=media(B1:C2)");
        assert_eq!((at(&sheet, "C1"), at(&sheet, "B3"), at(&sheet, "C3"), at(&sheet, "B4")), ("3".into(), "3,5".into(), "7".into(), "2,625".into()));
        sheet.change(vec![((0, 1), "10".into())]);
        assert_eq!(at(&sheet, "C3"), "24");
        assert_eq!(sheet.undo(), Some((0, 1)));
        assert_eq!(at(&sheet, "C3"), "7");
        sheet.redo();
        assert_eq!(at(&sheet, "C3"), "24");
    }

    #[test]
    fn conditions_and_groups() {
        let sheet = sheet("5;0;\"=se(B1=0; 0; A1/B1)\";\"=se(A1>=5; max(A1:B1; 7); 1/0)\";=conta(A1:B1);\"=min(3; -2)\"");
        assert_eq!(["C1", "D1", "E1", "F1"].map(|name| at(&sheet, name)), ["0", "7", "2", "-2"]);
    }

    #[test]
    fn mistakes_stay_where_they_are() {
        let sheet = sheet("olá;=A1+1;=B1;=1/0;=E1+F1;=E1;=;=nada;=soma(A1:Z);3");
        assert_eq!(at(&sheet, "B1"), "A1 nao e um numero");
        assert_eq!(at(&sheet, "C1"), "B1 tem um erro");
        assert_eq!(at(&sheet, "D1"), "divisao por zero");
        assert!(at(&sheet, "E1").contains("propria") || at(&sheet, "F1").contains("propria"));
        assert_eq!(at(&sheet, "G1"), "a conta acabou a meio");
        assert_eq!(at(&sheet, "I1"), "A1:Z nao e um intervalo");
        assert_eq!(at(&sheet, "J1"), "3");
    }

    #[test]
    fn a_long_chain_does_not_need_a_big_stack() {
        let mut sheet = sheet("");
        let chain = (0..5000).map(|row| ((row, 0), if row == 4999 { "1".into() } else { format!("=A{}+1", row + 2) }));
        sheet.change(chain.collect());
        assert_eq!(at(&sheet, "A1"), "5000");
    }

    #[test]
    fn moved_sums_point_to_their_new_neighbours() {
        assert_eq!(shifted("=A1+$B2*C$3+soma(A1:B2)-x", 2, 1), "=B3+$B4*D$3+soma(B3:C4)-x");
        assert_eq!(shifted("=A1", -1, 0), "=#fora");
        assert_eq!(shifted("A1", 1, 1), "A1");
        let mut sheet = sheet("1;=A1*10\n2\n3");
        sheet.fill_down((0, 1), (2, 1));
        assert_eq!(at(&sheet, "B3"), "30");
        let copied = sheet.copy((0, 0), (1, 1));
        assert_eq!(sheet.paste((0, 3), &copied, Some((0, 0))), (1, 4));
        assert_eq!(sheet.text((1, 4)), "=D2*10");
    }

    #[test]
    fn sorts_rows_and_their_sums() {
        let mut sheet = sheet("Zé;3;=B1*2\nana;1;=B2*2\nx;;\nRui;2;=B4*2");
        sheet.sort((0, 0), (3, 2), 1);
        assert_eq!(sheet.write(), "ana;1;=B1*2\nRui;2;=B2*2\nZé;3;=B3*2\nx\n");
        sheet.sort((3, 0), (0, 2), 0);
        assert_eq!(at(&sheet, "A1") + &at(&sheet, "A4"), "anaZé");
        assert_eq!(at(&sheet, "C4"), "6");
    }

    #[test]
    fn files_come_back_the_same() {
        for text in ["a;b\n1;\"x;y\"\n\n;\"diz \"\"olá\"\"\"\n", "a,b,c\n1.5,\"2,5\",x\n", "a\tb\n"] {
            assert_eq!(sheet(text).write(), text);
        }
        assert_eq!(sheet("\u{feff}a;b\r\n1;2\r\n").write(), "a;b\n1;2\n");
        assert_eq!(sheet("so uma coluna\n\"sem fim").size(), (2, 1));
        assert_eq!(sheet("").write(), "");
    }

    #[test]
    fn numbers_fit_in_their_column() {
        assert_eq!(show(Number::Real(1.0 / 3.0), 6), "0,3333");
        assert_eq!(show(Number::Real(-1234.5678), 6), "-1235");
        assert_eq!(show(Number::Whole(123_456_789), 6), "######");
        assert_eq!(show(Number::Whole(-12), 6), "-12");
    }

    #[test]
    fn charts_take_names_from_the_row() {
        assert_eq!(sheet("a;1;9\nb;=2*2;9").series((0, 0), (1, 2), 0), [("a".into(), 1.0), ("b".into(), 4.0)]);
        assert_eq!(sheet("a;1;9\nb;2").series((0, 0), (1, 2), 2), [("a".into(), 9.0), ("b".into(), 2.0)]);
        assert_eq!(sheet("1;2;3").series((0, 0), (0, 2), 2).len(), 3);
        assert_eq!(sheet("a;1;9\nb;4;9").total((0, 0), (1, 2)), (4, Number::Whole(23)));
    }
}
