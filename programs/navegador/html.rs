//! Lê HTML e faz dele uma árvore. As páginas a sério vêm cheias de enganos: nada aqui
//! é um erro, só se faz o melhor que se consegue.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Mais fundo do que isto, as etiquetas ficam ao lado umas das outras.
const MAX_DEPTH: usize = 100;
const MAX_NODES: usize = 200_000;

pub struct Node {
    /// Em minúsculas; vazio se for só texto.
    pub name: String,
    pub text: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<usize>,
    /// O formulário a que pertence, se for um campo.
    pub form: Option<usize>,
}

impl Node {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(other, _)| other == name).map(|(_, value)| &value[..])
    }
}

/// Uma página. O nó zero tem tudo dentro.
pub struct Document {
    pub nodes: Vec<Node>,
}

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
    match new {
        "li" => matches!(open, "ul" | "ol" | "menu"),
        "dt" | "dd" => open == "dl",
        "tr" | "td" | "th" | "tbody" | "thead" | "tfoot" => open == "table",
        "option" | "optgroup" => open == "select",
        // Um parágrafo aberto fora de uma tabela continua aberto lá dentro.
        _ => matches!(open, "td" | "th" | "table" | "button" | "li" | "div"),
    }
}

struct Reader<'a> {
    rest: &'a str,
    document: Document,
    /// Do mais de fora para o mais de dentro.
    open: Vec<usize>,
    form: Option<usize>,
}

impl Document {
    pub fn parse(source: &str) -> Self {
        let mut reader = Reader { rest: source, document: Document { nodes: Vec::new() }, open: Vec::new(), form: None };
        reader.add(String::new(), String::new(), Vec::new());
        reader.open.push(0);
        while !reader.rest.is_empty() && reader.document.nodes.len() < MAX_NODES {
            reader.step();
        }
        reader.document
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
            text.push_str(&self.nodes[index].text);
        }
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.name == name)
    }

    pub fn title(&self) -> Option<String> {
        self.find("title").map(|node| self.text(node)).filter(|title| !title.is_empty())
    }
}

impl<'a> Reader<'a> {
    fn add(&mut self, name: String, text: String, attributes: Vec<(String, String)>) -> usize {
        let index = self.document.nodes.len();
        self.document.nodes.push(Node { name, text, attributes, children: Vec::new(), form: self.form });
        if let Some(parent) = self.open.last() {
            self.document.nodes[*parent].children.push(index);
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

    fn step(&mut self) {
        let Some(tag) = self.rest.strip_prefix('<') else {
            let end = self.rest.find('<').unwrap_or(self.rest.len());
            let (text, rest) = self.rest.split_at(end);
            self.rest = rest;
            self.add(String::new(), decode(text), Vec::new());
            return;
        };
        if let Some(rest) = tag.strip_prefix("!--") {
            self.rest = rest;
            self.until("-->");
        } else if tag.starts_with(['!', '?']) {
            self.until(">");
        } else if let Some(rest) = tag.strip_prefix('/') {
            self.rest = rest;
            let name = self.until(">").split_ascii_whitespace().next().unwrap_or("").to_ascii_lowercase();
            self.close(&name);
        } else if tag.starts_with(|letter: char| letter.is_ascii_alphabetic()) {
            self.rest = tag;
            self.open_tag();
        } else {
            self.rest = tag;
            self.add(String::new(), "<".to_string(), Vec::new());
        }
    }

    fn open_tag(&mut self) {
        let end = self.rest.find(|letter: char| letter.is_ascii_whitespace() || matches!(letter, '/' | '>')).unwrap_or(self.rest.len());
        let name = self.rest[..end].to_ascii_lowercase();
        self.rest = &self.rest[end..];
        let attributes = self.attributes();
        // Fecha o que ficou aberto e não pode ter isto dentro.
        while let Some(at) = self.open.iter().rposition(|node| closes(&name, self.name(*node))) {
            if self.open[at + 1..].iter().any(|node| is_wall(&name, self.name(*node))) {
                break;
            }
            self.open.truncate(at);
        }
        let node = self.add(name.clone(), String::new(), attributes);
        if name == "form" {
            self.form = Some(node);
        }
        if is_empty_element(&name) {
            return;
        }
        if self.open.len() < MAX_DEPTH {
            self.open.push(node);
        }
        if is_raw(&name) {
            let text = self.raw(&name);
            let text = if matches!(&name[..], "textarea" | "title") { decode(text) } else { text.to_string() };
            let parent = self.document.nodes.len();
            self.document.nodes.push(Node { name: String::new(), text, attributes: Vec::new(), children: Vec::new(), form: None });
            self.document.nodes[node].children.push(parent);
            self.close(&name);
        }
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
        let last = self.open.iter().rposition(|node| self.name(*node) == name && *node != 0);
        if let Some(at) = last {
            let wall = |node: &usize| matches!(self.name(*node), "table" | "td" | "th");
            if matches!(name, "table" | "body" | "html" | "tr" | "tbody" | "thead" | "tfoot") || !self.open[at + 1..].iter().any(wall) {
                self.open.truncate(at);
            }
        } else if name == "br" || name == "p" {
            self.add(name.to_string(), String::new(), Vec::new());
        }
    }

    fn attributes(&mut self) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = Vec::new();
        loop {
            self.rest = self.rest.trim_start_matches(|letter: char| letter.is_ascii_whitespace() || letter == '/');
            if let Some(rest) = self.rest.strip_prefix('>') {
                self.rest = rest;
                return found;
            }
            if self.rest.is_empty() {
                return found;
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
