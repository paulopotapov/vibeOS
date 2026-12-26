//! Desenha os campos dos formulários, com o que a pessoa já lá pôs.

use super::css::dots;
use super::css::look::{Stroke, TextAlign};
use super::fields::{self, When};
use super::frames::Frame;
use super::page::{Area, Dress, Panel, Piece};
use super::painter::{plain, Painter, WHITE};
use super::rounds::Round;
use super::*;

/// As cores do que está vazio, das bordas e do que está desligado.
const EMPTY: u32 = 0xefefef;
const EDGE: u32 = 0xb2b2b2;
const OFF: u32 = 0xcbcbcb;
/// As de uma medida que está bem, assim-assim e mal.
const MOODS: [u32; 3] = [0x107c10, 0xffb900, 0xd83b01];
/// Uma linha escolhida numa lista.
pub const CHOSEN: u32 = 0xdedaff;

fn solid(color: u32) -> u32 {
    0xff00_0000 | color
}

/// Os cantos de uma coisa toda redonda nas pontas.
fn pill(area: Area) -> Round {
    let radius = area.w.min(area.h) as f32 / 2.0;
    Round::new(area, [[radius; 2]; 4])
}

/// Onde está cada parte de uma barra que se arrasta: o caminho e o que se agarra.
pub fn range_parts(dress: &Dress, area: Area, part: f64) -> (Area, Area) {
    let [above, right, below, left] = dress.padding;
    let own = Area { x: area.x + left, y: area.y + above, w: area.w - left - right, h: area.h - above - below };
    let grown = |size: i32| dots(size as f32 * dress.zoom);
    let (thumb_w, thumb_h, shift) = dress.thumb.as_ref().map_or((grown(16), grown(16), 0), |piece| (piece.w.or(piece.h).unwrap_or(0), piece.h.or(piece.w).unwrap_or(0), piece.shift));
    let (track, inner) = match &dress.track {
        Some(piece) if dress.is_bare => {
            let border = piece.panel.border;
            let h = piece.h.unwrap_or(thumb_h + shift + border[0] + border[2]);
            let track = Area { y: own.y + (own.h - h) / 2, h, ..own };
            (track, Area { x: track.x + border[3], y: track.y + border[0], w: track.w - border[1] - border[3], h })
        }
        // Sem nada dito do caminho, ele é do tamanho do que se agarra.
        _ if dress.is_bare => (own, Area { y: own.y + (own.h - thumb_h - shift) / 2, ..own }),
        _ => {
            let h = grown(8).min(own.h);
            (Area { y: own.y + (own.h - h) / 2, h, ..own }, Area { y: own.y + (own.h - thumb_h - shift) / 2, ..own })
        }
    };
    let x = inner.x + dots((inner.w - thumb_w).max(0) as f32 * part as f32);
    (track, Area { x, y: inner.y + shift, w: thumb_w, h: thumb_h })
}

/// O sítio das setas de um campo de números.
pub fn arrows_of(dress: &Dress, area: Area) -> Area {
    let [above, right, below, _] = dress.padding;
    let w = dots(15.0 * dress.zoom);
    Area { x: area.x + area.w - right - w, y: area.y + above, w, h: area.h - above - below }
}

/// O espaço de dentro de um campo, onde se escreve.
pub fn room_of(dress: &Dress, area: Area) -> Area {
    let [above, right, below, left] = dress.padding;
    Area { x: area.x + left, y: area.y + above, w: (area.w - left - right).max(1), h: (area.h - above - below).max(1) }
}

/// Quanto mede cada linha de uma lista aberta.
pub fn list_step(dress: &Dress) -> i32 {
    (dots(dress.line) + dots(2.0 * dress.zoom)).max(1)
}

/// As linhas de uma caixa de texto, e quantas se veem de cada vez.
pub fn area_rows(dress: &Dress, area: Area, text: &str) -> (Vec<(usize, usize)>, usize) {
    let room = room_of(dress, area);
    let step = dots(dress.line).max(1);
    (fields::rows(text, (room.w - 2) as f32, dress.wraps, &|text| dress.set.width(text)), (room.h / step).max(1) as usize)
}

/// Onde aparece cada bocado de uma data, a contar do princípio do texto.
pub fn moment_spots(dress: &Dress, pieces: &[(String, Option<fields::Unit>)]) -> Vec<(i32, i32)> {
    let mut x = 0.0;
    let mut out = Vec::new();
    for (text, _) in pieces {
        let width = dress.set.width(text);
        out.push((dots(x), dots(x + width)));
        x += width;
    }
    out
}

impl Painter<'_> {
    pub fn field(&self, item: &Item, dress: &Dress, y: i32, clip: Area) {
        let (window, size) = (self.window, dress.size);
        let Some(index) = item.node else { return };
        let document = &self.page.document;
        let value = page::value(document, &self.page.values, index);
        let kind = page::field(document, index).unwrap_or(Field::Button);
        let focused = self.focus == Focus::Field(index);
        let (x, w, h) = (item.x, item.w, item.h);
        let whole = Area { x, y, w, h };
        let is_off = document.is_disabled(index);
        let [above, right, below, left] = dress.padding;
        let (up, down, _) = dress.set.heights();
        let middle = y + above + dots((h - above - below) as f32 / 2.0 + (up - down) / 2.0) - size * 3 / 4;
        // Um campo nunca escreve por fora dele.
        let own = Area { x: x + left.min(w / 2), y, w: (w - left - right).max(1), h }.meet(clip);
        if dress.is_full {
            if let Some(panel) = &dress.panel {
                self.panel(panel, (x, y), (w, h), clip);
            }
            return;
        }
        let accent = plain(dress.accent.unwrap_or(solid(ACCENT)));
        match kind {
            Field::Submit | Field::Button => return self.button(index, whole, dress, kind, middle, own, clip),
            Field::Check | Field::Radio => return self.tick(whole, kind, value.on, if is_off { OFF } else { accent }, focused),
            _ => {}
        }
        // As barras do costume são pintadas por cima de nada.
        let is_usual_bar = matches!(kind, Field::Bar | Field::Gauge | Field::Range) && !dress.is_bare;
        if let Some(panel) = dress.panel.as_ref().filter(|_| !is_usual_bar) {
            self.panel(panel, (x, y), (w, h), clip);
        }
        match kind {
            Field::Range => return self.range(whole, dress, fields::part(document, &self.page.values, index).unwrap_or(0.0), if is_off { None } else { Some(accent) }, focused, clip),
            Field::Bar => return self.bar(whole, dress, fields::part(document, &self.page.values, index), accent, EDGE, clip),
            Field::Gauge => return self.bar(whole, dress, fields::part(document, &self.page.values, index), MOODS[usize::from(fields::mood(document, index).min(2))], 0xcecece, clip),
            _ => {}
        }
        if focused {
            let corners = dress.panel.as_ref().map_or_else(Default::default, |panel| panel.corners);
            self.frame(&Frame::even(Round::new(whole, corners), 2, solid(ACCENT), Stroke::Solid), clip);
        }
        if own.w <= 0 || own.h <= 0 {
            return;
        }
        window.clip(own.x, own.y, own.w, own.h);
        let room = room_of(dress, whole);
        let line = Area { x: room.x, w: room.w, ..own };
        let faint = |color: u32| css::values::over(0x8000_0000 | color, self.paper_of(dress));
        let ink = if is_off && dress.color == 0 { 0x6d6d6d } else { dress.color };
        let hint = || (document.nodes[index].attribute("placeholder").unwrap_or(""), dress.hint.map_or(faint(ink), |hint| css::values::over(hint, self.paper_of(dress))));
        match kind {
            Field::Choice => {
                let label = page::chosen_label(document, &self.page.values, index);
                self.written(dress, line, middle, ink, &label, None);
                if !dress.is_bare {
                    window.styled(room.x + room.w - size / 2, middle, size, faint(ink), false, "▾");
                }
            }
            Field::List => self.list(index, dress, whole, ink, focused),
            Field::Color => {
                let grown = |size: i32| dots(size as f32 * dress.zoom);
                let swatch = Area { x: room.x + grown(2), y: room.y + grown(4), w: room.w - grown(4), h: room.h - grown(8) };
                window.fill(swatch.x, swatch.y, swatch.w, swatch.h, 0x777777);
                window.fill(swatch.x + 1, swatch.y + 1, swatch.w - 2, swatch.h - 2, fields::color(&value.text).unwrap_or(0));
            }
            Field::Moment(when) => {
                let typing = self.entry.typing(index);
                let moment = typing.map_or_else(|| fields::Moment::read(when, &value.text).unwrap_or_default(), |typing| typing.moment);
                let pieces = moment.show(when, has_seconds(document, index, &value.text));
                let at = typing.filter(|_| focused).map(|typing| typing.at);
                let mut count = 0;
                for ((text, unit), (from, to)) in pieces.iter().zip(moment_spots(dress, &pieces)) {
                    let is_here = unit.is_some() && at == Some(count);
                    if is_here {
                        window.fill(room.x + from - 1, middle - 1, to - from + 2, size + 3, ACCENT);
                    }
                    let is_blank = unit.map_or(moment == fields::Moment::default(), |unit| moment.get(unit).is_none());
                    self.text(&dress.set, (room.x + from, middle), size, if is_here { WHITE } else if is_blank { faint(ink) } else { ink }, dress.bold, text);
                    count += usize::from(unit.is_some());
                }
                if !dress.is_bare {
                    self.symbol(when, room, dress.zoom, ink);
                }
            }
            Field::Area => {
                let step = dots(dress.line).max(1);
                let first = room.y + dots((dress.line + up - down) / 2.0) - size * 3 / 4;
                if value.text.is_empty() {
                    let (hint, color) = hint();
                    for (row, (from, to)) in area_rows(dress, whole, hint).0.into_iter().enumerate() {
                        self.written(dress, line, first + row as i32 * step, color, &hint[from..to], None);
                    }
                }
                let (rows, shown) = area_rows(dress, whole, &value.text);
                let skip = (self.page.rolls.get(&index).copied().unwrap_or(0).max(0) as usize).min(rows.len().saturating_sub(shown));
                let caret = self.entry.caret.min(value.text.len());
                let here = fields::row_of(&rows, caret);
                for (row, (from, to)) in rows.iter().enumerate().skip(skip).take(shown + 1) {
                    let text = &value.text[*from..*to];
                    let after = (focused && row == here).then(|| value.text[caret.min(*to)..*to].chars().count());
                    self.written(dress, line, first + (row - skip) as i32 * step, ink, text, after);
                }
                self.slider(room, rows.len(), shown, skip);
            }
            _ => {
                let text = if focused { self.line.text() } else { &value.text };
                let line = if kind == Field::Number { Area { w: line.w - if dress.is_bare { 0 } else { arrows_of(dress, whole).w }, ..line } } else { line };
                if text.is_empty() {
                    let (hint, color) = hint();
                    self.written(dress, line, middle, color, hint, None);
                    if focused {
                        self.written(dress, line, middle, ink, "", Some(0));
                    }
                } else {
                    let text = if kind == Field::Secret { "•".repeat(text.chars().count()) } else { text.to_string() };
                    self.written(dress, line, middle, ink, &text, focused.then(|| self.line.after_cursor()));
                }
                if kind == Field::Number && !is_off && !dress.is_bare && (focused || self.hover == Some(index)) {
                    let area = arrows_of(dress, whole);
                    let (center, size) = (area.x + area.w / 2, dots(3.0 * dress.zoom).max(2));
                    for row in 0..size {
                        let half = row + 1;
                        window.fill(center - half, area.y + area.h / 2 - 2 - size + row, 2 * half, 1, 0x505050);
                        window.fill(center - half, area.y + area.h / 2 + 1 + size - row, 2 * half, 1, 0x505050);
                    }
                }
            }
        }
        window.clip(clip.x, clip.y, clip.w, clip.h);
    }

    fn button(&self, index: usize, Area { x, y, w, h }: Area, dress: &Dress, kind: Field, middle: i32, own: Area, clip: Area) {
        let (window, document) = (self.window, &self.page.document);
        let mut ink = dress.color;
        let is_down = self.active.is_some_and(|active| document.is_inside(active, index));
        match &dress.panel {
            Some(panel) => self.panel(panel, (x, y), (w, h), clip),
            // O botão do vibeOS, para quem não pediu outro.
            None => {
                let (paper, own) = match kind {
                    _ if document.is_disabled(index) => (0xeceef4, 0xa9afc2),
                    // Enquanto se carrega nele, fica mais escuro.
                    Field::Submit => (if is_down { 0x6455dd } else { ACCENT }, WHITE),
                    _ => (if is_down { 0xc3c8e0 } else { 0xdcdff0 }, colors::TEXT),
                };
                window.rounded(x, y, w, h, paper);
                ink = own;
            }
        }
        if own.w <= 0 || own.h <= 0 {
            return;
        }
        let label = boxes::cased(&page::drawn_label(document, index), dress.case).into_owned();
        let room = own.w - dots(dress.set.width(&label));
        let start = x + dress.padding[3] + match dress.align {
            TextAlign::Start => 0,
            TextAlign::Center | TextAlign::AllCenter => room / 2,
            TextAlign::End => room,
        };
        window.clip(own.x, own.y, own.w, own.h);
        self.text(&dress.set, (start.max(x), middle), dress.size, ink, dress.bold, &label);
        window.clip(clip.x, clip.y, clip.w, clip.h);
    }

    /// Uma caixa de marcar, ou uma opção redonda.
    fn tick(&self, Area { x, y, w, h }: Area, kind: Field, is_on: bool, accent: u32, focused: bool) {
        let window = self.window;
        let round = if kind == Field::Radio { w.min(h) / 2 } else { (w / 5).min(3) };
        window.panel((x, y), (w, h), round, 0, solid(if is_on { accent } else { WHITE }));
        window.panel((x, y), (w, h), round, 1, solid(if is_on { accent } else if focused { ACCENT } else if accent == OFF { OFF } else { 0x8b91a7 }));
        if is_on && kind == Field::Radio {
            window.circle(x + w / 2, y + h / 2, (w / 5).max(1), WHITE);
        } else if is_on {
            window.styled(x + w / 2 - h / 4, y, h, WHITE, true, "✓");
        }
    }

    /// Um caminho com um bocado cheio.
    fn groove(&self, track: Area, full: i32, color: u32, empty: u32, edge: u32, clip: Area) {
        let own = pill(track);
        self.ground(&Panel::plain(solid(empty)), &own, clip);
        self.frame(&Frame::even(own.clone(), 1, solid(edge), Stroke::Solid), clip);
        let cut = Area { w: full, ..track }.meet(clip);
        if cut.w > 0 && cut.h > 0 {
            self.window.clip(cut.x, cut.y, cut.w, cut.h);
            self.ground(&Panel::plain(solid(color)), &own, cut);
            self.window.clip(clip.x, clip.y, clip.w, clip.h);
        }
    }

    fn piece(&self, piece: &Piece, area: Area, clip: Area) {
        self.panel(&piece.panel, (area.x, area.y), (area.w, area.h), clip);
    }

    fn range(&self, area: Area, dress: &Dress, part: f64, accent: Option<u32>, focused: bool, clip: Area) {
        let (track, thumb) = range_parts(dress, area, part);
        if !dress.is_bare {
            let full = thumb.x + thumb.w / 2 - track.x;
            self.groove(track, full, accent.unwrap_or(OFF), if accent.is_some() { EMPTY } else { 0xfafafa }, if accent.is_some() { EDGE } else { 0xd6d6d6 }, clip);
        } else if let Some(piece) = &dress.track {
            self.piece(piece, track, clip);
        }
        match &dress.thumb {
            Some(piece) => self.piece(piece, thumb, clip),
            None => self.ground(&Panel::plain(solid(accent.unwrap_or(OFF))), &pill(thumb), clip),
        }
        if focused {
            let around = Area { x: thumb.x - 3, y: thumb.y - 3, w: thumb.w + 6, h: thumb.h + 6 };
            self.frame(&Frame::even(pill(around), 2, solid(ACCENT), Stroke::Solid), clip);
        }
    }

    fn bar(&self, area: Area, dress: &Dress, part: Option<f64>, color: u32, edge: u32, clip: Area) {
        let own = room_of(dress, area);
        let full = |w: i32| dots(w as f32 * part.unwrap_or(0.2) as f32);
        if !dress.is_bare {
            let h = (own.h / 2).max(1);
            return self.groove(Area { y: own.y + (own.h - h) / 2, h, ..own }, full(own.w), color, EMPTY, edge, clip);
        }
        match &dress.track {
            Some(piece) => self.piece(piece, own, clip),
            None => self.tint((own.x, own.y), (own.w, own.h), 0xff80_8080),
        }
        let filled = Area { w: full(own.w), ..own };
        match &dress.fill {
            Some(piece) if filled.w > 0 => self.piece(piece, filled, clip),
            None => self.tint((filled.x, filled.y), (filled.w, filled.h), 0xff00_8000),
            _ => {}
        }
    }

    /// As opções de uma lista que está aberta na página.
    fn list(&self, index: usize, dress: &Dress, area: Area, ink: u32, focused: bool) {
        let (document, room) = (&self.page.document, room_of(dress, area));
        let rows = page::rows(document, index);
        let step = list_step(dress);
        let shown = (room.h / step).max(1) as usize;
        let skip = (self.page.rolls.get(&index).copied().unwrap_or(0).max(0) as usize).min(rows.len().saturating_sub(shown));
        let (up, down, _) = dress.set.heights();
        for (at, row) in rows.iter().enumerate().skip(skip).take(shown + 1) {
            let y = room.y + (at - skip) as i32 * step;
            let is_on = row.option.is_some_and(|option| page::is_chosen(document, &self.page.values, option));
            if is_on {
                self.window.fill(room.x, y, room.w, step, if focused { ACCENT } else { CHOSEN });
            }
            let color = if is_on && focused { WHITE } else if row.is_off && row.option.is_some() { 0x9a9a9a } else { ink };
            let start = room.x + dots(2.0 * dress.zoom) + if row.is_inner { dots(20.0 * dress.zoom) } else { 0 };
            let middle = y + dots(step as f32 / 2.0 + (up - down) / 2.0) - dress.size * 3 / 4;
            self.text(&dress.set, (start, middle), dress.size, color, dress.bold || row.option.is_none(), &row.label);
        }
        self.slider(room, rows.len(), shown, skip);
    }

    /// O risco que diz em que altura se vai, se não se vê tudo.
    fn slider(&self, room: Area, count: usize, shown: usize, skip: usize) {
        if count <= shown || self.window.desk().is_some() {
            return;
        }
        let height = (room.h * shown as i32 / count as i32).max(12).min(room.h);
        let y = room.y + (room.h - height) * skip as i32 / (count - shown) as i32;
        self.window.panel((room.x + room.w - 6, y), (5, height), 2, 0, 0x7050_5870);
    }

    /// O calendário ou o relógio ao lado de uma data.
    fn symbol(&self, when: When, room: Area, zoom: f32, ink: u32) {
        let window = self.window;
        let size = dots(12.0 * zoom).max(8);
        let (x, y) = (room.x + room.w - size - dots(4.0 * zoom), room.y + (room.h - size) / 2);
        if when == When::Time {
            window.panel((x, y), (size, size), size / 2, 1, solid(ink));
            window.fill(x + size / 2, y + 3, 1, size / 2 - 2, ink);
            window.fill(x + size / 2, y + size / 2, size / 4 + 1, 1, ink);
        } else {
            window.panel((x, y + 1), (size, size - 1), 1, 1, solid(ink));
            window.fill(x, y + 1, size, size / 4 + 1, ink);
            window.fill(x + size / 4, y - 1, 1, 2, ink);
            window.fill(x + size - size / 4 - 1, y - 1, 1, 2, ink);
        }
    }

    /// Uma linha dentro de um campo, com o cursor antes das últimas `after` letras. Se não
    /// couber, mostra a parte onde ele está.
    fn written(&self, dress: &Dress, own: Area, y: i32, color: u32, text: &str, after: Option<usize>) {
        let (start, cursor) = line_start(dress, own, text, after);
        self.text(&dress.set, (start, y), dress.size, color, dress.bold, text);
        if let Some(cursor) = cursor {
            self.window.fill(start + cursor, y, 2, dress.size, ACCENT);
        }
    }

    /// A cor que está por trás do que se escreve num campo.
    fn paper_of(&self, dress: &Dress) -> u32 {
        dress.panel.as_ref().map(|panel| panel.paper).filter(|paper| paper >> 24 > 127).map_or(self.page.layout.paper, plain)
    }
}

/// Onde começa um texto num campo, e a que distância daí está o cursor.
pub fn line_start(dress: &Dress, own: Area, text: &str, after: Option<usize>) -> (i32, Option<i32>) {
    let whole = dots(dress.set.width(text));
    let cursor = after.map(|after| dots(dress.set.reach(text, text.chars().count().saturating_sub(after))));
    let free = own.w - whole - 2 * i32::from(cursor.is_some());
    let shift = match (cursor, dress.align) {
        (Some(cursor), _) if free < 0 => (own.w - 2 - cursor).min(0),
        (None, _) if free < 0 => 0,
        (_, TextAlign::Start) => 0,
        (_, TextAlign::Center | TextAlign::AllCenter) => free / 2,
        (_, TextAlign::End) => free,
    };
    (own.x + shift, cursor)
}

/// Se este campo também mostra os segundos.
pub fn has_seconds(document: &Document, node: usize, text: &str) -> bool {
    let step = document.nodes[node].attribute("step").and_then(|step| fields::number(step.trim()));
    step.is_some_and(|step| step > 0.0 && step % 60.0 != 0.0) || text.split(':').count() > 2
}
