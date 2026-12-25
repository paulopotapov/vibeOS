//! `Date`: milésimos de segundo desde 1970.

use alloc::format;
use super::*;
use crate::js::convert::{truncate, Hint};
use crate::maths::floor;

const DAY: f64 = 86_400_000.0;
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// Ano, mês (de 0), dia, hora, minuto, segundo, milésimo e dia da semana.
type Fields = [f64; 8];

fn fields(time: f64) -> Fields {
    let days = floor(time / DAY);
    let rest = time - days * DAY;
    let day = days as i64 + 719_468;
    let (era, inside) = (day.div_euclid(146_097), day.rem_euclid(146_097));
    let year = (inside - inside / 1_460 + inside / 36_524 - inside / 146_096) / 365;
    let left = inside - (365 * year + year / 4 - year / 100);
    let month = (5 * left + 2) / 153;
    let date = left - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 2 } else { month - 10 };
    let year = era * 400 + year + i64::from(month <= 1);
    [
        year as f64,
        month as f64,
        date as f64,
        floor(rest / 3_600_000.0),
        floor(rest / 60_000.0) % 60.0,
        floor(rest / 1000.0) % 60.0,
        rest % 1000.0,
        (days as i64 + 4).rem_euclid(7) as f64,
    ]
}

/// O contrário. Os números podem passar dos limites: o mês 12 é janeiro do ano a seguir.
fn time([year, month, date, hour, minute, second, thousandth, _]: Fields) -> f64 {
    if [year, month, date, hour, minute, second, thousandth].iter().any(|number| !number.is_finite()) || year.abs() > 400_000.0 {
        return f64::NAN;
    }
    let year = truncate(year) + floor(truncate(month) / 12.0);
    let month = truncate(month) - floor(truncate(month) / 12.0) * 12.0;
    let (year, month) = (year as i64 - i64::from(month < 2.0), (month as i64 + 10) % 12);
    let days = year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + (month * 153 + 2) / 5 - 719_468;
    let days = days as f64 + truncate(date) - 1.0;
    let result = days * DAY + truncate(hour) * 3_600_000.0 + truncate(minute) * 60_000.0 + truncate(second) * 1000.0 + truncate(thousandth);
    if result.abs() > 8.64e15 { f64::NAN } else { result + 0.0 }
}

impl Machine {
    /// Quantos milésimos se somam a este instante para ter a hora daqui.
    fn offset(&self, time: f64) -> f64 {
        let seconds = floor(time / 1000.0).clamp(1e6, 1e12) as u64;
        ((self.zone)(seconds) as f64 - seconds as f64) * 1000.0
    }

    fn to_local(&self, time: f64) -> f64 {
        time + self.offset(time)
    }

    fn from_local(&self, local: f64) -> f64 {
        let guess = local - self.offset(local);
        local - self.offset(guess)
    }

    fn show_date(&self, time: f64, has_day: bool, has_time: bool) -> String {
        if time.is_nan() {
            return "Invalid Date".into();
        }
        let [year, month, date, hour, minute, second, _, weekday] = fields(self.to_local(time));
        let mut text = String::new();
        if has_day {
            text = format!("{} {} {date:02} {year:04}", WEEKDAYS[weekday as usize], MONTHS[month as usize]);
        }
        if has_time {
            let offset = self.offset(time) / 60_000.0;
            let sign = if offset < 0.0 { '-' } else { '+' };
            let space = if has_day { " " } else { "" };
            text += &format!("{space}{hour:02}:{minute:02}:{second:02} GMT{sign}{:02}{:02}", floor(offset.abs() / 60.0), offset.abs() % 60.0);
        }
        text
    }

    /// Percebe uma data escrita.
    fn parse_date(&self, text: &str) -> f64 {
        let text = text.trim();
        iso(text).map(|(parts, zone)| zone.map_or_else(|| self.from_local(time(parts)), |zone| time(parts) - zone)).or_else(|| self.loose(text)).unwrap_or(f64::NAN)
    }

    /// `Dec 25, 2026 10:30:00 GMT+0100`, `25 Dec 2026`, `12/25/2026`...
    fn loose(&self, text: &str) -> Option<f64> {
        let mut parts: Fields = [f64::NAN, f64::NAN, f64::NAN, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut zone = None;
        let text = text.split('(').next()?;
        for word in text.split([' ', ',']).filter(|word| !word.is_empty()) {
            let lower = word.to_ascii_lowercase();
            if word.contains(':') {
                for (place, piece) in word.split(':').enumerate().take(3) {
                    let digits = piece.trim_end_matches(|letter: char| !letter.is_ascii_digit());
                    parts[3 + place] = digits.split('.').next()?.parse().ok()?;
                }
                if lower.ends_with("pm") && parts[3] < 12.0 {
                    parts[3] += 12.0;
                }
            } else if lower == "pm" || lower == "am" {
                parts[3] = parts[3] % 12.0 + if lower == "pm" { 12.0 } else { 0.0 };
            } else if let Some(month) = lower.get(..3).and_then(|start| MONTHS.iter().position(|month| month.eq_ignore_ascii_case(start))) {
                parts[1] = month as f64;
            } else if lower.starts_with("gmt") || lower.starts_with("utc") || lower == "z" || matches!(lower.as_bytes(), [b'+' | b'-', b'0'..=b'9', ..]) {
                let rest = lower.trim_start_matches(|letter: char| letter.is_ascii_alphabetic());
                zone = Some(if rest.is_empty() { 0.0 } else { offset(rest)? });
            } else if word.contains(['/', '-']) {
                let pieces: Vec<f64> = word.split(['/', '-']).map(|piece| piece.parse().ok()).collect::<Option<_>>()?;
                let [first, second, third] = pieces[..] else { return None };
                let order = if first > 31.0 { [first, second, third] } else { [third, first, second] };
                (parts[0], parts[1], parts[2]) = (order[0], order[1] - 1.0, order[2]);
            } else if let Ok(number) = word.parse::<f64>() {
                if parts[2].is_nan() && number <= 31.0 { parts[2] = number } else { parts[0] = number }
            } else if !WEEKDAYS.iter().any(|day| lower.get(..3).is_some_and(|start| day.eq_ignore_ascii_case(start))) {
                return None;
            }
        }
        if parts[0] < 100.0 {
            parts[0] += if parts[0] < 50.0 { 2000.0 } else { 1900.0 };
        }
        if parts[2].is_nan() {
            parts[2] = 1.0;
        }
        let result = time(parts);
        Some(zone.map_or_else(|| self.from_local(result), |zone| result - zone)).filter(|time| !time.is_nan())
    }
}

/// `+01:00` ou `-0300`, em milésimos.
fn offset(text: &str) -> Option<f64> {
    let sign = if text.starts_with('-') { -1.0 } else { 1.0 };
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let (hours, minutes) = if digits.len() <= 2 { (&digits[..], "0") } else { digits.split_at(digits.len() - 2) };
    Some(sign * (hours.parse::<f64>().ok()? * 60.0 + minutes.parse::<f64>().ok()?) * 60_000.0)
}

/// `2026-12-25T10:30:00.000Z`. Sem horas é em UTC; com horas e sem mais nada é na hora daqui.
fn iso(text: &str) -> Option<(Fields, Option<f64>)> {
    let (day, clock) = match text.split_once(['T', ' ']) {
        Some((day, clock)) => (day, Some(clock)),
        None => (text, None),
    };
    let mut parts: Fields = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let pieces: Vec<&str> = day.split('-').collect();
    if pieces.len() > 3 || pieces[0].len() != 4 || pieces[1..].iter().any(|piece| piece.len() != 2) {
        return None;
    }
    for (place, piece) in pieces.iter().enumerate() {
        parts[place] = piece.parse::<u32>().ok()?.into();
    }
    if pieces.len() > 1 {
        parts[1] -= 1.0;
    }
    if !(0.0..12.0).contains(&parts[1]) || !(1.0..32.0).contains(&parts[2]) {
        return Some(([f64::NAN; 8], Some(0.0)));
    }
    let Some(clock) = clock else { return Some((parts, Some(0.0))) };
    let end = clock.find(['Z', 'z', '+', '-']).unwrap_or(clock.len());
    for (place, piece) in clock[..end].split(':').enumerate() {
        let (whole, part) = piece.split_once('.').unwrap_or((piece, ""));
        if place > 2 || whole.len() != 2 {
            return None;
        }
        parts[3 + place] = whole.parse::<u32>().ok()?.into();
        if !part.is_empty() {
            parts[6] = floor(format!("0.{part}").parse::<f64>().ok()? * 1000.0 + 1e-6);
        }
    }
    let zone = match &clock[end..] {
        "" => None,
        "Z" | "z" => Some(0.0),
        rest => Some(offset(rest)?),
    };
    Some((parts, zone))
}

fn own(machine: &mut Machine, call: &Call) -> Answer<(Ref, f64)> {
    if let Value::Object(this) = machine.this(call) {
        if let Class::Date(time) = machine.heap[this].class {
            return Ok((this, time));
        }
    }
    Err(machine.type_error("this is not a Date object."))
}

/// Os argumentos todos como números, por cima destes, a partir da posição `from`.
fn write_fields(machine: &mut Machine, call: &Call, parts: &mut Fields, from: usize, most: usize) -> Answer<()> {
    for at in 0..call.count.min(most) {
        parts[from + at] = machine.number_argument(call, at)?;
    }
    Ok(())
}

fn read(machine: &mut Machine, call: &Call, place: usize, is_utc: bool) -> Answer {
    let (_, time) = own(machine, call)?;
    if time.is_nan() {
        return Ok(time.into());
    }
    Ok(fields(if is_utc { time } else { machine.to_local(time) })[place].into())
}

fn write(machine: &mut Machine, call: &Call, place: usize, is_utc: bool) -> Answer {
    let (this, old) = own(machine, call)?;
    // Mudar o ano acorda uma data que não valia.
    let old = if old.is_nan() && place == 0 { 0.0 } else { old };
    let mut parts = fields(if is_utc { old } else { machine.to_local(old) });
    // `setHours(hora, minutos, segundos, milésimos)`, mas `setDate` só recebe um.
    let most = if place < 3 { 3 - place } else { 7 - place };
    write_fields(machine, call, &mut parts, place, most)?;
    let new = if old.is_nan() { old } else { time(parts) };
    let new = if is_utc { new } else { machine.from_local(new) };
    machine.heap[this].class = Class::Date(new);
    Ok(new.into())
}

fn to_iso(time: f64) -> String {
    let [year, month, date, hour, minute, second, thousandth, _] = fields(time);
    let year = if (0.0..10_000.0).contains(&year) { format!("{year:04}") } else { format!("{}{:06}", if year < 0.0 { '-' } else { '+' }, year.abs()) };
    format!("{year}-{:02}-{date:02}T{hour:02}:{minute:02}:{second:02}.{thousandth:03}Z", month + 1.0)
}

macro_rules! accessors {
    ($($get:literal $get_utc:literal $set:literal $set_utc:literal $place:literal,)*) => {
        &[$(
            ($get, 0, |machine, call| read(machine, call, $place, false)),
            ($get_utc, 0, |machine, call| read(machine, call, $place, true)),
            ($set, 1, |machine, call| write(machine, call, $place, false)),
            ($set_utc, 1, |machine, call| write(machine, call, $place, true)),
        )*]
    };
}

pub fn install(machine: &mut Machine) {
    let proto = machine.proto(Proto::Date);
    let date = machine.constructor(
        "Date",
        7,
        |machine, call| {
            if call.target.is_none() {
                return Ok(machine.show_date((machine.clock)(), true, true).into());
            }
            let time = match call.count {
                0 => (machine.clock)(),
                1 => {
                    let value = machine.argument(call, 0);
                    let copied = value.object().and_then(|object| if let Class::Date(time) = machine.heap[object].class { Some(time) } else { None });
                    match copied {
                        Some(time) => time,
                        None => match machine.to_primitive(&value, Hint::Any)? {
                            Value::Text(text) => machine.parse_date(&text.show()),
                            value => {
                                let number = machine.to_number(&value)?;
                                if number.abs() <= 8.64e15 { truncate(number) } else { f64::NAN }
                            }
                        },
                    }
                }
                _ => {
                    let mut parts: Fields = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
                    write_fields(machine, call, &mut parts, 0, 7)?;
                    if (0.0..100.0).contains(&parts[0]) {
                        parts[0] += 1900.0;
                    }
                    machine.from_local(time(parts))
                }
            };
            machine.build_class(call, Class::Date(time), Proto::Date).map(Value::from)
        },
        proto,
    );
    machine.set_methods(
        date,
        &[
            ("now", 0, |machine, _| Ok((machine.clock)().into())),
            ("parse", 1, |machine, call| {
                let text = machine.text_argument(call, 0)?.show();
                Ok(machine.parse_date(&text).into())
            }),
            ("UTC", 7, |machine, call| {
                let mut parts: Fields = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
                write_fields(machine, call, &mut parts, 0, 7)?;
                if (0.0..100.0).contains(&parts[0]) {
                    parts[0] += 1900.0;
                }
                Ok(time(parts).into())
            }),
        ],
    );
    machine.set_methods(
        proto,
        accessors!(
            "getFullYear" "getUTCFullYear" "setFullYear" "setUTCFullYear" 0,
            "getMonth" "getUTCMonth" "setMonth" "setUTCMonth" 1,
            "getDate" "getUTCDate" "setDate" "setUTCDate" 2,
            "getHours" "getUTCHours" "setHours" "setUTCHours" 3,
            "getMinutes" "getUTCMinutes" "setMinutes" "setUTCMinutes" 4,
            "getSeconds" "getUTCSeconds" "setSeconds" "setUTCSeconds" 5,
            "getMilliseconds" "getUTCMilliseconds" "setMilliseconds" "setUTCMilliseconds" 6,
        ),
    );
    machine.set_methods(
        proto,
        &[
            ("getDay", 0, |machine, call| read(machine, call, 7, false)),
            ("getUTCDay", 0, |machine, call| read(machine, call, 7, true)),
            ("getYear", 0, |machine, call| {
                let year = read(machine, call, 0, false)?;
                Ok((machine.to_number(&year)? - 1900.0).into())
            }),
            ("getTime", 0, |machine, call| Ok(own(machine, call)?.1.into())),
            ("valueOf", 0, |machine, call| Ok(own(machine, call)?.1.into())),
            ("setTime", 1, |machine, call| {
                let (this, _) = own(machine, call)?;
                let time = machine.number_argument(call, 0)?;
                machine.heap[this].class = Class::Date(time);
                Ok(time.into())
            }),
            ("getTimezoneOffset", 0, |machine, call| {
                let (_, time) = own(machine, call)?;
                Ok((0.0 - machine.offset(time) / 60_000.0).into())
            }),
            ("toString", 0, |machine, call| {
                let (_, time) = own(machine, call)?;
                Ok(machine.show_date(time, true, true).into())
            }),
            ("toDateString", 0, |machine, call| {
                let (_, time) = own(machine, call)?;
                Ok(machine.show_date(time, true, false).into())
            }),
            ("toTimeString", 0, |machine, call| {
                let (_, time) = own(machine, call)?;
                Ok(machine.show_date(time, false, true).into())
            }),
            ("toUTCString", 0, |machine, call| {
                let (_, time) = own(machine, call)?;
                if time.is_nan() {
                    return Ok("Invalid Date".into());
                }
                let [year, month, date, hour, minute, second, _, weekday] = fields(time);
                let (weekday, month) = (WEEKDAYS[weekday as usize], MONTHS[month as usize]);
                Ok(format!("{weekday}, {date:02} {month} {year:04} {hour:02}:{minute:02}:{second:02} GMT").into())
            }),
            ("toISOString", 0, |machine, call| {
                let (_, time) = own(machine, call)?;
                if time.is_nan() { Err(machine.range_error("Invalid time value")) } else { Ok(to_iso(time).into()) }
            }),
            ("toJSON", 1, |machine, call| {
                let (_, time) = own(machine, call)?;
                Ok(if time.is_nan() { Value::Null } else { to_iso(time).into() })
            }),
        ],
    );
    let to_primitive = machine.native(
        names::TO_PRIMITIVE,
        1,
        |machine, call| {
            let is_number = matches!(machine.argument(call, 0), Value::Text(hint) if hint.is("number"));
            let (_, time) = own(machine, call)?;
            Ok(if is_number { time.into() } else { machine.show_date(time, true, true).into() })
        },
        Vec::new(),
    );
    machine.heap[proto].properties.set(names::TO_PRIMITIVE, to_primitive.into(), CONFIGURABLE);
}
