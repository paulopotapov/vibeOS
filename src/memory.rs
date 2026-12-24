//! Primeira reserva de memória do kernel: arena fixa, sem libertação.
//! Só o CPU 0 executa Rust nesta fase. O cursor atómico evita sobreposição
//! se o escalonador cooperativo começar a fazer reservas mais tarde.

use core::ptr;
use core::slice;
use core::sync::atomic::{AtomicUsize, Ordering};

pub const CAPACITY: usize = 384 * 1024;
const MAX_ALIGNMENT: usize = 4096;

#[repr(align(4096))]
struct AlignedHeap {
    bytes: [u8; CAPACITY],
}

static mut HEAP: AlignedHeap = AlignedHeap { bytes: [0; CAPACITY] };
static NEXT: AtomicUsize = AtomicUsize::new(0);

pub fn used() -> usize {
    NEXT.load(Ordering::Acquire)
}

pub fn allocate(size: usize, align: usize) -> Option<&'static mut [u8]> {
    if size == 0 || !align.is_power_of_two() || align > MAX_ALIGNMENT {
        return None;
    }

    let mut current = NEXT.load(Ordering::Relaxed);
    loop {
        let aligned = current.checked_add(align - 1)? & !(align - 1);
        let end = aligned.checked_add(size)?;
        if end > CAPACITY {
            return None;
        }

        match NEXT.compare_exchange_weak(current, end, Ordering::AcqRel, Ordering::Relaxed) {
            Ok(_) => {
                // Cada reserva ganha uma região exclusiva e não sobreposta da arena.
                let base = unsafe { ptr::addr_of_mut!(HEAP.bytes).cast::<u8>() };
                let start = unsafe { base.add(aligned) };
                return Some(unsafe { slice::from_raw_parts_mut(start, size) });
            }
            Err(next) => current = next,
        }
    }
}
