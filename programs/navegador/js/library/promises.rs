//! `Promise`. O que junta várias (`all`, `race`...) está no `prelude.js`.

use alloc::format;
use super::*;

fn own(machine: &mut Machine, call: &Call) -> Answer<Ref> {
    if let Value::Object(this) = machine.this(call) {
        if matches!(machine.heap[this].class, Class::Promise(_)) {
            return Ok(this);
        }
    }
    Err(machine.type_error("Method Promise.prototype.then called on incompatible receiver"))
}

/// Uma promessa da mesma classe do `this`, que pode estender `Promise`.
fn new_like(machine: &mut Machine, this: &Value) -> Answer<Ref> {
    let promise = machine.promise();
    if let Value::Object(this) = this {
        if machine.is_constructor(*this) {
            machine.heap[promise].parent = Some(machine.proto_of(*this, Proto::Promise)?);
        }
    }
    Ok(promise)
}

/// Quem faz a promessa seguinte a esta, se não for `Promise` nem nada que a estenda. Há sites
/// que o experimentam antes de confiarem nas nossas.
fn foreign_maker(machine: &mut Machine, this: Ref) -> Answer<Option<Ref>> {
    let maker = match machine.get(this, names::CONSTRUCTOR)? {
        Value::Undefined => return Ok(None),
        Value::Object(maker) => machine.get(maker, names::SPECIES)?,
        _ => return Err(machine.type_error("The .constructor property is not an object")),
    };
    let maker = match maker {
        Value::Undefined | Value::Null => return Ok(None),
        Value::Object(maker) if machine.is_constructor(maker) => maker,
        _ => return Err(machine.type_error("object.constructor[Symbol.species] is not a constructor")),
    };
    let ours = machine.proto(Proto::Promise);
    let mut at = machine.get(maker, names::PROTOTYPE)?.object();
    while let Some(object) = at {
        if object == ours {
            return Ok(None);
        }
        at = machine.heap[object].parent;
    }
    Ok(Some(maker))
}

/// O `then` quando a promessa seguinte é feita por outra coisa.
fn foreign(machine: &mut Machine, this: Ref, maker: Ref, handlers: [Value; 2]) -> Answer {

    let is_work = [machine.is_function(&handlers[0]), machine.is_function(&handlers[1])];
    let both = machine.object();
    let work = machine.quick(
        |machine, call| {
            if let Value::Object(both) = machine.data(call, 0) {
                let (keep, fail) = (machine.argument(call, 0), machine.argument(call, 1));
                machine.heap[both].properties.set(names::VALUE, keep, 0);
                machine.heap[both].properties.set(names::REASON, fail, 0);
            }
            Ok(Value::Undefined)
        },
        Vec::from([both.into()]),
    );
    let made = machine.construct(maker, &[work], maker)?;
    let (keep, fail) = (machine.get(both, names::VALUE)?, machine.get(both, names::REASON)?);
    if !machine.is_function(&keep) || !machine.is_function(&fail) {
        return Err(machine.type_error("Promise resolve or reject function is not callable"));
    }
    let [kept, broken] = handlers.map(|handler| {
        machine.quick(
            |machine, call| {
                let (handler, keep, fail) = (machine.data(call, 0), machine.data(call, 1), machine.data(call, 2));
                match machine.call(&handler, &Value::Undefined, &[machine.argument(call, 0)]) {
                    Ok(value) => machine.call(&keep, &Value::Undefined, &[value]),
                    Err(thrown) => machine.call(&fail, &Value::Undefined, &[thrown]),
                }
            },
            Vec::from([handler, keep.clone(), fail.clone()]),
        )
    });
    // O que não é função passa adiante.
    let kept = if is_work[0] { kept } else { keep };
    let broken = if is_work[1] { broken } else { fail };
    machine.then(this, kept, broken);
    Ok(made)
}

pub fn install(machine: &mut Machine) {
    let proto = machine.proto(Proto::Promise);
    let promise = machine.constructor(
        "Promise",
        1,
        |machine, call| {
            let target = machine.need_new(call, "Promise")?;
            let work = machine.argument(call, 0);
            if !machine.is_function(&work) {
                let what = machine.preview(&work);
                return Err(machine.type_error(format!("Promise resolver {what} is not a function")));
            }
            let promise = new_like(machine, &target.into())?;
            let (keep, fail) = machine.resolvers(promise);
            if let Err(thrown) = machine.call(&work, &Value::Undefined, &[keep, fail.clone()]) {
                machine.call(&fail, &Value::Undefined, &[thrown])?;
            }
            Ok(promise.into())
        },
        proto,
    );
    machine.set_methods(
        promise,
        &[
            ("resolve", 1, |machine, call| {
                let value = machine.argument(call, 0);
                if value.object().is_some_and(|object| matches!(machine.heap[object].class, Class::Promise(_))) {
                    return Ok(value);
                }
                let promise = new_like(machine, &machine.this(call))?;
                machine.resolve(promise, value);
                Ok(promise.into())
            }),
            ("reject", 1, |machine, call| {
                let promise = new_like(machine, &machine.this(call))?;
                machine.reject(promise, machine.argument(call, 0));
                Ok(promise.into())
            }),
        ],
    );
    machine.set_getter(promise, names::SPECIES, |machine, call| Ok(machine.this(call)));
    machine.set_methods(
        proto,
        &[("then", 2, |machine, call| {
            let this = own(machine, call)?;
            let (kept, broken) = (machine.argument(call, 0), machine.argument(call, 1));
            if let Some(maker) = foreign_maker(machine, this)? {
                return foreign(machine, this, maker, [kept, broken]);
            }
            let next = machine.then(this, kept, broken);
            machine.heap[next].parent = machine.heap[this].parent;
            Ok(next.into())
        })],
    );
    if let Some(Value::Object(then)) = machine.own(proto, names::THEN).map(|property| property.value) {
        machine.promise_then = then;
    }
    machine.set_tag(proto, "Promise");
}
