//! Funções matemáticas feitas só com contas básicas. O Rust sem sistema
//! operativo por baixo não traz nenhuma.

use core::f64::consts::{FRAC_PI_2, FRAC_PI_4, LN_2, SQRT_2};

/// Divide `x` em mantissa entre 1 e 2 e expoente. `x` tem de ser positivo.
fn split(x: f64) -> (f64, i32) {
    // Os números mais pequenos têm outro formato; multiplicar tira-os de lá.
    let (x, extra) = if x < f64::MIN_POSITIVE { (x * 2f64.powi_exact(54), -54) } else { (x, 0) };
    let bits = x.to_bits();
    let exponent = (bits >> 52) as i32 - 1023;
    (f64::from_bits(bits & ((1 << 52) - 1) | 1023 << 52), exponent + extra)
}

trait PowerOfTwo {
    fn powi_exact(self, exponent: i32) -> f64;
}

impl PowerOfTwo for f64 {
    /// 2 elevado a `exponent`, para expoentes normais.
    fn powi_exact(self, exponent: i32) -> f64 {
        debug_assert!(self == 2.0);
        f64::from_bits(((exponent + 1023) as u64) << 52)
    }
}

/// x · 2^exponent, sem passar por infinito a meio.
fn scale(x: f64, exponent: i32) -> f64 {
    let half = exponent.clamp(-1400, 1400) / 2;
    let rest = exponent.clamp(-1400, 1400) - half;
    let power = |exponent: i32| 2f64.powi_exact(exponent.clamp(-1022, 1023));
    x * power(half) * power(rest)
}

pub fn floor(x: f64) -> f64 {
    if x.abs() >= 4_503_599_627_370_496.0 || x.is_nan() {
        return x; // Daqui para cima já não há casas decimais.
    }
    let whole = x as i64 as f64;
    if whole > x { whole - 1.0 } else { whole }
}

pub fn round(x: f64) -> f64 {
    let whole = floor(x.abs());
    let whole = if x.abs() - whole >= 0.5 { whole + 1.0 } else { whole };
    if x < 0.0 { -whole } else { whole }
}

/// Raiz quadrada. O processador tem uma instrução para isso, que acerta sempre.
#[cfg(target_arch = "aarch64")]
pub fn sqrt(x: f64) -> f64 {
    let result: f64;
    unsafe { core::arch::asm!("fsqrt {result:d}, {x:d}", result = lateout(vreg) result, x = in(vreg) x, options(pure, nomem, nostack)) };
    result
}

/// Raiz quadrada pelo método de Newton, a partir de uma aproximação do expoente.
#[cfg(not(target_arch = "aarch64"))]
pub fn sqrt(x: f64) -> f64 {
    if x < 0.0 || x.is_nan() {
        return f64::NAN;
    }
    if x == 0.0 || x.is_infinite() {
        return x;
    }
    let (mut mantissa, mut exponent) = split(x);
    if exponent % 2 != 0 {
        mantissa *= 2.0;
        exponent -= 1;
    }
    let mut guess = 0.5 + 0.5 * mantissa;
    for _ in 0..6 {
        guess = 0.5 * (guess + mantissa / guess);
    }
    // O que ainda falta, com as casas todas, acerta a última.
    let (square, error) = product(guess, guess);
    scale(guess + (mantissa - square - error) / (2.0 * guess), exponent / 2)
}

/// a · b, e o que o arredondamento deixou de fora.
fn product(a: f64, b: f64) -> (f64, f64) {
    // Cada número em duas metades, que se multiplicam sem arredondar.
    let halves = |x: f64| {
        let far = x * 134_217_729.0;
        let high = far - (far - x);
        (high, x - high)
    };
    let whole = a * b;
    let ((a, a_low), (b, b_low)) = (halves(a), halves(b));
    (whole, ((a * b - whole) + a * b_low + a_low * b) + a_low * b_low)
}

/// e^x: tira as potências de 2 e soma a série do que sobra.
pub fn exp(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x > 710.0 {
        return f64::INFINITY;
    }
    if x < -746.0 {
        return 0.0;
    }
    let power = round(x / LN_2);
    // ln 2 em duas partes, para a subtração não perder casas.
    let rest = (x - power * 6.931_471_803_691_238e-1) - power * 1.908_214_929_270_587_7e-10;
    let mut sum = 1.0;
    for n in (1..=18).rev() {
        sum = 1.0 + rest * sum / f64::from(n);
    }
    scale(sum, power as i32)
}

pub fn ln(x: f64) -> f64 {
    if x < 0.0 || x.is_nan() {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x.is_infinite() {
        return x;
    }
    let (mut mantissa, mut exponent) = split(x);
    if mantissa > SQRT_2 {
        mantissa /= 2.0;
        exponent += 1;
    }
    let s = (mantissa - 1.0) / (mantissa + 1.0);
    let square = s * s;
    let mut sum = 0.0;
    for n in (0..14).rev() {
        sum = sum * square + 1.0 / f64::from(2 * n + 1);
    }
    let exponent = f64::from(exponent);
    exponent * 6.931_471_803_691_238e-1 + (2.0 * s * sum + exponent * 1.908_214_929_270_587_7e-10)
}

/// Seno e cosseno. Traz o ângulo para perto de zero, soma as duas séries e
/// decide pelo quadrante qual é qual.
fn sin_cos(x: f64) -> (f64, f64) {
    if !x.is_finite() {
        return (f64::NAN, f64::NAN);
    }
    let quarter = round(x / FRAC_PI_2);
    // π/2 em três partes, pela mesma razão que ln 2 em `exp`.
    let rest = ((x - quarter * 1.570_796_326_734_125_6) - quarter * 6.077_100_506_303_966e-11)
        - quarter * 2.022_266_248_795_950_7e-21;
    let square = rest * rest;
    let (mut sin, mut cos) = (1.0, 1.0);
    for n in (1..=10).rev() {
        let n = f64::from(n);
        sin = 1.0 - square * sin / ((2.0 * n) * (2.0 * n + 1.0));
        cos = 1.0 - square * cos / ((2.0 * n - 1.0) * (2.0 * n));
    }
    let sin = rest * sin;
    match quarter as i64 & 3 {
        0 => (sin, cos),
        1 => (cos, -sin),
        2 => (-sin, -cos),
        _ => (-cos, sin),
    }
}

pub fn sin(x: f64) -> f64 {
    sin_cos(x).0
}

pub fn cos(x: f64) -> f64 {
    sin_cos(x).1
}

pub fn tan(x: f64) -> f64 {
    let (sin, cos) = sin_cos(x);
    sin / cos
}

pub fn atan(x: f64) -> f64 {
    if x < 0.0 {
        return -atan(-x);
    }
    // Tirar um ângulo conhecido deixa um pequeno, e a série curta.
    let (known, rest, small) = if x < 0.4375 {
        (0.0, 0.0, x)
    } else if x < 0.6875 {
        (0.463_647_609_000_806_1, 2.269_877_745_296_168_7e-17, (2.0 * x - 1.0) / (2.0 + x))
    } else if x < 1.1875 {
        (FRAC_PI_4, 3.061_616_997_868_383e-17, (x - 1.0) / (x + 1.0))
    } else if x < 2.4375 {
        (0.982_793_723_247_329_1, 1.390_331_103_123_099_8e-17, (x - 1.5) / (1.0 + 1.5 * x))
    } else {
        (FRAC_PI_2, 6.123_233_995_736_766e-17, -1.0 / x)
    };
    let square = small * small;
    let mut sum = 0.0;
    for n in (1..24).rev() {
        sum = 1.0 / f64::from(2 * n + 1) - square * sum;
    }
    known - ((small * square * sum - rest) - small)
}

pub fn pow(base: f64, exponent: f64) -> f64 {
    if exponent == floor(exponent) && exponent.abs() <= 1024.0 {
        // Expoente inteiro: multiplicar é exato até onde os números deixam.
        // O que o arredondamento deixa de fora vai atrás, para acertar a última casa.
        let times = |(a, a_low): (f64, f64), (b, b_low): (f64, f64)| {
            let (whole, error) = product(a, b);
            if !whole.is_finite() || !error.is_finite() || whole.abs() < 1e-280 {
                return (whole, 0.0);
            }
            let rest = error + a * b_low + a_low * b;
            (whole + rest, whole - (whole + rest) + rest)
        };
        let mut result = (1.0, 0.0);
        let mut square = (base, 0.0);
        let mut left = exponent.abs() as u32;
        while left != 0 {
            if left & 1 != 0 {
                result = times(result, square);
            }
            left >>= 1;
            if left != 0 {
                square = times(square, square);
            }
        }
        if exponent >= 0.0 {
            return result.0;
        }
        let guess = 1.0 / result.0;
        let (back, error) = product(guess, result.0);
        let better = guess + guess * (1.0 - back - error - guess * result.1);
        return if better.is_finite() && result.0.is_finite() { better } else { guess };
    }
    if exponent == 0.5 {
        return sqrt(base);
    }
    if base == 0.0 {
        return if exponent > 0.0 { 0.0 } else { f64::INFINITY };
    }
    if base < 0.0 && exponent == floor(exponent) {
        let odd = exponent / 2.0 != floor(exponent / 2.0);
        let size = exp(exponent * ln(-base));
        return if odd { -size } else { size };
    }
    exp(exponent * ln(base))
}

/// Raiz quadrada depressa e sem tanta precisão, para desenhar: o processador
/// tem uma instrução para isso.
pub fn sqrt32(x: f32) -> f32 {
    #[cfg(target_arch = "aarch64")]
    {
        let result: f32;
        unsafe { core::arch::asm!("fsqrt {result:s}, {x:s}", result = lateout(vreg) result, x = in(vreg) x, options(pure, nomem, nostack)) };
        result
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        sqrt(f64::from(x)) as f32
    }
}

#[allow(dead_code)] // Só o navegador a usa.
pub fn floor32(x: f32) -> f32 {
    floor(f64::from(x)) as f32
}

/// O ângulo de quem está em (x, y), visto do centro, de -π a π.
#[allow(dead_code)] // Só o navegador o usa.
pub fn atan2(y: f64, x: f64) -> f64 {
    let half = core::f64::consts::PI;
    if x == 0.0 {
        return if y > 0.0 { half / 2.0 } else if y < 0.0 { -half / 2.0 } else { 0.0 };
    }
    let angle = atan(y / x);
    if x > 0.0 { angle } else if y >= 0.0 { angle + half } else { angle - half }
}
