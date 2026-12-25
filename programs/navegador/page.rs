//! Decide onde fica cada coisa de uma página: parte o texto em linhas, faz as listas,
//! as tabelas e os formulários. Não sabe desenhar.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::html::{is_block, Document, Node};

pub mod colors {
    pub const PAPER: u32 = 0xfbfbfd;
    pub const TEXT: u32 = 0x23262f;
    pub const DIM: u32 = 0x6d7385;
    pub const LINK: u32 = 0x4a3fd0;
    pub const CODE: u32 = 0x8a3b62;
    pub const BOX: u32 = 0xeef0f5;
    pub const LINE: u32 = 0xd3d7e2;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text { text: String, size: i32, bold: bool, color: u32, struck: bool },
    /// Um retângulo de uma cor.
    Fill(u32),
    Dot,
    /// Uma imagem, pelo nó dela.
    Picture(usize),
    /// Um campo de um formulário.
    Field,
    /// Um sítio com nome, para onde uma ligação pode saltar.
    Anchor,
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
}

#[derive(Default)]
pub struct Layout {
    pub items: Vec<Item>,
    pub width: i32,
    pub height: i32,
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
    Check,
    Radio,
    Choice,
    /// Manda o formulário.
    Submit,
    /// Um botão que só faz algo se a página tiver programas.
    Button,
    Hidden,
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
            _ => Field::Text,
        },
        "textarea" => Field::Area,
        "select" => Field::Choice,
        "button" => match node.attribute("type") {
            Some(kind) if !kind.eq_ignore_ascii_case("submit") => Field::Button,
            _ => Field::Submit,
        },
        _ => return None,
    })
}

/// Um campo onde se pode escrever.
pub fn is_writable(document: &Document, node: usize) -> bool {
    let is_free = ["readonly", "disabled"].iter().all(|name| document.nodes[node].attribute(name).is_none());
    is_free && matches!(field(document, node), Some(Field::Text | Field::Secret | Field::Area))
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
        Some(Field::Choice) => {
            let is_chosen = |option: &usize| document.nodes[*option].attribute("selected").is_some();
            let chosen = options_of(document, index).position(|option| is_chosen(&option)).unwrap_or(0);
            options(document, index).into_iter().nth(chosen).map_or(String::new(), |(_, value)| value)
        }
        Some(Field::Check | Field::Radio) => node.attribute("value").unwrap_or("on").to_string(),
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
            Some(Field::Button) | None => false,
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

#[derive(Clone, Copy, PartialEq)]
struct Style {
    size: i32,
    bold: bool,
    color: u32,
    struck: bool,
    /// O nó da ligação onde isto está.
    link: Option<usize>,
    source: usize,
    /// Os espaços e as linhas contam como estão escritos.
    exact: bool,
    centered: bool,
}

/// Um bocado da linha que se está a encher.
struct Piece {
    x: i32,
    w: i32,
    h: i32,
    node: Option<usize>,
    source: usize,
    kind: Kind,
}

/// Cada letra tem metade da altura de largura.
fn width(text: &str, size: i32) -> i32 {
    text.chars().count() as i32 * (size / 2)
}

/// O tamanho das imagens que já chegaram. Zero por zero são as que nunca vão chegar.
pub type Sizes = BTreeMap<usize, (i32, i32)>;

struct Flow<'a> {
    document: &'a Document,
    sizes: &'a Sizes,
    items: Vec<Item>,
    left: i32,
    right: i32,
    y: i32,
    line: Vec<Piece>,
    /// O `before` do que está nesta linha.
    before: &'static str,
    x: i32,
    /// Há um espaço por pôr antes da próxima palavra.
    space: bool,
    /// O espaço que tem de ficar antes da próxima linha.
    gap: i32,
    /// Onde começa a caixa em que se está.
    top: i32,
    style: Style,
    /// Quantas listas estão à volta.
    lists: usize,
    /// Quantas etiquetas estão à volta.
    depth: usize,
    /// O texto normal desta página.
    base: i32,
    /// Quantas tabelas estão à volta desta.
    tables: usize,
    /// O mais à direita que algo chegou.
    widest: i32,
}

const MARGIN: i32 = 20;
/// Mais fundo do que isto não se mostra: a pilha não é infinita.
const MAX_DEPTH: usize = 220;
/// As linhas muito compridas cansam a vista.
const MAX_WIDTH: i32 = 860;

/// Arruma a página numa folha desta largura, com letras deste tamanho.
pub fn arrange(document: &Document, sizes: &Sizes, page_width: i32, base: i32) -> Layout {
    let room = (page_width - 2 * MARGIN).clamp(60, MAX_WIDTH);
    let left = (page_width - room) / 2;
    let style = Style { size: base, bold: false, color: colors::TEXT, struck: false, link: None, source: 0, exact: false, centered: false };
    let mut flow = Flow {
        document,
        sizes,
        items: Vec::new(),
        left,
        right: left + room,
        y: MARGIN,
        top: MARGIN,
        lists: 0,
        depth: 0,
        line: Vec::new(),
        before: "\n",
        x: left,
        space: false,
        gap: 0,
        style,
        base,
        tables: 0,
        widest: 0,
    };
    flow.node(0);
    flow.finish_line();
    Layout { items: flow.items, width: page_width, height: flow.y + 2 * MARGIN }
}

/// A etiqueta mais de dentro que está neste sítio da folha.
pub fn at(layout: &Layout, x: i32, y: i32) -> Option<usize> {
    let hit = |item: &&Item| (item.x..item.x + item.w).contains(&x) && (item.y - 3..item.y + item.h + 3).contains(&y);
    let item = layout.items.iter().rev().find(hit)?;
    if item.kind == Kind::Field { item.node } else { Some(item.source) }
}

impl Flow<'_> {
    fn children(&mut self, node: usize) {
        let document = self.document;
        if self.depth > MAX_DEPTH {
            return;
        }
        self.depth += 1;
        document.nodes[node].children.iter().for_each(|child| self.node(*child));
        self.depth -= 1;
    }

    /// Garante pelo menos este espaço antes do que vier a seguir.
    fn space_out(&mut self, gap: i32) {
        self.finish_line();
        // O primeiro parágrafo de uma caixa não precisa de se afastar do cimo dela.
        if self.y != self.top {
            self.gap = self.gap.max(gap);
        }
    }

    /// O que vem a seguir é o princípio de uma caixa.
    fn begin_here(&mut self) {
        self.start_line();
        self.top = self.y;
    }

    /// Um bloco com espaço à volta e afastado da margem.
    fn block(&mut self, node: usize, gap: i32, indent: i32) {
        self.space_out(gap);
        let before = (self.left, self.right);
        // Nunca se aperta tanto que não caiba nada.
        self.left = (self.left + indent).min((self.right - 8 * self.base).max(self.left));
        self.x = self.left;
        self.children(node);
        self.space_out(gap);
        (self.left, self.right) = before;
        self.x = self.left;
    }

    fn node(&mut self, index: usize) {
        let document = self.document;
        let node = &document.nodes[index];
        if node.name.is_empty() {
            if index != 0 {
                return self.text(&node.text);
            }
            return self.children(index);
        }
        let before = self.style;
        let base = self.base;
        if !self.enter(index) {
            return;
        }
        match &node.name[..] {
            "head" | "script" | "style" | "template" | "svg" | "math" | "iframe" | "object" | "video" | "audio" | "canvas" | "map" | "title"
            | "meta" | "link" | "datalist" | "noembed" | "noframes" => {}
            "br" => self.new_line(),
            "wbr" => {}
            "hr" => {
                self.space_out(base / 2);
                self.start_line();
                self.items.push(Item { x: self.left, y: self.y, w: self.right - self.left, h: 1, node: None, source: index, kind: Kind::Fill(colors::LINE), before: "\n" });
                self.y += 1;
                self.gap = base / 2;
            }
            "a" => {
                if node.attribute("href").is_some() {
                    self.style.link = Some(index);
                    self.style.color = colors::LINK;
                }
                let (items, pieces) = (self.items.len(), self.line.len());
                self.children(index);
                // Uma ligação que só tem um desenho que aqui não se vê: fica o nome dela.
                let is_empty = self.line.len() == pieces && !self.items[items..].iter().any(|item| item.kind != Kind::Anchor);
                if let Some(name) = node.attribute("aria-label").or(node.attribute("title")).filter(|_| is_empty && self.style.link.is_some()) {
                    self.text(name);
                }
            }
            "b" | "strong" => {
                self.style.bold = true;
                self.children(index);
            }
            // Não há letras inclinadas: ficam de outra cor.
            "i" | "em" | "cite" | "var" | "dfn" => {
                if self.style.link.is_none() {
                    self.style.color = 0x3f4560;
                }
                self.children(index);
            }
            "code" | "kbd" | "samp" | "tt" => {
                if self.style.link.is_none() && !self.style.exact {
                    self.style.color = colors::CODE;
                }
                self.children(index);
            }
            "small" | "sub" | "sup" => {
                self.style.size = (self.style.size - 3).max(10);
                self.children(index);
            }
            "big" => {
                self.style.size += 3;
                self.children(index);
            }
            "s" | "del" | "strike" => {
                self.style.struck = true;
                self.children(index);
            }
            "q" => {
                self.text("“");
                self.children(index);
                self.text("”");
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = i32::from(node.name.as_bytes()[1] - b'0');
                self.style.size = [base * 2, base * 13 / 8, base * 5 / 4, base + 2, base, base][level as usize - 1];
                self.style.bold = true;
                self.block(index, base * 7 / 8, 0);
            }
            "p" | "dl" | "figure" | "fieldset" | "address" => self.block(index, base * 3 / 4, 0),
            "ul" | "ol" | "menu" => {
                self.style.centered = false;
                let gap = if self.lists > 0 { 0 } else { base / 2 };
                self.lists += 1;
                self.list(index, gap);
                self.lists -= 1;
            }
            // Um item perdido, fora de qualquer lista.
            "li" => self.item(index, None),
            "dt" => {
                self.style.bold = true;
                self.block(index, 0, 0);
            }
            "dd" => self.block(index, 0, 2 * base),
            "blockquote" => {
                self.space_out(base * 3 / 4);
                self.begin_here();
                let (first, top, left) = (self.items.len(), self.y, self.left);
                self.block(index, 0, base * 5 / 4);
                let bar = Item { x: left, y: top, w: 3, h: self.y - top, node: None, source: index, kind: Kind::Fill(colors::LINE), before: "\n" };
                self.items.insert(first, bar);
                self.gap = base * 3 / 4;
            }
            "pre" | "xmp" => {
                self.style.exact = true;
                self.style.centered = false;
                self.space_out(base * 3 / 4);
                self.start_line();
                let (first, top) = (self.items.len(), self.y);
                let (left, right) = (self.left, self.right);
                (self.left, self.right, self.x) = (left + 10, right - 10, left + 10);
                self.y += 8;
                self.children(index);
                // A última linha costuma vir com um Enter a mais.
                self.finish_line();
                self.y += 8;
                (self.left, self.right, self.x) = (left, right, left);
                let area = Item { x: left, y: top, w: right - left, h: self.y - top, node: None, source: index, kind: Kind::Fill(colors::BOX), before: "\n" };
                self.items.insert(first, area);
                self.gap = base * 3 / 4;
            }
            "center" => {
                self.style.centered = true;
                self.block(index, 0, 0);
            }
            "figcaption" | "caption" => {
                self.style.size = (base - 2).max(10);
                self.style.color = colors::DIM;
                self.block(index, 2, 0);
            }
            "table" => self.table(index),
            "img" => {
                if let Some((w, h)) = picture_size(node, self.sizes.get(&index).copied(), self.right - self.left) {
                    // As de um ponto só servem para contar quem passa.
                    if w > 2 && h > 2 {
                        self.add_box(w, h, self.style.link, Kind::Picture(index));
                    }
                    return self.style = before;
                }
                // Sem imagem, fica o que dizem que ela é.
                let text = node.attribute("alt").unwrap_or("").trim();
                if !text.is_empty() {
                    if self.style.link.is_none() {
                        self.style.color = colors::DIM;
                    }
                    self.text(&alloc::format!("[{text}]"));
                }
            }
            "input" | "textarea" | "select" | "button" => self.field(index),
            name if is_block(name) => self.block(index, 0, 0),
            _ => self.children(index),
        }
        self.style = before;
    }

    /// O que qualquer etiqueta pode pedir. Falso se for para não se ver.
    fn enter(&mut self, index: usize) -> bool {
        let node = &self.document.nodes[index];
        let css = node.attribute("style").unwrap_or("").to_ascii_lowercase().replace(' ', "");
        if node.attribute("hidden").is_some() || css.contains("display:none") || css.contains("visibility:hidden") {
            return false;
        }
        if node.attribute("id").is_some() || node.name == "a" && node.attribute("name").is_some() {
            let y = self.y + self.gap;
            self.items.push(Item { x: 0, y, w: 0, h: 0, node: Some(index), source: index, kind: Kind::Anchor, before: "\n" });
        }
        match (css.split_once("text-align:"), node.attribute("align")) {
            (Some((_, align)), _) => self.style.centered = align.starts_with("center"),
            (None, Some(align)) => self.style.centered = align.eq_ignore_ascii_case("center"),
            _ => {}
        }
        self.style.source = index;
        true
    }

    fn list(&mut self, index: usize, gap: i32) {
        let node = &self.document.nodes[index];
        let mut number = (node.name == "ol").then(|| node.attribute("start").and_then(|start| start.trim().parse().ok()).unwrap_or(1i32));
        self.space_out(gap);
        for child in &node.children {
            if self.document.nodes[*child].name != "li" {
                self.node(*child);
                continue;
            }
            self.item(*child, number);
            number = number.map(|number| number.saturating_add(1));
        }
        self.space_out(gap);
    }

    fn item(&mut self, index: usize, number: Option<i32>) {
        let document = self.document;
        // Muitos menus são listas de itens vazios ou escondidos.
        let before = self.style;
        if document.nodes[index].children.is_empty() || !self.enter(index) {
            return;
        }
        let base = self.base;
        self.space_out(base / 8);
        self.begin_here();
        let first = self.items.len();
        let (left, top) = (self.left, self.y);
        self.block(index, base / 8, base * 3 / 2);
        self.style = before;
        // Só leva marca se tiver lá dentro alguma coisa que se veja.
        let Some(line) = self.items[first..].iter().find(|item| item.kind != Kind::Anchor && item.y >= top) else { return };
        let (y, h) = (line.y, line.h);
        let mark = match number {
            None => Item { x: left + base * 3 / 4, y: y + h * 9 / 16, w: 2, h: 0, node: None, source: index, kind: Kind::Dot, before: "\n" },
            Some(number) => {
                let text = alloc::format!("{number}.");
                let w = width(&text, base);
                let kind = Kind::Text { text, size: base, bold: false, color: colors::DIM, struck: false };
                Item { x: (left + base * 5 / 4 - w).max(0), y: y + (h - base).max(0) * 3 / 4, w, h: base, node: None, source: index, kind, before: "\n" }
            }
        };
        self.items.insert(first, mark);
    }

    /// Põe na página o espaço que estava combinado.
    fn start_line(&mut self) {
        self.y += core::mem::take(&mut self.gap);
    }

    /// Passa a linha para a página, com tudo assente à mesma altura.
    fn finish_line(&mut self) {
        self.space = false;
        self.x = self.left;
        if self.line.is_empty() {
            return;
        }
        self.start_line();
        let line = core::mem::take(&mut self.line);
        let end = line.last().map_or(0, |piece| piece.x + piece.w);
        self.widest = self.widest.max(end);
        let shift = if self.style.centered { ((self.right - end) / 2).max(0) } else { 0 };
        let tallest = line.iter().map(|piece| piece.h).max().unwrap_or(0);
        let room = |piece: &Piece| match piece.kind {
            Kind::Text { .. } if self.style.exact => piece.h * 5 / 4,
            Kind::Text { .. } => piece.h * 11 / 8,
            _ => piece.h + 10,
        };
        let height = line.iter().map(room).max().unwrap_or(0);
        // As letras assentam a três quartos da altura delas, as que têm campos ao lado a
        // meio, e as que têm imagens no fundo.
        let quarters = line.iter().map(|piece| match piece.kind {
            Kind::Picture(_) => 4,
            Kind::Field => 2,
            _ => 3,
        });
        let quarters = if quarters.clone().any(|quarters| quarters == 4) { 4 } else { quarters.min().unwrap_or(3) };
        for piece in line {
            let y = self.y + (height - tallest) / 2 + (tallest - piece.h) * quarters / 4;
            self.items.push(Item { x: piece.x + shift, y, w: piece.w, h: piece.h, node: piece.node, source: piece.source, kind: piece.kind, before: self.before });
        }
        self.y += height;
        self.before = "\n";
    }

    /// Acaba uma linha que continua na de baixo.
    fn wrap(&mut self, between: &'static str) {
        self.finish_line();
        self.before = between;
    }

    /// Muda de linha, mesmo que ela esteja vazia.
    fn new_line(&mut self) {
        if self.line.is_empty() {
            self.start_line();
            self.y += self.style.size * 5 / 4;
            self.space = false;
        } else {
            self.finish_line();
        }
    }

    fn text(&mut self, text: &str) {
        if self.style.exact {
            for (number, line) in text.split('\n').enumerate() {
                if number > 0 {
                    self.new_line();
                }
                let line = line.trim_end_matches('\r').replace('\t', "    ");
                self.word(&line);
            }
            return;
        }
        let is_space = |letter: char| matches!(letter, ' ' | '\n' | '\t' | '\r' | '\u{c}');
        self.space |= text.starts_with(is_space);
        for word in text.split(is_space).filter(|word| !word.is_empty()) {
            self.word(word);
            self.space = true;
        }
        if !text.ends_with(is_space) && !text.is_empty() {
            self.space = false;
        }
    }

    /// Junta uma palavra à linha, ou começa outra se já não couber.
    fn word(&mut self, word: &str) {
        let style = self.style;
        let step = style.size / 2;
        let mut rest = word;
        while !rest.is_empty() {
            let space = if self.space && !self.line.is_empty() { step } else { 0 };
            let room = (self.right - self.x - space) / step;
            let count = rest.chars().count() as i32;
            if count > room && !self.line.is_empty() && !style.exact {
                self.wrap(" ");
                continue;
            }
            // Uma palavra maior do que a linha parte-se onde for preciso.
            let taken = count.min(room.max(1)) as usize;
            let end = rest.char_indices().nth(taken).map_or(rest.len(), |(at, _)| at);
            self.add_text(&rest[..end], space > 0);
            rest = &rest[end..];
            if !rest.is_empty() {
                self.wrap("");
            }
        }
    }

    fn add_text(&mut self, new: &str, spaced: bool) {
        let style = self.style;
        let gap = if spaced { style.size / 2 } else { 0 };
        let w = width(new, style.size);
        self.space = false;
        // Se for igual ao que está antes, é o mesmo texto que continua.
        if let Some(Piece { x, w: before, node, source, kind: Kind::Text { text, size, bold, color, struck }, .. }) = self.line.last_mut() {
            if (*node, *source, *size, *bold, *color, *struck) == (style.link, style.source, style.size, style.bold, style.color, style.struck) && *x + *before == self.x {
                if spaced {
                    text.push(' ');
                }
                text.push_str(new);
                *before += gap + w;
                self.x += gap + w;
                return;
            }
        }
        let kind = Kind::Text { text: new.to_string(), size: style.size, bold: style.bold, color: style.color, struck: style.struck };
        self.line.push(Piece { x: self.x + gap, w, h: style.size, node: style.link, source: style.source, kind });
        self.x += gap + w;
    }

    fn field(&mut self, index: usize) {
        let document = self.document;
        let node = &document.nodes[index];
        let letter = self.base / 2;
        let number = |name: &str| node.attribute(name).and_then(|value| value.trim().parse::<i32>().ok());
        let (w, h) = match field(document, index) {
            None | Some(Field::Hidden) => return,
            Some(Field::Text | Field::Secret) => (number("size").unwrap_or(24).clamp(2, 60) * letter + 16, self.base + 12),
            Some(Field::Area) => {
                (number("cols").unwrap_or(40).clamp(10, 100) * letter + 16, number("rows").unwrap_or(3).clamp(1, 20) * (self.base + 4) + 12)
            }
            Some(Field::Check | Field::Radio) => (self.base, self.base),
            Some(Field::Choice) => {
                let longest = options(document, index).iter().map(|(label, _)| label.chars().count()).max().unwrap_or(0);
                (longest.clamp(2, 40) as i32 * letter + 40, self.base + 12)
            }
            Some(Field::Submit | Field::Button) => {
                let label = button_label(document, index);
                if label.is_empty() {
                    return;
                }
                (width(&label, self.base) + 28, self.base + 12)
            }
        };
        self.add_box(w.min(self.right - self.left), h, Some(index), Kind::Field);
    }

    /// Junta à linha algo que não é texto.
    fn add_box(&mut self, w: i32, h: i32, node: Option<usize>, kind: Kind) {
        let space = if self.space && !self.line.is_empty() { self.base / 2 } else { 0 };
        if self.x + space + w > self.right && !self.line.is_empty() {
            self.wrap(" ");
        } else {
            self.x += space;
        }
        self.space = false;
        self.line.push(Piece { x: self.x, w, h, node, source: self.style.source, kind });
        self.x += w;
    }

    fn table(&mut self, index: usize) {
        let rows = self.rows(index);
        let columns = rows.iter().map(|row| row.iter().map(|(_, span)| span).sum::<usize>()).max().unwrap_or(0);
        // Tabelas dentro de tabelas dentro de tabelas: dá demasiado trabalho.
        if columns <= 1 || columns > 50 || self.tables >= 3 {
            return self.block(index, 0, 0);
        }
        self.space_out(self.base / 4);
        for child in &self.document.nodes[index].children {
            if self.document.nodes[*child].name == "caption" {
                self.node(*child);
            }
        }
        self.finish_line();
        self.start_line();
        let gap = self.base;
        let total = self.right - self.left - gap * (columns as i32 - 1);
        let widths = self.column_widths(&rows, columns, total.max(columns as i32 * 8));
        for row in &rows {
            let (mut x, mut column, mut height) = (self.left, 0, 0);
            for (cell, span) in row {
                let last = (column + span).min(columns);
                let w = widths[column..last].iter().sum::<i32>() + gap * (last - column).saturating_sub(1) as i32;
                let (items, h, _) = self.cell(*cell, w);
                let y = self.y;
                self.items.extend(items.into_iter().map(|item| Item { x: item.x + x, y: item.y + y, ..item }));
                self.widest = self.widest.max(x + w);
                height = height.max(h);
                x += w + gap;
                column = last;
            }
            self.y += height + self.base / 4;
        }
        self.gap = self.base / 4;
    }

    /// As linhas de uma tabela: as células, e quantas colunas ocupa cada uma.
    fn rows(&self, table: usize) -> Vec<Vec<(usize, usize)>> {
        let nodes = &self.document.nodes;
        let mut rows = Vec::new();
        let mut waiting: Vec<usize> = nodes[table].children.iter().rev().copied().collect();
        while let Some(index) = waiting.pop() {
            match &nodes[index].name[..] {
                "tbody" | "thead" | "tfoot" | "form" => waiting.extend(nodes[index].children.iter().rev()),
                "tr" => {
                    let cells = nodes[index].children.iter().filter(|cell| matches!(&nodes[**cell].name[..], "td" | "th"));
                    let span = |cell: usize| nodes[cell].attribute("colspan").and_then(|span| span.trim().parse().ok()).unwrap_or(1usize).clamp(1, 50);
                    rows.push(cells.map(|cell| (*cell, span(*cell))).collect());
                }
                _ => {}
            }
        }
        rows
    }

    /// Cada coluna leva o que precisa. Se não chegar para todas, as mais largas cedem.
    fn column_widths(&mut self, rows: &[Vec<(usize, usize)>], columns: usize, total: i32) -> Vec<i32> {
        let (mut wanted, mut least) = (alloc::vec![0; columns], alloc::vec![0; columns]);
        for row in rows {
            let mut column = 0;
            for (cell, span) in row {
                if *span == 1 && column < columns {
                    let (_, _, w) = self.cell(*cell, 4000);
                    wanted[column] = wanted[column].max(w);
                    let longest = self.document.text(*cell).split(' ').map(|word| width(word, self.base)).max().unwrap_or(0);
                    least[column] = least[column].max(longest.min(w).min(total / 2));
                }
                column += span;
            }
        }
        let sum: i32 = wanted.iter().sum();
        if sum <= total {
            return wanted;
        }
        let least_sum: i32 = least.iter().sum();
        if least_sum >= total {
            return least.iter().map(|w| (w * total / least_sum.max(1)).max(8)).collect();
        }
        // O que sobra do mínimo reparte-se conforme o que cada uma ainda queria.
        let (spare, missing) = (i64::from(total - least_sum), i64::from(sum - least_sum).max(1));
        wanted.iter().zip(&least).map(|(wanted, least)| least + (i64::from((wanted - least).max(0)) * spare / missing) as i32).collect()
    }

    /// Arruma uma célula à parte. Devolve também a altura e a largura que ocupou.
    fn cell(&mut self, index: usize, w: i32) -> (Vec<Item>, i32, i32) {
        let mut style = Style { centered: false, ..self.style };
        if self.document.nodes[index].name == "th" {
            style.bold = true;
        }
        let mut inside = Flow {
            document: self.document,
            sizes: self.sizes,
            items: Vec::new(),
            left: 0,
            right: w.max(8),
            y: 0,
            line: Vec::new(),
            before: "\n",
            x: 0,
            space: false,
            gap: 0,
            top: 0,
            lists: 0,
            depth: self.depth + 1,
            style,
            base: self.base,
            tables: self.tables + 1,
            widest: 0,
        };
        if inside.enter(index) {
            inside.children(index);
        }
        inside.finish_line();
        (inside.items, inside.y, inside.widest)
    }
}

/// O tamanho com que uma imagem aparece, se já se souber.
fn picture_size(node: &Node, real: Option<(i32, i32)>, room: i32) -> Option<(i32, i32)> {
    let css = node.attribute("style").unwrap_or("").to_ascii_lowercase().replace(' ', "");
    let asked = |name: &str| {
        let own = css.split(';').find_map(|rule| rule.strip_prefix(name)?.strip_prefix(':')?.strip_suffix("px")?.parse::<f32>().ok());
        own.map(|size| size as i32).or_else(|| node.attribute(name)?.trim().trim_end_matches("px").parse().ok()).filter(|size| (0..=10_000).contains(size))
    };
    if real == Some((0, 0)) {
        return None;
    }
    let (w, h) = match (asked("width"), asked("height"), real) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, Some((real_w, real_h))) => (w, w * real_h / real_w),
        (None, Some(h), Some((real_w, real_h))) => (h * real_w / real_h, h),
        (None, None, real) => real?,
        _ => return None,
    };
    // Se não couber, encolhe toda por igual.
    Some(if w > room { (room, (h * room / w).max(1)) } else { (w, h) })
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
        Kind::Text { text, size, .. } => Some((index, item, text, *size)),
        _ => None,
    });
    // Primeiro a linha, e só depois o sítio dela.
    let (index, item, text, size) = texts.min_by_key(|(_, item, ..)| (away(item.y - 2, item.h + 4, y), away(item.x, item.w, x)))?;
    let column = match y {
        _ if y < item.y - item.h => 0,
        _ if y > item.y + 2 * item.h => usize::MAX,
        _ => ((x - item.x + size / 4) / (size / 2)).max(0) as usize,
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
        0 if beside => "",
        gap if beside && gap < size => " ",
        _ if beside => "\t",
        _ if item.before == "\n" && item.y - last.y - last.h > size * 3 / 4 => "\n\n",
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
