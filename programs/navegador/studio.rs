//! Liga a mesa de som (`audio`) aos programas das páginas. As peças que eles conhecem, com os
//! nomes de sempre (`OscillatorNode`, `GainNode`...), estão em `dom/audio.js`; daqui levam só o
//! que não se faz em JavaScript.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::audio::param::{Param, Way};
use super::audio::{Desk, Kind, Node, Player, Script, Sound, Turn, Wave, BLOCK, FILTERS};
use super::brush::{held, hold};
use super::dom::{node_of, world};
use super::js::library::Methods;
use super::js::machine::{Call, Machine};
use super::js::value::*;
use super::page;

/// O que se pode abrir de uma vez, por lado: dois minutos e tal.
const MAX_OPEN: usize = 6 << 20;

type Reader = Rc<RefCell<Player>>;

/// Uma destas peças, que o `audio.js` guarda sem a mostrar a ninguém.
fn give<T: 'static>(machine: &mut Machine, inside: T) -> Answer {
    let parent = machine.known[0];
    Ok(hold(machine, inside, parent))
}

fn get<T: Clone + 'static>(machine: &mut Machine, call: &Call, at: usize) -> Answer<T> {
    let value = machine.argument(call, at);
    match held::<T>(machine, &value) {
        Some(inside) => Ok((*inside).clone()),
        None => Err(machine.type_error("Illegal invocation")),
    }
}

fn desk(machine: &mut Machine, call: &Call) -> Answer<Rc<Desk>> {
    get(machine, call, 0)
}

fn node(machine: &mut Machine, call: &Call, at: usize) -> Answer<Rc<Node>> {
    get(machine, call, at)
}

fn at(machine: &mut Machine, call: &Call, at: usize) -> Answer<f64> {
    let value = machine.number_argument(call, at)?;
    Ok(if value.is_nan() { 0.0 } else { value })
}

/// Faz algo com um dos valores de uma peça. O segundo argumento diz qual.
fn dial<T>(machine: &mut Machine, call: &Call, work: impl FnOnce(&Param) -> T) -> Answer<Option<T>> {
    let (node, which) = (node(machine, call, 0)?, at(machine, call, 1)?);
    Ok(node.params.get(which as usize).map(work))
}

/// Uma lista de números, que quase sempre já vem como é precisa.
fn floats(machine: &mut Machine, value: &Value) -> Answer<Vec<f32>> {
    let is_ready = value.object().is_some_and(|object| matches!(machine.heap[object].class, Class::View { kind: Number::Float32, .. }));
    if let Some(bytes) = is_ready.then(|| machine.read_bytes(value)).flatten() {
        return Ok(bytes.as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect());
    }
    let items = machine.items(value)?;
    items.iter().map(|value| Ok(machine.to_number(value)? as f32)).collect()
}

fn packed(machine: &mut Machine, values: impl Iterator<Item = f32>) -> Value {
    machine.bytes(values.flat_map(f32::to_le_bytes).collect()).into()
}

fn maybe(value: f64) -> Option<f64> {
    (value >= 0.0).then_some(value)
}

/// O que o `audio.js` pede ao navegador.
pub const BRIDGE: Methods<'static> = &[
    // Uma mesa nova: as que se ouvem ficam com o navegador.
    ("desk", 2, |machine, call| {
        let desk = Rc::new(Desk::new(at(machine, call, 0)?));
        if machine.argument(call, 1).is_true() {
            world(machine).hall.add_desk(desk.clone());
        }
        give(machine, desk)
    }),
    ("deskEnd", 1, |machine, call| {
        let end = desk(machine, call)?.end.clone();
        give(machine, end)
    }),
    ("deskTime", 1, |machine, call| Ok(desk(machine, call)?.now().into())),
    ("deskRun", 2, |machine, call| {
        desk(machine, call)?.is_running.set(machine.argument(call, 1).is_true());
        Ok(Value::Undefined)
    }),
    ("deskClose", 1, |machine, call| {
        let desk = desk(machine, call)?;
        world(machine).hall.remove_desk(&desk);
        desk.close();
        Ok(Value::Undefined)
    }),
    // Onde está quem ouve, para onde olha e o que tem por cima da cabeça.
    ("deskEar", 2, |machine, call| {
        let numbers = machine.argument(call, 1);
        let (desk, numbers) = (desk(machine, call)?, floats(machine, &numbers)?);
        if let Ok(place) = <[f32; 9]>::try_from(numbers) {
            desk.ear.set(place.map(f64::from));
        }
        Ok(Value::Undefined)
    }),
    // Quem acabou de tocar desde a última vez.
    ("deskOver", 1, |machine, call| {
        let ids = desk(machine, call)?.ended().iter().map(|node| f64::from(node.id.get()).into()).collect();
        Ok(machine.list(ids).into())
    }),
    // Faz tantas amostras, ou menos se for preciso um programa responder. Devolve os dois lados.
    ("deskMake", 2, |machine, call| {
        let (desk, count) = (desk(machine, call)?, at(machine, call, 1)? as usize);
        let mut sides = [Vec::with_capacity(count), Vec::with_capacity(count)];
        while sides[0].len() < count && !desk.is_waiting() {
            let block = desk.next();
            for (side, out) in sides.iter_mut().enumerate() {
                out.extend_from_slice(&block.sides[if block.is_stereo { side } else { 0 }]);
            }
        }
        let sides = sides.into_iter().map(|side| packed(machine, side.into_iter())).collect();
        Ok(machine.list(sides).into())
    }),
    // Uma peça para a mesa. O que cada uma quer a mais vem a seguir ao nome.
    ("gear", 3, |machine, call| {
        let (desk, name) = (desk(machine, call)?, machine.text_argument(call, 1)?.show());
        let more = at(machine, call, 2)?;
        let kind = match &name[..] {
            "gain" => Kind::Gain,
            "wave" => Kind::Wave { wave: Rc::new(Wave::named("sine").unwrap_or_else(|| Wave::new(&[0.0, 0.0], &[0.0, 1.0], false))), turn: Turn::default(), at: 0.0 },
            "tape" => Kind::Tape { tape: Box::default(), turn: Turn::default() },
            "constant" => Kind::Constant(Turn::default()),
            "filter" => Kind::Filter { kind: 0, state: [[0.0; 4]; 2] },
            "delay" => Kind::delay(more, desk.rate),
            "pan" => Kind::Pan,
            "space" => Kind::Space { near: 1.0, far: 10_000.0, fall: 1.0, way: 1, ear: desk.ear.clone() },
            "squeeze" => Kind::squeeze(desk.rate),
            "ear" => Kind::ear(),
            "shape" => Kind::Shape(Rc::from([])),
            "echo" => Kind::Echo { sides: Vec::new(), scale: 1.0 },
            "split" => Kind::Split,
            "join" => Kind::Join,
            "script" => {
                let size = (more as usize).clamp(BLOCK, 16_384);
                Kind::Script(Box::new(Script { size, input: Vec::new(), output: VecDeque::from(alloc::vec![[0.0; 2]; size]) }))
            }
            "media" => {
                let player: Reader = get(machine, call, 3)?;
                player.borrow_mut().is_taken = true;
                Kind::Media(player)
            }
            _ => return Err(machine.type_error("no such node")),
        };
        let node = desk.make(kind);
        give(machine, node)
    }),
    // Liga uma peça à entrada de outra, ou a um dos valores dela.
    ("wire", 5, |machine, call| {
        let (from, side, to) = (node(machine, call, 0)?, at(machine, call, 1)? as usize, node(machine, call, 2)?);
        let (which, is_dial) = (at(machine, call, 3)? as usize, machine.argument(call, 4).is_true());
        let links = if is_dial { to.params.get(which).map(|param| &param.inputs) } else { to.inputs.get(which) };
        links.into_iter().for_each(|links| Desk::join(&from, side, links));
        Ok(Value::Undefined)
    }),
    // Desliga-a de tudo, de uma peça, ou de um valor. Um número negativo quer dizer "qualquer".
    ("unwire", 5, |machine, call| {
        let (desk, from, side) = (desk(machine, call)?, node(machine, call, 1)?, maybe(at(machine, call, 2)?));
        let to = held::<Rc<Node>>(machine, &machine.argument(call, 3));
        let which = maybe(at(machine, call, 4)?);
        desk.part(&from, side.map(|side| side as usize), to.as_ref().map(|to| (&**to, which.map(|which| which as usize))));
        Ok(Value::Undefined)
    }),
    ("dial", 2, |machine, call| {
        let facts = dial(machine, call, |param| [param.now(), param.least, param.most])?.unwrap_or_default();
        Ok(machine.list(facts.map(|value| f64::from(value).into()).into()).into())
    }),
    ("dialNow", 2, |machine, call| Ok(dial(machine, call, Param::now)?.map_or(Value::Undefined, |value| f64::from(value).into()))),
    ("dialSet", 4, |machine, call| {
        let (value, now) = (at(machine, call, 2)?, at(machine, call, 3)?);
        dial(machine, call, |param| param.set(value as f32, now))?;
        Ok(Value::Undefined)
    }),
    // Marca uma mudança: a maneira, o valor, a hora, o que essa maneira pedir, e que horas são.
    ("dialMark", 7, |machine, call| {
        let [way, value, time, extra, now] = [2, 3, 4, 5, 6].map(|index| at(machine, call, index));
        let (way, time, extra, now) = (way? as u8, time?, extra?, now?);
        let (way, value) = match way {
            0 => (Way::Jump, value?),
            1 => (Way::Line, value?),
            2 => (Way::Power, value?),
            3 => (Way::Near(extra), value?),
            _ => {
                let all = machine.argument(call, 3);
                (Way::List(floats(machine, &all)?.into(), extra), 0.0)
            }
        };
        Ok(dial(machine, call, |param| param.mark(way, value as f32, time, now))?.unwrap_or(true).into())
    }),
    ("dialCancel", 3, |machine, call| {
        let (time, is_held) = (at(machine, call, 2)?, machine.argument(call, 3).is_true());
        dial(machine, call, |param| param.cancel(time, is_held))?;
        Ok(Value::Undefined)
    }),
    ("dialSlow", 3, |machine, call| {
        let is_slow = machine.argument(call, 2).is_true();
        dial(machine, call, |param| param.is_slow.set(is_slow))?;
        Ok(Value::Undefined)
    }),
    // Muda o resto de uma peça.
    ("fit", 4, |machine, call| {
        let node = node(machine, call, 0)?;
        let first = machine.argument(call, 1);
        let numbers = [1, 2, 3, 4].map(|index| at(machine, call, index).unwrap_or(0.0));
        let sound = held::<Rc<Sound>>(machine, &first);
        let wave = held::<Rc<Wave>>(machine, &first);
        let text = if let Value::Text(text) = &first { text.show() } else { Default::default() };
        if matches!(*node.kind.borrow(), Kind::Shape(_)) {
            let curve = floats(machine, &first)?.into();
            *node.kind.borrow_mut() = Kind::Shape(curve);
            return Ok(Value::Undefined);
        }
        let mut kind = node.kind.borrow_mut();
        match &mut *kind {
            Kind::Wave { wave: own, .. } => {
                if let Some(wave) = wave.map(|wave| (*wave).clone()).or_else(|| Wave::named(&text).map(Rc::new)) {
                    *own = wave;
                }
            }
            Kind::Filter { kind, .. } => *kind = FILTERS.iter().position(|name| *name == text).unwrap_or(*kind),
            Kind::Tape { tape, .. } => {
                if let Some(sound) = sound {
                    tape.sound = Some((*sound).clone());
                } else {
                    (tape.is_looping, tape.from, tape.to) = (numbers[0] != 0.0, numbers[1], numbers[2]);
                }
            }
            Kind::Space { near, far, fall, way, .. } => (*near, *far, *fall, *way) = (numbers[0], numbers[1], numbers[2], numbers[3] as usize),
            Kind::Ear(ear) => (ear.size, ear.least, ear.most, ear.smooth) = (numbers[0] as usize, numbers[1], numbers[2], numbers[3]),
            Kind::Echo { .. } => {
                *kind = match sound {
                    Some(sound) => Kind::echo(&sound, numbers[1] != 0.0),
                    None => Kind::Echo { sides: Vec::new(), scale: 1.0 },
                }
            }
            _ => {}
        }
        Ok(Value::Undefined)
    }),
    // Marca a hora a que uma peça começa a tocar, e o que se toca dela. O número serve para se
    // saber quando acabou.
    ("begin", 6, |machine, call| {
        let (desk, node) = (desk(machine, call)?, node(machine, call, 1)?);
        let [when, offset, length, id] = [2, 3, 4, 5].map(|index| at(machine, call, index).unwrap_or(0.0));
        node.id.set(id as u32);
        match &mut *node.kind.borrow_mut() {
            Kind::Wave { turn, .. } | Kind::Constant(turn) => turn.start = Some(when),
            Kind::Tape { tape, turn } => {
                turn.start = Some(when);
                (tape.offset, tape.length) = (offset, maybe(length));
            }
            _ => {}
        }
        desk.start(&node);
        Ok(Value::Undefined)
    }),
    ("halt", 2, |machine, call| {
        let (node, when) = (node(machine, call, 0)?, at(machine, call, 1)?);
        if let Kind::Wave { turn, .. } | Kind::Tape { turn, .. } | Kind::Constant(turn) = &mut *node.kind.borrow_mut() {
            turn.stop = Some(when);
        }
        Ok(Value::Undefined)
    }),
    // O que uma peça sabe: quanto um compressor tira, o que um filtro faz, o que se ouviu.
    ("taken", 1, |machine, call| Ok(f64::from(node(machine, call, 0)?.taken()).into())),
    ("response", 2, |machine, call| {
        let hertz = machine.argument(call, 1);
        let (node, hertz) = (node(machine, call, 0)?, floats(machine, &hertz)?);
        let all: Vec<(f32, f32)> = hertz.iter().map(|hertz| node.response(*hertz)).collect();
        let both = Vec::from([packed(machine, all.iter().map(|(much, _)| *much)), packed(machine, all.iter().map(|(_, turn)| *turn))]);
        Ok(machine.list(both).into())
    }),
    ("heard", 3, |machine, call| {
        let (node, is_notes, now) = (node(machine, call, 0)?, machine.argument(call, 1).is_true(), at(machine, call, 2)?);
        let values = match &mut *node.kind.borrow_mut() {
            Kind::Ear(ear) if is_notes => ear.notes((now * 1000.0) as u64),
            Kind::Ear(ear) => ear.samples(),
            _ => Vec::new(),
        };
        Ok(packed(machine, values.into_iter()))
    }),
    ("wave", 3, |machine, call| {
        let (real, other) = (machine.argument(call, 0), machine.argument(call, 1));
        let wave = Wave::new(&floats(machine, &real)?, &floats(machine, &other)?, machine.argument(call, 2).is_true());
        give(machine, Rc::new(wave))
    }),
    // Um som feito das amostras de cada lado, ou de um ficheiro. Nada, se não se souber ler.
    ("sound", 2, |machine, call| {
        let list = machine.argument(call, 0);
        let mut sides = Vec::new();
        for side in machine.items(&list)?.iter().take(2) {
            sides.push(floats(machine, side)?);
        }
        let rate = at(machine, call, 1)?;
        give(machine, Rc::new(Sound::new(rate, sides)))
    }),
    ("soundFrom", 2, |machine, call| {
        let (bytes, rate) = (machine.read_bytes(&machine.argument(call, 0)).unwrap_or_default(), at(machine, call, 1)?);
        match Sound::read(&bytes) {
            Some(sound) => give(machine, Rc::new(if rate > 0.0 { sound.at_rate(rate) } else { sound })),
            None => Ok(Value::Null),
        }
    }),
    ("soundFacts", 1, |machine, call| {
        let sound: Rc<Sound> = get(machine, call, 0)?;
        Ok(machine.list([sound.rate, sound.length as f64, sound.count as f64].map(Value::from).into()).into())
    }),
    ("soundSides", 2, |machine, call| {
        let (sound, rate): (Rc<Sound>, f64) = (get(machine, call, 0)?, at(machine, call, 1)?);
        if sound.length > MAX_OPEN {
            return Err(machine.range_error("Out of memory: the sound is too long"));
        }
        let sides = Sound::new(sound.rate, sound.open()).at_rate(rate).open();
        let sides = sides.into_iter().map(|side| packed(machine, side.into_iter())).collect();
        Ok(machine.list(sides).into())
    }),
    // Os programas que fazem som: quais têm de responder, o que ouviram e o que dizem.
    ("deskWaiting", 1, |machine, call| {
        let ids = desk(machine, call)?.waiting().iter().map(|node| f64::from(node.id.get()).into()).collect();
        Ok(machine.list(ids).into())
    }),
    ("scriptId", 2, |machine, call| {
        node(machine, call, 0)?.id.set(at(machine, call, 1)? as u32);
        Ok(Value::Undefined)
    }),
    ("listen", 1, |machine, call| {
        let node = node(machine, call, 0)?;
        let mut pairs = Vec::new();
        if let Kind::Script(script) = &mut *node.kind.borrow_mut() {
            pairs = script.input.drain(..script.size.min(script.input.len())).collect();
        }
        let sides = Vec::from([packed(machine, pairs.iter().map(|pair| pair[0])), packed(machine, pairs.iter().map(|pair| pair[1]))]);
        Ok(machine.list(sides).into())
    }),
    ("speak", 3, |machine, call| {
        let (left, right) = (machine.argument(call, 1), machine.argument(call, 2));
        let (node, left, right) = (node(machine, call, 0)?, floats(machine, &left)?, floats(machine, &right)?);
        if let Kind::Script(script) = &mut *node.kind.borrow_mut() {
            script.output.extend(left.into_iter().zip(right).map(|(left, right)| [left, right]));
        }
        Ok(Value::Undefined)
    }),
    // Em que estado está um leitor, para quem lê a página em texto.
    ("note", 2, |machine, call| {
        let Some(node) = node_of(machine, &machine.argument(call, 0)) else { return Ok(Value::Undefined) };
        let text = machine.text_argument(call, 1)?.show();
        world(machine).values.insert(node, page::Value { text, on: false });
        Ok(Value::Undefined)
    }),
    // Os leitores de música.
    ("player", 1, |machine, call| {
        let player = Rc::new(RefCell::new(Player::new(get(machine, call, 0)?)));
        world(machine).hall.add_player(&player);
        give(machine, player)
    }),
    // Onde vai, quanto dura, se está a tocar, e se acabou desde a última vez que se perguntou.
    ("playerFacts", 1, |machine, call| {
        let player: Reader = get(machine, call, 0)?;
        let mut player = player.borrow_mut();
        let is_over = core::mem::take(&mut player.is_over);
        let (rate, seconds) = (player.sound.rate, player.sound.seconds());
        Ok(machine.list(Vec::from([(player.at / rate).into(), seconds.into(), player.is_playing.into(), is_over.into()])).into())
    }),
    ("playerSet", 3, |machine, call| {
        let player: Reader = get(machine, call, 0)?;
        let (name, value) = (machine.text_argument(call, 1)?.show(), at(machine, call, 2)?);
        let mut player = player.borrow_mut();
        match &name[..] {
            "at" => player.at = (value * player.sound.rate).clamp(0.0, player.sound.length as f64),
            "volume" => player.volume = value as f32,
            "speed" => player.speed = value,
            "loop" => player.is_looping = value != 0.0,
            _ => player.is_playing = value != 0.0,
        }
        Ok(Value::Undefined)
    }),
];
