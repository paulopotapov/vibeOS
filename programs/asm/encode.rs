//! Cada instrução ARM64 nos 32 bits dela, como o manual do processador os descreve.

use alloc::string::String;

use super::syntax::{Class, Expr, Index, Operand, Register, Shift};

type Result<T> = core::result::Result<T, String>;

/// O que dá uma conta: um número, ou o endereço de um sítio do programa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Value {
    pub number: i64,
    pub is_address: bool,
}

pub struct Encoder<'a> {
    /// O endereço da instrução.
    pub here: i64,
    pub value: &'a dyn Fn(&Expr) -> Result<Value>,
}

/// As instruções que há, com um exemplo de como se escrevem. Várias são a mesma por dentro.
pub const INSTRUCTIONS: &[(&str, &str)] = &[
    ("adc", "x0, x1, x2"),
    ("adcs", "x0, x1, x2"),
    ("add", "x0, x1, #4"),
    ("adds", "x0, x1, x2"),
    ("adr", "x0, nome"),
    ("adrp", "x0, nome"),
    ("and", "x0, x1, #0xff"),
    ("ands", "x0, x1, x2"),
    ("asr", "x0, x1, #3"),
    ("b", "nome"),
    ("bfi", "x0, x1, #8, #4"),
    ("bfxil", "x0, x1, #8, #4"),
    ("bic", "x0, x1, x2"),
    ("bics", "x0, x1, x2"),
    ("bl", "nome"),
    ("blr", "x0"),
    ("br", "x0"),
    ("brk", "#1"),
    ("cbnz", "x0, nome"),
    ("cbz", "x0, nome"),
    ("ccmn", "x0, x1, #0, eq"),
    ("ccmp", "x0, x1, #0, eq"),
    ("cinc", "x0, x1, eq"),
    ("cinv", "x0, x1, eq"),
    ("clrex", ""),
    ("cls", "x0, x1"),
    ("clz", "x0, x1"),
    ("cmn", "x0, x1"),
    ("cmp", "x0, #10"),
    ("cneg", "x0, x1, lt"),
    ("csel", "x0, x1, x2, eq"),
    ("cset", "x0, eq"),
    ("csetm", "x0, eq"),
    ("csinc", "x0, x1, x2, eq"),
    ("csinv", "x0, x1, x2, eq"),
    ("csneg", "x0, x1, x2, eq"),
    ("dmb", "ish"),
    ("dsb", "ish"),
    ("eon", "x0, x1, x2"),
    ("eor", "x0, x1, x2"),
    ("eret", ""),
    ("extr", "x0, x1, x2, #8"),
    ("fabs", "d0, d1"),
    ("fadd", "d0, d1, d2"),
    ("fccmp", "d0, d1, #0, eq"),
    ("fcmp", "d0, d1"),
    ("fcmpe", "d0, d1"),
    ("fcsel", "d0, d1, d2, eq"),
    ("fcvt", "s0, d1"),
    ("fcvtas", "x0, d0"),
    ("fcvtau", "x0, d0"),
    ("fcvtms", "x0, d0"),
    ("fcvtmu", "x0, d0"),
    ("fcvtns", "x0, d0"),
    ("fcvtnu", "x0, d0"),
    ("fcvtps", "x0, d0"),
    ("fcvtpu", "x0, d0"),
    ("fcvtzs", "x0, d0"),
    ("fcvtzu", "x0, d0"),
    ("fdiv", "d0, d1, d2"),
    ("fmadd", "d0, d1, d2, d3"),
    ("fmax", "d0, d1, d2"),
    ("fmaxnm", "d0, d1, d2"),
    ("fmin", "d0, d1, d2"),
    ("fminnm", "d0, d1, d2"),
    ("fmov", "d0, #1.5"),
    ("fmsub", "d0, d1, d2, d3"),
    ("fmul", "d0, d1, d2"),
    ("fneg", "d0, d1"),
    ("fnmadd", "d0, d1, d2, d3"),
    ("fnmsub", "d0, d1, d2, d3"),
    ("fnmul", "d0, d1, d2"),
    ("frinta", "d0, d1"),
    ("frinti", "d0, d1"),
    ("frintm", "d0, d1"),
    ("frintn", "d0, d1"),
    ("frintp", "d0, d1"),
    ("frintx", "d0, d1"),
    ("frintz", "d0, d1"),
    ("fsqrt", "d0, d1"),
    ("fsub", "d0, d1, d2"),
    ("hlt", "#1"),
    ("hvc", "#0"),
    ("isb", ""),
    ("ldar", "x0, [x1]"),
    ("ldarb", "w0, [x1]"),
    ("ldarh", "w0, [x1]"),
    ("ldaxr", "x0, [x1]"),
    ("ldaxrb", "w0, [x1]"),
    ("ldaxrh", "w0, [x1]"),
    ("ldp", "x0, x1, [sp], #16"),
    ("ldpsw", "x0, x1, [x2]"),
    ("ldr", "x0, [x1, #8]"),
    ("ldrb", "w0, [x1], #1"),
    ("ldrh", "w0, [x1]"),
    ("ldrsb", "x0, [x1]"),
    ("ldrsh", "x0, [x1]"),
    ("ldrsw", "x0, [x1]"),
    ("ldur", "x0, [x1, #-8]"),
    ("ldurb", "w0, [x1, #-1]"),
    ("ldurh", "w0, [x1, #-2]"),
    ("ldursb", "x0, [x1, #-1]"),
    ("ldursh", "x0, [x1, #-2]"),
    ("ldursw", "x0, [x1, #-4]"),
    ("ldxr", "x0, [x1]"),
    ("ldxrb", "w0, [x1]"),
    ("ldxrh", "w0, [x1]"),
    ("lsl", "x0, x1, #3"),
    ("lsr", "x0, x1, #3"),
    ("madd", "x0, x1, x2, x3"),
    ("mneg", "x0, x1, x2"),
    ("mov", "x0, #42"),
    ("movk", "x0, #1, lsl #16"),
    ("movn", "x0, #0"),
    ("movz", "x0, #1, lsl #16"),
    ("mrs", "x0, cntvct_el0"),
    ("msr", "nzcv, x0"),
    ("msub", "x0, x1, x2, x3"),
    ("mul", "x0, x1, x2"),
    ("mvn", "x0, x1"),
    ("neg", "x0, x1"),
    ("negs", "x0, x1"),
    ("ngc", "x0, x1"),
    ("nop", ""),
    ("orn", "x0, x1, x2"),
    ("orr", "x0, x1, x2"),
    ("rbit", "x0, x1"),
    ("ret", ""),
    ("rev", "x0, x1"),
    ("rev16", "x0, x1"),
    ("rev32", "x0, x1"),
    ("ror", "x0, x1, #3"),
    ("sbc", "x0, x1, x2"),
    ("sbcs", "x0, x1, x2"),
    ("sbfiz", "x0, x1, #8, #4"),
    ("sbfx", "x0, x1, #8, #4"),
    ("scvtf", "d0, x0"),
    ("sdiv", "x0, x1, x2"),
    ("sev", ""),
    ("smaddl", "x0, w1, w2, x3"),
    ("smnegl", "x0, w1, w2"),
    ("smsubl", "x0, w1, w2, x3"),
    ("smulh", "x0, x1, x2"),
    ("smull", "x0, w1, w2"),
    ("stlr", "x0, [x1]"),
    ("stlrb", "w0, [x1]"),
    ("stlrh", "w0, [x1]"),
    ("stlxr", "w2, x0, [x1]"),
    ("stlxrb", "w2, w0, [x1]"),
    ("stlxrh", "w2, w0, [x1]"),
    ("stp", "x0, x1, [sp, #-16]!"),
    ("str", "x0, [x1, #8]"),
    ("strb", "w0, [x1], #1"),
    ("strh", "w0, [x1]"),
    ("stur", "x0, [x1, #-8]"),
    ("sturb", "w0, [x1, #-1]"),
    ("sturh", "w0, [x1, #-2]"),
    ("stxr", "w2, x0, [x1]"),
    ("stxrb", "w2, w0, [x1]"),
    ("stxrh", "w2, w0, [x1]"),
    ("sub", "x0, x1, #4"),
    ("subs", "x0, x1, x2"),
    ("svc", "#0"),
    ("sxtb", "x0, w1"),
    ("sxth", "x0, w1"),
    ("sxtw", "x0, w1"),
    ("tbnz", "x0, #3, nome"),
    ("tbz", "x0, #3, nome"),
    ("tst", "x0, #1"),
    ("ubfiz", "x0, x1, #8, #4"),
    ("ubfx", "x0, x1, #8, #4"),
    ("ucvtf", "d0, x0"),
    ("udiv", "x0, x1, x2"),
    ("umaddl", "x0, w1, w2, x3"),
    ("umnegl", "x0, w1, w2"),
    ("umsubl", "x0, w1, w2, x3"),
    ("umulh", "x0, x1, x2"),
    ("umull", "x0, w1, w2"),
    ("uxtb", "w0, w1"),
    ("uxth", "w0, w1"),
    ("wfe", ""),
    ("wfi", ""),
    ("yield", ""),
];

const CONDITIONS: [(&str, u32); 18] = [
    ("eq", 0), ("ne", 1), ("hs", 2), ("cs", 2), ("lo", 3), ("cc", 3), ("mi", 4), ("pl", 5), ("vs", 6),
    ("vc", 7), ("hi", 8), ("ls", 9), ("ge", 10), ("lt", 11), ("gt", 12), ("le", 13), ("al", 14), ("nv", 15),
];

/// Os registos do sistema que um programa pode ler ou mudar.
const SYSTEM: [(&str, u32); 8] = [
    ("nzcv", 0xda10), ("fpcr", 0xda20), ("fpsr", 0xda21), ("tpidr_el0", 0xde82),
    ("tpidrro_el0", 0xde83), ("cntfrq_el0", 0xdf00), ("cntvct_el0", 0xdf02), ("ctr_el0", 0xd801),
];

pub fn condition(name: &str) -> Option<u32> {
    CONDITIONS.iter().find(|(other, _)| other.eq_ignore_ascii_case(name)).map(|(_, number)| *number)
}

/// Quantas letras é preciso mudar para uma palavra ser a outra.
fn distance(a: &str, b: &str) -> usize {
    let mut row: alloc::vec::Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut corner = core::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.bytes().enumerate() {
            let best = (corner + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            corner = core::mem::replace(&mut row[j + 1], best);
        }
    }
    row[b.len()]
}

fn unknown(name: &str) -> String {
    let near = INSTRUCTIONS.iter().map(|(other, _)| (distance(name, other), other)).min();
    match near {
        Some((away, other)) if away <= 1 || away == 2 && name.len() > 4 => alloc::format!("não conheço a instrução {name}. Querias {other}?"),
        _ => alloc::format!("não conheço a instrução {name}"),
    }
}

/// Um número que se escreve como uma fila de uns repetida: os que cabem em `and` e `orr`.
/// Devolve o campo de 13 bits.
pub fn bitmask(value: u64, bits: u32) -> Option<u32> {
    let value = if bits == 32 { (value & 0xffff_ffff) * 0x1_0000_0001 } else { value };
    if value == 0 || value == u64::MAX {
        return None;
    }
    // O pedaço mais pequeno que se repete.
    let mut size = 64;
    while size > 2 && value == value.rotate_right(size / 2) {
        size /= 2;
    }
    let mask = u64::MAX >> (64 - size);
    let part = value & mask;
    let ones = part.count_ones();
    let run = u64::MAX >> (64 - ones);
    let turn = |by: u32| if by == 0 { run } else { (run >> by | run << (size - by)) & mask };
    let turns = (0..size).find(|by| turn(*by) == part)?;
    let lengths = (!(size - 1) << 1 | (ones - 1)) & 0x3f;
    Some(u32::from(size == 64) << 12 | turns << 6 | lengths)
}

/// Um número com vírgula dos poucos que cabem num `fmov`.
fn small_float(value: f64) -> Option<u32> {
    let bits = value.to_bits();
    let exponent = (bits >> 52 & 0x7ff) as i64 - 1023;
    if bits & 0xffff_ffff_ffff != 0 || !(-3..=4).contains(&exponent) {
        return None;
    }
    let code = if exponent > 0 { exponent - 1 } else { exponent + 3 | 4 } as u32;
    Some((bits >> 63) as u32 * 0x80 | code << 4 | (bits >> 48 & 0xf) as u32)
}

fn wide(register: Register) -> u32 {
    u32::from(register.class == Class::X)
}

fn bits(register: Register) -> u32 {
    if register.class == Class::X { 64 } else { 32 }
}

fn double(register: Register) -> u32 {
    u32::from(register.class == Class::D)
}

/// Falta alguma coisa, ou está fora do sítio: quem chama mostra como se escreve.
const SHAPE: &str = "";

fn shape<T>() -> Result<T> {
    Err(SHAPE.into())
}

/// `d`, `n` e `m` com o mesmo tamanho, e nenhum é a pilha.
fn same(registers: &[Register]) -> Result<()> {
    let first = registers[0];
    if registers.iter().any(|register| register.is_stack) {
        return Err("aqui não pode ser o sp".into());
    }
    if registers.iter().any(|register| register.class != first.class) {
        return Err("os registos têm de ser todos do mesmo tamanho: ou todos x, ou todos w".into());
    }
    Ok(())
}

fn general(registers: &[Register]) -> Result<()> {
    if registers.iter().all(|register| register.is_general()) { Ok(()) } else { shape() }
}

fn floating(registers: &[Register]) -> Result<()> {
    if registers.iter().any(|register| register.is_general()) {
        return shape();
    }
    if registers.iter().all(|register| register.class == registers[0].class) { Ok(()) } else { Err("os registos têm de ser todos d, ou todos s".into()) }
}

fn is(register: Register, class: Class) -> Result<()> {
    if register.class == class && !register.is_stack { Ok(()) } else { shape() }
}

/// O que se lê ou escreve: o tamanho em bits de deslocamento, se é dos registos com
/// vírgula, e a operação.
struct Access {
    size: u32,
    vector: u32,
    operation: u32,
}

impl Encoder<'_> {
    fn number(&self, expr: &Expr) -> Result<i64> {
        let value = (self.value)(expr)?;
        if value.is_address {
            return Err("isto é um endereço e não cabe na instrução; usa adr x0, nome, ou ldr x0, =nome".into());
        }
        Ok(value.number)
    }

    fn within(&self, expr: &Expr, least: i64, most: i64) -> Result<u32> {
        let number = self.number(expr)?;
        if (least..=most).contains(&number) { Ok(number as u32) } else { Err(alloc::format!("{number} não cabe: aqui só vai de {least} a {most}")) }
    }

    /// A distância até um sítio, em bocados deste tamanho.
    fn distance(&self, expr: &Expr, unit: i64, bits: u32) -> Result<u32> {
        let value = (self.value)(expr)?;
        let away = if value.is_address { value.number.wrapping_sub(self.here) } else { value.number };
        if away % unit != 0 {
            return Err("só se pode saltar para um múltiplo de 4".into());
        }
        let (away, limit) = (away / unit, 1 << (bits - 1));
        if !(-limit..limit).contains(&away) {
            return Err("esse sítio fica longe demais para esta instrução".into());
        }
        Ok(away as u32 & ((1 << bits) - 1))
    }

    fn condition(&self, operand: &Operand) -> Result<u32> {
        match operand {
            Operand::Number(Expr::Name(name)) => condition(name).ok_or_else(|| alloc::format!("não conheço a condição {name}; há eq, ne, lt, le, gt, ge, lo, ls, hi, hs, mi e pl")),
            _ => shape(),
        }
    }

    /// Uma condição que se vai trocar pela contrária: sempre e nunca não têm.
    fn opposite(&self, operand: &Operand) -> Result<u32> {
        let condition = self.condition(operand)?;
        if condition < 14 { Ok(condition ^ 1) } else { Err("al e nv não servem aqui".into()) }
    }

    /// O tipo e o tamanho de um deslocamento, para o segundo registo de uma conta.
    fn shifted(&self, shift: Option<&Shift>, bits: u32, turns: bool) -> Result<u32> {
        let Some(shift) = shift else { return Ok(0) };
        let kind = ["lsl", "lsr", "asr", "ror"].iter().position(|kind| *kind == shift.kind).filter(|kind| *kind < 3 || turns);
        let kind = kind.ok_or_else(|| alloc::format!("{} não serve aqui", shift.kind))? as u32;
        let amount = shift.amount.as_ref().map_or_else(shape, |amount| self.within(amount, 0, i64::from(bits) - 1))?;
        Ok(kind << 22 | amount << 10)
    }

    fn arithmetic(&self, mut subtract: u32, flags: u32, d: Register, n: Register, last: &Operand, shift: Option<&Shift>) -> Result<u32> {
        general(&[d, n])?;
        if d.class != n.class {
            return same(&[Register { is_stack: false, ..d }, Register { is_stack: false, ..n }]).map(|()| 0);
        }
        if d.is_stack && flags == 1 {
            return Err("o resultado não pode ir para o sp nesta instrução".into());
        }
        let top = wide(d) << 31 | flags << 29 | n.number << 5 | d.number;
        match last {
            Operand::Number(expr) | Operand::Low(expr) => {
                if n.is_zero() || d.is_zero() && flags == 0 {
                    return Err("com um número, aqui não pode ser o xzr; usa mov".into());
                }
                let mut number = if let Operand::Low(_) = last { (self.value)(expr)?.number & 0xfff } else { self.number(expr)? };
                let shift = match shift {
                    None => None,
                    Some(Shift { kind: "lsl", amount: Some(amount) }) => match self.number(amount)? {
                        0 => None,
                        12 => Some(1),
                        _ => return Err("aqui só se pode deslocar 0 ou 12".into()),
                    },
                    Some(_) => return shape(),
                };
                if number < 0 {
                    (subtract, number) = (subtract ^ 1, number.checked_neg().unwrap_or(i64::MAX));
                }
                let (number, high) = match shift {
                    None if number > 0xfff && number & 0xfff == 0 => (number >> 12, 1),
                    shift => (number, shift.unwrap_or(0)),
                };
                if number > 0xfff {
                    return Err("esse número é grande demais; põe-no primeiro num registo com ldr x9, =número".into());
                }
                Ok(0x1100_0000 | top | subtract << 30 | high << 22 | (number as u32) << 10)
            }
            Operand::Register(m) => {
                general(&[*m])?;
                if m.is_stack {
                    return Err("o sp só pode vir antes, não no fim".into());
                }
                let stretch = shift.and_then(|shift| Some((["uxtb", "uxth", "uxtw", "uxtx", "sxtb", "sxth", "sxtw", "sxtx"].iter().position(|kind| *kind == shift.kind)? as u32, &shift.amount)));
                let plain = shift.is_none_or(|shift| shift.kind == "lsl");
                if stretch.is_none() && !((d.is_stack || n.is_stack) && plain) {
                    if d.is_stack || n.is_stack {
                        return Err("com o sp só se pode deslocar com lsl".into());
                    }
                    same(&[d, n, *m])?;
                    return Ok(0x0b00_0000 | top | subtract << 30 | m.number << 16 | self.shifted(shift, bits(d), false)?);
                }
                let zero = |register: Register| register.is_zero();
                if zero(n) || flags == 0 && zero(d) {
                    return Err("aqui não pode ser o xzr".into());
                }
                let (option, amount) = stretch.unwrap_or((2 | wide(d), shift.map_or(&None, |shift| &shift.amount)));
                if shift.is_some_and(|shift| shift.kind == "lsl" && shift.amount.is_none()) {
                    return shape();
                }
                // Esticar parte de um w, menos com uxtx e sxtx, que levam o x inteiro.
                let class = if d.class == Class::X && option & 3 == 3 { Class::X } else { Class::W };
                if m.class != class {
                    return Err("este registo não tem o tamanho certo para isso: uxtw e sxtw levam um w".into());
                }
                let amount = amount.as_ref().map_or(Ok(0), |amount| self.within(amount, 0, 4))?;
                Ok(0x0b20_0000 | top | subtract << 30 | m.number << 16 | option << 13 | amount << 10)
            }
            _ => shape(),
        }
    }

    fn logic(&self, operation: u32, invert: bool, d: Register, n: Register, last: &Operand, shift: Option<&Shift>) -> Result<u32> {
        general(&[d, n])?;
        let top = wide(d) << 31 | operation << 29 | n.number << 5 | d.number;
        match last {
            Operand::Number(expr) if shift.is_none() => {
                if d.is_stack && operation == 3 {
                    return Err("aqui o resultado não pode ir para o sp".into());
                }
                same(&[Register { is_stack: false, ..d }, n])?;
                if d.is_zero() && operation != 3 {
                    return Err("com um número, o resultado não pode ir para o xzr".into());
                }
                let number = self.number(expr)?;
                let fits = d.class == Class::X || i32::try_from(number).is_ok() || u32::try_from(number).is_ok();
                let number = if invert { !number } else { number };
                let mask = bitmask(number as u64, bits(d)).filter(|_| fits);
                let mask = mask.ok_or("esse número não cabe nesta instrução; põe-no primeiro num registo com ldr x9, =número")?;
                Ok(0x1200_0000 | top | mask << 10)
            }
            Operand::Register(m) => {
                general(&[*m])?;
                same(&[d, n, *m])?;
                Ok(0x0a00_0000 | top | u32::from(invert) << 21 | m.number << 16 | self.shifted(shift, bits(d), true)?)
            }
            _ => shape(),
        }
    }

    fn mov(&self, d: Register, from: &Operand) -> Result<u32> {
        let zero = Register { class: d.class, number: 31, is_stack: false };
        match from {
            Operand::Register(n) => {
                general(&[d, *n])?;
                if d.is_stack || n.is_stack {
                    return self.arithmetic(0, 0, d, *n, &Operand::Number(Expr::Number(0)), None);
                }
                self.logic(1, false, d, zero, from, None)
            }
            Operand::Number(expr) => {
                general(&[d])?;
                let number = self.number(expr)?;
                if d.class == Class::W && i32::try_from(number).is_err() && u32::try_from(number).is_err() {
                    return Err("esse número não cabe num registo w".into());
                }
                let value = if d.class == Class::X { number as u64 } else { number as u32 as u64 };
                let inverse = if d.class == Class::X { !value } else { u64::from(!(value as u32)) };
                for (base, value) in [(0x5280_0000, value), (0x1280_0000, inverse)] {
                    let place = (0..bits(d) / 16).find(|place| value & !(0xffff << (place * 16)) == 0);
                    if let Some(place) = place.filter(|_| !d.is_stack) {
                        return Ok(base | wide(d) << 31 | place << 21 | (value >> (place * 16)) as u32 * 32 | d.number);
                    }
                }
                let mask = bitmask(value, bits(d)).filter(|_| !d.is_zero()).ok_or_else(|| alloc::format!("{number} não cabe numa instrução só; usa ldr x0, ={number}"))?;
                Ok(0x3200_03e0 | wide(d) << 31 | mask << 10 | d.number)
            }
            _ => shape(),
        }
    }

    fn move_wide(&self, base: u32, d: Register, value: &Expr, shift: Option<&Shift>) -> Result<u32> {
        is(d, if d.class == Class::X { Class::X } else { Class::W })?;
        let value = self.within(value, 0, 0xffff)?;
        let place = match shift {
            None => 0,
            Some(Shift { kind: "lsl", amount: Some(amount) }) => match self.number(amount)? {
                amount if amount % 16 == 0 && (0..i64::from(bits(d))).contains(&amount) => amount as u32 / 16,
                _ => return Err("aqui só se pode deslocar 0, 16, 32 ou 48".into()),
            },
            Some(_) => return shape(),
        };
        Ok(base | wide(d) << 31 | place << 21 | value << 5 | d.number)
    }

    /// `ubfm` e a família: tudo o que tira ou põe um bocado de um registo.
    fn field(&self, operation: u32, d: Register, n: Register, turns: u32, last: u32) -> u32 {
        0x1300_0000 | wide(d) * 0x8040_0000 | operation << 29 | turns << 16 | last << 10 | n.number << 5 | d.number
    }

    fn part(&self, name: &str, d: Register, n: Register, from: &Expr, count: &Expr) -> Result<u32> {
        general(&[d, n])?;
        same(&[d, n])?;
        let size = bits(d);
        let from = self.within(from, 0, i64::from(size) - 1)?;
        let count = self.within(count, 1, i64::from(size - from))?;
        let operation = match name.as_bytes()[0] {
            b's' => 0,
            b'b' => 1,
            _ => 2,
        };
        // Uns tiram de lá; os outros põem.
        let takes = matches!(name, "sbfx" | "ubfx" | "bfxil");
        let (turns, last) = if takes { (from, from + count - 1) } else { ((size - from) % size, count - 1) };
        Ok(self.field(operation, d, n, turns, last))
    }

    fn shift(&self, name: &str, d: Register, n: Register, by: &Operand) -> Result<u32> {
        general(&[d, n])?;
        same(&[d, n])?;
        let size = bits(d);
        let kind = ["lsl", "lsr", "asr", "ror"].iter().position(|kind| *kind == name).unwrap_or(0) as u32;
        match by {
            Operand::Register(m) => {
                general(&[*m])?;
                same(&[d, *m])?;
                Ok(0x1ac0_2000 | wide(d) << 31 | m.number << 16 | kind << 10 | n.number << 5 | d.number)
            }
            Operand::Number(by) => {
                let by = self.within(by, 0, i64::from(size) - 1)?;
                Ok(match kind {
                    0 => self.field(2, d, n, (size - by) % size, size - 1 - by),
                    1 => self.field(2, d, n, by, size - 1),
                    2 => self.field(0, d, n, by, size - 1),
                    _ => 0x1380_0000 | wide(d) * 0x8040_0000 | n.number << 16 | by << 10 | n.number << 5 | d.number,
                })
            }
            _ => shape(),
        }
    }

    fn access(name: &str, t: Register) -> Result<Access> {
        if t.is_stack {
            return Err("o sp não se lê nem se guarda assim; copia-o primeiro com mov x0, sp".into());
        }
        let load = u32::from(name.starts_with("ld"));
        let rest = name.trim_start_matches("ld").trim_start_matches("st").trim_start_matches(['u', 'r']);
        let (size, operation) = match (rest, t.class) {
            ("", Class::X) => (3, load),
            ("", Class::W) => (2, load),
            ("", Class::D) => return Ok(Access { size: 3, vector: 1, operation: load }),
            ("", Class::S) => return Ok(Access { size: 2, vector: 1, operation: load }),
            ("b", Class::W) => (0, load),
            ("h", Class::W) => (1, load),
            ("sb", Class::W) => (0, 3),
            ("sb", Class::X) => (0, 2),
            ("sh", Class::W) => (1, 3),
            ("sh", Class::X) => (1, 2),
            ("sw", Class::X) => (2, 2),
            ("b" | "h", _) => return Err(alloc::format!("{name} usa um registo w")),
            _ => return shape(),
        };
        Ok(Access { size, vector: 0, operation })
    }

    fn transfer(&self, name: &str, t: Register, place: &Operand, after: Option<&Expr>) -> Result<u32> {
        let Access { size, vector, operation } = Self::access(name, t)?;
        let kind = size << 30 | vector << 26 | operation << 22 | t.number;
        let (base, index, moves) = match place {
            Operand::Memory { base, index, moves } => (*base, index, *moves),
            Operand::Number(place) if after.is_none() && size >= 2 && name.starts_with("ldr") => {
                let opcode = if name == "ldrsw" { 0x9800_0000 } else { [0x1800_0000, 0x1c00_0000][vector as usize] | (size - 2) << 30 };
                return Ok(opcode | self.distance(place, 4, 19)? << 5 | t.number);
            }
            _ => return shape(),
        };
        let kind = kind | base.number << 5;
        let small = |expr: &Expr| Ok::<u32, String>((self.within(expr, -256, 255)? & 0x1ff) << 12);
        if (moves || after.is_some()) && !t.is_zero() && t.is_general() && t.number == base.number && !base.is_stack {
            return Err("o endereço muda, por isso não pode estar no registo que se lê ou guarda".into());
        }
        let is_exact = name.starts_with("ldur") || name.starts_with("stur");
        match (index, after, moves) {
            _ if is_exact && (after.is_some() || moves) => shape(),
            (Index::None, Some(after), false) => Ok(0x3800_0400 | kind | small(after)?),
            (Index::Number(index), None, true) => Ok(0x3800_0c00 | kind | small(index)?),
            (Index::None, None, false) => Ok(if is_exact { 0x3800_0000 } else { 0x3900_0000 } | kind),
            (Index::Number(index), None, false) => {
                let number = self.number(index)?;
                let (unit, most) = (1 << size, 0xfff << size);
                if !is_exact && number % unit == 0 && (0..=most).contains(&number) {
                    return Ok(0x3900_0000 | kind | ((number >> size) as u32) << 10);
                }
                if (-256..=255).contains(&number) {
                    return Ok(0x3800_0000 | kind | (number as u32 & 0x1ff) << 12);
                }
                Err(if number % unit != 0 { alloc::format!("{number} tem de ser múltiplo de {unit}") } else { alloc::format!("{number} é longe demais; soma-o primeiro ao registo") })
            }
            (Index::Low(low), None, false) if !is_exact => {
                let low = (self.value)(low)?.number & 0xfff;
                if low & ((1 << size) - 1) != 0 {
                    return Err("esse sítio não está alinhado; põe .balign 8 antes dele".into());
                }
                Ok(0x3900_0000 | kind | ((low >> size) as u32) << 10)
            }
            (Index::Register(m, shift), None, false) if !is_exact => {
                if m.is_stack || !m.is_general() {
                    return shape();
                }
                let option = match (shift.as_ref().map_or("lsl", |shift| shift.kind), m.class) {
                    ("lsl", Class::X) => 3,
                    ("sxtx", Class::X) => 7,
                    ("uxtw", Class::W) => 2,
                    ("sxtw", Class::W) => 6,
                    ("lsl" | "uxtw" | "sxtw" | "sxtx", _) => return Err("com um registo w é preciso dizer uxtw ou sxtw, como [x1, w2, uxtw]".into()),
                    _ => return shape(),
                };
                let amount = shift.as_ref().and_then(|shift| shift.amount.as_ref()).map(|amount| self.number(amount)).transpose()?;
                if shift.as_ref().is_some_and(|shift| shift.kind == "lsl") && amount.is_none() {
                    return shape();
                }
                let scaled = match amount {
                    None => 0,
                    Some(amount) if amount == i64::from(size) => 1,
                    Some(0) => 0,
                    Some(_) => return Err(alloc::format!("aqui só se pode deslocar 0 ou {size}, que é o tamanho do que se lê")),
                };
                Ok(0x3820_0800 | kind | m.number << 16 | option << 13 | scaled << 12)
            }
            _ => shape(),
        }
    }

    fn pair(&self, name: &str, a: Register, b: Register, place: &Operand, after: Option<&Expr>) -> Result<u32> {
        let Operand::Memory { base, index, moves } = place else { return shape() };
        if a.is_stack || b.is_stack {
            return Err("o sp não se guarda assim; copia-o primeiro com mov x9, sp".into());
        }
        if a.class != b.class {
            return Err("os dois registos têm de ser do mesmo tamanho".into());
        }
        let load = u32::from(name != "stp");
        let (kind, size) = match (name, a.class) {
            ("ldpsw", Class::X) => (1 << 30, 2),
            ("ldpsw", _) => return shape(),
            (_, Class::X) => (2 << 30, 3),
            (_, Class::W) => (0, 2),
            (_, Class::D) => (1 << 30 | 1 << 26, 3),
            (_, Class::S) => (1 << 26, 2),
        };
        if load == 1 && a.number == b.number {
            return Err("os dois registos têm de ser diferentes".into());
        }
        let (mode, away) = match (index, after, moves) {
            (Index::None, None, false) => (2, None),
            (Index::Number(index), None, false) => (2, Some(index)),
            (Index::Number(index), None, true) => (3, Some(index)),
            (Index::None, Some(after), false) => (1, Some(after)),
            _ => return shape(),
        };
        let clash = |t: Register| t.is_general() && t.number == base.number && !t.is_zero();
        if mode != 2 && !base.is_stack && (clash(a) || clash(b)) {
            return Err("o endereço muda, por isso não pode estar num dos registos".into());
        }
        let away = away.map_or(Ok(0), |away| self.number(away))?;
        let unit = 1i64 << size;
        if away % unit != 0 || !(-64..64).contains(&(away / unit)) {
            return Err(alloc::format!("{away} não serve: tem de ser múltiplo de {unit}, de {} a {}", -64 * unit, 63 * unit));
        }
        Ok(0x2800_0000 | kind | mode << 23 | load << 22 | ((away / unit) as u32 & 0x7f) << 15 | b.number << 10 | base.number << 5 | a.number)
    }

    /// Ler e guardar sem que outro CPU se meta no meio.
    fn exclusive(&self, name: &str, operands: &[Operand]) -> Result<u32> {
        let (stem, size) = match name.strip_suffix('b') {
            Some(stem) => (stem, Some(0)),
            None => name.strip_suffix('h').map_or((name, None), |stem| (stem, Some(1))),
        };
        let (status, t, place) = match operands {
            [Operand::Register(status), Operand::Register(t), place] if stem.starts_with("st") && stem.ends_with("xr") => (Some(*status), *t, place),
            [Operand::Register(t), place] if !(stem.starts_with("st") && stem.ends_with("xr")) => (None, *t, place),
            _ => return shape(),
        };
        let Operand::Memory { base, index: Index::None | Index::Number(Expr::Number(0)), moves: false } = place else { return shape() };
        let size = match (size, t.class) {
            (None, Class::X) => 3,
            (None, Class::W) => 2,
            (Some(size), Class::W) => size,
            _ => return shape(),
        };
        is(t, t.class)?;
        let mut third = 31;
        if let Some(status) = status {
            is(status, Class::W)?;
            if status.number == t.number || status.number == base.number && !base.is_stack {
                return Err("o primeiro registo tem de ser diferente dos outros".into());
            }
            third = status.number;
        }
        let base_code = match stem {
            "ldxr" => 0x0840_7c00,
            "ldaxr" => 0x0840_fc00,
            "stxr" => 0x0800_7c00,
            "stlxr" => 0x0800_fc00,
            "ldar" => 0x08c0_fc00,
            _ => 0x0880_fc00,
        };
        Ok(base_code | size << 30 | third << 16 | base.number << 5 | t.number)
    }

    fn floats(&self, name: &str, operands: &[Operand]) -> Result<Option<u32>> {
        use Operand::{Float, Number, Register as R};
        let kind = |register: Register| double(register) << 22;
        let code = match (name, operands) {
            ("fadd" | "fsub" | "fmul" | "fdiv" | "fmax" | "fmin" | "fmaxnm" | "fminnm" | "fnmul", [R(d), R(n), R(m)]) => {
                floating(&[*d, *n, *m])?;
                let operation = ["fmul", "fdiv", "fadd", "fsub", "fmax", "fmin", "fmaxnm", "fminnm", "fnmul"].iter().position(|other| *other == name).unwrap_or(0) as u32;
                0x1e20_0800 | kind(*d) | m.number << 16 | operation << 12 | n.number << 5 | d.number
            }
            ("fabs" | "fneg" | "fsqrt" | "frintn" | "frintp" | "frintm" | "frintz" | "frinta" | "frintx" | "frinti", [R(d), R(n)]) => {
                floating(&[*d, *n])?;
                let operation = match name {
                    "fabs" => 1,
                    "fneg" => 2,
                    "fsqrt" => 3,
                    "frintn" => 8,
                    "frintp" => 9,
                    "frintm" => 10,
                    "frintz" => 11,
                    "frinta" => 12,
                    "frintx" => 14,
                    _ => 15,
                };
                0x1e20_4000 | kind(*d) | operation << 15 | n.number << 5 | d.number
            }
            ("fcvt", [R(d), R(n)]) if !d.is_general() && !n.is_general() && d.class != n.class => {
                0x1e22_4000 | kind(*n) | double(*d) << 15 | n.number << 5 | d.number
            }
            ("fmadd" | "fmsub" | "fnmadd" | "fnmsub", [R(d), R(n), R(m), R(a)]) => {
                floating(&[*d, *n, *m, *a])?;
                let base = if name.starts_with("fn") { 0x1f20_0000 } else { 0x1f00_0000 };
                base | u32::from(name.ends_with("sub")) << 15 | kind(*d) | m.number << 16 | a.number << 10 | n.number << 5 | d.number
            }
            ("fcmp" | "fcmpe", [R(n), m]) => {
                floating(&[*n])?;
                let strict = u32::from(name == "fcmpe") << 4;
                match m {
                    R(m) => {
                        floating(&[*n, *m])?;
                        0x1e20_2000 | kind(*n) | m.number << 16 | n.number << 5 | strict
                    }
                    Float(zero) if zero.to_bits() == 0 => 0x1e20_2008 | kind(*n) | n.number << 5 | strict,
                    Float(_) | Number(_) => return Err("só se compara diretamente com #0.0".into()),
                    _ => return shape(),
                }
            }
            ("fcsel", [R(d), R(n), R(m), c]) => {
                floating(&[*d, *n, *m])?;
                0x1e20_0c00 | kind(*d) | m.number << 16 | self.condition(c)? << 12 | n.number << 5 | d.number
            }
            ("fccmp", [R(n), R(m), Number(flags), c]) => {
                floating(&[*n, *m])?;
                0x1e20_0400 | kind(*n) | m.number << 16 | self.condition(c)? << 12 | n.number << 5 | self.within(flags, 0, 15)?
            }
            ("fmov", [R(d), R(n)]) => match (d.class, n.class) {
                _ if d.is_stack || n.is_stack => return shape(),
                (Class::X, Class::D) => 0x9e66_0000 | n.number << 5 | d.number,
                (Class::D, Class::X) => 0x9e67_0000 | n.number << 5 | d.number,
                (Class::W, Class::S) => 0x1e26_0000 | n.number << 5 | d.number,
                (Class::S, Class::W) => 0x1e27_0000 | n.number << 5 | d.number,
                _ => {
                    floating(&[*d, *n])?;
                    0x1e20_4000 | kind(*d) | n.number << 5 | d.number
                }
            },
            ("fmov", [R(d), value @ (Float(_) | Number(_))]) => {
                floating(&[*d])?;
                let value = match value {
                    Float(value) => *value,
                    Number(value) => self.number(value)? as f64,
                    _ => return shape(),
                };
                if value.to_bits() == 0 {
                    // Um zero vem do registo que é sempre zero.
                    return Ok(Some((if d.class == Class::D { 0x9e67_0000 } else { 0x1e27_0000 }) | 31 << 5 | d.number));
                }
                let small = small_float(value).ok_or_else(|| alloc::format!("{value} não cabe no fmov; guarda-o com .double e lê-o com ldr d0, nome"))?;
                0x1e20_1000 | kind(*d) | small << 13 | d.number
            }
            ("scvtf" | "ucvtf", [R(d), R(n)]) if !d.is_general() && n.is_general() && !n.is_stack => {
                0x1e22_0000 | u32::from(name == "ucvtf") << 16 | wide(*n) << 31 | kind(*d) | n.number << 5 | d.number
            }
            (_, [R(d), R(n)]) if name.starts_with("fcvt") && d.is_general() && !d.is_stack && !n.is_general() => {
                let round = match name.as_bytes().get(4) {
                    Some(b'n') => 0x20,
                    Some(b'p') => 0x28,
                    Some(b'm') => 0x30,
                    Some(b'z') => 0x38,
                    Some(b'a') => 0x24,
                    _ => return Ok(None),
                };
                0x1e00_0000 | (round | u32::from(name.ends_with('u'))) << 16 | wide(*d) << 31 | kind(*n) | n.number << 5 | d.number
            }
            _ => return Ok(None),
        };
        Ok(Some(code))
    }

    /// As que não levam nada, ou só um número.
    fn system(&self, name: &str, operands: &[Operand]) -> Result<Option<u32>> {
        use Operand::{Number, Register as R};
        let code = match (name, operands) {
            ("nop", []) => 0xd503_201f,
            ("yield", []) => 0xd503_203f,
            ("wfe", []) => 0xd503_205f,
            ("wfi", []) => 0xd503_207f,
            ("sev", []) => 0xd503_209f,
            ("clrex", []) => 0xd503_3f5f,
            ("isb", []) => 0xd503_3fdf,
            ("eret", []) => 0xd69f_03e0,
            ("ret", []) => 0xd65f_03c0,
            ("ret" | "br" | "blr", [R(n)]) => {
                is(*n, Class::X)?;
                n.number << 5
                    | match name {
                        "ret" => 0xd65f_0000,
                        "br" => 0xd61f_0000,
                        _ => 0xd63f_0000,
                    }
            }
            ("svc" | "hvc" | "brk" | "hlt", [Number(number)]) => {
                let base = match name {
                    "svc" => 0xd400_0001,
                    "hvc" => 0xd400_0002,
                    "brk" => 0xd420_0000,
                    _ => 0xd440_0000,
                };
                base | self.within(number, 0, 0xffff)? << 5
            }
            ("dmb" | "dsb", [Number(Expr::Name(kind))]) => {
                const KINDS: [(&str, u32); 12] =
                    [("sy", 15), ("st", 14), ("ld", 13), ("ish", 11), ("ishst", 10), ("ishld", 9), ("nsh", 7), ("nshst", 6), ("nshld", 5), ("osh", 3), ("oshst", 2), ("oshld", 1)];
                let (_, kind) = KINDS.iter().find(|(other, _)| other.eq_ignore_ascii_case(kind)).ok_or("aqui vai ish, ishst, ishld ou sy")?;
                (if name == "dmb" { 0xd503_30bf } else { 0xd503_309f }) | kind << 8
            }
            ("mrs", [R(t), Number(Expr::Name(register))]) | ("msr", [Number(Expr::Name(register)), R(t)]) => {
                is(*t, Class::X)?;
                let found = SYSTEM.iter().find(|(other, _)| other.eq_ignore_ascii_case(register));
                let (_, number) = found.ok_or_else(|| alloc::format!("um programa não pode mexer em {register}"))?;
                (if name == "mrs" { 0xd530_0000 } else { 0xd510_0000 }) | (number & 0x7fff) << 5 | t.number
            }
            _ => return Ok(None),
        };
        Ok(Some(code))
    }

    pub fn encode(&self, name: &str, operands: &[Operand]) -> Result<u32> {
        let result = self.instruction(name, operands);
        result.map_err(|reason| {
            if reason != SHAPE {
                return reason;
            }
            // Um nome que não existe, como x31, explica melhor o que está mal.
            let names = operands.iter().filter_map(|operand| if let Operand::Number(expr @ Expr::Name(_)) = operand { Some(expr) } else { None });
            if let (Some(reason), true) = (names.filter_map(|expr| (self.value)(expr).err()).next(), INSTRUCTIONS.iter().any(|(other, _)| *other == name)) {
                return reason;
            }
            match INSTRUCTIONS.iter().find(|(other, _)| *other == name) {
                Some((_, "")) => alloc::format!("{name} escreve-se sozinho"),
                Some((_, example)) => alloc::format!("não percebo o que está a seguir a {name}; escreve-se assim: {name} {example}"),
                None if name.starts_with("b.") => alloc::format!("a seguir a {name} vai só o sítio para onde saltar"),
                None => unknown(name),
            }
        })
    }

    fn instruction(&self, name: &str, operands: &[Operand]) -> Result<u32> {
        use Operand::{Number, Register as R, Shift as By};
        // Um deslocamento no fim é do registo que está antes dele.
        let (operands, shift) = match operands {
            [before @ .., By(shift)] => (before, Some(shift)),
            _ => (operands, None),
        };
        if shift.is_some() && !matches!(name, "add" | "adds" | "sub" | "subs" | "cmp" | "cmn" | "neg" | "negs" | "and" | "ands" | "orr" | "orn" | "eor" | "eon" | "bic" | "bics" | "tst" | "mvn" | "movz" | "movk" | "movn") {
            return shape();
        }
        let zero = |like: &Register| Register { class: like.class, number: 31, is_stack: false };
        if let Some(kind) = name.strip_prefix("b.").or(name.strip_prefix('b').filter(|kind| kind.len() == 2)).and_then(condition) {
            let [Number(place)] = operands else { return shape() };
            return Ok(0x5400_0000 | self.distance(place, 4, 19)? << 5 | kind);
        }
        Ok(match (name, operands) {
            ("add" | "adds" | "sub" | "subs", [R(d), R(n), last]) => self.arithmetic(name.starts_with("sub").into(), name.ends_with('s').into(), *d, *n, last, shift)?,
            ("cmp" | "cmn", [R(n), last]) => self.arithmetic((name == "cmp").into(), 1, zero(n), *n, last, shift)?,
            ("neg" | "negs", [R(d), last @ R(_)]) => {
                general(&[*d])?;
                same(&[*d])?;
                self.arithmetic(1, (name == "negs").into(), *d, zero(d), last, shift)?
            }
            ("and" | "orr" | "eor" | "ands" | "bic" | "orn" | "eon" | "bics", [R(d), R(n), last]) => {
                let (operation, invert) = match name {
                    "and" => (0, false),
                    "bic" => (0, true),
                    "orr" => (1, false),
                    "orn" => (1, true),
                    "eor" => (2, false),
                    "eon" => (2, true),
                    "ands" => (3, false),
                    _ => (3, true),
                };
                self.logic(operation, invert, *d, *n, last, shift)?
            }
            ("tst", [R(n), last]) => self.logic(3, false, zero(n), *n, last, shift)?,
            ("mvn", [R(d), last @ R(_)]) => self.logic(1, true, *d, zero(d), last, shift)?,
            ("mov", [R(d), from]) => self.mov(*d, from)?,
            ("movn" | "movz" | "movk", [R(d), Number(value)]) => {
                general(&[*d])?;
                let base = match name {
                    "movn" => 0x1280_0000,
                    "movz" => 0x5280_0000,
                    _ => 0x7280_0000,
                };
                self.move_wide(base, *d, value, shift)?
            }
            ("lsl" | "lsr" | "asr" | "ror", [R(d), R(n), by]) => self.shift(name, *d, *n, by)?,
            ("ubfx" | "sbfx" | "ubfiz" | "sbfiz" | "bfi" | "bfxil", [R(d), R(n), Number(from), Number(count)]) => self.part(name, *d, *n, from, count)?,
            ("extr", [R(d), R(n), R(m), Number(from)]) => {
                general(&[*d, *n, *m])?;
                same(&[*d, *n, *m])?;
                0x1380_0000 | wide(*d) * 0x8040_0000 | m.number << 16 | self.within(from, 0, i64::from(bits(*d)) - 1)? << 10 | n.number << 5 | d.number
            }
            ("sxtb" | "sxth" | "sxtw" | "uxtb" | "uxth", [R(d), R(n)]) => {
                general(&[*d])?;
                is(*d, d.class)?;
                if d.class != n.class || name.starts_with('u') {
                    is(*n, Class::W)?;
                }
                same(&[*n])?;
                if d.class == Class::W && name == "sxtw" {
                    return Err("sxtw passa de w para x".into());
                }
                // Escrever num w já põe a zeros a parte de cima do x.
                let d = if name.starts_with('u') { &Register { class: Class::W, ..*d } } else { d };
                let last = match name.as_bytes()[3] {
                    b'b' => 7,
                    b'h' => 15,
                    _ => 31,
                };
                self.field(if name.starts_with('u') { 2 } else { 0 }, *d, *n, 0, last)
            }
            ("mul" | "mneg", [R(d), R(n), R(m)]) => {
                general(&[*d, *n, *m])?;
                same(&[*d, *n, *m])?;
                0x1b00_7c00 | wide(*d) << 31 | u32::from(name == "mneg") << 15 | m.number << 16 | n.number << 5 | d.number
            }
            ("madd" | "msub", [R(d), R(n), R(m), R(a)]) => {
                general(&[*d, *n, *m, *a])?;
                same(&[*d, *n, *m, *a])?;
                0x1b00_0000 | wide(*d) << 31 | u32::from(name == "msub") << 15 | m.number << 16 | a.number << 10 | n.number << 5 | d.number
            }
            ("smull" | "umull" | "smnegl" | "umnegl", [R(d), R(n), R(m)]) => {
                is(*d, Class::X)?;
                is(*n, Class::W)?;
                is(*m, Class::W)?;
                (if name.starts_with('s') { 0x9b20_7c00 } else { 0x9ba0_7c00 }) | u32::from(name.ends_with("negl")) << 15 | m.number << 16 | n.number << 5 | d.number
            }
            ("smaddl" | "umaddl" | "smsubl" | "umsubl", [R(d), R(n), R(m), R(a)]) => {
                is(*d, Class::X)?;
                is(*n, Class::W)?;
                is(*m, Class::W)?;
                is(*a, Class::X)?;
                (if name.starts_with('s') { 0x9b20_0000 } else { 0x9ba0_0000 }) | u32::from(name.ends_with("subl")) << 15 | m.number << 16 | a.number << 10 | n.number << 5 | d.number
            }
            ("smulh" | "umulh", [R(d), R(n), R(m)]) => {
                [d, n, m].into_iter().try_for_each(|register| is(*register, Class::X))?;
                (if name == "smulh" { 0x9b40_7c00 } else { 0x9bc0_7c00 }) | m.number << 16 | n.number << 5 | d.number
            }
            ("udiv" | "sdiv" | "adc" | "adcs" | "sbc" | "sbcs", [R(d), R(n), R(m)]) => {
                general(&[*d, *n, *m])?;
                same(&[*d, *n, *m])?;
                let base = match name {
                    "udiv" => 0x1ac0_0800,
                    "sdiv" => 0x1ac0_0c00,
                    "adc" => 0x1a00_0000,
                    "adcs" => 0x3a00_0000,
                    "sbc" => 0x5a00_0000,
                    _ => 0x7a00_0000,
                };
                base | wide(*d) << 31 | m.number << 16 | n.number << 5 | d.number
            }
            ("ngc", [R(d), R(m)]) => {
                general(&[*d, *m])?;
                same(&[*d, *m])?;
                0x5a00_03e0 | wide(*d) << 31 | m.number << 16 | d.number
            }
            ("rbit" | "rev16" | "rev" | "rev32" | "clz" | "cls", [R(d), R(n)]) => {
                general(&[*d, *n])?;
                same(&[*d, *n])?;
                let operation = match name {
                    "rbit" => 0,
                    "rev16" => 1,
                    "rev" => 2 + wide(*d),
                    "rev32" if d.class == Class::W => return Err("rev32 é só para os x; num w usa rev".into()),
                    "rev32" => 2,
                    "clz" => 4,
                    _ => 5,
                };
                0x5ac0_0000 | wide(*d) << 31 | operation << 10 | n.number << 5 | d.number
            }
            ("csel" | "csinc" | "csinv" | "csneg", [R(d), R(n), R(m), c]) => {
                general(&[*d, *n, *m])?;
                same(&[*d, *n, *m])?;
                self.select(name, *d, *n, *m, self.condition(c)?)
            }
            ("cset" | "csetm", [R(d), c]) => {
                general(&[*d])?;
                same(&[*d])?;
                self.select(if name == "cset" { "csinc" } else { "csinv" }, *d, zero(d), zero(d), self.opposite(c)?)
            }
            ("cinc" | "cinv" | "cneg", [R(d), R(n), c]) => {
                general(&[*d, *n])?;
                same(&[*d, *n])?;
                let real = match name {
                    "cinc" => "csinc",
                    "cinv" => "csinv",
                    _ => "csneg",
                };
                self.select(real, *d, *n, *n, self.opposite(c)?)
            }
            ("ccmp" | "ccmn", [R(n), last, Number(flags), c]) => {
                general(&[*n])?;
                same(&[*n])?;
                let last = match last {
                    R(m) => {
                        general(&[*m])?;
                        same(&[*n, *m])?;
                        m.number << 16
                    }
                    Number(number) => self.within(number, 0, 31)? << 16 | 0x800,
                    _ => return shape(),
                };
                (if name == "ccmp" { 0x7a40_0000 } else { 0x3a40_0000 }) | wide(*n) << 31 | last | self.condition(c)? << 12 | n.number << 5 | self.within(flags, 0, 15)?
            }
            ("b" | "bl", [Number(place)]) => (if name == "b" { 0x1400_0000 } else { 0x9400_0000 }) | self.distance(place, 4, 26)?,
            ("cbz" | "cbnz", [R(t), Number(place)]) => {
                general(&[*t])?;
                same(&[*t])?;
                (if name == "cbz" { 0x3400_0000 } else { 0x3500_0000 }) | wide(*t) << 31 | self.distance(place, 4, 19)? << 5 | t.number
            }
            ("tbz" | "tbnz", [R(t), Number(bit), Number(place)]) => {
                general(&[*t])?;
                same(&[*t])?;
                let bit = self.within(bit, 0, i64::from(bits(*t)) - 1)?;
                (if name == "tbz" { 0x3600_0000 } else { 0x3700_0000 }) | (bit >> 5) << 31 | (bit & 31) << 19 | self.distance(place, 4, 14)? << 5 | t.number
            }
            ("adr", [R(d), Number(place)]) => {
                is(*d, Class::X)?;
                let away = self.distance(place, 1, 21)?;
                0x1000_0000 | (away & 3) << 29 | (away >> 2) << 5 | d.number
            }
            ("adrp", [R(d), Number(place)]) => {
                is(*d, Class::X)?;
                let value = (self.value)(place)?;
                let away = if value.is_address { (value.number & !0xfff) - (self.here & !0xfff) } else { value.number };
                if away & 0xfff != 0 || !(-(1i64 << 32)..1 << 32).contains(&away) {
                    return Err("esse sítio fica longe demais".into());
                }
                let away = (away >> 12) as u32 & 0x1f_ffff;
                0x9000_0000 | (away & 3) << 29 | (away >> 2) << 5 | d.number
            }
            ("ldp" | "stp" | "ldpsw", [R(a), R(b), place]) => self.pair(name, *a, *b, place, None)?,
            ("ldp" | "stp" | "ldpsw", [R(a), R(b), place, Number(after)]) => self.pair(name, *a, *b, place, Some(after))?,
            ("ldr" | "ldrb" | "ldrh" | "ldrsb" | "ldrsh" | "ldrsw" | "str" | "strb" | "strh" | "ldur" | "ldurb" | "ldurh" | "ldursb" | "ldursh" | "ldursw" | "stur" | "sturb" | "sturh", [R(t), place, after @ ..]) => match after {
                [] => self.transfer(name, *t, place, None)?,
                [Number(after)] => self.transfer(name, *t, place, Some(after))?,
                _ => return shape(),
            },
            ("ldxr" | "ldxrb" | "ldxrh" | "ldaxr" | "ldaxrb" | "ldaxrh" | "ldar" | "ldarb" | "ldarh" | "stxr" | "stxrb" | "stxrh" | "stlxr" | "stlxrb" | "stlxrh" | "stlr" | "stlrb" | "stlrh", _) => self.exclusive(name, operands)?,
            _ => match self.floats(name, operands)?.map_or_else(|| self.system(name, operands), |code| Ok(Some(code)))? {
                Some(code) => code,
                None => return shape(),
            },
        })
    }

    fn select(&self, name: &str, d: Register, n: Register, m: Register, condition: u32) -> u32 {
        let (invert, increment) = match name {
            "csel" => (0, 0),
            "csinc" => (0, 1),
            "csinv" => (1, 0),
            _ => (1, 1),
        };
        0x1a80_0000 | wide(d) << 31 | invert << 30 | m.number << 16 | condition << 12 | increment << 10 | n.number << 5 | d.number
    }
}
