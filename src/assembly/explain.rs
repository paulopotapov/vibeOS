//! Diz em português o que faz uma linha de Assembly, com os nomes que lá estão: de
//! `b.le conta`, depois de `cmp x19, #5`, faz "se x19 <= 5, salta para conta".

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::instructions::VECTORS;
use super::lines::{self, Line};
use super::{about, instruction, DIRECTIVES};

/// Até quantas linhas para trás se procura a comparação ou o pedido de que esta linha fala.
const REACH: usize = 12;

/// Um deslocamento destes lê-se melhor como uma multiplicação.
const SMALL_SHIFT: u32 = 12;

/// O programa em que está a linha, e os ficheiros que ele junta com `.include`.
#[derive(Clone, Copy)]
pub struct Program<'a> {
    pub lines: &'a [String],
    pub included: &'a [String],
}

/// De onde vieram as condições que uma linha usa.
enum Compared {
    Numbers { left: String, right: String, are_whole: bool },
    Bits(String, String),
    Result { to: String, is_sum: bool },
}

pub fn explain(program: Program<'_>, at: usize) -> Option<String> {
    let line = Line::read(program.lines.get(at)?);
    if line.name.is_empty() {
        return None;
    }
    let operands = line.operands();
    if let Some(register) = line.alias() {
        return Some(alloc::format!("{} passa a ser outro nome para {register}", line.name));
    }
    if line.name.starts_with('.') {
        return directive(line.name, &operands);
    }
    if let Some(kind) = line.condition() {
        let place = target(operands.first()?);
        return Some(alloc::format!("se {}, salta para {place}", condition(kind, compared(program, at).as_ref())));
    }
    if operands.iter().any(|operand| lines::plain(operand).is_some()) {
        return vectors(program, at, line.name, &operands);
    }
    let Some((_, _, meaning)) = instruction(line.name) else {
        let remark = remark(program, line.name, true)?;
        return Some(alloc::format!("{}: {remark}", line.name));
    };
    let operands = merged(line.name, operands);
    special(program, at, line.name, &operands).or_else(|| fill(program, at, line.name, meaning, &operands))
}

/// Uma instrução que mexe em vários números ao mesmo tempo.
fn vectors(program: Program<'_>, at: usize, name: &str, operands: &[String]) -> Option<String> {
    let find = |name: &str| VECTORS.iter().find(|(other, ..)| *other == name);
    let (meaning, end) = match (find(name), name.strip_suffix('2').and_then(find)) {
        (Some((_, _, meaning)), _) => (meaning, ""),
        (_, Some((_, _, meaning))) => (meaning, ", com a metade de cima do registo"),
        _ => return None,
    };
    // Quando uns esticam e outros encolhem, só se fazem tantas contas quantos cabem em todos.
    let count = operands.iter().filter_map(|operand| lines::vector(operand)).map(|(_, count)| count).min();
    let plain: Vec<String> = operands.iter().map(|operand| lines::plain(operand).unwrap_or_else(|| operand.clone())).collect();
    let text = fill(program, at, name, meaning.trim_start_matches('*'), &plain)?;
    let start = count.filter(|count| meaning.starts_with('*') && *count > 1).map_or_else(String::new, |count| alloc::format!("{count} de uma vez: "));
    Some(alloc::format!("{start}{text}{end}"))
}

/// O que uma instrução faz com o exemplo dela, para quem ainda a está a escolher.
pub fn example(name: &str, operands: &str) -> Option<String> {
    let lines = [alloc::format!("{name} {operands}")];
    explain(Program { lines: &lines, included: &[] }, 0)
}

fn directive(name: &str, operands: &[String]) -> Option<String> {
    let (_, _, meaning) = DIRECTIVES.iter().find(|(names, ..)| names.split(' ').any(|other| other == name))?;
    let first = operands.first().map_or("", String::as_str);
    if let (".equ" | ".set" | ".equiv", Some(start)) = (name, operands.get(1).and_then(|value| value.strip_prefix('.')?.trim_start().strip_prefix('-'))) {
        return Some(alloc::format!("{first} = quantos bytes vão de {} até aqui", start.trim()));
    }
    let values: Vec<String> = operands.iter().map(|operand| value(operand)).collect();
    let first = first.trim_matches('"').split_whitespace().next().unwrap_or("…");
    Some(meaning.replace("{>0}", first).replace("{0}", values.first().map_or("…", String::as_str)).replace("{1}", values.get(1).map_or("…", String::as_str)))
}

/// Os casos em que se percebe melhor de outra maneira.
fn special(program: Program<'_>, at: usize, name: &str, operands: &[String]) -> Option<String> {
    let known: Vec<&str> = operands.iter().map(String::as_str).collect();
    match (name, &known[..]) {
        ("svc", _) => {
            let request = request(program, at)?;
            Some(alloc::format!("pede ao vibeOS {}", about(&request)?))
        }
        ("brk", ["#1"]) => Some("mostra aqui os registos, e continua".into()),
        ("bl", [place]) => {
            let remark = remark(program, place, false)?;
            Some(alloc::format!("chama {place}: {remark}"))
        }
        ("movk", [to, from]) => {
            let (from, by) = from.split_once(" << ").unwrap_or((from, "0"));
            Some(alloc::format!("muda só 16 bits de {to}, a partir do bit {by}, para {}", value(from)))
        }
        ("and" | "ands", [to, from, mask]) => {
            let mask = lines::number(mask).filter(|mask| *mask > 0 && (*mask as u64 + 1).is_power_of_two())?;
            Some(match mask.count_ones() {
                1 => alloc::format!("{to} = o último bit de {from}"),
                8 => alloc::format!("{to} = o byte de baixo de {from}"),
                count => alloc::format!("{to} = os {count} bits de baixo de {from}"),
            })
        }
        ("lsl" | "lsr", [to, from, by]) => {
            let by = u32::try_from(lines::number(by)?).ok().filter(|by| *by <= SMALL_SHIFT)?;
            Some(if name == "lsl" { alloc::format!("{to} = {from} × {}", 1 << by) } else { alloc::format!("{to} = {from} ÷ {}, sem o resto nem sinal", 1 << by) })
        }
        // O resto de uma divisão faz-se em duas instruções.
        ("msub", [to, quotient, by, from]) => {
            let before = Line::read(program.lines.get(at.checked_sub(1)?)?);
            let division = before.operands();
            let same = matches!(before.name, "udiv" | "sdiv") && division.len() == 3 && division[0] == *quotient && division[1] == *from && division[2] == *by;
            same.then(|| alloc::format!("{to} = o resto de {from} ÷ {by}"))
        }
        ("stp" | "str", [things @ .., place]) if place.starts_with("[sp") && place.contains("#-") && place.ends_with('!') => {
            Some(alloc::format!("põe {} na pilha", things.join(" e ")))
        }
        ("ldp" | "ldr", [things @ .., "[sp]", _]) => Some(alloc::format!("tira {} da pilha", things.join(" e "))),
        ("ldr", [to, from]) => {
            let from = from.strip_prefix('=')?.trim();
            let is_place = program.lines.iter().chain(program.included).any(|line| Line::read(line).labels.contains(&from));
            Some(if is_place { alloc::format!("{to} = o sítio onde está {from}") } else { alloc::format!("{to} = {}", value(from)) })
        }
        _ => None,
    }
}

/// Põe na explicação o que está escrito na linha. Nada se ainda faltar escrever alguma coisa.
fn fill(program: Program<'_>, at: usize, name: &str, meaning: &str, operands: &[String]) -> Option<String> {
    let mut text = String::new();
    let mut rest = meaning;
    let memory = operands.iter().position(|operand| operand.starts_with('['));
    while let Some((before, after)) = rest.split_once('{') {
        text.push_str(before);
        let (hole, after) = after.split_once('}')?;
        rest = after;
        let operand = |digit: &str| operands.get(digit.parse::<usize>().ok()?);
        match hole {
            "s" => text.push_str(", e isso também serve de cmp"),
            "?" => text.push_str(&condition(operands.last()?, compared(program, at).as_ref())),
            "n" => text.push_str(size(program, name, operands)),
            "@" => text.push_str(&place(operands, memory)?.0),
            "+" => text.push_str(&place(operands, memory)?.1),
            hole => match hole.split_at(1) {
                (">", digit) => text.push_str(&target(operand(digit)?)),
                ("=", digit) => text.push_str(&value(operand(digit)?)),
                _ => text.push_str(&wrapped(&value(operand(hole)?))),
            },
        }
    }
    text.push_str(rest);
    Some(text)
}

/// O sítio da memória, e o que acontece ao registo que o diz.
fn place(operands: &[String], memory: Option<usize>) -> Option<(String, String)> {
    let Some(at) = memory else { return Some((value(operands.last()?), String::new())) };
    let (inside, after) = operands[at][1..].split_once(']')?;
    let mut parts = merged("", lines::split(inside)).into_iter();
    let base = parts.next()?;
    let index = parts.next().map(|index| value(&index)).filter(|index| index != "0");
    let place = match index.as_deref().map(|index| (index, index.strip_prefix('-'))) {
        None => base.clone(),
        Some((_, Some(back))) => alloc::format!("{base} - {back}"),
        Some((index, None)) => alloc::format!("{base} + {index}"),
    };
    let moves = match operands.get(at + 1).map(|by| value(by)) {
        Some(by) => match by.strip_prefix('-') {
            Some(by) => alloc::format!(", e depois tira {by} a {base}"),
            None => alloc::format!(", e depois soma {by} a {base}"),
        },
        None if after.trim() == "!" => alloc::format!(", e {base} passa a ser esse sítio"),
        None => String::new(),
    };
    Some((place, moves))
}

/// Quantos bytes esta instrução lê ou guarda.
fn size(program: Program<'_>, name: &str, operands: &[String]) -> &'static str {
    match name.as_bytes().last() {
        Some(b'b') => return "1 byte",
        Some(b'h') => return "2 bytes",
        Some(b'w') => return "4 bytes",
        _ => {}
    }
    let register = operands.first().map_or("", String::as_str);
    let real = program.lines.iter().find_map(|line| {
        let line = Line::read(line);
        line.alias().filter(|_| line.name == register).map(ToString::to_string)
    });
    let register = real.as_deref().unwrap_or(register);
    if matches!(register, "fp" | "lr" | "xzr") {
        return "8 bytes";
    }
    match register.split_at_checked(1).filter(|(_, number)| *number == "zr" || number.parse::<u32>().is_ok()).map(|(kind, _)| kind) {
        Some("b") => "1 byte",
        Some("h") => "2 bytes",
        Some("w" | "s") => "4 bytes",
        Some("x" | "d") => "8 bytes",
        Some("q") => "16 bytes",
        _ => "4 ou 8 bytes",
    }
}

/// Um número ou um nome, sem o # à frente.
fn value(operand: &str) -> String {
    let operand = operand.trim_start_matches('#').trim();
    match operand.strip_prefix(":lo12:") {
        Some(name) => alloc::format!("o resto do sítio de {name}"),
        None => operand.to_string(),
    }
}

fn wrapped(value: &str) -> String {
    if value.contains(' ') && !value.starts_with(['(', '\'']) { alloc::format!("({value})") } else { value.to_string() }
}

/// Para onde se salta: um nome, ou o número mais próximo.
fn target(operand: &str) -> String {
    let digits = |end: char| operand.strip_suffix(end).filter(|digits| !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit()));
    match (digits('b'), digits('f')) {
        (Some(number), _) => alloc::format!("o {number} mais acima"),
        (_, Some(number)) => alloc::format!("o {number} mais abaixo"),
        _ => operand.to_string(),
    }
}

/// Um deslocamento no fim é do que está antes dele.
fn merged(name: &str, mut operands: Vec<String>) -> Vec<String> {
    let Some((kind, by)) = operands.last().filter(|_| operands.len() > 1).and_then(|last| {
        let (kind, by) = last.split_once(' ').unwrap_or((last, ""));
        lines::SHIFTS.contains(&kind).then(|| (kind.to_string(), value(by)))
    }) else {
        return operands;
    };
    operands.pop();
    let Some(last) = operands.last_mut() else { return operands };
    let small = by.parse::<u32>().ok().filter(|by| *by <= SMALL_SHIFT && !name.starts_with("mov"));
    let times = |what: &str| match small {
        None | Some(0) => what.to_string(),
        Some(by) => alloc::format!("{what} × {}", 1u32 << by),
    };
    let from = value(last);
    *last = match (kind.as_str(), small) {
        ("lsl", Some(_)) => times(&from),
        ("lsl", None) => alloc::format!("{from} << {by}"),
        ("lsr", Some(by)) => alloc::format!("{from} ÷ {}", 1u32 << by),
        ("lsr" | "asr", _) => alloc::format!("{from} >> {by}"),
        ("ror", _) => alloc::format!("{from} rodado {by} bits"),
        ("uxtb" | "sxtb", _) => times(&alloc::format!("o byte de baixo de {from}")),
        ("uxth" | "sxth", _) => times(&alloc::format!("os 2 bytes de baixo de {from}")),
        _ => times(&from),
    };
    operands
}

/// A linha está a uma certa distância, e nada pelo caminho saltou nem recebeu saltos?
fn back(program: Program<'_>, at: usize) -> impl Iterator<Item = Line<'_>> {
    let mut is_open = Line::read(&program.lines[at]).labels.is_empty();
    program.lines[..at].iter().rev().take(REACH).map(|line| Line::read(line)).filter(|line| !line.name.is_empty() || !line.labels.is_empty()).take_while(move |line| {
        let was_open = is_open;
        is_open &= line.labels.is_empty();
        was_open && !matches!(line.name, "b" | "br" | "bl" | "blr" | "ret")
    })
}

/// O que se comparou antes desta linha. Nada se não se souber ao certo.
fn compared(program: Program<'_>, at: usize) -> Option<Compared> {
    let mut changed: Vec<String> = Vec::new();
    for line in back(program, at) {
        let operands = merged(line.name, line.operands());
        let found = match (line.name, &operands[..]) {
            ("cmp", [left, right]) => Compared::Numbers { left: value(left), right: value(right), are_whole: true },
            ("cmn", [left, right]) => Compared::Numbers { left: value(left), right: alloc::format!("-{}", wrapped(&value(right))), are_whole: true },
            ("fcmp" | "fcmpe", [left, right]) => Compared::Numbers { left: value(left), right: value(right), are_whole: false },
            ("tst", [left, right]) => Compared::Bits(value(left), value(right)),
            ("adds" | "subs" | "ands" | "bics" | "negs", [to, ..]) => Compared::Result { to: to.clone(), is_sum: line.name == "adds" },
            ("adcs" | "sbcs" | "ccmp" | "ccmn" | "fccmp" | "msr", _) => return None,
            (name, _) if line.condition().is_some() || name.starts_with("st") || name.starts_with("cb") || name.starts_with("tb") || name.is_empty() => continue,
            // Uma macro pode fazer qualquer coisa.
            (name, _) if instruction(name).is_none() => return None,
            (_, operands) => {
                changed.extend(operands.iter().take(2).cloned());
                continue;
            }
        };
        // Se um dos registos já não tem o que tinha, a frase enganava.
        let number = |register: &str| register.trim_start_matches(['x', 'w']).to_string();
        let is_old = |side: &String| changed.iter().any(|register| number(register) == number(side));
        let is_wrong = match &found {
            Compared::Numbers { left, right, .. } | Compared::Bits(left, right) => is_old(left) || is_old(right),
            Compared::Result { to, .. } => is_old(to),
        };
        return (!is_wrong).then_some(found);
    }
    None
}

/// O nome do pedido que está em x8 quando se chega ao `svc`.
fn request(program: Program<'_>, at: usize) -> Option<String> {
    let line = back(program, at).find(|line| matches!(line.operands().first().map(String::as_str), Some("x8" | "w8")))?;
    let operands = line.operands();
    matches!(line.name, "mov" | "ldr").then(|| operands.get(1).map(|name| name.trim_start_matches(['#', '=']).trim().to_string()))?
}

fn condition(kind: &str, compared: Option<&Compared>) -> String {
    let kind = kind.to_ascii_lowercase();
    let unsigned = matches!(kind.as_str(), "hs" | "cs" | "lo" | "cc" | "hi" | "ls");
    let sign = match kind.as_str() {
        "eq" => "==",
        "ne" => "!=",
        "lt" | "lo" | "cc" | "mi" => "<",
        "le" | "ls" => "<=",
        "gt" | "hi" => ">",
        "ge" | "hs" | "cs" | "pl" => ">=",
        _ => "",
    };
    match compared {
        Some(Compared::Numbers { left, right, are_whole }) if !sign.is_empty() => {
            return alloc::format!("{left} {sign} {right}{}", if unsigned && *are_whole { " (sem sinal)" } else { "" });
        }
        Some(Compared::Bits(left, right)) if sign == "==" => return alloc::format!("{left} e {right} não tiverem bits em comum"),
        Some(Compared::Bits(left, right)) if sign == "!=" => return alloc::format!("{left} e {right} tiverem bits em comum"),
        Some(Compared::Result { to, .. }) if !sign.is_empty() && !unsigned => return alloc::format!("{to} {sign} 0"),
        Some(Compared::Result { to, is_sum: true }) if matches!(kind.as_str(), "hs" | "cs") => return alloc::format!("a soma não coube em {to}"),
        Some(Compared::Result { to, is_sum: true }) if matches!(kind.as_str(), "lo" | "cc") => return alloc::format!("a soma coube em {to}"),
        _ => {}
    }
    match kind.as_str() {
        "eq" => "eram iguais",
        "ne" => "eram diferentes",
        "lt" => "o primeiro era menor",
        "le" => "o primeiro era menor ou igual",
        "gt" => "o primeiro era maior",
        "ge" => "o primeiro era maior ou igual",
        "lo" | "cc" => "o primeiro era menor (sem sinal)",
        "ls" => "o primeiro era menor ou igual (sem sinal)",
        "hi" => "o primeiro era maior (sem sinal)",
        "hs" | "cs" => "o primeiro era maior ou igual (sem sinal)",
        "mi" => "deu um número negativo",
        "pl" => "não deu um número negativo",
        "vs" => "o resultado não coube",
        "vc" => "o resultado coube",
        _ => "for sempre",
    }
    .into()
}

/// O que diz o comentário por cima de uma função ou de uma macro.
pub fn remark(program: Program<'_>, name: &str, is_macro: bool) -> Option<String> {
    let is_here = |line: &String| {
        let line = Line::read(line);
        if is_macro { line.name == ".macro" && line.rest.split([' ', ',']).next() == Some(name) } else { line.labels.contains(&name) }
    };
    let (lines, at) = [program.lines, program.included].into_iter().find_map(|lines| Some((lines, lines.iter().position(is_here)?)))?;
    let comments = lines[..at].iter().rev().map_while(|line| line.trim_start().strip_prefix("//"));
    let mut comments: Vec<&str> = comments.map(str::trim).collect();
    comments.reverse();
    // Em `// espera 16      fica parado`, o que interessa está depois do exemplo.
    if let Some((_, what)) = comments.first().filter(|first| first.starts_with(name)).and_then(|first| first.split_once("   ")) {
        comments[0] = what.trim();
    }
    let text = comments.join(" ");
    let end = text.find(". ").unwrap_or(text.len());
    let text = text[..end].trim_end_matches('.');
    (!text.is_empty()).then(|| text.to_string())
}
