//! Desenha o que se vê de uma página, já com o que a pessoa escreveu nos campos.

use super::board::Board;
use super::css::dots;
use super::editable;
use super::css::look::Stroke;
use super::entries::Entry;
use super::faces::Set;
use super::frames::Frame;
use super::page::{Area, Dip, Panel};
use super::rounds::Round;
use super::*;

pub const WHITE: u32 = 0xffffff;

pub struct Painter<'a> {
    pub window: Board<'a>,
    pub page: &'a Page,
    pub focus: Focus,
    pub line: &'a Line<'static>,
    pub search: &'a Search,
    pub selection: Option<(Spot, Spot)>,
    pub shows_numbers: bool,
    pub glow: Option<usize>,
    pub hover: Option<usize>,
    pub active: Option<usize>,
    pub entry: &'a Entry,
}

/// A parte sem cor de 0xAARRGGBB.
pub fn plain(color: u32) -> u32 {
    color & 0xff_ffff
}

impl Painter<'_> {
    pub fn page(&self) {
        let window = self.window;
        let layout = &self.page.layout;
        let view = Area { x: 0, y: BAR, w: window.width, h: window.height - BAR };
        window.fill(view.x, view.y, view.w, view.h, plain(layout.paper));
        self.run(&layout.order, 0, view, false);
        window.clip(view.x, view.y, view.w, view.h);
        self.caret();
        self.marks();
        if let Some((top, height)) = thumb(window, self.page) {
            window.rounded(window.width - SCROLL + 2, top, SCROLL - 4, height, 0xb4b9c9);
        }
        window.clip(0, 0, window.width, window.height);
    }

    /// Só o que está neste bocado da janela, que tem de ficar dentro da página.
    pub fn part(&self, view: Area) {
        let window = self.window;
        window.clip(view.x, view.y, view.w, view.h);
        window.fill(view.x, view.y, view.w, view.h, plain(self.page.layout.paper));
        self.run(&self.page.layout.order, 0, view, false);
        window.clip(view.x, view.y, view.w, view.h);
        self.caret();
        window.clip(0, 0, window.width, window.height);
    }

    /// O mesmo retângulo da folha, a contar do canto da janela.
    pub fn in_window(&self, area: Area) -> Area {
        Area { y: area.y - self.page.scroll + BAR, ..area }
    }

    /// Pinta estas coisas, pela ordem. `is_cut` diz que os cantos das caixas de fora já estão
    /// tratados.
    pub fn run(&self, order: &[u32], bend: u32, view: Area, is_cut: bool) {
        let (window, layout) = (self.window, &self.page.layout);
        let mut clip = view;
        window.clip(clip.x, clip.y, clip.w, clip.h);
        let mut done = Vec::new();
        let mut next = 0;
        while let Some(index) = order.get(next) {
            let first = next;
            next += 1;
            let index = *index as usize;
            let item = &layout.items[index];
            if item.bend != bend {
                // Uma caixa torta pinta-se toda de uma vez, no sítio da primeira coisa que tem.
                if let Some(inner) = layout.next_bend(bend, item.bend).filter(|inner| !done.contains(inner)) {
                    done.push(inner);
                    match layout.bends[inner as usize - 1].round {
                        0 => self.bent(inner, view),
                        round => self.within(round, view, &|view| self.bent(inner, view)),
                    }
                    window.clip(clip.x, clip.y, clip.w, clip.h);
                }
                continue;
            }
            if item.round > 0 && !is_cut {
                // As que se seguem e estão na mesma caixa vão todas com esta.
                let is_same = |index: &&u32| (layout.items[**index as usize].bend, layout.items[**index as usize].round) == (bend, item.round);
                next += order[next..].iter().take_while(is_same).count();
                let all = &order[first..next];
                self.within(item.round, view, &|view| self.run(all, bend, view, true));
                window.clip(clip.x, clip.y, clip.w, clip.h);
                continue;
            }
            let y = item.y - self.page.scroll + BAR;
            // A sombra pode ver-se mesmo com a caixa já fora da janela.
            let more = item.around();
            if y + item.h.max(4) < view.y - more || y > view.y + view.h + more {
                continue;
            }
            let wanted = item.clip.map_or(view, |own| self.in_window(own).meet(view));
            // Numa conversa comprida, quase tudo está fora da caixa que desliza.
            let is_away = item.scroll > 0 && (y + item.h.max(4) < wanted.y - more || y > wanted.y + wanted.h + more);
            if wanted.w <= 0 || wanted.h <= 0 || is_away {
                continue;
            }
            if wanted != clip {
                clip = wanted;
                window.clip(clip.x, clip.y, clip.w, clip.h);
            }
            match &item.kind {
                Kind::Text { text, size, bold, color, struck, under, set, dip, shadows } => {
                    self.behind(index, item, y, text);
                    if !shadows.is_empty() {
                        self.glows(shadows, (item.x, y, item.w, *size), clip, |color, (x, more)| self.text(set, (item.x + x, y + more), *size, color, *bold, text));
                    }
                    if *dip == Dip::Clear {
                        continue;
                    }
                    if let Dip::From(panel, area) = dip {
                        self.ghost(set, (item.x, y), *size, text);
                        let area = Area { x: item.x + area.x, y: y + area.y, ..*area };
                        self.dipped(panel, area, clip, (item.x, y, item.w, *size), |color| self.text(set, (item.x, y), *size, color, *bold, text));
                        continue;
                    }
                    self.text(set, (item.x, y), *size, *color, *bold, text);
                    if *under {
                        // Sem folhas de estilo, o risco das ligações é mais claro do que elas.
                        let color = if item.node.is_some() && !self.page.styles.is_dressed { 0xb9b3ee } else { *color };
                        window.fill(item.x, y + size * 17 / 20 + 1, item.w, (size / 24).max(1), color);
                    }
                    if *struck {
                        window.fill(item.x, y + size * 11 / 20, item.w, (size / 24).max(1), *color);
                    }
                }
                Kind::Fill(color) => window.fill(item.x, y, item.w, item.h, *color),
                Kind::Panel(panel) => self.panel(panel, (item.x, y), (item.w, item.h), clip),
                Kind::Picture(node) => self.picture(item, *node, y, clip),
                Kind::Dot(color) => window.circle(item.x, y, item.w, *color),
                Kind::Field(dress) => self.field(item, dress, y, clip),
                Kind::Scroll(number) => {
                    let Some(one) = layout.scrollers.get((*number as usize).wrapping_sub(1)) else { continue };
                    for thumb in [true, false].into_iter().filter_map(|down| one.thumb(down)) {
                        let at = self.in_window(thumb);
                        window.panel((at.x, at.y), (at.w, at.h), thumb.w.min(thumb.h) / 2, 0, 0xb080_8694);
                    }
                }
                Kind::Anchor | Kind::Gap(_) | Kind::Bend(_) | Kind::Round(_) => {}
            }
        }
    }

    pub fn text(&self, set: &Set, (x, y): (i32, i32), size: i32, color: u32, bold: bool, text: &str) {
        if let Some(mut press) = self.window.press() {
            return press.text(set, (x as f32, (y + size * 3 / 4) as f32), color, bold, text, true);
        }
        if let Some((x, y, width, pixels)) = set.paint(text, (x, y + size * 3 / 4), color, bold) {
            self.window.sprite(x, y, width as i32, &pixels);
        }
    }

    /// Um texto que já se vê numa imagem: no papel ainda se escolhe e se procura.
    pub fn ghost(&self, set: &Set, (x, y): (i32, i32), size: i32, text: &str) {
        if let Some(mut press) = self.window.press() {
            press.text(set, (x as f32, (y + size * 3 / 4) as f32), 0, false, text, false);
        }
    }

    fn marked(&self) -> Option<(Spot, Spot)> {
        let marked = self.page.marked.filter(|marked| marked.start != marked.end)?;
        let (document, layout) = (&self.page.document, &self.page.layout);
        let spot = |(node, offset): (usize, usize)| (node < document.nodes.len()).then(|| editable::spot_of(document, layout, (node, offset))).flatten();
        Some((spot(marked.start)?, spot(marked.end)?))
    }

    /// O cursor de um `contenteditable`, da cor das letras.
    fn caret(&self) {
        const HALF: u64 = 530;
        let Some(marked) = self.page.marked.filter(|marked| marked.is_caret && self.focus == Focus::Page) else { return };
        let (document, layout) = (&self.page.document, &self.page.layout);
        let (node, offset) = marked.focus;
        if node >= document.nodes.len() || system::time().saturating_sub(marked.since) / HALF % 2 != 0 {
            return;
        }
        let Some(found) = editable::caret(document, layout, node, offset) else { return };
        let element = if document.nodes[node].name.is_empty() { document.nodes[node].parent.unwrap_or(node) } else { node };
        let color = layout.looks.get(element).and_then(Option::as_ref).map_or(0, |look| plain(look.letters.ink()));
        let area = self.in_window(found.area);
        self.window.fill(area.x, area.y - 1, 2, area.h + 3, color);
    }

    /// O que vai por trás das letras: o que se encontrou e o que está escolhido.
    fn behind(&self, index: usize, item: &Item, y: i32, text: &str) {
        let window = self.window;
        let Kind::Text { size, set, .. } = &item.kind else { return };
        let width = |letters: usize| dots(set.reach(text, letters));
        let marks = &self.search.marks;
        for mark in &marks[marks.partition_point(|mark| mark.item < index)..] {
            if mark.item != index {
                break;
            }
            let color = if mark.number == self.search.current { 0xffb84d } else { 0xffe9a8 };
            window.fill(item.x + width(mark.from), y - 1, width(mark.to - mark.from), size + 3, color);
        }
        // O que se escolheu com o rato, ou o que os programas escolheram.
        if let Some((from, to)) = self.selection.or_else(|| self.marked()) {
            let (start, end) = page::covered(index, text.chars().count(), from, to);
            if start < end {
                window.fill(item.x + width(start), y - 1, width(end - start), size + 3, 0xcdc7ff);
            }
        }
    }

    /// O que se vê por cima da página: onde uma ordem acabou de mexer e os números.
    pub fn marks(&self) {
        let (window, page) = (self.window, self.page);
        let to_window = |y: i32| y - page.scroll + BAR;
        for item in self.glow.map_or(Vec::new(), |node| page.numbers.parts(&page.document, &page.layout, node)) {
            let (x, y, w, h) = (item.x - 5, to_window(item.y) - 5, item.w + 10, item.h + 10);
            for (x, y, w, h) in [(x, y, w, 3), (x, y + h - 3, w, 3), (x, y, 3, h), (x + w - 3, y, 3, h)] {
                window.fill(x, y, w, h, GLOW);
            }
        }
        if !self.shows_numbers {
            return;
        }
        for (number, _, item) in page.numbers.places(&page.document, &page.layout) {
            // Por cima do canto, sem tapar a primeira letra.
            let y = to_window(item.y) - if matches!(item.kind, Kind::Field(_)) { 8 } else { 13 };
            if y < BAR - 14 || y > window.height {
                continue;
            }
            let text = number.to_string();
            let width = text.len() as i32 * 6 + 8;
            let x = (item.x - 6).max(0);
            window.fill(x - 1, y - 1, width + 2, 16, WHITE);
            window.fill(x, y, width, 14, GLOW);
            window.styled(x + 4, y + 1, 12, 0x2a1a00, true, &text);
        }
    }

    /// Uma cor que pode deixar ver o que está por trás.
    pub fn tint(&self, (x, y): (i32, i32), (w, h): (i32, i32), color: u32) {
        match color >> 24 {
            0 => {}
            255 => self.window.fill(x, y, w, h, plain(color)),
            _ => self.window.panel((x, y), (w, h), 0, 0, color),
        }
    }

    pub fn panel(&self, panel: &Panel, (x, y): (i32, i32), (w, h): (i32, i32), clip: Area) {
        let own = Round::new(Area { x, y, w, h }, panel.corners);
        for shadow in panel.shadows.iter().rev().filter(|shadow| !shadow.is_inside && shadow.color >> 24 != 0) {
            self.shadow(&own, shadow, clip);
        }
        self.ground(panel, &own, clip);
        if panel.shadows.iter().any(|shadow| shadow.is_inside) {
            let room = own.inside(panel.border.map(|side| side as f32));
            for shadow in panel.shadows.iter().rev().filter(|shadow| shadow.is_inside && shadow.color >> 24 != 0) {
                self.sunk(&room, shadow, clip);
            }
        }
        self.border(panel, own, clip);
        if let Some(outline) = &panel.outline {
            self.outline(&own, outline, clip);
        }
    }

    fn border(&self, panel: &Panel, own: Round, clip: Area) {
        let ([top, right, bottom, left], edge) = (panel.border, panel.edge);
        let is_solid = (0..4).all(|side| panel.border[side] <= 0 || edge[side] >> 24 == 0 || panel.lines[side] == Stroke::Solid);
        // O mais comum são riscos a direito: um retângulo por lado. Os mais grossos encontram-se
        // na diagonal, e é assim que as páginas fazem triângulos.
        let is_alike = edge[1..] == [edge[0]; 3] && edge[0] >> 24 == 255;
        // No papel, só vale a pena pintar a diagonal onde se encontram duas cores.
        let is_apart = || (0..4).all(|side| [side, (side + 1) % 4].iter().any(|side| panel.border[*side] <= 0) || edge[side] == edge[(side + 1) % 4]);
        if own.is_square() && is_solid && (is_alike || top.max(right).max(bottom).max(left) <= 2 || self.window.desk().is_some() && is_apart()) {
            let Area { x, y, w, h } = own.area();
            self.tint((x, y), (w, top), edge[0]);
            self.tint((x, y + h - bottom), (w, bottom), edge[2]);
            self.tint((x, y + top), (left, h - top - bottom), edge[3]);
            self.tint((x + w - right, y + top), (right, h - top - bottom), edge[1]);
            return;
        }
        self.frame(&Frame { own, sides: panel.border, colors: edge, lines: panel.lines }, clip);
    }

    /// Só as linhas de uma imagem que se veem.
    fn rows(&self, shown: &Shown, (x, y): (i32, i32), clip: Area) {
        let height = shown.pixels.len() as i32 / shown.width.max(1);
        let first = (clip.y - y).clamp(0, height);
        let last = (clip.y + clip.h - y).clamp(first, height);
        let part = &shown.pixels[(first * shown.width) as usize..(last * shown.width) as usize];
        if part.is_empty() {
            return;
        }
        if shown.is_clear {
            self.window.sprite(x, y + first, shown.width, part);
        } else {
            self.window.pixels(x, y + first, shown.width, part);
        }
    }

    fn picture(&self, item: &Item, node: usize, y: i32, clip: Area) {
        let window = self.window;
        if self.inner(node, (item.x, y, item.w, item.h), clip) {
            return;
        }
        if let Some((desk, photo)) = window.desk().and_then(|desk| Some((desk, *desk.photos.get(&node)?))) {
            return self.photo(&mut desk.press.borrow_mut(), photo, item, node, y);
        }
        match self.page.pictures.get(&node) {
            Some(shown) if shown.width == item.w => self.rows(shown, (item.x, y), clip),
            // Ainda não chegou. Se já se sabe que não presta, também não se faz de conta.
            _ => window.fill(item.x, y, item.w, item.h, colors::BOX),
        }
    }
}
