//! Lê uma página em voz alta, por assim dizer: só o que se vê, por ordem, em texto limpo, e
//! com um número em cada coisa onde se pode carregar ou escrever. É para uma IA (ou o
//! terminal) usar a página sem ter de olhar para ela.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::html::Document;
use super::fields::{self, When};
use super::editable;
use super::page::{self, between, Field, Item, Kind, Layout, Values};

/// Quantas opções de uma escolha se dizem.
const MAX_OPTIONS: usize = 12;
/// Quantas letras de um nome se dizem.
const MAX_NAME: usize = 60;

/// Até que tamanho um fundo sem nada escrito nem nome pode ser um botão.
const MAX_ICON: i32 = 96;

/// Quantas letras à volta de uma coisa servem para a reconhecer.
const MAX_AROUND: usize = 160;

/// Os números das coisas de uma página. Quem tem um fica com ele até a página acabar, mesmo
/// que ela mude pelo meio: um número nunca passa para outra coisa.
#[derive(Default)]
pub struct Numbers {
    given: BTreeMap<usize, Given>,
    /// Os que ficaram sem dono. Muitas páginas deitam fora o que têm e fazem igual: se
    /// aparecer uma coisa que é claramente a mesma, volta a ter o número dela.
    lost: Vec<Given>,
    last: u32,
    /// O que não é ligação nem campo mas também ouve cliques.
    clickable: BTreeSet<usize>,
    /// Dessas e das ligações, as que são só um fundo pintado, sem nada escrito nem desenhado.
    bare: BTreeSet<usize>,
    /// Os sítios onde se escreve (`contenteditable`).
    editors: BTreeSet<usize>,
}

struct Given {
    number: u32,
    /// Por onde se reconhece: o que é, o que diz e o que tem à volta.
    looks: String,
}

/// O que distingue uma coisa das outras da página.
fn looks(document: &Document, node: usize) -> String {
    let element = &document.nodes[node];
    let of = |name: &str| element.attribute(name).unwrap_or("");
    if !of("id").is_empty() {
        return format!("{} #{}", element.name, of("id"));
    }
    let mut around = String::new();
    let mut waiting: Vec<usize> = Vec::from([element.parent.unwrap_or(node)]);
    while let Some(next) = waiting.pop().filter(|_| around.len() < MAX_AROUND) {
        around.push_str(&document.nodes[next].text);
        waiting.extend(document.nodes[next].children.iter().rev());
    }
    format!("{} {} {} {}\n{}\n{around}", element.name, of("type"), of("name"), of("href"), name(document, node))
}

impl Numbers {
    /// Dá números ao que apareceu de novo. `heard` são os nós onde um programa da página está
    /// à espera de um clique.
    pub fn update(&mut self, document: &Document, layout: &Layout, heard: &[usize]) {
        let by_itself = |node: &usize| {
            let element = &document.nodes[*node];
            let role = element.attribute("role").unwrap_or("");
            let opens = element.name == "summary" && element.parent.is_some_and(|outer| document.nodes[outer].name == "details");
            opens
                || element.name == "audio"
                || element.attribute("onclick").is_some()
                || matches!(role, "button" | "link" | "tab" | "menuitem" | "checkbox" | "switch" | "option")
        };
        let is_usual = |node: usize| is_link(document, node) || page::field(document, node).is_some_and(Field::is_live);
        // Um sítio onde se escreve é um campo, e o que tem dentro é o que ele diz.
        self.editors = document.inside(0).into_iter().filter(|node| editable::is_host(document, *node)).collect();
        let mut found: BTreeSet<usize> = document.inside(0).into_iter().filter(by_itself).collect();
        found.extend(heard);
        found.retain(|node| !is_usual(*node) && !matches!(&document.nodes[*node].name[..], "" | "html" | "body" | "form" | "label"));
        // Quem ouve por tudo o que tem lá dentro não é um botão: os botões são os de dentro.
        let is_outer = |node: &usize| document.inside(*node).into_iter().skip(1).any(|inner| is_usual(inner) || found.contains(&inner));
        self.clickable = found.iter().copied().filter(|node| !is_outer(node)).collect();
        self.clickable.retain(|node| !self.editors.iter().any(|host| document.is_inside(*node, *host)));
        self.clickable.extend(self.editors.iter().copied());
        self.bare.clear();
        let full: BTreeSet<usize> = layout.items.iter().filter_map(|item| self.target(document, item)).collect();
        for item in layout.items.iter().filter(|item| matches!(item.kind, Kind::Fill(_) | Kind::Panel(_)) && item.w > 0 && item.h > 0) {
            let mut around = core::iter::successors(Some(item.source), |node| document.nodes[*node].parent);
            let Some(node) = around.find(|node| self.clickable.contains(node) || is_link(document, *node)).filter(|node| !full.contains(node)) else { continue };
            // Um fundo grande e sem nome costuma ser só o que tapa a página atrás de uma janela.
            if item.w <= MAX_ICON && item.h <= MAX_ICON || hint(document, node).is_some() {
                self.bare.insert(node);
            }
        }
        let mut visible: Vec<usize> = Vec::new();
        let mut seen = BTreeSet::new();
        visible.extend(layout.items.iter().filter_map(|item| self.target(document, item)).filter(|node| seen.insert(*node)));
        let all: Vec<String> = visible.iter().map(|node| looks(document, *node)).collect();
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        all.iter().for_each(|looks| *counts.entry(looks).or_default() += 1);
        if visible.iter().any(|node| !self.given.contains_key(node)) {
            let hidden: Vec<usize> = self.given.keys().copied().filter(|node| !seen.contains(node)).collect();
            hidden.into_iter().for_each(|node| self.forget(node));
        }
        for (node, looks) in visible.iter().zip(&all) {
            if let Some(given) = self.given.get_mut(node) {
                given.looks.clone_from(looks);
                continue;
            }
            // Só se não houver dúvida nenhuma de que é a mesma.
            let same: Vec<usize> = (0..self.lost.len()).filter(|index| self.lost[*index].looks == *looks).collect();
            let number = match same[..] {
                [index] if counts[&looks[..]] == 1 => self.lost.swap_remove(index).number,
                _ => {
                    self.last += 1;
                    self.last
                }
            };
            self.given.insert(*node, Given { number, looks: looks.clone() });
        }
    }

    /// A coisa de que este bocado da página faz parte.
    fn target(&self, document: &Document, item: &Item) -> Option<usize> {
        if !self.editors.is_empty() {
            let host = core::iter::successors(Some(item.source), |node| document.nodes[*node].parent).find(|node| self.editors.contains(node));
            if host.is_some() && !matches!(item.kind, Kind::Gap(_) | Kind::Bend(_) | Kind::Round(_)) {
                return host;
            }
        }
        match item.kind {
            Kind::Fill(_) | Kind::Panel(_) if !self.bare.is_empty() => {
                return core::iter::successors(Some(item.source), |node| document.nodes[*node].parent).find(|node| self.bare.contains(node));
            }
            Kind::Anchor | Kind::Gap(_) | Kind::Bend(_) | Kind::Round(_) | Kind::Scroll(_) | Kind::Fill(_) | Kind::Panel(_) | Kind::Dot(_) => return None,
            // As barras que se enchem sozinhas não se usam.
            Kind::Field(_) => return item.node.filter(|node| page::field(document, *node).is_some_and(Field::is_live)),
            _ if item.node.is_some() => return item.node,
            _ => {}
        }
        let mut at = Some(item.source);
        while let Some(node) = at.filter(|node| !self.clickable.contains(node)) {
            at = document.nodes[node].parent;
        }
        at
    }

    pub fn node(&self, number: u32) -> Option<usize> {
        self.given.iter().find(|(_, given)| given.number == number).map(|(node, _)| *node)
    }

    /// Esta coisa já não está na página.
    pub fn forget(&mut self, node: usize) {
        const MOST: usize = 1_000;
        self.lost.extend(self.given.remove(&node));
        if self.lost.len() > MOST {
            self.lost.remove(0);
        }
    }

    pub fn was_given(&self, number: u32) -> bool {
        (1..=self.last).contains(&number)
    }

    /// Onde está cada número: o primeiro bocado de cada coisa que se vê.
    pub fn places<'a>(&self, document: &Document, layout: &'a Layout) -> Vec<(u32, usize, &'a Item)> {
        let mut seen = BTreeSet::new();
        let items = layout.items.iter().filter_map(|item| Some((self.target(document, item)?, item)));
        items.filter(|(node, _)| seen.insert(*node)).filter_map(|(node, item)| Some((self.given.get(&node)?.number, node, item))).collect()
    }

    /// Os bocados da página que são de uma destas coisas.
    pub fn parts<'a>(&self, document: &Document, layout: &'a Layout, node: usize) -> Vec<&'a Item> {
        layout.items.iter().filter(|item| self.target(document, item) == Some(node)).collect()
    }

    /// O que uma coisa é, e o número dela: `botão 3`.
    pub fn call(&self, document: &Document, node: usize) -> String {
        let kind = match page::field(document, node) {
            Some(Field::Text | Field::Secret | Field::Area | Field::Number) => "campo",
            Some(Field::Check) => "caixa",
            Some(Field::Radio) => "opção",
            Some(Field::Choice) => "escolha",
            Some(Field::List) => "lista",
            Some(Field::Range) => "barra",
            Some(Field::Color) => "cor",
            Some(Field::Moment(When::Time)) => "hora",
            Some(Field::Moment(_)) => "data",
            None if self.editors.contains(&node) => "campo",
            None if is_link(document, node) => "link",
            None if document.nodes[node].name == "audio" => "leitor",
            _ => "botão",
        };
        format!("{kind} {}", self.given.get(&node).map_or(0, |given| given.number))
    }

    /// O mesmo, com o estado em que está: `[caixa 9 marcada]`.
    fn mark(&self, document: &Document, values: &Values, node: usize) -> String {
        let field = page::field(document, node);
        let on = page::value(document, values, node).on;
        let state = match field {
            Some(Field::Check) => if on { " marcada" } else { " por marcar" },
            Some(Field::Radio) => if on { " escolhida" } else { " por escolher" },
            _ => "",
        };
        let off = if field.is_some() && document.is_disabled(node) { ", desligado" } else { "" };
        format!("[{}{state}{off}]", self.call(document, node))
    }
}

/// O nome de uma coisa: o que se lê nela, ou ao lado.
pub fn name(document: &Document, node: usize) -> String {
    let name = match page::field(document, node) {
        Some(Field::Submit | Field::Button) => page::button_label(document, node),
        Some(_) => label(document, node).or_else(|| hint(document, node)).unwrap_or_default(),
        None => Some(document.text(node)).filter(|text| !text.is_empty()).or_else(|| hint(document, node)).unwrap_or_default(),
    };
    name.chars().take(MAX_NAME).collect()
}

fn is_link(document: &Document, node: usize) -> bool {
    document.nodes[node].name == "a" && document.nodes[node].attribute("href").is_some()
}

/// O texto que a página pôs ao lado de um campo, para dizer o que ele é.
fn label(document: &Document, node: usize) -> Option<String> {
    let id = document.nodes[node].attribute("id");
    let mut at = document.nodes[node].parent;
    while let Some(outer) = at.filter(|outer| document.nodes[*outer].name != "label") {
        at = document.nodes[outer].parent;
    }
    let is_mine = |other: &usize| document.nodes[*other].name == "label" && id.is_some() && document.nodes[*other].attribute("for") == id;
    let found = at.or_else(|| document.inside(0).into_iter().find(is_mine))?;
    Some(document.text(found).trim_end_matches(':').to_string()).filter(|text| !text.is_empty())
}

/// O que uma coisa diz de si própria sem se ver.
fn hint(document: &Document, node: usize) -> Option<String> {
    let element = &document.nodes[node];
    let said = ["aria-label", "placeholder", "title", "alt", "name"].iter().filter_map(|name| element.attribute(name)).map(str::trim);
    let picture = || document.inside(node).into_iter().find_map(|inner| document.nodes[inner].attribute("alt").map(str::trim).filter(|text| !text.is_empty()));
    // De uma ligação sem nome nenhum, diz-se ao menos para onde vai.
    let link = || element.attribute("href").or(element.attribute("src").filter(|_| element.name == "audio"));
    let end = || link().and_then(|link| link.split(['?', '#']).next()?.trim_end_matches('/').rsplit('/').next());
    said.into_iter().find(|text| !text.is_empty()).or_else(picture).or_else(end).filter(|text| !text.is_empty()).map(ToString::to_string)
}

/// O que um campo tem.
fn content(document: &Document, values: &Values, node: usize) -> String {
    let now = page::value(document, values, node);
    match page::field(document, node) {
        Some(Field::Secret) if !now.text.is_empty() => String::from("(escondido)"),
        Some(Field::Range) => {
            let limits = fields::limits(document, node);
            format!("{} (de {} a {})", now.text, limits.least.unwrap_or(0.0), limits.most.unwrap_or(100.0))
        }
        Some(Field::List) => {
            let rows = page::rows(document, node);
            let options = rows.iter().filter_map(|row| Some((row.label.trim(), row.option?)));
            let mark = |(label, option)| if page::value(document, values, option).on { format!("*{label}*") } else { String::from(label) };
            let more = if rows.len() > MAX_OPTIONS { ", ..." } else { "" };
            format!("{}{more}", options.take(MAX_OPTIONS).map(mark).collect::<Vec<_>>().join(", "))
        }
        Some(kind) if kind != Field::Choice && now.text.is_empty() => String::from("(vazio)"),
        Some(Field::Color | Field::Number | Field::Moment(_)) => now.text,
        Some(Field::Text | Field::Area) => format!("\"{}\"", now.text.replace('\n', " / ")),
        Some(Field::Choice) => {
            let options = page::options(document, node);
            let chosen = options.iter().find(|(_, value)| *value == now.text).map_or("", |(label, _)| label);
            let mut all: Vec<&str> = options.iter().take(MAX_OPTIONS).map(|(label, _)| &label[..]).collect();
            if options.len() > MAX_OPTIONS {
                all.push("...");
            }
            format!("\"{chosen}\" ({})", all.join(", "))
        }
        _ => String::new(),
    }
}

/// O que diz uma barra das que se enchem sozinhas.
fn gauge(document: &Document, values: &Values, node: usize) -> String {
    if !matches!(page::field(document, node), Some(Field::Bar | Field::Gauge)) {
        return String::new();
    }
    match fields::part(document, values, node) {
        Some(part) => format!("[{}%]", crate::maths::round(part * 100.0)),
        None => String::from("[a andar]"),
    }
}

/// A página toda em texto limpo.
pub fn read(document: &Document, values: &Values, layout: &Layout, numbers: &Numbers) -> String {
    let mut out = String::new();
    let mut last: Option<&Item> = None;
    // A coisa que se está a dizer, e onde começou o nome dela.
    let mut open: Option<(usize, usize)> = None;
    let mut told = BTreeSet::new();
    // Com uma janela da página aberta, o resto não responde.
    let modal = page::modal(document);
    if modal.is_some() {
        out.push_str("(a página abriu uma janela; o resto só responde depois de ela se fechar)\n\n");
    }
    for item in layout.items.iter().filter(|item| modal.is_none_or(|modal| document.is_inside(item.source, modal))) {
        let node = numbers.target(document, item);
        if let Some(host) = node.filter(|node| numbers.editors.contains(node)) {
            if !told.insert(host) {
                continue;
            }
            if let Some((open, from)) = open.take() {
                close(document, &mut out, open, from, false);
            }
            out.push('\n');
            out.push_str(&numbers.mark(document, values, host));
            // O que se pede ao escrever nele costuma estar no parágrafo vazio.
            let placeholder = || document.inside(host).into_iter().find_map(|node| document.nodes[node].attribute("data-placeholder"));
            if let Some(name) = hint(document, host).or_else(|| placeholder().map(String::from)) {
                out.push(' ');
                out.push_str(name.trim_end_matches(':'));
            }
            let text = editable::content(document, host);
            out.push_str(&if text.is_empty() { String::from(": (vazio)\n") } else { format!(": \"{text}\"\n") });
            last = Some(item);
            continue;
        }
        // O nome de um botão diz-se uma vez só, tenha ele dentro o que tiver.
        if last.is_some_and(|last| matches!(last.kind, Kind::Field(_)) && last.node == node) && node.is_some_and(|node| document.nodes[node].name == "button") {
            continue;
        }
        // Enquanto uma imagem não chega, o que ela diz está lá escrito, talvez em várias linhas.
        let is_picture = |item: &Item| matches!(item.kind, Kind::Text { .. }) && document.nodes[item.source].name == "img";
        if is_picture(item) && last.is_some_and(|last| is_picture(last) && last.source == item.source) {
            continue;
        }
        let picture = if let Kind::Picture(picture) = item.kind { Some(picture) } else { Some(item.source).filter(|_| is_picture(item)) };
        let text = match &item.kind {
            _ if picture.is_some() => {
                let alt = picture.and_then(|picture| document.nodes[picture].attribute("alt")).unwrap_or("").trim();
                match (alt, node) {
                    ("", None) => continue,
                    (_, Some(_)) => alt.to_string(),
                    _ => format!("[imagem] {alt}"),
                }
            }
            Kind::Text { text, .. } => text.to_string(),
            Kind::Dot(_) => String::from("-"),
            Kind::Field(_) => String::new(),
            Kind::Fill(_) | Kind::Panel(_) if node.is_some() => String::new(),
            Kind::Fill(_) | Kind::Panel(_) | Kind::Anchor | Kind::Gap(_) | Kind::Bend(_) | Kind::Round(_) | Kind::Scroll(_) | Kind::Picture(_) => continue,
        };
        let is_list = matches!(item.kind, Kind::Dot(_)) && out.rsplit('\n').next().is_some_and(|line| line.starts_with("- "));
        let gap = if is_list { "\n" } else { last.map_or("", |last| between(last, item)) };
        // Dois botões encostados não são uma palavra só.
        let is_apart = |item: &Item| matches!(item.kind, Kind::Field(_));
        let gap = if gap.is_empty() && last.is_some_and(|last| is_apart(last) || is_apart(item)) { " " } else { gap };
        let is_same = open.is_some_and(|(open, _)| Some(open) == node);
        if let (Some((node, from)), false) = (open, is_same) {
            close(document, &mut out, node, from, !gap.contains('\n'));
            open = None;
        }
        // O que está dentro de uma ligação fica todo na mesma linha.
        out.push_str(if is_same && gap.contains('\n') { " / " } else { gap });
        last = Some(item);
        if out.is_empty() || out.ends_with('\n') {
            out.push_str(&"#".repeat(heading(document, item.source)));
            if out.ends_with('#') {
                out.push(' ');
            }
        }
        let Some(node) = node.filter(|_| !is_same) else {
            out.push_str(&text);
            if matches!(item.kind, Kind::Field(_)) {
                out.push_str(&gauge(document, values, item.source));
            }
            continue;
        };
        out.push_str(&numbers.mark(document, values, node));
        match page::field(document, node) {
            // A barra que enche não se usa: lê-se.
            Some(Field::Check | Field::Radio) => {}
            Some(Field::Submit | Field::Button) => out.push_str(&format!(" {}", page::button_label(document, node))),
            Some(_) => {
                // Se há um nome ao lado, já foi dito.
                let name = if label(document, node).is_some() { None } else { hint(document, node) };
                let name = name.map_or(String::new(), |name| format!(" {}", name.trim_end_matches(':')));
                out.push_str(&format!("{name}: {}", content(document, values, node)));
            }
            None => {
                out.push(' ');
                if document.nodes[node].name == "audio" {
                    let state = values.get(&node).map_or("parado", |value| &value.text);
                    out.push_str(&format!("{}: {state}", hint(document, node).unwrap_or_else(|| String::from("som"))));
                    continue;
                }
                open = Some((node, out.len()));
                out.push_str(&text);
            }
        }
    }
    if let Some((node, from)) = open {
        close(document, &mut out, node, from, false);
    }
    tidy(&out)
}

/// Acaba o nome de uma ligação. Se a linha continua, vai entre aspas, para se saber até onde.
fn close(document: &Document, out: &mut String, node: usize, from: usize, continues: bool) {
    let name = out[from..].trim_matches([' ', '/']).to_string();
    let name = if name.is_empty() { hint(document, node).unwrap_or_default() } else { name };
    out.truncate(from);
    out.push_str(&if continues { format!("\"{name}\"") } else { name });
}

/// De que tamanho é o título onde isto está, ou zero.
fn heading(document: &Document, node: usize) -> usize {
    let mut at = Some(node);
    while let Some(node) = at {
        let element = &document.nodes[node];
        if let Some(level) = element.name.strip_prefix('h').and_then(|level| level.parse::<usize>().ok()).filter(|level| (1..=6).contains(level)) {
            return level;
        }
        at = element.parent;
    }
    0
}

/// Sem espaços no fim das linhas, nem mais do que uma linha vazia seguida.
fn tidy(text: &str) -> String {
    let mut out = String::new();
    let mut is_empty = true;
    for line in text.lines().map(str::trim) {
        if line.is_empty() && is_empty {
            continue;
        }
        is_empty = line.is_empty();
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// As linhas de um texto que não estão no outro. Se uma se repete, conta cada vez.
fn missing<'a>(from: &'a str, other: &'a str) -> Vec<&'a str> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for line in other.lines() {
        *counts.entry(line).or_default() += 1;
    }
    let mut found = Vec::new();
    for line in from.lines().filter(|line| !line.is_empty()) {
        match counts.get_mut(line) {
            Some(count) if *count > 0 => *count -= 1,
            _ => found.push(line),
        }
    }
    found
}

/// O que saiu de um texto e o que apareceu, linha a linha.
pub fn differences<'a>(before: &'a str, after: &'a str) -> (Vec<&'a str>, Vec<&'a str>) {
    (missing(before, after), missing(after, before))
}
