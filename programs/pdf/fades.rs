//! Pinturas que passam de uma cor a outra: a direito, em círculos, por uma conta, ou em
//! bocados de pano esticados entre pontos de cores diferentes.

use alloc::vec::Vec;

use super::book::Book;
use super::ink::{around, soaked, Area, Paper};
use super::inks::Inks;
use super::sums::Sum;
use super::things::{Map, Thing};
use crate::maths::sqrt32;
use crate::shapes::{Matrix, Point};

const MAX_CORNERS: usize = 300_000;
/// Em quantos bocados por lado se parte cada pano.
const PIECES: usize = 12;

pub struct Fade {
    kind: Kind,
    pub back: Option<u32>,
    limits: Option<[f32; 4]>,
}

/// Um ponto e a cor dele: os números, ou só um, para a conta.
#[derive(Clone)]
struct Corner(Point, [f32; 4]);

enum Kind {
    /// De um ponto a outro, com raios se for em círculos, e as cores pelo caminho.
    Along { from: Point, to: Point, radii: Option<(f32, f32)>, is_longer: [bool; 2], colors: Vec<u32> },
    /// Uma cor para cada sítio.
    Sum { matrix: Matrix, area: [f32; 4], sum: Sum, inks: Inks },
    Cloth { corners: Vec<Corner>, sum: Option<Sum>, inks: Inks, span: (f32, f32) },
}

impl Fade {
    pub fn read(book: &Book, thing: &Thing, stock: &Map) -> Option<Fade> {
        let thing = book.get(thing);
        let map = thing.map()?;
        let inks = Inks::read(book, map.raw("ColorSpace"), stock);
        let sum = Sum::read(book, map.raw("Function"));
        let numbers = |name: &str| book.numbers(map.raw(name));
        let kind = match book.look(map, "ShadingType").whole()? {
            1 => Kind::Sum {
                matrix: Matrix(numbers("Matrix").try_into().unwrap_or(Matrix::SAME.0)).undone()?,
                area: numbers("Domain").try_into().unwrap_or([0.0, 1.0, 0.0, 1.0]),
                sum: sum?,
                inks,
            },
            kind @ (2 | 3) => {
                let [start, end] = numbers("Domain").try_into().unwrap_or([0.0, 1.0]);
                let sum = sum?;
                let colors = (0..=255).map(|step| soaked(inks.color(&sum.at(&[start + (end - start) * step as f32 / 255.0])))).collect();
                let is_longer = match book.look(map, "Extend").list().map(|list| list.iter().map(|side| book.get(side) == Thing::Yes(true)).collect::<Vec<_>>()) {
                    Some(sides) if sides.len() == 2 => [sides[0], sides[1]],
                    _ => [false; 2],
                };
                let place = numbers("Coords");
                match (kind, &place[..]) {
                    (2, [ax, ay, bx, by, ..]) => Kind::Along { from: (*ax, *ay), to: (*bx, *by), radii: None, is_longer, colors },
                    (3, [ax, ay, ar, bx, by, br, ..]) => Kind::Along { from: (*ax, *ay), to: (*bx, *by), radii: Some((ar.max(0.0), br.max(0.0))), is_longer, colors },
                    _ => return None,
                }
            }
            kind @ 4..=7 => {
                let data = book.unpack(thing.flow()?);
                let size = |name: &str| book.look(map, name).size().unwrap_or(0).min(32);
                let decode = numbers("Decode");
                let values = if sum.is_some() { 1 } else { inks.count().min(4) };
                if decode.len() < 4 + 2 * values || size("BitsPerCoordinate") == 0 || size("BitsPerComponent") == 0 {
                    return None;
                }
                let mut reader = Reader { data: &data, at: 0, sizes: (size("BitsPerCoordinate"), size("BitsPerComponent"), size("BitsPerFlag")), decode: &decode, values };
                let corners = match kind {
                    4 => reader.free(),
                    5 => reader.grid(book.look(map, "VerticesPerRow").size().filter(|across| *across >= 2)?),
                    kind => reader.patches(kind == 7),
                };
                Kind::Cloth { corners, sum, inks, span: (decode[4], decode[5]) }
            }
            _ => return None,
        };
        let back = numbers("Background");
        let back = if back.is_empty() { None } else { Some(soaked(Inks::read(book, map.raw("ColorSpace"), stock).color(&back))) };
        Some(Fade { kind, back, limits: numbers("BBox").try_into().ok() })
    }

    /// A cor em cada ponto de uma linha do ecrã. `undo` leva do ecrã para as medidas do desenho.
    pub fn row(&self, undo: &Matrix, cloth: Option<&Paper>, x: i32, y: i32, out: &mut [u32]) {
        for (step, dot) in out.iter_mut().enumerate() {
            let at = undo.at(((x + step as i32) as f32 + 0.5, y as f32 + 0.5));
            let is_out = self.limits.is_some_and(|[left, low, right, top]| at.0 < left || at.0 > right || at.1 < low || at.1 > top);
            let color = match (is_out, cloth) {
                (true, _) => 0,
                (_, Some(paper)) => {
                    let (x, inside) = (x + step as i32, paper.area);
                    if x >= inside.0 && x < inside.2 && y >= inside.1 && y < inside.3 { paper.row(y, x, x + 1)[0] } else { 0 }
                }
                _ => self.at(at),
            };
            *dot = if color >> 24 == 0 { self.back.unwrap_or(0) } else { color };
        }
    }

    fn at(&self, (x, y): Point) -> u32 {
        match &self.kind {
            Kind::Along { from, to, radii, is_longer, colors } => {
                let (dx, dy, px, py) = (to.0 - from.0, to.1 - from.1, x - from.0, y - from.1);
                let place = match radii {
                    None => {
                        let long = dx * dx + dy * dy;
                        if long == 0.0 { return 0 }
                        let part = (px * dx + py * dy) / long;
                        if part < 0.0 && !is_longer[0] || part > 1.0 && !is_longer[1] { return 0 }
                        part
                    }
                    Some((first, last)) => {
                        // Dos círculos que passam por este ponto conta o mais adiantado.
                        let dr = last - first;
                        let (a, b, c) = (dx * dx + dy * dy - dr * dr, px * dx + py * dy + first * dr, px * px + py * py - first * first);
                        let fits = |part: f32| (part >= 0.0 || is_longer[0]) && (part <= 1.0 || is_longer[1]) && first + part * dr >= 0.0;
                        let found = if a.abs() < 1e-6 {
                            Some(c / (2.0 * b)).filter(|part| b != 0.0 && fits(*part))
                        } else {
                            let inside = b * b - a * c;
                            if inside < 0.0 { return 0 }
                            let root = sqrt32(inside);
                            let (one, two) = ((b + root) / a, (b - root) / a);
                            [one.max(two), one.min(two)].into_iter().find(|part| fits(*part))
                        };
                        let Some(part) = found else { return 0 };
                        part
                    }
                };
                colors[(place.clamp(0.0, 1.0) * 255.0 + 0.5) as usize]
            }
            Kind::Sum { matrix, area, sum, inks } => {
                let (x, y) = matrix.at((x, y));
                if x < area[0] || x > area[1] || y < area[2] || y > area[3] { 0 } else { soaked(inks.color(&sum.at(&[x, y]))) }
            }
            Kind::Cloth { .. } => 0,
        }
    }

    /// Os panos pintam-se todos de uma vez, numa folha do tamanho do que se vai ver.
    pub fn cloth(&self, matrix: &Matrix, area: Area) -> Option<Paper> {
        if let Kind::Sum { .. } = &self.kind {
            return self.squares(&matrix.undone()?, area);
        }
        let Kind::Cloth { corners, sum, inks, span } = &self.kind else { return None };
        let mut paper = Paper::new(area, 0)?;
        // Com uma conta, as cores todas já feitas.
        let list: Vec<u32> = sum.iter().flat_map(|sum| (0..256).map(|step| soaked(inks.color(&sum.at(&[span.0 + (span.1 - span.0) * step as f32 / 255.0]))))).collect();
        let color = |values: [f32; 4]| match list.is_empty() {
            true => soaked(inks.color(&values[..inks.count().min(4)])),
            false => list[(((values[0] - span.0) / (span.1 - span.0)).clamp(0.0, 1.0) * 255.0 + 0.5) as usize],
        };
        for three in corners.chunks_exact(3) {
            triangle(&mut paper, [0, 1, 2].map(|at| matrix.at(three[at].0)), [0, 1, 2].map(|at| three[at].1), &color);
        }
        Some(paper)
    }

    /// As contas de cada sítio são demoradas: onde a cor muda devagar fazem-se só algumas, e o
    /// resto é o meio-termo entre elas.
    fn squares(&self, undo: &Matrix, area: Area) -> Option<Paper> {
        let mut paper = Paper::new(area, 0)?;
        let width = paper.width();
        let own = |x: i32, y: i32| self.at(undo.at((x as f32 + 0.5, y as f32 + 0.5)));
        let line = |y: i32| -> Vec<u32> { (0..=(area.2 - area.0 + SIDE - 1) / SIDE).map(|step| own(area.0 + step * SIDE, y)).collect() };
        let mut above = line(area.1);
        for top in (area.1..area.3).step_by(SIDE as usize) {
            let below = line(top + SIDE);
            for (step, left) in (area.0..area.2).step_by(SIDE as usize).enumerate() {
                let corners = [above[step], above[step + 1], below[step], below[step + 1]];
                let looks = LOOKS.iter().zip(0..).all(|(x, y)| is_close(own(left + *x as i32, top + y), mixed(corners, *x as u32, y as u32)));
                for y in top..area.3.min(top + SIDE) {
                    let row = &mut paper.dots[(y - area.1) as usize * width..][..width];
                    for x in left..area.2.min(left + SIDE) {
                        row[(x - area.0) as usize] = if looks { mixed(corners, (x - left) as u32, (y - top) as u32) } else { own(x, y) };
                    }
                }
            }
            above = below;
        }
        Some(paper)
    }
}

/// Num quadrado de oito por oito, um ponto por cada linha e cada coluna: assim nem um risco
/// de um ponto de largura escapa.
const LOOKS: [usize; 8] = [0, 4, 7, 5, 2, 6, 1, 3];
const SIDE: i32 = 8;

/// A cor a meio de um quadrado, a partir das dos quatro cantos.
fn mixed(corners: [u32; 4], x: u32, y: u32) -> u32 {
    let weights = [(8 - x) * (8 - y), x * (8 - y), (8 - x) * y, x * y];
    let byte = |shift: u32| (corners.iter().zip(weights).map(|(color, weight)| (color >> shift & 255) * weight).sum::<u32>() + 32) >> 6;
    byte(24) << 24 | byte(16) << 16 | byte(8) << 8 | byte(0)
}

fn is_close(a: u32, b: u32) -> bool {
    [0, 8, 16, 24].iter().all(|shift| (a >> shift & 255).abs_diff(b >> shift & 255) <= 2)
}

/// Enche um triângulo, com as cores dos cantos misturadas conforme a distância.
fn triangle(paper: &mut Paper, [a, b, c]: [Point; 3], values: [[f32; 4]; 3], color: &dyn Fn([f32; 4]) -> u32) {
    let twice = (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1);
    if twice.abs() < 1e-6 {
        return;
    }
    let bounds = [a.0.min(b.0).min(c.0), a.1.min(b.1).min(c.1), a.0.max(b.0).max(c.0), a.1.max(b.1).max(c.1)];
    let area = super::ink::meet(around(&Matrix::SAME, bounds), paper.area);
    if super::ink::is_empty(area) {
        return;
    }
    let width = paper.width();
    let is_flat = values[0] == values[1] && values[1] == values[2];
    let plain = color(values[0]);
    for y in area.1..area.3 {
        for x in area.0..area.2 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let v = ((px - a.0) * (c.1 - a.1) - (c.0 - a.0) * (py - a.1)) / twice;
            let w = ((b.0 - a.0) * (py - a.1) - (px - a.0) * (b.1 - a.1)) / twice;
            let u = 1.0 - v - w;
            // Uma folga pequena, para não ficarem riscos entre dois que se tocam.
            if u < -0.01 || v < -0.01 || w < -0.01 {
                continue;
            }
            let own = if is_flat { plain } else { color(core::array::from_fn(|at| u * values[0][at] + v * values[1][at] + w * values[2][at])) };
            paper.dots[(y - paper.area.1) as usize * width + (x - paper.area.0) as usize] = own;
        }
    }
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    /// Quantos bits tem cada medida, cada cor e cada marca.
    sizes: (usize, usize, usize),
    decode: &'a [f32],
    values: usize,
}

impl Reader<'_> {
    fn bits(&mut self, count: usize) -> Option<u32> {
        let mut out = 0u64;
        if self.at + count > 8 * self.data.len() {
            return None;
        }
        for at in self.at..self.at + count {
            out = out << 1 | u64::from(self.data[at / 8] >> (7 - at % 8) & 1);
        }
        self.at += count;
        Some(out as u32)
    }

    fn value(&mut self, size: usize, at: usize) -> Option<f32> {
        let most = ((1u64 << size) - 1) as f32;
        let part = self.bits(size)? as f32 / most;
        Some(self.decode[2 * at] + part * (self.decode[2 * at + 1] - self.decode[2 * at]))
    }

    fn point(&mut self) -> Option<Point> {
        Some((self.value(self.sizes.0, 0)?, self.value(self.sizes.0, 1)?))
    }

    fn color(&mut self) -> Option<[f32; 4]> {
        let mut out = [0.0; 4];
        for at in 0..self.values {
            out[at] = self.value(self.sizes.1, 2 + at)?;
        }
        Some(out)
    }

    fn round(&mut self) {
        self.at = self.at.next_multiple_of(8);
    }

    /// Triângulos soltos, ou que aproveitam dois cantos do anterior.
    fn free(&mut self) -> Vec<Corner> {
        let mut out: Vec<Corner> = Vec::new();
        while let Some(flag) = self.bits(self.sizes.2) {
            let one = |reader: &mut Self| {
                let corner = Corner(reader.point()?, reader.color()?);
                reader.round();
                Some(corner)
            };
            let Some(corner) = one(self) else { break };
            let last = out.len();
            match flag & 3 {
                0 => {
                    let next = |reader: &mut Self| {
                        reader.bits(reader.sizes.2)?;
                        one(reader)
                    };
                    let (Some(second), Some(third)) = (next(self), next(self)) else { break };
                    out.extend([corner, second, third]);
                }
                flag if last >= 3 => {
                    let (a, b) = (out[if flag == 1 { last - 2 } else { last - 3 }].clone(), out[last - 1].clone());
                    out.extend([a, b, corner]);
                }
                _ => break,
            }
            if out.len() > MAX_CORNERS {
                break;
            }
        }
        out
    }

    fn grid(&mut self, across: usize) -> Vec<Corner> {
        let mut all = Vec::new();
        while let (Some(point), Some(color)) = (self.point(), self.color()) {
            all.push(Corner(point, color));
            self.round();
            if all.len() > MAX_CORNERS / 6 {
                break;
            }
        }
        squares(&all, across)
    }

    /// Panos com quatro lados curvos. Podem aproveitar um lado do anterior.
    fn patches(&mut self, has_middle: bool) -> Vec<Corner> {
        let mut out = Vec::new();
        let mut last: Option<([Point; 12], [[f32; 4]; 4])> = None;
        while let Some(flag) = self.bits(self.sizes.2) {
            let mut read = || {
                let (mut edge, mut colors) = ([(0.0, 0.0); 12], [[0.0; 4]; 4]);
                let kept = match (flag & 3, last) {
                    (0, _) => 0,
                    (flag, Some((old, tones))) => {
                        let from = 3 * flag as usize;
                        (0..4).for_each(|at| edge[at] = old[(from + at) % 12]);
                        (colors[0], colors[1]) = (tones[flag as usize], tones[(flag as usize + 1) % 4]);
                        4
                    }
                    _ => return None,
                };
                for point in &mut edge[kept..] {
                    *point = self.point()?;
                }
                let mut middle = [(0.0, 0.0); 4];
                if has_middle {
                    for point in &mut middle {
                        *point = self.point()?;
                    }
                }
                for color in &mut colors[kept / 2..] {
                    *color = self.color()?;
                }
                Some((edge, middle, colors))
            };
            let Some((edge, middle, colors)) = read() else { break };
            self.round();
            last = Some((edge, colors));
            out.extend(patch(&edge, has_middle.then_some(&middle), &colors));
            if out.len() > MAX_CORNERS {
                break;
            }
        }
        out
    }
}

/// Dois triângulos por cada quadrado de uma rede.
fn squares(all: &[Corner], across: usize) -> Vec<Corner> {
    let mut out = Vec::new();
    for y in 1..all.len() / across {
        for x in 1..across {
            let get = |x: usize, y: usize| all[y * across + x].clone();
            out.extend([get(x - 1, y - 1), get(x, y - 1), get(x - 1, y), get(x, y - 1), get(x - 1, y), get(x, y)]);
        }
    }
    out
}

fn patch(edge: &[Point; 12], middle: Option<&[Point; 4]>, colors: &[[f32; 4]; 4]) -> Vec<Corner> {
    let e = edge;
    // Os dezasseis pontos, em quatro linhas de quatro; os lados vêm à volta.
    let mut net = [[e[0], e[1], e[2], e[3]], [e[11], (0.0, 0.0), (0.0, 0.0), e[4]], [e[10], (0.0, 0.0), (0.0, 0.0), e[5]], [e[9], e[8], e[7], e[6]]];
    match middle {
        Some(m) => (net[1][1], net[1][2], net[2][2], net[2][1]) = (m[0], m[1], m[2], m[3]),
        None => {
            // Os de dentro tiram-se dos lados.
            let own = |a: usize, b: usize| {
                let (side_a, side_b) = (if a == 1 { 0 } else { 3 }, if b == 1 { 0 } else { 3 });
                let (other_a, other_b) = (3 - side_a, 3 - side_b);
                let pick = |f: fn(&Point) -> f32| {
                    (-4.0 * f(&net[side_a][side_b]) + 6.0 * (f(&net[side_a][b]) + f(&net[a][side_b])) - 2.0 * (f(&net[side_a][other_b]) + f(&net[other_a][side_b]))
                        + 3.0 * (f(&net[other_a][b]) + f(&net[a][other_b]))
                        - f(&net[other_a][other_b]))
                        / 9.0
                };
                (pick(|point| point.0), pick(|point| point.1))
            };
            let inner = [own(1, 1), own(1, 2), own(2, 1), own(2, 2)];
            (net[1][1], net[1][2], net[2][1], net[2][2]) = (inner[0], inner[1], inner[2], inner[3]);
        }
    }
    let weights = |t: f32| {
        let s = 1.0 - t;
        [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t]
    };
    let mut all = Vec::with_capacity((PIECES + 1) * (PIECES + 1));
    for down in 0..=PIECES {
        for along in 0..=PIECES {
            let (u, v) = (down as f32 / PIECES as f32, along as f32 / PIECES as f32);
            let (a, b) = (weights(u), weights(v));
            let mut point = (0.0, 0.0);
            for (row, a) in net.iter().zip(a) {
                for (own, b) in row.iter().zip(b) {
                    point = (point.0 + a * b * own.0, point.1 + a * b * own.1);
                }
            }
            let color = core::array::from_fn(|at| (1.0 - u) * ((1.0 - v) * colors[0][at] + v * colors[1][at]) + u * ((1.0 - v) * colors[3][at] + v * colors[2][at]));
            all.push(Corner(point, color));
        }
    }
    squares(&all, PIECES + 1)
}
