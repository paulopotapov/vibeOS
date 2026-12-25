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

/// Os registos com vírgula que não estão a zero. Quem só usa a metade de baixo quer ver um `s`.
pub fn fractions(vectors: &[u128]) -> Vec<(String, String)> {
    let used = vectors.iter().enumerate().filter(|(_, vector)| **vector as u64 != 0);
    let named = used.map(|(index, vector)| match *vector as u64 {
        half @ ..=0xffff_ffff => (alloc::format!("s{index}"), alloc::format!("{}", f32::from_bits(half as u32))),
        whole => (alloc::format!("d{index}"), alloc::format!("{}", f64::from_bits(whole))),
    });
    named.collect()
}

/// O que está na memória para onde um registo aponta: um texto, se parecer um, ou um número.
pub fn pointed(memory: &[u8]) -> String {
    const SHORTEST: usize = 2;
    let text = match core::str::from_utf8(memory) {
        Ok(text) => text,
        Err(error) => core::str::from_utf8(&memory[..error.valid_up_to()]).unwrap_or_default(),
    };
    let text: String = text.chars().take_while(|letter| !letter.is_control()).collect();
    if text.chars().count() >= SHORTEST {
        return alloc::format!("“{text}”");
    }
    memory.first_chunk::<8>().map_or_else(String::new, |bytes| alloc::format!("→ {}", number(u64::from_le_bytes(*bytes))))
}

/// Os nomes que um programa em Assembly dá aos registos, como em `pontos .req x25`.
pub fn aliases(lines: &[String]) -> Vec<(&str, &str)> {
    let names = lines.iter().filter_map(|line| {
        let mut words = line.split_whitespace();
        let (name, order, register) = (words.next()?, words.next()?, words.next()?);
        (order == ".req").then(|| (register.split("//").next().unwrap_or_default(), name))
    });
    names.collect()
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
