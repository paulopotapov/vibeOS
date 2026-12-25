//! Os desenhos feitos de traços (SVG): segue as formas que a página descreve e pinta-as no
//! tamanho em que se veem.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use super::css::look::{Cap, Display, Ink, Join, Look, Pen};
use super::css::{Styles, View};
use super::html::Document;
use super::maths::{atan2, cos, floor32, sin, sqrt32};
use super::selector::Now;

/// Em quantas linhas mais finas se parte cada uma, para as pontas ficarem lisas.
const FINE: usize = 4;
/// Quantas coisas se desenham, no máximo, e a que fundura.
const MAX_SHAPES: u32 = 20_000;
const MAX_DEPTH: usize = 30;
const TURN: f64 = core::f64::consts::TAU;

type Point = (f32, f32);

/// Leva um ponto do desenho para outro sítio: `x = a·x + c·y + e`, `y = b·x + d·y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Matrix([f32; 6]);

impl Matrix {
    const SAME: Self = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn at(&self, (x, y): Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// Primeiro `inner`, depois esta.
    fn with(&self, inner: Matrix) -> Matrix {
        let [a, b, c, d, _, _] = self.0;
        let [ia, ib, ic, id, ie, jf] = inner.0;
        let (e, f) = self.at((ie, jf));
        Matrix([a * ia + c * ib, b * ia + d * ib, a * ic + c * id, b * ic + d * id, e, f])
    }

    fn area(&self) -> f32 {
        let [a, b, c, d, _, _] = self.0;
        a * d - b * c
    }

    /// Quanto cresce um traço.
    fn scale(&self) -> f32 {
        sqrt32(self.area().abs())
    }

    fn undone(&self) -> Option<Matrix> {
        let [a, b, c, d, e, f] = self.0;
        let area = self.area();
        (area.abs() > 1e-9).then(|| Matrix([d / area, -b / area, -c / area, a / area, (c * f - d * e) / area, (b * e - a * f) / area]))
    }

    /// `translate(10 20) rotate(45)`.
    fn read(text: &str) -> Matrix {
        let mut all = Matrix::SAME;
        for part in text.split(')') {
            let Some((name, inside)) = part.split_once('(') else { continue };
            let list = numbers(inside);
            let get = |at: usize| list.get(at).copied();
            let turn = |angle: f32| {
                let angle = f64::from(angle) / 360.0 * TURN;
                (sin(angle) as f32, cos(angle) as f32)
            };
            let first = get(0).unwrap_or(0.0);
            let one = match name.trim_matches(|letter: char| letter == ',' || letter.is_whitespace()) {
                "matrix" if list.len() >= 6 => Matrix([list[0], list[1], list[2], list[3], list[4], list[5]]),
                "translate" => Matrix([1.0, 0.0, 0.0, 1.0, first, get(1).unwrap_or(0.0)]),
                "scale" => Matrix([first, 0.0, 0.0, get(1).unwrap_or(first), 0.0, 0.0]),
                "rotate" => {
                    let (sin, cos) = turn(first);
                    let (x, y) = (get(1).unwrap_or(0.0), get(2).unwrap_or(0.0));
                    Matrix([cos, sin, -sin, cos, x - cos * x + sin * y, y - sin * x - cos * y])
                }
                "skewX" | "skewx" => Matrix([1.0, 0.0, turn(first).0 / turn(first).1, 1.0, 0.0, 0.0]),
                "skewY" | "skewy" => Matrix([1.0, turn(first).0 / turn(first).1, 0.0, 1.0, 0.0, 0.0]),
                _ => continue,
            };
            all = all.with(one);
        }
        all
    }
}

/// Lê um número do princípio do texto, e o que o separa do seguinte.
fn number(text: &mut &str) -> Option<f32> {
    *text = text.trim_start_matches(|letter: char| letter == ',' || letter.is_ascii_whitespace());
    let bytes = text.as_bytes();
    let mut end = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let digits = |from: usize| bytes[from..].iter().take_while(|byte| byte.is_ascii_digit()).count();
    let whole = digits(end);
    end += whole;
    let mut part = 0;
    if bytes.get(end) == Some(&b'.') {
        part = digits(end + 1);
        end += 1 + part;
    }
    if whole + part == 0 {
        return None;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let count = digits((end + 1 + sign).min(bytes.len()));
        if count > 0 {
            end += 1 + sign + count;
        }
    }
    let value = text[..end].parse().ok().filter(|value: &f32| value.is_finite())?;
    *text = &text[end..];
    Some(value)
}

fn numbers(text: &str) -> Vec<f32> {
    let mut rest = text;
    core::iter::from_fn(|| number(&mut rest)).collect()
}

/// Linhas partidas em bocados direitos. Cada uma diz se volta ao princípio.
#[derive(Default)]
struct Lines(Vec<(Vec<Point>, bool)>);

/// Desenha uma forma já no tamanho final.
struct Tracer {
    matrix: Matrix,
    lines: Lines,
    /// Onde vai, e onde começou esta linha, nas medidas do desenho.
    at: Point,
    start: Point,
}

impl Tracer {
    fn new(matrix: Matrix) -> Self {
        Tracer { matrix, lines: Lines::default(), at: (0.0, 0.0), start: (0.0, 0.0) }
    }

    fn go(&mut self, to: Point) {
        self.lines.0.push((Vec::from([self.matrix.at(to)]), false));
        (self.at, self.start) = (to, to);
    }

    fn line(&mut self, to: Point) {
        if self.lines.0.last().is_none_or(|(_, is_closed)| *is_closed) {
            self.go(self.at);
        }
        if let Some((points, _)) = self.lines.0.last_mut() {
            points.push(self.matrix.at(to));
        }
        self.at = to;
    }

    fn close(&mut self) {
        if let Some((_, is_closed)) = self.lines.0.last_mut() {
            *is_closed = true;
        }
        self.at = self.start;
    }

    /// Uma curva, em tantos bocados quantos forem precisos para não se notar.
    fn curve(&mut self, a: Point, b: Point, to: Point) {
        let from = self.at;
        let far = |p: Point, q: Point| {
            let (p, q) = (self.matrix.at(p), self.matrix.at(q));
            sqrt32((p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1))
        };
        let long = far(from, a) + far(a, b) + far(b, to);
        let count = (sqrt32(long) * 1.5) as i32 + 2;
        for step in 1..=count.min(200) {
            let t = step as f32 / count.min(200) as f32;
            let s = 1.0 - t;
            let (p, q, r, u) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
            self.line((p * from.0 + q * a.0 + r * b.0 + u * to.0, p * from.1 + q * a.1 + r * b.1 + u * to.1));
        }
        self.at = to;
    }

    fn bend(&mut self, a: Point, to: Point) {
        let from = self.at;
        let near = |end: Point| (end.0 + (a.0 - end.0) * 2.0 / 3.0, end.1 + (a.1 - end.1) * 2.0 / 3.0);
        self.curve(near(from), near(to), to);
    }

    /// Um bocado de uma elipse: os raios, quanto está rodada, se é o caminho comprido e para
    /// que lado anda.
    fn arc(&mut self, (rx, ry): Point, turned: f32, is_long: bool, is_forward: bool, to: Point) {
        let from = self.at;
        let (mut rx, mut ry) = (rx.abs(), ry.abs());
        if rx < 1e-6 || ry < 1e-6 || from == to {
            return self.line(to);
        }
        let angle = f64::from(turned) / 360.0 * TURN;
        let (sin_t, cos_t) = (sin(angle) as f32, cos(angle) as f32);
        let (dx, dy) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
        let (x, y) = (cos_t * dx + sin_t * dy, cos_t * dy - sin_t * dx);
        let size = x * x / (rx * rx) + y * y / (ry * ry);
        // Se os raios não chegam, crescem até chegar.
        if size > 1.0 {
            (rx, ry) = (rx * sqrt32(size), ry * sqrt32(size));
        }
        let below = rx * rx * y * y + ry * ry * x * x;
        let push = sqrt32(((rx * rx * ry * ry - below) / below).max(0.0)) * if is_long == is_forward { -1.0 } else { 1.0 };
        let (cx, cy) = (push * rx * y / ry, -push * ry * x / rx);
        let center = (cos_t * cx - sin_t * cy + (from.0 + to.0) / 2.0, sin_t * cx + cos_t * cy + (from.1 + to.1) / 2.0);
        let angle_of = |x: f32, y: f32| atan2(f64::from(y / ry), f64::from(x / rx));
        let first = angle_of(x - cx, y - cy);
        let mut sweep = angle_of(-x - cx, -y - cy) - first;
        if is_forward && sweep < 0.0 {
            sweep += TURN;
        } else if !is_forward && sweep > 0.0 {
            sweep -= TURN;
        }
        let long = rx.max(ry) * self.matrix.scale() * sweep.abs() as f32;
        let count = ((sqrt32(long) * 1.5) as i32 + 4).min(400);
        for step in 1..count {
            let angle = first + sweep * f64::from(step) / f64::from(count);
            let (x, y) = (rx * cos(angle) as f32, ry * sin(angle) as f32);
            self.line((center.0 + cos_t * x - sin_t * y, center.1 + sin_t * x + cos_t * y));
        }
        self.line(to);
    }

    fn ellipse(&mut self, (cx, cy): Point, (rx, ry): Point) {
        self.go((cx + rx, cy));
        self.arc((rx, ry), 0.0, false, true, (cx - rx, cy));
        self.arc((rx, ry), 0.0, false, true, (cx + rx, cy));
        self.close();
    }

    /// Segue um `d="M0 0 L10 10"`. Para no primeiro erro, com o que já tinha.
    fn follow(&mut self, text: &str) -> Option<()> {
        let mut rest = text;
        let mut order = ' ';
        // O último ponto que puxou uma curva, para as que continuam a anterior.
        let mut pull: Option<(char, Point)> = None;
        loop {
            rest = rest.trim_start_matches(|letter: char| letter == ',' || letter.is_ascii_whitespace());
            let next = rest.chars().next()?;
            if next.is_ascii_alphabetic() {
                order = next;
                rest = &rest[1..];
            } else if matches!(order, 'z' | 'Z' | ' ') {
                return None;
            }
            let from = self.at;
            let base = if order.is_ascii_lowercase() { from } else { (0.0, 0.0) };
            let point = |rest: &mut &str| Some((number(rest)? + base.0, number(rest)? + base.1));
            let kind = order.to_ascii_lowercase();
            let mirror = |kinds: &str| pull.filter(|(last, _)| kinds.contains(*last)).map_or(from, |(_, at)| (2.0 * from.0 - at.0, 2.0 * from.1 - at.1));
            let mut pulled = None;
            match kind {
                'm' => {
                    let to = point(&mut rest)?;
                    self.go(to);
                    // Os pontos a mais são linhas.
                    order = if order == 'm' { 'l' } else { 'L' };
                }
                'l' => {
                    let to = point(&mut rest)?;
                    self.line(to);
                }
                'h' => self.line((number(&mut rest)? + base.0, from.1)),
                'v' => self.line((from.0, number(&mut rest)? + base.1)),
                'c' => {
                    let (a, b, to) = (point(&mut rest)?, point(&mut rest)?, point(&mut rest)?);
                    self.curve(a, b, to);
                    pulled = Some(b);
                }
                's' => {
                    let (a, b, to) = (mirror("cs"), point(&mut rest)?, point(&mut rest)?);
                    self.curve(a, b, to);
                    pulled = Some(b);
                }
                'q' => {
                    let (a, to) = (point(&mut rest)?, point(&mut rest)?);
                    self.bend(a, to);
                    pulled = Some(a);
                }
                't' => {
                    let (a, to) = (mirror("qt"), point(&mut rest)?);
                    self.bend(a, to);
                    pulled = Some(a);
                }
                'a' => {
                    let (rx, ry, turned) = (number(&mut rest)?, number(&mut rest)?, number(&mut rest)?);
                    // Estes dois são só um algarismo, e podem vir pegados ao que se segue.
                    let mut flag = || {
                        rest = rest.trim_start_matches(|letter: char| letter == ',' || letter.is_ascii_whitespace());
                        let flag = rest.chars().next().filter(|flag| matches!(flag, '0' | '1'))?;
                        rest = &rest[1..];
                        Some(flag == '1')
                    };
                    let (is_long, is_forward) = (flag()?, flag()?);
                    let to = point(&mut rest)?;
                    self.arc((rx, ry), turned, is_long, is_forward, to);
                }
                'z' => self.close(),
                _ => return None,
            }
            pull = pulled.map(|at| (kind, at));
        }
    }
}

impl Lines {
    /// O retângulo onde cabe tudo.
    fn bounds(&self) -> Option<(Point, Point)> {
        let points = self.0.iter().flat_map(|(points, _)| points);
        points.fold(None, |bounds: Option<(Point, Point)>, point| {
            let (low, high) = bounds.unwrap_or((*point, *point));
            Some(((low.0.min(point.0), low.1.min(point.1)), (high.0.max(point.0), high.1.max(point.1))))
        })
    }

    /// A parte pintada de um traço: um retângulo por bocado, e o que os liga.
    fn stroked(&self, width: f32, pen: &Pen) -> Lines {
        let half = width / 2.0;
        let mut out = Lines::default();
        // Todas as peças rodam para o mesmo lado, para se juntarem em vez de se anularem.
        let mut piece = |mut points: Vec<Point>| {
            let twice: f32 = (0..points.len()).map(|at| (points[at], points[(at + 1) % points.len()])).map(|(p, q)| p.0 * q.1 - q.0 * p.1).sum();
            if twice < 0.0 {
                points.reverse();
            }
            out.0.push((points, true));
        };
        let disc = |(x, y): Point| -> Vec<Point> {
            let count = ((sqrt32(half) * 6.0) as i32).clamp(8, 60);
            (0..count).map(|step| f64::from(step) / f64::from(count) * TURN).map(|angle| (x + half * cos(angle) as f32, y + half * sin(angle) as f32)).collect()
        };
        for (points, is_closed) in &self.0 {
            let mut points = points.clone();
            points.dedup_by(|a, b| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 0.001);
            if *is_closed && points.len() > 1 && points[0] == points[points.len() - 1] {
                points.pop();
            }
            if points.len() < 2 {
                // Um ponto só se vê com as pontas redondas ou quadradas.
                match (points.first(), pen.cap.unwrap_or(Cap::Flat)) {
                    (Some(point), Cap::Round) => piece(disc(*point)),
                    (Some((x, y)), Cap::Square) => piece(Vec::from([(x - half, y - half), (x + half, y - half), (x + half, y + half), (x - half, y + half)])),
                    _ => {}
                }
                continue;
            }
            let count = points.len();
            let sides = if *is_closed { count } else { count - 1 };
            // Para onde vai cada bocado, com o comprimento de meio traço.
            let ways: Vec<Point> = (0..sides)
                .map(|at| {
                    let (p, q) = (points[at], points[(at + 1) % count]);
                    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
                    let long = sqrt32(dx * dx + dy * dy).max(1e-6);
                    (dx / long * half, dy / long * half)
                })
                .collect();
            for (at, (dx, dy)) in ways.iter().copied().enumerate() {
                let (mut p, mut q) = (points[at], points[(at + 1) % count]);
                if pen.cap == Some(Cap::Square) && !is_closed {
                    if at == 0 {
                        p = (p.0 - dx, p.1 - dy);
                    }
                    if at == sides - 1 {
                        q = (q.0 + dx, q.1 + dy);
                    }
                }
                piece(Vec::from([(p.0 - dy, p.1 + dx), (q.0 - dy, q.1 + dx), (q.0 + dy, q.1 - dx), (p.0 + dy, p.1 - dx)]));
            }
            for at in 0..count {
                let is_end = !is_closed && (at == 0 || at == count - 1);
                if is_end {
                    if pen.cap == Some(Cap::Round) {
                        piece(disc(points[at]));
                    }
                    continue;
                }
                let (a, b) = (ways[(at + sides - 1) % sides], ways[at % sides]);
                let (x, y) = points[at];
                let turn = (a.0 * b.1 - a.1 * b.0) / (half * half).max(1e-9);
                let along = (a.0 * b.0 + a.1 * b.1) / (half * half).max(1e-9);
                if turn.abs() < 0.02 && along > 0.0 {
                    continue;
                }
                if pen.join == Some(Join::Round) {
                    piece(disc((x, y)));
                    continue;
                }
                // O bico fica do lado de fora da curva.
                let side = if turn > 0.0 { 1.0 } else { -1.0 };
                let (p, q) = ((x + a.1 * side, y - a.0 * side), (x + b.1 * side, y - b.0 * side));
                let mut corner = Vec::from([(x, y), p]);
                // Até onde vai o bico, em meios traços: se for longe de mais, corta-se.
                let reach = sqrt32(2.0 / (1.0 + along).max(1e-4));
                if pen.join != Some(Join::Bevel) && reach <= pen.miter.unwrap_or(4.0) {
                    let (mx, my) = ((p.0 + q.0) / 2.0 - x, (p.1 + q.1) / 2.0 - y);
                    let grow = reach * reach;
                    corner.push((x + mx * grow, y + my * grow));
                }
                corner.push(q);
                piece(corner);
            }
        }
        out
    }

    /// Parte as linhas em tracinhos: quanto se pinta, quanto se salta, e assim por diante.
    fn dashed(&self, pattern: &[f32], start: f32) -> Lines {
        let whole: f32 = pattern.iter().sum();
        let mut out = Lines::default();
        if whole < 0.05 || pattern.iter().any(|part| *part < 0.0) {
            return Lines(self.0.clone());
        }
        for (points, is_closed) in &self.0 {
            let mut points = points.clone();
            points.extend(points.first().copied().filter(|_| *is_closed));
            let around = if pattern.len() % 2 == 1 { 2 * pattern.len() } else { pattern.len() };
            let mut at = 0;
            let mut left = start - floor32(start / (2.0 * whole)) * 2.0 * whole;
            while left >= pattern[at % pattern.len()] {
                left -= pattern[at % pattern.len()];
                at = (at + 1) % around;
            }
            left = pattern[at % pattern.len()] - left;
            let mut dash: Vec<Point> = if at % 2 == 0 { points.first().copied().into_iter().collect() } else { Vec::new() };
            for pair in points.windows(2) {
                let ((x, y), (dx, dy)) = (pair[0], (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1));
                let long = sqrt32(dx * dx + dy * dy);
                let mut done = 0.0;
                while long - done > left && out.0.len() < 5_000 {
                    done += left;
                    let point = (x + dx * done / long, y + dy * done / long);
                    dash.push(point);
                    if at % 2 == 0 {
                        out.0.push((core::mem::take(&mut dash), false));
                    } else {
                        dash = Vec::from([point]);
                    }
                    at = (at + 1) % around;
                    left = pattern[at % pattern.len()].max(0.01);
                }
                left -= long - done;
                if at % 2 == 0 {
                    dash.push(pair[1]);
                }
            }
            if at % 2 == 0 && dash.len() > 1 {
                out.0.push((dash, false));
            }
        }
        out
    }
}

/// Com que se enche uma forma.
enum Paint {
    Plain(u32),
    /// De que ponto se fala, em medidas da mudança de cor; se é em roda; e as cores.
    Fade { back: Matrix, is_round: bool, stops: Vec<(f32, u32)> },
}

impl Paint {
    fn at(&self, x: f32, y: f32) -> u32 {
        let (back, is_round, stops) = match self {
            Paint::Plain(color) => return *color,
            Paint::Fade { back, is_round, stops } => (back, is_round, stops),
        };
        let (x, y) = back.at((x, y));
        let t = if *is_round { sqrt32(x * x + y * y) } else { x };
        let after = stops.iter().position(|(at, _)| *at >= t);
        match after {
            None => stops[stops.len() - 1].1,
            Some(0) => stops[0].1,
            Some(after) => {
                let ((from, a), (to, b)) = (stops[after - 1], stops[after]);
                let part = ((t - from) / (to - from).max(1e-6)).clamp(0.0, 1.0);
                let blend = |shift: u32| ((a >> shift & 255) as f32 + ((b >> shift & 255) as f32 - (a >> shift & 255) as f32) * part + 0.5) as u32;
                blend(24) << 24 | blend(16) << 16 | blend(8) << 8 | blend(0)
            }
        }
    }
}

/// A folha onde se pinta, com 0xAARRGGBB em cada ponto.
struct Sheet {
    width: usize,
    height: usize,
    dots: Vec<u32>,
}

impl Sheet {
    /// Diz a `paint` quanto se tapa de cada ponto dentro destas linhas, de 0 a 1.
    fn cover(&self, lines: &Lines, is_even_odd: bool, mut paint: impl FnMut(usize, usize, f32)) {
        let fine = FINE as f32;
        // Cada lado, de cima para baixo: onde começa e acaba, em linhas finas, e onde está.
        let mut sides: Vec<(i32, i32, f32, f32, i32)> = Vec::new();
        let last = (self.height * FINE) as i32;
        for (points, _) in &lines.0 {
            for at in 0..points.len() {
                let (p, q) = (points[at], points[(at + 1) % points.len()]);
                let (top, low, way) = if p.1 <= q.1 { (p, q, 1) } else { (q, p, -1) };
                // Só contam as linhas finas que passam pelo meio do lado.
                let line = |y: f32| floor32((y * fine + 0.5).clamp(-1.0e6, 1.0e6)) as i32;
                let (from, to) = (line(top.1).max(0), line(low.1).min(last));
                if from < to {
                    let slope = (low.0 - top.0) / (low.1 - top.1);
                    sides.push((from, to, top.0 + ((from as f32 + 0.5) / fine - top.1) * slope, slope / fine, way));
                }
            }
        }
        sides.sort_unstable_by_key(|side| side.0);
        let Some(first) = sides.first().map(|side| side.0 / FINE as i32) else { return };
        let mut next = 0;
        let mut active: Vec<(i32, f32, f32, i32)> = Vec::new();
        let mut row = alloc::vec![0.0f32; self.width + 1];
        let width = self.width as f32;
        for y in first..self.height as i32 {
            let (mut low, mut high) = (self.width, 0);
            for line in y * FINE as i32..(y + 1) * FINE as i32 {
                active.retain(|side| side.0 > line);
                while let Some(side) = sides.get(next).filter(|side| side.0 <= line) {
                    active.push((side.1, side.2, side.3, side.4));
                    next += 1;
                }
                active.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
                let mut winding = 0;
                for at in 0..active.len() {
                    let was_in = if is_even_odd { winding & 1 != 0 } else { winding != 0 };
                    if was_in {
                        let (from, to) = (active[at - 1].1.clamp(0.0, width), active[at].1.clamp(0.0, width));
                        if to > from {
                            let (a, b) = (from as usize, (to as usize).min(self.width - 1));
                            (low, high) = (low.min(a), high.max(b));
                            if a == b {
                                row[a] += (to - from) / fine;
                            } else {
                                row[a] += (a as f32 + 1.0 - from) / fine;
                                row[a + 1..b].iter_mut().for_each(|dot| *dot += 1.0 / fine);
                                row[b] += (to - b as f32) / fine;
                            }
                        }
                    }
                    winding += active[at].3;
                }
                active.iter_mut().for_each(|side| side.1 += side.2);
            }
            for x in low..=high.min(self.width - 1) {
                let covered = core::mem::take(&mut row[x]);
                if covered > 0.002 {
                    paint(x, y as usize, covered.min(1.0));
                }
            }
            if active.is_empty() && next == sides.len() {
                return;
            }
        }
    }

    fn fill(&mut self, lines: &Lines, is_even_odd: bool, paint: &Paint, alpha: f32, clip: Option<&[u8]>) {
        let mut dots = core::mem::take(&mut self.dots);
        self.cover(lines, is_even_odd, |x, y, covered| {
            let at = y * self.width + x;
            let color = paint.at(x as f32 + 0.5, y as f32 + 0.5);
            let seen = clip.map_or(1.0, |clip| f32::from(clip[at]) / 255.0);
            let top = covered * alpha * seen * (color >> 24) as f32 / 255.0;
            let under = (dots[at] >> 24) as f32 / 255.0 * (1.0 - top);
            let whole = top + under;
            if whole < 0.002 {
                return;
            }
            let mix = |shift: u32| (((color >> shift & 255) as f32 * top + (dots[at] >> shift & 255) as f32 * under) / whole + 0.5) as u32;
            dots[at] = ((whole * 255.0 + 0.5) as u32) << 24 | mix(16) << 16 | mix(8) << 8 | mix(0);
        });
        self.dots = dots;
    }
}

/// O que se sabe a meio do desenho, e passa para o que está dentro.
#[derive(Clone)]
struct State {
    matrix: Matrix,
    pen: Pen,
    /// A cor a que o desenho chama `currentColor`.
    color: u32,
    alpha: f32,
    clip: Option<Rc<Vec<u8>>>,
    /// O tamanho do que se está a ver, para as medidas em percentagem.
    view: Point,
    /// Veio de um `<use>`: a cor é a de lá, e não a do sítio onde a forma está escrita.
    is_used: bool,
}

struct Artist<'a> {
    document: &'a Document,
    looks: &'a [Option<Rc<Look>>],
    ids: BTreeMap<&'a str, usize>,
    sheet: Sheet,
    left: u32,
}

/// O `viewBox` de um desenho: onde começa e o que mede.
fn view_box(document: &Document, node: usize) -> Option<[f32; 4]> {
    let element = &document.nodes[node];
    let list = numbers(element.attribute("viewbox").or(element.attribute("viewBox"))?);
    <[f32; 4]>::try_from(list).ok().filter(|[_, _, w, h]| *w > 0.0 && *h > 0.0)
}

/// Uma medida escrita num atributo.
fn measure(text: &str, whole: f32) -> Option<f32> {
    let mut rest = text;
    let value = number(&mut rest)?;
    Some(match rest.trim() {
        "%" => value / 100.0 * whole,
        "em" | "rem" => value * 16.0,
        "ex" | "ch" => value * 8.0,
        "pt" => value * 4.0 / 3.0,
        "pc" => value * 16.0,
        "in" => value * 96.0,
        "cm" => value * 96.0 / 2.54,
        "mm" => value * 96.0 / 25.4,
        _ => value,
    })
}

/// A forma de um desenho: a largura e a altura que ele diz ter, ou só a proporção.
pub fn natural(document: &Document, node: usize) -> (Option<f32>, Option<f32>, Option<f32>) {
    let element = &document.nodes[node];
    let side = |name: &str| element.attribute(name).filter(|text| !text.contains('%')).and_then(|text| measure(text, 0.0)).filter(|size| *size >= 0.0);
    let (w, h) = (side("width"), side("height"));
    let shape = view_box(document, node).map(|[_, _, w, h]| w / h);
    (w, h, shape.or_else(|| Some(w? / h.filter(|h| *h > 0.0)?)))
}

/// Encaixa um `viewBox` num retângulo com este tamanho.
fn fit(document: &Document, node: usize, (w, h): Point) -> (Matrix, Point) {
    let Some([x, y, wide, tall]) = view_box(document, node) else { return (Matrix::SAME, (w, h)) };
    let element = &document.nodes[node];
    let way = element.attribute("preserveaspectratio").or(element.attribute("preserveAspectRatio")).unwrap_or("").to_ascii_lowercase();
    let (mut sx, mut sy) = (w / wide, h / tall);
    if !way.contains("none") {
        let one = if way.contains("slice") { sx.max(sy) } else { sx.min(sy) };
        (sx, sy) = (one, one);
    }
    let part = |low: &str, high: &str| if way.contains(low) { 0.0 } else if way.contains(high) { 1.0 } else { 0.5 };
    let (dx, dy) = ((w - wide * sx) * part("xmin", "xmax"), (h - tall * sy) * part("ymin", "ymax"));
    (Matrix([sx, 0.0, 0.0, sy, dx - x * sx, dy - y * sy]), (wide, tall))
}

/// Pinta o desenho que está neste nó, com esta largura e altura.
pub fn draw(document: &Document, looks: &[Option<Rc<Look>>], node: usize, (width, height): (i32, i32)) -> Vec<u32> {
    let (width, height) = (width.max(1) as usize, height.max(1) as usize);
    let sheet = Sheet { width, height, dots: alloc::vec![0; width * height] };
    let mut artist = Artist { document, looks, ids: BTreeMap::new(), sheet, left: MAX_SHAPES };
    for node in 0..document.nodes.len() {
        if let Some(id) = document.nodes[node].attribute("id") {
            artist.ids.entry(id).or_insert(node);
        }
    }
    let (matrix, view) = fit(document, node, (width as f32, height as f32));
    let look = looks.get(node).and_then(Option::as_ref);
    let state = State {
        matrix,
        pen: look.map_or_else(Pen::default, |look| (*look.letters.pen).clone()),
        color: look.map_or(0xff00_0000, |look| look.letters.color),
        alpha: 1.0,
        clip: None,
        view,
        is_used: false,
    };
    for child in &document.nodes[node].children {
        artist.node(*child, &state, 0);
    }
    artist.sheet.dots
}

impl Artist<'_> {
    /// O nó de que fala um `#nome`.
    fn named(&self, link: &str) -> Option<usize> {
        self.ids.get(link.trim().trim_matches(['"', '\'']).strip_prefix('#')?).copied()
    }

    fn node(&mut self, node: usize, outer: &State, depth: usize) {
        let document = self.document;
        let element = &document.nodes[node];
        if element.name.is_empty() || element.name.starts_with('#') || depth > MAX_DEPTH || self.left == 0 {
            return;
        }
        self.left -= 1;
        let Some(look) = self.looks.get(node).and_then(Option::as_ref) else { return };
        if look.display == Display::None {
            return;
        }
        let mut state = outer.clone();
        state.pen = look.letters.pen.over(&outer.pen);
        state.alpha *= look.opacity;
        if !outer.is_used {
            state.color = look.letters.color;
        }
        if let Some(text) = element.attribute("transform") {
            state.matrix = state.matrix.with(Matrix::read(text));
        }
        if let Some(clip) = element.attribute("clip-path").and_then(|text| self.named(text.trim().strip_prefix("url(")?.strip_suffix(')')?)) {
            state.clip = Some(self.clip(clip, &state, depth));
        }
        let size = |name: &str, whole: f32| element.attribute(name).and_then(|text| measure(text, whole));
        let (wide, tall) = state.view;
        match &element.name[..] {
            "g" | "a" | "switch" => {
                for child in &element.children {
                    self.node(*child, &state, depth + 1);
                }
            }
            "svg" => {
                let (x, y) = (size("x", wide).unwrap_or(0.0), size("y", tall).unwrap_or(0.0));
                self.inner(node, (x, y), (size("width", wide).unwrap_or(wide), size("height", tall).unwrap_or(tall)), &state, depth);
            }
            "use" => {
                let link = element.attribute("href").or(element.attribute("xlink:href"));
                let Some(target) = link.and_then(|link| self.named(link)) else { return };
                let (x, y) = (size("x", wide).unwrap_or(0.0), size("y", tall).unwrap_or(0.0));
                state.is_used = true;
                if matches!(&document.nodes[target].name[..], "symbol" | "svg") {
                    let room = (size("width", wide).unwrap_or(wide), size("height", tall).unwrap_or(tall));
                    if let Some(look) = self.looks.get(target).and_then(Option::as_ref) {
                        state.pen = look.letters.pen.over(&state.pen);
                    }
                    self.inner(target, (x, y), room, &state, depth);
                } else {
                    state.matrix = state.matrix.with(Matrix([1.0, 0.0, 0.0, 1.0, x, y]));
                    self.node(target, &state, depth + 1);
                }
            }
            _ => {
                if let Some(lines) = self.shape(node, &state).filter(|_| look.letters.is_visible) {
                    self.paint(&lines, &state);
                }
            }
        }
    }

    /// Um desenho dentro do outro.
    fn inner(&mut self, node: usize, (x, y): Point, room: Point, outer: &State, depth: usize) {
        let (inside, view) = fit(self.document, node, room);
        let state = State { matrix: outer.matrix.with(Matrix([1.0, 0.0, 0.0, 1.0, x, y])).with(inside), view, ..outer.clone() };
        for child in &self.document.nodes[node].children {
            self.node(*child, &state, depth + 1);
        }
    }

    /// As linhas de uma forma, já no sítio.
    fn shape(&self, node: usize, state: &State) -> Option<Lines> {
        let element = &self.document.nodes[node];
        let (wide, tall) = state.view;
        let across = |name: &str| element.attribute(name).and_then(|text| measure(text, wide));
        let down = |name: &str| element.attribute(name).and_then(|text| measure(text, tall));
        let mut tracer = Tracer::new(state.matrix);
        match &element.name[..] {
            "path" => {
                tracer.follow(element.attribute("d")?);
            }
            "rect" => {
                let (x, y) = (across("x").unwrap_or(0.0), down("y").unwrap_or(0.0));
                let (w, h) = (across("width").filter(|w| *w > 0.0)?, down("height").filter(|h| *h > 0.0)?);
                let (rx, ry) = (across("rx").or(down("ry")).unwrap_or(0.0).clamp(0.0, w / 2.0), down("ry").or(across("rx")).unwrap_or(0.0).clamp(0.0, h / 2.0));
                tracer.go((x + rx, y));
                for (line, corner) in [((x + w - rx, y), (x + w, y + ry)), ((x + w, y + h - ry), (x + w - rx, y + h)), ((x + rx, y + h), (x, y + h - ry)), ((x, y + ry), (x + rx, y))] {
                    tracer.line(line);
                    if rx > 0.0 && ry > 0.0 {
                        tracer.arc((rx, ry), 0.0, false, true, corner);
                    }
                }
                tracer.close();
            }
            "circle" => {
                let radius = across("r").filter(|r| *r > 0.0)?;
                tracer.ellipse((across("cx").unwrap_or(0.0), down("cy").unwrap_or(0.0)), (radius, radius));
            }
            "ellipse" => {
                let (rx, ry) = (across("rx").or(down("ry"))?, down("ry").or(across("rx"))?);
                tracer.ellipse((across("cx").unwrap_or(0.0), down("cy").unwrap_or(0.0)), (rx, ry));
            }
            "line" => {
                tracer.go((across("x1").unwrap_or(0.0), down("y1").unwrap_or(0.0)));
                tracer.line((across("x2").unwrap_or(0.0), down("y2").unwrap_or(0.0)));
            }
            name @ ("polyline" | "polygon") => {
                let points = numbers(element.attribute("points")?);
                for (at, pair) in points.chunks_exact(2).enumerate() {
                    if at == 0 { tracer.go((pair[0], pair[1])) } else { tracer.line((pair[0], pair[1])) }
                }
                if name == "polygon" {
                    tracer.close();
                }
            }
            _ => return None,
        }
        Some(tracer.lines)
    }

    fn paint(&mut self, lines: &Lines, state: &State) {
        let pen = &state.pen;
        let fill = pen.fill.clone().unwrap_or(Ink::Color(0xff00_0000));
        if let Some(paint) = self.ink(&fill, lines, state) {
            self.sheet.fill(lines, pen.is_even_odd.unwrap_or(false), &paint, state.alpha * pen.fill_alpha.unwrap_or(1.0), state.clip.as_ref().map(|clip| &clip[..]));
        }
        let Some(paint) = pen.stroke.as_ref().and_then(|ink| self.ink(ink, lines, state)) else { return };
        let scale = state.matrix.scale();
        let width = pen.width.unwrap_or(1.0) * scale;
        if width <= 0.0 {
            return;
        }
        // Um traço muito fino não fica mais fino do que isto: fica mais claro.
        let faint = width.min(0.6) / 0.6;
        let dashes: Vec<f32> = pen.dashes.iter().flat_map(|dashes| dashes.iter()).map(|dash| dash * scale).collect();
        let stroke = if dashes.is_empty() { lines.stroked(width.max(0.6), pen) } else { lines.dashed(&dashes, pen.dash_start.unwrap_or(0.0) * scale).stroked(width.max(0.6), pen) };
        self.sheet.fill(&stroke, false, &paint, state.alpha * faint * pen.stroke_alpha.unwrap_or(1.0), state.clip.as_ref().map(|clip| &clip[..]));
    }

    /// A parte do que se pinta que se vê, com o que já se via antes.
    fn clip(&mut self, node: usize, state: &State, depth: usize) -> Rc<Vec<u8>> {
        let mut seen = alloc::vec![0u8; self.sheet.dots.len()];
        let element = &self.document.nodes[node];
        let mut matrix = state.matrix;
        if let Some(text) = element.attribute("transform") {
            matrix = matrix.with(Matrix::read(text));
        }
        for child in &element.children {
            let mut own = State { matrix, clip: None, ..state.clone() };
            let mut target = *child;
            if self.document.nodes[target].name == "use" && depth < MAX_DEPTH {
                let link = self.document.nodes[target].attribute("href").or(self.document.nodes[target].attribute("xlink:href"));
                target = link.and_then(|link| self.named(link)).unwrap_or(target);
            }
            if let Some(text) = self.document.nodes[target].attribute("transform") {
                own.matrix = own.matrix.with(Matrix::read(text));
            }
            let Some(lines) = self.shape(target, &own) else { continue };
            let is_even_odd = self.document.nodes[target].attribute("clip-rule") == Some("evenodd");
            let width = self.sheet.width;
            self.sheet.cover(&lines, is_even_odd, |x, y, covered| {
                let dot = &mut seen[y * width + x];
                *dot = (*dot).max((covered * 255.0 + 0.5) as u8);
            });
        }
        if let Some(old) = &state.clip {
            seen.iter_mut().zip(old.iter()).for_each(|(dot, old)| *dot = (u32::from(*dot) * u32::from(*old) / 255) as u8);
        }
        Rc::new(seen)
    }

    /// Com que cor se pinta: uma só, ou a mudança que está noutro sítio do desenho.
    fn ink(&self, ink: &Ink, lines: &Lines, state: &State) -> Option<Paint> {
        let (name, other) = match ink {
            Ink::None => return None,
            Ink::Color(color) => return (color >> 24 != 0).then_some(Paint::Plain(*color)),
            Ink::Current => return Some(Paint::Plain(state.color)),
            Ink::Link(name, other) => (name, other),
        };
        let Some(node) = self.named(name) else { return other.map(Paint::Plain) };
        // Uma pode ir buscar a outra o que não diz.
        let mut chain = Vec::from([node]);
        while let Some(next) = chain.last().and_then(|node| {
            let element = &self.document.nodes[*node];
            self.named(element.attribute("href").or(element.attribute("xlink:href"))?)
        }) {
            if chain.contains(&next) {
                break;
            }
            chain.push(next);
        }
        let find = |names: [&str; 2]| chain.iter().find_map(|node| names.iter().find_map(|name| self.document.nodes[*node].attribute(name)));
        let is_round = match &self.document.nodes[node].name[..] {
            "lineargradient" | "linearGradient" => false,
            "radialgradient" | "radialGradient" => true,
            _ => return other.map(Paint::Plain),
        };
        let mut stops: Vec<(f32, u32)> = Vec::new();
        for node in &chain {
            for child in self.document.nodes[*node].children.iter().filter(|child| self.document.nodes[**child].name == "stop") {
                let at = self.document.nodes[*child].attribute("offset").and_then(|text| measure(text, 1.0)).unwrap_or(0.0).clamp(0.0, 1.0);
                let look = self.looks.get(*child).and_then(Option::as_ref);
                let pen = look.map_or_else(Pen::default, |look| (*look.letters.pen).clone());
                let color = match pen.stop {
                    Some(Ink::Color(color)) => color,
                    Some(Ink::Current) => look.map_or(state.color, |look| look.letters.color),
                    _ => 0xff00_0000,
                };
                let color = super::css::values::fade(color, pen.stop_alpha.unwrap_or(1.0));
                let least = stops.last().map_or(0.0, |(at, _)| *at);
                stops.push((at.max(least), color));
            }
            if !stops.is_empty() {
                break;
            }
        }
        if stops.is_empty() {
            return None;
        }
        // As medidas contam-se na caixa da forma, ou no desenho.
        let is_own = find(["gradientunits", "gradientUnits"]).is_some_and(|units| units.eq_ignore_ascii_case("userSpaceOnUse"));
        let (wide, tall) = if is_own { state.view } else { (1.0, 1.0) };
        let get = |name: &'static str, whole: f32, usual: f32| find([name, name]).and_then(|text| measure(text, whole)).unwrap_or(usual * whole);
        let mut matrix = state.matrix;
        if !is_own {
            let back = state.matrix.undone()?;
            let bounds = Lines(lines.0.iter().map(|(points, is_closed)| (points.iter().map(|point| back.at(*point)).collect(), *is_closed)).collect()).bounds();
            let (low, high) = bounds.filter(|(low, high)| high.0 - low.0 > 1e-4 && high.1 - low.1 > 1e-4)?;
            matrix = matrix.with(Matrix([high.0 - low.0, 0.0, 0.0, high.1 - low.1, low.0, low.1]));
        }
        if let Some(text) = find(["gradienttransform", "gradientTransform"]) {
            matrix = matrix.with(Matrix::read(text));
        }
        let own = if is_round {
            let radius = get("r", (wide + tall) / 2.0, 0.5);
            Matrix([radius, 0.0, 0.0, radius, get("cx", wide, 0.5), get("cy", tall, 0.5)])
        } else {
            let (from, to) = ((get("x1", wide, 0.0), get("y1", tall, 0.0)), (get("x2", wide, 1.0), get("y2", tall, 0.0)));
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            Matrix([dx, dy, -dy, dx, from.0, from.1])
        };
        match matrix.with(own).undone() {
            Some(back) => Some(Paint::Fade { back, is_round, stops }),
            None => stops.last().map(|(_, color)| Paint::Plain(*color)),
        }
    }
}

/// Tudo o que faz um desenho ser o que é, numa soma: se não mudar, não é preciso pintá-lo outra vez.
pub fn sum(document: &Document, looks: &[Option<Rc<Look>>], node: usize) -> u64 {
    let mut sum = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |bytes: &[u8]| bytes.iter().for_each(|byte| sum = (sum ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3));
    for node in document.inside(node) {
        let element = &document.nodes[node];
        add(element.name.as_bytes());
        for (name, value) in &element.attributes {
            add(name.as_bytes());
            add(value.as_bytes());
        }
        if let Some(look) = looks.get(node).and_then(Option::as_ref) {
            add(alloc::format!("{:?}{}{}{:?}", look.letters.pen, look.letters.color, look.opacity, look.display).as_bytes());
        }
    }
    sum
}

/// Um desenho que está num ficheiro só dele.
pub struct Drawing {
    document: Document,
    root: usize,
    looks: Vec<Option<Rc<Look>>>,
}

impl Drawing {
    /// Nada se isto não for um desenho.
    pub fn read(data: &[u8]) -> Option<Self> {
        let text = String::from_utf8_lossy(data);
        let start = text.find("<svg")?;
        // Antes dele só pode haver o que os ficheiros XML costumam trazer.
        if !text[..start].trim_start_matches('\u{feff}').trim_start().is_empty() && !text[..start].trim_start_matches('\u{feff}').trim_start().starts_with('<') || text[..start].to_ascii_lowercase().contains("<html") {
            return None;
        }
        let document = Document::parse(&text[start..].replace("<![CDATA[", "").replace("]]>", ""));
        let root = document.find("svg")?;
        let looks = Styles::default().looks(&document, Now::default(), View { width: 800, height: 600, size: 16 }).own;
        Some(Drawing { document, root, looks })
    }

    /// O tamanho dele, se nada disser outro.
    pub fn size(&self) -> (i32, i32) {
        let (w, h, shape) = natural(&self.document, self.root);
        let shape = shape.unwrap_or(2.0);
        let (w, h) = match (w, h) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w / shape),
            (None, Some(h)) => (h * shape, h),
            // Só se sabe a forma: o maior que cabe onde costumam caber.
            (None, None) if shape > 2.0 => (300.0, 300.0 / shape),
            (None, None) => (150.0 * shape, 150.0),
        };
        ((w + 0.5) as i32, (h + 0.5) as i32)
    }

    pub fn draw(&self, size: (i32, i32)) -> Vec<u32> {
        draw(&self.document, &self.looks, self.root, size)
    }
}
