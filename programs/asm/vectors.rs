//! As instruções que fazem a mesma conta a vários números ao mesmo tempo, com os registos
//! `v0` a `v31`: `add v0.4s, v1.4s, v2.4s` são quatro somas.

use alloc::string::String;

use super::encode::{shape, small_float, Encoder, Result};
use super::syntax::{Class, Expr, Index, Lane, Operand, Register, Shift, Vector};

const BYTES: u8 = 1;
const HALVES: u8 = 2;
const WORDS: u8 = 4;
const DOUBLES: u8 = 8;
const SMALL: u8 = BYTES | HALVES | WORDS;
const ALL: u8 = SMALL | DOUBLES;
const MIDDLE: u8 = HALVES | WORDS;

/// O nome, o bit U, o número da operação, e que tamanhos aceita.
type Row = (&'static str, u32, u32, u8);

/// Contas com inteiros, número a número.
const WHOLE: &[Row] = &[
    ("shadd", 0, 0, SMALL), ("uhadd", 1, 0, SMALL), ("sqadd", 0, 1, ALL), ("uqadd", 1, 1, ALL), ("srhadd", 0, 2, SMALL), ("urhadd", 1, 2, SMALL),
    ("shsub", 0, 4, SMALL), ("uhsub", 1, 4, SMALL), ("sqsub", 0, 5, ALL), ("uqsub", 1, 5, ALL), ("cmgt", 0, 6, ALL), ("cmhi", 1, 6, ALL),
    ("cmge", 0, 7, ALL), ("cmhs", 1, 7, ALL), ("sshl", 0, 8, ALL), ("ushl", 1, 8, ALL), ("sqshl", 0, 9, ALL), ("uqshl", 1, 9, ALL),
    ("srshl", 0, 10, ALL), ("urshl", 1, 10, ALL), ("sqrshl", 0, 11, ALL), ("uqrshl", 1, 11, ALL), ("smax", 0, 12, SMALL), ("umax", 1, 12, SMALL), ("smin", 0, 13, SMALL), ("umin", 1, 13, SMALL),
    ("sabd", 0, 14, SMALL), ("uabd", 1, 14, SMALL), ("saba", 0, 15, SMALL), ("uaba", 1, 15, SMALL), ("add", 0, 16, ALL), ("sub", 1, 16, ALL),
    ("cmtst", 0, 17, ALL), ("cmeq", 1, 17, ALL), ("mla", 0, 18, SMALL), ("mls", 1, 18, SMALL), ("mul", 0, 19, SMALL), ("pmul", 1, 19, BYTES),
    ("smaxp", 0, 20, SMALL), ("umaxp", 1, 20, SMALL), ("sminp", 0, 21, SMALL), ("uminp", 1, 21, SMALL), ("sqdmulh", 0, 22, MIDDLE), ("sqrdmulh", 1, 22, MIDDLE),
    ("addp", 0, 23, ALL),
];

/// Contas com vírgula. O segundo número traz também o bit que as separa em duas metades.
const FRACTIONS: &[(&str, u32, u32, u32)] = &[
    ("fmaxnm", 0, 0, 24), ("fmla", 0, 0, 25), ("fadd", 0, 0, 26), ("fmulx", 0, 0, 27), ("fcmeq", 0, 0, 28), ("fmax", 0, 0, 30), ("frecps", 0, 0, 31),
    ("fminnm", 0, 1, 24), ("fmls", 0, 1, 25), ("fsub", 0, 1, 26), ("fmin", 0, 1, 30), ("frsqrts", 0, 1, 31), ("fmaxnmp", 1, 0, 24), ("faddp", 1, 0, 26),
    ("fmul", 1, 0, 27), ("fcmge", 1, 0, 28), ("facge", 1, 0, 29), ("fmaxp", 1, 0, 30), ("fdiv", 1, 0, 31), ("fminnmp", 1, 1, 24), ("fabd", 1, 1, 26),
    ("fcmgt", 1, 1, 28), ("facgt", 1, 1, 29), ("fminp", 1, 1, 30),
];

/// Bits com bits: o tamanho dos números não interessa, e é ele que diz qual é a operação.
const LOGIC: &[(&str, u32, u32)] = &[("and", 0, 0), ("bic", 0, 1), ("orr", 0, 2), ("orn", 0, 3), ("eor", 1, 0), ("bsl", 1, 1), ("bit", 1, 2), ("bif", 1, 3)];

/// As que levam um registo só.
const SINGLE: &[Row] = &[
    ("rev64", 0, 0, SMALL), ("rev16", 0, 1, BYTES), ("rev32", 1, 0, BYTES | HALVES), ("cls", 0, 4, SMALL), ("clz", 1, 4, SMALL), ("cnt", 0, 5, BYTES),
    ("sqabs", 0, 7, ALL), ("sqneg", 1, 7, ALL), ("abs", 0, 11, ALL), ("neg", 1, 11, ALL),
];

/// As mesmas, com vírgula: U, a metade, a operação.
const SINGLE_FRACTIONS: &[(&str, u32, u32, u32)] = &[
    ("frintn", 0, 0, 24), ("frinta", 1, 0, 24), ("frintp", 0, 1, 24), ("frintm", 0, 0, 25), ("frintx", 1, 0, 25), ("frintz", 0, 1, 25), ("frinti", 1, 1, 25),
    ("fcvtns", 0, 0, 26), ("fcvtnu", 1, 0, 26), ("fcvtps", 0, 1, 26), ("fcvtpu", 1, 1, 26), ("fcvtms", 0, 0, 27), ("fcvtmu", 1, 0, 27), ("fcvtzs", 0, 1, 27),
    ("fcvtzu", 1, 1, 27), ("fcvtas", 0, 0, 28), ("fcvtau", 1, 0, 28), ("scvtf", 0, 0, 29), ("ucvtf", 1, 0, 29), ("fabs", 0, 1, 15), ("fneg", 1, 1, 15),
    ("frecpe", 0, 1, 29), ("frsqrte", 1, 1, 29), ("fsqrt", 1, 1, 31),
];

/// Comparar cada número com zero: U, a operação com inteiros, U, e a operação com vírgula.
const ZERO: &[(&str, u32, u32)] = &[("cmgt", 0, 8), ("cmge", 1, 8), ("cmeq", 0, 9), ("cmle", 1, 9), ("cmlt", 0, 10)];
const FRACTION_ZERO: &[(&str, u32, u32)] = &[("fcmgt", 0, 12), ("fcmge", 1, 12), ("fcmeq", 0, 13), ("fcmle", 1, 13), ("fcmlt", 0, 14)];

/// De um registo inteiro faz-se um número só.
const ACROSS: &[(&str, u32, u32)] =
    &[("saddlv", 0, 3), ("smaxv", 0, 10), ("sminv", 0, 26), ("addv", 0, 27), ("uaddlv", 1, 3), ("umaxv", 1, 10), ("uminv", 1, 26)];

/// Empurrar os bits: para a direita, para a esquerda, a encolher e a esticar.
const RIGHT: &[(&str, u32, u32)] = &[
    ("sshr", 0, 0), ("ssra", 0, 2), ("srshr", 0, 4), ("srsra", 0, 6), ("ushr", 1, 0), ("usra", 1, 2), ("urshr", 1, 4), ("ursra", 1, 6), ("sri", 1, 8),
];
const LEFT: &[(&str, u32, u32)] = &[("shl", 0, 10), ("sli", 1, 10), ("sqshl", 0, 14), ("uqshl", 1, 14), ("sqshlu", 1, 12)];
const NARROW: &[(&str, u32, u32)] = &[
    ("shrn", 0, 16), ("rshrn", 0, 17), ("sqshrn", 0, 18), ("sqrshrn", 0, 19), ("sqshrun", 1, 16), ("sqrshrun", 1, 17), ("uqshrn", 1, 18), ("uqrshrn", 1, 19),
];

/// Encolher para metade do tamanho.
const HALVE: &[(&str, u32, u32)] = &[("xtn", 0, 18), ("sqxtn", 0, 20), ("sqxtun", 1, 18), ("uqxtn", 1, 20)];

/// Que registos têm números do dobro do tamanho: o que se escreve, também o primeiro que
/// se lê, ou os dois que se leem.
#[derive(Clone, Copy, PartialEq)]
enum Wide {
    Result,
    First,
    Sources,
}

const LONG: &[(&str, u32, u32, u8, Wide)] = &[
    ("saddl", 0, 0, SMALL, Wide::Result), ("saddw", 0, 1, SMALL, Wide::First), ("ssubl", 0, 2, SMALL, Wide::Result), ("ssubw", 0, 3, SMALL, Wide::First),
    ("addhn", 0, 4, SMALL, Wide::Sources), ("sabal", 0, 5, SMALL, Wide::Result), ("subhn", 0, 6, SMALL, Wide::Sources), ("sabdl", 0, 7, SMALL, Wide::Result),
    ("smlal", 0, 8, SMALL, Wide::Result), ("sqdmlal", 0, 9, MIDDLE, Wide::Result), ("smlsl", 0, 10, SMALL, Wide::Result), ("sqdmlsl", 0, 11, MIDDLE, Wide::Result),
    ("smull", 0, 12, SMALL, Wide::Result), ("sqdmull", 0, 13, MIDDLE, Wide::Result), ("pmull", 0, 14, BYTES, Wide::Result),
    ("uaddl", 1, 0, SMALL, Wide::Result), ("uaddw", 1, 1, SMALL, Wide::First), ("usubl", 1, 2, SMALL, Wide::Result), ("usubw", 1, 3, SMALL, Wide::First),
    ("raddhn", 1, 4, SMALL, Wide::Sources), ("uabal", 1, 5, SMALL, Wide::Result), ("rsubhn", 1, 6, SMALL, Wide::Sources), ("uabdl", 1, 7, SMALL, Wide::Result),
    ("umlal", 1, 8, SMALL, Wide::Result), ("umlsl", 1, 10, SMALL, Wide::Result), ("umull", 1, 12, SMALL, Wide::Result),
];

/// Baralhar os números de dois registos.
const MIX: &[(&str, u32)] = &[("uzp1", 1), ("trn1", 2), ("zip1", 3), ("uzp2", 5), ("trn2", 6), ("zip2", 7)];

/// Contas em que o último número é sempre o mesmo, como `v2.s[1]`. As que esticam vão à parte.
const REPEATED: &[(&str, u32, u32)] = &[("mla", 1, 0), ("mls", 1, 4), ("mul", 0, 8), ("sqdmulh", 0, 12), ("sqrdmulh", 0, 13)];
const REPEATED_LONG: &[(&str, u32, u32)] = &[
    ("smlal", 0, 2), ("sqdmlal", 0, 3), ("smlsl", 0, 6), ("sqdmlsl", 0, 7), ("smull", 0, 10), ("sqdmull", 0, 11), ("umlal", 1, 2), ("umlsl", 1, 6), ("umull", 1, 10),
];
const REPEATED_FRACTIONS: &[(&str, u32, u32)] = &[("fmla", 0, 1), ("fmls", 0, 5), ("fmul", 0, 9), ("fmulx", 1, 9)];

fn row<'a, T>(table: &'a [T], name: &str, called: impl Fn(&T) -> &str) -> Option<&'a T> {
    table.iter().find(|row| called(row) == name)
}

fn like(vectors: &[Vector]) -> Result<()> {
    if vectors.iter().all(|vector| (vector.size, vector.is_full) == (vectors[0].size, vectors[0].is_full)) {
        return Ok(());
    }
    Err(alloc::format!("os registos têm de ser todos iguais: todos .{}, por exemplo", vectors[0].shape()))
}

/// Há uma forma, a `.1d`, que quase nada aceita.
fn takes(sizes: u8, vector: Vector) -> Result<()> {
    if sizes >> vector.size & 1 == 1 && (vector.size < 3 || vector.is_full) { Ok(()) } else { Err(alloc::format!("esta instrução não aceita .{}", vector.shape())) }
}

fn is_fraction(vector: Vector) -> Result<u32> {
    if vector.size < 2 { Err(alloc::format!("os números com vírgula são .2s, .4s ou .2d, e não .{}", vector.shape())) } else { takes(WORDS | DOUBLES, vector).map(|()| vector.size - 2) }
}

fn full(vector: Vector) -> u32 {
    u32::from(vector.is_full) << 30
}

fn two(d: u32, n: u32) -> u32 {
    n << 5 | d
}

/// `xtn2`, `smull2`: o mesmo, com a metade de cima do registo.
fn halves(name: &str) -> (&str, bool) {
    name.strip_suffix('2').map_or((name, false), |stem| (stem, true))
}

/// Com números do dobro do tamanho cabe sempre metade deles, e o outro é a metade que o nome diz.
fn doubled(small: Vector, large: Vector, is_upper: bool) -> Result<()> {
    if small.is_full != is_upper {
        return Err(alloc::format!("com .{} o nome da instrução {} em 2", small.shape(), if small.is_full { "acaba" } else { "não acaba" }));
    }
    if large.is_full && large.size == small.size + 1 { Ok(()) } else { Err(alloc::format!("os números de um lado têm de ter o dobro do tamanho dos do outro: .{} e .{}", small.shape(), small.double().shape())) }
}

const fn scalar(size: u32) -> Class {
    [Class::B, Class::H, Class::S, Class::D][size as usize]
}

impl Encoder<'_> {
    /// Uma instrução com vetores. Quem chama já viu que tem pelo menos um.
    pub fn vector(&self, name: &str, operands: &[Operand]) -> Result<u32> {
        use Operand::{Float, Lane as L, List, Memory, Number, Register as R, Shift as By, Vector as V};
        let (stem, is_upper) = halves(name);
        match operands {
            [V(d), V(n), V(m)] => self.three(name, *d, *n, *m),
            [V(d), V(n)] => self.single(name, *d, *n),
            [V(d), V(n), Number(Expr::Number(0))] if row(ZERO, name, |row| row.0).is_some() => {
                like(&[*d, *n])?;
                takes(ALL, *d)?;
                let (_, u, code) = row(ZERO, name, |row| row.0).copied().unwrap_or_default();
                Ok(0x0e20_0800 | full(*d) | u << 29 | d.size << 22 | code << 12 | two(d.number, n.number))
            }
            [V(d), V(n), Float(zero)] if zero.to_bits() == 0 => {
                let Some((_, u, code)) = row(FRACTION_ZERO, name, |row| row.0) else { return shape() };
                like(&[*d, *n])?;
                Ok(0x0ea0_0800 | full(*d) | u << 29 | is_fraction(*d)? << 22 | code << 12 | two(d.number, n.number))
            }
            [V(d), V(n), Number(by)] => self.push(name, *d, *n, by),
            [V(d), V(n), V(m), Number(from)] if name == "ext" => {
                like(&[*d, *n, *m])?;
                takes(BYTES, *d)?;
                Ok(0x2e00_0000 | full(*d) | m.number << 16 | self.within(from, 0, if d.is_full { 15 } else { 7 })? << 11 | two(d.number, n.number))
            }
            [V(d), V(n), L(m)] => match row(LONG, stem, |row| row.0) {
                Some(_) if row(REPEATED_LONG, stem, |row| row.0).is_some() => {
                    let (_, u, code) = row(REPEATED_LONG, stem, |row| row.0).copied().unwrap_or_default();
                    doubled(*n, *d, is_upper)?;
                    takes(MIDDLE, *n)?;
                    Ok(0x0f00_0000 | full(*n) | u << 29 | n.size << 22 | code << 12 | self.repeated(m, n.size)? | two(d.number, n.number))
                }
                _ => {
                    like(&[*d, *n])?;
                    if let Some((_, u, code)) = row(REPEATED, name, |row| row.0) {
                        takes(MIDDLE, *d)?;
                        return Ok(0x0f00_0000 | full(*d) | u << 29 | d.size << 22 | code << 12 | self.repeated(m, d.size)? | two(d.number, n.number));
                    }
                    let Some((_, u, code)) = row(REPEATED_FRACTIONS, name, |row| row.0) else { return shape() };
                    is_fraction(*d)?;
                    Ok(0x0f00_0000 | full(*d) | u << 29 | d.size << 22 | code << 12 | self.repeated(m, d.size)? | two(d.number, n.number))
                }
            },
            [R(d), R(n), L(m)] if d.class == n.class && matches!(d.class, Class::S | Class::D) => {
                let Some((_, u, code)) = row(REPEATED_FRACTIONS, name, |row| row.0) else { return shape() };
                let size = if d.class == Class::D { 3 } else { 2 };
                Ok(0x5f00_0000 | u << 29 | size << 22 | code << 12 | self.repeated(m, size)? | two(d.number, n.number))
            }
            [R(d), V(n)] => {
                if let ("addp", Class::D, 3) | ("faddp", Class::S | Class::D, 2 | 3) = (name, d.class, n.size) {
                    // Só há dois números, e somam-se.
                    if n.is_full != (n.size == 3) || d.class != scalar(n.size) {
                        return shape();
                    }
                    return Ok(if name == "addp" { 0x5ef1_b800 } else { 0x7e30_d800 | (n.size - 2) << 22 } | two(d.number, n.number));
                }
                if let Some(half) = ["fmaxnmv", "fmaxv", "fminnmv", "fminv"].iter().position(|other| *other == name) {
                    let code = [0x6e30_c800, 0x6e30_f800, 0x6eb0_c800, 0x6eb0_f800][half];
                    return if d.class == Class::S && n.size == 2 && n.is_full { Ok(code | two(d.number, n.number)) } else { shape() };
                }
                let Some((_, u, code)) = row(ACROSS, name, |row| row.0) else { return shape() };
                takes(SMALL, *n)?;
                if n.size == 2 && !n.is_full {
                    return Err("esta instrução não aceita .2s: usa addp".into());
                }
                if d.class != scalar(n.size + u32::from(name.ends_with("lv"))) {
                    return Err("o registo onde fica o resultado não é desse tamanho: b, h ou s, conforme os números".into());
                }
                Ok(0x0e30_0800 | full(*n) | u << 29 | n.size << 22 | code << 12 | two(d.number, n.number))
            }
            // Copiar um número só, para dentro e para fora.
            [V(d), L(n)] if name == "dup" => {
                if d.size != n.size || d.size == 3 && !d.is_full {
                    return shape();
                }
                Ok(0x0e00_0400 | full(*d) | self.lane(n)? << 16 | two(d.number, n.number))
            }
            [R(d), L(n)] if matches!(name, "dup" | "mov") && d.class == scalar(n.size) => Ok(0x5e00_0400 | self.lane(n)? << 16 | two(d.number, n.number)),
            [V(d), R(n)] if name == "dup" => {
                self.whole(*n, d.size)?;
                takes(ALL, *d)?;
                Ok(0x0e00_0c00 | full(*d) | 1 << d.size << 16 | two(d.number, n.number))
            }
            [L(d), R(n)] if matches!(name, "ins" | "mov") => {
                self.whole(*n, d.size)?;
                Ok(0x4e00_1c00 | self.lane(d)? << 16 | two(d.number, n.number))
            }
            [L(d), L(n)] if matches!(name, "ins" | "mov") && d.size == n.size => {
                let from = self.within(&n.index, 0, (16 >> n.size) - 1)? << n.size;
                Ok(0x6e00_0400 | self.lane(d)? << 16 | from << 11 | two(d.number, n.number))
            }
            [R(d), L(n)] if d.is_general() && !d.is_stack => {
                let wide = d.class == Class::X;
                match (name, n.size, wide) {
                    ("umov", 0..=2, false) | ("umov", 3, true) | ("mov", 2, false) | ("mov", 3, true) => {
                        Ok(0x0e00_3c00 | u32::from(wide) << 30 | self.lane(n)? << 16 | two(d.number, n.number))
                    }
                    ("smov", 0 | 1, _) | ("smov", 2, true) => Ok(0x0e00_2c00 | u32::from(wide) << 30 | self.lane(n)? << 16 | two(d.number, n.number)),
                    ("fmov", 3, true) => {
                        self.within(&n.index, 1, 1)?;
                        Ok(0x9eae_0000 | two(d.number, n.number))
                    }
                    ("mov" | "umov", ..) => Err("w leva números .b, .h e .s, com umov; x leva .d".into()),
                    _ => shape(),
                }
            }
            [L(d), R(n)] if name == "fmov" && d.size == 3 && n.class == Class::X && !n.is_stack => {
                self.within(&d.index, 1, 1)?;
                Ok(0x9eaf_0000 | two(d.number, n.number))
            }
            // O mesmo número em todos.
            [V(d), Number(value)] => self.fill(name, *d, value, None),
            [V(d), Number(value), By(shift)] => self.fill(name, *d, value, Some(shift)),
            [V(d), Float(value)] if name == "fmov" => {
                let size = is_fraction(*d)?;
                let small = small_float(*value).ok_or_else(|| alloc::format!("{value} não cabe no fmov; guarda-o na memória e lê-o com ld1r"))?;
                Ok(0x0f00_f400 | full(*d) | size << 29 | (small >> 5) << 16 | (small & 31) << 5 | d.number)
            }
            [V(d), List(list), V(m)] if matches!(name, "tbl" | "tbx") => {
                like(&[*d, *m])?;
                takes(BYTES, *d)?;
                if list.shape != (Vector { number: list.shape.number, size: 0, is_full: true }) || list.lane.is_some() {
                    return Err("a tabela são registos .16b".into());
                }
                Ok(0x0e00_0000 | full(*d) | m.number << 16 | (list.count - 1) << 13 | u32::from(name == "tbx") << 12 | two(d.number, list.shape.number))
            }
            [List(list), Memory { base, index: Index::None, moves: false }, rest @ ..] => {
                let after = match rest {
                    [] => None,
                    [Number(by)] => Some((31, Some(by))),
                    [R(by)] if by.class == Class::X && !by.is_stack && !by.is_zero() => Some((by.number, None)),
                    _ => return shape(),
                };
                self.several(name, list, *base, after)
            }
            _ => shape(),
        }
    }

    /// O registo x ou w com um número deste tamanho.
    fn whole(&self, register: Register, size: u32) -> Result<()> {
        let class = if size == 3 { Class::X } else { Class::W };
        if register.class == class && !register.is_stack { Ok(()) } else { Err(alloc::format!("aqui vai um registo {}", if size == 3 { "x" } else { "w" })) }
    }

    fn lane(&self, lane: &Lane) -> Result<u32> {
        Ok((self.within(&lane.index, 0, (16 >> lane.size) - 1)? << 1 | 1) << lane.size)
    }

    /// Os bits de `v2.s[1]`, quando esse número entra em todas as contas.
    fn repeated(&self, lane: &Lane, size: u32) -> Result<u32> {
        if lane.size != size {
            return Err("os números têm de ser todos do mesmo tamanho".into());
        }
        if size == 1 && lane.number > 15 {
            return Err("com .h aqui só servem os registos v0 a v15".into());
        }
        let index = self.within(&lane.index, 0, (16 >> size) - 1)?;
        let (h, l, m) = match size {
            1 => (index >> 2, index >> 1 & 1, index & 1),
            2 => (index >> 1, index & 1, 0),
            _ => (index, 0, 0),
        };
        Ok(l << 21 | m << 20 | lane.number << 16 | h << 11)
    }

    fn three(&self, name: &str, d: Vector, n: Vector, m: Vector) -> Result<u32> {
        // `cmlt` é o `cmgt` ao contrário.
        const BACKWARDS: [(&str, &str); 6] = [("cmlt", "cmgt"), ("cmle", "cmge"), ("cmlo", "cmhi"), ("cmls", "cmhs"), ("fcmlt", "fcmgt"), ("fcmle", "fcmge")];
        if let Some((_, other)) = BACKWARDS.iter().find(|(other, _)| *other == name) {
            return self.three(other, d, m, n);
        }
        let numbers = m.number << 16 | two(d.number, n.number);
        let (stem, is_upper) = halves(name);
        if let Some((_, u, code, sizes, wide)) = row(LONG, stem, |row| row.0) {
            let (small, large) = match wide {
                Wide::Result => (n, d),
                Wide::First => (m, d),
                Wide::Sources => (d, n),
            };
            like(&match wide {
                Wide::Result => [n, m],
                Wide::First => [d, n],
                Wide::Sources => [n, m],
            })?;
            doubled(small, large, is_upper)?;
            takes(*sizes, small)?;
            return Ok(0x0e20_0000 | full(small) | u << 29 | small.size << 22 | code << 12 | numbers);
        }
        like(&[d, n, m])?;
        if let Some((_, u, code, sizes)) = row(WHOLE, name, |row| row.0) {
            takes(*sizes, d)?;
            return Ok(0x0e20_0400 | full(d) | u << 29 | d.size << 22 | code << 11 | numbers);
        }
        if let Some((_, u, half, code)) = row(FRACTIONS, name, |row| row.0) {
            return Ok(0x0e20_0400 | full(d) | u << 29 | half << 23 | is_fraction(d)? << 22 | code << 11 | numbers);
        }
        if let Some((_, u, which)) = row(LOGIC, name, |row| row.0) {
            if d.size != 0 {
                return Err(alloc::format!("{name} trabalha bit a bit: escreve .{}", if d.is_full { "16b" } else { "8b" }));
            }
            return Ok(0x0e20_1c00 | full(d) | u << 29 | which << 22 | numbers);
        }
        let Some((_, code)) = row(MIX, name, |row| row.0) else { return shape() };
        takes(ALL, d)?;
        Ok(0x0e00_0800 | full(d) | d.size << 22 | code << 12 | numbers)
    }

    fn single(&self, name: &str, d: Vector, n: Vector) -> Result<u32> {
        let numbers = two(d.number, n.number);
        let (stem, is_upper) = halves(name);
        if let Some((_, u, code)) = row(HALVE, stem, |row| row.0) {
            doubled(d, n, is_upper)?;
            return Ok(0x0e20_0800 | full(d) | u << 29 | d.size << 22 | code << 12 | numbers);
        }
        match stem {
            "sxtl" | "uxtl" => return self.push(["sshll", "sshll2", "ushll", "ushll2"][usize::from(stem == "uxtl") * 2 + usize::from(is_upper)], d, n, &Expr::Number(0)),
            "fcvtl" | "fcvtn" => {
                let (small, large) = if stem == "fcvtl" { (n, d) } else { (d, n) };
                doubled(small, large, is_upper)?;
                takes(MIDDLE, small)?;
                return Ok(0x0e21_6800 | u32::from(stem == "fcvtl") << 12 | full(small) | (small.size - 1) << 22 | numbers);
            }
            _ => {}
        }
        if let Some(code) = ["saddlp", "sadalp", "uaddlp", "uadalp"].iter().position(|other| *other == name) {
            // Soma dois a dois, para números do dobro do tamanho.
            if d.is_full != n.is_full || d.size != n.size + 1 {
                return shape();
            }
            return Ok(0x0e20_2800 | full(n) | (code as u32 >> 1) << 29 | (code as u32 & 1) << 14 | n.size << 22 | numbers);
        }
        like(&[d, n])?;
        if name == "mov" {
            return Ok(0x0ea0_1c00 | full(d) | n.number << 16 | numbers);
        }
        if let "not" | "mvn" | "rbit" = name {
            takes(BYTES, d)?;
            return Ok(0x2e20_5800 | full(d) | u32::from(name == "rbit") << 22 | numbers);
        }
        if let Some((_, u, code, sizes)) = row(SINGLE, name, |row| row.0) {
            takes(*sizes, d)?;
            return Ok(0x0e20_0800 | full(d) | u << 29 | d.size << 22 | code << 12 | numbers);
        }
        let Some((_, u, half, code)) = row(SINGLE_FRACTIONS, name, |row| row.0) else { return shape() };
        Ok(0x0e20_0800 | full(d) | u << 29 | half << 23 | is_fraction(d)? << 22 | code << 12 | numbers)
    }

    /// Empurrar os bits de cada número um certo número de casas.
    fn push(&self, name: &str, d: Vector, n: Vector, by: &Expr) -> Result<u32> {
        let (stem, is_upper) = halves(name);
        let numbers = two(d.number, n.number);
        if let Some((_, u, code)) = row(NARROW, stem, |row| row.0) {
            doubled(d, n, is_upper)?;
            let bits = 8 << d.size;
            return Ok(0x0f00_0400 | full(d) | u << 29 | (2 * bits - self.within(by, 1, i64::from(bits))?) << 16 | code << 11 | numbers);
        }
        if let Some(u) = ["sshll", "ushll"].iter().position(|other| *other == stem) {
            doubled(n, d, is_upper)?;
            let bits = 8 << n.size;
            return Ok(0x0f00_a400 | full(n) | (u as u32) << 29 | (bits + self.within(by, 0, i64::from(bits) - 1)?) << 16 | numbers);
        }
        like(&[d, n])?;
        let bits = 8 << d.size;
        let (u, code, immediate) = if let Some((_, u, code)) = row(RIGHT, name, |row| row.0) {
            (u, code, 2 * bits - self.within(by, 1, i64::from(bits))?)
        } else if let Some((_, u, code)) = row(LEFT, name, |row| row.0) {
            (u, code, bits + self.within(by, 0, i64::from(bits) - 1)?)
        } else {
            return shape();
        };
        takes(ALL, d)?;
        Ok(0x0f00_0400 | full(d) | u << 29 | immediate << 16 | code << 11 | numbers)
    }

    /// Pôr o mesmo número em todos, ou ligar e desligar os mesmos bits em todos.
    fn fill(&self, name: &str, d: Vector, value: &Expr, shift: Option<&Shift>) -> Result<u32> {
        let put = |op: u32, mode: u32, byte: u32| 0x0f00_0400 | full(d) | op << 29 | (byte >> 5) << 16 | mode << 12 | (byte & 31) << 5 | d.number;
        if name == "fmov" {
            let small = small_float(self.number(value)? as f64).ok_or("esse número não cabe no fmov")?;
            return Ok(put(is_fraction(d)?, 15, small));
        }
        takes(ALL, d)?;
        if name == "movi" && d.size == 3 && shift.is_none() {
            return Ok(put(1, 14, self.mask(value)?));
        }
        let by = match shift {
            Some(Shift { kind: "lsl", amount: Some(amount) }) => self.number(amount)?,
            Some(_) => return shape(),
            None => 0,
        };
        let byte = self.within(value, 0, 255)?;
        let mode = match (name, d.size) {
            ("movi", 0) if by == 0 => return Ok(put(0, 14, byte)),
            ("movi" | "mvni", 2) => 0,
            ("movi" | "mvni", 1) => 8,
            ("orr" | "bic", 2) => 1,
            ("orr" | "bic", 1) => 9,
            _ => return shape(),
        };
        if by % 8 != 0 || !(0..8i64 << d.size).contains(&by) {
            return Err(alloc::format!("aqui o lsl só pode ser {}", if d.size == 2 { "0, 8, 16 ou 24" } else { "0 ou 8" }));
        }
        Ok(put(u32::from(matches!(name, "mvni" | "bic")), mode | (by as u32 / 8) << 1, byte))
    }

    /// Um número de 64 bits em que cada byte é ou 0 ou 0xff.
    pub fn mask(&self, value: &Expr) -> Result<u32> {
        let bytes = self.number(value)?.to_le_bytes();
        if bytes.iter().any(|byte| !matches!(byte, 0 | 0xff)) {
            return Err("em .2d cada byte tem de ser 0 ou 0xff".into());
        }
        Ok(bytes.iter().enumerate().map(|(place, byte)| u32::from(byte & 1) << place).sum())
    }

    /// Ler e guardar vários registos seguidos, ou um número de cada um.
    fn several(&self, name: &str, list: &super::syntax::List, base: Register, after: Option<(u32, Option<&Expr>)>) -> Result<u32> {
        let load = match name.get(..2) {
            Some("ld") => 1 << 22,
            Some("st") => 0,
            _ => return shape(),
        };
        let vector = list.shape;
        let (kind, is_same) = match name[2..].split_at_checked(1) {
            Some((digit, rest @ ("" | "r"))) => (digit.parse::<u32>().ok().filter(|kind| (1..=4).contains(kind)), rest == "r"),
            _ => (None, false),
        };
        let Some(kind) = kind.filter(|_| !is_same || load != 0) else { return shape() };
        if list.count != kind && (kind != 1 || is_same || list.lane.is_some()) {
            return Err(alloc::format!("{name} leva {kind} {} entre chavetas", if kind == 1 { "registo" } else { "registos seguidos" }));
        }
        let each = 1u32 << vector.size;
        let (code, bytes) = if let Some(index) = &list.lane {
            let index = self.within(index, 0, (16 >> vector.size) - 1)? << vector.size;
            // O sítio do número no registo, contado em bytes, fica espalhado por três bocados.
            let spread = (index >> 3) << 30 | (index >> 2 & 1) << 12 | (index & 3) << 10;
            let size = [0, 2, 4, 4][vector.size as usize] << 13 | u32::from(vector.size == 3) << 10;
            (0x0d00_0000 | spread | size | (kind - 1 & 1) << 21 | (kind - 1 >> 1) << 13, kind * each)
        } else if is_same {
            (0x0d00_c000 | full(vector) | vector.size << 10 | (kind - 1 & 1) << 21 | (kind - 1 >> 1) << 13, kind * each)
        } else {
            if kind != 1 {
                takes(ALL, vector)?;
            }
            let code = match (kind, list.count) {
                (1, count) => [7, 10, 6, 2][count as usize - 1],
                (kind, _) => [8, 4, 0][kind as usize - 2],
            };
            (0x0c00_0000 | full(vector) | code << 12 | vector.size << 10, list.count * if vector.is_full { 16 } else { 8 })
        };
        let after = match after {
            None => 0,
            Some((register, by)) => {
                if let Some(by) = by {
                    let by = self.number(by)?;
                    if by != i64::from(bytes) {
                        return Err(alloc::format!("aqui são lidos ou guardados {bytes} bytes: depois do ] só pode vir #{bytes}, ou um registo"));
                    }
                }
                1 << 23 | register << 16
            }
        };
        Ok(code | load | after | two(vector.number, base.number))
    }
}

/// Se uma instrução com estas coisas é das deste ficheiro.
pub fn is_vector(operands: &[Operand]) -> bool {
    operands.iter().any(|operand| matches!(operand, Operand::Vector(_) | Operand::Lane(_) | Operand::List(_)))
}

/// Como se escreve.
pub fn example(name: &str) -> Option<String> {
    let find = |name: &str| super::instructions::VECTORS.iter().find(|(other, ..)| *other == name);
    if let Some((_, example, _)) = find(name) {
        return Some(alloc::format!("{name} {example}"));
    }
    let (stem, example, _) = find(name.strip_suffix('2')?)?;
    Some(alloc::format!("{stem} {example}; {name} faz o mesmo à metade de cima"))
}
