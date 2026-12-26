//! Onde se junta tudo o que uma página está a tocar: as mesas dos programas dela e os leitores
//! das etiquetas. O navegador pede daqui um bloco de cada vez, ao ritmo da placa de som.

use alloc::collections::VecDeque;
use alloc::rc::{Rc, Weak};
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use super::{Block, Desk, Player, BLOCK};

/// Quantas amostras por segundo quer a placa.
pub const RATE: f64 = 48_000.0;

#[derive(Default)]
pub struct Hall {
    seats: RefCell<Vec<Seat>>,
    players: RefCell<Vec<Weak<RefCell<Player>>>>,
    pub is_muted: Cell<bool>,
}

/// Uma mesa, e o que falta passar do ritmo dela para o da placa.
struct Seat {
    desk: Rc<Desk>,
    rest: VecDeque<[f32; 2]>,
    at: f64,
}

impl Seat {
    fn next(&mut self, sum: &mut Block) {
        let is_same = self.desk.rate == RATE;
        if self.desk.is_idle() {
            self.desk.pass(if is_same { 1 } else { (self.desk.rate / RATE) as u64 + 1 });
            return;
        }
        if is_same {
            return sum.add(&self.desk.next(), 1.0);
        }
        let mut block = Block { is_stereo: true, is_silent: false, ..Block::default() };
        for at in 0..BLOCK {
            while self.at + 1.0 >= self.rest.len() as f64 {
                let next = self.desk.next();
                let right = usize::from(next.is_stereo);
                self.rest.extend((0..BLOCK).map(|at| [next.sides[0][at], next.sides[right][at]]));
            }
            let first = self.at as usize;
            let part = (self.at - first as f64) as f32;
            for side in 0..2 {
                let (a, b) = (self.rest[first][side], self.rest[first + 1][side]);
                block.sides[side][at] = a + (b - a) * part;
            }
            self.at += self.desk.rate / RATE;
        }
        let past = self.at as usize;
        self.rest.drain(..past);
        self.at -= past as f64;
        sum.add(&block, 1.0);
    }
}

impl Hall {
    pub fn add_desk(&self, desk: Rc<Desk>) {
        self.seats.borrow_mut().push(Seat { desk, rest: VecDeque::new(), at: 0.0 });
    }

    pub fn add_player(&self, player: &Rc<RefCell<Player>>) {
        self.players.borrow_mut().push(Rc::downgrade(player));
    }

    pub fn remove_desk(&self, desk: &Rc<Desk>) {
        self.seats.borrow_mut().retain(|seat| !Rc::ptr_eq(&seat.desk, desk));
    }

    /// Há alguma mesa ligada, mesmo que calada: o relógio dela tem de andar.
    pub fn is_live(&self) -> bool {
        self.seats.borrow().iter().any(|seat| seat.desk.is_running.get()) || self.is_playing()
    }

    /// Há um leitor de música a tocar.
    pub fn is_playing(&self) -> bool {
        self.players.borrow().iter().filter_map(Weak::upgrade).any(|player| player.borrow().is_playing)
    }

    /// Há alguma coisa para ouvir.
    pub fn is_loud(&self) -> bool {
        self.seats.borrow().iter().any(|seat| seat.desk.is_running.get() && !seat.desk.is_idle()) || self.is_playing()
    }

    /// Passou este tempo sem nada para ouvir.
    pub fn pass(&self, blocks: u64) {
        self.seats.borrow().iter().filter(|seat| seat.desk.is_running.get()).for_each(|seat| seat.desk.pass((blocks as f64 * seat.desk.rate / RATE) as u64));
    }

    /// O bloco que se ouve a seguir.
    pub fn next(&self) -> Block {
        let mut sum = Block::default();
        self.seats.borrow_mut().iter_mut().filter(|seat| seat.desk.is_running.get()).for_each(|seat| seat.next(&mut sum));
        let mut players = self.players.borrow_mut();
        players.retain(|player| player.strong_count() > 0);
        for player in players.iter().filter_map(Weak::upgrade) {
            let mut player = player.borrow_mut();
            // Os que estão ligados a uma mesa já se ouviram por ela.
            if !player.is_taken {
                sum.add(&player.play(RATE), 1.0);
            }
        }
        if self.is_muted.get() {
            sum = Block::default();
        }
        sum
    }

    /// Há um programa que tem de fazer som, e nada mais pode andar até ele responder.
    pub fn is_waiting(&self) -> bool {
        self.seats.borrow().iter().any(|seat| seat.desk.is_running.get() && seat.desk.is_waiting())
    }

    /// Algo acabou, e a página ainda não sabe.
    pub fn has_news(&self) -> bool {
        self.is_waiting() || self.seats.borrow().iter().any(|seat| seat.desk.has_ended()) || self.players.borrow().iter().filter_map(Weak::upgrade).any(|player| player.borrow().is_over)
    }
}
