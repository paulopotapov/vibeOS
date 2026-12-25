//! Comandos que se juntam: `ls | find .vibe | count`, e `date > hoje.txt`. Primeiro
//! corre um até ao fim, e o que ele mostrar é o que o seguinte recebe.

use alloc::string::String;
use alloc::vec::Vec;

/// Uma linha partida: os comandos, por ordem, e o ficheiro onde guardar o fim.
#[derive(Debug, PartialEq, Default)]
pub struct Pipeline<'a> {
    pub commands: Vec<&'a str>,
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
            !quoted && matches!(letter, '|' | '>')
        });
        let (command, after) = match end.filter(|_| !greedy) {
            Some(end) => (rest[..end].trim(), Some(&rest[end..])),
            None => (rest, None),
        };
        if command.is_empty() {
            return None;
        }
        pipeline.commands.push(command);
        let Some(after) = after else { return Some(pipeline) };
        if let Some(next) = after.strip_prefix('|') {
            rest = next.trim();
            continue;
        }
        let name = after.trim_start_matches('>');
        let count = after.len() - name.len();
        let name = name.trim();
        pipeline.file = Some((name, count == 2));
        return (count <= 2 && !name.is_empty() && !name.contains(['|', '>'])).then_some(pipeline);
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
