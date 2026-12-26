//! O que `transform` e parecidos fazem a uma caixa: os passos, um a um, e onde se fica a meio
//! caminho entre uns e outros.

use super::super::maths::{atan2, cos, sin, sqrt32, tan};
use super::look::degrees;
use super::values::{function, length, parts, plain, words, Length, Units};
use alloc::vec::Vec;

const HALF_TURN: f64 = 180.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Move([Length; 2]),
    /// Em graus, com as voltas todas, como os outros ângulos.
    Rotate(f32),
    Scale([f32; 2]),
    Skew([f32; 2]),
    /// Uma volta para dentro do ecrã, à volta de x ou de y: vê-se como se encolhesse.
    Flip(bool, f32),
    Matrix([f32; 6]),
}

/// Para onde vão a direita (os dois primeiros) e o baixo.
pub type Matrix = [f32; 4];
pub const STRAIGHT: Matrix = [1.0, 0.0, 0.0, 1.0];

fn turned(angle: f32) -> f64 {
    f64::from(angle) * core::f64::consts::PI / HALF_TURN
}

fn joined([a, b, c, d]: Matrix, [e, f, g, h]: Matrix) -> Matrix {
    [a * e + c * f, b * e + d * f, a * g + c * h, b * g + d * h]
}

impl Step {
    fn matrix(&self) -> Matrix {
        match *self {
            Step::Move(_) => STRAIGHT,
            Step::Rotate(angle) => {
                let (sin, cos) = (sin(turned(angle)) as f32, cos(turned(angle)) as f32);
                [cos, sin, -sin, cos]
            }
            Step::Scale([w, h]) => [w, 0.0, 0.0, h],
            Step::Skew([x, y]) => [1.0, tan(turned(y)) as f32, tan(turned(x)) as f32, 1.0],
            Step::Flip(is_across, angle) => {
                let seen = cos(turned(angle)) as f32;
                if is_across { [1.0, 0.0, 0.0, seen] } else { [seen, 0.0, 0.0, 1.0] }
            }
            Step::Matrix([a, b, c, d, ..]) => [a, b, c, d],
        }
    }

    /// Entre este e outro igual, ou entre este e nada.
    fn between(&self, other: Option<&Step>, part: f32) -> Option<Step> {
        let one = |from: f32, to: f32| from + (to - from) * part;
        let two = |from: [f32; 2], to: [f32; 2]| [one(from[0], to[0]), one(from[1], to[1])];
        Some(match (self, other) {
            (Step::Move(from), Some(Step::Move(to))) => Step::Move([0, 1].map(|at| from[at].between(&to[at], part))),
            (Step::Move(from), None) => Step::Move([0, 1].map(|at| from[at].between(&Length::ZERO, part))),
            (Step::Rotate(from), Some(Step::Rotate(to))) => Step::Rotate(one(*from, *to)),
            (Step::Rotate(from), None) => Step::Rotate(one(*from, 0.0)),
            (Step::Scale(from), Some(Step::Scale(to))) => Step::Scale(two(*from, *to)),
            (Step::Scale(from), None) => Step::Scale(two(*from, [1.0; 2])),
            (Step::Skew(from), Some(Step::Skew(to))) => Step::Skew(two(*from, *to)),
            (Step::Skew(from), None) => Step::Skew(two(*from, [0.0; 2])),
            (Step::Flip(is_across, from), Some(Step::Flip(other, to))) if is_across == other => Step::Flip(*is_across, one(*from, *to)),
            (Step::Flip(is_across, from), None) => Step::Flip(*is_across, one(*from, 0.0)),
            _ => return None,
        })
    }
}

/// Quanto se desloca e para onde vai cada ponto, com os passos todos seguidos.
pub fn sum<'a>(steps: impl Iterator<Item = &'a Step>) -> ([Length; 2], Matrix) {
    let (mut shift, mut matrix) = ([(0.0, 0.0); 2], STRAIGHT);
    for step in steps {
        // Se já estava rodado, anda-se na direção em que ficou.
        let mut walk = |x: (f32, f32), y: (f32, f32)| {
            let [a, b, c, d] = matrix;
            for (own, (across, down)) in shift.iter_mut().zip([(a, c), (b, d)]) {
                *own = (own.0 + across * x.0 + down * y.0, own.1 + across * x.1 + down * y.1);
            }
        };
        let measured = |of: &Length| if let Length::Sum(points, part) = of { (*points, *part) } else { (0.0, 0.0) };
        match step {
            Step::Move([x, y]) => walk(measured(x), measured(y)),
            Step::Matrix([.., x, y]) => walk((*x, 0.0), (*y, 0.0)),
            _ => {}
        }
        matrix = joined(matrix, step.matrix());
    }
    (shift.map(|(points, part)| Length::Sum(points, part)), matrix)
}

/// Os passos a `part` do caminho entre `from` e `to`: cada um com o seu, enquanto forem do mesmo
/// género. O que sobrar mistura-se pelo que faz ao todo.
pub fn between(from: &[Step], to: &[Step], part: f32) -> Vec<Step> {
    let mut out = Vec::new();
    for at in 0..from.len().max(to.len()) {
        let step = match (from.get(at), to.get(at)) {
            (Some(from), to) => from.between(to, part),
            (None, Some(to)) => to.between(None, 1.0 - part),
            (None, None) => None,
        };
        match step {
            Some(step) => out.push(step),
            None => {
                let (from, to) = (apart(&from[at.min(from.len())..]), apart(&to[at.min(to.len())..]));
                out.extend(from.iter().zip(&to).filter_map(|(from, to)| {
                    // Roda-se pelo lado mais curto.
                    let (Step::Rotate(a), Step::Rotate(b)) = (from, to) else { return from.between(Some(to), part) };
                    let away = if b - a > 180.0 { 360.0 } else if b - a < -180.0 { -360.0 } else { 0.0 };
                    Step::Rotate(*a).between(Some(&Step::Rotate(b - away)), part)
                }));
                break;
            }
        }
    }
    out
}

/// O mesmo que estes passos fazem, em quatro sempre iguais: anda, roda, inclina e encolhe.
fn apart(steps: &[Step]) -> [Step; 4] {
    let (shift, [a, b, c, d]) = sum(steps.iter());
    let wide = sqrt32(a * a + b * b);
    if wide <= 0.0 {
        return [Step::Move(shift), Step::Rotate(0.0), Step::Skew([0.0; 2]), Step::Scale([0.0, sqrt32(c * c + d * d)])];
    }
    let degrees = HALF_TURN / core::f64::consts::PI;
    let tall = (a * d - b * c) / wide;
    let lean = if tall == 0.0 { 0.0 } else { (atan2(f64::from((a * c + b * d) / wide / tall), 1.0) * degrees) as f32 };
    [Step::Move(shift), Step::Rotate((atan2(f64::from(b), f64::from(a)) * degrees) as f32), Step::Skew([lean, 0.0]), Step::Scale([wide, tall])]
}

/// Lê o que está escrito em `transform`.
pub fn read(value: &str, units: &Units) -> Option<Vec<Step>> {
    let mut steps = Vec::new();
    if value == "none" {
        return Some(steps);
    }
    for word in words(value) {
        let (name, inside) = function(word)?;
        let all: Vec<&str> = parts(inside, b',').into_iter().map(str::trim).collect();
        let measure = |at: usize| all.get(at).map_or(Some(Length::ZERO), |text| length(text, units));
        let number = |at: usize| all.get(at).and_then(|text| plain(text));
        let angle = |at: usize| all.get(at).map_or(Some(0.0), |text| degrees(text).or_else(|| plain(text)));
        steps.push(match &name.to_ascii_lowercase()[..] {
            "translate" | "translate3d" => Step::Move([measure(0)?, measure(1)?]),
            "translatex" => Step::Move([measure(0)?, Length::ZERO]),
            "translatey" => Step::Move([Length::ZERO, measure(0)?]),
            "rotate" | "rotatez" => Step::Rotate(angle(0)?),
            "rotatex" => Step::Flip(true, angle(0)?),
            "rotatey" => Step::Flip(false, angle(0)?),
            "rotate3d" => match (number(0)?, number(1)?, number(2)?) {
                (_, _, z) if z != 0.0 => Step::Rotate(if z > 0.0 { angle(3)? } else { -angle(3)? }),
                (x, y, _) => Step::Flip(x * x > y * y, angle(3)?),
            },
            "scale" | "scale3d" => Step::Scale([number(0)?, if all.len() > 1 { number(1)? } else { number(0)? }]),
            "scalex" => Step::Scale([number(0)?, 1.0]),
            "scaley" => Step::Scale([1.0, number(0)?]),
            "skew" => Step::Skew([angle(0)?, angle(1)?]),
            "skewx" => Step::Skew([angle(0)?, 0.0]),
            "skewy" => Step::Skew([0.0, angle(0)?]),
            "matrix" => Step::Matrix([number(0)?, number(1)?, number(2)?, number(3)?, number(4)?, number(5)?]),
            "matrix3d" => Step::Matrix([number(0)?, number(1)?, number(4)?, number(5)?, number(12)?, number(13)?]),
            // A distância a quem está a ver não muda nada numa página lisa.
            "translatez" | "perspective" | "scalez" => continue,
            _ => return None,
        });
    }
    Some(steps)
}
