//! Adivinha o que se está a escrever num programa `.vibe`: completa nomes e lembra o
//! que cada função recebe.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// As funções que já vêm com a linguagem, como se usam. Um teste confirma que estão
/// cá todas.
pub const FUNCTIONS: &[(&str, &str)] = &[
    ("abs", "(número)"),
    ("all", "(lista, x => condição)"),
    ("any", "(lista, x => condição)"),
    ("args", "()"),
    ("atan", "(número)"),
    ("box", "(x, y, largura, altura, cor)"),
    ("button", "(texto)"),
    ("char", "(código)"),
    ("check", "(texto, sim ou não)"),
    ("choose", "(opções, escolhida)"),
    ("chosen", "()"),
    ("circle", "(x, y, raio, cor)"),
    ("clear", "(cor ou lista)"),
    ("clicked", "()"),
    ("code", "(letra)"),
    ("contains", "(onde, o quê)"),
    ("copy", "(lista)"),
    ("cos", "(ângulo)"),
    ("count", "(lista, x => condição)"),
    ("date", "()"),
    ("draw", "(imagem, x, y, largura, altura)"),
    ("ends_with", "(texto, fim)"),
    ("exists", "(ficheiro)"),
    ("exit", "()"),
    ("exp", "(número)"),
    ("fetch", "(endereço, se falhar)"),
    ("field", "(nome, texto)"),
    ("fill", "(quantos, valor)"),
    ("filter", "(lista, x => condição)"),
    ("find", "(onde, o quê)"),
    ("fixed", "(número, casas)"),
    ("float", "(valor)"),
    ("floor", "(número)"),
    ("frame", "(milissegundos)"),
    ("gap", "(altura)"),
    ("get", "(onde, chave ou lugar, se faltar)"),
    ("height", "()"),
    ("held", "(tecla)"),
    ("image", "(x, y, largura, cores)"),
    ("input", "(pergunta)"),
    ("insert", "(lista, lugar, valor)"),
    ("int", "(valor)"),
    ("is_number", "(texto)"),
    ("join", "(lista, separador)"),
    ("key", "()"),
    ("keys", "(dicionário)"),
    ("label", "(x, y, texto, tamanho, cor)"),
    ("len", "(texto ou lista)"),
    ("line", "(x1, y1, x2, y2, cor)"),
    ("lines", "()"),
    ("list", "(textos, escolhido, linhas)"),
    ("ln", "(número)"),
    ("lower", "(texto)"),
    ("map", "(lista, x => conta)"),
    ("max", "(a, b) ou (lista)"),
    ("menu", "([\"Abrir\", \"Apagar\"])"),
    ("min", "(a, b) ou (lista)"),
    ("mouse_down", "()"),
    ("mouse_x", "()"),
    ("mouse_y", "()"),
    ("picture_height", "(imagem)"),
    ("picture_width", "(imagem)"),
    ("play", "(notas, velocidade)"),
    ("playing", "()"),
    ("pop", "(lista)"),
    ("pow", "(base, expoente)"),
    ("print", "(valores)"),
    ("push", "(lista, valor)"),
    ("random", "(quantos)"),
    ("read", "(ficheiro)"),
    ("rect", "(x, y, largura, altura, cor)"),
    ("remove", "(onde, lugar ou chave)"),
    ("repeat", "(texto, vezes)"),
    ("replace", "(texto, isto, por isto)"),
    ("reply", "(texto)"),
    ("request", "(porta)"),
    ("reverse", "(lista)"),
    ("rgb", "(vermelho, verde, azul)"),
    ("right_clicked", "()"),
    ("round", "(número)"),
    ("row", "(quantas)"),
    ("save", "(ficheiro, texto)"),
    ("say", "(texto)"),
    ("silence", "()"),
    ("sin", "(ângulo)"),
    ("sleep", "(milissegundos)"),
    ("slice", "(onde, de, até)"),
    ("slider", "(nome, valor, de, até)"),
    ("sort", "(lista) ou (lista, x => por quê)"),
    ("sound", "(frequência, milissegundos)"),
    ("split", "(texto, separador)"),
    ("sqrt", "(número)"),
    ("starts_with", "(texto, princípio)"),
    ("sum", "(lista)"),
    ("tan", "(ângulo)"),
    ("text", "(valor)"),
    ("time", "()"),
    ("title", "(texto)"),
    ("trim", "(texto)"),
    ("upper", "(texto)"),
    ("values", "(dicionário)"),
    ("wheel", "()"),
    ("width", "()"),
    ("window", "(título, largura, altura)"),
    ("write", "(valores)"),
];

const WORDS: [&str; 32] = [
    "and", "bool", "break", "continue", "else", "false", "for", "if", "in", "let", "loop", "match", "not", "or", "return", "struct",
    "true", "use", "while", "pi", "black", "white", "gray", "red", "green", "blue", "yellow", "orange", "purple", "pink",
    "brown", "fn",
];

/// Quantas sugestões se mostram.
pub const MOST: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub word: String,
    /// O que recebe, se for uma função.
    pub usage: String,
}

fn is_word(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

/// Quantas letras tem a palavra que acaba neste sítio da linha.
pub fn prefix(line: &str, column: usize) -> usize {
    let before: Vec<char> = line.chars().take(column).collect();
    before.iter().rev().take_while(|letter| is_word(**letter)).count()
}

#[derive(Clone, Copy, PartialEq)]
enum Piece<'a> {
    Name(&'a str),
    Symbol(char),
}

/// Os nomes e os símbolos de uma linha, sem espaços, textos, números nem comentários.
fn pieces(line: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut rest = line;
    while let Some(first) = rest.chars().next() {
        let len = match first {
            '#' => break,
            '"' => {
                let mut escaped = false;
                let end = rest[1..].find(|letter| {
                    let ends = letter == '"' && !escaped;
                    escaped = letter == '\\' && !escaped;
                    ends
                });
                end.map_or(rest.len(), |end| end + 2)
            }
            letter if is_word(letter) => {
                let len = rest.find(|letter| !is_word(letter)).unwrap_or(rest.len());
                if !letter.is_ascii_digit() {
                    pieces.push(Piece::Name(&rest[..len]));
                }
                len
            }
            ' ' => 1,
            symbol => {
                pieces.push(Piece::Symbol(symbol));
                symbol.len_utf8()
            }
        };
        rest = &rest[len..];
    }
    pieces
}

/// O que uma função escrita neste programa recebe: de `fn soma(a: int) -> int {`, a
/// parte entre o nome e a chaveta.
fn declared<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let rest = line.trim_start().strip_prefix("fn ")?.trim_start().strip_prefix(name)?;
    rest.starts_with('(').then(|| rest.split('{').next().unwrap_or(rest).trim_end())
}

fn usage(lines: &[String], name: &str) -> Option<String> {
    let own = lines.iter().find_map(|line| declared(line, name)).map(ToString::to_string);
    own.or_else(|| FUNCTIONS.iter().find(|(other, _)| *other == name).map(|(_, usage)| usage.to_string()))
}

/// O cursor está dentro de um texto ou de um comentário?
fn is_quiet(line: &str, column: usize) -> bool {
    let (mut inside, mut escaped) = (false, false);
    for letter in line.chars().take(column) {
        match letter {
            '#' if !inside => return true,
            '"' if !escaped => inside = !inside,
            _ => {}
        }
        escaped = letter == '\\' && !escaped;
    }
    inside
}

/// O que se pode estar a querer escrever: primeiro os nomes deste programa, os mais
/// perto do cursor à frente, e depois os da linguagem.
pub fn suggest(lines: &[String], line: usize, column: usize) -> Vec<Suggestion> {
    let Some(current) = lines.get(line) else { return Vec::new() };
    let len = prefix(current, column);
    let start: String = current.chars().skip(column - len.min(column)).take(len).collect();
    if len < 2 || is_quiet(current, column) || start.starts_with(|letter: char| letter.is_ascii_digit()) {
        return Vec::new();
    }
    let mut found: Vec<Suggestion> = Vec::new();
    let mut add = |word: &str| {
        if found.len() < MOST && word.len() > start.len() && word.starts_with(&start) && found.iter().all(|old| old.word != word) {
            found.push(Suggestion { word: word.to_string(), usage: usage(lines, word).unwrap_or_default() });
        }
    };
    let mut near: Vec<usize> = (0..lines.len()).collect();
    near.sort_by_key(|number| number.abs_diff(line));
    for number in near {
        for piece in pieces(&lines[number]) {
            if let Piece::Name(word) = piece {
                add(word);
            }
        }
    }
    FUNCTIONS.iter().for_each(|(word, _)| add(word));
    WORDS.iter().for_each(|word| add(word));
    found
}

/// A função em cujos parênteses está o cursor, com o que recebe.
pub fn enclosing(lines: &[String], line: usize, column: usize) -> Option<String> {
    let before: String = lines.get(line)?.chars().take(column).collect();
    let pieces = pieces(&before);
    let mut open = Vec::new();
    for (index, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Symbol('(') => open.push(match index.checked_sub(1).map(|index| pieces[index]) {
                Some(Piece::Name(name)) => Some(name),
                _ => None,
            }),
            Piece::Symbol(')') => drop(open.pop()),
            _ => {}
        }
    }
    // Uns parênteses de uma conta não contam: interessa a função à volta deles.
    let name = open.into_iter().rev().flatten().next()?;
    usage(lines, name).map(|usage| alloc::format!("{name}{usage}"))
}

/// O nome em que o cursor está, ou a que está encostado.
fn word_at(line: &str, column: usize) -> Option<String> {
    let start = column - prefix(line, column).min(column);
    let word: String = line.chars().skip(start).take_while(|letter| is_word(*letter)).collect();
    (!word.is_empty()).then_some(word)
}

/// Esta linha dá este nome a alguma coisa? E em que coluna?
fn gives_name(line: &str, name: &str, wanted: &[&str]) -> Option<usize> {
    let pieces = pieces(line);
    let first = pieces.iter().position(|piece| matches!(piece, Piece::Name(word) if wanted.contains(word)))?;
    // Depois de fn vêm o nome e o que ela recebe; depois de let, só um; de for, um ou dois.
    let stop = pieces[first..].iter().position(|piece| matches!(piece, Piece::Symbol('=' | '{') | Piece::Name("in"))).map_or(pieces.len(), |at| first + at);
    // O que vem a seguir a dois pontos é um tipo, não um nome novo.
    let is_new = |pair: &[Piece<'_>]| pair[1] == Piece::Name(name) && !matches!(pair[0], Piece::Symbol(':' | '[' | '>'));
    pieces[first..stop].windows(2).any(is_new).then(|| {
        let mut column = 0;
        while word_at(line, column).as_deref() != Some(name) || prefix(line, column) > 0 {
            column += 1;
        }
        column
    })
}

/// Onde está escrito pela primeira vez o nome debaixo do cursor.
pub enum Definition {
    Here(usize, usize),
    /// Não é deste ficheiro: o nome, e os ficheiros que este usa.
    Elsewhere(String, Vec<String>),
}

pub fn definition(lines: &[String], line: usize, column: usize) -> Option<Definition> {
    let name = word_at(lines.get(line)?, column)?;
    // Primeiro dentro da função, a subir a partir do cursor.
    for at in (0..=line).rev() {
        let starts_function = lines[at].starts_with("fn ");
        if lines[at].starts_with(' ') || starts_function {
            if let Some(column) = gives_name(&lines[at], &name, &["let", "for", "fn"]) {
                return Some(Definition::Here(at, column));
            }
        }
        if starts_function || lines[at].starts_with('}') && at < line {
            break;
        }
    }
    if let Some((line, column)) = find_global(lines, &name) {
        return Some(Definition::Here(line, column));
    }
    let used = lines.iter().filter_map(|line| line.trim_start().strip_prefix("use ")?.trim_start().strip_prefix('"')?.split('"').next());
    Some(Definition::Elsewhere(name, used.map(String::from).collect()))
}

/// Onde se escreveu uma função, uma estrutura ou uma variável de fora das funções.
pub fn find_global(lines: &[String], name: &str) -> Option<(usize, usize)> {
    let mut found = lines.iter().enumerate().filter_map(|(at, line)| {
        let own = line.split('(').next().unwrap_or(line);
        let column = if own.starts_with("fn ") { gives_name(own, name, &["fn"]) } else { gives_name(line, name, &["struct", "let", "for"]) };
        Some((at, column?))
    });
    found.clone().find(|(at, _)| !lines[*at].starts_with(' ')).or_else(|| found.next())
}
