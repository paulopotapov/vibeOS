//! Por onde se parte uma página comprida para caber em folhas de papel, sem cortar linhas nem
//! imagens a meio, e que ligações e capítulos ficam em cada uma.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use super::bend;
use super::html::Document;
use super::page::{self, Area, Kind, Layout};

/// O que a página pede ao papel, além do que já se vê.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fold {
    /// Começa uma folha antes, ou depois.
    pub before: bool,
    pub after: bool,
    /// Não se deve partir.
    pub is_whole: bool,
}

/// Um bocado que não se quer partir: de onde a onde, e se partir é mesmo mau.
type Span = (i32, i32, bool);

/// Onde se vê isto na página.
fn seen(layout: &Layout, area: Area, inner: u32) -> Area {
    layout.seen(area, bend::NEAR, inner, 0)
}

fn spans(document: &Document, layout: &Layout, tall: i32) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    for item in layout.items.iter().filter(|item| item.pin == 0) {
        let place = seen(layout, Area { x: item.x, y: item.y, w: item.w, h: item.h }, item.bend);
        let (top, bottom) = (place.y, place.y + place.h);
        match &item.kind {
            Kind::Text { .. } | Kind::Picture(_) | Kind::Field(_) | Kind::Dot(_) => spans.push((top, bottom, true)),
            Kind::Panel(_) | Kind::Fill(_) if place.h > 8 && place.h <= tall / 2 => spans.push((top, bottom, false)),
            _ => {}
        }
    }
    for bend in layout.bends.iter().filter(|bend| bend.parent == 0 && bend.pin == 0) {
        let place = bend.turn(0).around(bend.area);
        spans.push((place.y, place.y + place.h, place.h <= tall / 2));
    }
    let mut lines: Vec<(i32, i32)> = spans.iter().filter(|span| span.2).map(|span| (span.0, span.1)).collect();
    lines.sort_unstable();
    for (node, look) in layout.looks.iter().enumerate().filter_map(|(node, look)| Some((node, look.as_ref()?))) {
        let is_title = matches!(&document.nodes[node].name[..], "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "thead");
        if !is_title && !look.fold.is_whole {
            continue;
        }
        let Some(place) = page::place(document, layout, node) else { continue };
        // Um título, ou o cabeçalho de uma tabela, não fica sozinho no fim de uma folha: vai com a
        // primeira linha que tem por baixo, se estiver perto.
        let bottom = place.y + place.h;
        let next = lines.get(lines.partition_point(|line| line.0 < bottom)).filter(|line| is_title && line.0 < bottom + 4 * look.letters.size as i32);
        spans.push((place.y, next.map_or(bottom, |line| line.1), look.fold.is_whole));
    }
    spans.retain(|(top, bottom, _)| top < bottom && bottom - top <= tall);
    spans.sort_unstable();
    spans
}

/// O bocado da página que vai numa folha.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slice {
    pub top: i32,
    pub bottom: i32,
    /// O cabeçalho da tabela que ficou a meio, que se repete em cima: de onde a onde.
    pub head: Option<(i32, i32)>,
    /// Quanto se mostra do que está acima, para uma tabela não ficar sem a linha de cima.
    pub rise: i32,
}

impl Slice {
    /// Quanto ocupa o cabeçalho repetido.
    pub fn lead(&self) -> i32 {
        self.head.map_or(0, |(top, bottom)| bottom - top)
    }
}

struct Table {
    top: i32,
    bottom: i32,
    head: Option<(i32, i32)>,
    is_joined: bool,
}

fn tables(document: &Document, layout: &Layout) -> Vec<Table> {
    let place = |node: usize| page::place(document, layout, node).filter(|place| place.h > 0);
    let all = document.inside(0).into_iter().filter(|node| document.nodes[*node].name == "table");
    all.filter_map(|node| {
        let whole = place(node)?;
        let head = document.nodes[node].children.iter().copied().find(|child| document.nodes[*child].name == "thead").and_then(place);
        let is_joined = layout.looks.get(node)?.as_ref()?.letters.is_collapsed;
        Some(Table { top: whole.y, bottom: whole.y + whole.h, head: head.map(|head| (head.y, head.y + head.h)), is_joined })
    }).collect()
}

/// O que vai em cada folha. `tall` é quanto cabe em cada uma.
pub fn folds(document: &Document, layout: &Layout, tall: i32) -> Vec<Slice> {
    let (spans, tables) = (spans(document, layout, tall), tables(document, layout));
    let mut forced = Vec::new();
    for (node, look) in layout.looks.iter().enumerate().filter_map(|(node, look)| Some((node, look.as_ref()?))) {
        if look.fold.before || look.fold.after {
            let Some(place) = page::place(document, layout, node) else { continue };
            forced.extend(look.fold.before.then_some(place.y));
            forced.extend(look.fold.after.then_some(place.y + place.h));
        }
    }
    // O que está para lá do fim, como a margem de baixo, não precisa de outra folha.
    let last = spans.iter().map(|span| span.1).max().unwrap_or(0);
    let panels = layout.items.iter().filter(|item| item.pin == 0 && matches!(item.kind, Kind::Panel(_) | Kind::Fill(_))).map(|item| item.y + item.h).max().unwrap_or(0);
    let end = layout.height.min(last.max(panels)).max(1);
    let mut slices = Vec::new();
    let mut now = Slice::default();
    loop {
        let limit = now.top + tall - now.lead();
        let forced = forced.iter().copied().filter(|at| *at > now.top && *at <= limit && *at < end).min();
        now.bottom = match forced {
            Some(at) => at,
            None if end <= limit => end,
            None => {
                let climb = |is_strict: bool| {
                    let mut at = limit;
                    let near = |at: i32| spans.iter().filter(move |span| span.0 < at && span.1 > at && (span.2 || !is_strict)).min();
                    while let Some(span) = near(at).filter(|_| at > now.top) {
                        at = span.0;
                    }
                    at
                };
                // Primeiro sem partir nada. Se ficasse muito papel em branco, só sem partir as
                // linhas e as imagens. Se nem isso der, parte-se onde calhar.
                let (gentle, strict) = (climb(false), climb(true));
                if gentle > now.top + tall * 3 / 5 { gentle } else if strict > now.top + tall / 4 { strict } else { limit }
            }
        };
        slices.push(now);
        if now.bottom >= end {
            return slices;
        }
        let top = now.bottom;
        now = Slice { top, ..Slice::default() };
        if let Some(table) = tables.iter().rev().find(|table| table.top < top && table.bottom > top + 2) {
            now.head = table.head.filter(|(from, to)| *to <= top && to - from < tall / 4);
            now.rise = if table.is_joined && now.head.is_none() { 2 } else { 0 };
        }
    }
}

/// As ligações que se veem: onde estão, e o que está escrito em cada uma.
pub fn links(document: &Document, layout: &Layout) -> Vec<(Area, String)> {
    let mut known: BTreeMap<usize, Option<usize>> = BTreeMap::new();
    let mut found: Vec<(Area, usize)> = Vec::new();
    for item in &layout.items {
        if !matches!(item.kind, Kind::Text { .. } | Kind::Picture(_)) {
            continue;
        }
        let around = *known.entry(item.source).or_insert_with(|| {
            let mut around = core::iter::successors(Some(item.source), |node| document.nodes[*node].parent);
            around.find(|node| document.nodes[*node].name == "a" && document.nodes[*node].attribute("href").is_some())
        });
        let Some(node) = around else { continue };
        let area = Area { x: item.x, y: item.y, w: item.w, h: item.h };
        let place = seen(layout, item.clip.map_or(area, |clip| clip.meet(area)), item.bend);
        if place.w <= 0 || place.h <= 0 {
            continue;
        }
        // As palavras da mesma linha vão juntas.
        match found.last_mut().filter(|(last, other)| *other == node && last.y < place.y + place.h && place.y < last.y + last.h) {
            Some((last, _)) => *last = last.join(place),
            None => found.push((place, node)),
        }
    }
    found.into_iter().filter_map(|(area, node)| Some((area, String::from(document.nodes[node].attribute("href")?.trim())))).collect()
}

/// Os títulos da página, que são os capítulos do PDF: a fundura, o texto e a altura.
pub fn titles(document: &Document, layout: &Layout) -> Vec<(usize, String, i32)> {
    let depth = |name: &str| ["h1", "h2", "h3"].iter().position(|other| *other == name);
    let all = document.inside(0).into_iter().filter_map(|node| Some((node, depth(&document.nodes[node].name)?)));
    all.filter_map(|(node, depth)| {
        let place = page::place(document, layout, node).filter(|place| place.w > 0 && place.h > 0)?;
        Some((depth, document.text(node), place.y)).filter(|(_, text, _)| !text.is_empty())
    }).collect()
}

/// Até onde vai o que se vê, para a direita: há páginas que não cabem na largura do papel.
pub fn reach(layout: &Layout) -> i32 {
    let is_seen = |item: &&page::Item| matches!(item.kind, Kind::Text { .. } | Kind::Picture(_) | Kind::Field(_)) && item.pin == 0;
    layout.items.iter().filter(is_seen).map(|item| {
        let area = Area { x: item.x, y: item.y, w: item.w, h: item.h };
        let area = seen(layout, item.clip.map_or(area, |clip| clip.meet(area)), item.bend);
        if area.w > 0 { area.x + area.w } else { 0 }
    }).max().unwrap_or(0)
}
