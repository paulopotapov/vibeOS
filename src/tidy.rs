//! Arruma um programa .vibe: espaços à volta das contas, e cada linha mais para dentro
//! conforme as chavetas em que está. Só mexe em espaços e em linhas vazias, nunca no resto,
//! por isso o programa faz exatamente o mesmo.

use alloc::string::String;
use alloc::vec::Vec;

const INDENT: usize = 4;
/// Palavras a que se segue um valor: um `(`, um `[` ou um `-` a seguir não é de uma conta.
const WORDS: [&str; 12] = ["match", "if", "else", "while", "for", "in", "return", "and", "or", "not", "let", "use"];
/// Do mais comprido para o mais curto.
const LONG_SYMBOLS: [&str; 14] = ["..=", "->", "=>", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=", ".."];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Word,
    /// Entre aspas. Pode ter várias linhas.
    Text,
    Symbol,
    Comment,
}

struct Part<'a> {
    kind: Kind,
    text: &'a str,
    /// Em que coluna estava, a contar do princípio da linha.
    column: usize,
}

/// O programa arrumado, ou `None` se tiver aspas por fechar.
pub fn tidy(source: &str) -> Option<String> {
    let mut out = String::new();
    // Em que linha se abriu cada parêntese ou chaveta que ainda não fechou.
    let mut open: Vec<usize> = Vec::new();
    let mut rest = source;
    let mut number = 0;
    let mut was_empty = true;
    while !rest.is_empty() {
        let before = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let (parts, next) = split_line(rest)?;
        rest = next;
        number += 1;
        if parts.is_empty() {
            if !was_empty {
                out.push('\n');
            }
            was_empty = true;
            continue;
        }
        was_empty = false;
        let mut closed = 0;
        let mut back_to = usize::MAX;
        while parts.get(closed).is_some_and(|part| part.kind == Kind::Symbol && matches!(part.text, ")" | "]" | "}")) {
            back_to = open.pop().unwrap_or(0);
            closed += 1;
        }
        // Dois que se abriram na mesma linha só contam uma vez, e quem fecha um volta para
        // debaixo da linha que o abriu.
        let indent = INDENT * open.chunk_by(|a, b| a == b).filter(|lines| lines[0] < back_to).count();
        write_line(&mut out, &parts, indent, before);
        for part in parts[closed..].iter().filter(|part| part.kind == Kind::Symbol) {
            match part.text {
                "(" | "[" | "{" => open.push(number),
                ")" | "]" | "}" => drop(open.pop()),
                _ => {}
            }
        }
    }
    out.truncate(out.trim_end_matches('\n').len());
    if !out.is_empty() {
        out.push('\n');
    }
    Some(out)
}

fn write_line(out: &mut String, parts: &[Part], indent: usize, before: usize) {
    let start = out.len();
    out.extend(core::iter::repeat_n(' ', indent));
    // Um `-` ou um `!` que é só do valor a seguir.
    let mut alone = false;
    for (index, part) in parts.iter().enumerate() {
        let previous = index.checked_sub(1).map(|index| &parts[index]);
        let starts_value = previous.is_none_or(|part| match part.kind {
            Kind::Word => WORDS.contains(&part.text),
            Kind::Symbol => !matches!(part.text, ")" | "]" | "}"),
            _ => false,
        });
        if let Some(previous) = previous {
            if part.kind == Kind::Comment {
                // Fica na coluna onde estava, para os que estão alinhados assim continuarem.
                let width = out[start..].rsplit('\n').next().unwrap_or("").chars().count();
                let is_first_line = parts[..index].iter().all(|part| !part.text.contains('\n'));
                let moved = if is_first_line { (part.column + indent).saturating_sub(before) } else { part.column };
                let column = moved.max(width + 1);
                out.extend(core::iter::repeat_n(' ', column - width));
            } else if !alone && has_space(previous, part, starts_value) {
                out.push(' ');
            }
        }
        out.push_str(part.text);
        alone = part.kind == Kind::Symbol && (part.text == "!" || part.text == "-" && starts_value);
    }
    out.truncate(out.trim_end_matches([' ', '\t']).len());
    out.push('\n');
}

fn has_space(before: &Part, part: &Part, starts_value: bool) -> bool {
    fn symbol<'a>(part: &Part<'a>) -> &'a [u8] {
        if part.kind == Kind::Symbol { part.text.as_bytes() } else { &[] }
    }
    match (symbol(before), symbol(part)) {
        (b"." | b".." | b"..=" | b"(" | b"[", _) => false,
        (_, b"." | b".." | b"..=" | b"," | b";" | b":" | b")" | b"]") => false,
        (b"{", b"}") => false,
        // Chamar uma função, ou ir buscar um lugar de uma lista.
        (_, b"(" | b"[") => starts_value,
        _ => true,
    }
}

/// As partes de uma linha, e o que vem depois dela.
fn split_line(source: &str) -> Option<(Vec<Part<'_>>, &str)> {
    let mut parts = Vec::new();
    let mut at = 0;
    let mut column = 0;
    while let Some(letter) = source[at..].chars().next() {
        let rest = &source[at..];
        let (kind, len) = match letter {
            '\n' => return Some((parts, &rest[1..])),
            letter if letter.is_whitespace() => {
                at += letter.len_utf8();
                column += 1;
                continue;
            }
            '#' => (Kind::Comment, line_len(rest)),
            '/' if rest.starts_with("//") => (Kind::Comment, line_len(rest)),
            '"' => (Kind::Text, text_len(rest)?),
            letter if letter.is_alphanumeric() || letter == '_' => (Kind::Word, word_len(rest)),
            letter => (Kind::Symbol, LONG_SYMBOLS.iter().find(|symbol| rest.starts_with(**symbol)).map_or(letter.len_utf8(), |symbol| symbol.len())),
        };
        let text = if kind == Kind::Comment { rest[..len].trim_end() } else { &rest[..len] };
        parts.push(Part { kind, text, column });
        match rest[..len].rsplit_once('\n') {
            Some((_, last)) => column = last.chars().count(),
            None => column += rest[..len].chars().count(),
        }
        at += len;
    }
    Some((parts, ""))
}

fn line_len(text: &str) -> usize {
    text.find('\n').unwrap_or(text.len())
}

/// Um nome, ou um número com a sua vírgula e o seu expoente.
fn word_len(text: &str) -> usize {
    let plain = |text: &str| text.find(|letter: char| !letter.is_alphanumeric() && letter != '_').unwrap_or(text.len());
    let mut len = plain(text);
    let is_digit = |at: usize| text.as_bytes().get(at).is_some_and(u8::is_ascii_digit);
    if !is_digit(0) {
        return len;
    }
    if text[len..].starts_with('.') && is_digit(len + 1) {
        len += 1 + plain(&text[len + 1..]);
    }
    // Em `2.5e-3` o sinal faz parte do número; em `0xe-3` é uma conta.
    let is_exponent = text[..len].ends_with(['e', 'E']) && !text.starts_with("0x");
    if is_exponent && text[len..].starts_with(['-', '+']) && is_digit(len + 1) {
        len += 1 + plain(&text[len + 1..]);
    }
    len
}

/// Até às aspas que fecham, a saltar as que estiverem dentro de uma conta entre chavetas.
fn text_len(text: &str) -> Option<usize> {
    let long = text.starts_with("\"\"\"");
    let mut at = if long { 3 } else { 1 };
    loop {
        let rest = &text[at..];
        let letter = rest.chars().next()?;
        at += letter.len_utf8();
        match letter {
            '"' if !long => return Some(at),
            '"' if rest.starts_with("\"\"\"") => return Some(at + 2),
            '\n' if !long => return None,
            '\\' => at += text[at..].chars().next()?.len_utf8(),
            '{' if rest.starts_with("{{") => at += 1,
            '{' => {
                let (mut depth, mut quoted) = (1, false);
                while depth > 0 {
                    let letter = text[at..].chars().next()?;
                    at += letter.len_utf8();
                    match letter {
                        '\n' => return None,
                        '"' => quoted = !quoted,
                        '{' if !quoted => depth += 1,
                        '}' if !quoted => depth -= 1,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_go_where_they_should() {
        for (messy, tidy_one) in [
            ("let x=1+2*-3", "let x = 1 + 2 * -3"),
            ("if a>-1 and(b<2 or!c){f( x,y ) }", "if a > -1 and (b < 2 or !c) { f(x, y) }"),
            ("for i in 0 .. len( a )-1{print (a [i])}", "for i in 0..len(a) - 1 { print(a[i]) }"),
            ("let m:[text:float]=[ : ]", "let m: [text: float] = [:]"),
            ("return[1,2][0]-1", "return [1, 2][0] - 1"),
            ("p . x-=2.5e-3-0xe-1", "p.x -= 2.5e-3 - 0xe - 1"),
            ("fn f(a:int)->[int]{}", "fn f(a: int) -> [int] {}"),
            ("print(\"a  {b( \"}\" )+1}  \\\" #\")  # fim  ", "print(\"a  {b( \"}\" )+1}  \\\" #\")  # fim"),
        ] {
            assert_eq!(tidy(messy).unwrap(), format!("{tidy_one}\n"));
        }
    }

    #[test]
    fn lines_go_inside_their_braces() {
        let messy = "\n\nfn a() {\nif b {\n  f([\n1,\n], {\n})\n}else{\n# nada\n}\n\n\n\n}\nlet t = \"\"\"a\n   b\"\"\"\n\n";
        let good = "fn a() {\n    if b {\n        f([\n            1,\n        ], {\n        })\n    } else {\n        # nada\n    }\n\n}\nlet t = \"\"\"a\n   b\"\"\"\n";
        assert_eq!(tidy(messy).unwrap(), good);
        assert_eq!(tidy("let a = 1   # um\nlet bc = 2  # dois").unwrap(), "let a = 1   # um\nlet bc = 2  # dois\n");
        assert_eq!((tidy("print(\"a"), tidy(""), tidy(")}]")), (None, Some(String::new()), Some(") }]\n".into())));
    }
}
