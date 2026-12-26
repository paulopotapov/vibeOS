//! O que a linguagem traz: `Object`, `Array`, `Math`, `JSON`...

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::machine::{Call, Machine, Proto};
use super::names::{self, Key};
use super::number;
use super::text::Text;
use super::tree::Sort;
use super::value::*;

mod dates;
mod json;
mod lists;
mod numbers;
mod promises;
mod tables;
mod texts;
mod views;

/// Uma lista de funções: o nome, quantos argumentos diz que tem, e o que faz.
pub type Methods<'a> = &'a [(&'a str, u8, Native)];

/// O que é mais fácil escrever em JavaScript do que aqui.
const PRELUDE: &str = include_str!("prelude.js");

/// `Intl` e os `toLocale…`: corre logo a seguir ao prelude.
const INTL: &str = include_str!("intl.js");

/// Uma máquina pronta a usar.
pub fn new(floor: usize) -> Machine {
    let mut machine = Machine::bare(floor);
    let object = machine.known[0];
    for proto in Proto::Object as usize + 1..Proto::Last as usize {
        machine.known[proto] = machine.add(Class::Plain, object);
    }
    let errors =
        [Proto::TypeError, Proto::RangeError, Proto::SyntaxError, Proto::ReferenceError, Proto::UriError, Proto::EvalError, Proto::AggregateError];
    for error in errors {
        let (error, parent) = (machine.proto(error), machine.proto(Proto::Error));
        machine.heap[error].parent = Some(parent);
    }
    for walker in [Proto::ListIterator, Proto::Generator] {
        let (walker, parent) = (machine.proto(walker), machine.proto(Proto::Iterator));
        machine.heap[walker].parent = Some(parent);
    }
    machine.global = machine.object();
    let global = machine.global;
    machine.hide(global, "globalThis", global);
    for (name, value) in [("undefined", Value::Undefined), ("NaN", f64::NAN.into()), ("Infinity", f64::INFINITY.into())] {
        let key = machine.names.intern(&name.into());
        machine.heap[global].properties.set(key, value, 0);
    }
    objects(&mut machine);
    functions(&mut machine);
    symbols(&mut machine);
    failures(&mut machine);
    basics(&mut machine);
    reflect(&mut machine);
    lists::install(&mut machine);
    texts::install(&mut machine);
    numbers::install(&mut machine);
    tables::install(&mut machine);
    views::install(&mut machine);
    promises::install(&mut machine);
    json::install(&mut machine);
    dates::install(&mut machine);
    if let Err(thrown) = machine.eval("vibeOS", PRELUDE) {
        machine.complain(&thrown);
    }
    if let Err(thrown) = machine.eval("vibeOS", INTL) {
        machine.complain(&thrown);
    }
    machine.temps.clear();
    machine
}

impl Machine {
    pub fn set_methods(&mut self, object: Ref, methods: Methods) {
        for (name, length, function) in methods {
            let key = self.names.intern(&(*name).into());
            let function = self.native(key, *length, *function, Vec::new());
            self.heap[object].properties.set(key, function.into(), HIDDEN);
        }
    }

    /// Propriedades que se calculam quando se leem.
    pub fn set_getters(&mut self, object: Ref, getters: &[(&str, Native)]) {
        for (name, function) in getters {
            let key = self.names.intern(&(*name).into());
            self.set_getter(object, key, *function);
        }
    }

    /// Uma propriedade que se lê e se escreve com funções.
    pub fn set_property(&mut self, object: Ref, name: &str, get: Native, set: Native) {
        let key = self.names.intern(&name.into());
        let (get, set) = (self.native(key, 0, get, Vec::new()), self.native(key, 1, set, Vec::new()));
        self.heap[object].properties.set(key, Value::Accessor(Some(get), Some(set)), CONFIGURABLE | ENUMERABLE);
    }

    pub fn set_getter(&mut self, object: Ref, key: Key, function: Native) {
        let getter = self.native(key, 0, function, Vec::new());
        self.heap[object].properties.set(key, Value::Accessor(Some(getter), None), CONFIGURABLE);
    }

    /// Guarda uma propriedade das que não aparecem quando se lista.
    pub fn hide(&mut self, object: Ref, name: &str, value: impl Into<Value>) {
        let key = self.names.intern(&name.into());
        self.heap[object].properties.set(key, value.into(), HIDDEN);
    }

    pub fn set_symbol(&mut self, object: Ref, key: Key, function: Native) {
        let function = self.native(key, 0, function, Vec::new());
        self.heap[object].properties.set(key, function.into(), HIDDEN);
    }

    /// O nome que aparece em `[object Nome]`.
    pub fn set_tag(&mut self, object: Ref, tag: &str) {
        self.heap[object].properties.set(names::TO_STRING_TAG, tag.into(), CONFIGURABLE);
    }

    /// Uma função global que se usa com `new`, ligada a este protótipo.
    pub fn constructor(&mut self, name: &str, length: u8, function: Native, prototype: Ref) -> Ref {
        let key = self.names.intern(&name.into());
        let class = Class::Native { function, data: Vec::new(), name: key, length, is_constructor: true };
        let constructor = self.add(class, self.proto(Proto::Function));
        self.finish_lazy(constructor);
        self.heap[constructor].properties.set(names::PROTOTYPE, prototype.into(), 0);
        self.heap[prototype].properties.set(names::CONSTRUCTOR, constructor.into(), HIDDEN);
        let global = self.global;
        self.heap[global].properties.set(key, constructor.into(), HIDDEN);
        constructor
    }

    /// Um objeto global só com funções, como `Math`.
    pub fn namespace_of(&mut self, name: &str, methods: Methods) -> Ref {
        let object = self.object();
        self.set_methods(object, methods);
        let global = self.global;
        self.hide(global, name, object);
        object
    }

    /// Só com `new`.
    pub fn need_new(&mut self, call: &Call, name: &str) -> Answer<Ref> {
        match call.target {
            Some(target) => Ok(target),
            None => Err(self.type_error(format!("Constructor {name} requires 'new'"))),
        }
    }

    pub fn need_function(&mut self, value: &Value) -> Answer<()> {
        if self.is_function(value) {
            return Ok(());
        }
        let what = self.preview(value);
        Err(self.type_error(format!("{what} is not a function")))
    }

    pub fn need_object(&mut self, value: &Value, who: &str) -> Answer<Ref> {
        match value {
            Value::Object(object) => Ok(*object),
            _ => Err(self.type_error(format!("{who} called on non-object"))),
        }
    }

    /// Um argumento como número inteiro; `otherwise` se não vier.
    pub fn whole_argument(&mut self, call: &Call, at: usize, otherwise: f64) -> Answer<f64> {
        match self.argument(call, at) {
            Value::Undefined => Ok(otherwise),
            value => self.to_whole(&value),
        }
    }

    /// Uma posição que, se for negativa, se conta do fim.
    pub fn place_argument(&mut self, call: &Call, at: usize, len: usize, otherwise: usize) -> Answer<usize> {
        let place = self.whole_argument(call, at, otherwise as f64)?;
        let place = if place < 0.0 { place + len as f64 } else { place };
        Ok(place.clamp(0.0, len as f64) as usize)
    }

    pub fn text_argument(&mut self, call: &Call, at: usize) -> Answer<Text> {
        let value = self.argument(call, at);
        self.to_text(&value)
    }

    pub fn number_argument(&mut self, call: &Call, at: usize) -> Answer<f64> {
        let value = self.argument(call, at);
        self.to_number(&value)
    }

    /// Um objeto novo de uma classe da linguagem, ou de uma que a estende.
    pub fn build_class(&mut self, call: &Call, class: Class, proto: Proto) -> Answer<Ref> {
        let parent = match call.target {
            Some(target) => self.proto_of(target, proto)?,
            None => self.proto(proto),
        };
        Ok(self.add(class, parent))
    }

    /// `[object Nome]`
    fn describe_class(&mut self, value: &Value) -> Answer<String> {
        let name = match value {
            Value::Undefined | Value::Empty | Value::Accessor(..) => return Ok("[object Undefined]".into()),
            Value::Null => return Ok("[object Null]".into()),
            Value::Bool(_) => "Boolean",
            Value::Number(_) => "Number",
            Value::Text(_) => "String",
            Value::Symbol(_) => "Symbol",
            Value::BigInt(_) => "BigInt",
            Value::Object(object) => match &self.heap[*object].class {
                Class::Array(_) => "Array",
                Class::Error => "Error",
                Class::Date(_) => "Date",
                Class::Regex(_) => "RegExp",
                Class::Boxed(Value::Number(_)) => "Number",
                Class::Boxed(Value::Text(_)) => "String",
                Class::Boxed(Value::Bool(_)) => "Boolean",
                _ if self.is_function(value) => "Function",
                _ => "Object",
            },
        };
        let tag = self.get_of(value, names::TO_STRING_TAG)?;
        Ok(match tag {
            Value::Text(tag) => format!("[object {}]", tag.show()),
            _ => format!("[object {name}]"),
        })
    }

    /// Cada propriedade à vista, com o nome e o valor.
    fn entries(&mut self, value: &Value) -> Answer<Vec<(Value, Value)>> {
        let object = self.to_object(value)?;
        let mut all = Vec::new();
        for key in self.visible_keys(object)? {
            let value = self.get(object, key)?;
            all.push((self.key_text(key), value));
        }
        Ok(all)
    }

    fn define_from(&mut self, object: Ref, key: Key, descriptor: &Value) -> Answer<bool> {
        let Value::Object(descriptor) = descriptor else {
            let what = self.preview(descriptor);
            return Err(self.type_error(format!("Property description must be an object: {what}")));
        };
        let old = self.own_asking(object, key)?;
        let Property { flags, value, .. } = self.read_descriptor(*descriptor, key, old)?;
        self.define(object, key, value, flags)
    }

    fn define_or_complain(&mut self, object: Ref, key: Key, descriptor: &Value) -> Answer<()> {
        if self.define_from(object, key, descriptor)? {
            return Ok(());
        }
        let key = self.show_key(key);
        Err(self.type_error(format!("Cannot redefine property: {key}")))
    }

    fn define_many(&mut self, object: Ref, all: &Value) -> Answer<()> {
        let all = self.to_object(all)?;
        for key in self.keys(all)? {
            if self.own_asking(all, key)?.is_some_and(|property| property.flags & ENUMERABLE != 0) {
                let descriptor = self.get(all, key)?;
                self.define_or_complain(object, key, &descriptor)?;
            }
        }
        Ok(())
    }

    /// Tira regras a todas as propriedades: `seal` e `freeze`.
    pub fn restrict(&mut self, object: Ref, is_frozen: bool) {
        self.finish_lazy(object);
        let inside = &mut self.heap[object];
        inside.is_closed = true;
        inside.is_frozen |= is_frozen;
        for property in inside.properties.iter_mut().filter(|property| !property.key.is_private()) {
            property.flags &= !CONFIGURABLE;
            if is_frozen && !matches!(property.value, Value::Accessor(..)) {
                property.flags &= !WRITABLE;
            }
        }
    }

    fn set_parent(&mut self, object: Ref, parent: Option<Ref>) -> Answer<bool> {
        let mut at = parent;
        while let Some(above) = at {
            if above == object {
                return Err(self.type_error("Cyclic __proto__ value"));
            }
            at = self.heap[above].parent;
        }
        if self.heap[object].is_closed && self.heap[object].parent != parent {
            return Ok(false);
        }
        self.heap[object].parent = parent;
        Ok(true)
    }
}

fn objects(machine: &mut Machine) {
    let proto = machine.proto(Proto::Object);
    let object = machine.constructor(
        "Object",
        1,
        |machine, call| {
            let value = machine.argument(call, 0);
            if value.is_nothing() || call.target.is_some_and(|target| target != call.function) {
                return machine.build_class(call, Class::Plain, Proto::Object).map(Value::from);
            }
            machine.to_object(&value).map(Value::from)
        },
        proto,
    );
    machine.set_methods(
        object,
        &[
            ("keys", 1, |machine, call| {
                let object = machine.to_object(&machine.argument(call, 0))?;
                let keys = machine.visible_keys(object)?;
                let keys = keys.into_iter().map(|key| machine.key_text(key)).collect();
                Ok(machine.list(keys).into())
            }),
            ("values", 1, |machine, call| {
                let all = machine.entries(&machine.argument(call, 0))?;
                Ok(machine.list(all.into_iter().map(|(_, value)| value).collect()).into())
            }),
            ("entries", 1, |machine, call| {
                let all = machine.entries(&machine.argument(call, 0))?;
                let pairs = all.into_iter().map(|(key, value)| machine.list(Vec::from([key, value])).into()).collect();
                Ok(machine.list(pairs).into())
            }),
            ("assign", 2, |machine, call| {
                let target = machine.to_object(&machine.argument(call, 0))?;
                for source in machine.arguments(call).iter().skip(1) {
                    let source = match source {
                        Value::Undefined | Value::Null => continue,
                        other => machine.to_object(other)?,
                    };
                    for key in machine.keys(source)? {
                        if machine.own_asking(source, key)?.is_some_and(|property| property.flags & ENUMERABLE != 0) {
                            let value = machine.get(source, key)?;
                            machine.put(&target.into(), key, value, true)?;
                        }
                    }
                }
                Ok(target.into())
            }),
            ("create", 2, |machine, call| {
                let parent = machine.argument(call, 0);
                if !matches!(parent, Value::Object(_) | Value::Null) {
                    let what = machine.preview(&parent);
                    return Err(machine.type_error(format!("Object prototype may only be an Object or null: {what}")));
                }
                let object = machine.object();
                machine.heap[object].parent = parent.object();
                let all = machine.argument(call, 1);
                if !all.is_undefined() {
                    machine.define_many(object, &all)?;
                }
                Ok(object.into())
            }),
            ("getPrototypeOf", 1, |machine, call| {
                let object = machine.to_object(&machine.argument(call, 0))?;
                Ok(machine.parent_of(object)?.map_or(Value::Null, Value::from))
            }),
            ("setPrototypeOf", 2, |machine, call| {
                let value = machine.argument(call, 0);
                if let Value::Object(object) = value {
                    let parent = machine.argument(call, 1).object();
                    if !machine.set_parent(object, parent)? {
                        return Err(machine.type_error("#<Object> is not extensible"));
                    }
                }
                Ok(value)
            }),
            ("defineProperty", 3, |machine, call| {
                let value = machine.argument(call, 0);
                let object = machine.need_object(&value, "Object.defineProperty")?;
                let key = machine.to_key(&machine.argument(call, 1))?;
                machine.define_or_complain(object, key, &machine.argument(call, 2))?;
                Ok(value)
            }),
            ("defineProperties", 2, |machine, call| {
                let value = machine.argument(call, 0);
                let object = machine.need_object(&value, "Object.defineProperties")?;
                machine.define_many(object, &machine.argument(call, 1))?;
                Ok(value)
            }),
            ("getOwnPropertyDescriptor", 2, |machine, call| {
                let object = machine.to_object(&machine.argument(call, 0))?;
                let key = machine.to_key(&machine.argument(call, 1))?;
                Ok(machine.own_asking(object, key)?.map_or(Value::Undefined, |property| machine.descriptor(&property)))
            }),
            ("getOwnPropertyDescriptors", 1, |machine, call| {
                let object = machine.to_object(&machine.argument(call, 0))?;
                let all = machine.object();
                for key in machine.keys(object)? {
                    if let Some(property) = machine.own_asking(object, key)? {
                        let descriptor = machine.descriptor(&property);
                        machine.heap[all].properties.set(key, descriptor, OPEN);
                    }
                }
                Ok(all.into())
            }),
            ("getOwnPropertyNames", 1, |machine, call| {
                let object = machine.to_object(&machine.argument(call, 0))?;
                let keys = machine.keys(object)?;
                let keys = keys.into_iter().filter(|key| !machine.names.is_symbol(*key)).map(|key| machine.key_text(key)).collect();
                Ok(machine.list(keys).into())
            }),
            ("getOwnPropertySymbols", 1, |machine, call| {
                let object = machine.to_object(&machine.argument(call, 0))?;
                let keys = machine.keys(object)?;
                let keys = keys.into_iter().filter(|key| machine.names.is_symbol(*key)).map(Value::Symbol).collect();
                Ok(machine.list(keys).into())
            }),
            ("preventExtensions", 1, |machine, call| {
                let value = machine.argument(call, 0);
                if let Value::Object(object) = value {
                    machine.heap[object].is_closed = true;
                }
                Ok(value)
            }),
            ("isExtensible", 1, |machine, call| Ok(machine.argument(call, 0).object().is_some_and(|object| !machine.heap[object].is_closed).into())),
            ("seal", 1, |machine, call| {
                let value = machine.argument(call, 0);
                value.object().into_iter().for_each(|object| machine.restrict(object, false));
                Ok(value)
            }),
            ("freeze", 1, |machine, call| {
                let value = machine.argument(call, 0);
                value.object().into_iter().for_each(|object| machine.restrict(object, true));
                Ok(value)
            }),
            ("isFrozen", 1, |machine, call| {
                let Value::Object(object) = machine.argument(call, 0) else { return Ok(true.into()) };
                let inside = &machine.heap[object];
                let is_frozen = inside.is_closed && (inside.is_frozen || inside.properties.iter().all(|property| property.key.is_private() || property.flags & (WRITABLE | CONFIGURABLE) == 0));
                Ok(is_frozen.into())
            }),
            ("isSealed", 1, |machine, call| {
                let Value::Object(object) = machine.argument(call, 0) else { return Ok(true.into()) };
                let inside = &machine.heap[object];
                Ok((inside.is_closed && inside.properties.iter().all(|property| property.key.is_private() || property.flags & CONFIGURABLE == 0)).into())
            }),
            ("is", 2, |machine, call| {
                let (left, right) = (machine.argument(call, 0), machine.argument(call, 1));
                Ok(match (&left, &right) {
                    (Value::Number(left), Value::Number(right)) => left.to_bits() == right.to_bits() || left.is_nan() && right.is_nan(),
                    _ => same(&left, &right),
                }
                .into())
            }),
            ("fromEntries", 1, |machine, call| {
                let object = machine.object();
                let source = machine.argument(call, 0);
                machine.each(&source, |machine, pair| {
                    let key = machine.get_of(&pair, Key::at(0))?;
                    let value = machine.get_of(&pair, Key::at(1))?;
                    let key = machine.to_key(&key)?;
                    machine.heap[object].properties.set(key, value, OPEN);
                    Ok(true)
                })?;
                Ok(object.into())
            }),
            ("groupBy", 2, |machine, call| {
                let object = machine.object();
                machine.heap[object].parent = None;
                let (source, group) = (machine.argument(call, 0), machine.argument(call, 1));
                let mut at = 0;
                machine.each(&source, |machine, value| {
                    let key = machine.call(&group, &Value::Undefined, &[value.clone(), at.into()])?;
                    at += 1;
                    let key = machine.to_key(&key)?;
                    let list = match machine.get(object, key)? {
                        Value::Object(list) => list,
                        _ => machine.list(Vec::new()),
                    };
                    machine.push_to(list, value);
                    machine.heap[object].properties.set(key, list.into(), OPEN);
                    Ok(true)
                })?;
                Ok(object.into())
            }),
            ("hasOwn", 2, |machine, call| {
                let object = machine.to_object(&machine.argument(call, 0))?;
                let key = machine.to_key(&machine.argument(call, 1))?;
                Ok(machine.own_asking(object, key)?.is_some().into())
            }),
        ],
    );
    machine.set_methods(
        proto,
        &[
            ("hasOwnProperty", 1, |machine, call| {
                let key = machine.to_key(&machine.argument(call, 0))?;
                let object = machine.to_object(&machine.this(call))?;
                Ok(machine.own_asking(object, key)?.is_some().into())
            }),
            ("isPrototypeOf", 1, |machine, call| {
                let wanted = machine.this(call).object();
                let mut at = match machine.argument(call, 0) {
                    Value::Object(object) => machine.parent_of(object)?,
                    _ => None,
                };
                while let Some(parent) = at {
                    if Some(parent) == wanted {
                        return Ok(true.into());
                    }
                    at = machine.parent_of(parent)?;
                }
                Ok(false.into())
            }),
            ("propertyIsEnumerable", 1, |machine, call| {
                let key = machine.to_key(&machine.argument(call, 0))?;
                let object = machine.to_object(&machine.this(call))?;
                Ok(machine.own_asking(object, key)?.is_some_and(|property| property.flags & ENUMERABLE != 0).into())
            }),
            ("toString", 0, |machine, call| machine.describe_class(&machine.this(call)).map(Value::from)),
            ("toLocaleString", 0, |machine, call| machine.to_text(&machine.this(call)).map(Value::from)),
            ("valueOf", 0, |machine, call| machine.to_object(&machine.this(call)).map(Value::from)),
            ("__defineGetter__", 2, |machine, call| {
                let object = machine.to_object(&machine.this(call))?;
                let key = machine.to_key(&machine.argument(call, 0))?;
                machine.define(object, key, Value::Accessor(machine.argument(call, 1).object(), None), ENUMERABLE | CONFIGURABLE)?;
                Ok(Value::Undefined)
            }),
        ],
    );
    let get = machine.native(names::PROTO, 0, |machine, call| {
        let object = machine.to_object(&machine.this(call))?;
        Ok(machine.parent_of(object)?.map_or(Value::Null, Value::from))
    }, Vec::new());
    let set = machine.native(names::PROTO, 1, |machine, call| {
        if let (Value::Object(object), parent @ (Value::Object(_) | Value::Null)) = (machine.this(call), machine.argument(call, 0)) {
            machine.set_parent(object, parent.object())?;
        }
        Ok(Value::Undefined)
    }, Vec::new());
    machine.heap[proto].properties.set(names::PROTO, Value::Accessor(Some(get), Some(set)), CONFIGURABLE);
}

/// `new Function("a", "b", "return a + b")`
fn make_function(machine: &mut Machine, call: &Call, start: &str) -> Answer {
    let mut all = Vec::new();
    for value in machine.arguments(call) {
        all.push(machine.to_text(&value)?.show());
    }
    let body = all.pop().unwrap_or_default();
    let text = format!("({start} anonymous({}\n) {{\n{body}\n}})", all.join(","));
    machine.eval("anonymous", &text)
}

fn functions(machine: &mut Machine) {
    let proto = machine.proto(Proto::Function);
    machine.heap[proto].class = Class::Native { function: |_, _| Ok(Value::Undefined), data: Vec::new(), name: names::EMPTY, length: 0, is_constructor: false };
    machine.constructor("Function", 1, |machine, call| make_function(machine, call, "function"), proto);
    machine.set_methods(
        proto,
        &[
            ("call", 1, |machine, call| {
                let arguments = machine.arguments(call);
                let this = machine.argument(call, 0);
                machine.call(&machine.this(call), &this, arguments.get(1..).unwrap_or(&[]))
            }),
            ("apply", 2, |machine, call| {
                let arguments = machine.items(&machine.argument(call, 1))?;
                machine.call(&machine.this(call), &machine.argument(call, 0), &arguments)
            }),
            ("bind", 1, |machine, call| {
                let this = machine.this(call);
                machine.need_function(&this)?;
                let Value::Object(target) = this else { return Ok(Value::Undefined) };
                let arguments: Vec<Value> = machine.arguments(call).into_iter().skip(1).collect();
                let (name, length) = (machine.get(target, names::NAME)?, machine.get(target, names::LENGTH)?);
                let length = (machine.to_whole(&length)? - arguments.len() as f64).max(0.0);
                let name = format!("bound {}", machine.preview(&name));
                let parent = machine.heap[target].parent.unwrap_or(target);
                let bound = machine.add(Class::Bound { target, this: machine.argument(call, 0), arguments }, parent);
                machine.heap[bound].properties.set(names::LENGTH, length.into(), CONFIGURABLE);
                machine.heap[bound].properties.set(names::NAME, name.into(), CONFIGURABLE);
                Ok(bound.into())
            }),
            ("toString", 0, |machine, call| {
                let this = machine.this(call);
                machine.need_function(&this)?;
                let Value::Object(function) = this else { return Ok(Value::Undefined) };
                if let Class::Closure(closure) = &machine.heap[function].class {
                    let (from, to) = closure.code.range;
                    if to > from {
                        return Ok(closure.code.source.text[from..to].into());
                    }
                    if closure.code.sort == Sort::Derived || closure.code.is_class {
                        return Ok("class { }".into());
                    }
                }
                let name = machine.get(function, names::NAME)?;
                let name = machine.preview(&name);
                Ok(format!("function {name}() {{ [native code] }}").into())
            }),
        ],
    );
    // Estes não têm nome cá fora: chega-se lá por uma função que já exista.
    let others: [(Proto, &str, Native); 3] = [
        (Proto::AsyncFunction, "AsyncFunction", |machine, call| make_function(machine, call, "async function")),
        (Proto::GeneratorFunction, "GeneratorFunction", |machine, call| make_function(machine, call, "function*")),
        (Proto::AsyncGeneratorFunction, "AsyncGeneratorFunction", |machine, call| make_function(machine, call, "async function*")),
    ];
    for (kind, name, function) in others {
        let object = machine.proto(kind);
        machine.heap[object].parent = Some(proto);
        machine.set_tag(object, name);
        machine.constructor(name, 1, function, object);
        let (global, key) = (machine.global, machine.names.intern(&name.into()));
        machine.heap[global].properties.remove(key);
    }
    let has_instance = machine.native(names::HAS_INSTANCE, 1, |machine, call| {
        let Value::Object(function) = machine.this(call) else { return Ok(false.into()) };
        machine.inherits(&machine.argument(call, 0), function).map(Value::from)
    }, Vec::new());
    // Só para quem a quiser chamar à mão: o `instanceof` já sabe fazer isto sem ela.
    machine.roots.push(has_instance.into());
}

fn symbols(machine: &mut Machine) {
    let proto = machine.proto(Proto::Symbol);
    let symbol = machine.constructor(
        "Symbol",
        0,
        |machine, call| {
            if call.target.is_some() {
                return Err(machine.type_error("Symbol is not a constructor"));
            }
            let description = match machine.argument(call, 0) {
                Value::Undefined => "".into(),
                value => machine.to_text(&value)?,
            };
            Ok(Value::Symbol(machine.names.symbol(description)))
        },
        proto,
    );
    for (name, key) in names::SYMBOLS {
        let place = machine.names.intern(&(*name).into());
        machine.heap[symbol].properties.set(place, Value::Symbol(*key), 0);
    }
    machine.set_methods(
        symbol,
        &[
            ("for", 1, |machine, call| {
                let name = machine.text_argument(call, 0)?;
                if let Some((_, key)) = machine.symbols.iter().find(|(other, _)| *other == name) {
                    return Ok(Value::Symbol(*key));
                }
                let key = machine.names.symbol(name.clone());
                machine.symbols.push((name, key));
                Ok(Value::Symbol(key))
            }),
            ("keyFor", 1, |machine, call| {
                let Value::Symbol(key) = machine.argument(call, 0) else { return Ok(Value::Undefined) };
                Ok(machine.symbols.iter().find(|(_, other)| *other == key).map_or(Value::Undefined, |(name, _)| name.clone().into()))
            }),
        ],
    );
    fn own(machine: &mut Machine, call: &Call) -> Answer<Key> {
        match machine.this(call) {
            Value::Symbol(key) => return Ok(key),
            Value::Object(object) => {
                if let Class::Boxed(Value::Symbol(key)) = machine.heap[object].class {
                    return Ok(key);
                }
            }
            _ => {}
        }
        Err(machine.type_error("not a symbol"))
    }
    machine.set_methods(
        proto,
        &[
            ("toString", 0, |machine, call| {
                let key = own(machine, call)?;
                Ok(machine.preview(&Value::Symbol(key)).into())
            }),
            ("valueOf", 0, |machine, call| own(machine, call).map(Value::Symbol)),
        ],
    );
    machine.set_getters(
        proto,
        &[("description", |machine, call| {
            let key = own(machine, call)?;
            Ok(machine.names.text(key).into())
        })],
    );
    machine.set_tag(proto, "Symbol");
}

fn failures(machine: &mut Machine) {
    fn make(machine: &mut Machine, call: &Call, proto: Proto) -> Answer {
        let error = machine.build_class(call, Class::Error, proto)?;
        // O `AggregateError` tem a lista dos erros antes da mensagem.
        let at = usize::from(proto == Proto::AggregateError);
        if at == 1 {
            let all = machine.collect_all(&machine.argument(call, 0))?;
            machine.heap[error].properties.set(names::ERRORS, all.into(), HIDDEN);
        }
        let message = machine.argument(call, at);
        if !message.is_undefined() {
            let message = machine.to_text(&message)?;
            machine.heap[error].properties.set(names::MESSAGE, message.into(), HIDDEN);
        }
        if let Value::Object(options) = machine.argument(call, at + 1) {
            if machine.has(options, names::CAUSE)? {
                let cause = machine.get(options, names::CAUSE)?;
                machine.heap[error].properties.set(names::CAUSE, cause, HIDDEN);
            }
        }
        machine.add_stack(error);
        Ok(error.into())
    }
    let all: [(&str, Proto, Native); 8] = [
        ("Error", Proto::Error, |machine, call| make(machine, call, Proto::Error)),
        ("TypeError", Proto::TypeError, |machine, call| make(machine, call, Proto::TypeError)),
        ("RangeError", Proto::RangeError, |machine, call| make(machine, call, Proto::RangeError)),
        ("SyntaxError", Proto::SyntaxError, |machine, call| make(machine, call, Proto::SyntaxError)),
        ("ReferenceError", Proto::ReferenceError, |machine, call| make(machine, call, Proto::ReferenceError)),
        ("URIError", Proto::UriError, |machine, call| make(machine, call, Proto::UriError)),
        ("EvalError", Proto::EvalError, |machine, call| make(machine, call, Proto::EvalError)),
        ("AggregateError", Proto::AggregateError, |machine, call| make(machine, call, Proto::AggregateError)),
    ];
    let mut base = None;
    for (name, proto, function) in all {
        let proto = machine.proto(proto);
        let constructor = machine.constructor(name, 1, function, proto);
        machine.heap[proto].properties.set(names::NAME, name.into(), HIDDEN);
        machine.heap[proto].properties.set(names::MESSAGE, "".into(), HIDDEN);
        match base {
            Some(_) => machine.heap[constructor].parent = base,
            None => {
                base = Some(constructor);
                machine.set_methods(
                    constructor,
                    &[("captureStackTrace", 2, |machine, call| {
                        if let Value::Object(error) = machine.argument(call, 0) {
                            machine.add_stack(error);
                        }
                        Ok(Value::Undefined)
                    })],
                );
                machine.set_methods(
                    proto,
                    &[("toString", 0, |machine, call| {
                        let Value::Object(error) = machine.this(call) else { return Err(machine.type_error("not an error")) };
                        let (name, message) = (machine.get(error, names::NAME)?, machine.get(error, names::MESSAGE)?);
                        let name = if name.is_undefined() { "Error".into() } else { machine.to_text(&name)?.show() };
                        let message = if message.is_undefined() { String::new() } else { machine.to_text(&message)?.show() };
                        Ok(match (name.is_empty(), message.is_empty()) {
                            (_, true) => name,
                            (true, _) => message,
                            _ => format!("{name}: {message}"),
                        }
                        .into())
                    })],
                );
            }
        }
    }
}

/// Os bytes de um texto, para um endereço.
fn encode(machine: &mut Machine, text: &Text, keep: &str) -> Answer {
    let mut out = String::new();
    let mut at = 0;
    while at < text.len() {
        let (code, size) = text.letter(at);
        at += size;
        let Some(letter) = char::from_u32(code) else { return Err(machine.error(Proto::UriError, "URI malformed")) };
        if letter.is_ascii_alphanumeric() || keep.contains(letter) {
            out.push(letter);
        } else {
            letter.encode_utf8(&mut [0; 4]).bytes().for_each(|byte| out += &format!("%{byte:02X}"));
        }
    }
    Ok(out.into())
}

/// O contrário. As letras de `keep` ficam como estavam.
fn decode(machine: &mut Machine, text: &Text, keep: &str) -> Answer {
    let text = text.show();
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'%' {
            out.push(bytes[at]);
            at += 1;
            continue;
        }
        let byte = text.get(at + 1..at + 3).and_then(|digits| u8::from_str_radix(digits, 16).ok());
        let Some(byte) = byte else { return Err(machine.error(Proto::UriError, "URI malformed")) };
        if keep.contains(byte as char) && byte < 128 {
            out.extend_from_slice(&bytes[at..at + 3]);
        } else {
            out.push(byte);
        }
        at += 3;
    }
    String::from_utf8(out).map(Value::from).map_err(|_| machine.error(Proto::UriError, "URI malformed"))
}

const PLAIN: &str = "-_.!~*'()";
const ADDRESS: &str = "-_.!~*'();/?:@&=+$,#";

fn basics(machine: &mut Machine) {
    let global = machine.global;
    machine.set_methods(
        global,
        &[
            ("parseInt", 2, |machine, call| {
                let text = number::trim(&machine.text_argument(call, 0)?);
                let base = machine.whole_argument(call, 1, 0.0)?;
                Ok(text
                    .with(|text| {
                        let (sign, text) = match text.strip_prefix('-') {
                            Some(rest) => (-1.0, rest),
                            None => (1.0, text.strip_prefix('+').unwrap_or(text)),
                        };
                        let is_hex = text.starts_with("0x") || text.starts_with("0X");
                        let (base, text) = if (base == 0.0 || base == 16.0) && is_hex { (16, &text[2..]) } else { (if base == 0.0 { 10 } else { base as u32 }, text) };
                        if !(2..=36).contains(&base) {
                            return f64::NAN;
                        }
                        number::whole(text, base).map_or(f64::NAN, |(value, _)| value * sign)
                    })
                    .into())
            }),
            ("parseFloat", 1, |machine, call| {
                let text = number::trim(&machine.text_argument(call, 0)?);
                Ok(text.with(|text| number::from_decimal(number::decimal(text))).into())
            }),
            ("isNaN", 1, |machine, call| Ok(machine.number_argument(call, 0)?.is_nan().into())),
            ("isFinite", 1, |machine, call| Ok(machine.number_argument(call, 0)?.is_finite().into())),
            ("eval", 1, |machine, call| match machine.argument(call, 0) {
                Value::Text(text) => machine.eval("eval", &text.show()),
                other => Ok(other),
            }),
            ("encodeURIComponent", 1, |machine, call| {
                let text = machine.text_argument(call, 0)?;
                encode(machine, &text, PLAIN)
            }),
            ("encodeURI", 1, |machine, call| {
                let text = machine.text_argument(call, 0)?;
                encode(machine, &text, ADDRESS)
            }),
            ("decodeURIComponent", 1, |machine, call| {
                let text = machine.text_argument(call, 0)?;
                decode(machine, &text, "")
            }),
            ("decodeURI", 1, |machine, call| {
                let text = machine.text_argument(call, 0)?;
                decode(machine, &text, ";/?:@&=+$,#")
            }),
            ("escape", 1, |machine, call| {
                let mut out = String::new();
                for unit in machine.text_argument(call, 0)?.units() {
                    match unit {
                        0..=127 if (unit as u8).is_ascii_alphanumeric() || b"@*_+-./".contains(&(unit as u8)) => out.push(unit as u8 as char),
                        0..=255 => out += &format!("%{unit:02X}"),
                        _ => out += &format!("%u{unit:04X}"),
                    }
                }
                Ok(out.into())
            }),
            ("unescape", 1, |machine, call| {
                let units = machine.text_argument(call, 0)?.units();
                let read = |from: usize, count: usize| {
                    let mut digits = units.get(from..from + count)?.iter().map(|unit| char::from_u32((*unit).into())?.to_digit(16));
                    digits.try_fold(0, |all, digit| Some(all * 16 + digit? as u16))
                };
                let (mut out, mut at) = (Vec::new(), 0);
                while at < units.len() {
                    let is_wide = units.get(at + 1) == Some(&u16::from(b'u'));
                    let (from, count) = if is_wide { (at + 2, 4) } else { (at + 1, 2) };
                    let found = if units[at] == u16::from(b'%') { read(from, count) } else { None };
                    out.push(found.unwrap_or(units[at]));
                    at = if found.is_some() { from + count } else { at + 1 };
                }
                Ok(Text::from_units(&out).into())
            }),
            ("queueMicrotask", 1, |machine, call| {
                let function = machine.argument(call, 0);
                machine.need_function(&function)?;
                machine.jobs.push_back(super::machine::Job::Call { function, arguments: Vec::new() });
                Ok(Value::Undefined)
            }),
        ],
    );
    let proto = machine.proto(Proto::Bool);
    machine.heap[proto].class = Class::Boxed(false.into());
    machine.constructor(
        "Boolean",
        1,
        |machine, call| {
            let value = Value::from(machine.argument(call, 0).is_true());
            if call.target.is_none() { Ok(value) } else { machine.build_class(call, Class::Boxed(value), Proto::Bool).map(Value::from) }
        },
        proto,
    );
    fn own(machine: &mut Machine, call: &Call) -> Answer<bool> {
        match machine.this(call) {
            Value::Bool(yes) => return Ok(yes),
            Value::Object(object) => {
                if let Class::Boxed(Value::Bool(yes)) = machine.heap[object].class {
                    return Ok(yes);
                }
            }
            _ => {}
        }
        Err(machine.type_error("not a boolean"))
    }
    machine.set_methods(
        proto,
        &[
            ("toString", 0, |machine, call| Ok(format!("{}", own(machine, call)?).into())),
            ("valueOf", 0, |machine, call| own(machine, call).map(Value::from)),
        ],
    );
}

fn reflect(machine: &mut Machine) {
    fn target(machine: &mut Machine, call: &Call) -> Answer<Ref> {
        machine.need_object(&machine.argument(call, 0), "Reflect method")
    }
    let object = machine.namespace_of(
        "Reflect",
        &[
            ("get", 2, |machine, call| {
                let object = target(machine, call)?;
                let key = machine.to_key(&machine.argument(call, 1))?;
                let receiver = if call.count > 2 { machine.argument(call, 2) } else { object.into() };
                machine.get_from(object, key, &receiver)
            }),
            ("set", 3, |machine, call| {
                let object = target(machine, call)?;
                let key = machine.to_key(&machine.argument(call, 1))?;
                let receiver = machine.argument(call, 3).object().unwrap_or(object);
                machine.set(object, key, machine.argument(call, 2), receiver).map(Value::from)
            }),
            ("has", 2, |machine, call| {
                let object = target(machine, call)?;
                let key = machine.to_key(&machine.argument(call, 1))?;
                machine.has(object, key).map(Value::from)
            }),
            ("deleteProperty", 2, |machine, call| {
                let object = target(machine, call)?;
                let key = machine.to_key(&machine.argument(call, 1))?;
                machine.delete(object, key).map(Value::from)
            }),
            ("ownKeys", 1, |machine, call| {
                let object = target(machine, call)?;
                let keys = machine.keys(object)?;
                let keys = keys.into_iter().map(|key| machine.key_text(key)).collect();
                Ok(machine.list(keys).into())
            }),
            ("apply", 3, |machine, call| {
                let arguments = machine.items(&machine.argument(call, 2))?;
                machine.call(&machine.argument(call, 0), &machine.argument(call, 1), &arguments)
            }),
            ("construct", 2, |machine, call| {
                let function = target(machine, call)?;
                let arguments = machine.items(&machine.argument(call, 1))?;
                let new_target = machine.argument(call, 2).object().unwrap_or(function);
                machine.construct(function, &arguments, new_target)
            }),
            ("defineProperty", 3, |machine, call| {
                let object = target(machine, call)?;
                let key = machine.to_key(&machine.argument(call, 1))?;
                machine.define_from(object, key, &machine.argument(call, 2)).map(Value::from)
            }),
            ("getOwnPropertyDescriptor", 2, |machine, call| {
                let object = target(machine, call)?;
                let key = machine.to_key(&machine.argument(call, 1))?;
                Ok(machine.own_asking(object, key)?.map_or(Value::Undefined, |property| machine.descriptor(&property)))
            }),
            ("getPrototypeOf", 1, |machine, call| {
                let object = target(machine, call)?;
                Ok(machine.parent_of(object)?.map_or(Value::Null, Value::from))
            }),
            ("setPrototypeOf", 2, |machine, call| {
                let object = target(machine, call)?;
                machine.set_parent(object, machine.argument(call, 1).object()).map(Value::from)
            }),
            ("isExtensible", 1, |machine, call| {
                let object = target(machine, call)?;
                Ok((!machine.heap[object].is_closed).into())
            }),
            ("preventExtensions", 1, |machine, call| {
                let object = target(machine, call)?;
                machine.heap[object].is_closed = true;
                Ok(true.into())
            }),
        ],
    );
    machine.set_tag(object, "Reflect");
    let nothing = machine.object();
    let proxy = machine.constructor(
        "Proxy",
        2,
        |machine, call| {
            machine.need_new(call, "Proxy")?;
            let (Value::Object(target), Value::Object(handler)) = (machine.argument(call, 0), machine.argument(call, 1)) else {
                return Err(machine.type_error("Cannot create proxy with a non-object as target or handler"));
            };
            let proxy = machine.object();
            machine.heap[proxy].class = Class::Proxy { target, handler };
            machine.heap[proxy].parent = None;
            Ok(proxy.into())
        },
        nothing,
    );
    machine.heap[proxy].properties.remove(names::PROTOTYPE);
}
