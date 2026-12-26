//! `Array`.

use alloc::format;
use alloc::vec::Vec;
use core::cmp::Ordering;

use super::*;
use crate::js::machine::Machine;

/// Uma volta por cada posição que existe. A ação responde `Some` para acabar já.
fn walk<T>(machine: &mut Machine, call: &Call, is_back: bool, mut action: impl FnMut(&mut Machine, usize, Value) -> Answer<Option<T>>) -> Answer<Option<T>> {
    let object = machine.to_object(&machine.this(call))?;
    let length = machine.length(object)?;
    for step in 0..length {
        let at = if is_back { length - 1 - step } else { step };
        if let Some(value) = machine.item(object, at)? {
            if let Some(result) = action(machine, at, value)? {
                return Ok(Some(result));
            }
        }
    }
    Ok(None)
}

/// Igual, mas a chamar a função que veio como primeiro argumento.
fn each<T>(machine: &mut Machine, call: &Call, mut action: impl FnMut(&mut Machine, usize, Value, Value) -> Answer<Option<T>>) -> Answer<Option<T>> {
    let (function, this) = (machine.argument(call, 0), machine.argument(call, 1));
    machine.need_function(&function)?;
    let object = Value::from(machine.to_object(&machine.this(call))?);
    walk(machine, call, false, |machine, at, value| {
        let result = machine.call(&function, &this, &[value.clone(), at.into(), object.clone()])?;
        action(machine, at, value, result)
    })
}

/// `find` e companhia: aqui os lugares vazios também contam.
fn find(machine: &mut Machine, call: &Call, is_back: bool) -> Answer<Option<(usize, Value)>> {
    let (function, this) = (machine.argument(call, 0), machine.argument(call, 1));
    machine.need_function(&function)?;
    let object = machine.to_object(&machine.this(call))?;
    let length = machine.length(object)?;
    for step in 0..length {
        let at = if is_back { length - 1 - step } else { step };
        let value = machine.get(object, Key::at(at as u32))?;
        if machine.call(&function, &this, &[value.clone(), at.into(), object.into()])?.is_true() {
            return Ok(Some((at, value)));
        }
    }
    Ok(None)
}

fn reduce(machine: &mut Machine, call: &Call, is_back: bool) -> Answer {
    let function = machine.argument(call, 0);
    machine.need_function(&function)?;
    let object = Value::from(machine.to_object(&machine.this(call))?);
    let mut total = (call.count > 1).then(|| machine.argument(call, 1));
    // O total fica na pilha, para o lixo não o levar.
    let slot = machine.stack.len();
    machine.stack.push(total.clone().unwrap_or_default());
    walk(machine, call, is_back, |machine, at, value| {
        let new = match total.take() {
            Some(total) => machine.call(&function, &Value::Undefined, &[total, value, at.into(), object.clone()])?,
            None => value,
        };
        machine.stack[slot] = new.clone();
        total = Some(new);
        Ok(None::<()>)
    })?;
    total.ok_or_else(|| machine.type_error("Reduce of empty array with no initial value"))
}

/// Ordena sem trocar a ordem dos que são iguais. A comparação pode queixar-se a meio.
pub fn sort<T: Clone>(items: &mut [T], compare: &mut impl FnMut(&T, &T) -> Answer<Ordering>) -> Answer<()> {
    let count = items.len();
    if count <= 8 {
        for from in 1..count {
            let mut at = from;
            while at > 0 && compare(&items[at - 1], &items[at])?.is_gt() {
                items.swap(at - 1, at);
                at -= 1;
            }
        }
        return Ok(());
    }
    let (left, right) = items.split_at_mut(count / 2);
    sort(left, compare)?;
    sort(right, compare)?;
    if !compare(&left[left.len() - 1], &right[0])?.is_gt() {
        return Ok(());
    }
    let mut joined = Vec::with_capacity(count);
    let (mut first, mut second) = (0, 0);
    while first < left.len() && second < right.len() {
        if compare(&left[first], &right[second])?.is_gt() {
            joined.push(right[second].clone());
            second += 1;
        } else {
            joined.push(left[first].clone());
            first += 1;
        }
    }
    joined.extend_from_slice(&left[first..]);
    joined.extend_from_slice(&right[second..]);
    items.clone_from_slice(&joined);
    Ok(())
}

/// Os valores da lista por ordem, com os `undefined` no fim.
fn sorted(machine: &mut Machine, object: Ref, function: &Value) -> Answer<Vec<Value>> {
    let length = machine.length(object)?;
    let mut all = Vec::with_capacity(length);
    for at in 0..length {
        if let Some(value) = machine.item(object, at)? {
            all.push(value);
        }
    }
    // Uma cópia onde o lixo não chega, porque a função pode mexer na lista.
    machine.list(all.clone());
    let (mut all, missing): (Vec<Value>, Vec<Value>) = all.into_iter().partition(|value| !value.is_undefined());
    if function.is_undefined() {
        let mut texts = Vec::with_capacity(all.len());
        for value in &all {
            texts.push((machine.to_text(value)?, value.clone()));
        }
        sort(&mut texts, &mut |(left, _), (right, _)| Ok(left.cmp(right)))?;
        all = texts.into_iter().map(|(_, value)| value).collect();
    } else {
        machine.need_function(function)?;
        sort(&mut all, &mut |left, right| {
            let order = machine.call(function, &Value::Undefined, &[left.clone(), right.clone()])?;
            let order = machine.to_number(&order)?;
            Ok(if order > 0.0 { Ordering::Greater } else { Ordering::Less })
        })?;
    }
    all.extend(missing);
    Ok(all)
}

/// Escreve isto por cima da lista toda.
fn overwrite(machine: &mut Machine, object: Ref, items: Vec<Value>) -> Answer<()> {
    let inside = &mut machine.heap[object];
    if inside.is_frozen {
        return Err(machine.type_error("Cannot assign to read only property '0' of object '[object Array]'"));
    }
    if let Class::Array(old) = &mut inside.class {
        // Os lugares vazios ficam no fim.
        let length = old.len();
        *old = items;
        old.resize(length, Value::Empty);
        return Ok(());
    }
    for (at, value) in items.into_iter().enumerate() {
        machine.put(&object.into(), Key::at(at as u32), value, true)?;
    }
    Ok(())
}

fn flatten(machine: &mut Machine, source: &[Value], depth: f64, out: &mut Vec<Value>) {
    for value in source {
        let inside = value.object().and_then(|object| match &machine.heap[object].class {
            Class::Array(items) if depth >= 1.0 => Some(items.clone()),
            _ => None,
        });
        match inside {
            Some(items) => flatten(machine, &items, depth - 1.0, out),
            None if matches!(value, Value::Empty) => {}
            None => out.push(value.clone()),
        }
    }
}

/// O que `splice` tira e põe: de onde, quantos saem, e o que entra.
fn cut(machine: &mut Machine, call: &Call, length: usize) -> Answer<(usize, usize, Vec<Value>)> {
    let start = machine.place_argument(call, 0, length, 0)?;
    let count = match call.count {
        0 => 0.0,
        1 => (length - start) as f64,
        _ => machine.whole_argument(call, 1, 0.0)?.clamp(0.0, (length - start) as f64),
    };
    Ok((start, count as usize, machine.arguments(call).into_iter().skip(2).collect()))
}

fn refuse_frozen(machine: &mut Machine, object: Ref) -> Answer<()> {
    if machine.heap[object].is_closed {
        return Err(machine.type_error("Cannot add property, object is not extensible"));
    }
    Ok(())
}

pub fn iterator(machine: &mut Machine, call: &Call, walk: Walk) -> Answer {
    let object = machine.to_object(&machine.this(call))?;
    Ok(machine.add(Class::Iterator { over: Over::List(object.into()), at: 0, walk }, machine.proto(Proto::ListIterator)).into())
}

pub fn join(machine: &mut Machine, object: Ref, separator: &Text) -> Answer<Text> {
    // Uma lista dentro de si própria não se escreve.
    if machine.joining.contains(&object) {
        return Ok("".into());
    }
    machine.joining.push(object);
    let length = machine.length(object)?;
    let mut out = crate::js::text::Builder::default();
    let mut result = Ok(());
    for at in 0..length {
        if at > 0 {
            out.add(separator);
        }
        if at % 1024 == 0 {
            if let Err(thrown) = machine.room(4 * out.len() + (1 << 20)) {
                result = Err(thrown);
                break;
            }
        }
        let text = machine.get(object, Key::at(at as u32)).and_then(|value| if value.is_nothing() { Ok(None) } else { machine.to_text(&value).map(Some) });
        match text {
            Ok(text) => text.iter().for_each(|text| out.add(text)),
            Err(thrown) => {
                result = Err(thrown);
                break;
            }
        }
    }
    machine.joining.pop();
    result.map(|()| out.finish())
}

impl Machine {
    /// O que está nesta posição, ou `None` se for um lugar vazio.
    fn item(&mut self, object: Ref, at: usize) -> Answer<Option<Value>> {
        let key = Key::at(at as u32);
        if let Class::Array(items) = &self.heap[object].class {
            match items.get(at) {
                Some(Value::Empty) | None => {}
                Some(value) => return Ok(Some(value.clone())),
            }
        }
        if self.has(object, key)? { self.get(object, key).map(Some) } else { Ok(None) }
    }
}

const METHODS: Methods = &[
    ("push", 1, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        refuse_frozen(machine, object)?;
        let all = machine.arguments(call);
        if let Class::Array(items) = &mut machine.heap[object].class {
            items.extend(all);
            return Ok(items.len().into());
        }
        let mut length = machine.length(object)?;
        for value in all {
            machine.put(&object.into(), Key::at(length as u32), value, true)?;
            length += 1;
        }
        machine.put(&object.into(), names::LENGTH, length.into(), true)?;
        Ok(length.into())
    }),
    ("pop", 0, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        refuse_frozen(machine, object)?;
        if let Class::Array(items) = &mut machine.heap[object].class {
            return Ok(items.pop().filter(|item| !matches!(item, Value::Empty)).unwrap_or_default());
        }
        let length = machine.length(object)?;
        let Some(last) = length.checked_sub(1) else { return Ok(Value::Undefined) };
        let value = machine.get(object, Key::at(last as u32))?;
        machine.delete(object, Key::at(last as u32))?;
        machine.put(&object.into(), names::LENGTH, last.into(), true)?;
        Ok(value)
    }),
    ("shift", 0, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        refuse_frozen(machine, object)?;
        if let Class::Array(items) = &mut machine.heap[object].class {
            let first = if items.is_empty() { Value::Undefined } else { items.remove(0) };
            return Ok(if matches!(first, Value::Empty) { Value::Undefined } else { first });
        }
        let mut items = machine.items(&object.into())?;
        let first = if items.is_empty() { Value::Undefined } else { items.remove(0) };
        machine.delete(object, Key::at(items.len() as u32))?;
        machine.put(&object.into(), names::LENGTH, items.len().into(), true)?;
        overwrite(machine, object, items)?;
        Ok(first)
    }),
    ("unshift", 1, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        refuse_frozen(machine, object)?;
        let mut all = machine.arguments(call);
        if let Class::Array(items) = &mut machine.heap[object].class {
            items.splice(0..0, all);
            return Ok(items.len().into());
        }
        all.extend(machine.items(&object.into())?);
        let length = all.len();
        overwrite(machine, object, all)?;
        machine.put(&object.into(), names::LENGTH, length.into(), true)?;
        Ok(length.into())
    }),
    ("splice", 2, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        refuse_frozen(machine, object)?;
        let length = machine.length(object)?;
        let (start, count, new) = cut(machine, call, length)?;
        if let Class::Array(items) = &mut machine.heap[object].class {
            let removed = items.splice(start..start + count, new).collect();
            return Ok(machine.list(removed).into());
        }
        let mut items = machine.items(&object.into())?;
        let removed: Vec<Value> = items.splice(start..start + count, new).collect();
        for at in items.len()..length {
            machine.delete(object, Key::at(at as u32))?;
        }
        machine.put(&object.into(), names::LENGTH, items.len().into(), true)?;
        overwrite(machine, object, items)?;
        Ok(machine.list(removed).into())
    }),
    ("slice", 2, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        let length = machine.length(object)?;
        let (start, end) = (machine.place_argument(call, 0, length, 0)?, machine.place_argument(call, 1, length, length)?);
        let end = end.max(start);
        if let Class::Array(items) = &machine.heap[object].class {
            let part = items.get(start..end).unwrap_or(&[]).to_vec();
            return Ok(machine.list(part).into());
        }
        let part = (start..end).map(|at| machine.get(object, Key::at(at as u32))).collect::<Answer<Vec<Value>>>()?;
        Ok(machine.list(part).into())
    }),
    ("concat", 1, |machine, call| {
        let mut all = Vec::new();
        let first = machine.to_object(&machine.this(call))?;
        for value in core::iter::once(first.into()).chain(machine.arguments(call)) {
            if let Value::Object(object) = value {
                let choice = machine.get(object, names::IS_CONCAT_SPREADABLE)?;
                if let Class::Array(items) = &machine.heap[object].class {
                    if choice.is_undefined() || choice.is_true() {
                        all.extend_from_slice(items);
                        continue;
                    }
                } else if choice.is_true() {
                    all.extend(machine.items(&value)?);
                    continue;
                }
            }
            all.push(value);
        }
        Ok(machine.list(all).into())
    }),
    ("join", 1, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        let separator = match machine.argument(call, 0) {
            Value::Undefined => ",".into(),
            value => machine.to_text(&value)?,
        };
        join(machine, object, &separator).map(Value::from)
    }),
    ("toString", 0, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        join(machine, object, &",".into()).map(Value::from)
    }),
    ("toLocaleString", 0, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        join(machine, object, &",".into()).map(Value::from)
    }),
    ("reverse", 0, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        let mut items = match &machine.heap[object].class {
            Class::Array(items) => items.clone(),
            _ => machine.items(&object.into())?,
        };
        items.reverse();
        overwrite(machine, object, items)?;
        Ok(object.into())
    }),
    ("indexOf", 1, |machine, call| {
        let wanted = machine.argument(call, 0);
        let object = machine.to_object(&machine.this(call))?;
        let length = machine.length(object)?;
        let start = machine.place_argument(call, 1, length, 0)?;
        for at in start..length {
            if machine.item(object, at)?.is_some_and(|value| same(&value, &wanted)) {
                return Ok(at.into());
            }
        }
        Ok((-1).into())
    }),
    ("lastIndexOf", 1, |machine, call| {
        let wanted = machine.argument(call, 0);
        let object = machine.to_object(&machine.this(call))?;
        let length = machine.length(object)?;
        let start = machine.whole_argument(call, 1, length as f64 - 1.0)?;
        let start = if start < 0.0 { start + length as f64 } else { start.min(length as f64 - 1.0) };
        for at in (0..(start + 1.0).max(0.0) as usize).rev() {
            if machine.item(object, at)?.is_some_and(|value| same(&value, &wanted)) {
                return Ok(at.into());
            }
        }
        Ok((-1).into())
    }),
    ("includes", 1, |machine, call| {
        let wanted = machine.argument(call, 0);
        let object = machine.to_object(&machine.this(call))?;
        let length = machine.length(object)?;
        for at in machine.place_argument(call, 1, length, 0)?..length {
            if same_or_nan(&machine.get(object, Key::at(at as u32))?, &wanted) {
                return Ok(true.into());
            }
        }
        Ok(false.into())
    }),
    ("forEach", 1, |machine, call| {
        each(machine, call, |_, _, _, _| Ok(None::<()>))?;
        Ok(Value::Undefined)
    }),
    ("map", 1, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        let length = machine.length(object)?;
        let list = machine.list(alloc::vec![Value::Empty; length]);
        each(machine, call, |machine, at, _, result| {
            if let Class::Array(items) = &mut machine.heap[list].class {
                items[at] = result;
            }
            Ok(None::<()>)
        })?;
        Ok(list.into())
    }),
    ("filter", 1, |machine, call| {
        let list = machine.list(Vec::new());
        each(machine, call, |machine, _, value, result| {
            if result.is_true() {
                machine.push_to(list, value);
            }
            Ok(None::<()>)
        })?;
        Ok(list.into())
    }),
    ("some", 1, |machine, call| Ok(each(machine, call, |_, _, _, result| Ok(result.is_true().then_some(())))?.is_some().into())),
    ("every", 1, |machine, call| Ok(each(machine, call, |_, _, _, result| Ok((!result.is_true()).then_some(())))?.is_none().into())),
    ("find", 1, |machine, call| Ok(find(machine, call, false)?.map_or(Value::Undefined, |(_, value)| value))),
    ("findIndex", 1, |machine, call| Ok(find(machine, call, false)?.map_or((-1).into(), |(at, _)| at.into()))),
    ("findLast", 1, |machine, call| Ok(find(machine, call, true)?.map_or(Value::Undefined, |(_, value)| value))),
    ("findLastIndex", 1, |machine, call| Ok(find(machine, call, true)?.map_or((-1).into(), |(at, _)| at.into()))),
    ("reduce", 1, |machine, call| reduce(machine, call, false)),
    ("reduceRight", 1, |machine, call| reduce(machine, call, true)),
    ("sort", 1, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        let all = sorted(machine, object, &machine.argument(call, 0))?;
        overwrite(machine, object, all)?;
        Ok(object.into())
    }),
    ("toSorted", 1, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        let all = sorted(machine, object, &machine.argument(call, 0))?;
        Ok(machine.list(all).into())
    }),
    ("toReversed", 0, |machine, call| {
        let mut items = machine.items(&machine.this(call))?;
        items.reverse();
        Ok(machine.list(items).into())
    }),
    ("toSpliced", 2, |machine, call| {
        let mut items = machine.items(&machine.this(call))?;
        let (start, count, new) = cut(machine, call, items.len())?;
        items.splice(start..start + count, new);
        Ok(machine.list(items).into())
    }),
    ("with", 2, |machine, call| {
        let mut items = machine.items(&machine.this(call))?;
        let at = machine.whole_argument(call, 0, 0.0)?;
        let at = if at < 0.0 { at + items.len() as f64 } else { at };
        if at < 0.0 || at >= items.len() as f64 {
            return Err(machine.range_error("Invalid index"));
        }
        items[at as usize] = machine.argument(call, 1);
        Ok(machine.list(items).into())
    }),
    ("at", 1, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        let length = machine.length(object)? as f64;
        let at = machine.whole_argument(call, 0, 0.0)?;
        let at = if at < 0.0 { at + length } else { at };
        if at < 0.0 || at >= length { Ok(Value::Undefined) } else { machine.get(object, Key::at(at as u32)) }
    }),
    ("fill", 1, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        let length = machine.length(object)?;
        let (start, end) = (machine.place_argument(call, 1, length, 0)?, machine.place_argument(call, 2, length, length)?);
        let value = machine.argument(call, 0);
        for at in start..end {
            machine.put(&object.into(), Key::at(at as u32), value.clone(), true)?;
        }
        Ok(object.into())
    }),
    ("copyWithin", 2, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        let length = machine.length(object)?;
        let to = machine.place_argument(call, 0, length, 0)?;
        let (start, end) = (machine.place_argument(call, 1, length, 0)?, machine.place_argument(call, 2, length, length)?);
        let part = (start..end).map(|at| machine.get(object, Key::at(at as u32))).collect::<Answer<Vec<Value>>>()?;
        for (at, value) in (to..length).zip(part) {
            machine.put(&object.into(), Key::at(at as u32), value, true)?;
        }
        Ok(object.into())
    }),
    ("flat", 0, |machine, call| {
        let depth = machine.whole_argument(call, 0, 1.0)?;
        let object = machine.to_object(&machine.this(call))?;
        let items = match &machine.heap[object].class {
            Class::Array(items) => items.clone(),
            _ => machine.items(&object.into())?,
        };
        let mut out = Vec::new();
        flatten(machine, &items, depth, &mut out);
        Ok(machine.list(out).into())
    }),
    ("flatMap", 1, |machine, call| {
        let list = machine.list(Vec::new());
        each(machine, call, |machine, _, _, result| {
            let mut out = Vec::new();
            flatten(machine, &[result], 1.0, &mut out);
            if let Class::Array(items) = &mut machine.heap[list].class {
                items.extend(out);
            }
            Ok(None::<()>)
        })?;
        Ok(list.into())
    }),
    ("keys", 0, |machine, call| iterator(machine, call, Walk::Keys)),
    ("entries", 0, |machine, call| iterator(machine, call, Walk::Entries)),
    ("values", 0, |machine, call| iterator(machine, call, Walk::Values)),
];

/// Os que também servem às listas de números.
pub const SHARED: [&str; 19] = [
    "join", "indexOf", "lastIndexOf", "includes", "forEach", "some", "every", "find", "findIndex", "findLast", "findLastIndex", "reduce", "reduceRight", "at",
    "fill", "copyWithin", "reverse", "keys", "entries",
];

pub fn install(machine: &mut Machine) {
    let proto = machine.proto(Proto::Array);
    machine.heap[proto].class = Class::Array(Vec::new());
    let array = machine.constructor(
        "Array",
        1,
        |machine, call| {
            let list = machine.build_class(call, Class::Array(Vec::new()), Proto::Array)?;
            match (call.count, machine.argument(call, 0)) {
                (1, Value::Number(length)) => drop(machine.set_length(list, length)?),
                _ => machine.heap[list].class = Class::Array(machine.arguments(call)),
            }
            Ok(list.into())
        },
        proto,
    );
    machine.set_methods(proto, METHODS);
    let values = machine.names.intern(&"values".into());
    if let Some(Value::Object(values)) = machine.own(proto, values).map(|property| property.value) {
        machine.list_values = values;
        machine.heap[proto].properties.set(names::ITERATOR, values.into(), HIDDEN);
    }
    machine.set_methods(
        array,
        &[
            ("isArray", 1, |machine, call| {
                let mut value = machine.argument(call, 0);
                while let Value::Object(object) = value {
                    match &machine.heap[object].class {
                        Class::Proxy { target, .. } => value = (*target).into(),
                        class => return Ok(matches!(class, Class::Array(_)).into()),
                    }
                }
                Ok(false.into())
            }),
            ("of", 0, |machine, call| Ok(machine.list(machine.arguments(call)).into())),
            ("from", 1, |machine, call| {
                let (source, function, this) = (machine.argument(call, 0), machine.argument(call, 1), machine.argument(call, 2));
                if source.is_nothing() {
                    let what = machine.preview(&source);
                    return Err(machine.type_error(format!("{what} is not iterable")));
                }
                if !function.is_undefined() {
                    machine.need_function(&function)?;
                }
                let map = |machine: &mut Machine, value: Value, at: usize| if function.is_undefined() { Ok(value) } else { machine.call(&function, &this, &[value, at.into()]) };
                let list = machine.list(Vec::new());
                if !machine.get_of(&source, names::ITERATOR)?.is_nothing() {
                    let mut at = 0;
                    machine.each(&source, |machine, value| {
                        machine.room_for_item(at)?;
                        let value = map(machine, value, at)?;
                        machine.push_to(list, value);
                        at += 1;
                        Ok(true)
                    })?;
                } else {
                    for (at, value) in machine.items(&source)?.into_iter().enumerate() {
                        let value = map(machine, value, at)?;
                        machine.push_to(list, value);
                    }
                }
                Ok(list.into())
            }),
        ],
    );
    machine.set_getter(array, names::SPECIES, |machine, call| Ok(machine.this(call)));
}
