//! As folhas de estilo das páginas: lê as regras, vê quais servem a cada etiqueta e decide o
//! aspeto dela.

use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub mod gradient;
pub mod look;
pub mod moves;
pub mod turn;
pub mod values;
pub mod veil;

use super::faces::{Book, Kit};
use super::html::Document;
use super::page::colors;
use super::selector::{Above, Key, Now, Path, Places, Pseudo, Selector, MODAL, POPPED, PSEUDOS};
use look::{Display, Letters, Look, Names, Vars};
use moves::{Ease, Moves, Source, Told, Track};
use values::{function, length, parts, plain, words, Length, Units};

/// Regras dentro de regras, até aqui.
const MAX_DEPTH: usize = 12;
/// Quantas coisas pode ter uma folha.
const MAX_RULES: usize = 60_000;
/// E quantos passos uma animação.
const MAX_STEPS: usize = 400;
/// O texto a que um valor pode chegar depois de se porem lá as variáveis.
const MAX_VALUE: usize = 8 << 10;

/// De que tamanho é o que se vê e as letras normais.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub width: i32,
    pub height: i32,
    pub size: i32,
    /// É uma folha de papel, e não uma janela.
    pub is_paper: bool,
}

impl View {
    pub fn units(&self, em: f32, root: f32) -> Units {
        Units { em, root, view: (self.width as f32, self.height as f32), zoom: self.size as f32 / 16.0 }
    }
}

/// Um bocado do texto da folha.
type Span = (u32, u32);

struct Declaration {
    name: Span,
    value: Span,
    is_important: bool,
}

struct Rule {
    path: Path,
    pseudo: Pseudo,
    weight: u32,
    /// As declarações dela.
    from: u32,
    to: u32,
    /// O que tem de ser verdade para valer, em `conditions`, e a camada, em `layers`.
    condition: Option<u32>,
    layer: Option<u32>,
}

/// Uma folha de estilo já lida.
#[derive(Default)]
pub struct Sheet {
    text: String,
    /// De onde veio, para os endereços que lá estão.
    base: Rc<str>,
    declarations: Vec<Declaration>,
    rules: Vec<Rule>,
    /// Cada condição tem também de cumprir a de fora.
    conditions: Vec<(Condition, Option<u32>)>,
    layers: Vec<String>,
    /// As animações que descreve.
    frames: Vec<Frames>,
    /// As letras que apresenta, e a condição de cada uma.
    kits: Vec<(Kit, Option<u32>)>,
    /// As variáveis que valem na página toda antes de alguém lhes mexer.
    initial: Vec<(Rc<str>, Rc<str>)>,
    /// Das de cima, as que não passam para o que está dentro (`inherits: false`), com o valor que lá têm.
    private: Vec<(Rc<str>, Option<Rc<str>>)>,
}

/// Os passos de uma animação: em que altura do caminho, e as declarações desse passo.
struct Frames {
    name: String,
    steps: Vec<(f32, u32, u32)>,
    condition: Option<u32>,
}

enum Condition {
    Media(String),
    Fixed(bool),
}

#[derive(Clone, Copy)]
struct Scope<'a> {
    /// O seletor da regra de fora.
    parent: Option<&'a str>,
    condition: Option<u32>,
    layer: Option<u32>,
    depth: usize,
}

/// Até onde vai o próximo destes sinais fora de aspas e parênteses.
fn seek(text: &str, signs: &[u8]) -> Option<usize> {
    let (mut depth, mut quote, mut skip) = (0, 0, false);
    for (at, letter) in text.bytes().enumerate() {
        match letter {
            _ if core::mem::take(&mut skip) => {}
            b'\\' => skip = true,
            // Umas aspas por fechar acabam com a linha.
            _ if quote != 0 => quote = if letter == quote || letter == b'\n' { 0 } else { quote },
            b'"' | b'\'' => quote = letter,
            _ if depth <= 0 && signs.contains(&letter) => return Some(at),
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Onde fecha a chaveta que já se abriu.
fn closing(text: &str) -> usize {
    let (mut depth, mut quote, mut skip) = (1, 0, false);
    for (at, letter) in text.bytes().enumerate() {
        match letter {
            _ if core::mem::take(&mut skip) => {}
            b'\\' => skip = true,
            _ if quote != 0 => quote = if letter == quote || letter == b'\n' { 0 } else { quote },
            b'"' | b'\'' => quote = letter,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return at;
                }
            }
            _ => {}
        }
    }
    text.len()
}

/// Sem os comentários.
fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("/*") {
        out.push_str(before);
        rest = after.split_once("*/").map_or("", |(_, after)| after);
    }
    out.push_str(rest);
    out
}

/// O que uma folha pede logo no princípio: `@import`, com o endereço e as condições.
pub fn imports(text: &str) -> (Vec<(String, String)>, String) {
    let text = clean(text);
    let mut rest = &text[..];
    let mut found = Vec::new();
    loop {
        rest = rest.trim_start();
        let is_other = rest.starts_with("@charset") || rest.starts_with("@layer") && seek(rest, b"{;").is_some_and(|at| rest.as_bytes()[at] == b';');
        if !is_other && !rest.starts_with("@import") {
            return (found, rest.to_string());
        }
        let end = seek(rest, b";").unwrap_or(rest.len());
        let (one, after) = (&rest[..end], rest.get(end + 1..).unwrap_or(""));
        if let Some(wanted) = one.strip_prefix("@import") {
            let mut words = words(wanted).into_iter();
            if let Some(link) = words.next() {
                let link = look::url(link).unwrap_or(link.trim_matches(['"', '\'']));
                found.push((link.to_string(), words.collect::<Vec<_>>().join(" ")));
            }
        }
        rest = after;
    }
}

/// O texto de uma folha pedida por outra, com as condições que a outra pôs.
pub fn wrap_import(text: String, conditions: &str) -> String {
    let mut text = text;
    let mut media = Vec::new();
    for word in words(conditions) {
        match function(word) {
            Some(("layer", name)) => text = format!("@layer {name} {{{text}}}"),
            Some(("supports", inside)) => text = format!("@supports ({inside}) {{{text}}}"),
            _ if word == "layer" => text = format!("@layer sem-nome {{{text}}}"),
            _ => media.push(word),
        }
    }
    if media.is_empty() { text } else { format!("@media {} {{{text}}}", media.join(" ")) }
}

impl Sheet {
    pub fn parse(text: &str, base: &str) -> Self {
        let mut sheet = Sheet { base: base.into(), ..Sheet::default() };
        let mut text = clean(text);
        sheet.rules(&mut text, 0, usize::MAX, Scope { parent: None, condition: None, layer: None, depth: 0 });
        sheet.text = text;
        sheet
    }

    fn rules(&mut self, text: &mut String, from: usize, to: usize, scope: Scope<'_>) {
        let to = to.min(text.len());
        let mut at = from;
        while at < to && self.rules.len() < MAX_RULES {
            let rest = &text[at..to];
            let start = at + (rest.len() - rest.trim_start_matches(|letter: char| letter.is_whitespace() || matches!(letter, ';' | '}')).len());
            // Restos de quando o CSS se escondia dentro de comentários de HTML.
            let start = if text[start..to].starts_with("<!--") || text[start..to].starts_with("-->") { start + if text.as_bytes()[start] == b'<' { 4 } else { 3 } } else { start };
            let Some(end) = seek(&text[start..to], b"{;") else { return };
            let prelude = text[start..start + end].trim().to_string();
            at = start + end + 1;
            if text.as_bytes()[start + end] == b';' {
                self.statement(&prelude, scope);
                continue;
            }
            let end = at + closing(&text[at..to]);
            self.block(text, &prelude, at, end, scope);
            at = end + 1;
        }
    }

    fn statement(&mut self, prelude: &str, scope: Scope<'_>) {
        if let Some(names) = prelude.strip_prefix("@layer") {
            for name in names.split(',') {
                self.layer(name.trim(), scope.layer);
            }
        }
    }

    fn layer(&mut self, name: &str, outer: Option<u32>) -> u32 {
        let name = if name.is_empty() { format!("#{}", self.layers.len()) } else { name.to_string() };
        let name = match outer {
            Some(outer) => format!("{}.{name}", self.layers[outer as usize]),
            None => name,
        };
        let known = self.layers.iter().position(|other| *other == name);
        known.unwrap_or_else(|| {
            self.layers.push(name);
            self.layers.len() - 1
        }) as u32
    }

    fn condition(&mut self, condition: Condition, outer: Option<u32>) -> Option<u32> {
        self.conditions.push((condition, outer));
        Some(self.conditions.len() as u32 - 1)
    }

    fn block(&mut self, text: &mut String, prelude: &str, from: usize, to: usize, scope: Scope<'_>) {
        if scope.depth > MAX_DEPTH {
            return;
        }
        let deeper = Scope { depth: scope.depth + 1, ..scope };
        let Some(rule) = prelude.strip_prefix('@') else { return self.rule(text, prelude, from, to, scope) };
        let (name, rest) = rule.split_at(rule.find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '-').unwrap_or(rule.len()));
        let rest = rest.trim();
        let inner = match name {
            "media" => Scope { condition: self.condition(Condition::Media(rest.to_string()), scope.condition), ..deeper },
            // A largura da caixa onde isto está não se sabe a esta hora: faz-se de conta que é a
            // da página.
            "container" => {
                let test = rest.find('(').map_or("", |at| &rest[at..]);
                Scope { condition: self.condition(Condition::Media(test.to_string()), scope.condition), ..deeper }
            }
            "supports" => {
                let is_known = holds(rest, &supports);
                Scope { condition: self.condition(Condition::Fixed(is_known), scope.condition), ..deeper }
            }
            "layer" => Scope { layer: Some(self.layer(rest, scope.layer)), ..deeper },
            "scope" | "document" | "-moz-document" | "starting-style" => return,
            "property" => {
                let first = self.declarations.len();
                self.declare(text, from, to, deeper);
                let read = |span: Span| &text[span.0 as usize..span.1 as usize];
                let value = self.declarations[first..].iter().find(|one| read(one.name) == "initial-value").map(|one| read(one.value).into());
                let is_private = self.declarations[first..].iter().any(|one| read(one.name) == "inherits" && read(one.value) == "false");
                self.declarations.truncate(first);
                if is_private {
                    self.private.push((rest.into(), value.clone()));
                }
                self.initial.extend(value.map(|value| (rest.into(), value)));
                return;
            }
            "keyframes" | "-webkit-keyframes" => {
                self.frames(text, rest.trim_matches(['"', '\'']), from, to, scope);
                return;
            }
            "font-face" => {
                let first = self.declarations.len();
                self.declare(text, from, to, deeper);
                let read = |span: Span| &text[span.0 as usize..span.1 as usize];
                let find = |name: &str| self.declarations[first..].iter().rev().find(|one| read(one.name) == name).map(|one| read(one.value));
                let kit = kit(find, &self.base);
                self.declarations.truncate(first);
                self.kits.extend(kit.map(|kit| (kit, scope.condition)));
                return;
            }
            // O papel não se usa.
            _ => return,
        };
        match scope.parent {
            // Dentro de uma regra: as declarações são dela.
            Some(_) => self.rule(text, "&", from, to, inner),
            None => self.rules(text, from, to, inner),
        }
    }

    /// `from { ... } 50%, 70% { ... } to { ... }`.
    fn frames(&mut self, text: &mut String, name: &str, from: usize, to: usize, scope: Scope<'_>) {
        let mut steps = Vec::new();
        let mut at = from;
        while at < to && steps.len() < MAX_STEPS {
            let Some(open) = text[at..to].find('{').map(|open| at + open) else { break };
            let end = open + 1 + closing(&text[open + 1..to]);
            let places: Vec<f32> = text[at..open]
                .split(',')
                .filter_map(|place| match place.trim().trim_start_matches(['}', ';']).trim() {
                    "from" => Some(0.0),
                    "to" => Some(1.0),
                    place => place.strip_suffix('%')?.trim().parse::<f32>().ok().map(|place| place / 100.0).filter(|place| (0.0..=1.0).contains(place)),
                })
                .collect();
            let first = self.declarations.len() as u32;
            self.declare(text, open + 1, end, Scope { parent: Some("&"), depth: MAX_DEPTH, ..scope });
            let last = self.declarations.len() as u32;
            steps.extend(places.into_iter().map(|place| (place, first, last)));
            at = end + 1;
        }
        // Se dois disserem o mesmo sítio, vale o que vem depois.
        steps.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.frames.push(Frames { name: name.to_string(), steps, condition: scope.condition });
    }

    fn rule(&mut self, text: &mut String, prelude: &str, from: usize, to: usize, scope: Scope<'_>) {
        let own = match scope.parent {
            None => Cow::Borrowed(prelude),
            Some(parent) => Cow::Owned(
                parts(prelude, b',')
                    .into_iter()
                    .map(|one| if one.contains('&') { one.replace('&', &format!(":is({parent})")) } else { format!(":is({parent}) {one}") })
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        };
        if own.len() > MAX_VALUE * 4 {
            return;
        }
        // Se um dos seletores não se percebe, a regra toda não vale.
        let Some(Selector(paths)) = Selector::parse(own.trim()) else { return };
        let first = self.declarations.len() as u32;
        let rules = self.rules.len();
        for mut path in paths {
            let pseudo = path.take_pseudo();
            if path.can_happen() {
                self.rules.push(Rule { weight: path.weight() + u32::from(pseudo != Pseudo::None), path, pseudo, from: first, to: first, condition: scope.condition, layer: scope.layer });
            }
        }
        let end = self.rules.len();
        self.declare(text, from, to, Scope { parent: Some(&own), ..scope });
        let last = self.declarations_of(first);
        self.rules[rules..end].iter_mut().for_each(|rule| rule.to = last);
    }

    /// As declarações desta regra acabam onde começam as da primeira que está dentro dela.
    fn declarations_of(&self, first: u32) -> u32 {
        let inner = self.rules.iter().rev().take_while(|rule| rule.from >= first).map(|rule| rule.from).filter(|from| *from > first).min();
        inner.unwrap_or(self.declarations.len() as u32)
    }

    /// `nome: valor; nome: valor`, e talvez outras regras pelo meio, que ficam para o fim.
    fn declare(&mut self, text: &mut String, from: usize, to: usize, scope: Scope<'_>) {
        let mut inner = Vec::new();
        let mut at = from;
        while at < to {
            let rest = &text[at..to];
            let start = at + (rest.len() - rest.trim_start_matches(|letter: char| letter.is_whitespace() || letter == ';').len());
            let end = start + seek(&text[start..to], b";{").unwrap_or(to - start);
            let one = &text[start..end];
            if text.as_bytes().get(end) == Some(&b'{') && end < to && !one.starts_with("--") {
                let close = end + 1 + closing(&text[end + 1..to]);
                inner.push((one.trim().to_string(), end + 1, close));
                at = close + 1;
                continue;
            }
            // Uma variável pode ter chavetas lá dentro.
            let end = start + if one.starts_with("--") { variable_end(&text[start..to]) } else { end - start };
            at = end + 1;
            let one = &text[start..end];
            let Some(colon) = one.find(':') else { continue };
            let (name, value) = (one[..colon].trim_end(), &one[colon + 1..]);
            let name = (start as u32, (start + name.len()) as u32);
            let mut value_from = start + colon + 1 + (value.len() - value.trim_start().len());
            let mut value = value.trim();
            let mut is_important = false;
            if let Some((before, _)) = value.rsplit_once('!').filter(|(_, after)| after.trim().eq_ignore_ascii_case("important")) {
                (value, is_important) = (before.trim_end(), true);
            }
            if value.is_empty() {
                value_from = value_from.min(end);
            }
            let value = (value_from as u32, (value_from + value.len()) as u32);
            let is_own = text[name.0 as usize..].starts_with("--");
            if !is_own {
                if let Some(name) = text.get_mut(name.0 as usize..name.1 as usize) {
                    name.make_ascii_lowercase();
                }
            }
            if self.declarations.len() < 4 * MAX_RULES {
                self.declarations.push(Declaration { name, value, is_important });
            }
        }
        for (prelude, from, to) in inner {
            self.block(text, &prelude, from, to, Scope { depth: scope.depth + 1, ..scope });
        }
    }

    fn read(&self, span: Span) -> &str {
        &self.text[span.0 as usize..span.1 as usize]
    }

    /// Se esta condição e todas as de fora são verdade.
    fn applies(&self, condition: Option<u32>, view: &View) -> bool {
        let mut at = condition;
        while let Some(index) = at {
            let (condition, outer) = &self.conditions[index as usize];
            let is_true = match condition {
                Condition::Media(text) => media(text, view),
                Condition::Fixed(is_true) => *is_true,
            };
            if !is_true {
                return false;
            }
            at = *outer;
        }
        true
    }
}

fn variable_end(text: &str) -> usize {
    let mut depth = 0;
    for (at, letter) in text.bytes().enumerate() {
        match letter {
            b'{' | b'(' | b'[' => depth += 1,
            b'}' | b')' | b']' => depth -= 1,
            b';' if depth <= 0 => return at,
            _ => {}
        }
        if depth < 0 {
            return at;
        }
    }
    text.len()
}

/// Uma condição com `and`, `or`, `not` e parênteses. `test` responde às mais simples.
fn holds(text: &str, test: &dyn Fn(&str) -> bool) -> bool {
    fn at_depth(text: &str, test: &dyn Fn(&str) -> bool, depth: usize) -> bool {
        let text = text.replace("and(", "and (").replace(")and", ") and").replace("not(", "not (").replace(")or", ") or");
        let (mut answer, mut is_not, mut is_or) = (None, false, false);
        for word in words(&text) {
            let is_true = match word {
                "and" | "only" => continue,
                "or" => {
                    is_or = true;
                    continue;
                }
                "not" => {
                    is_not = true;
                    continue;
                }
                _ => match word.strip_prefix('(').and_then(|word| word.strip_suffix(')')).map(str::trim) {
                    Some(inside) if depth < MAX_DEPTH && (inside.starts_with('(') || inside.starts_with("not ")) => at_depth(inside, test, depth + 1),
                    Some(inside) => test(inside),
                    None => test(word),
                },
            };
            let is_true = is_true != core::mem::take(&mut is_not);
            answer = Some(match answer {
                None => is_true,
                Some(before) if is_or => before || is_true,
                Some(before) => before && is_true,
            });
        }
        answer.unwrap_or(true)
    }
    at_depth(text, test, 0)
}

/// `@supports (propriedade: valor)`.
pub fn supports(text: &str) -> bool {
    if let Some(("selector", inside)) = function(text) {
        return Selector::parse(inside).is_some();
    }
    let Some((name, value)) = text.split_once(':') else { return false };
    let (name, value) = (name.trim(), value.trim());
    let mut look = Look::new(&Letters::new(16.0, 0));
    name.starts_with("--") || name == "font-size" || look.set(name, value, &View { width: 1000, height: 1000, size: 16, ..View::default() }.units(16.0, 16.0), &"".into()).is_some()
}

/// O que `CSS.supports` responde, com um texto só.
pub fn supports_all(text: &str) -> bool {
    if text.contains('(') { holds(text, &supports) } else { supports(text) }
}

/// Se `@media` isto é verdade nesta janela.
pub fn media(text: &str, view: &View) -> bool {
    let text = text.to_ascii_lowercase();
    let all = parts(&text, b',');
    all.is_empty() || all.into_iter().any(|one| {
        // `not screen and (...)` nega tudo o que vem a seguir.
        match one.strip_prefix("not ").filter(|rest| !rest.trim_start().starts_with('(')) {
            Some(rest) => !holds(rest, &|word| feature(word, view)),
            None => holds(one, &|word| feature(word, view)),
        }
    })
}

fn feature(text: &str, view: &View) -> bool {
    let units = view.units(view.size as f32, view.size as f32);
    let measure = |text: &str| length(text.trim(), &units).and_then(|length| length.of(None)).or_else(|| plain(text.trim()));
    let (width, height) = (view.width as f32, view.height as f32);
    let own = |name: &str| match name.trim() {
        "width" | "device-width" | "inline-size" => Some(width),
        "height" | "device-height" | "block-size" => Some(height),
        "aspect-ratio" => Some(width / height.max(1.0)),
        "resolution" => Some(1.0),
        "color" => Some(8.0),
        _ => None,
    };
    // `(600px <= width < 900px)`.
    if text.contains(['<', '>']) {
        let mut sides: Vec<&str> = Vec::new();
        let mut signs = Vec::new();
        let mut rest = text;
        while let Some(at) = rest.find(['<', '>', '=']) {
            let long = usize::from(rest[at + 1..].starts_with('='));
            sides.push(&rest[..at]);
            signs.push(&rest[at..=at + long]);
            rest = &rest[at + 1 + long..];
        }
        sides.push(rest);
        let value = |text: &str| own(text).or_else(|| measure(text));
        return signs.iter().enumerate().all(|(at, sign)| match (value(sides[at]), value(sides[at + 1])) {
            (Some(a), Some(b)) => match *sign {
                "<" => a < b,
                "<=" => a <= b,
                ">" => a > b,
                ">=" => a >= b,
                _ => a == b,
            },
            _ => false,
        });
    }
    let Some((name, value)) = text.split_once(':') else {
        if matches!(text, "screen" | "print") {
            return view.is_paper == (text == "print");
        }
        return matches!(text, "all" | "hover" | "any-hover" | "pointer" | "any-pointer" | "color" | "width" | "height" | "grid-template" | "prefers-reduced-motion");
    };
    let (name, value) = (name.trim(), value.trim());
    let ratio = || value.split_once('/').and_then(|(a, b)| Some(measure(a)? / measure(b)?)).or_else(|| measure(value));
    if let Some(name) = name.strip_prefix("min-") {
        return own(name).zip(if name == "aspect-ratio" { ratio() } else { measure(value) }).is_some_and(|(own, least)| own >= least);
    }
    if let Some(name) = name.strip_prefix("max-") {
        return own(name).zip(if name == "aspect-ratio" { ratio() } else { measure(value) }).is_some_and(|(own, most)| own <= most);
    }
    match name {
        "width" | "height" => own(name) == measure(value),
        "orientation" => value == if width >= height { "landscape" } else { "portrait" },
        "prefers-color-scheme" => value == "light",
        "prefers-reduced-motion" => value == "reduce",
        "prefers-contrast" | "prefers-reduced-data" | "prefers-reduced-transparency" => value == "no-preference",
        "forced-colors" | "inverted-colors" => value == "none",
        "hover" | "any-hover" => value == "hover",
        "pointer" | "any-pointer" => value == "fine",
        "scripting" => value == "enabled",
        "update" => value == "fast",
        "display-mode" => value == "browser",
        "-webkit-min-device-pixel-ratio" => measure(value).is_some_and(|least| least <= 1.0),
        _ => false,
    }
}

/// Uma regra em uso.
struct Entry {
    sheet: u32,
    rule: u32,
    /// Da menos para a mais importante: de quem é e em que camada está, o peso, e a ordem.
    rank: (u32, u32, u32),
    /// O que os antepassados têm de ter.
    above: [u32; 4],
}

/// As regras que valem agora, arrumadas pelo que o último bocado do seletor pede.
#[derive(Default)]
struct Index {
    entries: Vec<Entry>,
    by_id: BTreeMap<String, Vec<u32>>,
    by_class: BTreeMap<String, Vec<u32>>,
    by_name: BTreeMap<String, Vec<u32>>,
    by_attribute: BTreeMap<String, Vec<u32>>,
    others: Vec<u32>,
    /// As que dependem de onde está o rato ou o cursor.
    fickle: Vec<u32>,
    /// Alguma depende do que os campos têm escrito.
    minds_values: bool,
}

/// O aspeto de cada nó da página. Os que não se veem não têm nenhum.
#[derive(Clone, Default)]
pub struct Looks {
    /// O que está escondido não tem aspeto, a não ser os desenhos.
    pub own: Vec<Option<Rc<Look>>>,
    pub before: BTreeMap<usize, Rc<Look>>,
    pub after: BTreeMap<usize, Rc<Look>>,
    /// O que a página diz dos bocados de um campo.
    pub trims: BTreeMap<usize, Vec<(Pseudo, Rc<Look>)>>,
    /// O tamanho das letras da página, para quem o usa como medida.
    pub root: f32,
    /// Quantos pontos do ecrã vale um da página.
    pub zoom: f32,
}

/// Se o que se está a percorrer se vê, está escondido, ou é um desenho que está escondido.
#[derive(Clone, Copy, PartialEq)]
enum Sight {
    Seen,
    Hidden,
    Drawing,
}

/// As folhas de estilo de uma página.
#[derive(Default)]
pub struct Styles {
    /// As que vieram de fora: o nó do `<link>`, de onde veio, e a folha.
    far: BTreeMap<usize, (String, Rc<Sheet>)>,
    /// As que estão escritas na página, com uma soma do texto para se saber se mudaram.
    near: BTreeMap<usize, (u64, Rc<Sheet>)>,
    /// O que está em `index`.
    used: Vec<(usize, *const Sheet, String)>,
    view: View,
    sheets: Vec<Rc<Sheet>>,
    /// O que as folhas dizem que não passa (`Sheet::private`), tudo junto.
    private: Vec<(Rc<str>, Option<Rc<str>>)>,
    index: Index,
    /// O aspeto de onde tudo começa, o que se decidiu de cada nó, e quantas letras havia.
    first: Option<Rc<Look>>,
    memo: Vec<Option<Memo>>,
    /// As regras que servem a cada nó, e a soma de tudo o que os seletores leem: enquanto for a
    /// mesma, não se procuram outra vez. É o caso quando só muda o texto de um parágrafo.
    matches: Vec<Option<[Vec<u32>; PSEUDOS]>>,
    matched_for: u64,
    loaded: usize,
    /// A página traz estilos dela.
    pub is_dressed: bool,
    /// Está num `<iframe>`, onde uma página sem folhas suas é como nos outros navegadores.
    pub is_framed: bool,
    pub moves: Moves,
    /// As letras que a página trouxe.
    pub book: Book,
}

/// Do que dependeu o aspeto de um nó, da última vez.
struct Memo {
    parent: Rc<Look>,
    own: Vec<u32>,
    root: f32,
    inline: String,
    hints: Vec<(&'static str, String)>,
    look: Rc<Look>,
}

/// A soma do que pode mudar as regras que servem a cada nó. O texto só conta onde os seletores
/// o leem, que é o valor de partida de um campo.
fn page_sum(document: &Document, now: &Now<'_>) -> u64 {
    let mut total = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |value: u64| total = (total.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    let text = |add: &mut dyn FnMut(u64), text: &str| {
        add(text.len() as u64);
        let mut words = text.as_bytes().chunks_exact(8);
        for word in &mut words {
            add(u64::from_le_bytes(word.try_into().unwrap_or_default()));
        }
        add(words.remainder().iter().fold(0, |word, byte| word << 8 | u64::from(*byte)));
    };
    for node in &document.nodes {
        text(&mut add, &node.name);
        add(node.parent.map_or(0, |parent| parent as u64 + 1));
        add(node.form.map_or(0, |form| form as u64 + 1));
        add(node.children.len() as u64);
        node.children.iter().for_each(|child| add(*child as u64));
        add(node.attributes.len() as u64);
        for (name, value) in &node.attributes {
            text(&mut add, name);
            text(&mut add, value);
        }
        if node.name.is_empty() && node.parent.is_some_and(|parent| matches!(&document.nodes[parent].name[..], "textarea" | "option")) {
            text(&mut add, &node.text);
        }
    }
    for node in [now.focus, now.hover, now.active] {
        add(node.map_or(0, |node| node as u64 + 1));
    }
    for (node, value) in now.values.into_iter().flatten() {
        add(*node as u64);
        add(u64::from(value.on));
        text(&mut add, &value.text);
    }
    total
}

fn sum(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3))
}

/// Este nó pede uma folha de estilo que vem de fora.
pub fn wanted(document: &Document, node: usize) -> Option<&str> {
    let element = &document.nodes[node];
    let kinds = element.attribute("rel").filter(|_| element.name == "link")?;
    let is_sheet = kinds.split_ascii_whitespace().any(|kind| kind.eq_ignore_ascii_case("stylesheet")) && !kinds.to_ascii_lowercase().contains("alternate");
    let is_off = element.attribute("disabled").is_some();
    element.attribute("href").map(str::trim).filter(|link| is_sheet && !is_off && !link.is_empty())
}

/// O que diz um `@font-face`. Nada se não trouxer um ficheiro que se saiba abrir.
fn kit<'a>(find: impl Fn(&str) -> Option<&'a str>, base: &Rc<str>) -> Option<Kit> {
    let family = find("font-family")?.trim_matches(['"', '\'']).to_lowercase();
    let weigh = |word: &str| match word {
        "normal" => Some(400.0),
        "bold" => Some(700.0),
        _ => word.parse::<f32>().ok(),
    };
    let weights: Vec<f32> = find("font-weight").unwrap_or("").split_ascii_whitespace().filter_map(weigh).collect();
    let weight = (weights.first().copied().unwrap_or(400.0), weights.last().copied().unwrap_or(400.0));
    let mut links = Vec::new();
    for source in parts(find("src")?, b',') {
        let mut link = None;
        let mut is_known = true;
        for word in words(source) {
            match function(word) {
                Some(("url", _)) => link = look::url(word),
                Some(("format", kind)) => is_known = matches!(kind.trim_matches(['"', '\'']), "woff2" | "woff" | "truetype" | "opentype" | "woff2-variations" | "woff-variations" | "truetype-variations" | "opentype-variations"),
                _ => {}
            }
        }
        let Some(link) = link.filter(|link| is_known && !link.is_empty()) else { continue };
        // Os que só o Internet Explorer percebia, e as letras que eram desenhos.
        let name = link.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
        if !name.ends_with(".eot") && !name.ends_with(".svg") {
            links.push((base.clone(), Rc::from(link)));
        }
    }
    let range = |one: &str| {
        let (from, to) = one.trim().strip_prefix(['U', 'u'])?.strip_prefix('+')?.split_once('-').unwrap_or((&one.trim()[2..], ""));
        let read = |text: &str, any: &str| u32::from_str_radix(&text.replace('?', any), 16).ok();
        Some((read(from, "0")?, read(if to.is_empty() { from } else { to }, "F")?))
    };
    let ranges = find("unicode-range").map_or(Vec::new(), |list| list.split(',').filter_map(range).collect());
    let is_slanted = find("font-style").is_some_and(|way| way.starts_with("italic") || way.starts_with("oblique"));
    (!links.is_empty() && !family.is_empty()).then(|| Kit { family, weight, is_slanted, links, ranges })
}

/// O que mudou numa página onde há coisas a mexer-se.
pub enum Change {
    Nothing,
    /// Só rodaram, mudaram de tamanho ou mudou o que se faz à folha delas, e nada à volta sai do
    /// sítio.
    Bent(Vec<(usize, Rc<Look>)>),
    All,
}

impl Styles {
    /// Chegou uma folha de fora.
    pub fn add(&mut self, node: usize, address: &str, sheet: Rc<Sheet>) {
        self.far.insert(node, (address.to_string(), sheet));
    }

    /// Uma folha externa que chegou. As reservas vazias não contam.
    pub fn loaded(&self, node: usize) -> Option<&str> {
        let (address, sheet) = self.far.get(&node)?;
        (!sheet.base.is_empty()).then_some(address)
    }

    /// A folha deste nó que já cá está.
    pub fn known(&self, node: usize) -> Option<&str> {
        self.far.get(&node).map(|(address, _)| &address[..])
    }

    pub fn forget(&mut self, node: usize) {
        self.far.remove(&node);
        self.near.remove(&node);
        self.moves.forget(node);
        if let Some(place) = self.memo.get_mut(node) {
            *place = None;
        }
    }

    /// Vê se as folhas da página ainda são as mesmas, e se não junta-as outra vez.
    fn gather(&mut self, document: &Document, view: View) {
        let mut now: Vec<(usize, Rc<Sheet>, String)> = Vec::new();
        for node in document.inside(0) {
            let element = &document.nodes[node];
            let sheet = match &element.name[..] {
                "style" => {
                    let is_css = element.attribute("type").is_none_or(|kind| kind.is_empty() || kind.eq_ignore_ascii_case("text/css"));
                    let text: String = element.children.iter().map(|child| &document.nodes[*child].text[..]).collect();
                    if !is_css || text.is_empty() {
                        continue;
                    }
                    let sum = sum(&text);
                    match self.near.get(&node) {
                        Some((other, sheet)) if *other == sum => sheet.clone(),
                        _ => {
                            let sheet = Rc::new(Sheet::parse(&text, ""));
                            self.near.insert(node, (sum, sheet.clone()));
                            sheet
                        }
                    }
                }
                "link" if wanted(document, node).is_some() => match self.far.get(&node) {
                    Some((_, sheet)) => sheet.clone(),
                    None => continue,
                },
                _ => continue,
            };
            now.push((node, sheet, element.attribute("media").unwrap_or("").to_string()));
        }
        let used: Vec<(usize, *const Sheet, String)> = now.iter().map(|(node, sheet, media)| (*node, Rc::as_ptr(sheet), media.clone())).collect();
        if used == self.used && view == self.view && !self.sheets.is_empty() {
            return;
        }
        now.retain(|(_, _, wanted)| wanted.trim().is_empty() || media(wanted, &view));
        self.is_dressed = self.is_framed || now.iter().any(|(_, sheet, _)| !sheet.rules.is_empty());
        (self.used, self.view) = (used, view);
        let usual = match self.sheets.first() {
            Some(sheet) => sheet.clone(),
            None => Rc::new(Sheet::parse(include_str!("base.css"), "")),
        };
        self.sheets = Vec::from([usual]);
        if !self.is_dressed {
            self.sheets.push(Rc::new(Sheet::parse(include_str!("paper.css"), "")));
        }
        let first = self.sheets.len();
        self.sheets.extend(now.into_iter().map(|(_, sheet, _)| sheet));
        let kits = self.sheets.iter().flat_map(|sheet| sheet.kits.iter().filter(|(_, condition)| sheet.applies(*condition, &view)));
        let kits = kits.map(|(kit, _)| kit.clone()).collect();
        self.book.set(kits);
        self.arrange(first);
    }

    /// Junta as regras todas. As das primeiras `usual` folhas são as do navegador.
    fn arrange(&mut self, usual: usize) {
        let mut index = Index::default();
        // As camadas contam pela ordem em que aparecem a primeira vez; as de dentro ficam
        // atrás do que está só na de fora.
        let mut layers: Vec<&str> = Vec::new();
        for sheet in &self.sheets {
            for name in &sheet.layers {
                if !layers.contains(&&name[..]) {
                    layers.push(name);
                }
            }
        }
        let place = |name: &str| layers.iter().position(|other| *other == name).unwrap_or(layers.len());
        let outer = |name: &str| name.split('.').next().map_or(usize::MAX, |top| place(top).min(layers.iter().position(|other| other.split('.').next() == Some(top)).unwrap_or(usize::MAX)));
        let mut order: Vec<&str> = layers.clone();
        order.sort_by_key(|name| (outer(name), !name.contains('.'), place(name)));
        let known: BTreeMap<&str, u32> = order.iter().enumerate().map(|(at, name)| (*name, at as u32 + 1)).collect();
        for (number, sheet) in self.sheets.iter().enumerate() {
            for (at, rule) in sheet.rules.iter().enumerate() {
                if rule.from == rule.to || !sheet.applies(rule.condition, &self.view) {
                    continue;
                }
                let layer = match rule.layer {
                    _ if number < usual => 0,
                    Some(layer) => known.get(&sheet.layers[layer as usize][..]).copied().unwrap_or(1),
                    None => u32::MAX,
                };
                let entry = index.entries.len() as u32;
                index.entries.push(Entry { sheet: number as u32, rule: at as u32, rank: (layer, rule.weight, entry), above: rule.path.above() });
                index.minds_values |= rule.path.minds_values();
                if rule.path.is_fickle() {
                    index.fickle.push(entry);
                }
                let keys = rule.path.keys();
                if keys.is_empty() {
                    index.others.push(entry);
                }
                for key in keys {
                    let (map, key) = match key {
                        Key::Id(key) => (&mut index.by_id, key),
                        Key::Class(key) => (&mut index.by_class, key),
                        Key::Name(key) => (&mut index.by_name, key),
                        Key::Attribute(key) => (&mut index.by_attribute, key),
                    };
                    match map.get_mut(key) {
                        Some(list) => list.push(entry),
                        None => _ = map.insert(key.to_string(), Vec::from([entry])),
                    }
                }
            }
        }
        self.index = index;
        self.memo.clear();
        self.matches.clear();
    }

    /// Se o rato ou o cursor chegarem a um destes nós, ou saírem de lá, o aspeto pode mudar.
    pub fn minds(&self, document: &Document, nodes: &[usize]) -> bool {
        let rules = self.index.fickle.iter().map(|entry| &self.index.entries[*entry as usize]);
        rules.map(|entry| &self.sheets[entry.sheet as usize].rules[entry.rule as usize]).any(|rule| nodes.iter().any(|node| rule.path.minds(document, *node)))
    }

    /// Se o que se escreve num campo pode mudar o aspeto de alguma coisa.
    pub fn minds_values(&self) -> bool {
        self.index.minds_values
    }

    /// As regras que servem a este nó, da menos para a mais importante.
    fn matched(&self, document: &Document, node: usize, above: &Above, now: Now<'_>) -> [Vec<u32>; PSEUDOS] {
        let element = &document.nodes[node];
        let mut found = [const { Vec::new() }; PSEUDOS];
        let mut look = |list: &[u32]| {
            for entry in list {
                let Entry { sheet, rule, above: wanted, .. } = self.index.entries[*entry as usize];
                if !wanted.iter().all(|sum| *sum == 0 || above.may_have(*sum)) {
                    continue;
                }
                let rule = &self.sheets[sheet as usize].rules[rule as usize];
                if rule.path.suits(document, node, now) {
                    found[rule.pseudo as usize].push(*entry);
                }
            }
        };
        look(&self.index.others);
        if let Some(list) = self.index.by_name.get(&element.name) {
            look(list);
        }
        if let Some(list) = element.attribute("id").and_then(|id| self.index.by_id.get(id)) {
            look(list);
        }
        for class in element.attribute("class").unwrap_or("").split_ascii_whitespace() {
            if let Some(list) = self.index.by_class.get(class) {
                look(list);
            }
        }
        if !self.index.by_attribute.is_empty() {
            for (name, _) in &element.attributes {
                if let Some(list) = self.index.by_attribute.get(name) {
                    look(list);
                }
            }
        }
        // Uma regra pode vir duas vezes: uma classe repetida, ou um `:is` com várias.
        for list in &mut found {
            list.sort_unstable_by_key(|entry| self.index.entries[*entry as usize].rank);
            list.dedup();
        }
        found
    }

    /// Decide o aspeto da página toda.
    pub fn looks(&mut self, document: &Document, now: Now<'_>, view: View) -> Looks {
        self.gather(document, view);
        let mut looks = Looks { own: (0..document.nodes.len()).map(|_| None).collect(), root: view.size as f32, zoom: view.size as f32 / 16.0, ..Looks::default() };
        let mut first = Look::new(&Letters::new(view.size as f32, 0xff00_0000));
        first.display = Display::Block;
        if !self.is_dressed {
            (first.letters.color, first.letters.tall) = (0xff00_0000 | colors::TEXT, look::Tall::Times(1.375));
        }
        let mut names = BTreeMap::new();
        for sheet in &self.sheets {
            names.extend(sheet.initial.iter().cloned());
        }
        self.private = self.sheets.iter().flat_map(|sheet| sheet.private.iter().cloned()).collect();
        first.letters.names = Rc::new(Vars::new(names));
        // O de cima é o mesmo objeto enquanto for igual: é por ele que os de dentro se reconhecem.
        let first = match self.first.take() {
            Some(old) if *old == first => old,
            _ => Rc::new(first),
        };
        self.first = Some(first.clone());
        let loaded = self.book.arrived();
        if core::mem::replace(&mut self.loaded, loaded) != loaded {
            self.memo.clear();
        }
        self.memo.resize_with(document.nodes.len(), || None);
        looks.own[0] = Some(first.clone());
        let mut moves = core::mem::take(&mut self.moves);
        // No papel está tudo parado, e a janela depois continua onde ia.
        let before = view.is_paper.then(|| moves.clone());
        moves.is_still = view.is_paper;
        moves.begin(now.time);
        let mut memo = core::mem::take(&mut self.memo);
        let sum = page_sum(document, &now);
        let mut matches = core::mem::take(&mut self.matches);
        if core::mem::replace(&mut self.matched_for, sum) != sum {
            matches.clear();
        }
        matches.resize_with(document.nodes.len(), || None);
        self.walk(document, 0, &mut looks, &mut moves, now, &view, (&mut memo, &mut matches));
        (self.memo, self.matches) = (memo, matches);
        moves.end();
        self.moves = before.unwrap_or(moves);
        looks
    }

    /// Passou o tempo: acerta o que se está a mexer.
    pub fn step(&mut self, document: &Document, looks: &mut Looks, now: Now<'_>, view: View) -> Change {
        let mut moves = core::mem::take(&mut self.moves);
        let changed = moves.step(now.time);
        for ((node, part), old, new) in &changed {
            let place = match part {
                0 => looks.own.get_mut(*node),
                1 => {
                    looks.before.insert(*node, new.clone());
                    continue;
                }
                _ => {
                    looks.after.insert(*node, new.clone());
                    continue;
                }
            };
            let Some(place) = place else { continue };
            *place = Some(new.clone());
            // As letras passam para o que está dentro.
            if old.letters != new.letters {
                self.walk(document, *node, looks, &mut moves, now, &view, (&mut [], &mut []));
            }
        }
        self.moves = moves;
        if changed.is_empty() {
            return Change::Nothing;
        }
        let bent = changed.iter().map(|((node, part), old, new)| (*part == 0 && new.is_only_warped(old)).then(|| (*node, new.clone())));
        bent.collect::<Option<Vec<_>>>().map_or(Change::All, Change::Bent)
    }

    /// Quanto falta para haver alguma coisa a mexer-se. Nada se estiver tudo parado.
    pub fn next(&self, time: u64) -> Option<u64> {
        self.moves.next(time)
    }

    /// As etiquetas que podem estar a mexer-se.
    pub fn movers(&self) -> impl Iterator<Item = usize> + '_ {
        self.moves.movers()
    }

    /// O que acabou ou começou desde a última vez.
    pub fn told(&mut self) -> Vec<Told> {
        core::mem::take(&mut self.moves.told)
    }

    /// Decide o aspeto de tudo o que está dentro deste nó, que já tem o dele.
    #[allow(clippy::too_many_arguments)]
    fn walk(&self, document: &Document, top: usize, looks: &mut Looks, moves: &mut Moves, now: Now<'_>, view: &View, (memo, matches): (&mut [Option<Memo>], &mut [Option<[Vec<u32>; PSEUDOS]>])) {
        let places = Places::default();
        let now = Now { places: Some(&places), ..now };
        // Muitas etiquetas da mesma página têm exatamente o mesmo aspeto.
        let mut known: BTreeMap<(usize, Vec<u32>), Rc<Look>> = BTreeMap::new();
        // De um desenho escondido também se quer saber tudo: pode aparecer noutro sítio.
        let has_uses = document.nodes.iter().any(|node| node.name == "use");
        let Some(first) = looks.own[top].clone() else { return };
        // Enquanto `known` os distinguir pelo endereço, os de fora têm de continuar vivos.
        let mut kept = Vec::new();
        let mut outer = Above::default();
        let mut at = document.nodes[top].parent;
        while let Some(node) = at {
            outer.enter(document, node);
            at = document.nodes[node].parent;
        }
        let mut inner = outer;
        inner.enter(document, top);
        let inner = Rc::new(inner);
        let mut waiting: Vec<(usize, Rc<Look>, Sight, Rc<Above>)> = document.nodes[top].children.iter().rev().map(|child| (*child, first.clone(), Sight::Seen, inner.clone())).collect();
        if top != 0 {
            let [_, extras @ ..] = self.matched(document, top, &outer, now);
            self.extras(document, top, extras, &first, looks, moves, view);
        }
        while let Some((node, parent, sight, above)) = waiting.pop() {
            let element = &document.nodes[node];
            if element.name.is_empty() || element.name.starts_with('#') {
                continue;
            }
            let found = match matches.get_mut(node) {
                Some(place) => place.get_or_insert_with(|| self.matched(document, node, &above, now)).clone(),
                None => self.matched(document, node, &above, now),
            };
            let [own, extras @ ..] = found;
            let inline = element.attribute("style").unwrap_or("");
            let hints = hints(document, node);
            let is_common = inline.is_empty() && hints.is_empty();
            let key = (Rc::as_ptr(&parent) as usize, own);
            // Se nada do que o decide mudou desde a última vez, fica o mesmo.
            let old = memo.get(node).and_then(Option::as_ref);
            let same = old.filter(|old| Rc::ptr_eq(&old.parent, &parent) && old.own == key.1 && old.root == looks.root && old.inline == inline && old.hints == hints);
            let look = match same.map(|old| old.look.clone()) {
                Some(look) => {
                    if is_common {
                        known.entry(key.clone()).or_insert_with(|| look.clone());
                    }
                    look
                }
                None => {
                    let look = match known.get(&key).filter(|_| is_common) {
                        Some(look) => look.clone(),
                        None => {
                            let look = self.decide(&parent, &key.1, &hints, inline, view, looks.root);
                            // Se deu o mesmo que antes, os de dentro não têm de se decidir outra vez.
                            let look = match old {
                                Some(old) if *old.look == look => old.look.clone(),
                                _ => Rc::new(look),
                            };
                            if is_common {
                                known.insert(key.clone(), look.clone());
                            }
                            look
                        }
                    };
                    if let Some(place) = memo.get_mut(node) {
                        *place = Some(Memo { parent: parent.clone(), own: key.1, root: looks.root, inline: inline.to_string(), hints, look: look.clone() });
                    }
                    look
                }
            };
            let below = |above: &Rc<Above>| {
                if element.children.is_empty() {
                    return above.clone();
                }
                let mut inner = **above;
                inner.enter(document, node);
                Rc::new(inner)
            };
            if element.name == "html" && element.parent == Some(0) {
                looks.root = look.letters.size;
            }
            if look.display == Display::None || sight != Sight::Seen {
                let is_drawing = sight == Sight::Drawing || element.name == "svg";
                if has_uses {
                    let sight = if is_drawing { Sight::Drawing } else { Sight::Hidden };
                    let above = below(&above);
                    waiting.extend(element.children.iter().rev().map(|child| (*child, look.clone(), sight, above.clone())));
                    kept.push(look.clone());
                }
                looks.own[node] = if sight == Sight::Seen || is_drawing { Some(look) } else { None };
                continue;
            }
            let root = looks.root;
            let look = moves.aim((node, 0), &look, &|source, look| self.tracks(source, look, view, root));
            self.extras(document, node, extras, &look, looks, moves, view);
            let above = below(&above);
            waiting.extend(element.children.iter().rev().map(|child| (*child, look.clone(), sight, above.clone())));
            looks.own[node] = Some(look);
        }
    }

    /// O que se inventa antes e depois de uma etiqueta, e o que se diz dos bocados dela.
    #[allow(clippy::too_many_arguments)]
    fn extras(&self, document: &Document, node: usize, [before, after, trims @ ..]: [Vec<u32>; PSEUDOS - 1], look: &Rc<Look>, looks: &mut Looks, moves: &mut Moves, view: &View) {
        let root = looks.root;
        for (part, list, all) in [(1, before, &mut looks.before), (2, after, &mut looks.after)] {
            // Sem `content` não se inventa nada: não vale a pena decidir o resto.
            if !self.says(&list, "content") {
                continue;
            }
            let extra = self.decide(look, &list, &[], "", view, root);
            if extra.content.is_some() && extra.display != Display::None {
                all.insert(node, moves.aim((node, part), &Rc::new(extra), &|source, look| self.tracks(source, look, view, root)));
            }
        }
        let trims = [Pseudo::Hint, Pseudo::Track, Pseudo::Fill, Pseudo::Thumb, Pseudo::Backdrop].into_iter().zip(trims).filter(|(_, list)| !list.is_empty());
        // O que tapa a página só interessa ao que está por cima dela.
        let element = &document.nodes[node];
        let is_top = element.name == "dialog" || element.attribute(MODAL).is_some() || element.attribute(POPPED).is_some();
        let trims = trims.filter(|(pseudo, _)| *pseudo != Pseudo::Backdrop || is_top);
        let trims: Vec<(Pseudo, Rc<Look>)> = trims.map(|(pseudo, list)| (pseudo, Rc::new(self.decide(look, &list, &[], "", view, root)))).collect();
        if trims.is_empty() {
            looks.trims.remove(&node);
        } else {
            looks.trims.insert(node, trims);
        }
    }

    fn says(&self, entries: &[u32], wanted: &str) -> bool {
        entries.iter().any(|entry| {
            let Entry { sheet, rule, .. } = self.index.entries[*entry as usize];
            let sheet = &self.sheets[sheet as usize];
            let rule = &sheet.rules[rule as usize];
            sheet.declarations[rule.from as usize..rule.to as usize].iter().any(|one| sheet.read(one.name) == wanted)
        })
    }

    /// Os passos de uma animação, para uma etiqueta que sem ela tem este aspeto.
    fn tracks(&self, source: Source, aim: &Look, view: &View, root: f32) -> Vec<Track> {
        let nowhere: Rc<str> = "".into();
        let (steps, base): (Vec<(f32, Option<Ease>, Vec<(&str, &str)>)>, &Rc<str>) = match source {
            Source::Named(name) => {
                let mut all = self.sheets.iter().rev().flat_map(|sheet| sheet.frames.iter().rev().map(move |frames| (sheet, frames)));
                let Some((sheet, frames)) = all.find(|(sheet, frames)| frames.name == name && sheet.applies(frames.condition, view)) else { return Vec::new() };
                let read = |from: u32, to: u32| sheet.declarations[from as usize..to as usize].iter().filter(|one| !one.is_important).map(|one| (sheet.read(one.name), sheet.read(one.value))).collect();
                (frames.steps.iter().map(|(place, from, to)| (*place, None, read(*from, *to))).collect(), &sheet.base)
            }
            Source::Written(frames) => (frames.0.iter().map(|(place, ease, all)| (*place, Some(ease.clone()), all.iter().map(|(name, value)| (&name[..], &value[..])).collect())).collect(), &nowhere),
        };
        let names = &aim.letters.names;
        let mut tracks: Vec<Track> = Vec::new();
        for (place, mut ease, mut own) in steps {
            let mut look = aim.clone();
            let mut groups: Vec<&'static str> = Vec::new();
            // As letras primeiro, que as outras medidas podem depender delas.
            own.sort_by_key(|(name, _)| !matches!(*name, "font-size" | "color"));
            for (name, value) in own {
                let Some(value) = resolved(value, names) else { continue };
                let units = view.units(look.letters.size, root);
                match name {
                    "animation-timing-function" | "-webkit-animation-timing-function" => ease = Ease::read(&value),
                    "font-size" => look.letters.size = font_size(&value, &units, view).unwrap_or(look.letters.size),
                    _ => _ = look.set(name, &value, &units, base),
                }
                groups.extend(moves::groups(name).iter().filter(|group| !groups.contains(group)).collect::<Vec<_>>());
            }
            look.motion = None;
            let look = Rc::new(look);
            for group in groups {
                let track = match tracks.iter().position(|track| track.group == group) {
                    Some(at) => &mut tracks[at],
                    None => {
                        tracks.push(Track { group, stops: Vec::new() });
                        tracks.last_mut().unwrap()
                    }
                };
                track.stops.push((place, look.clone(), ease.clone()));
            }
        }
        // O que os passos não dizem é o que a etiqueta tem sem a animação.
        let usual = Rc::new(Look { motion: None, ..aim.clone() });
        for track in &mut tracks {
            if track.stops[0].0 > 0.0 {
                track.stops.insert(0, (0.0, usual.clone(), None));
            }
            if track.stops.last().is_some_and(|(place, ..)| *place < 1.0) {
                track.stops.push((1.0, usual.clone(), None));
            }
        }
        tracks
    }

    /// O que estas regras dizem: só o importante, ou só o que não é.
    fn collect<'a>(&'a self, entries: &[u32], is_important: bool, all: &mut Vec<(&'a str, &'a str, &'a Rc<str>)>) {
        for entry in entries {
            let Entry { sheet, rule, .. } = self.index.entries[*entry as usize];
            let sheet = &self.sheets[sheet as usize];
            let rule = &sheet.rules[rule as usize];
            let own = sheet.declarations[rule.from as usize..rule.to as usize].iter().filter(|one| one.is_important == is_important);
            all.extend(own.map(|one| (sheet.read(one.name), sheet.read(one.value), &sheet.base)));
        }
    }

    /// Junta tudo o que se disse de uma etiqueta.
    fn decide(&self, parent: &Look, entries: &[u32], hints: &[(&'static str, String)], inline: &str, view: &View, root: f32) -> Look {
        let mut all: Vec<(&str, &str, &Rc<str>)> = Vec::new();
        let is_ours = |entry: &u32| self.index.entries[*entry as usize].rank.0 == 0;
        let split = entries.iter().position(|entry| !is_ours(entry)).unwrap_or(entries.len());
        let nowhere: Rc<str> = "".into();
        let inline = if inline.is_empty() { Vec::new() } else { inline_declarations(inline) };
        self.collect(&entries[..split], false, &mut all);
        all.extend(hints.iter().map(|(name, value)| (*name, &value[..], &nowhere)));
        let usual = all.len();
        self.collect(&entries[split..], false, &mut all);
        // As importantes mandam nas outras, e entre elas manda a camada que veio primeiro.
        let mut important: Vec<u32> = entries.to_vec();
        important.sort_by_key(|entry| {
            let (layer, weight, order) = self.index.entries[*entry as usize].rank;
            (u32::MAX - layer, weight, order)
        });
        let inline_at = |is_important: bool| inline.iter().filter(move |(.., important)| *important == is_important).map(|(name, value, _)| (&name[..], &value[..], &nowhere));
        all.extend(inline_at(false));
        self.collect(&important, true, &mut all);
        all.extend(inline_at(true));

        let mut look = Look::new(&parent.letters);
        // As que não passam voltam ao valor de partida, se quem está por cima as mudou.
        let mut passed = parent.letters.names.clone();
        for (name, initial) in &self.private {
            if passed.get(name) != initial.as_ref() {
                Rc::make_mut(&mut passed).set(name, initial.as_deref());
            }
        }
        look.letters.names = names(&passed, &all);
        // O `color-scheme` deste nó (ou o de fora) diz o que o `light-dark()` escolhe.
        if let Some((_, scheme, _)) = all.iter().rev().find(|(name, _, _)| *name == "color-scheme") {
            look.letters.is_dark = scheme.split_ascii_whitespace().next() == Some("dark");
        }
        let dark = look.letters.is_dark;
        let names = look.letters.names.clone();
        // Primeiro o tamanho das letras, que as outras medidas podem depender dele.
        let above = view.units(parent.letters.size, root);
        for (name, value, _) in &all {
            if matches!(*name, "font-size" | "font" | "all") {
                let Some(value) = resolved(value, &names).map(|value| scheme_pick(value, dark)) else { continue };
                let size = match (*name, &value[..]) {
                    (_, "inherit" | "unset") => Some(parent.letters.size),
                    (_, "initial" | "revert") => Some(view.size as f32),
                    ("all", _) => None,
                    ("font", _) => words(&value).into_iter().find_map(|word| font_size(word.split('/').next()?, &above, view).filter(|_| plain(word).is_none())),
                    _ => font_size(&value, &above, view),
                };
                look.letters.size = size.unwrap_or(look.letters.size).clamp(0.0, 400.0);
            }
            // A cor também, que os fundos e as bordas podem pedir a mesma.
            if matches!(*name, "color" | "all") {
                let Some(value) = resolved(value, &names).map(|value| scheme_pick(value, dark)) else { continue };
                look.letters.color = match &value[..] {
                    "inherit" | "unset" | "revert" | "revert-layer" => parent.letters.color,
                    "initial" => 0xff00_0000,
                    _ => values::color(&value, parent.letters.color).unwrap_or(look.letters.color),
                };
            }
        }
        let color = look.letters.color;
        let units = view.units(look.letters.size, root);
        let fresh = |size: f32| Look::new(&Letters { size, names: names.clone(), ..Letters::new(view.size as f32, 0xff00_0000) });
        for (at, (name, value, base)) in all.iter().enumerate() {
            if at == usual {
                look.is_dressed = false;
            }
            if name.starts_with("--") || *name == "color" {
                continue;
            }
            let Some(value) = resolved(value, &names).map(|value| scheme_pick(value, dark)) else { continue };
            // O tamanho já saiu do ciclo de cima, na ordem certa: aqui não o pode voltar atrás.
            let size = look.letters.size;
            match &value[..] {
                "inherit" => look.copy(name, parent),
                "unset" | "revert" | "revert-layer" | "initial" if *name == "all" => {
                    look = if value == "initial" { fresh(look.letters.size) } else { Look { letters: Letters { size: look.letters.size, names: names.clone(), ..parent.letters.clone() }, ..Look::new(&parent.letters) } };
                    look.letters.color = color;
                }
                "unset" | "revert" | "revert-layer" if is_passed(name) => look.copy(name, parent),
                "initial" | "unset" | "revert" | "revert-layer" => {
                    let fresh = fresh(view.size as f32);
                    look.copy(name, &fresh);
                }
                value => _ = look.set(name, value, &units, base),
            }
            if matches!(*name, "font-size" | "font" | "all") {
                look.letters.size = size;
            }
        }
        look.is_dressed &= usual < all.len();
        look.letters.hand = self.book.hand(&look.letters.families, look.letters.weight, look.letters.is_slanted);
        look.finish(Some(parent));
        look
    }
}

/// As que passam para o que está dentro.
fn is_passed(name: &str) -> bool {
    matches!(
        name,
        "color" | "-webkit-text-fill-color" | "font" | "font-size" | "font-weight" | "font-style" | "font-family" | "letter-spacing" | "text-shadow" | "image-rendering" | "line-height" | "text-align" | "text-transform" | "text-indent" | "white-space"
            | "word-break" | "visibility" | "list-style" | "list-style-type" | "border-collapse" | "border-spacing" | "accent-color"
    )
}

fn font_size(text: &str, above: &Units, view: &View) -> Option<f32> {
    let usual = view.size as f32;
    Some(match text {
        "xx-small" => usual * 9.0 / 16.0,
        "x-small" => usual * 10.0 / 16.0,
        "small" => usual * 13.0 / 16.0,
        "medium" => usual,
        "large" => usual * 18.0 / 16.0,
        "x-large" => usual * 24.0 / 16.0,
        "xx-large" => usual * 32.0 / 16.0,
        "xxx-large" => usual * 48.0 / 16.0,
        "smaller" => above.em / 1.2,
        "larger" => above.em * 1.2,
        _ => return length(text, above)?.of(Some(above.em)).filter(|size| *size >= 0.0),
    })
}

/// As variáveis que valem aqui: as de fora, e as que se disseram agora.
fn names(outer: &Names, all: &[(&str, &str, &Rc<str>)]) -> Names {
    let mut new: BTreeMap<&str, &str> = BTreeMap::new();
    for (name, value, _) in all {
        if name.starts_with("--") {
            new.insert(name, value);
        }
    }
    // Muitas folhas dizem as mesmas em todo o lado.
    new.retain(|name, value| match *value {
        "inherit" | "unset" => false,
        "initial" => outer.get(name).is_some(),
        value => outer.get(name).is_none_or(|old| **old != *value),
    });
    if new.is_empty() {
        return outer.clone();
    }
    let mut raw = (**outer).clone();
    for (name, value) in &new {
        raw.set(name, (*value != "initial").then_some(*value));
    }
    let mut done = raw.clone();
    for name in new.keys() {
        let Some(value) = raw.get(name).filter(|value| value.contains("var(")) else { continue };
        done.set(name, resolved(value, &raw).as_deref());
    }
    done.pack();
    Rc::new(done)
}

/// O `light-dark(claro, escuro)` fica com um dos dois, conforme o esquema de cores do nó.
fn scheme_pick(value: Cow<'_, str>, dark: bool) -> Cow<'_, str> {
    if !value.contains("light-dark(") {
        return value;
    }
    let mut out = String::new();
    let mut rest = &value[..];
    while let Some(at) = rest.find("light-dark(") {
        out.push_str(&rest[..at]);
        let inside = &rest[at + "light-dark(".len()..];
        let mut open = 1;
        let Some(end) = inside.bytes().position(|letter| {
            open += i32::from(letter == b'(') - i32::from(letter == b')');
            open == 0
        }) else {
            break;
        };
        let pair = parts(&inside[..end], b',');
        match (pair.first(), pair.get(1)) {
            (Some(light), Some(other)) => out.push_str(if dark { other.trim() } else { light.trim() }),
            (Some(light), None) => out.push_str(light.trim()),
            _ => {}
        }
        rest = &inside[end + 1..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Um valor já com as variáveis trocadas pelo que valem.
fn resolved<'a>(value: &'a str, names: &Vars) -> Option<Cow<'a, str>> {
    fn fill(value: &str, names: &Vars, depth: usize, out: &mut String) -> Option<()> {
        let mut rest = value;
        while let Some(at) = rest.find("var(") {
            if depth > MAX_DEPTH || out.len() > MAX_VALUE {
                return None;
            }
            out.push_str(&rest[..at]);
            let inside = &rest[at + 4..];
            let mut open = 1;
            let end = inside.bytes().position(|letter| {
                open += i32::from(letter == b'(') - i32::from(letter == b')');
                open == 0
            })?;
            let (name, other) = inside[..end].split_once(',').map_or((&inside[..end], None), |(name, other)| (name, Some(other.trim())));
            let before = out.len();
            let is_good = names.get(name.trim()).is_some_and(|value| fill(value, names, depth + 1, out).is_some());
            if !is_good {
                out.truncate(before);
                fill(other?, names, depth + 1, out)?;
            }
            rest = &inside[end + 1..];
        }
        out.push_str(rest);
        (out.len() <= MAX_VALUE).then_some(())
    }
    if !value.contains("var(") {
        return Some(Cow::Borrowed(value));
    }
    let mut out = String::new();
    fill(value, names, 0, &mut out)?;
    Some(Cow::Owned(out.trim().to_string()))
}

/// As declarações de um `style="..."`: o nome, o valor e se são importantes.
fn inline_declarations(text: &str) -> Vec<(String, String, bool)> {
    parts(&clean(text), b';')
        .into_iter()
        .filter_map(|one| {
            let (name, value) = one.split_once(':')?;
            let name = name.trim();
            let name = if name.starts_with("--") { name.to_string() } else { name.to_ascii_lowercase() };
            let (value, is_important) = match value.rsplit_once('!') {
                Some((value, word)) if word.trim().eq_ignore_ascii_case("important") => (value, true),
                _ => (value, false),
            };
            Some((name, value.trim().to_string(), is_important))
        })
        .collect()
}

/// O que nos desenhos se pode escrever como atributo.
const DRAWN: [&str; 16] = [
    "fill", "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset",
    "stroke-opacity", "fill-opacity", "fill-rule", "stop-color", "stop-opacity", "opacity", "display", "visibility",
];

/// O que os atributos antigos do HTML pedem, como `bgcolor` e `width`.
fn hints(document: &Document, node: usize) -> Vec<(&'static str, String)> {
    let element = &document.nodes[node];
    let mut found = Vec::new();
    let name = &element.name[..];
    if element.attributes.is_empty() && !matches!(name, "td" | "th") {
        return found;
    }
    let size = |text: &str| -> Option<String> {
        let text = text.trim();
        let number = text.trim_end_matches("px").trim_end_matches('%').trim();
        let value: f32 = number.parse().ok().filter(|value| *value >= 0.0)?;
        Some(format!("{value}{}", if text.ends_with('%') { "%" } else { "px" }))
    };
    let shade = |text: &str| if !text.starts_with('#') && text.len() == 6 && text.bytes().all(|letter| letter.is_ascii_hexdigit()) { format!("#{text}") } else { text.to_string() };
    let is_cell = matches!(name, "td" | "th");
    for (key, value) in &element.attributes {
        match (&key[..], name) {
            ("width", "table" | "td" | "th" | "img" | "hr" | "col" | "pre") => found.extend(size(value).map(|size| ("width", size))),
            ("height", "table" | "td" | "th" | "tr" | "img") => found.extend(size(value).map(|size| ("height", size))),
            ("bgcolor", _) => found.push(("background-color", shade(value))),
            ("width" | "height", "svg") => {
                let name = if key == "width" { "width" } else { "height" };
                found.push((name, if plain(value).is_some() { format!("{}px", value.trim()) } else { value.clone() }));
            }
            (key, _) if look::is_pen(key) => found.extend(DRAWN.iter().find(|name| **name == key).map(|name| (*name, value.clone()))),
            ("opacity" | "display" | "visibility", _) => found.extend(DRAWN.iter().find(|name| *name == key).map(|name| (*name, value.clone()))),
            ("color", "svg" | "g" | "use" | "symbol" | "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon") => found.push(("color", value.clone())),
            ("color", "font") | ("text", "body") => found.push(("color", shade(value))),
            ("size", "font") => {
                let sizes = ["x-small", "small", "medium", "large", "x-large", "xx-large", "xxx-large"];
                let number = value.trim().parse::<i32>().ok().map(|number| if value.trim().starts_with(['+', '-']) { 3 + number } else { number });
                found.extend(number.map(|number| ("font-size", sizes[number.clamp(1, 7) as usize - 1].to_string())));
            }
            ("align", "img") => match &value.to_ascii_lowercase()[..] {
                side @ ("left" | "right") => found.push(("float", side.to_string())),
                "middle" | "center" => found.push(("vertical-align", String::from("middle"))),
                _ => {}
            },
            ("align", "table") => match &value.to_ascii_lowercase()[..] {
                "center" => found.push(("margin-inline", String::from("auto"))),
                side @ ("left" | "right") => found.push(("float", side.to_string())),
                _ => {}
            },
            ("align", _) => {
                let side = value.to_ascii_lowercase();
                let side = if side == "center" || side == "middle" { String::from("-webkit-center") } else { side };
                found.push(("text-align", side));
            }
            ("valign", _) => found.push(("vertical-align", value.to_ascii_lowercase())),
            ("nowrap", "td" | "th") => found.push(("white-space", String::from("nowrap"))),
            ("border", "table" | "img") => {
                let width = value.trim().parse::<u32>().unwrap_or(1).min(100);
                found.push(("border", format!("{width}px solid gray")));
                if width == 0 {
                    found.pop();
                }
            }
            ("cellspacing", "table") => found.extend(size(value).map(|size| ("border-spacing", size))),
            ("type", "ol" | "li") => {
                let mark = match &value[..] {
                    "a" => "lower-alpha",
                    "A" => "upper-alpha",
                    "i" => "lower-roman",
                    "I" => "upper-roman",
                    _ => "decimal",
                };
                found.push(("list-style-type", mark.to_string()));
            }
            _ => {}
        }
    }
    if is_cell || name == "tr" {
        let mut at = element.parent;
        while let Some(outer) = at.filter(|outer| document.nodes[*outer].name != "table") {
            at = document.nodes[outer].parent;
        }
        if let Some(table) = at.filter(|_| is_cell) {
            let table = &document.nodes[table];
            if let Some(padding) = table.attribute("cellpadding").and_then(size) {
                found.insert(0, ("padding", padding));
            }
            if table.attribute("border").is_some_and(|border| border.trim() != "0") {
                found.insert(0, ("border", String::from("1px solid gray")));
            }
        }
    }
    found
}

/// Uma medida em pontos inteiros.
pub fn dots(value: f32) -> i32 {
    super::maths::round(f64::from(value.clamp(-1e6, 1e6))) as i32
}

/// Quanto é uma medida neste espaço, se a página o disse.
pub fn measure(length: &Length, whole: Option<i32>) -> Option<i32> {
    length.of(whole.map(|whole| whole as f32)).map(dots)
}
