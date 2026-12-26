//! O som das páginas: a mesa onde os programas delas ligam ondas, gravações, volumes, filtros e
//! ecos uns aos outros (o "Web Audio"), e os leitores de música. Aqui só se fazem contas: quem
//! manda o resultado para a placa é o navegador, em `hall.rs`.
//!
//! Tudo anda em blocos de 128 amostras. Cada peça pede o bloco às que tem ligadas à entrada, faz
//! o que tem a fazer e guarda-o, para o caso de haver mais quem o peça.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::rc::{Rc, Weak};
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::sync::atomic::{AtomicUsize, Ordering};

mod codes;
mod effects;
mod fft;
pub mod hall;
pub mod mp3;
pub mod param;
mod sound;
mod wave;

use crate::maths::{cos, floor, pow, sin, sqrt};
pub use effects::FILTERS;
use effects::{answer, calm, decibels, filter, Echo, Squeezer};
use fft::Fft;
use param::Param;
pub use sound::{Reel, Sound};
pub use wave::Wave;

/// Quantas amostras se fazem de cada vez.
pub const BLOCK: usize = 128;
/// Quantas peças pode haver em fila, umas atrás das outras.
const MAX_DEPTH: usize = 256;
/// Quanto tempo de som se guarda para quem o quer desenhar.
const HEARD: usize = 32_768;

fn ceil(x: f64) -> f64 {
    -floor(-x)
}

/// Em que profundidade se vai.
static DEPTH: AtomicUsize = AtomicUsize::new(0);

/// Um bocadinho de som, de um lado só ou dos dois.
#[derive(Clone)]
pub struct Block {
    pub sides: [[f32; BLOCK]; 2],
    pub is_stereo: bool,
    pub is_silent: bool,
}

impl Default for Block {
    fn default() -> Self {
        Block { sides: [[0.0; BLOCK]; 2], is_stereo: false, is_silent: true }
    }
}

impl Block {
    /// Junta outro som a este. Um som de um lado só ouve-se igual nos dois.
    pub fn add(&mut self, other: &Block, gain: f32) {
        if other.is_silent || gain == 0.0 {
            return;
        }
        self.is_silent = false;
        if other.is_stereo && !self.is_stereo {
            self.sides[1] = self.sides[0];
            self.is_stereo = true;
        }
        for (side, own) in self.sides.iter_mut().enumerate().take(1 + usize::from(self.is_stereo)) {
            mix(own, &other.sides[if other.is_stereo { side } else { 0 }], gain);
        }
    }

    /// Os dois lados juntos num só.
    pub fn mono(&self, mut take: impl FnMut(usize, f32)) {
        for at in 0..BLOCK {
            take(at, if self.is_stereo { (self.sides[0][at] + self.sides[1][at]) / 2.0 } else { self.sides[0][at] });
        }
    }

    fn clear(&mut self) {
        *self = Block::default();
    }

    /// Os lados que contam.
    fn own(&mut self) -> &mut [[f32; BLOCK]] {
        let count = 1 + usize::from(self.is_stereo);
        &mut self.sides[..count]
    }
}

/// De onde vem o som que entra numa peça. As que separam os lados têm uma saída para cada um.
pub struct Link {
    pub node: Rc<Node>,
    pub side: usize,
}

impl Link {
    pub fn pull(&self, start: u64) -> Rc<Block> {
        let block = self.node.pull(start);
        if !matches!(*self.node.kind.borrow(), Kind::Split) {
            return block;
        }
        let side = self.side.min(1);
        if side == 1 && !block.is_stereo || block.is_silent {
            return Rc::default();
        }
        Rc::new(Block { sides: [block.sides[side], [0.0; BLOCK]], is_stereo: false, is_silent: false })
    }
}

/// Quando é que uma peça que faz som começa e acaba.
#[derive(Default)]
pub struct Turn {
    pub start: Option<f64>,
    pub stop: Option<f64>,
    pub is_over: bool,
}

impl Turn {
    /// Quanto já devia ter andado na primeira amostra, que a hora marcada calha entre duas.
    fn late(&self, at: usize, start: u64, rate: f64) -> f64 {
        let late = (start + at as u64) as f64 - self.start.unwrap_or(0.0) * rate;
        if (0.0..1.0).contains(&late) && late > 1e-6 { late } else { 0.0 }
    }

    /// Que amostras deste bloco se ouvem.
    fn part(&mut self, start: u64, rate: f64) -> core::ops::Range<usize> {
        let place = |time: f64| (ceil(time * rate - 1e-6 - start as f64)).clamp(0.0, BLOCK as f64) as usize;
        let Some(from) = self.start.filter(|_| !self.is_over).map(place) else { return 0..0 };
        let to = self.stop.map_or(BLOCK, |stop| if stop * rate - start as f64 >= BLOCK as f64 { BLOCK } else { place(stop) });
        self.is_over |= self.stop.is_some_and(|stop| stop * rate <= (start + BLOCK as u64) as f64);
        from..to.max(from)
    }
}

/// Uma gravação a tocar.
#[derive(Default)]
pub struct Tape {
    pub sound: Option<Rc<Sound>>,
    pub offset: f64,
    /// Quanto se toca dela, se não for até ao fim.
    pub length: Option<f64>,
    pub is_looping: bool,
    pub from: f64,
    pub to: f64,
    /// Onde vai, em amostras da gravação, e quantas já tocou.
    at: f64,
    done: f64,
    is_running: bool,
    reel: Reel,
}

/// Um leitor de música: o de uma etiqueta `<audio>`.
pub struct Player {
    pub sound: Rc<Sound>,
    pub at: f64,
    pub is_playing: bool,
    pub is_looping: bool,
    pub volume: f32,
    pub speed: f64,
    /// Chegou ao fim desde a última vez que se viu.
    pub is_over: bool,
    /// Há uma mesa a tratar dele.
    pub is_taken: bool,
    reel: Reel,
}

impl Player {
    pub fn new(sound: Rc<Sound>) -> Self {
        Player { sound, at: 0.0, is_playing: false, is_looping: false, volume: 1.0, speed: 1.0, is_over: false, is_taken: false, reel: Reel::default() }
    }

    pub fn play(&mut self, rate: f64) -> Block {
        let mut block = Block::default();
        if !self.is_playing {
            return block;
        }
        block.is_stereo = self.sound.count > 1;
        let step = self.sound.rate / rate * self.speed.clamp(0.0625, 16.0);
        let length = self.sound.length as f64;
        for at in 0..BLOCK {
            if self.at >= length {
                if !self.is_looping {
                    (self.at, self.is_playing, self.is_over) = (length, false, true);
                    break;
                }
                self.at = 0.0;
            }
            let pair = self.reel.curve(&self.sound, self.at);
            (block.sides[0][at], block.sides[1][at]) = (pair[0] * self.volume, pair[1] * self.volume);
            self.at += step;
        }
        block.is_silent = self.volume == 0.0;
        block
    }
}

/// O som entre duas amostras. `wraps` é o princípio e o fim do que se repete.
fn between(reel: &mut Reel, sound: &Sound, place: f64, wraps: Option<(usize, usize)>) -> [f32; 2] {
    let first = place as usize;
    let part = (place - first as f64) as f32;
    let a = reel.at(sound, first);
    if part == 0.0 {
        return a;
    }
    let b = match wraps {
        Some((from, to)) if first + 1 >= to => reel.at(sound, from),
        // Para lá do fim, continua para onde ia.
        None if first + 1 >= sound.length => {
            let before = reel.at(sound, first.saturating_sub(1));
            [2.0 * a[0] - before[0], 2.0 * a[1] - before[1]]
        }
        _ => reel.at(sound, first + 1),
    };
    [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part]
}

/// Ouve o que passa, para quem o quer desenhar.
pub struct Ear {
    pub size: usize,
    pub least: f64,
    pub most: f64,
    pub smooth: f64,
    heard: VecDeque<f32>,
    before: Vec<f32>,
    /// Quando se fizeram as contas da última vez.
    when: u64,
}

impl Ear {
    /// As últimas amostras que passaram.
    pub fn samples(&self) -> Vec<f32> {
        let missing = self.size.saturating_sub(self.heard.len());
        core::iter::repeat_n(0.0, missing).chain(self.heard.iter().skip(self.heard.len().saturating_sub(self.size)).copied()).collect()
    }

    /// Quanto há de cada nota, em decibéis.
    pub fn notes(&mut self, now: u64) -> Vec<f32> {
        let half = self.size / 2;
        if self.before.len() != half {
            self.before = alloc::vec![0.0; half];
            self.when = u64::MAX;
        }
        if self.when != now {
            self.when = now;
            let mut real = self.samples();
            let mut other = alloc::vec![0.0; self.size];
            for (at, value) in real.iter_mut().enumerate() {
                let turn = core::f64::consts::TAU * at as f64 / self.size as f64;
                *value *= (0.42 - 0.5 * cos(turn) + 0.08 * cos(2.0 * turn)) as f32;
            }
            Fft::new(self.size).forward(&mut real, &mut other);
            for at in 0..half {
                let much = sqrt(f64::from(real[at] * real[at] + other[at] * other[at])) / self.size as f64;
                let old = f64::from(self.before[at]);
                self.before[at] = (old * self.smooth + much * (1.0 - self.smooth)) as f32;
            }
        }
        self.before.iter().map(|much| if *much > 0.0 { decibels((*much).into()) as f32 } else { f32::NEG_INFINITY }).collect()
    }
}

pub enum Kind {
    /// Soma o que entra e multiplica-o.
    Gain,
    /// Só soma: é onde tudo vai dar.
    End,
    Wave { wave: Rc<Wave>, turn: Turn, at: f64 },
    Tape { tape: Box<Tape>, turn: Turn },
    Constant(Turn),
    Filter { kind: usize, state: [[f64; 4]; 2] },
    Delay { heard: Vec<[f32; 2]>, at: usize, is_stereo: bool },
    Pan,
    /// Um sítio à volta de quem ouve: onde ele está, para onde olha e o que tem por cima.
    Space { near: f64, far: f64, fall: f64, way: usize, ear: Rc<Cell<[f64; 9]>> },
    Squeeze(Box<Squeezer>),
    Ear(Box<Ear>),
    Shape(Rc<[f32]>),
    Echo { sides: Vec<Echo>, scale: f32 },
    Split,
    Join,
    Media(Rc<RefCell<Player>>),
    /// Um programa da página é que faz o som, com o que lhe chega. Pede-se-lhe com avanço.
    Script(Box<Script>),
}

/// O que se troca com um programa que faz som: `size` amostras de cada vez.
pub struct Script {
    pub size: usize,
    pub input: Vec<[f32; 2]>,
    pub output: VecDeque<[f32; 2]>,
}

pub struct Node {
    pub kind: RefCell<Kind>,
    pub inputs: Vec<RefCell<Vec<Link>>>,
    pub params: Vec<Param>,
    rate: f64,
    out: RefCell<Rc<Block>>,
    /// O bloco que já está feito, e o último em que se ouviu alguma coisa.
    done: Cell<u64>,
    loud: Cell<u64>,
    is_busy: Cell<bool>,
    /// O número por que os programas o conhecem.
    pub id: Cell<u32>,
}

const NEVER: u64 = u64::MAX;

impl Node {
    fn new(rate: f64, kind: Kind) -> Self {
        let any = |value: f32| Param::any(value);
        let half = (rate / 2.0) as f32;
        let detune = || any(0.0);
        let params = match &kind {
            Kind::Gain => Vec::from([any(1.0)]),
            Kind::Wave { .. } => Vec::from([Param::new(440.0, -half, half), detune()]),
            Kind::Tape { .. } => Vec::from([any(1.0).slow(), detune().slow()]),
            Kind::Constant(_) => Vec::from([any(1.0)]),
            Kind::Filter { .. } => Vec::from([Param::new(350.0, 0.0, half), detune(), any(1.0), any(0.0)]),
            Kind::Delay { heard, .. } => Vec::from([Param::new(0.0, 0.0, ((heard.len() - BLOCK - 1) as f64 / rate) as f32)]),
            Kind::Pan => Vec::from([Param::new(0.0, -1.0, 1.0)]),
            Kind::Space { .. } => [0.0, 0.0, 0.0, 1.0, 0.0, 0.0].map(any).into(),
            Kind::Squeeze(_) => Vec::from([
                Param::new(-24.0, -100.0, 0.0).slow(),
                Param::new(30.0, 0.0, 40.0).slow(),
                Param::new(12.0, 1.0, 20.0).slow(),
                Param::new(0.003, 0.0, 1.0).slow(),
                Param::new(0.25, 0.0, 1.0).slow(),
            ]),
            _ => Vec::new(),
        };
        let inputs = if matches!(kind, Kind::Join) { 2 } else { 1 };
        Node {
            kind: RefCell::new(kind),
            inputs: (0..inputs).map(|_| RefCell::default()).collect(),
            params,
            rate,
            out: RefCell::default(),
            done: Cell::new(NEVER),
            loud: Cell::new(0),
            is_busy: Cell::new(false),
            id: Cell::new(0),
        }
    }

    /// Já não vai dar mais som nenhum, nem há quem lhe possa mexer.
    fn is_finished(self: &Rc<Self>, start: u64) -> bool {
        match &*self.kind.borrow() {
            Kind::Wave { turn, .. } | Kind::Tape { turn, .. } | Kind::Constant(turn) => turn.is_over && self.done.get() != start,
            Kind::Media(_) | Kind::Script(_) => false,
            // O que falta sair de um eco ou de um filtro ainda se ouve um bocado.
            _ => Rc::strong_count(self) == 1 && self.inputs.iter().all(|links| links.borrow().is_empty()) && start > self.loud.get() + (self.rate * 4.0) as u64,
        }
    }

    /// O que chega a uma das entradas.
    fn hear(&self, input: usize, start: u64) -> Block {
        let mut sum = Block::default();
        let mut links = self.inputs[input].borrow_mut();
        links.retain(|link| !link.node.is_finished(start));
        links.iter().for_each(|link| sum.add(&link.pull(start), 1.0));
        sum
    }

    /// O som desta peça no bloco que começa em `start`.
    pub fn pull(&self, start: u64) -> Rc<Block> {
        if self.done.get() == start || self.is_busy.get() || DEPTH.load(Ordering::Relaxed) > MAX_DEPTH {
            return self.out.borrow().clone();
        }
        self.is_busy.set(true);
        DEPTH.fetch_add(1, Ordering::Relaxed);
        if matches!(*self.kind.borrow(), Kind::Delay { .. }) {
            let (times, _) = self.values(0, start);
            // Um atraso comprido sabe o que vai dar antes de ouvir: é o que deixa fechar um anel.
            let is_long = times.iter().all(|time| f64::from(*time) * self.rate >= BLOCK as f64);
            if is_long {
                self.keep(self.wait(&times), start);
            }
            let input = self.hear(0, start);
            self.write(&input);
            if !is_long {
                self.keep(self.wait(&times), start);
            }
            if let Kind::Delay { at, .. } = &mut *self.kind.borrow_mut() {
                *at += BLOCK;
            }
        } else {
            let input = if self.inputs.len() == 2 {
                let (left, right) = (self.hear(0, start), self.hear(1, start));
                let mut both = Block { is_stereo: true, is_silent: left.is_silent && right.is_silent, ..Block::default() };
                left.mono(|at, value| both.sides[0][at] = value);
                right.mono(|at, value| both.sides[1][at] = value);
                both
            } else {
                self.hear(0, start)
            };
            self.keep(self.work(input, start), start);
        }
        DEPTH.fetch_sub(1, Ordering::Relaxed);
        self.is_busy.set(false);
        self.out.borrow().clone()
    }

    fn keep(&self, block: Block, start: u64) {
        if !block.is_silent {
            self.loud.set(start);
        }
        // O bloco de antes serve outra vez, se já ninguém o tiver.
        let mut out = self.out.borrow_mut();
        match Rc::get_mut(&mut out) {
            Some(old) => *old = block,
            None => *out = Rc::new(block),
        }
        self.done.set(start);
    }

    /// O que entrou há um certo tempo.
    fn wait(&self, times: &[f32; BLOCK]) -> Block {
        let mut block = Block::default();
        let Kind::Delay { heard, at, is_stereo } = &*self.kind.borrow() else { return block };
        let size = heard.len();
        let mut most = 0.0f32;
        for (index, time) in times.iter().enumerate() {
            let place = ((*at + index) % size + size) as f64 - f64::from(*time) * self.rate;
            let first = floor(place);
            let part = (place - first) as f32;
            let (a, b) = (heard[first as usize % size], heard[(first as usize + 1) % size]);
            for side in 0..2 {
                let value = if part == 0.0 { a[side] } else { a[side] + (b[side] - a[side]) * part };
                block.sides[side][index] = value;
                most = most.max(value.abs());
            }
        }
        (block.is_stereo, block.is_silent) = (*is_stereo, most == 0.0);
        block
    }

    fn write(&self, input: &Block) {
        let Kind::Delay { heard, at, is_stereo } = &mut *self.kind.borrow_mut() else { return };
        let size = heard.len();
        *is_stereo |= input.is_stereo;
        for index in 0..BLOCK {
            let left = input.sides[0][index];
            heard[(*at + index) % size] = [left, if input.is_stereo { input.sides[1][index] } else { left }];
        }
    }

    fn values(&self, param: usize, start: u64) -> ([f32; BLOCK], bool) {
        let mut out = [0.0; BLOCK];
        let is_same = self.params[param].fill(start, self.rate, &mut out);
        (out, is_same)
    }

    fn work(&self, mut block: Block, start: u64) -> Block {
        let rate = self.rate;
        match &mut *self.kind.borrow_mut() {
            Kind::End | Kind::Split | Kind::Join | Kind::Delay { .. } => {}
            Kind::Gain => {
                let (gains, is_same) = self.values(0, start);
                if is_same && gains[0] == 0.0 {
                    block.clear();
                } else if !block.is_silent && !(is_same && gains[0] == 1.0) {
                    block.own().iter_mut().for_each(|side| side.iter_mut().zip(&gains).for_each(|(value, gain)| *value *= gain));
                }
            }
            Kind::Wave { wave, turn, at } => {
                block.clear();
                let part = turn.part(start, rate);
                let ((heights, is_same), (tunes, is_tuned)) = (self.values(0, start), self.values(1, start));
                if part.is_empty() {
                    return block;
                }
                block.is_silent = false;
                let tune = |at: usize| if tunes[at] == 0.0 { 1.0 } else { pow(2.0, f64::from(tunes[at]) / 1200.0) as f32 };
                let first = tune(0);
                let size = wave::SIZE as f64;
                // A versão da onda escolhe-se de vez em quando, que muda pouco.
                let few = if is_same && is_tuned { BLOCK } else { 4 };
                *at += turn.late(part.start, start, rate) * f64::from(heights[part.start] * first) * size / rate;
                for from in part.clone().step_by(few) {
                    let to = (from + few).min(part.end);
                    let height = |at: usize| heights[at] * if is_tuned { first } else { tune(at) };
                    let (low, high, mix) = wave.tables(height(from), rate as f32);
                    for index in from..to {
                        let whole = *at as usize & (wave::SIZE - 1);
                        let part = (*at - floor(*at)) as f32;
                        let next = (whole + 1) & (wave::SIZE - 1);
                        let read = |table: &[f32]| table[whole] + (table[next] - table[whole]) * part;
                        block.sides[0][index] = read(&low) * (1.0 - mix) + read(&high) * mix;
                        let step = f64::from(height(index)) * size / rate;
                        *at += step;
                        if *at >= size || *at < 0.0 {
                            *at -= floor(*at / size) * size;
                        }
                    }
                }
            }
            Kind::Constant(turn) => {
                block.clear();
                let part = turn.part(start, rate);
                let (values, _) = self.values(0, start);
                block.is_silent = part.is_empty();
                block.sides[0][part.clone()].copy_from_slice(&values[part]);
            }
            Kind::Tape { tape, turn } => {
                block.clear();
                let part = turn.part(start, rate);
                let (speed, tune) = (self.values(0, start).0[0], self.values(1, start).0[0]);
                let late = turn.late(part.start, start, rate);
                if !part.is_empty() && tape.play(part, late, f64::from(speed) * pow(2.0, f64::from(tune) / 1200.0), rate, &mut block) {
                    turn.is_over = true;
                }
            }
            Kind::Filter { kind, state } => {
                let is_quiet = state.iter().flatten().all(|value| value.abs() < 1e-9);
                if block.is_silent && is_quiet {
                    *state = [[0.0; 4]; 2];
                    return block;
                }
                let all = [0, 1, 2, 3].map(|param| self.values(param, start));
                let is_same = all.iter().all(|(_, is_same)| *is_same);
                let half = rate / 2.0;
                let few = if is_same { BLOCK } else { 4 };
                let is_stereo = block.is_stereo;
                if !is_stereo {
                    state[1] = state[0];
                }
                for from in (0..BLOCK).step_by(few) {
                    let [place, tune, width, gain] = [0, 1, 2, 3].map(|param| f64::from(all[param].0[from]));
                    let [b0, b1, b2, a1, a2] = filter(*kind, place * pow(2.0, tune / 1200.0) / half, width, gain);
                    for (side, [x1, x2, y1, y2]) in block.own().iter_mut().zip(state.iter_mut()) {
                        for value in &mut side[from..from + few] {
                            let x = f64::from(*value);
                            let y = b0 * x + b1 * *x1 + b2 * *x2 - a1 * *y1 - a2 * *y2;
                            (*x2, *x1, *y2, *y1) = (*x1, x, *y1, y);
                            *value = y as f32;
                        }
                    }
                }
                if !is_stereo {
                    state[1] = state[0];
                }
                block.is_silent = false;
            }
            Kind::Pan => {
                let (places, _) = self.values(0, start);
                if !block.is_silent {
                    pan(&mut block, |at| places[at].into());
                }
            }
            Kind::Space { near, far, fall, way, ear } => {
                let place = [0, 1, 2].map(|param| f64::from(self.values(param, start).0[0]));
                if block.is_silent {
                    return block;
                }
                let [px, py, pz, fx, fy, fz, ux, uy, uz] = ear.get();
                let away = [place[0] - px, place[1] - py, place[2] - pz];
                let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
                let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
                let unit = |a: [f64; 3]| {
                    let size = sqrt(dot(a, a));
                    if size > 0.0 { a.map(|value| value / size) } else { a }
                };
                let distance = sqrt(dot(away, away));
                // Só conta quanto está para a direita: de trás ouve-se como do espelho à frente.
                let right = unit(cross([fx, fy, fz], [ux, uy, uz]));
                let up = cross(right, unit([fx, fy, fz]));
                let away = unit(away);
                let height = dot(away, up);
                let side = dot(unit([0, 1, 2].map(|at| away[at] - up[at] * height)), right).clamp(-1.0, 1.0);
                let place = 2.0 / core::f64::consts::PI * crate::maths::atan2(side, sqrt(1.0 - side * side));
                let away = distance.max(*near);
                let gain = match way {
                    0 => 1.0 - fall.clamp(0.0, 1.0) * (distance.clamp(near.min(*far), near.max(*far)) - near.min(*far)) / (near.max(*far) - near.min(*far)).max(1e-9),
                    1 => if *near > 0.0 { *near / (*near + *fall * (away - *near)) } else { 0.0 },
                    _ => if *near > 0.0 { pow(away / *near, -*fall) } else { 0.0 },
                };
                pan(&mut block, |_| place);
                block.own().iter_mut().flatten().for_each(|value| *value *= gain as f32);
            }
            Kind::Squeeze(squeezer) => {
                let all = [0, 1, 2, 3, 4].map(|param| self.values(param, start).0[0]);
                if block.is_silent && start > self.loud.get() + rate as u64 {
                    return block;
                }
                let is_stereo = block.is_stereo;
                if !is_stereo {
                    block.sides[1] = block.sides[0];
                }
                squeezer.run(&mut block.sides, is_stereo, all, rate);
                block.is_silent = block.sides[0].iter().chain(&block.sides[1]).all(|value| *value == 0.0);
            }
            Kind::Ear(ear) => {
                let heard = &mut ear.heard;
                let over = (heard.len() + BLOCK).saturating_sub(HEARD);
                heard.drain(..over);
                block.mono(|_, value| heard.push_back(value));
            }
            Kind::Shape(curve) => {
                if curve.is_empty() {
                    return block;
                }
                let last = (curve.len() - 1) as f32;
                for value in block.own().iter_mut().flatten() {
                    let place = (last * 0.5 * (*value + 1.0)).clamp(0.0, last);
                    let first = place as usize;
                    let next = curve[(first + 1).min(curve.len() - 1)];
                    *value = curve[first] + (next - curve[first]) * (place - first as f32);
                }
                block.is_silent = false;
            }
            Kind::Echo { sides, scale } => {
                if sides.is_empty() {
                    block.clear();
                    return block;
                }
                let input = block.clone();
                block.is_stereo |= sides.len() > 1;
                for side in 0..1 + usize::from(block.is_stereo) {
                    let Some(echo) = sides.get_mut(side) else {
                        block.sides[side] = block.sides[0];
                        break;
                    };
                    echo.run(&input.sides[if input.is_stereo { side } else { 0 }], &mut block.sides[side]);
                    block.sides[side].iter_mut().for_each(|value| *value *= *scale);
                }
                block.is_silent = block.sides.iter().flatten().all(|value| value.abs() < 1e-7);
            }
            Kind::Media(player) => block = player.borrow_mut().play(rate),
            Kind::Script(script) => {
                for at in 0..BLOCK {
                    let left = block.sides[0][at];
                    script.input.push([left, if block.is_stereo { block.sides[1][at] } else { left }]);
                    // Se o programa se atrasar, cala-se.
                    let pair = script.output.pop_front().unwrap_or_default();
                    (block.sides[0][at], block.sides[1][at]) = (pair[0], pair[1]);
                }
                let extra = script.input.len().saturating_sub(4 * script.size);
                script.input.drain(..extra);
                (block.is_stereo, block.is_silent) = (true, block.sides.iter().flatten().all(|value| *value == 0.0));
            }
        }
        block
    }
}

impl Tape {
    /// Toca umas amostras. Verdade se chegou ao fim.
    fn play(&mut self, part: core::ops::Range<usize>, late: f64, speed: f64, rate: f64, block: &mut Block) -> bool {
        let Some(sound) = self.sound.clone().filter(|sound| sound.length > 0) else { return false };
        let step = speed.clamp(-1024.0, 1024.0) * sound.rate / rate;
        let length = sound.length as f64;
        let (mut from, mut to) = (0.0, length);
        if self.is_looping && self.from >= 0.0 && self.to > 0.0 && self.from < self.to {
            (from, to) = ((self.from * sound.rate).min(length), (self.to * sound.rate).min(length));
        }
        let wraps = self.is_looping.then_some((from as usize, ceil(to) as usize));
        if !self.is_running {
            (self.is_running, self.at) = (true, (self.offset * sound.rate + late * step).clamp(0.0, length));
        }
        let most = self.length.map_or(f64::INFINITY, |length| length * sound.rate);
        (block.is_stereo, block.is_silent) = (sound.count > 1, false);
        for index in part {
            let is_done = self.done >= most - 1e-6 || !self.is_looping && (self.at >= length || self.at < 0.0);
            if is_done {
                return true;
            }
            if self.is_looping && self.at >= to {
                self.at = from + (self.at - from) % (to - from).max(1.0);
            } else if self.is_looping && step < 0.0 && self.at < from {
                self.at = to - (from - self.at) % (to - from).max(1.0);
            }
            let pair = between(&mut self.reel, &sound, self.at.clamp(0.0, length - 1.0 / 1024.0), wraps);
            (block.sides[0][index], block.sides[1][index]) = (pair[0], pair[1]);
            self.at += step;
            self.done += step.abs();
        }
        false
    }
}

/// Põe um som mais para um lado, de -1 a 1.
fn pan(block: &mut Block, place: impl Fn(usize) -> f64) {
    let quarter = core::f64::consts::FRAC_PI_2;
    let mut known = (f64::NAN, 0.0, 0.0);
    let [left, right] = &mut block.sides;
    for at in 0..BLOCK {
        let place = place(at);
        if place != known.0 {
            let x = if !block.is_stereo { (place + 1.0) / 2.0 } else if place <= 0.0 { place + 1.0 } else { place };
            known = (place, cos(x * quarter) as f32, sin(x * quarter) as f32);
        }
        let (_, c, s) = known;
        (left[at], right[at]) = match (left[at], right[at]) {
            (one, _) if !block.is_stereo => (one * c, one * s),
            (l, r) if place <= 0.0 => (l + r * c, r * s),
            (l, r) => (l * c, r + l * s),
        };
    }
    block.is_stereo = true;
}

/// Uma mesa de um programa.
pub struct Desk {
    pub rate: f64,
    /// Quantas amostras já passaram.
    pub time: Cell<u64>,
    pub is_running: Cell<bool>,
    pub end: Rc<Node>,
    pub ear: Rc<Cell<[f64; 9]>>,
    /// O que está marcado para tocar, e o que já acabou e ainda não se disse.
    sources: RefCell<Vec<Rc<Node>>>,
    ended: RefCell<Vec<Rc<Node>>>,
    /// Quem tem de ouvir mesmo que não esteja ligado ao fim.
    ears: RefCell<Vec<Weak<Node>>>,
    all: RefCell<Vec<Weak<Node>>>,
}

impl Desk {
    pub fn new(rate: f64) -> Self {
        Desk {
            rate,
            time: Cell::new(0),
            is_running: Cell::new(false),
            end: Rc::new(Node::new(rate, Kind::End)),
            ear: Rc::new(Cell::new([0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 1.0, 0.0])),
            sources: RefCell::default(),
            ended: RefCell::default(),
            ears: RefCell::default(),
            all: RefCell::default(),
        }
    }

    pub fn now(&self) -> f64 {
        self.time.get() as f64 / self.rate
    }

    pub fn make(&self, kind: Kind) -> Rc<Node> {
        let is_ear = matches!(kind, Kind::Ear(_) | Kind::Script(_));
        let node = Rc::new(Node::new(self.rate, kind));
        if is_ear {
            self.ears.borrow_mut().push(Rc::downgrade(&node));
        }
        let mut all = self.all.borrow_mut();
        if all.len() == all.capacity() {
            all.retain(|node| node.strong_count() > 0);
        }
        all.push(Rc::downgrade(&node));
        node
    }

    /// Liga uma peça a outra. Ligar duas vezes não conta.
    pub fn join(from: &Rc<Node>, side: usize, links: &RefCell<Vec<Link>>) {
        let mut links = links.borrow_mut();
        if !links.iter().any(|link| Rc::ptr_eq(&link.node, from) && link.side == side) {
            links.push(Link { node: from.clone(), side });
        }
    }

    /// Desliga uma peça de tudo, ou só de outra.
    pub fn part(&self, from: &Rc<Node>, side: Option<usize>, to: Option<(&Rc<Node>, Option<usize>)>) {
        let cut = |links: &RefCell<Vec<Link>>| links.borrow_mut().retain(|link| !Rc::ptr_eq(&link.node, from) || side.is_some_and(|side| link.side != side));
        let clear = |node: &Rc<Node>| {
            node.inputs.iter().for_each(cut);
            node.params.iter().for_each(|param| cut(&param.inputs));
        };
        match to {
            Some((node, Some(param))) => node.params.get(param).into_iter().for_each(|param| cut(&param.inputs)),
            Some((node, None)) => node.inputs.iter().for_each(cut),
            None => {
                clear(&self.end);
                self.all.borrow().iter().filter_map(Weak::upgrade).for_each(|node| clear(&node));
            }
        }
    }

    /// Uma peça que faz som começou, ou está marcada para começar.
    pub fn start(&self, node: &Rc<Node>) {
        self.sources.borrow_mut().push(node.clone());
    }

    /// Faz o próximo bloco.
    pub fn next(&self) -> Rc<Block> {
        let start = self.time.get();
        let block = self.end.pull(start);
        let sources = self.sources.borrow().clone();
        for node in sources {
            node.pull(start);
        }
        self.ears.borrow_mut().retain(|ear| ear.upgrade().map(|ear| ear.pull(start)).is_some());
        self.sources.borrow_mut().retain(|node| {
            let is_over = matches!(&*node.kind.borrow(), Kind::Wave { turn, .. } | Kind::Tape { turn, .. } | Kind::Constant(turn) if turn.is_over);
            if is_over {
                self.ended.borrow_mut().push(node.clone());
            }
            !is_over
        });
        self.time.set(start + BLOCK as u64);
        block
    }

    /// Nada toca nem está para tocar, e já se calou o que faltava.
    pub fn is_idle(&self) -> bool {
        let is_fed = |node: Rc<Node>| matches!(&*node.kind.borrow(), Kind::Media(player) if player.borrow().is_playing) || matches!(&*node.kind.borrow(), Kind::Script(_));
        !self.all.borrow().iter().filter_map(Weak::upgrade).any(is_fed) && self.sources.borrow().is_empty() && self.time.get() > self.end.loud.get() + (self.rate * 4.0) as u64
    }

    /// Passam tantos blocos sem ninguém tocar.
    pub fn pass(&self, blocks: u64) {
        self.time.set(self.time.get() + blocks * BLOCK as u64);
    }

    pub fn has_ended(&self) -> bool {
        !self.ended.borrow().is_empty()
    }

    /// Os programas que já têm som que chegue para responder.
    pub fn waiting(&self) -> Vec<Rc<Node>> {
        let is_ready = |node: &Rc<Node>| matches!(&*node.kind.borrow(), Kind::Script(script) if script.input.len() >= script.size);
        self.ears.borrow().iter().filter_map(Weak::upgrade).filter(is_ready).collect()
    }

    pub fn is_waiting(&self) -> bool {
        !self.waiting().is_empty()
    }

    pub fn ended(&self) -> Vec<Rc<Node>> {
        self.ended.take()
    }

    /// Desfaz tudo. Um anel de ligações não se desfazia sozinho.
    pub fn close(&self) {
        self.is_running.set(false);
        self.sources.take();
        for node in self.all.take().iter().filter_map(Weak::upgrade).chain([self.end.clone()]) {
            node.inputs.iter().for_each(|links| drop(links.take()));
            node.params.iter().for_each(|param| drop(param.inputs.take()));
        }
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.close();
    }
}

// As peças que precisam de mais do que o nome.

impl Kind {
    pub fn delay(most: f64, rate: f64) -> Self {
        Kind::Delay { heard: alloc::vec![[0.0; 2]; (most * rate) as usize + 2 * BLOCK + 2], at: 0, is_stereo: false }
    }

    pub fn ear() -> Self {
        Kind::Ear(Box::new(Ear { size: 2048, least: -100.0, most: -30.0, smooth: 0.8, heard: VecDeque::new(), before: Vec::new(), when: NEVER }))
    }

    pub fn squeeze(rate: f64) -> Self {
        Kind::Squeeze(Box::new(Squeezer::new(rate)))
    }

    /// O eco de uma sala gravada.
    pub fn echo(room: &Sound, is_calm: bool) -> Self {
        let sides = room.open();
        let scale = if is_calm { calm(&sides, room.rate) } else { 1.0 };
        Kind::Echo { sides: sides.iter().take(2).map(|side| Echo::new(side)).collect(), scale }
    }
}

impl Node {
    /// Quantos decibéis está um compressor a tirar.
    pub fn taken(&self) -> f32 {
        if let Kind::Squeeze(squeezer) = &*self.kind.borrow() { squeezer.taken } else { 0.0 }
    }

    /// O que um filtro faz a uma nota.
    pub fn response(&self, hertz: f32) -> (f32, f32) {
        let Kind::Filter { kind, .. } = &*self.kind.borrow() else { return (0.0, 0.0) };
        let [place, tune, width, gain] = [0, 1, 2, 3].map(|param| f64::from(self.params[param].now()));
        answer(filter(*kind, place * pow(2.0, tune / 1200.0) / (self.rate / 2.0), width, gain), f64::from(hertz) / (self.rate / 2.0))
    }
}

#[cfg(target_os = "none")]
core::arch::global_asm!(include_str!("audio.s"), options(raw));

#[cfg(target_os = "none")]
unsafe extern "C" {
    fn mix_block(out: *mut f32, from: *const f32, gain: f32);
    fn press_block(out: *mut [i16; 2], left: *const f32, right: *const f32);
}

#[cfg(target_os = "none")]
fn mix(out: &mut [f32; BLOCK], from: &[f32; BLOCK], gain: f32) {
    // SAFETY: a função mexe só em 128 amostras de cada, que é o que lá está.
    unsafe { mix_block(out.as_mut_ptr(), from.as_ptr(), gain) }
}

/// O que `audio.s` faz, por extenso: os testes comparam o resto com isto.
#[cfg(not(target_os = "none"))]
fn mix(out: &mut [f32; BLOCK], from: &[f32; BLOCK], gain: f32) {
    out.iter_mut().zip(from).for_each(|(out, from)| *out += from * gain);
}

impl Block {
    /// As amostras tal como a placa de som as quer.
    #[cfg(target_os = "none")]
    pub fn press(&self) -> [[i16; 2]; BLOCK] {
        let mut out = [[0; 2]; BLOCK];
        // SAFETY: são 128 amostras de cada lado, e 128 pares para as receber.
        unsafe { press_block(out.as_mut_ptr(), self.sides[0].as_ptr(), self.sides[usize::from(self.is_stereo)].as_ptr()) }
        out
    }
}
