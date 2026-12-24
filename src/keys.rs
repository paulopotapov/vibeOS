//! Transforma os bytes que chegam do teclado em teclas. Uma tecla especial, como
//! uma seta, vem como uma sequência que começa por ESC.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Char(char),
    /// Ctrl com uma letra minúscula.
    Ctrl(char),
    Enter,
    Tab,
    Backspace,
    Delete,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Bytes de uma tecla que ainda não chegou toda.
#[derive(Default)]
pub struct Decoder {
    pending: [u8; 8],
    len: usize,
    last_was_return: bool,
}

/// Aparece no lugar dos bytes que não são texto UTF-8.
pub const UNREADABLE: char = char::REPLACEMENT_CHARACTER;

impl Decoder {
    /// Há uma tecla a meio? Se não chegar mais nada, era só um ESC.
    pub fn is_waiting(&self) -> bool {
        self.len > 0
    }

    /// Desiste de esperar pelo resto.
    pub fn give_up(&mut self) -> Option<Key> {
        let len = core::mem::take(&mut self.len);
        match (len, self.pending[0]) {
            (0, _) => None,
            (1, 0x1b) => Some(Key::Escape),
            (_, 0x1b) => None,
            _ => Some(Key::Char(UNREADABLE)),
        }
    }

    pub fn push(&mut self, byte: u8) -> Option<Key> {
        if self.len == self.pending.len() {
            self.len = 0;
        }
        self.pending[self.len] = byte;
        self.len += 1;
        let after_return = core::mem::replace(&mut self.last_was_return, byte == b'\r');
        let bytes = &self.pending[..self.len];
        let key = match bytes {
            [0x1b] | [0x1b, b'[' | b'O'] => return None,
            [0x1b, b'[', digits @ ..] if digits.iter().all(|byte| matches!(byte, b'0'..=b'9' | b';')) => return None,
            [0x1b, rest @ ..] => escape(rest),
            [b'\n'] if after_return => None, // Um Enter que veio como dois bytes.
            [b'\r' | b'\n'] => Some(Key::Enter),
            [b'\t'] => Some(Key::Tab),
            [8 | 127] => Some(Key::Backspace),
            [letter @ 1..=26] => Some(Key::Ctrl((letter - 1 + b'a') as char)),
            [0..=31] => None,
            _ => match core::str::from_utf8(bytes) {
                Ok(text) => text.chars().next().map(Key::Char),
                Err(error) if error.error_len().is_none() => return None,
                Err(_) => Some(Key::Char(UNREADABLE)),
            },
        };
        self.len = 0;
        key
    }
}

fn escape(rest: &[u8]) -> Option<Key> {
    Some(match rest {
        [b'[' | b'O', .., b'A'] => Key::Up,
        [b'[' | b'O', .., b'B'] => Key::Down,
        [b'[' | b'O', .., b'C'] => Key::Right,
        [b'[' | b'O', .., b'D'] => Key::Left,
        [b'[' | b'O', .., b'H'] | [b'[', b'1' | b'7', b'~'] => Key::Home,
        [b'[' | b'O', .., b'F'] | [b'[', b'4' | b'8', b'~'] => Key::End,
        [b'[', b'3', b'~'] => Key::Delete,
        [b'[', b'5', b'~'] => Key::PageUp,
        [b'[', b'6', b'~'] => Key::PageDown,
        _ => return None,
    })
}
