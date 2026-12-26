//! Os desenhos das letras: curvas de dois pontos nos TTF (`glyf`), que podem mudar com a
//! grossura (`gvar`), e pequenos programas nos OTF (`CFF`).

use alloc::vec::Vec;

use super::pairs::weigh;
use super::woff::{Reader, Tables};
use crate::shapes::{Point, Tracer};

/// Quantas letras pode ter uma lá dentro, umas dentro das outras.
const MAX_DEPTH: usize = 6;
const MAX_POINTS: usize = 20_000;

/// Uma letra ainda por desenhar: os pontos, se estão na linha, e onde acaba cada volta.
#[derive(Default)]
pub struct Shape {
    points: Vec<(f32, f32, bool)>,
    ends: Vec<usize>,
}

/// Onde está o desenho de uma letra. Vazio se for um espaço.
fn place(tables: &Tables, glyph: u16) -> Option<&[u8]> {
    let is_long = *tables.get(b"head")?.get(51)? != 0;
    let (loca, glyph) = (tables.get(b"loca")?, usize::from(glyph));
    let at = |index: usize| {
        if is_long {
            Reader::new(loca, 4 * index).u32().map(|at| at as usize)
        } else {
            Reader::new(loca, 2 * index).u16().map(|at| 2 * usize::from(at))
        }
    };
    tables.get(b"glyf")?.get(at(glyph)?..at(glyph + 1)?)
}

/// Lê uma letra de um TTF, na grossura `coords`. Soma a `wider` o que ela alarga com isso.
pub fn read(tables: &Tables, coords: &[f32], glyph: u16, depth: usize, wider: &mut f32) -> Option<Shape> {
    let data = place(tables, glyph)?;
    let mut shape = Shape::default();
    if data.is_empty() {
        // Um espaço também pode mudar de largura.
        *wider = moves(tables, coords, glyph, &[(0.0, 0.0); 4], &[]).map_or(0.0, |moved| moved[1].0 - moved[0].0);
        return Some(shape);
    }
    let mut reader = Reader::new(data, 0);
    let count = reader.i16()?;
    reader.at = 10;
    if count < 0 {
        return joined(tables, coords, glyph, reader, depth, wider);
    }
    for _ in 0..count {
        shape.ends.push(usize::from(reader.u16()?) + 1);
    }
    let total = shape.ends.last().copied().unwrap_or(0);
    if total > MAX_POINTS || shape.ends.windows(2).any(|pair| pair[0] > pair[1]) {
        return None;
    }
    let skip = reader.u16()?;
    reader.take(skip.into())?;
    let mut flags = Vec::with_capacity(total);
    while flags.len() < total {
        let flag = reader.u8()?;
        let times = if flag & 8 != 0 { usize::from(reader.u8()?) + 1 } else { 1 };
        flags.resize((flags.len() + times).min(total), flag);
    }
    let mut line = |short: u8, same: u8| {
        let mut at = 0i32;
        flags
            .iter()
            .map(|flag| {
                at += match (flag & short != 0, flag & same != 0) {
                    (true, is_more) => i32::from(reader.u8()?) * if is_more { 1 } else { -1 },
                    (false, true) => 0,
                    (false, false) => reader.i16()?.into(),
                };
                Some(at as f32)
            })
            .collect::<Option<Vec<f32>>>()
    };
    let (across, up) = (line(2, 16)?, line(4, 32)?);
    shape.points = across.into_iter().zip(up).zip(&flags).map(|((x, y), flag)| (x, y, flag & 1 != 0)).collect();
    let mut points: Vec<Point> = shape.points.iter().map(|(x, y, _)| (*x, *y)).collect();
    points.resize(total + 4, (0.0, 0.0));
    if let Some(moved) = moves(tables, coords, glyph, &points, &shape.ends) {
        shape.points.iter_mut().zip(&moved).for_each(|(point, by)| (point.0, point.1) = (point.0 + by.0, point.1 + by.1));
        *wider = moved[total + 1].0 - moved[total].0;
    }
    Some(shape)
}

/// Uma letra feita de outras, cada uma no seu sítio.
fn joined(tables: &Tables, coords: &[f32], glyph: u16, mut reader: Reader<'_>, depth: usize, wider: &mut f32) -> Option<Shape> {
    if depth >= MAX_DEPTH {
        return None;
    }
    let mut parts = Vec::new();
    loop {
        let (flags, inner) = (reader.u16()?, reader.u16()?);
        let (a, b) = if flags & 1 != 0 { (reader.i16()?, reader.i16()?) } else { (i16::from(reader.u8()? as i8), i16::from(reader.u8()? as i8)) };
        let mut part = || reader.i16().map(|value| f32::from(value) / 16384.0);
        let matrix = if flags & 0x08 != 0 {
            let scale = part()?;
            [scale, 0.0, 0.0, scale]
        } else if flags & 0x40 != 0 {
            [part()?, 0.0, 0.0, part()?]
        } else if flags & 0x80 != 0 {
            [part()?, part()?, part()?, part()?]
        } else {
            [1.0, 0.0, 0.0, 1.0]
        };
        parts.push((flags, inner, (f32::from(a), f32::from(b)), matrix));
        if flags & 0x20 == 0 || parts.len() > 64 {
            break;
        }
    }
    let mut points: Vec<Point> = parts.iter().map(|part| part.2).collect();
    points.resize(parts.len() + 4, (0.0, 0.0));
    let ends: Vec<usize> = (1..=parts.len()).collect();
    let moved = moves(tables, coords, glyph, &points, &ends);
    if let Some(moved) = &moved {
        *wider = moved[parts.len() + 1].0 - moved[parts.len()].0;
    }
    let mut whole = Shape::default();
    for (at, (flags, inner, by, [a, b, c, d])) in parts.into_iter().enumerate() {
        // A largura é a da letra toda, e não a das partes.
        let part = read(tables, coords, inner, depth + 1, &mut 0.0)?;
        let turned = part.points.iter().map(|(x, y, is_on)| (a * x + c * y, b * x + d * y, *is_on)).collect::<Vec<_>>();
        let (dx, dy) = if flags & 2 != 0 {
            let more = moved.as_ref().map_or((0.0, 0.0), |moved| moved[at]);
            (by.0 + more.0, by.1 + more.1)
        } else {
            // Encosta um ponto desta a um ponto do que já lá está.
            let (to, from) = (whole.points.get(by.0 as usize)?, turned.get(by.1 as usize)?);
            (to.0 - from.0, to.1 - from.1)
        };
        let before = whole.points.len();
        whole.points.extend(turned.into_iter().map(|(x, y, is_on)| (x + dx, y + dy, is_on)));
        whole.ends.extend(part.ends.iter().map(|end| end + before));
        if whole.points.len() > MAX_POINTS {
            return None;
        }
    }
    Some(whole)
}

impl Shape {
    pub fn trace(&self, tracer: &mut Tracer) {
        let mut from = 0;
        for end in &self.ends {
            let points = self.points.get(from..*end).unwrap_or(&[]);
            from = *end;
            if points.len() < 2 {
                continue;
            }
            let middle = |a: &(f32, f32, bool), b: &(f32, f32, bool)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let count = points.len();
            // Entre dois pontos fora da linha há sempre um nela, a meio, que não vem escrito.
            let first = points.iter().position(|point| point.2);
            let start = first.map_or_else(|| middle(&points[0], &points[count - 1]), |at| (points[at].0, points[at].1));
            tracer.go(start);
            let from = first.map_or(0, |at| at + 1);
            let steps = if first.is_some() { count - 1 } else { count };
            let mut pull: Option<&(f32, f32, bool)> = None;
            for step in 0..steps {
                let point = &points[(from + step) % count];
                match (pull, point.2) {
                    (None, true) => tracer.line((point.0, point.1)),
                    (Some(old), true) => tracer.bend((old.0, old.1), (point.0, point.1)),
                    (Some(old), false) => tracer.bend((old.0, old.1), middle(old, point)),
                    (None, false) => {}
                }
                pull = Some(point).filter(|point| !point.2);
            }
            if let Some(old) = pull {
                tracer.bend((old.0, old.1), start);
            }
            tracer.close();
        }
    }
}

/// Que pontos mudam. Nada quer dizer todos.
fn numbers(reader: &mut Reader<'_>) -> Option<Option<Vec<usize>>> {
    let first = usize::from(reader.u8()?);
    let count = if first & 0x80 != 0 { (first & 0x7f) << 8 | usize::from(reader.u8()?) } else { first };
    if count == 0 {
        return Some(None);
    }
    let mut all = Vec::with_capacity(count);
    let mut at = 0usize;
    while all.len() < count {
        let run = reader.u8()?;
        for _ in 0..(run & 0x7f) + 1 {
            at += if run & 0x80 != 0 { usize::from(reader.u16()?) } else { usize::from(reader.u8()?) };
            all.push(at);
        }
    }
    all.truncate(count);
    Some(Some(all))
}

fn changes(reader: &mut Reader<'_>, count: usize) -> Option<Vec<f32>> {
    let mut all = Vec::with_capacity(count);
    while all.len() < count {
        let run = reader.u8()?;
        for _ in 0..(run & 0x3f) + 1 {
            all.push(match run & 0xc0 {
                0x80 => 0.0,
                0x40 => reader.i16()?.into(),
                _ => f32::from(reader.u8()? as i8),
            });
        }
    }
    all.truncate(count);
    Some(all)
}

/// Quanto se mexe cada ponto nesta grossura. Os quatro últimos não são da letra: dizem onde
/// ela começa e acaba. Nada se a letra for sempre igual.
fn moves(tables: &Tables, coords: &[f32], glyph: u16, points: &[Point], ends: &[usize]) -> Option<Vec<Point>> {
    if coords.iter().all(|coord| *coord == 0.0) {
        return None;
    }
    let data = tables.get(b"gvar")?;
    let mut head = Reader::new(data, 4);
    let (axes, shared, shared_at, count, flags, start) =
        (usize::from(head.u16()?), usize::from(head.u16()?), head.u32()? as usize, head.u16()?, head.u16()?, head.u32()? as usize);
    if axes != coords.len() || glyph >= count {
        return None;
    }
    let place = |index: usize| {
        if flags & 1 != 0 {
            Reader::new(data, 20 + 4 * index).u32().map(|at| at as usize)
        } else {
            Reader::new(data, 20 + 2 * index).u16().map(|at| 2 * usize::from(at))
        }
    };
    let own = data.get(start + place(glyph.into())?..start + place(usize::from(glyph) + 1)?).filter(|own| !own.is_empty())?;
    let mut list = Reader::new(own, 0);
    let count = list.u16()?;
    let mut body = Reader::new(own, list.u16()?.into());
    let common = if count & 0x8000 != 0 { numbers(&mut body)? } else { None };
    let mut out = alloc::vec![(0.0f32, 0.0f32); points.len()];
    let tuple = |reader: &mut Reader<'_>| (0..axes).map(|_| reader.i16().map(|value| f32::from(value) / 16384.0)).collect::<Option<Vec<f32>>>();
    for _ in 0..count & 0x0fff {
        let (size, index) = (usize::from(list.u16()?), list.u16()?);
        let peak = if index & 0x8000 != 0 {
            tuple(&mut list)?
        } else {
            let index = usize::from(index & 0x0fff);
            tuple(&mut Reader::new(data, shared_at + 2 * axes * Some(index).filter(|index| *index < shared)?))?
        };
        let between = if index & 0x4000 != 0 { Some((tuple(&mut list)?, tuple(&mut list)?)) } else { None };
        let mut inside = Reader::new(own, body.at);
        body.at += size;
        // Quanto conta esta mudança no sítio onde se está.
        let mut part = 1.0;
        for (axis, coord) in coords.iter().enumerate() {
            let peak = peak[axis];
            let (from, to) = between.as_ref().map_or((peak.min(0.0), peak.max(0.0)), |(from, to)| (from[axis], to[axis]));
            part *= weigh(*coord, from, peak, to);
        }
        if part == 0.0 {
            continue;
        }
        let private = if index & 0x2000 != 0 { Some(numbers(&mut inside)?) } else { None };
        let chosen = private.as_ref().unwrap_or(&common);
        let many = chosen.as_ref().map_or(points.len(), Vec::len);
        let (across, up) = (changes(&mut inside, many)?, changes(&mut inside, many)?);
        let Some(chosen) = chosen else {
            out.iter_mut().zip(across.iter().zip(&up)).for_each(|(point, (x, y))| *point = (point.0 + x * part, point.1 + y * part));
            continue;
        };
        let mut moved: Vec<Option<Point>> = alloc::vec![None; points.len()];
        for (at, (x, y)) in chosen.iter().zip(across.iter().zip(&up)) {
            if let Some(place) = moved.get_mut(*at) {
                *place = Some((*x, *y));
            }
        }
        follow(points, ends, &mut moved);
        out.iter_mut().zip(&moved).for_each(|(point, by)| *point = by.map_or(*point, |(x, y)| (point.0 + x * part, point.1 + y * part)));
    }
    Some(out)
}

/// Os pontos de que nada se disse vão atrás dos vizinhos que se mexeram na mesma volta.
fn follow(points: &[Point], ends: &[usize], moved: &mut [Option<Point>]) {
    let mut from = 0;
    for end in ends {
        let (first, count) = (from, end - from);
        from = *end;
        let known: Vec<usize> = (0..count).filter(|at| moved[first + at].is_some()).collect();
        if known.is_empty() || known.len() == count {
            continue;
        }
        for (at, before) in known.iter().enumerate() {
            let after = known[(at + 1) % known.len()];
            let (a, b) = (first + before, first + after);
            let (Some(move_a), Some(move_b)) = (moved[a], moved[b]) else { continue };
            let gap = if known.len() == 1 { count - 1 } else { (after + count - before) % count - 1 };
            for step in 1..=gap {
                let own = first + (before + step) % count;
                let along = |at: f32, a: f32, b: f32, move_a: f32, move_b: f32| {
                    let (low, high, move_low, move_high) = if a <= b { (a, b, move_a, move_b) } else { (b, a, move_b, move_a) };
                    match at {
                        _ if low == high => if move_a == move_b { move_a } else { 0.0 },
                        at if at <= low => move_low,
                        at if at >= high => move_high,
                        at => move_low + (at - low) / (high - low) * (move_high - move_low),
                    }
                };
                let point = points[own];
                moved[own] = Some((
                    along(point.0, points[a].0, points[b].0, move_a.0, move_b.0),
                    along(point.1, points[a].1, points[b].1, move_a.1, move_b.1),
                ));
            }
        }
    }
}
