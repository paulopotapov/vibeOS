//! Uma página já arrumada: que bocados tem e onde está cada um, o que os campos têm escrito, e
//! como se procura e escolhe texto nela. Não sabe desenhar.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::bend::{self, Bend};
use super::boxes;
use super::css::look::{Case, Edge, Layer, Look, Outline, Shadow, Stroke, TextAlign};
use super::rounds::{Corners, Round};
use super::shades::cast_reach;
use super::veils::spill;
use super::css::{Change, Looks, Styles, View};
use super::faces::Set;
use super::fields::When;
use super::html::{Document, Node};
use super::layout;
use super::selector::{Now, MODAL};

pub mod colors {
    pub const PAPER: u32 = 0xfbfbfd;
    pub const TEXT: u32 = 0x23262f;
    pub const DIM: u32 = 0x6d7385;
    pub const BOX: u32 = 0xeef0f5;
}

/// Um retângulo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    /// O que há em comum com outro.
    pub fn meet(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = ((self.x + self.w).min(other.x + other.w), (self.y + self.h).min(other.y + other.h));
        Area { x, y, w: (right - x).max(0), h: (bottom - y).max(0) }
    }

    /// O retângulo mais pequeno onde cabem os dois.
    pub fn join(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let (right, bottom) = ((self.x + self.w).max(other.x + other.w), (self.y + self.h).max(other.y + other.h));
        Area { x, y, w: right - x, h: bottom - y }
    }

    pub fn has(self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// O fundo de uma caixa: a cor (0xAARRGGBB), as bordas, os cantos e a sombra.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub paper: u32,
    /// Até onde vai essa cor.
    pub paper_edge: Edge,
    /// O que está por cima da cor. A primeira tapa as outras.
    pub layers: Vec<Layer>,
    /// Quanto se vê delas, de 0 a 1.
    pub alpha: f32,
    /// Até onde as conta: as da página inteira contam-se pela altura do que lá está escrito.
    pub tall: Option<i32>,
    /// Cima, direita, baixo, esquerda.
    pub border: [i32; 4],
    pub padding: [i32; 4],
    pub edge: [u32; 4],
    pub lines: [Stroke; 4],
    pub corners: Corners,
    /// A primeira fica por cima.
    pub shadows: Rc<[Shadow]>,
    pub outline: Option<Outline>,
}

impl Panel {
    /// A caixa `own` sem as bordas, ou sem as bordas e o espaço de dentro.
    pub fn inside(&self, own: &Round, edge: Edge) -> Round {
        let side = |side: usize| match edge {
            Edge::Border | Edge::Text => 0.0,
            Edge::Padding => self.border[side] as f32,
            Edge::Content => (self.border[side] + self.padding[side]) as f32,
        };
        own.inside([0, 1, 2, 3].map(side))
    }

    pub fn plain(paper: u32) -> Self {
        Panel { paper, paper_edge: Edge::Border, layers: Vec::new(), alpha: 1.0, tall: None, border: [0; 4], padding: [0; 4], edge: [0; 4], lines: [Stroke::None; 4], corners: [[0.0; 2]; 4], shadows: Rc::from([]), outline: None }
    }

    /// Fica só com o que é da caixa, e devolve o que é das letras.
    pub fn take_letters(&mut self) -> Option<Panel> {
        let (ours, theirs) = core::mem::take(&mut self.layers).into_iter().partition(|layer| layer.way.clip != Edge::Text);
        self.layers = ours;
        let mut letters = Panel { layers: theirs, paper: 0, ..self.clone() };
        if self.paper_edge == Edge::Text {
            (letters.paper, self.paper) = (self.paper, 0);
        }
        (letters.paper >> 24 != 0 || !letters.layers.is_empty()).then_some(letters)
    }

    /// Quanto sai para fora da caixa: as sombras e a linha de fora.
    pub fn around(&self) -> i32 {
        let shadows = self.shadows.iter().filter(|shadow| !shadow.is_inside);
        let outline = self.outline.map_or(0.0, |outline| (outline.width + outline.away).max(0.0) + 1.0);
        shadows.map(cast_reach).fold(outline as i32, i32::max)
    }

    /// Não se vê nada dela.
    pub fn is_empty(&self) -> bool {
        self.paper >> 24 == 0 && self.layers.is_empty() && self.shadows.is_empty() && self.outline.is_none() && (0..4).all(|side| self.border[side] <= 0 || self.edge[side] >> 24 == 0)
    }
}

/// O aspeto que a página quer para um campo.
#[derive(Clone, Debug, PartialEq)]
pub struct Dress {
    pub size: i32,
    pub set: Set,
    /// Quanto mede uma linha.
    pub line: f32,
    pub bold: bool,
    pub color: u32,
    /// O espaço à volta do que lá está escrito: cima, direita, baixo, esquerda.
    pub padding: [i32; 4],
    pub align: TextAlign,
    pub case: Case,
    /// Nada se for um botão a que ninguém deu aspeto.
    pub panel: Option<Panel>,
    /// O que tem lá dentro já está arrumado à parte: é só o fundo.
    pub is_full: bool,
    /// Sem o aspeto que os campos têm: só o que a página lhe deu.
    pub is_bare: bool,
    /// A cor do que está marcado ou cheio, e a do que se diz que se escreva, se a página as disser.
    pub accent: Option<u32>,
    pub hint: Option<u32>,
    /// Quanto está aumentada a página.
    pub zoom: f32,
    /// O que se escreve numa caixa grande dá a volta no fim da linha.
    pub wraps: bool,
    /// O caminho de uma barra, o que está cheio dele, e o que se agarra.
    pub track: Option<Box<Piece>>,
    pub fill: Option<Box<Piece>>,
    pub thumb: Option<Box<Piece>>,
}

impl Dress {
    pub fn panels(&self) -> impl Iterator<Item = &Panel> {
        let pieces = [&self.track, &self.fill, &self.thumb].into_iter().flatten();
        self.panel.iter().chain(pieces.map(|piece| &piece.panel))
    }
}

/// Um bocado de um campo a que a página deu outro aspeto.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub panel: Panel,
    /// O tamanho, se ela o disser, e quanto se afasta do cimo.
    pub w: Option<i32>,
    pub h: Option<i32>,
    pub shift: i32,
}

/// Quanto pode sair para fora da barra o que se agarra nela.
const THUMB_REACH: i32 = 40;

/// De onde vem a cor de um texto.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Dip {
    /// É a cor dele.
    #[default]
    Own,
    /// Não se vê, a não ser que uma caixa à volta lhe dê o fundo dela.
    Clear,
    /// Do fundo de uma caixa deste tamanho, com o canto dela a contar do canto do texto.
    From(Rc<Panel>, Area),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Um texto, com as letras que a página trouxe se não forem as do vibeOS.
    Text { text: String, size: i32, bold: bool, color: u32, struck: bool, under: bool, set: Set, dip: Dip, shadows: Rc<[Shadow]> },
    /// Um retângulo de uma cor.
    Fill(u32),
    /// O fundo de uma caixa.
    Panel(Box<Panel>),
    Dot(u32),
    /// Uma imagem, pelo nó dela.
    Picture(usize),
    /// Um campo de um formulário.
    Field(Box<Dress>),
    /// Um sítio com nome, para onde uma ligação pode saltar.
    Anchor,
    /// O lugar de uma caixa que está fora dele. Só existe enquanto se arruma a página.
    Gap(u32),
    /// Onde ficou uma caixa torta. Só existe enquanto se arruma a página.
    Bend(u32),
    /// O mesmo para uma que corta pelos cantos o que tem dentro.
    Round(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// O nó da ligação, do campo ou do sítio com nome.
    pub node: Option<usize>,
    /// A etiqueta mais de dentro onde isto está.
    pub source: usize,
    pub kind: Kind,
    /// O que há entre isto e a linha de cima: nada se for uma palavra partida, um espaço se a
    /// linha só mudou por não caber mais, ou então uma mudança de linha a sério.
    pub before: &'static str,
    /// Os maiores desenham-se por cima dos menores.
    pub layer: f64,
    /// Só se vê o que está aqui dentro.
    pub clip: Option<Area>,
    /// O que a segura quando a página desliza: zero é nada, um é o primeiro de `Layout::pins`.
    pub pin: u32,
    /// A caixa torta mais de dentro onde está: zero é nenhuma, um é a primeira de `Layout::bends`.
    pub bend: u32,
    /// A mais de dentro das que o cortam pelos cantos: zero é nenhuma, um é a primeira de
    /// `Layout::rounds`.
    pub round: u32,
}

/// Uma caixa que esconde o que lhe sai pelos cantos redondos.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rounded {
    pub parent: u32,
    pub area: Area,
    pub corners: Corners,
    pub pin: u32,
    /// A caixa torta onde está.
    pub bend: u32,
}

impl Rounded {
    pub fn shape(&self) -> Round {
        Round::new(self.area, self.corners)
    }
}

impl Item {
    /// Quanto se vê fora do lugar dele, como as sombras.
    pub fn around(&self) -> i32 {
        match &self.kind {
            Kind::Panel(panel) => panel.around(),
            Kind::Field(dress) => dress.panels().map(Panel::around).max().unwrap_or(0) + if dress.thumb.is_some() { THUMB_REACH } else { 0 },
            Kind::Text { shadows, .. } => shadows.iter().map(cast_reach).max().unwrap_or(0),
            _ => 0,
        }
    }
}

/// Uma caixa que não desliza com o resto da página, ou só a partir de certo ponto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pin {
    pub hold: Hold,
    /// Quanto está agora fora do sítio.
    pub moved: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    /// Presa à janela.
    Window,
    /// Sai do sítio para não passar desta distância do cimo da janela, nem do fundo, mas nunca
    /// sai da caixa onde está: é o que pode subir e descer.
    Edge { top: Option<i32>, bottom: Option<i32>, area: Area, up: i32, down: i32 },
}

#[derive(Default)]
pub struct Layout {
    /// Pela ordem em que se leem.
    pub items: Vec<Item>,
    /// Por que ordem se desenham.
    pub order: Vec<u32>,
    /// Onde ficou cada etiqueta que é uma caixa.
    pub places: BTreeMap<usize, Area>,
    /// O aspeto de cada etiqueta.
    pub looks: Vec<Option<Rc<Look>>>,
    /// O que a folha de estilo inventa antes e depois de cada uma, e o tamanho das letras.
    pub extras: Looks,
    /// A cor da folha.
    pub paper: u32,
    pub width: i32,
    pub height: i32,
    /// O que fica preso quando a página desliza, e a altura da janela.
    pub pins: Vec<Pin>,
    pub view: i32,
    /// O que a página roda, inclina ou muda de tamanho.
    pub bends: Vec<Bend>,
    /// As caixas que cortam pelos cantos.
    pub rounds: Vec<Rounded>,
    /// As etiquetas de `places` que vão com eles.
    pub held: Vec<(usize, u32)>,
}

impl Layout {
    /// Põe no sítio o que está preso, com a página descida até aqui.
    pub fn hold(&mut self, scroll: i32) {
        let mut moves = Vec::with_capacity(self.pins.len());
        for pin in &mut self.pins {
            let moved = match pin.hold {
                Hold::Window => scroll,
                Hold::Edge { top, bottom, area, up, down } => {
                    let below = bottom.map_or(0, |bottom| (scroll + self.view - bottom - area.y - area.h).min(0));
                    let above = top.map_or(0, |top| (scroll + top - area.y).max(0));
                    if above > 0 { above.min(down) } else { below.max(-up) }
                }
            };
            moves.push(moved - core::mem::replace(&mut pin.moved, moved));
        }
        if moves.iter().all(|more| *more == 0) {
            return;
        }
        for item in self.items.iter_mut().filter(|item| item.pin > 0) {
            let more = moves[item.pin as usize - 1];
            item.y += more;
            if let Some(clip) = &mut item.clip {
                clip.y += more;
            }
        }
        for bend in self.bends.iter_mut().filter(|bend| bend.pin > 0) {
            let more = moves[bend.pin as usize - 1];
            bend.area.y += more;
            if let Some(clip) = &mut bend.clip {
                clip.y += more;
            }
        }
        for round in self.rounds.iter_mut().filter(|round| round.pin > 0) {
            round.area.y += moves[round.pin as usize - 1];
        }
        for (node, pin) in &self.held {
            if let Some(place) = self.places.get_mut(node) {
                place.y += moves[*pin as usize - 1];
            }
        }
    }
}

impl Layout {
    fn bend(&self, number: u32) -> Option<&Bend> {
        self.bends.get((number as usize).checked_sub(1)?)
    }

    /// Das caixas tortas que estão dentro desta (zero é a página), a que tem lá dentro a `inner`.
    pub fn next_bend(&self, outer: u32, inner: u32) -> Option<u32> {
        let mut at = inner;
        loop {
            let parent = self.bend(at)?.parent;
            if parent == outer {
                return Some(at);
            }
            at = parent;
        }
    }

    /// Uma caixa torta é esta, ou está lá dentro?
    pub fn is_inside(&self, mut inner: u32, outer: u32) -> bool {
        while inner != outer {
            let Some(bend) = self.bend(inner) else { return false };
            inner = bend.parent;
        }
        true
    }

    /// Onde se vê um ponto que está numa caixa torta, a contar de dentro da `outer`.
    fn out(&self, mut point: (f32, f32), mut inner: u32, outer: u32) -> (f32, f32) {
        while inner != outer {
            let Some(bend) = self.bend(inner) else { break };
            point = bend.out(point);
            inner = bend.parent;
        }
        point
    }

    /// O retângulo direito onde cabe isto, que está numa caixa torta, a contar de dentro da `outer`.
    pub fn seen(&self, area: Area, slack: f32, inner: u32, outer: u32) -> Area {
        if inner == outer {
            return area;
        }
        bend::around(area, slack, |point| self.out(point, inner, outer))
    }

    /// Até onde chega o que se pinta desta área, com os borrões e as sombras das caixas por onde passa.
    pub fn painted(&self, mut area: Area, mut inner: u32, outer: u32) -> Area {
        while inner != outer {
            let Some(bend) = self.bend(inner) else { break };
            let more = bend.veil.as_ref().and_then(|veil| veil.filters.as_deref()).map_or(0, spill);
            area = bend.turn(0).around(Area { x: area.x - more, y: area.y - more, w: area.w + 2 * more, h: area.h + 2 * more });
            inner = bend.parent;
        }
        area
    }

    /// Há caixas em que mudar um ponto muda os que estão à volta, ou os que estão por trás.
    pub fn is_misty(&self) -> bool {
        self.bends.iter().filter_map(|bend| bend.veil.as_ref()).any(|veil| veil.filters.is_some() || veil.glass.is_some())
    }

    /// Que ponto de dentro de uma caixa torta está neste sítio da página. Nada se ali não se vê.
    fn inside(&self, number: u32, x: i32, y: i32) -> Option<(i32, i32)> {
        if number == 0 {
            return Some((x, y));
        }
        let bend = self.bend(number)?;
        let (x, y) = self.inside(bend.parent, x, y)?;
        if bend.clip.is_some_and(|clip| !clip.has(x, y)) {
            return None;
        }
        // O meio do ponto, e não o canto.
        let (x, y) = bend.back((x as f32 + 0.5, y as f32 + 0.5))?;
        if !bend.has((x, y)) {
            return None;
        }
        Some((super::maths::floor(x.into()) as i32, super::maths::floor(y.into()) as i32))
    }

    /// Em que caixa torta está esta etiqueta.
    fn bend_of(&self, document: &Document, node: usize) -> u32 {
        if self.bends.is_empty() {
            return 0;
        }
        let mut at = Some(node);
        while let Some(node) = at {
            if let Some(number) = self.bends.iter().rposition(|bend| bend.node == Some(node)) {
                return number as u32 + 1;
            }
            at = document.nodes[node].parent;
        }
        0
    }
}

/// O que um campo tem escrito, e se está marcado.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Value {
    pub text: String,
    pub on: bool,
}

pub type Values = BTreeMap<usize, Value>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Text,
    Secret,
    Area,
    Number,
    /// Uma barra que se arrasta.
    Range,
    Color,
    /// Uma data ou uma hora.
    Moment(When),
    Check,
    Radio,
    /// Uma lista que se abre.
    Choice,
    /// Uma lista que já está aberta na página.
    List,
    /// Manda o formulário.
    Submit,
    /// Um botão que só faz algo se a página tiver programas.
    Button,
    /// Mostram até onde se vai, ou quanto há de uma coisa. Não se lhes mexe.
    Bar,
    Gauge,
    Hidden,
}

impl Field {
    /// Dos que são da pessoa: os outros só se veem, ou nem isso.
    pub fn is_live(self) -> bool {
        !matches!(self, Field::Hidden | Field::Bar | Field::Gauge)
    }

    /// Tem uma linha de texto onde se escreve à vontade.
    pub fn is_text(self) -> bool {
        matches!(self, Field::Text | Field::Secret | Field::Area | Field::Number)
    }
}

/// Que campo é este nó, se for algum.
pub fn field(document: &Document, node: usize) -> Option<Field> {
    let node = &document.nodes[node];
    Some(match &node.name[..] {
        "input" => match &node.attribute("type").unwrap_or("text").to_ascii_lowercase()[..] {
            "hidden" => Field::Hidden,
            "password" => Field::Secret,
            "checkbox" => Field::Check,
            "radio" => Field::Radio,
            "submit" | "image" => Field::Submit,
            "button" | "reset" | "file" => Field::Button,
            "number" => Field::Number,
            "range" => Field::Range,
            "color" => Field::Color,
            kind => When::read(kind).map_or(Field::Text, Field::Moment),
        },
        "textarea" => Field::Area,
        "select" if node.attribute("multiple").is_some() || rows_shown(node).is_some_and(|rows| rows > 1) => Field::List,
        "select" => Field::Choice,
        "progress" => Field::Bar,
        "meter" => Field::Gauge,
        "button" => match node.attribute("type") {
            Some(kind) if !kind.eq_ignore_ascii_case("submit") => Field::Button,
            _ => Field::Submit,
        },
        _ => return None,
    })
}

fn rows_shown(node: &Node) -> Option<i32> {
    node.attribute("size").and_then(|size| size.trim().parse().ok()).filter(|size| (1..=200).contains(size))
}

/// Quantas linhas tem uma lista que está aberta na página.
pub fn list_rows(document: &Document, node: usize) -> i32 {
    rows_shown(&document.nodes[node]).unwrap_or(4)
}

/// Um campo onde se pode escrever.
pub fn is_writable(document: &Document, node: usize) -> bool {
    takes_keys(document, node) && field(document, node).is_some_and(Field::is_text)
}

/// Um campo em que se pode mexer com o teclado, a escrever ou a escolher.
pub fn takes_keys(document: &Document, node: usize) -> bool {
    let is_kind = |kind: Field| match kind {
        Field::Range | Field::Color | Field::Choice | Field::List => true,
        Field::Moment(_) => document.nodes[node].attribute("readonly").is_none(),
        kind => kind.is_text() && document.nodes[node].attribute("readonly").is_none(),
    };
    field(document, node).is_some_and(is_kind) && !document.is_disabled(node)
}

/// Uma linha de uma lista de opções.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    /// A opção, ou nada se for o nome de um grupo.
    pub option: Option<usize>,
    pub is_off: bool,
    /// Está dentro de um grupo.
    pub is_inner: bool,
}

/// O que se vê numa lista de opções: os grupos e o que têm dentro.
pub fn rows(document: &Document, list: usize) -> Vec<Row> {
    let has = |node: usize, name: &str| document.nodes[node].attribute(name).is_some();
    let all = document.inside(list).into_iter().filter(|node| !has(*node, "hidden"));
    all.filter_map(|node| {
        let element = &document.nodes[node];
        let group = element.parent.filter(|parent| document.nodes[*parent].name == "optgroup");
        let label = || element.attribute("label").filter(|label| !label.is_empty()).map(ToString::to_string);
        match &element.name[..] {
            "optgroup" => Some(Row { label: label()?, option: None, is_off: true, is_inner: false }),
            "option" => Some(Row { label: label().unwrap_or_else(|| document.text(node)), option: Some(node), is_off: has(node, "disabled") || group.is_some_and(|group| has(group, "disabled")), is_inner: group.is_some() }),
            _ => None,
        }
    })
    .collect()
}

/// O nome da opção escolhida numa lista fechada.
pub fn chosen_label(document: &Document, values: &Values, list: usize) -> String {
    let now = value(document, values, list).text;
    let chosen = options_of(document, list).find(|option| option_value(document, *option) == now);
    chosen.map_or(now, |option| document.nodes[option].attribute("label").map_or_else(|| document.text(option), ToString::to_string))
}

/// O que se manda de uma opção.
pub fn option_value(document: &Document, option: usize) -> String {
    document.nodes[option].attribute("value").map_or_else(|| document.text(option), ToString::to_string)
}

/// As opções de um `select`: o que se vê e o que se manda.
pub fn options(document: &Document, node: usize) -> Vec<(String, String)> {
    options_of(document, node)
        .map(|index| {
            let label = document.text(index);
            let value = document.nodes[index].attribute("value").map_or_else(|| label.clone(), ToString::to_string);
            (label, value)
        })
        .collect()
}

/// O que um campo tem: o que lá se escreveu ou, se ninguém lhe mexeu, o que a página diz.
pub fn value(document: &Document, values: &Values, index: usize) -> Value {
    if let Some(value) = values.get(&index) {
        return value.clone();
    }
    let node = &document.nodes[index];
    let text = match field(document, index) {
        None => String::new(),
        Some(Field::Area) => node.children.iter().map(|child| &document.nodes[*child].text[..]).collect(),
        Some(kind @ (Field::Choice | Field::List)) => {
            let has = |option: &usize, name: &str| document.nodes[*option].attribute(name).is_some();
            let chosen = options_of(document, index).filter(|option| has(option, "selected")).last();
            // Uma lista fechada tem sempre uma escolhida.
            let first = || options_of(document, index).find(|option| !has(option, "disabled")).or_else(|| options_of(document, index).next());
            chosen.or_else(|| first().filter(|_| kind == Field::Choice)).map_or(String::new(), |option| option_value(document, option))
        }
        Some(Field::Check | Field::Radio) => node.attribute("value").unwrap_or("on").to_string(),
        Some(Field::Number | Field::Range | Field::Color | Field::Moment(_)) => super::fields::tidy(document, index, node.attribute("value").unwrap_or("")),
        Some(_) => node.attribute("value").unwrap_or("").to_string(),
    };
    Value { text, on: node.attribute(if node.name == "option" { "selected" } else { "checked" }).is_some() }
}

fn options_of(document: &Document, node: usize) -> impl Iterator<Item = usize> + '_ {
    document.inside(node).into_iter().filter(|index| document.nodes[*index].name == "option")
}

/// Se esta opção é a escolhida, ou uma delas, quando se podem escolher várias.
pub fn is_chosen(document: &Document, values: &Values, option: usize) -> bool {
    let mut at = document.nodes[option].parent;
    while let Some(outer) = at.filter(|outer| document.nodes[*outer].name != "select") {
        at = document.nodes[outer].parent;
    }
    match at {
        Some(list) if document.nodes[list].attribute("multiple").is_none() => {
            let now = value(document, values, list).text;
            let place = options(document, list).into_iter().position(|(_, value)| value == now);
            place.is_some_and(|place| options_of(document, list).nth(place) == Some(option))
        }
        _ => value(document, values, option).on,
    }
}

/// Marca uma opção redonda, e desmarca as outras do mesmo grupo.
pub fn choose(document: &Document, values: &mut Values, node: usize) {
    let of = |node: usize| (document.form(node), document.nodes[node].attribute("name"));
    let group = of(node);
    for other in document.inside(0) {
        if other != node && field(document, other) == Some(Field::Radio) && group.1.is_some() && of(other) == group {
            let text = value(document, values, other).text;
            values.insert(other, Value { text, on: false });
        }
    }
    let text = value(document, values, node).text;
    values.insert(node, Value { text, on: true });
}

/// O que se manda ao servidor, no formato dos endereços. `pressed` é o botão usado.
pub fn encode_form(document: &Document, values: &Values, form: usize, pressed: Option<usize>) -> String {
    let mut out = String::new();
    for index in document.inside(0) {
        let node = &document.nodes[index];
        let value = value(document, values, index);
        let counts = match field(document, index) {
            Some(Field::Check | Field::Radio) => value.on,
            Some(Field::Submit) => pressed == Some(index),
            Some(Field::Button | Field::Bar | Field::Gauge) | None => false,
            Some(_) => true,
        };
        let Some(name) = node.attribute("name").filter(|name| !name.is_empty()) else { continue };
        if !counts || document.is_disabled(index) || document.form(index) != Some(form) {
            continue;
        }
        let mut add = |text: &str| {
            if !out.is_empty() {
                out.push('&');
            }
            encode(name, &mut out);
            out.push('=');
            encode(text, &mut out);
        };
        if node.name == "select" && node.attribute("multiple").is_some() {
            let chosen = options_of(document, index).zip(options(document, index)).filter(|(option, _)| is_chosen(document, values, *option));
            chosen.for_each(|(_, (_, text))| add(&text));
        } else if field(document, index) == Some(Field::List) && !options_of(document, index).any(|option| is_chosen(document, values, option)) {
            // Uma lista aberta pode não ter nada escolhido, e aí não manda nada.
        } else {
            add(&value.text);
        }
    }
    out
}

pub fn encode(text: &str, out: &mut String) {
    for byte in text.bytes() {
        match byte {
            b' ' => out.push('+'),
            b'-' | b'.' | b'_' | b'*' => out.push(byte.into()),
            _ if byte.is_ascii_alphanumeric() => out.push(byte.into()),
            _ => out.push_str(&alloc::format!("%{byte:02X}")),
        }
    }
}

/// O tamanho das imagens que já chegaram. Zero por zero são as que nunca vão chegar.
pub type Sizes = BTreeMap<usize, (i32, i32)>;

/// O espaço à volta de uma página sem estilo.
pub const MARGIN: i32 = 20;
/// As linhas muito compridas cansam a vista.
pub const MAX_WIDTH: i32 = 860;

/// O que vem escrito dentro de um endereço `data:`.
pub fn unpack(link: &str) -> Option<Vec<u8>> {
    let (kind, text) = link.strip_prefix("data:")?.split_once(',')?;
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        let digit = |byte: u8| char::from(byte).to_digit(16).map(|digit| digit as u8);
        let mut after = rest.clone();
        match (byte, after.next().and_then(digit), after.next().and_then(digit)) {
            (b'%', Some(high), Some(low)) => {
                bytes.push(high << 4 | low);
                rest = after;
            }
            _ => bytes.push(byte),
        }
    }
    if !kind.trim_end().ends_with("base64") {
        return Some(bytes);
    }
    // Cada letra vale seis bits.
    let (mut out, mut bits, mut count) = (Vec::with_capacity(bytes.len() * 3 / 4), 0u32, 0);
    for byte in bytes {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ if byte.is_ascii_whitespace() => continue,
            _ => return None,
        };
        (bits, count) = (bits << 6 | u32::from(value), count + 6);
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

pub fn is_space(letter: char) -> bool {
    matches!(letter, ' ' | '\n' | '\t' | '\r' | '\u{c}')
}

/// Arruma a página numa janela deste tamanho, com as folhas de estilo que já chegaram.
/// Devolve também o aspeto de cada etiqueta.
pub fn arrange(document: &Document, sizes: &Sizes, styles: &mut Styles, now: Now<'_>, view: View) -> Layout {
    let looks = styles.looks(document, now, view);
    dressed(document, sizes, looks, !styles.is_dressed, view)
}

fn dressed(document: &Document, sizes: &Sizes, mut looks: Looks, is_paper: bool, view: View) -> Layout {
    let Some(root) = boxes::build(document, &looks, sizes) else { return Layout::default() };
    let mut layout = layout::arrange(document, &root, &looks.trims, view, is_paper);
    layout.looks = core::mem::take(&mut looks.own);
    layout.extras = looks;
    layout
}

/// Passou o tempo: arruma outra vez, se algo se mexeu. Quase tudo fica como estava.
pub fn step(document: &Document, sizes: &Sizes, styles: &mut Styles, now: Now<'_>, view: View, layout: &mut Layout) -> bool {
    let mut looks = core::mem::take(&mut layout.extras);
    looks.own = core::mem::take(&mut layout.looks);
    let change = styles.step(document, &mut looks, now, view);
    if let Change::All = change {
        *layout = dressed(document, sizes, looks, !styles.is_dressed, view);
        return true;
    }
    layout.looks = core::mem::take(&mut looks.own);
    layout.extras = looks;
    let Change::Bent(all) = change else { return false };
    for (node, look) in all {
        for bend in layout.bends.iter_mut().filter(|bend| bend.node == Some(node)) {
            (bend.matrix, bend.opacity, bend.veil) = (look.warp().unwrap_or(bend.matrix), look.opacity, look.veil.clone());
        }
    }
    true
}

/// Onde está um nó na folha: o retângulo que tem lá dentro tudo o que é dele.
pub fn place(document: &Document, layout: &Layout, node: usize) -> Option<Area> {
    let inner = layout.bend_of(document, node);
    if let Some(area) = layout.places.get(&node) {
        return Some(layout.seen(*area, bend::NEAR, inner, 0));
    }
    let all: BTreeSet<usize> = document.inside(node).into_iter().collect();
    let mine = layout.items.iter().filter(|item| all.contains(&item.source) && (item.w, item.h) != (0, 0));
    let mine: Vec<&Item> = mine.collect();
    // Um sítio com nome não ocupa lugar nenhum, mas está em algum lado.
    let mark = layout.items.iter().find(|item| item.kind == Kind::Anchor && item.node == Some(node)).filter(|_| mine.is_empty());
    let edges = mine.into_iter().chain(mark).map(|item| (item.x, item.y, item.x + item.w, item.y + item.h));
    let (x, y, right, bottom) = edges.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
    Some(layout.seen(Area { x, y, w: right - x, h: bottom - y }, bend::NEAR, inner, 0))
}

/// O que está desenhado por cima de tudo neste sítio da folha.
pub fn top(layout: &Layout, x: i32, y: i32) -> Option<&Item> {
    let hit = |item: &&Item| {
        // Nas letras não é preciso acertar tanto.
        let slack = if matches!(item.kind, Kind::Text { .. }) { 3 } else { 0 };
        let Some((x, y)) = layout.inside(item.bend, x, y) else { return false };
        let is_seen = item.clip.is_none_or(|clip| clip.has(x, y));
        is_seen && (item.x..item.x + item.w).contains(&x) && (item.y - slack..item.y + item.h + slack).contains(&y)
    };
    layout.order.iter().rev().map(|at| &layout.items[*at as usize]).find(hit)
}

/// A etiqueta mais de dentro que está neste sítio da folha.
pub fn at(document: &Document, layout: &Layout, x: i32, y: i32) -> Option<usize> {
    let hit = uncovered_at(document, layout, x, y);
    match modal(document) {
        Some(modal) if !hit.is_some_and(|hit| document.is_inside(hit, modal)) => Some(modal),
        _ => hit,
    }
}

/// A janela que a página abriu por cima de tudo: o que está por trás não responde.
pub fn modal(document: &Document) -> Option<usize> {
    let turn = |node: usize| document.nodes[node].attribute(MODAL)?.parse::<u32>().ok();
    (0..document.nodes.len()).filter_map(|node| Some((turn(node)?, node))).filter(|(_, node)| document.is_inside(*node, 0)).max().map(|(_, node)| node)
}

fn uncovered_at(document: &Document, layout: &Layout, x: i32, y: i32) -> Option<usize> {
    let item = top(layout, x, y);
    if let Some(item) = item.filter(|item| !matches!(item.kind, Kind::Fill(_) | Kind::Panel(_))) {
        return if matches!(item.kind, Kind::Field(_)) { item.node } else { Some(item.source) };
    }
    // Num sítio vazio, a caixa mais de dentro que lá está, mas só das que estão nesta.
    let depth = |node: usize, from: Option<usize>| {
        let (mut at, mut count) = (node, 0);
        while Some(at) != from {
            match document.nodes[at].parent {
                Some(parent) => (at, count) = (parent, count + 1),
                None => return from.is_none().then_some(count),
            }
        }
        Some(count)
    };
    let from = item.map(|item| item.source);
    let is_here = |node: usize, area: &Area| layout.inside(layout.bend_of(document, node), x, y).is_some_and(|(x, y)| area.has(x, y));
    let inside = layout.places.iter().filter(|(node, area)| is_here(**node, area)).filter_map(|(node, _)| Some((depth(*node, from)?, *node)));
    inside.max().map(|(_, node)| node).or(from)
}

pub fn button_label(document: &Document, index: usize) -> String {
    let node = &document.nodes[index];
    // Os que só têm um desenho dizem o que são a quem não o vê.
    let said = || ["aria-label", "title"].iter().find_map(|name| node.attribute(name)).unwrap_or("").trim().to_string();
    if node.name == "button" {
        return Some(document.text(index)).filter(|text| !text.is_empty()).unwrap_or_else(said);
    }
    let usual = if field(document, index) == Some(Field::Submit) { "Enviar" } else { "" };
    node.attribute("value").or(node.attribute("alt")).unwrap_or(usual).trim().to_string()
}

/// O que se escreve num botão.
pub fn drawn_label(document: &Document, index: usize) -> String {
    let node = &document.nodes[index];
    // As três riscas que abrem o menu costumam ser um desenho, que aqui não se vê.
    let is_menu = node.name == "button" && node.attribute("class").is_some_and(|class| ["toggler", "burger", "menu-toggle", "nav-toggle"].iter().any(|part| class.contains(part)));
    if is_menu && document.text(index).is_empty() { String::from("☰") } else { button_label(document, index) }
}

/// Um bocado de texto encontrado: o item da página onde está, de que letra a que letra, e
/// que número tem esta vez. Um que apanhe várias palavras tem vários bocados.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub item: usize,
    pub from: usize,
    pub to: usize,
    pub number: usize,
}

/// Um sítio no texto da página: o item, e quantas letras dele ficam para trás.
pub type Spot = (usize, usize);

/// O sítio do texto mais perto deste ponto da página.
pub fn spot(layout: &Layout, x: i32, y: i32) -> Option<Spot> {
    let away = |from: i32, size: i32, at: i32| (from - at).max(at - from - size).max(0);
    let texts = layout.items.iter().enumerate().filter_map(|(index, item)| match &item.kind {
        Kind::Text { text, set, .. } => Some((index, item, text, set)),
        _ => None,
    });
    // Primeiro a linha, e só depois o sítio dela.
    let (index, item, text, set) = texts.min_by_key(|(_, item, ..)| (away(item.y - 2, item.h + 4, y), away(item.x, item.w, x)))?;
    let column = match y {
        _ if y < item.y - item.h => 0,
        _ if y > item.y + 2 * item.h => usize::MAX,
        _ => set.nearest(text, (x - item.x) as f32),
    };
    Some((index, column.min(text.chars().count())))
}

/// A palavra que está neste sítio.
pub fn word(layout: &Layout, (index, column): Spot) -> (Spot, Spot) {
    let Some(Item { kind: Kind::Text { text, .. }, .. }) = layout.items.get(index) else { return ((index, column), (index, column)) };
    let letters: Vec<char> = text.chars().collect();
    let column = column.min(letters.len());
    let from = letters[..column].iter().rposition(|letter| !letter.is_alphanumeric()).map_or(0, |at| at + 1);
    let to = letters[column..].iter().position(|letter| !letter.is_alphanumeric()).map_or(letters.len(), |at| column + at);
    ((index, from), (index, to))
}

/// De que letra a que letra deste item vai o que está entre dois sítios.
pub fn covered(index: usize, count: usize, from: Spot, to: Spot) -> (usize, usize) {
    let start = if index == from.0 { from.1 } else { 0 };
    let end = if index == to.0 { to.1.min(count) } else { count };
    if (from.0..=to.0).contains(&index) { (start.min(end), end) } else { (0, 0) }
}

/// O que separa isto do que está antes: nada, um espaço, outra coluna ou outra linha.
pub fn between(last: &Item, item: &Item) -> &'static str {
    let size = if let Kind::Text { size, .. } = item.kind { size } else { item.h.min(24) };
    let beside = last.y < item.y + item.h.max(1) && item.y < last.y + last.h.max(1) && last.x + last.w <= item.x;
    match item.x - last.x - last.w {
        _ if beside && item.before == "\t" => "\t",
        0 if beside => "",
        gap if beside && gap < size => " ",
        _ if beside => "\t",
        _ if item.before == "\t" => "\n",
        _ if item.before == "\n" && item.y - last.y - last.h > size * 5 / 8 => "\n\n",
        _ => item.before,
    }
}

/// O texto entre dois sítios, com as linhas como a página as quis. As colunas das tabelas
/// ficam separadas por tabulações, como a Folha as percebe.
pub fn text_between(layout: &Layout, from: Spot, to: Spot) -> String {
    let mut out = String::new();
    let mut last: Option<&Item> = None;
    for (index, item) in layout.items.iter().enumerate().take(to.0.saturating_add(1)).skip(from.0) {
        let Kind::Text { text, .. } = &item.kind else { continue };
        out.push_str(last.map_or("", |last| between(last, item)));
        let (start, end) = covered(index, text.chars().count(), from, to);
        out.extend(text.chars().take(end).skip(start));
        last = Some(item);
    }
    out
}

/// Procura na página, sem ligar a maiúsculas nem a mudanças de linha.
pub fn find(layout: &Layout, wanted: &str) -> Vec<Mark> {
    let small = |letter: char| letter.to_lowercase().next().unwrap_or(letter);
    let wanted: Vec<char> = wanted.split_whitespace().collect::<Vec<_>>().join(" ").chars().map(small).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    // Todas as letras da página, cada uma com o sítio de onde veio.
    let mut letters: Vec<(char, usize, usize)> = Vec::new();
    let mut last: Option<&Item> = None;
    for (index, item) in layout.items.iter().enumerate() {
        let Kind::Text { text, .. } = &item.kind else { continue };
        // Duas palavras que não se tocam têm um espaço no meio.
        let touches = last.is_some_and(|last| last.y < item.y + item.h && item.y < last.y + last.h && last.x + last.w == item.x);
        let space = (' ', index, 0);
        if !touches {
            letters.push(space);
        }
        letters.extend(text.chars().enumerate().map(|(at, letter)| (if letter.is_whitespace() { ' ' } else { small(letter) }, index, at)));
        last = Some(item);
    }
    letters.dedup_by(|next, letter| next.0 == ' ' && letter.0 == ' ');
    let mut marks: Vec<Mark> = Vec::new();
    let (mut at, mut number) = (0, 0);
    while at + wanted.len() <= letters.len() {
        let part = &letters[at..at + wanted.len()];
        if !part.iter().zip(&wanted).all(|(letter, wanted)| letter.0 == *wanted) {
            at += 1;
            continue;
        }
        for (letter, item, place) in part {
            match marks.last_mut().filter(|mark| mark.number == number && mark.item == *item) {
                Some(mark) => mark.to = place + 1,
                // O espaço entre dois itens não está em lado nenhum.
                None if *letter == ' ' => {}
                None => marks.push(Mark { item: *item, from: *place, to: place + 1, number }),
            }
        }
        number += 1;
        at += wanted.len();
    }
    marks
}
