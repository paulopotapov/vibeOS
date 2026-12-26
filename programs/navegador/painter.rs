//! Desenha o que se vê de uma página, já com o que a pessoa escreveu nos campos.

use super::bend::Sheet;
use super::css::dots;
use super::css::look::{Fit, Shadow, TextAlign};
use super::faces::Set;
use super::page::{Area, Dress, Panel};
use super::*;

const WHITE: u32 = 0xffffff;
/// As mais pequenas juntam-se umas às outras antes de se repetirem pelo fundo.
const TILE: i32 = 64;

pub struct Painter<'a> {
    pub window: &'a Window,
    pub page: &'a Page,
    pub focus: Focus,
    pub line: &'a Line<'static>,
    pub search: &'a Search,
    pub selection: Option<(Spot, Spot)>,
    pub shows_numbers: bool,
    pub glow: Option<usize>,
}

/// A parte sem cor de 0xAARRGGBB.
fn plain(color: u32) -> u32 {
    color & 0xff_ffff
}

impl Painter<'_> {
    pub fn page(&self) {
        let window = self.window;
        let layout = &self.page.layout;
        let view = Area { x: 0, y: BAR, w: window.width, h: window.height - BAR };
        window.fill(view.x, view.y, view.w, view.h, plain(layout.paper));
        self.items(0, view);
        window.clip(view.x, view.y, view.w, view.h);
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
        self.items(0, view);
        window.clip(0, 0, window.width, window.height);
    }

    /// O mesmo retângulo da folha, a contar do canto da janela.
    fn in_window(&self, area: Area) -> Area {
        Area { y: area.y - self.page.scroll + BAR, ..area }
    }

    /// Pinta o que está na página, fora das caixas tortas, ou então dentro de uma delas.
    fn items(&self, bend: u32, view: Area) {
        let (window, layout) = (self.window, &self.page.layout);
        let mut clip = view;
        window.clip(clip.x, clip.y, clip.w, clip.h);
        let mut done = Vec::new();
        for index in &layout.order {
            let index = *index as usize;
            let item = &layout.items[index];
            if item.bend != bend {
                // Uma caixa torta pinta-se toda de uma vez, no sítio da primeira coisa que tem.
                if let Some(inner) = layout.next_bend(bend, item.bend).filter(|inner| !done.contains(inner)) {
                    done.push(inner);
                    self.bent(inner, view);
                    window.clip(clip.x, clip.y, clip.w, clip.h);
                }
                continue;
            }
            let y = item.y - self.page.scroll + BAR;
            // A sombra pode ver-se mesmo com a caixa já fora da janela.
            if y + item.h.max(4) < view.y - 40 || y > view.y + view.h + 40 {
                continue;
            }
            let wanted = item.clip.map_or(view, |own| self.in_window(own).meet(view));
            if wanted.w <= 0 || wanted.h <= 0 {
                continue;
            }
            if wanted != clip {
                clip = wanted;
                window.clip(clip.x, clip.y, clip.w, clip.h);
            }
            match &item.kind {
                Kind::Text { text, size, bold, color, struck, under, set } => {
                    self.behind(index, item, y, text);
                    self.text(set.as_ref(), (item.x, y), *size, *color, *bold, text);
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
                Kind::Anchor | Kind::Bend(_) => {}
            }
        }
    }

    /// Pinta uma caixa que a página rodou ou mudou de tamanho: direita, numa folha à parte, e
    /// dessa para a janela já torta.
    fn bent(&self, number: u32, view: Area) {
        let layout = &self.page.layout;
        let mut bend = layout.bends[number as usize - 1].clone();
        bend.area = self.in_window(bend.area);
        let clip = bend.clip.map_or(view, |own| self.in_window(own).meet(view));
        let inside = layout.items.iter().filter(|item| item.bend == number || layout.next_bend(number, item.bend).is_some());
        let areas = inside.map(|item| {
            // As sombras saem para fora da caixa.
            let more = if matches!(&item.kind, Kind::Panel(panel) if panel.shadow.is_some()) { 40 } else { 1 };
            let own = Area { x: item.x - more, y: item.y - more, w: item.w + 2 * more, h: item.h + 2 * more };
            layout.seen(own, bend::WHOLE, item.bend, number)
        });
        let Some(whole) = areas.reduce(Area::join).map(|area| self.in_window(area)) else { return };
        let to = bend.around(whole).meet(clip);
        let Some(needed) = bend.needed(to).filter(|_| to.w > 0 && to.h > 0) else { return };
        let needed = Area { x: needed.x - 1, y: needed.y - 1, w: needed.w + 2, h: needed.h + 2 }.meet(whole);
        let Some(room) = Sheet::room(needed) else { return };
        let on = |color: u32| self.window.layer((room.x, room.y), (room.w, room.h), color, || self.items(number, needed));
        let (Some(black), Some(white)) = (on(0), on(WHITE)) else { return };
        if let Some(pixels) = Sheet::between(room, black, &white).bent(&bend, to) {
            self.window.clip(clip.x, clip.y, clip.w, clip.h);
            self.window.sprite(to.x, to.y, to.w, &pixels);
        }
    }

    /// Escreve com as letras da página, ou com as do vibeOS se ela não trouxe nenhumas.
    fn text(&self, set: Option<&Set>, (x, y): (i32, i32), size: i32, color: u32, bold: bool, text: &str) {
        let Some(set) = set else { return self.window.styled(x, y, size, color, bold, text) };
        if let Some((x, y, width, pixels)) = set.paint(text, (x, y + size * 3 / 4), color, bold) {
            self.window.sprite(x, y, width as i32, &pixels);
        }
    }

    /// O que vai por trás das letras: o que se encontrou e o que está escolhido.
    fn behind(&self, index: usize, item: &Item, y: i32, text: &str) {
        let window = self.window;
        let Kind::Text { size, set, .. } = &item.kind else { return };
        let width = |letters: usize| match set {
            Some(set) => dots(set.reach(text, letters)),
            None => letters as i32 * size / 2,
        };
        let marks = &self.search.marks;
        for mark in &marks[marks.partition_point(|mark| mark.item < index)..] {
            if mark.item != index {
                break;
            }
            let color = if mark.number == self.search.current { 0xffb84d } else { 0xffe9a8 };
            window.fill(item.x + width(mark.from), y - 1, width(mark.to - mark.from), size + 3, color);
        }
        if let Some((from, to)) = self.selection {
            let (start, end) = page::covered(index, text.chars().count(), from, to);
            if start < end {
                window.fill(item.x + width(start), y - 1, width(end - start), size + 3, 0xcdc7ff);
            }
        }
    }

    /// O que se vê por cima da página: onde uma ordem acabou de mexer e os números.
    fn marks(&self) {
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
    fn tint(&self, (x, y): (i32, i32), (w, h): (i32, i32), color: u32) {
        match color >> 24 {
            0 => {}
            255 => self.window.fill(x, y, w, h, plain(color)),
            _ => self.window.panel((x, y), (w, h), (0, 0), 0, color, None),
        }
    }

    fn panel(&self, panel: &Panel, (x, y): (i32, i32), (w, h): (i32, i32), clip: Area) {
        let window = self.window;
        // Os cantos nunca passam de metade do lado.
        let corners = (panel.radius.min(w.min(h) / 2).max(0), panel.square);
        if let Some(shadow) = &panel.shadow {
            self.shadow(shadow, (x, y), (w, h), corners);
        }
        if panel.paper >> 24 != 0 {
            match corners.0 {
                0 => self.tint((x, y), (w, h), panel.paper),
                _ => window.panel((x, y), (w, h), corners, 0, panel.paper, None),
            }
        }
        if panel.backdrop.is_some() {
            self.backdrop(panel, (x, y), (w, h), clip);
        }
        if let Some(gradient) = &panel.gradient {
            let (from, to) = (gradient.from, gradient.to);
            // Só há uma transparência para o fundo todo.
            let alpha = (from >> 24).midpoint(to >> 24);
            if alpha > 0 {
                window.panel((x, y), (w, h), corners, 0, alpha << 24 | plain(from), Some((plain(to), gradient.is_across)));
            }
        }
        self.border(panel, (x, y), (w, h), corners, clip);
    }

    /// Uma sombra é a mesma caixa várias vezes, cada vez maior e mais transparente.
    fn shadow(&self, shadow: &Shadow, (x, y): (i32, i32), (w, h): (i32, i32), (radius, square): (i32, u8)) {
        let alpha = (shadow.color >> 24) as f32;
        let blur = (shadow.blur as i32).clamp(0, 60);
        let steps = (blur * 2 / 3).clamp(1, 12);
        let (away_x, away_y) = (shadow.x as i32, shadow.y as i32);
        let (x, y) = (x + away_x, y + away_y);
        // Começa e acaba devagar, para não se notar onde.
        let sum = |step: i32| {
            let part = step as f32 / steps as f32;
            (alpha * part * part * (3.0 - 2.0 * part)) as u32
        };
        for step in 0..steps {
            let more = shadow.spread as i32 + if blur > 0 { (blur - 2 * blur * step / steps) * 4 / 5 } else { 0 };
            let (w, h) = (w + 2 * more, h + 2 * more);
            let own = sum(step + 1) - sum(step);
            // Por baixo da caixa não se vê, por isso pinta-se só a parte de fora.
            let edge = more + away_x.abs().max(away_y.abs()) + radius + 1;
            if w > 0 && h > 0 && own > 0 && edge > 0 {
                let round = if radius > 0 || blur > 0 { (radius + more).max(blur / 3) } else { 0 };
                let edge = if 2 * edge < w.min(h) { edge } else { 0 };
                self.window.panel((x - more, y - more), (w, h), (round.clamp(0, w.min(h) / 2), if blur > 0 { 0 } else { square }), edge, own << 24 | plain(shadow.color), None);
            }
        }
    }

    fn border(&self, panel: &Panel, (x, y): (i32, i32), (w, h): (i32, i32), corners: (i32, u8), clip: Area) {
        let ([top, right, bottom, left], edge) = (panel.border, panel.edge);
        let is_even = [right, bottom, left] == [top; 3] && edge[1..] == [edge[0]; 3];
        if is_even {
            if top > 0 && edge[0] >> 24 != 0 {
                self.window.panel((x, y), (w, h), corners, top, edge[0], None);
            }
            return;
        }
        // Se só faltam lados, como nos separadores, é a borda toda com o que falta de fora.
        let seen: Vec<usize> = (0..4).filter(|side| panel.border[*side] > 0 && edge[*side] >> 24 != 0).collect();
        let is_alike = seen.iter().all(|side| (panel.border[*side], edge[*side]) == (panel.border[seen[0]], edge[seen[0]]));
        if corners.0 > 0 && corners.1 != 15 && is_alike && (2..4).contains(&seen.len()) {
            let more = |side: usize| if seen.contains(&side) { 0 } else { corners.0 + panel.border[seen[0]] };
            let whole = ((x - more(3), y - more(0)), (w + more(3) + more(1), h + more(0) + more(2)));
            let own = Area { x, y, w, h }.meet(clip);
            self.window.clip(own.x, own.y, own.w, own.h);
            self.window.panel(whole.0, whole.1, corners, panel.border[seen[0]], edge[seen[0]], None);
            self.window.clip(clip.x, clip.y, clip.w, clip.h);
            return;
        }
        if corners.0 > 0 && corners.1 != 15 && !seen.is_empty() {
            self.round_border(panel, Area { x, y, w, h }, corners, clip);
            return;
        }
        // Lados diferentes encontram-se na diagonal. É assim que as páginas fazem triângulos.
        let is_thin = top.max(right).max(bottom).max(left) <= 2;
        for (size, color, is_top) in [(top, edge[0], true), (bottom, edge[2], false)] {
            if size <= 0 || color >> 24 == 0 {
                continue;
            }
            let start = |row: i32| if is_top { y + row } else { y + h - 1 - row };
            if is_thin {
                self.tint((x, start(if is_top { 0 } else { size - 1 })), (w, size), color);
                continue;
            }
            for row in 0..size {
                let (from, to) = (left * row / size, right * row / size);
                self.tint((x + from, start(row)), (w - from - to, 1), color);
            }
        }
        for (size, color, is_left) in [(left, edge[3], true), (right, edge[1], false)] {
            if size <= 0 || color >> 24 == 0 {
                continue;
            }
            let start = |column: i32| if is_left { x + column } else { x + w - 1 - column };
            if is_thin || top + bottom == 0 {
                self.tint((start(if is_left { 0 } else { size - 1 }), y + top), (size, h - top - bottom), color);
                continue;
            }
            for column in 0..size {
                let (from, to) = (top * column / size, bottom * column / size);
                self.tint((start(column), y + from), (1, h - from - to), color);
            }
        }
    }

    /// A borda de uma caixa redonda com os lados diferentes, como as rodas que dizem que uma
    /// página ainda está a chegar. Cada lado é a volta toda, cortada pelas diagonais. Se o fundo
    /// tapa tudo, pinta-se cheia e põe-se o meio por cima, e cada lado pode ter a sua grossura.
    fn round_border(&self, panel: &Panel, own: Area, corners: (i32, u8), clip: Area) {
        let is_solid = panel.paper >> 24 == 255 && panel.gradient.is_none() && panel.backdrop.is_none();
        let side = |side: usize, area: Area| {
            let (size, color, seen) = (panel.border[side], panel.edge[side], area.meet(clip));
            if size > 0 && color >> 24 != 0 && seen.w > 0 && seen.h > 0 {
                self.window.clip(seen.x, seen.y, seen.w, seen.h);
                self.window.panel((own.x, own.y), (own.w, own.h), corners, if is_solid { 0 } else { size }, color, None);
            }
        };
        let most = panel.border.iter().fold(0, |most, size| most.max(*size)) + corners.0 + 1;
        let most = most.min((own.h + 1) / 2);
        let [top, right, bottom, left] = panel.border;
        for row in 0..most {
            for (at, vertical, y) in [(0, top, own.y + row), (2, bottom, own.y + own.h - 1 - row)] {
                if at == 2 && 2 * row + 1 == own.h {
                    continue;
                }
                let across = |size: i32| if vertical > 0 { (row * size / vertical).min(own.w / 2) } else { own.w / 2 };
                let (from, to) = (across(left), across(right));
                side(3, Area { x: own.x, y, w: from, h: 1 });
                side(at, Area { x: own.x + from, y, w: own.w - from - to, h: 1 });
                side(1, Area { x: own.x + own.w - to, y, w: to, h: 1 });
            }
        }
        // No meio já só há os dos lados.
        let half = own.w / 2;
        side(3, Area { x: own.x, y: own.y + most, w: half, h: own.h - 2 * most });
        side(1, Area { x: own.x + half, y: own.y + most, w: own.w - half, h: own.h - 2 * most });
        if is_solid {
            let inner = Area { x: own.x + left, y: own.y + top, w: own.w - left - right, h: own.h - top - bottom };
            let tall = own.h / 2;
            for (corner, x, y, w, h, sides) in [(0, own.x, own.y, half, tall, (top, left)), (1, own.x + half, own.y, own.w - half, tall, (top, right)), (2, own.x + half, own.y + tall, own.w - half, own.h - tall, (bottom, right)), (3, own.x, own.y + tall, half, own.h - tall, (bottom, left))] {
                let seen = Area { x, y, w, h }.meet(clip);
                let is_square = corners.1 >> corner & 1 == 1 || sides.0.max(sides.1) >= corners.0;
                let round = if is_square { 0 } else { corners.0 - (sides.0 + sides.1) / 2 };
                if seen.w > 0 && seen.h > 0 && inner.w > 0 && inner.h > 0 {
                    self.window.clip(seen.x, seen.y, seen.w, seen.h);
                    self.window.panel((inner.x, inner.y), (inner.w, inner.h), (round.clamp(0, inner.w.min(inner.h) / 2), 0), 0, panel.paper, None);
                }
            }
        }
        self.window.clip(clip.x, clip.y, clip.w, clip.h);
    }

    /// A imagem do fundo de uma caixa, talvez repetida.
    fn backdrop(&self, panel: &Panel, (x, y): (i32, i32), (w, h): (i32, i32), clip: Area) {
        let Some((backdrop, picture)) = panel.backdrop.as_ref().and_then(|one| Some((one, self.page.backdrops.get(&self.page.backdrop_address(one)?)?.as_ref()?))) else { return };
        let way = &backdrop.way;
        let (real_w, real_h) = picture.size();
        let fitted = |scale: f32| ((real_w as f32 * scale) as i32, (real_h as f32 * scale) as i32);
        let (by_w, by_h) = (w as f32 / real_w as f32, h as f32 / real_h as f32);
        let (wide, tall) = match way.fit {
            Fit::Cover => fitted(by_w.max(by_h) + 0.001),
            Fit::Contain => fitted(by_w.min(by_h)),
            _ => match (css::measure(&way.size[0], Some(w)), css::measure(&way.size[1], Some(h))) {
                (Some(wide), Some(tall)) => (wide, tall),
                (Some(wide), None) => fitted(wide as f32 / real_w as f32),
                (None, Some(tall)) => fitted(tall as f32 / real_h as f32),
                (None, None) => (real_w, real_h),
            },
        };
        let (wide, tall) = (wide.clamp(1, 4000), tall.clamp(1, 4000));
        let at = |axis: usize, room: i32| css::measure(&way.at[axis], Some(room)).unwrap_or(0);
        let (mut left, mut top) = (at(0, w - wide), at(1, h - tall));
        let repeats = way.repeats;
        let own = Area { x, y, w, h }.meet(clip);
        if own.w <= 0 || own.h <= 0 {
            return;
        }
        // Só se prepara o que se vê, e as que se repetem preparam-se já com várias juntas.
        let (mut many_w, mut many_h) = (wide, tall);
        if repeats[0] {
            left = left.rem_euclid(wide) - wide;
            many_w = wide * (TILE / wide).max(1);
        }
        if repeats[1] {
            top = top.rem_euclid(tall) - tall;
            many_h = tall * (TILE / tall).max(1);
        }
        let shown = self.page.shown_backdrop(picture, (wide, tall), (many_w, many_h));
        self.window.clip(own.x, own.y, own.w, own.h);
        let mut row = y + top;
        while row < own.y + own.h {
            let mut column = x + left;
            while column < own.x + own.w && row + many_h > own.y {
                if column + many_w > own.x {
                    self.rows(&shown, (column, row), own);
                }
                column += many_w;
                if !repeats[0] {
                    break;
                }
            }
            row += many_h;
            if !repeats[1] {
                break;
            }
        }
        self.window.clip(clip.x, clip.y, clip.w, clip.h);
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
        match self.page.pictures.get(&node) {
            Some(shown) if shown.width == item.w => self.rows(shown, (item.x, y), clip),
            // Ainda não chegou. Se já se sabe que não presta, também não se faz de conta.
            _ => window.fill(item.x, y, item.w, item.h, colors::BOX),
        }
    }

    fn field(&self, item: &Item, dress: &Dress, y: i32, clip: Area) {
        let (window, size) = (self.window, dress.size);
        let Some(index) = item.node else { return };
        let document = &self.page.document;
        let value = page::value(document, &self.page.values, index);
        let kind = page::field(document, index).unwrap_or(Field::Button);
        let focused = self.focus == Focus::Field(index);
        let (x, w, h) = (item.x, item.w, item.h);
        let middle = y + (h - size) / 2;
        let is_off = document.is_disabled(index);
        let [above, right, below, left] = dress.padding;
        // Um campo nunca escreve por fora dele.
        let own = Area { x: x + left.min(w / 2), y, w: (w - left - right).max(1), h }.meet(clip);
        let within = |draw: &dyn Fn()| {
            if own.w > 0 && own.h > 0 {
                window.clip(own.x, own.y, own.w, own.h);
                draw();
                window.clip(clip.x, clip.y, clip.w, clip.h);
            }
        };
        if matches!(kind, Field::Submit | Field::Button) {
            let mut ink = dress.color;
            match &dress.panel {
                Some(panel) => self.panel(panel, (x, y), (w, h), clip),
                // O botão do vibeOS, para quem não pediu outro.
                None => {
                    let (paper, own) = match kind {
                        _ if is_off => (0xeceef4, 0xa9afc2),
                        Field::Submit => (ACCENT, WHITE),
                        _ => (0xdcdff0, colors::TEXT),
                    };
                    window.rounded(x, y, w, h, paper);
                    ink = own;
                }
            }
            if dress.is_full {
                return;
            }
            let label = boxes::cased(&page::drawn_label(document, index), dress.case).into_owned();
            let room = own.w - dress.set.as_ref().map_or_else(|| page::width(&label, size), |set| dots(set.width(&label)));
            let start = x + left + match dress.align {
                TextAlign::Start => 0,
                TextAlign::Center | TextAlign::AllCenter => room / 2,
                TextAlign::End => room,
            };
            let middle = match dress.set.as_ref().and_then(|set| set.heights()) {
                Some((up, down, _)) => y + above + dots((h - above - below) as f32 / 2.0 + (up - down) / 2.0) - size * 3 / 4,
                None => middle,
            };
            self.text(dress.set.as_ref(), (start.max(x), middle), size, ink, dress.bold, &label);
            return;
        }
        let is_box = matches!(kind, Field::Check | Field::Radio);
        if is_box {
            // Estes são sempre iguais, a não ser no tamanho.
            let round = if kind == Field::Radio { w.min(h) / 2 } else { (w / 5).min(3) };
            window.panel((x, y), (w, h), (round, 0), 0, 0xff00_0000 | if value.on { ACCENT } else { WHITE }, None);
            window.panel((x, y), (w, h), (round, 0), 1, 0xff00_0000 | if value.on || focused { ACCENT } else { 0x8b91a7 }, None);
            if value.on && kind == Field::Radio {
                window.circle(x + w / 2, y + h / 2, (w / 5).max(1), WHITE);
            } else if value.on {
                window.styled(x + w / 2 - h / 4, y, h, WHITE, true, "✓");
            }
            return;
        }
        if let Some(panel) = &dress.panel {
            self.panel(panel, (x, y), (w, h), clip);
        }
        if focused {
            let corners = dress.panel.as_ref().map_or((0, 0), |panel| (panel.radius.min(h / 2), panel.square));
            window.panel((x, y), (w, h), corners, 2, 0xff00_0000 | ACCENT, None);
        }
        let room = (own.w / (size / 2).max(1)).max(1) as usize;
        let faint = |color: u32| css::values::over(0x8000_0000 | color, self.paper_of(dress));
        within(&|| match kind {
            Field::Choice => {
                let label = page::options(document, index).into_iter().find(|(_, other)| *other == value.text).map_or(value.text.clone(), |(label, _)| label);
                window.text(own.x, middle, size, dress.color, &label.chars().take(room.saturating_sub(2)).collect::<String>());
                window.text(own.x + own.w - size / 2, middle, size, faint(dress.color), "▾");
            }
            Field::Area => {
                let step = size + size / 4;
                let rows = ((h - above - below) / step).max(1) as usize;
                // A escrever, vê-se o fim; senão, o princípio.
                let lines: Vec<&str> = value.text.split('\n').collect();
                let skip = if focused { lines.len().saturating_sub(rows) } else { 0 };
                if value.text.is_empty() && !focused {
                    let hint = document.nodes[index].attribute("placeholder").unwrap_or("");
                    window.text(own.x, y + above + 2, size, faint(dress.color), hint);
                }
                for (row, line) in lines.iter().skip(skip).take(rows).enumerate() {
                    let count = line.chars().count();
                    let shown: String = line.chars().skip(if focused { count.saturating_sub(room.saturating_sub(1)) } else { 0 }).take(room).collect();
                    let top = y + above + 2 + row as i32 * step;
                    window.text(own.x, top, size, dress.color, &shown);
                    if focused && skip + row + 1 == lines.len() {
                        window.fill(own.x + shown.chars().count() as i32 * (size / 2), top, 2, size, ACCENT);
                    }
                }
            }
            _ => {
                let text = if focused { self.line.text() } else { &value.text };
                if text.is_empty() && !focused {
                    let hint = document.nodes[index].attribute("placeholder").unwrap_or("");
                    window.text(own.x, middle, size, faint(dress.color), &hint.chars().take(room).collect::<String>());
                } else {
                    let text = if kind == Field::Secret { "•".repeat(text.chars().count()) } else { text.to_string() };
                    let cursor = focused.then(|| self.line.after_cursor());
                    draw_line(window, (own.x, middle), room, size, dress.color, &text, cursor);
                }
            }
        });
    }

    /// A cor que está por trás do que se escreve num campo.
    fn paper_of(&self, dress: &Dress) -> u32 {
        dress.panel.as_ref().map(|panel| panel.paper).filter(|paper| paper >> 24 > 127).map_or(self.page.layout.paper, plain)
    }
}
