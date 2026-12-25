//! Lê as linhas de um programa em Assembly: palavras, contas e o que vem a seguir a cada
//! instrução.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Parênteses dentro de parênteses: ninguém precisa de mais.
const MAX_DEPTH: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Word(String),
    Number(i64),
    Float(f64),
    /// `1b` ou `1f`: o 1 mais próximo para trás, ou para a frente se for verdade.
    Near(u32, bool),
    Text(Vec<u8>),
    Symbol(&'static str),
}

const SYMBOLS: [&str; 32] =
    ["<<", ">>", "==", "!=", "<>", "<=", ">=", "&&", "||", "<", ">", "#", ",", "[", "]", "!", "=", ":", "(", ")", "+", "-", "*", "/", "%", "&", "|", "^", "~", "{", "}", ";"];

fn is_word(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '.' | '$')
}

/// Uma letra a seguir a uma barra, e quantas letras ocupa.
fn escape(letters: &[char]) -> Option<(u8, usize)> {
    Some(match letters.first()? {
        'n' => (b'\n', 1),
        't' => (b'\t', 1),
        'r' => (b'\r', 1),
        '\\' => (b'\\', 1),
        '"' => (b'"', 1),
        '\'' => (b'\'', 1),
        'x' => {
            let digits: String = letters[1..].iter().take(2).take_while(|letter| letter.is_ascii_hexdigit()).collect();
            (u8::from_str_radix(&digits, 16).ok()?, 1 + digits.len())
        }
        '0'..='7' => {
            let digits: String = letters.iter().take(3).take_while(|letter| letter.is_digit(8)).collect();
            (u32::from_str_radix(&digits, 8).ok()? as u8, digits.len())
        }
        _ => return None,
    })
}

fn number(word: &str) -> Option<Token> {
    let small = word.to_ascii_lowercase();
    let radix = |digits: &str, radix| u64::from_str_radix(digits, radix).ok().map(|value| Token::Number(value as i64));
    if let Some(digits) = small.strip_prefix("0x") {
        return radix(digits, 16);
    }
    if let Some(digits) = small.strip_prefix("0b").filter(|digits| !digits.is_empty()) {
        return radix(digits, 2);
    }
    if let Some(digits) = small.strip_suffix(['b', 'f']).filter(|digits| digits.bytes().all(|digit| digit.is_ascii_digit())) {
        return Some(Token::Near(digits.parse().ok()?, small.ends_with('f')));
    }
    if small.contains(['.', 'e']) {
        return small.parse().ok().map(Token::Float);
    }
    // Um zero à esquerda quer dizer octal, como nos outros assemblers.
    if small.len() > 1 && small.starts_with('0') { radix(&small[1..], 8) } else { radix(&small, 10) }
}

/// As palavras de uma linha, já sem comentários.
pub fn tokens(line: &str) -> Result<Vec<Token>> {
    let letters: Vec<char> = line.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        let rest = &letters[at..];
        match rest[0] {
            letter if letter.is_whitespace() => at += 1,
            '"' => {
                let mut text = Vec::new();
                at += 1;
                loop {
                    match letters.get(at) {
                        None => return Err("falta fechar as aspas".into()),
                        Some('"') => break,
                        Some('\\') => {
                            let (byte, count) = escape(&letters[at + 1..]).ok_or("não conheço o que está a seguir a esta \\")?;
                            text.push(byte);
                            at += 1 + count;
                        }
                        Some(letter) => {
                            text.extend_from_slice(letter.encode_utf8(&mut [0; 4]).as_bytes());
                            at += 1;
                        }
                    }
                }
                at += 1;
                tokens.push(Token::Text(text));
            }
            '\'' => {
                let (value, count) = match rest.get(1) {
                    Some('\\') => escape(&rest[2..]).map(|(byte, count)| (byte.into(), count + 1)).ok_or("não conheço esta letra")?,
                    Some(letter) => (*letter as i64, 1),
                    None => return Err("falta a letra a seguir a '".into()),
                };
                tokens.push(Token::Number(value));
                at += 1 + count;
                at += usize::from(letters.get(at) == Some(&'\''));
            }
            letter if is_word(letter) => {
                let is_number = letter.is_ascii_digit();
                let mut len = rest.iter().position(|letter| !is_word(*letter)).unwrap_or(rest.len());
                // 1.5e-3
                let is_exponent = |len: usize| rest[..len].contains(&'.') && matches!(rest[len - 1], 'e' | 'E') && matches!(rest.get(len), Some('-' | '+'));
                if is_number && is_exponent(len) {
                    len += 1 + rest[len + 1..].iter().position(|letter| !is_word(*letter)).unwrap_or(rest.len() - len - 1);
                }
                let word: String = rest[..len].iter().collect();
                tokens.push(if is_number { number(&word).ok_or_else(|| alloc::format!("{word} não é um número"))? } else { Token::Word(word) });
                at += len;
            }
            letter => {
                let found = SYMBOLS.iter().find(|symbol| symbol.chars().zip(rest).filter(|(a, b)| a == *b).count() == symbol.len());
                let symbol = found.ok_or_else(|| alloc::format!("não sei o que é {letter}"))?;
                tokens.push(Token::Symbol(symbol));
                at += symbol.len();
            }
        }
    }
    Ok(tokens)
}

/// Uma conta que se faz ao montar o programa.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Number(i64),
    /// Um ponto sozinho: o sítio onde se está.
    Here,
    Name(String),
    Near(u32, bool),
    Unary(&'static str, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Class {
    X,
    W,
    D,
    S,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Register {
    pub class: Class,
    /// O 31 é a pilha ou o zero.
    pub number: u32,
    pub is_stack: bool,
}

impl Register {
    pub fn named(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        let new = |class, number, is_stack| Some(Self { class, number, is_stack });
        match name.as_str() {
            "sp" => return new(Class::X, 31, true),
            "wsp" => return new(Class::W, 31, true),
            "xzr" => return new(Class::X, 31, false),
            "wzr" => return new(Class::W, 31, false),
            "fp" => return new(Class::X, 29, false),
            "lr" => return new(Class::X, 30, false),
            _ => {}
        }
        let (class, most) = match name.as_bytes().first()? {
            b'x' => (Class::X, 30),
            b'w' => (Class::W, 30),
            b'd' => (Class::D, 31),
            b's' => (Class::S, 31),
            _ => return None,
        };
        let digits = &name[1..];
        let number = digits.parse().ok().filter(|number| *number <= most)?;
        (digits.len() == 1 || !digits.starts_with('0')).then_some(())?;
        new(class, number, false)
    }

    pub fn is_general(self) -> bool {
        matches!(self.class, Class::X | Class::W)
    }

    pub fn is_zero(self) -> bool {
        self.is_general() && self.number == 31 && !self.is_stack
    }
}

/// Deslocar ou esticar um registo, e quanto se disse.
#[derive(Clone, Debug, PartialEq)]
pub struct Shift {
    pub kind: &'static str,
    pub amount: Option<Expr>,
}

const SHIFTS: [&str; 12] = ["lsl", "lsr", "asr", "ror", "uxtb", "uxth", "uxtw", "uxtx", "sxtb", "sxth", "sxtw", "sxtx"];

#[derive(Clone, Debug, PartialEq)]
pub enum Index {
    None,
    Number(Expr),
    /// `:lo12:nome`
    Low(Expr),
    Register(Register, Option<Shift>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    Register(Register),
    Shift(Shift),
    Number(Expr),
    Float(f64),
    /// `=conta`
    Literal(Expr),
    Low(Expr),
    /// `[base, índice]`, e com `!` a base fica com o sítio novo.
    Memory { base: Register, index: Index, moves: bool },
}

/// O que certos nomes querem dizer neste ponto do programa.
#[derive(Default)]
pub struct Known {
    /// Os registos com nome próprio, de `.req`.
    pub aliases: BTreeMap<String, Register>,
    /// Quantas vezes já se deu um valor a cada nome de `.set`: quem o usa fica com o de agora.
    pub versions: BTreeMap<String, u32>,
}

impl Known {
    pub fn register(&self, name: &str) -> Option<Register> {
        Register::named(name).or_else(|| self.aliases.get(&name.to_ascii_lowercase()).copied())
    }

    /// Como se guarda um nome, para não se confundir com o valor que ele tiver depois.
    pub fn version(&self, name: &str) -> String {
        self.versions.get(name).map_or_else(|| name.into(), |version| versioned(name, *version))
    }
}

pub fn versioned(name: &str, version: u32) -> String {
    alloc::format!("{name}\0{version}")
}

/// Quem lê os tokens de uma instrução.
pub struct Reader<'a> {
    tokens: &'a [Token],
    known: &'a Known,
    at: usize,
    depth: usize,
}

type Result<T> = core::result::Result<T, String>;

fn shown(token: Option<&Token>) -> String {
    match token {
        None => "o fim da linha".into(),
        Some(Token::Word(word)) => word.clone(),
        Some(Token::Number(number)) => number.to_string(),
        Some(Token::Float(number)) => number.to_string(),
        Some(Token::Near(number, ahead)) => alloc::format!("{number}{}", if *ahead { 'f' } else { 'b' }),
        Some(Token::Text(_)) => "um texto".into(),
        Some(Token::Symbol(symbol)) => (*symbol).into(),
    }
}

impl<'a> Reader<'a> {
    pub fn new(tokens: &'a [Token], known: &'a Known) -> Self {
        Self { tokens, known, at: 0, depth: 0 }
    }

    pub fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.at)
    }

    pub fn next(&mut self) -> Option<&'a Token> {
        self.at += 1;
        self.tokens.get(self.at - 1)
    }

    pub fn is_done(&self) -> bool {
        self.at >= self.tokens.len()
    }

    pub fn accept(&mut self, symbol: &str) -> bool {
        let found = matches!(self.peek(), Some(Token::Symbol(other)) if *other == symbol);
        self.at += usize::from(found);
        found
    }

    pub fn expect(&mut self, symbol: &str) -> Result<()> {
        if self.accept(symbol) { Ok(()) } else { Err(alloc::format!("esperava {symbol} e apareceu {}", shown(self.peek()))) }
    }

    pub fn finish(&self) -> Result<()> {
        if self.is_done() { Ok(()) } else { Err(alloc::format!("não percebo o que está a mais no fim da linha: {}", shown(self.peek()))) }
    }

    pub fn word(&mut self) -> Result<&'a str> {
        match self.next() {
            Some(Token::Word(word)) => Ok(word),
            other => Err(alloc::format!("esperava um nome e apareceu {}", shown(other))),
        }
    }

    pub fn expression(&mut self) -> Result<Expr> {
        self.sums(0)
    }

    /// Por ordem, da última conta a fazer-se para a primeira.
    fn sums(&mut self, level: usize) -> Result<Expr> {
        const LEVELS: [&[&str]; 6] =
            [&["||"], &["&&"], &["==", "!=", "<>", "<", "<=", ">", ">="], &["+", "-"], &["|", "&", "^"], &["*", "/", "%", "<<", ">>"]];
        let Some(operators) = LEVELS.get(level) else { return self.one() };
        let mut left = self.sums(level + 1)?;
        let mut count = 0;
        loop {
            let Some(operator) = operators.iter().find(|operator| self.accept(operator)) else { return Ok(left) };
            // Cada conta fica dentro da seguinte, e desfazê-las também gasta pilha.
            count += 1;
            if count > 200 {
                return Err("esta conta é grande demais".into());
            }
            left = Expr::Binary(operator, Box::new(left), Box::new(self.sums(level + 1)?));
        }
    }

    fn one(&mut self) -> Result<Expr> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("esta conta tem parênteses a mais".into());
        }
        let value = match self.next() {
            Some(Token::Number(number)) => Expr::Number(*number),
            Some(Token::Near(number, ahead)) => Expr::Near(*number, *ahead),
            Some(Token::Word(word)) if word == "." => Expr::Here,
            Some(Token::Word(word)) if Register::named(word).is_some() => return Err(alloc::format!("{word} é um registo, e aqui é preciso um número")),
            Some(Token::Word(word)) => Expr::Name(self.known.version(word)),
            Some(Token::Symbol("(")) => {
                let inside = self.expression()?;
                self.expect(")")?;
                inside
            }
            Some(Token::Symbol(sign @ ("-" | "~" | "+" | "!"))) => Expr::Unary(sign, Box::new(self.one()?)),
            other => return Err(alloc::format!("esperava um número ou um nome e apareceu {}", shown(other))),
        };
        self.depth -= 1;
        Ok(value)
    }

    /// Um número com vírgula, se for isso que está a seguir.
    pub fn float(&mut self) -> Option<f64> {
        let rest = &self.tokens[self.at.min(self.tokens.len())..];
        let (value, count) = match rest {
            [Token::Float(value), ..] => (*value, 1),
            [Token::Symbol("-"), Token::Float(value), ..] => (-value, 2),
            _ => return None,
        };
        self.at += count;
        Some(value)
    }

    fn low(&mut self) -> Result<Option<Expr>> {
        if !self.accept(":") {
            return Ok(None);
        }
        if self.word()? != "lo12" {
            return Err("só conheço :lo12:".into());
        }
        self.expect(":")?;
        self.expression().map(Some)
    }

    fn register(&mut self) -> Option<Register> {
        let Some(Token::Word(word)) = self.peek() else { return None };
        let register = self.known.register(word)?;
        self.at += 1;
        Some(register)
    }

    fn shift(&mut self) -> Result<Option<Shift>> {
        let Some(Token::Word(word)) = self.peek() else { return Ok(None) };
        let Some(kind) = SHIFTS.iter().find(|kind| kind.eq_ignore_ascii_case(word)) else { return Ok(None) };
        self.at += 1;
        let amount = if self.accept("#") || !matches!(self.peek(), None | Some(Token::Symbol(","  | "]"))) { Some(self.expression()?) } else { None };
        Ok(Some(Shift { kind, amount }))
    }

    fn memory(&mut self) -> Result<Operand> {
        let base = self.register().filter(|base| base.class == Class::X && !base.is_zero());
        let base = base.ok_or("entre [ ] vem primeiro o registo com o endereço, como [x1] ou [sp]")?;
        let index = if !self.accept(",") {
            Index::None
        } else if let Some(register) = self.register() {
            let shift = if self.accept(",") { Some(self.shift()?.ok_or("esperava lsl, uxtw ou sxtw")?) } else { None };
            Index::Register(register, shift)
        } else {
            self.accept("#");
            match self.low()? {
                Some(low) => Index::Low(low),
                None => Index::Number(self.expression()?),
            }
        };
        self.expect("]")?;
        let moves = self.accept("!");
        Ok(Operand::Memory { base, index, moves })
    }

    fn operand(&mut self) -> Result<Operand> {
        if self.accept("[") {
            return self.memory();
        }
        if self.accept("=") {
            return self.expression().map(Operand::Literal);
        }
        if let Some(register) = self.register() {
            return Ok(Operand::Register(register));
        }
        if let Some(shift) = self.shift()? {
            return Ok(Operand::Shift(shift));
        }
        self.accept("#");
        if let Some(value) = self.float() {
            return Ok(Operand::Float(value));
        }
        if let Some(low) = self.low()? {
            return Ok(Operand::Low(low));
        }
        self.expression().map(Operand::Number)
    }

    /// Tudo o que vem a seguir ao nome de uma instrução.
    pub fn operands(&mut self) -> Result<Vec<Operand>> {
        let mut operands = Vec::new();
        if self.is_done() {
            return Ok(operands);
        }
        loop {
            operands.push(self.operand()?);
            if !self.accept(",") {
                break;
            }
        }
        self.finish()?;
        Ok(operands)
    }
}
