//! Passar uns valores a outros, comparar, somar, e fazer as queixas.

use alloc::format;
use alloc::string::String;
use core::cmp::Ordering;

use super::bigint::{Big, Work};
use super::machine::{Machine, Proto};
use super::names::{self, Key};
use super::number;
use super::text::Text;
use super::value::*;

/// O que se prefere quando um objeto tem de passar a um valor simples.
#[derive(Clone, Copy, PartialEq)]
pub enum Hint {
    Any,
    Number,
    Text,
}

impl Machine {
    // As queixas.

    pub fn error(&mut self, kind: Proto, message: impl Into<Text>) -> Value {
        let error = self.add(Class::Error, self.proto(kind));
        self.heap[error].properties.set(names::MESSAGE, Value::Text(message.into()), HIDDEN);
        self.add_stack(error);
        error.into()
    }

    pub fn type_error(&mut self, message: impl Into<Text>) -> Value {
        self.error(Proto::TypeError, message)
    }

    pub fn range_error(&mut self, message: impl Into<Text>) -> Value {
        self.error(Proto::RangeError, message)
    }

    /// Escreve no erro por onde se ia quando ele se fez.
    pub fn add_stack(&mut self, error: Ref) {
        let mut text = self.describe_error(error);
        for frame in self.frames.iter().rev().take(10) {
            let name = self.names.text(frame.code.name).show();
            let place = format!("{}:{}", frame.code.source.name, frame.code.line(frame.pc.saturating_sub(1)));
            text += &if name.is_empty() { format!("\n    at {place}") } else { format!("\n    at {name} ({place})") };
        }
        self.heap[error].properties.set(names::STACK, text.into(), HIDDEN);
    }

    /// `TypeError: o que se passou`, sem correr nada do programa.
    pub fn describe_error(&self, error: Ref) -> String {
        let find = |key| {
            let mut at = Some(error);
            while let Some(object) = at {
                if let Some(Property { value: Value::Text(text), .. }) = self.heap[object].properties.get(key) {
                    return text.show();
                }
                at = self.heap[object].parent;
            }
            String::new()
        };
        let (name, message) = (find(names::NAME), find(names::MESSAGE));
        match (name.is_empty(), message.is_empty()) {
            (_, true) => name,
            (true, false) => message,
            (false, false) => format!("{name}: {message}"),
        }
    }

    /// Um valor para se pôr numa mensagem. Não corre nada do programa.
    pub fn preview(&self, value: &Value) -> String {
        match value {
            Value::Undefined | Value::Empty | Value::Accessor(..) => "undefined".into(),
            Value::Null => "null".into(),
            Value::Bool(yes) => format!("{yes}"),
            Value::Number(number) => number::show(*number),
            Value::BigInt(big) => big.show(10),
            Value::Text(text) => text.show(),
            Value::Symbol(key) => format!("Symbol({})", self.names.text(*key).show()),
            Value::Object(object) => match &self.heap[*object].class {
                Class::Error => self.describe_error(*object),
                Class::Array(_) => "[object Array]".into(),
                _ if self.is_function(value) => "function".into(),
                _ => "#<Object>".into(),
            },
        }
    }

    // Passar a outros tipos.

    pub fn type_of(&self, value: &Value) -> &'static str {
        match value {
            Value::Undefined | Value::Empty | Value::Accessor(..) => "undefined",
            Value::Null => "object",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::BigInt(_) => "bigint",
            Value::Text(_) => "string",
            Value::Symbol(_) => "symbol",
            Value::Object(_) => if self.is_function(value) { "function" } else { "object" },
        }
    }

    pub fn to_primitive(&mut self, value: &Value, hint: Hint) -> Answer {
        let Value::Object(object) = value else { return Ok(value.clone()) };
        let exotic = self.get(*object, names::TO_PRIMITIVE)?;
        if !exotic.is_nothing() {
            let hint = match hint {
                Hint::Any => "default",
                Hint::Number => "number",
                Hint::Text => "string",
            };
            let result = self.call(&exotic, value, &[hint.into()])?;
            return if result.object().is_none() { Ok(result) } else { Err(self.type_error("Cannot convert object to primitive value")) };
        }
        let order = if hint == Hint::Text { [names::TO_STRING, names::VALUE_OF] } else { [names::VALUE_OF, names::TO_STRING] };
        for name in order {
            let method = self.get(*object, name)?;
            if self.is_function(&method) {
                let result = self.call(&method, value, &[])?;
                if result.object().is_none() {
                    return Ok(result);
                }
            }
        }
        Err(self.type_error("Cannot convert object to primitive value"))
    }

    pub fn to_number(&mut self, value: &Value) -> Answer<f64> {
        Ok(match value {
            Value::Number(number) => *number,
            Value::Undefined | Value::Empty | Value::Accessor(..) => f64::NAN,
            Value::Null => 0.0,
            Value::Bool(yes) => f64::from(u8::from(*yes)),
            Value::Text(text) => number::parse(text),
            Value::Symbol(_) => return Err(self.type_error("Cannot convert a Symbol value to a number")),
            Value::BigInt(_) => return Err(self.type_error("Cannot convert a BigInt value to a number")),
            Value::Object(_) => {
                let value = self.to_primitive(value, Hint::Number)?;
                self.to_number(&value)?
            }
        })
    }

    /// Um número inteiro: sem nada vale zero, e as casas decimais caem.
    pub fn to_whole(&mut self, value: &Value) -> Answer<f64> {
        let number = self.to_number(value)?;
        Ok(if number.is_nan() { 0.0 } else { truncate(number) })
    }

    pub fn to_text(&mut self, value: &Value) -> Answer<Text> {
        Ok(match value {
            Value::Text(text) => text.clone(),
            Value::Symbol(_) => return Err(self.type_error("Cannot convert a Symbol value to a string")),
            Value::Object(_) => {
                let value = self.to_primitive(value, Hint::Text)?;
                self.to_text(&value)?
            }
            other => self.preview(other).into(),
        })
    }

    pub fn to_key(&mut self, value: &Value) -> Answer<Key> {
        Ok(match value {
            Value::Number(number) if *number >= 0.0 && *number < 2147483648.0 && f64::from(*number as u32) == *number => Key::at(*number as u32),
            Value::Symbol(key) => *key,
            Value::Text(text) => self.names.key(text),
            Value::Object(_) => {
                let value = self.to_primitive(value, Hint::Text)?;
                self.to_key(&value)?
            }
            other => {
                let text = self.preview(other).into();
                self.names.key(&text)
            }
        })
    }

    pub fn to_object(&mut self, value: &Value) -> Answer<Ref> {
        let proto = match value {
            Value::Object(object) => return Ok(*object),
            Value::Text(_) => Proto::Text,
            Value::Number(_) => Proto::Number,
            Value::Bool(_) => Proto::Bool,
            Value::Symbol(_) => Proto::Symbol,
            Value::BigInt(_) => Proto::BigInt,
            _ => return Err(self.type_error("Cannot convert undefined or null to object")),
        };
        Ok(self.add(Class::Boxed(value.clone()), self.proto(proto)))
    }

    // As contas e as comparações que não são entre dois números.

    /// Os dois lados como números de uma só espécie: não se misturam `BigInt` com os outros.
    pub fn arithmetic(&mut self, left: &Value, right: &Value, kind: Work, work: impl Fn(f64, f64) -> f64) -> Answer {
        let left = self.to_primitive(left, Hint::Number)?;
        let right = self.to_primitive(right, Hint::Number)?;
        match (&left, &right) {
            (Value::BigInt(left), Value::BigInt(right)) => self.big_work(left, right, kind),
            (Value::BigInt(_), _) => {
                self.to_number(&right)?;
                Err(self.mixed())
            }
            (_, Value::BigInt(_)) => {
                self.to_number(&left)?;
                Err(self.mixed())
            }
            _ => {
                let left = self.to_number(&left)?;
                let right = self.to_number(&right)?;
                Ok(work(left, right).into())
            }
        }
    }

    fn mixed(&mut self) -> Value {
        self.type_error("Cannot mix BigInt and other types, use explicit conversions")
    }

    pub fn add_values(&mut self, left: &Value, right: &Value) -> Answer {
        if let (Value::Text(left), Value::Text(right)) = (left, right) {
            return self.concat(left, right);
        }
        let left = self.to_primitive(left, Hint::Any)?;
        let right = self.to_primitive(right, Hint::Any)?;
        if matches!(left, Value::Text(_)) || matches!(right, Value::Text(_)) {
            let (left, right) = (self.to_text(&left)?, self.to_text(&right)?);
            return self.concat(&left, &right);
        }
        self.arithmetic(&left, &right, Work::Add, |left, right| left + right)
    }

    fn concat(&mut self, left: &Text, right: &Text) -> Answer {
        if left.len() + right.len() > 1 << 28 {
            return Err(self.range_error("Invalid string length"));
        }
        self.room(4 * (left.len() + right.len()))?;
        Ok(left.concat(right).into())
    }

    /// `None` se um deles não for um número.
    /// `None` se um deles não for um número.
    pub fn compare(&mut self, left: &Value, right: &Value) -> Answer<Option<Ordering>> {
        let left = self.to_primitive(left, Hint::Number)?;
        let right = self.to_primitive(right, Hint::Number)?;
        Ok(match (&left, &right) {
            (Value::Text(left), Value::Text(right)) => Some(left.cmp(right)),
            (Value::BigInt(left), Value::BigInt(right)) => Some(left.compare(right)),
            (Value::BigInt(left), Value::Text(right)) => Big::read(&right.show()).map(|right| left.compare(&right)),
            (Value::Text(left), Value::BigInt(right)) => Big::read(&left.show()).map(|left| left.compare(right)),
            (Value::BigInt(left), _) => {
                let right = self.to_number(&right)?;
                big_against(left, right)
            }
            (_, Value::BigInt(right)) => {
                let left = self.to_number(&left)?;
                big_against(right, left).map(Ordering::reverse)
            }
            _ => self.to_number(&left)?.partial_cmp(&self.to_number(&right)?),
        })
    }

    /// `==`
    pub fn loosely_equal(&mut self, left: &Value, right: &Value) -> Answer<bool> {
        Ok(match (left, right) {
            (Value::Undefined | Value::Null, other) | (other, Value::Undefined | Value::Null) => other.is_nothing(),
            (Value::Object(_), Value::Object(_)) | (Value::Text(_), Value::Text(_)) | (Value::Symbol(_), _) | (_, Value::Symbol(_)) => same(left, right),
            (Value::Object(_), other) | (other, Value::Object(_)) => {
                let object = if matches!(left, Value::Object(_)) { left } else { right };
                let value = self.to_primitive(object, Hint::Any)?;
                self.loosely_equal(&value, other)?
            }
            (Value::BigInt(left), Value::BigInt(right)) => left == right,
            (Value::BigInt(big), Value::Text(text)) | (Value::Text(text), Value::BigInt(big)) => Big::read(&text.show()).is_some_and(|other| **big == other),
            (Value::BigInt(big), other) | (other, Value::BigInt(big)) => {
                let number = self.to_number(other)?;
                big_against(big, number) == Some(Ordering::Equal)
            }
            _ => self.to_number(left)? == self.to_number(right)?,
        })
    }

    pub fn is_instance(&mut self, value: &Value, class: &Value) -> Answer<bool> {
        let Value::Object(function) = class else { return Err(self.type_error("Right-hand side of 'instanceof' is not callable")) };
        let own = self.get(*function, names::HAS_INSTANCE)?;
        if !own.is_nothing() {
            return Ok(self.call(&own, class, &[value.clone()])?.is_true());
        }
        if !self.is_function(class) {
            return Err(self.type_error("Right-hand side of 'instanceof' is not callable"));
        }
        self.inherits(value, *function)
    }

    pub fn inherits(&mut self, value: &Value, function: Ref) -> Answer<bool> {
        if let Class::Bound { target, .. } = &self.heap[function].class {
            let target = *target;
            return self.inherits(value, target);
        }
        let Value::Object(object) = value else { return Ok(false) };
        let wanted = self.get(function, names::PROTOTYPE)?.object();
        let mut at = self.parent_of(*object)?;
        while let Some(parent) = at {
            if Some(parent) == wanted {
                return Ok(true);
            }
            at = self.parent_of(parent)?;
        }
        Ok(false)
    }

    /// De quem herda, a perguntar ao `Proxy` se for um.
    pub fn parent_of(&mut self, object: Ref) -> Answer<Option<Ref>> {
        if let Class::Proxy { target, handler } = &self.heap[object].class {
            let (target, handler) = (*target, *handler);
            let trap = self.get(handler, names::GET_PROTOTYPE)?;
            if trap.is_nothing() {
                return self.parent_of(target);
            }
            return Ok(self.call(&trap, &handler.into(), &[target.into()])?.object());
        }
        Ok(self.heap[object].parent)
    }
}

/// Tira as casas decimais.
pub fn truncate(number: f64) -> f64 {
    if number < 0.0 { -crate::maths::floor(-number) } else { crate::maths::floor(number) }
}

/// Compara sem perder precisão: primeiro pela parte inteira, depois pelo que sobra.
fn big_against(big: &Big, number: f64) -> Option<Ordering> {
    if number.is_nan() {
        return None;
    }
    if number.is_infinite() {
        return Some(if number > 0.0 { Ordering::Less } else { Ordering::Greater });
    }
    let whole = truncate(number);
    let other = Big::from_number(whole)?;
    Some(big.compare(&other).then_with(|| 0.0f64.partial_cmp(&(number - whole)).unwrap_or(Ordering::Equal)))
}
