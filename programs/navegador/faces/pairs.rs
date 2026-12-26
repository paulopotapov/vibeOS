//! O que muda numa letra por causa das vizinhas: `GSUB` troca várias por uma só (é assim que a
//! palavra "menu" vira um desenho nas letras de ícones), e `GPOS` ou `kern` chega umas às outras.

use alloc::vec::Vec;

use super::woff::{Reader, Tables};

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Reader::new(data, at).u16().map(usize::from)
}

/// Uma regra: de que espécie é e onde está.
pub type Rule = (u16, usize);

/// As regras que as línguas de cá usam para estes fins, nesta grossura.
pub fn rules(data: &[u8], wanted: &[&[u8; 4]], coords: &[f32]) -> Vec<Rule> {
    find(data, wanted, coords).unwrap_or_default()
}

/// Os fins que nesta grossura se cumprem de outra maneira: qual, e onde está a outra.
fn others(data: &[u8], coords: &[f32]) -> Option<Vec<(usize, usize)>> {
    let long = |at: usize| Reader::new(data, at).u32().map(|at| at as usize);
    let own = long(10).filter(|own| u16_at(data, 2) == Some(1) && *own != 0)?;
    for index in 0..long(own + 4)? {
        let set = own + long(own + 8 + 8 * index)?;
        let fits = |index: usize| {
            let at = set + long(set + 2 + 4 * index)?;
            let edge = |at: usize| Reader::new(data, at).i16().map(|value| f32::from(value) / 16384.0);
            let coord = *coords.get(u16_at(data, at + 2)?)?;
            Some(u16_at(data, at)? == 1 && edge(at + 4)? <= coord && coord <= edge(at + 6)?)
        };
        if (0..u16_at(data, set)?).all(|index| fits(index) == Some(true)) {
            let list = own + long(own + 12 + 8 * index)?;
            return (0..u16_at(data, list + 4)?).map(|index| Some((u16_at(data, list + 6 + 6 * index)?, list + long(list + 8 + 6 * index)?))).collect();
        }
    }
    None
}

fn find(data: &[u8], wanted: &[&[u8; 4]], coords: &[f32]) -> Option<Vec<Rule>> {
    let others = others(data, coords).unwrap_or_default();
    let (scripts, features, lookups) = (u16_at(data, 4)?, u16_at(data, 6)?, u16_at(data, 8)?);
    let named = |tag: &[u8; 4]| {
        let count = u16_at(data, scripts)?;
        let at = (0..count).map(|index| scripts + 2 + 6 * index).find(|at| data.get(*at..at + 4) == Some(tag))?;
        Some(scripts + u16_at(data, at + 4)?)
    };
    let script = named(b"latn").or_else(|| named(b"DFLT")).or_else(|| Some(scripts + u16_at(data, scripts + 6)?).filter(|_| u16_at(data, scripts).is_some_and(|count| count > 0)))?;
    let mut language = script + u16_at(data, script)?;
    if language == script {
        // Não diz o que vale para todas as línguas: serve a primeira.
        language = script + u16_at(data, script + 8)?;
    }
    let count = u16_at(data, language + 4)?;
    let mut chosen = Vec::new();
    for index in 0..count {
        let feature = u16_at(data, language + 6 + 2 * index)?;
        let at = features + 2 + 6 * feature;
        let Some(tag) = data.get(at..at + 4) else { continue };
        if !wanted.iter().any(|wanted| &wanted[..] == tag) {
            continue;
        }
        let other = others.iter().find(|(number, _)| *number == feature).map(|(_, at)| *at);
        let feature = other.unwrap_or(features + u16_at(data, at + 4)?);
        for index in 0..u16_at(data, feature + 2)? {
            chosen.push(u16_at(data, feature + 4 + 2 * index)?);
        }
    }
    chosen.sort_unstable();
    chosen.dedup();
    let mut rules = Vec::new();
    for lookup in chosen {
        let Some(at) = u16_at(data, lookups + 2 + 2 * lookup).map(|at| lookups + at) else { continue };
        let kind = u16_at(data, at)?;
        for index in 0..u16_at(data, at + 4)? {
            let mut own = at + u16_at(data, at + 6 + 2 * index)?;
            let mut kind = kind;
            // Algumas só dizem que a regra a sério está mais longe.
            if u16_at(data, own) == Some(1) && (kind == 7 && wanted[0] != b"kern" || kind == 9 && wanted[0] == b"kern") {
                kind = u16_at(data, own + 2)?;
                own += Reader::new(data, own + 4).u32()? as usize;
            }
            // O número da regra fica à parte: das várias tabelas de uma, só vale a primeira que serve.
            rules.push(((lookup as u16) << 4 | kind as u16 & 15, own));
        }
    }
    Some(rules)
}

/// Em que lugar está esta letra na lista de letras de uma regra.
fn covered(data: &[u8], at: usize, glyph: u16) -> Option<usize> {
    let glyph = usize::from(glyph);
    let count = u16_at(data, at + 2)?;
    let size = if u16_at(data, at)? == 1 { 2 } else { 6 };
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = (low + high) / 2;
        let own = at + 4 + size * middle;
        let first = u16_at(data, own)?;
        let last = if size == 2 { first } else { u16_at(data, own + 2)? };
        match glyph {
            _ if glyph < first => high = middle,
            _ if glyph > last => low = middle + 1,
            _ if size == 2 => return Some(middle),
            _ => return Some(u16_at(data, own + 4)? + glyph - first),
        }
    }
    None
}

/// A que grupo pertence uma letra. As que não vêm na lista são do zero.
fn class(data: &[u8], at: usize, glyph: u16) -> Option<usize> {
    let glyph = usize::from(glyph);
    if u16_at(data, at)? == 1 {
        let (first, count) = (u16_at(data, at + 2)?, u16_at(data, at + 4)?);
        return if (first..first + count).contains(&glyph) { u16_at(data, at + 6 + 2 * (glyph - first)) } else { Some(0) };
    }
    let (mut low, mut high) = (0, u16_at(data, at + 2)?);
    while low < high {
        let middle = (low + high) / 2;
        let own = at + 4 + 6 * middle;
        match glyph {
            _ if glyph < u16_at(data, own)? => high = middle,
            _ if glyph > u16_at(data, own + 2)? => low = middle + 1,
            _ => return u16_at(data, own + 4),
        }
    }
    Some(0)
}

/// Troca letras por outras. Cada uma traz quantas letras do texto representa.
pub fn swap(data: &[u8], rules: &[Rule], glyphs: &mut Vec<(u16, usize)>) {
    let mut from = 0;
    while from < rules.len() {
        let same = rules[from..].iter().take_while(|rule| rule.0 == rules[from].0).count();
        let own = &rules[from..from + same];
        from += same;
        let mut at = 0;
        while at < glyphs.len() {
            own.iter().find_map(|(kind, place)| change(data, kind & 15, *place, glyphs, at));
            at += 1;
        }
    }
}

fn change(data: &[u8], kind: u16, place: usize, glyphs: &mut Vec<(u16, usize)>, at: usize) -> Option<()> {
    let glyph = glyphs[at].0;
    let index = covered(data, place + u16_at(data, place + 2)?, glyph)?;
    match kind {
        1 => {
            glyphs[at].0 = match u16_at(data, place)? {
                1 => glyph.wrapping_add(u16_at(data, place + 4)? as u16),
                _ => u16_at(data, place + 6 + 2 * index)? as u16,
            };
            Some(())
        }
        4 => {
            let set = place + u16_at(data, place + 6 + 2 * index)?;
            for index in 0..u16_at(data, set)? {
                let own = set + u16_at(data, set + 2 + 2 * index)?;
                let count = u16_at(data, own + 2)?;
                let is_it = count > 0 && (1..count).all(|step| glyphs.get(at + step).is_some_and(|other| u16_at(data, own + 2 + 2 * step) == Some(other.0.into())));
                if is_it {
                    let letters = glyphs[at..at + count].iter().map(|one| one.1).sum();
                    glyphs.splice(at..at + count, [(u16_at(data, own)? as u16, letters)]);
                    return Some(());
                }
            }
            None
        }
        _ => None,
    }
}

/// Quanto muda um número nesta grossura. `at` é onde a regra diz qual é a mudança, na `GDEF`.
fn change_of(tables: &Tables, coords: &[f32], data: &[u8], at: usize) -> Option<f32> {
    let (outer, inner) = (u16_at(data, at)?, u16_at(data, at + 2)?);
    if u16_at(data, at + 4)? != 0x8000 || coords.iter().all(|coord| *coord == 0.0) {
        return None;
    }
    let data = tables.get(b"GDEF")?;
    let long = |at: usize| Reader::new(data, at).u32().map(|at| at as usize);
    let store = long(14).filter(|at| *at != 0 && u16_at(data, 2) >= Some(3))?;
    let regions = store + long(store + 2)?;
    let axes = u16_at(data, regions)?;
    let own = store + long(store + 8 + 4 * outer)?;
    let (words, count) = (u16_at(data, own + 2)?, u16_at(data, own + 4)?);
    let (big, small) = if words & 0x8000 != 0 { (4, 2) } else { (2, 1) };
    let words = words & 0x7fff;
    let mut row = Reader::new(data, own + 6 + 2 * count + inner * (words * big + count.checked_sub(words)? * small));
    let mut total = 0.0;
    for index in 0..count {
        let value = match if index < words { big } else { small } {
            4 => row.u32()? as i32 as f32,
            2 => row.i16()?.into(),
            _ => f32::from(row.u8()? as i8),
        };
        let mut region = Reader::new(data, regions + 4 + 6 * axes * u16_at(data, own + 6 + 2 * index)?);
        let mut part = 1.0;
        for coord in coords.iter().take(axes) {
            let [from, peak, to] = [region.i16()?, region.i16()?, region.i16()?].map(|value| f32::from(value) / 16384.0);
            part *= weigh(*coord, from, peak, to);
        }
        total += value * part;
    }
    Some(total)
}

/// Quanto conta, de 0 a 1, uma mudança que está no máximo em `peak`.
pub fn weigh(coord: f32, from: f32, peak: f32, to: f32) -> f32 {
    match coord {
        _ if peak == 0.0 || coord == peak => 1.0,
        _ if coord <= from || coord >= to => 0.0,
        _ if coord < peak => (coord - from) / (peak - from),
        _ => (to - coord) / (to - peak),
    }
}

/// Quanto se chega uma letra à seguinte.
pub fn kern(tables: &Tables, coords: &[f32], rules: &[Rule], a: u16, b: u16) -> f32 {
    let Some(data) = tables.get(b"GPOS") else { return 0.0 };
    let mut total = 0.0;
    let mut done = None;
    for (rule, place) in rules {
        if done == Some(rule >> 4) || rule & 15 != 2 {
            continue;
        }
        if let Some(value) = pair(tables, coords, data, *place, a, b) {
            total += value;
            done = Some(rule >> 4);
        }
    }
    total
}

fn pair(tables: &Tables, coords: &[f32], data: &[u8], place: usize, a: u16, b: u16) -> Option<f32> {
    let index = covered(data, place + u16_at(data, place + 2)?, a)?;
    let (first, second) = (u16_at(data, place + 4)? as u16, u16_at(data, place + 6)? as u16);
    let size = 2 * (first.count_ones() + second.count_ones()) as usize;
    // De tudo o que pode vir, só interessa o que muda na largura da primeira.
    let part = |bit: u16| 2 * (first & (bit - 1)).count_ones() as usize;
    let read = |at: usize, base: usize| {
        let value = if first & 4 != 0 { Reader::new(data, at + part(4)).i16()?.into() } else { 0.0 };
        let more = u16_at(data, at + part(0x40)).filter(|more| first & 0x40 != 0 && *more != 0);
        Some(value + more.and_then(|more| change_of(tables, coords, data, base + more)).unwrap_or(0.0))
    };
    if u16_at(data, place)? == 1 {
        let set = place + u16_at(data, place + 10 + 2 * index)?;
        let (mut low, mut high) = (0, u16_at(data, set)?);
        while low < high {
            let middle = (low + high) / 2;
            let own = set + 2 + (2 + size) * middle;
            match u16_at(data, own)?.cmp(&b.into()) {
                core::cmp::Ordering::Greater => high = middle,
                core::cmp::Ordering::Less => low = middle + 1,
                core::cmp::Ordering::Equal => return read(own + 2, set),
            }
        }
        return None;
    }
    let (row, column) = (class(data, place + u16_at(data, place + 8)?, a)?, class(data, place + u16_at(data, place + 10)?, b)?);
    let columns = u16_at(data, place + 14)?;
    if row >= u16_at(data, place + 12)? || column >= columns {
        return None;
    }
    read(place + 16 + size * (row * columns + column), place)
}

/// O mesmo, nas letras mais antigas.
pub fn old_kern(tables: &Tables, a: u16, b: u16) -> f32 {
    let find = || {
        let data = tables.get(b"kern")?;
        let mut at = 4;
        for _ in 0..u16_at(data, 2).filter(|_| u16_at(data, 0) == Some(0))? {
            let (len, kind) = (u16_at(data, at + 2)?, u16_at(data, at + 4)?);
            if kind & 0xff07 == 1 {
                let wanted = u32::from(a) << 16 | u32::from(b);
                let (mut low, mut high) = (0, u16_at(data, at + 6)?);
                while low < high {
                    let middle = (low + high) / 2;
                    let mut own = Reader::new(data, at + 14 + 6 * middle);
                    match own.u32()?.cmp(&wanted) {
                        core::cmp::Ordering::Greater => high = middle,
                        core::cmp::Ordering::Less => low = middle + 1,
                        core::cmp::Ordering::Equal => return own.i16().map(f32::from),
                    }
                }
            }
            at += len;
        }
        None
    };
    find().unwrap_or(0.0)
}
