//! Uma ligação TCP: transforma pacotes que se podem perder, repetir ou trocar de
//! ordem numa fila de bytes certinha em cada direção.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use super::wire::{Ip, Segment, ACK, FIN, MAX_SEGMENT, PSH, RST, SYN};

/// Quanto se guarda em cada direção.
const ROOM: usize = 65_535;
const FIRST_TIMEOUT: u64 = 1_000;
const MIN_TIMEOUT: u64 = 200;
const MAX_TIMEOUT: u64 = 30_000;
/// Quantas vezes seguidas se repete sem resposta antes de desistir.
const MAX_TRIES: u32 = 8;
/// Quanto se espera no fim por pacotes atrasados.
const LINGER: u64 = 5_000;
/// Quantos bocados fora de ordem se guardam.
const MAX_AHEAD: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Do outro lado ninguém atende.
    Refused,
    /// O outro lado cortou a ligação.
    Reset,
    /// O outro lado deixou de responder.
    TimedOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Pediu-se para ligar.
    Calling,
    /// Alguém pediu para ligar e já se disse que sim.
    Answering,
    Open,
    /// Acabou tudo bem; espera-se só por atrasados.
    Lingering,
    Closed,
}

pub struct Tcp {
    pub local: u16,
    pub remote: (Ip, u16),
    pub state: State,
    pub error: Option<Error>,

    /// O que falta confirmar e o que falta mandar, a começar em `unconfirmed`.
    outgoing: VecDeque<u8>,
    unconfirmed: u32,
    /// O próximo número a mandar, e o maior que já se mandou.
    next: u32,
    highest: u32,
    /// Quanto o outro lado aceita, e quanto se acha que a rede aguenta.
    window: usize,
    network: usize,
    threshold: usize,
    max_segment: usize,
    /// Não vai haver mais nada para mandar.
    closing: bool,
    end_confirmed: bool,
    duplicates: u32,
    probe: bool,

    timer: Option<u64>,
    timeout: u64,
    tries: u32,
    /// Média do tempo de ida e volta e quanto costuma variar.
    round_trip: Option<(u64, u64)>,
    /// Um número que se está a cronometrar, e quando saiu.
    timing: Option<(u32, u64)>,

    incoming: VecDeque<u8>,
    /// O próximo número que se espera do outro lado.
    expected: u32,
    /// Chegou antes do que devia vir primeiro.
    ahead: Vec<(u32, Vec<u8>)>,
    end_at: Option<u32>,
    finished: bool,
    must_confirm: bool,
    offered: usize,
    linger_until: u64,
}

/// `a` vem depois de `b`? Os números dão a volta aos 32 bits.
fn after(a: u32, b: u32) -> bool {
    a.wrapping_sub(b) as i32 > 0
}

impl Tcp {
    fn new(local: u16, remote: (Ip, u16), first: u32, state: State) -> Self {
        Self {
            local,
            remote,
            state,
            error: None,
            outgoing: VecDeque::new(),
            unconfirmed: first,
            next: first,
            highest: first,
            window: 0,
            network: 4 * MAX_SEGMENT,
            threshold: ROOM,
            // O que a norma manda usar enquanto o outro lado não disser.
            max_segment: 536,
            closing: false,
            end_confirmed: false,
            duplicates: 0,
            probe: false,
            timer: None,
            timeout: FIRST_TIMEOUT,
            tries: 0,
            round_trip: None,
            timing: None,
            incoming: VecDeque::new(),
            expected: 0,
            ahead: Vec::new(),
            end_at: None,
            finished: false,
            must_confirm: false,
            offered: ROOM,
            linger_until: 0,
        }
    }

    /// Liga para alguém. `first` é o primeiro número, que deve ser ao acaso.
    pub fn call(local: u16, remote: (Ip, u16), first: u32) -> Self {
        Self::new(local, remote, first, State::Calling)
    }

    /// Atende um pedido de ligação.
    pub fn answer(remote: Ip, request: &Segment, first: u32) -> Self {
        let mut tcp = Self::new(request.to, (remote, request.from), first, State::Answering);
        tcp.meet(request);
        tcp
    }

    /// O primeiro segmento do outro lado diz onde ele começa e quanto aceita.
    fn meet(&mut self, segment: &Segment) {
        self.expected = segment.sequence.wrapping_add(1);
        self.window = segment.window.into();
        if let Some(size) = segment.max_segment {
            self.max_segment = usize::from(size).clamp(64, MAX_SEGMENT);
        }
    }

    pub fn is_connected(&self) -> bool {
        self.state == State::Open
    }

    /// Guarda dados para mandar. Devolve quantos couberam.
    pub fn write(&mut self, data: &[u8]) -> usize {
        if self.closing || self.error.is_some() || self.state == State::Closed {
            return 0;
        }
        let count = data.len().min(ROOM - self.outgoing.len());
        self.outgoing.extend(&data[..count]);
        count
    }

    /// Tira dados que já chegaram. Zero quer dizer que ainda não há, ou, com
    /// `is_finished`, que não vai haver mais.
    pub fn read(&mut self, data: &mut [u8]) -> usize {
        let count = data.len().min(self.incoming.len());
        for (to, from) in data.iter_mut().zip(self.incoming.drain(..count)) {
            *to = from;
        }
        // Se se tinha dito para parar ou quase, avisa-se que já há espaço.
        if self.offered < ROOM / 2 && self.room() >= self.offered + ROOM / 4 {
            self.must_confirm = true;
        }
        count
    }

    pub fn has_data(&self) -> bool {
        !self.incoming.is_empty()
    }

    pub fn is_finished(&self) -> bool {
        self.finished && self.incoming.is_empty()
    }

    /// Não há mais nada para mandar. O que já lá estava ainda vai.
    pub fn close(&mut self) {
        self.closing = true;
        if self.state == State::Calling {
            self.state = State::Closed;
        }
    }

    fn fail(&mut self, error: Error) {
        self.error.get_or_insert(error);
        self.state = State::Closed;
        self.timer = None;
    }

    fn room(&self) -> usize {
        ROOM - self.incoming.len()
    }

    /// Chegou um segmento desta ligação.
    pub fn receive(&mut self, segment: &Segment, now: u64) {
        match self.state {
            State::Closed => return,
            State::Calling => {
                let answers = segment.has(ACK) && segment.acknowledge == self.next && self.next != self.unconfirmed;
                if segment.has(ACK) && !answers {
                    return;
                }
                if segment.has(RST) {
                    if answers {
                        self.fail(Error::Refused);
                    }
                    return;
                }
                if !segment.has(SYN) || !answers {
                    return;
                }
                self.meet(segment);
                self.unconfirmed = segment.acknowledge;
                self.confirmed(now);
                self.timer = None;
                self.state = State::Open;
                self.must_confirm = true;
                return;
            }
            _ => {}
        }
        let len = segment.data.len() as u32;
        let end = segment.sequence.wrapping_add(len);
        let limit = self.expected.wrapping_add(self.offered as u32);
        if segment.has(RST) {
            // Só se acredita num corte que venha no sítio certo.
            if segment.sequence == self.expected {
                self.fail(Error::Reset);
            } else if after(segment.sequence, self.expected) && after(limit, segment.sequence) {
                self.must_confirm = true;
            }
            return;
        }
        let too_old = after(self.expected, end) || end == self.expected && len > 0 && !segment.has(FIN);
        let too_new = after(segment.sequence, limit);
        if segment.has(SYN) || too_old || too_new {
            self.must_confirm = true;
            // Um pedido repetido quer dizer que a resposta se perdeu.
            if self.state == State::Answering && segment.has(SYN) {
                self.next = self.unconfirmed;
            }
            if !too_old || segment.has(SYN) {
                return;
            }
        }
        if !segment.has(ACK) || !self.take_acknowledge(segment, now) || too_old {
            return;
        }
        self.take_data(segment, limit);
        if self.finished && self.closing && self.end_confirmed && self.state == State::Open {
            self.state = State::Lingering;
            self.linger_until = now + LINGER;
            self.timer = None;
        }
    }

    /// Trata do que o outro lado diz ter recebido. Falso se isso não fizer sentido.
    fn take_acknowledge(&mut self, segment: &Segment, now: u64) -> bool {
        let number = segment.acknowledge;
        if after(number, self.highest) {
            self.must_confirm = true;
            return false;
        }
        if self.state == State::Answering {
            if number != self.highest || number == self.unconfirmed {
                return false;
            }
            self.unconfirmed = number;
            self.next = number;
            self.state = State::Open;
            self.window = segment.window.into();
            self.confirmed(now);
            self.timer = None;
            return true;
        }
        if after(self.unconfirmed, number) {
            return true;
        }
        let old_window = core::mem::replace(&mut self.window, segment.window.into());
        self.tries = 0;
        let count = number.wrapping_sub(self.unconfirmed) as usize;
        if count == 0 {
            if old_window == 0 && self.window > 0 {
                // O que se mandou para ver se havia espaço foi deitado fora.
                self.go_back(now);
                return true;
            }
            // A mesma resposta três vezes seguidas: perdeu-se um, mas os
            // seguintes chegaram. Repete-se já, sem esperar.
            let repeated = segment.data.is_empty() && !segment.has(FIN) && old_window == self.window && self.next != self.unconfirmed;
            self.duplicates = if repeated { self.duplicates + 1 } else { 0 };
            if self.duplicates == 3 {
                self.threshold = (self.in_flight() / 2).max(2 * self.max_segment);
                self.network = self.threshold;
                self.go_back(now);
            }
            return true;
        }
        self.duplicates = 0;
        if count > self.outgoing.len() {
            self.end_confirmed = true;
        }
        self.outgoing.drain(..count.min(self.outgoing.len()));
        self.unconfirmed = number;
        if after(number, self.next) {
            self.next = number;
        }
        // Ao princípio duplica-se de cada vez; depois sobe-se devagar.
        self.network += if self.network < self.threshold { count.min(self.max_segment) } else { (self.max_segment * self.max_segment / self.network).max(1) };
        self.network = self.network.min(4 * ROOM);
        self.confirmed(now);
        self.timer = (self.next != self.unconfirmed).then_some(now + self.timeout);
        true
    }

    /// Algo foi confirmado: acerta-se quanto tempo se espera por uma resposta.
    fn confirmed(&mut self, now: u64) {
        self.tries = 0;
        let Some((number, start)) = self.timing else { return };
        if after(number, self.unconfirmed) {
            return;
        }
        self.timing = None;
        let taken = now.saturating_sub(start);
        let (average, spread) = match self.round_trip {
            None => (taken, taken / 2),
            Some((average, spread)) => ((7 * average + taken) / 8, (3 * spread + average.abs_diff(taken)) / 4),
        };
        self.round_trip = Some((average, spread));
        self.timeout = (average + (4 * spread).max(10)).clamp(MIN_TIMEOUT, MAX_TIMEOUT);
    }

    fn take_data(&mut self, segment: &Segment, limit: u32) {
        if self.finished {
            // O outro lado já tinha acabado; está a repetir.
            self.must_confirm |= !segment.data.is_empty() || segment.has(FIN);
            return;
        }
        self.must_confirm |= !segment.data.is_empty();
        let mut start = segment.sequence;
        let mut data = &segment.data[..];
        if after(self.expected, start) {
            data = &data[(self.expected.wrapping_sub(start) as usize).min(data.len())..];
            start = self.expected;
        }
        let fits = limit.wrapping_sub(start) as usize;
        if segment.has(FIN) && data.len() <= fits {
            self.end_at = Some(start.wrapping_add(data.len() as u32));
            self.must_confirm = true;
        }
        data = &data[..data.len().min(fits)];
        if !data.is_empty() {
            if start != self.expected {
                if self.ahead.len() < MAX_AHEAD && !self.ahead.iter().any(|(other, kept)| *other == start && kept.len() >= data.len()) {
                    self.ahead.push((start, Vec::from(data)));
                }
            } else {
                self.incoming.extend(data);
                self.expected = start.wrapping_add(data.len() as u32);
            }
        }
        // Isto pode ter tapado o buraco antes de algo que já cá estava.
        while let Some(index) = self.ahead.iter().position(|(start, _)| !after(*start, self.expected)) {
            let (start, data) = self.ahead.swap_remove(index);
            let known = self.expected.wrapping_sub(start) as usize;
            if known < data.len() {
                self.incoming.extend(&data[known..]);
                self.expected = start.wrapping_add(data.len() as u32);
            }
        }
        if self.end_at == Some(self.expected) {
            self.finished = true;
            self.expected = self.expected.wrapping_add(1);
            self.ahead.clear();
        }
    }

    fn in_flight(&self) -> usize {
        self.next.wrapping_sub(self.unconfirmed) as usize
    }

    /// Volta a mandar a partir do que falta confirmar.
    fn go_back(&mut self, now: u64) {
        self.next = self.unconfirmed;
        self.timing = None;
        self.timer = Some(now + self.timeout);
    }

    /// Faz o que já está na hora.
    fn check_time(&mut self, now: u64) {
        if self.state == State::Lingering && now >= self.linger_until {
            self.state = State::Closed;
        }
        if self.timer.is_none_or(|timer| now < timer) {
            return;
        }
        self.tries += 1;
        if self.tries > MAX_TRIES {
            return self.fail(Error::TimedOut);
        }
        self.timeout = (self.timeout * 2).min(MAX_TIMEOUT);
        if self.window == 0 && self.state == State::Open {
            // Só se quer saber se já há espaço do outro lado.
            self.probe = true;
        } else {
            self.threshold = (self.in_flight() / 2).max(2 * self.max_segment);
            self.network = self.max_segment;
        }
        self.go_back(now);
    }

    pub fn wake_at(&self) -> Option<u64> {
        match self.state {
            State::Closed => None,
            State::Lingering => Some(self.linger_until),
            _ => self.timer,
        }
    }

    /// Junta a `out` tudo o que se pode mandar agora.
    pub fn send(&mut self, now: u64, out: &mut Vec<Segment>) {
        self.check_time(now);
        match self.state {
            State::Closed => return,
            State::Calling | State::Answering => {
                if self.next == self.unconfirmed {
                    let flags = if self.state == State::Calling { SYN } else { SYN | ACK };
                    let segment = Segment { max_segment: Some(MAX_SEGMENT as u16), ..self.segment(flags, Vec::new()) };
                    out.push(segment);
                    self.advance(1, now);
                }
                return;
            }
            _ => {}
        }
        loop {
            let sent = self.in_flight();
            let window = if core::mem::take(&mut self.probe) { 1 } else { self.window.min(self.network) };
            let waiting = self.outgoing.len().saturating_sub(sent);
            let count = waiting.min(self.max_segment).min(window.saturating_sub(sent));
            let is_last = count == waiting;
            // O fim ocupa um número a seguir ao último byte.
            let end = self.closing && is_last && sent <= self.outgoing.len() && !self.end_confirmed;
            // Um bocadinho enquanto o resto não couber só fazia pacotes a mais.
            let tiny = !is_last && count < self.max_segment && sent > 0;
            if (count == 0 || tiny) && !end {
                if waiting > 0 && sent == 0 && self.timer.is_none() {
                    self.timer = Some(now + self.timeout);
                }
                break;
            }
            let data: Vec<u8> = self.outgoing.range(sent..sent + count).copied().collect();
            let flags = ACK | if is_last && count > 0 { PSH } else { 0 } | if end { FIN } else { 0 };
            out.push(self.segment(flags, data));
            self.must_confirm = false;
            self.advance(count as u32 + u32::from(end), now);
            if end {
                break;
            }
        }
        if core::mem::take(&mut self.must_confirm) {
            out.push(self.segment(ACK, Vec::new()));
        }
    }

    fn segment(&mut self, flags: u8, data: Vec<u8>) -> Segment {
        self.offered = self.room();
        Segment {
            from: self.local,
            to: self.remote.1,
            sequence: self.next,
            acknowledge: if flags & ACK != 0 { self.expected } else { 0 },
            flags,
            window: self.offered as u16,
            max_segment: None,
            data,
        }
    }

    fn advance(&mut self, count: u32, now: u64) {
        self.next = self.next.wrapping_add(count);
        if after(self.next, self.highest) {
            // Só se cronometra o que vai pela primeira vez: numa repetição não se
            // sabia a qual das duas era a resposta.
            self.highest = self.next;
            self.timing.get_or_insert((self.next, now));
        }
        self.timer.get_or_insert(now + self.timeout);
    }

    /// Corta a ligação sem cerimónia.
    pub fn abort(&mut self) -> Option<Segment> {
        let connected = matches!(self.state, State::Open | State::Answering);
        self.state = State::Closed;
        connected.then(|| self.segment(RST | ACK, Vec::new()))
    }
}

/// A resposta a um segmento que não é de nenhuma ligação.
pub fn refuse(segment: &Segment) -> Option<Segment> {
    if segment.has(RST) {
        return None;
    }
    let len = segment.data.len() as u32 + u32::from(segment.has(SYN)) + u32::from(segment.has(FIN));
    let (sequence, acknowledge, flags) = match segment.has(ACK) {
        true => (segment.acknowledge, 0, RST),
        false => (0, segment.sequence.wrapping_add(len), RST | ACK),
    };
    Some(Segment { from: segment.to, to: segment.from, sequence, acknowledge, flags, ..Segment::default() })
}
