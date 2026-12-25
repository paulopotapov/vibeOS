//! Mostra o que está nos registos de um programa que parou.

use alloc::string::String;
use alloc::vec::Vec;

/// Um número como dá mais jeito: os grandes costumam ser endereços ou cores.
fn number(value: u64) -> String {
    match value as i64 {
        small @ -999_999..=999_999 => alloc::format!("{small}"),
        _ => alloc::format!("{value:#x}"),
    }
}

/// Os registos que não estão a zero, cada um com o que vale. `sp` só interessa se mexeram na pilha.
pub fn list(x: &[u64], sp: u64) -> Vec<(String, String)> {
    let general = x.iter().take(31).enumerate().filter(|(_, value)| **value != 0).map(|(index, value)| (alloc::format!("x{index}"), number(*value)));
    general.chain([("sp".into(), number(sp))]).collect()
}

/// Várias colunas, para caber no terminal.
pub fn table(registers: &[(String, String)]) -> String {
    const COLUMNS: usize = 3;
    let mut text = String::new();
    for row in registers.chunks(COLUMNS) {
        let row: String = row.iter().map(|(name, value)| alloc::format!("  {name:<3} {value:<14}")).collect();
        text.push_str(row.trim_end());
        text.push('\n');
    }
    text
}

/// Tudo numa linha, só com os que o programa usa: sem a pilha nem de onde se veio.
pub fn line(registers: &[(String, String)]) -> String {
    let mine = registers.iter().filter(|(name, _)| !matches!(name.as_str(), "x29" | "x30" | "sp"));
    let mine: Vec<String> = mine.map(|(name, value)| alloc::format!("{name} {value}")).collect();
    if mine.is_empty() { "tudo a zeros".into() } else { mine.join("  ") }
}
