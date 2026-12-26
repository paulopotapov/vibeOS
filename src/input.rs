//! Teclado e rato da VM: dispositivos virtio que mandam pequenos avisos, "a
//! tecla 30 desceu", "o rato está em x = 512".

use alloc::vec::Vec;

use crate::interrupts::Handler;
use crate::memory;
use crate::virtio::{self, Device, Kind, Part, Queue};

const EVENTS: usize = 64;
const EVENT_SIZE: usize = 8;

const KEY: u16 = 1;
const RELATIVE: u16 = 2;
const ABSOLUTE: u16 = 3;
const FIRST_BUTTON: u16 = 0x100;
const LEFT_BUTTON: u16 = 0x110;
const RIGHT_BUTTON: u16 = 0x111;
const WHEEL: u16 = 8;

#[derive(Clone, Copy, Debug)]
pub enum Input {
    /// Número da tecla no teclado, e se desceu ou subiu.
    Key(u16, bool),
    /// Posição do rato, de 0 a 1000000 em cada direção.
    MoveTo(Option<i32>, Option<i32>),
    /// O rato andou isto, em pontos.
    MoveBy(i32, i32),
    Left(bool),
    /// Carregaram no botão direito.
    Right,
    /// Para cima é positivo.
    Wheel(i32),
}

pub struct Source {
    queue: Queue,
    /// Onde o dispositivo escreve; nunca é libertado.
    memory: usize,
    /// Qual dos pedaços corresponde a cada pedido.
    places: [u16; EVENTS],
    /// Valor máximo da posição do rato em cada direção.
    limits: [i64; 2],
}

/// Todos os teclados e ratos. `handler` corre a cada IRQ deles e deve acordar
/// quem chama `read`.
pub fn open(handler: Handler) -> Vec<Source> {
    virtio::find(Kind::Input).into_iter().filter_map(|device| Source::open(device, handler)).collect()
}

impl Source {
    fn open(device: Device, handler: Handler) -> Option<Self> {
        device.negotiate(0)?;
        let queue = Queue::new(device, 0, EVENTS as u16)?;
        let memory = memory::zeroed_pages(1)?.as_ptr() as usize;
        let mut source = Self { queue, memory, places: [0; EVENTS], limits: [32_767; 2] };
        for (axis, limit) in source.limits.iter_mut().enumerate() {
            const AXIS_INFO: u8 = 0x12;
            device.set_config_byte(0, AXIS_INFO);
            device.set_config_byte(1, axis as u8);
            if device.config_byte(2) >= 8 {
                // A resposta começa no byte 8: mínimo e depois máximo.
                let bytes = [12, 13, 14, 15].map(|offset| device.config_byte(offset));
                *limit = i64::from(u32::from_le_bytes(bytes)).max(1);
            }
        }
        device.start_with(handler);
        for place in 0..EVENTS as u16 {
            source.offer(place)?;
        }
        source.queue.notify();
        Some(source)
    }

    fn offer(&mut self, place: u16) -> Option<()> {
        let address = self.memory + usize::from(place) * EVENT_SIZE;
        let request = self.queue.submit(&[Part::Receive { address, len: EVENT_SIZE }])?;
        self.places[usize::from(request)] = place;
        Some(())
    }

    /// Entrega tudo o que chegou desde a última vez.
    pub fn read(&mut self, mut deliver: impl FnMut(Input)) {
        let mut any = false;
        while let Some((request, _)) = self.queue.finished() {
            any = true;
            let place = self.places[usize::from(request)];
            let event = (self.memory + usize::from(place) * EVENT_SIZE) as *const u32;
            let (first, value) = unsafe { (event.read_volatile(), event.add(1).read_volatile() as i32) };
            let (kind, code) = (first as u16, (first >> 16) as u16);
            if self.offer(place).is_none() {
                break;
            }
            let scaled = |axis: usize| Some((i64::from(value) * 1_000_000 / self.limits[axis]) as i32);
            match (kind, code) {
                (KEY, LEFT_BUTTON) => deliver(Input::Left(value != 0)),
                (KEY, RIGHT_BUTTON) if value != 0 => deliver(Input::Right),
                (KEY, code) if code < FIRST_BUTTON => deliver(Input::Key(code, value != 0)),
                (RELATIVE, 0) => deliver(Input::MoveBy(value, 0)),
                (RELATIVE, 1) => deliver(Input::MoveBy(0, value)),
                (RELATIVE, WHEEL) => deliver(Input::Wheel(value)),
                (ABSOLUTE, 0) => deliver(Input::MoveTo(scaled(0), None)),
                (ABSOLUTE, 1) => deliver(Input::MoveTo(None, scaled(1))),
                _ => {}
            }
        }
        if any {
            self.queue.notify();
        }
    }
}
