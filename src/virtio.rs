//! Dispositivos virtio: a forma como a QEMU oferece disco, ecrã, teclado, rato e
//! rede. Todos funcionam com filas partilhadas na RAM: o kernel põe lá pedidos,
//! o dispositivo trata deles e avisa por uma IRQ.

use alloc::vec::Vec;
use core::arch::asm;
use core::ptr::{read_volatile, write_volatile};

use crate::arch::{read32, write32};
use crate::{clock, terminal, interrupts, machine, memory, scheduler};

const MAGIC: usize = 0x000;
const VERSION: usize = 0x004;
const DEVICE_ID: usize = 0x008;
const DEVICE_FEATURES: usize = 0x010;
const DEVICE_FEATURES_SELECT: usize = 0x014;
const DRIVER_FEATURES: usize = 0x020;
const DRIVER_FEATURES_SELECT: usize = 0x024;
const QUEUE_SELECT: usize = 0x030;
const QUEUE_MAX: usize = 0x034;
const QUEUE_SIZE: usize = 0x038;
const QUEUE_READY: usize = 0x044;
const QUEUE_NOTIFY: usize = 0x050;
const IRQ_STATUS: usize = 0x060;
const IRQ_ACKNOWLEDGE: usize = 0x064;
const STATUS: usize = 0x070;
const QUEUE_DESCRIPTORS: usize = 0x080;
const QUEUE_AVAILABLE: usize = 0x090;
const QUEUE_USED: usize = 0x0a0;
const CONFIG: usize = 0x100;

const STATUS_ACKNOWLEDGE: u32 = 1;
const STATUS_DRIVER: u32 = 2;
const STATUS_READY: u32 = 4;
const STATUS_FEATURES: u32 = 8;

/// A versão atual da norma; sem isto era a antiga, que não suportamos.
const MODERN: u64 = 1 << 32;

#[derive(Clone, Copy)]
pub enum Kind {
    Network = 1,
    Disk = 2,
    Entropy = 4,
    Share = 9,
    Graphics = 16,
    Input = 18,
    Sound = 25,
}

/// Um dispositivo encontrado na máquina.
#[derive(Clone, Copy)]
pub struct Device {
    base: usize,
    irq: u32,
}

/// Todos os dispositivos deste tipo, pela ordem dos endereços.
pub fn find(kind: Kind) -> Vec<Device> {
    let mut found = Vec::new();
    machine::each_device("virtio,mmio", |base, irq| {
        let (magic, version, id) = unsafe { (read32(base + MAGIC), read32(base + VERSION), read32(base + DEVICE_ID)) };
        if magic == 0x7472_6976 && version == 2 && id == kind as u32 {
            found.push(Device { base, irq });
        }
    });
    found.sort_by_key(|device| device.base);
    found
}

impl Device {
    fn read(&self, register: usize) -> u32 {
        unsafe { read32(self.base + register) }
    }

    fn write(&self, register: usize, value: u32) {
        unsafe { write32(self.base + register, value) };
    }

    /// Combina com o dispositivo o que cada um sabe fazer. Devolve, de `wanted`,
    /// o que ele aceitou. Depois criam-se as filas e chama-se `start`.
    pub fn negotiate(&self, wanted: u64) -> Option<u64> {
        self.write(STATUS, 0);
        self.write(STATUS, STATUS_ACKNOWLEDGE);
        self.write(STATUS, STATUS_ACKNOWLEDGE | STATUS_DRIVER);
        let mut offered = 0;
        for half in 0..2 {
            self.write(DEVICE_FEATURES_SELECT, half);
            offered |= u64::from(self.read(DEVICE_FEATURES)) << (32 * half);
        }
        if offered & MODERN == 0 {
            return None;
        }
        let accepted = offered & wanted | MODERN;
        for half in 0..2 {
            self.write(DRIVER_FEATURES_SELECT, half);
            self.write(DRIVER_FEATURES, (accepted >> (32 * half)) as u32);
        }
        self.write(STATUS, STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES);
        (self.read(STATUS) & STATUS_FEATURES != 0).then_some(accepted & wanted)
    }

    pub fn start(&self) {
        self.start_with(|base| {
            acknowledge(base);
            scheduler::wake(base);
        });
    }

    /// Como `start`, mas a cada IRQ chama `handler`, que tem de começar por
    /// chamar `acknowledge` com o que recebe.
    pub fn start_with(&self, handler: interrupts::Handler) {
        interrupts::listen(self.irq, handler, self.base);
        self.write(STATUS, STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES | STATUS_READY);
    }

    /// Dorme até o dispositivo dizer alguma coisa, ou até ao prazo. Chamar com as
    /// IRQs bloqueadas desde que se viu que não havia nada, para não perder o aviso.
    pub fn wait(&self, deadline: Option<u64>) -> bool {
        if terminal::has_crashed() {
            // Já não há tarefas nem IRQs: fica-se a perguntar.
            return deadline.is_none_or(|deadline| clock::counter() < deadline);
        }
        scheduler::wait_on(self.base, deadline)
    }

    /// Configuração própria de cada tipo de dispositivo.
    pub fn config(&self, offset: usize) -> u32 {
        self.read(CONFIG + offset)
    }

    /// Um byte da configuração. Alguns campos só se podem ler assim.
    pub fn config_byte(&self, offset: usize) -> u8 {
        let value: u32;
        let address = self.base + CONFIG + offset;
        unsafe { asm!("ldrb {value:w}, [{address}]", value = out(reg) value, address = in(reg) address, options(nostack, preserves_flags)) };
        value as u8
    }

    pub fn set_config_byte(&self, offset: usize, value: u8) {
        let address = self.base + CONFIG + offset;
        unsafe { asm!("strb {value:w}, [{address}]", value = in(reg) u32::from(value), address = in(reg) address, options(nostack, preserves_flags)) };
    }
}

/// Diz ao dispositivo que a IRQ foi recebida.
pub fn acknowledge(base: usize) {
    unsafe { write32(base + IRQ_ACKNOWLEDGE, read32(base + IRQ_STATUS)) };
}

/// O dispositivo lê a RAM por conta própria: o que se escreveu antes tem de lá
/// estar antes do que se escreve depois.
fn barrier() {
    unsafe { asm!("dmb sy", options(nostack, preserves_flags)) };
}

const NEXT: u16 = 1;
const DEVICE_WRITES: u16 = 2;

#[repr(C)]
struct Descriptor {
    address: u64,
    len: u32,
    flags: u16,
    next: u16,
}

/// Um pedaço de memória de um pedido.
#[derive(Clone, Copy)]
pub enum Part {
    /// O dispositivo lê daqui.
    Send { address: usize, len: usize },
    /// O dispositivo escreve aqui.
    Receive { address: usize, len: usize },
}

/// Uma fila de pedidos. A memória dos pedidos tem de continuar a existir até
/// `finished` os devolver.
pub struct Queue {
    device: Device,
    index: u32,
    size: u16,
    descriptors: *mut Descriptor,
    available: *mut u16,
    used: *mut u16,
    free: Vec<u16>,
    seen: u16,
}

// Os apontadores são para memória que só esta fila usa.
unsafe impl Send for Queue {}

impl Queue {
    pub fn new(device: Device, index: u32, wanted: u16) -> Option<Self> {
        device.write(QUEUE_SELECT, index);
        let size = wanted.min(device.read(QUEUE_MAX) as u16);
        if size == 0 || !size.is_power_of_two() || device.read(QUEUE_READY) != 0 {
            return None;
        }
        // Descritores, depois a fila de ida, depois a de volta.
        let count = usize::from(size);
        let available = 16 * count;
        let used = (available + 6 + 2 * count).next_multiple_of(4);
        let total = used + 6 + 8 * count;
        let base = memory::zeroed_pages(total.div_ceil(4096))?.as_ptr() as usize;
        device.write(QUEUE_SIZE, size.into());
        for (register, address) in [
            (QUEUE_DESCRIPTORS, base),
            (QUEUE_AVAILABLE, base + available),
            (QUEUE_USED, base + used),
        ] {
            device.write(register, address as u32);
            device.write(register + 4, (address >> 32) as u32);
        }
        barrier();
        device.write(QUEUE_READY, 1);
        Some(Self {
            device,
            index,
            size,
            descriptors: base as *mut Descriptor,
            available: (base + available) as *mut u16,
            used: (base + used) as *mut u16,
            free: (0..size).rev().collect(),
            seen: 0,
        })
    }

    /// Entrega um pedido. Devolve o número dele, ou `None` se a fila está cheia.
    pub fn submit(&mut self, parts: &[Part]) -> Option<u16> {
        if parts.is_empty() || parts.len() > self.free.len() {
            return None;
        }
        let mut next = 0;
        // Do último para o primeiro, para cada um saber quem se segue.
        for (position, part) in parts.iter().enumerate().rev() {
            let index = self.free.pop()?;
            let (address, len, direction) = match *part {
                Part::Send { address, len } => (address, len, 0),
                Part::Receive { address, len } => (address, len, DEVICE_WRITES),
            };
            let more = if position + 1 < parts.len() { NEXT } else { 0 };
            let descriptor = Descriptor { address: address as u64, len: len as u32, flags: direction | more, next };
            unsafe { write_volatile(self.descriptors.add(index.into()), descriptor) };
            next = index;
        }
        unsafe {
            let position = read_volatile(self.available.add(1));
            write_volatile(self.available.add(2 + usize::from(position % self.size)), next);
            barrier();
            write_volatile(self.available.add(1), position.wrapping_add(1));
        }
        Some(next)
    }

    /// Avisa o dispositivo de que há pedidos novos.
    pub fn notify(&self) {
        barrier();
        self.device.write(QUEUE_NOTIFY, self.index);
    }

    /// O próximo pedido que já acabou: o número e quantos bytes foram escritos.
    pub fn finished(&mut self) -> Option<(u16, usize)> {
        unsafe {
            if read_volatile(self.used.add(1)) == self.seen {
                return None;
            }
            barrier();
            let entry = self.used.add(2).cast::<u32>().add(2 * usize::from(self.seen % self.size));
            let (first, len) = (read_volatile(entry) as u16, read_volatile(entry.add(1)));
            self.seen = self.seen.wrapping_add(1);
            let mut index = first;
            loop {
                let descriptor = self.descriptors.add(index.into());
                let (flags, next) = (read_volatile(&raw const (*descriptor).flags), read_volatile(&raw const (*descriptor).next));
                self.free.push(index);
                if flags & NEXT == 0 {
                    return Some((first, len as usize));
                }
                index = next;
            }
        }
    }
}
