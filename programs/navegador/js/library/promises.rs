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
            let next = machine.then(this, machine.argument(call, 0), machine.argument(call, 1));
            machine.heap[next].parent = machine.heap[this].parent;
            Ok(next.into())
        })],
    );
    if let Some(Value::Object(then)) = machine.own(proto, names::THEN).map(|property| property.value) {
        machine.promise_then = then;
    }
    machine.set_tag(proto, "Promise");
}
