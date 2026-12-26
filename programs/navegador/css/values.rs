//! Os valores que as folhas de estilo escrevem: medidas, contas e cores.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use super::super::maths;

/// Contas dentro de contas, até aqui.
const MAX_DEPTH: usize = 12;

/// Uma medida que só se sabe ao certo quando se arruma a página.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Length {
    #[default]
    Auto,
    /// Pontos, mais uma parte do espaço que há (1 é tudo).
    Sum(f32, f32),
    /// O maior (ou o menor) de vários.
    Pick(bool, Rc<[Length]>),
    /// Só o que o que está dentro precisa: no mínimo, no máximo, ou o que couber.
    Least,
    Most,
    Fit,
}

impl Length {
    pub const ZERO: Self = Length::Sum(0.0, 0.0);

    /// A `part` do caminho até outra. As que não se podem misturar trocam a meio.
    pub fn between(&self, other: &Self, part: f32) -> Self {
        match (self, other) {
            (Length::Sum(a, b), Length::Sum(c, d)) => Length::Sum(a + (c - a) * part, b + (d - b) * part),
            _ => if part < 0.5 { self.clone() } else { other.clone() },
        }
    }

    /// Em pontos, se `whole` for o espaço todo. Nada se a página não disse quanto.
    pub fn of(&self, whole: Option<f32>) -> Option<f32> {
        match self {
            Length::Sum(points, 0.0) => Some(*points),
            Length::Sum(points, part) => whole.map(|whole| points + part * whole),
            Length::Pick(is_most, all) => {
                let all = all.iter().filter_map(|one| one.of(whole));
                all.reduce(|a, b| if *is_most { a.max(b) } else { a.min(b) })
            }
            _ => None,
        }
    }

    pub fn or_zero(&self, whole: f32) -> f32 {
        self.of(Some(whole)).unwrap_or(0.0)
    }

    /// Depende do espaço que há.
    pub fn is_part(&self) -> bool {
        match self {
            Length::Sum(_, part) => *part != 0.0,
            Length::Pick(_, all) => all.iter().any(Length::is_part),
            _ => false,
        }
    }
}

/// O que as medidas precisam de saber de onde estão.
#[derive(Clone, Copy, Debug)]
pub struct Units {
    /// O tamanho das letras aqui, e na página.
    pub em: f32,
    pub root: f32,
    /// O que se vê da página.
    pub view: (f32, f32),
    /// Quanto vale um ponto da página.
    pub zoom: f32,
}

/// Parte um valor por espaços, sem abrir parênteses nem aspas.
pub fn words(text: &str) -> Vec<&str> {
    split(text, |letter| letter.is_ascii_whitespace())
}

/// Parte um valor por este sinal.
pub fn parts(text: &str, sign: u8) -> Vec<&str> {
    split(text, |letter| *letter == sign)
}

fn split(text: &str, is_cut: impl Fn(&u8) -> bool) -> Vec<&str> {
    let mut found = Vec::new();
    let (mut depth, mut quote, mut from, mut skip) = (0, 0, 0, false);
    for (at, letter) in text.bytes().enumerate() {
        match letter {
            _ if core::mem::take(&mut skip) => {}
            b'\\' => skip = true,
            _ if quote != 0 => quote = if letter == quote { 0 } else { quote },
            b'"' | b'\'' => quote = letter,
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ if depth <= 0 && is_cut(&letter) => {
                found.push(text[from..at].trim());
                from = at + 1;
            }
            _ => {}
        }
    }
    found.push(text[from..].trim());
    found.retain(|part| !part.is_empty());
    found
}

/// `nome(o que está dentro)`.
pub fn function(text: &str) -> Option<(&str, &str)> {
    let (name, inside) = text.strip_suffix(')')?.split_once('(')?;
    let is_name = name.bytes().all(|letter| letter.is_ascii_alphanumeric() || letter == b'-' || letter == b'_');
    is_name.then_some((name, inside))
}

/// O número que está no princípio, e o que vem depois.
fn number(text: &str) -> Option<(f32, &str)> {
    let bytes = text.as_bytes();
    let mut end = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let digits = |from: usize| bytes[from..].iter().take_while(|letter| letter.is_ascii_digit()).count();
    let whole = digits(end);
    end += whole;
    let mut count = whole;
    if bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
        let after = digits(end + 1);
        count += after;
        end += 1 + after;
    }
    if count == 0 {
        return None;
    }
    // `1e3` é um número, mas `1em` é uma medida.
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let power = bytes.get(end + 1 + sign..).map_or(0, |rest| rest.iter().take_while(|letter| letter.is_ascii_digit()).count());
        if power > 0 {
            end += 1 + sign + power;
        }
    }
    let value: f32 = text[..end].parse().ok()?;
    Some((value.clamp(-1e7, 1e7), &text[end..]))
}

/// Um número sozinho, ou uma conta que dá um.
pub fn plain(text: &str) -> Option<f32> {
    match number(text) {
        Some((value, "")) => Some(value),
        Some((value, "%")) => Some(value / 100.0),
        Some(_) => None,
        None => match sum(text, &Units { em: 0.0, root: 0.0, view: (0.0, 0.0), zoom: 1.0 }, 0)? {
            Term::Number(value) => Some(value),
            Term::Length(_) => None,
        },
    }
}

/// O que uma conta pode dar pelo meio.
#[derive(Clone, Debug)]
enum Term {
    Number(f32),
    Length(Length),
}

pub fn length(text: &str, units: &Units) -> Option<Length> {
    match text {
        "auto" | "none" | "normal" => return Some(Length::Auto),
        "min-content" | "-webkit-min-content" | "-moz-min-content" => return Some(Length::Least),
        "max-content" | "-webkit-max-content" | "-moz-max-content" => return Some(Length::Most),
        "fit-content" | "-webkit-fit-content" | "-moz-fit-content" => return Some(Length::Fit),
        "stretch" | "-webkit-fill-available" | "-moz-available" => return Some(Length::Sum(0.0, 1.0)),
        _ => {}
    }
    match term(text, units, 0)? {
        Term::Length(length) => Some(length),
        // Só o zero é que não precisa de dizer de quê.
        Term::Number(value) => (value == 0.0).then_some(Length::ZERO),
    }
}

fn term(text: &str, units: &Units, depth: usize) -> Option<Term> {
    if let Some((value, unit)) = number(text) {
        return measure(value, unit, units);
    }
    if depth > MAX_DEPTH {
        return None;
    }
    if let Some(inside) = text.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')) {
        return sum(inside, units, depth + 1);
    }
    let (is_minus, text) = text.strip_prefix('-').map_or((false, text), |rest| if rest.starts_with(|letter: char| letter.is_ascii_alphabetic()) && !rest.starts_with("webkit") && !rest.starts_with("moz") { (true, rest) } else { (false, text) });
    let (name, inside) = function(text)?;
    let all = || parts(inside, b',').into_iter().map(|one| sum(one, units, depth + 1)).collect::<Option<Vec<Term>>>();
    let value = match name {
        "calc" | "-webkit-calc" | "-moz-calc" => sum(inside, units, depth + 1)?,
        "min" | "max" => pick(name == "max", all()?)?,
        "clamp" => {
            let [least, wanted, most] = <[Term; 3]>::try_from(all()?).ok()?;
            pick(true, Vec::from([least, pick(false, Vec::from([wanted, most]))?]))?
        }
        "abs" => match sum(inside, units, depth + 1)? {
            Term::Number(value) => Term::Number(value.abs()),
            Term::Length(Length::Sum(points, 0.0)) => Term::Length(Length::Sum(points.abs(), 0.0)),
            _ => return None,
        },
        "round" | "mod" | "rem" => {
            let mut numbers = parts(inside, b',').into_iter().filter_map(|one| sum(one, units, depth + 1));
            match (numbers.next()?, numbers.next()) {
                (Term::Length(Length::Sum(value, 0.0)), Some(Term::Length(Length::Sum(step, 0.0)))) if step != 0.0 => {
                    let whole = if name == "round" { maths::round(f64::from(value / step)) } else { maths::floor(f64::from(value / step)) } as f32 * step;
                    Term::Length(Length::Sum(if name == "round" { whole } else { value - whole }, 0.0))
                }
                (value, _) => value,
            }
        }
        // Não há recortes no ecrã, por isso vale o que se dá para esse caso, ou nada.
        "env" => match parts(inside, b',').get(1) {
            Some(other) => sum(other, units, depth + 1)?,
            None => Term::Length(Length::ZERO),
        },
        _ => return None,
    };
    if is_minus { times(value, -1.0) } else { Some(value) }
}

fn measure(value: f32, unit: &str, units: &Units) -> Option<Term> {
    let (width, height) = units.view;
    let points = |points: f32| Some(Term::Length(Length::Sum(points, 0.0)));
    let fixed = |points: f32| Some(Term::Length(Length::Sum(points * units.zoom, 0.0)));
    match unit {
        "" => Some(Term::Number(value)),
        "%" => Some(Term::Length(Length::Sum(0.0, value / 100.0))),
        "px" => fixed(value),
        "em" => points(value * units.em),
        "rem" => points(value * units.root),
        // Com as letras Liberation, o zero tem 0,556 do tamanho e o x quase 0,519.
        "ch" => points(value * units.em * 0.556),
        "ex" => points(value * units.em * 0.519),
        "lh" | "rlh" => points(value * units.em * 1.2),
        "vw" | "dvw" | "svw" | "lvw" | "vi" | "cqw" | "cqi" => points(value * width / 100.0),
        "vh" | "dvh" | "svh" | "lvh" | "vb" | "cqh" | "cqb" => points(value * height / 100.0),
        "vmin" => points(value * width.min(height) / 100.0),
        "vmax" => points(value * width.max(height) / 100.0),
        "pt" => fixed(value * 4.0 / 3.0),
        "pc" => fixed(value * 16.0),
        "in" => fixed(value * 96.0),
        "cm" => fixed(value * 96.0 / 2.54),
        "mm" => fixed(value * 96.0 / 25.4),
        "q" | "Q" => fixed(value * 96.0 / 101.6),
        // Os ângulos e os tempos só entram em contas sozinhos.
        "deg" | "ms" => Some(Term::Number(value)),
        "turn" => Some(Term::Number(value * 360.0)),
        "rad" => Some(Term::Number(value * 57.295_78)),
        "s" => Some(Term::Number(value * 1000.0)),
        _ => {
            let small = unit.to_ascii_lowercase();
            if small == unit { None } else { measure(value, &small, units) }
        }
    }
}

fn pick(is_most: bool, all: Vec<Term>) -> Option<Term> {
    if let Some(numbers) = all.iter().map(|one| if let Term::Number(value) = one { Some(*value) } else { None }).collect::<Option<Vec<f32>>>() {
        return numbers.into_iter().reduce(|a, b| if is_most { a.max(b) } else { a.min(b) }).map(Term::Number);
    }
    let all: Vec<Length> = all.into_iter().map(|one| match one {
        Term::Length(length) => Some(length),
        Term::Number(value) => (value == 0.0).then_some(Length::ZERO),
    }).collect::<Option<_>>()?;
    let whole = Length::Pick(is_most, all.into());
    // Se não depende de nada, já se sabe quanto é.
    Some(Term::Length(if whole.is_part() { whole } else { Length::Sum(whole.of(None)?, 0.0) }))
}

fn times(value: Term, by: f32) -> Option<Term> {
    Some(match value {
        Term::Number(value) => Term::Number(value * by),
        Term::Length(Length::Sum(points, part)) => Term::Length(Length::Sum(points * by, part * by)),
        // Multiplicar por um número negativo troca o maior com o menor.
        Term::Length(Length::Pick(is_most, all)) => {
            let all: Option<Vec<Length>> = all.iter().map(|one| match times(Term::Length(one.clone()), by)? {
                Term::Length(length) => Some(length),
                Term::Number(_) => None,
            }).collect();
            Term::Length(Length::Pick(is_most == (by >= 0.0), all?.into()))
        }
        Term::Length(_) => return None,
    })
}

fn plus(a: Term, b: Term) -> Option<Term> {
    Some(match (a, b) {
        (Term::Number(a), Term::Number(b)) => Term::Number(a + b),
        (Term::Length(Length::Sum(a, x)), Term::Length(Length::Sum(b, y))) => Term::Length(Length::Sum(a + b, x + y)),
        (Term::Length(length), Term::Number(0.0)) | (Term::Number(0.0), Term::Length(length)) => Term::Length(length),
        // `max(a, b) + c` é o mesmo que `max(a + c, b + c)`.
        (Term::Length(Length::Pick(is_most, all)), Term::Length(other)) | (Term::Length(other), Term::Length(Length::Pick(is_most, all))) => {
            let all: Option<Vec<Length>> = all.iter().map(|one| match plus(Term::Length(one.clone()), Term::Length(other.clone()))? {
                Term::Length(length) => Some(length),
                Term::Number(_) => None,
            }).collect();
            Term::Length(Length::Pick(is_most, all.filter(|all| all.len() <= 16)?.into()))
        }
        _ => return None,
    })
}

/// Uma conta com `+`, `-`, `*` e `/`.
fn sum(text: &str, units: &Units, depth: usize) -> Option<Term> {
    if depth > MAX_DEPTH {
        return None;
    }
    let mut total: Option<Term> = None;
    let mut product: Option<Term> = None;
    let (mut minus, mut sign) = (false, b'*');
    let mut rest = text.trim();
    while !rest.is_empty() {
        let (one, after) = operand(rest);
        let value = term(one, units, depth + 1)?;
        product = Some(match (product.take(), sign) {
            (None, _) => value,
            (Some(before), b'/') => match value {
                Term::Number(by) if by != 0.0 => times(before, 1.0 / by)?,
                _ => return None,
            },
            (Some(before), _) => match (before, value) {
                (Term::Number(by), value) | (value, Term::Number(by)) => times(value, by)?,
                _ => return None,
            },
        });
        rest = after.trim_start();
        let Some(next) = rest.bytes().next() else { break };
        rest = &rest[1..];
        rest = rest.trim_start();
        match next {
            b'*' | b'/' => sign = next,
            b'+' | b'-' => {
                let done = times(product.take()?, if minus { -1.0 } else { 1.0 })?;
                total = Some(if let Some(total) = total { plus(total, done)? } else { done });
                (minus, sign) = (next == b'-', b'*');
            }
            _ => return None,
        }
    }
    let done = times(product?, if minus { -1.0 } else { 1.0 })?;
    if let Some(total) = total { plus(total, done) } else { Some(done) }
}

/// A primeira parcela de uma conta, e o resto.
fn operand(text: &str) -> (&str, &str) {
    let mut depth = 0;
    for (at, letter) in text.bytes().enumerate() {
        match letter {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b' ' | b'\n' | b'\t' | b'*' | b'/' if depth == 0 && at > 0 => return text.split_at(at),
            _ => {}
        }
    }
    (text, "")
}

/// Uma cor, `0xAARRGGBB`.
pub type Color = u32;

pub const CLEAR: Color = 0;

fn dye(red: f32, green: f32, blue: f32, alpha: f32) -> Color {
    let byte = |value: f32| (value.clamp(0.0, 255.0) + 0.5) as u32;
    byte(alpha * 255.0) << 24 | byte(red) << 16 | byte(green) << 8 | byte(blue)
}

/// `a` por cima de `b`, que não deixa ver nada por baixo.
pub fn over(a: Color, b: u32) -> u32 {
    let alpha = a >> 24;
    let mix = |shift: u32| ((a >> shift & 255) * alpha + (b >> shift & 255) * (255 - alpha) + 127) / 255 << shift;
    if alpha == 255 { a & 0xff_ffff } else { mix(16) | mix(8) | mix(0) }
}

/// A mesma cor, mas mais transparente.
pub fn fade(color: Color, opacity: f32) -> Color {
    ((color >> 24) as f32 * opacity.clamp(0.0, 1.0) + 0.5) as u32 * (1 << 24) | color & 0xff_ffff
}

/// Lê uma cor. `current` é a das letras.
pub fn color(text: &str, current: Color) -> Option<Color> {
    color_at(text, current, 0)
}

fn color_at(text: &str, current: Color, depth: usize) -> Option<Color> {
    if let Some(digits) = text.strip_prefix('#') {
        if !digits.is_ascii() {
            return None;
        }
        let value = u32::from_str_radix(digits, 16).ok()?;
        let wide = |value: u32, count: u32| (0..count).fold(0, |all, at| all | (value >> (4 * at) & 15) * 17 << (8 * at));
        return match digits.len() {
            3 => Some(0xff00_0000 | wide(value, 3)),
            4 => Some(wide(value, 4).rotate_right(8)),
            6 => Some(0xff00_0000 | value),
            8 => Some(value.rotate_right(8)),
            _ => None,
        };
    }
    let small = text.to_ascii_lowercase();
    let Some((name, inside)) = function(&small) else { return named(&small, current) };
    if depth > 4 {
        return None;
    }
    if name == "light-dark" {
        return color_at(parts(inside, b',').first()?, current, depth + 1);
    }
    if name == "color-mix" {
        let [space, one, two] = parts(inside, b',')[..] else { return None };
        let read = |text: &str| {
            let words = words(text);
            let share = words.iter().find_map(|word| word.strip_suffix('%')?.parse::<f32>().ok());
            Some((color_at(words.iter().find(|word| !word.ends_with('%'))?, current, depth + 1)?, share))
        };
        let ((a, share), (b, other)) = (read(one)?, read(two)?);
        let share = share.or(other.map(|other| 100.0 - other)).unwrap_or(50.0) / 100.0;
        // Por omissão mistura-se em Oklab, e só em sRGB se for isso que se pede.
        return Some(if space.contains("srgb") { mix(a, b, share) } else { mix_oklab(a, b, share) });
    }
    // Uma cor feita a partir de outra: `rgb(from cor r g b / 50%)`. Só se muda a transparência.
    if let Some(rest) = inside.strip_prefix("from ") {
        let words = words(rest);
        let from = color_at(words.first()?, current, depth + 1)?;
        let alpha = words.iter().position(|word| *word == "/").and_then(|at| plain(words.get(at + 1)?));
        return Some(alpha.map_or(from, |alpha| fade(from | 0xff00_0000, alpha)));
    }
    // As partes podem vir separadas por vírgulas ou por uma barra, mas não as de dentro de uma conta.
    let mut open = 0;
    let clean = |letter: char| {
        open += i32::from(letter == '(') - i32::from(letter == ')');
        if open == 0 && matches!(letter, ',' | '/') { ' ' } else { letter }
    };
    let clean: String = inside.chars().map(clean).collect();
    let words = words(&clean);
    let words = if name == "color" { words.get(1..)? } else { &words };
    // Uma parte de cem, ou um número de 0 a `most`.
    let none = Units { em: 0.0, root: 0.0, view: (0.0, 0.0), zoom: 1.0 };
    let part = |at: usize, most: f32| -> Option<f32> {
        let word = words.get(at)?;
        match term(word, &none, 0) {
            _ if *word == "none" => Some(0.0),
            Some(Term::Length(Length::Sum(_, share))) => Some(share * most),
            Some(Term::Number(value)) => Some(value),
            _ => None,
        }
    };
    let alpha = if words.len() > 3 { part(3, 1.0)?.clamp(0.0, 1.0) } else { 1.0 };
    let angle = |at: usize| match term(words.get(at)?, &none, 0) {
        Some(Term::Number(value)) => Some(value),
        _ => (words[at] == "none").then_some(0.0),
    };
    Some(match name {
        "rgb" | "rgba" => dye(part(0, 255.0)?, part(1, 255.0)?, part(2, 255.0)?, alpha),
        "color" => dye(part(0, 1.0)? * 255.0, part(1, 1.0)? * 255.0, part(2, 1.0)? * 255.0, alpha),
        "hsl" | "hsla" => {
            // Aqui um número sozinho também é uma parte de cem.
            let whole = |at: usize| part(at, 100.0).map(|share| (share / 100.0).clamp(0.0, 1.0));
            let (hue, full, light) = (angle(0)?, whole(1)?, whole(2)?);
            let turn = hue - 360.0 * maths::floor(f64::from(hue / 360.0)) as f32;
            let [red, green, blue] = from_hsl(turn / 360.0, full, light);
            dye(255.0 * red, 255.0 * green, 255.0 * blue, alpha)
        }
        "oklch" => {
            let (light, much, hue) = (part(0, 1.0)?, part(1, 0.4)?, f64::from(angle(2)?) * core::f64::consts::PI / 180.0);
            oklab(light, much * maths::cos(hue) as f32, much * maths::sin(hue) as f32, alpha)
        }
        "oklab" => oklab(part(0, 1.0)?, part(1, 0.4)?, part(2, 0.4)?, alpha),
        _ => return None,
    })
}

/// Os três números de uma cor escrita em Oklab ou em Oklch, mesmo que o ecrã não a saiba mostrar.
pub fn in_oklab(text: &str) -> Option<[f32; 3]> {
    let (name, inside) = function(text)?;
    let words = words(inside);
    let part = |at: usize, most: f32| {
        let word = words.get(at)?;
        if *word == "none" { Some(0.0) } else { word.strip_suffix('%').map_or_else(|| word.parse().ok(), |part| Some(part.parse::<f32>().ok()? / 100.0 * most)) }
    };
    match name {
        "oklab" => Some([part(0, 1.0)?, part(1, 0.4)?, part(2, 0.4)?]),
        "oklch" => {
            let (much, angle) = (part(1, 0.4)?, f64::from(words.get(2)?.trim_end_matches("deg").parse::<f32>().ok()?) * core::f64::consts::PI / 180.0);
            Some([part(0, 1.0)?, much * maths::cos(angle) as f32, much * maths::sin(angle) as f32])
        }
        _ => None,
    }
}

fn oklab(light: f32, a: f32, b: f32, alpha: f32) -> Color {
    let [red, green, blue] = from_oklab(light, a, b);
    dye(255.0 * red, 255.0 * green, 255.0 * blue, alpha)
}

/// De quanta luz sai de um ponto para o número que o ecrã quer, os dois de 0 a 1.
pub fn curved(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * maths::pow(f64::from(x), 1.0 / 2.4) as f32 - 0.055 }
}

/// O contrário.
pub fn uncurved(x: f32) -> f32 {
    if x <= 0.040_45 { x / 12.92 } else { maths::pow(f64::from((x + 0.055) / 1.055), 2.4) as f32 }
}

/// Vermelho, verde e azul, de 0 a 1. A matiz vem em voltas.
pub fn from_hsl(turn: f32, full: f32, light: f32) -> [f32; 3] {
    [0.0, 8.0, 4.0].map(|shift| {
        let at = (shift + turn * 12.0) % 12.0;
        light - full * light.min(1.0 - light) * (at - 3.0).min(9.0 - at).clamp(-1.0, 1.0)
    })
}

pub fn from_oklab(light: f32, a: f32, b: f32) -> [f32; 3] {
    let cube = |x: f32| x * x * x;
    let l = cube(light + 0.396_337_78 * a + 0.215_803_76 * b);
    let m = cube(light - 0.105_561_346 * a - 0.063_854_17 * b);
    let s = cube(light - 0.089_484_18 * a - 1.291_485_5 * b);
    [
        curved(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s),
        curved(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s),
        curved(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s),
    ]
}

/// `share` de uma cor e o resto da outra.
pub fn mix(a: Color, b: Color, share: f32) -> Color {
    let share = share.clamp(0.0, 1.0);
    let (own, other) = ((a >> 24) as f32 / 255.0 * share, (b >> 24) as f32 / 255.0 * (1.0 - share));
    let alpha = own + other;
    if alpha <= 0.0 {
        return CLEAR;
    }
    let one = |shift: u32| ((a >> shift & 255) as f32 * own + (b >> shift & 255) as f32 * other) / alpha;
    dye(one(16), one(8), one(0), alpha)
}

/// A mesma mistura, mas com a luz e a cor em Oklab, que é onde a cor se mistura bem.
fn mix_oklab(a: Color, b: Color, share: f32) -> Color {
    let share = share.clamp(0.0, 1.0);
    let (own, other) = ((a >> 24) as f32 / 255.0 * share, (b >> 24) as f32 / 255.0 * (1.0 - share));
    let alpha = own + other;
    if alpha <= 0.0 {
        return CLEAR;
    }
    let (p, q) = (lab_of(a), lab_of(b));
    let (wa, wb) = (own / alpha, other / alpha);
    let [light, x, y] = [0, 1, 2].map(|at| p[at] * wa + q[at] * wb);
    let [red, green, blue] = from_oklab(light, x, y);
    dye(255.0 * red, 255.0 * green, 255.0 * blue, alpha)
}

/// As coordenadas de Oklab de uma cor (sem a transparência).
fn lab_of(color: Color) -> [f32; 3] {
    let [red, green, blue] = [16, 8, 0].map(|shift| uncurved((color >> shift & 255) as f32 / 255.0));
    let root = |x: f32| maths::pow(f64::from(x.max(0.0)), 1.0 / 3.0) as f32;
    let l = root(0.412_221_47 * red + 0.536_332_54 * green + 0.051_445_995 * blue);
    let m = root(0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue);
    let s = root(0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue);
    [0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s]
}

fn named(name: &str, current: Color) -> Option<Color> {
    let plain = match name {
        "transparent" => return Some(CLEAR),
        "currentcolor" => return Some(current),
        "canvas" | "field" | "buttonhighlight" => 0xffffff,
        "canvastext" | "fieldtext" | "buttontext" | "text" | "-webkit-text" => 0x000000,
        "linktext" | "-webkit-link" => 0x0000ee,
        "buttonface" => 0xefefef,
        "graytext" => 0x808080,
        "highlight" => 0x3367d1,
        "highlighttext" => 0xffffff,
        _ => NAMES.binary_search_by(|(other, _)| (*other).cmp(name)).ok().map(|at| NAMES[at].1)?,
    };
    Some(0xff00_0000 | plain)
}

const NAMES: [(&str, u32); 148] = [
    ("aliceblue", 0xf0f8ff), ("antiquewhite", 0xfaebd7), ("aqua", 0x00ffff), ("aquamarine", 0x7fffd4), ("azure", 0xf0ffff), ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4), ("black", 0x000000), ("blanchedalmond", 0xffebcd), ("blue", 0x0000ff), ("blueviolet", 0x8a2be2), ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887), ("cadetblue", 0x5f9ea0), ("chartreuse", 0x7fff00), ("chocolate", 0xd2691e), ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed), ("cornsilk", 0xfff8dc), ("crimson", 0xdc143c), ("cyan", 0x00ffff), ("darkblue", 0x00008b), ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b), ("darkgray", 0xa9a9a9), ("darkgreen", 0x006400), ("darkgrey", 0xa9a9a9), ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b), ("darkolivegreen", 0x556b2f), ("darkorange", 0xff8c00), ("darkorchid", 0x9932cc), ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a), ("darkseagreen", 0x8fbc8f), ("darkslateblue", 0x483d8b), ("darkslategray", 0x2f4f4f), ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1), ("darkviolet", 0x9400d3), ("deeppink", 0xff1493), ("deepskyblue", 0x00bfff), ("dimgray", 0x696969),
    ("dimgrey", 0x696969), ("dodgerblue", 0x1e90ff), ("firebrick", 0xb22222), ("floralwhite", 0xfffaf0), ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff), ("gainsboro", 0xdcdcdc), ("ghostwhite", 0xf8f8ff), ("gold", 0xffd700), ("goldenrod", 0xdaa520), ("gray", 0x808080),
    ("green", 0x008000), ("greenyellow", 0xadff2f), ("grey", 0x808080), ("honeydew", 0xf0fff0), ("hotpink", 0xff69b4), ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082), ("ivory", 0xfffff0), ("khaki", 0xf0e68c), ("lavender", 0xe6e6fa), ("lavenderblush", 0xfff0f5), ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd), ("lightblue", 0xadd8e6), ("lightcoral", 0xf08080), ("lightcyan", 0xe0ffff), ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3), ("lightgreen", 0x90ee90), ("lightgrey", 0xd3d3d3), ("lightpink", 0xffb6c1), ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa), ("lightskyblue", 0x87cefa), ("lightslategray", 0x778899), ("lightslategrey", 0x778899), ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0), ("lime", 0x00ff00), ("limegreen", 0x32cd32), ("linen", 0xfaf0e6), ("magenta", 0xff00ff), ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa), ("mediumblue", 0x0000cd), ("mediumorchid", 0xba55d3), ("mediumpurple", 0x9370db), ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee), ("mediumspringgreen", 0x00fa9a), ("mediumturquoise", 0x48d1cc), ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970), ("mintcream", 0xf5fffa), ("mistyrose", 0xffe4e1), ("moccasin", 0xffe4b5), ("navajowhite", 0xffdead),
    ("navy", 0x000080), ("oldlace", 0xfdf5e6), ("olive", 0x808000), ("olivedrab", 0x6b8e23), ("orange", 0xffa500), ("orangered", 0xff4500),
    ("orchid", 0xda70d6), ("palegoldenrod", 0xeee8aa), ("palegreen", 0x98fb98), ("paleturquoise", 0xafeeee), ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5), ("peachpuff", 0xffdab9), ("peru", 0xcd853f), ("pink", 0xffc0cb), ("plum", 0xdda0dd), ("powderblue", 0xb0e0e6),
    ("purple", 0x800080), ("rebeccapurple", 0x663399), ("red", 0xff0000), ("rosybrown", 0xbc8f8f), ("royalblue", 0x4169e1), ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072), ("sandybrown", 0xf4a460), ("seagreen", 0x2e8b57), ("seashell", 0xfff5ee), ("sienna", 0xa0522d), ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb), ("slateblue", 0x6a5acd), ("slategray", 0x708090), ("slategrey", 0x708090), ("snow", 0xfffafa), ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4), ("tan", 0xd2b48c), ("teal", 0x008080), ("thistle", 0xd8bfd8), ("tomato", 0xff6347), ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee), ("wheat", 0xf5deb3), ("white", 0xffffff), ("whitesmoke", 0xf5f5f5), ("yellow", 0xffff00), ("yellowgreen", 0x9acd32),
];
