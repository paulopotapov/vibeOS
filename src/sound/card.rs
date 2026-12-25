//! A placa de som virtio. Só se usa a primeira saída, sempre com 48 000 valores de 16
//! bits por segundo em cada lado.

use alloc::vec::Vec;

use crate::arch::IrqGuard;
use crate::virtio::{Device, Kind, Part, Queue};
use crate::{memory, scheduler, virtio};

/// Quantos valores vão em cada bocado, em cada lado: 10 milissegundos.
pub const PERIOD: usize = 480;
/// Bocados entregues de avanço. Mais dariam atraso; menos, cortes no som.
const AHEAD: usize = 5;
const BYTES: usize = PERIOD * 4;
const SLOT: usize = 2048;
const TIMEOUT_MS: u64 = 2_000;

const CONTROL_QUEUE: u32 = 0;
const SEND_QUEUE: u32 = 2;
const SET_PARAMETERS: u32 = 0x0101;
const PREPARE: u32 = 0x0102;
const RELEASE: u32 = 0x0103;
const START: u32 = 0x0104;
const STOP: u32 = 0x0105;
const OK: u32 = 0x8000;
const SIGNED_16: u32 = 5;
const RATE_48000: u32 = 7;

pub struct Card {
    device: Device,
    control: Queue,
    send: Queue,
    /// Um lugar por bocado, mais um para os pedidos de controlo. Nunca é libertada.
    memory: usize,
    free: Vec<u16>,
    /// Que lugar é o de cada pedido.
    places: [u16; 64],
}

impl Card {
    pub fn open() -> Option<Self> {
        let device = *virtio::find(Kind::Sound).first()?;
        device.negotiate(0)?;
        if device.config(4) == 0 {
            return None; // Não tem nenhuma saída.
        }
        let card = Self {
            device,
            control: Queue::new(device, CONTROL_QUEUE, 8)?,
            send: Queue::new(device, SEND_QUEUE, 64)?,
            memory: memory::zeroed_pages(((AHEAD + 1) * SLOT).div_ceil(4096))?.as_ptr() as usize,
            free: (0..AHEAD as u16).collect(),
            places: [0; 64],
        };
        device.start();
        Some(card)
    }

    /// Um pedido de controlo sobre a saída, que é a número zero.
    fn ask(&mut self, code: u32, more: &[u32]) -> Option<()> {
        let request = (self.memory + AHEAD * SLOT) as *mut u32;
        let answer = unsafe { request.add(64) };
        unsafe {
            for (index, word) in [code, 0].iter().chain(more).enumerate() {
                request.add(index).write_volatile(*word);
            }
            answer.write_volatile(0);
        }
        self.control.submit(&[
            Part::Send { address: request as usize, len: 4 * (2 + more.len()) },
            Part::Receive { address: answer as usize, len: 4 },
        ])?;
        self.control.notify();
        let deadline = scheduler::deadline(TIMEOUT_MS);
        let _guard = IrqGuard::new();
        while self.control.finished().is_none() {
            if !self.device.wait(Some(deadline)) {
                return None;
            }
        }
        (unsafe { answer.read_volatile() } == OK).then_some(())
    }

    pub fn start(&mut self) -> Option<()> {
        let format = 2 | SIGNED_16 << 8 | RATE_48000 << 16;
        self.ask(SET_PARAMETERS, &[(AHEAD * BYTES) as u32, BYTES as u32, 0, format])?;
        self.ask(PREPARE, &[])?;
        self.ask(START, &[])
    }

    /// Espera que se ouça o que falta e para.
    pub fn stop(&mut self) -> Option<()> {
        while self.free.len() < AHEAD {
            self.wait()?;
        }
        self.ask(STOP, &[])?;
        self.ask(RELEASE, &[])
    }

    /// Entrega um bocado, que `fill` escreve. Falso se já lá estiverem todos.
    pub fn send(&mut self, fill: impl FnOnce(&mut [i16])) -> bool {
        let Some(place) = self.free.pop() else { return false };
        let slot = self.memory + usize::from(place) * SLOT;
        // O número da saída, o som, e onde a placa diz que acabou.
        let (data, status) = (slot + 16, slot + 16 + BYTES);
        fill(unsafe { core::slice::from_raw_parts_mut(data as *mut i16, 2 * PERIOD) });
        let request = self.send.submit(&[
            Part::Send { address: slot, len: 4 },
            Part::Send { address: data, len: BYTES },
            Part::Receive { address: status, len: 8 },
        ]);
        match request {
            Some(request) => self.places[usize::from(request)] = place,
            None => self.free.push(place),
        }
        self.send.notify();
        request.is_some()
    }

    /// Dorme até a placa acabar um bocado. `None` se ela não responder.
    pub fn wait(&mut self) -> Option<()> {
        let deadline = scheduler::deadline(TIMEOUT_MS);
        let _guard = IrqGuard::new();
        loop {
            let before = self.free.len();
            while let Some((request, _)) = self.send.finished() {
                self.free.push(self.places[usize::from(request)]);
            }
            if self.free.len() > before {
                return Some(());
            }
            if !self.device.wait(Some(deadline)) {
                return None;
            }
        }
    }
}
