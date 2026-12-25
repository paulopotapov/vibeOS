//! A calculadora: lê uma conta escrita e devolve o resultado. Inteiros são
//! exatos até 38 algarismos; o resto usa números com vírgula de 64 bits.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::maths;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    Whole(i128),
    Real(f64),
}

use Number::{Real, Whole};

impl Number {
    pub fn real(self) -> f64 {
        match self {
            Whole(value) => value as f64,
            Real(value) => value,
        }
    }

    /// Um resultado com vírgula que deu certo volta a ser inteiro.
    fn from_real(value: f64) -> Self {
        if value.abs() < 9_007_199_254_740_992.0 && value == maths::floor(value) {
            Whole(value as i128)
        } else {
            Real(value)
        }
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Whole(value) => write!(f, "{value}"),
            Real(value) => {
                // 15 algarismos são os que um f64 garante: 0.1+0.2 dá 0.3.
                let mut digits = alloc::format!("{value:.14e}");
                if let Ok(rounded) = digits.parse::<f64>() {
                    let size = rounded.abs();
                    if size != 0.0 && !(1e-6..1e21).contains(&size) {
                        digits = alloc::format!("{rounded:e}");
                    } else {
                        digits = alloc::format!("{rounded}");
                    }
                }
                f.write_str(&digits)
            }
        }
    }
}

/// Lembra-se das variáveis e do último resultado (`ans`).
#[derive(Default)]
pub struct Calculator {
    variables: BTreeMap<String, Number>,
}

pub const HELP: &str = "\
Contas: + - * / % ^ ( )   ex.: (2+3)*4^2
Numeros: 10  2.5  1e3  0xff  0b1010
Funcoes: sqrt abs round floor sin cos tan atan ln log exp
De varios numeros: soma media min max conta, ex.: max(3; 5; 4)
Escolher: se(x > 2; 10; 20)
Constantes: pi e; ans e o resultado anterior
Guardar: x = 3*2, e depois x+1
";

const TOO_DEEP: &str = "conta com demasiados parenteses";
const MAX_DEPTH: usize = 64;

/// De onde vem o valor de um nome que não é da calculadora.
pub trait Names {
    /// `None` se não houver nada com este nome.
    fn get(&self, name: &str) -> Option<Answer>;

    /// Os números que há de um nome a outro, como em `A1:B3`.
    fn range(&self, _from: &str, _to: &str) -> Result<Vec<Number>, String> {
        Err("um intervalo so faz sentido numa folha".to_string())
    }
}

impl Names for BTreeMap<String, Number> {
    fn get(&self, name: &str) -> Option<Answer> {
        BTreeMap::get(self, name).copied().map(Ok)
    }
}

/// Faz uma conta inteira.
pub fn evaluate(text: &str, names: &dyn Names) -> Answer {
    let mut parser = Parser { text, names, depth: 0 };
    let result = parser.sum()?;
    parser.skip_spaces();
    if let Some(extra) = parser.text.chars().next() {
        return Err(alloc::format!("nao percebi a partir de '{extra}'"));
    }
    if !result.real().is_finite() {
        return Err("o resultado nao cabe num numero".to_string());
    }
    Ok(result)
}

impl Calculator {
    /// Faz a conta. Aceita também `nome = conta`.
    pub fn evaluate(&mut self, text: &str) -> Result<Number, String> {
        let (target, expression) = match text.split_once('=') {
            // Dentro de uma função, o igual compara.
            Some((name, expression)) if !name.contains('(') => (Some(variable_name(name.trim())?), expression),
            _ => (None, text),
        };
        let result = evaluate(expression, &self.variables)?;
        self.variables.insert("ans".to_string(), result);
        if let Some(name) = target {
            self.variables.insert(name.to_string(), result);
        }
        Ok(result)
    }
}

fn variable_name(name: &str) -> Result<&str, String> {
    let good = name.starts_with(|first: char| first.is_alphabetic())
        && name.chars().all(|other| other.is_alphanumeric() || other == '_');
    if !good {
        return Err(alloc::format!("'{name}' nao serve como nome"));
    }
    if constant(name).is_some() || name == "ans" {
        return Err(alloc::format!("'{name}' ja tem um significado"));
    }
    Ok(name)
}

fn constant(name: &str) -> Option<f64> {
    match name {
        "pi" => Some(core::f64::consts::PI),
        "e" => Some(core::f64::consts::E),
        _ => None,
    }
}

struct Parser<'a> {
    text: &'a str,
    names: &'a dyn Names,
    depth: usize,
}

pub type Answer = Result<Number, String>;

impl<'a> Parser<'a> {
    fn skip_spaces(&mut self) {
        self.text = self.text.trim_start();
    }

    fn accept(&mut self, symbol: char) -> bool {
        self.skip_spaces();
        match self.text.strip_prefix(symbol) {
            Some(rest) => {
                self.text = rest;
                true
            }
            None => false,
        }
    }

    fn sum(&mut self) -> Answer {
        let mut total = self.product()?;
        loop {
            if self.accept('+') {
                total = add(total, self.product()?);
            } else if self.accept('-') {
                total = add(total, negate(self.product()?));
            } else {
                return Ok(total);
            }
        }
    }

    fn product(&mut self) -> Answer {
        let mut total = self.signed()?;
        loop {
            if self.accept('*') {
                total = multiply(total, self.signed()?);
            } else if self.accept('/') {
                total = divide(total, self.signed()?)?;
            } else if self.accept('%') {
                total = remainder(total, self.signed()?)?;
            } else {
                return Ok(total);
            }
        }
    }

    /// O sinal aplica-se depois da potência: -2^2 é -4.
    fn signed(&mut self) -> Answer {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(TOO_DEEP.to_string());
        }
        let result = if self.accept('-') {
            negate(self.signed()?)
        } else if self.accept('+') {
            self.signed()?
        } else {
            let base = self.value()?;
            if self.accept('^') {
                power(base, self.signed()?)?
            } else {
                base
            }
        };
        self.depth -= 1;
        Ok(result)
    }

    fn value(&mut self) -> Answer {
        if self.accept('(') {
            let inside = self.sum()?;
            if !self.accept(')') {
                return Err("falta fechar um parentese".to_string());
            }
            return Ok(inside);
        }
        match self.text.chars().next() {
            None => Err("a conta acabou a meio".to_string()),
            Some(first) if first.is_ascii_digit() || first == '.' => self.number(),
            Some(first) if first.is_alphabetic() => self.word(),
            Some(first) => Err(alloc::format!("nao percebi '{first}'")),
        }
    }

    fn take_while(&mut self, good: impl Fn(char) -> bool) -> &'a str {
        let end = self.text.find(|other| !good(other)).unwrap_or(self.text.len());
        let (taken, rest) = self.text.split_at(end);
        self.text = rest;
        taken
    }

    fn number(&mut self) -> Answer {
        for (prefix, base) in [("0x", 16), ("0b", 2)] {
            if let Some(rest) = self.text.strip_prefix(prefix) {
                self.text = rest;
                let digits = self.take_while(|digit| digit.is_ascii_alphanumeric());
                return i128::from_str_radix(digits, base).map(Whole).map_err(|_| alloc::format!("{prefix}{digits} nao e um numero"));
            }
        }
        let start = self.text;
        self.take_while(|digit| digit.is_ascii_digit() || digit == '.');
        // Um expoente só conta se tiver algarismos: em "2e" o e é outra coisa.
        if let Some(rest) = self.text.strip_prefix(['e', 'E']) {
            let digits = rest.strip_prefix(['+', '-']).unwrap_or(rest);
            if digits.starts_with(|digit: char| digit.is_ascii_digit()) {
                self.text = digits;
                self.take_while(|digit| digit.is_ascii_digit());
            }
        }
        let number = &start[..start.len() - self.text.len()];
        if let Ok(whole) = number.parse() {
            return Ok(Whole(whole));
        }
        number.parse().map(Number::from_real).map_err(|_| alloc::format!("{number} nao e um numero"))
    }

    fn word(&mut self) -> Answer {
        let name = self.take_while(|other| other.is_alphanumeric() || other == '_');
        if let Some(value) = constant(name) {
            return Ok(Real(value));
        }
        if let Some(value) = self.names.get(name) {
            return value;
        }
        match name {
            "se" => return self.choice(),
            "soma" | "media" | "média" | "min" | "max" | "conta" => {
                let numbers = self.group(name)?;
                return gather(name, &numbers);
            }
            _ => {}
        }
        let known = ["sqrt", "abs", "round", "floor", "sin", "cos", "tan", "atan", "ln", "log", "exp"].contains(&name);
        if !known {
            return Err(alloc::format!("nao conheco '{name}'"));
        }
        if !self.accept('(') {
            return Err(alloc::format!("falta o parentese a seguir a {name}"));
        }
        let argument = self.sum()?;
        if !self.accept(')') {
            return Err("falta fechar um parentese".to_string());
        }
        apply(name, argument)
    }
}

impl Parser<'_> {
    fn open(&mut self, name: &str) -> Result<(), String> {
        if self.accept('(') { Ok(()) } else { Err(alloc::format!("falta o parentese a seguir a {name}")) }
    }

    fn separator(&mut self) -> bool {
        self.accept(';') || self.accept(',')
    }

    /// Os números entre parênteses, um a um ou em intervalos.
    fn group(&mut self, name: &str) -> Result<Vec<Number>, String> {
        self.open(name)?;
        let mut numbers = Vec::new();
        loop {
            self.skip_spaces();
            let start = self.text;
            let from = self.take_while(char::is_alphanumeric);
            if !from.is_empty() && self.accept(':') {
                self.skip_spaces();
                let to = self.take_while(char::is_alphanumeric);
                numbers.extend(self.names.range(from, to)?);
            } else {
                self.text = start;
                numbers.push(self.nested()?);
            }
            if !self.separator() {
                break;
            }
        }
        if self.accept(')') { Ok(numbers) } else { Err("falta fechar um parentese".to_string()) }
    }

    /// Uma conta dentro de uma função: também conta para o limite de profundidade.
    fn nested(&mut self) -> Answer {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(TOO_DEEP.to_string());
        }
        let result = self.sum()?;
        self.depth -= 1;
        Ok(result)
    }

    /// `se(a > b; isto; aquilo)`. Só se faz a conta que se escolhe: a outra pode ser uma
    /// divisão por zero.
    fn choice(&mut self) -> Answer {
        const SHAPE: &str = "usa se(a > b; isto; aquilo)";
        self.open("se")?;
        let a = self.nested()?;
        self.skip_spaces();
        let sign = self.take_while(|other| "<>=!".contains(other));
        let holds = if sign.is_empty() {
            a.real() != 0.0
        } else {
            let b = self.nested()?;
            let order = match (a, b) {
                // Os inteiros grandes não cabem certos num número com vírgula.
                (Whole(a), Whole(b)) => a.cmp(&b),
                _ => a.real().partial_cmp(&b.real()).ok_or("nao da para comparar")?,
            };
            match sign {
                "=" | "==" => order.is_eq(),
                "<>" | "!=" => order.is_ne(),
                "<" => order.is_lt(),
                ">" => order.is_gt(),
                "<=" => order.is_le(),
                ">=" => order.is_ge(),
                _ => return Err(alloc::format!("nao percebi '{sign}'")),
            }
        };
        if !self.separator() {
            return Err(SHAPE.to_string());
        }
        if !holds {
            self.skip_part();
            if !self.separator() {
                return Err(SHAPE.to_string());
            }
        }
        let result = self.nested()?;
        if holds {
            if !self.separator() {
                return Err(SHAPE.to_string());
            }
            self.skip_part();
        }
        if self.accept(')') { Ok(result) } else { Err("falta fechar um parentese".to_string()) }
    }

    /// Passa à frente de uma conta, sem a fazer.
    fn skip_part(&mut self) {
        let mut inside = 0;
        let end = self.text.find(|letter| {
            match letter {
                '(' => inside += 1,
                ')' if inside > 0 => inside -= 1,
                ')' | ';' | ',' if inside == 0 => return true,
                _ => {}
            }
            false
        });
        self.text = &self.text[end.unwrap_or(self.text.len())..];
    }
}

fn gather(name: &str, numbers: &[Number]) -> Answer {
    let better = |wanted: core::cmp::Ordering| {
        let first = *numbers.first().ok_or("nao ha numeros nenhuns")?;
        Ok(numbers.iter().fold(first, |best, number| if number.real().partial_cmp(&best.real()) == Some(wanted) { *number } else { best }))
    };
    let total = || numbers.iter().fold(Whole(0), |total, number| add(total, *number));
    match name {
        "conta" => Ok(Whole(numbers.len() as i128)),
        "soma" => Ok(total()),
        "min" => better(core::cmp::Ordering::Less),
        "max" => better(core::cmp::Ordering::Greater),
        _ if numbers.is_empty() => Err("nao ha numeros nenhuns".to_string()),
        _ => divide(total(), Whole(numbers.len() as i128)),
    }
}

fn apply(name: &str, argument: Number) -> Answer {
    if let ("abs" | "round" | "floor", Whole(value)) = (name, argument) {
        return Ok(if name == "abs" { value.checked_abs().map_or(Real(argument.real().abs()), Whole) } else { argument });
    }
    let x = argument.real();
    let result = match name {
        "sqrt" if x < 0.0 => return Err("raiz de um numero negativo".to_string()),
        "ln" | "log" if x <= 0.0 => return Err("logaritmo de um numero que nao e positivo".to_string()),
        "sqrt" => maths::sqrt(x),
        "abs" => x.abs(),
        "round" => maths::round(x),
        "floor" => maths::floor(x),
        // Um ângulo que devia dar zero certo dá uma poeira de 1e-16.
        "sin" => clean(maths::sin(x)),
        "cos" => clean(maths::cos(x)),
        "tan" => clean(maths::tan(x)),
        "atan" => maths::atan(x),
        "ln" => maths::ln(x),
        "log" => clean_near_whole(maths::ln(x) / core::f64::consts::LN_10),
        _ => maths::exp(x),
    };
    Ok(Number::from_real(result))
}

fn clean(value: f64) -> f64 {
    if value.abs() < 1e-15 { 0.0 } else { value }
}

/// O logaritmo de 1000 é 3, não 2.9999999999999996.
fn clean_near_whole(value: f64) -> f64 {
    let whole = maths::round(value);
    if (value - whole).abs() < 1e-14 * whole.abs().max(1.0) { whole } else { value }
}

/// Faz a conta em inteiros; se não couber, com vírgula.
fn exact(a: Number, b: Number, whole: fn(i128, i128) -> Option<i128>, real: fn(f64, f64) -> f64) -> Number {
    if let (Whole(a), Whole(b)) = (a, b) {
        if let Some(result) = whole(a, b) {
            return Whole(result);
        }
    }
    Real(real(a.real(), b.real()))
}

pub fn add(a: Number, b: Number) -> Number {
    exact(a, b, i128::checked_add, |a, b| a + b)
}

fn multiply(a: Number, b: Number) -> Number {
    exact(a, b, i128::checked_mul, |a, b| a * b)
}

fn negate(a: Number) -> Number {
    match a {
        Whole(value) => value.checked_neg().map_or(Real(-(value as f64)), Whole),
        Real(value) => Real(-value),
    }
}

fn divide(a: Number, b: Number) -> Answer {
    if b.real() == 0.0 {
        return Err("divisao por zero".to_string());
    }
    let whole = |a: i128, b: i128| a.checked_rem(b).filter(|rest| *rest == 0).and_then(|_| a.checked_div(b));
    Ok(exact(a, b, whole, |a, b| a / b))
}

fn remainder(a: Number, b: Number) -> Answer {
    if b.real() == 0.0 {
        return Err("resto da divisao por zero".to_string());
    }
    Ok(exact(a, b, i128::checked_rem, |a, b| a % b))
}

fn power(base: Number, exponent: Number) -> Answer {
    if base.real() == 0.0 && exponent.real() < 0.0 {
        return Err("divisao por zero".to_string());
    }
    if base.real() < 0.0 && exponent.real() != maths::floor(exponent.real()) {
        return Err("potencia com virgula de um numero negativo".to_string());
    }
    let whole = |base: i128, exponent: i128| u32::try_from(exponent).ok().and_then(|exponent| base.checked_pow(exponent));
    Ok(exact(base, exponent, whole, maths::pow))
}
