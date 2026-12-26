//! Os nomes: cada nome diferente tem um número, e comparar dois nomes é comparar números.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::index::Index;
use super::text::Text;

/// O nome de uma propriedade ou de uma variável: um texto, um símbolo, ou a posição numa lista.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key(u32);

const POSITION: u32 = 1 << 31;

impl Key {
    pub const fn at(position: u32) -> Self {
        Self(position | POSITION)
    }

    pub fn position(self) -> Option<u32> {
        (self.0 & POSITION != 0).then_some(self.0 & !POSITION)
    }

    pub fn hash(self) -> u32 {
        self.0
    }
}

struct Name {
    text: Text,
    is_symbol: bool,
}

pub struct Names {
    all: Vec<Name>,
    index: Index,
    /// Um nome privado que se usa numa classe e é de outra à volta dela, e qual é o dela.
    outer: BTreeMap<Key, Key>,
    /// Quantos programas já se leram.
    units: u32,
}

macro_rules! known {
    ($($name:ident $text:literal,)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[repr(u32)]
        enum Order { $($name),* }
        $(pub const $name: Key = Key(Order::$name as u32);)*
        const KNOWN: &[&str] = &[$($text),*];
    };
}

// Os que começam por % não se podem escrever num programa: são variáveis que o compilador faz.
known! {
    EMPTY "",
    THIS "this", ARGUMENTS "arguments", TARGET "%target", ACTIVE "%active", HOME "%home",
    BREAK "break", CASE "case", CATCH "catch", CLASS "class", CONST "const", CONTINUE "continue", DEBUGGER "debugger",
    DEFAULT "default", DELETE "delete", DO "do", ELSE "else", EXPORT "export", EXTENDS "extends", FALSE "false",
    FINALLY "finally", FOR "for", FUNCTION "function", IF "if", IMPORT "import", IN "in", INSTANCEOF "instanceof", NEW "new",
    NULL "null", RETURN "return", SUPER "super", SWITCH "switch", THROW "throw", TRUE "true", TRY "try", TYPEOF "typeof",
    VAR "var", VOID "void", WHILE "while", WITH "with", ENUM "enum",
    LET "let", STATIC "static", YIELD "yield", AWAIT "await", ASYNC "async", OF "of", GET "get", SET "set", AS "as", FROM "from",
    META "meta", UNDEFINED "undefined",
    LENGTH "length", PROTOTYPE "prototype", CONSTRUCTOR "constructor", NAME "name", MESSAGE "message", STACK "stack", CAUSE "cause",
    ERRORS "errors", VALUE "value", DONE "done", NEXT "next", THEN "then", TO_STRING "toString", VALUE_OF "valueOf",
    TO_JSON "toJSON", INDEX "index", INPUT "input", GROUPS "groups", LAST_INDEX "lastIndex", RAW "raw", CALLEE "callee",
    WRITABLE "writable", ENUMERABLE "enumerable", CONFIGURABLE "configurable", PROTO "__proto__", JOIN "join",
    APPLY "apply", CONSTRUCT "construct", HAS "has", OWN_KEYS "ownKeys", DELETE_PROPERTY "deleteProperty",
    GET_DESCRIPTOR "getOwnPropertyDescriptor", DEFINE_PROPERTY "defineProperty", GET_PROTOTYPE "getPrototypeOf", SET_PROTOTYPE "setPrototypeOf",
    STATUS "status", REASON "reason", RESOLVE "resolve", EXEC "exec", FLAGS "flags", SOURCE "source", URL "url", FIELDS "%fields", SOMETHING "(intermediate value)",
}

macro_rules! symbols {
    ($($name:ident $text:literal,)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[repr(u32)]
        enum SymbolOrder { $($name),* }
        $(pub const $name: Key = Key(KNOWN.len() as u32 + SymbolOrder::$name as u32);)*
        pub const SYMBOLS: &[(&str, Key)] = &[$(($text, $name)),*];
    };
}

symbols! {
    ITERATOR "iterator", ASYNC_ITERATOR "asyncIterator", HAS_INSTANCE "hasInstance", TO_PRIMITIVE "toPrimitive",
    TO_STRING_TAG "toStringTag", SPECIES "species", IS_CONCAT_SPREADABLE "isConcatSpreadable", UNSCOPABLES "unscopables",
    MATCH "match", MATCH_ALL "matchAll", REPLACE "replace", SEARCH "search", SPLIT "split",
}

/// Como começam os nomes privados das classes: ninguém os consegue escrever.
pub const PRIVATE: char = '\u{1}';

impl Names {
    pub fn new() -> Self {
        let mut names = Self { all: Vec::new(), index: Index::default(), outer: BTreeMap::new(), units: 0 };
        KNOWN.iter().for_each(|text| _ = names.intern(&Text::from(*text)));
        for (text, _) in SYMBOLS {
            names.symbol(Text::from(&alloc::format!("Symbol.{text}")[..]));
        }
        names
    }

    /// O mesmo que `intern`, para um nome em ASCII, sem fazer um texto se ele já se conhecer.
    pub fn intern_ascii(&mut self, name: &str) -> Key {
        let hash = name.bytes().fold(0x811c_9dc5, |hash: u32, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
        match self.index.find(hash, |place| self.all[place].text.is(name)) {
            Some(found) => Key(found as u32),
            None => self.intern(&Text::from(name)),
        }
    }

    pub fn intern(&mut self, text: &Text) -> Key {
        let hash = text.hash();
        if let Some(found) = self.index.find(hash, |place| self.all[place].text == *text) {
            return Key(found as u32);
        }
        // O nome fica para sempre: não deve segurar uma folha maior do que ele.
        let own = Text::from_units(&text.units());
        self.all.push(Name { text: own, is_symbol: false });
        let place = self.all.len() - 1;
        if !self.index.insert(hash, place) {
            let all = &self.all;
            let texts = all.iter().enumerate().filter(|(_, name)| !name.is_symbol).map(|(place, name)| (name.text.hash(), place));
            self.index.rebuild(all.len(), texts);
        }
        Key(place as u32)
    }

    pub fn symbol(&mut self, description: Text) -> Key {
        self.all.push(Name { text: description, is_symbol: true });
        Key(self.all.len() as u32 - 1)
    }

    /// O nome de uma propriedade: `"12"` e `12` são a mesma.
    pub fn key(&mut self, text: &Text) -> Key {
        match text.index().filter(|position| position & POSITION == 0) {
            Some(position) => Key::at(position),
            None => self.intern(text),
        }
    }

    pub fn is_symbol(&self, key: Key) -> bool {
        key.position().is_none() && self.all[key.0 as usize].is_symbol
    }

    /// Símbolos e nomes privados: não aparecem a quem pede a lista dos nomes.
    pub fn is_secret(&self, key: Key) -> bool {
        self.is_symbol(key) || self.is_private(key)
    }

    /// Um número para cada programa que se lê.
    pub fn unit(&mut self) -> u32 {
        self.units += 1;
        self.units
    }

    /// O nome privado `raw` da classe que começa em `class`. Duas classes podem ter o mesmo, e
    /// até uma ser filha da outra: são coisas diferentes.
    pub fn private(&mut self, raw: Key, unit: u32, class: usize) -> Key {
        let text = self.text(raw).show();
        self.intern(&Text::from(alloc::format!("{text}{PRIVATE}{unit}:{class}")))
    }

    pub fn set_outer(&mut self, inside: Key, outside: Key) {
        self.outer.insert(inside, outside);
    }

    /// De quem é mesmo um nome privado.
    pub fn owner(&self, mut key: Key) -> Key {
        while let Some(outside) = self.outer.get(&key) {
            key = *outside;
        }
        key
    }

    pub fn has_outer(&self) -> bool {
        !self.outer.is_empty()
    }

    /// Um nome privado como se escreve.
    pub fn show_private(&self, key: Key) -> Text {
        let text = self.text(key).show();
        Text::from(text.split(PRIVATE).nth(1).unwrap_or(""))
    }

    pub fn is_private(&self, key: Key) -> bool {
        key.position().is_none() && self.all[key.0 as usize].text.get(0) == Some(PRIVATE as u16)
    }

    /// O texto de um nome ou, se for um símbolo, a descrição dele.
    pub fn text(&self, key: Key) -> Text {
        match key.position() {
            Some(position) => Text::from(alloc::format!("{position}")),
            None => self.all[key.0 as usize].text.clone(),
        }
    }
}
