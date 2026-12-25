//! X25519: cada lado inventa um segredo, troca um número público, e os dois chegam
//! ao mesmo segredo sem nunca o mandarem (RFC 7748).
//!
//! As contas são módulo p = 2^255 - 19, em cinco pedaços de 51 bits.

type Field = [u64; 5];

const MASK: u64 = (1 << 51) - 1;

fn add(a: &Field, b: &Field) -> Field {
    core::array::from_fn(|i| a[i] + b[i])
}

/// Soma-se 2p antes, para nunca dar negativo.
fn subtract(a: &Field, b: &Field) -> Field {
    const TWICE: Field = [0xfffffffffffda, 0xffffffffffffe, 0xffffffffffffe, 0xffffffffffffe, 0xffffffffffffe];
    let mut out = core::array::from_fn(|i| a[i] + TWICE[i] - b[i]);
    carry(&mut out);
    out
}

fn carry(a: &mut Field) {
    for i in 0..5 {
        let over = a[i] >> 51;
        a[i] &= MASK;
        a[(i + 1) % 5] += over * if i == 4 { 19 } else { 1 };
    }
}

fn multiply(a: &Field, b: &Field) -> Field {
    let mut product = [0u128; 5];
    for i in 0..5 {
        for j in 0..5 {
            let times = if j > i { 19 } else { 1 };
            product[i] += u128::from(a[j]) * u128::from(b[(i + 5 - j) % 5] * times);
        }
    }
    let mut out = [0; 5];
    let mut over = 0u128;
    for i in 0..5 {
        let total = product[i] + over;
        out[i] = total as u64 & MASK;
        over = total >> 51;
    }
    out[0] += over as u64 * 19;
    carry(&mut out);
    out
}

fn power(a: &Field, times: usize) -> Field {
    (0..times).fold(*a, |a, _| multiply(&a, &a))
}

/// 1 / a, que é a^(p - 2).
fn invert(a: &Field) -> Field {
    let a2 = power(a, 1);
    let a9 = multiply(&power(&a2, 2), a);
    let a11 = multiply(&a9, &a2);
    let e5 = multiply(&power(&a11, 1), &a9); // 2^5 - 1
    let e10 = multiply(&power(&e5, 5), &e5);
    let e20 = multiply(&power(&e10, 10), &e10);
    let e40 = multiply(&power(&e20, 20), &e20);
    let e50 = multiply(&power(&e40, 10), &e10);
    let e100 = multiply(&power(&e50, 50), &e50);
    let e200 = multiply(&power(&e100, 100), &e100);
    let e250 = multiply(&power(&e200, 50), &e50);
    multiply(&power(&e250, 5), &a11)
}

fn read(bytes: &[u8; 32]) -> Field {
    let word = |at: usize| u64::from_le_bytes(core::array::from_fn(|i| bytes[at + i]));
    [word(0) & MASK, word(6) >> 3 & MASK, word(12) >> 6 & MASK, word(19) >> 1 & MASK, word(24) >> 12 & MASK]
}

fn write(mut a: Field) -> [u8; 32] {
    carry(&mut a);
    carry(&mut a);
    // Se ainda for maior ou igual a p, tira-se p uma vez.
    let mut over = 19;
    for limb in a {
        over = (limb + over) >> 51;
    }
    a[0] += over * 19;
    for i in 0..5 {
        let more = a[i] >> 51;
        a[i] &= MASK;
        if i < 4 {
            a[i + 1] += more;
        }
    }
    let words = [a[0] | a[1] << 51, a[1] >> 13 | a[2] << 38, a[2] >> 26 | a[3] << 25, a[3] >> 39 | a[4] << 12];
    let mut out = [0; 32];
    out.chunks_exact_mut(8).zip(words).for_each(|(bytes, word)| bytes.copy_from_slice(&word.to_le_bytes()));
    out
}

/// Troca os dois se `choice` for 1, sem que o tempo o mostre.
fn swap(choice: u64, a: &mut Field, b: &mut Field) {
    let mask = core::hint::black_box(0u64.wrapping_sub(choice));
    for (a, b) in a.iter_mut().zip(b) {
        let difference = mask & (*a ^ *b);
        *a ^= difference;
        *b ^= difference;
    }
}

/// Multiplica um ponto da curva pelo segredo.
pub fn multiply_point(secret: &[u8; 32], point: &[u8; 32]) -> [u8; 32] {
    let mut secret = *secret;
    secret[0] &= 248;
    secret[31] = secret[31] & 127 | 64;
    let x1 = read(point);
    let (mut x2, mut z2) = ([1, 0, 0, 0, 0], [0; 5]);
    let (mut x3, mut z3) = (x1, [1, 0, 0, 0, 0]);
    let mut swapped = 0;
    for bit in (0..255).rev() {
        let now = u64::from(secret[bit / 8] >> (bit % 8) & 1);
        swap(swapped ^ now, &mut x2, &mut x3);
        swap(swapped ^ now, &mut z2, &mut z3);
        swapped = now;
        let (a, b) = (add(&x2, &z2), subtract(&x2, &z2));
        let (c, d) = (add(&x3, &z3), subtract(&x3, &z3));
        let (da, cb) = (multiply(&d, &a), multiply(&c, &b));
        let (aa, bb) = (multiply(&a, &a), multiply(&b, &b));
        x3 = power(&add(&da, &cb), 1);
        z3 = multiply(&x1, &power(&subtract(&da, &cb), 1));
        x2 = multiply(&aa, &bb);
        let e = subtract(&aa, &bb);
        z2 = multiply(&e, &add(&aa, &multiply(&e, &[121_665, 0, 0, 0, 0])));
    }
    swap(swapped, &mut x2, &mut x3);
    swap(swapped, &mut z2, &mut z3);
    write(multiply(&x2, &invert(&z2)))
}

/// O número público que corresponde a este segredo.
pub fn public(secret: &[u8; 32]) -> [u8; 32] {
    let mut base = [0; 32];
    base[0] = 9;
    multiply_point(secret, &base)
}
