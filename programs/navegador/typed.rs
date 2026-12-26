//! As teclas que chegam do sistema, e as linhas que se escrevem com elas.

use alloc::string::String;

use crate::keys::Key;
use crate::system::{abi, Window};

const ACCENT: u32 = 0x7c6cff;

pub fn key_of(code: u32) -> Option<Key> {
    Some(match code {
        abi::KEY_ENTER => Key::Enter,
        abi::KEY_TAB => Key::Tab,
        abi::KEY_BACKSPACE => Key::Backspace,
        abi::KEY_DELETE => Key::Delete,
        abi::KEY_ESCAPE => Key::Escape,
        abi::KEY_UP => Key::Up,
        abi::KEY_DOWN => Key::Down,
        abi::KEY_LEFT => Key::Left,
        abi::KEY_RIGHT => Key::Right,
        abi::KEY_HOME => Key::Home,
        abi::KEY_END => Key::End,
        abi::KEY_PAGE_UP => Key::PageUp,
        abi::KEY_PAGE_DOWN => Key::PageDown,
        code if code >= abi::KEY_CTRL => Key::Ctrl(char::from_u32(code - abi::KEY_CTRL)?),
        code => Key::Char(char::from_u32(code)?),
    })
}

/// Uma linha de texto que se pode estar a escrever: mostra a parte onde está o cursor,
/// que se conta a partir do fim.
pub fn draw_line(window: &Window, (x, y): (i32, i32), room: usize, size: i32, color: u32, text: &str, after_cursor: Option<usize>) {
    let count = text.chars().count();
    let cursor = after_cursor.map(|after| count - after);
    let skip = cursor.map_or(0, |cursor| cursor.saturating_sub(room.saturating_sub(1)));
    window.text(x, y, size, color, &text.chars().skip(skip).take(room).collect::<String>());
    if let Some(cursor) = cursor {
        window.fill(x + (cursor - skip) as i32 * (size / 2), y, 2, size, ACCENT);
    }
}
