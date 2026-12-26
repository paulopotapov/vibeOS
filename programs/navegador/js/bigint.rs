//! Os `BigInt`: inteiros com sinal do tamanho que for preciso, e as contas com eles.
//! As contas com bits fazem de conta que o número está em complemento para dois, sem fim.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

use super::machine::{Machine, Proto};
use super::value::{Answer, Value};

/// Acima disto é quase de certeza um programa a querer gastar a memória toda.
const MOST_BITS: u64 = 1 << 20;

/// Os bocados de 32 bits vão do menor para o maior, sem zeros no fim: zero não tem nenhum.
#[derive(Debug, PartialEq, Eq)]
pub struct Big {
    negative: bool,
    digits: Vec<u32>,
}

/// Uma conta com dois operandos.
#[derive(Clone, Copy, PartialEq)]
pub enum Work {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    ShrUnsigned,
}

fn trim(digits: &mut Vec<u32>) {
    while digits.last() == Some(&0) {
        digits.pop();
    }
}

fn compare_size(left: &[u32], right: &[u32]) -> Ordering {
    left.len().cmp(&right.len()).then_with(|| left.iter().rev().cmp(right.iter().rev()))
}

fn add_size(left: &[u32], right: &[u32]) -> Vec<u32> {
    let mut carry = 0;
    let mut sum: Vec<u32> = (0..left.len().max(right.len()))
        .map(|at| {
            let all = u64::from(*left.get(at).unwrap_or(&0)) + u64::from(*right.get(at).unwrap_or(&0)) + carry;
            carry = all >> 32;
            all as u32
        })
        .collect();
    sum.push(carry as u32);
    sum
}

/// `left` não pode ser menor do que `right`.
fn sub_size(left: &[u32], right: &[u32]) -> Vec<u32> {
    let mut borrow = 0;
    left.iter()
        .enumerate()
        .map(|(at, digit)| {
            let (first, one) = digit.overflowing_sub(*right.get(at).unwrap_or(&0));
            let (second, two) = first.overflowing_sub(borrow);
            borrow = u32::from(one || two);
            second
        })
        .collect()
}

/// Multiplica por um número pequeno e soma outro.
fn scale(digits: &mut Vec<u32>, by: u32, plus: u32) {
    let mut carry = u64::from(plus);
    for digit in digits.iter_mut() {
        let all = u64::from(*digit) * u64::from(by) + carry;
        *digit = all as u32;
        carry = all >> 32;
    }
    if carry > 0 {
        digits.push(carry as u32);
    }
}

/// Divide por um número pequeno e responde o resto.
fn shrink(digits: &mut Vec<u32>, by: u32) -> u32 {
    let mut rest = 0u64;
    for digit in digits.iter_mut().rev() {
        let all = rest << 32 | u64::from(*digit);
        *digit = (all / u64::from(by)) as u32;
        rest = all % u64::from(by);
    }
    trim(digits);
    rest as u32
}

fn shift_left(digits: &[u32], by: u64) -> Vec<u32> {
    let mut out = vec![0; (by / 32) as usize];
    let bits = (by % 32) as u32;
    let mut carry = 0;
    for digit in digits {
        out.push(digit << bits | carry);
        carry = if bits == 0 { 0 } else { digit >> (32 - bits) };
    }
    out.push(carry);
    out
}

fn shift_right(digits: &[u32], by: u64) -> Vec<u32> {
    let from = (by / 32).min(digits.len() as u64) as usize;
    let bits = (by % 32) as u32;
    (from..digits.len()).map(|at| digits[at] >> bits | if bits == 0 { 0 } else { digits.get(at + 1).map_or(0, |next| next << (32 - bits)) }).collect()
}

impl Big {
    pub fn new(negative: bool, mut digits: Vec<u32>) -> Self {
        trim(&mut digits);
        Self { negative: negative && !digits.is_empty(), digits }
    }

    pub fn from_u64(number: u64) -> Self {
        Self::new(false, vec![number as u32, (number >> 32) as u32])
    }

    pub fn from_i64(number: i64) -> Self {
        let mut big = Self::from_u64(number.unsigned_abs());
        big.negative = number < 0;
        big
    }

    pub fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    fn bits(&self) -> u64 {
        self.digits.last().map_or(0, |last| self.digits.len() as u64 * 32 - u64::from(last.leading_zeros()))
    }

    /// Os 64 bits de baixo, em complemento para dois.
    pub fn low(&self) -> u64 {
        let low = u64::from(*self.digits.first().unwrap_or(&0)) | u64::from(*self.digits.get(1).unwrap_or(&0)) << 32;
        if self.negative { low.wrapping_neg() } else { low }
    }

    /// Só os inteiros têm `BigInt`.
    pub fn from_number(number: f64) -> Option<Self> {
        if !number.is_finite() {
            return None;
        }
        let bits = number.to_bits();
        let power = (bits >> 52 & 0x7ff) as i64 - 1075;
        if number == 0.0 {
            return Some(Self::new(false, Vec::new()));
        }
        let whole = bits & ((1 << 52) - 1) | 1 << 52;
        let base = Self::from_u64(whole).digits;
        let digits = if power >= 0 {
            shift_left(&base, power as u64)
        } else {
            if power <= -53 || whole & ((1 << -power) - 1) != 0 {
                return None;
            }
            shift_right(&base, -power as u64)
        };
        Some(Self::new(number < 0.0, digits))
    }

    /// O número normal mais perto.
    pub fn to_number(&self) -> f64 {
        let bits = self.bits();
        let size = if bits <= 64 {
            (self.low_size()) as f64
        } else {
            // Os 64 bits de cima, com o último a lembrar o que ficou para trás, para arredondar bem.
            let dropped = bits - 64;
            let top = Self::new(false, shift_right(&self.digits, dropped)).low_size();
            let lost = self.digits.iter().enumerate().any(|(at, digit)| {
                let start = at as u64 * 32;
                start < dropped && (if dropped - start >= 32 { *digit } else { digit & ((1 << (dropped - start)) - 1) }) != 0
            });
            let mut size = (top | u64::from(lost)) as f64;
            for _ in 0..dropped {
                size *= 2.0;
                if size.is_infinite() {
                    break;
                }
            }
            size
        };
        if self.negative { -size } else { size }
    }

    fn low_size(&self) -> u64 {
        u64::from(*self.digits.first().unwrap_or(&0)) | u64::from(*self.digits.get(1).unwrap_or(&0)) << 32
    }

    /// Lê os algarismos nesta base; `_` é só para quem lê.
    pub fn parse(text: &str, base: u32) -> Option<Self> {
        let mut digits = Vec::new();
        let mut any = false;
        for letter in text.chars().filter(|letter| *letter != '_') {
            scale(&mut digits, base, letter.to_digit(base)?);
            any = true;
            if digits.len() as u64 * 32 > MOST_BITS {
                return None;
            }
        }
        any.then(|| Self::new(false, digits))
    }

    /// Um texto como o `BigInt()` o percebe: espaços à volta, sinal ou prefixo de base.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim_matches(|letter: char| letter.is_whitespace() || letter == '\u{feff}');
        if text.is_empty() {
            return Some(Self::new(false, Vec::new()));
        }
        if text.contains('_') {
            return None;
        }
        let prefixed = match text.get(..2) {
            Some("0x" | "0X") => Some(16),
            Some("0o" | "0O") => Some(8),
            Some("0b" | "0B") => Some(2),
            _ => None,
        };
        if let Some(base) = prefixed {
            return Self::parse(&text[2..], base);
        }
        let (negative, rest) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text.strip_prefix('+').unwrap_or(text)),
        };
        Self::parse(rest, 10).map(|big| Self::new(negative, big.digits))
    }

    pub fn show(&self, base: u32) -> String {
        if self.is_zero() {
            return "0".into();
        }
        let mut digits = self.digits.clone();
        let mut letters = Vec::new();
        // De cada vez saem tantos algarismos quantos cabem num bocado.
        let (mut step, mut count) = (base, 1);
        while let Some(more) = step.checked_mul(base) {
            step = more;
            count += 1;
        }
        while !digits.is_empty() {
            let mut rest = shrink(&mut digits, step);
            for _ in 0..count {
                letters.push(core::char::from_digit(rest % base, base).unwrap_or('0'));
                rest /= base;
                if rest == 0 && digits.is_empty() {
                    break;
                }
            }
        }
        if self.negative {
            letters.push('-');
        }
        letters.iter().rev().collect()
    }

    pub fn compare(&self, other: &Self) -> Ordering {
        match (self.negative, other.negative) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => compare_size(&self.digits, &other.digits),
            (true, true) => compare_size(&other.digits, &self.digits),
        }
    }

    pub fn negate(&self) -> Self {
        Self::new(!self.negative, self.digits.clone())
    }

    fn sum(&self, other: &Self, other_negative: bool) -> Self {
        if self.negative == other_negative {
            return Self::new(self.negative, add_size(&self.digits, &other.digits));
        }
        match compare_size(&self.digits, &other.digits) {
            Ordering::Less => Self::new(other_negative, sub_size(&other.digits, &self.digits)),
            _ => Self::new(self.negative, sub_size(&self.digits, &other.digits)),
        }
    }

    pub fn add(&self, other: &Self) -> Self {
        self.sum(other, other.negative)
    }

    pub fn sub(&self, other: &Self) -> Self {
        self.sum(other, !other.negative)
    }

    /// `~n` é `-n - 1`.
    pub fn not(&self) -> Self {
        self.negate().sub(&Self::from_u64(1))
    }

    fn mul(&self, other: &Self) -> Option<Self> {
        if self.bits() + other.bits() > MOST_BITS {
            return None;
        }
        let mut out = vec![0u32; self.digits.len() + other.digits.len()];
        for (at, left) in self.digits.iter().enumerate() {
            let mut carry = 0u64;
            for (by, right) in other.digits.iter().enumerate() {
                let all = u64::from(*left) * u64::from(*right) + u64::from(out[at + by]) + carry;
                out[at + by] = all as u32;
                carry = all >> 32;
            }
            out[at + other.digits.len()] = carry as u32;
        }
        Some(Self::new(self.negative != other.negative, out))
    }

    /// O quociente arredonda para zero, e o resto tem o sinal do que se divide.
    fn divide(&self, by: &Self) -> (Self, Self) {
        let (quotient, rest) = if by.digits.len() == 1 {
            let mut digits = self.digits.clone();
            let rest = shrink(&mut digits, by.digits[0]);
            (digits, vec![rest])
        } else {
            // Um bit de cada vez: é lento, mas quase nunca se divide por um número deste tamanho.
            let mut quotient = vec![0u32; self.digits.len()];
            let mut rest: Vec<u32> = Vec::new();
            for at in (0..self.bits()).rev() {
                rest = shift_left(&rest, 1);
                trim(&mut rest);
                if self.digits[(at / 32) as usize] >> (at % 32) & 1 == 1 {
                    match rest.first_mut() {
                        Some(first) => *first |= 1,
                        None => rest.push(1),
                    }
                }
                if compare_size(&rest, &by.digits) != Ordering::Less {
                    rest = sub_size(&rest, &by.digits);
                    trim(&mut rest);
                    quotient[(at / 32) as usize] |= 1 << (at % 32);
                }
            }
            (quotient, rest)
        };
        (Self::new(self.negative != by.negative, quotient), Self::new(self.negative, rest))
    }

    fn power(&self, exponent: &Self) -> Option<Self> {
        let one = Self::from_u64(1);
        // 0, 1 e -1 não crescem, por maior que seja o expoente.
        if self.bits() <= 1 {
            return Some(if exponent.is_zero() { one } else { Self::new(self.negative && exponent.low() & 1 == 1, self.digits.clone()) });
        }
        if exponent.bits() > 32 || self.bits().saturating_mul(exponent.low()) > MOST_BITS * 2 {
            return None;
        }
        let (mut result, mut base, mut left) = (one, Self::new(self.negative, self.digits.clone()), exponent.low());
        while left > 0 {
            if left & 1 == 1 {
                result = result.mul(&base)?;
            }
            left >>= 1;
            if left > 0 {
                base = base.mul(&base)?;
            }
        }
        Some(result)
    }

    /// `n * 2^by`, a arredondar para baixo quando `by` é negativo.
    fn shift(&self, by: i64) -> Option<Self> {
        if by >= 0 {
            if self.is_zero() {
                return Some(Self::new(false, Vec::new()));
            }
            return (by as u64 <= MOST_BITS && self.bits() + by as u64 <= MOST_BITS).then(|| Self::new(self.negative, shift_left(&self.digits, by as u64)));
        }
        let by = by.unsigned_abs();
        let moved = Self::new(self.negative, shift_right(&self.digits, by));
        let lost = self.negative && self.digits.iter().enumerate().any(|(at, digit)| {
            let start = at as u64 * 32;
            start < by && (if by - start >= 32 { *digit } else { digit & ((1 << (by - start)) - 1) }) != 0
        });
        Some(if lost { moved.sub(&Self::from_u64(1)) } else { moved })
    }

    /// Os primeiros `len` bocados em complemento para dois.
    fn spread(&self, len: usize) -> Vec<u32> {
        let mut digits = self.digits.clone();
        digits.resize(len, 0);
        if self.negative {
            flip(&mut digits);
        }
        digits
    }

    fn bitwise(&self, other: &Self, work: impl Fn(u32, u32) -> u32) -> Self {
        let len = self.digits.len().max(other.digits.len()) + 1;
        let mut out: Vec<u32> = self.spread(len).iter().zip(other.spread(len)).map(|(left, right)| work(*left, right)).collect();
        let negative = out[len - 1] >> 31 == 1;
        if negative {
            flip(&mut out);
        }
        Self::new(negative, out)
    }

    /// `BigInt.asIntN` e `asUintN`: só ficam os `bits` de baixo.
    pub fn cut(&self, bits: u64, is_signed: bool) -> Option<Self> {
        if bits == 0 {
            return Some(Self::new(false, Vec::new()));
        }
        // Se já cabe, fica como está.
        if self.bits() < bits && (is_signed || !self.negative) {
            return Some(Self::new(self.negative, self.digits.clone()));
        }
        if bits > MOST_BITS {
            return None;
        }
        let len = bits.div_ceil(32) as usize;
        let mut digits = self.spread(len.max(self.digits.len()));
        digits.truncate(len);
        let spare = (len as u64 * 32 - bits) as u32;
        digits[len - 1] = digits[len - 1] << spare >> spare;
        let negative = is_signed && digits[len - 1] >> (31 - spare) == 1;
        if negative {
            digits[len - 1] |= !(u32::MAX >> spare);
            flip(&mut digits);
        }
        Some(Self::new(negative, digits))
    }
}

/// Troca o sinal em complemento para dois.
fn flip(digits: &mut [u32]) {
    let mut carry = true;
    for digit in digits {
        let (flipped, over) = (!*digit).overflowing_add(u32::from(carry));
        (*digit, carry) = (flipped, over);
    }
}

impl Machine {
    pub fn big(&mut self, big: Big) -> Value {
        Value::BigInt(Rc::new(big))
    }

    pub fn big_work(&mut self, left: &Big, right: &Big, work: Work) -> Answer {
        let amount = || if right.bits() > 62 { if right.negative { -(1 << 62) } else { 1 << 62 } } else { right.low() as i64 };
        let result = match work {
            Work::Add => Some(left.add(right)),
            Work::Sub => Some(left.sub(right)),
            Work::Mul => left.mul(right),
            Work::Div | Work::Rem => {
                if right.is_zero() {
                    return Err(self.range_error("Division by zero"));
                }
                let (quotient, rest) = left.divide(right);
                Some(if work == Work::Div { quotient } else { rest })
            }
            Work::Pow => {
                if right.negative {
                    return Err(self.range_error("Exponent must be non-negative"));
                }
                left.power(right)
            }
            Work::And => Some(left.bitwise(right, |left, right| left & right)),
            Work::Or => Some(left.bitwise(right, |left, right| left | right)),
            Work::Xor => Some(left.bitwise(right, |left, right| left ^ right)),
            Work::Shl => left.shift(amount()),
            Work::Shr => left.shift(-amount()),
            Work::ShrUnsigned => return Err(self.type_error("BigInts have no unsigned right shift, use >> instead")),
        };
        match result {
            Some(big) if big.bits() <= MOST_BITS => Ok(self.big(big)),
            _ => Err(self.range_error("Maximum BigInt size exceeded")),
        }
    }

    /// `ToBigInt`: o que se pode guardar onde só cabem `BigInt`.
    pub fn to_big(&mut self, value: &Value) -> Answer<Rc<Big>> {
        let value = self.to_primitive(value, super::convert::Hint::Number)?;
        let big = match &value {
            Value::BigInt(big) => return Ok(big.clone()),
            Value::Bool(yes) => Some(Big::from_u64(u64::from(*yes))),
            Value::Text(text) => Big::read(&text.show()),
            _ => {
                let what = self.preview(&value);
                return Err(self.type_error(alloc::format!("Cannot convert {what} to a BigInt")));
            }
        };
        match big {
            Some(big) => Ok(Rc::new(big)),
            None => {
                let what = self.preview(&value);
                Err(self.error(Proto::SyntaxError, alloc::format!("Cannot convert {what} to a BigInt")))
            }
        }
    }
}
