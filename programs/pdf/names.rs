//! Os nomes das letras. Num PDF cada letra é um número, e o ficheiro diz como se chama a de
//! cada um: `A`, `aacute`, `fi`... Destes nomes tira-se o desenho e o texto.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

/// Os do Windows entre o 0x80 e o 0x9f, em Unicode.
pub const PLAIN: [char; 32] = [
    '€', '•', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '•', 'Ž', '•', '•', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '•', 'ž',
    'Ÿ',
];

pub struct Names {
    letters: BTreeMap<&'static str, char>,
    codes: Vec<(&'static str, Vec<&'static str>)>,
    /// Os que os ficheiros `CFF` não precisam de trazer.
    usual: Vec<&'static str>,
}

impl Names {
    pub fn read() -> Names {
        let pair = |line: &'static str| {
            let (name, code) = line.split_once(' ')?;
            Some((name, char::from_u32(u32::from_str_radix(code, 16).ok()?)?))
        };
        let list = |line: &'static str| {
            let mut words = line.split(' ');
            (words.next().unwrap_or(""), words.map(|word| if word == "-" { "" } else { word }).collect())
        };
        Names {
            letters: include_str!("letras/nomes.txt").lines().filter_map(pair).collect(),
            codes: include_str!("letras/codigos.txt").lines().map(list).collect(),
            usual: include_str!("letras/cff.txt").split_whitespace().collect(),
        }
    }

    /// Uma das listas do costume: o nome da letra de cada número.
    pub fn list(&self, name: &str) -> &[&'static str] {
        let name = name.trim_end_matches("Encoding").trim_end_matches("Ansi").trim_end_matches("Roman");
        self.codes.iter().find(|(other, _)| *other == name).map_or(&[], |(_, list)| list)
    }

    /// O nome número tantos de um ficheiro `CFF`.
    pub fn usual<'a>(&'a self, number: u16, words: &'a [Vec<u8>]) -> &'a str {
        match self.usual.get(usize::from(number)) {
            Some(name) => name,
            None => words.get(usize::from(number) - self.usual.len()).and_then(|word| core::str::from_utf8(word).ok()).unwrap_or(""),
        }
    }

    /// A letra com este nome.
    pub fn letter(&self, name: &str) -> Option<char> {
        if let Some(letter) = self.letters.get(name) {
            return Some(*letter);
        }
        // `a.sc` é um `a` de outra maneira.
        let name = name.split('.').next().filter(|name| !name.is_empty())?;
        if let Some(letter) = self.letters.get(name) {
            return Some(*letter);
        }
        let mut letters = name.chars();
        if let (Some(letter), None) = (letters.next(), letters.next()) {
            return Some(letter);
        }
        let code = |digits: &str| (4..=6).contains(&digits.len()).then(|| u32::from_str_radix(digits, 16).ok()).flatten().and_then(char::from_u32);
        name.strip_prefix("uni").and_then(|digits| code(digits.get(..4)?)).or_else(|| code(name.strip_prefix('u')?))
    }

    /// O texto que ela vale: as que são duas juntas leem-se separadas.
    pub fn text(&self, name: &str) -> Option<String> {
        self.letter(name).map(spelled)
    }
}

pub fn spelled(letter: char) -> String {
    match letter {
        '\u{fb00}' => "ff".into(),
        '\u{fb01}' => "fi".into(),
        '\u{fb02}' => "fl".into(),
        '\u{fb03}' => "ffi".into(),
        '\u{fb04}' => "ffl".into(),
        '\u{a0}' => " ".into(),
        letter => letter.into(),
    }
}
