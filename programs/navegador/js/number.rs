//! Os números em texto, como o JavaScript os escreve.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::text::Text;
use crate::maths;

pub fn show(number: f64) -> String {
    if number.is_nan() {
        return "NaN".into();
    }
    if number.is_infinite() {
        return if number > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if number == 0.0 {
        return "0".into();
    }
    let small = number as i64;
    if small as f64 == number && small.unsigned_abs() < 1 << 53 {
        return small.to_string();
    }
    let sign = if number < 0.0 { "-" } else { "" };
    let (digits, exponent) = digits(&format!("{:e}", number.abs()));
    let count = digits.len() as i32;
    let point = exponent + 1;
    if count <= point && point <= 21 {
        return format!("{sign}{digits}{}", "0".repeat((point - count) as usize));
    }
    if 0 < point && point <= 21 {
        return format!("{sign}{}.{}", &digits[..point as usize], &digits[point as usize..]);
    }
    if -6 < point && point <= 0 {
        return format!("{sign}0.{}{digits}", "0".repeat(-point as usize));
    }
    format!("{sign}{}", scientific(&digits, exponent))
}

/// `1.5e-7` são os algarismos `15` e o expoente `-7`.
fn digits(text: &str) -> (String, i32) {
    let (mantissa, exponent) = text.split_once('e').unwrap_or((text, "0"));
    (mantissa.replace('.', ""), exponent.parse().unwrap_or(0))
}

fn scientific(digits: &str, exponent: i32) -> String {
    let sign = if exponent < 0 { '-' } else { '+' };
    let (first, rest) = digits.split_at(1);
    let point = if rest.is_empty() { "" } else { "." };
    format!("{first}{point}{rest}e{sign}{}", exponent.abs())
}

/// Corta a escrita exata de um número em `keep` letras, e arredonda: a meio, para cima.
fn cut(exact: &str, keep: usize) -> String {
    let next = exact.as_bytes().get(keep..).unwrap_or(&[]).iter().find(|byte| **byte != b'.');
    let kept = exact[..keep.min(exact.len())].trim_end_matches('.');
    if next.is_none_or(|digit| *digit < b'5') {
        return kept.into();
    }
    let mut bytes = kept.as_bytes().to_vec();
    for byte in bytes.iter_mut().rev() {
        match *byte {
            b'9' => *byte = b'0',
            b'0'..=b'8' => {
                *byte += 1;
                return String::from_utf8_lossy(&bytes).into();
            }
            _ => {}
        }
    }
    format!("1{}", String::from_utf8_lossy(&bytes))
}

/// Um número nunca precisa de mais algarismos do que estes para se saber para que lado arredonda.
const ENOUGH: usize = 40;

pub fn fixed(number: f64, places: usize) -> String {
    if !number.is_finite() || number.abs() >= 1e21 {
        return show(number);
    }
    let exact = format!("{:.*}", places + ENOUGH, number.abs());
    let point = exact.find('.').unwrap_or(exact.len());
    let text = cut(&exact, if places == 0 { point } else { point + 1 + places });
    if number < 0.0 { format!("-{text}") } else { text }
}

/// `count` algarismos e o expoente.
fn rounded(number: f64, count: usize) -> (String, i32) {
    let (all, exponent) = digits(&format!("{:.*e}", count + ENOUGH, number.abs()));
    let kept = cut(&all, count);
    // `9.99` pode ter passado a `10.0`.
    if kept.len() > count { (kept[..count].into(), exponent + 1) } else { (kept, exponent) }
}

pub fn exponential(number: f64, places: Option<usize>) -> String {
    if !number.is_finite() {
        return show(number);
    }
    let sign = if number < 0.0 { "-" } else { "" };
    let (digits, exponent) = match places {
        Some(places) => rounded(number, places + 1),
        None => digits(&format!("{:e}", number.abs())),
    };
    format!("{sign}{}", scientific(&digits, exponent))
}

pub fn precision(number: f64, count: usize) -> String {
    if !number.is_finite() {
        return show(number);
    }
    let sign = if number < 0.0 { "-" } else { "" };
    let (digits, exponent) = rounded(number, count);
    if exponent < -6 || exponent >= count as i32 {
        return format!("{sign}{}", scientific(&digits, exponent));
    }
    if exponent < 0 {
        return format!("{sign}0.{}{digits}", "0".repeat((-exponent - 1) as usize));
    }
    let (whole, rest) = digits.split_at(exponent as usize + 1);
    if rest.is_empty() { format!("{sign}{whole}") } else { format!("{sign}{whole}.{rest}") }
}

/// Noutra base, de 2 a 36.
pub fn radix(number: f64, base: u32) -> String {
    if !number.is_finite() {
        return show(number);
    }
    let digit = |value: u32| char::from_digit(value, base).unwrap_or('0');
    let size = number.abs();
    let mut whole = maths::floor(size);
    let mut rest = size - whole;
    let mut text = Vec::new();
    while whole >= 1.0 {
        let next = maths::floor(whole / f64::from(base));
        text.push(digit((whole - next * f64::from(base)) as u32));
        whole = next;
    }
    if text.is_empty() {
        text.push('0');
    }
    if number < 0.0 {
        text.push('-');
    }
    text.reverse();
    if rest > 0.0 {
        text.push('.');
        // Só até se perceber que número é: o resto seria inventado.
        let mut doubt = (f64::from_bits(size.to_bits() + 1) - size) / 2.0;
        doubt = doubt.max(f64::MIN_POSITIVE);
        loop {
            rest *= f64::from(base);
            doubt *= f64::from(base);
            let value = maths::floor(rest);
            rest -= value;
            if rest > 0.5 && rest + doubt > 1.0 {
                carry(&mut text, value as u32 + 1, base);
                break;
            }
            text.push(digit(value as u32));
            if rest < doubt {
                break;
            }
        }
    }
    text.into_iter().collect()
}

/// Junta um algarismo que pode já não caber.
fn carry(text: &mut Vec<char>, value: u32, base: u32) {
    if let Some(digit) = char::from_digit(value, base) {
        return text.push(digit);
    }
    while let Some(last) = text.pop() {
        if last == '.' {
            break;
        }
        let next = last.to_digit(base).unwrap_or(0) + 1;
        if next < base {
            return text.push(char::from_digit(next, base).unwrap_or('0'));
        }
    }
}

pub fn is_space(unit: u16) -> bool {
    matches!(unit, 9..=13 | 32 | 160 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
}

pub fn trim(text: &Text) -> Text {
    let (start, end) = (trim_start(text), trim_end(text));
    text.slice(start.min(end), end)
}

pub fn trim_start(text: &Text) -> usize {
    (0..text.len()).find(|at| !is_space(text.unit(*at))).unwrap_or(text.len())
}

pub fn trim_end(text: &Text) -> usize {
    (0..text.len()).rev().find(|at| !is_space(text.unit(*at))).map_or(0, |at| at + 1)
}

/// `Number("...")`
pub fn parse(text: &Text) -> f64 {
    trim(text).with(|text| {
        if text.is_empty() {
            return 0.0;
        }
        for (start, base) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
            if let Some(digits) = text.strip_prefix(start) {
                return whole(digits, base).filter(|(_, count)| *count == digits.len()).map_or(f64::NAN, |(value, _)| value);
            }
        }
        if text == decimal(text) { from_decimal(text) } else { f64::NAN }
    })
}

/// Os algarismos do princípio nesta base, e quantos são.
pub fn whole(text: &str, base: u32) -> Option<(f64, usize)> {
    let count = text.bytes().take_while(|byte| (*byte as char).is_digit(base)).count();
    if count == 0 {
        return None;
    }
    if base == 10 {
        return Some((text[..count].parse().unwrap_or(f64::NAN), count));
    }
    Some((text[..count].chars().filter_map(|digit| digit.to_digit(base)).fold(0.0, |value, digit| value * f64::from(base) + f64::from(digit)), count))
}

/// O princípio do texto que é um número decimal.
pub fn decimal(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut at = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    if text[at..].starts_with("Infinity") {
        return &text[..at + 8];
    }
    let digits = |from: usize| bytes[from..].iter().take_while(|byte| byte.is_ascii_digit()).count();
    let whole = digits(at);
    at += whole;
    let mut part = 0;
    if bytes.get(at) == Some(&b'.') {
        part = digits(at + 1);
        if whole + part > 0 {
            at += 1 + part;
        }
    }
    if whole + part == 0 {
        return "";
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(at + 1), Some(b'+' | b'-')));
        let count = bytes.get(at + 1 + sign..).map_or(0, |_| digits(at + 1 + sign));
        if count > 0 {
            at += 1 + sign + count;
        }
    }
    &text[..at]
}

pub fn from_decimal(text: &str) -> f64 {
    match text {
        "" => f64::NAN,
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        text => text.parse().unwrap_or(f64::NAN),
    }
}

/// Ao inteiro mais perto; a meio, ao par.
pub fn round_even(number: f64) -> f64 {
    let down = maths::floor(number);
    let rest = number - down;
    let is_odd = down / 2.0 != maths::floor(down / 2.0);
    if rest > 0.5 || rest == 0.5 && is_odd { down + 1.0 } else { down }
}
