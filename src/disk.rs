//! Onde os ficheiros ficam guardados: um disco virtio, ou, se a VM não tiver
//! nenhum, um bocado de RAM que se perde ao desligar.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use core::ptr;

use crate::arch::IrqGuard;
use crate::fs::{self, Block, BLOCK};
use crate::memory;
use crate::scheduler;
use crate::virtio::{self, Device, Kind, Part, Queue};

const SECTOR: usize = 512;
const READ: u32 = 0;
const WRITE: u32 = 1;
const FLUSH: u32 = 4;
const CAN_FLUSH: u64 = 1 << 9;
const TIMEOUT_MS: u64 = 10_000;
const RAM_BLOCKS: u32 = 4096; // 16 MiB

pub struct VirtioDisk {
    device: Device,
    queue: Queue,
    blocks: u32,
    can_flush: bool,
    /// Uma página para os dados e outra para o pedido e a resposta. O disco só
    /// mexe nesta memória, que nunca é libertada.
    buffer: *mut u8,
    /// Deixou de responder: um pedido antigo ainda pode escrever em `buffer`.
    dead: bool,
}

unsafe impl Send for VirtioDisk {}

impl VirtioDisk {
    fn open() -> Option<Self> {
        let device = *virtio::find(Kind::Disk).first()?;
        let features = device.negotiate(CAN_FLUSH)?;
        let queue = Queue::new(device, 0, 8)?;
        let sectors = u64::from(device.config(0)) | u64::from(device.config(4)) << 32;
        let buffer = memory::zeroed_pages(2)?.as_ptr();
        device.start();
        Some(Self {
            device,
            queue,
            blocks: u32::try_from(sectors * SECTOR as u64 / BLOCK as u64).unwrap_or(u32::MAX),
            can_flush: features & CAN_FLUSH != 0,
            buffer,
            dead: false,
        })
    }

    fn request(&mut self, kind: u32, block: u32) -> bool {
        const HEADER: usize = 16;
        if self.dead {
            return false;
        }
        let data = self.buffer as usize;
        let header = data + BLOCK;
        let status = header + HEADER;
        unsafe {
            ptr::write_volatile(header as *mut [u32; 2], [kind, 0]);
            let sector = u64::from(block) * (BLOCK / SECTOR) as u64;
            ptr::write_volatile((header + 8) as *mut u64, sector);
            ptr::write_volatile(status as *mut u8, 0xff);
        }
        let header = Part::Send { address: header, len: HEADER };
        let answer = Part::Receive { address: status, len: 1 };
        let submitted = match kind {
            READ => self.queue.submit(&[header, Part::Receive { address: data, len: BLOCK }, answer]),
            WRITE => self.queue.submit(&[header, Part::Send { address: data, len: BLOCK }, answer]),
            _ => self.queue.submit(&[header, answer]),
        };
        if submitted.is_none() {
            return false;
        }
        self.queue.notify();
        let deadline = scheduler::deadline(TIMEOUT_MS);
        let _guard = IrqGuard::new();
        while self.queue.finished().is_none() {
            if !self.device.wait(Some(deadline)) {
                self.dead = true;
                return false;
            }
        }
        unsafe { ptr::read_volatile(status as *const u8) == 0 }
    }
}

pub enum Disk {
    Virtio(VirtioDisk),
    Ram(BTreeMap<u32, Box<Block>>),
}

impl Disk {
    pub fn open() -> Self {
        VirtioDisk::open().map_or_else(|| Disk::Ram(BTreeMap::new()), Disk::Virtio)
    }

    pub fn is_permanent(&self) -> bool {
        matches!(self, Disk::Virtio(_))
    }
}

impl fs::Disk for Disk {
    fn blocks(&self) -> u32 {
        match self {
            Disk::Virtio(disk) => disk.blocks,
            Disk::Ram(_) => RAM_BLOCKS,
        }
    }

    fn read(&mut self, block: u32, data: &mut Block) -> bool {
        match self {
            Disk::Virtio(disk) => {
                let good = disk.request(READ, block);
                if good {
                    unsafe { ptr::copy_nonoverlapping(disk.buffer, data.as_mut_ptr(), BLOCK) };
                }
                good
            }
            Disk::Ram(blocks) => {
                *data = blocks.get(&block).map_or([0; BLOCK], |block| **block);
                true
            }
        }
    }

    fn write(&mut self, block: u32, data: &Block) -> bool {
        match self {
            Disk::Virtio(disk) => {
                if disk.dead {
                    return false;
                }
                unsafe { ptr::copy_nonoverlapping(data.as_ptr(), disk.buffer, BLOCK) };
                disk.request(WRITE, block)
            }
            Disk::Ram(blocks) => {
                blocks.insert(block, Box::new(*data));
                true
            }
        }
    }

    fn flush(&mut self) -> bool {
        match self {
            Disk::Virtio(disk) => !disk.can_flush || disk.request(FLUSH, 0),
            Disk::Ram(_) => true,
        }
    }
}
