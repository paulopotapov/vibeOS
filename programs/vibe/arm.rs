//! As instruções ARM64 que o compilador usa, uma função por cada uma. Os registos
//! são números de 0 a 30; 31 é o zero ou a pilha, conforme a instrução.

pub type Reg = u32;

pub const ZERO: Reg = 31;
pub const SP: Reg = 31;
pub const FRAME: Reg = 29;

/// Condições, como o processador as numera.
/// O contrário de cada uma é ela com o último bit trocado.
pub const EQ: u32 = 0;
pub const NE: u32 = 1;
pub const HS: u32 = 2;
pub const MI: u32 = 4;
pub const VS: u32 = 6;
pub const LS: u32 = 9;
pub const GE: u32 = 10;
pub const LT: u32 = 11;
pub const GT: u32 = 12;
pub const LE: u32 = 13;

const fn three(base: u32, d: Reg, n: Reg, m: Reg) -> u32 {
    base | m << 16 | n << 5 | d
}

pub const fn movz(d: Reg, value: u32, shift: u32) -> u32 {
    0xd280_0000 | shift / 16 << 21 | value << 5 | d
}
pub const fn movk(d: Reg, value: u32, shift: u32) -> u32 {
    0xf280_0000 | shift / 16 << 21 | value << 5 | d
}
pub const fn movn(d: Reg, value: u32) -> u32 {
    0x9280_0000 | value << 5 | d
}
pub const fn mov(d: Reg, m: Reg) -> u32 {
    three(0xaa00_0000, d, ZERO, m)
}
pub const fn add(d: Reg, n: Reg, m: Reg) -> u32 {
    three(0x8b00_0000, d, n, m)
}
pub const fn sub(d: Reg, n: Reg, m: Reg) -> u32 {
    three(0xcb00_0000, d, n, m)
}
pub const fn add_number(d: Reg, n: Reg, value: u32) -> u32 {
    0x9100_0000 | value << 10 | n << 5 | d
}
pub const fn sub_number(d: Reg, n: Reg, value: u32) -> u32 {
    0xd100_0000 | value << 10 | n << 5 | d
}
pub const fn cmp_number(n: Reg, value: u32) -> u32 {
    0xf100_001f | value << 10 | n << 5
}
/// d = n + (m >> shift), em que m não tem sinal.
pub const fn add_high(d: Reg, n: Reg, m: Reg, shift: u32) -> u32 {
    three(0x8b40_0000, d, n, m) | shift << 10
}
/// d = n - (m << shift)
pub const fn sub_shifted(d: Reg, n: Reg, m: Reg, shift: u32) -> u32 {
    three(0xcb00_0000, d, n, m) | shift << 10
}
/// d = n | (m << shift)
pub const fn or_shifted(d: Reg, n: Reg, m: Reg, shift: u32) -> u32 {
    three(0xaa00_0000, d, n, m) | shift << 10
}
pub const fn shift_left(d: Reg, n: Reg, shift: u32) -> u32 {
    0xd340_0000 | (64 - shift & 63) << 16 | (63 - shift) << 10 | n << 5 | d
}
/// Mantém o sinal.
pub const fn shift_right(d: Reg, n: Reg, shift: u32) -> u32 {
    0x9340_fc00 | shift << 16 | n << 5 | d
}
/// d = n, ou zero se n for negativo.
pub const fn no_less_than_zero(d: Reg, n: Reg) -> u32 {
    three(0x8aa0_fc00, d, n, n)
}
/// d = n se a condição for verdade, senão m.
pub const fn csel(d: Reg, n: Reg, m: Reg, condition: u32) -> u32 {
    three(0x9a80_0000, d, n, m) | condition << 12
}
/// d = n se a condição for verdade, senão -m.
pub const fn csneg(d: Reg, n: Reg, m: Reg, condition: u32) -> u32 {
    three(0xda80_0400, d, n, m) | condition << 12
}
/// `sub sp, sp, xM`
pub const fn drop_stack(m: Reg) -> u32 {
    0xcb20_63ff | m << 16
}
pub const fn mul(d: Reg, n: Reg, m: Reg) -> u32 {
    three(0x9b00_7c00, d, n, m)
}
pub const fn sdiv(d: Reg, n: Reg, m: Reg) -> u32 {
    three(0x9ac0_0c00, d, n, m)
}
/// d = a - n × m
pub const fn msub(d: Reg, n: Reg, m: Reg, a: Reg) -> u32 {
    three(0x9b00_8000, d, n, m) | a << 10
}
pub const fn cmp(n: Reg, m: Reg) -> u32 {
    three(0xeb00_0000, ZERO, n, m)
}
pub const fn cset(d: Reg, condition: u32) -> u32 {
    0x9a9f_07e0 | (condition ^ 1) << 12 | d
}
/// Troca verdadeiro por falso.
pub const fn flip(d: Reg) -> u32 {
    0xd240_0000 | d << 5 | d
}
/// Os saltos guardam a distância em instruções.
pub const fn b(distance: i32) -> u32 {
    0x1400_0000 | distance as u32 & 0x3ff_ffff
}
pub const fn bl(distance: i32) -> u32 {
    0x9400_0000 | distance as u32 & 0x3ff_ffff
}
pub const fn b_if(condition: u32, distance: i32) -> u32 {
    0x5400_0000 | (distance as u32 & 0x7_ffff) << 5 | condition
}
pub const fn cbz(t: Reg, distance: i32) -> u32 {
    0xb400_0000 | (distance as u32 & 0x7_ffff) << 5 | t
}
pub const fn cbnz(t: Reg, distance: i32) -> u32 {
    0xb500_0000 | (distance as u32 & 0x7_ffff) << 5 | t
}
pub const fn blr(n: Reg) -> u32 {
    0xd63f_0000 | n << 5
}
pub const RET: u32 = 0xd65f_03c0;
/// Lê 8 bytes de [n + 8 × index].
pub const fn ldr(t: Reg, n: Reg, index: u32) -> u32 {
    0xf940_0000 | index << 10 | n << 5 | t
}
pub const fn str(t: Reg, n: Reg, index: u32) -> u32 {
    0xf900_0000 | index << 10 | n << 5 | t
}
/// Lê 8 bytes de [n + 8 × m].
pub const fn ldr_at(t: Reg, n: Reg, m: Reg) -> u32 {
    three(0xf860_7800, t, n, m)
}
pub const fn str_at(t: Reg, n: Reg, m: Reg) -> u32 {
    three(0xf820_7800, t, n, m)
}
pub const fn push(t: Reg) -> u32 {
    0xf81f_0fe0 | t
}
pub const fn pop(t: Reg) -> u32 {
    0xf841_07e0 | t
}
/// Lê ou escreve abaixo da moldura da função; `offset` vai de 8 a 256.
pub const fn ldr_below(t: Reg, n: Reg, offset: u32) -> u32 {
    0xf840_0000 | (512 - offset) << 12 | n << 5 | t
}
pub const fn str_below(t: Reg, n: Reg, offset: u32) -> u32 {
    0xf800_0000 | (512 - offset) << 12 | n << 5 | t
}
// Os mesmos, para os registos de números com vírgula.
pub const fn ldr_float(t: Reg, n: Reg, index: u32) -> u32 {
    0xfd40_0000 | index << 10 | n << 5 | t
}
pub const fn str_float(t: Reg, n: Reg, index: u32) -> u32 {
    0xfd00_0000 | index << 10 | n << 5 | t
}
pub const fn ldr_float_at(t: Reg, n: Reg, m: Reg) -> u32 {
    three(0xfc60_7800, t, n, m)
}
pub const fn str_float_at(t: Reg, n: Reg, m: Reg) -> u32 {
    three(0xfc20_7800, t, n, m)
}
pub const fn push_float(t: Reg) -> u32 {
    0xfc1f_0fe0 | t
}
pub const fn pop_float(t: Reg) -> u32 {
    0xfc41_07e0 | t
}
pub const fn ldr_float_below(t: Reg, n: Reg, offset: u32) -> u32 {
    0xfc40_0000 | (512 - offset) << 12 | n << 5 | t
}
pub const fn str_float_below(t: Reg, n: Reg, offset: u32) -> u32 {
    0xfc00_0000 | (512 - offset) << 12 | n << 5 | t
}
/// Lê 8 bytes que estão no meio do código, a esta distância em instruções.
pub const fn ldr_float_near(t: Reg, distance: i32) -> u32 {
    0x5c00_0000 | (distance as u32 & 0x7_ffff) << 5 | t
}
/// `stp x29, x30, [sp, #-16]!`, `mov x29, sp`
pub const ENTER: [u32; 2] = [0xa9bf_7bfd, 0x9100_03fd];
/// `mov sp, x29`, `ldp x29, x30, [sp], #16`, `ret`
pub const LEAVE: [u32; 3] = [0x9100_03bf, 0xa8c1_7bfd, RET];

pub const fn to_float_register(d: Reg, n: Reg) -> u32 {
    0x9e67_0000 | n << 5 | d
}
pub const fn from_float_register(d: Reg, n: Reg) -> u32 {
    0x9e66_0000 | n << 5 | d
}
pub const fn fadd(d: Reg, n: Reg, m: Reg) -> u32 {
    three(0x1e60_2800, d, n, m)
}
pub const fn fsub(d: Reg, n: Reg, m: Reg) -> u32 {
    three(0x1e60_3800, d, n, m)
}
pub const fn fmul(d: Reg, n: Reg, m: Reg) -> u32 {
    three(0x1e60_0800, d, n, m)
}
pub const fn fdiv(d: Reg, n: Reg, m: Reg) -> u32 {
    three(0x1e60_1800, d, n, m)
}
pub const fn fneg(d: Reg, n: Reg) -> u32 {
    0x1e61_4000 | n << 5 | d
}
pub const fn fcmp(n: Reg, m: Reg) -> u32 {
    three(0x1e60_2000, 0, n, m)
}
/// De inteiro para número com vírgula.
pub const fn int_to_float(d: Reg, n: Reg) -> u32 {
    0x9e62_0000 | n << 5 | d
}
/// De número com vírgula para inteiro, a cortar, para baixo, ou para o mais próximo.
pub const fn truncate(d: Reg, n: Reg) -> u32 {
    0x9e78_0000 | n << 5 | d
}
pub const fn floor(d: Reg, n: Reg) -> u32 {
    0x9e70_0000 | n << 5 | d
}
pub const fn round(d: Reg, n: Reg) -> u32 {
    0x9e64_0000 | n << 5 | d
}
pub const fn fmov(d: Reg, n: Reg) -> u32 {
    0x1e60_4000 | n << 5 | d
}
pub const fn fabs(d: Reg, n: Reg) -> u32 {
    0x1e60_c000 | n << 5 | d
}
pub const fn fsqrt(d: Reg, n: Reg) -> u32 {
    0x1e61_c000 | n << 5 | d
}
/// Se um deles não for um número, dá o outro.
pub const fn fmin(d: Reg, n: Reg, m: Reg) -> u32 {
    three(0x1e60_7800, d, n, m)
}
pub const fn fmax(d: Reg, n: Reg, m: Reg) -> u32 {
    three(0x1e60_6800, d, n, m)
}
