//! A placa de rede virtio: duas filas, uma para o que chega e outra para o que sai.

use alloc::vec::Vec;
use core::ptr;

use crate::interrupts::Handler;
use crate::memory;
use crate::net::wire::Mac;
use crate::virtio::{self, Kind, Part, Queue};

const FRAMES: usize = 64;
/// Cada pacote tem à frente um cabeçalho da placa, que aqui vai sempre a zeros.
const HEADER: usize = 12;
const SLOT: usize = 2048;
const HAS_MAC: u64 = 1 << 5;

pub struct Nic {
    pub mac: Mac,
    incoming: Queue,
    outgoing: Queue,
    /// Metade para receber, metade para mandar. Nunca é libertada.
    memory: usize,
    /// Que pedaço de memória é o de cada pedido.
    in_places: [u16; FRAMES],
    out_places: [u16; FRAMES],
    out_free: Vec<u16>,
}

impl Nic {
    /// `handler` corre a cada IRQ e deve acordar quem chama `read`.
    pub fn open(handler: Handler) -> Option<Self> {
        let device = *virtio::find(Kind::Network).first()?;
        if device.negotiate(HAS_MAC)? & HAS_MAC == 0 {
            return None;
        }
        let mut nic = Self {
            mac: core::array::from_fn(|index| device.config_byte(index)),
            incoming: Queue::new(device, 0, FRAMES as u16)?,
            outgoing: Queue::new(device, 1, FRAMES as u16)?,
            memory: memory::zeroed_pages((2 * FRAMES * SLOT).div_ceil(4096))?.as_ptr() as usize,
            in_places: [0; FRAMES],
            out_places: [0; FRAMES],
            out_free: (0..FRAMES as u16).collect(),
        };
        device.start_with(handler);
        for place in 0..FRAMES as u16 {
            nic.offer(place)?;
        }
        nic.incoming.notify();
        Some(nic)
    }

    fn offer(&mut self, place: u16) -> Option<()> {
        let address = self.memory + usize::from(place) * SLOT;
        let request = self.incoming.submit(&[Part::Receive { address, len: SLOT }])?;
        self.in_places[usize::from(request)] = place;
        Some(())
    }

    /// Entrega os pacotes que chegaram. Diz se havia algum.
    pub fn read(&mut self, mut deliver: impl FnMut(&[u8])) -> bool {
        let mut any = false;
        while let Some((request, len)) = self.incoming.finished() {
            any = true;
            let place = self.in_places[usize::from(request)];
            if (HEADER..=SLOT).contains(&len) {
                let start = self.memory + usize::from(place) * SLOT + HEADER;
                deliver(unsafe { core::slice::from_raw_parts(start as *const u8, len - HEADER) });
            }
            if self.offer(place).is_none() {
                break;
            }
        }
        if any {
            self.incoming.notify();
        }
        any
    }

    /// Manda um pacote. Se a placa estiver cheia, perde-se, como em qualquer rede.
    pub fn send(&mut self, frame: &[u8]) {
        while let Some((request, _)) = self.outgoing.finished() {
            self.out_free.push(self.out_places[usize::from(request)]);
        }
        if frame.len() > SLOT - HEADER {
            return;
        }
        let Some(place) = self.out_free.pop() else { return };
        let address = self.memory + (FRAMES + usize::from(place)) * SLOT;
        unsafe {
            ptr::write_bytes(address as *mut u8, 0, HEADER);
            ptr::copy_nonoverlapping(frame.as_ptr(), (address + HEADER) as *mut u8, frame.len());
        }
        if let Some(request) = self.outgoing.submit(&[Part::Send { address, len: HEADER + frame.len() }]) {
            self.out_places[usize::from(request)] = place;
            self.outgoing.notify();
        } else {
            self.out_free.push(place);
        }
    }
}
