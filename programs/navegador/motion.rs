//! As peças das animações pedidas por programas, para `dom/motion.js`: é ele que sabe quando
//! tocam, param e voltam atrás; aqui passa-se isso a quem decide o aspeto das coisas.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::css::moves::{Ease, Frames, Known, Timing};
use super::dom::{node, text, world};
use super::js::library::Methods;
use super::js::machine::{Call, Machine};
use super::js::value::*;

const WAYS: [&str; 4] = ["normal", "reverse", "alternate", "alternate-reverse"];

fn number(machine: &mut Machine, call: &Call, at: usize) -> Answer<f64> {
    let value = machine.argument(call, at);
    machine.to_number(&value)
}

/// Os números e as palavras de como corre, pela ordem em que `motion.js` os manda.
fn timing(machine: &mut Machine, value: &Value) -> Answer<Timing> {
    let all = machine.items(value)?;
    let mut numbers = [0.0; 5];
    for (number, value) in numbers.iter_mut().zip(&all) {
        *number = machine.to_number(value)?;
    }
    let mut words = Vec::new();
    for value in all.iter().skip(5) {
        words.push(machine.to_text(value)?.show());
    }
    let read = |at: usize| words.get(at).map_or("", |word| &word[..]);
    let [wait, rest, time, count, from] = numbers;
    match Timing::read(read(0), read(1), read(2)) {
        Some(usual) => Ok(Timing { wait, rest, time, count, from, ..usual }),
        None => Err(machine.type_error("Invalid timing")),
    }
}

/// Os passos: uma lista de [altura, velocidade, nome, valor, nome, valor...].
fn frames(machine: &mut Machine, value: &Value) -> Answer<Frames> {
    let mut frames = Vec::new();
    for step in machine.items(value)? {
        let all = machine.items(&step)?;
        let [place, ease, rest @ ..] = &all[..] else { continue };
        let place = machine.to_number(place)? as f32;
        let ease = Ease::read(&machine.to_text(ease)?.show()).unwrap_or(Ease::LINEAR);
        let mut own: Vec<(String, String)> = Vec::new();
        for pair in rest.chunks_exact(2) {
            own.push((machine.to_text(&pair[0])?.show(), machine.to_text(&pair[1])?.show()));
        }
        frames.push((place, ease, own));
    }
    Ok(Frames(frames))
}

pub const BRIDGE: Methods<'static> = &[
    // Que horas eram quando os programas começaram a correr.
    ("frame", 0, |machine, _| Ok((world(machine).time as f64).into())),
    // Quanto se andou a uma certa velocidade, ou `null` se ela não existir.
    ("ease", 2, |machine, call| {
        let (name, part) = (text(machine, call, 0)?, number(machine, call, 1)?);
        Ok(Ease::read(&name).map_or(Value::Null, |ease| f64::from(ease.at(part as f32)).into()))
    }),
    // Em que ponto vai uma animação: antes, durante ou depois; que parte; e em que vez.
    ("spot", 3, |machine, call| {
        let timing = machine.argument(call, 0);
        let (timing, at) = (self::timing(machine, &timing)?, number(machine, call, 1)?);
        let spot = timing.place(at, machine.argument(call, 2).is_true());
        let all = [f64::from(spot.phase).into(), spot.part.map_or(Value::Null, Value::from), spot.turn.into()];
        Ok(machine.list(all.to_vec()).into())
    }),
    // Uma animação para se ver: quem, em que bocado, com que passos, como corre, onde vai o
    // relógio dela e a que passo anda. Sem passos, são os que já tinha.
    ("act", 7, |machine, call| {
        let (id, node, part) = (number(machine, call, 0)? as u32, node(machine, call, 1)?, number(machine, call, 2)? as u8);
        let (steps, timing) = (machine.argument(call, 3), machine.argument(call, 4));
        let timing = self::timing(machine, &timing)?;
        let clock = (number(machine, call, 5)?, number(machine, call, 6)?);
        let steps = if let Value::Null = steps { None } else { Some(frames(machine, &steps)?) };
        let page = world(machine);
        let time = page.time;
        match steps {
            Some(steps) => {
                page.styles.moves.perform((node, part), id, steps, timing, clock, time);
                page.touch();
            }
            None => page.styles.moves.steer(id, timing, clock, time),
        }
        Ok(Value::Undefined)
    }),
    ("unact", 1, |machine, call| {
        let id = number(machine, call, 0)? as u32;
        let page = world(machine);
        if page.styles.moves.retire(id) {
            page.touch();
        }
        Ok(Value::Undefined)
    }),
    // Se a folha de estilo tem alguma coisa a mexer neste nó.
    ("moves", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let page = world(machine);
        page.settle();
        Ok(page.styles.moves.has(node).into())
    }),
    // O que é.
    ("motions", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let page = world(machine);
        page.settle();
        let known = page.styles.moves.known(node);
        let all = known.into_iter().map(|Known { part, is_animation, name, at, is_held, timing }| {
            let way = WAYS[usize::from(timing.way.0) + 2 * usize::from(timing.way.1)];
            let fill = match timing.fill {
                (false, false) => "none",
                (true, false) => "backwards",
                (false, true) => "forwards",
                (true, true) => "both",
            };
            let numbers = [timing.wait, timing.rest, timing.time, timing.count, timing.from].map(Value::from);
            let words = [way, fill, "linear"].map(Value::from);
            let timing = machine.list(numbers.into_iter().chain(words).collect());
            let name = name.to_string();
            let all = [f64::from(part).into(), is_animation.into(), name[..].into(), at.into(), is_held.into(), timing.into()];
            machine.list(all.to_vec()).into()
        });
        let all = all.collect();
        Ok(machine.list(all).into())
    }),
    // Acerta o relógio de uma dessas, ou acaba com ela se não vier nenhum.
    ("wind", 5, |machine, call| {
        let (node, part, name) = (node(machine, call, 0)?, number(machine, call, 1)? as u8, text(machine, call, 2)?);
        let at = if let Value::Null = machine.argument(call, 3) { None } else { Some(number(machine, call, 3)?) };
        let is_held = machine.argument(call, 4).is_true();
        let page = world(machine);
        page.styles.moves.wind((node, part), &name, at, is_held);
        page.touch();
        Ok(Value::Undefined)
    }),
];
