//! As caixas que se pintam à parte: as tortas, as que deixam ver o que está por trás, as que se
//! desfocam ou recortam, e as que têm os cantos redondos e cortam o que está lá dentro.

use super::bend::{Bend, Sheet, Turn};
use super::css::veil::{Blend, Filter, Veil};
use super::page::Area;
use super::press::Cut;
use super::shapes::Matrix;
use super::painter::{Painter, WHITE};
use super::rounds::Round;
use super::shades::mask_row;
use super::veils::{blend_row, filter, mix_row, spill, thin_row, Beyond, Outline};
use alloc::vec;
use super::*;

fn grown(area: Area, more: i32) -> Area {
    Area { x: area.x - more, y: area.y - more, w: area.w + 2 * more, h: area.h + 2 * more }
}

impl Painter<'_> {
    /// Pinta o que está numa caixa que corta pelos cantos. Pinta-se tudo, e nos cantos volta-se a
    /// pôr o que lá estava antes.
    pub fn within(&self, number: u32, view: Area, paint: &dyn Fn(Area)) {
        let layout = &self.page.layout;
        let mut rounds = Vec::new();
        let (mut whole, mut at) = (view, number);
        while let Some(round) = (at as usize).checked_sub(1).and_then(|at| layout.rounds.get(at)) {
            let shape = Round::new(self.in_window(round.area), round.corners);
            whole = whole.meet(shape.area());
            rounds.push(shape);
            at = round.parent;
        }
        if whole.w <= 0 || whole.h <= 0 {
            return;
        }
        if let Some(desk) = self.window.desk() {
            let cuts: Vec<Cut> = rounds.iter().map(|round| Cut::Round(*round)).collect();
            desk.press.borrow_mut().open(&cuts, Matrix::SAME, 1.0, Blend::Normal);
            paint(whole);
            return desk.press.borrow_mut().close();
        }
        // Até onde chegam os cantos, de cada lado.
        let (right, bottom) = (whole.x + whole.w, whole.y + whole.h);
        let mut edges = (whole.x, whole.y, right, bottom);
        for round in &rounds {
            let ([up, east, down, west], own) = (round.reach(), round.area());
            let far = |size: f32| -(super::maths::floor32(-size) as i32);
            edges = (edges.0.max(own.x + far(west)), edges.1.max(own.y + far(up)), edges.2.min(own.x + own.w - far(east)), edges.3.min(own.y + own.h - far(down)));
        }
        let (left, top) = (edges.0.min(right), edges.1.min(bottom));
        let (east, low) = (edges.2.max(left), edges.3.max(top));
        let area = |x: i32, y: i32, right: i32, bottom: i32| Area { x, y, w: right - x, h: bottom - y };
        let corners = [area(whole.x, whole.y, left, top), area(east, whole.y, right, top), area(east, low, right, bottom), area(whole.x, low, left, bottom)];
        let before = corners.map(|part| (part.w > 0 && part.h > 0).then(|| self.window.peek((part.x, part.y), (part.w, part.h))).flatten());
        paint(whole);
        self.window.clip(whole.x, whole.y, whole.w, whole.h);
        for (part, old) in corners.into_iter().zip(before) {
            let Some(old) = old else { continue };
            let wide = part.w as usize;
            let (mut cover, mut other) = (vec![0u8; wide * part.h as usize], vec![0u8; wide]);
            for (row, y) in cover.chunks_mut(wide).zip(part.y..) {
                row.fill(255);
                for round in &rounds {
                    round.row(y, part.x, &mut other);
                    mask_row(row, &other, false);
                }
            }
            self.restore(part, &old, &cover);
        }
    }

    /// Volta a pôr o que lá estava antes onde a máscara não tapa.
    fn restore(&self, area: Area, old: &[u32], cover: &[u8]) {
        let Some(mut new) = self.window.peek((area.x, area.y), (area.w, area.h)) else { return };
        mix_row(&mut new, old, cover);
        self.window.pixels(area.x, area.y, area.w, &new);
    }

    /// Pinta uma caixa que tem de ir toda de uma vez: ou por cima da janela, e depois mistura-se com
    /// o que lá estava, ou direita numa folha à parte, e dessa para a janela.
    pub fn bent(&self, number: u32, view: Area) {
        let layout = &self.page.layout;
        let own = &layout.bends[number as usize - 1];
        let turn = own.turn(BAR - self.page.scroll);
        let place = self.in_window(own.area);
        let clip = own.clip.map_or(view, |own| self.in_window(own).meet(view));
        let usual = Veil::default();
        let veil = own.veil.as_deref().unwrap_or(&usual);
        let inside = self.inside(number);
        let glass = veil.glass.as_deref().filter(|_| place.w > 0 && place.h > 0);
        let filters = veil.filters.as_deref().unwrap_or(&[]);
        let has_blends = own.order.iter().any(|index| self.blended(number, *index).is_some());
        if self.window.desk().is_some() {
            return self.bent_on_paper(number, veil, &turn, place, inside, clip);
        }
        let is_plain = turn.is_straight() && filters.is_empty() && veil.blend == Blend::Normal && !has_blends;
        let Some(whole) = (if glass.is_some() && is_plain { Some(inside.map_or(place, |area| area.join(place))) } else { inside }) else {
            return self.glass(own, glass, place, &turn, clip);
        };
        if is_plain {
            let to = whole.meet(clip);
            if to.w <= 0 || to.h <= 0 {
                return;
            }
            let cover = self.cover(own, veil, place, to);
            // Primeiro o vidro, já com a transparência dele, e só depois o que tem em cima.
            match &cover {
                Some(_) => self.glass(own, glass, place, &turn, clip),
                None => _ = glass.map(|filters| self.frost(own, filters, place, to, None)),
            }
            let old = cover.as_ref().and_then(|_| self.window.peek((to.x, to.y), (to.w, to.h)));
            self.run(&own.order, number, to, false);
            if let Some((cover, old)) = cover.zip(old) {
                self.window.clip(to.x, to.y, to.w, to.h);
                self.restore(to, &old, &cover);
            }
            return;
        }
        self.glass(own, glass, place, &turn, clip);
        let Some((to, pixels)) = self.leaf(number, whole, clip) else { return };
        self.window.clip(clip.x, clip.y, clip.w, clip.h);
        if veil.blend == Blend::Normal {
            self.window.sprite(to.x, to.y, to.w, &Sheet { area: to, pixels }.into_pixels());
        } else if let Some(mut under) = self.window.peek((to.x, to.y), (to.w, to.h)) {
            under.iter_mut().for_each(|dot| *dot |= 0xff00_0000);
            blend_row(&pixels, &mut under, veil.blend);
            self.window.pixels(to.x, to.y, to.w, &under);
        }
    }

    /// O mesmo numa folha de papel, que sabe rodar, recortar e misturar. Só o que se desfoca, muda
    /// de cor ou tem uma máscara é que vai como uma imagem.
    fn bent_on_paper(&self, number: u32, veil: &Veil, turn: &Turn, place: Area, inside: Option<Area>, clip: Area) {
        let (layout, Some(desk)) = (&self.page.layout, self.window.desk()) else { return };
        let own = &layout.bends[number as usize - 1];
        let filters = veil.filters.as_deref().unwrap_or(&[]);
        let whole = |area: Area| Cut::Round(Round::new(area, [[0.0; 2]; 4]));
        let open = |cuts: &[Cut], matrix: Matrix, alpha: f32, blend: Blend| desk.press.borrow_mut().open(cuts, matrix, alpha, blend);
        let close = || desk.press.borrow_mut().close();
        let paper_clip = |area: Area| self.window.clip(area.x, area.y, area.w, area.h);
        if let Some(glass) = veil.glass.as_deref().filter(|_| place.w > 0 && place.h > 0) {
            // O que está por trás, já fosco: pinta-se a página toda até aqui.
            let to = turn.around(place).meet(clip);
            let before = layout.order.iter().position(|index| layout.is_inside(layout.items[*index as usize].bend, number)).unwrap_or(0);
            paper_clip(to);
            self.developed_beyond(to, spill(glass), &|room| {
                self.window.fill(room.x, room.y, room.w, room.h, layout.paper & 0xff_ffff);
                self.run(&layout.order[..before], 0, room, false);
                self.glass(own, Some(glass), place, turn, room);
            });
        }
        let Some(inside) = inside else { return };
        let ghosts = |matrix: Matrix| {
            open(&[whole(clip)], matrix, 1.0, Blend::Normal);
            for index in &own.order {
                let item = &layout.items[*index as usize];
                if let Kind::Text { text, size, set, .. } = &item.kind {
                    paper_clip(inside);
                    self.ghost(set, (item.x, item.y - self.page.scroll + BAR), *size, text);
                }
            }
            close();
        };
        if !filters.is_empty() || veil.mask.is_some() {
            let to = turn.around(grown(inside, spill(filters))).meet(clip);
            if to.w <= 0 || to.h <= 0 {
                return;
            }
            // O vidro já lá está.
            open(&[], Matrix::SAME, 1.0, veil.blend);
            paper_clip(to);
            self.developed_beyond(to, spill(filters), &|room| {
                if let Some((area, pixels)) = self.leaf(number, inside, room) {
                    self.window.sprite(area.x, area.y, area.w, &Sheet { area, pixels }.into_pixels());
                }
            });
            close();
            return ghosts(turn.matrix());
        }
        let outline = veil.cut.as_ref().zip(own.panel.as_deref()).map(|((cut, edge), panel)| Outline::new(cut, &panel.inside(&Round::new(place, panel.corners), *edge)));
        let needed = turn.needed(clip).map_or(inside, |needed| needed.meet(inside));
        if needed.w <= 0 || needed.h <= 0 {
            return;
        }
        open(&[whole(clip)], turn.matrix(), own.opacity * own.outer, veil.blend);
        if let Some(outline) = &outline {
            open(&[match outline {
                Outline::Round(round) => Cut::Round(*round),
                Outline::Lines(lines, is_even_odd) => Cut::Lines(lines, *is_even_odd),
            }], Matrix::SAME, 1.0, Blend::Normal);
        }
        self.run(&own.order, number, needed, false);
        if outline.is_some() {
            close();
        }
        close();
    }

    /// Se esta coisa for de uma caixa que se mistura com o que está nesta, qual é ela.
    fn blended(&self, number: u32, index: u32) -> Option<u32> {
        let layout = &self.page.layout;
        let inner = layout.items[index as usize].bend;
        let inner = if inner == number { return None } else { layout.next_bend(number, inner)? };
        layout.bends[inner as usize - 1].veil.as_ref().filter(|veil| veil.blend != Blend::Normal).map(|_| inner)
    }

    /// Uma caixa já com tudo feito, menos misturar-se com o que está por trás: o sítio na janela,
    /// e os pontos. `whole` é onde estão as coisas dela.
    fn leaf(&self, number: u32, whole: Area, clip: Area) -> Option<(Area, Vec<u32>)> {
        let own = &self.page.layout.bends[number as usize - 1];
        let (turn, place) = (own.turn(BAR - self.page.scroll), self.in_window(own.area));
        let usual = Veil::default();
        let veil = own.veil.as_deref().unwrap_or(&usual);
        let filters = veil.filters.as_deref().unwrap_or(&[]);
        let more = spill(filters);
        let spread = grown(whole, more);
        let to = turn.around(spread).meet(clip);
        let needed = turn.needed(to).filter(|_| to.w > 0 && to.h > 0)?;
        // Um borrão precisa também do que está à volta do que se vê.
        let needed = grown(grown(needed, 1).meet(spread), more).meet(spread);
        let room = Sheet::room(needed)?;
        let mut sheet = self.gathered(number, needed, room)?;
        filter(&mut sheet.pixels, (room.w as usize, room.h as usize), filters, Beyond::Nothing);
        if let Some(cover) = self.cover(own, veil, place, room) {
            thin_row(&mut sheet.pixels, &cover);
        }
        Some((to, sheet.bent(&turn, to)?))
    }

    /// As coisas de uma caixa numa folha à parte. As que se misturam só o fazem com as outras que
    /// lá estão, e não com a página.
    fn gathered(&self, number: u32, needed: Area, room: Area) -> Option<Sheet> {
        let order = &self.page.layout.bends[number as usize - 1].order;
        let paint = |some: &[u32]| {
            let on = |color: u32| self.window.layer((room.x, room.y), (room.w, room.h), color, || self.run(some, number, needed, false));
            Some(Sheet::between(room, on(0)?, &on(WHITE)?))
        };
        let mut sheet: Option<Sheet> = None;
        let mut join = |pixels: Vec<u32>, blend: Blend| match &mut sheet {
            Some(sheet) => blend_row(&pixels, &mut sheet.pixels, blend),
            None => sheet = Some(Sheet { area: room, pixels }),
        };
        let mut done = Vec::new();
        let mut rest = order.as_slice();
        while let Some(first) = rest.first() {
            let inner = self.blended(number, *first);
            let same = rest.iter().take_while(|index| self.blended(number, **index) == inner).count();
            let (some, next) = rest.split_at(same);
            rest = next;
            let Some(inner) = inner else {
                join(paint(some)?.pixels, Blend::Normal);
                continue;
            };
            if done.contains(&inner) {
                continue;
            }
            done.push(inner);
            let kid = &self.page.layout.bends[inner as usize - 1];
            let clip = kid.clip.map_or(needed, |own| self.in_window(own).meet(needed));
            let leaf = self.inside(inner).and_then(|whole| self.leaf(inner, whole, clip));
            let Some((area, pixels)) = leaf else { continue };
            let mut pixels = Sheet { area, pixels }.bent(&Turn::NONE, room)?;
            let mut at = kid.round;
            let mut cover = vec![0u8; room.w as usize];
            while let Some(round) = (at as usize).checked_sub(1).and_then(|at| self.page.layout.rounds.get(at)) {
                let shape = Round::new(self.in_window(round.area), round.corners);
                for (row, y) in pixels.chunks_mut(room.w as usize).zip(room.y..) {
                    shape.row(y, room.x, &mut cover);
                    thin_row(row, &cover);
                }
                at = round.parent;
            }
            join(pixels, kid.veil.as_ref().map_or(Blend::Normal, |veil| veil.blend));
        }
        sheet
    }

    /// Onde estão as coisas de uma caixa, antes de ela rodar.
    fn inside(&self, number: u32) -> Option<Area> {
        let layout = &self.page.layout;
        let areas = layout.bends[number as usize - 1].order.iter().map(|index| {
            let item = &layout.items[*index as usize];
            // As sombras saem para fora da caixa, e as letras um bocadinho do lugar delas.
            let more = item.around() + if matches!(item.kind, Kind::Text { .. }) { item.h / 3 + 2 } else { 1 };
            layout.painted(grown(Area { x: item.x, y: item.y, w: item.w, h: item.h }, more), item.bend, number)
        });
        areas.reduce(Area::join).map(|area| self.in_window(area))
    }

    /// Quanto se vê de cada ponto: a transparência, a forma e a máscara, tudo junto. Nada se for
    /// tudo.
    fn cover(&self, own: &Bend, veil: &Veil, place: Area, area: Area) -> Option<Vec<u8>> {
        let count = (area.w * area.h) as usize;
        let opacity = own.opacity * own.outer;
        let mut cover = (opacity < 1.0).then(|| vec![(opacity * 255.0 + 0.5) as u8; count]);
        let mut join = |other: Vec<u8>| match &mut cover {
            Some(cover) => mask_row(cover, &other, false),
            None => cover = Some(other),
        };
        let Some(panel) = own.panel.as_deref() else { return cover };
        let round = Round::new(place, panel.corners);
        if let Some((cut, edge)) = &veil.cut {
            join(Outline::new(cut, &panel.inside(&round, *edge)).cover(area));
        }
        let layers = veil.mask.as_ref().map_or(Vec::new(), |mask| mask.layers());
        // A de baixo primeiro, e cada uma junta-se ao que já há.
        let mut mask: Option<Vec<u8>> = None;
        for (layer, way) in layers.iter().rev() {
            let own = self.sheet_of(panel, layer, &round, area);
            let own = own.map_or(vec![0u8; count], |dots| dots.iter().map(|dot| (dot >> 24) as u8).collect());
            mask = Some(match mask {
                None => own,
                Some(mut under) => {
                    under.iter_mut().zip(own).for_each(|(under, top)| *under = way.mix(top, *under));
                    under
                }
            });
        }
        if let Some(mask) = mask {
            join(mask);
        }
        cover
    }

    /// O vidro de uma caixa torta, ou de uma que tem mais do que se lhe faça.
    fn glass(&self, own: &Bend, filters: Option<&[Filter]>, place: Area, turn: &Turn, clip: Area) {
        let Some(filters) = filters else { return };
        let to = turn.around(place).meet(clip);
        if to.w > 0 && to.h > 0 {
            self.window.clip(clip.x, clip.y, clip.w, clip.h);
            self.frost(own, filters, place, to, Some(turn));
        }
    }

    /// Faz os filtros ao que já está pintado por trás de uma caixa.
    fn frost(&self, own: &Bend, filters: &[Filter], place: Area, to: Area, turn: Option<&Turn>) {
        let area = turn.map_or(place, |turn| turn.around(place)).meet(to);
        if area.w <= 0 || area.h <= 0 {
            return;
        }
        let Some(mut pixels) = self.window.peek((area.x, area.y), (area.w, area.h)) else { return };
        pixels.iter_mut().for_each(|dot| *dot |= 0xff00_0000);
        filter(&mut pixels, (area.w as usize, area.h as usize), filters, Beyond::Mirror);
        // Só dentro da caixa, com os cantos dela.
        let round = Round::new(place, own.panel.as_ref().map_or([[0.0; 2]; 4], |panel| panel.corners));
        let mut cover = vec![0u8; (area.w * area.h) as usize];
        match turn.filter(|turn| !turn.is_straight()) {
            None => cover.chunks_mut(area.w as usize).zip(area.y..).for_each(|(row, y)| round.row(y, area.x, row)),
            Some(turn) => {
                let Some(room) = turn.needed(area).and_then(|needed| Sheet::room(needed.meet(place))) else { return };
                let mut row = vec![0u8; room.w as usize];
                let mut dots = Vec::with_capacity((room.w * room.h) as usize);
                for y in room.y..room.y + room.h {
                    round.row(y, room.x, &mut row);
                    dots.extend(row.iter().map(|part| u32::from(*part) << 24));
                }
                let Some(dots) = (Sheet { area: room, pixels: dots }).bent(turn, area) else { return };
                cover.iter_mut().zip(dots).for_each(|(cover, dot)| *cover = (dot >> 24) as u8);
            }
        }
        if let (Some(turn), Some(veil)) = (turn, own.veil.as_deref()) {
            if turn.is_straight() {
                if let Some(other) = self.cover(own, veil, place, area) {
                    mask_row(&mut cover, &other, false);
                }
            }
        }
        thin_row(&mut pixels, &cover);
        self.window.sprite(area.x, area.y, area.w, &Sheet { area, pixels }.into_pixels());
    }
}
