//! Os programas que o utilizador pôs na barra de baixo: como se escrevem nas definições, e
//! que nome e ícone tem cada um. Tira-se tudo do próprio programa, para não haver mais
//! nada que preencher.

use alloc::string::String;
use alloc::vec::Vec;

use crate::rights;

/// Quantos cabem.
pub const MAX: usize = 7;
const BETWEEN: char = '|';

const COLORS: [(u32, u32); 6] =
    [(0xff8a7a, 0xc93a4b), (0x6fd3ff, 0x2766c9), (0xb79bff, 0x6334c4), (0x74dba0, 0x1f7f6b), (0xffc46b, 0xd9702a), (0xff8fd0, 0xa0338f)];

pub fn read(text: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for path in text.split(BETWEEN).map(str::trim).filter(|path| path.starts_with('/')) {
        if paths.len() < MAX && paths.iter().all(|other| other != path) {
            paths.push(path.into());
        }
    }
    paths
}

pub fn written(paths: &[String]) -> String {
    paths.join(" | ")
}

/// Se este caminho se pode guardar na lista.
pub fn is_fine(path: &str) -> bool {
    rights::language(path).is_some() && !path.contains(BETWEEN)
}

/// O caminho novo de um programa depois de um ficheiro ou uma pasta mudar de nome.
pub fn renamed(path: &str, from: &str, to: &str) -> Option<String> {
    let rest = path.strip_prefix(from)?;
    (rest.is_empty() || rest.starts_with('/')).then(|| alloc::format!("{to}{rest}"))
}

fn code(source: &str) -> impl Iterator<Item = &str> {
    source.lines().map(str::trim).filter(|line| !line.starts_with('#'))
}

/// O texto entre aspas que começa logo a seguir a isto.
fn quoted(text: &str) -> Option<&str> {
    let (inside, _) = text.strip_prefix('"')?.split_once('"')?;
    (!inside.trim().is_empty() && !inside.contains(['{', '\\'])).then_some(inside)
}

/// Se abre uma janela. Se não abrir, só se vê o que faz num terminal.
pub fn has_window(source: &str) -> bool {
    // Em Assembly é um pedido ao kernel, ou a macro de `ajuda.s` que o faz.
    code(source).any(|line| line.contains("window(") || after_janela(line).is_some()) || source.contains("#WINDOW_OPEN")
}

/// O nome que o programa dá à janela dele.
pub fn title(source: &str) -> Option<&str> {
    code(source).find_map(|line| quoted(line.split_once("window(").map(|(_, rest)| rest).or_else(|| after_janela(line))?.trim_start()))
}

/// `main: janela "Jogo", 400, 300`
fn after_janela(line: &str) -> Option<&str> {
    let line = line.split_once(':').map_or(line, |(_, rest)| rest);
    line.trim_start().strip_prefix("janela ").filter(|rest| rest.trim_start().starts_with('"'))
}

/// A primeira imagem que o programa usa.
pub fn picture(source: &str) -> Option<&str> {
    code(source).flat_map(|line| line.split('"').skip(1).step_by(2)).find(|text| text.len() > 4 && text.ends_with(".png") && !text.contains('{'))
}

/// Uma ou duas letras para o ícone de quem não tem imagem.
pub fn letters(name: &str) -> String {
    let mut words = name.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty());
    let (first, second) = (words.next().unwrap_or("?"), words.next());
    let mut letters: String = first.chars().take(1).flat_map(char::to_uppercase).collect();
    match second.and_then(|word| word.chars().next()) {
        Some(letter) => letters.extend(letter.to_uppercase()),
        None => letters.extend(first.chars().nth(1)),
    }
    letters
}

/// As cores do ícone, sempre as mesmas para o mesmo nome.
pub fn colors(name: &str) -> (u32, u32) {
    let sum = name.bytes().fold(7_u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte.into()));
    COLORS[(sum >> 3) as usize % COLORS.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_survives_the_settings() {
        let paths = read(" /a.vibe | /jogos/b c.vibe | nada | /a.vibe |");
        assert_eq!(paths, ["/a.vibe", "/jogos/b c.vibe"]);
        assert_eq!(read(&written(&paths)), paths);
        assert_eq!(read(&"/x|".repeat(40)).len(), 1);
        assert_eq!(read(&(0..40).map(|number| format!("/{number}|")).collect::<String>()).len(), MAX);
        assert!(is_fine("/a.vibe") && !is_fine("/a|b.vibe") && !is_fine("/a.txt"));
        assert_eq!(renamed("/a/b.vibe", "/a", "/c").as_deref(), Some("/c/b.vibe"));
        assert_eq!(renamed("/a.vibe", "/a.vibe", "/c.vibe").as_deref(), Some("/c.vibe"));
        assert_eq!(renamed("/ab.vibe", "/a", "/c"), None);
    }

    #[test]
    fn a_program_says_how_it_looks() {
        let game = "# window(\"Não\") \"nada.png\"\nlet nave = picture(\"nave.png\")\nwindow(\"Os Invasores\", 10, 10)";
        assert_eq!((title(game), picture(game), has_window(game)), (Some("Os Invasores"), Some("nave.png"), true));
        let odd = "print(\".png\")\nif sim { window( nome, 1, 1) }";
        assert_eq!((title(odd), picture(odd), has_window(odd)), (None, None, true));
        assert!(!has_window("print(\"olá\")") && has_window("mov x8, #WINDOW_OPEN"));
        let assembly = "        .equ A, 1\nmain:   janela \"Raquete\", A, 300";
        assert_eq!((title(assembly), has_window(assembly), has_window("janela = 3")), (Some("Raquete"), true, false));
        assert_eq!(["invasores", "os Invasores", "é", "3d", "--"].map(letters), ["In", "OI", "É", "3d", "?"]);
        assert_eq!(colors("a"), colors("a"));
    }
}
