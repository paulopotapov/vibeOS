//! `Number`, `BigInt` e `Math`.

use alloc::format;
use alloc::rc::Rc;
use super::*;
use crate::js::convert::{truncate, Hint};
use crate::js::bigint::Big;
use crate::js::machine::{power, to_int32};
use crate::maths;

fn own(machine: &mut Machine, call: &Call) -> Answer<f64> {
    match machine.this(call) {
        Value::Number(number) => return Ok(number),
        Value::Object(object) => {
            if let Class::Boxed(Value::Number(number)) = machine.heap[object].class {
                return Ok(number);
            }
        }
        _ => {}
    }
    Err(machine.type_error("Number.prototype.valueOf requires that 'this' be a Number"))
}

/// Quantas casas ou algarismos se pedem, entre estes limites.
fn count(machine: &mut Machine, call: &Call, name: &str, least: f64) -> Answer<usize> {
    let count = machine.whole_argument(call, 0, 0.0)?;
    if (least..=100.0).contains(&count) {
        return Ok(count as usize);
    }
    Err(machine.range_error(format!("{name}() argument must be between {least} and 100")))
}

fn is_whole(value: &Value) -> bool {
    matches!(value, Value::Number(number) if number.is_finite() && truncate(*number) == *number)
}

pub fn install(machine: &mut Machine) {
    let proto = machine.proto(Proto::Number);
    machine.heap[proto].class = Class::Boxed(0.into());
    let number = machine.constructor(
        "Number",
        1,
        |machine, call| {
            // `Number(1n)` é a única passagem de `BigInt` a número que não se queixa.
            let given = machine.argument(call, 0);
            let given = machine.to_primitive(&given, Hint::Number)?;
            let value = Value::from(match &given {
                _ if call.count == 0 => 0.0,
                Value::BigInt(big) => big.to_number(),
                other => machine.to_number(other)?,
            });
            if call.target.is_none() { Ok(value) } else { machine.build_class(call, Class::Boxed(value), Proto::Number).map(Value::from) }
        },
        proto,
    );
    let constants = [
        ("MAX_SAFE_INTEGER", 9007199254740991.0),
        ("MIN_SAFE_INTEGER", -9007199254740991.0),
        ("MAX_VALUE", f64::MAX),
        ("MIN_VALUE", 5e-324),
        ("EPSILON", f64::EPSILON),
        ("POSITIVE_INFINITY", f64::INFINITY),
        ("NEGATIVE_INFINITY", f64::NEG_INFINITY),
        ("NaN", f64::NAN),
    ];
    for (name, value) in constants {
        let key = machine.names.intern(&name.into());
        machine.heap[number].properties.set(key, value.into(), 0);
    }
    machine.set_methods(
        number,
        &[
            ("isInteger", 1, |machine, call| Ok(is_whole(&machine.argument(call, 0)).into())),
            ("isSafeInteger", 1, |machine, call| {
                let value = machine.argument(call, 0);
                Ok((is_whole(&value) && machine.to_number(&value)?.abs() <= 9007199254740991.0).into())
            }),
            ("isFinite", 1, |machine, call| Ok(matches!(machine.argument(call, 0), Value::Number(number) if number.is_finite()).into())),
            ("isNaN", 1, |machine, call| Ok(matches!(machine.argument(call, 0), Value::Number(number) if number.is_nan()).into())),
        ],
    );
    for name in ["parseInt", "parseFloat"] {
        let global = machine.global;
        let key = machine.names.intern(&name.into());
        let function = machine.own(global, key).map_or(Value::Undefined, |property| property.value);
        machine.hide(number, name, function);
    }
    machine.set_methods(
        proto,
        &[
            ("toString", 1, |machine, call| {
                let value = own(machine, call)?;
                let base = machine.whole_argument(call, 0, 10.0)?;
                if !(2.0..=36.0).contains(&base) {
                    return Err(machine.range_error("toString() radix must be between 2 and 36"));
                }
                Ok(if base == 10.0 { number::show(value) } else { number::radix(value, base as u32) }.into())
            }),
            ("toFixed", 1, |machine, call| {
                let value = own(machine, call)?;
                let places = count(machine, call, "toFixed", 0.0)?;
                Ok(number::fixed(value, places).into())
            }),
            ("toPrecision", 1, |machine, call| {
                let value = own(machine, call)?;
                if machine.argument(call, 0).is_undefined() {
                    return Ok(number::show(value).into());
                }
                let places = count(machine, call, "toPrecision", 1.0)?;
                Ok(number::precision(value, places).into())
            }),
            ("toExponential", 1, |machine, call| {
                let value = own(machine, call)?;
                let places = if machine.argument(call, 0).is_undefined() { None } else { Some(count(machine, call, "toExponential", 0.0)?) };
                Ok(number::exponential(value, places).into())
            }),
            ("valueOf", 0, |machine, call| own(machine, call).map(Value::from)),
        ],
    );
    big(machine);
    math(machine);
}

/// O `BigInt` de quem se chamou o método, seja ele o valor ou o embrulho.
fn own_big(machine: &mut Machine, call: &Call) -> Answer<Rc<Big>> {
    match machine.this(call) {
        Value::BigInt(big) => return Ok(big),
        Value::Object(object) => {
            if let Class::Boxed(Value::BigInt(big)) = &machine.heap[object].class {
                return Ok(big.clone());
            }
        }
        _ => {}
    }
    Err(machine.type_error("BigInt.prototype method called on incompatible receiver"))
}

/// `BigInt.asIntN` e `asUintN`.
fn cut(machine: &mut Machine, call: &Call, is_signed: bool) -> Answer {
    let bits = machine.number_argument(call, 0)?;
    let bits = if bits.is_nan() { 0.0 } else { truncate(bits) };
    if !(0.0..=9007199254740991.0).contains(&bits) {
        return Err(machine.range_error("Invalid value: not (convertible to) a safe integer"));
    }
    let big = machine.argument(call, 1);
    let big = machine.to_big(&big)?;
    match big.cut(bits as u64, is_signed) {
        Some(result) => Ok(machine.big(result)),
        None => Err(machine.range_error("Maximum BigInt size exceeded")),
    }
}

fn big(machine: &mut Machine) {
    let proto = machine.proto(Proto::BigInt);
    let constructor = machine.constructor(
        "BigInt",
        1,
        |machine, call| {
            if call.target.is_some() {
                return Err(machine.type_error("BigInt is not a constructor"));
            }
            let value = machine.argument(call, 0);
            match machine.to_primitive(&value, Hint::Number)? {
                Value::Number(number) => match Big::from_number(number) {
                    Some(big) => Ok(machine.big(big)),
                    None => Err(machine.range_error("The number cannot be converted to a BigInt because it is not an integer")),
                },
                value => Ok(Value::BigInt(machine.to_big(&value)?)),
            }
        },
        proto,
    );
    machine.set_methods(constructor, &[("asIntN", 2, |machine, call| cut(machine, call, true)), ("asUintN", 2, |machine, call| cut(machine, call, false))]);
    machine.set_methods(
        proto,
        &[
            ("toString", 0, |machine, call| {
                let big = own_big(machine, call)?;
                let base = if machine.argument(call, 0).is_undefined() { 10.0 } else { truncate(machine.number_argument(call, 0)?) };
                if !(2.0..=36.0).contains(&base) {
                    return Err(machine.range_error("toString() radix must be between 2 and 36"));
                }
                Ok(big.show(base as u32).into())
            }),
            ("toLocaleString", 0, |machine, call| Ok(own_big(machine, call)?.show(10).into())),
            ("valueOf", 0, |machine, call| Ok(Value::BigInt(own_big(machine, call)?))),
        ],
    );
    machine.set_tag(proto, "BigInt");
}

/// Uma função de um só número.
macro_rules! plain {
    ($work:expr) => {
        |machine, call| {
            let number = machine.number_argument(call, 0)?;
            Ok(Value::from(f64::from($work(number))))
        }
    };
}

/// Ao inteiro mais perto; a meio, para cima.
fn round(number: f64) -> f64 {
    if number.abs() >= 4503599627370496.0 || number.is_nan() {
        return number;
    }
    let down = maths::floor(number);
    let up = if number - down >= 0.5 { down + 1.0 } else { down };
    if up == 0.0 && number < 0.0 { -0.0 } else { up }
}

/// O arco tangente de `y / x`, no quarto certo da volta.
fn atan2(y: f64, x: f64) -> f64 {
    use core::f64::consts::PI;
    if y.is_nan() || x.is_nan() {
        return f64::NAN;
    }
    let is_back = x.is_sign_negative();
    if y == 0.0 {
        return if is_back { PI.copysign(y) } else { y };
    }
    if x == 0.0 {
        return (PI / 2.0).copysign(y);
    }
    if x.is_infinite() {
        let angle = match (y.is_infinite(), is_back) {
            (true, false) => PI / 4.0,
            (true, true) => 3.0 * PI / 4.0,
            (false, false) => 0.0,
            (false, true) => PI,
        };
        return angle.copysign(y);
    }
    if y.is_infinite() {
        return (PI / 2.0).copysign(y);
    }
    let angle = maths::atan(y / x);
    if is_back { angle + PI.copysign(y) } else { angle }
}

fn cube_root(number: f64) -> f64 {
    if number == 0.0 || !number.is_finite() {
        return number;
    }
    let guess = maths::exp(maths::ln(number.abs()) / 3.0);
    // Mais uma volta de Newton: os cubos certos dão a raiz certa.
    let guess = guess - (guess * guess * guess - number.abs()) / (3.0 * guess * guess);
    guess.copysign(number)
}

fn logarithm(number: f64) -> f64 {
    match number {
        0.0 => f64::NEG_INFINITY,
        f64::INFINITY => number,
        number if number > 0.0 => maths::ln(number),
        _ => f64::NAN,
    }
}

/// O logaritmo noutra base, certo nas potências dela.
fn logarithm_in(number: f64, base: f64) -> f64 {
    let result = logarithm(number) / maths::ln(base);
    let whole = round(result);
    if result.is_finite() && (result - whole).abs() < 1e-9 && power(base, whole) == number { whole } else { result }
}

fn extreme(machine: &mut Machine, call: &Call, is_max: bool) -> Answer {
    let mut best = if is_max { f64::NEG_INFINITY } else { f64::INFINITY };
    for at in 0..call.count {
        let number = machine.number_argument(call, at)?;
        let is_better = if is_max { number > best || number == best && best.is_sign_negative() } else { number < best || number == best && number.is_sign_negative() };
        if number.is_nan() || is_better && !best.is_nan() {
            best = number;
        }
    }
    Ok(best.into())
}

fn math(machine: &mut Machine) {
    let math = machine.namespace_of(
        "Math",
        &[
            ("abs", 1, plain!(f64::abs)),
            ("floor", 1, plain!(maths::floor)),
            ("ceil", 1, plain!(|number: f64| -maths::floor(-number))),
            ("round", 1, plain!(round)),
            ("trunc", 1, plain!(truncate)),
            ("sign", 1, plain!(|number: f64| if number == 0.0 || number.is_nan() { number } else { number.signum() })),
            ("sqrt", 1, plain!(|number: f64| if number < 0.0 { f64::NAN } else if number == 0.0 || !number.is_finite() { number } else { maths::sqrt(number) })),
            ("cbrt", 1, plain!(cube_root)),
            ("exp", 1, plain!(maths::exp)),
            ("expm1", 1, plain!(|number: f64| if number.abs() < 1e-5 { number + number * number / 2.0 } else { maths::exp(number) - 1.0 })),
            ("log", 1, plain!(logarithm)),
            ("log2", 1, plain!(|number| logarithm_in(number, 2.0))),
            ("log10", 1, plain!(|number| logarithm_in(number, 10.0))),
            ("log1p", 1, plain!(|number: f64| if number.abs() < 1e-5 { number - number * number / 2.0 } else { logarithm(1.0 + number) })),
            ("sin", 1, plain!(|number: f64| if number.is_finite() { maths::sin(number) } else { f64::NAN })),
            ("cos", 1, plain!(|number: f64| if number.is_finite() { maths::cos(number) } else { f64::NAN })),
            ("tan", 1, plain!(|number: f64| if number.is_finite() { maths::tan(number) } else { f64::NAN })),
            ("atan", 1, plain!(|number| atan2(number, 1.0))),
            ("asin", 1, plain!(|number: f64| if number.abs() > 1.0 { f64::NAN } else { atan2(number, maths::sqrt(1.0 - number * number)) })),
            ("acos", 1, plain!(|number: f64| if number.abs() > 1.0 { f64::NAN } else { atan2(maths::sqrt(1.0 - number * number), number) })),
            ("sinh", 1, plain!(|number| (maths::exp(number) - maths::exp(-number)) / 2.0)),
            ("cosh", 1, plain!(|number| (maths::exp(number) + maths::exp(-number)) / 2.0)),
            ("tanh", 1, plain!(|number: f64| if number.abs() > 20.0 { number.signum() } else { 1.0 - 2.0 / (maths::exp(2.0 * number) + 1.0) })),
            ("fround", 1, plain!(|number| f64::from(number as f32))),
            ("clz32", 1, plain!(|number| f64::from((to_int32(number) as u32).leading_zeros()))),
            ("atan2", 2, |machine, call| Ok(atan2(machine.number_argument(call, 0)?, machine.number_argument(call, 1)?).into())),
            ("pow", 2, |machine, call| Ok(power(machine.number_argument(call, 0)?, machine.number_argument(call, 1)?).into())),
            ("imul", 2, |machine, call| {
                let (left, right) = (machine.number_argument(call, 0)?, machine.number_argument(call, 1)?);
                Ok(to_int32(left).wrapping_mul(to_int32(right)).into())
            }),
            ("max", 2, |machine, call| extreme(machine, call, true)),
            ("min", 2, |machine, call| extreme(machine, call, false)),
            ("hypot", 2, |machine, call| {
                let mut sum = 0.0;
                for at in 0..call.count {
                    let number = machine.number_argument(call, at)?;
                    sum += number * number;
                }
                Ok(if sum == 0.0 || !sum.is_finite() { sum } else { maths::sqrt(sum) }.into())
            }),
            ("random", 0, |machine, _| {
                // xorshift64*
                machine.random ^= machine.random >> 12;
                machine.random ^= machine.random << 25;
                machine.random ^= machine.random >> 27;
                let bits = machine.random.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11;
                Ok((bits as f64 / 9007199254740992.0).into())
            }),
        ],
    );
    use core::f64::consts;
    let constants = [
        ("PI", consts::PI),
        ("E", consts::E),
        ("LN2", consts::LN_2),
        ("LN10", consts::LN_10),
        ("LOG2E", consts::LOG2_E),
        ("LOG10E", consts::LOG10_E),
        ("SQRT2", consts::SQRT_2),
        ("SQRT1_2", consts::FRAC_1_SQRT_2),
    ];
    for (name, value) in constants {
        let key = machine.names.intern(&name.into());
        machine.heap[math].properties.set(key, value.into(), 0);
    }
    machine.set_tag(math, "Math");
}
