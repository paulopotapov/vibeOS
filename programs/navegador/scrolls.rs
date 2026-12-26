//! As caixas que deslizam por dentro. Deslizar não arruma nada outra vez: só muda de sítio o
//! que está dentro da caixa, como já se faz com o que fica preso quando a página desliza.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use super::dom::{node, text, world};
use super::html::Document;
use super::js::library::Methods;
use super::page::{Area, Hold, Layout};

/// O que a folha de estilo diz de como se desliza uma caixa (`Look::scrolling`).
pub const CONTAIN_X: u8 = 1;
pub const CONTAIN_Y: u8 = 2;
pub const NO_BAR: u8 = 4;

/// A grossura da barra e a folga à volta dela.
const BAR: i32 = 6;
const GAP: i32 = 2;
/// O mais pequeno que fica o que se agarra, e quanto se pode falhar ao agarrá-lo.
const LEAST: i32 = 24;
const REACH: i32 = 3;

/// O que se lembra de uma arrumação para a seguinte.
#[derive(Default)]
pub struct Scrolls {
    /// Quanto já deslizou cada caixa.
    pub at: BTreeMap<usize, (i32, i32)>,
    /// As que deslizaram e os programas ainda não sabem.
    pub told: Vec<usize>,
}

impl Scrolls {
    pub fn forget(&mut self, node: usize) {
        self.at.remove(&node);
        self.told.retain(|one| *one != node);
    }
}

/// Uma caixa com mais dentro do que mostra.
#[derive(Clone, Debug, Default)]
pub struct Scroller {
    pub node: usize,
    /// A de fora, se também estiver dentro de outra: zero é nenhuma.
    pub parent: u32,
    /// A caixa sem as bordas, no sítio em que estaria sem nada ter deslizado.
    pub area: Area,
    /// O que a corta por fora, também sem nada ter deslizado.
    pub cut: Option<Area>,
    pub bend: u32,
    pub pin: u32,
    /// O espaço de dentro: cima, direita, baixo, esquerda.
    pub padding: [i32; 4],
    /// O tamanho do que tem dentro.
    pub size: (i32, i32),
    /// Quanto deslizou.
    pub at: (i32, i32),
    /// Se a pessoa a pode deslizar para os lados, e para cima e para baixo.
    pub user: (bool, bool),
    pub how: u8,
    /// Onde está agora, e o que se vê de dentro dela.
    pub now: Area,
    pub seen: Area,
    /// Quanto está agora fora do sítio o que tem dentro.
    pub shift: (i32, i32),
}

impl Scroller {
    pub fn most(&self) -> (i32, i32) {
        ((self.size.0 - self.area.w).max(0), (self.size.1 - self.area.h).max(0))
    }

    /// O que se agarra para a deslizar ao comprido (`down`) ou ao través, onde está agora.
    pub fn thumb(&self, down: bool) -> Option<Area> {
        let (most, is_user) = if down { (self.most().1, self.user.1) } else { (self.most().0, self.user.0) };
        if most <= 0 || !is_user || self.how & NO_BAR != 0 {
            return None;
        }
        let (track, whole) = if down { (self.now.h, self.size.1) } else { (self.now.w, self.size.0) };
        let length = (i64::from(track) * i64::from(track) / i64::from(whole.max(1))) as i32;
        let length = length.max(LEAST).min(track);
        let at = if down { self.at.1 } else { self.at.0 };
        let place = (i64::from(track - length) * i64::from(at) / i64::from(most)) as i32;
        Some(if down { Area { x: self.now.x + self.now.w - BAR - GAP, y: self.now.y + place, w: BAR, h: length } } else { Area { x: self.now.x + place, y: self.now.y + self.now.h - BAR - GAP, w: length, h: BAR } })
    }
}

/// Quanto se quer andar.
#[derive(Clone, Copy)]
pub enum Step {
    /// Tantos pontos.
    Dots(i32),
    /// Uma janela da caixa, para a frente (1) ou para trás (-1).
    Page(i32),
    /// Até à ponta.
    End(i32),
}

/// Como se quer ver uma coisa que se mostra: ao princípio, ao meio, ao fim, ou só o que falte.
#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Start,
    Center,
    End,
    Nearest,
}

impl Align {
    fn read(word: &str, usual: Align) -> Align {
        match word {
            "start" => Align::Start,
            "center" => Align::Center,
            "end" => Align::End,
            "nearest" => Align::Nearest,
            _ => usual,
        }
    }

    /// Quanto é preciso deslizar para ver `(start, size)` assim dentro de `(from, room)`.
    fn delta(self, (start, size): (i32, i32), (from, room): (i32, i32)) -> i32 {
        match self {
            Align::Start => start - from,
            Align::Center => start + size / 2 - (from + room / 2),
            Align::End => start + size - (from + room),
            Align::Nearest if start >= from && start + size <= from + room => 0,
            Align::Nearest if (start < from) == (size <= room) => start - from,
            Align::Nearest => start + size - (from + room),
        }
    }
}

fn moved(area: Area, (x, y): (i32, i32)) -> Area {
    Area { x: area.x + x, y: area.y + y, ..area }
}

impl Layout {
    /// Põe no sítio o que está preso e o que deslizou, com a página descida até `down`.
    pub fn hold(&mut self, down: i32) {
        self.down = down;
        // As de dentro têm números mais pequenos: de trás para a frente, as de fora vêm antes.
        let mut shifts = vec![(0, 0); self.scrollers.len() + 1];
        for (at, one) in self.scrollers.iter().enumerate().rev() {
            let outer = shifts.get(one.parent as usize).copied().unwrap_or_default();
            shifts[at + 1] = (outer.0 - one.at.0, outer.1 - one.at.1);
        }
        let mut pinned = Vec::with_capacity(self.pins.len() + 1);
        pinned.push((0, 0));
        for pin in &mut self.pins {
            let moved = match pin.hold {
                Hold::Window => down,
                Hold::Edge { top, bottom, area, up, down: most } => {
                    // Dentro de uma caixa que desliza, a janela é ela.
                    let (scroll, view) = match self.scrollers.get((pin.scroll as usize).wrapping_sub(1)) {
                        Some(one) => (one.area.y + one.at.1, one.area.h),
                        None => (down, self.view),
                    };
                    let below = bottom.map_or(0, |bottom| (scroll + view - bottom - area.y - area.h).min(0));
                    let above = top.map_or(0, |top| (scroll + top - area.y).max(0));
                    if above > 0 { above.min(most) } else { below.max(-up) }
                }
            };
            pinned.push((moved - core::mem::replace(&mut pin.moved, moved), moved));
        }
        let mut changes = vec![(0, 0); shifts.len()];
        let mut is_still = !core::mem::take(&mut self.is_unsettled) && pinned.iter().all(|pin| pin.0 == 0);
        for (at, one) in self.scrollers.iter_mut().enumerate() {
            let old = core::mem::replace(&mut one.shift, shifts[at + 1]);
            changes[at + 1] = (one.shift.0 - old.0, one.shift.1 - old.1);
            is_still &= changes[at + 1] == (0, 0);
        }
        if is_still {
            return;
        }
        for at in (0..self.scrollers.len()).rev() {
            let one = &self.scrollers[at];
            let outer = shifts[one.parent as usize];
            let way = (outer.0, outer.1 + pinned[one.pin as usize].1);
            let now = moved(one.area, way);
            let mut seen = one.cut.map_or(now, |cut| moved(cut, way).meet(now));
            if let Some(parent) = self.scrollers.get((one.parent as usize).wrapping_sub(1)).filter(|parent| parent.bend == one.bend) {
                seen = seen.meet(parent.seen);
            }
            (self.scrollers[at].now, self.scrollers[at].seen) = (now, seen);
        }
        for item in self.items.iter_mut().filter(|item| item.pin > 0 || item.scroll > 0) {
            let (scroll, pin) = (item.scroll as usize, item.pin as usize);
            let (dx, dy) = (changes[scroll].0, changes[scroll].1 + pinned[pin].0);
            item.x += dx;
            item.y += dy;
            match self.scrollers.get(scroll.wrapping_sub(1)) {
                Some(one) => {
                    let way = (shifts[scroll].0, shifts[scroll].1 + pinned[pin].1);
                    let cut = item.cut.map(|cut| moved(cut, way));
                    // O que está numa caixa torta de lá dentro corta-se com ela.
                    item.clip = if item.bend == one.bend { Some(cut.map_or(one.seen, |cut| cut.meet(one.seen))) } else { cut };
                }
                None => {
                    if let Some(clip) = &mut item.clip {
                        clip.y += pinned[pin].0;
                    }
                }
            }
        }
        for bend in self.bends.iter_mut().filter(|bend| bend.pin > 0 || bend.scroll > 0) {
            let (scroll, pin) = (bend.scroll as usize, bend.pin as usize);
            bend.area = moved(bend.area, (changes[scroll].0, changes[scroll].1 + pinned[pin].0));
            match self.scrollers.get(scroll.wrapping_sub(1)) {
                Some(one) => {
                    let cut = bend.cut.map(|cut| moved(cut, (shifts[scroll].0, shifts[scroll].1 + pinned[pin].1)));
                    bend.clip = if bend.parent == one.bend { Some(cut.map_or(one.seen, |cut| cut.meet(one.seen))) } else { cut };
                }
                None => {
                    if let Some(clip) = &mut bend.clip {
                        clip.y += pinned[pin].0;
                    }
                }
            }
        }
        for round in self.rounds.iter_mut().filter(|round| round.pin > 0 || round.scroll > 0) {
            let (scroll, pin) = (round.scroll as usize, round.pin as usize);
            round.area = moved(round.area, (changes[scroll].0, changes[scroll].1 + pinned[pin].0));
        }
        for (node, pin, scroll) in &self.held {
            if let Some(place) = self.places.get_mut(node) {
                let (pin, scroll) = (*pin as usize, *scroll as usize);
                *place = moved(*place, (changes[scroll].0, changes[scroll].1 + pinned[pin].0));
            }
        }
    }

    pub fn scroller(&self, node: usize) -> Option<usize> {
        // Há caixas que se arrumam duas vezes: a que conta é a última.
        self.scrollers.iter().rposition(|one| one.node == node)
    }

    /// Desliza a caixa deste nó para aqui. Diz se ela se mexeu.
    pub fn scroll_box(&mut self, document: &mut Document, at: usize, x: i32, y: i32) -> bool {
        let Some(one) = self.scrollers.get_mut(at) else { return false };
        let most = one.most();
        let new = (x.clamp(0, most.0), y.clamp(0, most.1));
        let node = one.node;
        document.scrolls.at.insert(node, new);
        if core::mem::replace(&mut one.at, new) == new {
            return false;
        }
        if !document.scrolls.told.contains(&node) {
            document.scrolls.told.push(node);
        }
        self.hold(self.down);
        true
    }

    /// Desliza a caixa mais de dentro, a contar de `node`, que ainda possa andar para ali. Diz se
    /// alguma ficou com o passo, e então a página não anda.
    pub fn wheel(&mut self, document: &mut Document, node: usize, is_down: bool, step: Step) -> bool {
        let mut at = Some(node);
        while let Some(node) = at {
            if let Some(index) = self.scroller(node) {
                let one = &self.scrollers[index];
                let is_user = if is_down { one.user.1 } else { one.user.0 };
                if is_user {
                    let (room, old, most) = if is_down { (one.now.h, one.at.1, one.most().1) } else { (one.now.w, one.at.0, one.most().0) };
                    let new = match step {
                        Step::Dots(dots) => old.saturating_add(dots),
                        Step::Page(way) => old.saturating_add(way * (room - 40).max(room / 2)),
                        Step::End(way) => if way < 0 { 0 } else { most },
                    };
                    let new = new.clamp(0, most);
                    let (x, y) = if is_down { (one.at.0, new) } else { (new, one.at.1) };
                    let contain = one.how & if is_down { CONTAIN_Y } else { CONTAIN_X } != 0;
                    if new != old {
                        self.scroll_box(document, index, x, y);
                        return true;
                    }
                    if contain {
                        return true;
                    }
                }
            }
            at = document.nodes[node].parent;
        }
        false
    }

    /// A barra que está neste sítio: de que caixa é, se é a de descer, e onde se agarrou nela.
    pub fn grab(&self, document: &Document, node: usize, x: i32, y: i32) -> Option<(usize, bool, i32)> {
        let mut at = Some(node);
        while let Some(node) = at {
            if let Some(one) = self.scroller(node).map(|index| &self.scrollers[index]) {
                for down in [true, false] {
                    let Some(thumb) = one.thumb(down) else { continue };
                    let is_on_track = if down { x >= thumb.x - REACH && x < thumb.x + thumb.w + GAP && one.seen.has(one.now.x, y) } else { y >= thumb.y - REACH && y < thumb.y + thumb.h + GAP && one.seen.has(x, one.now.y) };
                    if is_on_track {
                        // Fora do que se agarra, ele vem ter com o rato.
                        let (from, length) = if down { (y - thumb.y, thumb.h) } else { (x - thumb.x, thumb.w) };
                        return Some((node, down, if (0..length).contains(&from) { from } else { length / 2 }));
                    }
                }
            }
            at = document.nodes[node].parent;
        }
        None
    }

    /// Arrastou-se a barra até aqui.
    pub fn drag_bar(&mut self, document: &mut Document, (node, down, grip): (usize, bool, i32), x: i32, y: i32) {
        let Some(index) = self.scroller(node) else { return };
        let one = &self.scrollers[index];
        let Some(thumb) = one.thumb(down) else { return };
        let (track, length, place, most) = if down { (one.now.h, thumb.h, y - grip - one.now.y, one.most().1) } else { (one.now.w, thumb.w, x - grip - one.now.x, one.most().0) };
        let new = (i64::from(place.clamp(0, (track - length).max(0))) * i64::from(most) / i64::from((track - length).max(1))) as i32;
        let (x, y) = if down { (one.at.0, new) } else { (new, one.at.1) };
        self.scroll_box(document, index, x, y);
    }

    /// Desliza as caixas à volta de `node`, de dentro para fora, até se ver `area` como se pede.
    /// Devolve onde ela fica, para a página fazer o mesmo.
    pub fn reveal(&mut self, document: &mut Document, node: usize, mut area: Area, block: Align, inline: Align) -> Area {
        let mut at = document.nodes[node].parent;
        while let Some(node) = at {
            if let Some(index) = self.scroller(node) {
                let one = &self.scrollers[index];
                let (now, old) = (one.now, one.at);
                let x = old.0 + inline.delta((area.x, area.w), (now.x, now.w));
                let y = old.1 + block.delta((area.y, area.h), (now.y, now.h));
                self.scroll_box(document, index, x, y);
                let new = self.scrollers[index].at;
                area = moved(area, (old.0 - new.0, old.1 - new.1));
            }
            at = document.nodes[node].parent;
        }
        area
    }

    /// O que as caixas que deslizam entre `node` e `root` deixam ver. Nada se não cortarem nada.
    pub fn window_of(&self, document: &Document, node: usize, root: Option<usize>) -> Option<Area> {
        let mut seen: Option<Area> = None;
        let mut at = document.nodes[node].parent;
        while let Some(node) = at.filter(|node| Some(*node) != root) {
            if let Some(index) = self.scroller(node) {
                let now = self.scrollers[index].now;
                seen = Some(seen.map_or(now, |seen| seen.meet(now)));
            }
            at = document.nodes[node].parent;
        }
        seen
    }
}

pub const BRIDGE: Methods<'static> = &[
    // Quanto deslizou, o tamanho do que tem dentro e o da janela dela.
    ("metrics", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let page = world(machine);
        let place = page.place(node);
        let all = match page.layout.scroller(node).map(|at| &page.layout.scrollers[at]) {
            Some(one) => [one.at.0, one.at.1, one.size.0, one.size.1, one.area.w, one.area.h],
            None => {
                let (mut w, mut h) = place.map_or((0, 0), |place| (place.2, place.3));
                if let Some(look) = page.layout.looks.get(node).and_then(Option::as_ref) {
                    w = (w - (look.edge(1) + look.edge(3)) as i32).max(0);
                    h = (h - (look.edge(0) + look.edge(2)) as i32).max(0);
                }
                [0, 0, w, h, w, h]
            }
        };
        Ok(machine.list(all.iter().map(|number| f64::from(*number).into()).collect()).into())
    }),
    ("scrollBox", 3, |machine, call| {
        let node = node(machine, call, 0)?;
        let (x, y) = (machine.number_argument(call, 1)?, machine.number_argument(call, 2)?);
        let page = world(machine);
        page.settle();
        if let Some(at) = page.layout.scroller(node) {
            if page.layout.scroll_box(&mut page.document, at, x as i32, y as i32) {
                page.is_changed = true;
            }
        }
        Ok(super::js::value::Value::Undefined)
    }),
    // Quanto deslizaram, ao todo, as caixas à volta de um nó.
    ("scrolledAround", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let page = world(machine);
        page.settle();
        let mut total = (0, 0);
        let mut at = page.document.nodes[node].parent;
        while let Some(node) = at {
            if let Some(one) = page.layout.scroller(node).map(|at| &page.layout.scrollers[at]) {
                total = (total.0 + one.at.0, total.1 + one.at.1);
            }
            at = page.document.nodes[node].parent;
        }
        Ok(machine.list([total.0, total.1].iter().map(|number| f64::from(*number).into()).collect()).into())
    }),
    ("reveal", 3, |machine, call| {
        let node = node(machine, call, 0)?;
        let block = Align::read(&text(machine, call, 1)?, Align::Start);
        let inline = Align::read(&text(machine, call, 2)?, Align::Nearest);
        let page = world(machine);
        let Some((x, y, w, h)) = page.place(node) else { return Ok(super::js::value::Value::Undefined) };
        let area = page.layout.reveal(&mut page.document, node, Area { x, y, w, h }, block, inline);
        // E por fim a página.
        let delta = block.delta((area.y, area.h), (page.scroll, page.height));
        let scroll = (page.scroll + delta).clamp(0, (page.layout.height - page.height).max(0));
        page.scroll = scroll;
        page.layout.hold(scroll);
        page.is_changed = true;
        Ok(super::js::value::Value::Undefined)
    }),
    // O que se vê de um nó através das caixas que deslizam até `root`: [x, y, w, h] na janela.
    ("clips", 2, |machine, call| {
        let node = node(machine, call, 0)?;
        let value = machine.argument(call, 1);
        let root = super::dom::node_of(machine, &value);
        let page = world(machine);
        page.settle();
        let scroll = page.scroll;
        let seen = page.layout.window_of(&page.document, node, root);
        Ok(seen.map_or(super::js::value::Value::Null, |seen| machine.list([seen.x, seen.y - scroll, seen.w, seen.h].iter().map(|number| f64::from(*number).into()).collect()).into()))
    }),
    ("watching", 1, |machine, call| {
        let count = machine.number_argument(call, 0)?;
        world(machine).is_watching = count > 0.0;
        Ok(super::js::value::Value::Undefined)
    }),
];
