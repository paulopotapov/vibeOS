//! Números impossíveis de adivinhar, para as chaves das ligações seguras. O acaso vem
//! da máquina (virtio-rng), e depois estica-se com ChaCha20.

use alloc::vec::Vec;

use crate::arch::IrqGuard;
use crate::crypto::chacha;
use crate::crypto::hash::Sha256;
use crate::sync::Mutex;
use crate::virtio::{self, Kind, Part, Queue};
use crate::{clock, memory, scheduler};

/// O segredo de onde sai tudo. Fica vazio se a máquina não tiver acaso para dar.
static SEED: Mutex<Option<[u8; 32]>> = Mutex::new(None);

const SIZE: usize = 64;

/// Falso se a máquina não tiver de onde tirar números ao acaso.
pub fn init() -> bool {
    let Some(luck) = ask_device() else { return false };
    let mut hash = Sha256::new();
    hash.add(&luck);
    hash.add(&clock::counter().to_le_bytes());
    *SEED.lock() = Some(hash.finish());
    true
}

fn ask_device() -> Option<Vec<u8>> {
    let device = *virtio::find(Kind::Entropy).first()?;
    device.negotiate(0)?;
    let mut queue = Queue::new(device, 0, 8)?;
    // A página fica para sempre com o dispositivo, que lhe pode mexer quando quiser.
    let address = memory::zeroed_pages(1)?.as_ptr() as usize;
    device.start();
    let deadline = scheduler::deadline(2_000);
    let mut luck = Vec::new();
    while luck.len() < SIZE {
        if clock::counter() >= deadline {
            return None;
        }
        queue.submit(&[Part::Receive { address, len: SIZE }])?;
        queue.notify();
        let len = loop {
            let _guard = IrqGuard::new();
            if let Some((_, len)) = queue.finished() {
                if len == 0 || len > SIZE {
                    return None;
                }
                break len.min(SIZE - luck.len());
            }
            if !device.wait(Some(deadline)) {
                return None;
            }
        };
        luck.extend_from_slice(unsafe { core::slice::from_raw_parts(address as *const u8, len) });
    }
    unsafe { core::ptr::write_bytes(address as *mut u8, 0, SIZE) };
    Some(luck)
}

/// Enche `out`. Falso, e sem mexer em nada, se não houver acaso a sério.
#[must_use]
pub fn fill(out: &mut [u8]) -> bool {
    let mut seed = SEED.lock();
    let Some(key) = &mut *seed else { return false };
    let mut nonce = [0; 12];
    nonce[..8].copy_from_slice(&clock::counter().to_le_bytes());
    // O começo passa a ser o segredo seguinte, para não se poder voltar atrás.
    let first = chacha::block(key, 0, &nonce);
    for (index, part) in out.chunks_mut(64).enumerate() {
        part.copy_from_slice(&chacha::block(key, index as u32 + 1, &nonce)[..part.len()]);
    }
    key.copy_from_slice(&first[..32]);
    true
}

/// O melhor número que se conseguir arranjar.
pub fn number() -> u64 {
    let mut bytes = [0; 8];
    if fill(&mut bytes) { u64::from_le_bytes(bytes) } else { clock::random() }
}
