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
    Q,
    D,
    S,
    H,
    B,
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
            b'q' => (Class::Q, 31),
            b'h' => (Class::H, 31),
            b'b' => (Class::B, 31),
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

    /// Dos que levam números com vírgula.
    pub fn is_fraction(self) -> bool {
        matches!(self.class, Class::D | Class::S)
    }

    pub fn is_zero(self) -> bool {
        self.is_general() && self.number == 31 && !self.is_stack
    }
}

/// Um registo visto como uma fila de números: `v0.4s` são quatro de 32 bits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vector {
    pub number: u32,
    /// Cada número tem 8 bits, deslocados disto para a esquerda.
    pub size: u32,
    /// O registo todo, e não só a metade de baixo.
    pub is_full: bool,
}

const SHAPES: [[&str; 2]; 4] = [["8b", "16b"], ["4h", "8h"], ["2s", "4s"], ["1d", "2d"]];

impl Vector {
    pub fn shape(self) -> &'static str {
        SHAPES[self.size as usize][usize::from(self.is_full)]
    }

    /// Com números do dobro do tamanho, num registo cheio.
    pub fn double(self) -> Self {
        Self { size: (self.size + 1).min(3), is_full: true, ..self }
    }
}

/// Um dos números de um registo: `v0.s[1]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub number: u32,
    pub size: u32,
    pub index: Expr,
}

/// Registos seguidos, `{v0.4s, v1.4s}`, ou um número de cada um, `{v0.s, v1.s}[2]`.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    /// O primeiro.
    pub shape: Vector,
    pub count: u32,
    pub lane: Option<Expr>,
}

/// O que está depois do ponto em `v0.4s` ou `v0.s`.
enum Part {
    Shape(Vector),
    Size(u32, u32),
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
    Vector(Vector),
    Lane(Lane),
    List(List),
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
    /// Os que são de um `v`, que se usam com a forma atrás: `cores.4s`.
    pub vectors: BTreeMap<String, u32>,
    /// Quantas vezes já se deu um valor a cada nome de `.set`: quem o usa fica com o de agora.
    pub versions: BTreeMap<String, u32>,
}

impl Known {
    pub fn register(&self, name: &str) -> Option<Register> {
        Register::named(name).or_else(|| self.aliases.get(&name.to_ascii_lowercase()).copied())
    }

    /// `v0`, ou outro nome que se lhe tenha dado.
    pub fn vector(&self, name: &str) -> Option<u32> {
        let name = name.to_ascii_lowercase();
        let digits = name.strip_prefix('v').filter(|digits| digits.len() == 1 || !digits.starts_with('0'));
        digits.and_then(|digits| digits.parse().ok()).filter(|number| *number < 32).or_else(|| self.vectors.get(&name).copied())
    }

    fn part(&self, word: &str) -> Option<Part> {
        let (name, end) = word.rsplit_once('.')?;
        let (number, end) = (self.vector(name)?, end.to_ascii_lowercase());
        if let Some(size) = ["b", "h", "s", "d"].iter().position(|size| *size == end) {
            return Some(Part::Size(number, size as u32));
        }
        let find = |(size, pair): (usize, &[&str; 2])| Some(Vector { number, size: size as u32, is_full: pair.iter().position(|shape| *shape == end)? == 1 });
        SHAPES.iter().enumerate().find_map(find).map(Part::Shape)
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

    fn part(&mut self) -> Option<Part> {
        let Some(Token::Word(word)) = self.peek() else { return None };
        let part = self.known.part(word)?;
        self.at += 1;
        Some(part)
    }

    /// O que está entre [ ] a seguir a um registo: qual dos números dele.
    fn index(&mut self) -> Result<Expr> {
        self.expect("[")?;
        self.accept("#");
        let index = self.expression()?;
        self.expect("]")?;
        Ok(index)
    }

    /// Já se leu a chaveta.
    fn list(&mut self) -> Result<Operand> {
        const HINT: &str = "entre { } vão registos seguidos, como {v0.4s, v1.4s}";
        let mut first: Option<(Vector, bool)> = None;
        let mut count = 0;
        let mut is_range = false;
        loop {
            let (found, has_lane) = match self.part().ok_or(HINT)? {
                Part::Shape(shape) => (shape, false),
                Part::Size(number, size) => (Vector { number, size, is_full: true }, true),
            };
            let (start, is_lane) = *first.get_or_insert((found, has_lane));
            let place = (found.number + 32 - start.number) % 32;
            if (found.size, found.is_full, has_lane) != (start.size, start.is_full, is_lane) || if is_range { place == 0 || place > 3 } else { place != count } {
                return Err(HINT.into());
            }
            count = place + 1;
            if is_range || !self.accept(",") {
                if is_range || !self.accept("-") {
                    break;
                }
                if count != 1 {
                    return Err(HINT.into());
                }
                is_range = true;
            }
        }
        self.expect("}")?;
        let (shape, is_lane) = first.filter(|_| count <= 4).ok_or(HINT)?;
        let lane = if is_lane { Some(self.index()?) } else { None };
        Ok(Operand::List(List { shape, count, lane }))
    }

    fn operand(&mut self) -> Result<Operand> {
        if self.accept("[") {
            return self.memory();
        }
        if self.accept("{") {
            return self.list();
        }
        match self.part() {
            Some(Part::Shape(vector)) => return Ok(Operand::Vector(vector)),
            Some(Part::Size(number, size)) => return Ok(Operand::Lane(Lane { number, size, index: self.index()? })),
            None => {}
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
