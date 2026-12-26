//! Formas feitas de traços: segue linhas e curvas, engrossa-as, parte-as em tracinhos e enche-as
//! de cor. Servem os desenhos que vêm escritos (`svg`) e os que os programas fazem (`easel`).

use alloc::vec::Vec;

use super::maths::{atan2, cos, floor32, sin, sqrt32};

/// Em quantas linhas mais finas se parte cada uma, para as pontas ficarem lisas.
const FINE: usize = 4;
pub const TURN: f64 = core::f64::consts::TAU;

pub type Point = (f32, f32);

/// Leva um ponto do desenho para outro sítio: `x = a·x + c·y + e`, `y = b·x + d·y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix(pub [f32; 6]);

impl Matrix {
    pub const SAME: Self = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn at(&self, (x, y): Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// Primeiro `inner`, depois esta.
    pub fn with(&self, inner: Matrix) -> Matrix {
        let [a, b, c, d, _, _] = self.0;
        let [ia, ib, ic, id, ie, jf] = inner.0;
        let (e, f) = self.at((ie, jf));
        Matrix([a * ia + c * ib, b * ia + d * ib, a * ic + c * id, b * ic + d * id, e, f])
    }

    pub fn area(&self) -> f32 {
        let [a, b, c, d, _, _] = self.0;
        a * d - b * c
    }

    /// Quanto cresce um traço.
    pub fn scale(&self) -> f32 {
        sqrt32(self.area().abs())
    }

    pub fn undone(&self) -> Option<Matrix> {
        let [a, b, c, d, e, f] = self.0;
        let area = self.area();
        (area.abs() > 1e-9).then(|| Matrix([d / area, -b / area, -c / area, a / area, (c * f - d * e) / area, (b * e - a * f) / area]))
    }

    /// `translate(10 20) rotate(45)`.
    pub fn read(text: &str) -> Matrix {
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
pub fn number(text: &mut &str) -> Option<f32> {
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

pub fn numbers(text: &str) -> Vec<f32> {
    let mut rest = text;
    core::iter::from_fn(|| number(&mut rest)).collect()
}

/// O ponto de uma elipse que está neste ângulo.
pub fn around(center: Point, (rx, ry): Point, (sin_t, cos_t): Point, angle: f64) -> Point {
    let (x, y) = (rx * cos(angle) as f32, ry * sin(angle) as f32);
    (center.0 + cos_t * x - sin_t * y, center.1 + sin_t * x + cos_t * y)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cap {
    Flat,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Join {
    Miter,
    Round,
    Bevel,
}

/// Como acabam e se juntam os bocados de um traço.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nib {
    pub cap: Cap,
    pub join: Join,
    pub miter: f32,
}

impl Default for Nib {
    fn default() -> Self {
        Nib { cap: Cap::Flat, join: Join::Miter, miter: 4.0 }
    }
}

/// Linhas partidas em bocados direitos. Cada uma diz se volta ao princípio.
#[derive(Default)]
pub struct Lines(pub Vec<(Vec<Point>, bool)>);

/// Desenha uma forma já no tamanho final.
pub struct Tracer {
    pub matrix: Matrix,
    pub lines: Lines,
    /// Onde vai, e onde começou esta linha, nas medidas do desenho.
    pub at: Point,
    pub start: Point,
    /// Para quem quer as curvas inteiras em vez das linhas: os passos vêm para aqui.
    pub steps: Option<Vec<Step>>,
}

/// Um passo de um desenho, com os pontos já no sítio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Go(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Close,
}

impl Tracer {
    pub fn new(matrix: Matrix) -> Self {
        Tracer { matrix, lines: Lines::default(), at: (0.0, 0.0), start: (0.0, 0.0), steps: None }
    }

    pub fn go(&mut self, to: Point) {
        (self.at, self.start) = (to, to);
        let to = self.matrix.at(to);
        match &mut self.steps {
            Some(steps) => steps.push(Step::Go(to)),
            None => self.lines.0.push((Vec::from([to]), false)),
        }
    }

    pub fn line(&mut self, to: Point) {
        if let Some(steps) = &mut self.steps {
            steps.push(Step::Line(self.matrix.at(to)));
            self.at = to;
            return;
        }
        if self.lines.0.last().is_none_or(|(_, is_closed)| *is_closed) {
            self.go(self.at);
        }
        if let Some((points, _)) = self.lines.0.last_mut() {
            points.push(self.matrix.at(to));
        }
        self.at = to;
    }

    pub fn close(&mut self) {
        if let Some(steps) = &mut self.steps {
            steps.push(Step::Close);
        }
        if let Some((_, is_closed)) = self.lines.0.last_mut() {
            *is_closed = true;
        }
        self.at = self.start;
    }

    /// Uma curva, em tantos bocados quantos forem precisos para não se notar.
    pub fn curve(&mut self, a: Point, b: Point, to: Point) {
        if let Some(steps) = &mut self.steps {
            let [a, b, end] = [a, b, to].map(|point| self.matrix.at(point));
            steps.push(Step::Curve(a, b, end));
            self.at = to;
            return;
        }
        let from = self.at;
        let far = |p: Point, q: Point| {
            let (p, q) = (self.matrix.at(p), self.matrix.at(q));
            sqrt32((p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1))
        };
        let long = far(from, a) + far(a, b) + far(b, to);
        let count = ((sqrt32(long) * 2.5) as i32).min(198) + 2;
        for step in 1..=count {
            let t = step as f32 / count as f32;
            let s = 1.0 - t;
            let (p, q, r, u) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
            self.line((p * from.0 + q * a.0 + r * b.0 + u * to.0, p * from.1 + q * a.1 + r * b.1 + u * to.1));
        }
        self.at = to;
    }

    pub fn bend(&mut self, a: Point, to: Point) {
        let from = self.at;
        let near = |end: Point| (end.0 + (a.0 - end.0) * 2.0 / 3.0, end.1 + (a.1 - end.1) * 2.0 / 3.0);
        self.curve(near(from), near(to), to);
    }

    /// Um bocado de uma elipse: os raios, quanto está rodada, se é o caminho comprido e para
    /// que lado anda.
    pub fn arc(&mut self, (rx, ry): Point, turned: f32, is_long: bool, is_forward: bool, to: Point) {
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
        self.sweep(center, (rx, ry), (sin_t, cos_t), first, sweep);
        self.line(to);
    }

    /// Anda à volta de uma elipse, de onde está até quase ao fim: os raios, o seno e o cosseno
    /// de quanto ela está rodada, o ângulo onde começa e quanto anda.
    pub fn sweep(&mut self, center: Point, (rx, ry): Point, (sin_t, cos_t): Point, first: f64, sweep: f64) {
        let long = rx.max(ry) * self.matrix.scale() * sweep.abs() as f32;
        // Assim nenhum bocado se afasta da curva mais do que um vigésimo de ponto.
        let count = ((sqrt32(long * sweep.abs() as f32) * 1.5) as i32).min(596) + 4;
        for step in 1..count {
            self.line(around(center, (rx, ry), (sin_t, cos_t), first + sweep * f64::from(step) / f64::from(count)));
        }
    }

    pub fn ellipse(&mut self, (cx, cy): Point, (rx, ry): Point) {
        self.go((cx + rx, cy));
        self.arc((rx, ry), 0.0, false, true, (cx - rx, cy));
        self.arc((rx, ry), 0.0, false, true, (cx + rx, cy));
        self.close();
    }

    /// Segue um `d="M0 0 L10 10"`. Para no primeiro erro, com o que já tinha.
    pub fn follow(&mut self, text: &str) -> Option<()> {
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
    pub fn bounds(&self) -> Option<(Point, Point)> {
        let points = self.0.iter().flat_map(|(points, _)| points);
        points.fold(None, |bounds: Option<(Point, Point)>, point| {
            let (low, high) = bounds.unwrap_or((*point, *point));
            Some(((low.0.min(point.0), low.1.min(point.1)), (high.0.max(point.0), high.1.max(point.1))))
        })
    }

    /// A parte pintada de um traço: um retângulo por bocado, e o que os liga.
    pub fn stroked(&self, width: f32, nib: &Nib) -> Lines {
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
            let count = ((sqrt32(half) * 9.0) as i32).clamp(8, 90);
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
                match (points.first(), nib.cap) {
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
                if nib.cap == Cap::Square && !is_closed {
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
                    if nib.cap == Cap::Round {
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
                if nib.join == Join::Round {
                    piece(disc((x, y)));
                    continue;
                }
                // O bico fica do lado de fora da curva.
                let side = if turn > 0.0 { 1.0 } else { -1.0 };
                let (p, q) = ((x + a.1 * side, y - a.0 * side), (x + b.1 * side, y - b.0 * side));
                let mut corner = Vec::from([(x, y), p]);
                // Até onde vai o bico, em meios traços: se for longe de mais, corta-se.
                let reach = sqrt32(2.0 / (1.0 + along).max(1e-4));
                if nib.join != Join::Bevel && reach <= nib.miter {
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
    pub fn dashed(&self, pattern: &[f32], start: f32) -> Lines {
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
            // Um traço sem comprimento logo no início também conta: com pontas redondas é um ponto.
            while left > 0.0 && left >= pattern[at % pattern.len()] {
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
pub enum Paint<'a> {
    Plain(u32),
    /// De que ponto se fala, em medidas da mudança de cor; se é em roda; e as cores.
    Fade { back: Matrix, is_round: bool, stops: Vec<(f32, u32)> },
    /// De um círculo para outro: o centro e o raio de cada um.
    Rings { back: Matrix, from: (f32, f32, f32), to: (f32, f32, f32), stops: Vec<(f32, u32)> },
    /// À volta do canto, como os ponteiros de um relógio.
    Around { back: Matrix, stops: Vec<(f32, u32)> },
    Tile(Tile<'a>),
}

/// Uma imagem por cima do que se pinta.
pub struct Tile<'a> {
    /// De que ponto da imagem se fala.
    pub back: Matrix,
    pub width: i32,
    pub dots: &'a [u32],
    /// O bocado da imagem que se usa: o canto e o tamanho.
    pub part: (i32, i32, i32, i32),
    /// Fora do bocado: repete-se (para o lado, para baixo), ou nada.
    pub repeats: (bool, bool),
    /// Fora do bocado, vale o ponto da beira.
    pub is_stretched: bool,
    pub is_smooth: bool,
}

/// A cor que está em `t`, de 0 a 1, entre duas das que são dadas.
fn shade(stops: &[(f32, u32)], t: f32) -> u32 {
    let last = stops.last().map_or(0, |stop| stop.1);
    match stops.iter().position(|(at, _)| *at >= t) {
        None => last,
        Some(0) => stops[0].1,
        Some(after) => {
            let ((from, a), (to, b)) = (stops[after - 1], stops[after]);
            let part = ((t - from) / (to - from).max(1e-6)).clamp(0.0, 1.0);
            let blend = |shift: u32| ((a >> shift & 255) as f32 + ((b >> shift & 255) as f32 - (a >> shift & 255) as f32) * part + 0.5) as u32;
            blend(24) << 24 | blend(16) << 16 | blend(8) << 8 | blend(0)
        }
    }
}

impl Tile<'_> {
    fn dot(&self, mut x: i32, mut y: i32) -> u32 {
        let (left, top, w, h) = self.part;
        if self.is_stretched {
            (x, y) = (x.clamp(0, w - 1), y.clamp(0, h - 1));
        } else {
            x = if self.repeats.0 { x.rem_euclid(w) } else { x };
            y = if self.repeats.1 { y.rem_euclid(h) } else { y };
            if x < 0 || y < 0 || x >= w || y >= h {
                return 0;
            }
        }
        self.dots[((top + y) * self.width + left + x) as usize]
    }

    fn at(&self, x: f32, y: f32) -> u32 {
        let (x, y) = self.back.at((x, y));
        if !self.is_smooth {
            // Mesmo em cima de uma linha, as contas podem cair para o lado errado por um triz.
            return self.dot(floor32(x + 1e-4) as i32, floor32(y + 1e-4) as i32);
        }
        let (x, y) = (x - 0.5, y - 0.5);
        let (left, top) = (floor32(x + 1e-3), floor32(y + 1e-3));
        let (part_x, part_y) = (((x - left) * 256.0) as u32 & 0x1ff, ((y - top) * 256.0) as u32 & 0x1ff);
        let (left, top) = (left as i32, top as i32);
        if part_x == 0 && part_y == 0 {
            return self.dot(left, top);
        }
        // A média dos quatro à volta. Os que mal se veem contam pouco para a cor.
        let (part_x, part_y) = (part_x.min(256), part_y.min(256));
        let (mut sum, mut all) = ([0u32; 3], 0);
        for (dot, weight) in [
            (self.dot(left, top), (256 - part_x) * (256 - part_y)),
            (self.dot(left + 1, top), part_x * (256 - part_y)),
            (self.dot(left, top + 1), (256 - part_x) * part_y),
            (self.dot(left + 1, top + 1), part_x * part_y),
        ] {
            let weight = (weight >> 4) * (dot >> 24);
            all += weight;
            sum.iter_mut().zip([16, 8, 0]).for_each(|(sum, shift)| *sum += (dot >> shift & 255) * (weight >> 4));
        }
        let whole = (all >> 4).max(1);
        let color = sum.iter().fold(0, |color, sum| color << 8 | ((sum + whole / 2) / whole).min(255));
        ((all + (1 << 11)) >> 12) << 24 | color
    }
}

impl Paint<'_> {
    pub fn at(&self, x: f32, y: f32) -> u32 {
        match self {
            Paint::Plain(color) => *color,
            Paint::Fade { back, is_round, stops } => {
                let (x, y) = back.at((x, y));
                shade(stops, if *is_round { sqrt32(x * x + y * y) } else { x })
            }
            Paint::Rings { back, from, to, stops } => {
                let (x, y) = back.at((x, y));
                let (dx, dy, dr) = (to.0 - from.0, to.1 - from.1, to.2 - from.2);
                let (px, py) = (x - from.0, y - from.1);
                let (a, b, c) = (dx * dx + dy * dy - dr * dr, px * dx + py * dy + from.2 * dr, px * px + py * py - from.2 * from.2);
                // O maior círculo que passa por aqui, se houver algum.
                let is_real = |t: &f32| t.is_finite() && from.2 + t * dr >= 0.0;
                let found = if a.abs() < 1e-6 {
                    Some(c / (2.0 * b)).filter(is_real)
                } else {
                    let inside = b * b - a * c;
                    let root = sqrt32(inside.max(0.0));
                    let (p, q) = ((b + root) / a, (b - root) / a);
                    if inside < 0.0 { None } else { Some(p.max(q)).filter(is_real).or(Some(p.min(q)).filter(is_real)) }
                };
                found.map_or(0, |t| shade(stops, t))
            }
            Paint::Around { back, stops } => {
                let (x, y) = back.at((x, y));
                let turn = atan2(f64::from(y), f64::from(x)) / TURN;
                shade(stops, (if turn < 0.0 { turn + 1.0 } else { turn }) as f32)
            }
            Paint::Tile(tile) => tile.at(x, y),
        }
    }
}

/// A folha onde se pinta, com 0xAARRGGBB em cada ponto.
pub struct Sheet {
    pub width: usize,
    pub height: usize,
    pub dots: Vec<u32>,
}

impl Sheet {
    /// Diz a `paint` quanto se tapa de cada ponto dentro destas linhas, de 0 a 1.
    pub fn cover(&self, lines: &Lines, is_even_odd: bool, paint: impl FnMut(usize, usize, f32)) {
        self.cover_finely(lines, is_even_odd, FINE, paint);
    }

    /// O mesmo, com cada linha partida em tantas como `count`.
    pub fn cover_finely(&self, lines: &Lines, is_even_odd: bool, count: usize, mut paint: impl FnMut(usize, usize, f32)) {
        let fine = count as f32;
        // Cada lado, de cima para baixo: onde começa e acaba, em linhas finas, e onde está.
        let mut sides: Vec<(i32, i32, f32, f32, i32)> = Vec::new();
        let last = (self.height * count) as i32;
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
        let Some(first) = sides.first().map(|side| side.0 / count as i32) else { return };
        let mut next = 0;
        let mut active: Vec<(i32, f32, f32, i32)> = Vec::new();
        let mut row = alloc::vec![0.0f32; self.width + 1];
        let width = self.width as f32;
        for y in first..self.height as i32 {
            let (mut low, mut high) = (self.width, 0);
            for line in y * count as i32..(y + 1) * count as i32 {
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

    pub fn fill(&mut self, lines: &Lines, is_even_odd: bool, paint: &Paint, alpha: f32, clip: Option<&[u8]>) {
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
