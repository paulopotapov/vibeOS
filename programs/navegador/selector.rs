//! Os seletores do CSS, como `ul.menu > li:first-child a[href]`: percebe-os e diz que nós
//! são os que eles dizem.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::html::Document;
use super::page::{self, Field, Values};
use super::fields;

/// As marcas de uma etiqueta que está por cima da página toda: uma janela que não deixa mexer
/// no resto, e um balão. Com um espaço no nome, nenhuma página os pode escrever.
pub const MODAL: &str = " modal";
pub const POPPED: &str = " popped";

/// O que não está no texto da página: onde está o cursor, por cima de quê está o rato e o que
/// os campos têm.
#[derive(Clone, Copy, Default)]
pub struct Now<'a> {
    pub focus: Option<usize>,
    pub hover: Option<usize>,
    pub active: Option<usize>,
    pub values: Option<&'a Values>,
    /// O relógio, em milésimos, para o que se está a mexer.
    pub time: u64,
}

/// O nó onde está o cursor, o que está debaixo do rato e aquele em que se está a carregar.
pub type Touch = [Option<usize>; 3];

/// Vários, separados por vírgulas: basta um servir.
#[derive(Debug, Clone, PartialEq)]
pub struct Selector(pub Vec<Path>);

/// Do mais de dentro para o mais de fora, cada um com o que o liga ao anterior.
#[derive(Debug, Clone, PartialEq)]
pub struct Path(Vec<(Link, Vec<Part>)>);

/// O que uma regra veste: o nó, ou o que ela inventa antes ou depois do que ele tem dentro.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pseudo {
    None,
    Before,
    After,
    /// O que um campo vazio diz que se escreva nele.
    Hint,
    /// O caminho de uma barra, o que já está cheio dele, e o que se agarra.
    Track,
    Fill,
    Thumb,
    /// O que tapa a página por trás de uma janela dela.
    Backdrop,
}

/// Quantos há.
pub const PSEUDOS: usize = Pseudo::Backdrop as usize + 1;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Link {
    /// Em qualquer sítio lá dentro.
    Inside,
    Child,
    Next,
    After,
}

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Any,
    Name(String),
    Id(String),
    Class(String),
    Attribute { name: String, test: u8, value: String, any_case: bool },
    Is(Selector),
    /// Igual, mas não conta para o peso.
    Where(Selector),
    Not(Selector),
    Has(Selector),
    /// `:nth-child(an+b)`: a, b, se se conta do fim e se só contam os do mesmo nome.
    Nth(i32, i32, bool, bool),
    Empty,
    Root,
    /// O nó onde se começou a procurar.
    Scope,
    Checked,
    Disabled(bool),
    Required,
    Link,
    Focus,
    FocusWithin,
    Hover,
    /// Onde se está a carregar com o rato.
    Active,
    /// Um campo que tem, ou não, o que a página pede.
    Right(bool),
    /// Entre o menor e o maior que se aceita, ou fora disso.
    Within(bool),
    /// Está vazio, a mostrar o que se deve escrever nele.
    Blank,
    /// Uma barra que não diz até onde vai.
    Unsure,
    /// Uma janela da página que está por cima do resto.
    Modal,
    /// Um `details` ou um `dialog` com `open`.
    Open,
    Popped,
    Pseudo(Pseudo),
    /// Os que nunca acontecem aqui, como `:visited`.
    Never,
}

struct Reader<'a> {
    rest: &'a str,
    /// Quantos parênteses estão à volta.
    depth: usize,
}

fn is_name(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '-' | '_' | '\\') || !letter.is_ascii()
}

impl Selector {
    pub fn parse(text: &str) -> Option<Self> {
        let mut reader = Reader { rest: text, depth: 0 };
        reader.selector(false).filter(|_| reader.rest.is_empty())
    }

    pub fn is(&self, document: &Document, node: usize, scope: usize, now: Now<'_>) -> bool {
        self.0.iter().any(|path| path.is(document, node, 0, scope, now))
    }
}

impl Path {
    /// Se serve a este nó, visto de uma folha de estilo.
    pub fn suits(&self, document: &Document, node: usize, now: Now<'_>) -> bool {
        self.is(document, node, 0, 0, now)
    }

    /// Tira o `::before` ou o `::after` do fim.
    pub fn take_pseudo(&mut self) -> Pseudo {
        let Some((_, parts)) = self.0.first_mut() else { return Pseudo::None };
        let Some(Part::Pseudo(pseudo)) = parts.last() else { return Pseudo::None };
        let pseudo = *pseudo;
        parts.pop();
        pseudo
    }

    /// Falso se pede algo que nunca acontece aqui.
    pub fn can_happen(&self) -> bool {
        !self.0.iter().flat_map(|(_, parts)| parts).any(|part| matches!(part, Part::Never | Part::Pseudo(_)))
    }

    /// Pode deixar de servir quando o rato ou o cursor mudam de sítio.
    pub fn is_fickle(&self) -> bool {
        self.0.iter().flat_map(|(_, parts)| parts).any(Part::is_fickle)
    }

    /// Pode deixar de servir quando se escreve num campo.
    pub fn minds_values(&self) -> bool {
        self.0.iter().flat_map(|(_, parts)| parts).any(Part::minds_values)
    }

    /// Se o rato ou o cursor chegarem a este nó, ou saírem dele, pode mudar alguma coisa.
    pub fn minds(&self, document: &Document, node: usize) -> bool {
        let rest = |parts: &[Part]| parts.iter().filter(|part| !part.is_fickle()).all(|part| part.is(document, node, 0, Now::default()));
        self.0.iter().any(|(_, parts)| parts.iter().any(Part::is_fickle) && rest(parts))
    }

    /// Qual manda mais: conta os ids, depois as classes, depois os nomes.
    pub fn weight(&self) -> u32 {
        self.0.iter().flat_map(|(_, parts)| parts).map(Part::weight).sum()
    }

    /// O id, a classe e o nome que o nó tem de ter, se o seletor os disser.
    pub fn key(&self) -> (Option<&str>, Option<&str>, Option<&str>) {
        let mut key = (None, None, None);
        for part in self.0.first().map_or(&[][..], |(_, parts)| parts) {
            match part {
                Part::Id(id) => key.0 = Some(&id[..]),
                Part::Class(class) => key.1 = Some(&class[..]),
                Part::Name(name) => key.2 = Some(&name[..]),
                _ => {}
            }
        }
        key
    }

    fn is(&self, document: &Document, node: usize, at: usize, scope: usize, now: Now<'_>) -> bool {
        let Some((_, parts)) = self.0.get(at) else { return true };
        if !is_element(document, node) || !parts.iter().all(|part| part.is(document, node, scope, now)) {
            return false;
        }
        // O que liga este ao de fora está guardado no de fora.
        let Some((link, _)) = self.0.get(at + 1) else { return true };
        let mut next = node;
        loop {
            let found = match link {
                Link::Inside | Link::Child => document.nodes[next].parent,
                Link::Next | Link::After => before(document, next),
            };
            let Some(found) = found else { return false };
            if self.is(document, found, at + 1, scope, now) {
                return true;
            }
            if matches!(link, Link::Child | Link::Next) {
                return false;
            }
            next = found;
        }
    }
}

fn is_element(document: &Document, node: usize) -> bool {
    let name = &document.nodes[node].name;
    !name.is_empty() && !name.starts_with('#')
}

/// Os irmãos de um nó que são etiquetas, com ele.
fn siblings(document: &Document, node: usize) -> impl DoubleEndedIterator<Item = usize> + '_ {
    let parent = document.nodes[node].parent;
    parent.map(|parent| &document.nodes[parent].children[..]).unwrap_or(&[]).iter().copied().filter(|child| is_element(document, *child))
}

fn before(document: &Document, node: usize) -> Option<usize> {
    siblings(document, node).take_while(|other| *other != node).last()
}

impl Part {
    fn is_fickle(&self) -> bool {
        match self {
            Part::Hover | Part::Active | Part::Focus | Part::FocusWithin => true,
            Part::Is(inside) | Part::Where(inside) | Part::Not(inside) | Part::Has(inside) => inside.0.iter().any(Path::is_fickle),
            _ => false,
        }
    }

    fn weight(&self) -> u32 {
        match self {
            Part::Any | Part::Where(_) | Part::Pseudo(_) => 0,
            Part::Name(_) => 1,
            Part::Id(_) => 1 << 20,
            Part::Is(inside) | Part::Not(inside) | Part::Has(inside) => inside.0.iter().map(Path::weight).max().unwrap_or(0),
            _ => 1 << 10,
        }
    }

    fn is(&self, document: &Document, index: usize, scope: usize, now: Now<'_>) -> bool {
        let node = &document.nodes[index];
        match self {
            Part::Any => true,
            Part::Name(name) => node.name == *name,
            Part::Id(id) => node.attribute("id") == Some(id),
            Part::Class(class) => node.attribute("class").is_some_and(|all| all.split_ascii_whitespace().any(|one| one == class)),
            Part::Attribute { name, test, value, any_case } => node.attribute(name).is_some_and(|own| {
                let (own, value) = if *any_case { (own.to_lowercase(), value.to_lowercase()) } else { (own.to_string(), value.clone()) };
                match test {
                    b'=' => own == value,
                    b'~' => own.split_ascii_whitespace().any(|word| word == value),
                    b'|' => own.strip_prefix(&value[..]).is_some_and(|rest| rest.is_empty() || rest.starts_with('-')),
                    b'^' => !value.is_empty() && own.starts_with(&value[..]),
                    b'$' => !value.is_empty() && own.ends_with(&value[..]),
                    b'*' => !value.is_empty() && own.contains(&value[..]),
                    _ => true,
                }
            }),
            Part::Is(inside) | Part::Where(inside) => inside.is(document, index, scope, now),
            Part::Not(inside) => !inside.is(document, index, scope, now),
            Part::Has(inside) => {
                // Com `+` e `~` procura-se nos irmãos que vêm a seguir, e não lá dentro.
                let is_beside = inside.0.iter().any(|path| path.0.last().is_some_and(|(link, _)| matches!(link, Link::Next | Link::After)));
                let beside = siblings(document, index).skip_while(|other| *other != index).skip(1).filter(|_| is_beside);
                let mut all = document.inside(index).into_iter().skip(1).chain(beside.flat_map(|other| document.inside(other)));
                all.any(|node| inside.is(document, node, index, now))
            }
            Part::Nth(step, first, from_end, same_name) => {
                let same = |other: &usize| !same_name || document.nodes[*other].name == node.name;
                // Sem passo só conta a vaga pedida, e não os irmãos todos: uma lista grande não fica
                // a contar-se a si própria em cada filho.
                if *step == 0 {
                    if *first < 1 {
                        return false;
                    }
                    let skip = *first as usize - 1;
                    let at = if *from_end { siblings(document, index).rev().filter(same).nth(skip) } else { siblings(document, index).filter(same).nth(skip) };
                    return at == Some(index);
                }
                let place = if *from_end {
                    siblings(document, index).rev().filter(same).position(|other| other == index)
                } else {
                    siblings(document, index).filter(same).position(|other| other == index)
                };
                let away = place.map_or(0, |place| place as i32) + 1 - first;
                away % step == 0 && away / step >= 0
            }
            Part::Empty => !node.children.iter().any(|child| is_element(document, *child) || document.nodes[*child].name.is_empty()),
            Part::Root => node.parent == Some(0),
            Part::Scope => index == scope || scope == 0 && node.parent == Some(0),
            Part::Checked => match (&node.name[..], now.values) {
                ("input", Some(values)) => matches!(page::field(document, index), Some(Field::Check | Field::Radio)) && page::value(document, values, index).on,
                ("option", Some(values)) => page::is_chosen(document, values, index),
                _ => node.attribute("checked").is_some() || node.attribute("selected").is_some(),
            },
            Part::Disabled(wanted) => {
                matches!(&node.name[..], "input" | "button" | "select" | "textarea" | "option" | "optgroup" | "fieldset")
                    && document.is_disabled(index) == *wanted
            }
            Part::Required => node.attribute("required").is_some(),
            Part::Link => node.name == "a" && node.attribute("href").is_some(),
            Part::Focus => now.focus == Some(index),
            Part::FocusWithin => now.focus.is_some_and(|focus| document.is_inside(focus, index)),
            Part::Active => now.active.is_some_and(|active| document.is_inside(active, index)),
            Part::Hover => now.hover.is_some_and(|hover| document.is_inside(hover, index)),
            Part::Right(wanted) => match now.values {
                Some(values) if page::field(document, index).is_some() => fields::is_right(document, values, index) == *wanted,
                Some(values) if matches!(&node.name[..], "form" | "fieldset") => document.inside(index).into_iter().all(|inner| fields::is_right(document, values, inner)) == *wanted,
                _ => false,
            },
            Part::Within(wanted) => now.values.is_some_and(|values| fields::is_in_range(document, values, index) == Some(*wanted)),
            Part::Blank => {
                let has_hint = page::field(document, index).is_some_and(Field::is_text) && node.attribute("placeholder").is_some();
                has_hint && now.values.is_some_and(|values| page::value(document, values, index).text.is_empty())
            }
            Part::Unsure => node.name == "progress" && node.attribute("value").is_none(),
            Part::Modal => node.attribute(MODAL).is_some(),
            Part::Open => matches!(&node.name[..], "details" | "dialog") && node.attribute("open").is_some(),
            Part::Popped => node.attribute(POPPED).is_some(),
            Part::Never | Part::Pseudo(_) => false,
        }
    }

    /// Depende do que os campos têm escrito.
    fn minds_values(&self) -> bool {
        match self {
            Part::Right(_) | Part::Within(_) | Part::Blank => true,
            Part::Is(inside) | Part::Where(inside) | Part::Not(inside) | Part::Has(inside) => inside.0.iter().any(Path::minds_values),
            _ => false,
        }
    }
}

impl Reader<'_> {
    fn eat(&mut self, letter: char) -> bool {
        let rest = self.rest.strip_prefix(letter);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    fn space(&mut self) -> bool {
        let before = self.rest.len();
        self.rest = self.rest.trim_start();
        self.rest.len() != before
    }

    /// Um nome, já sem as barras que protegem os sinais: `md\:flex` é `md:flex`.
    fn name(&mut self) -> Option<String> {
        let mut name = String::new();
        let mut letters = self.rest.char_indices();
        let mut end = self.rest.len();
        while let Some((at, letter)) = letters.next() {
            if letter == '\\' {
                let after = &self.rest[at + 1..];
                let digits = after.bytes().take(6).take_while(u8::is_ascii_hexdigit).count();
                if digits == 0 {
                    name.extend(letters.next().map(|(_, letter)| letter));
                    continue;
                }
                name.extend(u32::from_str_radix(&after[..digits], 16).ok().and_then(char::from_u32));
                let space = usize::from(after[digits..].starts_with(' '));
                (0..digits + space).for_each(|_| _ = letters.next());
            } else if is_name(letter) {
                name.push(letter);
            } else {
                end = at;
                break;
            }
        }
        self.rest = &self.rest[end..];
        (!name.is_empty()).then_some(name)
    }

    /// Até ao fim, ou até ao parêntese que fecha. Com `is_relative` pode começar por `>`.
    fn selector(&mut self, is_relative: bool) -> Option<Selector> {
        let mut all = Vec::new();
        loop {
            all.push(self.path(is_relative)?);
            self.space();
            if !self.eat(',') {
                return Some(Selector(all));
            }
        }
    }

    fn path(&mut self, is_relative: bool) -> Option<Path> {
        let mut path: Vec<(Link, Vec<Part>)> = Vec::new();
        self.space();
        if is_relative {
            path.push((Link::Inside, Vec::from([Part::Scope])));
        }
        let mut link = Link::Inside;
        let mut is_first = !is_relative || !self.rest.starts_with(['>', '+', '~']);
        loop {
            if !is_first {
                let spaced = self.space();
                link = match self.rest.chars().next() {
                    Some('>') => Link::Child,
                    Some('+') => Link::Next,
                    Some('~') => Link::After,
                    None | Some(',' | ')') => break,
                    Some(_) if spaced => Link::Inside,
                    Some(_) => return None,
                };
                if link != Link::Inside {
                    self.rest = &self.rest[1..];
                    self.space();
                }
            }
            is_first = false;
            let parts = self.parts()?;
            // Cada ligação fica no de fora, que é quem vem a seguir quando se lê ao contrário.
            if let Some(outer) = path.last_mut() {
                outer.0 = link;
            }
            path.push((Link::Inside, parts));
        }
        let _ = link;
        path.reverse();
        Some(Path(path)).filter(|path| path.0.len() > usize::from(is_relative))
    }

    fn parts(&mut self) -> Option<Vec<Part>> {
        let mut parts = Vec::new();
        loop {
            let part = match self.rest.chars().next() {
                Some('*') => {
                    self.eat('*');
                    Part::Any
                }
                Some('#') => {
                    self.eat('#');
                    Part::Id(self.name()?)
                }
                Some('.') => {
                    self.eat('.');
                    Part::Class(self.name()?)
                }
                Some('[') => self.attribute()?,
                Some(':') => self.special()?,
                Some(letter) if is_name(letter) && parts.is_empty() => Part::Name(self.name()?.to_ascii_lowercase()),
                _ => break,
            };
            parts.push(part);
        }
        (!parts.is_empty()).then_some(parts)
    }

    fn attribute(&mut self) -> Option<Part> {
        self.eat('[');
        self.space();
        // `xlink:href` escreve-se `xlink\:href`, e `*|href` é só `href`.
        let name = self.name()?.to_ascii_lowercase();
        self.space();
        if self.eat(']') {
            return Some(Part::Attribute { name, test: 0, value: String::new(), any_case: false });
        }
        let test = self.rest.bytes().next().filter(|sign| b"=~|^$*".contains(sign))?;
        self.rest = &self.rest[1..];
        if test != b'=' && !self.eat('=') {
            return None;
        }
        self.space();
        let value = match self.rest.chars().next()? {
            quote @ ('"' | '\'') => {
                self.eat(quote);
                let mut value = String::new();
                let mut letters = self.rest.char_indices();
                let end = loop {
                    match letters.next()? {
                        (at, letter) if letter == quote => break at + 1,
                        (_, '\\') => value.extend(letters.next().map(|(_, letter)| letter)),
                        (_, letter) => value.push(letter),
                    }
                };
                self.rest = &self.rest[end..];
                value
            }
            _ => self.name()?,
        };
        self.space();
        let any_case = self.eat('i') || self.eat('I');
        if !any_case {
            self.eat('s');
        }
        self.space();
        self.eat(']').then_some(Part::Attribute { name, test, value, any_case })
    }

    fn special(&mut self) -> Option<Part> {
        self.eat(':');
        let is_element = self.eat(':');
        let name = self.name()?.to_ascii_lowercase();
        // Estes não são nós: só servem às folhas de estilo.
        match &name[..] {
            "before" => return Some(Part::Pseudo(Pseudo::Before)),
            "after" => return Some(Part::Pseudo(Pseudo::After)),
            "placeholder" | "-webkit-input-placeholder" if is_element => return Some(Part::Pseudo(Pseudo::Hint)),
            "-webkit-slider-runnable-track" | "-webkit-progress-bar" | "-webkit-meter-bar" => return Some(Part::Pseudo(Pseudo::Track)),
            "-webkit-progress-value" | "-webkit-meter-optimum-value" => return Some(Part::Pseudo(Pseudo::Fill)),
            "-webkit-slider-thumb" => return Some(Part::Pseudo(Pseudo::Thumb)),
            "backdrop" => return Some(Part::Pseudo(Pseudo::Backdrop)),
            _ if is_element => {
                if self.eat('(') {
                    let (_, rest) = self.rest.split_once(')')?;
                    self.rest = rest;
                }
                return Some(Part::Never);
            }
            _ => {}
        }
        let plain = match &name[..] {
            "first-child" => Part::Nth(0, 1, false, false),
            "last-child" => Part::Nth(0, 1, true, false),
            "first-of-type" => Part::Nth(0, 1, false, true),
            "last-of-type" => Part::Nth(0, 1, true, true),
            "only-child" => return Some(Part::Is(Selector(Vec::from([Path(Vec::from([(Link::Inside, Vec::from([Part::Nth(0, 1, false, false), Part::Nth(0, 1, true, false)]))]))])))),
            "empty" => Part::Empty,
            "root" => Part::Root,
            "scope" => Part::Scope,
            "checked" => Part::Checked,
            "disabled" => Part::Disabled(true),
            "required" => Part::Required,
            "enabled" => Part::Disabled(false),
            "link" | "any-link" => Part::Link,
            "focus" | "focus-visible" => Part::Focus,
            "defined" => Part::Any,
            "hover" => Part::Hover,
            "active" => Part::Active,
            "focus-within" => Part::FocusWithin,
            "valid" => Part::Right(true),
            "invalid" => Part::Right(false),
            "in-range" => Part::Within(true),
            "out-of-range" => Part::Within(false),
            "placeholder-shown" => Part::Blank,
            "indeterminate" => Part::Unsure,
            "modal" => Part::Modal,
            "open" => Part::Open,
            "popover-open" => Part::Popped,
            "visited" | "target" | "first-line" | "first-letter" | "autofill" | "fullscreen" | "host" | "user-invalid" | "user-valid" => Part::Never,
            _ => Part::Empty,
        };
        if !self.eat('(') {
            let is_known = !matches!(plain, Part::Empty) || name == "empty";
            return is_known.then_some(plain);
        }
        if self.depth > 8 {
            return None;
        }
        self.depth += 1;
        let part = match &name[..] {
            "not" => Part::Not(self.selector(false)?),
            "is" | "matches" | "-webkit-any" => Part::Is(self.selector(false)?),
            "where" => Part::Where(self.selector(false)?),
            "has" => Part::Has(self.selector(true)?),
            "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                let (inside, rest) = self.rest.split_once(')')?;
                self.rest = &self.rest[self.rest.len() - rest.len() - 1..];
                let (step, first) = steps(inside)?;
                Part::Nth(step, first, name.contains("last"), name.contains("type"))
            }
            "lang" | "dir" | "host" | "host-context" => {
                let mut open = 1;
                let end = self.rest.find(|letter| {
                    open += i32::from(letter == '(') - i32::from(letter == ')');
                    open == 0
                })?;
                self.rest = &self.rest[end..];
                Part::Never
            }
            _ => return None,
        };
        self.depth -= 1;
        self.space();
        self.eat(')').then_some(part)
    }
}

/// `2n+1`, `odd`, `-n+3`, `4`.
fn steps(text: &str) -> Option<(i32, i32)> {
    let text: String = text.to_ascii_lowercase().split_whitespace().collect();
    let number = |text: &str| match text {
        "" | "+" => Some(1),
        "-" => Some(-1),
        text => text.parse().ok(),
    };
    match &text[..] {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    match text.split_once('n') {
        Some((step, "")) => Some((number(step)?, 0)),
        Some((step, first)) => Some((number(step)?, first.parse().ok()?)),
        None => Some((0, text.parse().ok()?)),
    }
}

impl Document {
    /// Os nós dentro deste que o seletor diz, pela ordem da página.
    pub fn select(&self, from: usize, selector: &Selector, only_first: bool, now: Now<'_>) -> Vec<usize> {
        let mut found = Vec::new();
        for node in self.inside(from).into_iter().skip(1) {
            if selector.is(self, node, from, now) {
                found.push(node);
                if only_first {
                    break;
                }
            }
        }
        found
    }
}
