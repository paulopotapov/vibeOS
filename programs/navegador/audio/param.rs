//! Um valor que os programas podem mandar mudar com o tempo: o volume de uma nota, a altura, o
//! corte de um filtro. Guarda o que está marcado e diz quanto vale em cada instante.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use super::{Block, Link, BLOCK};
use crate::maths::{exp, pow};

/// Quantas mudanças se podem marcar num valor.
const MAX_EVENTS: usize = 4096;

#[derive(Clone, Debug)]
pub enum Way {
    Jump,
    /// Chega ao valor em linha reta, à hora marcada.
    Line,
    /// O mesmo, a multiplicar em vez de somar.
    Power,
    /// Começa à hora marcada a aproximar-se do valor, tanto mais devagar quanto maior for isto.
    Near(f64),
    /// Passa por estes valores todos, durante este tempo.
    List(Rc<[f32]>, f64),
}

#[derive(Clone, Debug)]
struct Event {
    way: Way,
    value: f32,
    time: f64,
    /// Quanto valia quando chegou a vez dele. Só interessa ao `Near`.
    from: Option<f32>,
}

pub struct Param {
    /// O que vale quando não há nada marcado, ou antes do primeiro.
    value: Cell<f32>,
    pub least: f32,
    pub most: f32,
    events: RefCell<Vec<Event>>,
    /// Outros sons que mexem neste valor.
    pub inputs: RefCell<Vec<Link>>,
    /// Muda só uma vez por bloco.
    pub is_slow: Cell<bool>,
}

impl Param {
    pub fn new(value: f32, least: f32, most: f32) -> Self {
        Param { value: Cell::new(value), least, most, events: RefCell::default(), inputs: RefCell::default(), is_slow: Cell::new(false) }
    }

    pub fn any(value: f32) -> Self {
        Param::new(value, f32::MIN, f32::MAX)
    }

    pub fn slow(self) -> Self {
        self.is_slow.set(true);
        self
    }

    /// O que vale agora.
    pub fn now(&self) -> f32 {
        self.value.get().clamp(self.least, self.most)
    }

    /// Marca uma mudança. `now` é que horas são. Falso se chocar com uma lista de valores.
    pub fn mark(&self, way: Way, value: f32, time: f64, now: f64) -> bool {
        let mut events = self.events.borrow_mut();
        let end = |event: &Event| if let Way::List(_, length) = event.way { event.time + length } else { event.time };
        let own_end = if let Way::List(_, length) = way { time + length } else { time };
        let is_list = matches!(way, Way::List(..));
        let clashes = |event: &Event| {
            let is_inside = matches!(event.way, Way::List(..)) && time >= event.time && time < end(event);
            is_inside || is_list && event.time > time && event.time < own_end
        };
        if events.len() >= MAX_EVENTS || events.iter().any(clashes) {
            return false;
        }
        let time = time.max(now);
        let is_ramp = matches!(way, Way::Line | Way::Power);
        let at = events.partition_point(|event| event.time <= time);
        // Uma subida precisa de saber de onde parte.
        let start = match at.checked_sub(1).map(|at| &events[at]) {
            _ if !is_ramp => None,
            None => Some((now, self.value.get())),
            // O que se vinha a aproximar de um valor para onde está, ou nem começa.
            Some(Event { way: Way::Near(_), time: began, .. }) => {
                let time = began.max(now);
                Some((time, self.value_at(&events, time)))
            }
            Some(_) => None,
        };
        let at = match start {
            Some((time, value)) => {
                events.insert(at, Event { way: Way::Jump, value, time, from: None });
                at + 1
            }
            None => at,
        };
        events.insert(at, Event { way, value, time, from: None });
        true
    }

    /// Esquece o que estava marcado a partir desta hora. Com `is_held`, fica no valor que tinha
    /// nessa altura.
    pub fn cancel(&self, time: f64, is_held: bool) {
        let mut events = self.events.borrow_mut();
        let held = is_held.then(|| self.value_at(&events, time));
        events.retain(|event| event.time < time && !matches!(event.way, Way::List(_, length) if event.time + length > time));
        if let Some(value) = held {
            events.push(Event { way: Way::Jump, value, time, from: None });
        }
    }

    /// Quanto vale a uma certa hora.
    fn value_at(&self, events: &[Event], time: f64) -> f32 {
        let after = events.partition_point(|event| event.time <= time);
        let (began, value) = match events[..after].last() {
            None => (0.0, self.value.get()),
            Some(event) => match &event.way {
                Way::Near(slowness) => {
                    let from = event.from.unwrap_or_else(|| self.before(events, after - 1));
                    (event.time, near(from, event.value, time - event.time, *slowness))
                }
                Way::List(all, length) => {
                    if time < event.time + length {
                        return listed(all, (time - event.time) / length);
                    }
                    (event.time + length, all[all.len() - 1])
                }
                _ => (event.time, event.value),
            },
        };
        let Some(next) = events.get(after) else { return value };
        let part = ((time - began) / (next.time - began)).clamp(0.0, 1.0);
        match next.way {
            Way::Line => value + (next.value - value) * part as f32,
            Way::Power if value * next.value > 0.0 => value * pow(f64::from(next.value / value), part) as f32,
            _ => value,
        }
    }

    /// Quanto valia mesmo antes de chegar a vez de uma das mudanças.
    fn before(&self, events: &[Event], at: usize) -> f32 {
        // Uma sem fim à vista não conta com o que vem a seguir.
        self.value_at(&events[..at], events[at].time)
    }

    /// Os valores de um bloco que começa nesta amostra. Diz se são todos iguais.
    pub fn fill(&self, start: u64, rate: f64, out: &mut [f32; BLOCK]) -> bool {
        let mut events = self.events.borrow_mut();
        let mut is_same = true;
        if events.is_empty() {
            out.fill(self.value.get());
        } else {
            self.follow(&events, start, rate, out);
            is_same = out.iter().all(|value| *value == out[0]);
            // O que já passou não volta a fazer falta.
            let end = (start + BLOCK as u64) as f64 / rate;
            let past = events.partition_point(|event| event.time <= end).saturating_sub(1);
            if past < events.len() && events[past].time <= end {
                if let (Way::Near(_), None) = (&events[past].way, events[past].from) {
                    events[past].from = Some(self.before(&events, past));
                }
                events.drain(..past);
                let is_over = match events[0].way {
                    Way::Near(slowness) => end - events[0].time > slowness * 30.0,
                    Way::List(_, length) => end >= events[0].time + length,
                    _ => true,
                };
                self.value.set(out[BLOCK - 1]);
                if is_over && events.len() == 1 {
                    self.value.set(match &events[0].way {
                        Way::List(all, _) => all[all.len() - 1],
                        _ => events[0].value,
                    });
                    events.clear();
                }
            }
        }
        drop(events);
        let inputs = self.inputs.borrow();
        if !inputs.is_empty() {
            let mut sum = Block::default();
            inputs.iter().for_each(|link| sum.add(&link.pull(start), 1.0));
            if !sum.is_silent {
                is_same = false;
                sum.mono(|at, value| out[at] += value);
            }
        }
        if self.is_slow.get() {
            let value = out[0];
            out.fill(value);
            is_same = true;
        }
        out.iter_mut().for_each(|value| *value = if value.is_nan() { self.now() } else { value.clamp(self.least, self.most) });
        is_same
    }

    fn follow(&self, events: &[Event], start: u64, rate: f64, out: &mut [f32; BLOCK]) {
        let mut at = 0;
        while at < BLOCK {
            let time = (start + at as u64) as f64 / rate;
            let after = events.partition_point(|event| event.time <= time);
            // Até à próxima mudança é tudo a mesma conta.
            let until = events.get(after).map_or(BLOCK, |next| ((next.time * rate - start as f64) as usize).clamp(at, BLOCK - 1) + 1);
            let part = &mut out[at..until];
            let first = self.value_at(events, time);
            let is_ramp = events.get(after).is_some_and(|next| matches!(next.way, Way::Line | Way::Power));
            let is_moving = is_ramp || matches!(events[..after].last(), Some(Event { way: Way::Near(_), .. }));
            match events[..after].last() {
                Some(Event { way: Way::List(_, length), time: began, .. }) if time < began + length => {
                    for (index, value) in part.iter_mut().enumerate() {
                        *value = self.value_at(events, (start + (at + index) as u64) as f64 / rate);
                    }
                }
                _ if !is_moving => part.fill(first),
                // As contas a sério só se fazem de vez em quando: no meio vai-se a direito.
                _ => {
                    let mut from = first;
                    for (index, few) in part.chunks_mut(STEP).enumerate() {
                        let next = at + index * STEP + few.len();
                        let to = self.value_at_end(events, after, (start + next as u64) as f64 / rate);
                        let step = (to - from) / few.len() as f32;
                        few.iter_mut().enumerate().for_each(|(index, value)| *value = from + step * index as f32);
                        from = to;
                    }
                }
            }
            at = until;
        }
    }

    /// O mesmo que `value_at`, a seguir a mesma curva ainda que já se tenha passado do fim.
    fn value_at_end(&self, events: &[Event], after: usize, time: f64) -> f32 {
        match events.get(after) {
            Some(next) if next.time < time => match next.way {
                Way::Line | Way::Power => next.value,
                _ => self.value_at(&events[..after], time),
            },
            _ => self.value_at(events, time),
        }
    }

    /// Muda já, e esquece o que estava marcado para trás.
    pub fn set(&self, value: f32, now: f64) {
        if self.events.borrow().is_empty() {
            self.value.set(value);
        } else {
            self.mark(Way::Jump, value, now, now);
            self.value.set(value);
        }
    }
}

/// De quantas em quantas amostras se faz a conta de uma curva.
const STEP: usize = 16;

fn near(from: f32, to: f32, time: f64, slowness: f64) -> f32 {
    if slowness <= 0.0 { to } else { to + (from - to) * exp(-time / slowness) as f32 }
}

fn listed(all: &[f32], part: f64) -> f32 {
    let place = part.clamp(0.0, 1.0) * (all.len() - 1) as f64;
    let first = (place as usize).min(all.len() - 1);
    let next = (first + 1).min(all.len() - 1);
    all[first] + (all[next] - all[first]) * (place - first as f64) as f32
}
