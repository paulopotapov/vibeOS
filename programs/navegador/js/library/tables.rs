//! `Map`, `Set` e os primos deles, e os iteradores.

use alloc::format;
use super::*;

/// A tabela do `this`, se for desta espécie.
macro_rules! table {
    ($machine:expr, $call:expr, $($class:ident)|+) => {{
        let this = $machine.this($call).object();
        let is_one = this.is_some_and(|this| matches!($machine.heap[this].class, $(Class::$class(_))|+));
        let Some(this) = this.filter(|_| is_one) else { return Err($machine.type_error("Method called on incompatible receiver")) };
        match &mut $machine.heap[this].class {
            $(Class::$class(table))|+ => (this, table),
            _ => return Ok(Value::Undefined),
        }
    }};
}

/// Enche uma tabela nova com o que se deu ao `new`.
fn fill(machine: &mut Machine, call: &Call, object: Ref, is_pairs: bool) -> Answer {
    let source = machine.argument(call, 0);
    if source.is_nothing() {
        return Ok(object.into());
    }
    machine.each(&source, |machine, value| {
        let (key, value) = if is_pairs {
            if value.object().is_none() {
                let what = machine.preview(&value);
                return Err(machine.type_error(format!("Iterator value {what} is not an entry object")));
            }
            (machine.get_of(&value, Key::at(0))?, machine.get_of(&value, Key::at(1))?)
        } else {
            (value.clone(), value)
        };
        if let Class::Map(table) | Class::Set(table) | Class::WeakMap(table) | Class::WeakSet(table) = &mut machine.heap[object].class {
            table.set(clean(key), value);
        }
        Ok(true)
    })?;
    Ok(object.into())
}

/// `-0` e `0` são a mesma chave.
fn clean(key: Value) -> Value {
    match key {
        Value::Number(number) => (number + 0.0).into(),
        key => key,
    }
}

fn walk(machine: &mut Machine, call: &Call, walk: Walk) -> Answer {
    let (table, _) = table!(machine, call, Map | Set);
    Ok(machine.add(Class::Iterator { over: Over::Table(table), at: 0, walk }, machine.proto(Proto::ListIterator)).into())
}

fn for_each(machine: &mut Machine, call: &Call) -> Answer {
    let (function, this) = (machine.argument(call, 0), machine.argument(call, 1));
    machine.need_function(&function)?;
    let (table, _) = table!(machine, call, Map | Set);
    let mut at = 0;
    loop {
        let pair = match &machine.heap[table].class {
            Class::Map(table) | Class::Set(table) => table.all.get(at).cloned(),
            _ => None,
        };
        let Some((key, value)) = pair else { return Ok(Value::Undefined) };
        at += 1;
        if !matches!(key, Value::Empty) {
            machine.call(&function, &this, &[value, key, table.into()])?;
        }
    }
}

const COMMON: Methods = &[
    ("has", 1, |machine, call| {
        let key = clean(machine.argument(call, 0));
        let (_, table) = table!(machine, call, Map | Set | WeakMap | WeakSet);
        Ok(table.find(&key).is_some().into())
    }),
    ("delete", 1, |machine, call| {
        let key = clean(machine.argument(call, 0));
        let (_, table) = table!(machine, call, Map | Set | WeakMap | WeakSet);
        Ok(table.remove(&key).into())
    }),
];

const BIG: Methods = &[
    ("clear", 0, |machine, call| {
        let (_, table) = table!(machine, call, Map | Set);
        table.clear();
        Ok(Value::Undefined)
    }),
    ("forEach", 1, for_each),
    ("entries", 0, |machine, call| walk(machine, call, Walk::Entries)),
];

const MAPS: Methods = &[
    ("get", 1, |machine, call| {
        let key = clean(machine.argument(call, 0));
        let (_, table) = table!(machine, call, Map | WeakMap);
        Ok(table.get(&key).cloned().unwrap_or_default())
    }),
    ("set", 2, |machine, call| {
        let (key, value) = (clean(machine.argument(call, 0)), machine.argument(call, 1));
        let (_, table) = table!(machine, call, Map | WeakMap);
        table.set(key, value);
        machine.heap.fresh += 1;
        Ok(machine.this(call))
    }),
];

const SETS: Methods = &[("add", 1, |machine, call| {
    let key = clean(machine.argument(call, 0));
    let (_, table) = table!(machine, call, Set | WeakSet);
    table.set(key.clone(), key);
    machine.heap.fresh += 1;
    Ok(machine.this(call))
})];

pub fn install(machine: &mut Machine) {
    let all: [(&str, Proto, Native); 4] = [
        ("Map", Proto::Map, |machine, call| {
            machine.need_new(call, "Map")?;
            let map = machine.build_class(call, Class::Map(Table::default()), Proto::Map)?;
            fill(machine, call, map, true)
        }),
        ("Set", Proto::Set, |machine, call| {
            machine.need_new(call, "Set")?;
            let set = machine.build_class(call, Class::Set(Table::default()), Proto::Set)?;
            fill(machine, call, set, false)
        }),
        ("WeakMap", Proto::WeakMap, |machine, call| {
            machine.need_new(call, "WeakMap")?;
            let map = machine.build_class(call, Class::WeakMap(Table::default()), Proto::WeakMap)?;
            fill(machine, call, map, true)
        }),
        ("WeakSet", Proto::WeakSet, |machine, call| {
            machine.need_new(call, "WeakSet")?;
            let set = machine.build_class(call, Class::WeakSet(Table::default()), Proto::WeakSet)?;
            fill(machine, call, set, false)
        }),
    ];
    for (name, proto, function) in all {
        let is_map = matches!(proto, Proto::Map | Proto::WeakMap);
        let is_big = matches!(proto, Proto::Map | Proto::Set);
        let proto = machine.proto(proto);
        let constructor = machine.constructor(name, 0, function, proto);
        machine.set_methods(proto, COMMON);
        machine.set_methods(proto, if is_map { MAPS } else { SETS });
        machine.set_tag(proto, name);
        if !is_big {
            continue;
        }
        machine.set_methods(proto, BIG);
        machine.set_getters(
            proto,
            &[("size", |machine, call| {
                let (_, table) = table!(machine, call, Map | Set);
                Ok(table.count.into())
            })],
        );
        machine.set_getter(constructor, names::SPECIES, |machine, call| Ok(machine.this(call)));
        let values = machine.names.intern(&"values".into());
        let keys = machine.names.intern(&"keys".into());
        let give_values = machine.native(values, 0, |machine, call| walk(machine, call, Walk::Values), Vec::new());
        machine.heap[proto].properties.set(values, give_values.into(), HIDDEN);
        if is_map {
            let give_keys = machine.native(keys, 0, |machine, call| walk(machine, call, Walk::Keys), Vec::new());
            machine.heap[proto].properties.set(keys, give_keys.into(), HIDDEN);
            let entries = machine.names.intern(&"entries".into());
            let entries = machine.own(proto, entries).map_or(Value::Undefined, |property| property.value);
            machine.heap[proto].properties.set(names::ITERATOR, entries, HIDDEN);
        } else {
            // Num conjunto, percorrer nomes ou valores é a mesma função.
            machine.heap[proto].properties.set(keys, give_values.into(), HIDDEN);
            machine.heap[proto].properties.set(names::ITERATOR, give_values.into(), HIDDEN);
        }
    }

    let iterator = machine.proto(Proto::Iterator);
    machine.set_symbol(iterator, names::ITERATOR, |machine, call| Ok(machine.this(call)));
    let list_iterator = machine.proto(Proto::ListIterator);
    machine.set_methods(
        list_iterator,
        &[("next", 0, |machine, call| {
            let Value::Object(this) = machine.this(call) else { return Err(machine.type_error("not an iterator")) };
            let value = machine.next_of(this)?;
            let is_done = value.is_none();
            Ok(machine.answer(value.unwrap_or_default(), is_done))
        })],
    );
    machine.set_tag(list_iterator, "Array Iterator");

    let generator = machine.proto(Proto::Generator);
    fn resume(machine: &mut Machine, call: &Call, how: Resume) -> Answer {
        let Value::Object(this) = machine.this(call) else { return Err(machine.type_error("next method called on incompatible receiver")) };
        let (value, is_done) = machine.resume_generator(this, how, machine.argument(call, 0))?;
        Ok(machine.answer(value, is_done))
    }
    machine.set_methods(
        generator,
        &[
            ("next", 1, |machine, call| resume(machine, call, Resume::Next)),
            ("return", 1, |machine, call| resume(machine, call, Resume::Return)),
            ("throw", 1, |machine, call| resume(machine, call, Resume::Throw)),
        ],
    );
    machine.set_tag(generator, "Generator");

    let generator = machine.proto(Proto::AsyncGenerator);
    fn request(machine: &mut Machine, call: &Call, how: Resume) -> Answer {
        let Value::Object(this) = machine.this(call) else { return Err(machine.type_error("next method called on incompatible receiver")) };
        machine.request(this, how, machine.argument(call, 0))
    }
    machine.set_methods(
        generator,
        &[
            ("next", 1, |machine, call| request(machine, call, Resume::Next)),
            ("return", 1, |machine, call| request(machine, call, Resume::Return)),
            ("throw", 1, |machine, call| request(machine, call, Resume::Throw)),
        ],
    );
    machine.set_symbol(generator, names::ASYNC_ITERATOR, |machine, call| Ok(machine.this(call)));
    machine.set_tag(generator, "AsyncGenerator");
}
