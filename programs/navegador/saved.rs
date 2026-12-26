//! O que os sites pedem para guardar (o `localStorage`): um ficheiro de texto por site, que
//! qualquer pessoa pode abrir, mudar ou deitar fora.

use alloc::collections::BTreeMap;
use alloc::string::String;

/// A pasta onde estão. Só o navegador escreve lá.
pub const FOLDER: &str = "/sites";
/// O nome mais comprido que se dá a um ficheiro.
const LONGEST: usize = 200;

/// O ficheiro de um site. Dois sites diferentes nunca têm o mesmo.
pub fn file(origin: &str) -> Option<String> {
    let (kind, rest) = origin.split_once("://").unwrap_or(("disco", origin.trim_start_matches('/')));
    if rest.is_empty() {
        return None;
    }
    let mut name = alloc::format!("{FOLDER}/{kind}+");
    for letter in rest.chars() {
        match letter {
            '/' => name.push('+'),
            ':' => name.push('='),
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '-' | '_' => name.push(letter),
            other => name.push_str(&alloc::format!("%{:x}%", u32::from(other))),
        }
    }
    name.push_str(".txt");
    (name.len() <= LONGEST).then_some(name)
}

/// O ficheiro das bases de dados de um site: o mesmo nome, com `.idb` no fim.
pub fn database_file(origin: &str) -> Option<String> {
    file(origin).map(|name| alloc::format!("{}.idb", &name[..name.len() - 4]))
}

/// Uma linha por cada coisa guardada: o nome, um Tab, e o que lá está.
pub fn write(all: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut add = |text: &str, end: char| {
        for letter in text.chars() {
            match letter {
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                _ => out.push(letter),
            }
        }
        out.push(end);
    };
    for (name, value) in all {
        add(name, '\t');
        add(value, '\n');
    }
    out
}

pub fn read(text: &str) -> BTreeMap<String, String> {
    let plain = |text: &str| {
        let mut out = String::with_capacity(text.len());
        let mut letters = text.chars();
        while let Some(letter) = letters.next() {
            out.push(match letter {
                '\\' => match letters.next() {
                    Some('n') => '\n',
                    Some('r') => '\r',
                    Some('t') => '\t',
                    Some(other) => other,
                    None => '\\',
                },
                _ => letter,
            });
        }
        out
    };
    text.split('\n').filter_map(|line| line.split_once('\t')).map(|(name, value)| (plain(name), plain(value))).collect()
}
