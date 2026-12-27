//! Procurar por nome sem ser preciso escrevê-lo todo, nem acertar nos acentos.

use alloc::string::String;
use alloc::vec::Vec;

/// A letra sem acento e em minúscula, para "musica" encontrar "Música".
pub fn plain(letter: char) -> char {
    match letter.to_lowercase().next().unwrap_or(letter) {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    }
}

pub fn plain_string(text: &str) -> String {
    text.chars().map(plain).collect()
}

/// Quanto um nome tem a ver com o que se escreveu; mais é melhor. `None` se não tiver nada.
pub fn score(name: &str, wanted: &str) -> Option<u32> {
    let name: Vec<char> = name.chars().map(plain).collect();
    let wanted: Vec<char> = wanted.trim().chars().map(plain).collect();
    if wanted.is_empty() {
        return None;
    }
    // Entre dois nomes que servem, o mais curto está mais perto do que se quer.
    let extra = (name.len().saturating_sub(wanted.len()) as u32).min(99);
    if let Some(best) = (0..name.len()).filter(|at| name[*at..].starts_with(&wanted)).map(|at| place(&name, at)).max() {
        return Some(best - extra);
    }
    // Várias palavras, por qualquer ordem.
    let words: Vec<&[char]> = wanted.split(|letter| *letter == ' ').filter(|word| !word.is_empty()).collect();
    if words.len() > 1 {
        let found = words.iter().all(|word| (0..name.len()).any(|at| name[at..].starts_with(word)));
        return found.then(|| 400 - extra);
    }
    // As letras todas, por ordem mas com outras pelo meio: "lbr" é o labirinto.
    let mut rest = name.iter();
    let first = name.first() == wanted.first();
    (first && wanted.len() > 1 && wanted.iter().all(|letter| rest.any(|other| other == letter))).then(|| 200 - extra)
}

/// Vale mais no princípio do nome, e a seguir no princípio de uma palavra.
fn place(name: &[char], at: usize) -> u32 {
    match at.checked_sub(1).map(|before| name[before]) {
        None => 900,
        Some(before) if !before.is_alphanumeric() => 700,
        Some(_) => 500,
    }
}

/// A primeira linha de um texto onde está tudo o que se escreveu.
#[allow(dead_code)]
pub fn line<'a>(text: &'a str, wanted: &str) -> Option<&'a str> {
    let wanted: String = wanted.trim().chars().map(plain).collect();
    text.lines().find(|line| line.chars().map(plain).collect::<String>().contains(&wanted)).map(str::trim)
}

/// Se isto parece o endereço de uma página.
pub fn is_address(text: &str) -> bool {
    let text = text.trim();
    if text.contains(' ') || text.starts_with(['/', '.']) {
        return false;
    }
    if text.starts_with("http://") || text.starts_with("https://") {
        return text.len() > 8;
    }
    let host = text.split(['/', ':']).next().unwrap_or("");
    host.rsplit_once('.').is_some_and(|(before, end)| !before.is_empty() && end.len() >= 2 && end.chars().all(|letter| letter.is_ascii_alphabetic()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_name_comes_first() {
        let names = ["Música", "musica.vibe", "minha musica.txt", "amusical", "Mapa um sic", "Calculadora"];
        let mut found: Vec<(u32, &str)> = names.iter().filter_map(|name| Some((score(name, "Musica")?, *name))).collect();
        found.sort_by(|a, b| b.cmp(a));
        assert_eq!(found.iter().map(|(_, name)| *name).collect::<Vec<_>>(), ["Música", "musica.vibe", "minha musica.txt", "amusical"]);
        assert!(score("labirinto.vibe", "lbr").is_some() && score("labirinto.vibe", "brl").is_none());
        assert!(score("lista de compras.md", "compras lista").is_some() && score("lista", "compras lista").is_none());
        assert_eq!((score("abc", " "), score("", "a")), (None, None));
    }

    #[test]
    fn finds_lines_and_addresses() {
        assert_eq!(line("um\n  Pão e Leite\n", "pao"), Some("Pão e Leite"));
        assert_eq!(line("um", "dois"), None);
        for address in ["a.pt", "www.a.pt/b?c=1", "https://10.0.0.1", "a.pt:80"] {
            assert!(is_address(address), "{address}");
        }
        for other in ["a", "3.14", "/a.txt", "a.pt b", "a.", ".pt", "https://"] {
            assert!(!is_address(other), "{other}");
        }
    }
}
