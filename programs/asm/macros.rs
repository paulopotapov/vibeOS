//! O que se faz com as linhas ainda em texto: macros, repetições e escolhas.

use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

type Result<T> = core::result::Result<T, String>;

/// Uma linha, ou um bocado dela até um `;`.
#[derive(Clone, Debug)]
pub struct Line {
    /// O ficheiro e a linha, como em `places.rs`.
    pub place: u32,
    pub text: Rc<str>,
}

/// O que há numa linha antes de se olhar para os pormenores.
pub struct Head<'a> {
    /// `volta:`, se lá estiver.
    pub labels: &'a str,
    pub word: &'a str,
    pub rest: &'a str,
}

pub struct Parameter {
    name: String,
    default: Option<String>,
    required: bool,
    /// Fica com tudo o que sobrar.
    rest: bool,
}

pub struct Macro {
    pub parameters: Vec<Parameter>,
    pub body: Vec<Line>,
}

fn is_word(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '.' | '$')
}

/// As palavras que abrem um bloco, a que o fecha e como se diz o que falta.
pub fn closing(word: &str) -> Option<&'static str> {
    match word {
        ".macro" => Some(".endm"),
        ".rept" | ".irp" | ".irpc" => Some(".endr"),
        _ if word.starts_with(".if") => Some(".endif"),
        _ => None,
    }
}

/// Parte o texto por `;` e por linhas, sem mexer no que está entre aspas.
pub fn lines(source: &str, file: u32) -> Vec<Line> {
    let mut lines = Vec::new();
    for (index, line) in source.split('\n').enumerate() {
        for part in pieces(line, |letter| letter == ';') {
            if !part.trim().is_empty() {
                lines.push(Line { place: file | (index as u32 + 1), text: part.trim().into() });
            }
        }
    }
    lines
}

fn pieces(text: &str, ends: impl Fn(char) -> bool) -> Vec<&str> {
    let (mut pieces, mut start, mut quoted) = (Vec::new(), 0, false);
    let mut letters = text.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        match letter {
            '\\' if quoted => drop(letters.next()),
            '"' => quoted = !quoted,
            // ';' é uma letra.
            '\'' if !quoted => drop(letters.next()),
            _ if !quoted && ends(letter) => {
                pieces.push(&text[start..at]);
                start = at + letter.len_utf8();
            }
            _ => {}
        }
    }
    pieces.push(&text[start..]);
    pieces
}

pub fn head(text: &str) -> Head<'_> {
    let mut at = 0;
    loop {
        let rest = &text[at..];
        let start = at + rest.len() - rest.trim_start().len();
        let end = text[start..].find(|letter| !is_word(letter)).map_or(text.len(), |len| start + len);
        let after = text[end..].trim_start();
        if end > start && after.starts_with(':') {
            at = text.len() - after.len() + 1;
            continue;
        }
        return Head { labels: text[..at].trim(), word: &text[start..end], rest: text[end..].trim() };
    }
}

/// O que está entre a linha `from` e a que fecha este bloco, e onde se continua.
pub fn block<'a>(lines: &'a [Line], from: usize, word: &str) -> Result<(&'a [Line], usize)> {
    let end = closing(word).unwrap_or_default();
    let mut depth = 0;
    for (index, line) in lines.iter().enumerate().skip(from) {
        let word = head(&line.text).word.to_ascii_lowercase();
        let is_end = word == end || end == ".endm" && word == ".endmacro";
        if is_end && depth == 0 {
            return Ok((&lines[from..index], index + 1));
        }
        depth = depth - usize::from(is_end) + usize::from(closing(&word) == Some(end));
    }
    Err(alloc::format!("falta o {end} deste {word}"))
}

/// Os ramos de um `.if`: a pergunta de cada um, que no `.else` não há, e as linhas dele.
pub fn branches(lines: &[Line]) -> Result<Vec<(Option<&Line>, &[Line])>> {
    let (mut found, mut asked, mut start, mut depth) = (Vec::new(), None, 0, 0_usize);
    let mut last = false;
    for (index, line) in lines.iter().enumerate() {
        let word = head(&line.text).word.to_ascii_lowercase();
        if closing(&word) == Some(".endif") {
            depth += 1;
        } else if word == ".endif" {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && matches!(word.as_str(), ".else" | ".elseif") {
            if last {
                return Err("depois do .else só pode vir o .endif".into());
            }
            found.push((asked, &lines[start..index]));
            last = word == ".else";
            (asked, start) = (Some(line).filter(|_| !last), index + 1);
        }
    }
    found.push((asked, &lines[start..]));
    Ok(found)
}

/// Corta o primeiro valor de uma lista. Separam-se com vírgulas ou, como no clang, com
/// espaços, a não ser que se esteja a meio de uma conta ou de parênteses.
fn first(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    let (mut depth, mut quoted) = (0_i32, false);
    let mut letters = text.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        match letter {
            '\\' if quoted => drop(letters.next()),
            '"' => quoted = !quoted,
            _ if quoted => {}
            '\'' => drop(letters.next()),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth <= 0 => return (&text[..at], &text[at + 1..]),
            _ if letter.is_whitespace() && depth <= 0 => {
                let after = text[at..].trim_start();
                match after.chars().next() {
                    Some(',') => return (&text[..at], &after[1..]),
                    Some(next) if "+-*/%|&^<>=!~".contains(next) => {
                        // O que vem a seguir à conta ainda é dela.
                        while letters.next_if(|(_, letter)| letter.is_whitespace() || "+-*/%|&^<>=!~".contains(*letter)).is_some() {}
                    }
                    _ => return (&text[..at], after),
                }
            }
            _ => {}
        }
    }
    (text, "")
}

/// Um valor entre aspas entra na macro sem elas.
fn bare(value: &str) -> String {
    let inside = value.strip_prefix('"').and_then(|value| value.strip_suffix('"')).filter(|inside| !inside.contains('"'));
    inside.unwrap_or(value).to_string()
}

/// `primeiro, segundo=3, terceiro:req, resto:vararg`
pub fn parameters(text: &str) -> Result<Vec<Parameter>> {
    let mut parameters: Vec<Parameter> = Vec::new();
    let mut rest = text;
    while !rest.trim().is_empty() {
        let (one, after) = first(rest);
        rest = after;
        let (name, default) = one.split_once('=').map_or((one, None), |(name, value)| (name, Some(bare(value.trim()))));
        let (name, kind) = name.trim().split_once(':').unwrap_or((name.trim(), ""));
        if name.is_empty() || !name.chars().all(is_word) || name.contains('.') {
            return Err(alloc::format!("{one} não serve para nome de um valor da macro"));
        }
        if !matches!(kind, "" | "req" | "vararg") {
            return Err(alloc::format!("a seguir a {name} só pode vir :req ou :vararg"));
        }
        if parameters.iter().any(|other| other.name == name) {
            return Err(alloc::format!("há dois valores chamados {name}"));
        }
        if parameters.last().is_some_and(|last| last.rest) {
            return Err("o :vararg tem de ser o último".into());
        }
        parameters.push(Parameter { name: name.into(), default, required: kind == "req", rest: kind == "vararg" });
    }
    Ok(parameters)
}

/// Todos os valores de uma lista, para `.irp`.
pub fn values(text: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut rest = text.trim();
    loop {
        let (one, after) = first(rest);
        values.push(bare(one.trim()));
        if after.trim().is_empty() {
            return values;
        }
        rest = after;
    }
}

impl Macro {
    /// O que vale cada nome, dado o que se escreveu a seguir ao da macro.
    pub fn arguments(&self, name: &str, text: &str) -> Result<Vec<(String, String)>> {
        let mut given: Vec<Option<String>> = self.parameters.iter().map(|_| None).collect();
        let (mut rest, mut next) = (text.trim(), 0);
        while !rest.is_empty() {
            if self.parameters.get(next).is_some_and(|parameter| parameter.rest) {
                given[next] = Some(rest.into());
                break;
            }
            let (one, after) = first(rest);
            let named = one.split_once('=').and_then(|(name, value)| Some((self.parameters.iter().position(|other| other.name == name.trim())?, value)));
            let (index, value) = named.unwrap_or((next, one));
            let place = given.get_mut(index).ok_or_else(|| match self.parameters.len() {
                0 => alloc::format!("{name} não leva nada a seguir"),
                1 => alloc::format!("{name} só leva um valor"),
                count => alloc::format!("{name} só leva {count} valores"),
            })?;
            *place = Some(bare(value.trim())).filter(|value| !value.is_empty());
            next = index + 1;
            rest = after.trim();
        }
        let filled = self.parameters.iter().zip(given).map(|(parameter, given)| match given.or_else(|| parameter.default.clone()) {
            None if parameter.required => Err(alloc::format!("falta dizer {} a {name}", parameter.name)),
            value => Ok((parameter.name.clone(), value.unwrap_or_default())),
        });
        filled.collect()
    }
}

/// Troca cada `\nome` pelo valor dele. `\()` não é nada, e serve para separar um nome das
/// letras a seguir; `\@` é um número diferente de cada vez.
pub fn expand(body: &[Line], values: &[(String, String)], count: Option<u32>) -> Vec<Line> {
    let one = |text: &str| {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find('\\') {
            out.push_str(&rest[..at]);
            let after = &rest[at + 1..];
            let len = after.find(|letter: char| !(letter.is_alphanumeric() || letter == '_')).unwrap_or(after.len());
            rest = if let Some(rest) = after.strip_prefix("()") {
                rest
            } else if let (Some(rest), Some(count)) = (after.strip_prefix('@'), count) {
                out.push_str(&count.to_string());
                rest
            } else if let Some((_, value)) = values.iter().find(|(name, _)| *name == after[..len]) {
                out.push_str(value);
                &after[len..]
            } else {
                out.push('\\');
                // Uma barra a seguir a outra já não começa nada.
                let skipped = after.chars().next().map_or(0, char::len_utf8);
                out.push_str(&after[..skipped]);
                &after[skipped..]
            };
        }
        out.push_str(rest);
        out
    };
    // Um valor pode trazer um ; com ele.
    let pieces = body.iter().flat_map(|line| {
        let text = one(&line.text);
        let parts: Vec<Line> = pieces(&text, |letter| letter == ';').into_iter().map(|part| Line { place: line.place, text: part.trim().into() }).collect();
        parts
    });
    pieces.filter(|line| !line.text.is_empty()).collect()
}
