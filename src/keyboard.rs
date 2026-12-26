//! Do número de uma tecla à letra: português de Portugal ou americano. Trata das
//! maiúsculas, dos símbolos da tecla AltGr e dos acentos que esperam pela letra
//! seguinte.

use crate::keys::Key;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Portuguese,
    American,
}

impl Layout {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "pt" => Some(Self::Portuguese),
            "us" => Some(Self::American),
            _ => None,
        }
    }
}

pub struct Keyboard {
    pub layout: Layout,
    pub shift: bool,
    pub ctrl: bool,
    /// Alt e AltGr fazem o mesmo: num Mac, é a tecla Option que dá os símbolos.
    pub alt: bool,
    caps: bool,
    /// Acento à espera de uma letra.
    accent: Option<char>,
}

pub const TAB: u16 = 15;
const LEFT_CTRL: u16 = 29;
const RIGHT_CTRL: u16 = 97;
const LEFT_SHIFT: u16 = 42;
const RIGHT_SHIFT: u16 = 54;
const LEFT_ALT: u16 = 56;
const RIGHT_ALT: u16 = 100;
const CAPS_LOCK: u16 = 58;

/// As teclas que não mudam com a língua: a letra normal e com shift.
fn common(code: u16) -> Option<(char, char)> {
    const ROWS: [(u16, &str); 3] = [(16, "qwertyuiop"), (30, "asdfghjkl"), (44, "zxcvbnm")];
    for (first, letters) in ROWS {
        if let Some(letter) = code.checked_sub(first).and_then(|index| letters.chars().nth(index.into())) {
            return Some((letter, letter.to_ascii_uppercase()));
        }
    }
    let symbols = match code {
        57 => (' ', ' '),
        // Teclado numérico.
        55 => ('*', '*'),
        74 => ('-', '-'),
        78 => ('+', '+'),
        98 => ('/', '/'),
        71..=73 => digit(code - 71 + 7),
        75..=77 => digit(code - 75 + 4),
        79..=81 => digit(code - 79 + 1),
        82 => ('0', '0'),
        83 => ('.', '.'),
        _ => return None,
    };
    Some(symbols)
}

fn digit(value: u16) -> (char, char) {
    let digit = (b'0' + value as u8) as char;
    (digit, digit)
}

/// Normal, com shift e com AltGr. Um espaço quer dizer que não há nada.
fn portuguese(code: u16) -> Option<(char, char, char)> {
    Some(match code {
        41 => ('\\', '|', ' '),
        2 => ('1', '!', ' '),
        3 => ('2', '"', '@'),
        4 => ('3', '#', '£'),
        5 => ('4', '$', '§'),
        6 => ('5', '%', '€'),
        7 => ('6', '&', ' '),
        8 => ('7', '/', '{'),
        9 => ('8', '(', '['),
        10 => ('9', ')', ']'),
        11 => ('0', '=', '}'),
        12 => ('\'', '?', ' '),
        13 => ('«', '»', ' '),
        26 => ('+', '*', '¨'),
        27 => ('´', '`', ' '),
        39 => ('ç', 'Ç', ' '),
        40 => ('º', 'ª', ' '),
        43 => ('~', '^', ' '),
        86 => ('<', '>', '\\'),
        51 => (',', ';', ' '),
        52 => ('.', ':', ' '),
        53 => ('-', '_', ' '),
        _ => return None,
    })
}

fn american(code: u16) -> Option<(char, char, char)> {
    Some(match code {
        41 => ('`', '~', ' '),
        2 => ('1', '!', ' '),
        3 => ('2', '@', ' '),
        4 => ('3', '#', ' '),
        5 => ('4', '$', ' '),
        6 => ('5', '%', '€'),
        7 => ('6', '^', ' '),
        8 => ('7', '&', ' '),
        9 => ('8', '*', ' '),
        10 => ('9', '(', ' '),
        11 => ('0', ')', ' '),
        12 => ('-', '_', ' '),
        13 => ('=', '+', ' '),
        26 => ('[', '{', ' '),
        27 => (']', '}', ' '),
        39 => (';', ':', ' '),
        40 => ('\'', '"', ' '),
        43 | 86 => ('\\', '|', ' '),
        51 => (',', '<', ' '),
        52 => ('.', '>', ' '),
        53 => ('/', '?', ' '),
        _ => return None,
    })
}

/// Junta um acento a uma letra, se existir em conjunto.
fn combine(accent: char, letter: char) -> Option<char> {
    let (plain, with) = match accent {
        '´' => ("aeiouAEIOU", "áéíóúÁÉÍÓÚ"),
        '`' => ("aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        '^' => ("aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        '~' => ("aonAON", "ãõñÃÕÑ"),
        '¨' => ("aeiouAEIOU", "äëïöüÄËÏÖÜ"),
        _ => return None,
    };
    with.chars().nth(plain.chars().position(|other| other == letter)?)
}

impl Keyboard {
    pub const fn new(layout: Layout) -> Self {
        Self { layout, shift: false, ctrl: false, alt: false, caps: false, accent: None }
    }

    /// Uma tecla desceu ou subiu. Pode dar uma tecla, nenhuma, ou duas: um acento
    /// que afinal não se juntou à letra seguinte.
    pub fn press(&mut self, code: u16, down: bool) -> [Option<Key>; 2] {
        match code {
            LEFT_SHIFT | RIGHT_SHIFT => self.shift = down,
            LEFT_CTRL | RIGHT_CTRL => self.ctrl = down,
            LEFT_ALT | RIGHT_ALT => self.alt = down,
            CAPS_LOCK if down => self.caps = !self.caps,
            _ => {}
        }
        if !down {
            return [None, None];
        }
        let special = match code {
            1 => Key::Escape,
            // Com o Ctrl apaga uma palavra, que é o que o Ctrl+W já faz nas linhas de comandos.
            14 if self.ctrl => Key::Ctrl('w'),
            14 => Key::Backspace,
            TAB => Key::Tab,
            28 | 96 => Key::Enter,
            102 => Key::Home,
            103 => Key::Up,
            104 => Key::PageUp,
            105 => Key::Left,
            106 => Key::Right,
            107 => Key::End,
            108 => Key::Down,
            109 => Key::PageDown,
            111 => Key::Delete,
            _ => return self.letter(code),
        };
        self.accent = None;
        [Some(special), None]
    }

    fn letter(&mut self, code: u16) -> [Option<Key>; 2] {
        let symbols = match self.layout {
            Layout::Portuguese => portuguese(code),
            Layout::American => american(code),
        };
        let Some((normal, shifted, extra)) = symbols.or_else(|| common(code).map(|(a, b)| (a, b, ' '))) else {
            return [None, None];
        };
        if self.ctrl {
            let letter = normal.is_ascii_lowercase().then_some(Key::Ctrl(normal));
            return [letter, None];
        }
        // Caps Lock só mexe nas letras, não nos símbolos.
        let upper = self.shift != (self.caps && normal.is_alphabetic());
        let letter = match (self.alt && extra != ' ', upper) {
            (true, _) => extra,
            (false, true) => shifted,
            (false, false) => normal,
        };
        if let Some(accent) = self.accent.take() {
            if let Some(both) = combine(accent, letter) {
                return [Some(Key::Char(both)), None];
            }
            // Acento e espaço, ou duas vezes o mesmo, dão o acento sozinho.
            let alone = Some(Key::Char(accent));
            return if letter == ' ' || letter == accent { [alone, None] } else { [alone, Some(Key::Char(letter))] };
        }
        if self.layout == Layout::Portuguese && "´`~^¨".contains(letter) {
            self.accent = Some(letter);
            return [None, None];
        }
        [Some(Key::Char(letter)), None]
    }
}
