//! A memória do kernel: toda a RAM que sobra depois dele, para pedir e devolver.
//! É daqui que vêm `Box`, `Vec` e `String`.

use core::alloc::{GlobalAlloc, Layout};
use core::ptr::{self, NonNull};

use crate::arch::IrqGuard;
use crate::heap::Heap;
use crate::paging::PAGE;

static mut HEAP: Heap = Heap::new();

fn with<T>(action: impl FnOnce(&mut Heap) -> T) -> T {
    let _guard = IrqGuard::new();
    action(unsafe { &mut *(&raw mut HEAP) })
}

/// Entrega ao kernel a RAM de `start` a `end`.
///
/// # Safety
/// Tem de estar mapeada e ninguém mais a pode usar.
pub unsafe fn init(start: usize, end: usize) {
    with(|heap| unsafe { heap.add(start, end) });
}

#[derive(Clone, Copy, PartialEq)]
pub struct Usage {
    pub used: usize,
    pub peak: usize,
    pub capacity: usize,
    pub blocks: usize,
}

pub fn usage() -> Usage {
    with(|heap| Usage { used: heap.used(), peak: heap.peak(), capacity: heap.capacity(), blocks: heap.blocks() })
}

/// O que nunca se dá aos programas nem às janelas deles: o kernel precisa sempre de algum para
/// continuar a responder, nem que seja para dizer que já não há.
const RESERVE: usize = 8 << 20;

/// Ainda há estes bytes para dar a um programa?
pub fn has_room(bytes: usize) -> bool {
    let usage = usage();
    (usage.capacity - usage.used).checked_sub(RESERVE).is_some_and(|spare| bytes <= spare)
}

/// Páginas inteiras, seguidas e a zeros. Libertam-se como qualquer memória.
pub fn zeroed_pages(count: usize) -> Option<NonNull<u8>> {
    let size = count.checked_mul(PAGE)?;
    let pointer = with(|heap| heap.allocate(size, PAGE))?;
    unsafe { ptr::write_bytes(pointer.as_ptr(), 0, size) };
    Some(pointer)
}

/// # Safety
/// `pages` tem de vir de `zeroed_pages` e já ninguém o pode usar.
pub unsafe fn free_pages(pages: NonNull<u8>) {
    with(|heap| unsafe { heap.free(pages) });
}

struct Allocator;

#[global_allocator]
static ALLOCATOR: Allocator = Allocator;

unsafe impl GlobalAlloc for Allocator {
    #[inline(never)]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        crate::heap::unknown(with(|heap| heap.allocate(layout.size(), layout.align())).map_or(ptr::null_mut(), NonNull::as_ptr))
    }

    #[inline(never)]
    unsafe fn dealloc(&self, pointer: *mut u8, _: Layout) {
        let pointer = crate::heap::unknown(pointer);
        with(|heap| unsafe { heap.free(NonNull::new_unchecked(pointer)) });
    }

    #[inline(never)]
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let pointer = crate::heap::unknown(pointer);
        unsafe {
            if with(|heap| heap.resize_in_place(NonNull::new_unchecked(pointer), size)) {
                return pointer;
            }
            let new = self.alloc(Layout::from_size_align_unchecked(size, layout.align()));
            if !new.is_null() {
                ptr::copy_nonoverlapping(pointer, new, layout.size().min(size));
                self.dealloc(pointer, layout);
            }
            new
        }
    }
}
