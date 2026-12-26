//! Os valores do JavaScript, os objetos, e quem deita fora os que já ninguém usa.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::any::Any;

use super::bigint::Big;
use super::code::Code;
use super::index::Index;
use super::machine::{Call, Frame, Machine};
use super::names::Key;
use super::regex::Regex;
use super::text::Text;

/// Um objeto: o lugar dele no monte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ref(pub u32);

#[derive(Clone, Default)]
pub enum Value {
    #[default]
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    BigInt(Rc<Big>),
    Text(Text),
    Symbol(Key),
    Object(Ref),
    /// Um lugar vazio numa lista, ou uma variável que ainda não se fez.
    Empty,
    /// As funções que fazem de propriedade: a que lê e a que escreve.
    Accessor(Option<Ref>, Option<Ref>),
}

/// O que responde uma operação: um valor, ou o que se atirou com `throw`.
pub type Answer<T = Value> = Result<T, Value>;

impl Value {
    pub fn object(&self) -> Option<Ref> {
        if let Value::Object(object) = self { Some(*object) } else { None }
    }

    pub fn is_nothing(&self) -> bool {
        matches!(self, Value::Undefined | Value::Null)
    }

    pub fn is_undefined(&self) -> bool {
        matches!(self, Value::Undefined)
    }

    /// Conta como verdade?
    pub fn is_true(&self) -> bool {
        match self {
            Value::Undefined | Value::Null | Value::Empty => false,
            Value::Bool(yes) => *yes,
            Value::Number(number) => *number != 0.0 && !number.is_nan(),
            Value::BigInt(big) => !big.is_zero(),
            Value::Text(text) => !text.is_empty(),
            _ => true,
        }
    }
}

impl From<bool> for Value {
    fn from(yes: bool) -> Self {
        Value::Bool(yes)
    }
}

impl From<f64> for Value {
    fn from(number: f64) -> Self {
        Value::Number(number)
    }
}

impl From<usize> for Value {
    fn from(number: usize) -> Self {
        Value::Number(number as f64)
    }
}

impl From<i32> for Value {
    fn from(number: i32) -> Self {
        Value::Number(number.into())
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Value::Text(text.into())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Value::Text(text.into())
    }
}

impl From<Text> for Value {
    fn from(text: Text) -> Self {
        Value::Text(text)
    }
}

impl From<Ref> for Value {
    fn from(object: Ref) -> Self {
        Value::Object(object)
    }
}

/// `===`
pub fn same(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Undefined, Value::Undefined) | (Value::Null, Value::Null) => true,
        (Value::Bool(left), Value::Bool(right)) => left == right,
        (Value::Number(left), Value::Number(right)) => left == right,
        (Value::Text(left), Value::Text(right)) => left == right,
        (Value::BigInt(left), Value::BigInt(right)) => left == right,
        (Value::Symbol(left), Value::Symbol(right)) => left == right,
        (Value::Object(left), Value::Object(right)) => left == right,
        _ => false,
    }
}

/// Igual, mas `NaN` é igual a si próprio, como nos mapas.
pub fn same_or_nan(left: &Value, right: &Value) -> bool {
    same(left, right) || matches!((left, right), (Value::Number(left), Value::Number(right)) if left.is_nan() && right.is_nan())
}

// O que se pode fazer com uma propriedade.
pub const WRITABLE: u8 = 1;
pub const ENUMERABLE: u8 = 2;
pub const CONFIGURABLE: u8 = 4;
pub const OPEN: u8 = 7;
/// As que vêm com a linguagem não aparecem num `for in`.
pub const HIDDEN: u8 = WRITABLE | CONFIGURABLE;

#[derive(Clone)]
pub struct Property {
    pub key: Key,
    pub flags: u8,
    pub value: Value,
}

/// As propriedades de um objeto, pela ordem em que se fizeram.
#[derive(Default)]
pub struct Properties {
    all: Vec<Property>,
    /// Só a partir de umas quantas.
    index: Option<Box<Index>>,
    /// Quantas se apagaram e ainda ocupam lugar.
    gone: usize,
}

/// Até aqui, procurar uma a uma é mais rápido.
const FEW: usize = 8;

impl Properties {
    pub fn find(&self, key: Key) -> Option<usize> {
        match &self.index {
            Some(index) => index.find(key.hash(), |place| self.all[place].key == key && !matches!(self.all[place].value, Value::Empty)),
            None => self.all.iter().position(|property| property.key == key && !matches!(property.value, Value::Empty)),
        }
    }

    pub fn get(&self, key: Key) -> Option<&Property> {
        self.find(key).map(|place| &self.all[place])
    }

    pub fn get_mut(&mut self, key: Key) -> Option<&mut Property> {
        self.find(key).map(|place| &mut self.all[place])
    }

    pub fn set(&mut self, key: Key, value: Value, flags: u8) {
        if let Some(property) = self.get_mut(key) {
            (property.value, property.flags) = (value, flags);
            return;
        }
        self.all.push(Property { key, flags, value });
        let place = self.all.len() - 1;
        let is_full = match &mut self.index {
            Some(index) => !index.insert(key.hash(), place),
            None => self.all.len() > FEW,
        };
        if is_full {
            self.rebuild();
        }
    }

    fn rebuild(&mut self) {
        if self.gone > 0 {
            self.all.retain(|property| !matches!(property.value, Value::Empty));
            self.gone = 0;
        }
        self.index = None;
        if self.all.len() > FEW {
            let mut index = Box::<Index>::default();
            index.rebuild(self.all.len(), self.all.iter().enumerate().map(|(place, property)| (property.key.hash(), place)));
            self.index = Some(index);
        }
    }

    pub fn remove(&mut self, key: Key) {
        let Some(place) = self.find(key) else { return };
        if self.index.is_none() {
            self.all.remove(place);
            return;
        }
        self.all[place].value = Value::Empty;
        self.gone += 1;
        if self.gone > 16 && self.gone * 2 > self.all.len() {
            self.rebuild();
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Property> {
        self.all.iter().filter(|property| !matches!(property.value, Value::Empty))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Property> {
        self.all.iter_mut()
    }
}

pub type Native = fn(&mut Machine, &Call) -> Answer;

/// Uma função escrita no programa, com o que ela usa de fora.
pub struct Closure {
    pub code: Rc<Code>,
    pub outside: Rc<[Ref]>,
    /// Onde `super` vai procurar.
    pub home: Option<Ref>,
    /// Nas classes, a função que põe os campos em cada objeto novo.
    pub fields: Option<Ref>,
}

/// Um mapa ou um conjunto, pela ordem em que se pôs cada coisa.
#[derive(Default)]
pub struct Table {
    pub all: Vec<(Value, Value)>,
    index: Index,
    pub count: usize,
}

impl Table {
    fn hash(key: &Value) -> u32 {
        match key {
            Value::Number(number) => super::index::scramble((number + 0.0).to_bits()),
            Value::Text(text) => text.hash(),
            Value::BigInt(big) => big.low() as u32 ^ 0x1111,
            Value::Object(object) => object.0 ^ 0x5555,
            Value::Symbol(key) => key.hash() ^ 0x3333,
            Value::Bool(yes) => 1 + u32::from(*yes),
            _ => 0,
        }
    }

    pub fn find(&self, key: &Value) -> Option<usize> {
        self.index.find(Self::hash(key), |place| same_or_nan(&self.all[place].0, key))
    }

    pub fn get(&self, key: &Value) -> Option<&Value> {
        self.find(key).map(|place| &self.all[place].1)
    }

    pub fn set(&mut self, key: Value, value: Value) {
        if let Some(place) = self.find(&key) {
            self.all[place].1 = value;
            return;
        }
        let hash = Self::hash(&key);
        self.all.push((key, value));
        self.count += 1;
        if !self.index.insert(hash, self.all.len() - 1) {
            self.reindex();
        }
    }

    fn reindex(&mut self) {
        let live = self.all.iter().enumerate().filter(|(_, (key, _))| !matches!(key, Value::Empty));
        self.index.rebuild(self.count, live.map(|(place, (key, _))| (Self::hash(key), place)));
    }

    /// O lugar fica vazio: quem anda a percorrer isto não se pode perder.
    pub fn remove(&mut self, key: &Value) -> bool {
        let Some(place) = self.find(key) else { return false };
        self.all[place] = (Value::Empty, Value::Undefined);
        self.count -= 1;
        if self.count == 0 {
            self.index.clear();
        }
        true
    }

    pub fn clear(&mut self) {
        self.all.iter_mut().for_each(|pair| *pair = (Value::Empty, Value::Undefined));
        self.count = 0;
        self.index.clear();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Walk {
    Keys,
    Values,
    Entries,
}

/// O que um iterador percorre.
pub enum Over {
    List(Value),
    Text(Text),
    Table(Ref),
    /// Nomes já juntos, os de um `for in`, com o objeto de onde vieram.
    Names(Vec<Key>, Ref),
    Matches { regex: Ref, text: Text, is_global: bool },
    Done,
}

/// Uma função parada a meio, com o que tinha na pilha.
pub struct Paused {
    pub frame: Frame,
    pub stack: Vec<Value>,
}

pub enum Generator {
    Paused(Box<Paused>),
    Running,
    Done,
}

#[derive(Clone)]
pub enum State {
    Pending,
    Kept(Value),
    Broken(Value),
}

/// Alguém à espera de uma promessa.
pub enum Waiter {
    /// `then`: o que chamar, e a promessa que ele devolveu.
    Then { kept: Value, broken: Value, next: Option<Ref> },
    /// Uma função `async` parada num `await`.
    Function(Ref),
}

pub struct Promise {
    pub state: State,
    pub waiting: Vec<Waiter>,
    /// Alguém trata do que corra mal.
    pub is_handled: bool,
}

/// Uma função `async` a meio.
pub struct Task {
    pub state: Generator,
    pub promise: Ref,
    /// Num gerador `async`, o que já lhe pediram e a promessa que se deu por cada pedido.
    pub requests: Option<VecDeque<(Resume, Value, Ref)>>,
}

/// Como se continua uma função que estava parada.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Resume {
    Next,
    Throw,
    Return,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    Int8,
    Uint8,
    Clamped,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Float32,
    Float64,
    Float16,
    BigInt64,
    BigUint64,
}

pub enum Class {
    Plain,
    Array(Vec<Value>),
    Closure(Closure),
    Native { function: Native, data: Vec<Value>, name: Key, length: u8, is_constructor: bool },
    Bound { target: Ref, this: Value, arguments: Vec<Value> },
    Error,
    /// `new Number(1)` e companhia.
    Boxed(Value),
    Date(f64),
    Regex(Rc<Regex>),
    Map(Table),
    Set(Table),
    WeakMap(Table),
    WeakSet(Table),
    Iterator { over: Over, at: usize, walk: Walk },
    Generator(Generator),
    Async(Box<Task>),
    Promise(Box<Promise>),
    Proxy { target: Ref, handler: Ref },
    Buffer(Vec<u8>),
    View { buffer: Ref, kind: Number, start: usize, len: usize },
    /// Uma variável que uma função lá dentro também usa.
    Cell(Value),
    /// Algo da página, pelo número que quem trata dela lhe deu.
    Host { kind: u8, id: usize },
    /// Uma coisa feita em Rust que só vive enquanto alguém lhe pegar.
    Held(Rc<dyn Any>),
}

pub struct Object {
    pub class: Class,
    pub parent: Option<Ref>,
    pub properties: Properties,
    /// Já não se lhe pode juntar nada.
    pub is_closed: bool,
    /// Nas listas: as posições também já não mudam.
    pub is_frozen: bool,
    /// Uma função que ainda não fez o seu `name`, `length` e `prototype`: quase nunca se usam.
    pub is_lazy: bool,
}

/// Todos os objetos.
#[derive(Default)]
pub struct Heap {
    all: Vec<Option<Box<Object>>>,
    marks: Vec<bool>,
    free: Vec<u32>,
    /// Quantos se fizeram desde a última limpeza, e a partir de quantos vale a pena outra.
    pub fresh: usize,
    pub limit: usize,
    waiting: Vec<Ref>,
}

const FIRST_LIMIT: usize = 100_000;

impl Heap {
    pub fn new() -> Self {
        Self { limit: FIRST_LIMIT, ..Self::default() }
    }

    pub fn add(&mut self, class: Class, parent: Option<Ref>) -> Ref {
        let object = Box::new(Object { is_lazy: matches!(class, Class::Closure(_) | Class::Native { .. }), class, parent, properties: Properties::default(), is_closed: false, is_frozen: false });
        self.fresh += 1;
        if let Some(place) = self.free.pop() {
            self.all[place as usize] = Some(object);
            return Ref(place);
        }
        self.all.push(Some(object));
        self.marks.push(false);
        Ref(self.all.len() as u32 - 1)
    }

    pub fn count(&self) -> usize {
        self.all.len() - self.free.len()
    }

    pub fn mark(&mut self, object: Ref) {
        if !core::mem::replace(&mut self.marks[object.0 as usize], true) {
            self.waiting.push(object);
        }
    }

    pub fn mark_value(&mut self, value: &Value) {
        match value {
            Value::Object(object) => self.mark(*object),
            Value::Accessor(get, set) => get.iter().chain(set).for_each(|object| self.mark(*object)),
            _ => {}
        }
    }

    pub fn mark_all(&mut self, values: &[Value]) {
        values.iter().for_each(|value| self.mark_value(value));
    }

    /// Segue tudo o que os marcados alcançam.
    pub fn follow(&mut self) {
        while let Some(object) = self.waiting.pop() {
            // Sai do monte enquanto se olha para ele, para se poder marcar os outros.
            let Some(inside) = self.all[object.0 as usize].take() else { continue };
            inside.parent.iter().for_each(|parent| self.mark(*parent));
            inside.properties.all.iter().for_each(|property| self.mark_value(&property.value));
            self.mark_class(&inside.class);
            self.all[object.0 as usize] = Some(inside);
        }
    }

    fn mark_table(&mut self, table: &Table) {
        for (key, value) in &table.all {
            self.mark_value(key);
            self.mark_value(value);
        }
    }

    fn mark_generator(&mut self, generator: &Generator) {
        if let Generator::Paused(paused) = generator {
            self.mark_all(&paused.stack);
            self.mark_value(&paused.frame.this);
            self.mark_value(&paused.frame.target);
            self.mark(paused.frame.function);
        }
    }

    fn mark_class(&mut self, class: &Class) {
        match class {
            Class::Plain | Class::Error | Class::Date(_) | Class::Regex(_) | Class::Buffer(_) | Class::Host { .. } | Class::Held(_) => {}
            Class::Array(items) | Class::Native { data: items, .. } => self.mark_all(items),
            Class::Closure(closure) => closure.outside.iter().chain(&closure.home).chain(&closure.fields).for_each(|object| self.mark(*object)),
            Class::Bound { target, this, arguments } => {
                self.mark(*target);
                self.mark_value(this);
                self.mark_all(arguments);
            }
            Class::Boxed(value) | Class::Cell(value) => self.mark_value(value),
            // Os fracos seguram tudo na mesma: só se perde alguma memória.
            Class::Map(table) | Class::Set(table) | Class::WeakMap(table) | Class::WeakSet(table) => self.mark_table(table),
            Class::Iterator { over, .. } => match over {
                Over::List(list) => self.mark_value(list),
                Over::Table(object) | Over::Names(_, object) | Over::Matches { regex: object, .. } => self.mark(*object),
                Over::Text(_) | Over::Done => {}
            },
            Class::Generator(generator) => self.mark_generator(generator),
            Class::Async(task) => {
                self.mark_generator(&task.state);
                self.mark(task.promise);
                for (_, value, promise) in task.requests.iter().flatten() {
                    self.mark_value(value);
                    self.mark(*promise);
                }
            }
            Class::Promise(promise) => {
                if let State::Kept(value) | State::Broken(value) = &promise.state {
                    self.mark_value(value);
                }
                promise.waiting.iter().for_each(|waiter| self.mark_waiter(waiter));
            }
            Class::Proxy { target, handler } => [target, handler].into_iter().for_each(|object| self.mark(*object)),
            Class::View { buffer, .. } => self.mark(*buffer),
        }
    }

    pub fn mark_waiter(&mut self, waiter: &Waiter) {
        match waiter {
            Waiter::Then { kept, broken, next } => {
                self.mark_value(kept);
                self.mark_value(broken);
                next.iter().for_each(|next| self.mark(*next));
            }
            Waiter::Function(function) => self.mark(*function),
        }
    }

    /// Deita fora o que não ficou marcado.
    pub fn sweep(&mut self) {
        for (place, mark) in self.marks.iter_mut().enumerate() {
            if !core::mem::take(mark) && self.all[place].take().is_some() {
                self.free.push(place as u32);
            }
        }
        self.fresh = 0;
        self.limit = self.count().max(FIRST_LIMIT);
    }
}

impl core::ops::Index<Ref> for Heap {
    type Output = Object;

    fn index(&self, object: Ref) -> &Object {
        self.all[object.0 as usize].as_deref().expect("objeto deitado fora")
    }
}

impl core::ops::IndexMut<Ref> for Heap {
    fn index_mut(&mut self, object: Ref) -> &mut Object {
        self.all[object.0 as usize].as_deref_mut().expect("objeto deitado fora")
    }
}
