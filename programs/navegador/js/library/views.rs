//! `ArrayBuffer` e as listas de números, como `Uint8Array`.

use super::*;

const KINDS: [(&str, Number); 9] = [
    ("Int8Array", Number::Int8),
    ("Uint8Array", Number::Uint8),
    ("Uint8ClampedArray", Number::Clamped),
    ("Int16Array", Number::Int16),
    ("Uint16Array", Number::Uint16),
    ("Int32Array", Number::Int32),
    ("Uint32Array", Number::Uint32),
    ("Float32Array", Number::Float32),
    ("Float64Array", Number::Float64),
];

const LARGEST: f64 = 32e6;

fn new_buffer(machine: &mut Machine, size: f64) -> Answer<Ref> {
    if !(0.0..=LARGEST).contains(&size) {
        return Err(machine.range_error("Array buffer allocation failed"));
    }
    machine.room(size as usize)?;
    machine.heap.fresh += size as usize / 64;
    Ok(machine.add(Class::Buffer(alloc::vec![0; size as usize]), machine.proto(Proto::Buffer)))
}

impl Machine {
    /// Uma lista de bytes com isto dentro.
    pub fn bytes(&mut self, bytes: Vec<u8>) -> Ref {
        let len = bytes.len();
        self.heap.fresh += len / 64;
        let buffer = self.add(Class::Buffer(bytes), self.proto(Proto::Buffer));
        self.add(Class::View { buffer, kind: Number::Uint8, start: 0, len }, self.known[Proto::Int8 as usize + 1])
    }

    /// Os bytes de um `ArrayBuffer` ou de uma lista por cima de um.
    pub fn read_bytes(&self, value: &Value) -> Option<Vec<u8>> {
        let object = value.object()?;
        let (buffer, start, len) = match &self.heap[object].class {
            Class::Buffer(bytes) => return Some(bytes.clone()),
            Class::View { buffer, kind, start, len } => (*buffer, *start, len * kind.size()),
            _ => return None,
        };
        match &self.heap[buffer].class {
            Class::Buffer(bytes) => bytes.get(start..start + len).map(<[u8]>::to_vec),
            _ => None,
        }
    }
}

fn parts(machine: &mut Machine, call: &Call) -> Answer<(Ref, Ref, Number, usize, usize)> {
    if let Value::Object(this) = machine.this(call) {
        if let Class::View { buffer, kind, start, len } = machine.heap[this].class {
            return Ok((this, buffer, kind, start, len));
        }
    }
    Err(machine.type_error("this is not a typed array."))
}

/// Outra lista da mesma espécie, com estes números.
fn same_kind(machine: &mut Machine, kind: Number, numbers: &[f64]) -> Answer {
    let buffer = new_buffer(machine, (numbers.len() * kind.size()) as f64)?;
    let place = KINDS.iter().position(|(_, other)| *other == kind).unwrap_or(0);
    let parent = machine.known[Proto::Int8 as usize + place];
    let view = machine.add(Class::View { buffer, kind, start: 0, len: numbers.len() }, parent);
    numbers.iter().enumerate().for_each(|(at, number)| machine.view_set(view, at, *number));
    Ok(view.into())
}

fn numbers(machine: &Machine, view: Ref, len: usize) -> Vec<f64> {
    (0..len).filter_map(|at| machine.view_get(view, at)).collect()
}

fn make(machine: &mut Machine, call: &Call, place: usize) -> Answer {
    let (name, kind) = KINDS[place];
    let target = machine.need_new(call, name)?;
    let default = machine.known[Proto::Int8 as usize + place];
    let parent = machine.get(target, names::PROTOTYPE)?.object().unwrap_or(default);
    let source = machine.argument(call, 0);
    if let Value::Object(object) = source {
        if let Class::Buffer(bytes) = &machine.heap[object].class {
            let whole = bytes.len();
            let start = machine.whole_argument(call, 1, 0.0)?.max(0.0) as usize;
            let rest = whole.saturating_sub(start) / kind.size();
            let len = machine.whole_argument(call, 2, rest as f64)?.max(0.0) as usize;
            if start % kind.size() != 0 || start > whole || len > rest {
                return Err(machine.range_error("Invalid typed array length"));
            }
            return Ok(machine.add(Class::View { buffer: object, kind, start, len }, parent).into());
        }
        let can_iterate = !machine.get(object, names::ITERATOR)?.is_nothing();
        let source = if can_iterate { machine.collect_all(&source)?.into() } else { source };
        let items = machine.items(&source)?;
        let mut all = Vec::with_capacity(items.len());
        for item in &items {
            all.push(machine.to_number(item)?);
        }
        let view = same_kind(machine, kind, &all)?;
        view.object().into_iter().for_each(|view| machine.heap[view].parent = Some(parent));
        return Ok(view);
    }
    let len = machine.to_whole(&source)?;
    let buffer = new_buffer(machine, len * kind.size() as f64)?;
    Ok(machine.add(Class::View { buffer, kind, start: 0, len: len as usize }, parent).into())
}

const METHODS: Methods = &[
    ("set", 1, |machine, call| {
        let (this, _, _, _, len) = parts(machine, call)?;
        let source = machine.items(&machine.argument(call, 0))?;
        let start = machine.whole_argument(call, 1, 0.0)?;
        if start < 0.0 || start as usize + source.len() > len {
            return Err(machine.range_error("offset is out of bounds"));
        }
        for (at, value) in source.iter().enumerate() {
            let number = machine.to_number(value)?;
            machine.view_set(this, start as usize + at, number);
        }
        Ok(Value::Undefined)
    }),
    ("subarray", 2, |machine, call| {
        let (this, buffer, kind, start, len) = parts(machine, call)?;
        let (from, to) = (machine.place_argument(call, 0, len, 0)?, machine.place_argument(call, 1, len, len)?);
        let parent = machine.heap[this].parent.unwrap_or(this);
        let class = Class::View { buffer, kind, start: start + from * kind.size(), len: to.saturating_sub(from) };
        Ok(machine.add(class, parent).into())
    }),
    ("slice", 2, |machine, call| {
        let (this, _, kind, _, len) = parts(machine, call)?;
        let (from, to) = (machine.place_argument(call, 0, len, 0)?, machine.place_argument(call, 1, len, len)?);
        let all = numbers(machine, this, len);
        same_kind(machine, kind, all.get(from..to).unwrap_or(&[]))
    }),
    ("map", 1, |machine, call| {
        let (this, _, kind, _, len) = parts(machine, call)?;
        let (function, own_this) = (machine.argument(call, 0), machine.argument(call, 1));
        let mut all = numbers(machine, this, len);
        for (at, number) in all.iter_mut().enumerate() {
            let result = machine.call(&function, &own_this, &[(*number).into(), at.into(), this.into()])?;
            *number = machine.to_number(&result)?;
        }
        same_kind(machine, kind, &all)
    }),
    ("filter", 1, |machine, call| {
        let (this, _, kind, _, len) = parts(machine, call)?;
        let (function, own_this) = (machine.argument(call, 0), machine.argument(call, 1));
        let mut kept = Vec::new();
        for (at, number) in numbers(machine, this, len).into_iter().enumerate() {
            if machine.call(&function, &own_this, &[number.into(), at.into(), this.into()])?.is_true() {
                kept.push(number);
            }
        }
        same_kind(machine, kind, &kept)
    }),
    ("sort", 1, |machine, call| {
        let (this, _, _, _, len) = parts(machine, call)?;
        let function = machine.argument(call, 0);
        let mut all = numbers(machine, this, len);
        lists::sort(&mut all, &mut |left, right| {
            if function.is_undefined() {
                return Ok(left.total_cmp(right));
            }
            let order = machine.call(&function, &Value::Undefined, &[(*left).into(), (*right).into()])?;
            Ok(machine.to_number(&order)?.partial_cmp(&0.0).unwrap_or(core::cmp::Ordering::Equal))
        })?;
        all.iter().enumerate().for_each(|(at, number)| machine.view_set(this, at, *number));
        Ok(this.into())
    }),
];

/// Lê ou escreve num `DataView`: um número desta espécie, na posição que veio.
fn data_view(machine: &mut Machine, call: &Call, kind: Number, is_write: bool) -> Answer {
    let (_, buffer, _, start, len) = parts(machine, call)?;
    let at = machine.whole_argument(call, 0, 0.0)?;
    if at < 0.0 || at as usize + kind.size() > len {
        return Err(machine.range_error("Offset is outside the bounds of the DataView"));
    }
    let from = start + at as usize;
    let number = if is_write { machine.number_argument(call, 1)? } else { 0.0 };
    let is_little = machine.argument(call, if is_write { 2 } else { 1 }).is_true();
    let Class::Buffer(bytes) = &mut machine.heap[buffer].class else { return Ok(Value::Undefined) };
    let place = &mut bytes[from..from + kind.size()];
    let mut own = place.to_vec();
    if is_write {
        kind.write(number, &mut own);
        if !is_little {
            own.reverse();
        }
        place.copy_from_slice(&own);
        return Ok(Value::Undefined);
    }
    if !is_little {
        own.reverse();
    }
    Ok(kind.read(&own).map_or(Value::Undefined, Value::from))
}

pub fn install(machine: &mut Machine) {
    let proto = machine.proto(Proto::Buffer);
    let buffer = machine.constructor(
        "ArrayBuffer",
        1,
        |machine, call| {
            machine.need_new(call, "ArrayBuffer")?;
            let size = machine.whole_argument(call, 0, 0.0)?;
            new_buffer(machine, size).map(Value::from)
        },
        proto,
    );
    machine.set_methods(buffer, &[("isView", 1, |machine, call| Ok(machine.argument(call, 0).object().is_some_and(|object| matches!(machine.heap[object].class, Class::View { .. })).into()))]);
    machine.set_getters(proto, &[("byteLength", |machine, call| Ok(machine.read_bytes(&machine.this(call)).map_or(0, |bytes| bytes.len()).into()))]);
    machine.set_methods(
        proto,
        &[("slice", 2, |machine, call| {
            let bytes = machine.read_bytes(&machine.this(call)).unwrap_or_default();
            let (from, to) = (machine.place_argument(call, 0, bytes.len(), 0)?, machine.place_argument(call, 1, bytes.len(), bytes.len())?);
            let part = bytes.get(from..to).unwrap_or(&[]).to_vec();
            Ok(machine.add(Class::Buffer(part), machine.proto(Proto::Buffer)).into())
        })],
    );
    machine.set_tag(proto, "ArrayBuffer");

    let shared = machine.proto(Proto::View);
    machine.set_methods(shared, METHODS);
    let list = machine.proto(Proto::Array);
    for name in lists::SHARED {
        let key = machine.names.intern(&name.into());
        let function = machine.own(list, key).map_or(Value::Undefined, |property| property.value);
        machine.hide(shared, name, function);
    }
    let values = machine.list_values;
    machine.hide(shared, "values", values);
    machine.heap[shared].properties.set(names::ITERATOR, values.into(), HIDDEN);
    machine.set_methods(shared, &[("toString", 0, |machine, call| {
        let this = machine.to_object(&machine.this(call))?;
        lists::join(machine, this, &",".into()).map(Value::from)
    })]);
    machine.set_getters(
        shared,
        &[
            ("length", |machine, call| Ok(parts(machine, call)?.4.into())),
            ("byteLength", |machine, call| {
                let (_, _, kind, _, len) = parts(machine, call)?;
                Ok((len * kind.size()).into())
            }),
            ("byteOffset", |machine, call| Ok(parts(machine, call)?.3.into())),
            ("buffer", |machine, call| Ok(parts(machine, call)?.1.into())),
        ],
    );
    machine.set_getter(shared, names::TO_STRING_TAG, |machine, call| {
        let (_, _, kind, _, _) = parts(machine, call)?;
        Ok(KINDS.iter().find(|(_, other)| *other == kind).map_or("", |(name, _)| *name).into())
    });
    let makers: [Native; 9] = [
        |machine, call| make(machine, call, 0),
        |machine, call| make(machine, call, 1),
        |machine, call| make(machine, call, 2),
        |machine, call| make(machine, call, 3),
        |machine, call| make(machine, call, 4),
        |machine, call| make(machine, call, 5),
        |machine, call| make(machine, call, 6),
        |machine, call| make(machine, call, 7),
        |machine, call| make(machine, call, 8),
    ];
    for (place, ((name, kind), function)) in KINDS.iter().zip(makers).enumerate() {
        let proto = machine.known[Proto::Int8 as usize + place];
        machine.heap[proto].parent = Some(shared);
        let constructor = machine.constructor(name, 3, function, proto);
        for object in [proto, constructor] {
            machine.hide(object, "BYTES_PER_ELEMENT", kind.size());
        }
        let from = machine.native(names::FROM, 1, |machine, call| {
            let Value::Object(this) = machine.this(call) else { return Ok(Value::Undefined) };
            // Também aceita o que só tem `length`, sem se percorrer.
            let source = machine.argument(call, 0);
            let can_iterate = !matches!(source, Value::Object(object) if machine.get(object, names::ITERATOR)?.is_nothing());
            let source = if can_iterate { machine.collect_all(&source)?.into() } else { source };
            let mut items = machine.items(&source)?;
            let function = machine.argument(call, 1);
            if !function.is_undefined() {
                for (at, item) in items.iter_mut().enumerate() {
                    *item = machine.call(&function, &Value::Undefined, &[item.clone(), at.into()])?;
                }
            }
            let list = machine.list(items);
            machine.construct(this, &[list.into()], this)
        }, Vec::new());
        machine.heap[constructor].properties.set(names::FROM, from.into(), HIDDEN);
        let of = machine.native(names::OF, 0, |machine, call| {
            let Value::Object(this) = machine.this(call) else { return Ok(Value::Undefined) };
            let list = machine.list(machine.arguments(call));
            machine.construct(this, &[list.into()], this)
        }, Vec::new());
        machine.heap[constructor].properties.set(names::OF, of.into(), HIDDEN);
    }

    let proto = machine.object();
    machine.constructor(
        "DataView",
        1,
        |machine, call| {
            let target = machine.need_new(call, "DataView")?;
            let Value::Object(buffer) = machine.argument(call, 0) else { return Err(machine.type_error("First argument to DataView constructor must be an ArrayBuffer")) };
            let whole = machine.read_bytes(&buffer.into()).map_or(0, |bytes| bytes.len());
            let start = machine.whole_argument(call, 1, 0.0)?.max(0.0) as usize;
            let len = machine.whole_argument(call, 2, whole.saturating_sub(start) as f64)?.max(0.0) as usize;
            if start + len > whole {
                return Err(machine.range_error("Invalid DataView length"));
            }
            let parent = machine.proto_of(target, Proto::Object)?;
            Ok(machine.add(Class::View { buffer, kind: Number::Uint8, start, len }, parent).into())
        },
        proto,
    );
    macro_rules! accessors {
        ($($name:literal $kind:ident,)*) => {
            &[$(
                (concat!("get", $name), 1, |machine, call| data_view(machine, call, Number::$kind, false)),
                (concat!("set", $name), 2, |machine, call| data_view(machine, call, Number::$kind, true)),
            )*]
        };
    }
    machine.set_methods(
        proto,
        accessors!("Int8" Int8, "Uint8" Uint8, "Int16" Int16, "Uint16" Uint16, "Int32" Int32, "Uint32" Uint32, "Float32" Float32, "Float64" Float64,),
    );
    machine.set_getters(
        proto,
        &[
            ("byteLength", |machine, call| Ok(parts(machine, call)?.4.into())),
            ("byteOffset", |machine, call| Ok(parts(machine, call)?.3.into())),
            ("buffer", |machine, call| Ok(parts(machine, call)?.1.into())),
        ],
    );
    machine.set_tag(proto, "DataView");
}
