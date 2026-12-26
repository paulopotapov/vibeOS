//! Decide onde fica cada caixa: umas por baixo das outras, ao lado, em filas, em grelhas, em
//! tabelas, encostadas a um lado ou fora do sítio, e o texto partido em linhas.

use alloc::boxed::Box;
use alloc::collections::btree_map::{BTreeMap, Entry};
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::sync::atomic::{AtomicUsize, Ordering};

use super::boxes::{self, cased, letter_size, Bit, Content, Marker, Shape};
use super::css::look::{Align, Art, Display, Edge, Level, Line, Look, Outline, Overflow, Position, Shadow, Side, Stroke, TextAlign, Track};
use super::css::values::{fade, over, Length};
use super::css::{dots, measure, View};
use super::fields::Moment;
use super::html::Document;
use super::maths::floor32;
use super::bend::Bend;
use super::scrolls::Scroller;
use super::page::{self, colors, is_space, Area, Dip, Dress, Field, Hold, Item, Kind, Layout, Panel, Pin, Rounded};
use super::rounds::{Corners, Round};
use super::selector::Pseudo;

/// O sítio da pilha a partir do qual já não se vai mais fundo.
pub static FLOOR: AtomicUsize = AtomicUsize::new(0);
/// Quantas caixas se podem arrumar numa página. Depois disto não se repete nenhuma.
const PATIENCE: u32 = 60_000;
const MAX_WORK: u32 = 400_000;
/// O sítio de uma página muito comprida onde se para.
const FAR: i32 = 4_000_000;

pub type Trims = BTreeMap<usize, Vec<(Pseudo, Rc<Look>)>>;

/// O espaço que se dá a uma caixa.
#[derive(Clone, Copy, Default)]
struct Room {
    width: i32,
    /// Só se já se souber.
    height: Option<i32>,
    /// O tamanho que quem está à volta já decidiu, com as bordas.
    own_width: Option<i32>,
    own_height: Option<i32>,
    /// Só ocupa o que precisa.
    shrinks: bool,
    /// As bordas que lhe calham, se as partilha com quem está ao lado.
    border: Option<[Border; 4]>,
}

/// Quanto mede uma borda, de que cor é, e o traço dela.
type Border = (i32, u32, Stroke);
const NOTHING: Border = (0, 0, Stroke::None);

/// Margens que se juntam: a maior das positivas e a menor das negativas.
#[derive(Clone, Copy, Default, PartialEq)]
struct Margin(i32, i32);

impl Margin {
    fn of(value: i32) -> Self {
        Margin(value.max(0), value.min(0))
    }

    fn join(self, other: Self) -> Self {
        Margin(self.0.max(other.0), self.1.min(other.1))
    }

    fn value(self) -> i32 {
        self.0 + self.1
    }
}

/// Uma caixa já arrumada. Tudo conta a partir do canto dela.
#[derive(Default)]
struct Fragment<'b> {
    items: Vec<Item>,
    /// Quantos destes são o fundo dela.
    own: usize,
    w: i32,
    h: i32,
    /// Onde assentam as letras da primeira linha e da última.
    first: Option<i32>,
    last: Option<i32>,
    /// A margem de baixo, já junta com a do último que está dentro.
    after: Margin,
    is_empty: bool,
    away: Vec<Away<'b>>,
    had_away: bool,
}

/// Uma caixa fora do sítio, à espera de quem a segure, e onde ela estaria.
struct Away<'b> {
    shape: &'b Shape,
    x: i32,
    y: i32,
    /// Quanto se vê do sítio onde estava.
    seen: f32,
    /// O número da marca que ficou no lugar dela, entre as outras coisas.
    gap: u32,
}

impl Fragment<'_> {
    fn shift(&mut self, x: i32, y: i32) {
        if (x, y) == (0, 0) {
            return;
        }
        for item in &mut self.items {
            item.x += x;
            item.y += y;
            if let Some(clip) = &mut item.clip {
                clip.x += x;
                clip.y += y;
            }
        }
        for away in &mut self.away {
            away.x += x;
            away.y += y;
        }
    }

    fn take(&mut self, mut other: Self, x: i32, y: i32) {
        other.shift(x, y);
        self.items.append(&mut other.items);
        // O tempo de vida é o mesmo: são caixas da mesma página.
        self.away.append(&mut other.away);
    }
}

/// O que está encostado aos lados: se é à esquerda, de onde até onde, e até que coluna vai.
#[derive(Default)]
struct Floats(Vec<(bool, i32, i32, i32)>);

impl Floats {
    /// O espaço livre entre `left` e `right` nesta altura.
    fn free(&self, y: i32, h: i32, left: i32, right: i32) -> (i32, i32) {
        self.0.iter().filter(|(_, top, bottom, _)| *top < y + h.max(1) && *bottom > y).fold((left, right), |(left, right), (is_left, _, _, edge)| {
            if *is_left { (left.max(*edge), right) } else { (left, right.min(*edge)) }
        })
    }

    /// O próximo sítio mais abaixo onde o espaço muda.
    fn next(&self, y: i32) -> Option<i32> {
        self.0.iter().map(|(_, _, bottom, _)| *bottom).filter(|bottom| *bottom > y).min()
    }

    fn bottom(&self, side: Side) -> i32 {
        let counts = |is_left: bool| side == Side::Both || is_left == (side == Side::Left);
        self.0.iter().filter(|(is_left, ..)| counts(*is_left)).map(|(_, _, bottom, _)| *bottom).max().unwrap_or(i32::MIN)
    }
}

/// Onde uma caixa está no meio das que estão encostadas aos lados.
struct Stream<'f> {
    floats: &'f mut Floats,
    x: i32,
    y: i32,
}

/// As bordas e os espaços de dentro: cima, direita, baixo, esquerda.
struct Edges {
    border: [i32; 4],
    color: [u32; 4],
    lines: [Stroke; 4],
    padding: [i32; 4],
}

impl Edges {
    fn new(look: &Look, width: i32) -> Self {
        let whole = width as f32;
        let is_joined = look.letters.is_collapsed && matches!(look.display, Display::Table | Display::InlineTable);
        Edges {
            border: [0, 1, 2, 3].map(|side| {
                let edge = look.edge(side);
                // As da tabela já estão nas casas das pontas.
                if edge > 0.0 && !is_joined { dots(edge).clamp(1, 1000) } else { 0 }
            }),
            color: [0, 1, 2, 3].map(|side| look.edge_color(side)),
            lines: look.lines,
            padding: [0, 1, 2, 3].map(|side| if is_joined { 0 } else { dots(look.padding[side].or_zero(whole)).max(0) }),
        }
    }

    /// São as que os campos e os botões têm quando a página não lhes mexe.
    fn is_usual(&self, look: &Look) -> bool {
        self.border == [2; 4] && self.color == [0xff76_7676; 4] && look.lines.iter().all(|line| matches!(line, Stroke::Inset | Stroke::Outset))
    }

    fn side(&self, side: usize) -> i32 {
        self.border[side] + self.padding[side]
    }

    fn across(&self) -> i32 {
        self.side(1) + self.side(3)
    }

    fn down(&self) -> i32 {
        self.side(0) + self.side(2)
    }
}

/// Os cantos do que está dentro de uma caixa, como uma imagem, que tem este tamanho sem as bordas
/// nem o espaço à volta.
pub fn corners_within(look: &Look, (w, h): (i32, i32)) -> Corners {
    if !look.is_round() {
        return Corners::default();
    }
    let edges = Edges::new(look, w);
    let whole = Area { x: 0, y: 0, w: w + edges.across(), h: h + edges.down() };
    Round::new(whole, look.corners((whole.w, whole.h))).inside([0, 1, 2, 3].map(|side| edges.side(side) as f32)).corners
}

/// Uma medida que a página pediu, já com as bordas.
fn whole_size(look: &Look, length: &Length, room: Option<i32>, edges: i32) -> Option<i32> {
    let asked = measure(length, room)?;
    Some(if look.is_border_box { asked.max(edges) } else { asked.max(0) + edges })
}

/// Aperta uma medida entre a menor e a maior que a página deixa.
fn hold(value: i32, look: &Look, sides: &[Length; 3], room: Option<i32>, edges: i32) -> i32 {
    let most = whole_size(look, &sides[2], room, edges).unwrap_or(i32::MAX);
    let least = whole_size(look, &sides[1], room, edges).unwrap_or(edges);
    value.min(most).max(least)
}

/// O que está dentro não se mistura com o que está fora.
fn is_apart(look: &Look) -> bool {
    !matches!(look.display, Display::Block | Display::Item) || look.overflow != (Overflow::Visible, Overflow::Visible) || look.float != Side::None || look.is_away()
}

fn margins(look: &Look, width: i32) -> [i32; 4] {
    [0, 1, 2, 3].map(|side| dots(look.margin[side].or_zero(width as f32)))
}

fn is_auto(length: &Length) -> bool {
    matches!(length, Length::Auto)
}

/// Quanto se avança ao princípio, e quanto entre cada um, para gastar o que sobra.
fn share_out(align: Align, free: i32, count: usize) -> (i32, i32) {
    let count = count as i32;
    match align {
        Align::Center => (free / 2, 0),
        Align::End => (free, 0),
        Align::Between if free > 0 && count > 1 => (0, free / (count - 1)),
        Align::Around if free > 0 => (free / count.max(1) / 2, free / count.max(1)),
        Align::Evenly if free > 0 => (free / (count + 1), free / (count + 1)),
        _ => (0, 0),
    }
}

/// Uma caixa que fica presa quando a página desliza: à janela, ou a esta distância dos lados.
struct Held {
    node: usize,
    is_window: bool,
    top: Option<i32>,
    bottom: Option<i32>,
    /// A caixa que desliza em que se segura: zero é a janela.
    scroll: u32,
}

struct Layouter<'a> {
    document: &'a Document,
    /// O que a página diz dos bocados dos campos.
    trims: &'a Trims,
    view: View,
    work: Cell<u32>,
    /// A cor que está por trás do que se arruma agora, e quanto se vê dele.
    behind: Cell<u32>,
    fade: Cell<f32>,
    /// Quanto se vê das folhas à parte onde isto está, todas juntas.
    seen: Cell<f32>,
    /// Quanto se há de ver da próxima caixa, além do que ela pede.
    outer: Cell<f32>,
    /// Quantas caixas já saíram do lugar.
    gaps: Cell<u32>,
    /// As caixas que ficam presas quando a página desliza.
    pins: RefCell<Vec<Held>>,
    /// As que a página roda ou muda de tamanho.
    bends: RefCell<Vec<Bend>>,
    rounds: RefCell<Vec<Rounded>>,
    scrollers: RefCell<Vec<Scroller>>,
    /// A que dá o fundo dela à página inteira.
    ground: Option<&'a Rc<Look>>,
}

/// Arruma as caixas todas numa folha.
pub fn arrange(document: &Document, root: &Shape, trims: &Trims, view: View, is_paper: bool) -> Layout {
    let page_width = view.width;
    let room = if is_paper { (page_width - 2 * page::MARGIN).clamp(60, page::MAX_WIDTH) } else { page_width.max(60) };
    let paper = page_color(root, is_paper);
    let layouter = Layouter { document, trims, view, work: Cell::new(0), behind: Cell::new(paper), fade: Cell::new(1.0), seen: Cell::new(1.0), outer: Cell::new(1.0), gaps: Cell::new(0), pins: RefCell::default(), bends: RefCell::default(), rounds: RefCell::default(), scrollers: RefCell::default(), ground: ground(root).filter(|_| !is_paper) };
    let height = (!is_paper).then_some(view.height);
    let mut all = layouter.block(root, &Room { width: room, height, own_width: Some(room), ..Room::default() }, None);
    let away = core::mem::take(&mut all.away);
    layouter.settle(&mut all, away, Area { x: 0, y: 0, w: room, h: view.height });
    let (x, y) = if is_paper { ((page_width - room) / 2, page::MARGIN) } else { (0, 0) };
    all.shift(x, y);
    let sheet = layouter.ground.and_then(|look| layouter.sheet(look, page_width, all.h));
    let mut places = BTreeMap::new();
    let mut held = Vec::new();
    let pins = layouter.pins.take();
    let mut bends = layouter.bends.take();
    let mut rounds = layouter.rounds.take();
    let mut scrollers = layouter.scrollers.take();
    let mut items = Vec::with_capacity(all.items.len());
    let mut bottom = all.h + y;
    for mut item in all.items {
        if matches!(&item.kind, Kind::Text { dip: Dip::Clear, shadows, .. } if shadows.is_empty()) {
            continue;
        }
        if let Kind::Gap(_) = item.kind {
            continue;
        }
        if let Kind::Bend(number) = item.kind {
            let bend = &mut bends[number as usize - 1];
            (bend.area, bend.clip, bend.pin, bend.round) = (Area { x: item.x, y: item.y, w: item.w, h: item.h }, item.clip, item.pin, item.round);
            (bend.scroll, bend.cut) = (item.scroll, item.clip);
            continue;
        }
        if let Kind::Round(number) = item.kind {
            let round = &mut rounds[number as usize - 1];
            (round.area, round.pin, round.scroll) = (Area { x: item.x, y: item.y, w: item.w, h: item.h }, item.pin, item.scroll);
            continue;
        }
        if let Kind::Scroll(number) = item.kind {
            let one = &mut scrollers[number as usize - 1];
            one.area = Area { x: item.x, y: item.y, w: item.w, h: item.h };
            (one.parent, one.cut, one.bend, one.pin) = (item.scroll, item.clip, item.bend, item.pin);
            let most = one.most();
            let kept = document.scrolls.at.get(&one.node).copied().unwrap_or_default();
            one.at = (kept.0.clamp(0, most.0), kept.1.clamp(0, most.1));
        }
        if item.kind == Kind::Anchor {
            let node = item.source;
            // Os que vão no meio do texto só dizem onde começam.
            if item.node.is_none() {
                if let (Entry::Vacant(place), pin) = (places.entry(node), (item.pin, item.scroll)) {
                    place.insert(Area { x: item.x, y: item.y, w: item.w, h: item.h });
                    if pin != (0, 0) {
                        held.push((node, pin.0, pin.1));
                    }
                }
            }
            let element = &document.nodes[node];
            if element.attribute("id").is_none() && !(element.name == "a" && element.attribute("name").is_some()) {
                continue;
            }
            (item.w, item.h, item.node) = (0, 0, Some(node));
        } else if item.bend > 0 || item.scroll > 0 {
            // Só depois de rodar é que se sabe onde fica.
        } else if item.x + item.w <= 0 || item.y + item.h < 0 || item.x > FAR || item.clip.is_some_and(|clip| clip.w <= 0 || clip.h <= 0) {
            // Muitas páginas escondem coisas pondo-as muito longe.
            continue;
        }
        item.y = item.y.clamp(-FAR, FAR);
        let is_loose = item.scroll > 0 || item.pin > 0 && pins[item.pin as usize - 1].is_window;
        bottom = bottom.max(if is_loose { 0 } else { item.clip.map_or(item.y + item.h, |clip| (clip.y + clip.h).min(item.y + item.h)) });
        item.cut = item.clip;
        items.push(item);
    }
    let tall = bottom + if is_paper { 2 * page::MARGIN } else { 0 };
    if let Some(panel) = sheet {
        let area = Area { x: 0, y: 0, w: page_width, h: tall.max(view.height) };
        items.insert(0, Item { layer: f64::MIN, ..layouter.item(area, None, root.node, Kind::Panel(panel)) });
    }
    let mut order: Vec<u32> = (0..items.len() as u32).collect();
    if items.iter().any(|item| item.layer != 0.0) {
        order.sort_by(|a, b| items[*a as usize].layer.total_cmp(&items[*b as usize].layer));
    }
    for index in &order {
        let mut bend = items[*index as usize].bend;
        while let Some(own) = (bend as usize).checked_sub(1).and_then(|at| bends.get_mut(at)) {
            own.order.push(*index);
            bend = own.parent;
        }
    }
    // Um menu que segue a página só anda dentro da caixa onde está.
    let hold = |one: &Held| {
        if one.is_window {
            return Hold::Window;
        }
        let place = places.get(&one.node).copied().unwrap_or_default();
        let scroller = (one.scroll as usize).checked_sub(1).and_then(|at| scrollers.get(at));
        // Numa caixa que desliza agarra-se por dentro do espaço dela, e pode andar por tudo o que
        // ela tem.
        let [above, _, below, _] = scroller.map_or([0; 4], |own| own.padding);
        let mut parents = core::iter::successors(document.nodes[one.node].parent, |node| document.nodes[*node].parent);
        let holder = parents.find_map(|node| match scroller.filter(|own| own.node == node) {
            Some(own) => Some(Area { y: own.area.y + above, h: own.size.1 - above - below, ..own.area }),
            None => places.get(&node).copied(),
        });
        let holder = holder.unwrap_or(place);
        Hold::Edge { top: one.top.map(|top| top + above), bottom: one.bottom.map(|bottom| bottom + below), area: place, up: (place.y - holder.y).max(0), down: (holder.y + holder.h - place.y - place.h).max(0) }
    };
    // A maior parte do que está nestas caixas não chega aos cantos, e assim pinta-se logo.
    for item in items.iter_mut().filter(|item| item.round > 0 && item.scroll == 0) {
        let more = item.around() + if matches!(item.kind, Kind::Text { .. }) { item.h / 3 + 2 } else { 0 };
        let own = Area { x: item.x - more, y: item.y - more, w: item.w + 2 * more, h: item.h + 2 * more };
        let own = item.clip.map_or(own, |clip| own.meet(clip));
        while item.round > 0 && !touches(&rounds[item.round as usize - 1], own) {
            item.round = rounds[item.round as usize - 1].parent;
        }
    }
    let pins = pins.iter().map(|one| Pin { hold: hold(one), moved: 0, scroll: one.scroll }).collect();
    let is_unsettled = !scrollers.is_empty();
    let mut layout = Layout { scrollers, is_unsettled, down: 0, is_still: false, pins, bends, rounds, held, view: view.height, items, order, places, looks: Vec::new(), extras: Default::default(), width: page_width, height: tall, paper };
    if is_unsettled {
        layout.hold(0);
    }
    layout
}

/// A cor da folha: a que a página der à etiqueta de fora, ou à seguinte.
fn page_color(root: &Shape, is_paper: bool) -> u32 {
    let mut color = if is_paper { colors::PAPER } else { 0xffffff };
    let mut at = root;
    for _ in 0..3 {
        if at.look.fill() >> 24 != 0 {
            color = over(at.look.fill(), color);
            break;
        }
        let Content::Blocks(inside) = &at.content else { break };
        let Some(next) = inside.iter().find(|shape| !shape.is_loose) else { break };
        at = next;
    }
    color
}

/// A cor do fundo de uma caixa, mais ou menos, se tiver algum.
fn middle(look: &Look) -> Option<u32> {
    let paper = Some(look.fill()).filter(|paper| paper >> 24 != 0);
    let top = look.layers().into_iter().rev().filter_map(|layer| match layer.art {
        Art::Gradient(gradient) if layer.way.clip != Edge::Text => Some(gradient.middle()),
        _ => None,
    });
    if look.paper_edge() == Edge::Text { None } else { paper.into_iter().chain(top).reduce(|under, top| if under >> 24 == 255 { 0xff00_0000 | over(top, under) } else { top }) }
}

/// Pinta um texto sem cor com o fundo da caixa que está em `area`.
fn tinge(item: &mut Item, panel: &Rc<Panel>, area: Area) {
    let (x, y) = (area.x - item.x, area.y - item.y);
    if let Kind::Text { dip, .. } = &mut item.kind {
        if *dip == Dip::Clear {
            *dip = Dip::From(panel.clone(), Area { x, y, ..area });
        }
    }
}

/// Passa o fundo de uma caixa para as letras que estão lá dentro.
fn dip(own: &mut [Item], inside: &mut [Item], area: Area) {
    let Some(panel) = own.iter_mut().find_map(|item| if let Kind::Panel(panel) = &mut item.kind { Some(panel) } else { None }) else { return };
    let Some(letters) = panel.take_letters() else { return };
    let whole = Rc::new(letters);
    inside.iter_mut().for_each(|item| tinge(item, &whole, area));
}

/// A etiqueta que dá o fundo à página inteira: a de fora, ou a seguinte se essa não tiver nenhum.
fn ground(root: &Shape) -> Option<&Rc<Look>> {
    let mut at = root;
    for _ in 0..3 {
        let look = &at.look;
        if look.fill() >> 24 != 0 || !look.layers().is_empty() {
            return (!look.layers().is_empty() && !look.is_for_letters()).then_some(look);
        }
        let Content::Blocks(inside) = &at.content else { break };
        at = inside.iter().find(|shape| !shape.is_loose)?;
    }
    None
}

impl<'a> Layouter<'a> {
    /// Falso quando já não há pilha ou paciência para mais.
    fn can_go_on(&self) -> bool {
        let here = 0u8;
        self.work.set(self.work.get() + 1);
        self.work.get() < MAX_WORK && core::hint::black_box(&raw const here) as usize > FLOOR.load(Ordering::Relaxed)
    }

    /// Ainda se pode arrumar a mesma coisa outra vez, para ficar melhor.
    fn can_repeat(&self) -> bool {
        self.work.get() < PATIENCE
    }

    fn ink(&self, color: u32) -> u32 {
        over(fade(color, self.fade.get()), self.behind.get())
    }

    fn block<'b>(&self, shape: &'b Shape, room: &Room, stream: Option<Stream<'_>>) -> Fragment<'b> {
        let look = &shape.look;
        let mut whole = Fragment::default();
        let outer = self.outer.replace(1.0);
        let opacity = look.opacity * outer;
        if !self.can_go_on() {
            return whole;
        }
        let mut edges = Edges::new(look, room.width);
        if let Some(border) = room.border {
            (edges.border, edges.color, edges.lines) = (border.map(|one| one.0), border.map(|one| one.1), border.map(|one| one.2));
        }
        let margin = margins(look, room.width);
        let (across, down) = (edges.across(), edges.down());
        let is_replaced = matches!(shape.content, Content::Picture(_) | Content::Field(_));
        let replaced = is_replaced.then(|| self.replaced(shape, room, &edges));
        let width = room.own_width.or(replaced.map(|(w, _)| w)).unwrap_or_else(|| self.width_of(shape, room, margin[1] + margin[3], across));
        let inner = (width - across).max(0);
        let hold_height = |h: i32| hold(h, look, &look.height, room.height, down);
        let asked = room.own_height.or(replaced.map(|(_, h)| h)).or_else(|| Some(hold_height(whole_size(look, &look.height[0], room.height, down)?)));
        let asked = asked.or_else(|| look.ratio.map(|ratio| hold_height(dots(width as f32 / ratio))));
        let least = whole_size(look, &look.height[1], room.height, down).map_or(0, |h| (h - down).max(0));

        let first_bend = self.bends.borrow().len();
        let first_scroller = self.scrollers.borrow().len();
        let first_round = self.rounds.borrow().len();
        let (behind, fading) = (self.behind.get(), self.fade.get());
        // Encolhida até não ter lados, não se vê.
        let is_flat = look.bend().is_some_and(|[a, b, c, d]| (a * d - b * c).abs() < 1e-4);
        // Uma caixa vazia e parada é uma coisa só, e não precisa de uma folha à parte.
        let is_alone = match &shape.content {
            Content::Blocks(kids) => kids.is_empty(),
            Content::Line(bits) => bits.is_empty(),
            _ => false,
        };
        let warp = if opacity <= 0.0 || outer >= 1.0 { look.warp() } else { look.warp().or((!is_flat).then_some([1.0, 0.0, 0.0, 1.0])) };
        let warp = warp.filter(|_| look.bend().is_some() || look.veil.is_some() || look.motion.is_some() || !is_alone);
        let seeing = self.seen.get();
        if warp.is_some() {
            self.seen.set(seeing * opacity);
        }
        self.fade.set(if is_flat { 0.0 } else if warp.is_some() && opacity > 0.0 { fading } else { fading * opacity });
        if let Some(paper) = middle(look) {
            self.behind.set(self.ink(paper));
        }
        // Quem não se mistura com o que está fora tem os seus próprios encostados.
        let mut own_floats = Floats::default();
        let is_own = is_apart(look) || stream.is_none();
        let (left, top) = (edges.side(3), edges.side(0));
        let mut stream = match stream {
            Some(stream) if !is_own => Stream { x: stream.x + left, y: stream.y + top, ..stream },
            _ => Stream { floats: &mut own_floats, x: 0, y: 0 },
        };
        let start = stream.y;
        // A raiz não tem altura sua, mas o `<html>` conta as percentagens pela da janela.
        let known = asked.map(|h| (h - down).max(0)).or_else(|| room.height.filter(|_| shape.node == 0));
        let mut inside = match &shape.content {
            Content::Picture(_) | Content::Field(_) => {
                let mut inside = Fragment::default();
                inside.h = asked.unwrap_or(0) - down;
                self.fill_replaced(shape, inner, inside.h, &edges, &mut inside);
                inside
            }
            Content::Line(bits) => Liner::new(self, look, inner, &mut stream).run(bits),
            Content::Blocks(kids) => match look.display {
                Display::Flex | Display::InlineFlex if look.is_column => self.flex_column(look, kids, inner, known, least),
                Display::Flex | Display::InlineFlex => self.flex_row(look, kids, inner, known, least),
                Display::Grid | Display::InlineGrid => self.grid(look, kids, inner, known, least),
                Display::Table | Display::InlineTable => self.table(look, kids, inner),
                _ => {
                    let is_open = |side: usize| !is_own && edges.side(side) == 0;
                    self.stack(kids, inner, known, &mut stream, is_open(0), is_open(2) && asked.is_none())
                }
            },
        };
        if is_own {
            inside.h = inside.h.max(own_floats.bottom(Side::Both).saturating_sub(start));
        }
        let content = inside.h + down;
        let mut h = asked.unwrap_or_else(|| hold_height(content));
        // O que aqui não desliza vê-se todo.
        // As que são da janela não deslizam por si: é a página que desliza.
        let is_sheet = matches!(&self.document.nodes[shape.node].name[..], "html" | "body");
        if look.overflow.1 == Overflow::Scroll && is_sheet && content > h {
            h = content;
        }
        inside.shift(left, top);
        whole.first = inside.first.map(|line| line + top);
        whole.last = inside.last.map(|line| line + top);
        whole.is_empty = h == 0 && inside.is_empty;
        whole.after = Margin::of(margin[2]);
        if h == down + inside.h && edges.side(2) == 0 && !is_own {
            whole.after = whole.after.join(inside.after);
        }
        (whole.w, whole.h) = (width, h);
        self.behind.set(behind);
        if !shape.is_loose {
            whole.items.push(self.item(Area { x: 0, y: 0, w: width, h }, None, shape.node, Kind::Anchor));
        }
        if shape.is_button {
            // O que tem dentro fica a meio da altura.
            let is_box = matches!(look.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid);
            if !is_box && h > content {
                inside.shift(0, (h - content) / 2);
            }
            let mut dress = self.dress(shape.node, look, &edges, (width, h), false);
            dress.is_full = true;
            whole.items.push(self.item(Area { x: 0, y: 0, w: width, h }, Some(shape.node), shape.node, Kind::Field(Box::new(dress))));
        } else if let (Some(panel), true) = (self.panel(look, &edges, (width, h)), !matches!(shape.content, Content::Field(_))) {
            whole.items.push(self.item(Area { x: 0, y: 0, w: width, h }, shape.link, shape.node, panel));
        }
        whole.own = whole.items.len();
        if let Some(mark) = &shape.mark {
            self.mark(mark, shape, &inside, left, &mut whole);
        }
        if look.is_for_letters() {
            dip(&mut whole.items, &mut inside.items, Area { x: 0, y: 0, w: width, h });
        }
        let is_hidden = look.is_clipped || !is_sheet && look.overflow != (Overflow::Visible, Overflow::Visible) || look.overflow.0 == Overflow::Hidden || look.overflow.1 == Overflow::Hidden;
        let inner_tall = inside.h;
        whole.items.append(&mut inside.items);
        whole.away = inside.away;
        whole.had_away = inside.had_away;
        let is_holder = look.position != Position::Static || look.is_holder();
        if is_holder && !whole.away.is_empty() {
            let (stays, mine) = whole.away.drain(..).partition(|away| away.shape.look.position == Position::Fixed);
            whole.away = stays;
            // Presa à janela, mas dentro de uma caixa que a página mexe, é a esta que se prende.
            let mine = if look.is_holder() { mine.into_iter().chain(whole.away.drain(..)).collect() } else { mine };
            whole.had_away = true;
            let [top, right, bottom, left] = edges.border;
            self.settle(&mut whole, mine, Area { x: left, y: top, w: width - left - right, h: h - top - bottom });
            if look.is_holder() {
                // Já não seguem a janela.
                let pins = self.pins.borrow();
                let is_loose = |item: &&mut Item| (item.pin as usize).checked_sub(1).is_some_and(|at| pins[at].is_window);
                whole.items.iter_mut().filter(is_loose).for_each(|item| item.pin = 0);
            }
        }
        self.fade.set(fading);
        self.seen.set(seeing);
        if is_hidden {
            let [top, right, bottom, left] = edges.border;
            let mut area = Area { x: left, y: top, w: width - left - right, h: h - top - bottom };
            // Se só um lado se corta, o outro vê-se todo.
            if !look.is_clipped && look.overflow.0 != Overflow::Hidden {
                (area.x, area.w) = (-FAR / 2, FAR);
            }
            if !look.is_clipped && look.overflow.1 != Overflow::Hidden {
                (area.y, area.h) = (-FAR / 2, FAR);
            }
            if look.is_clipped {
                area.h = 0;
            }
            let own = whole.own;
            let room = Area { x: left, y: top, w: width - edges.border[1] - left, h: h - top - edges.border[2] };
            let scrolls = !is_sheet && !look.is_clipped && !matches!(shape.content, Content::Picture(_) | Content::Field(_));
            let size = scrolls.then(|| self.extent(&whole.items[own..], room, &edges, inner_tall)).filter(|size| size.0 > room.w || size.1 > room.h);
            match size {
                Some(size) => self.scroller(shape, size, (room, edges.padding), first_scroller, &mut whole),
                None => cut(&mut whole.items, own, area),
            }
            if look.is_round() && !look.is_clipped {
                self.round(look, &edges, (width, h), first_round, &mut whole);
            }
        }
        if let Some(matrix) = warp {
            self.bend(matrix, outer, shape, &edges, (first_bend, first_round), &mut whole);
        }
        self.lift(look, &mut whole);
        self.pin(shape, &mut whole);
        whole
    }

    /// O tamanho do que está dentro de uma caixa, a contar do canto dela sem as bordas.
    fn extent(&self, items: &[Item], room: Area, edges: &Edges, tall: i32) -> (i32, i32) {
        let pins = self.pins.borrow();
        let (mut right, mut bottom) = (0, room.y + edges.padding[0] + tall);
        for item in items {
            // O que está noutra que desliza não conta, nem o que está preso à janela.
            let is_fixed = (item.pin as usize).checked_sub(1).is_some_and(|at| pins[at].is_window);
            if item.scroll > 0 || is_fixed || matches!(item.kind, Kind::Gap(_)) || item.x > FAR / 2 {
                continue;
            }
            let own = Area { x: item.x, y: item.y, w: item.w, h: item.h };
            let own = item.clip.map_or(own, |clip| clip.meet(own));
            (right, bottom) = (right.max(own.x + own.w), bottom.max(own.y + own.h));
        }
        let (wide, long) = (right - room.x, bottom - room.y);
        let w = if wide > room.w { wide + edges.padding[1] } else { room.w };
        (w, (long + edges.padding[2]).max(room.h))
    }

    /// Tudo o que está nesta caixa passa a deslizar dentro dela.
    fn scroller(&self, shape: &Shape, size: (i32, i32), (room, padding): (Area, [i32; 4]), first: usize, whole: &mut Fragment<'_>) {
        let look = &shape.look;
        let mut scrollers = self.scrollers.borrow_mut();
        let number = scrollers.len() as u32 + 1;
        scrollers[first..].iter_mut().filter(|one| one.parent == 0).for_each(|one| one.parent = number);
        let mut pins = self.pins.borrow_mut();
        let mut layer = 0.0f64;
        for item in &mut whole.items[whole.own..] {
            layer = layer.max(item.layer);
            if item.scroll > 0 {
                continue;
            }
            item.scroll = number;
            // O que se agarra aos lados agarra-se aos desta caixa.
            if let Some(held) = (item.pin as usize).checked_sub(1).and_then(|at| pins.get_mut(at)).filter(|held| !held.is_window && held.scroll == 0) {
                held.scroll = number;
            }
        }
        let user = (look.overflow.0 == Overflow::Scroll, look.overflow.1 == Overflow::Scroll);
        scrollers.push(Scroller { node: shape.node, size, user, how: look.scrolling, padding, ..Scroller::default() });
        whole.items.push(Item { layer, ..self.item(room, None, shape.node, Kind::Scroll(number)) });
    }

    /// Tira uma caixa do lugar, que fica marcado, à espera de quem a segure.
    fn leave<'b>(&self, out: &mut Fragment<'b>, shape: &'b Shape, (x, y): (i32, i32), seen: f32) {
        let gap = self.gaps.replace(self.gaps.get() + 1);
        out.items.push(self.item(Area { x, y, w: 0, h: 0 }, None, shape.node, Kind::Gap(gap)));
        out.away.push(Away { shape, x, y, seen, gap });
    }

    /// Quanto se vê, com tudo o que está por fora.
    fn all_seen(&self) -> f32 {
        self.fade.get() * self.seen.get()
    }

    /// Corta pelos cantos de uma caixa o que está dentro dela.
    fn round(&self, look: &Look, edges: &Edges, (w, h): (i32, i32), first: usize, whole: &mut Fragment<'_>) {
        let mut rounds = self.rounds.borrow_mut();
        let number = rounds.len() as u32 + 1;
        let own = whole.own;
        let mut has_inside = false;
        for item in whole.items[own..].iter_mut().filter(|item| item.bend == 0 && item.round == 0 && !matches!(item.kind, Kind::Anchor | Kind::Gap(_))) {
            (item.round, has_inside) = (number, true);
        }
        let mut inner = rounds[first..].iter_mut().filter(|round| round.parent == 0 && round.bend == 0).peekable();
        if !has_inside && inner.peek().is_none() {
            return;
        }
        inner.for_each(|round| round.parent = number);
        let [top, right, bottom, left] = edges.border;
        let corners = Round::new(Area { x: 0, y: 0, w, h }, look.corners((w, h))).inside(edges.border.map(|side| side as f32)).corners;
        rounds.push(Rounded { corners, ..Rounded::default() });
        whole.items.insert(0, self.item(Area { x: left, y: top, w: w - left - right, h: h - top - bottom }, None, 0, Kind::Round(number)));
        whole.own += 1;
    }

    /// Tudo o que está nesta caixa passa a rodar com ela, ou a pintar-se de uma vez. As que já eram
    /// assim lá dentro são as que se juntaram desde `first`.
    fn bend(&self, matrix: [f32; 4], outer: f32, shape: &Shape, edges: &Edges, (first, first_round): (usize, usize), whole: &mut Fragment<'_>) {
        let look = &shape.look;
        // Um vidro vê-se mesmo sem ter nada lá dentro.
        if look.veil.as_ref().is_some_and(|veil| veil.glass.is_some()) && self.fade.get() > 0.0 && look.opacity > 0.0 && look.letters.is_visible {
            whole.items.insert(0, self.item(Area { x: 0, y: 0, w: whole.w, h: whole.h }, None, shape.node, Kind::Panel(Box::new(Panel::plain(0)))));
            whole.own += 1;
        }
        let mut bends = self.bends.borrow_mut();
        let number = bends.len() as u32 + 1;
        bends[first..].iter_mut().filter(|bend| bend.parent == 0).for_each(|bend| bend.parent = number);
        whole.items.iter_mut().filter(|item| item.bend == 0).for_each(|item| item.bend = number);
        self.rounds.borrow_mut()[first_round..].iter_mut().filter(|round| round.bend == 0).for_each(|round| round.bend = number);
        let node = (!shape.is_loose).then_some(shape.node);
        let layers = look.veil.as_ref().and_then(|veil| veil.mask.as_ref()).map_or(Vec::new(), |mask| mask.layers().into_iter().map(|(layer, _)| layer).collect());
        let panel = look.veil.is_some().then(|| Box::new(Panel { layers, border: edges.border, padding: edges.padding, corners: look.corners((whole.w, whole.h)), ..Panel::plain(0) }));
        bends.push(Bend { node, matrix, origin: look.origin.clone(), opacity: look.opacity, outer, veil: look.veil.clone(), panel, ..Bend::default() });
        // Diz onde ela ficou e o que a corta, e por isso já não é das que estão lá dentro.
        whole.items.insert(0, self.item(Area { x: 0, y: 0, w: whole.w, h: whole.h }, None, shape.node, Kind::Bend(number)));
        whole.own += 1;
    }

    /// O mesmo para uma etiqueta no meio do texto, numa linha: junta o que é dela, a partir de `begin`.
    fn gather(&self, items: &mut Vec<Item>, begin: usize, node: usize, look: &Look, area: Area) {
        let parents = |source: usize| core::iter::successors(Some(source), |at| self.document.nodes[*at].parent).any(|at| at == node);
        let mine: Vec<usize> = (begin..items.len()).filter(|at| parents(items[*at].source)).collect();
        let Some(first) = mine.first().copied() else { return };
        let mut bends = self.bends.borrow_mut();
        let number = bends.len() as u32 + 1;
        for at in mine {
            match items[at].kind {
                Kind::Bend(inner) if bends[inner as usize - 1].parent == 0 => bends[inner as usize - 1].parent = number,
                Kind::Round(inner) => {
                    let mut rounds = self.rounds.borrow_mut();
                    let round = &mut rounds[inner as usize - 1];
                    round.bend = if round.bend == 0 { number } else { round.bend };
                }
                _ => {}
            }
            if items[at].bend == 0 {
                items[at].bend = number;
            }
        }
        let panel = look.veil.is_some().then(|| Box::new(Panel::plain(0)));
        bends.push(Bend { node: Some(node), matrix: [1.0, 0.0, 0.0, 1.0], opacity: look.opacity, outer: 1.0, veil: look.veil.clone(), panel, ..Bend::default() });
        items.insert(first, self.item(area, None, node, Kind::Bend(number)));
    }

    /// Toma nota do que não desliza com a página.
    fn pin(&self, shape: &Shape, whole: &mut Fragment<'_>) {
        let look = &shape.look;
        let is_page = matches!(&self.document.nodes[shape.node].name[..], "html" | "body");
        let is_window = look.position == Position::Fixed;
        let [top, bottom] = [0, 2].map(|side| measure(&look.inset[side], Some(self.view.height)));
        if is_window || look.position == Position::Sticky && (top, bottom) != (None, None) {
            let mut pins = self.pins.borrow_mut();
            pins.push(Held { node: shape.node, is_window, top, bottom, scroll: 0 });
            whole.items.iter_mut().for_each(|item| item.pin = pins.len() as u32);
        } else if look.overflow != (Overflow::Visible, Overflow::Visible) && !is_page {
            // Lá dentro só se prendiam a esta caixa, que aqui se vê toda.
            let pins = self.pins.borrow();
            let is_own = |item: &&mut Item| (item.pin as usize).checked_sub(1).is_some_and(|at| pins[at].scroll > 0);
            whole.items.iter_mut().filter(|item| !is_own(item)).for_each(|item| item.pin = 0);
        }
    }

    fn item(&self, area: Area, node: Option<usize>, source: usize, kind: Kind) -> Item {
        Item { x: area.x, y: area.y, w: area.w, h: area.h, node, source, kind, before: "\n", layer: 0.0, clip: None, pin: 0, bend: 0, round: 0, scroll: 0, cut: None }
    }

    /// Tira uma caixa do sítio dela, se a página pedir, e põe-na por cima ou por baixo das outras.
    fn lift(&self, look: &Look, whole: &mut Fragment<'_>) {
        let (mut x, mut y) = look.shift((whole.w, whole.h));
        let is_moved = look.position != Position::Static;
        if look.position == Position::Relative {
            let inset = |side: usize, size: i32| measure(&look.inset[side], Some(size));
            x += inset(3, self.view.width).or_else(|| inset(1, self.view.width).map(|right| -right)).unwrap_or(0);
            y += inset(0, 0).or_else(|| inset(2, 0).map(|bottom| -bottom)).unwrap_or(0);
        }
        whole.shift(x, y);
        let level = look.level.filter(|_| is_moved);
        if level.is_none() && look.opacity >= 1.0 && !look.is_turned() && look.veil.is_none() {
            if is_moved {
                whole.items.iter_mut().filter(|item| item.layer == 0.0).for_each(|item| item.layer = 0.1);
            }
            return;
        }
        // Lá dentro cada um tem a sua altura, mas de fora contam todos como um só.
        let mut layers: Vec<f64> = whole.items.iter().skip(whole.own).map(|item| item.layer).collect();
        layers.sort_by(f64::total_cmp);
        layers.dedup();
        let base = f64::from(level.unwrap_or(0).clamp(-100_000, 100_000));
        let base = if base == 0.0 { 0.1 } else { base };
        // Se lá dentro já se pinta tudo pela ordem da página, por fora também basta essa ordem: assim
        // o que vem a seguir, à mesma altura, fica por cima do conjunto todo.
        if whole.items.iter().skip(whole.own).map(|item| item.layer).is_sorted() {
            whole.items.iter_mut().for_each(|item| item.layer = base);
            return;
        }
        let count = layers.len() as f64 + 1.0;
        let own = whole.own;
        for (at, item) in whole.items.iter_mut().enumerate() {
            let place = if at < own { 0 } else { layers.partition_point(|layer| *layer < item.layer) + 1 };
            item.layer = base + place as f64 / count * 0.5;
        }
    }

    /// O fundo que uma etiqueta dá à página inteira. `tall` é até onde ela vai.
    fn sheet(&self, look: &Look, width: i32, tall: i32) -> Option<Box<Panel>> {
        let mut look = look.clone();
        (look.paper, look.shadows, look.border, look.radius) = (0, Rc::from([]), [0.0; 4], [const { [Length::ZERO; 2] }; 4]);
        look.outline.line = Stroke::None;
        self.fade.set(look.opacity);
        match self.panel(&look, &Edges { border: [0; 4], ..Edges::new(&look, width) }, (width, tall))? {
            Kind::Panel(mut panel) => {
                panel.tall = Some(tall);
                Some(panel)
            }
            _ => None,
        }
    }

    /// O fundo de uma caixa, se tiver algum.
    fn panel(&self, look: &Look, edges: &Edges, size: (i32, i32)) -> Option<Kind> {
        if !look.letters.is_visible || self.fade.get() <= 0.0 {
            return None;
        }
        let fade = |color: u32| fade(color, self.fade.get());
        // O fundo que passou para a página inteira já lá está, com a cor dele por baixo.
        let is_ground = self.ground.is_some_and(|ground| core::ptr::eq(&**ground, look));
        let paper = if is_ground { 0 } else { fade(look.paper) };
        let layers = if is_ground { Vec::new() } else { look.layers() };
        let has_edge = (0..4).any(|side| edges.border[side] > 0 && edges.color[side] >> 24 != 0);
        let shadows = self.shadows(&look.shadows);
        let outline = Some(look.outline).filter(|outline| outline.line != Stroke::None && outline.width > 0.0);
        let outline = outline.map(|outline| Outline { color: Some(fade(outline.color.unwrap_or(look.letters.color))), ..outline });
        if paper >> 24 == 0 && layers.is_empty() && !has_edge && shadows.is_empty() && outline.is_none() {
            return None;
        }
        // Uma cor lisa num retângulo é o mais comum.
        if paper >> 24 == 255 && layers.is_empty() && !has_edge && shadows.is_empty() && outline.is_none() && look.paper_edge() == Edge::Border && !look.is_round() {
            return Some(Kind::Fill(paper & 0xff_ffff));
        }
        let edge = edges.color.map(fade);
        let corners = look.corners(size);
        let (mut border, mut padding, mut lines) = (edges.border, edges.padding, edges.lines);
        if edges.is_usual(look) {
            // A borda de um campo em que ninguém mexeu mede dois pontos, mas só um se pinta.
            (border, padding, lines) = ([1; 4], padding.map(|side| side + 1), [Stroke::Solid; 4]);
        }
        Some(Kind::Panel(Box::new(Panel { paper, paper_edge: look.paper_edge(), layers, alpha: self.fade.get(), tall: None, border, padding, edge, lines, corners, shadows, outline })))
    }

    /// As sombras, já com o que a caixa deixa ver.
    fn shadows(&self, shadows: &Rc<[Shadow]>) -> Rc<[Shadow]> {
        let part = self.fade.get();
        if part >= 1.0 { shadows.clone() } else { shadows.iter().map(|shadow| Shadow { color: fade(shadow.color, part), ..*shadow }).collect() }
    }

    /// O ponto ou o número ao lado de um item. Só se tiver alguma coisa que se veja.
    fn mark(&self, mark: &Marker, shape: &Shape, inside: &Fragment<'_>, left: i32, whole: &mut Fragment<'_>) {
        let line = inside.items.iter().find_map(|item| match item.kind {
            Kind::Text { .. } => Some(item.y + item.h * 3 / 4),
            Kind::Picture(_) | Kind::Field(_) => Some(item.y + item.h),
            _ => None,
        });
        let look = &shape.look;
        let Some(line) = line.filter(|_| look.letters.is_visible) else { return };
        let size = letter_size(look);
        let node = shape.node;
        let color = self.ink(look.letters.ink());
        match mark {
            Marker::Dot => {
                // As contas do Chromium, que as faz pela altura das letras.
                let above = dots(look.letters.heights().0);
                let small = above * 2 / 3;
                let radius = ((small + 1) / 4).max(1);
                let area = Area { x: left - small - 8 + radius, y: line - above + 3 * (above - small) / 2 + radius, w: radius, h: 0 };
                whole.items.push(self.item(area, None, node, Kind::Dot(color)));
            }
            Marker::Text(text) => {
                let w = dots(look.letters.width(text));
                let space = dots(look.letters.width(" "));
                let kind = Kind::Text { text: text.clone(), size, bold: false, color, struck: false, under: false, set: look.letters.set(), dip: Dip::Own, shadows: Rc::from([]) };
                whole.items.push(self.item(Area { x: left - space - w, y: line - size * 3 / 4, w, h: size }, None, node, kind));
            }
        }
    }

    /// A largura de uma caixa normal, com as bordas.
    fn width_of(&self, shape: &Shape, room: &Room, margin: i32, across: i32) -> i32 {
        let look = &shape.look;
        let free = room.width - margin;
        let fit = || {
            let (least, most) = self.sizes(shape);
            most.min(free.max(least))
        };
        let wanted = match &look.width[0] {
            Length::Least => self.sizes(shape).0,
            Length::Most => self.sizes(shape).1,
            Length::Fit => fit(),
            asked => match whole_size(look, asked, Some(room.width), across) {
                Some(asked) => asked,
                // Não há como deslizar para o lado: uma tabela larga aperta-se.
                None if matches!(look.display, Display::Table | Display::InlineTable) => fit().min(free.max(across)),
                None if room.shrinks || shape.is_button => fit(),
                None => free,
            },
        };
        hold(wanted, look, &look.width, Some(room.width), across)
    }

    /// O tamanho de uma imagem ou de um campo, com as bordas.
    fn replaced(&self, shape: &Shape, room: &Room, edges: &Edges) -> (i32, i32) {
        let look = &shape.look;
        let (across, down) = (edges.across(), edges.down());
        let (real, ratio) = match &shape.content {
            Content::Picture(real) => {
                let shape = real.map(|(w, h)| w as f32 / (h as f32).max(1.0));
                (real.unwrap_or((0, 0)), shape.or(look.ratio))
            }
            _ => (self.field_size(shape), None),
        };
        let asked_w = room.own_width.or_else(|| whole_size(look, &look.width[0], Some(room.width), across));
        let asked_h = room.own_height.or_else(|| whole_size(look, &look.height[0], room.height, down));
        let by_ratio = |w: i32| ratio.map(|ratio| dots((w - across) as f32 / ratio) + down);
        let is_block = !look.display.is_inline() && !room.shrinks && !matches!(shape.content, Content::Picture(_));
        let mut w = match (asked_w, asked_h, ratio) {
            (Some(w), _, _) => w,
            (None, Some(h), Some(ratio)) => dots((h - down) as f32 * ratio) + across,
            _ if is_block && matches!(shape.content, Content::Field(Field::Submit | Field::Button)) => real.0 + across,
            _ => real.0 + across,
        };
        w = hold(w, look, &look.width, Some(room.width), across);
        let mut h = match asked_h {
            Some(h) => h,
            None => by_ratio(w).filter(|_| ratio.is_some()).unwrap_or(real.1 + down),
        };
        let held = hold(h, look, &look.height, room.height, down);
        if held != h && asked_w.is_none() && room.own_width.is_none() {
            w = ratio.map_or(w, |ratio| dots((held - down) as f32 * ratio) + across).min(w.max(across));
        }
        h = held;
        // O que não cabe na folha encolhe por igual.
        let free = room.width.max(across + 1);
        if matches!(shape.content, Content::Picture(_)) && room.own_width.is_none() && w > free && !room.shrinks_strictly() {
            h = ((h - down) as i64 * i64::from(free - across) / i64::from((w - across).max(1))) as i32 + down;
            w = free;
        }
        (w, h.max(down))
    }

    /// O que um campo precisa quando a página não diz nada.
    fn field_size(&self, shape: &Shape) -> (i32, i32) {
        let element = &self.document.nodes[shape.node];
        let size = letter_size(&shape.look);
        let letters = &shape.look.letters;
        let line = dots(letters.line());
        let (letter, widest) = letters.set().typical();
        let number = |name: &str| element.attribute(name).and_then(|value| value.trim().parse::<i32>().ok());
        let Content::Field(field) = shape.content else { return (0, 0) };
        match field {
            Field::Hidden => (0, 0),
            Field::Number => {
                // O lugar das setas, e o dos números quando se sabe até onde vão.
                let digits = |name: &str| element.attribute(name).map(|value| value.trim().len() as i32);
                let known = digits("min").zip(digits("max")).map(|(least, most)| least.max(most).max(digits("step").unwrap_or(1)));
                match known {
                    Some(count) => (dots((count.clamp(1, 200) - 1) as f32 * letter + widest) + self.grown(15), line),
                    None => (dots(19.0 * letter + widest), line),
                }
            }
            Field::Range => {
                let track = self.trim(shape.node, Pseudo::Track).and_then(|look| self.piece(look, (0, 0)).h);
                let thumb = self.trim(shape.node, Pseudo::Thumb).filter(|look| look.is_bare).map(|look| self.piece(look, (0, 0)));
                let own = thumb.map_or(self.grown(16), |piece| (piece.h.unwrap_or(0) + piece.shift).max(0));
                (self.grown(129), if shape.look.is_bare { track.unwrap_or(own) } else { self.grown(16) })
            }
            Field::Color => (self.grown(44), self.grown(23)),
            Field::Moment(when) => {
                let usual = Moment::default().show(when, false).into_iter().map(|(text, unit)| if unit.is_some() { "0".repeat(text.len()) } else { text });
                (dots(letters.width(&usual.collect::<String>())) + self.grown(40), line + self.grown(2))
            }
            Field::Bar | Field::Gauge => (size * if field == Field::Bar { 10 } else { 5 }, size),
            Field::List => {
                let longest = page::rows(self.document, shape.node).iter().map(|row| letters.width(&row.label) + if row.is_inner { 20.0 } else { 0.0 }).fold(0.0, f32::max);
                (dots(longest) + self.grown(4) + 12, page::list_rows(self.document, shape.node) * (line + self.grown(2)))
            }
            Field::Text | Field::Secret => (dots((number("size").unwrap_or(20).clamp(1, 200) - 1) as f32 * letter + widest), line),
            // Com o lugar da barra para andar, que os outros mostram sempre.
            Field::Area => (dots(number("cols").unwrap_or(20).clamp(1, 400) as f32 * letter) + 15, number("rows").unwrap_or(2).clamp(1, 200) * line),
            Field::Check | Field::Radio if shape.look.is_bare => (0, 0),
            Field::Check | Field::Radio => (self.grown(13), self.grown(13)),
            Field::Choice => {
                let longest = page::options(self.document, shape.node).iter().map(|(label, _)| letters.width(label)).fold(0.0, f32::max);
                let (up, down) = letters.heights();
                (-(floor32(-longest) as i32) + if shape.look.is_bare { 0 } else { 12 }, dots(up + down))
            }
            Field::Submit | Field::Button => {
                let label = cased_label(self.document, shape);
                (dots(letters.width(&label)), line)
            }
        }
    }

    /// Um tamanho que a página não disse, com ela aumentada ou diminuída.
    fn grown(&self, size: i32) -> i32 {
        dots(size as f32 * self.view.size as f32 / 16.0)
    }

    fn trim(&self, node: usize, which: Pseudo) -> Option<&Rc<Look>> {
        self.trims.get(&node)?.iter().find(|(pseudo, _)| *pseudo == which).map(|(_, look)| look)
    }

    /// Um bocado de um campo, dentro de uma caixa com este tamanho.
    fn piece(&self, look: &Look, (width, height): (i32, i32)) -> page::Piece {
        let edges = Edges::new(look, width);
        // Estes contam sempre as bordas.
        let own = Look { is_border_box: true, ..look.clone() };
        let w = whole_size(&own, &look.width[0], Some(width).filter(|width| *width > 0), edges.across());
        let h = whole_size(&own, &look.height[0], None, edges.down());
        let panel = match self.panel(look, &edges, (w.unwrap_or(width), h.unwrap_or(height))) {
            Some(Kind::Panel(panel)) => *panel,
            Some(Kind::Fill(color)) => Panel::plain(0xff00_0000 | color),
            _ => Panel::plain(0),
        };
        page::Piece { panel, w, h, shift: margins(look, width)[0] }
    }

    fn dress(&self, node: usize, look: &Look, edges: &Edges, size: (i32, i32), is_plain: bool) -> Dress {
        let piece = |which: Pseudo| self.trim(node, which).map(|look| (look, Box::new(self.piece(look, (size.0 - edges.across(), size.1 - edges.down())))));
        let is_field = |kinds: &[Field]| page::field(self.document, node).is_some_and(|field| kinds.contains(&field));
        let has_pieces = is_field(&[Field::Range, Field::Bar, Field::Gauge]);
        Dress {
            size: letter_size(look),
            set: look.letters.set(),
            line: look.letters.line(),
            bold: look.letters.weight >= 600,
            color: self.ink(look.letters.ink()),
            padding: [0, 1, 2, 3].map(|side| edges.side(side)),
            align: look.letters.align,
            case: look.letters.case,
            panel: match self.panel(look, edges, size) {
                _ if is_plain => None,
                Some(Kind::Panel(panel)) => Some(*panel),
                Some(Kind::Fill(color)) => Some(Panel::plain(0xff00_0000 | color)),
                _ => Some(Panel::plain(0)),
            },
            is_full: false,
            // A página que muda o fundo a uma barra fica também com o resto dela por fazer.
            is_bare: look.is_bare || look.is_dressed && is_field(&[Field::Bar]),
            accent: look.letters.accent.map(|color| self.ink(color)),
            hint: self.trim(node, Pseudo::Hint).map(|look| fade(look.letters.ink(), look.opacity * self.fade.get())),
            zoom: self.view.size as f32 / 16.0,
            wraps: look.letters.wraps && self.document.nodes[node].attribute("wrap") != Some("off"),
            track: piece(Pseudo::Track).filter(|_| has_pieces).map(|(_, piece)| piece),
            fill: piece(Pseudo::Fill).filter(|_| has_pieces).map(|(_, piece)| piece),
            thumb: piece(Pseudo::Thumb).filter(|(look, _)| has_pieces && look.is_bare).map(|(_, piece)| piece),
        }
    }

    fn fill_replaced(&self, shape: &Shape, w: i32, h: i32, edges: &Edges, inside: &mut Fragment<'_>) {
        let look = &shape.look;
        let size = letter_size(look);
        let is_seen = look.letters.is_visible && self.fade.get() > 0.0;
        match shape.content {
            // As de um ponto só servem para contar quem passa.
            Content::Picture(_) if is_seen && w > 2 && h > 2 => {
                inside.items.push(self.item(Area { x: 0, y: 0, w, h }, shape.link, shape.node, Kind::Picture(shape.node)));
            }
            Content::Field(field) => {
                let (up, down) = look.letters.heights();
                // Onde assentam as letras dele, que assentam na mesma linha das de fora.
                let line = match field {
                    Field::Check | Field::Radio | Field::Range | Field::Bar | Field::Gauge => Some(h),
                    Field::Color => Some(h - self.grown(4)),
                    Field::Area | Field::List => None,
                    _ => Some(dots((h as f32 + up - down) / 2.0)),
                };
                (inside.first, inside.last) = (line, line);
                if !is_seen || size < 4 {
                    return;
                }
                let is_plain = !look.is_dressed && matches!(field, Field::Submit | Field::Button);
                let dress = self.dress(shape.node, look, edges, (w + edges.across(), h + edges.down()), is_plain);
                // Um campo ocupa a caixa toda, com as bordas.
                let area = Area { x: -edges.side(3), y: -edges.side(0), w: w + edges.across(), h: h + edges.down() };
                inside.items.push(self.item(area, Some(shape.node), shape.node, Kind::Field(Box::new(dress))));
            }
            _ => {}
        }
    }

    /// Põe no sítio as caixas que se agarram a esta.
    fn settle<'b>(&self, whole: &mut Fragment<'b>, all: Vec<Away<'b>>, holder: Area) {
        let mut waiting = all;
        while let Some(Away { shape, x, y, seen, gap }) = (!waiting.is_empty()).then(|| waiting.remove(0)) {
            let look = &shape.look;
            let margin = margins(look, holder.w);
            let inset = [0, 1, 2, 3].map(|side| measure(&look.inset[side], Some(if side % 2 == 1 { holder.w } else { holder.h })));
            let [top, right, bottom, left] = inset;
            let is_free = |length: &Length| matches!(length, Length::Auto);
            let mut room = Room { width: holder.w, height: Some(holder.h), shrinks: true, ..Room::default() };
            let is_replaced = matches!(shape.content, Content::Picture(_) | Content::Field(_));
            if let (Some(left), Some(right), true, false) = (left, right, is_free(&look.width[0]), is_replaced) {
                let edges = Edges::new(look, holder.w);
                room.own_width = Some(hold(holder.w - left - right - margin[1] - margin[3], look, &look.width, Some(holder.w), edges.across()));
            } else if left.is_some() || right.is_some() {
                room.width = (holder.w - left.unwrap_or(0) - right.unwrap_or(0)).max(0);
                if look.width[0].is_part() {
                    room.width = holder.w;
                }
            }
            if let (Some(top), Some(bottom), true, false) = (top, bottom, is_free(&look.height[0]), is_replaced) {
                let edges = Edges::new(look, holder.w);
                room.own_height = Some(hold(holder.h - top - bottom - margin[0] - margin[2], look, &look.height, Some(holder.h), edges.down()));
            }
            // Quem a segura pode estar mais para fora do que as transparências onde ela está.
            let all = self.all_seen();
            self.outer.set(if all > 0.0 { (seen / all).min(1.0) } else { 0.0 });
            let mut one = self.block(shape, &room, None);
            let place = |start: Option<i32>, end: Option<i32>, size: i32, all: i32, from: i32, first: usize, usual: i32| {
                let (before, after) = (&look.margin[first], &look.margin[(first + 2) % 4]);
                let (before_size, after_size) = (margin[first], margin[(first + 2) % 4]);
                match (start, end) {
                    (Some(start), Some(end)) if is_auto(before) && is_auto(after) => from + start + ((all - start - end - size) / 2).max(0),
                    (Some(start), Some(end)) if is_auto(before) => from + all - end - size - after_size - start.min(0),
                    (Some(start), _) => from + start + before_size,
                    (None, Some(end)) => from + all - end - size - after_size,
                    _ => usual + before_size,
                }
            };
            let x = place(left, right, one.w, holder.w, holder.x, 3, x);
            let y = place(top, bottom, one.h, holder.h, holder.y, 0, y);
            waiting.append(&mut one.away);
            // Volta ao lugar dela, para se pintar pela ordem da página.
            one.shift(x, y);
            match whole.items.iter().position(|item| item.kind == Kind::Gap(gap)) {
                Some(at) => _ = whole.items.splice(at..=at, one.items),
                None => whole.items.append(&mut one.items),
            }
        }
    }

    /// Caixas umas por baixo das outras. `joins_top` é se a margem da primeira sai por cima.
    fn stack<'b>(&self, kids: &'b [Shape], width: i32, height: Option<i32>, stream: &mut Stream<'_>, joins_top: bool, joins_bottom: bool) -> Fragment<'b> {
        let mut out = Fragment { is_empty: true, ..Fragment::default() };
        let (mut y, mut pending) = (0, Margin::default());
        let (mut is_first, mut early) = (joins_top, Margin::default());
        for kid in kids {
            let look = &kid.look;
            if look.is_away() {
                self.leave(&mut out, kid, (0, y + pending.value()), self.all_seen());
                continue;
            }
            if y > FAR {
                break;
            }
            if !is_first {
                pending = pending.join(self.top_margin(kid, width));
            }
            let mut at = y + pending.value();
            if look.clear != Side::None {
                let below = stream.floats.bottom(look.clear).saturating_sub(stream.y);
                if below > at {
                    at = below;
                    is_first = false;
                }
            }
            let margin = margins(look, width);
            let mut room = Room { width, height, ..Room::default() };
            let mut left = 0;
            let is_table = matches!(look.display, Display::Table);
            let is_replaced = matches!(kid.content, Content::Picture(_) | Content::Field(_));
            // Uma caixa à parte não passa por baixo das encostadas: encolhe ou desce.
            if is_apart(look) && !stream.floats.0.is_empty() {
                let least = if is_auto(&look.width[0]) { self.sizes(kid).0.min(width) } else { self.width_of(kid, &room, 0, 0) };
                loop {
                    let (from, to) = stream.floats.free(stream.y + at, 1, stream.x, stream.x + width);
                    if to - from >= least || stream.floats.next(stream.y + at).is_none() {
                        left = from - stream.x;
                        if is_auto(&look.width[0]) {
                            room.width = to - from;
                        }
                        break;
                    }
                    at = stream.floats.next(stream.y + at).unwrap_or(0) - stream.y;
                }
            }
            let own_width = if is_replaced { None } else { Some(self.width_of(kid, &room, margin[1] + margin[3], Edges::new(look, width).across())) };
            room.own_width = own_width;
            let shift = |w: i32| {
                let free = room.width - w;
                match (is_auto(&look.margin[3]), is_auto(&look.margin[1])) {
                    (true, true) => (free / 2).max(0),
                    (true, false) => (free - margin[1]).max(0),
                    _ => margin[3],
                }
            };
            let x = left + own_width.map_or(margin[3], shift);
            let child = Stream { floats: &mut *stream.floats, x: stream.x + x, y: stream.y + at };
            let one = self.block(kid, &room, Some(child));
            let x = if is_replaced { left + shift(one.w) } else { x };
            let is_centered = kid.look.letters.align == TextAlign::AllCenter && own_width.is_none_or(|own| own < room.width) && !kid.is_loose;
            let x = if is_centered && (is_table || is_replaced || own_width.is_some()) && margin[1] + margin[3] == 0 && x == left { left + ((room.width - one.w) / 2).max(0) } else { x };
            if one.is_empty && one.h == 0 {
                // Antes da primeira que se vê, as margens já saíram por cima (`top_margin`).
                let margin = if is_first { &mut early } else { &mut pending };
                *margin = margin.join(one.after);
                out.take(one, x, at);
                continue;
            }
            is_first = false;
            (y, pending) = (at + one.h, one.after);
            out.is_empty = false;
            out.first = out.first.or(one.first.map(|line| line + at));
            out.last = one.last.map(|line| line + at).or(out.last);
            out.take(one, x, at);
        }
        if is_first {
            pending = pending.join(early);
        }
        if joins_bottom {
            out.after = pending;
            out.h = y;
        } else {
            out.h = if out.is_empty { y } else { (y + pending.value()).max(0) };
        }
        out
    }

    /// A margem de cima de uma caixa, junta com a do primeiro que tem dentro.
    fn top_margin(&self, shape: &Shape, width: i32) -> Margin {
        let mut all = Margin::of(margins(&shape.look, width)[0]);
        let mut at = shape;
        while !is_apart(&at.look) {
            let edges = Edges::new(&at.look, width);
            let Content::Blocks(kids) = &at.content else { break };
            if edges.side(0) > 0 {
                break;
            }
            // O que não ocupa lugar não separa a margem de quem vem a seguir.
            let count = kids.iter().take_while(|kid| self.is_nothing(kid, width)).count();
            for empty in kids[..count].iter().filter(|kid| !kid.look.is_away()) {
                let margin = margins(&empty.look, width);
                all = all.join(Margin::of(margin[0])).join(Margin::of(margin[2]));
            }
            let Some(first) = kids.get(count) else { break };
            all = all.join(Margin::of(margins(&first.look, width)[0]));
            at = first;
        }
        all
    }

    /// Uma caixa que não ocupa lugar nenhum entre as outras.
    fn is_nothing(&self, shape: &Shape, width: i32) -> bool {
        let look = &shape.look;
        if look.is_away() {
            return true;
        }
        let is_flat = |length: &Length| is_auto(length) || length.of(Some(0.0)) == Some(0.0);
        let is_low = is_flat(&look.height[0]) && is_flat(&look.height[1]) && Edges::new(look, width).down() == 0;
        if !is_low || shape.mark.is_some() || is_apart(look) || look.clear != Side::None {
            return false;
        }
        match &shape.content {
            Content::Line(bits) => bits.iter().all(|bit| match bit {
                Bit::Box(shape) => shape.look.is_away() || shape.look.float != Side::None,
                bit => boxes::is_blank(bit),
            }),
            Content::Blocks(kids) => kids.iter().all(|kid| self.is_nothing(kid, width)),
            _ => false,
        }
    }

    /// O mínimo e o máximo que uma caixa precisa de largura, com as bordas mas sem as margens.
    fn sizes(&self, shape: &Shape) -> (i32, i32) {
        if let Some(known) = shape.sizes.get() {
            return known;
        }
        if !self.can_go_on() {
            return (0, 0);
        }
        let look = &shape.look;
        let edges = Edges::new(look, 0);
        let across = edges.across();
        let fixed = |length: &Length| if length.is_part() { None } else { whole_size(look, length, None, across) };
        let (mut least, mut most) = match &shape.content {
            Content::Picture(_) | Content::Field(_) => {
                let (w, _) = self.replaced(shape, &Room { width: FAR, ..Room::default() }, &edges);
                (if look.width[0].is_part() || look.width[2].is_part() { across } else { w }, w)
            }
            _ => match fixed(&look.width[0]) {
                Some(w) => (w, w),
                None => {
                    let (least, most) = match &shape.content {
                        Content::Line(bits) => self.line_sizes(bits),
                        Content::Blocks(kids) => self.block_sizes(look, kids),
                        _ => (0, 0),
                    };
                    (least + across, most + across)
                }
            },
        };
        if let Some(limit) = fixed(&look.width[2]) {
            (least, most) = (least.min(limit), most.min(limit));
        }
        if let Some(limit) = fixed(&look.width[1]) {
            (least, most) = (least.max(limit), most.max(limit));
        }
        shape.sizes.set(Some((least, most.max(least))));
        (least, most.max(least))
    }

    /// O mínimo de que precisa o que está dentro, diga a caixa o que disser da largura dela.
    fn least_inside(&self, shape: &Shape, edges: &Edges) -> i32 {
        match &shape.content {
            _ if is_auto(&shape.look.width[0]) => self.sizes(shape).0,
            Content::Line(bits) => self.line_sizes(bits).0 + edges.across(),
            Content::Blocks(kids) => self.block_sizes(&shape.look, kids).0 + edges.across(),
            _ => self.sizes(shape).0,
        }
    }

    /// O mesmo, com as margens.
    fn outer_sizes(&self, shape: &Shape) -> (i32, i32) {
        let (least, most) = self.sizes(shape);
        let margin = margins(&shape.look, 0);
        (least + margin[1] + margin[3], most + margin[1] + margin[3])
    }

    fn block_sizes(&self, look: &Look, kids: &[Shape]) -> (i32, i32) {
        let all = kids.iter().filter(|kid| !kid.look.is_away());
        let gap = measure(&look.gap[1], Some(0)).unwrap_or(0);
        let most = |a: (i32, i32), b: (i32, i32)| (a.0.max(b.0), a.1.max(b.1));
        match look.display {
            Display::Flex | Display::InlineFlex | Display::Row if !look.is_column => {
                let count = all.clone().count() as i32;
                let sum = all.map(|kid| self.outer_sizes(kid)).fold((0, 0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1, sum.2.max(one.0)));
                let gaps = gap * (count - 1).max(0);
                (if look.wraps_items { sum.2 } else { sum.0 + gaps }, sum.1 + gaps)
            }
            Display::Grid | Display::InlineGrid => {
                let placed = self.place_grid(look, kids, None);
                let mut columns = alloc::vec![(0, 0); placed.columns];
                for cell in &placed.cells {
                    let one = self.outer_sizes(&kids[cell.kid]);
                    let count = cell.span.1 as i32;
                    for column in &mut columns[cell.at.1..cell.at.1 + cell.span.1] {
                        *column = most(*column, (one.0 / count, one.1 / count));
                    }
                }
                let gaps = gap * (columns.len() as i32 - 1).max(0);
                let fixed = |at: usize| match placed.tracks.get(at) {
                    Some(Track::Fixed(length)) => measure(length, None),
                    _ => None,
                };
                let sum = columns.iter().enumerate().fold((0, 0), |sum, (at, one)| (sum.0 + fixed(at).unwrap_or(one.0), sum.1 + fixed(at).unwrap_or(one.1)));
                (sum.0 + gaps, sum.1 + gaps)
            }
            Display::Table | Display::InlineTable => {
                let table = Table::gather(self, look, kids);
                let columns = table.sizes(self);
                let gaps = table.gap(look).0 * (columns.len() as i32 + 1);
                let caption = table.captions.iter().map(|kid| self.outer_sizes(kid).0).max().unwrap_or(0);
                let sum = columns.iter().fold((0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1));
                ((sum.0 + gaps).max(caption), (sum.1 + gaps).max(caption))
            }
            _ => all.map(|kid| self.outer_sizes(kid)).fold((0, 0), most),
        }
    }

    fn line_sizes(&self, bits: &[Bit]) -> (i32, i32) {
        // A palavra que se está a medir, a linha, e o que está encostado aos lados.
        let (mut least, mut most, mut word, mut line, mut aside) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0);
        let mut space = 0.0;
        macro_rules! end_word {
            () => {
                least = least.max(word);
                word = 0.0;
            };
        }
        for bit in bits {
            match bit {
                Bit::Text { text, look, .. } => {
                    let letters = &look.letters;
                    let step = letters.width(" ");
                    let text = cased(text, letters.case);
                    for (number, row) in text.split(|letter| letters.keeps_lines && letter == '\n').enumerate() {
                        if number > 0 {
                            end_word!();
                            (most, line, space) = (most.max(line), 0.0, 0.0);
                        }
                        if letters.keeps_spaces {
                            let row = row.replace('\t', "    ");
                            let w = letters.width(&row);
                            line += w;
                            word += if letters.wraps { row.split(' ').map(|word| letters.width(word)).fold(0.0, f32::max) } else { w };
                            continue;
                        }
                        if row.starts_with(is_space) && line > 0.0 {
                            space = step;
                        }
                        for one in row.split(is_space).filter(|word| !word.is_empty()) {
                            if space > 0.0 && letters.wraps {
                                end_word!();
                            }
                            let w = letters.width(one);
                            line += space + w;
                            word += if letters.wraps { w } else { space + w };
                            space = step;
                        }
                        if !row.ends_with(is_space) && !row.is_empty() {
                            space = 0.0;
                        }
                    }
                }
                Bit::Open { look, .. } | Bit::Close { look } => {
                    let side = if matches!(bit, Bit::Open { .. }) { 3 } else { 1 };
                    let extra = dots(look.margin[side].or_zero(0.0) + look.padding[side].or_zero(0.0) + look.edge(side));
                    line += extra as f32;
                    word += extra as f32;
                }
                Bit::Box(shape) if shape.look.is_away() => {}
                Bit::Box(shape) => {
                    let (small, large) = self.outer_sizes(shape);
                    if shape.look.float != Side::None {
                        least = least.max(small as f32);
                        aside += large;
                        continue;
                    }
                    end_word!();
                    least = least.max(small as f32);
                    line += space + large as f32;
                    space = 0.0;
                }
                Bit::Break { .. } => {
                    end_word!();
                    (most, line, space) = (most.max(line), 0.0, 0.0);
                }
                Bit::Chance => {
                    end_word!();
                }
            }
        }
        (dots(least.max(word)), dots(most.max(line)) + aside)
    }

    /// Uma caixa que tem de ficar com esta altura.
    fn stretch<'b>(&self, kid: &'b Shape, mut one: Fragment<'b>, h: i32, room: &Room) -> Fragment<'b> {
        if one.h == h {
            return one;
        }
        // As que deslizam só com a altura certa é que sabem o que não cabe.
        let is_deep = !matches!(kid.look.display, Display::Block | Display::Alone | Display::Item | Display::Cell) || one.had_away || has_part_height(kid) || kid.look.overflow != (Overflow::Visible, Overflow::Visible);
        if is_deep && self.can_repeat() {
            return self.block(kid, &Room { own_width: Some(one.w), own_height: Some(h), height: Some(h), ..*room }, None);
        }
        let own = one.own;
        one.items[..own].iter_mut().for_each(|item| item.h = h);
        one.h = h;
        one
    }

    fn flex_row<'b>(&self, look: &Look, kids: &'b [Shape], width: i32, height: Option<i32>, least: i32) -> Fragment<'b> {
        let mut out = Fragment::default();
        let mut all: Vec<Piece<'b>> = Vec::new();
        for kid in sorted(kids) {
            let own = &kid.look;
            if own.is_away() {
                self.leave(&mut out, kid, (0, 0), self.all_seen());
                continue;
            }
            let margin = margins(own, width);
            let edges = Edges::new(own, width);
            let across = edges.across();
            let is_replaced = matches!(kid.content, Content::Picture(_) | Content::Field(_));
            let asked = whole_size(own, &own.width[0], Some(width), across);
            let natural = || if is_replaced { self.replaced(kid, &Room { width, height, shrinks: true, ..Room::default() }, &edges).0 } else { self.sizes(kid).1 };
            let base = whole_size(own, &own.basis, Some(width), across).or(asked).unwrap_or_else(natural);
            let content = if own.overflow.0 == Overflow::Visible { self.least_inside(kid, &edges).min(asked.unwrap_or(i32::MAX)) } else { across };
            let least = whole_size(own, &own.width[1], Some(width), across).unwrap_or(content);
            let most = whole_size(own, &own.width[2], Some(width), across).unwrap_or(i32::MAX);
            let size = base.min(most).max(least);
            all.push(Piece { kid, margin, base, least: least.min(most.max(least)), most: most.max(least), size });
        }
        let gap = measure(&look.gap[1], Some(width)).unwrap_or(0);
        let row_gap = measure(&look.gap[0], Some(height.unwrap_or(0))).unwrap_or(0);
        // As filas: quando não cabem numa, começa outra.
        let mut rows: Vec<Vec<Piece<'b>>> = Vec::new();
        let mut used = 0;
        for piece in all {
            let w = piece.size + piece.margin[1] + piece.margin[3];
            match rows.last_mut() {
                Some(row) if !look.wraps_items || used + gap + w <= width => {
                    used += gap + w;
                    row.push(piece);
                }
                _ => {
                    used = w;
                    rows.push(Vec::from([piece]));
                }
            }
        }
        let is_single = rows.len() == 1;
        let mut done: Vec<(Vec<(Piece<'b>, Fragment<'b>)>, i32, i32)> = Vec::new();
        for mut row in rows {
            let gaps = gap * (row.len() as i32 - 1);
            flex_lengths(&mut row, width - gaps, |piece| piece.margin[1] + piece.margin[3], |piece| (piece.kid.look.grow, piece.kid.look.shrink));
            let laid: Vec<(Piece<'b>, Fragment<'b>)> = row
                .into_iter()
                .map(|piece| {
                    let room = Room { width, height, own_width: Some(piece.size), ..Room::default() };
                    let one = self.block(piece.kid, &room, None);
                    (piece, one)
                })
                .collect();
            // As que assentam pelas letras alinham a primeira linha.
            let line = |piece: &Piece<'_>, one: &Fragment<'_>| piece.margin[0] + one.first.unwrap_or(one.h);
            let lowest = laid.iter().filter(|(piece, _)| self.align_of(look, piece.kid) == Align::Baseline).map(|(piece, one)| line(piece, one)).max().unwrap_or(0);
            let tall = laid
                .iter()
                .map(|(piece, one)| {
                    let extra = if self.align_of(look, piece.kid) == Align::Baseline { lowest - line(piece, one) } else { 0 };
                    one.h + piece.margin[0] + piece.margin[2] + extra
                })
                .max()
                .unwrap_or(0);
            done.push((laid, tall, lowest));
        }
        let total: i32 = done.iter().map(|row| row.1).sum::<i32>() + row_gap * (done.len() as i32 - 1).max(0);
        let whole = height.unwrap_or(total.max(least));
        let (mut y, mut between, mut extra) = (0, 0, 0);
        if is_single && !look.wraps_items {
            done[0].1 = whole;
        } else if whole > total {
            match look.spread {
                Align::Normal | Align::Stretch => extra = (whole - total) / (done.len() as i32).max(1),
                align => (y, between) = share_out(align, whole - total, done.len()),
            }
        }
        for (row, tall, lowest) in done {
            let tall = tall + extra;
            let used: i32 = row.iter().map(|(piece, _)| piece.size + piece.margin[1] + piece.margin[3]).sum::<i32>() + gap * (row.len() as i32 - 1);
            let mut free = width - used;
            let autos = row.iter().map(|(piece, _)| [1, 3].iter().filter(|side| is_auto(&piece.kid.look.margin[**side])).count() as i32).sum::<i32>();
            let auto = if autos > 0 && free > 0 { free / autos } else { 0 };
            if autos > 0 {
                free = free.min(0);
            }
            let justify = match (look.justify, look.is_reversed) {
                (Align::Normal | Align::Start | Align::Stretch, true) => Align::End,
                (Align::End, true) => Align::Start,
                (justify, _) => justify,
            };
            let (mut x, step) = share_out(justify, free, row.len());
            let row: Vec<_> = if look.is_reversed { row.into_iter().rev().collect() } else { row };
            for (piece, one) in row {
                let own = &piece.kid.look;
                let align = self.align_of(look, piece.kid);
                let (above, below) = (is_auto(&own.margin[0]), is_auto(&own.margin[2]));
                let room = tall - piece.margin[0] - piece.margin[2];
                let line = piece.margin[0] + one.first.unwrap_or(one.h);
                let can_stretch = matches!(align, Align::Normal | Align::Stretch) && is_auto(&own.height[0]) && !above && !below && !matches!(piece.kid.content, Content::Picture(_));
                let one = if can_stretch {
                    let edges = Edges::new(own, width);
                    let h = hold(room, own, &own.height, height, edges.down());
                    self.stretch(piece.kid, one, h, &Room { width, height, ..Room::default() })
                } else {
                    one
                };
                let at = match align {
                    _ if above && below => (room - one.h).max(0) / 2,
                    _ if above => (room - one.h).max(0),
                    _ if below => 0,
                    Align::Center => (room - one.h) / 2,
                    Align::End => room - one.h,
                    Align::Baseline => lowest - line,
                    _ => 0,
                };
                x += piece.margin[3] + if is_auto(&own.margin[3]) { auto } else { 0 };
                let place = y + at + piece.margin[0];
                // O que não tem letras assenta pelo fundo.
                out.first = out.first.or(Some(place + one.first.unwrap_or(one.h)));
                out.last = out.last.or(one.last.map(|line| line + place));
                out.take(one, x, place);
                x += piece.size + piece.margin[1] + gap + step + if is_auto(&own.margin[1]) { auto } else { 0 };
            }
            y += tall + row_gap + between;
        }
        out.h = whole;
        out
    }

    fn align_of(&self, holder: &Look, kid: &Shape) -> Align {
        if kid.look.own == Align::Normal { holder.items } else { kid.look.own }
    }

    fn flex_column<'b>(&self, look: &Look, kids: &'b [Shape], width: i32, height: Option<i32>, least: i32) -> Fragment<'b> {
        let mut out = Fragment::default();
        let gap = measure(&look.gap[0], Some(height.unwrap_or(0))).unwrap_or(0);
        let mut all: Vec<(&'b Shape, [i32; 4], Fragment<'b>, Room)> = Vec::new();
        for kid in sorted(kids) {
            let own = &kid.look;
            if own.is_away() {
                self.leave(&mut out, kid, (0, 0), self.all_seen());
                continue;
            }
            let margin = margins(own, width);
            let edges = Edges::new(own, width);
            let align = self.align_of(look, kid);
            let is_wide = matches!(align, Align::Normal | Align::Stretch) && is_auto(&own.width[0]) && !is_auto(&own.margin[1]) && !is_auto(&own.margin[3]);
            let mut room = Room { width, height, shrinks: !is_wide, ..Room::default() };
            if is_wide && !matches!(kid.content, Content::Picture(_)) {
                room.own_width = Some(hold(width - margin[1] - margin[3], own, &own.width, Some(width), edges.across()));
            }
            // Com a altura sabida, partir de nada (`flex: 1`) também é partir de algum lado.
            if let Some(basis) = whole_size(own, &own.basis, height, edges.down()).filter(|basis| *basis > 0 || height.is_some()) {
                let one = self.block(kid, &room, None);
                let h = hold(basis.max(if own.overflow.1 == Overflow::Visible { one.h } else { 0 }), own, &own.height, height, edges.down());
                let one = self.stretch(kid, one, h, &room);
                all.push((kid, margin, one, room));
                continue;
            }
            all.push((kid, margin, self.block(kid, &room, None), room));
        }
        let count = all.len();
        let used: i32 = all.iter().map(|(_, margin, one, _)| one.h + margin[0] + margin[2]).sum::<i32>() + gap * (count as i32 - 1).max(0);
        let whole = height.unwrap_or(used.max(least));
        let mut free = whole - used;
        let grows: f32 = all.iter().map(|(kid, ..)| kid.look.grow).sum();
        if free > 0 && grows > 0.0 {
            let total = free as f32 * grows.min(1.0);
            let (mut given, mut part) = (0, 0.0);
            let mut grown = Vec::with_capacity(count);
            for (kid, margin, one, room) in all {
                part += kid.look.grow;
                let upto = dots(total * part / grows);
                let h = one.h + upto - given;
                given = upto;
                let edges = Edges::new(&kid.look, width);
                let h = hold(h, &kid.look, &kid.look.height, height, edges.down());
                grown.push((kid, margin, self.stretch(kid, one, h, &room), room));
            }
            all = grown;
            free -= given;
        }
        // Se não cabem, encolhem as que deslizam: são as que podem ficar menores do que têm.
        let shrinks = |kid: &Shape| if kid.look.overflow.1 == Overflow::Visible { 0.0 } else { kid.look.shrink };
        let weight: f32 = all.iter().map(|(kid, _, one, _)| shrinks(kid) * one.h as f32).sum();
        if free < 0 && height.is_some() && weight > 0.0 {
            let lack = -free as f32;
            let mut shrunk = Vec::with_capacity(count);
            for (kid, margin, one, room) in all {
                let down = Edges::new(&kid.look, width).down();
                let less = dots(lack * shrinks(kid) * one.h as f32 / weight);
                let h = hold(one.h - less, &kid.look, &kid.look.height, height, down).max(down);
                free += one.h - h;
                shrunk.push((kid, margin, self.stretch(kid, one, h, &room), room));
            }
            all = shrunk;
        }
        let autos = all.iter().map(|(kid, ..)| [0, 2].iter().filter(|side| is_auto(&kid.look.margin[**side])).count() as i32).sum::<i32>();
        let auto = if autos > 0 && free > 0 { free / autos } else { 0 };
        let justify = match (look.justify, look.is_reversed) {
            (Align::Normal | Align::Start, true) => Align::End,
            (Align::End, true) => Align::Start,
            (justify, _) => justify,
        };
        let (mut y, step) = share_out(justify, if autos > 0 { free.min(0) } else { free }, count);
        // Mais do que cabe cresce para baixo, nunca para cima.
        y = y.max(0);
        if look.is_reversed {
            all.reverse();
        }
        for (kid, margin, one, _) in all {
            let own = &kid.look;
            let room = width - one.w - margin[1] - margin[3];
            let x = match (is_auto(&own.margin[3]), is_auto(&own.margin[1])) {
                (true, true) => (room / 2).max(0),
                (true, false) => room.max(0),
                (false, true) => 0,
                _ => match self.align_of(look, kid) {
                    Align::Center => room / 2,
                    Align::End => room,
                    _ => 0,
                },
            };
            y += margin[0] + if is_auto(&own.margin[0]) { auto } else { 0 };
            out.first = out.first.or(Some(y + one.first.unwrap_or(one.h)));
            out.last = one.last.map(|line| line + y).or(out.last);
            let h = one.h;
            out.take(one, x + margin[3], y);
            y += h + margin[2] + gap + step + if is_auto(&own.margin[2]) { auto } else { 0 };
        }
        out.h = whole;
        out
    }

    /// Dá uma casa a cada caixa de uma grelha.
    fn place_grid(&self, look: &Look, kids: &[Shape], width: Option<i32>) -> Placed {
        let gap = measure(&look.gap[1], Some(width.unwrap_or(0))).unwrap_or(0);
        let mut tracks: Vec<Track> = Vec::new();
        let mut closes = false;
        for track in look.columns.iter() {
            let Track::Repeat(is_closing, inside) = track else {
                tracks.push(track.clone());
                continue;
            };
            // Quantas vezes cabe.
            let one: i32 = inside
                .iter()
                .map(|track| match track {
                    Track::Fixed(length) | Track::Between(length, _) | Track::Least(length, _) => measure(length, width).unwrap_or(0),
                    _ => 0,
                })
                .map(|w| w.max(1) + gap)
                .sum();
            let count = width.map_or(1, |width| ((width + gap) / one.max(1)).clamp(1, 100));
            (0..count).for_each(|_| tracks.extend(inside.iter().cloned()));
            closes |= is_closing;
        }
        let mut columns = tracks.len().max(look.areas.iter().map(Vec::len).max().unwrap_or(0)).max(1);
        let area = |name: &str, is_column: bool, is_end: bool| -> Option<i32> {
            let (name, is_end) = match name.strip_suffix("-start").or(name.strip_suffix("-end")) {
                Some(short) => (short, name.ends_with("-end")),
                None => (name, is_end),
            };
            let cells = look.areas.iter().enumerate().flat_map(|(row, cells)| cells.iter().enumerate().map(move |(column, cell)| (row, column, cell)));
            let places = cells.filter(|(.., cell)| &cell[..] == name).map(|(row, column, _)| if is_column { column } else { row } as i32);
            if is_end { places.max().map(|last| last + 1) } else { places.min() }
        };
        // Onde começa e quantas casas leva, num dos sentidos.
        let solve = |start: &Line, end: &Line, is_column: bool, count: i32| -> (Option<i32>, i32) {
            let at = |line: &Line, is_end: bool| match line {
                Line::At(number) if *number > 0 => Some(number - 1),
                Line::At(number) if *number < 0 => Some((count + 1 + number).max(0)),
                Line::Name(name) => area(name, is_column, is_end),
                _ => None,
            };
            let span = |line: &Line| if let Line::Span(count) = line { Some((*count).min(100)) } else { None };
            match (at(start, false), at(end, true)) {
                (Some(from), Some(to)) if to > from => (Some(from), to - from),
                (Some(from), Some(to)) if to < from => (Some(to), from - to),
                (Some(from), _) => (Some(from), span(end).unwrap_or(1)),
                (None, Some(to)) => {
                    let count = span(start).unwrap_or(1);
                    (Some((to - count).max(0)), count)
                }
                _ => (None, span(start).or(span(end)).unwrap_or(1)),
            }
        };
        let rows = (look.rows.len().max(look.areas.len())) as i32;
        let mut order: Vec<usize> = (0..kids.len()).filter(|at| !kids[*at].look.is_away()).collect();
        order.sort_by_key(|at| kids[*at].look.order);
        let wanted: Vec<(usize, (Option<i32>, i32), (Option<i32>, i32))> = order
            .into_iter()
            .map(|kid| {
                let place = &kids[kid].look.place;
                (kid, solve(&place[0], &place[2], false, rows), solve(&place[1], &place[3], true, columns as i32))
            })
            .collect();
        if look.fills_columns && look.columns.is_empty() {
            columns = columns.max(if look.rows.is_empty() { wanted.len() } else { wanted.len().div_ceil(look.rows.len()) });
        }
        for (_, _, (at, count)) in &wanted {
            columns = columns.max((at.unwrap_or(0) + count).clamp(1, 200) as usize);
        }
        let mut taken: Vec<Vec<bool>> = Vec::new();
        let mut cells: Vec<Cell2> = Vec::new();
        let is_free = |taken: &Vec<Vec<bool>>, row: usize, column: usize, down: usize, across: usize| {
            column + across <= columns && (row..row + down).all(|row| (column..column + across).all(|column| !taken.get(row).is_some_and(|cells| cells[column])))
        };
        let mut put = |taken: &mut Vec<Vec<bool>>, kid: usize, row: usize, column: usize, down: usize, across: usize| {
            while taken.len() < row + down {
                taken.push(alloc::vec![false; columns]);
            }
            taken[row..row + down].iter_mut().for_each(|cells| cells[column..column + across].fill(true));
            cells.push(Cell2 { kid, at: (row, column), span: (down, across) });
        };
        let limit = |value: i32| value.clamp(0, 1000) as usize;
        for (kid, row, column) in &wanted {
            if let (Some(row_at), Some(column_at)) = (row.0, column.0) {
                put(&mut taken, *kid, limit(row_at), limit(column_at).min(columns - 1), limit(row.1), limit(column.1).min(columns - limit(column_at).min(columns - 1)));
            }
        }
        let mut cursor = (0, 0);
        for (kid, row, column) in &wanted {
            let (down, across) = (limit(row.1).max(1), limit(column.1).clamp(1, columns));
            match (row.0, column.0) {
                (Some(_), Some(_)) => {}
                (Some(at), None) => {
                    let at = limit(at);
                    let column = (0..columns).find(|column| is_free(&taken, at, *column, down, across)).unwrap_or(0);
                    put(&mut taken, *kid, at, column, down, across);
                }
                (None, Some(at)) => {
                    let at = limit(at).min(columns - across);
                    let row = (cursor.0..).find(|row| is_free(&taken, *row, at, down, across)).unwrap_or(0);
                    put(&mut taken, *kid, row, at, down, across);
                }
                (None, None) if look.fills_columns => {
                    let count = look.rows.len().max(1);
                    let found = (0..columns).flat_map(|column| (0..count).map(move |row| (row, column))).find(|(row, column)| is_free(&taken, *row, *column, down, across));
                    let (row, column) = found.unwrap_or((taken.len(), 0));
                    put(&mut taken, *kid, row, column, down, across);
                }
                (None, None) => {
                    let (mut row, mut column) = cursor;
                    while !is_free(&taken, row, column, down, across) {
                        column += 1;
                        if column + across > columns {
                            (row, column) = (row + 1, 0);
                        }
                    }
                    put(&mut taken, *kid, row, column, down, across);
                    cursor = (row, column);
                }
            }
        }
        if closes {
            // As colunas que ficaram vazias fecham, e as outras repartem o espaço.
            let used = cells.iter().map(|cell| cell.at.1 + cell.span.1).max().unwrap_or(1);
            tracks.truncate(used);
            columns = columns.min(used);
        }
        cells.sort_by_key(|cell| cell.kid);
        Placed { cells, columns, rows: taken.len(), tracks }
    }

    fn grid<'b>(&self, look: &Look, kids: &'b [Shape], width: i32, height: Option<i32>, least: i32) -> Fragment<'b> {
        let mut out = Fragment::default();
        kids.iter().filter(|kid| kid.look.is_away()).for_each(|kid| self.leave(&mut out, kid, (0, 0), self.all_seen()));
        let placed = self.place_grid(look, kids, Some(width));
        let gap = measure(&look.gap[1], Some(width)).unwrap_or(0);
        let row_gap = measure(&look.gap[0], Some(height.unwrap_or(0))).unwrap_or(0);
        let other = look.other_columns.clone().unwrap_or(Track::Fixed(Length::Auto));
        let tracks: Vec<Track> = (0..placed.columns).map(|at| placed.tracks.get(at).unwrap_or(&other).clone()).collect();
        let mut needs = alloc::vec![(0, 0); placed.columns];
        for cell in placed.cells.iter().filter(|cell| cell.span.1 == 1) {
            let one = self.outer_sizes(&kids[cell.kid]);
            let need = &mut needs[cell.at.1];
            *need = (need.0.max(one.0), need.1.max(one.1));
        }
        let widths = track_sizes(&tracks, &needs, Some(width - gap * (placed.columns as i32 - 1)), matches!(look.justify, Align::Normal | Align::Stretch));
        let used = widths.iter().sum::<i32>() + gap * (placed.columns as i32 - 1);
        let (start, extra) = share_out(look.justify, width - used, placed.columns);
        let mut lefts = Vec::with_capacity(widths.len());
        let mut x = start;
        for w in &widths {
            lefts.push(x);
            x += w + gap + extra;
        }
        // Primeiro cada uma com a altura que quer, para se saber quanto mede cada linha.
        let mut laid: Vec<(Fragment<'b>, i32, [i32; 4], Align, Align, Room)> = Vec::new();
        let mut needs = alloc::vec![(0, 0); placed.rows];
        for cell in &placed.cells {
            let kid = &kids[cell.kid];
            let own = &kid.look;
            let last = cell.at.1 + cell.span.1 - 1;
            let w = lefts[last] + widths[last] - lefts[cell.at.1];
            let margin = margins(own, w);
            let across = if own.justify_own == Align::Normal { look.justify_items } else { own.justify_own };
            let down = self.align_of(look, kid);
            let is_wide = matches!(across, Align::Normal | Align::Stretch) && is_auto(&own.width[0]) && !is_auto(&own.margin[1]) && !is_auto(&own.margin[3]);
            let mut room = Room { width: w, shrinks: !is_wide, ..Room::default() };
            if is_wide && !matches!(kid.content, Content::Picture(_)) {
                room.own_width = Some(hold(w - margin[1] - margin[3], own, &own.width, Some(w), Edges::new(own, w).across()));
            }
            let one = self.block(kid, &room, None);
            if cell.span.0 == 1 {
                let h = one.h + margin[0] + margin[2];
                let need = &mut needs[cell.at.0];
                *need = (need.0.max(h), need.1.max(h));
            }
            laid.push((one, w, margin, across, down, room));
        }
        let other = look.other_rows.clone().unwrap_or(Track::Fixed(Length::Auto));
        let tracks: Vec<Track> = (0..placed.rows).map(|at| look.rows.get(at).unwrap_or(&other).clone()).collect();
        let gaps = row_gap * (placed.rows as i32 - 1).max(0);
        let mut heights = track_sizes(&tracks, &needs, height.map(|height| height - gaps), matches!(look.spread, Align::Normal | Align::Stretch));
        // As que ocupam várias linhas aumentam a última, se não couberem.
        for (cell, (one, _, margin, ..)) in placed.cells.iter().zip(&laid).filter(|(cell, _)| cell.span.0 > 1) {
            let rows = &mut heights[cell.at.0..cell.at.0 + cell.span.0];
            let missing = one.h + margin[0] + margin[2] - rows.iter().sum::<i32>() - row_gap * (cell.span.0 as i32 - 1);
            if missing > 0 {
                let share = missing / rows.len() as i32;
                let last = rows.len() - 1;
                rows.iter_mut().for_each(|row| *row += share);
                rows[last] += missing - share * rows.len() as i32;
            }
        }
        let total = heights.iter().sum::<i32>() + gaps;
        let whole = height.unwrap_or(total.max(least));
        let (mut y, mut between) = (0, 0);
        if height.is_none() && whole > total && matches!(look.spread, Align::Normal | Align::Stretch) {
            let share = (whole - total) / (heights.len() as i32).max(1);
            heights.iter_mut().for_each(|row| *row += share);
        } else {
            (y, between) = share_out(look.spread, whole - total, heights.len());
        }
        let mut tops = Vec::with_capacity(heights.len());
        for h in &heights {
            tops.push(y);
            y += h + row_gap + between;
        }
        for (cell, (one, w, margin, across, down, room)) in placed.cells.iter().zip(laid) {
            let kid = &kids[cell.kid];
            let own = &kid.look;
            let last = cell.at.0 + cell.span.0 - 1;
            let h = tops[last] + heights[last] - tops[cell.at.0];
            let space = h - margin[0] - margin[2];
            let is_tall = matches!(down, Align::Normal | Align::Stretch) && is_auto(&own.height[0]) && !is_auto(&own.margin[0]) && !is_auto(&own.margin[2]) && !matches!(kid.content, Content::Picture(_));
            let one = if is_tall {
                let wanted = hold(space, own, &own.height, Some(h), Edges::new(own, w).down());
                self.stretch(kid, one, wanted, &Room { height: Some(h), ..room })
            } else if own.height[0].is_part() && self.can_repeat() {
                self.block(kid, &Room { height: Some(h), ..room }, None)
            } else {
                one
            };
            let place = |align: Align, free: i32, before: bool, after: bool| match align {
                _ if before && after => (free / 2).max(0),
                _ if before => free.max(0),
                Align::Center => free / 2,
                Align::End => free,
                _ => 0,
            };
            let x = lefts[cell.at.1] + margin[3] + place(across, w - margin[1] - margin[3] - one.w, is_auto(&own.margin[3]), is_auto(&own.margin[1]));
            let y = tops[cell.at.0] + margin[0] + place(down, space - one.h, is_auto(&own.margin[0]), is_auto(&own.margin[2]));
            out.first = out.first.or(Some(y + one.first.unwrap_or(one.h)));
            out.last = one.last.map(|line| line + y).or(out.last);
            out.take(one, x, y);
        }
        out.h = whole;
        out
    }

    fn table<'b>(&self, look: &Look, kids: &'b [Shape], width: i32) -> Fragment<'b> {
        let mut out = Fragment::default();
        let table = Table::gather(self, look, kids);
        let mut y = 0;
        for caption in &table.captions {
            let one = self.block(caption, &Room { width, ..Room::default() }, None);
            let margin = margins(&caption.look, width);
            let h = one.h;
            out.take(one, margin[3], y + margin[0]);
            y += margin[0] + h + margin[2];
        }
        let columns = table.columns;
        if columns == 0 {
            out.h = y;
            return out;
        }
        let (gap, row_gap) = table.gap(look);
        let widths = table.widths(self, width - gap * (columns as i32 + 1));
        let mut lefts = Vec::with_capacity(columns);
        let mut x = gap;
        for w in &widths {
            lefts.push(x);
            x += w + gap;
        }
        let width_of = |from: usize, count: usize| {
            let last = (from + count).min(columns) - 1;
            lefts[last] + widths[last] - lefts[from]
        };
        // As alturas das linhas, e o que está em cada uma.
        let mut heights = alloc::vec![0; table.rows.len()];
        let mut laid = Vec::with_capacity(table.cells.len());
        for cell in &table.cells {
            let w = width_of(cell.column, cell.across);
            let room = Room { width: w, own_width: Some(w), border: cell.border, ..Room::default() };
            let one = self.block(cell.shape, &room, None);
            if cell.down == 1 {
                let asked = whole_size(&cell.shape.look, &cell.shape.look.height[0], None, 0).unwrap_or(0);
                heights[cell.row] = one.h.max(asked).max(heights[cell.row]);
            }
            laid.push(one);
        }
        for (row, height) in table.rows.iter().zip(&mut heights) {
            let asked = row.and_then(|row| measure(&row.look.height[0], None)).unwrap_or(0);
            *height = asked.max(*height);
        }
        for (cell, one) in table.cells.iter().zip(&laid).filter(|(cell, _)| cell.down > 1) {
            let last = (cell.row + cell.down).min(heights.len());
            let missing = one.h - heights[cell.row..last].iter().sum::<i32>() - row_gap * (last - cell.row - 1) as i32;
            heights[last - 1] += missing.max(0);
        }
        let mut tops = Vec::with_capacity(heights.len());
        y += row_gap;
        for h in &heights {
            tops.push(y);
            y += h + row_gap;
        }
        let whole = x;
        for (group, from, to) in table.groups.iter().filter(|(_, from, to)| from < to) {
            let area = Area { x: gap, y: tops[*from], w: whole - 2 * gap, h: tops[to - 1] + heights[to - 1] - tops[*from] };
            out.items.push(self.item(area, None, group.node, Kind::Anchor));
            if let Some(panel) = self.panel(&group.look, &Edges { border: [0; 4], ..Edges::new(&group.look, width) }, (area.w, area.h)) {
                out.items.push(self.item(area, None, group.node, panel));
            }
        }
        for (at, row) in table.rows.iter().enumerate() {
            let Some(row) = row else { continue };
            let area = Area { x: gap, y: tops[at], w: whole - 2 * gap, h: heights[at] };
            if !row.is_loose {
                out.items.push(self.item(area, None, row.node, Kind::Anchor));
            }
            if let Some(panel) = self.panel(&row.look, &Edges { border: [0; 4], ..Edges::new(&row.look, width) }, (area.w, area.h)) {
                out.items.push(self.item(area, None, row.node, panel));
            }
        }
        for (cell, one) in table.cells.iter().zip(laid) {
            let last = (cell.row + cell.down).min(heights.len()) - 1;
            let h = tops[last] + heights[last] - tops[cell.row];
            let natural = one.h;
            let mut one = one;
            let own = one.own;
            let free = h - natural;
            // O fundo ocupa a casa toda; o que está dentro encosta-se onde a página quer.
            let shift = match cell.shape.look.vertical {
                Level::Middle => free / 2,
                Level::Bottom => free,
                _ => 0,
            };
            for item in &mut one.items[own..] {
                item.y += shift;
                if let Some(clip) = &mut item.clip {
                    clip.y += shift;
                }
            }
            one.items[..own].iter_mut().for_each(|item| item.h = h);
            let (x, y) = (lefts[cell.column], tops[cell.row]);
            if let Some(item) = one.items.iter_mut().find(|item| !matches!(item.kind, Kind::Anchor | Kind::Gap(_) | Kind::Bend(_) | Kind::Round(_) | Kind::Fill(_) | Kind::Panel(_))).filter(|_| cell.column > 0) {
                item.before = "\t";
            }
            out.first = out.first.or(one.first.map(|line| line + y + shift));
            out.last = one.last.map(|line| line + y + shift).or(out.last);
            out.take(one, x, y);
        }
        out.h = y;
        out
    }
}

impl Room {
    /// Quem já deu uma largura certa também não quer que a imagem encolha.
    fn shrinks_strictly(&self) -> bool {
        self.width >= FAR
    }
}

fn cased_label(document: &Document, shape: &Shape) -> String {
    cased(&page::drawn_label(document, shape.node), shape.look.letters.case).into_owned()
}

/// Se lá dentro há quem peça uma parte da altura.
fn has_part_height(shape: &Shape) -> bool {
    match &shape.content {
        Content::Blocks(kids) => kids.iter().any(|kid| kid.look.height[0].is_part()),
        Content::Line(bits) => bits.iter().any(|bit| matches!(bit, Bit::Box(shape) if shape.look.height[0].is_part())),
        _ => false,
    }
}

/// Este retângulo passa por um dos cantos.
fn touches(round: &Rounded, own: Area) -> bool {
    let shape = round.shape();
    if shape.is_square() {
        return false;
    }
    let ends = [(own.x, own.y), (own.x + own.w, own.y), (own.x + own.w, own.y + own.h), (own.x, own.y + own.h)];
    let seen = own.meet(round.area);
    seen.w > 0 && seen.h > 0 && (0..4).any(|corner| {
        let ([across, down], (x, y)) = (shape.corners[corner], ends[corner]);
        let deep_x = if matches!(corner, 1 | 2) { shape.right - x as f32 } else { x as f32 - shape.left };
        let deep_y = if corner >= 2 { shape.bottom - y as f32 } else { y as f32 - shape.top };
        if deep_x >= across || deep_y >= down {
            return false;
        }
        // Dentro do canto, só conta se passar para lá da curva.
        let (near_x, near_y) = ((across - deep_x) / across, (down - deep_y) / down);
        near_x * near_x + near_y * near_y > 0.9
    })
}

/// Esconde o que sai desta área.
fn cut(items: &mut Vec<Item>, own: usize, area: Area) {
    let mut at = 0;
    items.retain_mut(|item| {
        at += 1;
        // O que está numa caixa torta corta-se só depois de ela rodar.
        if at <= own || item.bend > 0 || item.scroll > 0 {
            return true;
        }
        let is_inside = !matches!(item.kind, Kind::Bend(_) | Kind::Round(_)) && item.x >= area.x && item.y >= area.y && item.x + item.w <= area.x + area.w && item.y + item.h <= area.y + area.h;
        if is_inside && item.clip.is_none() {
            return true;
        }
        if matches!(item.kind, Kind::Anchor | Kind::Gap(_)) {
            return true;
        }
        let is_mark = matches!(item.kind, Kind::Bend(_) | Kind::Round(_));
        let clip = item.clip.map_or(area, |clip| clip.meet(area));
        item.clip = Some(clip);
        let seen = clip.meet(Area { x: item.x, y: item.y, w: item.w, h: item.h.max(1) });
        is_mark || seen.w > 0 && seen.h > 0
    });
}

/// Pela ordem que a página quer.
fn sorted(kids: &[Shape]) -> Vec<&Shape> {
    let mut all: Vec<&Shape> = kids.iter().collect();
    if all.iter().any(|kid| kid.look.order != 0) {
        all.sort_by_key(|kid| kid.look.order);
    }
    all
}

/// Uma caixa numa fila: o tamanho que quer, os limites, e o que fica a ter.
struct Piece<'b> {
    kid: &'b Shape,
    margin: [i32; 4],
    base: i32,
    least: i32,
    most: i32,
    size: i32,
}

/// Reparte o que sobra, ou o que falta, por quem pode crescer ou encolher.
fn flex_lengths(row: &mut [Piece<'_>], room: i32, margin: impl Fn(&Piece<'_>) -> i32, factors: impl Fn(&Piece<'_>) -> (f32, f32)) {
    let outer: i32 = row.iter().map(|piece| piece.size + margin(piece)).sum();
    let grows = outer < room;
    let weight = |piece: &Piece<'_>| if grows { factors(piece).0 } else { factors(piece).1 * piece.base as f32 };
    let mut frozen: Vec<bool> = row.iter().map(|piece| weight(piece) <= 0.0 || if grows { piece.base > piece.size } else { piece.base < piece.size }).collect();
    for _ in 0..=row.len() {
        let all: f32 = row.iter().zip(&frozen).filter(|(_, frozen)| !**frozen).map(|(piece, _)| weight(piece)).sum();
        if all <= 0.0 {
            return;
        }
        let used: i32 = row.iter().zip(&frozen).map(|(piece, frozen)| margin(piece) + if *frozen { piece.size } else { piece.base }).sum();
        let mut free = (room - used) as f32;
        let factor_sum: f32 = row.iter().zip(&frozen).filter(|(_, frozen)| !**frozen).map(|(piece, _)| if grows { factors(piece).0 } else { factors(piece).1 }).sum();
        // Quem pede menos de um inteiro só leva essa parte.
        if factor_sum < 1.0 {
            free *= factor_sum;
        }
        let (mut part, mut given, mut is_held) = (0.0, 0, false);
        for (piece, frozen) in row.iter_mut().zip(&mut frozen) {
            if *frozen {
                continue;
            }
            part += weight(piece);
            let upto = dots(free * part / all);
            let wanted = piece.base + upto - given;
            given = upto;
            piece.size = wanted.min(piece.most).max(piece.least);
            if piece.size != wanted {
                (*frozen, is_held) = (true, true);
            }
        }
        if !is_held {
            return;
        }
    }
}

/// Uma caixa numa grelha: qual, onde (linha, coluna) e quantas casas ocupa.
struct Cell2 {
    kid: usize,
    at: (usize, usize),
    span: (usize, usize),
}

struct Placed {
    cells: Vec<Cell2>,
    columns: usize,
    rows: usize,
    tracks: Vec<Track>,
}

/// Quanto mede cada coluna (ou linha) de uma grelha. `needs` é o mínimo e o máximo do que lá
/// está dentro.
fn track_sizes(tracks: &[Track], needs: &[(i32, i32)], room: Option<i32>, fills: bool) -> Vec<i32> {
    let one = |length: &Length, need: (i32, i32), usual: i32| match length {
        Length::Least => need.0,
        Length::Most => need.1,
        length => measure(length, room).unwrap_or(usual),
    };
    // O tamanho de partida, até onde pode ir, e a parte do que sobrar.
    let mut all: Vec<(i32, i32, f32)> = tracks
        .iter()
        .zip(needs)
        .map(|(track, need)| match track {
            Track::Fixed(Length::Auto) => (need.0, need.1, 0.0),
            Track::Fixed(length) => {
                let size = one(length, *need, need.1);
                (size, size, 0.0)
            }
            Track::Between(least, most) => {
                let from = one(least, *need, need.0);
                (from, one(most, *need, need.1).max(from), 0.0)
            }
            Track::Least(least, share) => (one(least, *need, need.0), 0, *share),
            Track::Share(share) => (need.0, 0, *share),
            Track::Repeat(..) => (need.0, need.1, 0.0),
        })
        .collect();
    let shares: f32 = all.iter().map(|one| one.2).sum();
    let Some(room) = room else {
        // Sem um tamanho certo, cada parte vale o que a maior precisar.
        let part = all.iter().zip(needs).filter(|(one, _)| one.2 > 0.0).map(|(one, need)| need.1.max(one.0) as f32 / one.2.max(1.0)).fold(0.0, f32::max);
        return all.iter().map(|one| if one.2 > 0.0 { one.0.max(dots(part * one.2)) } else { one.1 }).collect();
    };
    // Primeiro crescem até ao que querem.
    for _ in 0..all.len() + 1 {
        let free = room - all.iter().map(|one| one.0).sum::<i32>();
        let hungry = all.iter().filter(|one| one.2 == 0.0 && one.0 < one.1).count() as i32;
        if free <= 0 || hungry == 0 {
            break;
        }
        let share = (free / hungry).max(1);
        let mut left = free;
        for one in all.iter_mut().filter(|one| one.2 == 0.0 && one.0 < one.1) {
            let more = share.min(one.1 - one.0).min(left);
            one.0 += more;
            left -= more;
        }
    }
    if shares > 0.0 {
        // Quem precisa de mais do que a sua parte sai das contas.
        let mut out = alloc::vec![false; all.len()];
        loop {
            let fixed: i32 = all.iter().zip(&out).filter(|(one, out)| one.2 == 0.0 || **out).map(|(one, _)| one.0).sum();
            let shares: f32 = all.iter().zip(&out).filter(|(_, out)| !**out).map(|(one, _)| one.2).sum();
            if shares <= 0.0 {
                break;
            }
            let part = (room - fixed).max(0) as f32 / shares.max(1.0);
            let big = all.iter().zip(&out).position(|(one, out)| one.2 > 0.0 && !out && one.0 as f32 > part * one.2 + 0.5);
            if let Some(big) = big {
                out[big] = true;
                continue;
            }
            let (mut sum, mut given) = (0.0, 0);
            for (one, _) in all.iter_mut().zip(&out).filter(|(one, out)| one.2 > 0.0 && !**out) {
                sum += one.2;
                let upto = dots(part * sum);
                (one.0, given) = (upto - given, upto);
            }
            break;
        }
    } else if fills {
        let free = room - all.iter().map(|one| one.0).sum::<i32>();
        let autos = tracks.iter().filter(|track| matches!(track, Track::Fixed(Length::Auto) | Track::Between(_, Length::Auto))).count() as i32;
        if free > 0 && autos > 0 {
            for (one, _) in all.iter_mut().zip(tracks).filter(|(_, track)| matches!(track, Track::Fixed(Length::Auto) | Track::Between(_, Length::Auto))) {
                one.0 += free / autos;
            }
        }
    }
    all.into_iter().map(|one| one.0).collect()
}

struct TableCell<'b> {
    shape: &'b Shape,
    row: usize,
    column: usize,
    down: usize,
    across: usize,
    border: Option<[Border; 4]>,
}

impl TableCell<'_> {
    fn sizes(&self, layouter: &Layouter<'_>) -> (i32, i32) {
        let (least, most) = layouter.sizes(self.shape);
        let more = self.border.map_or(0, |border| {
            let own = Edges::new(&self.shape.look, 0).border;
            border[1].0 + border[3].0 - own[1] - own[3]
        });
        ((least + more).max(0), (most + more).max(0))
    }
}

/// Uma tabela já com cada casa no seu sítio.
struct Table<'b> {
    captions: Vec<&'b Shape>,
    /// Os `<tbody>` e companhia, e as linhas que cada um tem.
    groups: Vec<(&'b Shape, usize, usize)>,
    rows: Vec<Option<&'b Shape>>,
    cells: Vec<TableCell<'b>>,
    columns: usize,
}

impl<'b> Table<'b> {
    fn gather(layouter: &Layouter<'_>, look: &Look, kids: &'b [Shape]) -> Self {
        let mut table = Table { captions: Vec::new(), groups: Vec::new(), rows: Vec::new(), cells: Vec::new(), columns: 0 };
        let mut taken: Vec<Vec<bool>> = Vec::new();
        table.collect(layouter, kids, &mut taken, 0);
        if look.letters.is_collapsed {
            table.join_borders(look);
        }
        table
    }

    /// Com as bordas juntas, entre duas casas só fica uma: a mais grossa de todas as que lá
    /// calham, sejam das casas, das linhas ou da tabela. Quem a desenha é a de cima ou a da
    /// esquerda.
    fn join_borders(&mut self, look: &Look) {
        let (rows, columns) = (self.rows.len(), self.columns);
        // Que casa está em cada sítio.
        let mut map = alloc::vec![usize::MAX; columns * rows];
        for (at, cell) in self.cells.iter().enumerate() {
            for row in cell.row..(cell.row + cell.down).min(rows) {
                map[row * columns + cell.column..][..cell.across].fill(at);
            }
        }
        let border = |look: &Look, side: usize| (dots(look.edge(side)), look.edge_color(side), look.lines[side]);
        let thicker = |a: Border, b: Border| if b.0 > a.0 { b } else { a };
        // As bordas deitadas de uma linha, com as do `<tbody>` onde ela está.
        let of_row = |row: usize, side: usize| {
            let own = self.rows[row].map_or(NOTHING, |row| border(&row.look, side));
            let group = self.groups.iter().find(|(_, from, to)| if side == 0 { *from == row } else { *to == row + 1 });
            thicker(own, group.map_or(NOTHING, |(group, _, _)| border(&group.look, side)))
        };
        let all: Vec<[Border; 4]> = self
            .cells
            .iter()
            .map(|cell| {
                let own = &cell.shape.look;
                let (below, after) = (cell.row + cell.down, cell.column + cell.across);
                let near = |row: usize, column: usize, side: usize| map.get(row * columns + column).and_then(|at| self.cells.get(*at)).map_or(NOTHING, |cell| border(&cell.shape.look, side));
                let top = if cell.row > 0 { NOTHING } else { thicker(thicker(border(own, 0), of_row(0, 0)), border(look, 0)) };
                let left = if cell.column > 0 { NOTHING } else { thicker(thicker(border(own, 3), self.rows[cell.row].map_or(NOTHING, |row| border(&row.look, 3))), border(look, 3)) };
                let bottom = thicker(border(own, 2), of_row(below.min(rows) - 1, 2));
                let bottom = if below < rows { thicker(bottom, thicker(near(below, cell.column, 0), of_row(below, 0))) } else { thicker(bottom, border(look, 2)) };
                let right = if after < columns { thicker(border(own, 1), near(cell.row, after, 3)) } else { thicker(thicker(border(own, 1), self.rows[cell.row].map_or(NOTHING, |row| border(&row.look, 1))), border(look, 1)) };
                [top, right, bottom, left]
            })
            .collect();
        for (cell, border) in self.cells.iter_mut().zip(all) {
            cell.border = Some(border);
        }
    }

    fn collect(&mut self, layouter: &Layouter<'_>, kids: &'b [Shape], taken: &mut Vec<Vec<bool>>, depth: usize) {
        let mut is_loose_row = false;
        for kid in kids {
            match (kid.look.display, &kid.content) {
                _ if kid.look.is_away() => {}
                (Display::Caption, _) => self.captions.push(kid),
                (Display::Rows, Content::Blocks(rows)) if depth < 3 => {
                    let from = self.rows.len();
                    self.collect(layouter, rows, taken, depth + 1);
                    self.groups.push((kid, from, self.rows.len()));
                }
                (Display::Row, Content::Blocks(cells)) => {
                    is_loose_row = false;
                    self.rows.push(Some(kid));
                    cells.iter().filter(|cell| !cell.look.is_away()).for_each(|cell| self.cell(layouter, cell, taken));
                }
                (Display::Rows | Display::Row, Content::Line(bits)) if bits.is_empty() => {}
                // Casas sem linha ficam todas na mesma.
                _ => {
                    if !core::mem::replace(&mut is_loose_row, true) {
                        self.rows.push(None);
                    }
                    self.cell(layouter, kid, taken);
                }
            }
        }
    }

    fn cell(&mut self, layouter: &Layouter<'_>, shape: &'b Shape, taken: &mut Vec<Vec<bool>>) {
        const MOST: usize = 200;
        let element = &layouter.document.nodes[shape.node];
        let number = |name: &str| element.attribute(name).filter(|_| !shape.is_loose).and_then(|value| value.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, MOST);
        let (across, down) = (number("colspan"), number("rowspan"));
        let row = self.rows.len() - 1;
        while taken.len() < row + down {
            taken.push(Vec::new());
        }
        let column = (0..).find(|at| !taken[row].get(*at).copied().unwrap_or(false)).unwrap_or(0);
        if column >= MOST {
            return;
        }
        for row in &mut taken[row..row + down] {
            if row.len() < column + across {
                row.resize(column + across, false);
            }
            row[column..column + across].fill(true);
        }
        self.columns = self.columns.max(column + across);
        self.cells.push(TableCell { shape, row, column, down, across, border: None });
    }

    fn gap(&self, look: &Look) -> (i32, i32) {
        if look.letters.is_collapsed { (0, 0) } else { (dots(look.letters.spacing.0), dots(look.letters.spacing.1)) }
    }

    /// O mínimo e o máximo de cada coluna.
    fn sizes(&self, layouter: &Layouter<'_>) -> Vec<(i32, i32)> {
        let mut columns = alloc::vec![(0, 0); self.columns];
        let mut wide: Vec<&TableCell<'b>> = Vec::new();
        for cell in &self.cells {
            if cell.across > 1 {
                wide.push(cell);
                continue;
            }
            let one = cell.sizes(layouter);
            let column: &mut (i32, i32) = &mut columns[cell.column];
            *column = (column.0.max(one.0), column.1.max(one.1));
        }
        // O que falta às que ocupam várias colunas reparte-se por elas.
        for cell in wide {
            let one = cell.sizes(layouter);
            let part = &mut columns[cell.column..cell.column + cell.across];
            let count = part.len() as i32;
            let sum = part.iter().fold((0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1));
            for column in part {
                column.0 += (one.0 - sum.0).max(0) / count;
                column.1 += (one.1 - sum.1).max(0) / count;
            }
        }
        columns
    }

    /// Cada coluna leva o que precisa. Se não chegar para todas, as mais largas cedem.
    fn widths(&self, layouter: &Layouter<'_>, total: i32) -> Vec<i32> {
        let mut columns = self.sizes(layouter);
        let mut parts = alloc::vec![0.0f32; self.columns];
        for cell in self.cells.iter().filter(|cell| cell.across == 1) {
            if let Length::Sum(_, part) = cell.shape.look.width[0] {
                parts[cell.column] = parts[cell.column].max(part);
            }
        }
        let is_fixed: Vec<bool> = (0..self.columns).map(|column| self.cells.iter().any(|cell| cell.column == column && cell.across == 1 && matches!(cell.shape.look.width[0], Length::Sum(points, 0.0) if points > 0.0))).collect();
        for (column, part) in columns.iter_mut().zip(&parts).filter(|(_, part)| **part > 0.0) {
            let wanted = dots(total as f32 * part.min(1.0));
            *column = (column.0.min(wanted.max(column.0)), wanted.max(column.0));
        }
        let (least, most) = columns.iter().fold((0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1));
        if most <= total {
            // O que sobra vai para as que não têm uma largura certa, conforme o que têm dentro.
            let is_open = |at: usize| parts[at] == 0.0 && !is_fixed[at];
            let open = (0..self.columns).any(is_open);
            let counts = |at: usize| !open || is_open(at);
            let sum: i64 = columns.iter().enumerate().filter(|(at, _)| counts(*at)).map(|(_, one)| i64::from(one.1.max(1))).sum();
            let spare = i64::from(total - most);
            let (mut seen, mut given) = (0, 0);
            return columns
                .iter()
                .enumerate()
                .map(|(at, one)| {
                    if !counts(at) {
                        return one.1;
                    }
                    seen += i64::from(one.1.max(1));
                    let upto = spare * seen / sum.max(1);
                    let more = upto - given;
                    given = upto;
                    one.1 + more as i32
                })
                .collect();
        }
        if least >= total {
            return columns.iter().map(|one| (i64::from(one.0) * i64::from(total) / i64::from(least.max(1))).max(8) as i32).collect();
        }
        // O que sobra do mínimo reparte-se conforme o que cada uma ainda queria.
        let (spare, missing) = (i64::from(total - least), i64::from(most - least).max(1));
        columns.iter().map(|(least, most)| least + (i64::from((most - least).max(0)) * spare / missing) as i32).collect()
    }
}

/// O ponto onde se põe o que fica a meio de dois.
fn put(x: f32) -> i32 {
    floor32(x + 0.49) as i32
}

/// O que as contas com partes de um ponto se podem enganar.
const SLACK: f32 = 0.02;
/// Quanto pode um texto sair de uma caixa feita à medida dele, que tem sempre um tamanho inteiro.
const SPILL: f32 = 0.51;

/// Um bocado da linha que se está a encher. As letras medem partes de um ponto, e só se
/// arredondam no fim.
struct Run<'b> {
    /// O espaço antes dele, e se a linha pode mudar aí.
    gap: f32,
    can_break: bool,
    w: f32,
    what: What<'b>,
}

enum What<'b> {
    Text { text: String, look: &'b Rc<Look>, node: usize, link: Option<usize> },
    Box { shape: &'b Shape, one: Fragment<'b>, margin: [i32; 4] },
    Open { node: usize, look: &'b Rc<Look> },
    Close { look: &'b Rc<Look> },
}

impl What<'_> {
    /// Conta para a linha existir.
    fn is_solid(&self) -> bool {
        match self {
            What::Text { .. } | What::Box { .. } => true,
            What::Open { look, .. } | What::Close { look } => boxes::is_drawn(look),
        }
    }
}

/// Enche linhas com texto e com o que vai no meio dele.
struct Liner<'s, 'f, 'b> {
    layouter: &'s Layouter<'s>,
    look: &'b Look,
    width: i32,
    stream: &'s mut Stream<'f>,
    out: Fragment<'b>,
    y: i32,
    runs: Vec<Run<'b>>,
    used: f32,
    /// Há um espaço por pôr antes da próxima palavra: quanto mede, e se a linha pode mudar aí.
    space: Option<(f32, bool)>,
    /// A linha pode mudar aqui, mesmo sem espaço.
    chance: bool,
    /// As etiquetas com fundo que vêm da linha de cima.
    open: Vec<(usize, &'b Rc<Look>)>,
    /// Encostadas a um lado, à espera que a linha acabe.
    waiting: Vec<&'b Shape>,
    /// Fora do lugar, à espera do mesmo, e quanto se vê de cada uma.
    below: Vec<(&'b Shape, f32)>,
    before: &'static str,
    is_first: bool,
    /// O que falta às linhas de cima para um ponto inteiro.
    part: f32,
    /// Onde acaba ao certo o último texto que se pôs nesta linha.
    end: Option<f32>,
}

impl<'s, 'f, 'b> Liner<'s, 'f, 'b> {
    fn new(layouter: &'s Layouter<'s>, look: &'b Look, width: i32, stream: &'s mut Stream<'f>) -> Self {
        Liner {
            layouter,
            look,
            width,
            stream,
            out: Fragment { is_empty: true, ..Fragment::default() },
            y: 0,
            runs: Vec::new(),
            used: 0.0,
            space: None,
            chance: false,
            open: Vec::new(),
            waiting: Vec::new(),
            below: Vec::new(),
            before: "\n",
            is_first: true,
            part: 0.0,
            end: None,
        }
    }

    fn run(mut self, bits: &'b [Bit]) -> Fragment<'b> {
        for bit in bits {
            if self.y > FAR {
                break;
            }
            match bit {
                Bit::Text { text, look, node, link } => self.text(text, look, *node, *link),
                Bit::Open { node, look } => self.edge(*node, look, true),
                Bit::Close { look } => self.edge(0, look, false),
                Bit::Box(shape) => self.shape(shape),
                Bit::Break { look, node } => self.new_line(look, *node),
                Bit::Chance => self.chance = true,
            }
        }
        self.finish_line();
        self.out.h = self.y;
        self.out
    }

    /// O espaço da linha onde se vai: de onde até onde.
    fn bounds(&self) -> (i32, i32) {
        let x = self.stream.x;
        let line = dots(self.look.letters.line()).max(1);
        let (left, right) = self.stream.floats.free(self.stream.y + self.y, line, x, x + self.width);
        (left - x, right - x)
    }

    fn room(&self) -> f32 {
        let (left, right) = self.bounds();
        let indent = if self.is_first { measure(&self.look.letters.indent, Some(self.width)).unwrap_or(0) } else { 0 };
        (right - left - indent.clamp(-10_000, 10_000)) as f32
    }

    fn has_solid(&self) -> bool {
        self.runs.iter().any(|run| run.what.is_solid())
    }

    fn text(&mut self, text: &'b str, look: &'b Rc<Look>, node: usize, link: Option<usize>) {
        let letters = &look.letters;
        let step = letters.width(" ");
        let text = cased(text, letters.case);
        for (number, row) in text.split(|letter| letters.keeps_lines && letter == '\n').enumerate() {
            if number > 0 {
                self.new_line(look, node);
            }
            if letters.keeps_spaces {
                let row = row.trim_end_matches('\r').replace('\t', "    ");
                if !letters.wraps {
                    self.word(&row, look, node, link);
                    continue;
                }
                // As linhas mudam nos espaços, que ficam no fim da de cima.
                let mut rest = &row[..];
                while !rest.is_empty() {
                    let word = rest.find(' ').unwrap_or(rest.len());
                    let end = word + rest[word..].bytes().take_while(|letter| *letter == b' ').count();
                    self.word(&rest[..end], look, node, link);
                    self.chance = true;
                    rest = &rest[end..];
                }
                continue;
            }
            // Um espaço logo depois de outro, ainda que entre os dois comece uma etiqueta, não conta.
            let is_doubled = || self.runs.iter().rev().take_while(|run| !matches!(run.what, What::Text { .. } | What::Box { .. })).any(|run| run.gap > 0.0);
            if row.starts_with(is_space) && !is_doubled() {
                self.space = self.space.or(Some((step, letters.wraps)));
            }
            for word in row.split(is_space).filter(|word| !word.is_empty()) {
                self.word(word, look, node, link);
                self.space = Some((step, letters.wraps));
            }
            if !row.ends_with(is_space) && !row.is_empty() {
                self.space = None;
            }
        }
    }

    /// Junta uma palavra à linha, ou começa outra se já não couber.
    fn word(&mut self, word: &str, look: &'b Rc<Look>, node: usize, link: Option<usize>) {
        let letters = &look.letters;
        if letter_size(look) < 2 {
            return;
        }
        let mut rest = word;
        while !rest.is_empty() {
            let has_solid = self.has_solid();
            let (gap, can_break) = self.next_gap(has_solid, letters.wraps);
            let room = self.room() - self.used - gap + SPILL;
            let mut w = letters.width(rest);
            let mut end = rest.len();
            // Um texto que não se parte sai pela borda, mas o dos programas parte-se à força.
            if w > room && (letters.wraps || letters.keeps_spaces) {
                if has_solid && self.wrap(can_break) {
                    continue;
                }
                if !has_solid && self.go_below(w) {
                    continue;
                }
                // Uma palavra maior do que a linha parte-se onde for preciso.
                let fitting = letters.fitting(rest, room);
                if letters.wraps && !letters.breaks && has_solid && fitting == 0 {
                    self.end_line("");
                    continue;
                }
                end = rest.char_indices().nth(fitting.max(1)).map_or(rest.len(), |(at, _)| at);
                w = letters.width(&rest[..end]);
            }
            self.push(Run { gap, can_break, w, what: What::Text { text: rest[..end].to_string(), look, node, link } });
            rest = &rest[end..];
            if !rest.is_empty() {
                self.end_line("");
            }
        }
    }

    /// O espaço antes do que vem a seguir, e se a linha pode mudar aí.
    fn next_gap(&self, has_solid: bool, wraps: bool) -> (f32, bool) {
        match self.space {
            Some((gap, can_break)) if has_solid => (gap, can_break),
            _ => (0.0, has_solid && self.chance && wraps),
        }
    }

    fn push(&mut self, run: Run<'b>) {
        self.used += run.gap + run.w;
        self.runs.push(run);
        (self.space, self.chance) = (None, false);
    }

    /// Muda de linha antes do que vem a seguir, ou no último sítio onde se podia. Falso se não
    /// houver nenhum.
    fn wrap(&mut self, can_break: bool) -> bool {
        if can_break {
            self.space = None;
            self.chance = false;
            self.end_line(" ");
            return true;
        }
        let solid = self.runs.iter().position(|run| run.what.is_solid()).unwrap_or(0);
        let Some(at) = self.runs.iter().rposition(|run| run.can_break).filter(|at| *at > solid) else { return false };
        let mut tail = self.runs.split_off(at);
        self.used = self.runs.iter().map(|run| run.gap + run.w).sum();
        let space = self.space;
        self.end_line(" ");
        self.space = space;
        (tail[0].gap, tail[0].can_break) = (0.0, false);
        self.used = tail.iter().map(|run| run.gap + run.w).sum();
        self.runs = tail;
        true
    }

    /// Se é o que está encostado aos lados que tira o espaço, desce até haver mais.
    fn go_below(&mut self, needed: f32) -> bool {
        let (left, right) = self.bounds();
        if right - left >= self.width || (right - left) as f32 - self.used + SPILL >= needed {
            return false;
        }
        let Some(next) = self.stream.floats.next(self.stream.y + self.y) else { return false };
        self.y = next - self.stream.y;
        true
    }

    fn edge(&mut self, node: usize, look: &'b Rc<Look>, is_start: bool) {
        let side = if is_start { 3 } else { 1 };
        let whole = self.width as f32;
        let w = dots(look.margin[side].or_zero(whole) + look.padding[side].or_zero(whole) + look.edge(side)) as f32;
        let what = if is_start { What::Open { node, look } } else { What::Close { look } };
        if !is_start || w == 0.0 && self.space.is_none() {
            // O espaço fica para a palavra a seguir.
            let (space, chance) = (self.space, self.chance);
            self.push(Run { gap: 0.0, can_break: false, w, what });
            (self.space, self.chance) = (space, chance);
            return;
        }
        let has_solid = self.has_solid();
        let (gap, can_break) = self.next_gap(has_solid, self.look.letters.wraps);
        self.push(Run { gap, can_break, w, what });
    }

    fn shape(&mut self, shape: &'b Shape) {
        let look = &shape.look;
        if look.is_away() {
            let seen = self.layouter.all_seen() * self.dimmed();
            // Uma caixa inteira ficava na linha de baixo, encostada à esquerda.
            if !look.was_inline {
                if self.has_solid() {
                    self.below.push((shape, seen));
                } else {
                    self.layouter.leave(&mut self.out, shape, (0, self.y), seen);
                }
                return;
            }
            let (left, _) = self.bounds();
            let space = self.space.filter(|_| self.has_solid()).map_or(0.0, |(space, _)| space);
            self.layouter.leave(&mut self.out, shape, (left + put(self.used + space), self.y), seen);
            return;
        }
        if look.float != Side::None {
            return self.float(shape);
        }
        let room = Room { width: self.width, shrinks: true, ..Room::default() };
        self.layouter.outer.set(if self.dimmed() > 0.0 { 1.0 } else { 0.0 });
        let one = self.layouter.block(shape, &room, None);
        let margin = margins(look, self.width);
        let w = (one.w + margin[1] + margin[3]) as f32;
        // As de um ponto só servem para contar quem passa.
        if one.w <= 2 && one.h <= 2 && matches!(shape.content, Content::Picture(_)) {
            return;
        }
        loop {
            let has_solid = self.has_solid();
            self.chance |= has_solid;
            let (gap, can_break) = self.next_gap(has_solid, self.look.letters.wraps);
            if self.used + gap + w > self.room() + SPILL && self.look.letters.wraps && (has_solid && self.wrap(can_break) || !has_solid && self.go_below(w)) {
                continue;
            }
            self.push(Run { gap, can_break, w, what: What::Box { shape, one, margin } });
            self.chance = true;
            return;
        }
    }

    /// Quanto se vê do que está dentro das etiquetas que estão abertas nesta linha.
    fn dimmed(&self) -> f32 {
        let mut open: Vec<f32> = self.open.iter().map(|(_, look)| look.opacity).collect();
        for run in &self.runs {
            match &run.what {
                What::Open { look, .. } => open.push(look.opacity),
                What::Close { .. } => _ = open.pop(),
                _ => {}
            }
        }
        open.into_iter().product()
    }

    /// Encosta uma caixa a um lado. O que está na linha chega-se para lá.
    fn float(&mut self, shape: &'b Shape) {
        if !self.waiting.is_empty() {
            return self.waiting.push(shape);
        }
        let look = &shape.look;
        let one = self.layouter.block(shape, &Room { width: self.width, shrinks: true, ..Room::default() }, None);
        let margin = margins(look, self.width);
        let (w, h) = (one.w + margin[1] + margin[3], one.h + margin[0] + margin[2]);
        if self.has_solid() && self.used + w as f32 > self.room() + SPILL {
            return self.waiting.push(shape);
        }
        let mut y = self.y + self.stream.y;
        if look.clear != Side::None {
            y = y.max(self.stream.floats.bottom(look.clear));
        }
        // Nunca fica mais acima do que as que vieram antes.
        y = self.stream.floats.0.iter().map(|(_, top, ..)| *top).fold(y, i32::max);
        let (start, end) = (self.stream.x, self.stream.x + self.width);
        let (left, right) = loop {
            let (left, right) = self.stream.floats.free(y, h, start, end);
            if right - left >= w || (left, right) == (start, end) {
                break (left, right);
            }
            let Some(next) = self.stream.floats.next(y) else { break (left, right) };
            y = next;
        };
        let is_left = look.float != Side::Right;
        let x = if is_left { left } else { right - w };
        if h > 0 {
            self.stream.floats.0.push((is_left, y, y + h, if is_left { x + w } else { x }));
        }
        self.out.take(one, x - self.stream.x + margin[3], y - self.stream.y + margin[0]);
    }

    fn new_line(&mut self, look: &Look, node: usize) {
        if self.has_solid() {
            self.end_line("\n");
        } else {
            let h = dots(look.letters.line());
            let anchor = self.layouter.item(Area { x: 0, y: self.y, w: 0, h }, Some(node), node, Kind::Anchor);
            self.out.items.push(anchor);
            self.y += h;
            self.out.is_empty = false;
            self.is_first = false;
        }
        (self.space, self.chance) = (None, false);
    }

    /// Acaba uma linha. `between` é o que a separa da seguinte.
    fn end_line(&mut self, between: &'static str) {
        self.finish_line();
        self.before = between;
    }

    /// Passa a linha para a página, com as letras todas assentes na mesma linha.
    fn finish_line(&mut self) {
        let runs = core::mem::take(&mut self.runs);
        (self.used, self.end) = (0.0, None);
        if !runs.iter().any(|run| run.what.is_solid()) {
            // Uma etiqueta vazia continua aberta, e um sítio com nome fica aqui.
            for run in &runs {
                self.follow(run, 0);
            }
            return self.drop_floats();
        }
        let layouter = self.layouter;
        let (left, right) = self.bounds();
        let indent = if self.is_first { measure(&self.look.letters.indent, Some(self.width)).unwrap_or(0).clamp(-10_000, 10_000) } else { 0 };
        self.is_first = false;
        let total = runs.iter().map(|run| run.gap + run.w).sum::<f32>() + indent as f32;
        let free = ((right - left) as f32 - total).max(0.0);
        let start = (left + indent) as f32 + match self.look.letters.align {
            TextAlign::Start => 0.0,
            TextAlign::Center | TextAlign::AllCenter => free / 2.0,
            TextAlign::End => free,
        };
        // Quanto cada um sobe e desce a partir da linha onde assentam as letras.
        let of_text = |look: &Look| {
            let (size, line) = (look.letters.size, look.letters.line());
            let (up, down) = look.letters.heights();
            // As letras das páginas assentam sempre num ponto inteiro.
            let space = (line - up - down) / 2.0;
            let above = up + floor32(space);
            let raise = match look.vertical {
                _ if look.display != Display::Inline => 0.0,
                Level::Super => size * 0.4,
                Level::Sub => size * -0.2,
                Level::Raised(points) => points,
                // A meio da altura de um x das letras de fora.
                Level::Middle => self.look.letters.size / 4.0 + line / 2.0 - above,
                _ => 0.0,
            };
            (above + raise, line - above - raise, raise)
        };
        let usual = of_text(self.look);
        let (mut above, mut below, mut tall) = (usual.0, usual.1, 0);
        // Sem letras nenhumas, só contam as caixas, como quando uma imagem está sozinha.
        let mut sits: Vec<i32> = Vec::with_capacity(runs.len());
        for run in &runs {
            let (up, down) = match &run.what {
                What::Text { look, .. } => {
                    let (up, down, _) = of_text(look);
                    (up, down)
                }
                What::Box { shape, one, margin } => {
                    let h = one.h + margin[0] + margin[2];
                    let is_cut = shape.look.overflow.0 != Overflow::Visible || matches!(shape.content, Content::Picture(_));
                    // As filas e as grelhas assentam pela primeira linha, e o resto pela última.
                    let own = if matches!(shape.look.display, Display::InlineFlex | Display::InlineGrid) { one.first } else { one.last.filter(|_| !is_cut) };
                    let line = own.map_or(h, |line| line + margin[0]);
                    let up = match shape.look.vertical {
                        Level::Middle => h as f32 / 2.0 + self.look.letters.size / 4.0,
                        Level::Super => line as f32 + self.look.letters.size * 0.4,
                        Level::Sub => line as f32 - self.look.letters.size * 0.2,
                        Level::Raised(points) => line as f32 + points,
                        // O cimo e o fundo das letras de fora.
                        Level::TextTop => self.look.letters.heights().0,
                        Level::TextBottom => h as f32 - self.look.letters.heights().1,
                        Level::Top | Level::Bottom => {
                            tall = tall.max(h);
                            sits.push(0);
                            continue;
                        }
                        Level::Baseline => line as f32,
                    };
                    sits.push(dots(up));
                    (up, h as f32 - up)
                }
                _ => (0.0, 0.0),
            };
            if !matches!(run.what, What::Box { .. }) {
                sits.push(0);
            }
            above = above.max(up);
            below = below.max(down);
        }
        // As linhas podem medir partes de um ponto, que se vão juntando.
        self.part += above + below;
        let height = dots(self.part).max(tall);
        self.part = (self.part - height as f32).clamp(-0.5, 0.5);
        let line = self.y + dots(above);
        self.out.first = self.out.first.or(Some(line));
        self.out.last = Some(line);
        self.out.is_empty = false;
        // Primeiro os fundos, para as letras ficarem por cima deles.
        let mut x = start;
        let mut open: Vec<(usize, &'b Rc<Look>, i32)> = self.open.iter().map(|(node, look)| (*node, *look, put(start))).collect();
        // A etiqueta, o aspeto, de onde até onde, e se se vê alguma coisa dela.
        let mut panels: Vec<(usize, &'b Rc<Look>, i32, i32, bool)> = Vec::new();
        for run in &runs {
            x += run.gap;
            match &run.what {
                What::Open { node, look } => open.push((*node, look, put(x) + dots(look.margin[3].or_zero(0.0)))),
                What::Close { look } => {
                    if let Some((node, _, from)) = open.pop() {
                        panels.push((node, look, from, put(x + run.w) - dots(look.margin[1].or_zero(0.0)), look.opacity > 0.0 && open.iter().all(|(_, look, _)| look.opacity > 0.0)));
                    }
                }
                _ => {}
            }
            x += run.w;
        }
        let is_shown = |all: &[(usize, &'b Rc<Look>, i32)]| all.iter().all(|(_, look, _)| look.opacity > 0.0);
        panels.extend(open.iter().enumerate().rev().map(|(at, (node, look, from))| (*node, *look, *from, put(x), is_shown(&open[..=at]))));
        // As que se veem só em parte vão numa folha à parte, a de dentro primeiro.
        let groups: Vec<(usize, &'b Rc<Look>, i32, i32)> = panels.iter().filter(|(_, look, ..)| look.is_group()).map(|(node, look, from, to, _)| (*node, *look, *from, *to)).collect();
        let begin = self.out.items.len();
        let mut dips: Vec<(Panel, Area)> = Vec::new();
        for (node, look, from, to, is_seen) in panels.into_iter().rev() {
            if !is_seen || !boxes::is_drawn(look) && look.backs.is_none() {
                continue;
            }
            let edges = Edges::new(look, self.width);
            let (up, down) = look.letters.heights();
            let top = line - dots(up) - edges.side(0);
            let h = dots(up + down) + edges.down();
            if let Some(panel) = layouter.panel(look, &edges, (to - from, h)) {
                let area = Area { x: from, y: top, w: to - from, h };
                match panel {
                    Kind::Panel(mut panel) => {
                        dips.extend(panel.take_letters().map(|letters| (letters, area)));
                        if !panel.is_empty() {
                            self.out.items.push(layouter.item(area, None, node, Kind::Panel(panel)));
                        }
                    }
                    panel => self.out.items.push(layouter.item(area, None, node, panel)),
                }
            }
        }
        let first = self.out.items.len();
        let mut x = start;
        for (run, up) in runs.into_iter().zip(sits) {
            x += run.gap;
            self.follow(&run, put(x));
            let w = run.w;
            match run.what {
                What::Text { text, look, node, link } => {
                    let size = letter_size(look);
                    let raise = of_text(look).2;
                    let y = line - dots(raise) - size * 3 / 4;
                    self.write(text, look, node, link, (x, y, w, size), run.gap);
                }
                What::Box { shape, mut one, margin } => {
                    let h = one.h + margin[0] + margin[2];
                    let y = match shape.look.vertical {
                        Level::Top => self.y,
                        Level::Bottom => self.y + height - h,
                        _ => line - up,
                    };
                    one.items.iter_mut().for_each(|item| if item.y < item.h.max(1) && item.before == "\n" { item.before = self.before });
                    self.end = None;
                    self.out.take(one, put(x) + margin[3], y + margin[0]);
                }
                _ => {}
            }
            x += w;
        }
        for (panel, area) in dips {
            let inside = |item: &&mut Item| item.x >= area.x - 1 && item.x + item.w <= area.x + area.w + 1;
            let panel = Rc::new(panel);
            self.out.items[first..].iter_mut().filter(inside).for_each(|item| tinge(item, &panel, area));
        }
        for (node, look, from, to) in groups {
            layouter.gather(&mut self.out.items, begin, node, look, Area { x: from, y: self.y, w: to - from, h: height });
        }
        self.y += height;
        self.before = "\n";
        self.drop_floats();
    }

    /// Junta letras à página, ou ao texto que lá está se for a continuação dele.
    fn write(&mut self, text: String, look: &Look, node: usize, link: Option<usize>, (x, y, w, size): (f32, i32, f32, i32), gap: f32) {
        let letters = &look.letters;
        let layouter = self.layouter;
        if !letters.is_visible || layouter.fade.get() <= 0.02 || size < 4 || self.open.iter().any(|(_, look)| look.opacity <= 0.0) {
            return;
        }
        // Uma etiqueta com fundo no meio do texto muda a cor que está por trás.
        let behind = layouter.behind.get();
        if look.fill() >> 24 != 0 && look.display == Display::Inline {
            layouter.behind.set(layouter.ink(look.fill()));
        }
        let color = layouter.ink(letters.ink());
        let dip = if letters.ink() >> 24 < 128 { Dip::Clear } else { Dip::Own };
        layouter.behind.set(behind);
        let shadows = layouter.shadows(&letters.shadows);
        let (bold, struck, under) = (letters.weight >= 600, letters.is_struck, letters.is_under);
        if let Some(Item { x: before, y: other_y, w: other_w, node: other_link, source, kind: Kind::Text { text: old, size: other, bold: was_bold, color: old_color, struck: was_struck, under: was_under, set: old_set, dip: old_dip, shadows: old_shadows }, bend: 0, .. }) = self.out.items.last_mut() {
            let is_same = (*other_y, *other_link, *source, *other, *was_bold, *old_color, *was_struck, *was_under) == (y, link, node, size, bold, color, struck, under) && *old_set == letters.set() && *old_dip == dip && *old_shadows == shadows;
            let is_near = |a: f32, b: f32| (a - b).abs() < SLACK;
            if is_same && self.end.is_some_and(|end| is_near(end + gap, x)) && (gap == 0.0 || is_near(gap, letters.width(" "))) {
                if gap > 0.0 {
                    old.push(' ');
                }
                old.push_str(&text);
                *other_w = put(x + w) - *before;
                self.end = Some(x + w);
                return;
            }
        }
        self.end = Some(x + w);
        let kind = Kind::Text { text, size, bold, color, struck, under, set: letters.set(), dip, shadows };
        let area = Area { x: put(x), y, w: put(x + w) - put(x), h: size };
        let item = Item { before: self.before, ..layouter.item(area, link, node, kind) };
        self.out.items.push(item);
    }

    /// Lembra que etiquetas estão abertas, e marca as que têm nome.
    fn follow(&mut self, run: &Run<'b>, x: i32) {
        match &run.what {
            What::Open { node, look } => {
                self.open.push((*node, look));
                let element = &self.layouter.document.nodes[*node];
                if element.attribute("id").is_some() || element.name == "a" && element.attribute("name").is_some() {
                    let anchor = self.layouter.item(Area { x, y: self.y, w: 0, h: 0 }, Some(*node), *node, Kind::Anchor);
                    self.out.items.push(anchor);
                }
            }
            What::Close { .. } => _ = self.open.pop(),
            _ => {}
        }
    }

    fn drop_floats(&mut self) {
        for (shape, seen) in core::mem::take(&mut self.below) {
            self.layouter.leave(&mut self.out, shape, (0, self.y), seen);
        }
        for shape in core::mem::take(&mut self.waiting) {
            self.float(shape);
        }
    }
}
