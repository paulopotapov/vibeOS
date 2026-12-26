//! `JSON`.

use alloc::format;
use super::*;
use crate::js::text::Builder;

struct Reader<'a> {
    text: &'a str,
    at: usize,
    depth: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn skip(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn fail<T>(&self, machine: &mut Machine) -> Answer<T> {
        let text = match self.text[self.at..].chars().next() {
            Some(letter) => {
                let shown: String = self.text.chars().take(40).collect();
                format!("Unexpected token '{letter}', \"{shown}\"{} is not valid JSON", if self.text.len() > shown.len() { "..." } else { "" })
            }
            None => "Unexpected end of JSON input".into(),
        };
        Err(machine.error(Proto::SyntaxError, text))
    }

    fn expect(&mut self, machine: &mut Machine, byte: u8) -> Answer<()> {
        self.skip();
        if self.peek() != Some(byte) {
            return self.fail(machine);
        }
        self.at += 1;
        Ok(())
    }

    fn value(&mut self, machine: &mut Machine) -> Answer {
        self.skip();
        match self.peek() {
            Some(b'{') => self.inside(machine, Self::object),
            Some(b'[') => self.inside(machine, Self::list),
            Some(b'"') => self.quoted(machine).map(Value::from),
            Some(b'-' | b'0'..=b'9') => {
                let text = number::decimal(&self.text[self.at..]);
                let digits = text.trim_start_matches('-');
                let is_bad = digits.starts_with('0') && digits.as_bytes().get(1).is_some_and(u8::is_ascii_digit) || digits.starts_with('.') || digits.ends_with('.') || digits.contains(".e");
                if text.is_empty() || is_bad {
                    return self.fail(machine);
                }
                self.at += text.len();
                Ok(number::from_decimal(text).into())
            }
            _ => {
                for (word, value) in [("true", Value::Bool(true)), ("false", Value::Bool(false)), ("null", Value::Null)] {
                    if self.text[self.at..].starts_with(word) {
                        self.at += word.len();
                        return Ok(value);
                    }
                }
                self.fail(machine)
            }
        }
    }

    fn inside(&mut self, machine: &mut Machine, read: fn(&mut Self, &mut Machine) -> Answer) -> Answer {
        self.depth += 1;
        if self.depth > 500 {
            return Err(machine.range_error("JSON is nested too deeply"));
        }
        self.at += 1;
        let result = read(self, machine);
        self.depth -= 1;
        result
    }

    fn object(&mut self, machine: &mut Machine) -> Answer {
        let object = machine.object();
        self.skip();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(object.into());
        }
        loop {
            self.skip();
            if self.peek() != Some(b'"') {
                return self.fail(machine);
            }
            let name = self.quoted(machine)?;
            let key = machine.names.key(&name);
            self.expect(machine, b':')?;
            let value = self.value(machine)?;
            machine.heap[object].properties.set(key, value, OPEN);
            self.skip();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(object.into());
                }
                _ => return self.fail(machine),
            }
        }
    }

    fn list(&mut self, machine: &mut Machine) -> Answer {
        let mut items = Vec::new();
        self.skip();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(machine.list(items).into());
        }
        loop {
            items.push(self.value(machine)?);
            self.skip();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(machine.list(items).into());
                }
                _ => return self.fail(machine),
            }
        }
    }

    fn quoted(&mut self, machine: &mut Machine) -> Answer<Text> {
        self.at += 1;
        let rest = &self.text[self.at..];
        // Quase sempre não há barras: é só cortar.
        let Some(end) = rest.find(['"', '\\']) else {
            self.at = self.text.len();
            return self.fail(machine);
        };
        if rest[..end].bytes().any(|byte| byte < 32) {
            self.at += rest.bytes().position(|byte| byte < 32).unwrap_or(0);
            return self.fail(machine);
        }
        if rest.as_bytes()[end] == b'"' {
            self.at += end + 1;
            return Ok(Text::from(&rest[..end]));
        }
        let mut out = Builder::default();
        loop {
            let Some(letter) = self.text[self.at..].chars().next().filter(|letter| *letter >= ' ') else { return self.fail(machine) };
            if letter == '"' {
                self.at += 1;
                return Ok(out.finish());
            }
            self.at += letter.len_utf8();
            if letter != '\\' {
                out.letter(letter.into());
                continue;
            }
            let Some(escape) = self.peek() else { return self.fail(machine) };
            let unit = match escape {
                b'"' | b'\\' | b'/' => escape.into(),
                b'n' => 10,
                b't' => 9,
                b'r' => 13,
                b'b' => 8,
                b'f' => 12,
                b'u' => {
                    let Some(code) = self.text.get(self.at + 1..self.at + 5).and_then(|digits| u16::from_str_radix(digits, 16).ok()) else { return self.fail(machine) };
                    self.at += 4;
                    code
                }
                _ => return self.fail(machine),
            };
            self.at += 1;
            out.push(unit);
        }
    }
}

/// Passa cada valor pela função de quem chamou, de dentro para fora.
fn revive(machine: &mut Machine, holder: Ref, key: Key, function: &Value) -> Answer {
    let value = machine.get(holder, key)?;
    if let Value::Object(object) = value {
        for inner in machine.visible_keys(object)? {
            let new = revive(machine, object, inner, function)?;
            if new.is_undefined() {
                machine.delete(object, inner)?;
            } else {
                machine.define(object, inner, new, OPEN)?;
            }
        }
    }
    let name = machine.key_text(key);
    machine.call(function, &holder.into(), &[name, value])
}

struct Writer {
    out: Builder,
    /// O que se põe em cada nível; vazio escreve tudo seguido.
    indent: Text,
    function: Value,
    /// Só estes nomes, se os houver.
    only: Option<Vec<Key>>,
    /// Os objetos que se estão a escrever: um dentro de si próprio não acaba.
    open: Vec<Ref>,
}

pub fn quote(out: &mut Builder, text: &Text) {
    out.push(34);
    for at in 0..text.len() {
        let unit = text.unit(at);
        match unit {
            34 => out.str("\\\""),
            92 => out.str("\\\\"),
            10 => out.str("\\n"),
            13 => out.str("\\r"),
            9 => out.str("\\t"),
            8 => out.str("\\b"),
            12 => out.str("\\f"),
            0..=31 => out.str(&format!("\\u{unit:04x}")),
            // Metade de uma letra, sem a outra metade.
            0xd800..=0xdfff if text.letter(at).1 == 1 && !(unit >= 0xdc00 && at > 0 && text.letter(at - 1).1 == 2) => out.str(&format!("\\u{unit:04x}")),
            unit => out.push(unit),
        }
    }
    out.push(34);
}

impl Writer {
    /// Falso se este valor não se escreve.
    fn value(&mut self, machine: &mut Machine, holder: &Value, key: Key, mut value: Value) -> Answer<bool> {
        if matches!(value, Value::Object(_) | Value::BigInt(_)) {
            let own = machine.get_of(&value, names::TO_JSON)?;
            if machine.is_function(&own) {
                value = machine.call(&own, &value, &[machine.key_text(key)])?;
            }
        }
        if !self.function.is_undefined() {
            let holder = if holder.is_undefined() {
                let object = machine.object();
                machine.heap[object].properties.set(names::EMPTY, value.clone(), OPEN);
                object.into()
            } else {
                holder.clone()
            };
            value = machine.call(&self.function, &holder, &[machine.key_text(key), value])?;
        }
        if let Value::Object(object) = value {
            if let Class::Boxed(inside) = &machine.heap[object].class {
                value = inside.clone();
            }
        }
        match &value {
            Value::Null => self.out.str("null"),
            Value::Bool(yes) => self.out.str(if *yes { "true" } else { "false" }),
            Value::Number(number) => self.out.str(&if number.is_finite() { number::show(*number) } else { "null".into() }),
            Value::Text(text) => quote(&mut self.out, text),
            Value::BigInt(_) => return Err(machine.type_error("Do not know how to serialize a BigInt")),
            Value::Object(object) if !machine.is_function(&value) => self.object(machine, *object)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn line(&mut self) {
        if !self.indent.is_empty() {
            self.out.push(10);
            (0..self.open.len()).for_each(|_| self.out.add(&self.indent));
        }
    }

    fn object(&mut self, machine: &mut Machine, object: Ref) -> Answer<()> {
        if self.open.contains(&object) {
            return Err(machine.type_error("Converting circular structure to JSON"));
        }
        if self.open.len() > 500 {
            return Err(machine.range_error("Maximum call stack size exceeded"));
        }
        self.open.push(object);
        let mut target = object;
        while let Class::Proxy { target: inside, .. } = &machine.heap[target].class {
            target = *inside;
        }
        let is_list = matches!(machine.heap[target].class, Class::Array(_));
        self.out.push(if is_list { 91 } else { 123 });
        let mut is_first = true;
        if is_list {
            for at in 0..machine.length(object)? {
                if !core::mem::take(&mut is_first) {
                    self.out.push(44);
                }
                self.line();
                let key = Key::at(at as u32);
                let value = machine.get(object, key)?;
                if !self.value(machine, &object.into(), key, value)? {
                    self.out.str("null");
                }
            }
        } else {
            let keys = match &self.only {
                Some(only) => only.clone(),
                None => machine.visible_keys(object)?,
            };
            for key in keys {
                let value = machine.get(object, key)?;
                // Escreve-se o nome só se o valor também se escrever.
                let before = core::mem::take(&mut self.out);
                let is_written = self.value(machine, &object.into(), key, value);
                let written = core::mem::replace(&mut self.out, before).finish();
                if !is_written? {
                    continue;
                }
                if !core::mem::take(&mut is_first) {
                    self.out.push(44);
                }
                self.line();
                quote(&mut self.out, &machine.names.text(key));
                self.out.str(if self.indent.is_empty() { ":" } else { ": " });
                self.out.add(&written);
            }
        }
        self.open.pop();
        if !is_first {
            self.line();
        }
        self.out.push(if is_list { 93 } else { 125 });
        Ok(())
    }
}

impl Machine {
    pub fn parse_json(&mut self, text: &str) -> Answer {
        let mut reader = Reader { text, at: 0, depth: 0 };
        let value = reader.value(self)?;
        reader.skip();
        if reader.at < text.len() { reader.fail(self) } else { Ok(value) }
    }
}

pub fn install(machine: &mut Machine) {
    let json = machine.namespace_of(
        "JSON",
        &[
            ("parse", 2, |machine, call| {
                let text = machine.text_argument(call, 0)?.show();
                let value = machine.parse_json(&text)?;
                let function = machine.argument(call, 1);
                if !machine.is_function(&function) {
                    return Ok(value);
                }
                let holder = machine.object();
                machine.heap[holder].properties.set(names::EMPTY, value, OPEN);
                revive(machine, holder, names::EMPTY, &function)
            }),
            ("stringify", 3, |machine, call| {
                let filter = machine.argument(call, 1);
                let only = match filter.object().map(|object| &machine.heap[object].class) {
                    Some(Class::Array(items)) => {
                        let items = items.clone();
                        Some(items.iter().map(|item| machine.to_key(item)).collect::<Answer<Vec<Key>>>()?)
                    }
                    _ => None,
                };
                let indent = match machine.argument(call, 2) {
                    Value::Number(count) => " ".repeat(count.clamp(0.0, 10.0) as usize).into(),
                    Value::Text(text) => text.slice(0, 10),
                    _ => "".into(),
                };
                let function = if machine.is_function(&filter) { filter } else { Value::Undefined };
                let mut writer = Writer { out: Builder::default(), indent, function, only, open: Vec::new() };
                let is_written = writer.value(machine, &Value::Undefined, names::EMPTY, machine.argument(call, 0))?;
                Ok(if is_written { writer.out.finish().into() } else { Value::Undefined })
            }),
        ],
    );
    machine.set_tag(json, "JSON");
}
