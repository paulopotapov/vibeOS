//! Expressões regulares. O padrão passa a instruções, e a procura experimenta um caminho de
//! cada vez: quando não dá, volta atrás até à última escolha.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::text::Text;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flags {
    pub is_global: bool,
    pub ignores_case: bool,
    pub is_multiline: bool,
    pub dot_all: bool,
    pub is_unicode: bool,
    pub is_sticky: bool,
    pub has_indices: bool,
}

pub struct Regex {
    pub source: Text,
    pub flags: Flags,
    pub flag_text: String,
    ops: Vec<Op>,
    pub groups: usize,
    pub names: Vec<(Text, usize)>,
    /// A letra por que tem de começar, se só houver uma.
    first: Option<u16>,
    loops: usize,
}

/// Uma letra das que servem.
#[derive(Clone, Debug, PartialEq)]
enum One {
    Letter(u32),
    /// Qualquer uma menos as mudanças de linha.
    Dot,
    Any,
    Set(Box<Set>),
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Set {
    ranges: Vec<(u32, u32)>,
    kinds: Vec<(Category, bool)>,
    is_negated: bool,
    /// As respostas para as letras mais usadas, já feitas.
    quick: u128,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Category {
    Letter,
    Upper,
    Lower,
    Number,
    Digit,
    Space,
    Mark,
    Punctuation,
    Symbol,
    Emoji,
    Latin,
    Greek,
    Cyrillic,
    Han,
    Kana,
    Arabic,
    Hebrew,
    Any,
    Word,
}

#[derive(Clone)]
enum Node {
    One(One),
    Start,
    End,
    Boundary(bool),
    Group(Box<Node>, usize),
    Back(usize),
    NamedBack(Text),
    Sequence(Vec<Node>),
    Either(Vec<Node>),
    Repeat { node: Box<Node>, least: u32, most: u32, is_greedy: bool, groups: (usize, usize) },
    Look { node: Box<Node>, is_behind: bool, is_negated: bool },
}

enum Op {
    One(One, bool),
    /// Muitas seguidas de uma vez.
    Run { one: One, least: u32, most: u32, is_greedy: bool },
    Start,
    End,
    Boundary(bool),
    Save(usize),
    Forget(usize, usize),
    Back(usize, bool),
    Jump(usize),
    /// Tenta o primeiro e depois o segundo.
    Split(usize, usize),
    /// Aponta onde esta volta começou, e vê se ela andou alguma coisa.
    Mark(usize),
    Moved(usize),
    Look { end: usize, is_negated: bool },
    Done,
}

const FOREVER: u32 = u32::MAX;
/// Quantos passos se dão até desistir: há padrões que nunca mais acabam.
const PATIENCE: u32 = 30_000_000;

struct Reader<'a> {
    text: &'a [u16],
    at: usize,
    flags: Flags,
    groups: usize,
    names: Vec<(Text, usize)>,
    /// Onde se abriu cada grupo.
    opened: Vec<usize>,
    /// Quantos grupos há ao todo, para se saber se `\3` é um deles.
    all_groups: usize,
    has_names: bool,
    depth: usize,
}

type Done<T> = Result<T, &'static str>;

impl Regex {
    pub fn new(source: &Text, flags: &Text) -> Result<Self, String> {
        let flag_text = flags.show();
        let mut modes = Flags::default();
        for flag in flag_text.chars() {
            let mode = match flag {
                'g' => &mut modes.is_global,
                'i' => &mut modes.ignores_case,
                'm' => &mut modes.is_multiline,
                's' => &mut modes.dot_all,
                'u' | 'v' => &mut modes.is_unicode,
                'y' => &mut modes.is_sticky,
                'd' => &mut modes.has_indices,
                _ => return Err(format!("Invalid flags supplied to RegExp constructor '{flag_text}'")),
            };
            if core::mem::replace(mode, true) {
                return Err(format!("Invalid flags supplied to RegExp constructor '{flag_text}'"));
            }
        }
        let units = source.units();
        let (all_groups, has_names) = count_groups(&units);
        let mut reader = Reader { text: &units, at: 0, flags: modes, groups: 1, names: Vec::new(), opened: Vec::new(), all_groups, has_names, depth: 0 };
        let complain = |reason: &str| format!("Invalid regular expression: /{}/{flag_text}: {reason}", source.show());
        let node = reader.either().and_then(|node| if reader.at < units.len() { Err("Unmatched ')'") } else { Ok(node) }).map_err(complain)?;
        let mut writer = Writer { ops: Vec::new(), names: &reader.names, loops: 0, flags: modes };
        writer.ops.push(Op::Save(0));
        writer.node(&node, false).map_err(complain)?;
        writer.ops.extend([Op::Save(1), Op::Done]);
        let first = match writer.ops.get(1) {
            Some(Op::One(One::Letter(letter), _)) if !modes.ignores_case && *letter < 0x1_0000 => Some(*letter as u16),
            _ => None,
        };
        let (mut ops, loops) = (writer.ops, writer.loops);
        ops.shrink_to_fit();
        Ok(Self { source: source.clone(), flags: modes, flag_text, ops, groups: reader.groups, names: reader.names, first, loops })
    }

    /// Procura a partir de `from`. Cada par diz onde começa e acaba um grupo.
    pub fn exec(&self, text: &[u16], from: usize) -> Result<Option<Vec<Option<(usize, usize)>>>, &'static str> {
        let mut search = Search { regex: self, text, places: Vec::new(), marks: Vec::new(), trail: Vec::new(), left: PATIENCE };
        let mut at = from;
        loop {
            if let (Some(first), false) = (self.first, self.flags.is_sticky) {
                let Some(next) = text.get(at..).and_then(|rest| rest.iter().position(|unit| *unit == first)) else { return Ok(None) };
                at += next;
            }
            search.places.clear();
            search.places.resize(self.groups * 2, usize::MAX);
            search.marks.clear();
            search.marks.resize(self.loops, usize::MAX);
            search.trail.clear();
            if search.run(0, at)? {
                let pairs = search.places.chunks(2).map(|pair| (pair[0] != usize::MAX && pair[1] != usize::MAX).then_some((pair[0], pair[1])));
                return Ok(Some(pairs.collect()));
            }
            if self.flags.is_sticky || at >= text.len() {
                return Ok(None);
            }
            at += if self.flags.is_unicode { letter_at(text, at).map_or(1, |(_, size)| size) } else { 1 };
        }
    }
}

/// Quantos grupos o padrão tem, e se algum tem nome.
fn count_groups(text: &[u16]) -> (usize, bool) {
    let (mut count, mut has_names, mut in_set, mut at) = (1, false, false, 0);
    while at < text.len() {
        match text[at] as u8 as char {
            _ if text[at] > 127 => {}
            '\\' => at += 1,
            '[' => in_set = true,
            ']' => in_set = false,
            '(' if !in_set => {
                let is_plain = text.get(at + 1) != Some(&63);
                let is_named = !is_plain && text.get(at + 2) == Some(&60) && !matches!(text.get(at + 3), Some(33 | 61));
                count += usize::from(is_plain || is_named);
                has_names |= is_named;
            }
            _ => {}
        }
        at += 1;
    }
    (count, has_names)
}

fn letter_at(text: &[u16], at: usize) -> Option<(u32, usize)> {
    let first = u32::from(*text.get(at)?);
    if let (0xd800..0xdc00, Some(second @ 0xdc00..0xe000)) = (first, text.get(at + 1).map(|unit| u32::from(*unit))) {
        return Some((0x1_0000 + ((first - 0xd800) << 10 | (second - 0xdc00)), 2));
    }
    Some((first, 1))
}

fn letter_before(text: &[u16], at: usize) -> Option<(u32, usize)> {
    let last = u32::from(*text.get(at.checked_sub(1)?)?);
    if let (0xdc00..0xe000, Some(0xd800..0xdc00)) = (last, at.checked_sub(2).map(|before| u32::from(text[before]))) {
        return letter_at(text, at - 2);
    }
    Some((last, 1))
}

impl Reader<'_> {
    fn peek(&self) -> Option<char> {
        let (letter, _) = letter_at(self.text, self.at)?;
        Some(char::from_u32(letter).unwrap_or('\u{fffd}'))
    }

    /// A letra seguinte. Sem o modo `u`, as que ocupam dois bocados contam como duas.
    fn next(&mut self) -> Option<u32> {
        let (letter, size) = if self.flags.is_unicode { letter_at(self.text, self.at)? } else { (u32::from(*self.text.get(self.at)?), 1) };
        self.at += size;
        Some(letter)
    }

    fn eat(&mut self, wanted: &str) -> bool {
        let found = wanted.encode_utf16().enumerate().all(|(index, unit)| self.text.get(self.at + index) == Some(&unit));
        if found {
            self.at += wanted.len();
        }
        found
    }

    fn either(&mut self) -> Done<Node> {
        self.depth += 1;
        if self.depth > 200 {
            return Err("Regular expression too large");
        }
        let mut all = Vec::from([self.sequence()?]);
        while self.eat("|") {
            all.push(self.sequence()?);
        }
        self.depth -= 1;
        Ok(if all.len() == 1 { all.remove(0) } else { Node::Either(all) })
    }

    fn sequence(&mut self) -> Done<Node> {
        let mut all = Vec::new();
        while !matches!(self.peek(), None | Some('|' | ')')) {
            let before = self.groups;
            let node = self.atom()?;
            all.push(self.quantity(node, before)?);
        }
        Ok(if all.len() == 1 { all.remove(0) } else { Node::Sequence(all) })
    }

    fn quantity(&mut self, node: Node, before: usize) -> Done<Node> {
        let start = self.at;
        let (least, most) = match self.peek() {
            Some('*') => (0, FOREVER),
            Some('+') => (1, FOREVER),
            Some('?') => (0, 1),
            Some('{') => {
                self.at += 1;
                match self.bounds() {
                    Some(bounds) => bounds,
                    None if self.flags.is_unicode => return Err("Incomplete quantifier"),
                    None => {
                        self.at = start;
                        return Ok(node);
                    }
                }
            }
            _ => return Ok(node),
        };
        if self.at == start {
            self.at += 1;
        }
        if least > most {
            return Err("numbers out of order in {} quantifier");
        }
        if matches!(node, Node::Start | Node::End | Node::Boundary(_)) {
            return Err("Nothing to repeat");
        }
        let is_greedy = !self.eat("?");
        Ok(Node::Repeat { node: Box::new(node), least, most, is_greedy, groups: (before, self.groups) })
    }

    fn number(&mut self) -> Option<u32> {
        let start = self.at;
        let mut value = 0u32;
        while let Some(digit) = self.peek().and_then(|letter| letter.to_digit(10)) {
            value = value.saturating_mul(10).saturating_add(digit);
            self.at += 1;
        }
        (self.at > start).then_some(value)
    }

    /// `2}`, `2,}` ou `2,5}`
    fn bounds(&mut self) -> Option<(u32, u32)> {
        let least = self.number()?;
        let most = if self.eat(",") { if self.peek() == Some('}') { FOREVER } else { self.number()? } } else { least };
        self.eat("}").then_some((least, most))
    }

    fn atom(&mut self) -> Done<Node> {
        let start = self.at;
        let letter = self.next().ok_or("Unexpected end")?;
        Ok(match char::from_u32(letter).unwrap_or('\u{fffd}') {
            '^' => Node::Start,
            '$' => Node::End,
            '.' => Node::One(if self.flags.dot_all { One::Any } else { One::Dot }),
            '(' => self.group()?,
            '[' => Node::One(One::Set(Box::new(self.set()?))),
            '\\' => self.escape()?,
            '*' | '+' | '?' => return Err("Nothing to repeat"),
            '{' if self.flags.is_unicode => return Err("Nothing to repeat"),
            '{' => {
                let is_bounds = self.bounds().is_some();
                self.at = start + 1;
                if is_bounds {
                    return Err("Nothing to repeat");
                }
                Node::One(One::Letter(letter))
            }
            ']' | '}' if self.flags.is_unicode => return Err("Lone quantifier brackets"),
            _ => Node::One(One::Letter(letter)),
        })
    }

    fn group(&mut self) -> Done<Node> {
        let look = [("?=", false, false), ("?!", false, true), ("?<=", true, false), ("?<!", true, true)];
        for (start, is_behind, is_negated) in look {
            if self.eat(start) {
                let node = Box::new(self.either()?);
                return if self.eat(")") { Ok(Node::Look { node, is_behind, is_negated }) } else { Err("Unterminated group") };
            }
        }
        if self.eat("?:") {
            let node = self.either()?;
            return if self.eat(")") { Ok(node) } else { Err("Unterminated group") };
        }
        let index = self.groups;
        self.groups += 1;
        self.opened.push(self.at);
        if self.eat("?") {
            if !self.eat("<") {
                return Err("Invalid group");
            }
            let name = self.group_name()?;
            // O mesmo nome pode servir em alternativas diferentes: só uma delas apanha.
            if self.names.iter().any(|(other, index)| *other == name && !self.text[self.opened[index - 1]..self.at].contains(&u16::from(b'|'))) {
                return Err("Duplicate capture group name");
            }
            self.names.push((name, index));
        }
        let node = self.either()?;
        if self.eat(")") { Ok(Node::Group(Box::new(node), index)) } else { Err("Unterminated group") }
    }

    /// Até ao `>`.
    fn group_name(&mut self) -> Done<Text> {
        let start = self.at;
        while *self.text.get(self.at).ok_or("Invalid capture group name")? != 62 {
            self.at += 1;
        }
        self.at += 1;
        if self.at - 1 == start { Err("Invalid capture group name") } else { Ok(Text::from_units(&self.text[start..self.at - 1])) }
    }

    fn escape(&mut self) -> Done<Node> {
        match self.peek().ok_or("\\ at end of pattern")? {
            'b' => {
                self.at += 1;
                Ok(Node::Boundary(true))
            }
            'B' => {
                self.at += 1;
                Ok(Node::Boundary(false))
            }
            'k' if self.has_names || self.flags.is_unicode => {
                self.at += 1;
                if self.eat("<") { Ok(Node::NamedBack(self.group_name()?)) } else { Err("Invalid named reference") }
            }
            '1'..='9' => {
                let start = self.at;
                let number = self.number().unwrap_or(0) as usize;
                if number < self.all_groups {
                    return Ok(Node::Back(number));
                }
                if self.flags.is_unicode {
                    return Err("Invalid escape");
                }
                self.at = start;
                self.letter_escape().map(|letter| Node::One(One::Letter(letter)))
            }
            _ => match self.class_escape()? {
                Some(set) => Ok(Node::One(One::Set(Box::new(set)))),
                None => Ok(Node::One(One::Letter(self.letter_escape()?))),
            },
        }
    }

    /// `\d`, `\w`, `\s`, `\p{...}` e os contrários.
    fn class_escape(&mut self) -> Done<Option<Set>> {
        let Some(letter) = self.peek() else { return Ok(None) };
        let ranges: &[(u32, u32)] = match letter.to_ascii_lowercase() {
            'd' => &[(48, 57)],
            'w' => &[(48, 57), (65, 90), (95, 95), (97, 122)],
            's' => &[(9, 13), (32, 32), (160, 160), (0x1680, 0x1680), (0x2000, 0x200a), (0x2028, 0x2029), (0x202f, 0x202f), (0x205f, 0x205f), (0x3000, 0x3000), (0xfeff, 0xfeff)],
            'p' if self.flags.is_unicode => {
                self.at += 1;
                if !self.eat("{") {
                    return Err("Invalid property name");
                }
                let start = self.at;
                while *self.text.get(self.at).ok_or("Invalid property name")? != 125 {
                    self.at += 1;
                }
                let name = String::from_utf16_lossy(&self.text[start..self.at]);
                self.at += 1;
                let kind = category(&name).ok_or("Invalid property name")?;
                return Ok(Some(Set { kinds: Vec::from([(kind, letter == 'P')]), ..Set::default() }.ready(self.flags.ignores_case)));
            }
            _ => return Ok(None),
        };
        self.at += 1;
        Ok(Some(Set { ranges: ranges.to_vec(), is_negated: letter.is_ascii_uppercase(), ..Set::default() }.ready(false)))
    }

    fn hex(&mut self, count: usize) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + count)?;
        let value = digits.iter().try_fold(0, |value, unit| Some(value * 16 + char::from_u32((*unit).into())?.to_digit(16)?))?;
        self.at += count;
        Some(value)
    }

    /// Uma letra escrita com uma barra atrás.
    fn letter_escape(&mut self) -> Done<u32> {
        let letter = self.next().ok_or("\\ at end of pattern")?;
        let start = self.at;
        Ok(match char::from_u32(letter).unwrap_or('\u{fffd}') {
            't' => 9,
            'n' => 10,
            'v' => 11,
            'f' => 12,
            'r' => 13,
            'c' => match self.peek().filter(char::is_ascii_alphabetic) {
                Some(control) => {
                    self.at += 1;
                    u32::from(control) % 32
                }
                None => {
                    self.at -= 1;
                    92
                }
            },
            'x' => self.hex(2).unwrap_or(letter),
            'u' => {
                if self.flags.is_unicode && self.eat("{") {
                    let mut value = 0u32;
                    while !self.eat("}") {
                        value = value.saturating_mul(16).saturating_add(self.hex(1).ok_or("Invalid Unicode escape")?);
                    }
                    return if value > 0x10_ffff { Err("Invalid Unicode escape") } else { Ok(value) };
                }
                let Some(high) = self.hex(4) else {
                    self.at = start;
                    return if self.flags.is_unicode { Err("Invalid Unicode escape") } else { Ok(letter) };
                };
                let after = self.at;
                if self.flags.is_unicode && (0xd800..0xdc00).contains(&high) && self.eat("\\u") {
                    if let Some(low @ 0xdc00..0xe000) = self.hex(4) {
                        return Ok(0x1_0000 + ((high - 0xd800) << 10 | (low - 0xdc00)));
                    }
                    self.at = after;
                }
                high
            }
            '0'..='7' if !self.flags.is_unicode => {
                let mut value = letter - 48;
                while let Some(digit) = self.peek().and_then(|letter| letter.to_digit(8)).filter(|digit| value * 8 + digit < 256) {
                    value = value * 8 + digit;
                    self.at += 1;
                }
                value
            }
            '0' => 0,
            other if self.flags.is_unicode && !"^$\\.*+?()[]{}|/-".contains(other) => return Err("Invalid escape"),
            _ => letter,
        })
    }

    /// Dentro dos parênteses retos.
    fn set(&mut self) -> Done<Set> {
        let mut set = Set { is_negated: self.eat("^"), ..Set::default() };
        loop {
            if self.eat("]") {
                return Ok(set.ready(self.flags.ignores_case));
            }
            let Some(low) = self.set_item(&mut set)? else { continue };
            let start = self.at;
            if self.eat("-") {
                if self.peek() != Some(']') {
                    if let Some(high) = self.set_item(&mut set)? {
                        if low > high {
                            return Err("Range out of order in character class");
                        }
                        set.ranges.push((low, high));
                    } else {
                        // `[a-\d]`: o traço é só um traço.
                        set.ranges.extend([(low, low), (45, 45)]);
                    }
                    continue;
                }
                self.at = start;
            }
            set.ranges.push((low, low));
        }
    }

    /// Uma letra, ou `None` se era uma classe inteira, que já ficou no conjunto.
    fn set_item(&mut self, set: &mut Set) -> Done<Option<u32>> {
        let letter = self.next().ok_or("Unterminated character class")?;
        if letter != 92 {
            return Ok(Some(letter));
        }
        if self.eat("b") {
            return Ok(Some(8));
        }
        if self.eat("-") {
            return Ok(Some(45));
        }
        let Some(class) = self.class_escape()? else { return self.letter_escape().map(Some) };
        set.kinds.extend(class.kinds.iter().copied());
        if class.is_negated {
            // Tudo o que fica entre uns e outros.
            let mut from = 0;
            for (low, high) in class.ranges {
                if low > from {
                    set.ranges.push((from, low - 1));
                }
                from = high + 1;
            }
            set.ranges.push((from, 0x10_ffff));
        } else {
            set.ranges.extend(class.ranges);
        }
        Ok(None)
    }
}

fn category(name: &str) -> Option<Category> {
    let value = name.split_once('=').map_or(name, |(_, value)| value);
    Some(match value {
        "L" | "Letter" | "Alphabetic" | "Alpha" | "ID_Start" | "IDS" | "XID_Start" => Category::Letter,
        "Lu" | "Uppercase_Letter" | "Uppercase" | "Upper" | "Lt" => Category::Upper,
        "Ll" | "Lowercase_Letter" | "Lowercase" | "Lower" => Category::Lower,
        "N" | "Number" | "Nl" | "No" => Category::Number,
        "Nd" | "Decimal_Number" | "digit" => Category::Digit,
        "White_Space" | "space" | "Z" | "Zs" | "Separator" | "Space_Separator" => Category::Space,
        "M" | "Mark" | "Mn" | "Mc" | "Nonspacing_Mark" | "Diacritic" => Category::Mark,
        "P" | "Punctuation" | "punct" | "Pd" | "Ps" | "Pe" | "Po" | "Pc" => Category::Punctuation,
        "S" | "Symbol" | "Sm" | "Sc" | "Sk" | "So" => Category::Symbol,
        "Emoji" | "Emoji_Presentation" | "Extended_Pictographic" | "RGI_Emoji" => Category::Emoji,
        "Latin" | "Latn" => Category::Latin,
        "Greek" | "Grek" => Category::Greek,
        "Cyrillic" | "Cyrl" => Category::Cyrillic,
        "Han" | "Hani" => Category::Han,
        "Hiragana" | "Katakana" => Category::Kana,
        "Arabic" | "Arab" => Category::Arabic,
        "Hebrew" | "Hebr" => Category::Hebrew,
        "Any" => Category::Any,
        "ID_Continue" | "IDC" | "XID_Continue" => Category::Word,
        _ => return None,
    })
}

impl Category {
    fn has(self, code: u32) -> bool {
        let Some(letter) = char::from_u32(code) else { return self == Category::Any };
        let within = |ranges: &[(u32, u32)]| ranges.iter().any(|(low, high)| (*low..=*high).contains(&code));
        match self {
            Category::Letter => letter.is_alphabetic(),
            Category::Upper => letter.is_uppercase(),
            Category::Lower => letter.is_lowercase(),
            Category::Number => letter.is_numeric(),
            Category::Digit => letter.is_numeric() && (code < 128 || !within(&[(0xb2, 0xbe), (0x2070, 0x218f), (0x2460, 0x24ff)])),
            Category::Space => letter.is_whitespace(),
            Category::Mark => within(&[(0x300, 0x36f), (0x483, 0x489), (0x591, 0x5c7), (0x610, 0x61a), (0x64b, 0x65f), (0x1ab0, 0x1aff), (0x1dc0, 0x1dff), (0x20d0, 0x20ff), (0xfe00, 0xfe0f), (0xfe20, 0xfe2f)]),
            Category::Punctuation => within(&[(0x21, 0x23), (0x25, 0x2a), (0x2c, 0x2f), (0x3a, 0x3b), (0x3f, 0x40), (0x5b, 0x5d), (0x5f, 0x5f), (0x7b, 0x7b), (0x7d, 0x7d), (0xa1, 0xa1), (0xa7, 0xa7), (0xab, 0xab), (0xb6, 0xb7), (0xbb, 0xbb), (0xbf, 0xbf), (0x2010, 0x2027), (0x2030, 0x205e), (0x3001, 0x3003), (0x3008, 0x3011)]),
            Category::Symbol => within(&[(0x24, 0x24), (0x2b, 0x2b), (0x3c, 0x3e), (0x5e, 0x5e), (0x60, 0x60), (0x7c, 0x7c), (0x7e, 0x7e), (0xa2, 0xa6), (0xa8, 0xa9), (0xac, 0xac), (0xae, 0xb1), (0xb4, 0xb4), (0xd7, 0xd7), (0xf7, 0xf7), (0x20a0, 0x20c0), (0x2100, 0x214f), (0x2190, 0x23ff), (0x2500, 0x27bf), (0x1f300, 0x1faff)]),
            Category::Emoji => within(&[(0x203c, 0x203c), (0x2049, 0x2049), (0x2122, 0x2122), (0x2139, 0x2139), (0x2194, 0x21aa), (0x231a, 0x23ff), (0x25aa, 0x25fe), (0x2600, 0x27bf), (0x2934, 0x2935), (0x2b05, 0x2b55), (0x1f000, 0x1faff)]),
            Category::Latin => letter.is_alphabetic() && within(&[(0x41, 0x24f), (0x1e00, 0x1eff), (0xff21, 0xff5a)]),
            Category::Greek => within(&[(0x370, 0x3ff), (0x1f00, 0x1fff)]),
            Category::Cyrillic => within(&[(0x400, 0x52f), (0x1c80, 0x1c8f), (0x2de0, 0x2dff), (0xa640, 0xa69f)]),
            Category::Han => within(&[(0x2e80, 0x2fd5), (0x3005, 0x3007), (0x3021, 0x3029), (0x3400, 0x4dbf), (0x4e00, 0x9fff), (0xf900, 0xfaff), (0x2_0000, 0x3_ffff)]),
            Category::Kana => within(&[(0x3041, 0x30ff), (0x31f0, 0x31ff), (0xff66, 0xff9d)]),
            Category::Arabic => within(&[(0x600, 0x6ff), (0x750, 0x77f), (0x8a0, 0x8ff), (0xfb50, 0xfdff), (0xfe70, 0xfeff)]),
            Category::Hebrew => within(&[(0x591, 0x5f4), (0xfb1d, 0xfb4f)]),
            Category::Any => true,
            Category::Word => letter.is_alphanumeric() || code == 95 || Category::Mark.has(code),
        }
    }
}

/// A mesma letra em maiúscula, para comparar sem olhar ao tamanho.
fn fold(code: u32) -> u32 {
    if code < 128 {
        return if (97..123).contains(&code) { code - 32 } else { code };
    }
    let Some(letter) = char::from_u32(code) else { return code };
    let mut upper = letter.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(one), None) if u32::from(one) >= 128 => one.into(),
        _ => code,
    }
}

impl Set {
    fn ready(mut self, ignores_case: bool) -> Self {
        if ignores_case {
            let mut more = Vec::new();
            for (low, high) in &self.ranges {
                // Um intervalo enorme já tem as duas formas de quase tudo.
                for code in *low..=(*high).min(low + 2000) {
                    if let Some(letter) = char::from_u32(code) {
                        more.extend(letter.to_lowercase().chain(letter.to_uppercase()).map(u32::from).filter(|other| *other != code).map(|other| (other, other)));
                    }
                }
            }
            self.ranges.extend(more);
        }
        // Juntos os que se tocam: sem distinguir maiúsculas ficavam milhares, e procura-se um a um.
        self.ranges.sort_unstable();
        self.ranges.dedup_by(|next, last| {
            let touches = next.0 <= last.1.saturating_add(1);
            if touches {
                last.1 = last.1.max(next.1);
            }
            touches
        });
        self.ranges.shrink_to_fit();
        self.quick = (0..128).filter(|code| self.search(*code)).fold(0, |quick, code| quick | 1 << code);
        self
    }

    fn search(&self, code: u32) -> bool {
        let found = self.ranges.iter().any(|(low, high)| (*low..=*high).contains(&code)) || self.kinds.iter().any(|(kind, is_negated)| kind.has(code) != *is_negated);
        found != self.is_negated
    }

    fn has(&self, code: u32) -> bool {
        if code < 128 { self.quick >> code & 1 == 1 } else { self.search(code) }
    }
}

impl One {
    fn has(&self, code: u32, ignores_case: bool) -> bool {
        match self {
            One::Letter(letter) => *letter == code || ignores_case && fold(*letter) == fold(code),
            One::Dot => !matches!(code, 10 | 13 | 0x2028 | 0x2029),
            One::Any => true,
            One::Set(set) => set.has(code),
        }
    }
}

struct Writer<'a> {
    ops: Vec<Op>,
    names: &'a [(Text, usize)],
    loops: usize,
    flags: Flags,
}

/// Mais instruções do que isto é um padrão feito para rebentar com alguém.
const LARGEST: usize = 100_000;

impl Writer<'_> {
    /// Com `is_back` anda-se da direita para a esquerda, para olhar para trás.
    fn node(&mut self, node: &Node, is_back: bool) -> Done<()> {
        if self.ops.len() > LARGEST {
            return Err("Regular expression too large");
        }
        match node {
            Node::One(one) => self.ops.push(Op::One(one.clone(), is_back)),
            Node::Start => self.ops.push(Op::Start),
            Node::End => self.ops.push(Op::End),
            Node::Boundary(is_there) => self.ops.push(Op::Boundary(*is_there)),
            Node::Group(inside, index) => {
                let (first, last) = if is_back { (index * 2 + 1, index * 2) } else { (index * 2, index * 2 + 1) };
                self.ops.push(Op::Save(first));
                self.node(inside, is_back)?;
                self.ops.push(Op::Save(last));
            }
            Node::Back(index) => self.ops.push(Op::Back(*index, is_back)),
            Node::NamedBack(name) => {
                let (_, index) = self.names.iter().find(|(other, _)| other == name).ok_or("Invalid named capture referenced")?;
                self.ops.push(Op::Back(*index, is_back));
            }
            Node::Sequence(all) if is_back => all.iter().rev().try_for_each(|node| self.node(node, true))?,
            Node::Sequence(all) => all.iter().try_for_each(|node| self.node(node, false))?,
            Node::Either(all) => {
                let mut ends = Vec::new();
                for (index, node) in all.iter().enumerate() {
                    let split = self.ops.len();
                    let is_last = index + 1 == all.len();
                    if !is_last {
                        self.ops.push(Op::Split(split + 1, 0));
                    }
                    self.node(node, is_back)?;
                    if !is_last {
                        ends.push(self.ops.len());
                        self.ops.push(Op::Jump(0));
                        self.ops[split] = Op::Split(split + 1, self.ops.len());
                    }
                }
                for end in ends {
                    self.ops[end] = Op::Jump(self.ops.len());
                }
            }
            Node::Repeat { node, least, most, is_greedy, groups } => self.repeat(node, *least, *most, *is_greedy, *groups, is_back)?,
            Node::Look { node, is_behind, is_negated } => {
                let look = self.ops.len();
                self.ops.push(Op::Done);
                self.node(node, *is_behind)?;
                self.ops.push(Op::Done);
                self.ops[look] = Op::Look { end: self.ops.len(), is_negated: *is_negated };
            }
        }
        Ok(())
    }

    fn repeat(&mut self, node: &Node, least: u32, most: u32, is_greedy: bool, groups: (usize, usize), is_back: bool) -> Done<()> {
        if let (Node::One(one), false, false) = (node, is_back, self.flags.is_unicode) {
            self.ops.push(Op::Run { one: one.clone(), least, most, is_greedy });
            return Ok(());
        }
        let turn = |writer: &mut Self| {
            if groups.1 > groups.0 {
                writer.ops.push(Op::Forget(groups.0, groups.1));
            }
            writer.node(node, is_back)
        };
        for _ in 0..least {
            turn(self)?;
        }
        let split = |here: usize, out: usize| if is_greedy { Op::Split(here + 1, out) } else { Op::Split(out, here + 1) };
        if most == FOREVER {
            let mark = self.loops;
            self.loops += 1;
            let start = self.ops.len();
            self.ops.push(Op::Done);
            self.ops.push(Op::Mark(mark));
            turn(self)?;
            self.ops.push(Op::Moved(mark));
            self.ops.push(Op::Jump(start));
            self.ops[start] = split(start, self.ops.len());
            return Ok(());
        }
        let mut splits = Vec::new();
        for _ in least..most {
            splits.push(self.ops.len());
            self.ops.push(Op::Done);
            turn(self)?;
        }
        for at in splits {
            self.ops[at] = split(at, self.ops.len());
        }
        Ok(())
    }
}

/// O que se desfaz ao voltar atrás.
enum Undo {
    Try(usize, usize),
    /// Muitas letras seguidas: experimenta com menos uma, até ao mínimo.
    Shrink { op: usize, least: usize, at: usize },
    /// Ou com mais uma, até ao máximo.
    Grow { op: usize, at: usize, most: usize },
    Place(usize, usize),
    Mark(usize, usize),
}

struct Search<'a> {
    regex: &'a Regex,
    text: &'a [u16],
    places: Vec<usize>,
    marks: Vec<usize>,
    trail: Vec<Undo>,
    left: u32,
}

impl Search<'_> {
    fn step(&self, at: usize, is_back: bool) -> Option<(u32, usize)> {
        let is_unicode = self.regex.flags.is_unicode;
        if is_back {
            let (letter, size) = if is_unicode { letter_before(self.text, at)? } else { (u32::from(self.text[at.checked_sub(1)?]), 1) };
            return Some((letter, at - size));
        }
        let (letter, size) = if is_unicode { letter_at(self.text, at)? } else { (u32::from(*self.text.get(at)?), 1) };
        Some((letter, at + size))
    }

    fn is_word(&self, at: Option<usize>) -> bool {
        at.and_then(|at| self.text.get(at)).is_some_and(|unit| matches!(unit, 48..=57 | 65..=90 | 95 | 97..=122))
    }

    fn is_line_end(&self, at: usize) -> bool {
        matches!(self.text.get(at), Some(10 | 13 | 0x2028 | 0x2029))
    }

    fn save(&mut self, place: usize, at: usize) {
        self.trail.push(Undo::Place(place, self.places[place]));
        self.places[place] = at;
    }

    /// Corre desde esta instrução até um `Done`. Verdadeiro se lá chegou.
    fn run(&mut self, start: usize, from: usize) -> Result<bool, &'static str> {
        let regex = self.regex;
        let ignores_case = regex.flags.ignores_case;
        let floor = self.trail.len();
        let (mut op, mut at) = (start, from);
        loop {
            self.left = self.left.checked_sub(1).ok_or("Regular expression took too long")?;
            let is_good = match &regex.ops[op] {
                Op::Done => return Ok(true),
                Op::One(one, is_back) => match self.step(at, *is_back) {
                    Some((letter, next)) if one.has(letter, ignores_case) => {
                        at = next;
                        true
                    }
                    _ => false,
                },
                Op::Run { one, least, most, is_greedy } => {
                    let wanted = if *is_greedy { *most } else { *least };
                    let end = self.text.len().min(at.saturating_add(wanted as usize));
                    let count = self.text[at..end].iter().take_while(|unit| one.has(u32::from(**unit), ignores_case)).count();
                    self.left = self.left.saturating_sub(count as u32 / 4);
                    let least_end = at + *least as usize;
                    let stop = at + count;
                    if count < *least as usize {
                        false
                    } else {
                        if *is_greedy && stop > least_end {
                            self.trail.push(Undo::Shrink { op, least: least_end, at: stop });
                        } else if !is_greedy {
                            self.trail.push(Undo::Grow { op, at: stop, most: at.saturating_add(*most as usize) });
                        }
                        at = stop;
                        true
                    }
                }
                Op::Start => at == 0 || regex.flags.is_multiline && self.is_line_end(at - 1),
                Op::End => at == self.text.len() || regex.flags.is_multiline && self.is_line_end(at),
                Op::Boundary(is_there) => (self.is_word(at.checked_sub(1)) != self.is_word(Some(at))) == *is_there,
                Op::Save(place) => {
                    self.save(*place, at);
                    true
                }
                Op::Forget(first, last) => {
                    for place in first * 2..last * 2 {
                        self.save(place, usize::MAX);
                    }
                    true
                }
                Op::Back(group, is_back) => {
                    let (start, end) = (self.places[group * 2], self.places[group * 2 + 1]);
                    if start == usize::MAX || end == usize::MAX {
                        true
                    } else {
                        let len = end - start;
                        let here = if *is_back { at.checked_sub(len) } else { Some(at).filter(|at| at + len <= self.text.len()) };
                        match here {
                            Some(here) if (0..len).all(|index| One::Letter(self.text[start + index].into()).has(self.text[here + index].into(), ignores_case)) => {
                                at = if *is_back { here } else { here + len };
                                true
                            }
                            _ => false,
                        }
                    }
                }
                Op::Jump(target) => {
                    op = *target;
                    continue;
                }
                Op::Split(first, second) => {
                    self.trail.push(Undo::Try(*second, at));
                    op = *first;
                    continue;
                }
                Op::Mark(place) => {
                    self.trail.push(Undo::Mark(*place, self.marks[*place]));
                    self.marks[*place] = at;
                    true
                }
                Op::Moved(place) => self.marks[*place] != at,
                Op::Look { end, is_negated } => {
                    let end = *end;
                    let before = self.trail.len();
                    let found = self.run(op + 1, at)?;
                    if found == *is_negated {
                        if found {
                            self.undo_to(before);
                        }
                        false
                    } else {
                        // Já não se volta atrás lá dentro, mas o que se apontou ainda se pode desfazer.
                        let kept: Vec<Undo> = self.trail.drain(before..).filter(|undo| matches!(undo, Undo::Place(..) | Undo::Mark(..))).collect();
                        self.trail.extend(kept);
                        op = end;
                        continue;
                    }
                }
            };
            if is_good {
                op += 1;
                continue;
            }
            // Volta à última escolha.
            loop {
                if self.trail.len() == floor {
                    return Ok(false);
                }
                match self.trail.pop() {
                    None => return Ok(false),
                    Some(Undo::Place(place, old)) => self.places[place] = old,
                    Some(Undo::Mark(place, old)) => self.marks[place] = old,
                    Some(Undo::Try(next, place)) => {
                        (op, at) = (next, place);
                        break;
                    }
                    Some(Undo::Shrink { op: run, least, at: place }) => {
                        let place = place - 1;
                        if place > least {
                            self.trail.push(Undo::Shrink { op: run, least, at: place });
                        }
                        (op, at) = (run + 1, place);
                        break;
                    }
                    Some(Undo::Grow { op: run, at: place, most }) => {
                        let Op::Run { one, .. } = &regex.ops[run] else { continue };
                        let Some(unit) = self.text.get(place).filter(|_| place < most) else { continue };
                        if !one.has(u32::from(*unit), ignores_case) {
                            continue;
                        }
                        self.trail.push(Undo::Grow { op: run, at: place + 1, most });
                        (op, at) = (run + 1, place + 1);
                        break;
                    }
                }
            }
        }
    }

    fn undo_to(&mut self, floor: usize) {
        while self.trail.len() > floor {
            match self.trail.pop() {
                Some(Undo::Place(place, old)) => self.places[place] = old,
                Some(Undo::Mark(place, old)) => self.marks[place] = old,
                _ => {}
            }
        }
    }
}
