//! Contas que um PDF traz escritas: dão uma cor a partir de um número, ou de vários. Podem
//! ser uma tabela, uma curva, várias juntas, ou um programa pequeno.

use alloc::vec::Vec;

use super::book::Book;
use super::things::{number, Scanner, Thing};
use crate::maths::{atan2, cos, floor, ln, pow, sin, sqrt};

const MAX_STEPS: usize = 100_000;
/// Quantos valores pode ter uma tabela.
const MAX_TABLE: usize = 4 << 20;

pub struct Sum {
    from: Vec<f32>,
    /// Entre que valores tem de ficar o resultado.
    to: Vec<f32>,
    kind: Kind,
}

enum Kind {
    Table { sizes: Vec<usize>, encode: Vec<f32>, decode: Vec<f32>, values: Vec<f32> },
    Power { low: Vec<f32>, high: Vec<f32>, power: f32 },
    Joined { parts: Vec<Sum>, bounds: Vec<f32>, encode: Vec<f32> },
    Program(Vec<Step>),
    /// Uma conta por cada cor.
    Each(Vec<Sum>),
}

enum Step {
    Push(f64),
    Do(Op),
    If(Vec<Step>),
    Either(Vec<Step>, Vec<Step>),
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Yes,
    No,
    Pop,
    Dup,
    Exch,
    Copy,
    Index,
    Roll,
    Abs,
    Neg,
    Ceiling,
    Floor,
    Round,
    Truncate,
    Cvi,
    Cvr,
    Sqrt,
    Sin,
    Cos,
    Ln,
    Log,
    Not,
    Add,
    Sub,
    Mul,
    Div,
    Idiv,
    Mod,
    Exp,
    Atan,
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    And,
    Or,
    Xor,
    Bitshift,
}

const OPS: [(&[u8], Op); 40] = [
    (b"true", Op::Yes), (b"false", Op::No), (b"pop", Op::Pop), (b"dup", Op::Dup), (b"exch", Op::Exch), (b"copy", Op::Copy), (b"index", Op::Index),
    (b"roll", Op::Roll), (b"abs", Op::Abs), (b"neg", Op::Neg), (b"ceiling", Op::Ceiling), (b"floor", Op::Floor), (b"round", Op::Round),
    (b"truncate", Op::Truncate), (b"cvi", Op::Cvi), (b"cvr", Op::Cvr), (b"sqrt", Op::Sqrt), (b"sin", Op::Sin), (b"cos", Op::Cos), (b"ln", Op::Ln),
    (b"log", Op::Log), (b"not", Op::Not), (b"add", Op::Add), (b"sub", Op::Sub), (b"mul", Op::Mul), (b"div", Op::Div), (b"idiv", Op::Idiv),
    (b"mod", Op::Mod), (b"exp", Op::Exp), (b"atan", Op::Atan), (b"eq", Op::Eq), (b"ne", Op::Ne), (b"gt", Op::Gt), (b"ge", Op::Ge), (b"lt", Op::Lt),
    (b"le", Op::Le), (b"and", Op::And), (b"or", Op::Or), (b"xor", Op::Xor), (b"bitshift", Op::Bitshift),
];

fn between(value: f32, from: (f32, f32), to: (f32, f32)) -> f32 {
    if from.0 == from.1 { to.0 } else { to.0 + (value - from.0) * (to.1 - to.0) / (from.1 - from.0) }
}

impl Sum {
    pub fn read(book: &Book, thing: &Thing) -> Option<Sum> {
        Self::read_in(book, thing, 0)
    }

    fn read_in(book: &Book, thing: &Thing, depth: usize) -> Option<Sum> {
        let thing = book.get(thing);
        if depth > 8 {
            return None;
        }
        if let Thing::List(list) = &thing {
            let parts = list.iter().map(|part| Self::read_in(book, part, depth + 1)).collect::<Option<Vec<_>>>()?;
            return Some(Sum { from: Vec::new(), to: Vec::new(), kind: Kind::Each(parts) });
        }
        let map = thing.map()?;
        let list = |name: &str| book.numbers(map.raw(name));
        let (from, to) = (list("Domain"), list("Range"));
        let kind = match book.look(map, "FunctionType").whole()? {
            0 => {
                let sizes: Vec<usize> = list("Size").iter().map(|size| (*size as usize).max(1)).collect();
                let bits = book.look(map, "BitsPerSample").size().filter(|bits| (1..=32).contains(bits))?;
                let count = sizes.iter().try_fold(to.len() / 2, |all, size| all.checked_mul(*size)).filter(|count| (1..=MAX_TABLE).contains(count))?;
                if sizes.len() > 4 || sizes.len() * 2 > from.len() {
                    return None;
                }
                let data = book.unpack(thing.flow()?);
                let most = ((1u64 << bits) - 1) as f32;
                let (mut kept, mut have, mut bytes) = (0u64, 0, data.iter());
                let values = (0..count).map(|_| {
                    while have < bits {
                        kept = kept << 8 | u64::from(bytes.next().copied().unwrap_or(0));
                        have += 8;
                    }
                    have -= bits;
                    let value = kept >> have;
                    kept &= (1 << have) - 1;
                    value as f32 / most
                });
                let values = values.collect();
                let encode = Some(list("Encode")).filter(|all| all.len() >= 2 * sizes.len()).unwrap_or_else(|| sizes.iter().flat_map(|size| [0.0, (size - 1) as f32]).collect());
                let decode = Some(list("Decode")).filter(|all| all.len() >= to.len()).unwrap_or_else(|| to.clone());
                Kind::Table { sizes, encode, decode, values }
            }
            2 => {
                let or = |all: Vec<f32>, usual: f32| if all.is_empty() { Vec::from([usual]) } else { all };
                Kind::Power { low: or(list("C0"), 0.0), high: or(list("C1"), 1.0), power: book.look(map, "N").number().unwrap_or(1.0) }
            }
            3 => {
                let parts = book.look(map, "Functions").list()?.iter().map(|part| Self::read_in(book, part, depth + 1)).collect::<Option<Vec<_>>>()?;
                let (bounds, encode) = (list("Bounds"), list("Encode"));
                if parts.is_empty() || bounds.len() + 1 < parts.len() || encode.len() < 2 * parts.len() || from.len() < 2 {
                    return None;
                }
                Kind::Joined { parts, bounds, encode }
            }
            4 => {
                let data = book.unpack(thing.flow()?);
                let mut scanner = Scanner::new(&data, 0);
                scanner.skip_spaces();
                scanner.at += 1;
                Kind::Program(steps(&mut scanner, 0)?)
            }
            _ => return None,
        };
        Some(Sum { from, to, kind })
    }

    pub fn at(&self, given: &[f32]) -> Vec<f32> {
        let clamp = |at: usize, value: f32, limits: &[f32]| match limits.get(2 * at..2 * at + 2) {
            Some([low, high]) if low <= high => value.clamp(*low, *high),
            _ => value,
        };
        let given: Vec<f32> = given.iter().enumerate().map(|(at, value)| clamp(at, *value, &self.from)).collect();
        let first = given.first().copied().unwrap_or(0.0);
        let mut out = match &self.kind {
            Kind::Each(parts) => return parts.iter().flat_map(|part| part.at(&given).into_iter().take(1)).collect(),
            Kind::Power { low, high, power } => {
                let part = if *power == 1.0 { first } else { pow(first.into(), (*power).into()) as f32 };
                low.iter().zip(high).map(|(low, high)| low + part * (high - low)).collect()
            }
            Kind::Joined { parts, bounds, encode } => {
                let own = bounds.iter().take(parts.len() - 1).take_while(|bound| first >= **bound).count();
                let low = if own == 0 { self.from[0] } else { bounds[own - 1] };
                let high = if own + 1 == parts.len() { self.from[1] } else { bounds[own] };
                parts[own].at(&[between(first, (low, high), (encode[2 * own], encode[2 * own + 1]))])
            }
            Kind::Table { sizes, encode, decode, values } => {
                let count = self.to.len() / 2;
                // Entre os cantos à volta do ponto, cada um com o peso de estar mais perto.
                let mut corners = Vec::from([(0usize, 1.0f32)]);
                let mut step = 1;
                for (at, size) in sizes.iter().enumerate() {
                    let value = given.get(at).copied().unwrap_or(0.0);
                    let place = between(value, (self.from[2 * at], self.from[2 * at + 1]), (encode[2 * at], encode[2 * at + 1])).clamp(0.0, (size - 1) as f32);
                    let below = place as usize;
                    let part = place - below as f32;
                    let mut more = Vec::new();
                    for (corner, weight) in &corners {
                        more.push((corner + below * step, weight * (1.0 - part)));
                        if part > 0.0 {
                            more.push((corner + (below + 1) * step, weight * part));
                        }
                    }
                    corners = more;
                    step *= size;
                }
                (0..count)
                    .map(|color| {
                        let value: f32 = corners.iter().map(|(corner, weight)| values.get(corner * count + color).copied().unwrap_or(0.0) * weight).sum();
                        between(value, (0.0, 1.0), (decode[2 * color], decode[2 * color + 1]))
                    })
                    .collect()
            }
            Kind::Program(steps) => {
                let mut stack: Vec<f64> = Vec::with_capacity(32);
                stack.extend(given.iter().map(|value| f64::from(*value)));
                let mut left = MAX_STEPS;
                run(steps, &mut stack, &mut left);
                let count = self.to.len() / 2;
                let extra = stack.len().saturating_sub(count);
                stack[extra..].iter().map(|value| *value as f32).collect()
            }
        };
        out.iter_mut().enumerate().for_each(|(at, value)| *value = clamp(at, *value, &self.to));
        out
    }
}

/// Lê até ao `}` que fecha.
fn steps(scanner: &mut Scanner, depth: usize) -> Option<Vec<Step>> {
    let mut out = Vec::new();
    let mut blocks: Vec<Vec<Step>> = Vec::new();
    loop {
        scanner.skip_spaces();
        match *scanner.data.get(scanner.at)? {
            b'{' if depth < 20 => {
                scanner.at += 1;
                blocks.push(steps(scanner, depth + 1)?);
            }
            b'}' => {
                scanner.at += 1;
                return Some(out);
            }
            _ => {
                let word = scanner.word();
                match word {
                    b"" => return None,
                    b"if" => out.push(Step::If(blocks.pop()?)),
                    b"ifelse" => {
                        let other = blocks.pop()?;
                        out.push(Step::Either(blocks.pop()?, other));
                    }
                    _ => out.push(match number(word) {
                        Some(value) => Step::Push(value),
                        None => Step::Do(OPS.iter().find(|(name, _)| *name == word)?.1),
                    }),
                }
            }
        }
    }
}

fn run(steps: &[Step], stack: &mut Vec<f64>, left: &mut usize) -> Option<()> {
    for step in steps {
        *left = left.checked_sub(1)?;
        match step {
            Step::Push(value) if stack.len() < 200 => stack.push(*value),
            Step::Push(_) => return None,
            Step::If(block) => {
                if stack.pop()? != 0.0 {
                    run(block, stack, left)?;
                }
            }
            Step::Either(yes, no) => {
                let which = if stack.pop()? != 0.0 { yes } else { no };
                run(which, stack, left)?;
            }
            Step::Do(word) => act(*word, stack)?,
        }
    }
    Some(())
}

fn act(word: Op, stack: &mut Vec<f64>) -> Option<()> {
    const TURN: f64 = core::f64::consts::TAU / 360.0;
    let truth = |is: bool| if is { 1.0 } else { 0.0 };
    match word {
        Op::Yes => stack.push(1.0),
        Op::No => stack.push(0.0),
        Op::Pop => _ = stack.pop()?,
        Op::Dup => stack.push(*stack.last()?),
        Op::Exch => {
            let (a, b) = (stack.pop()?, stack.pop()?);
            stack.extend([a, b]);
        }
        Op::Copy => {
            let count = stack.pop()? as usize;
            let from = stack.len().checked_sub(count).filter(|_| stack.len() + count < 200)?;
            stack.extend_from_within(from..);
        }
        Op::Index => {
            let back = stack.pop()? as usize;
            stack.push(*stack.get(stack.len().checked_sub(back + 1)?)?);
        }
        Op::Roll => {
            let (by, count) = (stack.pop()? as i64, stack.pop()? as usize);
            let from = stack.len().checked_sub(count)?;
            if count > 0 {
                stack[from..].rotate_right(by.rem_euclid(count as i64) as usize);
            }
        }
        Op::Abs | Op::Neg | Op::Ceiling | Op::Floor | Op::Round | Op::Truncate | Op::Cvi | Op::Cvr | Op::Sqrt | Op::Sin | Op::Cos | Op::Ln | Op::Log | Op::Not => {
            let a = stack.pop()?;
            stack.push(match word {
                Op::Abs => a.abs(),
                Op::Neg => -a,
                Op::Ceiling => -floor(-a),
                Op::Floor => floor(a),
                Op::Round => floor(a + 0.5),
                Op::Truncate | Op::Cvi => a as i64 as f64,
                Op::Sqrt => sqrt(a.max(0.0)),
                Op::Sin => sin(a * TURN),
                Op::Cos => cos(a * TURN),
                Op::Ln => ln(a.max(1e-300)),
                Op::Log => ln(a.max(1e-300)) / core::f64::consts::LN_10,
                Op::Not => truth(a == 0.0),
                _ => a,
            });
        }
        _ => {
            let (b, a) = (stack.pop()?, stack.pop()?);
            let (whole_a, whole_b) = (a as i64, b as i64);
            stack.push(match word {
                Op::Add => a + b,
                Op::Sub => a - b,
                Op::Mul => a * b,
                Op::Div => if b == 0.0 { 0.0 } else { a / b },
                Op::Idiv => whole_a.checked_div(whole_b)? as f64,
                Op::Mod => whole_a.checked_rem(whole_b)? as f64,
                Op::Exp => pow(a, b),
                Op::Atan => (atan2(a, b) / TURN + 360.0) % 360.0,
                Op::Eq => truth(a == b),
                Op::Ne => truth(a != b),
                Op::Gt => truth(a > b),
                Op::Ge => truth(a >= b),
                Op::Lt => truth(a < b),
                Op::Le => truth(a <= b),
                Op::And => (whole_a & whole_b) as f64,
                Op::Or => (whole_a | whole_b) as f64,
                Op::Xor => (whole_a ^ whole_b) as f64,
                Op::Bitshift => if whole_b >= 0 { (whole_a << whole_b.min(31)) as f64 } else { (whole_a >> (-whole_b).min(31)) as f64 },
                _ => return None,
            });
        }
    }
    Some(())
}
