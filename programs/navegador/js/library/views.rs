//! `ArrayBuffer` e as listas de números, como `Uint8Array`.

use super::*;

const KINDS: [(&str, Number); 12] = [
    ("Int8Array", Number::Int8),
    ("Uint8Array", Number::Uint8),
    ("Uint8ClampedArray", Number::Clamped),
    ("Int16Array", Number::Int16),
    ("Uint16Array", Number::Uint16),
    ("Int32Array", Number::Int32),
    ("Uint32Array", Number::Uint32),
    ("Float32Array", Number::Float32),
    ("Float64Array", Number::Float64),
    ("Float16Array", Number::Float16),
    ("BigInt64Array", Number::BigInt64),
    ("BigUint64Array", Number::BigUint64),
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
            Class::View { buffer, kind, start, len } => (*buffer, *start, self.view_len(*buffer, *kind, *start, *len) * kind.size()),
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
            return Ok((this, buffer, kind, start, machine.view_len(buffer, kind, start, len)));
        }
    }
    Err(machine.type_error("this is not a typed array."))
}

/// Outra lista da mesma espécie, com estes números.
fn same_kind(machine: &mut Machine, kind: Number, values: &[Value]) -> Answer {
    let buffer = new_buffer(machine, (values.len() * kind.size()) as f64)?;
    let place = KINDS.iter().position(|(_, other)| *other == kind).unwrap_or(0);
    let parent = machine.known[Proto::Int8 as usize + place];
    let view = machine.add(Class::View { buffer, kind, start: 0, len: values.len() }, parent);
    for (at, value) in values.iter().enumerate() {
        let element = machine.element(kind, value)?;
        machine.view_set(view, at, &element);
    }
    Ok(view.into())
}

fn values(machine: &Machine, view: Ref, len: usize) -> Vec<Value> {
    (0..len).filter_map(|at| machine.view_get(view, at)).collect()
}

/// A marca de um `ArrayBuffer` que muda de tamanho (até onde) e de um que já foi levado (-1).
const LIMIT: &str = "\0limit";

fn limit(machine: &mut Machine, buffer: Ref) -> Option<f64> {
    let key = machine.names.intern(&LIMIT.into());
    match machine.own(buffer, key).map(|property| property.value) {
        Some(Value::Number(number)) => Some(number),
        _ => None,
    }
}

fn this_buffer(machine: &mut Machine, call: &Call) -> Answer<Ref> {
    match machine.this(call) {
        Value::Object(this) if matches!(machine.heap[this].class, Class::Buffer(_)) => Ok(this),
        _ => Err(machine.type_error("this is not an ArrayBuffer.")),
    }
}

fn transfer(machine: &mut Machine, call: &Call, keeps_limit: bool) -> Answer {
    let this = this_buffer(machine, call)?;
    let max = limit(machine, this);
    if max == Some(-1.0) {
        return Err(machine.type_error("Cannot perform ArrayBuffer.prototype.transfer on a detached ArrayBuffer"));
    }
    let size = match machine.argument(call, 0) {
        Value::Undefined => machine.read_bytes(&this.into()).map_or(0, |bytes| bytes.len()) as f64,
        _ => machine.whole_argument(call, 0, 0.0)?,
    };
    let max = max.filter(|_| keeps_limit);
    if !(0.0..=max.unwrap_or(LARGEST)).contains(&size) {
        return Err(machine.range_error("Array buffer allocation failed"));
    }
    let Class::Buffer(bytes) = &mut machine.heap[this].class else { return Ok(Value::Undefined) };
    let mut bytes = core::mem::take(bytes);
    bytes.resize(size as usize, 0);
    machine.hide(this, LIMIT, -1.0);
    let buffer = machine.add(Class::Buffer(bytes), machine.proto(Proto::Buffer));
    if let Some(max) = max {
        machine.hide(buffer, LIMIT, max);
    }
    Ok(buffer.into())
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
            let is_tracking = machine.argument(call, 2).is_undefined() && limit(machine, object).is_some_and(|max| max >= 0.0);
            let len = machine.whole_argument(call, 2, rest as f64)?.max(0.0) as usize;
            if start % kind.size() != 0 || start > whole || len > rest {
                return Err(machine.range_error("Invalid typed array length"));
            }
            let len = if is_tracking { usize::MAX } else { len };
            return Ok(machine.add(Class::View { buffer: object, kind, start, len }, parent).into());
        }
        let can_iterate = !machine.get(object, names::ITERATOR)?.is_nothing();
        let source = if can_iterate { machine.collect_all(&source)?.into() } else { source };
        let items = machine.items(&source)?;
        let view = same_kind(machine, kind, &items)?;
        view.object().into_iter().for_each(|view| machine.heap[view].parent = Some(parent));
        return Ok(view);
    }
    let len = machine.to_whole(&source)?;
    let buffer = new_buffer(machine, len * kind.size() as f64)?;
    Ok(machine.add(Class::View { buffer, kind, start: 0, len: len as usize }, parent).into())
}

const METHODS: Methods = &[
    ("set", 1, |machine, call| {
        let (this, _, kind, _, len) = parts(machine, call)?;
        let source = machine.items(&machine.argument(call, 0))?;
        let start = machine.whole_argument(call, 1, 0.0)?;
        if start < 0.0 || start as usize + source.len() > len {
            return Err(machine.range_error("offset is out of bounds"));
        }
        for (at, value) in source.iter().enumerate() {
            let element = machine.element(kind, value)?;
            machine.view_set(this, start as usize + at, &element);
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
        let all = values(machine, this, len);
        same_kind(machine, kind, all.get(from..to).unwrap_or(&[]))
    }),
    ("map", 1, |machine, call| {
        let (this, _, kind, _, len) = parts(machine, call)?;
        let (function, own_this) = (machine.argument(call, 0), machine.argument(call, 1));
        let mut all = values(machine, this, len);
        for (at, value) in all.iter_mut().enumerate() {
            let result = machine.call(&function, &own_this, &[value.clone(), at.into(), this.into()])?;
            *value = machine.element(kind, &result)?;
        }
        same_kind(machine, kind, &all)
    }),
    ("filter", 1, |machine, call| {
        let (this, _, kind, _, len) = parts(machine, call)?;
        let (function, own_this) = (machine.argument(call, 0), machine.argument(call, 1));
        let mut kept = Vec::new();
        for (at, value) in values(machine, this, len).into_iter().enumerate() {
            if machine.call(&function, &own_this, &[value.clone(), at.into(), this.into()])?.is_true() {
                kept.push(value);
            }
        }
        same_kind(machine, kind, &kept)
    }),
    ("sort", 1, |machine, call| {
        let (this, _, _, _, len) = parts(machine, call)?;
        let function = machine.argument(call, 0);
        let mut all = values(machine, this, len);
        lists::sort(&mut all, &mut |left, right| {
            if function.is_undefined() {
                return Ok(match (left, right) {
                    (Value::Number(left), Value::Number(right)) => left.total_cmp(right),
                    (Value::BigInt(left), Value::BigInt(right)) => left.compare(right),
                    _ => core::cmp::Ordering::Equal,
                });
            }
            let order = machine.call(&function, &Value::Undefined, &[left.clone(), right.clone()])?;
            Ok(machine.to_number(&order)?.partial_cmp(&0.0).unwrap_or(core::cmp::Ordering::Equal))
        })?;
        all.iter().enumerate().for_each(|(at, value)| machine.view_set(this, at, value));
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
    let value = if is_write { machine.element(kind, &machine.argument(call, 1))? } else { Value::Undefined };
    let is_little = machine.argument(call, if is_write { 2 } else { 1 }).is_true();
    let Class::Buffer(bytes) = &mut machine.heap[buffer].class else { return Ok(Value::Undefined) };
    let place = &mut bytes[from..from + kind.size()];
    let mut own = place.to_vec();
    if is_write {
        kind.put(&value, &mut own);
        if !is_little {
            own.reverse();
        }
        place.copy_from_slice(&own);
        return Ok(Value::Undefined);
    }
    if !is_little {
        own.reverse();
    }
    Ok(kind.value(&own).unwrap_or(Value::Undefined))
}

pub fn install(machine: &mut Machine) {
    let proto = machine.proto(Proto::Buffer);
    let buffer = machine.constructor(
        "ArrayBuffer",
        1,
        |machine, call| {
            machine.need_new(call, "ArrayBuffer")?;
            let size = machine.whole_argument(call, 0, 0.0)?;
            let options = machine.argument(call, 1);
            let max = match options.object() {
                Some(options) => {
                    let key = machine.names.intern(&"maxByteLength".into());
                    let max = machine.get(options, key)?;
                    if max.is_undefined() { None } else { Some(machine.to_whole(&max)?) }
                }
                None => None,
            };
            if max.is_some_and(|max| size > max || max > LARGEST) {
                return Err(machine.range_error("Invalid array buffer max length"));
            }
            let buffer = new_buffer(machine, size)?;
            if let Some(max) = max {
                machine.hide(buffer, LIMIT, max);
            }
            Ok(buffer.into())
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
    machine.set_methods(
        proto,
        &[
            ("transfer", 0, |machine, call| transfer(machine, call, true)),
            ("transferToFixedLength", 0, |machine, call| transfer(machine, call, false)),
            ("resize", 1, |machine, call| {
                let this = this_buffer(machine, call)?;
                let Some(max) = limit(machine, this).filter(|max| *max >= 0.0) else { return Err(machine.type_error("ArrayBuffer is not resizable")) };
                let size = machine.whole_argument(call, 0, 0.0)?;
                if !(0.0..=max).contains(&size) {
                    return Err(machine.range_error("Invalid length parameter"));
                }
                if let Class::Buffer(bytes) = &mut machine.heap[this].class {
                    bytes.resize(size as usize, 0);
                }
                Ok(Value::Undefined)
            }),
        ],
    );
    machine.set_getters(
        proto,
        &[
            ("detached", |machine, call| {
                let this = this_buffer(machine, call)?;
                Ok((limit(machine, this) == Some(-1.0)).into())
            }),
            ("resizable", |machine, call| {
                let this = this_buffer(machine, call)?;
                Ok(limit(machine, this).is_some_and(|max| max >= 0.0).into())
            }),
            ("maxByteLength", |machine, call| {
                let this = this_buffer(machine, call)?;
                let size = machine.read_bytes(&this.into()).map_or(0, |bytes| bytes.len()) as f64;
                Ok(limit(machine, this).map_or(size, |max| max.max(0.0)).into())
            }),
        ],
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
    let makers: [Native; 12] = [
        |machine, call| make(machine, call, 0),
        |machine, call| make(machine, call, 1),
        |machine, call| make(machine, call, 2),
        |machine, call| make(machine, call, 3),
        |machine, call| make(machine, call, 4),
        |machine, call| make(machine, call, 5),
        |machine, call| make(machine, call, 6),
        |machine, call| make(machine, call, 7),
        |machine, call| make(machine, call, 8),
        |machine, call| make(machine, call, 9),
        |machine, call| make(machine, call, 10),
        |machine, call| make(machine, call, 11),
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
        accessors!("Int8" Int8, "Uint8" Uint8, "Int16" Int16, "Uint16" Uint16, "Int32" Int32, "Uint32" Uint32, "Float32" Float32, "Float64" Float64, "Float16" Float16, "BigInt64" BigInt64, "BigUint64" BigUint64,),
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
