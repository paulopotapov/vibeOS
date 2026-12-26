//! Para onde vai um programa a seguir a uma instrução. Serve para o fazer parar logo depois
//! dela, quando se anda linha a linha.

use alloc::vec::Vec;

/// A seguir a uma instrução.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Next {
    pub to: u64,
    /// Se foi chamar uma função, onde ela volta.
    pub back: Option<u64>,
}

/// Os bits de `spsr` em que ficam as respostas de um `cmp`.
fn flags(spsr: u64) -> [bool; 4] {
    [31, 30, 29, 28].map(|bit| spsr >> bit & 1 == 1)
}

fn holds(condition: u32, spsr: u64) -> bool {
    let [n, z, c, v] = flags(spsr);
    let holds = match condition >> 1 {
        0 => z,
        1 => c,
        2 => n,
        3 => v,
        4 => c && !z,
        5 => n == v,
        6 => n == v && !z,
        _ => return true, // `al` e `nv` são as duas sempre.
    };
    holds != (condition & 1 == 1)
}

/// Um salto deste tamanho, em instruções, escrito com `bits` bits a partir de `low`.
fn jump(address: u64, word: u32, low: u32, bits: u32) -> u64 {
    let distance = i64::from((word << (32 - low - bits)) as i32 >> (32 - bits)) * 4;
    address.wrapping_add_signed(distance)
}

/// O que vai fazer a instrução `word`, que está em `address`, com os registos assim.
pub fn next(address: u64, word: u32, x: &[u64], spsr: u64) -> Next {
    let after = address.wrapping_add(4);
    let register = |low: u32| x.get((word >> low & 31) as usize).filter(|_| word >> low & 31 != 31).copied().unwrap_or(0);
    let when = |jumps: bool, to: u64| Next { to: if jumps { to } else { after }, back: None };
    // O bit 24 diz se é para saltar quando não é zero.
    let wanted = word >> 24 & 1 == 1;
    match word {
        _ if word >> 26 == 0b000101 => when(true, jump(address, word, 0, 26)),
        _ if word >> 26 == 0b100101 => Next { to: jump(address, word, 0, 26), back: Some(after) },
        _ if word & 0xff00_0010 == 0x5400_0000 => when(holds(word & 15, spsr), jump(address, word, 5, 19)),
        // cbz e cbnz
        _ if word >> 25 & 0x3f == 0b011010 => {
            let value = if word >> 31 == 1 { register(0) } else { register(0) & 0xffff_ffff };
            when((value != 0) == wanted, jump(address, word, 5, 19))
        }
        // tbz e tbnz
        _ if word >> 25 & 0x3f == 0b011011 => {
            let bit = word >> 31 << 5 | word >> 19 & 31;
            when((register(0) >> bit & 1 == 1) == wanted, jump(address, word, 5, 14))
        }
        // br e ret, e blr
        _ if matches!(word & 0xffff_fc1f, 0xd61f_0000 | 0xd65f_0000) => when(true, register(5)),
        _ if word & 0xffff_fc1f == 0xd63f_0000 => Next { to: register(5), back: Some(after) },
        _ => when(false, after),
    }
}

/// Parar entre um `ldxr` e o `stxr` dele faz com que este falhe sempre, e o programa nunca
/// mais de lá saía. Se for um `ldxr`, estes são os sítios por onde se sai dos dois.
pub fn past_exclusive(address: u64, read: impl Fn(u64) -> Option<u32>) -> Option<Vec<u64>> {
    const LONGEST: u64 = 16;
    let is = |at: u64, wanted: u32| read(at).is_some_and(|word| word & 0x3fe0_0000 == wanted);
    if !is(address, 0x0840_0000) {
        return None;
    }
    let end = (1..LONGEST).map(|index| address + index * 4).find(|at| is(*at, 0x0800_0000))? + 4;
    let mut exits = alloc::vec![end];
    for at in (address..end).step_by(4) {
        // Com os registos a zero e tudo ao contrário veem-se os dois lados de cada salto.
        let word = read(at)?;
        let turned = if word & 0xff00_0010 == 0x5400_0000 { word ^ 1 } else { word ^ 1 << 24 };
        let jumps = word & 0xff00_0010 == 0x5400_0000 || word >> 26 & 0x1f == 0b00101 || matches!(word >> 25 & 0x3f, 0b011010 | 0b011011);
        let sides = [Some(word), Some(turned).filter(|_| word >> 26 & 0x1f != 0b00101)];
        for side in sides.into_iter().flatten().filter(|_| jumps) {
            let to = next(at, side, &[], 0).to;
            if !(address..end).contains(&to) && !exits.contains(&to) {
                exits.push(to);
            }
        }
    }
    Some(exits)
}

/// Os bits todos a zero, como quando um programa começa.
pub const NOTHING: &str = "-";

/// O que disse o último `cmp`: os bits, e o que querem dizer.
pub fn compared(spsr: u64) -> (&'static str, &'static str) {
    let [n, z, c, v] = flags(spsr);
    const NAMES: [&str; 16] = [NOTHING, "V", "C", "CV", "Z", "ZV", "ZC", "ZCV", "N", "NV", "NC", "NCV", "NZ", "NZV", "NZC", "NZCV"];
    let index = usize::from(n) << 3 | usize::from(z) << 2 | usize::from(c) << 1 | usize::from(v);
    (NAMES[index], if z { "igual" } else if n != v { "menor" } else { "maior" })
}
