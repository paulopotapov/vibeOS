//! Adivinha o que se está a escrever num programa `.vibe`: completa nomes e lembra o
//! que cada função recebe.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// As funções que já vêm com a linguagem, como se usam. Um teste confirma que estão
/// cá todas.
pub const FUNCTIONS: &[(&str, &str)] = &[
    ("abs", "(número)"),
    ("args", "()"),
    ("atan", "(número)"),
    ("box", "(x, y, largura, altura, cor)"),
    ("char", "(código)"),
    ("circle", "(x, y, raio, cor)"),
    ("clear", "(cor ou lista)"),
    ("clicked", "()"),
    ("code", "(letra)"),
    ("contains", "(onde, o quê)"),
    ("copy", "(lista)"),
    ("cos", "(ângulo)"),
    ("date", "()"),
    ("draw", "(imagem, x, y, largura, altura)"),
    ("ends_with", "(texto, fim)"),
    ("exists", "(ficheiro)"),
    ("exit", "()"),
    ("exp", "(número)"),
    ("fetch", "(endereço, se falhar)"),
    ("fill", "(quantos, valor)"),
    ("find", "(onde, o quê)"),
    ("fixed", "(número, casas)"),
    ("float", "(valor)"),
    ("floor", "(número)"),
    ("frame", "(milissegundos)"),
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
    ("ln", "(número)"),
    ("lower", "(texto)"),
    ("max", "(a, b) ou (lista)"),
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
    ("round", "(número)"),
    ("save", "(ficheiro, texto)"),
    ("silence", "()"),
    ("sin", "(ângulo)"),
    ("sleep", "(milissegundos)"),
    ("slice", "(onde, de, até)"),
    ("sort", "(lista)"),
    ("sound", "(frequência, milissegundos)"),
    ("split", "(texto, separador)"),
    ("sqrt", "(número)"),
    ("starts_with", "(texto, princípio)"),
    ("sum", "(lista)"),
    ("tan", "(ângulo)"),
    ("text", "(valor)"),
    ("time", "()"),
    ("trim", "(texto)"),
    ("upper", "(texto)"),
    ("values", "(dicionário)"),
    ("wheel", "()"),
    ("width", "()"),
    ("window", "(título, largura, altura)"),
    ("write", "(valores)"),
];

const WORDS: [&str; 31] = [
    "and", "bool", "break", "continue", "else", "false", "for", "if", "in", "let", "loop", "not", "or", "return", "struct",
    "true", "use", "while", "pi", "black", "white", "gray", "red", "green", "blue", "yellow", "orange", "purple", "pink",
    "brown", "fn",
];

/// Quantas sugestões se mostram.
const MOST: usize = 6;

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
