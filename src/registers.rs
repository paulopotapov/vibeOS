//! Mostra o que está nos registos de um programa que parou.

use alloc::string::{String, ToString};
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

/// Um número com vírgula que alguém possa ter escrito. Um inteiro lido como se tivesse vírgula
/// dá quase sempre uma coisa minúscula ou enorme.
fn is_likely(value: f64) -> bool {
    value == 0.0 || (1e-5..1e9).contains(&value.max(-value))
}

/// Uma fila de números, ou um só se forem todos iguais.
fn row(lanes: &[String]) -> String {
    if lanes.len() > 1 && lanes.iter().all(|lane| *lane == lanes[0]) { alloc::format!("{} × {}", lanes.len(), lanes[0]) } else { lanes.join(" ") }
}

/// O que está num registo `v`, e com que forma. O registo não diz de que tamanho são os números
/// que lá estão: adivinha-se a forma em que fazem mais sentido.
fn lanes(vector: u128) -> (&'static str, String) {
    let bytes = vector.to_le_bytes();
    let bytes = if vector >> 64 == 0 { &bytes[..8] } else { &bytes[..] };
    let is_full = bytes.len() == 16;
    let words = || bytes.chunks_exact(4).map(|lane| u32::from_le_bytes([lane[0], lane[1], lane[2], lane[3]]));
    let doubles = || bytes.chunks_exact(8).filter_map(|lane| lane.first_chunk()).map(|lane| u64::from_le_bytes(*lane));
    let halves = || bytes.chunks_exact(2).map(|lane| i16::from_le_bytes([lane[0], lane[1]]));
    let four = if is_full { "4s" } else { "2s" };
    let are_likely = || doubles().all(|lane| is_likely(f64::from_bits(lane)));
    let list = |lanes: &mut dyn Iterator<Item = String>| row(&lanes.collect::<Vec<_>>());
    // Um número redondo de 64 bits tem a metade de baixo a zeros, e o resto parece um de 32.
    if is_full && are_likely() && words().step_by(2).all(|lane| lane == 0) {
        return ("2d", list(&mut doubles().map(|lane| f64::from_bits(lane).to_string())));
    }
    if words().all(|lane| is_likely(f32::from_bits(lane).into())) {
        return (four, list(&mut words().map(|lane| f32::from_bits(lane).to_string())));
    }
    if words().all(|lane| (-0xffff..=0xffff).contains(&(lane as i32))) {
        return (four, list(&mut words().map(|lane| (lane as i32).to_string())));
    }
    if is_full && are_likely() {
        return ("2d", list(&mut doubles().map(|lane| f64::from_bits(lane).to_string())));
    }
    if halves().all(|lane| (-0xfff..=0xfff).contains(&lane)) {
        return (if is_full { "8h" } else { "4h" }, list(&mut halves().map(|lane| lane.to_string())));
    }
    (four, list(&mut words().map(|lane| alloc::format!("{lane:08x}"))))
}

/// Os registos com vírgula e os vetores que não estão a zero. Quem só usa um bocado do registo
/// quer ver um `s` ou um `d`.
pub fn fractions(vectors: &[u128]) -> Vec<(String, String)> {
    let used = vectors.iter().enumerate().filter(|(_, vector)| **vector != 0);
    let named = used.map(|(index, vector)| {
        let (half, whole) = (f32::from_bits(*vector as u32), f64::from_bits(*vector as u64));
        if *vector >> 32 == 0 {
            let value = if is_likely(half.into()) { half.to_string() } else { number(i64::from(*vector as i32) as u64) };
            (alloc::format!("s{index}"), value)
        } else if *vector >> 64 == 0 && is_likely(whole) && (*vector as u32 == 0 || !is_likely(half.into())) {
            (alloc::format!("d{index}"), whole.to_string())
        } else {
            let (shape, value) = lanes(*vector);
            (alloc::format!("v{index}.{shape}"), value)
        }
    });
    named.collect()
}

/// Tudo o que há para mostrar.
pub fn all(x: &[u64], sp: u64, vectors: &[u128]) -> Vec<(String, String)> {
    let mut all = list(x, sp);
    all.extend(fractions(vectors));
    all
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
