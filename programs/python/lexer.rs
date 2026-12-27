//! Lexer for the native vibeOS Python 3 interpreter (`no_std` + `alloc`).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq)]
pub struct SyntaxError {
    pub line: usize,
    pub msg: String,
}

impl SyntaxError {
    pub fn new(line: usize, msg: impl Into<String>) -> Self {
        Self { line, msg: msg.into() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FStrPart {
    Text(String),
    Expr {
        source: String,
        line: usize,
        spec: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    // Literals
    Int(i64),
    Float(f64),
    Str(String),
    FStr(Vec<FStrPart>),
    Name(String),

    // Keywords
    And,
    As,
    Assert,
    Break,
    Class,
    Continue,
    Def,
    Del,
    Elif,
    Else,
    Except,
    False,
    Finally,
    For,
    From,
    Global,
    If,
    Import,
    In,
    Is,
    Lambda,
    None,
    Not,
    Or,
    Pass,
    Raise,
    Return,
    True,
    Try,
    While,
    With,

    // Operators
    Plus,
    Minus,
    Star,
    Slash,
    DoubleSlash,
    Percent,
    DoubleStar,
    Pipe,
    Amp,
    Eq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    DoubleSlashEq,
    PercentEq,
    EqEq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,

    // Delimiters
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Dot,
    Semicolon,

    // Layout
    Newline,
    Indent,
    Dedent,
    Eof,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
}

pub fn tokenize(source: &str) -> Result<Vec<Token>, SyntaxError> {
    tokenize_from(source, 1)
}

pub fn tokenize_from(source: &str, start_line: usize) -> Result<Vec<Token>, SyntaxError> {
    let mut lexer = Lexer::new(source, start_line);
    lexer.run()
}

struct Lexer<'a> {
    bytes: &'a [u8],
    src: &'a str,
    pos: usize,
    line: usize,
    indent_stack: Vec<usize>,
    paren_depth: usize,
    at_line_start: bool,
    tokens: Vec<Token>,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str, start_line: usize) -> Self {
        Self {
            bytes: src.as_bytes(),
            src,
            pos: 0,
            line: start_line,
            indent_stack: alloc::vec![0],
            paren_depth: 0,
            at_line_start: true,
            tokens: Vec::new(),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }

    fn peek_char(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn bump_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.pos += ch.len_utf8();
        if ch == '\n' {
            self.line += 1;
        }
        Some(ch)
    }

    fn push(&mut self, kind: TokenKind, line: usize) {
        self.tokens.push(Token { kind, line });
    }

    fn last_is_layout(&self) -> bool {
        matches!(
            self.tokens.last().map(|t| &t.kind),
            None | Some(TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent)
        )
    }

    fn skip_comment(&mut self) {
        while let Some(b) = self.peek() {
            if b == b'\n' || b == b'\r' {
                break;
            }
            self.pos += 1;
        }
    }

    fn consume_newline(&mut self) {
        if self.peek() == Some(b'\r') {
            self.pos += 1;
            if self.peek() == Some(b'\n') {
                self.pos += 1;
            }
        } else if self.peek() == Some(b'\n') {
            self.pos += 1;
        }
        self.line += 1;
    }

    fn run(&mut self) -> Result<Vec<Token>, SyntaxError> {
        while self.pos < self.bytes.len() {
            if self.at_line_start && self.paren_depth == 0 {
                let mut col = 0usize;
                let line_start = self.line;
                loop {
                    match self.peek() {
                        Some(b' ') => {
                            self.pos += 1;
                            col += 1;
                        }
                        Some(b'\t') => {
                            self.pos += 1;
                            col = (col / 8 + 1) * 8;
                        }
                        Some(b'\x0c') => {
                            // Form feed resets column in Python.
                            self.pos += 1;
                            col = 0;
                        }
                        _ => break,
                    }
                }
                match self.peek() {
                    None => break,
                    Some(b'#') => {
                        self.skip_comment();
                        if matches!(self.peek(), Some(b'\n' | b'\r')) {
                            self.consume_newline();
                        }
                        continue;
                    }
                    Some(b'\n' | b'\r') => {
                        self.consume_newline();
                        continue;
                    }
                    _ => {}
                }

                let top = *self.indent_stack.last().unwrap_or(&0);
                if col > top {
                    self.indent_stack.push(col);
                    self.push(TokenKind::Indent, line_start);
                } else if col < top {
                    while let Some(&level) = self.indent_stack.last() {
                        if level == col {
                            break;
                        }
                        if level < col {
                            return Err(SyntaxError::new(
                                line_start,
                                "unindent does not match any outer indentation level",
                            ));
                        }
                        self.indent_stack.pop();
                        self.push(TokenKind::Dedent, line_start);
                    }
                }
                self.at_line_start = false;
            }

            let Some(b) = self.peek() else { break };
            let tok_line = self.line;

            match b {
                b' ' | b'\t' | b'\x0c' => {
                    self.pos += 1;
                }
                b'#' => {
                    self.skip_comment();
                }
                b'\n' | b'\r' => {
                    self.consume_newline();
                    if self.paren_depth == 0 {
                        if !self.last_is_layout() {
                            self.push(TokenKind::Newline, tok_line);
                        }
                        self.at_line_start = true;
                    }
                }
                b'\\' => {
                    self.pos += 1;
                    if matches!(self.peek(), Some(b'\n' | b'\r')) {
                        self.consume_newline();
                    } else {
                        return Err(SyntaxError::new(
                            tok_line,
                            "unexpected character after line continuation character",
                        ));
                    }
                }
                b'\'' | b'"' => {
                    let s = self.read_string(false, false)?;
                    self.push(TokenKind::Str(s), tok_line);
                }
                b'0'..=b'9' => {
                    let kind = self.read_number(tok_line)?;
                    self.push(kind, tok_line);
                }
                b'.' if matches!(self.peek_at(1), Some(b'0'..=b'9')) => {
                    let kind = self.read_number(tok_line)?;
                    self.push(kind, tok_line);
                }
                b'(' => {
                    self.pos += 1;
                    self.paren_depth += 1;
                    self.push(TokenKind::LParen, tok_line);
                }
                b')' => {
                    self.pos += 1;
                    if self.paren_depth == 0 {
                        return Err(SyntaxError::new(tok_line, "unmatched ')'"));
                    }
                    self.paren_depth -= 1;
                    self.push(TokenKind::RParen, tok_line);
                }
                b'[' => {
                    self.pos += 1;
                    self.paren_depth += 1;
                    self.push(TokenKind::LBracket, tok_line);
                }
                b']' => {
                    self.pos += 1;
                    if self.paren_depth == 0 {
                        return Err(SyntaxError::new(tok_line, "unmatched ']'"));
                    }
                    self.paren_depth -= 1;
                    self.push(TokenKind::RBracket, tok_line);
                }
                b'{' => {
                    self.pos += 1;
                    self.paren_depth += 1;
                    self.push(TokenKind::LBrace, tok_line);
                }
                b'}' => {
                    self.pos += 1;
                    if self.paren_depth == 0 {
                        return Err(SyntaxError::new(tok_line, "unmatched '}'"));
                    }
                    self.paren_depth -= 1;
                    self.push(TokenKind::RBrace, tok_line);
                }
                b',' => {
                    self.pos += 1;
                    self.push(TokenKind::Comma, tok_line);
                }
                b':' => {
                    self.pos += 1;
                    self.push(TokenKind::Colon, tok_line);
                }
                b'.' => {
                    self.pos += 1;
                    self.push(TokenKind::Dot, tok_line);
                }
                b';' => {
                    self.pos += 1;
                    self.push(TokenKind::Semicolon, tok_line);
                }
                b'+' => {
                    self.pos += 1;
                    let kind = if self.peek() == Some(b'=') {
                        self.pos += 1;
                        TokenKind::PlusEq
                    } else {
                        TokenKind::Plus
                    };
                    self.push(kind, tok_line);
                }
                b'-' => {
                    self.pos += 1;
                    let kind = if self.peek() == Some(b'=') {
                        self.pos += 1;
                        TokenKind::MinusEq
                    } else {
                        TokenKind::Minus
                    };
                    self.push(kind, tok_line);
                }
                b'*' => {
                    self.pos += 1;
                    let kind = match self.peek() {
                        Some(b'*') => {
                            self.pos += 1;
                            TokenKind::DoubleStar
                        }
                        Some(b'=') => {
                            self.pos += 1;
                            TokenKind::StarEq
                        }
                        _ => TokenKind::Star,
                    };
                    self.push(kind, tok_line);
                }
                b'/' => {
                    self.pos += 1;
                    let kind = match self.peek() {
                        Some(b'/') => {
                            self.pos += 1;
                            if self.peek() == Some(b'=') {
                                self.pos += 1;
                                TokenKind::DoubleSlashEq
                            } else {
                                TokenKind::DoubleSlash
                            }
                        }
                        Some(b'=') => {
                            self.pos += 1;
                            TokenKind::SlashEq
                        }
                        _ => TokenKind::Slash,
                    };
                    self.push(kind, tok_line);
                }
                b'%' => {
                    self.pos += 1;
                    let kind = if self.peek() == Some(b'=') {
                        self.pos += 1;
                        TokenKind::PercentEq
                    } else {
                        TokenKind::Percent
                    };
                    self.push(kind, tok_line);
                }
                b'|' => {
                    self.pos += 1;
                    self.push(TokenKind::Pipe, tok_line);
                }
                b'&' => {
                    self.pos += 1;
                    self.push(TokenKind::Amp, tok_line);
                }
                b'=' => {
                    self.pos += 1;
                    let kind = if self.peek() == Some(b'=') {
                        self.pos += 1;
                        TokenKind::EqEq
                    } else {
                        TokenKind::Eq
                    };
                    self.push(kind, tok_line);
                }
                b'!' => {
                    if self.peek_at(1) == Some(b'=') {
                        self.pos += 2;
                        self.push(TokenKind::NotEq, tok_line);
                    } else {
                        return Err(SyntaxError::new(tok_line, "invalid syntax: unexpected '!'"));
                    }
                }
                b'<' => {
                    self.pos += 1;
                    let kind = if self.peek() == Some(b'=') {
                        self.pos += 1;
                        TokenKind::LtEq
                    } else {
                        TokenKind::Lt
                    };
                    self.push(kind, tok_line);
                }
                b'>' => {
                    self.pos += 1;
                    let kind = if self.peek() == Some(b'=') {
                        self.pos += 1;
                        TokenKind::GtEq
                    } else {
                        TokenKind::Gt
                    };
                    self.push(kind, tok_line);
                }
                _ => {
                    let ch = self.peek_char().ok_or_else(|| SyntaxError::new(tok_line, "invalid utf-8"))?;
                    if is_ident_start(ch) {
                        if let Some(tok) = self.try_prefixed_string(tok_line)? {
                            self.push(tok, tok_line);
                        } else {
                            let name = self.read_ident();
                            let kind = keyword_or_name(name);
                            self.push(kind, tok_line);
                        }
                    } else {
                        return Err(SyntaxError::new(
                            tok_line,
                            format!("invalid character '{}'", ch),
                        ));
                    }
                }
            }
        }

        if self.paren_depth > 0 {
            return Err(SyntaxError::new(self.line, "unexpected EOF while parsing"));
        }

        if !self.last_is_layout() {
            self.push(TokenKind::Newline, self.line);
        }
        while self.indent_stack.len() > 1 {
            self.indent_stack.pop();
            self.push(TokenKind::Dedent, self.line);
        }
        self.push(TokenKind::Eof, self.line);
        Ok(core::mem::take(&mut self.tokens))
    }

    fn try_prefixed_string(&mut self, tok_line: usize) -> Result<Option<TokenKind>, SyntaxError> {
        let b0 = self.peek().unwrap_or(0);
        let b1 = self.peek_at(1);
        let b2 = self.peek_at(2);
        let (skip, is_raw, is_fstr) = match (b0.to_ascii_lowercase(), b1.map(|c| c.to_ascii_lowercase()), b2) {
            (b'f', Some(b'\'' | b'"'), _) => (1, false, true),
            (b'r', Some(b'\'' | b'"'), _) => (1, true, false),
            (b'r', Some(b'f'), Some(b'\'' | b'"')) | (b'f', Some(b'r'), Some(b'\'' | b'"')) => {
                (2, true, true)
            }
            _ => return Ok(None),
        };
        self.pos += skip;
        if is_fstr {
            let parts = self.read_fstring(is_raw, tok_line)?;
            Ok(Some(TokenKind::FStr(parts)))
        } else {
            let s = self.read_string(is_raw, false)?;
            Ok(Some(TokenKind::Str(s)))
        }
    }

    fn read_ident(&mut self) -> String {
        let start = self.pos;
        while let Some(ch) = self.peek_char() {
            if is_ident_continue(ch) {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
        self.src[start..self.pos].to_string()
    }

    fn read_number(&mut self, tok_line: usize) -> Result<TokenKind, SyntaxError> {
        let start = self.pos;
        if self.peek() == Some(b'0') {
            match self.peek_at(1) {
                Some(b'x' | b'X') => {
                    self.pos += 2;
                    let digits = self.read_digits(|b| b.is_ascii_hexdigit());
                    if digits.is_empty() {
                        return Err(SyntaxError::new(tok_line, "invalid hexadecimal literal"));
                    }
                    let v = i64::from_str_radix(&digits, 16)
                        .map_err(|_| SyntaxError::new(tok_line, "integer literal too large"))?;
                    return Ok(TokenKind::Int(v));
                }
                Some(b'o' | b'O') => {
                    self.pos += 2;
                    let digits = self.read_digits(|b| matches!(b, b'0'..=b'7'));
                    if digits.is_empty() {
                        return Err(SyntaxError::new(tok_line, "invalid octal literal"));
                    }
                    let v = i64::from_str_radix(&digits, 8)
                        .map_err(|_| SyntaxError::new(tok_line, "integer literal too large"))?;
                    return Ok(TokenKind::Int(v));
                }
                Some(b'b' | b'B') => {
                    self.pos += 2;
                    let digits = self.read_digits(|b| matches!(b, b'0' | b'1'));
                    if digits.is_empty() {
                        return Err(SyntaxError::new(tok_line, "invalid binary literal"));
                    }
                    let v = i64::from_str_radix(&digits, 2)
                        .map_err(|_| SyntaxError::new(tok_line, "integer literal too large"))?;
                    return Ok(TokenKind::Int(v));
                }
                _ => {}
            }
        }

        let mut is_float = false;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() || b == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }

        if self.peek() == Some(b'.') && self.peek_at(1) != Some(b'.') {
            let after_dot_ident = self.peek_at(1).is_some_and(|b| b.is_ascii_alphabetic() || b == b'_');
            if !after_dot_ident || self.pos == start {
                is_float = true;
                self.pos += 1;
                while let Some(b) = self.peek() {
                    if b.is_ascii_digit() || b == b'_' {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            }
        }

        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() || b == b'_' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.pos == exp_start {
                return Err(SyntaxError::new(tok_line, "invalid float literal exponent"));
            }
        }

        let raw = &self.src[start..self.pos];
        let cleaned: String = raw.chars().filter(|&c| c != '_').collect();
        if is_float {
            let v = cleaned
                .parse::<f64>()
                .map_err(|_| SyntaxError::new(tok_line, "invalid float literal"))?;
            Ok(TokenKind::Float(v))
        } else {
            let v = cleaned
                .parse::<i64>()
                .map_err(|_| SyntaxError::new(tok_line, "integer literal too large"))?;
            Ok(TokenKind::Int(v))
        }
    }

    fn read_digits(&mut self, valid: impl Fn(u8) -> bool) -> String {
        let mut out = String::new();
        while let Some(b) = self.peek() {
            if b == b'_' {
                self.pos += 1;
            } else if valid(b) {
                out.push(b as char);
                self.pos += 1;
            } else {
                break;
            }
        }
        out
    }

    fn read_quote_delim(&mut self) -> (u8, bool) {
        let quote = self.peek().unwrap_or(b'\'');
        let triple = self.peek_at(1) == Some(quote) && self.peek_at(2) == Some(quote);
        self.pos += if triple { 3 } else { 1 };
        (quote, triple)
    }

    fn matches_close_quote(&self, quote: u8, triple: bool) -> bool {
        if triple {
            self.peek() == Some(quote) && self.peek_at(1) == Some(quote) && self.peek_at(2) == Some(quote)
        } else {
            self.peek() == Some(quote)
        }
    }

    fn read_escape(&mut self, is_raw: bool, tok_line: usize) -> Result<Option<String>, SyntaxError> {
        // Backslash already consumed.
        let Some(ch) = self.bump_char() else {
            return Err(SyntaxError::new(tok_line, "unterminated string literal"));
        };
        if is_raw {
            if ch == '\r' && self.peek() == Some(b'\n') {
                self.pos += 1;
                return Ok(Some("\\\n".to_string()));
            }
            let mut s = String::from("\\");
            s.push(ch);
            return Ok(Some(s));
        }
        let mut out = String::new();
        match ch {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '\\' => out.push('\\'),
            '\'' => out.push('\''),
            '"' => out.push('"'),
            '0' => out.push('\0'),
            'a' => out.push('\x07'),
            'b' => out.push('\x08'),
            'f' => out.push('\x0c'),
            'v' => out.push('\x0b'),
            '\n' => return Ok(None),
            '\r' => {
                if self.peek() == Some(b'\n') {
                    self.pos += 1;
                }
                self.line += 1;
                return Ok(None);
            }
            'x' => out.push(self.read_hex_escape(2, tok_line)?),
            'u' => out.push(self.read_hex_escape(4, tok_line)?),
            'U' => out.push(self.read_hex_escape(8, tok_line)?),
            other => {
                out.push('\\');
                out.push(other);
            }
        }
        Ok(Some(out))
    }

    fn read_hex_escape(&mut self, count: usize, tok_line: usize) -> Result<char, SyntaxError> {
        let mut val = 0u32;
        for _ in 0..count {
            let Some(b) = self.peek() else {
                return Err(SyntaxError::new(tok_line, "truncated escape sequence"));
            };
            let digit = (b as char)
                .to_digit(16)
                .ok_or_else(|| SyntaxError::new(tok_line, "invalid hex escape sequence"))?;
            val = val * 16 + digit;
            self.pos += 1;
        }
        char::from_u32(val)
            .ok_or_else(|| SyntaxError::new(tok_line, "invalid unicode escape value"))
    }

    fn read_string(&mut self, is_raw: bool, _is_fstr: bool) -> Result<String, SyntaxError> {
        let start_line = self.line;
        let (quote, triple) = self.read_quote_delim();
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            if self.matches_close_quote(quote, triple) {
                self.pos += if triple { 3 } else { 1 };
                return Ok(out);
            }
            let ch = self.bump_char().unwrap();
            if ch == '\\' {
                if let Some(esc) = self.read_escape(is_raw, start_line)? {
                    out.push_str(&esc);
                }
            } else if ch == '\r' {
                if self.peek() == Some(b'\n') {
                    self.pos += 1;
                    self.line += 1;
                } else {
                    self.line += 1;
                }
                if !triple {
                    return Err(SyntaxError::new(start_line, "unterminated string literal"));
                }
                out.push('\n');
            } else if ch == '\n' {
                if !triple {
                    return Err(SyntaxError::new(start_line, "unterminated string literal"));
                }
                out.push('\n');
            } else {
                out.push(ch);
            }
        }
        Err(SyntaxError::new(start_line, "unterminated string literal"))
    }

    fn read_fstring(&mut self, is_raw: bool, start_line: usize) -> Result<Vec<FStrPart>, SyntaxError> {
        let (quote, triple) = self.read_quote_delim();
        let mut parts = Vec::new();
        let mut text = String::new();

        while self.pos < self.bytes.len() {
            if self.matches_close_quote(quote, triple) {
                self.pos += if triple { 3 } else { 1 };
                if !text.is_empty() {
                    parts.push(FStrPart::Text(text));
                }
                return Ok(parts);
            }
            let ch = self.bump_char().unwrap();
            match ch {
                '\\' => {
                    if let Some(esc) = self.read_escape(is_raw, start_line)? {
                        text.push_str(&esc);
                    }
                }
                '\r' => {
                    if self.peek() == Some(b'\n') {
                        self.pos += 1;
                    }
                    self.line += 1;
                    if !triple {
                        return Err(SyntaxError::new(start_line, "unterminated f-string literal"));
                    }
                    text.push('\n');
                }
                '\n' => {
                    if !triple {
                        return Err(SyntaxError::new(start_line, "unterminated f-string literal"));
                    }
                    text.push('\n');
                }
                '}' => {
                    if self.peek() == Some(b'}') {
                        self.pos += 1;
                        text.push('}');
                    } else {
                        return Err(SyntaxError::new(
                            self.line,
                            "f-string: single '}' is not allowed",
                        ));
                    }
                }
                '{' => {
                    if self.peek() == Some(b'{') {
                        self.pos += 1;
                        text.push('{');
                        continue;
                    }
                    if !text.is_empty() {
                        parts.push(FStrPart::Text(core::mem::take(&mut text)));
                    }
                    let expr_line = self.line;
                    let (source, spec) = self.read_fstring_expr(expr_line)?;
                    if source.trim().is_empty() {
                        return Err(SyntaxError::new(
                            expr_line,
                            "f-string: empty expression not allowed",
                        ));
                    }
                    parts.push(FStrPart::Expr { source, line: expr_line, spec });
                }
                other => text.push(other),
            }
        }
        Err(SyntaxError::new(start_line, "unterminated f-string literal"))
    }

    fn read_fstring_expr(&mut self, expr_line: usize) -> Result<(String, Option<String>), SyntaxError> {
        let mut expr = String::new();
        let mut spec: Option<String> = None;
        let mut depth = 0usize; // (), [], {}
        let mut in_spec = false;
        let mut string_quote: Option<(u8, bool)> = None;

        while self.pos < self.bytes.len() {
            if let Some((q, is_triple)) = string_quote {
                if self.matches_close_quote(q, is_triple) {
                    let count = if is_triple { 3 } else { 1 };
                    for _ in 0..count {
                        let c = self.bump_char().unwrap();
                        if in_spec {
                            spec.as_mut().unwrap().push(c);
                        } else {
                            expr.push(c);
                        }
                    }
                    string_quote = None;
                    continue;
                }
                let c = self.bump_char().unwrap();
                let dst = if in_spec { spec.as_mut().unwrap() } else { &mut expr };
                dst.push(c);
                if c == '\\' {
                    if let Some(next) = self.bump_char() {
                        dst.push(next);
                    }
                }
                continue;
            }

            let Some(ch) = self.bump_char() else { break };
            match ch {
                '\'' | '"' if !in_spec => {
                    let q = ch as u8;
                    let is_triple = self.peek() == Some(q) && self.peek_at(1) == Some(q);
                    expr.push(ch);
                    if is_triple {
                        expr.push(self.bump_char().unwrap());
                        expr.push(self.bump_char().unwrap());
                    }
                    string_quote = Some((q, is_triple));
                }
                '(' | '[' | '{' => {
                    depth += 1;
                    if in_spec {
                        spec.as_mut().unwrap().push(ch);
                    } else {
                        expr.push(ch);
                    }
                }
                ')' | ']' => {
                    if depth == 0 {
                        return Err(SyntaxError::new(
                            expr_line,
                            "f-string: unmatched closing bracket",
                        ));
                    }
                    depth -= 1;
                    if in_spec {
                        spec.as_mut().unwrap().push(ch);
                    } else {
                        expr.push(ch);
                    }
                }
                '}' => {
                    if depth == 0 {
                        return Ok((expr, spec));
                    }
                    depth -= 1;
                    if in_spec {
                        spec.as_mut().unwrap().push(ch);
                    } else {
                        expr.push(ch);
                    }
                }
                ':' if depth == 0 && !in_spec => {
                    in_spec = true;
                    spec = Some(String::new());
                }
                other => {
                    if in_spec {
                        spec.as_mut().unwrap().push(other);
                    } else {
                        expr.push(other);
                    }
                }
            }
        }
        Err(SyntaxError::new(expr_line, "f-string: expecting '}'"))
    }
}

fn is_ident_start(ch: char) -> bool {
    ch == '_' || ch.is_alphabetic()
}

fn is_ident_continue(ch: char) -> bool {
    ch == '_' || ch.is_alphanumeric()
}

fn keyword_or_name(name: String) -> TokenKind {
    match name.as_str() {
        "and" => TokenKind::And,
        "as" => TokenKind::As,
        "assert" => TokenKind::Assert,
        "break" => TokenKind::Break,
        "class" => TokenKind::Class,
        "continue" => TokenKind::Continue,
        "def" => TokenKind::Def,
        "del" => TokenKind::Del,
        "elif" => TokenKind::Elif,
        "else" => TokenKind::Else,
        "except" => TokenKind::Except,
        "False" => TokenKind::False,
        "finally" => TokenKind::Finally,
        "for" => TokenKind::For,
        "from" => TokenKind::From,
        "global" => TokenKind::Global,
        "if" => TokenKind::If,
        "import" => TokenKind::Import,
        "in" => TokenKind::In,
        "is" => TokenKind::Is,
        "lambda" => TokenKind::Lambda,
        "None" => TokenKind::None,
        "not" => TokenKind::Not,
        "or" => TokenKind::Or,
        "pass" => TokenKind::Pass,
        "raise" => TokenKind::Raise,
        "return" => TokenKind::Return,
        "True" => TokenKind::True,
        "try" => TokenKind::Try,
        "while" => TokenKind::While,
        "with" => TokenKind::With,
        _ => TokenKind::Name(name),
    }
}
