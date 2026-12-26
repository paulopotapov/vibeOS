//! Texto de tamanho fixo, para guardar palavras sem pedir memória ao kernel.

use core::fmt::{self, Write};

/// O que não cabe é cortado, sempre entre dois caracteres.
#[derive(Clone, Copy)]
pub struct Text<const N: usize> {
    bytes: [u8; N],
    len: usize,
    cut: bool,
}

impl<const N: usize> Text<N> {
    pub const EMPTY: Self = Self { bytes: [0; N], len: 0, cut: false };

    pub fn new(content: fmt::Arguments<'_>) -> Self {
        let mut text = Self::EMPTY;
        let _ = text.write_fmt(content);
        text
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("?")
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Para pôr a seguir ao texto: "..." se alguma parte ficou de fora.
    pub fn ellipsis(&self) -> &'static str {
        if self.cut { "..." } else { "" }
    }
}

impl<const N: usize> Write for Text<N> {
    fn write_str(&mut self, content: &str) -> fmt::Result {
        for character in content.chars() {
            let size = character.len_utf8();
            if self.cut || self.len + size > N {
                self.cut = true;
                break;
            }
            character.encode_utf8(&mut self.bytes[self.len..self.len + size]);
            self.len += size;
        }
        Ok(())
    }
}
