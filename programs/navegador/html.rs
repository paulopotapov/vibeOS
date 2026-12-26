//! Lê HTML e faz dele uma árvore. As páginas a sério vêm cheias de enganos: nada aqui
//! é um erro, só se faz o melhor que se consegue.

use super::scrolls::Scrolls;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Mais fundo do que isto, as etiquetas ficam ao lado umas das outras.
const MAX_DEPTH: usize = 100;
/// Os programas das páginas podem ir mais fundo, mas nem tudo se segue até lá.
const MAX_LEVELS: usize = 600;
const MAX_NODES: usize = 200_000;

pub struct Node {
    /// Em minúsculas; vazio se for só texto. Os que não são etiquetas começam por `#`.
    pub name: String,
    pub text: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<usize>,
    pub parent: Option<usize>,
    /// O formulário a que pertence, se for um campo.
    pub form: Option<usize>,
    /// Há um programa da página que pode saber deste nó.
    pub is_known: bool,
}

impl Node {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(other, _)| other == name).map(|(_, value)| &value[..])
    }
}

/// Uma página. O nó zero tem tudo dentro.
#[derive(Default)]
pub struct Document {
    pub nodes: Vec<Node>,
    /// O que está dentro de cada `<template>`, que não faz parte da página.
    pub contents: BTreeMap<usize, usize>,
    /// Nós que ninguém usa. Os de `dropped` ainda podem ter coisas guardadas em nome deles.
    pub free: Vec<usize>,
    pub dropped: Vec<usize>,
    /// Quanto deslizou cada caixa.
    pub scrolls: Scrolls,
}

/// O nome dos comentários, e o dos nós que só servem para levar outros dentro.
pub const COMMENT: &str = "#comment";
pub const FRAGMENT: &str = "#fragment";

/// Nunca têm nada dentro, nem etiqueta a fechar.
fn is_empty_element(name: &str) -> bool {
    matches!(name, "area" | "base" | "br" | "col" | "embed" | "hr" | "img" | "input" | "link" | "meta" | "param" | "source" | "track" | "wbr")
}

/// O que está dentro destas não é HTML.
fn is_raw(name: &str) -> bool {
    matches!(name, "script" | "style" | "textarea" | "title" | "xmp" | "iframe" | "noembed" | "noframes")
}

pub fn is_block(name: &str) -> bool {
    matches!(
        name,
        "address" | "article" | "aside" | "blockquote" | "body" | "center" | "dd" | "details" | "dialog" | "div" | "dl" | "dt" | "fieldset"
            | "figcaption" | "figure" | "footer" | "form" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "header" | "hr" | "html" | "li" | "main"
            | "menu" | "nav" | "ol" | "p" | "pre" | "section" | "summary" | "table" | "tbody" | "td" | "tfoot" | "th" | "thead" | "tr" | "ul"
            | "caption" | "legend" | "xmp"
    )
}

/// Se `new` fecha `open` sozinho, e a partir de onde já não se procura mais.
fn closes(new: &str, open: &str) -> bool {
    match new {
        "li" => open == "li",
        "dt" | "dd" => matches!(open, "dt" | "dd"),
        "tr" => matches!(open, "tr" | "td" | "th"),
        "td" | "th" => matches!(open, "td" | "th"),
        "tbody" | "thead" | "tfoot" => matches!(open, "tbody" | "thead" | "tfoot" | "tr" | "td" | "th"),
        "option" => open == "option",
        "optgroup" => matches!(open, "option" | "optgroup"),
        _ => is_block(new) && open == "p",
    }
}

fn is_wall(new: &str, open: &str) -> bool {
    if open.starts_with('#') {
        return true;
    }
    match new {
        "li" => matches!(open, "ul" | "ol" | "menu"),
        "dt" | "dd" => open == "dl",
        "tr" | "td" | "th" | "tbody" | "thead" | "tfoot" => open == "table",
        "option" | "optgroup" => open == "select",
        // Um parágrafo aberto fora de uma tabela continua aberto lá dentro.
        _ => matches!(open, "td" | "th" | "table" | "button" | "li" | "div"),
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('\u{a0}', "&nbsp;").replace('<', "&lt;").replace('>', "&gt;")
}

struct Reader<'a> {
    rest: &'a str,
    document: Document,
    /// Do mais de fora para o mais de dentro.
    open: Vec<usize>,
    form: Option<usize>,
    /// A última etiqueta acabou em `/>`.
    is_whole: bool,
    /// Não vem mais nada: o que ficou a meio conta como está.
    is_last: bool,
}

/// Uma leitura que se pode retomar, à medida que a página chega. Os nós vão para sempre o
/// mesmo documento, e o que vem a meio fica à espera do resto.
#[allow(dead_code)] // O Navegador ainda lê tudo de uma vez.
pub struct Parser {
    pending: String,
    /// O princípio de uma letra cujos bytes ainda não chegaram todos.
    cut: Vec<u8>,
    open: Vec<usize>,
    form: Option<usize>,
}

#[allow(dead_code)]
impl Parser {
    pub fn new(node: usize) -> Self {
        Self { pending: String::new(), cut: Vec::new(), open: Vec::from([node]), form: None }
    }

    /// Mais bytes em UTF-8.
    pub fn push_bytes(&mut self, document: &mut Document, data: &[u8]) {
        let mut bytes = core::mem::take(&mut self.cut);
        bytes.extend_from_slice(data);
        let mut rest = &bytes[..];
        loop {
            let Err(error) = core::str::from_utf8(rest) else {
                self.pending.push_str(&String::from_utf8_lossy(rest));
                break;
            };
            let (good, bad) = rest.split_at(error.valid_up_to());
            self.pending.push_str(&String::from_utf8_lossy(good));
            let Some(length) = error.error_len() else {
                self.cut = bad.to_vec();
                break;
            };
            self.pending.push('\u{fffd}');
            rest = &bad[length..];
        }
        self.advance(document, false);
    }

    pub fn push(&mut self, document: &mut Document, text: &str) {
        self.pending.push_str(text);
        self.advance(document, false);
    }

    /// A página acabou.
    pub fn finish(&mut self, document: &mut Document) {
        if !core::mem::take(&mut self.cut).is_empty() {
            self.pending.push('\u{fffd}');
        }
        self.advance(document, true);
    }

    fn advance(&mut self, document: &mut Document, is_last: bool) {
        let pending = core::mem::take(&mut self.pending);
        let open = core::mem::take(&mut self.open);
        let mut reader = Reader { rest: &pending, document: core::mem::take(document), open, form: self.form, is_whole: false, is_last };
        reader.run();
        (self.open, self.form) = (reader.open, reader.form);
        if reader.document.has_room() {
            self.pending = reader.rest.to_string();
        }
        *document = reader.document;
        // Um programa que esvazie um destes não o pode dar a outro: ainda se escreve lá.
        for node in self.open.iter().chain(&self.form) {
            document.nodes[*node].is_known = true;
        }
    }
}

impl Document {
    pub fn parse(source: &str) -> Self {
        let mut document = Document::default();
        document.create("", "");
        document.read(source, 0);
        document
    }

    /// Lê mais HTML para dentro de um nó.
    pub fn read(&mut self, source: &str, node: usize) {
        let open = Vec::from([node]);
        let mut reader = Reader { rest: source, document: core::mem::take(self), open, form: None, is_whole: false, is_last: true };
        reader.run();
        *self = reader.document;
    }

    pub fn has_room(&self) -> bool {
        self.nodes.len() - self.free.len() < MAX_NODES
    }

    /// Um nó novo, que ainda não está em lado nenhum.
    pub fn create(&mut self, name: &str, text: &str) -> usize {
        let node = Node {
            name: name.to_string(),
            text: text.to_string(),
            attributes: Vec::new(),
            children: Vec::new(),
            parent: None,
            form: None,
            is_known: false,
        };
        if let Some(index) = self.free.pop() {
            self.nodes[index] = node;
            return index;
        }
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    pub fn detach(&mut self, node: usize) {
        if let Some(parent) = self.nodes[node].parent.take() {
            self.nodes[parent].children.retain(|child| *child != node);
        }
    }

    /// Põe `node` dentro de `parent`, antes de `before` ou no fim. Um nó que só leva outros
    /// fica vazio, e são eles que entram.
    pub fn insert(&mut self, parent: usize, node: usize, before: Option<usize>) {
        let new = if self.nodes[node].name == FRAGMENT {
            core::mem::take(&mut self.nodes[node].children)
        } else {
            self.detach(node);
            Vec::from([node])
        };
        new.iter().for_each(|child| self.nodes[*child].parent = Some(parent));
        let children = &mut self.nodes[parent].children;
        let at = before.and_then(|before| children.iter().position(|child| *child == before)).unwrap_or(children.len());
        children.splice(at..at, new);
    }

    /// Tira tudo de dentro de um nó. O que nenhum programa conhece fica livre para outros.
    pub fn clear(&mut self, node: usize) {
        for child in core::mem::take(&mut self.nodes[node].children) {
            self.nodes[child].parent = None;
            let all = self.inside(child);
            if !all.iter().any(|node| self.nodes[*node].is_known || self.contents.contains_key(node)) {
                self.dropped.extend(all);
            }
        }
    }

    /// Os nós de `dropped` já não têm nada guardado em lado nenhum.
    pub fn recycle(&mut self) {
        for node in &self.dropped {
            self.scrolls.forget(*node);
        }
        self.free.append(&mut self.dropped);
    }

    pub fn is_inside(&self, node: usize, outer: usize) -> bool {
        let mut at = Some(node);
        while let Some(node) = at {
            if node == outer {
                return true;
            }
            at = self.nodes[node].parent;
        }
        false
    }

    /// Uma cópia, com ou sem o que tem dentro.
    pub fn copy(&mut self, node: usize, is_deep: bool) -> usize {
        self.copy_down(node, if is_deep { MAX_LEVELS } else { 0 })
    }

    fn copy_down(&mut self, node: usize, levels: usize) -> usize {
        let Node { name, text, .. } = &self.nodes[node];
        let (name, text) = (name.clone(), text.clone());
        let new = self.create(&name, &text);
        // As marcas do navegador, que têm um espaço no nome, são só do original.
        self.nodes[new].attributes = self.nodes[node].attributes.iter().filter(|(name, _)| !name.starts_with(' ')).cloned().collect();
        if let Some(content) = self.contents.get(&node).copied() {
            let content = if levels > 0 { self.copy_down(content, levels - 1) } else { self.create(FRAGMENT, "") };
            self.contents.insert(new, content);
        }
        if levels > 0 && self.has_room() {
            for child in self.nodes[node].children.clone() {
                let child = self.copy_down(child, levels - 1);
                self.insert(new, child, None);
            }
        }
        new
    }

    /// Faz os `<html>`, `<head>` e `<body>` que a página não escreveu, que os programas
    /// contam com eles.
    pub fn complete(&mut self, root: usize) {
        let find = |document: &Self, inside: usize, name: &str| {
            document.nodes[inside].children.iter().copied().find(|child| document.nodes[*child].name == name)
        };
        let html = find(self, root, "html").unwrap_or_else(|| self.create("html", ""));
        let head = find(self, html, "head").or_else(|| find(self, root, "head")).unwrap_or_else(|| self.create("head", ""));
        let body = find(self, html, "body").or_else(|| find(self, root, "body")).unwrap_or_else(|| self.create("body", ""));
        let mut is_start = true;
        let own = core::mem::take(&mut self.nodes[html].children);
        for child in core::mem::take(&mut self.nodes[root].children).into_iter().flat_map(|child| if child == html { own.clone() } else { Vec::from([child]) }) {
            self.nodes[child].parent = None;
            if child == head || child == body {
                is_start &= child == head;
                continue;
            }
            let node = &self.nodes[child];
            let is_blank = node.name.is_empty() && node.text.trim().is_empty();
            is_start &= is_blank || matches!(&node.name[..], "title" | "meta" | "link" | "style" | "script" | "base" | "template" | COMMENT);
            self.insert(if is_start { head } else { body }, child, None);
        }
        self.insert(html, head, None);
        self.insert(html, body, None);
        self.insert(root, html, None);
    }

    /// O HTML de um nó, com a etiqueta dele ou só o que tem dentro.
    pub fn html(&self, node: usize, is_outer: bool) -> String {
        let mut out = String::new();
        self.write(node, is_outer, MAX_LEVELS, &mut out);
        out
    }

    fn write(&self, index: usize, is_outer: bool, levels: usize, out: &mut String) {
        if levels == 0 {
            return;
        }
        let node = &self.nodes[index];
        if node.name.is_empty() && index != 0 {
            let is_raw = node.parent.is_some_and(|parent| is_raw(&self.nodes[parent].name) && !matches!(&self.nodes[parent].name[..], "textarea" | "title"));
            out.push_str(&if is_raw { node.text.clone() } else { escape(&node.text) });
            return;
        }
        if node.name == COMMENT {
            *out += "<!--";
            *out += &node.text;
            *out += "-->";
            return;
        }
        let has_tag = is_outer && !node.name.is_empty() && !node.name.starts_with('#');
        if has_tag {
            out.push('<');
            *out += &node.name;
            for (name, value) in node.attributes.iter().filter(|(name, _)| !name.starts_with(' ')) {
                *out += &alloc::format!(" {name}=\"{}\"", value.replace('&', "&amp;").replace('\u{a0}', "&nbsp;").replace('"', "&quot;"));
            }
            out.push('>');
            if is_empty_element(&node.name) {
                return;
            }
        }
        let content = self.contents.get(&index).map(|content| &self.nodes[*content].children);
        node.children.iter().chain(content.into_iter().flatten()).for_each(|child| self.write(*child, true, levels - 1, out));
        if has_tag {
            *out += "</";
            *out += &node.name;
            out.push('>');
        }
    }

    /// Todos os nós dentro deste, pela ordem da página.
    pub fn inside(&self, node: usize) -> Vec<usize> {
        let mut found = Vec::new();
        let mut waiting = Vec::from([node]);
        while let Some(next) = waiting.pop() {
            found.push(next);
            waiting.extend(self.nodes[next].children.iter().rev());
        }
        found
    }

    /// O texto que está dentro de um nó, com os espaços arrumados.
    pub fn text(&self, node: usize) -> String {
        let mut text = String::new();
        for index in self.inside(node) {
            if self.nodes[index].name.is_empty() {
                text.push_str(&self.nodes[index].text);
            }
        }
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.inside(0).into_iter().find(|node| self.nodes[*node].name == name)
    }

    /// Desligado, ele ou o conjunto de campos onde está.
    pub fn is_disabled(&self, node: usize) -> bool {
        let is_off = |node: usize| self.nodes[node].attribute("disabled").is_some();
        let mut at = self.nodes[node].parent;
        while let Some(outer) = at.filter(|outer| !(self.nodes[*outer].name == "fieldset" && is_off(*outer))) {
            at = self.nodes[outer].parent;
        }
        is_off(node) || at.is_some()
    }

    /// O formulário de um campo: o que o tem dentro, o que ele diz ser o dele, ou o que
    /// estava aberto quando ele apareceu.
    pub fn form(&self, node: usize) -> Option<usize> {
        if let Some(name) = self.nodes[node].attribute("form") {
            return self.inside(0).into_iter().find(|form| self.nodes[*form].name == "form" && self.nodes[*form].attribute("id") == Some(name));
        }
        let mut at = self.nodes[node].parent;
        while let Some(outer) = at {
            if self.nodes[outer].name == "form" {
                return Some(outer);
            }
            at = self.nodes[outer].parent;
        }
        self.nodes[node].form.filter(|form| self.nodes[*form].name == "form" && self.is_inside(*form, 0))
    }

    pub fn title(&self) -> Option<String> {
        self.find("title").map(|node| self.text(node)).filter(|title| !title.is_empty())
    }
}

impl<'a> Reader<'a> {
    fn add(&mut self, name: String, text: String, attributes: Vec<(String, String)>) -> usize {
        let index = self.document.create(&name, &text);
        let parent = self.open.last().copied();
        let node = &mut self.document.nodes[index];
        (node.attributes, node.parent, node.form) = (attributes, parent, self.form);
        if let Some(parent) = parent {
            self.document.nodes[parent].children.push(index);
        }
        index
    }

    fn name(&self, node: usize) -> &str {
        &self.document.nodes[node].name
    }

    /// Avança até `end`, que não conta. Se não houver, até ao fim.
    fn until(&mut self, end: &str) -> &'a str {
        let (before, after) = self.rest.split_once(end).unwrap_or((self.rest, ""));
        self.rest = after;
        before
    }

    fn run(&mut self) {
        while !self.rest.is_empty() && self.document.has_room() && self.step() {}
    }

    /// Falso se o que vem a seguir ainda não chegou todo; nesse caso não mexe em nada.
    fn step(&mut self) -> bool {
        let Some(tag) = self.rest.strip_prefix('<') else {
            let end = self.rest.find('<');
            if end.is_none() && !self.is_last {
                return false;
            }
            let end = end.unwrap_or(self.rest.len());
            let (text, rest) = self.rest.split_at(end);
            self.rest = rest;
            self.add(String::new(), decode(text), Vec::new());
            return true;
        };
        let end = if tag.starts_with("!--") { "-->" } else { ">" };
        if !self.is_last && (tag.is_empty() || tag.starts_with(['!', '?', '/']) && !tag.contains(end)) {
            return false;
        }
        if let Some(rest) = tag.strip_prefix("!--") {
            self.rest = rest;
            let text = self.until("-->");
            self.add(COMMENT.to_string(), text.to_string(), Vec::new());
        } else if tag.starts_with(['!', '?']) {
            self.until(">");
        } else if let Some(rest) = tag.strip_prefix('/') {
            self.rest = rest;
            let name = self.until(">").split_ascii_whitespace().next().unwrap_or("").to_ascii_lowercase();
            self.close(&name);
        } else if tag.starts_with(|letter: char| letter.is_ascii_alphabetic()) {
            let whole = self.rest;
            self.rest = tag;
            if !self.open_tag() {
                self.rest = whole;
                return false;
            }
        } else {
            self.rest = tag;
            self.add(String::new(), "<".to_string(), Vec::new());
        }
        true
    }

    fn open_tag(&mut self) -> bool {

        let end = self.rest.find(|letter: char| letter.is_ascii_whitespace() || matches!(letter, '/' | '>')).unwrap_or(self.rest.len());
        let name = self.rest[..end].to_ascii_lowercase();
        self.rest = &self.rest[end..];
        let (attributes, is_ended) = self.attributes();
        // Um programa só entra na página quando já cá está inteiro.
        if !self.is_last && (!is_ended || is_raw(&name) && !has_end(self.rest, &name)) {
            return false;
        }
        // Fecha o que ficou aberto e não pode ter isto dentro.
        while let Some(at) = self.open.iter().rposition(|node| closes(&name, self.name(*node))) {
            if self.open[at + 1..].iter().any(|node| is_wall(&name, self.name(*node))) {
                break;
            }
            self.open.truncate(at);
        }
        // As linhas de uma tabela estão sempre num corpo, e as casas numa linha.
        for (needs, outer) in [("tbody", &["table"][..]), ("tr", &["tbody", "thead", "tfoot"])] {
            let is_loose = self.open.last().is_some_and(|open| outer.contains(&self.name(*open)));
            if is_loose && (matches!(&name[..], "td" | "th") || name == "tr" && needs == "tbody") {
                let node = self.add(needs.to_string(), String::new(), Vec::new());
                self.open.push(node);
            }
        }
        let node = self.add(name.clone(), String::new(), attributes);
        if name == "form" {
            self.form = Some(node);
        }
        // Num desenho, as etiquetas podem fechar-se a si próprias.
        let is_drawing = matches!(&name[..], "svg" | "math") || self.open.iter().any(|node| matches!(self.name(*node), "svg" | "math"));
        if is_empty_element(&name) || self.is_whole && is_drawing {
            return true;
        }
        if self.open.len() < MAX_DEPTH {
            self.open.push(node);
            if name == "template" {
                let content = self.document.create(FRAGMENT, "");
                self.document.contents.insert(node, content);
                self.open.push(content);
            }
        }
        if is_raw(&name) {
            let text = self.raw(&name);
            // Uma linha vazia logo ao princípio é só para o HTML ficar bonito.
            let text = if name == "textarea" { text.strip_prefix("\r\n").or(text.strip_prefix('\n')).unwrap_or(text) } else { text };
            let text = if matches!(&name[..], "textarea" | "title") { decode(text) } else { text.to_string() };
            let text = self.document.create("", &text);
            self.document.insert(node, text, None);
            self.close(&name);
        }
        true
    }

    /// Tudo até `</nome`.
    fn raw(&mut self, name: &str) -> &'a str {
        let text = self.rest;
        let mut from = 0;
        while let Some(at) = text[from..].find("</").map(|at| at + from) {
            let after = &text.as_bytes()[at + 2..];
            if after.len() >= name.len() && after[..name.len()].eq_ignore_ascii_case(name.as_bytes()) {
                self.rest = &text[at..];
                self.until(">");
                return &text[..at];
            }
            from = at + 2;
        }
        self.rest = "";
        text
    }

    fn close(&mut self, name: &str) {
        if name == "form" {
            self.form = None;
        }
        // Um `</b>` perdido não fecha a tabela onde está.
        let last = self.open.iter().skip(1).rposition(|node| self.name(*node) == name).map(|at| at + 1);
        if let Some(at) = last {
            let wall = |node: &usize| matches!(self.name(*node), "table" | "td" | "th");
            if matches!(name, "table" | "body" | "html" | "tr" | "tbody" | "thead" | "tfoot") || !self.open[at + 1..].iter().any(wall) {
                self.open.truncate(at);
            }
        } else if name == "br" || name == "p" {
            self.add(name.to_string(), String::new(), Vec::new());
        }
    }

    /// Os atributos, e se a etiqueta chegou a fechar.
    fn attributes(&mut self) -> (Vec<(String, String)>, bool) {
        let mut found: Vec<(String, String)> = Vec::new();
        loop {
            let before = self.rest;
            self.rest = self.rest.trim_start_matches(|letter: char| letter.is_ascii_whitespace() || letter == '/');
            self.is_whole = before[..before.len() - self.rest.len()].ends_with('/');
            if let Some(rest) = self.rest.strip_prefix('>') {
                self.rest = rest;
                return (found, true);
            }
            if self.rest.is_empty() {
                return (found, false);
            }
            // Um `=` logo ao princípio conta como parte do nome.
            let stop = |letter: char| letter.is_ascii_whitespace() || matches!(letter, '/' | '>' | '=');
            let first = self.rest.chars().next().map_or(0, char::len_utf8);
            let end = self.rest[first..].find(stop).map_or(self.rest.len(), |end| end + first);
            let name = self.rest[..end].to_ascii_lowercase();
            self.rest = self.rest[end..].trim_start();
            let mut value = String::new();
            if let Some(rest) = self.rest.strip_prefix('=') {
                self.rest = rest.trim_start();
                let text = match self.rest.chars().next() {
                    Some(quote @ ('"' | '\'')) => {
                        self.rest = &self.rest[1..];
                        self.until(quote.encode_utf8(&mut [0; 4]))
                    }
                    _ => {
                        let end = self.rest.find(|letter: char| letter.is_ascii_whitespace() || letter == '>').unwrap_or(self.rest.len());
                        let (text, rest) = self.rest.split_at(end);
                        self.rest = rest;
                        text
                    }
                };
                value = decode(text);
            }
            if found.len() < 100 && !found.iter().any(|(other, _)| *other == name) {
                found.push((name, value));
            }
        }
    }
}

/// Se o `</nome>` de uma destas já chegou.
fn has_end(text: &str, name: &str) -> bool {
    text.as_bytes()
        .windows(name.len() + 2)
        .position(|at| at.starts_with(b"</") && at[2..].eq_ignore_ascii_case(name.as_bytes()))
        .is_some_and(|at| text.as_bytes()[at..].contains(&b'>'))
}

/// Os nomes que se podem dar a uma letra, separados por espaços: nome e letra.
const NAMES: &str = "amp & lt < gt > quot \" apos ' nbsp \u{a0} copy © reg ® trade ™ hellip … mdash — ndash – lsquo ‘ rsquo ’ sbquo ‚ \
    ldquo “ rdquo ” bdquo „ laquo « raquo » lsaquo ‹ rsaquo › bull • middot · euro € pound £ yen ¥ cent ¢ sect § para ¶ deg ° \
    plusmn ± times × divide ÷ minus − frac12 ½ frac14 ¼ frac34 ¾ sup1 ¹ sup2 ² sup3 ³ micro µ ordf ª ordm º iexcl ¡ iquest ¿ \
    larr ← uarr ↑ rarr → darr ↓ harr ↔ infin ∞ ne ≠ le ≤ ge ≥ asymp ≈ radic √ pi π sum ∑ check ✓ star ☆ hearts ♥ \
    aacute á agrave à acirc â atilde ã auml ä aring å aelig æ eacute é egrave è ecirc ê euml ë iacute í igrave ì icirc î iuml ï \
    oacute ó ograve ò ocirc ô otilde õ ouml ö oslash ø uacute ú ugrave ù ucirc û uuml ü ccedil ç ntilde ñ yacute ý yuml ÿ szlig ß \
    Aacute Á Agrave À Acirc Â Atilde Ã Auml Ä Aring Å AElig Æ Eacute É Egrave È Ecirc Ê Euml Ë Iacute Í Igrave Ì Icirc Î Iuml Ï \
    Oacute Ó Ograve Ò Ocirc Ô Otilde Õ Ouml Ö Oslash Ø Uacute Ú Ugrave Ù Ucirc Û Uuml Ü Ccedil Ç Ntilde Ñ Yacute Ý \
    acute ´ uml ¨ cedil ¸ not ¬ curren ¤ brvbar ¦ macr ¯ dagger † permil ‰ alpha α beta β gamma γ delta δ lambda λ mu μ omega ω";

/// Troca `&amp;` e companhia pelas letras que querem dizer.
pub fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let is_name = |letter: char| letter.is_ascii_alphanumeric() || letter == '#';
        let end = rest.find(|letter| !is_name(letter)).unwrap_or(rest.len());
        let name = &rest[..end];
        let letter = match name.strip_prefix('#') {
            Some(number) => match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => number.parse().ok(),
            }
            .map(old_letter),
            // Sem ponto e vírgula só contam os mais usados: `&copy=1` pode ser um endereço.
            None if rest[end..].starts_with(';') || matches!(name, "amp" | "lt" | "gt" | "quot" | "nbsp") => find_name(name),
            None => None,
        };
        match letter {
            Some(letter) => {
                out.push(letter);
                rest = rest[end..].strip_prefix(';').unwrap_or(&rest[end..]);
            }
            None => out.push('&'),
        }
    }
    out.push_str(rest);
    out
}

fn find_name(name: &str) -> Option<char> {
    let mut words = NAMES.split([' ']).filter(|word| !word.is_empty());
    while let (Some(other), Some(letter)) = (words.next(), words.next()) {
        if other == name {
            return letter.chars().next();
        }
    }
    None
}

/// De 128 a 159 são letras do Windows, que ainda aparecem por aí.
fn old_letter(number: u32) -> char {
    const WINDOWS: [char; 32] = [
        '€', '?', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '?', 'Ž', '?', '?', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š',
        '›', 'œ', '?', 'ž', 'Ÿ',
    ];
    match number {
        0 => '\u{fffd}',
        128..=159 => WINDOWS[number as usize - 128],
        number => char::from_u32(number).unwrap_or('\u{fffd}'),
    }
}
