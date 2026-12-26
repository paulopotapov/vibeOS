//! O que os programas de uma página podem fazer com ela. Aqui estão só as peças pequenas,
//! dadas aos ficheiros de `dom/` num objeto; são eles que fazem delas o `document` que toda a gente conhece.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::audio::hall::Hall;
use super::brush::{self, Canvas};
use super::fields;
use super::html::{Document, COMMENT, FRAGMENT};
use super::http::{Cookies, Url};
use super::js::library;
use super::js::names::Key;
use super::js::machine::{Call, Machine};
use super::js::value::*;
use super::css::{self, Styles, View};
use super::page::{self, Field, Layout, Sizes, Values};
use super::picture::Picture;
use super::selector::{Now, Selector};
use super::framed;
use super::workers::{self, Letter};
use super::{cipher, editable, motion, scrolls, studio};

const DOM: &str = concat!(
    include_str!("dom/events.js"),
    include_str!("dom/nodes.js"),
    include_str!("dom/observers.js"),
    include_str!("dom/elements.js"),
    include_str!("dom/canvas.js"),
    include_str!("dom/fonts.js"),
    include_str!("dom/document.js"),
    include_str!("dom/editing.js"),
    include_str!("dom/motion.js"),
    include_str!("dom/streams.js"),
    include_str!("dom/network.js"),
    include_str!("dom/sockets.js"),
    include_str!("dom/cipher.js"),
    include_str!("dom/audio.js"),
    include_str!("dom/workers.js"),
    include_str!("dom/framed.js"),
    include_str!("dom/extras.js"),
    include_str!("dom/database.js"),
    include_str!("dom/window.js"),
);
/// A espécie dos objetos que são nós da página.
const NODE: u8 = 1;
/// Quanto pode guardar um site em cada um dos dois sítios que tem para isso.
const MAX_STORED: usize = 1 << 20;

/// Como se pede uma coisa que pode ser de outro site.
/// Um pedido de dados a um site, como a página o fez.
#[derive(Debug, PartialEq)]
pub struct Job {
    pub id: f64,
    pub method: String,
    pub address: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub manner: Manner,
    /// 0 nunca vão cookies, 1 só para o próprio site, 2 sempre.
    pub credentials: u8,
    /// 0 segue-se, 1 é um erro, 2 diz-se à página.
    pub redirect: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Manner {
    /// Só vem se o outro site deixar.
    Open,
    /// Vem sempre, mas sem se ver o que lá está.
    Blind,
    /// É para um leitor de som: ouve-se sempre, e a página sabe se lhe pode mexer.
    Sound,
    /// Só o próprio site.
    Same,
    /// Um `WebSocket`.
    Socket,
}

/// Coisas que um programa pede e só o navegador pode fazer, quando o programa parar.
#[derive(Debug, PartialEq)]
pub enum Wish {
    /// Pedir dados a um site. A resposta vai com o mesmo número.
    Ask(Job),
    /// Bytes para mandar por um `WebSocket`, ou, sem eles, desistir do pedido.
    Wire { id: f64, data: Option<Vec<u8>> },
    Open { address: String, is_new: bool },
    Submit { form: usize, pressed: Option<usize> },
    /// Correr um `<script>` que acabou de entrar na página.
    Run(usize),
    /// Ir buscar uma imagem que ainda não está na página.
    Picture(usize),
    /// Mudar só o que está escrito na barra.
    Push { address: String, is_new: bool },
    Travel(i32),
    /// Arranjar um módulo para um `import()` escrito em `from`, e cumprir a promessa.
    Import { name: String, from: String, promise: Ref },
    Say(String),
    /// Passar a página ao papel.
    Print,
    /// Deixa este texto copiado.
    Copy(String),
    /// Abrir o que um campo tem para se escolher.
    Pick(usize),
    /// Um programa ao lado (`workers.rs`), com o texto dele se já cá estava.
    Worker { id: f64, address: String, is_module: bool, name: String, source: Option<String> },
    /// Um recado para outra máquina: 0 é quem criou esta.
    Post { to: f64, letter: Letter },
    Terminate(f64),
    /// Um `importScripts` que pediu o que ainda não cá está.
    Missing(String),
    /// Abrir outra janela do navegador.
    Popup(String),
    /// O que se escreveu de fora numa página em branco que está num `<iframe>`.
    Frame { node: usize, content: framed::Content },
}

/// A página, enquanto os programas mexem nela.
#[derive(Default)]
pub struct World {
    pub document: Document,
    pub values: Values,
    pub sizes: Sizes,
    pub layout: Layout,
    pub styles: Styles,
    /// A arrumação já não é a da página que está em `document`.
    pub is_old: bool,
    /// Algo mudou desde que o navegador olhou.
    pub is_changed: bool,
    /// Quantas vezes mudou, para quem guarda listas saber se ainda valem.
    turn: u32,
    pub focus: Option<usize>,
    pub hover: Option<usize>,
    /// Em que é que se está a carregar com o rato.
    pub active: Option<usize>,
    /// Onde um programa pôs o cursor: em que campo, e quantas letras ficam para trás.
    pub caret: Option<(usize, usize)>,
    /// O que está escolhido, e o cursor de quem escreve num `contenteditable`.
    pub marked: Option<editable::Marked>,
    /// Que horas eram quando os programas começaram a correr, em milésimos.
    pub time: u64,
    /// O tamanho da folha e das letras, e o que se vê dela.
    pub width: i32,
    pub height: i32,
    pub size: i32,
    pub scroll: i32,
    /// Há quem queira saber quando as coisas mudam de sítio ou de tamanho.
    pub is_watching: bool,
    pub address: String,
    pub url: Option<Url>,
    pub cookies: Cookies,
    /// O que o site guarda para depois, e o que guarda só enquanto a janela está aberta.
    pub stored: [BTreeMap<String, String>; 2],
    /// As bases de dados do site, como texto. `database.js` lê-as e volta a escrevê-las.
    pub databases: String,
    /// O que é para depois mudou, e ainda não está no disco.
    pub is_unsaved: bool,
    pub wishes: Vec<Wish>,
    pub random: Option<fn() -> Option<u64>>,
    /// A pessoa acabou de carregar em alguma coisa.
    pub is_gesture: bool,
    /// As folhas dos `<canvas>` em que se pinta, e as imagens inteiras que se podem pintar lá.
    pub easels: BTreeMap<usize, Canvas>,
    pub originals: BTreeMap<usize, Rc<Picture>>,
    /// As imagens feitas pelos programas: o endereço que lhes deram, e elas num `data:`.
    pub lent: BTreeMap<String, String>,
    /// O que a página tem a tocar.
    pub hall: Rc<Hall>,
    /// Há tinta nova em alguma.
    pub is_wet: bool,
    /// Os objetos que já se deram para cada nó, e de quem herdam os de cada etiqueta.
    wrappers: Vec<Option<Ref>>,
    parents: BTreeMap<String, Ref>,
}

impl World {
    fn now(&self) -> Now<'_> {
        Now { focus: self.focus, hover: self.hover, active: self.active, values: Some(&self.values), time: self.time, places: None }
    }

    pub fn new(document: Document) -> Self {
        Self { document, is_old: true, ..Self::default() }
    }

    /// Arruma a página outra vez, se for preciso.
    pub fn settle(&mut self) {
        if core::mem::take(&mut self.is_old) {
            self.arrange();
        } else if self.styles.moves.is_behind() {
            let now = Now { focus: self.focus, hover: self.hover, active: self.active, values: Some(&self.values), time: self.time, places: None };
            let view = self.view();
            if page::step(&self.document, &self.sizes, &mut self.styles, now, view, &mut self.layout) {
                self.layout.hold(self.scroll);
                self.is_changed = true;
            }
        }
    }

    /// De quem herdam os objetos de uma espécie.
    pub fn parent(&self, name: &str) -> Option<Ref> {
        self.parents.get(name).copied()
    }

    pub fn set_parent(&mut self, name: &str, parent: Ref) {
        self.parents.insert(name.to_string(), parent);
    }

    pub fn view(&self) -> View {
        View { width: self.width, height: self.height, size: self.size, is_paper: false }
    }

    pub fn arrange(&mut self) {
        let now = Now { focus: self.focus, hover: self.hover, active: self.active, values: Some(&self.values), time: self.time, places: None };
        let view = self.view();
        self.layout = page::arrange(&self.document, &self.sizes, &mut self.styles, now, view);
        self.layout.hold(self.scroll);
    }

    pub fn touch(&mut self) {
        (self.is_old, self.is_changed) = (true, true);
        self.turn = self.turn.wrapping_add(1);
    }

    /// Um campo que passa a ter outros limites pode ter de mudar o que tem escrito.
    fn retidy(&mut self, node: usize, name: &str) {
        if !matches!(name, "type" | "min" | "max" | "step") || self.document.nodes[node].name != "input" {
            return;
        }
        if let Some(old) = self.values.get(&node) {
            let text = fields::tidy(&self.document, node, &old.text);
            let on = old.on;
            self.values.insert(node, page::Value { text, on });
        }
    }

    /// Onde está um nó na folha: o retângulo que tem lá dentro tudo o que é dele.
    pub fn place(&mut self, node: usize) -> Option<(i32, i32, i32, i32)> {
        self.settle();
        page::place(&self.document, &self.layout, node).map(|area| (area.x, area.y, area.w, area.h))
    }

    fn at(&mut self, x: i32, y: i32) -> Option<usize> {
        self.settle();
        page::at(&self.document, &self.layout, x, y)
    }
}

/// A página de um destes objetos.
pub fn world(machine: &mut Machine) -> &mut World {
    // Só quem não tem página nenhuma é que não a tem aqui.
    let host = machine.host.get_or_insert_with(|| Box::new(World::new(Document::parse(""))));
    if !host.is::<World>() {
        *host = Box::new(World::new(Document::parse("")));
    }
    host.downcast_mut::<World>().unwrap_or_else(|| unreachable!())
}

/// O objeto de um nó: sempre o mesmo, que as páginas guardam coisas neles.
pub fn wrap(machine: &mut Machine, node: usize) -> Value {
    let page = world(machine);
    if let Some(Some(known)) = page.wrappers.get(node) {
        return (*known).into();
    }
    let element = &mut page.document.nodes[node];
    element.is_known = true;
    let name = &element.name[..];
    let is_element = !name.is_empty() && !name.starts_with('#');
    let name = match name {
        "" if node == 0 => "#document",
        "" => "#text",
        name => name,
    };
    let parent = page.parents.get(name).or_else(|| page.parents.get(if is_element { "*" } else { "#" })).copied();
    let parent = parent.unwrap_or(machine.known[0]);
    let object = machine.add(Class::Host { kind: NODE, id: node }, parent);
    let page = world(machine);
    if page.wrappers.len() <= node {
        page.wrappers.resize(node + 1, None);
    }
    page.wrappers[node] = Some(object);
    // Enquanto houver página, há objetos.
    machine.roots.push(object.into());
    object.into()
}

fn maybe(machine: &mut Machine, node: Option<usize>) -> Value {
    node.map_or(Value::Null, |node| wrap(machine, node))
}

/// Uma lista com os objetos destes nós.
pub fn list_of(machine: &mut Machine, nodes: Vec<usize>) -> Value {
    let nodes = nodes.into_iter().map(|node| wrap(machine, node)).collect();
    machine.list(nodes).into()
}

pub fn node_of(machine: &Machine, value: &Value) -> Option<usize> {
    match machine.heap[value.object()?].class {
        Class::Host { kind: NODE, id } => Some(id),
        _ => None,
    }
}

pub fn maybe_node(machine: &Machine, call: &Call, at: usize) -> Option<usize> {
    node_of(machine, &machine.argument(call, at))
}

pub fn node(machine: &mut Machine, call: &Call, at: usize) -> Answer<usize> {
    maybe_node(machine, call, at).ok_or_else(|| machine.type_error(if at == 0 { "Illegal invocation" } else { "parameter is not of type 'Node'" }))
}

pub fn text(machine: &mut Machine, call: &Call, at: usize) -> Answer<String> {
    Ok(machine.text_argument(call, at)?.show())
}

fn show(text: &str) -> Value {
    text.into()
}

fn selector(machine: &mut Machine, call: &Call, at: usize) -> Answer<Selector> {
    let text = text(machine, call, at)?;
    Selector::parse(&text).ok_or_else(|| machine.error(super::js::machine::Proto::SyntaxError, format!("'{text}' is not a valid selector")))
}

/// O irmão que está `step` sítios à frente.
fn beside(page: &World, node: usize, step: isize) -> Option<usize> {
    let siblings = &page.document.nodes[page.document.nodes[node].parent?].children;
    let place = siblings.iter().position(|child| *child == node)?;
    siblings.get(place.checked_add_signed(step)?).copied()
}

const NODES: library::Methods<'static> = &[
    ("parents", 2, |machine, call| {
        let (name, parent) = (text(machine, call, 0)?, machine.argument(call, 1));
        if let Value::Object(parent) = parent {
            machine.roots.push(parent.into());
            world(machine).set_parent(&name, parent);
        }
        Ok(Value::Undefined)
    }),
    ("isNode", 1, |machine, call| Ok(maybe_node(machine, call, 0).is_some().into())),
    ("kind", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let kind = match &world(machine).document.nodes[node].name[..] {
            "" if node == 0 => 9,
            "" => 3,
            COMMENT => 8,
            FRAGMENT => 11,
            "#document" => 9,
            _ => 1,
        };
        Ok(f64::from(kind).into())
    }),
    ("name", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        Ok(show(&world(machine).document.nodes[node].name.clone()))
    }),
    ("text", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        Ok(show(&world(machine).document.nodes[node].text.clone()))
    }),
    ("setText", 2, |machine, call| {
        let (node, text) = (node(machine, call, 0)?, text(machine, call, 1)?);
        let page = world(machine);
        page.document.nodes[node].text = text;
        page.touch();
        Ok(Value::Undefined)
    }),
    ("parent", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let parent = world(machine).document.nodes[node].parent;
        Ok(maybe(machine, parent))
    }),
    ("first", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let child = world(machine).document.nodes[node].children.first().copied();
        Ok(maybe(machine, child))
    }),
    ("last", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let child = world(machine).document.nodes[node].children.last().copied();
        Ok(maybe(machine, child))
    }),
    ("next", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let next = beside(world(machine), node, 1);
        Ok(maybe(machine, next))
    }),
    ("previous", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let previous = beside(world(machine), node, -1);
        Ok(maybe(machine, previous))
    }),
    ("children", 2, |machine, call| {
        let (node, only_elements) = (node(machine, call, 0)?, machine.argument(call, 1).is_true());
        let document = &world(machine).document;
        let is_element = |child: &usize| !document.nodes[*child].name.is_empty() && !document.nodes[*child].name.starts_with('#');
        let children = document.nodes[node].children.iter().copied().filter(|child| !only_elements || is_element(child)).collect();
        Ok(list_of(machine, children))
    }),
    ("insert", 3, |machine, call| {
        let (parent, child, before) = (node(machine, call, 0)?, node(machine, call, 1)?, maybe_node(machine, call, 2));
        let page = world(machine);
        if child == 0 || page.document.is_inside(parent, child) {
            return Ok(false.into());
        }
        // Pôr um nó antes de si próprio é deixá-lo onde está.
        let before = if before == Some(child) { beside(page, child, 1) } else { before };
        page.document.insert(parent, child, before);
        page.touch();
        Ok(true.into())
    }),
    ("remove", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let page = world(machine);
        page.document.detach(node);
        page.touch();
        Ok(Value::Undefined)
    }),
    ("clear", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let page = world(machine);
        page.document.clear(node);
        page.touch();
        Ok(Value::Undefined)
    }),
    ("create", 2, |machine, call| {
        let (name, text) = (text(machine, call, 0)?, text(machine, call, 1)?);
        let document = &mut world(machine).document;
        if !document.has_room() {
            return Err(machine.range_error("Too many nodes in this page"));
        }
        let node = document.create(&name, &text);
        if name == "template" {
            let content = document.create(FRAGMENT, "");
            document.contents.insert(node, content);
        }
        Ok(wrap(machine, node))
    }),
    ("copy", 2, |machine, call| {
        let (node, is_deep) = (node(machine, call, 0)?, machine.argument(call, 1).is_true());
        let copy = world(machine).document.copy(node, is_deep);
        Ok(wrap(machine, copy))
    }),
    ("content", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let content = world(machine).document.contents.get(&node).copied();
        Ok(maybe(machine, content))
    }),
    ("inside", 2, |machine, call| {
        let (Some(node), Some(outer)) = (maybe_node(machine, call, 0), maybe_node(machine, call, 1)) else { return Ok(false.into()) };
        Ok(world(machine).document.is_inside(node, outer).into())
    }),
    ("place", 1, |machine, call| {
        // O nome de um site só com letras simples, ou nada se não servir.
        let name = machine.text_argument(call, 0)?.show();
        Ok(super::http::plain_name(&name).map_or(Value::Null, |name| name[..].into()))
    }),
    ("turn", 0, |machine, _| Ok(f64::from(world(machine).turn).into())),
    ("order", 2, |machine, call| {
        // Qual vem primeiro na página: -1, 0 ou 1.
        let (a, b) = (node(machine, call, 0)?, node(machine, call, 1)?);
        let path = |document: &Document, node: usize| {
            let mut path = Vec::new();
            let mut at = Some(node);
            while let Some(node) = at {
                let parent = document.nodes[node].parent;
                path.push(parent.and_then(|parent| document.nodes[parent].children.iter().position(|child| *child == node)).unwrap_or(0));
                at = parent;
            }
            path.reverse();
            path
        };
        let document = &world(machine).document;
        Ok(f64::from(path(document, a).cmp(&path(document, b)) as i8).into())
    }),
];

const ATTRIBUTES: library::Methods<'static> = &[
    ("get", 2, |machine, call| {
        let (node, name) = (node(machine, call, 0)?, machine.text_argument(call, 1)?);
        let attributes = &world(machine).document.nodes[node].attributes;
        Ok(attributes.iter().find(|(other, _)| name.is(other)).map_or(Value::Null, |(_, value)| show(value)))
    }),
    ("put", 3, |machine, call| {
        let (node, name, value) = (node(machine, call, 0)?, text(machine, call, 1)?, text(machine, call, 2)?);
        let page = world(machine);
        let attributes = &mut page.document.nodes[node].attributes;
        match attributes.iter_mut().find(|(other, _)| *other == name) {
            Some((_, old)) if *old == value => return Ok(Value::Undefined),
            Some((_, old)) => *old = value,
            None => attributes.push((name.clone(), value)),
        }
        page.retidy(node, &name);
        page.touch();
        Ok(Value::Undefined)
    }),
    ("drop", 2, |machine, call| {
        let (node, name) = (node(machine, call, 0)?, text(machine, call, 1)?);
        let page = world(machine);
        page.document.nodes[node].attributes.retain(|(other, _)| *other != name);
        page.retidy(node, &name);
        page.touch();
        Ok(Value::Undefined)
    }),
    ("names", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let names = world(machine).document.nodes[node].attributes.iter().map(|(name, _)| name).filter(|name| !name.starts_with(' ')).map(|name| show(name)).collect();
        Ok(machine.list(names).into())
    }),
    ("select", 3, |machine, call| {
        let (node, selector, only_first) = (node(machine, call, 0)?, selector(machine, call, 1)?, machine.argument(call, 2).is_true());
        let page = world(machine);
        let found = page.document.select(node, &selector, only_first, page.now());
        if only_first { Ok(maybe(machine, found.first().copied())) } else { Ok(list_of(machine, found)) }
    }),
    ("is", 2, |machine, call| {
        let (node, selector) = (node(machine, call, 0)?, selector(machine, call, 1)?);
        let page = world(machine);
        Ok(selector.is(&page.document, node, node, page.now()).into())
    }),
    ("closest", 2, |machine, call| {
        let (node, selector) = (node(machine, call, 0)?, selector(machine, call, 1)?);
        let page = world(machine);
        let mut at = Some(node);
        while let Some(outer) = at.filter(|outer| !selector.is(&page.document, *outer, node, page.now())) {
            at = page.document.nodes[outer].parent;
        }
        Ok(maybe(machine, at))
    }),
    ("html", 2, |machine, call| {
        let (node, is_outer) = (node(machine, call, 0)?, machine.argument(call, 1).is_true());
        Ok(show(&world(machine).document.html(node, is_outer)))
    }),
    ("read", 2, |machine, call| {
        let (node, source) = (node(machine, call, 0)?, text(machine, call, 1)?);
        let page = world(machine);
        page.document.read(&source, node);
        page.touch();
        Ok(Value::Undefined)
    }),
    ("complete", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        world(machine).document.complete(node);
        Ok(Value::Undefined)
    }),
    ("inner", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let document = &world(machine).document;
        let all = document.inside(node).into_iter().filter(|index| document.nodes[*index].name.is_empty());
        let text: String = all.map(|index| &document.nodes[index].text[..]).collect();
        Ok(show(&text))
    }),
];

const FIELDS: library::Methods<'static> = &[
    ("value", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let page = world(machine);
        let value = page::value(&page.document, &page.values, node).text;
        Ok(show(&value))
    }),
    ("setValue", 2, |machine, call| {
        let (node, text) = (node(machine, call, 0)?, text(machine, call, 1)?);
        let page = world(machine);
        let text = fields::tidy(&page.document, node, &text);
        let mut value = page::value(&page.document, &page.values, node);
        if value.text != text {
            value.text = text;
            page.values.insert(node, value);
            page.is_changed = true;
            // Há folhas de estilo que olham para o que está escrito.
            if page.styles.minds_values() {
                page.touch();
            }
        }
        Ok(Value::Undefined)
    }),
    ("count", 2, |machine, call| {
        // O número que um texto vale neste campo, também quando é uma data.
        let (node, text) = (node(machine, call, 0)?, text(machine, call, 1)?);
        let count = page::field(&world(machine).document, node).and_then(|kind| fields::count(kind, &text));
        Ok(count.unwrap_or(f64::NAN).into())
    }),
    ("express", 2, |machine, call| {
        // O contrário.
        let node = node(machine, call, 0)?;
        let number = machine.argument(call, 1);
        let number = machine.to_number(&number)?;
        let kind = page::field(&world(machine).document, node);
        Ok(show(&kind.filter(|_| number.is_finite()).map_or(String::new(), |kind| if let Field::Moment(_) = kind { fields::text_of(kind, number, &[]) } else { number.to_string() })))
    }),
    ("stepped", 2, |machine, call| {
        let node = node(machine, call, 0)?;
        let by = machine.argument(call, 1);
        let by = machine.to_number(&by)?;
        let page = world(machine);
        let text = fields::stepped(&page.document, &page.values, node, by);
        Ok(text.map_or(Value::Null, |text| show(&text)))
    }),
    ("limits", 1, |machine, call| {
        // O menor, o maior, o passo e de onde se contam os passos.
        let node = node(machine, call, 0)?;
        let limits = fields::limits(&world(machine).document, node);
        let one = |limit: Option<f64>| limit.unwrap_or(f64::NAN).into();
        Ok(machine.list(Vec::from([one(limits.least), one(limits.most), one(limits.step), limits.base.into()])).into())
    }),
    ("steer", 2, |machine, call| {
        // Um programa pôs o cursor antes desta letra.
        let node = node(machine, call, 0)?;
        let at = machine.argument(call, 1);
        let at = machine.to_number(&at)?;
        world(machine).caret = Some((node, at as usize));
        Ok(Value::Undefined)
    }),
    ("pick", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        world(machine).wishes.push(Wish::Pick(node));
        Ok(Value::Undefined)
    }),
    ("on", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let page = world(machine);
        Ok(page::value(&page.document, &page.values, node).on.into())
    }),
    ("setOn", 2, |machine, call| {
        let (node, on) = (node(machine, call, 0)?, machine.argument(call, 1).is_true());
        let page = world(machine);
        if on && page::field(&page.document, node) == Some(Field::Radio) {
            page::choose(&page.document, &mut page.values, node);
        } else {
            let mut value = page::value(&page.document, &page.values, node);
            value.on = on;
            page.values.insert(node, value);
        }
        // Há páginas em que marcar uma caixa abre um menu.
        page.touch();
        Ok(Value::Undefined)
    }),
    ("forget", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let page = world(machine);
        page.values.remove(&node);
        page.is_changed = true;
        Ok(Value::Undefined)
    }),
    ("options", 1, |machine, call| {
        // O valor de cada opção de um `<select>`.
        let node = node(machine, call, 0)?;
        let options = page::options(&world(machine).document, node).iter().map(|(_, value)| show(value)).collect();
        Ok(machine.list(options).into())
    }),
    ("form", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let form = world(machine).document.form(node);
        Ok(maybe(machine, form))
    }),
    ("focus", 1, |machine, call| {
        let node = maybe_node(machine, call, 0);
        let page = world(machine);
        (page.focus, page.is_changed) = (node, true);
        Ok(Value::Undefined)
    }),
    ("focused", 0, |machine, _| {
        let focus = world(machine).focus;
        Ok(maybe(machine, focus))
    }),
];

const PLACES: library::Methods<'static> = &[
    ("loadedSheet", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let page = world(machine);
        let loaded = page.document.is_inside(node, 0) && css::wanted(&page.document, node).is_some();
        Ok(if loaded { page.styles.loaded(node).map_or(Value::Null, |href| href.into()) } else { Value::Null })
    }),
    ("box", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let page = world(machine);
        let scroll = page.scroll;
        let place = page.place(node).map(|(x, y, w, h)| [x, y - scroll, w, h]);
        Ok(place.map_or(Value::Null, |place| machine.list(place.iter().map(|number| f64::from(*number).into()).collect()).into()))
    }),
    // O aspeto de um nó: o que uma propriedade vale, ou nada se não se seguir.
    ("look", 2, |machine, call| {
        let (node, name) = (node(machine, call, 0)?, text(machine, call, 1)?);
        let page = world(machine);
        page.settle();
        let look = page.layout.looks.get(node).cloned().flatten();
        let Some(look) = look else { return Ok(if name == "display" { "none".into() } else { Value::Null }) };
        if name.starts_with("--") {
            return Ok(look.letters.names.get(&name[..]).map_or(Value::Null, |value| value[..].into()));
        }
        Ok(look.show(&name).map_or(Value::Null, |value| value[..].into()))
    }),
    ("media", 1, |machine, call| {
        let text = text(machine, call, 0)?;
        let view = world(machine).view();
        Ok(css::media(&text, &view).into())
    }),
    ("supports", 1, |machine, call| {
        let text = text(machine, call, 0)?;
        Ok(css::supports_all(&text).into())
    }),
    ("natural", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let (w, h) = world(machine).sizes.get(&node).copied().unwrap_or((0, 0));
        Ok(machine.list(Vec::from([f64::from(w).into(), f64::from(h).into()])).into())
    }),
    ("at", 2, |machine, call| {
        let (x, y) = (machine.number_argument(call, 0)? as i32, machine.number_argument(call, 1)? as i32);
        let page = world(machine);
        let scroll = page.scroll;
        let found = page.at(x, y + scroll);
        Ok(maybe(machine, found))
    }),
    ("view", 0, |machine, _| {
        let page = world(machine);
        page.settle();
        let view = [page.width, page.height, page.scroll, page.layout.height.max(page.height)];
        Ok(machine.list(view.iter().map(|number| f64::from(*number).into()).collect()).into())
    }),
    ("scroll", 1, |machine, call| {
        let y = machine.number_argument(call, 0)?;
        let page = world(machine);
        page.settle();
        let scroll = (y as i32).clamp(0, (page.layout.height - page.height).max(0));
        page.is_changed |= scroll != page.scroll;
        page.scroll = scroll;
        page.layout.hold(scroll);
        Ok(Value::Undefined)
    }),
];

const OUTSIDE: library::Methods<'static> = &[
    ("ask", 8, |machine, call| {
        let (id, method, address) = (machine.number_argument(call, 0)?, text(machine, call, 1)?, text(machine, call, 2)?);
        let headers = machine.argument(call, 3);
        let mut pairs = Vec::new();
        for pair in machine.items(&headers)? {
            let pair = machine.items(&pair)?;
            let [name, value] = &pair[..] else { continue };
            pairs.push((machine.to_text(name)?.show(), machine.to_text(value)?.show()));
        }
        let body = machine.argument(call, 4);
        let body = match machine.read_bytes(&body) {
            Some(bytes) => Some(bytes),
            None if body.is_nothing() => None,
            None => Some(machine.to_text(&body)?.show().into_bytes()),
        };
        let manner = match &machine.text_argument(call, 5)?.show()[..] {
            "no-cors" => Manner::Blind,
            "sound" => Manner::Sound,
            "same-origin" => Manner::Same,
            "websocket" => Manner::Socket,
            _ => Manner::Open,
        };
        let credentials = match &machine.text_argument(call, 6)?.show()[..] {
            "omit" => 0,
            "include" => 2,
            _ => 1,
        };
        let redirect = match &machine.text_argument(call, 7)?.show()[..] {
            "error" => 1,
            "manual" => 2,
            _ => 0,
        };
        world(machine).wishes.push(Wish::Ask(Job { id, method, address, headers: pairs, body, manner, credentials, redirect }));
        Ok(Value::Undefined)
    }),
    ("transmit", 2, |machine, call| {
        let id = machine.number_argument(call, 0)?;
        let data = machine.argument(call, 1);
        let data = machine.read_bytes(&data);
        world(machine).wishes.push(Wish::Wire { id, data });
        Ok(Value::Undefined)
    }),
    ("open", 2, |machine, call| {
        let (address, is_new) = (text(machine, call, 0)?, machine.argument(call, 1).is_true());
        world(machine).wishes.push(Wish::Open { address, is_new });
        Ok(Value::Undefined)
    }),
    ("submit", 2, |machine, call| {
        let (form, pressed) = (node(machine, call, 0)?, maybe_node(machine, call, 1));
        world(machine).wishes.push(Wish::Submit { form, pressed });
        Ok(Value::Undefined)
    }),
    ("run", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        world(machine).wishes.push(Wish::Run(node));
        Ok(Value::Undefined)
    }),
    ("picture", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        world(machine).wishes.push(Wish::Picture(node));
        Ok(Value::Undefined)
    }),
    ("lend", 2, |machine, call| {
        let (address, data) = (text(machine, call, 0)?, text(machine, call, 1)?);
        let lent = &mut world(machine).lent;
        if data.is_empty() {
            lent.remove(&address);
        } else {
            lent.insert(address, data);
        }
        Ok(Value::Undefined)
    }),
    ("push", 2, |machine, call| {
        let (address, is_new) = (text(machine, call, 0)?, machine.argument(call, 1).is_true());
        let page = world(machine);
        page.address = address.clone();
        page.url = Url::parse(&address);
        page.wishes.push(Wish::Push { address, is_new });
        Ok(Value::Undefined)
    }),
    ("travel", 1, |machine, call| {
        let steps = machine.number_argument(call, 0)?;
        world(machine).wishes.push(Wish::Travel(steps as i32));
        Ok(Value::Undefined)
    }),
    ("say", 1, |machine, call| {
        let text = text(machine, call, 0)?;
        world(machine).wishes.push(Wish::Say(text));
        Ok(Value::Undefined)
    }),
    ("print", 0, |machine, _| {
        world(machine).wishes.push(Wish::Print);
        Ok(Value::Undefined)
    }),
    ("log", 1, |machine, call| {
        let text = text(machine, call, 0)?;
        machine.complaints.push(text);
        Ok(Value::Undefined)
    }),
    ("preview", 1, |machine, call| {
        let value = machine.argument(call, 0);
        Ok(show(&machine.preview(&value)))
    }),
    ("address", 0, |machine, _| Ok(show(&world(machine).address.clone()))),
    ("cookies", 0, |machine, _| {
        let page = world(machine);
        Ok(show(&page.url.as_ref().map_or(String::new(), |url| page.cookies.shown(url))))
    }),
    ("setCookie", 1, |machine, call| {
        let line = text(machine, call, 0)?;
        let page = world(machine);
        if let Some(url) = &page.url {
            page.cookies.learn(url, &line, false);
        }
        Ok(Value::Undefined)
    }),
    ("stored", 1, |machine, call| {
        let which = machine.argument(call, 0).is_true();
        let keys = world(machine).stored[usize::from(which)].keys().map(|key| show(key)).collect();
        Ok(machine.list(keys).into())
    }),
    ("recall", 2, |machine, call| {
        let (which, key) = (machine.argument(call, 0).is_true(), text(machine, call, 1)?);
        Ok(world(machine).stored[usize::from(which)].get(&key).map_or(Value::Null, |value| show(value)))
    }),
    ("store", 3, |machine, call| {
        let (which, key, value) = (machine.argument(call, 0).is_true(), text(machine, call, 1)?, text(machine, call, 2)?);
        let page = world(machine);
        let stored = &mut page.stored[usize::from(which)];
        let size: usize = stored.iter().map(|(key, value)| key.len() + value.len()).sum();
        let has_room = size + key.len() + value.len() <= MAX_STORED;
        if has_room && stored.get(&key) != Some(&value) {
            page.is_unsaved |= !which;
            stored.insert(key, value);
        }
        Ok(has_room.into())
    }),
    ("unstore", 2, |machine, call| {
        let (which, key) = (machine.argument(call, 0).is_true(), text(machine, call, 1)?);
        let page = world(machine);
        page.is_unsaved |= page.stored[usize::from(which)].remove(&key).is_some() && !which;
        Ok(Value::Undefined)
    }),
    ("databases", 0, |machine, _| Ok(show(&world(machine).databases.clone()))),
    ("keepDatabases", 1, |machine, call| {
        let text = text(machine, call, 0)?;
        let page = world(machine);
        if page.databases != text {
            page.databases = text;
            page.is_unsaved = true;
        }
        Ok(Value::Undefined)
    }),
    ("random", 0, |machine, _| {
        // Trinta e dois bits a sério, dos do sistema.
        let Some(random) = world(machine).random.and_then(|random| random()) else {
            return Ok(Value::Undefined);
        };
        Ok(f64::from(random as u32).into())
    }),
    ("encode", 1, |machine, call| {
        let text = text(machine, call, 0)?;
        Ok(machine.bytes(text.into_bytes()).into())
    }),
    ("bytes", 1, |machine, call| {
        // Uma cópia dos bytes, ou `null` se não os tiver.
        let bytes = machine.argument(call, 0);
        Ok(machine.read_bytes(&bytes).map_or(Value::Null, |bytes| machine.bytes(bytes).into()))
    }),
    ("decode", 2, |machine, call| {
        let (bytes, label) = (machine.argument(call, 0), text(machine, call, 1)?.to_ascii_lowercase());
        let bytes = machine.read_bytes(&bytes).unwrap_or_default();
        let text = match &label[..] {
            "latin1" | "iso-8859-1" | "windows-1252" | "ascii" => bytes.iter().map(|byte| char::from(*byte)).collect(),
            _ => String::from_utf8_lossy(&bytes).into_owned(),
        };
        Ok(show(&text))
    }),
];

/// Uma máquina com o `document` e o resto. Devolve também o objeto por onde o navegador
/// fala com os programas.
pub fn start(floor: usize, clock: fn() -> f64, zone: fn(u64) -> u64, page: World) -> (Machine, Ref) {
    let mut machine = library::new(floor);
    (machine.clock, machine.zone) = (clock, zone);
    machine.random = page.random.and_then(|random| random()).unwrap_or(0x5eed) | 1;
    machine.host = Some(Box::new(page));
    machine.host_hooks = Some(super::js::objects::Hooks { get: form_field, set: |_, _, _, _| Ok(false), delete: |_, _, _| Ok(false), keys: |_, _| Ok(None) });
    let bridge = machine.object();
    machine.roots.push(bridge.into());
    for methods in [NODES, ATTRIBUTES, FIELDS, PLACES, OUTSIDE, motion::BRIDGE, scrolls::BRIDGE, brush::BRIDGE, studio::BRIDGE, workers::BRIDGE, framed::BRIDGE, editable::BRIDGE, cipher::BRIDGE] {
        machine.set_methods(bridge, methods);
    }
    let made = machine.eval("vibeOS", DOM).and_then(|install| {
        let root = machine.quick(wrap_root, Vec::new());
        machine.call(&install, &Value::Undefined, &[bridge.into(), root])
    });
    if let Err(thrown) = made {
        machine.complain(&thrown);
    }
    if let Ok(refused) = machine.get_named(bridge, "refused") {
        machine.roots.push(refused.clone());
        machine.refused = refused;
    }
    machine.importer = Some(|machine, name, code| {
        let promise = machine.promise();
        machine.roots.push(promise.into());
        let from = code.source.name.clone();
        world(machine).wishes.push(Wish::Import { name: name.show(), from, promise });
        Ok(promise.into())
    });
    machine.temps.clear();
    (machine, bridge)
}

/// O próprio documento: só se pede depois de se dizer de quem herda.
fn wrap_root(machine: &mut Machine, _: &Call) -> Answer {
    Ok(wrap(machine, 0))
}

/// Chama uma das funções que os ficheiros de `dom/` deixaram para o navegador.
pub fn ask(machine: &mut Machine, bridge: Ref, name: &str, arguments: &[Value]) -> Answer {
    let function = machine.get_named(bridge, name)?;
    machine.call(&function, &Value::Undefined, arguments)
}

/// Num `<form>`, um campo com o nome de uma propriedade passa-lhe à frente, como nos outros
/// navegadores: é assim que quem limpa HTML (DOMPurify) dá por um formulário armadilhado.
fn form_field(machine: &mut Machine, object: Ref, key: Key) -> Answer<Option<Value>> {
    let Class::Host { kind: NODE, id } = machine.heap[object].class else { return Ok(None) };
    if world(machine).document.nodes[id].name != "form" {
        return Ok(None);
    }
    let Value::Text(name) = machine.key_text(key) else { return Ok(None) };
    let name = name.show();
    let nodes = &world(machine).document.nodes;
    let mut waiting = nodes[id].children.clone();
    // Se forem vários, quem os junta numa lista é o JavaScript.
    let mut found = None;
    while let Some(node) = waiting.pop() {
        let element = &nodes[node];
        if matches!(&element.name[..], "input" | "select" | "textarea" | "button" | "img" | "fieldset" | "output" | "object")
            && !name.is_empty()
            && (element.attribute("name") == Some(&name[..]) || element.attribute("id") == Some(&name[..]))
        {
            if found.is_some() {
                return Ok(None);
            }
            found = Some(node);
        }
        waiting.extend_from_slice(&element.children);
    }
    Ok(found.map(|node| wrap(machine, node)))
}

/// O texto de um programa que está escrito na página.
pub fn source(document: &Document, node: usize) -> String {
    document.nodes[node].children.iter().map(|child| document.nodes[*child].text.to_string()).collect()
}
