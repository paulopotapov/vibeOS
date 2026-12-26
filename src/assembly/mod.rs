//! Ajuda a escrever Assembly no Editor: completa nomes, diz em português o que cada linha
//! faz e encontra o sítio onde cada nome foi escrito.

mod explain;
mod lines;

#[path = "../../programs/asm/constants.rs"]
mod constants;
#[path = "../../programs/asm/instructions.rs"]
pub mod instructions;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::abi;
use crate::completion::{Definition, Suggestion, MOST};
use constants::CONSTANTS;
pub use explain::{explain, Program};
use instructions::{INSTRUCTIONS, VECTORS};
use lines::{is_word, Line};

/// As que se usam mais aparecem primeiro.
const COMMON: [&str; 28] = [
    "mov", "ldr", "str", "add", "sub", "cmp", "bl", "ret", "cbz", "cbnz", "ldp", "stp", "ldrb", "strb", "ldrh", "strh", "ldrsw", "mul", "udiv", "sdiv", "msub", "csel",
    "lsl", "lsr", "and", "orr", "eor", "svc",
];

/// As ordens para o assembler, com um exemplo e o que fazem. As que querem dizer o mesmo
/// estão juntas.
pub const DIRECTIVES: &[(&str, &str, &str)] = &[
    (".text", "", "a seguir vêm instruções"),
    (".data .rodata", "", "a seguir vêm dados: textos e números"),
    (".bss", "", "a seguir vem espaço vazio, que começa a zeros"),
    (".ascii", "\"Olá\"", "põe este texto na memória"),
    (".asciz .string", "\"Olá\"", "põe este texto na memória, com um zero no fim"),
    (".byte", "1, 2", "põe na memória números de 1 byte"),
    (".hword .short .2byte", "1, 2", "põe na memória números de 2 bytes"),
    (".word .long .int .4byte", "1, 2", "põe na memória números de 4 bytes"),
    (".quad .xword .8byte", "1, 2", "põe na memória números de 8 bytes"),
    (".double", "1.5", "põe na memória números com vírgula, de 8 bytes"),
    (".float .single", "1.5", "põe na memória números com vírgula, de 4 bytes"),
    (".space .skip .zero", "64", "deixa {0} bytes a zeros"),
    (".balign", "8", "avança até um sítio que seja múltiplo de {0}"),
    (".align .p2align", "3", "avança até um sítio que seja múltiplo de 2 levantado a {0}"),
    (".equ .set .equiv", "NOME, 10", "{0} passa a querer dizer {1}"),
    (".macro", "nome um, dois", "{>0} passa a valer por todas as linhas daqui até ao .endm"),
    (".endm .endmacro", "", "acaba a macro"),
    (".rept", "3", "repete {0} vezes as linhas daqui até ao .endr"),
    (".irp", "cada, 1, 2", "repete as linhas até ao .endr, com \\{0} a valer cada uma destas coisas"),
    (".irpc", "cada, abc", "repete as linhas até ao .endr, com \\{0} a valer cada uma destas letras"),
    (".endr", "", "acaba o que se repete"),
    (".if .ifne", "1", "as linhas até ao .endif só contam se {0} não for 0"),
    (".ifdef", "NOME", "as linhas até ao .endif só contam se {0} já existir"),
    (".ifndef .ifnotdef", "NOME", "as linhas até ao .endif só contam se {0} ainda não existir"),
    (".else", "", "as linhas a seguir contam no caso contrário"),
    (".endif", "", "acaba o .if"),
    (".include", "\"ajuda.s\"", "junta aqui o ficheiro {>0}"),
    (".incbin", "\"dados.bin\"", "junta aqui os bytes do ficheiro {>0}"),
    (".ltorg .pool", "", "guarda aqui os números que os ldr x0, =número vão buscar"),
];

const CONDITIONS: [(&str, &str); 17] = [
    ("eq", "são iguais"),
    ("ne", "são diferentes"),
    ("lt", "é menor"),
    ("le", "é menor ou igual"),
    ("gt", "é maior"),
    ("ge", "é maior ou igual"),
    ("lo", "é menor, sem sinal"),
    ("ls", "é menor ou igual, sem sinal"),
    ("hi", "é maior, sem sinal"),
    ("hs", "é maior ou igual, sem sinal"),
    ("mi", "deu negativo"),
    ("pl", "não deu negativo"),
    ("vs", "não coube"),
    ("vc", "coube"),
    ("cc", "o mesmo que lo"),
    ("cs", "o mesmo que hs"),
    ("al", "sempre"),
];

/// Uma instrução, com o exemplo e a explicação dela. As dos registos `v` só se não houver outra
/// com o mesmo nome.
fn instruction(name: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    INSTRUCTIONS.iter().chain(VECTORS).find(|(other, ..)| *other == name)
}

/// Se o Editor deve ajudar com Assembly neste ficheiro.
pub fn is_assembly(name: &str) -> bool {
    [".s", ".S", ".asm"].iter().any(|end| name.ends_with(end))
}

/// O que faz um dos nomes que já vêm feitos: o que está escrito por cima dele em `abi.rs`.
fn about(name: &str) -> Option<String> {
    const SOURCE: &str = include_str!("../abi.rs");
    if !CONSTANTS.iter().any(|(other, _)| *other == name) {
        return None;
    }
    let at = SOURCE.find(&alloc::format!("pub const {name}: "))?;
    let mut comments: Vec<&str> = SOURCE[..at].lines().rev().map_while(|line| line.strip_prefix("///")).map(str::trim).collect();
    comments.reverse();
    let text = comments.join(" ").replace('`', "");
    let text = text.split(". ").next().unwrap_or_default().trim_end_matches('.');
    (!text.is_empty()).then(|| text.to_string())
}

/// Quantas letras tem a palavra que acaba neste sítio da linha.
pub fn prefix(line: &str, column: usize) -> usize {
    let before: Vec<char> = line.chars().take(column).collect();
    before.iter().rev().take_while(|letter| is_word(**letter)).count()
}

/// Os ficheiros que este programa junta.
pub fn includes(lines: &[String]) -> Vec<String> {
    let lines = lines.iter().map(|line| Line::read(line)).filter(|line| line.name == ".include");
    lines.map(|line| line.rest.trim_matches('"').to_string()).filter(|name| !name.is_empty()).collect()
}

/// O nome que uma linha dá a alguma coisa que não é um sítio: a um registo, a um número ou a
/// várias linhas.
fn named<'a>(line: &Line<'a>) -> Option<&'a str> {
    let first = || line.rest.split([' ', ',']).next().filter(|name| !name.is_empty());
    match line.name {
        ".equ" | ".set" | ".equiv" | ".macro" => first(),
        name if line.alias().is_some() || line.rest.starts_with('=') && !line.rest.starts_with("==") => Some(name),
        _ => None,
    }
}

/// O que se pode estar a querer escrever, conforme o sítio da linha em que se vai.
pub fn suggest(program: Program<'_>, at: usize, column: usize) -> Vec<Suggestion> {
    let Some(current) = program.lines.get(at) else { return Vec::new() };
    let before: String = current.chars().take(column).collect();
    let (end, is_text) = lines::end(&before);
    let len = prefix(current, column);
    let start: String = before.chars().skip(column - len.min(column)).collect();
    if is_text || end < before.len() || start.is_empty() || start.starts_with(|letter: char| letter.is_ascii_digit()) {
        return Vec::new();
    }
    let line = Line::read(&before);
    let mut found: Vec<Suggestion> = Vec::new();
    let mut add = |word: &str, usage: &mut dyn FnMut() -> Option<String>| {
        if found.len() < MOST && word.len() > start.len() && word.starts_with(&start) && found.iter().all(|old| old.word != word) {
            let usage = usage().map_or_else(String::new, |usage| alloc::format!("  {usage}"));
            found.push(Suggestion { word: word.to_string(), usage });
        }
    };
    // Primeiro os nomes mais perto do cursor.
    let mut near: Vec<Line<'_>> = Vec::new();
    let mut order: Vec<usize> = (0..program.lines.len()).filter(|other| *other != at).collect();
    order.sort_by_key(|other| other.abs_diff(at));
    near.extend(order.into_iter().map(|other| Line::read(&program.lines[other])));
    near.extend(program.included.iter().map(|line| Line::read(line)));
    if line.rest.is_empty() && line.name == start {
        if let Some(kind) = start.strip_prefix("b.") {
            for (name, meaning) in CONDITIONS.iter().filter(|(name, _)| name.starts_with(kind)) {
                add(&alloc::format!("b.{name}"), &mut || Some(alloc::format!("salta se {meaning}")));
            }
            return found;
        }
        // Uma instrução já inteira não precisa de sugestões por cima do que vem a seguir.
        if start.len() < 2 || instruction(&start).is_some() {
            return Vec::new();
        }
        for (names, example, _) in DIRECTIVES {
            for name in names.split(' ') {
                add(name, &mut || Some(join(example, explain::example(name, example))));
            }
        }
        for name in near.iter().filter(|line| line.name == ".macro").filter_map(named) {
            add(name, &mut || explain::remark(program, name, true));
        }
        for (name, example, _) in COMMON.iter().filter_map(|name| instruction(name)).chain(INSTRUCTIONS).chain(VECTORS) {
            add(name, &mut || Some(join(example, explain::example(name, example))));
        }
        return found;
    }
    let is_last = |count: usize| line.operands().len() >= count;
    let is_condition = match line.name {
        "cset" | "csetm" => is_last(2),
        "cinc" | "cinv" | "cneg" => is_last(3),
        "csel" | "csinc" | "csinv" | "csneg" | "fcsel" | "ccmp" | "ccmn" | "fccmp" => is_last(4),
        _ => false,
    };
    if is_condition {
        for (name, meaning) in CONDITIONS {
            add(name, &mut || Some(alloc::format!("se {meaning}")));
        }
        return found;
    }
    let is_jump = matches!(line.name, "b" | "bl" | "cbz" | "cbnz" | "tbz" | "tbnz") || line.condition().is_some();
    if start.len() < 2 {
        return Vec::new();
    }
    for line in &near {
        for label in line.labels.iter().filter(|label| !label.contains('\\')) {
            add(label, &mut || explain::remark(program, label, false));
        }
        if let Some(name) = named(line).filter(|_| !is_jump && line.name != ".macro") {
            let value = line.alias().map(ToString::to_string).or_else(|| line.operands().get(1).cloned());
            add(name, &mut || Some(alloc::format!("= {}", value.clone().or_else(|| Some(line.rest.strip_prefix('=')?.trim().to_string()))?)));
        }
    }
    if !is_jump {
        CONSTANTS.iter().for_each(|(name, _)| add(name, &mut || about(name)));
    }
    found
}

fn join(example: &str, meaning: Option<String>) -> String {
    let meaning = meaning.unwrap_or_default();
    if example.is_empty() { meaning } else { alloc::format!("{example}   {meaning}") }
}

/// Onde está escrito o nome debaixo do cursor, ou o número para onde se salta.
pub fn definition(lines: &[String], line: usize, column: usize) -> Option<Definition> {
    let text = lines.get(line)?;
    let start = column - prefix(text, column).min(column);
    let name: String = text.chars().skip(start).take_while(|letter| is_word(*letter)).collect();
    if name.is_empty() {
        return None;
    }
    let near = |end| name.strip_suffix(end).filter(|digits| digits.bytes().all(|digit| digit.is_ascii_digit()) && !digits.is_empty());
    let has = |number: &str, at: &usize| Line::read(&lines[*at]).labels.contains(&number);
    let jump = match (near('b'), near('f')) {
        (Some(number), _) => (0..=line).rev().find(|at| has(number, at)),
        (_, Some(number)) => (line + 1..lines.len()).find(|at| has(number, at)),
        _ => None,
    };
    if let Some(at) = jump {
        return Some(Definition::Here(at, column_of(&lines[at], &name[..name.len() - 1])));
    }
    Some(find_name(lines, &name).map_or_else(|| Definition::Elsewhere(name, includes(lines)), |(line, column)| Definition::Here(line, column)))
}

/// A linha e a coluna em que se deu este nome a alguma coisa.
pub fn find_name(lines: &[String], name: &str) -> Option<(usize, usize)> {
    let at = lines.iter().position(|line| {
        let line = Line::read(line);
        line.labels.contains(&name) || named(&line) == Some(name)
    })?;
    Some((at, column_of(&lines[at], name)))
}

fn column_of(line: &str, name: &str) -> usize {
    let is_alone = |at: &usize| !line[..*at].ends_with(is_word) && !line[at + name.len()..].starts_with(is_word);
    let at = line.match_indices(name).map(|(at, _)| at).find(is_alone).unwrap_or(0);
    line[..at].chars().count()
}

/// O que se diz de um nome que não foi escrito em ficheiro nenhum.
pub fn built_in(name: &str) -> Option<String> {
    let explained = instruction(name).and_then(|(_, example, _)| Some(alloc::format!("{name} {example}: {}", explain::example(name, example)?)));
    explained.or_else(|| Some(alloc::format!("{name} já vem feito: {}", about(name)?)))
}
