//! Parte uma linha de Assembly nos bocados dela, mesmo que ainda esteja a meio.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const SHIFTS: [&str; 12] = ["lsl", "lsr", "asr", "ror", "uxtb", "uxth", "uxtw", "uxtx", "sxtb", "sxth", "sxtw", "sxtx"];

pub fn is_word(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '.' | '$')
}

/// Onde começa o comentário ou, se não houver, onde acaba a linha. E se ficaram aspas por fechar.
pub fn end(line: &str) -> (usize, bool) {
    let (mut inside, mut escaped) = (false, false);
    for (at, letter) in line.char_indices() {
        match letter {
            '/' if !inside && line[at..].starts_with("//") => return (at, false),
            '#' if line[..at].trim().is_empty() => return (at, false),
            '"' if !escaped => inside = !inside,
            _ => {}
        }
        escaped = letter == '\\' && !escaped;
    }
    (line.len(), inside)
}

/// `ciclo: add x0, x0, #1`: os nomes deste sítio, a instrução, e o que lhe vem a seguir.
#[derive(Clone, Debug, PartialEq)]
pub struct Line<'a> {
    pub labels: Vec<&'a str>,
    pub name: &'a str,
    pub rest: &'a str,
}

impl<'a> Line<'a> {
    pub fn read(line: &'a str) -> Self {
        let mut rest = line[..end(line).0].trim();
        let mut labels = Vec::new();
        while let Some((name, after)) = rest.split_once(':') {
            if name.is_empty() || !name.chars().all(|letter| is_word(letter) || letter == '\\' || letter == '@') {
                break;
            }
            labels.push(name);
            rest = after.trim_start();
        }
        let (name, rest) = rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len()));
        Self { labels, name, rest: rest.trim() }
    }

    /// As coisas separadas por vírgulas, sem contar com as que estão dentro de parênteses.
    pub fn operands(&self) -> Vec<String> {
        split(self.rest)
    }

    /// O registo a que `pontos .req x25` dá outro nome.
    pub fn alias(&self) -> Option<&'a str> {
        self.rest.strip_prefix(".req").map(str::trim).filter(|register| !register.is_empty())
    }

    /// A condição de um `b.eq`, que também se escreve `beq`.
    pub fn condition(&self) -> Option<&'a str> {
        let short = |name: &'a str| name.strip_prefix('b').filter(|kind| kind.len() == 2 && super::CONDITIONS.iter().any(|(other, _)| other == kind));
        self.name.strip_prefix("b.").filter(|kind| !kind.is_empty()).or_else(|| short(self.name))
    }
}

pub fn split(text: &str) -> Vec<String> {
    let (mut depth, mut inside, mut start) = (0, false, 0);
    let mut parts = Vec::new();
    for (at, letter) in text.char_indices() {
        match letter {
            '"' => inside = !inside,
            '[' | '(' if !inside => depth += 1,
            ']' | ')' if !inside => depth -= 1,
            ',' if !inside && depth == 0 && !text[..at].ends_with('\'') => {
                parts.push(text[start..at].trim().to_string());
                start = at + 1;
            }
            _ => {}
        }
    }
    let last = text[start..].trim();
    if !last.is_empty() {
        parts.push(last.to_string());
    }
    parts
}

/// Um número escrito à letra, com ou sem # à frente.
pub fn number(text: &str) -> Option<i64> {
    let text = text.trim_start_matches('#');
    match text.strip_prefix("0x") {
        Some(digits) => u64::from_str_radix(digits, 16).ok().map(|number| number as i64),
        None => text.parse().ok(),
    }
}
