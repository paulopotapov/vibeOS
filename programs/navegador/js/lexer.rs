//! Parte um programa em palavras.

use alloc::rc::Rc;
use alloc::string::{String, ToString};

use super::bigint::Big;
use super::names::{self, Key, Names};
use super::text::{Builder, Text};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Um nome, mesmo que seja dos reservados.
    Name(Key),
    /// `#nome`, já com o cardinal.
    Private(Key),
    Number(f64),
    BigInt(Rc<Big>),
    Text,
    /// Um `` ` ``: o resto lê-se com `template`.
    Template,
    /// Um sinal, como está escrito.
    Sign(&'static str),
    End,
}

#[derive(Clone)]
pub struct Token {
    pub kind: Kind,
    /// O que valem as aspas.
    pub text: Option<Text>,
    pub start: usize,
    pub line: u32,
    /// Há uma mudança de linha antes disto.
    pub after_line: bool,
}

pub struct Lexer<'a> {
    pub source: &'a str,
    pub at: usize,
    pub line: u32,
}

/// O sinal que começa aqui: do maior para o mais pequeno, para o maior ganhar. Cada letra só
/// olha para os seus, que um programa apertado é quase só sinais.
fn sign_at(rest: &[u8]) -> Option<&'static str> {
    let candidates: &[&'static str] = match rest.first()? {
        b'>' => &[">>>=", ">>=", ">>>", ">=", ">>", ">"],
        b'.' => &["...", "."],
        b'=' => &["===", "=>", "==", "="],
        b'!' => &["!==", "!=", "!"],
        b'*' => &["**=", "*=", "**", "*"],
        b'<' => &["<<=", "<=", "<<", "<"],
        b'&' => &["&&=", "&&", "&=", "&"],
        b'|' => &["||=", "||", "|=", "|"],
        b'?' => &["??=", "??", "?.", "?"],
        b'+' => &["++", "+=", "+"],
        b'-' => &["--", "-=", "-"],
        b'/' => &["/=", "/"],
        b'%' => &["%=", "%"],
        b'^' => &["^=", "^"],
        b'{' => &["{"],
        b'}' => &["}"],
        b'(' => &["("],
        b')' => &[")"],
        b'[' => &["["],
        b']' => &["]"],
        b';' => &[";"],
        b',' => &[","],
        b'~' => &["~"],
        b':' => &[":"],
        _ => return None,
    };
    candidates.iter().find(|sign| sign.len() == 1 || rest.starts_with(sign.as_bytes())).copied()
}

fn is_line_end(letter: char) -> bool {
    matches!(letter, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn starts_name(letter: char) -> bool {
    letter.is_alphabetic() || matches!(letter, '$' | '_' | '\\')
}

fn is_in_name(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '$' | '_' | '\\' | '\u{200c}' | '\u{200d}')
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str) -> Self {
        Self { source, at: 0, line: 1 }
    }

    fn rest(&self) -> &'a str {
        &self.source[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let letter = self.peek()?;
        self.at += letter.len_utf8();
        self.line += u32::from(letter == '\n');
        Some(letter)
    }

    /// Passa os espaços e os comentários. Verdade se mudou de linha.
    fn skip(&mut self) -> Result<bool, String> {
        let mut lines = false;
        loop {
            let rest = self.rest();
            let bytes = rest.as_bytes();
            match bytes.first() {
                Some(b' ' | b'\t' | 11 | 12) => self.at += 1,
                Some(b'\n' | b'\r') => {
                    self.bump();
                    lines = true;
                }
                Some(b'/') if bytes.get(1) == Some(&b'/') => self.at += rest.find(is_line_end).unwrap_or(rest.len()),
                Some(b'/') if bytes.get(1) == Some(&b'*') => {
                    let end = rest[2..].find("*/").ok_or("Invalid or unexpected token")? + 4;
                    let inside = rest[..end].bytes().filter(|byte| *byte == b'\n').count() as u32;
                    lines |= inside > 0;
                    self.line += inside;
                    self.at += end;
                }
                // Os comentários à moda do HTML ainda aparecem dentro de páginas antigas.
                Some(b'<') if rest.starts_with("<!--") => self.at += rest.find(is_line_end).unwrap_or(rest.len()),
                Some(b'-') if rest.starts_with("-->") && (lines || self.at == 0) => self.at += rest.find(is_line_end).unwrap_or(rest.len()),
                Some(b'#') if self.at == 0 && rest.starts_with("#!") => self.at += rest.find(is_line_end).unwrap_or(rest.len()),
                Some(128..) => match self.peek() {
                    Some(letter) if letter.is_whitespace() || letter == '\u{feff}' => {
                        lines |= is_line_end(letter);
                        self.bump();
                    }
                    _ => return Ok(lines),
                },
                _ => return Ok(lines),
            }
        }
    }

    pub fn next(&mut self, names: &mut Names) -> Result<Token, String> {
        let after_line = self.skip()?;
        let (start, line) = (self.at, self.line);
        let mut text = None;
        let kind = match self.peek() {
            None => Kind::End,
            Some('0'..='9') => self.number()?,
            Some('.') if self.rest()[1..].starts_with(|letter: char| letter.is_ascii_digit()) => self.number()?,
            Some(quote @ ('"' | '\'')) => {
                self.bump();
                text = Some(self.quoted(quote)?);
                Kind::Text
            }
            Some('`') => {
                self.at += 1;
                Kind::Template
            }
            Some('#') => {
                self.at += 1;
                let name = self.name()?;
                Kind::Private(names.intern(&Text::from(alloc::format!("{}#{name}", names::PRIVATE))))
            }
            Some(letter) if starts_name(letter) => {
                let rest = self.rest();
                let end = rest.bytes().position(|byte| !(byte.is_ascii_alphanumeric() || byte == b'$' || byte == b'_')).unwrap_or(rest.len());
                // Quase sempre é só ASCII e não tem nada para traduzir.
                if end > 0 && rest.as_bytes().get(end).is_none_or(|byte| byte.is_ascii() && *byte != b'\\') {
                    self.at += end;
                    Kind::Name(names.intern_ascii(&rest[..end]))
                } else {
                    let name = self.name()?;
                    Kind::Name(names.intern(&Text::from(name)))
                }
            }
            Some(letter) => {
                let rest = self.rest();
                let sign = sign_at(rest.as_bytes()).ok_or_else(|| alloc::format!("Invalid or unexpected token {letter}"))?;
                // `a?.5:b` não é uma cadeia.
                let sign = if sign == "?." && rest[2..].starts_with(|letter: char| letter.is_ascii_digit()) { "?" } else { sign };
                self.at += sign.len();
                Kind::Sign(sign)
            }
        };
        Ok(Token { kind, text, start, line, after_line })
    }

    fn name(&mut self) -> Result<String, String> {
        let rest = self.rest();
        let end = rest.find(|letter| !is_in_name(letter)).unwrap_or(rest.len());
        if !rest[..end].contains('\\') {
            self.at += end;
            return if end == 0 { Err("Invalid or unexpected token".into()) } else { Ok(rest[..end].to_string()) };
        }
        let mut name = String::new();
        while let Some(letter) = self.peek().filter(|letter| is_in_name(*letter)) {
            self.bump();
            let code = if letter == '\\' {
                if self.bump() != Some('u') {
                    return Err("Invalid Unicode escape sequence".into());
                }
                self.unicode()?
            } else {
                letter.into()
            };
            name.extend(char::from_u32(code));
        }
        Ok(name)
    }

    fn number(&mut self) -> Result<Kind, String> {
        let rest = self.rest();
        let bytes = rest.as_bytes();
        let base = match bytes.get(1) {
            Some(b'x' | b'X') if bytes[0] == b'0' => 16,
            Some(b'o' | b'O') if bytes[0] == b'0' => 8,
            Some(b'b' | b'B') if bytes[0] == b'0' => 2,
            _ => 10,
        };
        if base != 10 {
            let end = rest[2..].find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_').map_or(rest.len(), |end| end + 2);
            let digits = rest[2..end].trim_end_matches('n');
            self.at += end;
            if digits.len() < end - 2 {
                return Big::parse(digits, base).map(|big| Kind::BigInt(Rc::new(big))).ok_or_else(|| "Invalid or unexpected token".into());
            }
            let digit = |letter: char| letter.to_digit(base).ok_or("Invalid or unexpected token");
            let number = digits.chars().filter(|letter| *letter != '_').try_fold(0.0, |all, letter| Ok::<f64, &str>(all * f64::from(base) + f64::from(digit(letter)?)))?;
            return if digits.is_empty() { Err("Invalid or unexpected token".into()) } else { Ok(Kind::Number(number)) };
        }
        let digits = |from: usize| rest[from..].find(|letter: char| !letter.is_ascii_digit() && letter != '_').map_or(rest.len(), |end| end + from);
        let mut end = digits(0);
        // 017 é o 15 à moda antiga.
        let is_old = end > 1 && bytes[0] == b'0' && bytes[1..end].iter().all(|digit| (b'0'..=b'7').contains(digit));
        if is_old {
            self.at += end;
            return Ok(Kind::Number(rest[1..end].bytes().fold(0.0, |all, digit| all * 8.0 + f64::from(digit - b'0'))));
        }
        if rest[end..].starts_with('n') {
            self.at += end + 1;
            return Big::parse(&rest[..end], 10).map(|big| Kind::BigInt(Rc::new(big))).ok_or_else(|| "Invalid or unexpected token".into());
        }
        if rest[end..].starts_with('.') {
            end = digits(end + 1);
        }
        if rest[end..].starts_with(['e', 'E']) {
            let sign = end + 1 + usize::from(rest[end + 1..].starts_with(['+', '-']));
            if rest[sign..].starts_with(|letter: char| letter.is_ascii_digit()) {
                end = digits(sign);
            }
        }
        if rest[end..].starts_with(starts_name) {
            return Err("Invalid or unexpected token".into());
        }
        self.at += end;
        rest[..end].replace('_', "").parse().map(Kind::Number).map_err(|_| "Invalid or unexpected token".into())
    }

    fn quoted(&mut self, quote: char) -> Result<Text, String> {
        let rest = self.rest();
        // Quase sempre não há nada para traduzir.
        if let Some(end) = rest.find([quote, '\\', '\n']).filter(|end| rest[*end..].starts_with(quote)) {
            self.at += end + 1;
            return Ok(Text::from(&rest[..end]));
        }
        let mut out = Builder::default();
        loop {
            match self.bump() {
                Some(letter) if letter == quote => return Ok(out.finish()),
                Some('\\') => {
                    self.escape(&mut out)?;
                }
                None | Some('\n' | '\r') => return Err("Invalid or unexpected token".into()),
                Some(letter) => out.letter(letter.into()),
            }
        }
    }

    fn hex(&mut self, count: usize) -> Result<u32, String> {
        let digits = self.rest().get(..count).and_then(|digits| u32::from_str_radix(digits, 16).ok());
        self.at += if digits.is_some() { count } else { 0 };
        digits.ok_or_else(|| "Invalid hexadecimal escape sequence".into())
    }

    /// O que vem a seguir a `\u`.
    fn unicode(&mut self) -> Result<u32, String> {
        let Some(rest) = self.rest().strip_prefix('{') else { return self.hex(4) };
        let end = rest.find('}').ok_or("Invalid Unicode escape sequence")?;
        self.at += end + 2;
        u32::from_str_radix(&rest[..end], 16).ok().filter(|code| *code < 0x11_0000).ok_or_else(|| "Undefined Unicode code-point".into())
    }

    fn escape(&mut self, out: &mut Builder) -> Result<(), String> {
        let code = match self.bump().ok_or("Invalid or unexpected token")? {
            'n' => 10,
            't' => 9,
            'r' => 13,
            'b' => 8,
            'f' => 12,
            'v' => 11,
            'x' => self.hex(2)?,
            'u' => self.unicode()?,
            '\r' => {
                if self.peek() == Some('\n') {
                    self.bump();
                }
                return Ok(());
            }
            letter if is_line_end(letter) => return Ok(()),
            digit @ '0'..='7' => {
                let mut code = u32::from(digit) - 48;
                while let Some(digit) = self.peek().and_then(|letter| letter.to_digit(8)).filter(|digit| code * 8 + digit < 256) {
                    code = code * 8 + digit;
                    self.at += 1;
                }
                code
            }
            letter => letter.into(),
        };
        out.letter(code);
        Ok(())
    }

    /// Um bocado de um modelo, até ao fim ou ao próximo `${`: o que vale, se se perceber, como
    /// está escrito, e se foi o último.
    pub fn template(&mut self) -> Result<(Option<Text>, Text, bool), String> {
        let start = self.at;
        let mut out = Builder::default();
        let mut good = true;
        loop {
            let here = self.at;
            let is_last = match self.bump().ok_or("Unterminated template literal")? {
                '`' => true,
                '$' if self.rest().starts_with('{') => {
                    self.at += 1;
                    false
                }
                '\\' => {
                    good &= self.escape(&mut out).is_ok();
                    continue;
                }
                '\r' => {
                    if self.peek() != Some('\n') {
                        out.push(10);
                    }
                    continue;
                }
                letter => {
                    out.letter(letter.into());
                    continue;
                }
            };
            let raw = Text::from(self.source[start..here].replace("\r\n", "\n").replace('\r', "\n"));
            return Ok((good.then(|| out.finish()), raw, is_last));
        }
    }

    /// Uma expressão regular, a partir do `/` que está em `start`: o que procura e os modos.
    pub fn regex(&mut self, start: usize) -> Result<(Text, Text), String> {
        self.at = start + 1;
        let mut in_set = false;
        loop {
            match self.bump().filter(|letter| !is_line_end(*letter)).ok_or("Invalid regular expression: missing /")? {
                '\\' => drop(self.bump()),
                '[' => in_set = true,
                ']' => in_set = false,
                '/' if !in_set => break,
                _ => {}
            }
        }
        let pattern = Text::from(&self.source[start + 1..self.at - 1]);
        let rest = self.rest();
        let end = rest.find(|letter| !is_in_name(letter)).unwrap_or(rest.len());
        self.at += end;
        Ok((pattern, Text::from(&rest[..end])))
    }
}
