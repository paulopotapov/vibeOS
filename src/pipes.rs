//! Comandos que se juntam: `ls | find .vibe | count`, e `date > hoje.txt`. Primeiro
//! corre um até ao fim, e o que ele mostrar é o que o seguinte recebe.

use alloc::string::String;
use alloc::vec::Vec;

/// Uma linha partida: os comandos, por ordem, o ficheiro de onde vem a entrada,
/// e o ficheiro onde guardar o fim.
#[derive(Debug, PartialEq, Default)]
pub struct Pipeline<'a> {
    pub commands: Vec<&'a str>,
    pub input: Option<&'a str>,
    /// O nome, e se é para acrescentar em vez de substituir.
    pub file: Option<(&'a str, bool)>,
}

/// Estes ficam com tudo o que vier a seguir, porque | e > podem fazer parte: num
/// programa que se está a escrever, por exemplo, ou numa música.
const GREEDY: [&str; 5] = ["write", "append", "play", "calc", "save"];

/// `None` se faltar um comando ou um nome.
pub fn split(line: &str) -> Option<Pipeline<'_>> {
    let mut pipeline = Pipeline::default();
    let mut rest = line.trim();
    loop {
        let greedy = GREEDY.contains(&rest.split(' ').next().unwrap_or(""));
        let mut quoted = false;
        let end = rest.find(|letter| {
            quoted ^= letter == '"';
            !quoted && matches!(letter, '|' | '>' | '<')
        });
        let (command, after) = match end.filter(|_| !greedy) {
            Some(end) => (rest[..end].trim(), Some(&rest[end..])),
            None => (rest, None),
        };
        if command.is_empty() {
            return None;
        }
        pipeline.commands.push(command);
        let Some(mut after) = after else { return Some(pipeline) };
        loop {
            let marker = after.chars().next()?;
            match marker {
                '|' => {
                    rest = after[1..].trim();
                    if rest.is_empty() {
                        return None;
                    }
                    break;
                }
                '>' => {
                    if pipeline.file.is_some() {
                        return None;
                    }
                    let name = after.trim_start_matches('>');
                    let count = after.len() - name.len();
                    let name = name.trim();
                    pipeline.file = Some((name, count == 2));
                    return (count <= 2 && !name.is_empty() && !name.contains(['|', '>', '<'])).then_some(pipeline);
                }
                '<' => {
                    if pipeline.input.is_some() {
                        return None;
                    }
                    let content = &after[1..];
                    let mut quoted = false;
                    let end = content.find(|letter| {
                        quoted ^= letter == '"';
                        !quoted && matches!(letter, '|' | '>' | '<')
                    });
                    let (name, next) = match end {
                        Some(index) => (content[..index].trim(), Some(&content[index..])),
                        None => (content.trim(), None),
                    };
                    if name.is_empty() {
                        return None;
                    }
                    pipeline.input = Some(name);
                    match next {
                        Some(next) => after = next,
                        None => return Some(pipeline),
                    }
                }
                _ => return None,
            }
        }
    }
}

fn lower(text: &str) -> String {
    text.to_lowercase()
}

/// As linhas onde aparece `wanted`, com o número delas. Não liga a maiúsculas.
pub fn find<'a>(text: &'a str, wanted: &str) -> impl Iterator<Item = (usize, &'a str)> {
    let wanted = lower(wanted);
    text.lines().enumerate().filter(move |(_, line)| lower(line).contains(&wanted)).map(|(index, line)| (index + 1, line))
}

/// Por ordem: de números, se todas as linhas começarem por um, senão de letras.
pub fn sort(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.lines().collect();
    let number = |line: &str| line.split_whitespace().next()?.parse::<f64>().ok().filter(|value| !value.is_nan());
    if lines.iter().all(|line| number(line).is_some()) {
        lines.sort_by(|a, b| number(a).partial_cmp(&number(b)).unwrap_or(core::cmp::Ordering::Equal));
    } else {
        lines.sort_by_cached_key(|line| lower(line));
    }
    lines
}

/// Linhas, palavras e letras.
pub fn count(text: &str) -> (usize, usize, usize) {
    (text.lines().count(), text.split_whitespace().count(), text.chars().count())
}

/// Uma instrução de um ficheiro de comandos: uma linha simples, um `if` ou um `for`.
#[derive(Debug, PartialEq, Clone)]
pub enum Node {
    Command { line: usize, text: String },
    If { line: usize, condition: String, then_body: Vec<Node>, else_body: Vec<Node> },
    For { line: usize, variable: String, list: String, body: Vec<Node> },
    While { line: usize, condition: String, body: Vec<Node> },
    Function { line: usize, name: String, body: Vec<Node> },
    Break { line: usize },
    Continue { line: usize },
    Return { line: usize, value: Option<String> },
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct ScriptError {
    pub line: usize,
    pub reason: &'static str,
}

#[derive(Debug, Clone)]
struct Clause {
    line: usize,
    text: String,
}

/// Parte um script em instruções, respeitando aspas e substituições `$(...)`.
fn clauses(source: &str) -> Vec<Clause> {
    let chars: Vec<char> = source.chars().collect();
    let mut clauses = Vec::new();
    let mut current = String::new();
    let mut clause_line = 0usize;
    let mut line = 1usize;
    let mut quote: Option<char> = None;
    let mut outer_quotes: Vec<Option<char>> = Vec::new();
    let mut depth = 0usize;
    let mut escaped = false;
    let flush = |clauses: &mut Vec<Clause>, current: &mut String, clause_line: &mut usize| {
        let text = current.trim();
        if !text.is_empty() && !text.starts_with('#') {
            clauses.push(Clause { line: (*clause_line).max(1), text: String::from(text) });
        }
        current.clear();
        *clause_line = 0;
    };
    let mut index = 0;
    while index < chars.len() {
        let letter = chars[index];
        if escaped {
            current.push(letter);
            escaped = false;
            if letter == '\n' {
                line += 1;
            }
            index += 1;
            continue;
        }
        if letter == '\\' && quote != Some('\'') {
            current.push(letter);
            escaped = true;
            index += 1;
            continue;
        }
        match quote {
            Some(open) => {
                if open == '"' && letter == '$' && index + 1 < chars.len() && chars[index + 1] == '(' {
                    if clause_line == 0 {
                        clause_line = line;
                    }
                    outer_quotes.push(Some('"'));
                    quote = None;
                    depth += 1;
                    current.push('$');
                    current.push('(');
                    index += 2;
                    continue;
                }
                current.push(letter);
                if letter == open {
                    quote = None;
                }
                if letter == '\n' {
                    line += 1;
                }
                index += 1;
                continue;
            }
            None => {}
        }
        if letter == '\'' || letter == '"' {
            if clause_line == 0 {
                clause_line = line;
            }
            quote = Some(letter);
            current.push(letter);
            index += 1;
            continue;
        }
        if letter == '$' && index + 1 < chars.len() && chars[index + 1] == '(' {
            if clause_line == 0 {
                clause_line = line;
            }
            outer_quotes.push(quote);
            quote = None;
            depth += 1;
            current.push('$');
            current.push('(');
            index += 2;
            continue;
        }
        if depth > 0 {
            if letter == '(' {
                depth += 1;
            } else if letter == ')' {
                depth -= 1;
                if depth == 0 {
                    quote = outer_quotes.pop().unwrap_or(None);
                }
            }
            if clause_line == 0 && !letter.is_whitespace() {
                clause_line = line;
            }
            current.push(letter);
            if letter == '\n' {
                line += 1;
            }
            index += 1;
            continue;
        }
        if letter == '{' || letter == '}' {
            flush(&mut clauses, &mut current, &mut clause_line);
            let text = if letter == '{' { "{" } else { "}" };
            clauses.push(Clause { line, text: String::from(text) });
            index += 1;
            continue;
        }
        if letter == ';' || letter == '\n' {
            flush(&mut clauses, &mut current, &mut clause_line);
            if letter == '\n' {
                line += 1;
            }
            index += 1;
            continue;
        }
        if clause_line == 0 && !letter.is_whitespace() {
            clause_line = line;
        }
        current.push(letter);
        index += 1;
    }
    flush(&mut clauses, &mut current, &mut clause_line);
    clauses
}

/// Tira as palavras-chave do início de uma cláusula, como `then echo x`.
fn split_keyword(clauses: Vec<Clause>) -> Vec<Clause> {
    let mut out = Vec::new();
    for clause in clauses {
        let mut pending = Some(clause);
        while let Some(clause) = pending.take() {
            let mut split = None;
            for keyword in ["then", "else", "do"] {
                if let Some(rest) = clause.text.strip_prefix(keyword) {
                    if rest.is_empty() {
                        split = Some((keyword, ""));
                        break;
                    }
                    if rest.chars().next().is_some_and(char::is_whitespace) {
                        split = Some((keyword, rest.trim_start()));
                        break;
                    }
                }
            }
            if let Some((keyword, rest)) = split {
                out.push(Clause { line: clause.line, text: String::from(keyword) });
                if !rest.is_empty() {
                    pending = Some(Clause { line: clause.line, text: String::from(rest) });
                }
            } else {
                out.push(clause);
            }
        }
    }
    out
}

struct ScriptParser {
    clauses: Vec<Clause>,
    at: usize,
}

impl ScriptParser {
    fn error(&self, reason: &'static str) -> ScriptError {
        ScriptError { line: self.clauses[self.at.min(self.clauses.len().saturating_sub(1))].line, reason }
    }

    fn block(&mut self) -> Result<Vec<Node>, ScriptError> {
        let mut nodes = Vec::new();
        while self.at < self.clauses.len() {
            let line = self.clauses[self.at].line;
            let clause_text = self.clauses[self.at].text.clone();
            let text = clause_text.as_str();
            if matches!(text, "else" | "fi" | "done" | "}") {
                break;
            }
            if let Some(name) = function_header(text) {
                let name = String::from(name);
                if !valid_name(&name) {
                    return Err(ScriptError { line, reason: "nome de funcao invalido" });
                }
                self.at += 1;
                if self.at >= self.clauses.len() || self.clauses[self.at].text != "{" {
                    return Err(self.error("funcao sem {"));
                }
                self.at += 1;
                let body = self.block()?;
                if self.at >= self.clauses.len() || self.clauses[self.at].text != "}" {
                    return Err(self.error("funcao sem }"));
                }
                self.at += 1;
                nodes.push(Node::Function { line, name, body });
                continue;
            }
            if let Some(rest) = keyword(text, "fn") {
                let mut name = rest.trim();
                if let Some(before) = name.strip_suffix("()") {
                    name = before.trim();
                }
                if !valid_name(name) || name.contains(char::is_whitespace) {
                    return Err(ScriptError { line, reason: "nome de funcao invalido" });
                }
                let name = String::from(name);
                self.at += 1;
                if self.at >= self.clauses.len() || self.clauses[self.at].text != "{" {
                    return Err(self.error("funcao sem {"));
                }
                self.at += 1;
                let body = self.block()?;
                if self.at >= self.clauses.len() || self.clauses[self.at].text != "}" {
                    return Err(self.error("funcao sem }"));
                }
                self.at += 1;
                nodes.push(Node::Function { line, name, body });
                continue;
            }
            if keyword(text, "while").is_some() {
                let condition = keyword(text, "while").unwrap().trim();
                if condition.is_empty() {
                    return Err(ScriptError { line, reason: "while sem condicao" });
                }
                self.at += 1;
                if self.at >= self.clauses.len() || self.clauses[self.at].text != "do" {
                    return Err(self.error("while sem do"));
                }
                self.at += 1;
                let body = self.block()?;
                if self.at >= self.clauses.len() || self.clauses[self.at].text != "done" {
                    return Err(self.error("while sem done"));
                }
                self.at += 1;
                nodes.push(Node::While { line, condition: String::from(condition), body });
                continue;
            }
            if text == "break" {
                nodes.push(Node::Break { line });
                self.at += 1;
                continue;
            }
            if text == "continue" {
                nodes.push(Node::Continue { line });
                self.at += 1;
                continue;
            }
            if text == "return" || keyword(text, "return").is_some() {
                let value = keyword(text, "return").unwrap().trim();
                nodes.push(Node::Return { line, value: (!value.is_empty()).then(|| String::from(value)) });
                self.at += 1;
                continue;
            }
            if keyword(text, "if").is_some() {
                let condition = keyword(text, "if").unwrap().trim();
                if condition.is_empty() {
                    return Err(ScriptError { line, reason: "if sem condicao" });
                }
                self.at += 1;
                if self.at >= self.clauses.len() || self.clauses[self.at].text != "then" {
                    return Err(self.error("if sem then"));
                }
                self.at += 1;
                let then_body = self.block()?;
                let else_body = if self.at < self.clauses.len() && self.clauses[self.at].text == "else" {
                    self.at += 1;
                    self.block()?
                } else {
                    Vec::new()
                };
                if self.at >= self.clauses.len() || self.clauses[self.at].text != "fi" {
                    return Err(self.error("if sem fi"));
                }
                self.at += 1;
                nodes.push(Node::If { line, condition: String::from(condition), then_body, else_body });
                continue;
            }
            if let Some(rest) = keyword(text, "for") {
                let mut parts = rest.trim().splitn(2, char::is_whitespace);
                let variable = parts.next().unwrap_or("");
                let after = parts.next().unwrap_or("").trim_start();
                let valid = !variable.is_empty()
                    && variable.chars().next().is_some_and(|letter| letter.is_ascii_alphabetic() || letter == '_')
                    && variable.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_');
                if !valid {
                    return Err(ScriptError { line, reason: "for precisa de um nome de variavel" });
                }
                let Some(after_in) = keyword(after, "in") else {
                    return Err(ScriptError { line, reason: "for sem in" });
                };
                let list = String::from(after_in.trim());
                self.at += 1;
                if self.at >= self.clauses.len() || self.clauses[self.at].text != "do" {
                    return Err(self.error("for sem do"));
                }
                self.at += 1;
                let body = self.block()?;
                if self.at >= self.clauses.len() || self.clauses[self.at].text != "done" {
                    return Err(self.error("for sem done"));
                }
                self.at += 1;
                nodes.push(Node::For { line, variable: String::from(variable), list, body });
                continue;
            }
            if matches!(keyword(text, "then").map(str::trim), Some("")) || matches!(text, "else" | "fi" | "done" | "do") {
                return Err(ScriptError { line, reason: "palavra reservada fora do sitio" });
            }
            nodes.push(Node::Command { line, text: clause_text });
            self.at += 1;
        }
        Ok(nodes)
    }
}

fn keyword<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let rest = text.strip_prefix(word)?;
    if rest.is_empty() {
        Some("")
    } else if rest.chars().next().is_some_and(char::is_whitespace) {
        Some(rest.trim_start())
    } else {
        None
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().next().is_some_and(|letter| letter.is_ascii_alphabetic() || letter == '_')
        && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

/// `nome()` ou `nome ()` sem mais nada na cláusula.
fn function_header(text: &str) -> Option<&str> {
    let text = text.trim();
    let before = text.strip_suffix("()")?.trim();
    valid_name(before).then_some(before)
}

/// Lê um script em blocos: linhas simples, `if`/`then`/`else`/`fi` e `for`/`do`/`done`.
pub fn parse_script(source: &str) -> Result<Vec<Node>, ScriptError> {
    let mut parser = ScriptParser { clauses: split_keyword(clauses(source)), at: 0 };
    let nodes = parser.block()?;
    if parser.at < parser.clauses.len() {
        return Err(ScriptError { line: parser.clauses[parser.at].line, reason: "palavra reservada fora do sitio" });
    }
    Ok(nodes)
}

struct Arithmetic<'a> {
    text: &'a [u8],
    at: usize,
    lookup: &'a mut dyn FnMut(&str) -> Option<i64>,
}

impl<'a> Arithmetic<'a> {
    fn spaces(&mut self) {
        while self.at < self.text.len() && self.text[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
    }

    fn name(&mut self) -> Result<i64, &'static str> {
        self.spaces();
        let start = self.at;
        if self.at >= self.text.len() || !(self.text[self.at].is_ascii_alphabetic() || self.text[self.at] == b'_') {
            return Err("nome invalido na conta");
        }
        self.at += 1;
        while self.at < self.text.len() && (self.text[self.at].is_ascii_alphanumeric() || self.text[self.at] == b'_') {
            self.at += 1;
        }
        let name = core::str::from_utf8(&self.text[start..self.at]).map_err(|_| "nome invalido na conta")?;
        (self.lookup)(name).ok_or("variavel desconhecida na conta")
    }

    fn number(&mut self) -> Result<i64, &'static str> {
        self.spaces();
        let start = self.at;
        while self.at < self.text.len() && self.text[self.at].is_ascii_digit() {
            self.at += 1;
        }
        if start == self.at {
            return self.name();
        }
        let digits = core::str::from_utf8(&self.text[start..self.at]).map_err(|_| "numero invalido")?;
        digits.parse::<i64>().map_err(|_| "numero invalido")
    }

    fn factor(&mut self) -> Result<i64, &'static str> {
        self.spaces();
        match self.text.get(self.at) {
            Some(b'+') => {
                self.at += 1;
                self.factor()
            }
            Some(b'-') => {
                self.at += 1;
                self.factor()?.checked_neg().ok_or("conta demasiado grande")
            }
            Some(b'(') => {
                self.at += 1;
                let value = self.sum()?;
                self.spaces();
                if self.text.get(self.at) != Some(&b')') {
                    return Err("falta fechar a conta com )");
                }
                self.at += 1;
                Ok(value)
            }
            _ => self.number(),
        }
    }

    fn term(&mut self) -> Result<i64, &'static str> {
        let mut value = self.factor()?;
        loop {
            self.spaces();
            let operator = self.text.get(self.at).copied();
            if !matches!(operator, Some(b'*' | b'/')) {
                return Ok(value);
            }
            self.at += 1;
            let right = self.factor()?;
            value = match operator {
                Some(b'*') => value.checked_mul(right).ok_or("conta demasiado grande")?,
                _ if right == 0 => return Err("nao se divide por zero"),
                _ => value.checked_div(right).ok_or("conta demasiado grande")?,
            };
        }
    }

    fn sum(&mut self) -> Result<i64, &'static str> {
        let mut value = self.term()?;
        loop {
            self.spaces();
            let operator = self.text.get(self.at).copied();
            if !matches!(operator, Some(b'+' | b'-')) {
                return Ok(value);
            }
            self.at += 1;
            let right = self.term()?;
            value = match operator {
                Some(b'+') => value.checked_add(right).ok_or("conta demasiado grande")?,
                _ => value.checked_sub(right).ok_or("conta demasiado grande")?,
            };
        }
    }
}

/// Contas simples com inteiros: +, -, *, / e parenteses. Nomes procuram-se com `lookup`.
pub fn arithmetic_with(expr: &str, lookup: &mut dyn FnMut(&str) -> Option<i64>) -> Result<i64, &'static str> {
    if expr.trim().is_empty() {
        return Err("conta vazia");
    }
    let mut parser = Arithmetic { text: expr.as_bytes(), at: 0, lookup };
    let value = parser.sum()?;
    parser.spaces();
    if parser.at != parser.text.len() {
        return Err("conta invalida");
    }
    Ok(value)
}

/// Contas só com numeros, sem variaveis.
#[cfg(test)]
pub fn arithmetic(expr: &str) -> Result<i64, &'static str> {
    arithmetic_with(expr, &mut |_| None)
}

fn arithmetic_bounds(chars: &[char], start: usize) -> Result<(String, usize), &'static str> {
    let mut depth = 0usize;
    let mut at = start;
    while at < chars.len() {
        match chars[at] {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            ')' => {
                if at + 1 < chars.len() && chars[at + 1] == ')' {
                    let inner: String = chars[start..at].iter().collect();
                    return Ok((inner, at + 2));
                }
                return Err("falta fechar $(( com ))");
            }
            _ => {}
        }
        at += 1;
    }
    Err("falta fechar $(( com ))")
}

/// Troca cada `$((...))` pelo resultado da conta.
pub fn expand_arithmetic_with(text: &str, mut lookup: impl FnMut(&str) -> Option<i64>) -> Result<String, &'static str> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut quote: Option<char> = None;
    let mut at = 0usize;
    while at < chars.len() {
        let letter = chars[at];
        if quote == Some('\'') {
            out.push(letter);
            if letter == '\'' {
                quote = None;
            }
            at += 1;
            continue;
        }
        if letter == '\\' {
            out.push(letter);
            if at + 1 < chars.len() {
                out.push(chars[at + 1]);
                at += 2;
            } else {
                at += 1;
            }
            continue;
        }
        if quote == Some('"') {
            if letter == '"' {
                quote = None;
                out.push(letter);
                at += 1;
                continue;
            }
            if letter == '$' && at + 2 < chars.len() && chars[at + 1] == '(' && chars[at + 2] == '(' {
                let (inner, next) = arithmetic_bounds(&chars, at + 3)?;
                let value = arithmetic_with(&inner, &mut lookup)?;
                out.push_str(&alloc::format!("{value}"));
                at = next;
                continue;
            }
            out.push(letter);
            at += 1;
            continue;
        }
        if letter == '\'' || letter == '"' {
            quote = Some(letter);
            out.push(letter);
            at += 1;
            continue;
        }
        if letter == '$' && at + 2 < chars.len() && chars[at + 1] == '(' && chars[at + 2] == '(' {
            let (inner, next) = arithmetic_bounds(&chars, at + 3)?;
            let value = arithmetic_with(&inner, &mut lookup)?;
            out.push_str(&alloc::format!("{value}"));
            at = next;
            continue;
        }
        out.push(letter);
        at += 1;
    }
    Ok(out)
}

/// Troca contas que só usam numeros.
#[cfg(test)]
pub fn expand_arithmetic(text: &str) -> Result<String, &'static str> {
    expand_arithmetic_with(text, |_| None)
}

fn command_bounds(chars: &[char], start: usize) -> Result<(String, usize), &'static str> {
    let mut depth = 1usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut at = start;
    while at < chars.len() {
        let letter = chars[at];
        if escaped {
            escaped = false;
            at += 1;
            continue;
        }
        if letter == '\\' && quote != Some('\'') {
            escaped = true;
            at += 1;
            continue;
        }
        match quote {
            Some(open) => {
                if letter == open {
                    quote = None;
                }
            }
            None => match letter {
                '\'' | '"' => quote = Some(letter),
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        let inner: String = chars[start..at].iter().collect();
                        return Ok((inner, at + 1));
                    }
                }
                _ => {}
            },
        }
        at += 1;
    }
    Err("falta fechar $( com )")
}

/// Troca cada `$(comando)` pelo texto que `run` devolver.
pub fn expand_commands(text: &str, mut run: impl FnMut(&str) -> String) -> Result<String, &'static str> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut quote: Option<char> = None;
    let mut at = 0usize;
    while at < chars.len() {
        let letter = chars[at];
        if quote == Some('\'') {
            out.push(letter);
            if letter == '\'' {
                quote = None;
            }
            at += 1;
            continue;
        }
        if letter == '\\' {
            out.push(letter);
            if at + 1 < chars.len() {
                out.push(chars[at + 1]);
                at += 2;
            } else {
                at += 1;
            }
            continue;
        }
        if quote == Some('"') {
            if letter == '"' {
                quote = None;
                out.push(letter);
                at += 1;
                continue;
            }
            if letter == '$' && at + 1 < chars.len() && chars[at + 1] == '(' {
                if at + 2 < chars.len() && chars[at + 2] == '(' {
                    out.push('$');
                    out.push('(');
                    out.push('(');
                    at += 3;
                    continue;
                }
                let (inner, next) = command_bounds(&chars, at + 2)?;
                out.push_str(&run(&inner));
                at = next;
                continue;
            }
            out.push(letter);
            at += 1;
            continue;
        }
        if letter == '\'' || letter == '"' {
            quote = Some(letter);
            out.push(letter);
            at += 1;
            continue;
        }
        if letter == '$' && at + 1 < chars.len() && chars[at + 1] == '(' {
            if at + 2 < chars.len() && chars[at + 2] == '(' {
                out.push('$');
                out.push('(');
                out.push('(');
                at += 3;
                continue;
            }
            let (inner, next) = command_bounds(&chars, at + 2)?;
            out.push_str(&run(&inner));
            at = next;
            continue;
        }
        out.push(letter);
        at += 1;
    }
    Ok(out)
}
