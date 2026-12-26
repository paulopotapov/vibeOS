//! O cavalete: a folha de um `<canvas>`, onde os programas de uma página pintam o que quiserem,
//! e o pincel com que o fazem. Quem o liga ao JavaScript é o `brush`.
//!
//! Tudo o que se pinta passa pelo mesmo caminho: primeiro vê-se quanto de cada ponto fica
//! tapado (`Mask`), depois põe-se a cor por cima, com a sombra por baixo se a houver.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use super::css::look::{Cap, Join, Pen};
use super::css::values;
use super::faces::{Hand, Set};
use super::font::{self, Glyph};
use super::maths::{atan2, cos, floor32, sin, sqrt32};
use super::shapes::{around, Lines, Matrix, Paint, Point, Sheet, Tile, Tracer, TURN};

/// Quantos pontos pode ter uma destas folhas.
pub const MAX_DOTS: usize = 4 << 20;
/// Quantas letras se guardam já pintadas.
const MAX_GLYPHS: usize = 400;
/// Quantas vezes se pode guardar o pincel sem o tornar a pegar.
const MAX_SAVED: usize = 1_000;

/// Um passo de uma linha, nas medidas de quem desenha.
#[derive(Clone)]
pub enum Step {
    Go(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Bend(Point, Point),
    /// O centro, os raios, quanto está rodada, onde começa, onde acaba e se anda para trás.
    Round(Point, Point, f32, f32, f32, bool),
    /// Um canto redondo: por onde passaria, para onde vai a seguir, e o raio.
    Corner(Point, Point, f32),
    Box(Point, Point),
    /// O canto, o tamanho e os raios dos quatro cantos.
    Soft(Point, Point, [f32; 4]),
    Close,
    /// Um desenho escrito, como nos SVG.
    Follow(String),
    Path(Vec<Step>, Matrix),
}

pub type Path = Rc<RefCell<Vec<Step>>>;

/// Segue um destes passos.
pub fn walk(tracer: &mut Tracer, step: &Step) {
    // Sem ter pousado o pincel, o primeiro ponto é onde ele pousa.
    let start = |tracer: &mut Tracer, at: Point| {
        if tracer.lines.0.is_empty() {
            tracer.go(at);
        }
    };
    match *step {
        Step::Go(to) => tracer.go(to),
        Step::Line(to) if tracer.lines.0.is_empty() => tracer.go(to),
        Step::Line(to) => tracer.line(to),
        Step::Curve(a, b, to) => {
            start(tracer, a);
            tracer.curve(a, b, to);
        }
        Step::Bend(a, to) => {
            start(tracer, a);
            tracer.bend(a, to);
        }
        Step::Round(center, radius, turned, from, to, is_back) => {
            let (from, to) = (f64::from(from), f64::from(to));
            let long = if is_back { from - to } else { to - from };
            // Mais do que uma volta é uma volta.
            let long = if long >= TURN - 1e-6 { TURN } else { long - super::maths::floor(long / TURN) * TURN };
            let sweep = if is_back { -long } else { long };
            let turned = (sin(f64::from(turned)) as f32, cos(f64::from(turned)) as f32);
            let first = around(center, radius, turned, from);
            if tracer.lines.0.is_empty() { tracer.go(first) } else { tracer.line(first) }
            tracer.sweep(center, radius, turned, from, sweep);
            tracer.line(around(center, radius, turned, from + sweep));
        }
        Step::Corner(a, b, radius) => {
            start(tracer, a);
            let from = tracer.at;
            let way = |to: Point| {
                let (dx, dy) = (to.0 - a.0, to.1 - a.1);
                let long = sqrt32(dx * dx + dy * dy);
                (long > 1e-6).then(|| (dx / long, dy / long))
            };
            let (Some(back), Some(on)) = (way(from), way(b)) else { return tracer.line(a) };
            let (along, across) = (back.0 * on.0 + back.1 * on.1, back.0 * on.1 - back.1 * on.0);
            if across.abs() < 1e-5 || radius <= 0.0 {
                return tracer.line(a);
            }
            // A que distância do canto é que o círculo toca nas duas linhas.
            let reach = radius * (1.0 + along) / across.abs();
            let far = radius * sqrt32(2.0 / (1.0 - along));
            let middle = (back.0 + on.0, back.1 + on.1);
            let long = sqrt32(middle.0 * middle.0 + middle.1 * middle.1).max(1e-6);
            let center = (a.0 + middle.0 / long * far, a.1 + middle.1 / long * far);
            let (first, last) = ((a.0 + back.0 * reach, a.1 + back.1 * reach), (a.0 + on.0 * reach, a.1 + on.1 * reach));
            let angle = |at: Point| atan2(f64::from(at.1 - center.1), f64::from(at.0 - center.0));
            let mut sweep = angle(last) - angle(first);
            if sweep > TURN / 2.0 {
                sweep -= TURN;
            } else if sweep < -TURN / 2.0 {
                sweep += TURN;
            }
            tracer.line(first);
            tracer.sweep(center, (radius, radius), (0.0, 1.0), angle(first), sweep);
            tracer.line(last);
        }
        Step::Box((x, y), (w, h)) => {
            tracer.go((x, y));
            [(x + w, y), (x + w, y + h), (x, y + h)].into_iter().for_each(|to| tracer.line(to));
            tracer.close();
            tracer.go((x, y));
        }
        Step::Soft((x, y), (w, h), radii) => {
            // De pernas para o ar, os cantos trocam com ela.
            let (x, w, radii) = if w < 0.0 { (x + w, -w, [radii[1], radii[0], radii[3], radii[2]]) } else { (x, w, radii) };
            let (y, h, radii) = if h < 0.0 { (y + h, -h, [radii[3], radii[2], radii[1], radii[0]]) } else { (y, h, radii) };
            let fits = |a: f32, b: f32, side: f32| if a + b > side { side / (a + b) } else { 1.0 };
            let [a, b, c, d] = radii;
            let shrink = fits(a, b, w).min(fits(c, d, w)).min(fits(b, c, h)).min(fits(d, a, h));
            let [a, b, c, d] = radii.map(|radius| radius * shrink);
            let quarter = |tracer: &mut Tracer, center: Point, radius: f32, from: f64, to: Point| {
                if radius > 0.0 {
                    tracer.sweep(center, (radius, radius), (0.0, 1.0), from * TURN, TURN / 4.0);
                    tracer.line(to);
                }
            };
            tracer.go((x + a, y));
            tracer.line((x + w - b, y));
            quarter(tracer, (x + w - b, y + b), b, 0.75, (x + w, y + b));
            tracer.line((x + w, y + h - c));
            quarter(tracer, (x + w - c, y + h - c), c, 0.0, (x + w - c, y + h));
            tracer.line((x + d, y + h));
            quarter(tracer, (x + d, y + h - d), d, 0.25, (x, y + h - d));
            tracer.line((x, y + a));
            quarter(tracer, (x + a, y + a), a, 0.5, (x + a, y));
            tracer.close();
            tracer.go((x, y));
        }
        Step::Close => tracer.close(),
        Step::Follow(ref text) => {
            tracer.follow(text);
        }
        Step::Path(ref steps, matrix) => {
            let outer = tracer.matrix;
            let mut inner = Tracer::new(outer.with(matrix));
            steps.iter().for_each(|step| walk(&mut inner, step));
            tracer.lines.0.append(&mut inner.lines.0);
            // Continua de onde o outro acabou.
            if let Some(back) = matrix.undone().and(Some(matrix)) {
                (tracer.at, tracer.start) = (back.at(inner.at), back.at(inner.start));
            }
        }
    }
}

/// Uma mudança de cor feita por um programa.
pub enum Way {
    Line(Point, Point),
    Rings((f32, f32, f32), (f32, f32, f32)),
    Around(f32, Point),
}

pub struct Fade {
    pub way: Way,
    pub stops: Vec<(f32, u32)>,
}

impl Fade {
    pub fn add(&mut self, at: f32, color: u32) {
        let place = self.stops.iter().position(|stop| stop.0 > at).unwrap_or(self.stops.len());
        self.stops.insert(place, (at, color));
    }
}

/// Uma imagem que se repete.
pub struct Pattern {
    pub width: usize,
    pub height: usize,
    pub dots: Vec<u32>,
    pub repeats: (bool, bool),
    pub matrix: Matrix,
}

#[derive(Clone)]
pub enum Color {
    Plain(u32),
    Fade(Rc<RefCell<Fade>>),
    Pattern(Rc<RefCell<Pattern>>),
}

/// Como é que a cor nova se junta à que já lá está.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Over,
    In,
    Out,
    Atop,
    UnderOver,
    UnderIn,
    UnderOut,
    UnderAtop,
    Add,
    Copy,
    Xor,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Dodge,
    Burn,
    Hard,
    Soft,
    Difference,
    Exclusion,
}

pub const MODES: [(&str, Mode); 22] = [
    ("source-over", Mode::Over),
    ("source-in", Mode::In),
    ("source-out", Mode::Out),
    ("source-atop", Mode::Atop),
    ("destination-over", Mode::UnderOver),
    ("destination-in", Mode::UnderIn),
    ("destination-out", Mode::UnderOut),
    ("destination-atop", Mode::UnderAtop),
    ("lighter", Mode::Add),
    ("copy", Mode::Copy),
    ("xor", Mode::Xor),
    ("multiply", Mode::Multiply),
    ("screen", Mode::Screen),
    ("overlay", Mode::Overlay),
    ("darken", Mode::Darken),
    ("lighten", Mode::Lighten),
    ("color-dodge", Mode::Dodge),
    ("color-burn", Mode::Burn),
    ("hard-light", Mode::Hard),
    ("soft-light", Mode::Soft),
    ("difference", Mode::Difference),
    ("exclusion", Mode::Exclusion),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Start,
    Middle,
    End,
}

/// As letras de um pincel. `base` diz que linha delas fica na altura pedida, de 0 (em cima) a 1.
#[derive(Clone)]
pub struct Letters {
    pub name: String,
    /// Que famílias, que grossura e se vão inclinadas, para se ver se a página as trouxe.
    pub families: Rc<str>,
    pub weight: u16,
    pub is_slanted: bool,
    pub hand: Option<Rc<Hand>>,
    pub size: f32,
    pub is_bold: bool,
    pub align: &'static str,
    pub base: &'static str,
    pub gap: f32,
}

/// Onde assentam as letras, em relação à altura delas.
pub const BASELINE: f32 = 0.75;
pub const BASES: [(&str, f32); 6] = [("alphabetic", BASELINE), ("top", 0.0), ("hanging", 0.04), ("middle", 0.42), ("ideographic", 0.96), ("bottom", 0.96)];
pub const ALIGNS: [(&str, Align); 5] = [("start", Align::Start), ("left", Align::Start), ("center", Align::Middle), ("right", Align::End), ("end", Align::End)];

impl Letters {
    /// Lê `bold 20px Arial`. Fica como estava se não se perceber.
    pub fn read(&mut self, text: &str) {
        let (mut weight, mut is_slanted) = (400, false);
        for word in text.split_whitespace() {
            let low = word.to_ascii_lowercase();
            let size = low.split('/').next().unwrap_or("");
            let unit = size.trim_start_matches(|letter: char| letter.is_ascii_digit() || letter == '.');
            let times = match unit {
                "px" => 1.0,
                "pt" => 4.0 / 3.0,
                "em" | "rem" => 16.0,
                "%" => 0.16,
                _ => {
                    is_slanted |= low == "italic" || low == "oblique";
                    weight = if low.starts_with("bold") { 700 } else { low.parse().unwrap_or(weight) };
                    continue;
                }
            };
            let Ok(size) = size[..size.len() - unit.len()].parse::<f32>() else { return };
            // As letras de cada computador são outras: sem o nome delas, o pedido está a meio.
            if size.is_finite() && !text.trim_end().ends_with(word) {
                let after = word.as_ptr() as usize + word.len() - text.as_ptr() as usize;
                (self.name, self.size, self.is_bold) = (text.trim().to_string(), size * times, weight >= 600);
                (self.families, self.weight, self.is_slanted) = (text[after..].trim().into(), weight, is_slanted);
            }
            return;
        }
    }

    pub fn width(&self, text: &str) -> f32 {
        self.set().map_or_else(|| text.chars().count() as f32 * (self.size / 2.0 + self.gap), |set| set.width(text))
    }

    /// As letras da página, se forem dela.
    fn set(&self) -> Option<Set> {
        self.hand.clone().map(|hand| Set { hand, size: self.size, track: self.gap })
    }

    /// Quanto sobem e descem as letras, e a que distância da linha delas fica a altura pedida.
    pub fn heights(&self) -> (f32, f32, f32) {
        let Some((up, down, _)) = self.set().and_then(|set| set.heights()) else {
            let base = BASES.iter().find(|(name, _)| *name == self.base).map_or(BASELINE, |found| found.1);
            return (BASELINE * self.size, (1.0 - BASELINE) * self.size, (BASELINE - base) * self.size);
        };
        // Em cima, a meio e em baixo contam-se na altura que se pediu, como faz o Chromium.
        let whole = self.size / (up + down).max(1.0);
        let base = match self.base {
            "top" => up * whole,
            "hanging" => up * 0.8,
            "middle" => (up - down) * whole / 2.0,
            "ideographic" => -down,
            "bottom" => -down * whole,
            _ => 0.0,
        };
        (up, down, base)
    }
}

/// O pincel.
#[derive(Clone)]
pub struct State {
    pub matrix: Matrix,
    pub fill: Color,
    pub stroke: Color,
    pub width: f32,
    pub cap: Cap,
    pub join: Join,
    pub miter: f32,
    pub dashes: Rc<[f32]>,
    pub dash_start: f32,
    pub alpha: f32,
    pub mode: Mode,
    pub shadow: u32,
    pub blur: f32,
    pub shift: Point,
    pub is_smooth: bool,
    pub letters: Letters,
    /// Quanto se pode pintar de cada ponto, se não for em todo o lado.
    clip: Option<Rc<Vec<u8>>>,
}

impl Default for State {
    fn default() -> Self {
        State {
            matrix: Matrix::SAME,
            fill: Color::Plain(0xff00_0000),
            stroke: Color::Plain(0xff00_0000),
            width: 1.0,
            cap: Cap::Flat,
            join: Join::Miter,
            miter: 10.0,
            dashes: Rc::from([]),
            dash_start: 0.0,
            alpha: 1.0,
            mode: Mode::Over,
            shadow: 0,
            blur: 0.0,
            shift: (0.0, 0.0),
            is_smooth: true,
            letters: Letters { name: String::from("10px sans-serif"), size: 10.0, families: "sans-serif".into(), weight: 400, is_slanted: false, hand: None, is_bold: false, align: "start", base: "alphabetic", gap: 0.0 },
            clip: None,
        }
    }
}

/// Quanto se tapa de cada ponto de um retângulo da folha, que pode sair dela.
struct Mask {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    dots: Vec<u8>,
}

/// O canto de cima e o de baixo.
type Limits = (i32, i32, i32, i32);

impl Mask {
    fn new((left, top, right, bottom): Limits) -> Option<Mask> {
        let (w, h) = (right - left, bottom - top);
        (w > 0 && h > 0).then(|| Mask { x: left, y: top, w, h, dots: alloc::vec![0; w as usize * h as usize] })
    }

    /// O que se tapa dentro destas linhas, sem sair de `limits`.
    fn of(mut lines: Lines, is_even_odd: bool, limits: Limits) -> Option<Mask> {
        let (low, high) = lines.bounds()?;
        let fits = |value: f32| floor32(value.clamp(-1.0e6, 1.0e6)) as i32;
        let mut mask = Mask::new((limits.0.max(fits(low.0)), limits.1.max(fits(low.1)), limits.2.min(fits(high.0) + 1), limits.3.min(fits(high.1) + 1)))?;
        let (left, top) = (mask.x as f32, mask.y as f32);
        lines.0.iter_mut().flat_map(|(points, _)| points).for_each(|point| *point = (point.0 - left, point.1 - top));
        let sheet = Sheet { width: mask.w as usize, height: mask.h as usize, dots: Vec::new() };
        sheet.cover(&lines, is_even_odd, |x, y, covered| mask.dots[y * sheet.width + x] = (covered * 255.0 + 0.5) as u8);
        Some(mask)
    }

    fn at(&self, x: i32, y: i32) -> u8 {
        let (x, y) = (x - self.x, y - self.y);
        if x < 0 || y < 0 || x >= self.w || y >= self.h { 0 } else { self.dots[(y * self.w + x) as usize] }
    }

    /// Esborrata, três vezes de seguida para cada lado: fica quase como a lente de verdade.
    fn blurred(&mut self, reach: i32) {
        let (w, h) = (self.w as usize, self.h as usize);
        let mut line = Vec::new();
        for (count, length, step, next) in [(h, w, 1, w), (w, h, w, 1)] {
            for row in 0..count {
                for _ in 0..3 {
                    line.clear();
                    line.extend((0..length).map(|at| self.dots[row * next + at * step]));
                    let reach = reach as usize;
                    let whole = 2 * reach as u32 + 1;
                    let mut sum: u32 = line.iter().take(reach).map(|dot| u32::from(*dot)).sum();
                    for at in 0..length {
                        sum += line.get(at + reach).map_or(0, |dot| u32::from(*dot));
                        self.dots[row * next + at * step] = ((sum + whole / 2) / whole) as u8;
                        sum -= if at >= reach { u32::from(line[at - reach]) } else { 0 };
                    }
                }
            }
        }
    }
}

/// `value` partido por 255, arredondado.
fn part(value: u32) -> u32 {
    (value * 0x8081 + (0x8081 * 127)) >> 23
}

/// Junta uma cor à que lá está; `alpha` é quanto dela se vê, de 0 a 255.
fn over(dot: u32, color: u32, alpha: u32) -> u32 {
    let under = dot >> 24;
    if alpha == 255 || under == 0 {
        return alpha << 24 | color & 0xff_ffff;
    }
    if under == 255 {
        let mix = |shift: u32| part((color >> shift & 255) * alpha + (dot >> shift & 255) * (255 - alpha)) << shift;
        return 0xff00_0000 | mix(16) | mix(8) | mix(0);
    }
    let below = part(under * (255 - alpha));
    let whole = alpha + below;
    let mix = |shift: u32| (((color >> shift & 255) * alpha + (dot >> shift & 255) * below + whole / 2) / whole.max(1)) << shift;
    whole << 24 | mix(16) | mix(8) | mix(0)
}

/// O mesmo para as outras maneiras de juntar.
fn mixed(dot: u32, color: u32, alpha: u32, mode: Mode) -> u32 {
    let (sa, da) = (alpha as f32 / 255.0, (dot >> 24) as f32 / 255.0);
    // Quanto fica da cor nova, e quanto da que lá estava.
    let (new, old) = match mode {
        Mode::In => (da, 0.0),
        Mode::Out => (1.0 - da, 0.0),
        Mode::Atop => (da, 1.0 - sa),
        Mode::UnderOver => (1.0 - da, 1.0),
        Mode::UnderIn => (0.0, sa),
        Mode::UnderOut => (0.0, 1.0 - sa),
        Mode::UnderAtop => (1.0 - da, sa),
        Mode::Add => (1.0, 1.0),
        Mode::Copy => (1.0, 0.0),
        Mode::Xor => (1.0 - da, 1.0 - sa),
        _ => (1.0, 1.0 - sa),
    };
    let whole = (new * sa + old * da).min(1.0);
    if whole < 0.002 {
        return 0;
    }
    let mix = |shift: u32| {
        let (s, d) = ((color >> shift & 255) as f32 / 255.0, (dot >> shift & 255) as f32 / 255.0);
        let hard = |a: f32, b: f32| if a <= 0.5 { 2.0 * a * b } else { 1.0 - 2.0 * (1.0 - a) * (1.0 - b) };
        let blend = match mode {
            Mode::Multiply => s * d,
            Mode::Screen => s + d - s * d,
            Mode::Overlay => hard(d, s),
            Mode::Hard => hard(s, d),
            Mode::Darken => s.min(d),
            Mode::Lighten => s.max(d),
            Mode::Dodge if d <= 0.0 => 0.0,
            Mode::Dodge => if s >= 1.0 { 1.0 } else { (d / (1.0 - s)).min(1.0) },
            Mode::Burn if d >= 1.0 => 1.0,
            Mode::Burn => if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - d) / s).min(1.0) },
            Mode::Soft if s <= 0.5 => d - (1.0 - 2.0 * s) * d * (1.0 - d),
            Mode::Soft => d + (2.0 * s - 1.0) * (if d <= 0.25 { ((16.0 * d - 12.0) * d + 4.0) * d } else { sqrt32(d) } - d),
            Mode::Difference => (s - d).abs(),
            Mode::Exclusion => s + d - 2.0 * s * d,
            _ => s,
        };
        let s = (1.0 - da) * s + da * blend;
        ((((new * sa * s + old * da * d) / whole).clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << shift
    };
    ((whole * 255.0 + 0.5) as u32) << 24 | mix(16) | mix(8) | mix(0)
}

/// Uma folha com um pincel.
pub struct Easel {
    pub width: usize,
    pub height: usize,
    /// 0xAARRGGBB, com A a zero onde ainda não se pintou.
    pub dots: Vec<u32>,
    pub now: State,
    saved: Vec<State>,
    path: Tracer,
    glyphs: BTreeMap<(char, usize, bool), Glyph>,
    /// Há tinta nova que ainda não se mostrou.
    pub is_wet: bool,
}

impl Easel {
    pub fn new(width: usize, height: usize) -> Easel {
        let mut easel = Easel {
            width: 0,
            height: 0,
            dots: Vec::new(),
            now: State::default(),
            saved: Vec::new(),
            path: Tracer::new(Matrix::SAME),
            glyphs: BTreeMap::new(),
            is_wet: true,
        };
        easel.reset(width, height);
        easel
    }

    /// Uma folha nova, com o pincel como veio da loja. Se não houver lugar, fica sem folha.
    pub fn reset(&mut self, width: usize, height: usize) {
        let count = width.checked_mul(height).filter(|count| *count <= MAX_DOTS);
        self.dots.clear();
        let is_good = count.is_some_and(|count| self.dots.try_reserve_exact(count).is_ok());
        (self.width, self.height) = if is_good { (width, height) } else { (0, 0) };
        self.dots.resize(self.width * self.height, 0);
        self.now = State::default();
        self.saved.clear();
        self.path = Tracer::new(Matrix::SAME);
        self.is_wet = true;
    }

    pub fn save(&mut self) {
        if self.saved.len() < MAX_SAVED {
            self.saved.push(self.now.clone());
        }
    }

    pub fn restore(&mut self) {
        if let Some(state) = self.saved.pop() {
            let matrix = state.matrix;
            self.now = state;
            self.turn(matrix);
        }
    }

    /// Daqui para a frente, as medidas são outras. O que já se riscou não sai do sítio.
    pub fn turn(&mut self, matrix: Matrix) {
        self.now.matrix = matrix;
        let old = core::mem::replace(&mut self.path.matrix, matrix);
        if let Some(back) = matrix.undone().filter(|_| old != matrix) {
            (self.path.at, self.path.start) = (back.at(old.at(self.path.at)), back.at(old.at(self.path.start)));
        }
    }

    pub fn begin(&mut self) {
        self.path = Tracer::new(self.now.matrix);
    }

    pub fn step(&mut self, step: &Step) {
        walk(&mut self.path, step);
    }

    /// As linhas do caminho que se anda a fazer, ou de outro.
    fn lines(&self, path: Option<&Path>) -> Lines {
        match path {
            None => Lines(self.path.lines.0.clone()),
            Some(path) => {
                let mut tracer = Tracer::new(self.now.matrix);
                path.borrow().iter().for_each(|step| walk(&mut tracer, step));
                tracer.lines
            }
        }
    }

    /// O que o pincel pinta ao seguir estas linhas, que já estão nos sítios finais.
    fn thick(&self, mut lines: Lines) -> Lines {
        let now = &self.now;
        let scale = now.matrix.scale();
        if scale < 1e-6 || now.width <= 0.0 {
            return Lines::default();
        }
        // Só pousar o pincel não deixa marca.
        lines.0.retain(|(points, is_closed)| points.len() > 1 || *is_closed);
        let pen = Pen { cap: Some(now.cap), join: Some(now.join), miter: Some(now.miter), ..Pen::default() };
        let [a, b, c, d, _, _] = now.matrix.0;
        let (a, b, c, d) = (a / scale, b / scale, c / scale, d / scale);
        // Com medidas diferentes para cada lado, o traço também sai mais grosso num deles.
        let is_even = (a * a + b * b - 1.0).abs() < 1e-3 && (a * c + b * d).abs() < 1e-3;
        let shape = Matrix([a, b, c, d, 0.0, 0.0]);
        let back = if is_even { None } else { shape.undone() };
        let move_all = |lines: &mut Lines, matrix: &Matrix| lines.0.iter_mut().flat_map(|(points, _)| points).for_each(|point| *point = matrix.at(*point));
        if let Some(back) = &back {
            move_all(&mut lines, back);
        }
        if !now.dashes.is_empty() {
            let dashes: Vec<f32> = now.dashes.iter().map(|dash| dash * scale).collect();
            lines = lines.dashed(&dashes, now.dash_start * scale);
        }
        let mut lines = lines.stroked(now.width * scale, &pen);
        if back.is_some() {
            move_all(&mut lines, &shape);
        }
        lines
    }

    pub fn fill(&mut self, path: Option<&Path>, is_even_odd: bool) {
        let mask = Mask::of(self.lines(path), is_even_odd, self.limits());
        self.paint(mask, &self.now.fill.clone());
    }

    pub fn stroke(&mut self, path: Option<&Path>) {
        let mask = Mask::of(self.thick(self.lines(path)), false, self.limits());
        self.paint(mask, &self.now.stroke.clone());
    }

    fn rect(&self, at: Point, size: Point) -> Lines {
        let mut tracer = Tracer::new(self.now.matrix);
        walk(&mut tracer, &Step::Box(at, size));
        tracer.lines.0.pop();
        tracer.lines
    }

    pub fn fill_rect(&mut self, at: Point, size: Point) {
        // O mais comum de tudo: um retângulo liso, sem nada de especial.
        if let Color::Plain(color) = self.now.fill {
            let is_simple = self.now.mode == Mode::Over && self.now.clip.is_none() && !self.has_shadow();
            let alpha = self.seen(color);
            if let Some(area) = self.whole(at, size).filter(|_| is_simple) {
                let color = alpha << 24 | color & 0xff_ffff;
                return self.each_row(area, |row| tint(row, color));
            }
        }
        let mask = Mask::of(self.rect(at, size), false, self.limits());
        self.paint(mask, &self.now.fill.clone());
    }

    pub fn stroke_rect(&mut self, at: Point, size: Point) {
        let mask = Mask::of(self.thick(self.rect(at, size)), false, self.limits());
        self.paint(mask, &self.now.stroke.clone());
    }

    pub fn clear_rect(&mut self, at: Point, size: Point) {
        self.is_wet = true;
        if let Some(area) = self.whole(at, size).filter(|_| self.now.clip.is_none()) {
            return self.each_row(area, |row| row.fill(0));
        }
        let Some(mask) = Mask::of(self.rect(at, size), false, self.page()) else { return };
        self.each(&mask, |dot, seen, _| {
            let left = part((*dot >> 24) * (255 - seen));
            *dot = if left == 0 { 0 } else { left << 24 | *dot & 0xff_ffff };
        });
    }

    /// O retângulo da folha que isto ocupa, se acertar mesmo com os pontos dela.
    fn whole(&self, at: Point, size: Point) -> Option<Limits> {
        let [a, b, c, d, _, _] = self.now.matrix.0;
        let (p, q) = (self.now.matrix.at(at), self.now.matrix.at((at.0 + size.0, at.1 + size.1)));
        let is_round = [p.0, p.1, q.0, q.1].iter().all(|value| value.abs() < 1.0e6 && floor32(*value) == *value);
        if b != 0.0 || c != 0.0 || a == 0.0 || d == 0.0 || !is_round {
            return None;
        }
        let page = self.page();
        let low = (p.0.min(q.0) as i32, p.1.min(q.1) as i32);
        let high = (p.0.max(q.0) as i32, p.1.max(q.1) as i32);
        Some((low.0.max(0), low.1.max(0), high.0.min(page.2), high.1.min(page.3)))
    }

    fn each_row(&mut self, (left, top, right, bottom): Limits, mut work: impl FnMut(&mut [u32])) {
        self.is_wet = true;
        if left < right && top < bottom {
            let rows = self.dots.chunks_exact_mut(self.width).skip(top as usize).take((bottom - top) as usize);
            rows.for_each(|row| work(&mut row[left as usize..right as usize]));
        }
    }

    /// Daqui para a frente só se pinta dentro destas linhas.
    pub fn clip(&mut self, path: Option<&Path>, is_even_odd: bool) {
        let mask = Mask::of(self.lines(path), is_even_odd, self.page());
        let mut dots = alloc::vec![0; self.dots.len()];
        if let Some(mask) = mask {
            for (at, dot) in dots.iter_mut().enumerate() {
                let (x, y) = ((at % self.width) as i32, (at / self.width) as i32);
                let seen = self.now.clip.as_ref().map_or(255, |clip| u32::from(clip[at]));
                *dot = part(u32::from(mask.at(x, y)) * seen) as u8;
            }
        }
        self.now.clip = Some(Rc::new(dots));
    }

    /// Se um ponto da folha está dentro do caminho, ou no traço dele.
    pub fn has(&self, path: Option<&Path>, (x, y): Point, is_even_odd: bool, is_stroke: bool) -> bool {
        let lines = if is_stroke { self.thick(self.lines(path)) } else { self.lines(path) };
        let mut winding = 0;
        for (points, _) in &lines.0 {
            for at in 0..points.len() {
                let (p, q) = (points[at], points[(at + 1) % points.len()]);
                if (p.1 <= y) != (q.1 <= y) && p.0 + (y - p.1) / (q.1 - p.1) * (q.0 - p.0) > x {
                    winding += if p.1 <= y { 1 } else { -1 };
                }
            }
        }
        if is_even_odd { winding & 1 != 0 } else { winding != 0 }
    }

    /// Desenha um bocado de uma imagem (`part`: canto e tamanho) dentro de um retângulo.
    pub fn draw(&mut self, dots: &[u32], (width, height): (usize, usize), from: [f32; 4], to: [f32; 4]) {
        let ([mut sx, mut sy, mut sw, mut sh], [mut x, mut y, mut w, mut h]) = (from, to);
        // Do avesso é o mesmo que ao direito.
        for (at, size) in [(&mut sx, &mut sw), (&mut sy, &mut sh), (&mut x, &mut w), (&mut y, &mut h)] {
            if *size < 0.0 {
                (*at, *size) = (*at + *size, -*size);
            }
        }
        // O que está fora da imagem não se desenha.
        let (left, top) = (sx.max(0.0), sy.max(0.0));
        let (right, bottom) = ((sx + sw).min(width as f32), (sy + sh).min(height as f32));
        if right <= left || bottom <= top || w == 0.0 || h == 0.0 {
            return;
        }
        let (grow_x, grow_y) = (w / sw, h / sh);
        let (x, y) = (x + (left - sx) * grow_x, y + (top - sy) * grow_y);
        let size = ((right - left) * grow_x, (bottom - top) * grow_y);
        if self.paste(dots, width, (left, top), (x, y), (grow_x, grow_y), size) {
            return;
        }
        let mask = Mask::of(self.rect((x, y), size), false, self.limits());
        // De um ponto do desenho para um ponto da imagem.
        let onto = self.now.matrix.with(Matrix([grow_x, 0.0, 0.0, grow_y, x - left * grow_x, y - top * grow_y]));
        let Some(mut back) = onto.undone() else { return };
        let (first, last) = ((floor32(left) as i32, floor32(top) as i32), (-floor32(-right) as i32, -floor32(-bottom) as i32));
        let mut part = (first.0, first.1, last.0 - first.0, last.1 - first.1);
        (back.0[4], back.0[5]) = (back.0[4] - part.0 as f32, back.0[5] - part.1 as f32);
        // Muito mais pequena do que é, primeiro faz-se a média de vários pontos.
        let times = |a: f32, b: f32| (sqrt32(a * a + b * b) + 0.01) as usize;
        let shrink = (times(back.0[0], back.0[2]).clamp(1, 64), times(back.0[1], back.0[3]).clamp(1, 64));
        let small;
        let (mut dots, mut width) = (dots, width);
        if self.now.is_smooth && (shrink.0 > 1 || shrink.1 > 1) {
            small = shrunk(dots, width, part, shrink);
            width = (part.2 as usize).div_ceil(shrink.0);
            part = (0, 0, width as i32, (small.len() / width) as i32);
            dots = &small;
            back = Matrix([1.0 / shrink.0 as f32, 0.0, 0.0, 1.0 / shrink.1 as f32, 0.0, 0.0]).with(back);
        }
        let tile = Tile { back, width: width as i32, dots, part, repeats: (false, false), is_stretched: true, is_smooth: self.now.is_smooth };
        self.lay(mask, &Paint::Tile(tile));
    }

    /// Uma imagem do tamanho que tem, ponto por ponto: é o que os jogos mais fazem. Falso se não
    /// for bem isso.
    fn paste(&mut self, dots: &[u32], width: usize, from: Point, at: Point, grow: Point, size: Point) -> bool {
        let [a, _, _, d, _, _] = self.now.matrix.0;
        let is_round = floor32(from.0) == from.0 && floor32(from.1) == from.1 && grow == (1.0, 1.0) && (a, d) == (1.0, 1.0);
        if !is_round || self.now.mode != Mode::Over || self.now.clip.is_some() || self.has_shadow() {
            return false;
        }
        let Some((left, top, right, bottom)) = self.whole(at, size) else { return false };
        let place = self.now.matrix.at(at);
        let (skip_x, skip_y) = (left - place.0 as i32 + from.0 as i32, top - place.1 as i32 + from.1 as i32);
        let alpha = (self.now.alpha * 255.0 + 0.5) as u32;
        let mut row = skip_y as usize;
        self.each_row((left, top, right, bottom), |mut out| {
            let mut image = &dots[row * width + skip_x as usize..][..out.len()];
            row += 1;
            while !out.is_empty() {
                let at = out.len() - copy(out, image, alpha);
                let Some(dot) = out.get_mut(at) else { break };
                *dot = over(*dot, image[at], part((image[at] >> 24) * alpha));
                (out, image) = (&mut out[at + 1..], &image[at + 1..]);
            }
        });
        true
    }

    /// Escreve uma linha. `widest` é a largura de onde não pode passar.
    pub fn write(&mut self, text: &str, (x, y): Point, widest: Option<f32>, is_stroke: bool) {
        let letters = self.now.letters.clone();
        let wide = letters.width(text);
        let squeeze = widest.filter(|widest| wide > *widest).map_or(1.0, |widest| widest / wide);
        if wide <= 0.0 || squeeze <= 0.0 || letters.size < 0.1 {
            return;
        }
        let align = ALIGNS.iter().find(|(name, _)| *name == letters.align).map_or(Align::Start, |found| found.1);
        let x = x - wide * squeeze * match align {
            Align::Start => 0.0,
            Align::Middle => 0.5,
            Align::End => 1.0,
        };
        let y = y + letters.heights().2;
        let color = if is_stroke { self.now.stroke.clone() } else { self.now.fill.clone() };
        if let Some(set) = letters.set() {
            let mask = self.lettered(&set, text, (x, y), squeeze, is_stroke);
            return self.paint(mask, &color);
        }
        let y = y - BASELINE * letters.size;
        // Direitas e de um tamanho certo, as letras já estão prontas.
        let [a, b, c, d, _, _] = self.now.matrix.0;
        let height = letters.size * a;
        let is_plain = b == 0.0 && c == 0.0 && a == d && squeeze == 1.0 && !is_stroke && (6.0..=120.0).contains(&height);
        if is_plain && (height - floor32(height + 0.5)).abs() < 0.05 {
            let mask = self.printed(text, self.now.matrix.at((x, y)), floor32(height + 0.5) as usize, letters.is_bold, (letters.size / 2.0 + letters.gap) * a);
            return self.paint(mask, &color);
        }
        // Senão, risca-se cada uma com uma caneta redonda.
        let matrix = self.now.matrix.with(Matrix([squeeze, 0.0, 0.0, 1.0, x, y]));
        let scale = matrix.scale().max(1e-6);
        let grid = letters.size / 20.0 * scale;
        let step = (letters.size / 2.0 + letters.gap) * scale;
        let mut drawn = Lines::default();
        for (at, letter) in text.chars().enumerate() {
            let place = |(px, py): Point| (at as f32 * step + px * grid, py * grid);
            for (from, to) in font::lines(letter) {
                let (from, to) = (place(from), place(to));
                match drawn.0.last_mut() {
                    Some((points, _)) if points.last() == Some(&from) => points.push(to),
                    _ => drawn.0.push((Vec::from([from, to]), false)),
                }
            }
        }
        let [a, b, c, d, e, f] = matrix.0;
        let onto = Matrix([a / scale, b / scale, c / scale, d / scale, e, f]);
        let round = Pen { cap: Some(Cap::Round), join: Some(Join::Round), ..Pen::default() };
        let trace = |width: f32| {
            let mut lines = drawn.stroked(width, &round);
            lines.0.iter_mut().flat_map(|(points, _)| points).for_each(|point| *point = onto.at(*point));
            Mask::of(lines, false, self.limits())
        };
        let pen = font::pen(letters.size * scale, letters.is_bold);
        let mask = if is_stroke {
            // O contorno é o que há entre uma letra mais gorda e uma mais magra.
            let half = self.now.width * self.now.matrix.scale();
            let mut fat = trace(pen + half);
            if let (Some(fat), Some(thin)) = (&mut fat, if pen > half { trace(pen - half) } else { None }) {
                for (at, dot) in fat.dots.iter_mut().enumerate() {
                    *dot = dot.saturating_sub(thin.at(fat.x + at as i32 % fat.w, fat.y + at as i32 / fat.w));
                }
            }
            fat
        } else {
            trace(pen)
        };
        self.paint(mask, &color);
    }

    /// Uma linha escrita com as letras da página, que assenta em `y`.
    fn lettered(&self, set: &Set, text: &str, (x, y): Point, squeeze: f32, is_stroke: bool) -> Option<Mask> {
        let is_bold = self.now.letters.is_bold;
        let [a, b, c, d, _, _] = self.now.matrix.0;
        let limits = self.limits();
        if b != 0.0 || c != 0.0 || a != d || squeeze != 1.0 || is_stroke || !(6.0..=120.0).contains(&(set.size * a)) {
            let lines = set.trace(text, self.now.matrix.with(Matrix([squeeze, 0.0, 0.0, 1.0, x, y])), is_bold);
            return Mask::of(if is_stroke { self.thick(lines) } else { lines }, false, limits);
        }
        // Direitas, as letras já estão prontas.
        let (left, top, width, ink) = Set { size: set.size * a, track: set.track * a, ..set.clone() }.ink(text, is_bold)?;
        let round = |value: f32| floor32(value.clamp(-1.0e6, 1.0e6) + 0.5) as i32;
        let at = self.now.matrix.at((x, y));
        let (left, top) = (left + round(at.0), top + round(at.1));
        let (right, low) = (left + width as i32, top + (ink.len() / width) as i32);
        let mut mask = Mask::new((limits.0.max(left), limits.1.max(top), limits.2.min(right), limits.3.min(low)))?;
        let (skip, wide) = ((mask.x - left) as usize, mask.w as usize);
        let rows = ink.chunks(width).skip((mask.y - top) as usize);
        mask.dots.chunks_mut(wide).zip(rows).for_each(|(to, from)| to.copy_from_slice(&from[skip..skip + wide]));
        Some(mask)
    }

    /// Uma linha de letras já desenhadas, com o canto em (x, y).
    fn printed(&mut self, text: &str, (x, y): Point, height: usize, is_bold: bool, step: f32) -> Option<Mask> {
        let limits = self.limits();
        let round = |value: f32| floor32(value.clamp(-1.0e6, 1.0e6) + 0.5) as i32;
        let (top, wide) = (round(y), font::width(height) as i32);
        let first = round(x).min(round(x + text.chars().count() as f32 * step));
        let last = round(x).max(round(x + text.chars().count() as f32 * step)) + wide;
        let mut mask = Mask::new((limits.0.max(first), limits.1.max(top), limits.2.min(last), limits.3.min(top + height as i32)))?;
        for (at, letter) in text.chars().enumerate().filter(|(_, letter)| !letter.is_whitespace()) {
            let left = round(x + at as f32 * step);
            if left + wide <= mask.x || left >= mask.x + mask.w {
                continue;
            }
            if self.glyphs.len() > MAX_GLYPHS {
                self.glyphs.clear();
            }
            let glyph = self.glyphs.entry((letter, height, is_bold)).or_insert_with(|| font::draw(letter, height, is_bold));
            for row in 0..mask.h {
                let ink = &glyph.ink[(mask.y + row - top) as usize * glyph.width..][..glyph.width];
                for (column, ink) in ink.iter().enumerate() {
                    let x = left + column as i32 - mask.x;
                    if *ink > 0 && x >= 0 && x < mask.w {
                        let dot = &mut mask.dots[(row * mask.w + x) as usize];
                        *dot = (*dot).max(*ink);
                    }
                }
            }
        }
        Some(mask)
    }

    fn page(&self) -> Limits {
        (0, 0, self.width as i32, self.height as i32)
    }

    fn has_shadow(&self) -> bool {
        self.now.shadow >> 24 != 0 && (self.now.blur > 0.0 || self.now.shift != (0.0, 0.0))
    }

    /// Quantos pontos anda a sombra para cada lado ao esborratar, de cada uma das três vezes.
    fn reach(&self) -> i32 {
        // A conta que toda a gente usa para três médias darem o mesmo que uma lente.
        ((self.now.blur.min(300.0) / 2.0 * 1.88 + 0.5) as i32 / 2).max(0)
    }

    /// Até onde interessa saber o que se pinta: uma coisa fora da folha pode ter lá a sombra.
    fn limits(&self) -> Limits {
        let (_, _, w, h) = self.page();
        if !self.has_shadow() {
            return (0, 0, w, h);
        }
        let reach = self.reach() * 3;
        let (dx, dy) = (self.now.shift.0.clamp(-9_999.0, 9_999.0) as i32, self.now.shift.1.clamp(-9_999.0, 9_999.0) as i32);
        ((-dx - reach).min(0), (-dy - reach).min(0), (w - dx + reach).max(w), (h - dy + reach).max(h))
    }

    /// Quanto se vê de uma cor, com a transparência do pincel, de 0 a 255.
    fn seen(&self, color: u32) -> u32 {
        ((color >> 24) as f32 * self.now.alpha + 0.5) as u32
    }

    fn paint(&mut self, mask: Option<Mask>, color: &Color) {
        match color {
            Color::Plain(color) => self.lay(mask, &Paint::Plain(*color)),
            Color::Fade(fade) => {
                let fade = fade.borrow();
                let matrix = match fade.way {
                    Way::Line((x, y), (tx, ty)) => {
                        let (dx, dy) = (tx - x, ty - y);
                        if dx == 0.0 && dy == 0.0 {
                            return;
                        }
                        self.now.matrix.with(Matrix([dx, dy, -dy, dx, x, y]))
                    }
                    Way::Rings(from, to) if from == to => return,
                    Way::Rings(..) => self.now.matrix,
                    Way::Around(angle, (x, y)) => {
                        let (sin, cos) = (sin(f64::from(angle)) as f32, cos(f64::from(angle)) as f32);
                        self.now.matrix.with(Matrix([cos, sin, -sin, cos, x, y]))
                    }
                };
                let Some(back) = matrix.undone().filter(|_| !fade.stops.is_empty()) else { return };
                let stops = fade.stops.clone();
                let paint = match fade.way {
                    Way::Line(..) => Paint::Fade { back, is_round: false, stops },
                    Way::Rings(from, to) => Paint::Rings { back, from, to, stops },
                    Way::Around(..) => Paint::Around { back, stops },
                };
                drop(fade);
                self.lay(mask, &paint);
            }
            Color::Pattern(pattern) => {
                let pattern = pattern.borrow();
                let Some(back) = self.now.matrix.with(pattern.matrix).undone().filter(|_| !pattern.dots.is_empty()) else { return };
                let part = (0, 0, pattern.width as i32, pattern.height as i32);
                let tile = Tile { back, width: part.2, dots: &pattern.dots, part, repeats: pattern.repeats, is_stretched: false, is_smooth: self.now.is_smooth };
                self.lay(mask, &Paint::Tile(tile));
            }
        }
    }

    /// Passa por cada ponto tapado da folha: o ponto, quanto se tapa dele, e onde está.
    fn each(&mut self, mask: &Mask, mut work: impl FnMut(&mut u32, u32, (i32, i32))) {
        let (left, right) = (mask.x.max(0), (mask.x + mask.w).min(self.width as i32));
        let clip = self.now.clip.as_deref();
        for y in mask.y.max(0)..(mask.y + mask.h).min(self.height as i32) {
            for x in left..right {
                let seen = u32::from(mask.dots[((y - mask.y) * mask.w + x - mask.x) as usize]);
                if seen == 0 {
                    continue;
                }
                let at = y as usize * self.width + x as usize;
                let seen = clip.map_or(seen, |clip| part(seen * u32::from(clip[at])));
                if seen > 0 {
                    work(&mut self.dots[at], seen, (x, y));
                }
            }
        }
    }

    /// Põe a tinta na folha.
    fn lay(&mut self, mask: Option<Mask>, paint: &Paint) {
        self.is_wet = true;
        let (alpha, mode) = ((self.now.alpha * 256.0 + 0.5) as u32, self.now.mode);
        // Há maneiras de pintar que mexem também no que fica à volta.
        let is_wide = matches!(mode, Mode::In | Mode::Out | Mode::UnderIn | Mode::UnderAtop | Mode::Copy);
        if is_wide {
            return self.lay_wide(mask, paint, alpha);
        }
        let Some(mask) = mask else { return };
        if self.has_shadow() {
            if let Some(shadow) = self.shadow(&mask, paint, alpha) {
                let color = self.now.shadow;
                self.each(&shadow, |dot, seen, _| {
                    let alpha = part(seen * (color >> 24));
                    *dot = if mode == Mode::Over { over(*dot, color, alpha) } else { mixed(*dot, color, alpha, mode) };
                });
            }
        }
        if let (Paint::Plain(color), Mode::Over) = (paint, mode) {
            let whole = (color >> 24) * alpha >> 8;
            if self.now.clip.is_none() {
                return self.ink(&mask, whole << 24 | color & 0xff_ffff);
            }
            return self.each(&mask, |dot, seen, _| *dot = over(*dot, *color, part(seen * whole)));
        }
        self.each(&mask, |dot, seen, (x, y)| {
            let color = paint.at(x as f32 + 0.5, y as f32 + 0.5);
            let alpha = part(seen * ((color >> 24) * alpha >> 8));
            if alpha > 0 {
                *dot = if mode == Mode::Over { over(*dot, color, alpha) } else { mixed(*dot, color, alpha, mode) };
            }
        });
    }

    /// O mais comum: uma cor lisa, linha a linha.
    fn ink(&mut self, mask: &Mask, color: u32) {
        let (left, right) = (mask.x.max(0), (mask.x + mask.w).min(self.width as i32));
        if left >= right {
            return;
        }
        for y in mask.y.max(0)..(mask.y + mask.h).min(self.height as i32) {
            let from = ((y - mask.y) * mask.w + left - mask.x) as usize;
            let mut seen = &mask.dots[from..from + (right - left) as usize];
            let start = y as usize * self.width;
            let mut dots = &mut self.dots[start + left as usize..start + right as usize];
            while !dots.is_empty() {
                // Onde ainda se vê através da folha, as contas são outras.
                let at = dots.len() - spread(dots, seen, color);
                let Some(dot) = dots.get_mut(at) else { break };
                *dot = over(*dot, color, part(u32::from(seen[at]) * (color >> 24)));
                (dots, seen) = (&mut dots[at + 1..], &seen[at + 1..]);
            }
        }
    }

    fn lay_wide(&mut self, mask: Option<Mask>, paint: &Paint, alpha: u32) {
        let mode = self.now.mode;
        for at in 0..self.dots.len() {
            let (x, y) = ((at % self.width) as i32, (at / self.width) as i32);
            let color = paint.at(x as f32 + 0.5, y as f32 + 0.5);
            let seen = mask.as_ref().map_or(0, |mask| u32::from(mask.at(x, y)));
            let new = mixed(self.dots[at], color, part(seen * ((color >> 24) * alpha >> 8)), mode);
            let allowed = self.now.clip.as_ref().map_or(255, |clip| u32::from(clip[at]));
            // No limite de onde se pode pintar, fica um pouco de cada.
            self.dots[at] = match allowed {
                255 => new,
                0 => self.dots[at],
                _ => {
                    let under = self.dots[at];
                    let (a, b) = ((new >> 24) * allowed, (under >> 24) * (255 - allowed));
                    let mix = |shift: u32| (((new >> shift & 255) * a + (under >> shift & 255) * b) / (a + b).max(1)) << shift;
                    part(a + b) << 24 | mix(16) | mix(8) | mix(0)
                }
            };
        }
    }

    /// A sombra do que se vai pintar.
    fn shadow(&self, mask: &Mask, paint: &Paint, alpha: u32) -> Option<Mask> {
        let reach = self.reach();
        let edge = reach * 3;
        let mut shadow = Mask::new((mask.x - edge, mask.y - edge, mask.x + mask.w + edge, mask.y + mask.h + edge))?;
        for y in 0..mask.h {
            for x in 0..mask.w {
                let seen = u32::from(mask.dots[(y * mask.w + x) as usize]);
                if seen > 0 {
                    let color = paint.at((mask.x + x) as f32 + 0.5, (mask.y + y) as f32 + 0.5);
                    shadow.dots[((y + edge) * shadow.w + x + edge) as usize] = part(seen * ((color >> 24) * alpha >> 8)) as u8;
                }
            }
        }
        if reach > 0 {
            shadow.blurred(reach);
        }
        shadow.x += floor32(self.now.shift.0 + 0.5) as i32;
        shadow.y += floor32(self.now.shift.1 + 0.5) as i32;
        Some(shadow)
    }

    /// Os pontos de um retângulo, um byte para cada cor. Fora da folha não há nada.
    pub fn read(&self, (left, top): (i32, i32), (w, h): (usize, usize)) -> Vec<u8> {
        let mut out = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let (x, y) = (i64::from(left) + x as i64, i64::from(top) + y as i64);
                let is_in = x >= 0 && y >= 0 && x < self.width as i64 && y < self.height as i64;
                let dot = if is_in { self.dots[y as usize * self.width + x as usize] } else { 0 };
                out.extend([(dot >> 16) as u8, (dot >> 8) as u8, dot as u8, (dot >> 24) as u8]);
            }
        }
        out
    }

    /// Põe lá os pontos de um destes retângulos, sem olhar ao pincel. `part` é o bocado dele que
    /// interessa: o canto e o tamanho.
    pub fn put(&mut self, bytes: &[u8], width: i32, (left, top): (i32, i32), (from_x, from_y, w, h): (i32, i32, i32, i32)) {
        self.is_wet = true;
        for y in from_y.max(0)..from_y.saturating_add(h) {
            let row = i64::from(top) + i64::from(y);
            if row >= self.height as i64 {
                break;
            }
            for x in from_x.max(0)..from_x.saturating_add(w).min(width) {
                let column = i64::from(left) + i64::from(x);
                if row < 0 || column < 0 || column >= self.width as i64 {
                    continue;
                }
                let at = (y as usize * width as usize + x as usize) * 4;
                let Some([r, g, b, a]) = bytes.get(at..at + 4).and_then(|dot| <[u8; 4]>::try_from(dot).ok()) else { return };
                self.dots[row as usize * self.width + column as usize] = u32::from_be_bytes([a, r, g, b]);
            }
        }
    }
}

#[cfg(target_os = "none")]
core::arch::global_asm!(include_str!("easel.s"), options(raw));

/// Põe tinta numa linha, até chegar a um ponto meio transparente. Devolve quantos faltavam.
#[cfg(target_os = "none")]
fn spread(dots: &mut [u32], seen: &[u8], color: u32) -> usize {
    unsafe extern "C" {
        fn ink_row(dots: *mut u32, seen: *const u8, count: usize, color: u32) -> usize;
    }
    unsafe { ink_row(dots.as_mut_ptr(), seen.as_ptr(), dots.len().min(seen.len()), color) }
}

/// O mesmo que `easel.s`, para os testes que correm noutros computadores.
#[cfg(not(target_os = "none"))]
fn spread(dots: &mut [u32], seen: &[u8], color: u32) -> usize {
    let count = dots.len();
    for (at, (dot, seen)) in dots.iter_mut().zip(seen).enumerate() {
        let alpha = part(u32::from(*seen) * (color >> 24));
        if alpha > 0 && alpha < 255 && *dot >> 24 < 255 {
            return count - at;
        }
        *dot = if alpha == 0 { *dot } else { over(*dot, color, alpha) };
    }
    0
}

/// O mesmo com uma linha de uma imagem.
#[cfg(target_os = "none")]
fn copy(dots: &mut [u32], image: &[u32], alpha: u32) -> usize {
    unsafe extern "C" {
        fn paste_row(dots: *mut u32, image: *const u32, count: usize, alpha: u32) -> usize;
    }
    unsafe { paste_row(dots.as_mut_ptr(), image.as_ptr(), dots.len().min(image.len()), alpha) }
}

#[cfg(not(target_os = "none"))]
fn copy(dots: &mut [u32], image: &[u32], alpha: u32) -> usize {
    let count = dots.len();
    for (at, (dot, image)) in dots.iter_mut().zip(image).enumerate() {
        let alpha = part((image >> 24) * alpha);
        if alpha > 0 && alpha < 255 && *dot >> 24 < 255 {
            return count - at;
        }
        *dot = if alpha == 0 { *dot } else { over(*dot, *image, alpha) };
    }
    0
}

/// Uma cor por cima de uma fila de pontos.
fn tint(row: &mut [u32], color: u32) {
    match color >> 24 {
        0 => {}
        255 => row.fill(color),
        alpha => row.iter_mut().for_each(|dot| *dot = over(*dot, color, alpha)),
    }
}

/// Um bocado de uma imagem com menos pontos: cada um é a média de `w` por `h` dos outros.
fn shrunk(dots: &[u32], width: usize, (left, top, wide, tall): (i32, i32, i32, i32), (w, h): (usize, usize)) -> Vec<u32> {
    let (left, top, wide, tall) = (left as usize, top as usize, wide as usize, tall as usize);
    let mut out = Vec::with_capacity(wide.div_ceil(w) * tall.div_ceil(h));
    for y in (0..tall).step_by(h) {
        for x in (0..wide).step_by(w) {
            let (mut sum, mut all, mut count) = ([0u32; 3], 0, 0);
            for row in y..(y + h).min(tall) {
                for dot in &dots[(top + row) * width + left + x..][..w.min(wide - x)] {
                    let alpha = dot >> 24;
                    sum.iter_mut().zip([16, 8, 0]).for_each(|(sum, shift)| *sum += (dot >> shift & 255) * alpha);
                    all += alpha;
                    count += 1;
                }
            }
            let color = sum.iter().fold(0, |color, sum| color << 8 | sum / all.max(1));
            out.push(all / count << 24 | color);
        }
    }
    out
}

/// Uma cor como os programas a escrevem.
pub fn color(text: &str) -> Option<u32> {
    values::color(&text.trim().to_ascii_lowercase(), 0xff00_0000)
}

/// Uma cor como os programas a leem.
pub fn show(color: u32) -> String {
    let [alpha, red, green, blue] = color.to_be_bytes();
    if alpha == 255 {
        return alloc::format!("#{red:02x}{green:02x}{blue:02x}");
    }
    // As casas que chegarem para a cor voltar a ser a mesma.
    let near = |unit: u32| (u32::from(alpha) * unit + 127) / 255;
    let is_same = |unit: u32| (near(unit) * 255 + unit / 2) / unit == u32::from(alpha);
    let alpha = match alpha {
        0 => String::from("0"),
        _ if is_same(100) => alloc::format!("{:02}", near(100)),
        _ => alloc::format!("{:03}", near(1_000)),
    };
    let alpha = if alpha == "0" { alpha } else { alloc::format!("0.{}", alpha.trim_end_matches('0')) };
    alloc::format!("rgba({red}, {green}, {blue}, {alpha})")
}
