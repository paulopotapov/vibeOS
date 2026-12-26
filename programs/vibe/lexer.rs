//! Parte o texto de um programa em palavras, números e símbolos.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Int(i64),
    Float(f64),
    /// Texto entre aspas, com contas pelo meio entre chavetas.
    Text(Vec<Piece>),
    Name(String),
    Symbol(&'static str),
    Newline,
    End,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Plain(String),
    /// O que estava entre chavetas, já partido.
    Code(Vec<Placed>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub token: Token,
    pub line: u32,
}

/// Um erro no programa, e em que linha.
#[derive(Clone, Debug, PartialEq)]
pub struct Mistake {
    pub line: u32,
    pub text: String,
}

pub fn mistake<T>(line: u32, text: impl Into<String>) -> Result<T, Mistake> {
    Err(Mistake { line, text: text.into() })
}

/// Do mais comprido para o mais curto, para `<=` não ser lido como `<`.
const SYMBOLS: [&str; 35] = [
    "..=", "->", "=>", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=", "..", "+", "-", "*", "/", "%", "<", ">", "=", "!", "(",
    ")", "{", "}", "[", "]", ",", ":", ".", ";", "&", "|",
];

/// `line` é o número da primeira linha.
pub fn split_from(source: &str, line: u32) -> Result<Vec<Placed>, Mistake> {
    let letters: Vec<char> = source.chars().collect();
    Lexer { letters: &letters, at: 0, line }.run()
}

struct Lexer<'a> {
    letters: &'a [char],
    at: usize,
    line: u32,
}

impl Lexer<'_> {
    fn peek(&self, ahead: usize) -> char {
        self.letters.get(self.at + ahead).copied().unwrap_or('\0')
    }

    fn run(mut self) -> Result<Vec<Placed>, Mistake> {
        let mut out: Vec<Placed> = Vec::new();
        // Dentro de parênteses uma linha nova não acaba nada.
        let mut open: Vec<&str> = Vec::new();
        while self.at < self.letters.len() {
            let line = self.line;
            let letter = self.peek(0);
            let token = match letter {
                '\n' => {
                    self.at += 1;
                    self.line += 1;
                    if matches!(open.last(), Some(&"(" | &"[")) || matches!(out.last(), None | Some(Placed { token: Token::Newline, .. })) {
                        continue;
                    }
                    Token::Newline
                }
                letter if letter.is_whitespace() => {
                    self.at += 1;
                    continue;
                }
                '#' => {
                    self.skip_line();
                    continue;
                }
                '/' if self.peek(1) == '/' => {
                    self.skip_line();
                    continue;
                }
                '"' => self.text()?,
                '0'..='9' => self.number()?,
                letter if letter.is_alphabetic() || letter == '_' => {
                    let start = self.at;
                    while self.peek(0).is_alphanumeric() || self.peek(0) == '_' {
                        self.at += 1;
                    }
                    Token::Name(self.letters[start..self.at].iter().collect())
                }
                _ => {
                    let matches = |symbol: &&&str| symbol.chars().enumerate().all(|(index, letter)| self.peek(index) == letter);
                    let Some(symbol) = SYMBOLS.iter().find(matches) else {
                        return mistake(line, alloc::format!("não percebo o símbolo {letter}"));
                    };
                    self.at += symbol.len();
                    match *symbol {
                        "(" | "[" | "{" => open.push(symbol),
                        ")" | "]" | "}" => drop(open.pop()),
                        _ => {}
                    }
                    Token::Symbol(symbol)
                }
            };
            out.push(Placed { token, line });
        }
        out.push(Placed { token: Token::Newline, line: self.line });
        out.push(Placed { token: Token::End, line: self.line });
        Ok(out)
    }

    fn skip_line(&mut self) {
        while self.at < self.letters.len() && self.peek(0) != '\n' {
            self.at += 1;
        }
    }

    fn number(&mut self) -> Result<Token, Mistake> {
        let line = self.line;
        let digits = |lexer: &mut Self, base: u32| {
            let mut found = String::new();
            while lexer.peek(0).is_digit(base) || lexer.peek(0) == '_' {
                if lexer.peek(0) != '_' {
                    found.push(lexer.peek(0));
                }
                lexer.at += 1;
            }
            found
        };
        if self.peek(0) == '0' && matches!(self.peek(1), 'x' | 'b') {
            let base = if self.peek(1) == 'x' { 16 } else { 2 };
            self.at += 2;
            let text = digits(self, base);
            // Todos os 64 bits servem, por isso lê-se sem sinal.
            return match u64::from_str_radix(&text, base) {
                Ok(value) => Ok(Token::Int(value as i64)),
                Err(_) => mistake(line, "este número não está bem escrito ou é grande demais"),
            };
        }
        let mut text = digits(self, 10);
        let mut whole = true;
        // `0..10` é um intervalo, não um número com vírgula.
        if self.peek(0) == '.' && self.peek(1).is_ascii_digit() {
            whole = false;
            self.at += 1;
            text.push('.');
            text.push_str(&digits(self, 10));
        }
        if matches!(self.peek(0), 'e' | 'E') && (self.peek(1).is_ascii_digit() || matches!(self.peek(1), '-' | '+') && self.peek(2).is_ascii_digit()) {
            whole = false;
            text.push('e');
            self.at += 1;
            if matches!(self.peek(0), '-' | '+') {
                text.push(self.peek(0));
                self.at += 1;
            }
            text.push_str(&digits(self, 10));
        }
        let token = if whole { text.parse().ok().map(Token::Int) } else { text.parse().ok().map(Token::Float) };
        token.map_or_else(|| mistake(line, "este número é grande demais"), Ok)
    }

    fn text(&mut self) -> Result<Token, Mistake> {
        let start = self.line;
        // Entre três aspas cabem várias linhas, e aspas soltas.
        let long = self.peek(1) == '"' && self.peek(2) == '"';
        self.at += if long { 3 } else { 1 };
        let mut pieces = Vec::new();
        let mut plain = String::new();
        loop {
            let letter = self.peek(0);
            if self.at >= self.letters.len() || letter == '\n' && !long {
                return mistake(start, "falta fechar as aspas");
            }
            self.at += 1;
            match letter {
                '"' if !long => break,
                '"' if self.peek(0) == '"' && self.peek(1) == '"' => {
                    self.at += 2;
                    break;
                }
                '\n' => {
                    self.line += 1;
                    plain.push(letter);
                }
                '\\' => {
                    let code = self.peek(0);
                    self.at += 1;
                    plain.push(match code {
                        'n' => '\n',
                        't' => '\t',
                        'e' => '\u{1b}',
                        '\\' | '"' | '{' | '}' => code,
                        _ => return mistake(start, alloc::format!("não conheço \\{code}; há \\n, \\t, \\\", \\\\, \\{{ e \\}}")),
                    });
                }
                '{' if self.peek(0) == '{' => {
                    self.at += 1;
                    plain.push('{');
                }
                '}' if self.peek(0) == '}' => {
                    self.at += 1;
                    plain.push('}');
                }
                '{' => {
                    // Até à chaveta que fecha esta, saltando as que vierem dentro.
                    let from = self.at;
                    let mut depth = 1;
                    let mut quoted = false;
                    while depth > 0 {
                        match self.peek(0) {
                            '\0' | '\n' => return mistake(start, "falta fechar uma chaveta dentro do texto"),
                            '"' => quoted = !quoted,
                            '{' if !quoted => depth += 1,
                            '}' if !quoted => depth -= 1,
                            _ => {}
                        }
                        self.at += 1;
                    }
                    if !plain.is_empty() {
                        pieces.push(Piece::Plain(core::mem::take(&mut plain)));
                    }
                    let inside = Lexer { letters: &self.letters[from..self.at - 1], at: 0, line: self.line };
                    // Um texto dentro de uma conta dentro de um texto, e por aí fora:
                    // cada um é mais curto do que o de fora, mas convém pôr um limite.
                    if self.letters[from..self.at - 1].iter().filter(|letter| **letter == '{').count() > 8 {
                        return mistake(start, "há chavetas a mais dentro deste texto");
                    }
                    pieces.push(Piece::Code(inside.run()?));
                }
                letter => plain.push(letter),
            }
        }
        if !plain.is_empty() || pieces.is_empty() {
            pieces.push(Piece::Plain(plain));
        }
        Ok(Token::Text(pieces))
    }
}

impl Token {
    /// Como se mostra num erro.
    pub fn describe(&self) -> String {
        match self {
            Token::Int(value) => value.to_string(),
            Token::Float(value) => value.to_string(),
            Token::Text(_) => "um texto".to_string(),
            Token::Name(name) => name.clone(),
            Token::Symbol(symbol) => (*symbol).to_string(),
            Token::Newline => "o fim da linha".to_string(),
            Token::End => "o fim do programa".to_string(),
        }
    }
}
