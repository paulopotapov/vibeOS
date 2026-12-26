//! Onde estão as letras de um sítio onde se escreve: do nó e da letra para o ponto da folha, e
//! ao contrário. É o que `dom/editing.js` pergunta, e o que se pinta do cursor e do escolhido.

use alloc::string::String;
use alloc::vec::Vec;

use super::css::dots;
use super::dom::{maybe_node, node, text, world, wrap, Wish};
use super::html::Document;
use super::js::library::Methods;
use super::js::value::Value;
use super::page::{Area, Item, Kind, Layout, Spot};

/// O que está escolhido, como os programas o deixaram: cada ponta é um nó e quantas letras
/// (como o JavaScript as conta) ou filhos ficam para trás.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marked {
    pub start: (usize, usize),
    pub end: (usize, usize),
    pub focus: (usize, usize),
    /// Há um cursor a piscar aqui.
    pub is_caret: bool,
    /// Quando mudou, para o cursor não desaparecer enquanto se escreve.
    pub since: u64,
}

/// Onde fica o cursor: a linha dele, em pontos da folha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    pub area: Area,
    /// O item e a letra, se há texto ali.
    pub spot: Option<Spot>,
}

/// Se aqui se escreve: o que o `contenteditable` mais perto disser.
pub fn is_editable(document: &Document, node: usize) -> bool {
    let mut at = Some(node);
    while let Some(node) = at {
        if let Some(said) = document.nodes[node].attribute("contenteditable") {
            return !said.eq_ignore_ascii_case("false");
        }
        at = document.nodes[node].parent;
    }
    false
}

/// A etiqueta de mais fora de um sítio onde se escreve: a que se numera.
pub fn is_host(document: &Document, node: usize) -> bool {
    let element = &document.nodes[node];
    element.attribute("contenteditable").is_some_and(|said| !said.eq_ignore_ascii_case("false")) && element.parent.is_none_or(|parent| !is_editable(document, parent))
}

/// O que há escrito num sítio destes, com os blocos separados por ` / `.
pub fn content(document: &Document, host: usize) -> String {
    let mut out = String::new();
    gather(document, host, &mut out);
    let lines: Vec<&str> = out.split('\n').map(str::trim).filter(|line| !line.is_empty()).collect();
    lines.join(" / ")
}

fn gather(document: &Document, node: usize, out: &mut String) {
    let element = &document.nodes[node];
    if element.name.is_empty() {
        out.extend(element.text.chars().map(|letter| if letter.is_whitespace() { ' ' } else { letter }));
        return;
    }
    if element.name.starts_with('#') || matches!(&element.name[..], "script" | "style") {
        return;
    }
    let is_block = matches!(&element.name[..], "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "blockquote" | "ul" | "ol" | "br");
    if is_block {
        out.push('\n');
    }
    for child in &element.children {
        gather(document, *child, out);
    }
    if is_block {
        out.push('\n');
    }
}

fn words(item: &Item) -> Option<&str> {
    match &item.kind {
        Kind::Text { text, .. } => Some(text),
        _ => None,
    }
}

/// Os bocados de texto de uma etiqueta, letra a letra: o item, a letra dele e qual é.
fn letters(layout: &Layout, element: usize) -> Vec<(usize, usize, char)> {
    let mine = layout.items.iter().enumerate().filter(|(_, item)| item.source == element);
    mine.filter_map(|(at, item)| Some((at, words(item)?))).flat_map(|(at, text)| text.chars().enumerate().map(move |(column, letter)| (at, column, letter))).collect()
}

/// Para cada filho de texto de uma etiqueta, onde fica cada sítio dele (contado como no
/// JavaScript). A arrumação junta e tira espaços, e por isso casam-se as letras uma a uma.
fn align(document: &Document, layout: &Layout, element: usize) -> Vec<(usize, Vec<Option<Spot>>)> {
    let shown = letters(layout, element);
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase()) || (a.is_whitespace() && b.is_whitespace());
    let mut next = 0;
    let mut all = Vec::new();
    let mut last: Option<Spot> = None;
    for &child in &document.nodes[element].children {
        let node = &document.nodes[child];
        if !node.name.is_empty() {
            continue;
        }
        let mut spots = Vec::with_capacity(node.text.len() + 1);
        for letter in node.text.chars() {
            let mut at = next;
            // Um espaço que a arrumação pôs no meio pode não estar aqui.
            while !letter.is_whitespace() && shown.get(at).is_some_and(|shown| shown.2 == ' ') {
                at += 1;
            }
            let found = shown.get(at).filter(|shown| same(letter, shown.2));
            let spot = match found {
                Some(&(item, column, _)) => {
                    next = at + 1;
                    last = Some((item, column + 1));
                    Some((item, column))
                }
                // Juntou-se a outro espaço, ou não se vê: fica onde o anterior acabou.
                None => last,
            };
            spots.extend(core::iter::repeat_n(spot, letter.len_utf16()));
        }
        spots.push(last.or_else(|| shown.get(next).map(|&(item, column, _)| (item, column))));
        all.push((child, spots));
    }
    all
}

/// O ponto de um sítio no texto que se vê.
fn at_spot(layout: &Layout, (index, column): Spot) -> Option<Caret> {
    let item = layout.items.get(index)?;
    let Kind::Text { text, set, .. } = &item.kind else { return None };
    let x = item.x + dots(set.reach(text, column));
    Some(Caret { area: Area { x, y: item.y, w: 1, h: item.h }, spot: Some((index, column)) })
}

/// O canto de dentro de uma caixa, onde começa o que ela tiver.
fn inside_box(layout: &Layout, element: usize) -> Option<Area> {
    let area = *layout.places.get(&element)?;
    let look = layout.looks.get(element)?.as_ref()?;
    let side = |at: usize| dots(look.padding[at].of(Some(area.w as f32)).unwrap_or(0.0) + look.border[at]);
    let h = dots(look.letters.line());
    Some(Area { x: area.x + side(3), y: area.y + side(0), w: 1, h })
}

/// A linha que uma mudança de linha sozinha deixou vazia.
fn empty_line(layout: &Layout, br: usize) -> Option<Area> {
    let item = layout.items.iter().find(|item| item.source == br && item.kind == Kind::Anchor && item.h > 0)?;
    Some(Area { x: item.x, y: item.y, w: 1, h: item.h })
}

/// Onde acaba o que um nó mostra.
fn end_of(document: &Document, layout: &Layout, node: usize, depth: usize) -> Option<Caret> {
    let element = &document.nodes[node];
    if element.name.is_empty() {
        return caret(document, layout, node, element.text.encode_utf16().count());
    }
    if depth > 200 {
        return None;
    }
    element.children.iter().rev().find_map(|child| end_of(document, layout, *child, depth + 1))
}

fn start_of(document: &Document, layout: &Layout, node: usize, depth: usize) -> Option<Caret> {
    let element = &document.nodes[node];
    if element.name.is_empty() {
        return caret(document, layout, node, 0);
    }
    if element.name == "br" {
        return empty_line(layout, node).map(|area| Caret { area, spot: None });
    }
    if depth > 200 {
        return None;
    }
    element.children.iter().find_map(|child| start_of(document, layout, *child, depth + 1))
}

/// Onde fica o cursor neste sítio da página.
pub fn caret(document: &Document, layout: &Layout, node: usize, offset: usize) -> Option<Caret> {
    let element = document.nodes.get(node)?;
    let bare = |area: Area| Caret { area, spot: None };
    if element.name.is_empty() {
        let parent = element.parent?;
        let found = align(document, layout, parent).into_iter().find(|(child, _)| *child == node);
        let spot = found.and_then(|(_, spots)| spots.get(offset.min(spots.len().saturating_sub(1))).copied().flatten());
        return spot.and_then(|spot| at_spot(layout, spot)).or_else(|| inside_box(layout, parent).map(bare));
    }
    let after = element.children.get(offset);
    if let Some(&child) = after {
        let is_br = document.nodes[child].name == "br";
        if let Some(found) = start_of(document, layout, child, 0).filter(|_| !is_br) {
            return Some(found);
        }
        if let Some(area) = empty_line(layout, child) {
            return Some(bare(area));
        }
    }
    let before = offset.checked_sub(1).and_then(|at| element.children.get(at));
    if let Some(&child) = before {
        // Depois de uma mudança de linha, a linha de baixo ainda não tem nada.
        if document.nodes[child].name == "br" {
            let breaks = element.children[..offset].iter().rev().take_while(|child| document.nodes[**child].name == "br").count();
            let text = element.children[..offset - breaks].iter().rev().find_map(|child| end_of(document, layout, *child, 0));
            let start = inside_box(layout, node);
            if let Some(last) = text {
                let x = start.map_or(last.area.x, |start| start.x);
                return Some(bare(Area { x, y: last.area.y + breaks as i32 * (last.area.h * 5 / 4), ..last.area }));
            }
            return start.map(|start| bare(Area { y: start.y + breaks as i32 * start.h, ..start }));
        }
        if let Some(found) = end_of(document, layout, child, 0) {
            return Some(found);
        }
    }
    if let Some(found) = after.and_then(|&child| empty_line(layout, child)) {
        return Some(bare(found));
    }
    inside_box(layout, node).map(bare)
}

/// O sítio do texto (ou de uma linha vazia) mais perto deste ponto da folha, dentro de
/// `within`.
pub fn point(document: &Document, layout: &Layout, (x, y): (i32, i32), within: usize) -> Option<(usize, usize)> {
    let away = |from: i32, size: i32, at: i32| (from - at).max(at - from - size).max(0);
    let is_mine = |item: &Item| document.is_inside(item.source, within);
    let is_line = |item: &Item| match item.kind {
        Kind::Text { .. } => true,
        Kind::Anchor => item.h > 0 && document.nodes[item.source].name == "br",
        _ => false,
    };
    let lines = layout.items.iter().enumerate().filter(|(_, item)| is_line(item) && is_mine(item));
    let (index, item) = lines.min_by_key(|(_, item)| (away(item.y - 2, item.h + 4, y), away(item.x, item.w, x)))?;
    let Kind::Text { text, set, .. } = &item.kind else {
        let br = item.source;
        let parent = document.nodes[br].parent?;
        let at = document.nodes[parent].children.iter().position(|child| *child == br)?;
        return Some((parent, at));
    };
    let column = set.nearest(text, (x - item.x) as f32).min(text.chars().count());
    // O texto inventado pela folha de estilo não é de nenhum nó: fica-se no princípio.
    let near = |spots: &(usize, Vec<Option<Spot>>)| spots.1.iter().enumerate().filter_map(|(at, spot)| spot.filter(|spot| spot.0 == index).map(|spot| (spot.1.abs_diff(column), spots.0, at))).min();
    let found = align(document, layout, item.source).iter().filter_map(near).min();
    Some(found.map_or((item.source, 0), |(_, node, at)| (node, at)))
}

/// O sítio do texto visível que corresponde a uma ponta do que está escolhido.
pub fn spot_of(document: &Document, layout: &Layout, (node, offset): (usize, usize)) -> Option<Spot> {
    let found = caret(document, layout, node, offset)?;
    // Numa linha sem texto, vale o primeiro que vier mais abaixo.
    found.spot.or_else(|| layout.items.iter().position(|item| words(item).is_some() && item.y >= found.area.y + found.area.h / 2).map(|at| (at, 0)))
}

/// Os retângulos, um por bocado de texto, do que vai de um sítio a outro.
fn rects(document: &Document, layout: &Layout, from: (usize, usize), to: (usize, usize)) -> Vec<Area> {
    let (Some(from), Some(to)) = (spot_of(document, layout, from), spot_of(document, layout, to)) else { return Vec::new() };
    let mut all = Vec::new();
    for (index, item) in layout.items.iter().enumerate().take(to.0.saturating_add(1)).skip(from.0) {
        let Kind::Text { text, set, .. } = &item.kind else { continue };
        let (start, end) = super::page::covered(index, text.chars().count(), from, to);
        if start < end {
            let (left, right) = (dots(set.reach(text, start)), dots(set.reach(text, end)));
            all.push(Area { x: item.x + left, y: item.y, w: right - left, h: item.h });
        }
    }
    all
}

pub const BRIDGE: Methods<'static> = &[
    // Onde está o cursor, contado do canto do que se vê: [x, y, altura].
    ("caretRect", 2, |machine, call| {
        let (node, offset) = (node(machine, call, 0)?, machine.number_argument(call, 1)? as usize);
        let page = world(machine);
        page.settle();
        let scroll = page.scroll;
        let found = caret(&page.document, &page.layout, node, offset);
        Ok(found.map_or(Value::Null, |found| {
            let area = found.area;
            machine.list([area.x, area.y - scroll, area.h].iter().map(|number| f64::from(*number).into()).collect()).into()
        }))
    }),
    ("textRects", 4, |machine, call| {
        let from = (node(machine, call, 0)?, machine.number_argument(call, 1)? as usize);
        let to = (node(machine, call, 2)?, machine.number_argument(call, 3)? as usize);
        let page = world(machine);
        page.settle();
        let scroll = page.scroll;
        let all = rects(&page.document, &page.layout, from, to);
        let all = all.iter().map(|area| machine.list([area.x, area.y - scroll, area.w, area.h].iter().map(|number| f64::from(*number).into()).collect()).into()).collect();
        Ok(machine.list(all).into())
    }),
    // O nó e a letra que estão num ponto do que se vê: [nó, letra].
    ("caretAt", 3, |machine, call| {
        let (x, y) = (machine.number_argument(call, 0)? as i32, machine.number_argument(call, 1)? as i32);
        let within = node(machine, call, 2)?;
        let page = world(machine);
        page.settle();
        let scroll = page.scroll;
        let Some((node, offset)) = point(&page.document, &page.layout, (x, y + scroll), within) else { return Ok(Value::Null) };
        let node = wrap(machine, node);
        Ok(machine.list(Vec::from([node, (offset as f64).into()])).into())
    }),
    // Sem nada, já não há escolha nenhuma.
    ("mark", 7, |machine, call| {
        let mut ends = [(0, 0); 3];
        let mut is_any = true;
        for (at, end) in ends.iter_mut().enumerate() {
            match maybe_node(machine, call, at * 2) {
                Some(node) => *end = (node, machine.number_argument(call, at * 2 + 1)? as usize),
                None => is_any = false,
            }
        }
        let is_caret = machine.argument(call, 6).is_true();
        let page = world(machine);
        let [start, end, focus] = ends;
        page.marked = is_any.then_some(Marked { start, end, focus, is_caret, since: page.time });
        page.is_changed = true;
        Ok(Value::Undefined)
    }),
    ("copyText", 1, |machine, call| {
        let text = text(machine, call, 0)?;
        world(machine).wishes.push(Wish::Copy(text));
        Ok(Value::Undefined)
    }),
];
