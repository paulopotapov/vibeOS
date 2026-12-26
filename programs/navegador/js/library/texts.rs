//! `String` e `RegExp`.

use alloc::format;
use alloc::rc::Rc;
use alloc::vec::Vec;

use super::*;
use crate::js::regex::Regex;
use crate::js::text::Builder;

/// O texto do `this`.
fn own(machine: &mut Machine, call: &Call) -> Answer<Text> {
    let this = machine.this(call);
    if let Value::Text(text) = this {
        return Ok(text);
    }
    if this.is_nothing() {
        return Err(machine.type_error("String.prototype method called on null or undefined"));
    }
    machine.to_text(&this)
}

/// Acentos que se separam da letra, para o `normalize`: a letra inteira, a base e o acento.
const ACCENTS: &str = "ÀA\u{300}ÁA\u{301}ÂA\u{302}ÃA\u{303}ÄA\u{308}ÅA\u{30a}ÇC\u{327}ÈE\u{300}ÉE\u{301}ÊE\u{302}ËE\u{308}ÌI\u{300}ÍI\u{301}ÎI\u{302}ÏI\u{308}ÑN\u{303}ÒO\u{300}ÓO\u{301}ÔO\u{302}ÕO\u{303}ÖO\u{308}ÙU\u{300}ÚU\u{301}ÛU\u{302}ÜU\u{308}ÝY\u{301}àa\u{300}áa\u{301}âa\u{302}ãa\u{303}äa\u{308}åa\u{30a}çc\u{327}èe\u{300}ée\u{301}êe\u{302}ëe\u{308}ìi\u{300}íi\u{301}îi\u{302}ïi\u{308}ñn\u{303}òo\u{300}óo\u{301}ôo\u{302}õo\u{303}öo\u{308}ùu\u{300}úu\u{301}ûu\u{302}üu\u{308}ýy\u{301}ÿy\u{308}ĂA\u{306}ăa\u{306}ĄA\u{328}ąa\u{328}ĆC\u{301}ćc\u{301}ČC\u{30c}čc\u{30c}ĎD\u{30c}ďd\u{30c}ĒE\u{304}ēe\u{304}ĘE\u{328}ęe\u{328}ĚE\u{30c}ěe\u{30c}ĞG\u{306}ğg\u{306}ĪI\u{304}īi\u{304}İI\u{307}ŁL\u{335}ŃN\u{301}ńn\u{301}ŇN\u{30c}ňn\u{30c}ŌO\u{304}ōo\u{304}ŐO\u{30b}őo\u{30b}ŘR\u{30c}řr\u{30c}ŚS\u{301}śs\u{301}ŞS\u{327}şs\u{327}ŠS\u{30c}šs\u{30c}ŢT\u{327}ţt\u{327}ŤT\u{30c}ťt\u{30c}ŪU\u{304}ūu\u{304}ŮU\u{30a}ůu\u{30a}ŰU\u{30b}űu\u{30b}ŹZ\u{301}źz\u{301}ŻZ\u{307}żz\u{307}ŽZ\u{30c}žz\u{30c}";

fn accents() -> impl Iterator<Item = [char; 3]> {
    let mut letters = ACCENTS.chars();
    core::iter::from_fn(move || Some([letters.next()?, letters.next()?, letters.next()?])).filter(|[whole, ..]| !matches!(whole, 'Ł'))
}

fn normalize(text: &Text, is_apart: bool) -> Text {
    let units = text.units();
    if units.iter().all(|unit| *unit < 128) {
        return text.clone();
    }
    let mut out: Vec<u16> = Vec::new();
    for unit in units {
        if is_apart {
            match accents().find(|[whole, ..]| *whole as u32 == u32::from(unit)) {
                Some([_, base, accent]) => out.extend([base as u16, accent as u16]),
                None => out.push(unit),
            }
        } else if let Some([whole, ..]) = accents().find(|[_, base, accent]| *accent as u32 == u32::from(unit) && out.last() == Some(&(*base as u16))) {
            out.pop();
            out.push(whole as u16);
        } else {
            out.push(unit);
        }
    }
    Text::from_units(&out)
}

/// A ordem de dicionário: primeiro sem olhar a acentos nem maiúsculas.
fn dictionary(left: &Text, right: &Text) -> core::cmp::Ordering {
    let plain = |text: &Text| {
        let text = normalize(text, true);
        let units = text.units();
        Text::from(String::from_utf16_lossy(&units.into_iter().filter(|unit| !(0x300..0x370).contains(unit)).collect::<Vec<u16>>()).to_lowercase())
    };
    // Os sinais vêm antes dos números, e os números antes das letras.
    let weigh = |text: &Text| {
        text.units().into_iter().map(|unit| (if unit < 128 { if (unit as u8).is_ascii_alphabetic() { 2 } else { u8::from((unit as u8).is_ascii_digit()) } } else { 2 }, unit)).collect::<Vec<_>>()
    };
    let lower = |text: &Text| Text::from(text.show().to_lowercase());
    weigh(&plain(left)).cmp(&weigh(&plain(right))).then_with(|| lower(left).cmp(&lower(right))).then_with(|| right.cmp(left))
}

fn pad(machine: &mut Machine, call: &Call, is_start: bool) -> Answer {
    let text = own(machine, call)?;
    let length = machine.whole_argument(call, 0, 0.0)?.clamp(0.0, 1e8) as usize;
    let filler = match machine.argument(call, 1) {
        Value::Undefined => " ".into(),
        value => machine.to_text(&value)?,
    };
    if length <= text.len() || filler.is_empty() {
        return Ok(text.into());
    }
    machine.room(4 * length)?;
    let missing = length - text.len();
    let mut out = Builder::default();
    if !is_start {
        out.add(&text);
    }
    (0..missing).for_each(|at| out.push(filler.unit(at % filler.len())));
    if is_start {
        out.add(&text);
    }
    Ok(out.finish().into())
}

fn change_case(machine: &mut Machine, call: &Call, is_upper: bool) -> Answer {
    let text = own(machine, call)?;
    Ok(text.with(|text| if is_upper { text.to_uppercase() } else { text.to_lowercase() }).into())
}

/// Escreve a troca, com `$1`, `$&` e os outros.
fn expand(out: &mut Builder, template: &Text, text: &Text, start: usize, end: usize, groups: &[Value], names: &mut dyn FnMut(&Text) -> Answer<Option<Text>>) -> Answer<()> {
    let mut at = 0;
    while at < template.len() {
        let unit = template.unit(at);
        let next = template.get(at + 1);
        at += 1;
        if unit != 36 {
            out.push(unit);
            continue;
        }
        let digit = |place: usize| template.get(place).filter(|unit| (48..58).contains(unit)).map(|unit| usize::from(unit - 48));
        match next {
            Some(36) => out.push(36),
            Some(38) => out.add(&text.slice(start, end)),
            Some(96) => out.add(&text.slice(0, start)),
            Some(39) => out.add(&text.slice(end, text.len())),
            Some(60) if !groups.is_empty() => {
                if let Some(close) = template.find(&">".into(), at) {
                    if let Some(found) = names(&template.slice(at + 1, close))? {
                        out.add(&found);
                    }
                    at = close + 1;
                    continue;
                }
                out.push(36);
                continue;
            }
            _ => {
                // Dois algarismos, se houver tantos grupos.
                let one = digit(at);
                let two = one.and_then(|one| Some(one * 10 + digit(at + 1)?)).filter(|two| (1..=groups.len()).contains(two));
                let (group, size) = match (two, one.filter(|one| (1..=groups.len()).contains(one))) {
                    (Some(two), _) => (two, 2),
                    (None, Some(one)) => (one, 1),
                    _ => {
                        out.push(36);
                        continue;
                    }
                };
                if let Value::Text(group) = &groups[group - 1] {
                    out.add(group);
                }
                at += size;
                continue;
            }
        }
        at += 1;
    }
    Ok(())
}

/// Chama a função da troca, ou escreve o texto dela.
#[allow(clippy::too_many_arguments)]
fn write_change(machine: &mut Machine, out: &mut Builder, change: &Value, text: &Text, start: usize, end: usize, groups: &[Value], named: &Value) -> Answer<()> {
    if let Value::Text(template) = change {
        return expand(out, template, text, start, end, groups, &mut |name| {
            let Value::Object(named) = named else { return Ok(None) };
            let key = machine.names.key(name);
            let value = machine.get(*named, key)?;
            if value.is_undefined() { Ok(None) } else { machine.to_text(&value).map(Some) }
        });
    }
    let mut arguments = Vec::from([Value::from(text.slice(start, end))]);
    arguments.extend_from_slice(groups);
    arguments.extend([start.into(), text.clone().into()]);
    if !named.is_undefined() {
        arguments.push(named.clone());
    }
    let result = machine.call(change, &Value::Undefined, &arguments)?;
    out.add(&machine.to_text(&result)?);
    Ok(())
}

fn replace(machine: &mut Machine, call: &Call, is_all: bool) -> Answer {
    let text = own(machine, call)?;
    let (wanted, change) = (machine.argument(call, 0), machine.argument(call, 1));
    let change = if machine.is_function(&change) { change } else { machine.to_text(&change)?.into() };
    if let Value::Object(object) = wanted {
        if let Class::Regex(regex) = &machine.heap[object].class {
            if is_all && !regex.flags.is_global {
                return Err(machine.type_error("replaceAll must be called with a global RegExp"));
            }
            return replace_regex(machine, object, &text, &change);
        }
        let own = machine.get(object, names::REPLACE)?;
        if !own.is_nothing() {
            return machine.call(&own, &wanted, &[text.into(), change]);
        }
    }
    let wanted = machine.to_text(&wanted)?;
    let mut out = Builder::default();
    let mut at = 0;
    let mut from = 0;
    while let Some(start) = if from <= text.len() { text.find(&wanted, from) } else { None } {
        out.add(&text.slice(at, start));
        at = start + wanted.len();
        write_change(machine, &mut out, &change, &text, start, at, &[], &Value::Undefined)?;
        from = at.max(start + 1);
        if !is_all {
            break;
        }
    }
    out.add(&text.slice(at, text.len()));
    Ok(out.finish().into())
}

fn replace_regex(machine: &mut Machine, object: Ref, text: &Text, change: &Value) -> Answer {
    let Class::Regex(regex) = &machine.heap[object].class else { return Ok(Value::Undefined) };
    let regex = regex.clone();
    let units = text.units();
    let mut out = Builder::default();
    let mut at = 0;
    let mut from = if regex.flags.is_sticky && !regex.flags.is_global { machine.last_index(object)? } else { 0 };
    while from <= units.len() {
        let Some(found) = machine.search(&regex, &units, from)? else { break };
        let Some((start, end)) = found[0] else { break };
        out.add(&text.slice(at, start));
        let groups: Vec<Value> = found[1..].iter().map(|group| group.map_or(Value::Undefined, |(start, end)| text.slice(start, end).into())).collect();
        let named = machine.named_groups(&regex, &groups);
        write_change(machine, &mut out, change, text, start, end, &groups, &named)?;
        at = end;
        from = if end == start { end + 1 } else { end };
        if !regex.flags.is_global {
            break;
        }
    }
    if regex.flags.is_global {
        machine.set_last_index(object, 0);
    }
    out.add(&text.slice(at.min(text.len()), text.len()));
    Ok(out.finish().into())
}

fn split(machine: &mut Machine, call: &Call) -> Answer {
    let text = own(machine, call)?;
    let separator = machine.argument(call, 0);
    let most = match machine.argument(call, 1) {
        Value::Undefined => u32::MAX as usize,
        value => machine.to_whole(&value)?.max(0.0) as usize,
    };
    let mut parts: Vec<Value> = Vec::new();
    if separator.is_undefined() {
        return Ok(machine.list(Vec::from([text.into()])).into());
    }
    let regex = separator.object().and_then(|object| if let Class::Regex(regex) = &machine.heap[object].class { Some(regex.clone()) } else { None });
    let Some(regex) = regex else {
        let separator = machine.to_text(&separator)?;
        if separator.is_empty() {
            parts.extend((0..text.len().min(most)).map(|at| Value::from(text.slice(at, at + 1))));
            return Ok(machine.list(parts).into());
        }
        let mut at = 0;
        while let Some(next) = text.find(&separator, at) {
            parts.push(text.slice(at, next).into());
            at = next + separator.len();
        }
        parts.push(text.slice(at, text.len()).into());
        parts.truncate(most);
        return Ok(machine.list(parts).into());
    };
    let units = text.units();
    if units.is_empty() {
        if machine.search(&regex, &units, 0)?.is_none() {
            parts.push(text.into());
        }
        return Ok(machine.list(parts).into());
    }
    let (mut at, mut from) = (0, 0);
    while from < units.len() {
        let Some(found) = machine.search(&regex, &units, from)? else { break };
        let Some((start, end)) = found[0] else { break };
        if start >= units.len() {
            break;
        }
        if end == start && start == at || end == at {
            from = start.max(from) + 1;
            continue;
        }
        parts.push(text.slice(at, start).into());
        parts.extend(found[1..].iter().map(|group| group.map_or(Value::Undefined, |(start, end)| text.slice(start, end).into())));
        at = end;
        from = if end == start { end + 1 } else { end };
    }
    parts.push(text.slice(at, text.len()).into());
    parts.truncate(most);
    Ok(machine.list(parts).into())
}

/// O argumento como expressão regular: um texto passa a uma.
fn as_regex(machine: &mut Machine, call: &Call, flags: &str) -> Answer<Ref> {
    let value = machine.argument(call, 0);
    if let Value::Object(object) = value {
        if matches!(machine.heap[object].class, Class::Regex(_)) {
            return Ok(object);
        }
    }
    let source = if value.is_undefined() { "".into() } else { machine.to_text(&value)? };
    machine.new_regex(&source, &flags.into())
}

/// Entre onde e onde, com as posições do `slice` ou do `substring`.
fn range(machine: &mut Machine, call: &Call, text: &Text) -> Answer<(usize, usize)> {
    let len = text.len();
    Ok((machine.place_argument(call, 0, len, 0)?, machine.place_argument(call, 1, len, len)?))
}

/// Procura não pode ser com uma expressão regular.
fn plain_argument(machine: &mut Machine, call: &Call) -> Answer<Text> {
    let value = machine.argument(call, 0);
    if value.object().is_some_and(|object| matches!(machine.heap[object].class, Class::Regex(_))) {
        return Err(machine.type_error("First argument must not be a regular expression"));
    }
    machine.to_text(&value)
}

const METHODS: Methods = &[
    ("toString", 0, |machine, call| match machine.this(call) {
        Value::Object(object) => match &machine.heap[object].class {
            Class::Boxed(value @ Value::Text(_)) => Ok(value.clone()),
            _ => Err(machine.type_error("String.prototype.toString requires that 'this' be a String")),
        },
        this => machine.to_text(&this).map(Value::from),
    }),
    ("valueOf", 0, |machine, call| match machine.this(call) {
        Value::Object(object) => match &machine.heap[object].class {
            Class::Boxed(value @ Value::Text(_)) => Ok(value.clone()),
            _ => Err(machine.type_error("String.prototype.valueOf requires that 'this' be a String")),
        },
        this => Ok(this),
    }),
    ("charAt", 1, |machine, call| {
        let text = own(machine, call)?;
        let at = machine.whole_argument(call, 0, 0.0)?;
        Ok(if at < 0.0 { "".into() } else { text.slice(at as usize, (at as usize).saturating_add(1)).into() })
    }),
    ("charCodeAt", 1, |machine, call| {
        let text = own(machine, call)?;
        let at = machine.whole_argument(call, 0, 0.0)?;
        Ok(text.get(at as usize).filter(|_| at >= 0.0).map_or(f64::NAN, f64::from).into())
    }),
    ("codePointAt", 1, |machine, call| {
        let text = own(machine, call)?;
        let at = machine.whole_argument(call, 0, 0.0)?;
        Ok(if at >= 0.0 && at < text.len() as f64 { f64::from(text.letter(at as usize).0).into() } else { Value::Undefined })
    }),
    ("at", 1, |machine, call| {
        let text = own(machine, call)?;
        let at = machine.whole_argument(call, 0, 0.0)?;
        let at = if at < 0.0 { at + text.len() as f64 } else { at };
        Ok(if at < 0.0 || at >= text.len() as f64 { Value::Undefined } else { text.slice(at as usize, at as usize + 1).into() })
    }),
    ("indexOf", 1, |machine, call| {
        let (text, wanted) = (own(machine, call)?, machine.text_argument(call, 0)?);
        let from = machine.whole_argument(call, 1, 0.0)?.clamp(0.0, text.len() as f64);
        Ok(text.find(&wanted, from as usize).map_or((-1).into(), Value::from))
    }),
    ("lastIndexOf", 1, |machine, call| {
        let (text, wanted) = (own(machine, call)?, machine.text_argument(call, 0)?);
        let from = machine.number_argument(call, 1)?;
        let Some(last) = text.len().checked_sub(wanted.len()) else { return Ok((-1).into()) };
        let from = if from.is_nan() { last } else { (from.max(0.0) as usize).min(last) };
        Ok((0..=from).rev().find(|at| text.starts_at(&wanted, *at)).map_or((-1).into(), Value::from))
    }),
    ("includes", 1, |machine, call| {
        let (text, wanted) = (own(machine, call)?, plain_argument(machine, call)?);
        let from = machine.whole_argument(call, 1, 0.0)?.clamp(0.0, text.len() as f64);
        Ok(text.find(&wanted, from as usize).is_some().into())
    }),
    ("startsWith", 1, |machine, call| {
        let (text, wanted) = (own(machine, call)?, plain_argument(machine, call)?);
        let from = machine.whole_argument(call, 1, 0.0)?.clamp(0.0, text.len() as f64);
        Ok(text.starts_at(&wanted, from as usize).into())
    }),
    ("endsWith", 1, |machine, call| {
        let (text, wanted) = (own(machine, call)?, plain_argument(machine, call)?);
        let end = machine.whole_argument(call, 1, text.len() as f64)?.clamp(0.0, text.len() as f64) as usize;
        Ok(end.checked_sub(wanted.len()).is_some_and(|start| text.starts_at(&wanted, start)).into())
    }),
    ("slice", 2, |machine, call| {
        let text = own(machine, call)?;
        let (start, end) = range(machine, call, &text)?;
        Ok(text.slice(start, end.max(start)).into())
    }),
    ("substring", 2, |machine, call| {
        let text = own(machine, call)?;
        let len = text.len() as f64;
        let start = machine.whole_argument(call, 0, 0.0)?.clamp(0.0, len) as usize;
        let end = machine.whole_argument(call, 1, len)?.clamp(0.0, len) as usize;
        Ok(text.slice(start.min(end), start.max(end)).into())
    }),
    ("substr", 2, |machine, call| {
        let text = own(machine, call)?;
        let start = machine.place_argument(call, 0, text.len(), 0)?;
        let count = machine.whole_argument(call, 1, text.len() as f64)?.max(0.0) as usize;
        Ok(text.slice(start, start.saturating_add(count)).into())
    }),
    ("toUpperCase", 0, |machine, call| change_case(machine, call, true)),
    ("toLowerCase", 0, |machine, call| change_case(machine, call, false)),
    ("toLocaleUpperCase", 0, |machine, call| change_case(machine, call, true)),
    ("toLocaleLowerCase", 0, |machine, call| change_case(machine, call, false)),
    ("trim", 0, |machine, call| Ok(number::trim(&own(machine, call)?).into())),
    ("trimStart", 0, |machine, call| {
        let text = own(machine, call)?;
        Ok(text.slice(number::trim_start(&text), text.len()).into())
    }),
    ("trimEnd", 0, |machine, call| {
        let text = own(machine, call)?;
        Ok(text.slice(0, number::trim_end(&text)).into())
    }),
    ("padStart", 2, |machine, call| pad(machine, call, true)),
    ("padEnd", 2, |machine, call| pad(machine, call, false)),
    ("repeat", 1, |machine, call| {
        let text = own(machine, call)?;
        let count = machine.whole_argument(call, 0, 0.0)?;
        if count < 0.0 || count * text.len() as f64 > 2e8 {
            let count = number::show(count);
            return Err(machine.range_error(format!("Invalid count value: {count}")));
        }
        machine.room(4 * count as usize * text.len())?;
        let mut out = Builder::default();
        (0..count as usize).for_each(|_| out.add(&text));
        Ok(out.finish().into())
    }),
    ("concat", 1, |machine, call| {
        let mut text = own(machine, call)?;
        for value in machine.arguments(call) {
            text = text.concat(&machine.to_text(&value)?);
        }
        Ok(text.into())
    }),
    ("split", 2, split),
    ("replace", 2, |machine, call| replace(machine, call, false)),
    ("replaceAll", 2, |machine, call| replace(machine, call, true)),
    ("match", 1, |machine, call| {
        let text = own(machine, call)?;
        let object = as_regex(machine, call, "")?;
        let Class::Regex(regex) = &machine.heap[object].class else { return Ok(Value::Null) };
        let regex = regex.clone();
        if !regex.flags.is_global {
            return machine.exec(object, &text);
        }
        let units = text.units();
        let mut all: Vec<Value> = Vec::new();
        let mut from = 0;
        while from <= units.len() {
            let Some(Some((start, end))) = machine.search(&regex, &units, from)?.map(|found| found[0]) else { break };
            all.push(text.slice(start, end).into());
            from = if end == start { end + 1 } else { end };
        }
        machine.set_last_index(object, 0);
        Ok(if all.is_empty() { Value::Null } else { machine.list(all).into() })
    }),
    ("matchAll", 1, |machine, call| {
        let text = own(machine, call)?;
        let object = as_regex(machine, call, "g")?;
        let Class::Regex(regex) = &machine.heap[object].class else { return Ok(Value::Null) };
        let (source, flags, is_global) = (regex.source.clone(), Text::from(&regex.flag_text[..]), regex.flags.is_global);
        if !is_global {
            return Err(machine.type_error("String.prototype.matchAll called with a non-global RegExp argument"));
        }
        // Uma cópia, para não mexer na de quem chamou.
        let regex = machine.new_regex(&source, &flags)?;
        Ok(machine.add(Class::Iterator { over: Over::Matches { regex, text, is_global }, at: 0, walk: Walk::Values }, machine.proto(Proto::ListIterator)).into())
    }),
    ("search", 1, |machine, call| {
        let text = own(machine, call)?;
        let object = as_regex(machine, call, "")?;
        let Class::Regex(regex) = &machine.heap[object].class else { return Ok(Value::Null) };
        let regex = regex.clone();
        let found = machine.search(&regex, &text.units(), 0)?;
        Ok(found.and_then(|found| found[0]).map_or((-1).into(), |(start, _)| start.into()))
    }),
    ("localeCompare", 1, |machine, call| {
        let (left, right) = (own(machine, call)?, machine.text_argument(call, 0)?);
        Ok((dictionary(&left, &right) as i32).into())
    }),
    ("normalize", 0, |machine, call| {
        let text = own(machine, call)?;
        let form = machine.argument(call, 0);
        let is_apart = matches!(form, Value::Text(form) if form.is("NFD") || form.is("NFKD"));
        Ok(normalize(&text, is_apart).into())
    }),
    ("isWellFormed", 0, |machine, call| {
        let text = own(machine, call)?;
        Ok(String::from_utf16(&text.units()).is_ok().into())
    }),
    ("toWellFormed", 0, |machine, call| Ok(own(machine, call)?.show().into())),
];

pub fn install(machine: &mut Machine) {
    let proto = machine.proto(Proto::Text);
    machine.heap[proto].class = Class::Boxed("".into());
    let string = machine.constructor(
        "String",
        1,
        |machine, call| {
            let value = match machine.argument(call, 0) {
                _ if call.count == 0 => "".into(),
                Value::Symbol(key) if call.target.is_none() => machine.preview(&Value::Symbol(key)).into(),
                value => machine.to_text(&value)?,
            };
            if call.target.is_none() { Ok(value.into()) } else { machine.build_class(call, Class::Boxed(value.into()), Proto::Text).map(Value::from) }
        },
        proto,
    );
    machine.set_methods(proto, METHODS);
    for (old, new) in [("trimLeft", "trimStart"), ("trimRight", "trimEnd")] {
        let new = machine.names.intern(&new.into());
        let function = machine.own(proto, new).map_or(Value::Undefined, |property| property.value);
        machine.hide(proto, old, function);
    }
    machine.set_symbol(proto, names::ITERATOR, |machine, call| {
        let text = own(machine, call)?;
        machine.iterate(&text.into())
    });
    machine.set_methods(
        string,
        &[
            ("fromCharCode", 1, |machine, call| {
                let mut out = Builder::default();
                for value in machine.arguments(call) {
                    out.push(crate::js::machine::to_int32(machine.to_number(&value)?) as u16);
                }
                Ok(out.finish().into())
            }),
            ("fromCodePoint", 1, |machine, call| {
                let mut out = Builder::default();
                for value in machine.arguments(call) {
                    let code = machine.to_number(&value)?;
                    if !(0.0..=1114111.0).contains(&code) || code != f64::from(code as u32) {
                        let code = number::show(code);
                        return Err(machine.range_error(format!("Invalid code point {code}")));
                    }
                    out.letter(code as u32);
                }
                Ok(out.finish().into())
            }),
            ("raw", 1, |machine, call| {
                let raw = machine.get_of(&machine.argument(call, 0), names::RAW)?;
                let parts = machine.items(&raw)?;
                let mut out = Builder::default();
                for (at, part) in parts.iter().enumerate() {
                    out.add(&machine.to_text(part)?);
                    if at + 1 < parts.len() && at + 1 < call.count {
                        out.add(&machine.text_argument(call, at + 1)?);
                    }
                }
                Ok(out.finish().into())
            }),
        ],
    );
    regexes(machine);
}

fn regexes(machine: &mut Machine) {
    let proto = machine.proto(Proto::Regex);
    machine.constructor(
        "RegExp",
        2,
        |machine, call| {
            let (source, flags) = (machine.argument(call, 0), machine.argument(call, 1));
            let old = source.object().and_then(|object| if let Class::Regex(regex) = &machine.heap[object].class { Some((regex.source.clone(), Text::from(&regex.flag_text[..]))) } else { None });
            let (source, old_flags) = match old {
                Some((source, flags)) => (source, flags),
                None if source.is_undefined() => ("(?:)".into(), "".into()),
                None => (machine.to_text(&source)?, "".into()),
            };
            let flags = if flags.is_undefined() { old_flags } else { machine.to_text(&flags)? };
            let regex = machine.new_regex(&source, &flags)?;
            if let Some(target) = call.target {
                machine.heap[regex].parent = Some(machine.proto_of(target, Proto::Regex)?);
            }
            Ok(regex.into())
        },
        proto,
    );
    fn own(machine: &mut Machine, call: &Call) -> Answer<(Ref, Rc<Regex>)> {
        if let Value::Object(object) = machine.this(call) {
            if let Class::Regex(regex) = &machine.heap[object].class {
                return Ok((object, regex.clone()));
            }
        }
        Err(machine.type_error("Receiver is not a RegExp"))
    }
    machine.set_methods(
        proto,
        &[
            ("exec", 1, |machine, call| {
                let (object, _) = own(machine, call)?;
                let text = machine.text_argument(call, 0)?;
                machine.exec(object, &text)
            }),
            ("test", 1, |machine, call| {
                let (object, _) = own(machine, call)?;
                let text = machine.text_argument(call, 0)?;
                Ok((!machine.exec(object, &text)?.is_nothing()).into())
            }),
            ("toString", 0, |machine, call| {
                let (_, regex) = own(machine, call)?;
                Ok(format!("/{}/{}", regex.source.show(), regex.flag_text).into())
            }),
            ("compile", 2, |machine, call| Ok(machine.this(call))),
        ],
    );
    machine.set_getters(
        proto,
        &[
            ("source", |machine, call| Ok(own(machine, call)?.1.source.clone().into())),
            ("flags", |machine, call| Ok(own(machine, call)?.1.flag_text.clone().into())),
            ("global", |machine, call| Ok(own(machine, call)?.1.flags.is_global.into())),
            ("ignoreCase", |machine, call| Ok(own(machine, call)?.1.flags.ignores_case.into())),
            ("multiline", |machine, call| Ok(own(machine, call)?.1.flags.is_multiline.into())),
            ("dotAll", |machine, call| Ok(own(machine, call)?.1.flags.dot_all.into())),
            ("unicode", |machine, call| {
                let flags = own(machine, call)?.1.flags;
                Ok((flags.is_unicode && !flags.is_sets).into())
            }),
            ("unicodeSets", |machine, call| Ok(own(machine, call)?.1.flags.is_sets.into())),
            ("sticky", |machine, call| Ok(own(machine, call)?.1.flags.is_sticky.into())),
            ("hasIndices", |machine, call| Ok(own(machine, call)?.1.flags.has_indices.into())),
        ],
    );
    machine.set_symbol(proto, names::REPLACE, |machine, call| {
        let (object, _) = own(machine, call)?;
        let text = machine.text_argument(call, 0)?;
        let change = machine.argument(call, 1);
        let change = if machine.is_function(&change) { change } else { machine.to_text(&change)?.into() };
        replace_regex(machine, object, &text, &change)
    });
}

/// Um grupo encontrado: de onde até onde.
type Found = Vec<Option<(usize, usize)>>;

impl Machine {
    pub fn new_regex(&mut self, source: &Text, flags: &Text) -> Answer<Ref> {
        let known = self.regexes.iter().find(|regex| regex.source == *source && flags.is(&regex.flag_text)).cloned();
        let regex = match known {
            Some(regex) => regex,
            None => {
                let regex = Rc::new(Regex::new(source, flags).map_err(|text| self.error(Proto::SyntaxError, text))?);
                // As aplicações têm mais de 64: cada falha aqui é compilar outra vez.
                if self.regexes.len() >= 512 {
                    self.regexes.remove(0);
                }
                self.regexes.push(regex.clone());
                regex
            }
        };
        let object = self.add(Class::Regex(regex), self.proto(Proto::Regex));
        self.heap[object].properties.set(names::LAST_INDEX, 0.into(), WRITABLE);
        Ok(object)
    }

    fn search(&mut self, regex: &Regex, units: &[u16], from: usize) -> Answer<Option<Found>> {
        regex.exec(units, from).map_err(|text| self.error(Proto::Error, text))
    }

    /// O texto em bocados de 16 bits. Quem parte um texto aos bocados procura muitas vezes no
    /// mesmo: copiá-lo de cada vez fazia o tempo crescer com o quadrado do tamanho.
    fn units_of(&mut self, text: &Text) -> Rc<Vec<u16>> {
        if let Some((_, units)) = self.searched.as_ref().filter(|(known, _)| known.is_same_slice(text)) {
            return units.clone();
        }
        let units = Rc::new(text.units());
        self.searched = Some((text.clone(), units.clone()));
        units
    }

    fn last_index(&mut self, regex: Ref) -> Answer<usize> {
        let last = self.get(regex, names::LAST_INDEX)?;
        Ok(self.to_whole(&last)?.max(0.0) as usize)
    }

    fn set_last_index(&mut self, regex: Ref, last: usize) {
        self.heap[regex].properties.set(names::LAST_INDEX, last.into(), WRITABLE);
    }

    /// Os grupos com nome, num objeto. `undefined` se não houver nenhum.
    fn named_groups(&mut self, regex: &Regex, groups: &[Value]) -> Value {
        if regex.names.is_empty() {
            return Value::Undefined;
        }
        let named = self.object();
        self.heap[named].parent = None;
        for (name, index) in &regex.names {
            let key = self.names.key(name);
            let value = groups.get(index - 1).cloned().unwrap_or_default();
            // Com nomes repetidos fica o que apanhou.
            if !value.is_undefined() || self.heap[named].properties.get(key).is_none() {
                self.heap[named].properties.set(key, value, OPEN);
            }
        }
        named.into()
    }

    /// `regex.exec(texto)`
    pub fn exec(&mut self, object: Ref, text: &Text) -> Answer {
        let Class::Regex(regex) = &self.heap[object].class else { return Ok(Value::Null) };
        let regex = regex.clone();
        let remembers = regex.flags.is_global || regex.flags.is_sticky;
        let from = if remembers { self.last_index(object)? } else { 0 };
        let found = if from > text.len() { None } else { let units = self.units_of(text); self.search(&regex, &units, from)? };
        let Some(found) = found else {
            if remembers {
                self.set_last_index(object, 0);
            }
            return Ok(Value::Null);
        };
        let (start, end) = found[0].unwrap_or((0, 0));
        if remembers {
            self.set_last_index(object, end);
        }
        let groups: Vec<Value> = found.iter().map(|group| group.map_or(Value::Undefined, |(start, end)| text.slice(start, end).into())).collect();
        let named = self.named_groups(&regex, &groups[1..]);
        let list = self.list(groups);
        let properties = [(names::INDEX, start.into()), (names::INPUT, text.clone().into()), (names::GROUPS, named)];
        for (key, value) in properties {
            self.heap[list].properties.set(key, value, OPEN);
        }
        if regex.flags.has_indices {
            let pairs: Vec<Value> = found.iter().map(|group| group.map_or(Value::Undefined, |(start, end)| self.list(Vec::from([start.into(), end.into()])).into())).collect();
            let all: Vec<Value> = pairs;
            let named = self.named_groups(&regex, &all[1..]);
            let pairs = self.list(all);
            self.heap[pairs].properties.set(names::GROUPS, named, OPEN);
            self.set_named(list, "indices", pairs);
        }
        Ok(list.into())
    }
}
