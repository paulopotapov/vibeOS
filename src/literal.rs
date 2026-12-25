//! Os números e as cores escritos num programa, para se poderem mudar com o rato.

use alloc::string::String;
use alloc::vec::Vec;

use crate::editor::{inks, Ink};

/// Um número escrito numa linha: de que letra a que letra vai, e se é uma cor.
#[derive(Clone, Debug, PartialEq)]
pub struct Literal {
    pub from: usize,
    pub to: usize,
    pub text: String,
    pub color: Option<u32>,
}

/// O que o rato faz a um número desfaz-se com ele: por isso tem limites folgados.
const LIMIT: i64 = 1_000_000_000_000;

fn color(text: &str) -> Option<u32> {
    let digits = text.strip_prefix("0x").filter(|digits| digits.len() == 6)?;
    u32::from_str_radix(digits, 16).ok()
}

/// Todos os números de uma linha de um programa .vibe.
pub fn literals(line: &str) -> Vec<Literal> {
    let letters: Vec<char> = line.chars().collect();
    let inks = inks(".vibe", line);
    let end = |from: usize| (from..letters.len()).find(|at| inks[*at] != Ink::Number).unwrap_or(letters.len());
    let mut found = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        if inks[at] != Ink::Number {
            at += 1;
            continue;
        }
        let (mut from, mut to) = (at, end(at));
        // Um ponto só: dois são os números de um ao outro.
        if letters.get(to) == Some(&'.') && inks.get(to + 1) == Some(&Ink::Number) {
            to = end(to + 1);
        }
        at = to;
        let color = color(&letters[from..to].iter().collect::<String>());
        if color.is_none() && is_sign(&letters[..from], &inks) {
            from -= 1;
        }
        let text: String = letters[from..to].iter().collect();
        if color.is_some() || parts(&text).is_some() {
            found.push(Literal { from, to, text, color });
        }
    }
    found
}

/// Se o que vem antes acaba num sinal de menos que é do número, e não de uma conta.
fn is_sign(before: &[char], inks: &[Ink]) -> bool {
    let Some((&'-', before)) = before.split_last() else { return false };
    match before.iter().rposition(|letter| *letter != ' ') {
        None => true,
        Some(last) => inks[last] == Ink::Word || !(before[last].is_alphanumeric() || matches!(before[last], '_' | ')' | ']' | '}' | '"')),
    }
}

/// O número sem o ponto, e quantas casas tem depois dele.
fn parts(text: &str) -> Option<(i64, usize)> {
    let places = text.split_once('.').map_or(0, |(_, places)| places.len());
    let digits: String = text.chars().filter(|letter| !matches!(letter, '.' | '_')).collect();
    Some((digits.parse().ok()?, places))
}

/// O mesmo número tantos passos à frente. Um passo mexe na última casa.
pub fn stepped(text: &str, steps: i64) -> Option<String> {
    let (value, places) = parts(text)?;
    let value = value.saturating_add(steps).clamp(-LIMIT, LIMIT);
    let sign = if value < 0 { "-" } else { "" };
    let digits = alloc::format!("{:0width$}", value.unsigned_abs(), width = places + 1);
    let (whole, rest) = digits.split_at(digits.len() - places);
    Some(if places == 0 { alloc::format!("{sign}{whole}") } else { alloc::format!("{sign}{whole}.{rest}") })
}

/// Quantos passos são estes pontos do ecrã: perto vai devagar, longe vai depressa.
pub fn steps(dots: i32) -> i64 {
    let far = i64::from(dots.unsigned_abs() / 4);
    (far + far * far / 40) * i64::from(dots.signum())
}

/// Como se escreve uma cor, com letras grandes se a outra as tinha.
pub fn written(color: u32, like: &str) -> String {
    if like.chars().any(|letter| letter.is_ascii_uppercase()) {
        alloc::format!("0x{color:06X}")
    } else {
        alloc::format!("0x{color:06x}")
    }
}

/// Uma cor pelo tom (0 a 1535, à volta do arco-íris), pela força e pela luz (0 a 255).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub hue: i32,
    pub strength: i32,
    pub light: i32,
}

pub const HUES: i32 = 6 * 256;

impl Tone {
    pub fn of(color: u32) -> Self {
        let [_, red, green, blue] = color.to_be_bytes().map(i32::from);
        let light = red.max(green).max(blue);
        let range = light - red.min(green).min(blue);
        if range == 0 {
            return Self { hue: 0, strength: 0, light };
        }
        let hue = if light == red {
            (green - blue) * 256 / range
        } else if light == green {
            2 * 256 + (blue - red) * 256 / range
        } else {
            4 * 256 + (red - green) * 256 / range
        };
        Self { hue: hue.rem_euclid(HUES), strength: (range * 255 + light / 2) / light, light }
    }

    pub fn color(self) -> u32 {
        let (sector, part) = (self.hue / 256, self.hue % 256);
        let mix = |away: i32| (self.light * (255 * 256 - self.strength * away) + 255 * 128) / (255 * 256);
        let (low, falling, rising, high) = (mix(256), mix(part), mix(256 - part), self.light);
        let (red, green, blue) = match sector {
            0 => (high, rising, low),
            1 => (falling, high, low),
            2 => (low, high, rising),
            3 => (low, falling, high),
            4 => (rising, low, high),
            _ => (high, low, falling),
        };
        (red as u32) << 16 | (green as u32) << 8 | blue as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_found() {
        let found = |line: &str| literals(line).into_iter().map(|literal| literal.text).collect::<Vec<_>>();
        assert_eq!(found("let x2 = -5 + 10_000 # 3"), ["-5", "10_000"]);
        assert_eq!(found("rect(x-5, n - 6, -7, 0xff8800, \"8\")"), ["5", "6", "-7", "0xff8800"]);
        assert_eq!(found("for i in 1..=20 { return -2.50 }"), ["1", "20", "-2.50"]);
        assert_eq!(found("a[1]-3 é 0xff 99999999999999999999"), ["1", "3"]);
        let color = &literals("  clear(0xFF8800)")[0];
        assert_eq!((color.from, color.to, color.color), (8, 16, Some(0xff8800)));
    }

    #[test]
    fn numbers_move() {
        let moved = |text, steps| stepped(text, steps).unwrap();
        assert_eq!([moved("5", 3), moved("5", -8), moved("-1", 1), moved("10_000", 1)], ["8", "-3", "0", "10001"]);
        assert_eq!([moved("2.50", 1), moved("0.05", -10), moved("-0.1", 2), moved("9.9", 1)], ["2.51", "-0.05", "0.1", "10.0"]);
        assert_eq!((steps(3), steps(4), steps(-4), steps(400)), (0, 1, -1, 350));
    }

    #[test]
    fn colors_come_back() {
        for color in [0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0x2060c0, 0xe5484d, 0x123456, 0x808080, 0xffff00, 0x010203, 0xff00fe] {
            let again = Tone::of(color).color();
            let near = (0..3).all(|byte| ((color >> (byte * 8) & 255) as i32 - (again >> (byte * 8) & 255) as i32).abs() <= 1);
            assert!(near, "{color:06x} {again:06x}");
        }
        assert_eq!((written(0xabc, "0xFF0000"), written(0xabc, "0xff0000")), ("0x000ABC".into(), "0x000abc".into()));
    }
}
