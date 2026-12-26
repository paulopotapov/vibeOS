//! As propriedades dos objetos: ler, escrever, apagar, listar.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::machine::{Machine, Proto};
use super::names::{self, Key};
use super::tree::Sort;
use super::bigint::Big;
use super::value::*;

/// O tamanho máximo de uma lista: mais do que isto não cabe na memória.
pub const LONGEST: usize = 2_000_000;

impl Machine {
    /// Faz as propriedades que uma função só ganha quando alguém as quer ver.
    pub fn finish_lazy(&mut self, function: Ref) {
        if !core::mem::take(&mut self.heap[function].is_lazy) {
            return;
        }
        let (name, length, prototype) = match &self.heap[function].class {
            Class::Closure(closure) => {
                let code = &closure.code;
                let prototype = match (code.is_generator, code.is_async, code.sort) {
                    (true, false, _) => Some(Proto::Generator),
                    (true, true, _) => Some(Proto::AsyncGenerator),
                    (false, false, Sort::Normal) => Some(Proto::Object),
                    _ => None,
                };
                (code.name, code.length, prototype.map(|parent| (parent, code.is_generator)))
            }
            Class::Native { name, length, .. } => (*name, u32::from(*length), None),
            _ => return,
        };
        let text = match self.names.text(name) {
            text if text.get(0) == Some(super::names::PRIVATE as u16) => text.slice(1, text.len()),
            text if self.names.is_symbol(name) => format!("[{}]", text.show()).into(),
            text => text,
        };
        let properties = &mut self.heap[function].properties;
        properties.set(names::LENGTH, f64::from(length).into(), CONFIGURABLE);
        properties.set(names::NAME, text.into(), CONFIGURABLE);
        if let Some((parent, is_generator)) = prototype {
            let object = self.add(Class::Plain, self.proto(parent));
            if !is_generator {
                self.heap[object].properties.set(names::CONSTRUCTOR, function.into(), HIDDEN);
            }
            self.heap[function].properties.set(names::PROTOTYPE, object.into(), WRITABLE);
        }
    }

    fn is_lazy_key(key: Key) -> bool {
        matches!(key, names::PROTOTYPE | names::NAME | names::LENGTH)
    }

    pub fn is_function(&self, value: &Value) -> bool {
        value.object().is_some_and(|object| match &self.heap[object].class {
            Class::Closure(_) | Class::Native { .. } | Class::Bound { .. } => true,
            Class::Proxy { target, .. } => self.is_function(&(*target).into()),
            _ => false,
        })
    }

    pub fn is_constructor(&self, object: Ref) -> bool {
        match &self.heap[object].class {
            Class::Closure(closure) => {
                let code = &closure.code;
                !code.is_async && !code.is_generator && matches!(code.sort, Sort::Normal | Sort::Constructor | Sort::Derived)
            }
            Class::Native { is_constructor, .. } => *is_constructor,
            Class::Bound { target, .. } | Class::Proxy { target, .. } => self.is_constructor(*target),
            _ => false,
        }
    }

    /// Uma propriedade deste objeto, sem ir ver de quem ele herda nem perguntar a um `Proxy`.
    pub fn own(&mut self, object: Ref, key: Key) -> Option<Property> {
        if self.heap[object].is_lazy && Self::is_lazy_key(key) {
            self.finish_lazy(object);
        }
        let inside = &self.heap[object];
        let special = match &inside.class {
            Class::Array(items) => match key.position() {
                Some(at) => items.get(at as usize).filter(|item| !matches!(item, Value::Empty)).map(|item| (item.clone(), if inside.is_frozen { ENUMERABLE } else { OPEN })),
                None if key == names::LENGTH => Some((items.len().into(), if inside.is_frozen { 0 } else { WRITABLE })),
                None => None,
            },
            Class::Boxed(Value::Text(text)) => match key.position() {
                Some(at) => text.get(at as usize).map(|_| (text.slice(at as usize, at as usize + 1).into(), ENUMERABLE)),
                None if key == names::LENGTH => Some((text.len().into(), 0)),
                None => None,
            },
            Class::View { .. } => key.position().and_then(|at| self.view_get(object, at as usize)).map(|value| (value, OPEN)),
            _ => None,
        };
        if let Some((value, flags)) = special {
            return Some(Property { key, flags, value });
        }
        inside.properties.get(key).cloned()
    }

    pub fn get(&mut self, object: Ref, key: Key) -> Answer {
        self.get_from(object, key, &Value::Object(object))
    }

    pub fn get_from(&mut self, object: Ref, key: Key, receiver: &Value) -> Answer {
        if key.is_private() {
            return self.private_get(receiver, key);
        }
        let mut at = object;
        loop {
            let inside = &self.heap[at];
            match &inside.class {
                Class::Plain => {}
                Class::Array(items) => match key.position() {
                    Some(place) => {
                        if let Some(item) = items.get(place as usize).filter(|item| !matches!(item, Value::Empty)) {
                            return Ok(item.clone());
                        }
                    }
                    None if key == names::LENGTH => return Ok(items.len().into()),
                    None => {}
                },
                Class::Closure(_) | Class::Native { .. } if inside.is_lazy && Self::is_lazy_key(key) => {
                    self.finish_lazy(at);
                    continue;
                }
                Class::Boxed(Value::Text(_)) | Class::View { .. } => {
                    if key.position().is_some() || key == names::LENGTH {
                        if let Some(property) = self.own(at, key) {
                            return Ok(property.value);
                        }
                    }
                }
                Class::Proxy { target, handler } => {
                    let (target, handler) = (*target, *handler);
                    return self.proxy_get(target, handler, key, receiver);
                }
                Class::Host { .. } => {
                    if let Some(value) = self.host_get(at, key)? {
                        return Ok(value);
                    }
                }
                _ => {}
            }
            let inside = &self.heap[at];
            if let Some(property) = inside.properties.get(key) {
                return match &property.value {
                    Value::Accessor(Some(getter), _) => {
                        let getter = Value::Object(*getter);
                        self.call(&getter, receiver, &[])
                    }
                    Value::Accessor(None, _) => Ok(Value::Undefined),
                    value => Ok(value.clone()),
                };
            }
            match inside.parent {
                Some(parent) => at = parent,
                None => return Ok(Value::Undefined),
            }
        }
    }

    /// Uma propriedade de qualquer valor: `"abc".length`, `(5).toFixed`.
    pub fn get_of(&mut self, value: &Value, key: Key) -> Answer {
        let proto = match value {
            Value::Object(object) => return self.get(*object, key),
            Value::Text(text) => {
                if key == names::LENGTH {
                    return Ok(text.len().into());
                }
                if let Some(at) = key.position() {
                    let at = at as usize;
                    return Ok(if at < text.len() { text.slice(at, at + 1).into() } else { Value::Undefined });
                }
                Proto::Text
            }
            Value::Number(_) => Proto::Number,
            Value::Bool(_) => Proto::Bool,
            Value::Symbol(_) => Proto::Symbol,
            Value::BigInt(_) => Proto::BigInt,
            _ => {
                let (value, key) = (self.preview(value), self.show_key(key));
                return Err(self.type_error(format!("Cannot read properties of {value} (reading '{key}')")));
            }
        };
        self.get_from(self.proto(proto), key, value)
    }

    /// `valor[índice]`
    pub fn index_of(&mut self, object: &Value, index: &Value) -> Answer {
        if object.is_nothing() {
            let (object, index) = (self.preview(object), self.preview(index));
            return Err(self.type_error(format!("Cannot read properties of {object} (reading '{index}')")));
        }
        let key = self.to_key(index)?;
        self.get_of(object, key)
    }

    /// Lê pelo nome escrito por extenso.
    pub fn get_named(&mut self, object: Ref, name: &str) -> Answer {
        let key = self.names.intern(&name.into());
        self.get(object, key)
    }

    /// Escreve sem perguntar nada a ninguém: para objetos acabados de fazer.
    pub fn set_named(&mut self, object: Ref, name: &str, value: impl Into<Value>) {
        let key = self.names.intern(&name.into());
        self.heap[object].properties.set(key, value.into(), OPEN);
    }

    /// `objeto.nome = valor`, com a queixa se não der.
    pub fn put(&mut self, object: &Value, key: Key, value: Value, is_strict: bool) -> Answer<()> {
        let is_done = match object {
            Value::Object(object) => self.set(*object, key, value, *object)?,
            Value::Undefined | Value::Null => {
                let (object, key) = (self.preview(object), self.show_key(key));
                return Err(self.type_error(format!("Cannot set properties of {object} (setting '{key}')")));
            }
            _ if key.is_private() => self.private_set(object, key, value)?,
            _ => false,
        };
        if !is_done && is_strict {
            let has = object.object().and_then(|object| self.own(object, key));
            let key = self.show_key(key);
            let what = object.object().map_or_else(String::new, |object| self.describe(object));
            return Err(self.type_error(match has {
                Some(Property { value: Value::Accessor(..), .. }) => format!("Cannot set property {key} of {what} which has only a getter"),
                Some(_) => format!("Cannot assign to read only property '{key}' of object '{what}'"),
                None if object.object().is_none() => format!("Cannot create property '{key}' on a primitive value"),
                None => format!("Cannot add property {key}, object is not extensible"),
            }));
        }
        Ok(())
    }

    /// O que é privado está no próprio objeto: não se herda, e um `Proxy` não dá por isso.
    fn private_get(&mut self, object: &Value, key: Key) -> Answer {
        let Some(property) = object.object().and_then(|object| self.heap[object].properties.get(key)) else {
            return Err(self.type_error("Cannot read private member from an object whose class did not declare it"));
        };
        match property.value.clone() {
            Value::Accessor(Some(getter), _) => self.call(&getter.into(), object, &[]),
            Value::Accessor(None, _) => {
                let name = self.show_key(key);
                Err(self.type_error(format!("'{name}' was defined without a getter")))
            }
            value => Ok(value),
        }
    }

    fn private_set(&mut self, object: &Value, key: Key, value: Value) -> Answer<bool> {
        let property = object.object().and_then(|object| self.heap[object].properties.get_mut(key));
        let Some(property) = property else {
            return Err(self.type_error("Cannot write private member to an object whose class did not declare it"));
        };
        match property.value {
            Value::Accessor(_, Some(setter)) => _ = self.call(&setter.into(), object, &[value])?,
            Value::Accessor(..) => {
                let name = self.show_key(key);
                return Err(self.type_error(format!("'{name}' was defined without a setter")));
            }
            _ if property.flags & WRITABLE == 0 => return Err(self.type_error("Private method is not writable")),
            _ => property.value = value,
        }
        Ok(true)
    }

    /// Falso se não se pode escrever ali.
    pub fn set(&mut self, object: Ref, key: Key, value: Value, receiver: Ref) -> Answer<bool> {
        if key.is_private() {
            return self.private_set(&receiver.into(), key, value);
        }
        // O caso de quase sempre: a propriedade já existe e é deste objeto.
        if object == receiver {
            let inside = &mut self.heap[object];
            if !matches!(inside.class, Class::Array(_) | Class::Proxy { .. } | Class::View { .. } | Class::Host { .. }) {
                if let Some(property) = inside.properties.get_mut(key) {
                    if property.flags & WRITABLE != 0 && !matches!(property.value, Value::Accessor(..)) {
                        property.value = value;
                        return Ok(true);
                    }
                }
            }
        }
        let mut at = object;
        loop {
            match &self.heap[at].class {
                Class::Proxy { target, handler } => {
                    let (target, handler) = (*target, *handler);
                    return self.proxy_set(target, handler, key, value, receiver);
                }
                Class::Host { .. } => {
                    if self.host_set(at, key, &value)? {
                        return Ok(true);
                    }
                }
                Class::View { .. } if key.position().is_some() => {
                    let Class::View { kind, .. } = self.heap[at].class else { return Ok(true) };
                    let element = self.element(kind, &value)?;
                    self.view_set(at, key.position().unwrap_or(0) as usize, &element);
                    return Ok(true);
                }
                _ => {}
            }
            // O valor é preciso a seguir; só interessa como é a propriedade.
            match self.own(at, key) {
                Some(Property { value: Value::Accessor(_, setter), .. }) => {
                    let Some(setter) = setter else { return Ok(false) };
                    self.call(&setter.into(), &receiver.into(), &[value])?;
                    return Ok(true);
                }
                Some(Property { flags, .. }) if flags & WRITABLE == 0 => return Ok(false),
                Some(_) => break,
                None => {}
            }
            match self.heap[at].parent {
                Some(parent) => at = parent,
                None => break,
            }
        }
        // Quem recebe pode ter a propriedade com outras regras.
        if matches!(self.heap[receiver].class, Class::Proxy { .. }) {
            return self.define(receiver, key, value, OPEN);
        }
        self.store(receiver, key, value)
    }

    /// Escreve neste objeto, que não tem quem mande nisso.
    fn store(&mut self, object: Ref, key: Key, value: Value) -> Answer<bool> {
        if self.heap[object].is_lazy && Self::is_lazy_key(key) {
            self.finish_lazy(object);
        }
        if let (names::LENGTH, Class::Array(_)) = (key, &self.heap[object].class) {
            let length = self.to_number(&value)?;
            return self.set_length(object, length);
        }
        let inside = &mut self.heap[object];
        if let (Class::Array(items), Some(at)) = (&mut inside.class, key.position()) {
            let at = at as usize;
            if inside.is_frozen || at >= items.len() && inside.is_closed {
                return Ok(false);
            }
            if at >= items.len() {
                if at > LONGEST {
                    return Err(self.error(Proto::RangeError, "Invalid array length"));
                }
                items.resize(at, Value::Empty);
                items.push(value);
            } else {
                items[at] = value;
            }
            return Ok(true);
        }
        if let Some(property) = inside.properties.get_mut(key) {
            property.value = value;
            return Ok(true);
        }
        if inside.is_closed {
            return Ok(false);
        }
        inside.properties.set(key, value, OPEN);
        Ok(true)
    }

    pub fn set_length(&mut self, list: Ref, length: f64) -> Answer<bool> {
        if length < 0.0 || length != f64::from(length as u32) || length as usize > LONGEST {
            return Err(self.error(Proto::RangeError, "Invalid array length"));
        }
        let inside = &mut self.heap[list];
        if inside.is_frozen {
            return Ok(false);
        }
        if let Class::Array(items) = &mut inside.class {
            items.resize(length as usize, Value::Empty);
        }
        Ok(true)
    }

    /// Faz ou muda uma propriedade deste objeto, com estas regras.
    pub fn define(&mut self, object: Ref, key: Key, value: Value, flags: u8) -> Answer<bool> {
        if key.is_private() {
            self.heap[object].properties.set(key, value, flags);
            return Ok(true);
        }
        if self.heap[object].is_lazy && Self::is_lazy_key(key) {
            self.finish_lazy(object);
        }
        if let Class::Proxy { target, handler } = &self.heap[object].class {
            let (target, handler) = (*target, *handler);
            let trap = self.get(handler, names::DEFINE_PROPERTY)?;
            if trap.is_nothing() {
                return self.define(target, key, value, flags);
            }
            let descriptor = self.descriptor(&Property { key, flags, value });
            let key = self.key_text(key);
            return Ok(self.call(&trap, &handler.into(), &[target.into(), key, descriptor])?.is_true());
        }
        let old = self.own(object, key);
        let inside = &mut self.heap[object];
        match &old {
            Some(old) if old.flags & CONFIGURABLE == 0 => {
                let is_same = same_or_nan(&old.value, &value) && old.flags == flags;
                let is_plain = !matches!(old.value, Value::Accessor(..)) && !matches!(value, Value::Accessor(..));
                if !is_same && !(is_plain && old.flags & WRITABLE != 0 && flags & CONFIGURABLE == 0) && key != names::LENGTH {
                    return Ok(false);
                }
            }
            None if inside.is_closed => return Ok(false),
            _ => {}
        }
        if let Class::Array(items) = &mut inside.class {
            if let Some(at) = key.position() {
                let at = at as usize;
                if flags == OPEN && !matches!(value, Value::Accessor(..)) {
                    inside.properties.remove(key);
                    return self.store(object, key, value);
                }
                // Uma posição com regras próprias vive fora da lista.
                if let Some(item) = items.get_mut(at) {
                    *item = Value::Empty;
                } else {
                    items.resize(at + 1, Value::Empty);
                }
            } else if key == names::LENGTH {
                return self.store(object, key, value);
            }
        }
        self.heap[object].properties.set(key, value, flags);
        Ok(true)
    }

    pub fn delete(&mut self, object: Ref, key: Key) -> Answer<bool> {
        if let Class::Proxy { target, handler } = &self.heap[object].class {
            let (target, handler) = (*target, *handler);
            let trap = self.get(handler, names::DELETE_PROPERTY)?;
            if trap.is_nothing() {
                return self.delete(target, key);
            }
            let key = self.key_text(key);
            return Ok(self.call(&trap, &handler.into(), &[target.into(), key])?.is_true());
        }
        if matches!(self.heap[object].class, Class::Host { .. }) && self.host_delete(object, key)? {
            return Ok(true);
        }
        let Some(old) = self.own(object, key) else { return Ok(true) };
        if old.flags & CONFIGURABLE == 0 {
            return Ok(false);
        }
        let inside = &mut self.heap[object];
        if let (Class::Array(items), Some(at)) = (&mut inside.class, key.position()) {
            if let Some(item) = items.get_mut(at as usize) {
                *item = Value::Empty;
            }
        }
        inside.properties.remove(key);
        Ok(true)
    }

    /// `nome in objeto`
    pub fn has(&mut self, object: Ref, key: Key) -> Answer<bool> {
        let mut at = object;
        loop {
            match &self.heap[at].class {
                Class::Proxy { target, handler } => {
                    let (target, handler) = (*target, *handler);
                    let trap = self.get(handler, names::HAS)?;
                    if trap.is_nothing() {
                        return self.has(target, key);
                    }
                    let key = self.key_text(key);
                    return Ok(self.call(&trap, &handler.into(), &[target.into(), key])?.is_true());
                }
                Class::Host { .. } => {
                    if self.host_get(at, key)?.is_some() {
                        return Ok(true);
                    }
                }
                _ => {}
            }
            if self.own(at, key).is_some() {
                return Ok(true);
            }
            match self.heap[at].parent {
                Some(parent) => at = parent,
                None => return Ok(false),
            }
        }
    }

    /// `own`, mas a perguntar ao `Proxy` se for um.
    pub fn own_asking(&mut self, object: Ref, key: Key) -> Answer<Option<Property>> {
        match &self.heap[object].class {
            Class::Proxy { target, handler } => {
                let (target, handler) = (*target, *handler);
                let trap = self.get(handler, names::GET_DESCRIPTOR)?;
                if trap.is_nothing() {
                    return self.own_asking(target, key);
                }
                let name = self.key_text(key);
                let answer = self.call(&trap, &handler.into(), &[target.into(), name])?;
                match answer {
                    Value::Object(descriptor) => self.read_descriptor(descriptor, key, None).map(Some),
                    _ => Ok(None),
                }
            }
            Class::Host { .. } => match self.host_get(object, key)? {
                Some(value) => Ok(Some(Property { key, flags: OPEN, value })),
                None => Ok(self.own(object, key)),
            },
            _ => Ok(self.own(object, key)),
        }
    }

    /// Os nomes de um objeto: primeiro os números, depois pela ordem em que apareceram.
    pub fn keys(&mut self, object: Ref) -> Answer<Vec<Key>> {
        match &self.heap[object].class {
            Class::Proxy { target, handler } => {
                let (target, handler) = (*target, *handler);
                let trap = self.get(handler, names::OWN_KEYS)?;
                if trap.is_nothing() {
                    return self.keys(target);
                }
                let list = self.call(&trap, &handler.into(), &[target.into()])?;
                let list = self.items(&list)?;
                return list.iter().map(|name| self.to_key(name)).collect();
            }
            Class::Host { .. } => {
                if let Some(keys) = self.host_keys(object)? {
                    return Ok(keys);
                }
            }
            _ => {}
        }
        self.finish_lazy(object);
        let inside = &self.heap[object];
        let mut positions: Vec<Key> = match &inside.class {
            Class::Array(items) => items.iter().enumerate().filter(|(_, item)| !matches!(item, Value::Empty)).map(|(at, _)| Key::at(at as u32)).collect(),
            Class::Boxed(Value::Text(text)) => (0..text.len()).map(|at| Key::at(at as u32)).collect(),
            Class::View { buffer, kind, start, len } => (0..self.view_len(*buffer, *kind, *start, *len)).map(|at| Key::at(at as u32)).collect(),
            _ => Vec::new(),
        };
        let mut texts = Vec::new();
        let mut symbols = Vec::new();
        let known = positions.len();
        if matches!(inside.class, Class::Array(_) | Class::Boxed(Value::Text(_))) {
            texts.push(names::LENGTH);
        }
        for Property { key, .. } in inside.properties.iter() {
            if key.position().is_some() {
                positions.push(*key);
            } else if self.names.is_symbol(*key) {
                symbols.push(*key);
            } else if !key.is_private() {
                texts.push(*key);
            }
        }
        if positions.len() > known {
            positions.sort_unstable();
        }
        positions.extend(texts);
        positions.extend(symbols);
        Ok(positions)
    }

    /// Os nomes que se veem num `Object.keys`.
    pub fn visible_keys(&mut self, object: Ref) -> Answer<Vec<Key>> {
        let keys = self.keys(object)?;
        if let Class::Array(items) = &self.heap[object].class {
            // Uma lista sem mais nada: já se sabe quais são.
            if self.heap[object].properties.iter().next().is_none() {
                let count = items.iter().filter(|item| !matches!(item, Value::Empty)).count();
                return Ok(keys[..count].to_vec());
            }
        }
        let mut visible = Vec::with_capacity(keys.len());
        for key in keys {
            if !self.names.is_symbol(key) && self.own_asking(object, key)?.is_some_and(|property| property.flags & ENUMERABLE != 0) {
                visible.push(key);
            }
        }
        Ok(visible)
    }

    /// Copia o que `source` tem à vista, menos `except`.
    pub fn copy_all(&mut self, target: Ref, source: &Value, except: &[Key]) -> Answer<()> {
        let source = match source {
            Value::Object(source) => *source,
            Value::Text(_) => self.to_object(source)?,
            _ => return Ok(()),
        };
        for key in self.keys(source)? {
            if except.contains(&key) || !self.own_asking(source, key)?.is_some_and(|property| property.flags & ENUMERABLE != 0) {
                continue;
            }
            let value = self.get(source, key)?;
            self.define(target, key, value, OPEN)?;
        }
        Ok(())
    }

    /// O nome como valor: um símbolo ou um texto.
    pub fn key_text(&self, key: Key) -> Value {
        if self.names.is_symbol(key) { Value::Symbol(key) } else { Value::Text(self.names.text(key)) }
    }

    /// Igual, mas uma posição é um número.
    pub fn key_value(&self, key: Key) -> Value {
        key.position().map_or_else(|| self.key_text(key), |at| f64::from(at).into())
    }

    /// O nome, para uma mensagem.
    /// Um objeto numa queixa: `#<Nome>`.
    pub fn describe(&self, object: Ref) -> String {
        if matches!(self.heap[object].class, Class::Array(_)) {
            return "[object Array]".into();
        }
        let maker = self.heap[object].parent.and_then(|parent| self.heap[parent].properties.get(names::CONSTRUCTOR));
        let name = maker.and_then(|property| self.heap[property.value.object()?].properties.get(names::NAME).map(|name| name.value.clone()));
        match name {
            Some(Value::Text(name)) if !name.is_empty() => format!("#<{}>", name.show()),
            _ => "#<Object>".into(),
        }
    }

    pub fn show_key(&self, key: Key) -> String {
        let text = self.names.text(key).show();
        if self.names.is_symbol(key) { format!("Symbol({text})") } else { text.trim_start_matches(names::PRIVATE).into() }
    }

    // Os descritores: `{ value, writable, enumerable, configurable }`.

    pub fn descriptor(&mut self, property: &Property) -> Value {
        let object = self.object();
        let mut set = |key, value| self.heap[object].properties.set(key, value, OPEN);
        if let Value::Accessor(get, setter) = &property.value {
            set(names::GET, get.map_or(Value::Undefined, Value::from));
            set(names::SET, setter.map_or(Value::Undefined, Value::from));
        } else {
            set(names::VALUE, property.value.clone());
            set(names::WRITABLE, (property.flags & WRITABLE != 0).into());
        }
        set(names::ENUMERABLE, (property.flags & ENUMERABLE != 0).into());
        set(names::CONFIGURABLE, (property.flags & CONFIGURABLE != 0).into());
        object.into()
    }

    /// Percebe um descritor. O que ele não diz fica como estava em `old`.
    pub fn read_descriptor(&mut self, descriptor: Ref, key: Key, old: Option<Property>) -> Answer<Property> {
        let mut flags = old.as_ref().map_or(0, |old| old.flags);
        for (name, flag) in [(names::WRITABLE, WRITABLE), (names::ENUMERABLE, ENUMERABLE), (names::CONFIGURABLE, CONFIGURABLE)] {
            if self.has(descriptor, name)? {
                flags = if self.get(descriptor, name)?.is_true() { flags | flag } else { flags & !flag };
            }
        }
        let has_get = self.has(descriptor, names::GET)?;
        let has_set = self.has(descriptor, names::SET)?;
        if has_get || has_set {
            let mut halves = match old {
                Some(Property { value: Value::Accessor(get, set), .. }) => [get, set],
                _ => [None, None],
            };
            for (half, (name, is_there)) in halves.iter_mut().zip([(names::GET, has_get), (names::SET, has_set)]) {
                if is_there {
                    let function = self.get(descriptor, name)?;
                    if !function.is_undefined() && !self.is_function(&function) {
                        let function = self.preview(&function);
                        return Err(self.type_error(format!("Getter must be a function: {function}")));
                    }
                    *half = function.object();
                }
            }
            return Ok(Property { key, flags: flags & !WRITABLE, value: Value::Accessor(halves[0], halves[1]) });
        }
        let value = if self.has(descriptor, names::VALUE)? {
            self.get(descriptor, names::VALUE)?
        } else {
            old.map_or(Value::Undefined, |old| old.value)
        };
        Ok(Property { key, flags, value })
    }

    // Os `Proxy`.

    fn proxy_get(&mut self, target: Ref, handler: Ref, key: Key, receiver: &Value) -> Answer {
        let trap = self.get(handler, names::GET)?;
        if trap.is_nothing() {
            return self.get_from(target, key, receiver);
        }
        let key = self.key_text(key);
        self.call(&trap, &handler.into(), &[target.into(), key, receiver.clone()])
    }

    fn proxy_set(&mut self, target: Ref, handler: Ref, key: Key, value: Value, receiver: Ref) -> Answer<bool> {
        let trap = self.get(handler, names::SET)?;
        if trap.is_nothing() {
            return self.set(target, key, value, receiver);
        }
        let key = self.key_text(key);
        Ok(self.call(&trap, &handler.into(), &[target.into(), key, value, receiver.into()])?.is_true())
    }

    // As listas de números.

    /// Quantos números tem agora: nenhum se o `ArrayBuffer` foi levado ou encolheu;
    /// `usize::MAX` acompanha o tamanho de um que muda.
    pub fn view_len(&self, buffer: Ref, kind: Number, start: usize, len: usize) -> usize {
        let Class::Buffer(bytes) = &self.heap[buffer].class else { return 0 };
        let room = bytes.len().saturating_sub(start) / kind.size();
        if len == usize::MAX { room } else if len <= room { len } else { 0 }
    }

    pub fn view_get(&self, view: Ref, at: usize) -> Option<Value> {
        let Class::View { buffer, kind, start, len } = &self.heap[view].class else { return None };
        let len = self.view_len(*buffer, *kind, *start, *len);
        let Class::Buffer(bytes) = &self.heap[*buffer].class else { return None };
        let size = kind.size();
        let from = start + at.min(len) * size;
        let bytes = bytes.get(from..from + size).filter(|_| at < len)?;
        kind.value(bytes)
    }

    /// O valor já tem de ser da espécie da lista (vê `element`).
    pub fn view_set(&mut self, view: Ref, at: usize, value: &Value) {
        let Class::View { buffer, kind, start, len } = &self.heap[view].class else { return };
        let (buffer, kind, start) = (*buffer, *kind, *start);
        let len = self.view_len(buffer, kind, start, *len);
        let Class::Buffer(bytes) = &mut self.heap[buffer].class else { return };
        let from = start + at.min(len) * kind.size();
        if let Some(place) = bytes.get_mut(from..from + kind.size()).filter(|_| at < len) {
            kind.put(value, place);
        }
    }

    /// Converte para o que uma lista desta espécie guarda.
    pub fn element(&mut self, kind: Number, value: &Value) -> Answer<Value> {
        Ok(match kind {
            Number::BigInt64 | Number::BigUint64 => Value::BigInt(self.to_big(value)?),
            _ => Value::Number(self.to_number(value)?),
        })
    }

    // O que é da página, e não da linguagem: quem trata disso pendura aqui as respostas.

    fn host_get(&mut self, object: Ref, key: Key) -> Answer<Option<Value>> {
        match self.host_hooks {
            Some(hooks) => (hooks.get)(self, object, key),
            None => Ok(None),
        }
    }

    fn host_set(&mut self, object: Ref, key: Key, value: &Value) -> Answer<bool> {
        match self.host_hooks {
            Some(hooks) => (hooks.set)(self, object, key, value),
            None => Ok(false),
        }
    }

    fn host_delete(&mut self, object: Ref, key: Key) -> Answer<bool> {
        match self.host_hooks {
            Some(hooks) => (hooks.delete)(self, object, key),
            None => Ok(false),
        }
    }

    fn host_keys(&mut self, object: Ref) -> Answer<Option<Vec<Key>>> {
        match self.host_hooks {
            Some(hooks) => (hooks.keys)(self, object),
            None => Ok(None),
        }
    }

    /// Os valores de uma lista ou de algo parecido: `{ length: 2, 0: a, 1: b }`.
    pub fn items(&mut self, value: &Value) -> Answer<Vec<Value>> {
        let Value::Object(object) = value else {
            return match value {
                Value::Text(text) => Ok((0..text.len()).map(|at| text.slice(at, at + 1).into()).collect()),
                _ => Ok(Vec::new()),
            };
        };
        if let Class::Array(items) = &self.heap[*object].class {
            return Ok(items.iter().map(|item| if matches!(item, Value::Empty) { Value::Undefined } else { item.clone() }).collect());
        }
        let length = self.length(*object)?;
        (0..length).map(|at| self.get(*object, Key::at(at as u32))).collect()
    }

    pub fn length(&mut self, object: Ref) -> Answer<usize> {
        if let Class::Array(items) = &self.heap[object].class {
            return Ok(items.len());
        }
        let length = self.get(object, names::LENGTH)?;
        let length = self.to_number(&length)?;
        if length > LONGEST as f64 {
            return Err(self.error(Proto::RangeError, "Invalid array length"));
        }
        Ok(length as usize)
    }
}

/// O que a página responde pelos objetos dela.
#[derive(Clone, Copy)]
pub struct Hooks {
    pub get: fn(&mut Machine, Ref, Key) -> Answer<Option<Value>>,
    pub set: fn(&mut Machine, Ref, Key, &Value) -> Answer<bool>,
    pub delete: fn(&mut Machine, Ref, Key) -> Answer<bool>,
    pub keys: fn(&mut Machine, Ref) -> Answer<Option<Vec<Key>>>,
}

impl Number {
    pub fn size(self) -> usize {
        match self {
            Number::Int8 | Number::Uint8 | Number::Clamped => 1,
            Number::Int16 | Number::Uint16 => 2,
            Number::Int32 | Number::Uint32 | Number::Float32 => 4,
            Number::Float16 => 2,
            Number::Float64 | Number::BigInt64 | Number::BigUint64 => 8,
        }
    }

    pub fn read(self, bytes: &[u8]) -> Option<f64> {
        Some(match self {
            Number::Int8 => f64::from(*bytes.first()? as i8),
            Number::Uint8 | Number::Clamped => f64::from(*bytes.first()?),
            Number::Int16 => f64::from(i16::from_le_bytes(bytes.try_into().ok()?)),
            Number::Uint16 => f64::from(u16::from_le_bytes(bytes.try_into().ok()?)),
            Number::Int32 => f64::from(i32::from_le_bytes(bytes.try_into().ok()?)),
            Number::Uint32 => f64::from(u32::from_le_bytes(bytes.try_into().ok()?)),
            Number::Float32 => f64::from(f32::from_le_bytes(bytes.try_into().ok()?)),
            Number::Float64 => f64::from_le_bytes(bytes.try_into().ok()?),
            Number::Float16 => from_half(u16::from_le_bytes(bytes.try_into().ok()?)),
            Number::BigInt64 | Number::BigUint64 => return None,
        })
    }

    pub fn write(self, number: f64, place: &mut [u8]) {
        let whole = super::machine::to_int32(number);
        match self {
            Number::Int8 | Number::Uint8 => place[0] = whole as u8,
            // Metade arredonda para o par.
            Number::Clamped => place[0] = super::number::round_even(number.clamp(0.0, 255.0)) as u8,
            Number::Int16 | Number::Uint16 => place.copy_from_slice(&(whole as u16).to_le_bytes()),
            Number::Int32 | Number::Uint32 => place.copy_from_slice(&whole.to_le_bytes()),
            Number::Float32 => place.copy_from_slice(&(number as f32).to_le_bytes()),
            Number::Float64 => place.copy_from_slice(&number.to_le_bytes()),
            Number::Float16 => place.copy_from_slice(&to_half(number).to_le_bytes()),
            Number::BigInt64 | Number::BigUint64 => {}
        }
    }
}

impl Number {
    pub fn is_big(self) -> bool {
        matches!(self, Number::BigInt64 | Number::BigUint64)
    }

    pub fn value(self, bytes: &[u8]) -> Option<Value> {
        if !self.is_big() {
            return self.read(bytes).map(Value::Number);
        }
        let bits = u64::from_le_bytes(bytes.try_into().ok()?);
        let big = if self == Number::BigInt64 { Big::from_i64(bits as i64) } else { Big::from_u64(bits) };
        Some(Value::BigInt(alloc::rc::Rc::new(big)))
    }

    pub fn put(self, value: &Value, place: &mut [u8]) {
        match value {
            Value::BigInt(big) if self.is_big() => place.copy_from_slice(&big.low().to_le_bytes()),
            Value::Number(number) => self.write(*number, place),
            _ => {}
        }
    }
}

pub fn from_half(bits: u16) -> f64 {
    let (exponent, fraction) = (i32::from(bits >> 10) & 31, f64::from(bits & 1023));
    let size = match exponent {
        0 => fraction / 16_777_216.0,
        31 if fraction == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        _ => (1024.0 + fraction) * f64::from_bits(((1023 + exponent - 25) as u64) << 52),
    };
    if bits & 0x8000 != 0 { -size } else { size }
}

/// O mais perto em meia precisão, com o empate para o par.
pub fn to_half(number: f64) -> u16 {
    let sign = ((number.to_bits() >> 48) & 0x8000) as u16;
    let size = f64::from_bits(number.to_bits() & !(1 << 63));
    if size.is_nan() {
        return 0x7e00;
    }
    if size >= 65520.0 {
        return sign | 0x7c00;
    }
    let exponent = ((size.to_bits() >> 52) as i32 - 1023).max(-14);
    let steps = super::number::round_even(size * f64::from_bits((1023 - exponent + 10) as u64 * (1 << 52))) as u32;
    sign | (((exponent + 14) as u32) << 10).wrapping_add(steps) as u16
}
