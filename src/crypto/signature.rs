//! Confirma assinaturas RSA e ECDSA (P-256 e P-384). Nunca assina, por isso aqui não
//! há segredos.

use alloc::vec::Vec;

use super::hash::Hash;

/// Contas com números grandes módulo `n`, que tem de ser ímpar. Os números andam na
/// forma de Montgomery, multiplicados por 2^(64 N), onde não é preciso dividir.
struct Modulus<const N: usize> {
    n: [u64; N],
    /// -1/n módulo 2^64.
    inverse: u64,
    one: [u64; N],
    square: [u64; N],
}

/// Do mais significativo para o menos. `None` se não couber.
fn read<const N: usize>(bytes: &[u8]) -> Option<[u64; N]> {
    let start = bytes.iter().position(|byte| *byte != 0).unwrap_or(bytes.len());
    let bytes = &bytes[start..];
    if bytes.len() > 8 * N {
        return None;
    }
    let mut out = [0; N];
    for (index, byte) in bytes.iter().rev().enumerate() {
        out[index / 8] |= u64::from(*byte) << (8 * (index % 8));
    }
    Some(out)
}

fn is_less<const N: usize>(a: &[u64; N], b: &[u64; N]) -> bool {
    a.iter().rev().lt(b.iter().rev())
}

/// a - b, e se faltou.
fn subtract<const N: usize>(a: &[u64; N], b: &[u64; N]) -> ([u64; N], bool) {
    let mut borrow = false;
    let out = core::array::from_fn(|i| {
        let (value, first) = a[i].overflowing_sub(b[i]);
        let (value, second) = value.overflowing_sub(borrow.into());
        borrow = first | second;
        value
    });
    (out, borrow)
}

impl<const N: usize> Modulus<N> {
    fn new(n: [u64; N]) -> Option<Self> {
        if n[0] & 1 == 0 || n[0] == 1 && n[1..].iter().all(|limb| *limb == 0) {
            return None;
        }
        // Cada volta dobra o número de bits certos.
        let mut inverse = 1u64;
        for _ in 0..6 {
            inverse = inverse.wrapping_mul(2u64.wrapping_sub(n[0].wrapping_mul(inverse)));
        }
        let mut modulus = Self { n, inverse: inverse.wrapping_neg(), one: [0; N], square: [0; N] };
        let mut value = [0; N];
        value[0] = 1;
        for step in 1..=128 * N {
            value = modulus.add(&value, &value);
            if step == 64 * N {
                modulus.one = value;
            }
        }
        modulus.square = value;
        Some(modulus)
    }

    fn add(&self, a: &[u64; N], b: &[u64; N]) -> [u64; N] {
        let mut carry = 0;
        let sum = core::array::from_fn(|i| {
            let total = u128::from(a[i]) + u128::from(b[i]) + carry;
            carry = total >> 64;
            total as u64
        });
        let (less, borrow) = subtract(&sum, &self.n);
        if carry == 0 && borrow { sum } else { less }
    }

    fn sub(&self, a: &[u64; N], b: &[u64; N]) -> [u64; N] {
        let (out, borrow) = subtract(a, b);
        if !borrow {
            return out;
        }
        let mut carry = 0;
        core::array::from_fn(|i| {
            let total = u128::from(out[i]) + u128::from(self.n[i]) + carry;
            carry = total >> 64;
            total as u64
        })
    }

    fn mul(&self, a: &[u64; N], b: &[u64; N]) -> [u64; N] {
        let mut out = [0u64; N];
        let mut top = 0u64;
        for digit in a {
            let mut carry = 0u128;
            for (out, b) in out.iter_mut().zip(b) {
                let total = u128::from(*out) + u128::from(*digit) * u128::from(*b) + carry;
                *out = total as u64;
                carry = total >> 64;
            }
            let high = u128::from(top) + carry;
            // Soma-se um múltiplo de n que faz os 64 bits de baixo darem zero.
            let times = out[0].wrapping_mul(self.inverse);
            let mut carry = (u128::from(out[0]) + u128::from(times) * u128::from(self.n[0])) >> 64;
            for i in 1..N {
                let total = u128::from(out[i]) + u128::from(times) * u128::from(self.n[i]) + carry;
                out[i - 1] = total as u64;
                carry = total >> 64;
            }
            let high = high + carry;
            out[N - 1] = high as u64;
            top = (high >> 64) as u64;
        }
        let (less, borrow) = subtract(&out, &self.n);
        if top == 0 && borrow { out } else { less }
    }

    fn enter(&self, a: &[u64; N]) -> [u64; N] {
        self.mul(a, &self.square)
    }

    fn leave(&self, a: &[u64; N]) -> [u64; N] {
        let mut one = [0; N];
        one[0] = 1;
        self.mul(a, &one)
    }

    fn power(&self, base: &[u64; N], exponent: &[u64]) -> [u64; N] {
        let mut out = self.one;
        for limb in exponent.iter().rev() {
            for bit in (0..64).rev() {
                out = self.mul(&out, &out);
                if limb >> bit & 1 == 1 {
                    out = self.mul(&out, base);
                }
            }
        }
        out
    }

    /// 1 / a, quando n é primo.
    fn invert(&self, a: &[u64; N]) -> [u64; N] {
        let mut exponent = self.n;
        exponent[0] -= 2; // Todos os que usamos acabam em algo maior que 2.
        self.power(a, &exponent)
    }
}

/// Uma chave RSA pública.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RsaKey {
    pub modulus: Vec<u8>,
    pub exponent: Vec<u8>,
}

impl RsaKey {
    fn bits(&self) -> usize {
        let start = self.modulus.iter().position(|byte| *byte != 0).unwrap_or(self.modulus.len());
        let rest = &self.modulus[start..];
        rest.first().map_or(0, |first| 8 * rest.len() - first.leading_zeros() as usize)
    }

    /// signature^e módulo n, com o tamanho da chave.
    fn open(&self, signature: &[u8]) -> Option<Vec<u8>> {
        fn open<const N: usize>(key: &RsaKey, signature: &[u8]) -> Option<Vec<u8>> {
            let modulus = Modulus::<N>::new(read(&key.modulus)?)?;
            let signature = read::<N>(signature)?;
            if !is_less(&signature, &modulus.n) {
                return None;
            }
            let exponent = read::<1>(&key.exponent)?;
            let out = modulus.leave(&modulus.power(&modulus.enter(&signature), &exponent));
            let bytes: Vec<u8> = out.iter().rev().flat_map(|limb| limb.to_be_bytes()).collect();
            let (zeros, value) = bytes.split_at(bytes.len() - key.bits().div_ceil(8));
            zeros.iter().all(|byte| *byte == 0).then(|| Vec::from(value))
        }
        if signature.len() != self.bits().div_ceil(8) {
            return None;
        }
        match self.bits() {
            // Menos do que isto já não é seguro; mais, ninguém usa.
            2048 => open::<32>(self, signature),
            2049..=4096 => open::<64>(self, signature),
            _ => None,
        }
    }

    /// A forma antiga de assinar, que os certificados ainda usam.
    pub fn check_pkcs1(&self, hash: Hash, data: &[u8], signature: &[u8]) -> bool {
        // "Isto é um SHA-256", em ASN.1.
        let (kind, size) = match hash {
            Hash::Sha256 => (1, 32),
            Hash::Sha384 => (2, 48),
            Hash::Sha512 => (3, 64),
        };
        let mut wanted = Vec::from([0x30, 17 + size, 0x30, 13, 6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, kind, 5, 0, 4, size]);
        wanted.extend(hash.of(data));
        let Some(opened) = self.open(signature) else { return false };
        let Some(fill) = opened.len().checked_sub(wanted.len() + 3).filter(|fill| *fill >= 8) else { return false };
        // Constrói-se o que devia lá estar e compara-se tudo: nada fica por ver.
        let mut full = Vec::from([0, 1]);
        full.resize(2 + fill, 0xff);
        full.push(0);
        full.extend(wanted);
        opened == full
    }

    /// PSS, com um sal do tamanho do hash.
    pub fn check_pss(&self, hash: Hash, data: &[u8], signature: &[u8]) -> bool {
        self.pss(hash, data, signature).unwrap_or(false)
    }

    fn pss(&self, hash: Hash, data: &[u8], signature: &[u8]) -> Option<bool> {
        let opened = self.open(signature)?;
        let bits = self.bits() - 1;
        // Se os bits forem múltiplo de 8, sobra um byte à frente, que é zero.
        let message = if bits % 8 == 0 { opened.strip_prefix(&[0])? } else { &opened[..] };
        let digest = hash.of(data);
        let size = digest.len();
        let (rest, last) = message.split_at(message.len() - 1);
        let (masked, seed) = rest.split_at(rest.len().checked_sub(size)?);
        let spare = 8 * message.len() - bits;
        if last != [0xbc] || masked.len() < size + 1 || u32::from(masked[0]) >> (8 - spare) != 0 {
            return Some(false);
        }
        let mut block = Vec::from(masked);
        for (count, part) in block.chunks_mut(size).enumerate() {
            let mut input = Vec::from(seed);
            input.extend((count as u32).to_be_bytes());
            part.iter_mut().zip(hash.of(&input)).for_each(|(byte, mask)| *byte ^= mask);
        }
        block[0] &= (0xff >> spare) as u8;
        let (fill, salt) = block.split_at(block.len() - size);
        let (one, zeros) = fill.split_last()?;
        let mut input = Vec::from([0; 8]);
        input.extend(digest);
        input.extend(salt);
        Some(*one == 1 && zeros.iter().all(|byte| *byte == 0) && hash.of(&input) == seed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    P256,
    P384,
}

/// Uma curva y² = x³ - 3x + b, com os números do mais pequeno para o maior.
struct Numbers<const N: usize> {
    p: [u64; N],
    order: [u64; N],
    b: [u64; N],
    base: ([u64; N], [u64; N]),
}

const P256: Numbers<4> = Numbers {
    p: [0xffffffffffffffff, 0x00000000ffffffff, 0, 0xffffffff00000001],
    order: [0xf3b9cac2fc632551, 0xbce6faada7179e84, 0xffffffffffffffff, 0xffffffff00000000],
    b: [0x3bce3c3e27d2604b, 0x651d06b0cc53b0f6, 0xb3ebbd55769886bc, 0x5ac635d8aa3a93e7],
    base: (
        [0xf4a13945d898c296, 0x77037d812deb33a0, 0xf8bce6e563a440f2, 0x6b17d1f2e12c4247],
        [0xcbb6406837bf51f5, 0x2bce33576b315ece, 0x8ee7eb4a7c0f9e16, 0x4fe342e2fe1a7f9b],
    ),
};

const P384: Numbers<6> = Numbers {
    p: [0x00000000ffffffff, 0xffffffff00000000, 0xfffffffffffffffe, u64::MAX, u64::MAX, u64::MAX],
    order: [0xecec196accc52973, 0x581a0db248b0a77a, 0xc7634d81f4372ddf, u64::MAX, u64::MAX, u64::MAX],
    b: [0x2a85c8edd3ec2aef, 0xc656398d8a2ed19d, 0x0314088f5013875a, 0x181d9c6efe814112, 0x988e056be3f82d19, 0xb3312fa7e23ee7e4],
    base: (
        [0x3a545e3872760ab7, 0x5502f25dbf55296c, 0x59f741e082542a38, 0x6e1d3b628ba79b98, 0x8eb1c71ef320ad74, 0xaa87ca22be8b0537],
        [0x7a431d7c90ea0e5f, 0x0a60b1ce1d7e819d, 0xe9da3113b5f0b8c0, 0xf8f41dbd289a147c, 0x5d9e98bf9292dc29, 0x3617de4a96262c6f],
    ),
};

/// (x / z², y / z³). O ponto no infinito tem z = 0.
type Point<const N: usize> = [[u64; N]; 3];

struct Group<const N: usize> {
    field: Modulus<N>,
}

impl<const N: usize> Group<N> {
    fn double(&self, [x, y, z]: &Point<N>) -> Point<N> {
        let f = &self.field;
        let (zz, yy) = (f.mul(z, z), f.mul(y, y));
        let xyy = f.mul(x, &yy);
        // 3 (x - z²)(x + z²), porque a = -3.
        let part = f.mul(&f.sub(x, &zz), &f.add(x, &zz));
        let slope = f.add(&f.add(&part, &part), &part);
        let xyy4 = f.add(&f.add(&xyy, &xyy), &f.add(&xyy, &xyy));
        let x3 = f.sub(&f.mul(&slope, &slope), &f.add(&xyy4, &xyy4));
        let yyyy2 = f.mul(&f.add(&yy, &yy), &yy);
        let yyyy8 = f.add(&f.add(&yyyy2, &yyyy2), &f.add(&yyyy2, &yyyy2));
        let y3 = f.sub(&f.mul(&slope, &f.sub(&xyy4, &x3)), &yyyy8);
        let yz = f.mul(y, z);
        [x3, y3, f.add(&yz, &yz)]
    }

    fn add(&self, a: &Point<N>, b: &Point<N>) -> Point<N> {
        if a[2] == [0; N] {
            return *b;
        }
        if b[2] == [0; N] {
            return *a;
        }
        let f = &self.field;
        let (za, zb) = (f.mul(&a[2], &a[2]), f.mul(&b[2], &b[2]));
        let (xa, xb) = (f.mul(&a[0], &zb), f.mul(&b[0], &za));
        let (ya, yb) = (f.mul(&a[1], &f.mul(&zb, &b[2])), f.mul(&b[1], &f.mul(&za, &a[2])));
        let (h, r) = (f.sub(&xb, &xa), f.sub(&yb, &ya));
        if h == [0; N] {
            return if r == [0; N] { self.double(a) } else { [f.one, f.one, [0; N]] };
        }
        let hh = f.mul(&h, &h);
        let hhh = f.mul(&hh, &h);
        let v = f.mul(&xa, &hh);
        let x3 = f.sub(&f.sub(&f.mul(&r, &r), &hhh), &f.add(&v, &v));
        let y3 = f.sub(&f.mul(&r, &f.sub(&v, &x3)), &f.mul(&ya, &hhh));
        [x3, y3, f.mul(&f.mul(&a[2], &b[2]), &h)]
    }
}

fn check<const N: usize>(numbers: &Numbers<N>, key: &[u8], digest: &[u8], r: &[u8], s: &[u8]) -> Option<bool> {
    // Um ponto por extenso: 4, x, y.
    let size = 8 * N;
    if key.len() != 1 + 2 * size || key[0] != 4 {
        return None;
    }
    let group = Group { field: Modulus::new(numbers.p)? };
    let order = Modulus::new(numbers.order)?;
    let f = &group.field;
    let (x, y) = (read::<N>(&key[1..=size])?, read::<N>(&key[1 + size..])?);
    if !is_less(&x, &f.n) || !is_less(&y, &f.n) {
        return None;
    }
    let (x, y) = (f.enter(&x), f.enter(&y));
    let three = f.add(&f.add(&f.one, &f.one), &f.one);
    let right = f.add(&f.mul(&x, &f.sub(&f.mul(&x, &x), &three)), &f.enter(&numbers.b));
    if f.mul(&y, &y) != right {
        return None;
    }
    let (r, s) = (read::<N>(r)?, read::<N>(s)?);
    let good = |value: &[u64; N]| *value != [0; N] && is_less(value, &order.n);
    if !good(&r) || !good(&s) {
        return Some(false);
    }
    // Do hash só contam os bits que cabem na ordem da curva.
    let mut hash = read::<N>(&digest[..digest.len().min(size)])?;
    if !is_less(&hash, &order.n) {
        hash = subtract(&hash, &order.n).0;
    }
    let inverse = order.invert(&order.enter(&s));
    let u = order.leave(&order.mul(&order.enter(&hash), &inverse));
    let v = order.leave(&order.mul(&order.enter(&r), &inverse));
    let base = [f.enter(&numbers.base.0), f.enter(&numbers.base.1), f.one];
    let key = [x, y, f.one];
    let both = group.add(&base, &key);
    let mut sum = [f.one, f.one, [0; N]];
    for bit in (0..64 * N).rev() {
        sum = group.double(&sum);
        let is_set = |value: &[u64; N]| value[bit / 64] >> (bit % 64) & 1 == 1;
        match (is_set(&u), is_set(&v)) {
            (true, true) => sum = group.add(&sum, &both),
            (true, false) => sum = group.add(&sum, &base),
            (false, true) => sum = group.add(&sum, &key),
            _ => {}
        }
    }
    if sum[2] == [0; N] {
        return Some(false);
    }
    let z = f.invert(&sum[2]);
    let mut x = f.leave(&f.mul(&sum[0], &f.mul(&z, &z)));
    if !is_less(&x, &order.n) {
        x = subtract(&x, &order.n).0;
    }
    Some(x == r)
}

/// `key` é o ponto por extenso; `r` e `s` são os dois números da assinatura.
pub fn check_ecdsa(curve: Curve, key: &[u8], hash: Hash, data: &[u8], r: &[u8], s: &[u8]) -> bool {
    let digest = hash.of(data);
    match curve {
        Curve::P256 => check(&P256, key, &digest, r, s),
        Curve::P384 => check(&P384, key, &digest, r, s),
    }
    .unwrap_or(false)
}
