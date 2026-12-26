//! Guarda uma coisa que várias tarefas usam, uma de cada vez. Quem chegar com a
//! porta fechada dorme até ela abrir.

use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, Ordering};

use crate::arch::IrqGuard;
use crate::scheduler;

pub struct Mutex<T> {
    locked: AtomicBool,
    value: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for Mutex<T> {}

pub struct MutexGuard<'a, T>(&'a Mutex<T>);

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self { locked: AtomicBool::new(false), value: UnsafeCell::new(value) }
    }

    /// Não pode ser usado numa IRQ, que não tem como esperar.
    pub fn lock(&self) -> MutexGuard<'_, T> {
        let _guard = IrqGuard::new();
        while self.locked.load(Ordering::Relaxed) {
            scheduler::wait_on(self.address(), None);
        }
        self.locked.store(true, Ordering::Relaxed);
        // Enquanto tiver isto, a tarefa não pode ser morta: deixaria a porta
        // fechada para sempre e o trabalho a meio.
        scheduler::protect();
        MutexGuard(self)
    }

    fn address(&self) -> usize {
        self as *const Self as *const u8 as usize
    }
}

impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        unsafe { &*self.0.value.get() }
    }
}

impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.0.value.get() }
    }
}

impl<T> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        {
            let _guard = IrqGuard::new();
            self.0.locked.store(false, Ordering::Relaxed);
            scheduler::wake(self.0.address());
        }
        scheduler::unprotect();
    }
}
