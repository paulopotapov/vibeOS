//! O que se copiou, à espera de ser colado noutro sítio.

use alloc::string::String;

use crate::sync::{Mutex, MutexGuard};

static CLIPBOARD: Mutex<String> = Mutex::new(String::new());

pub fn get() -> String {
    CLIPBOARD.lock().clone()
}

/// Para quem lê e escreve de uma vez.
pub fn open() -> MutexGuard<'static, String> {
    CLIPBOARD.lock()
}
