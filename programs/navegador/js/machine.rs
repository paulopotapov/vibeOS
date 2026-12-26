//! Corre as instruções.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::any::Any;

use super::bigint::{Big, Work};
use super::convert::Hint;
use super::code::{Code, Constant, Failure, Op};
use super::compiler;
use super::modules::Module;
use super::names::{self, Key, Names};
use super::objects::Hooks;
use super::regex::Regex;
use super::text::{Builder, Text};
use super::tree::Sort;
use super::value::*;

/// Porque é que se está a correr uma função.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Normal,
    /// Com `new`: quem não devolver um objeto devolve o `this`.
    Construct,
}

#[derive(Clone, Copy)]
enum Trap {
    /// Onde continua o programa, e se também é para um `return` que vem de fora.
    Catch(u32, bool),
    /// Um iterador que é preciso avisar.
    Close(u32),
}

#[derive(Clone, Copy)]
pub struct Handler {
    trap: Trap,
    /// Quantos valores havia na pilha, a contar da base.
    height: u32,
}

/// Uma função a correr.
pub struct Frame {
    pub code: Rc<Code>,
    pub function: Ref,
    pub this: Value,
    /// O `new.target`.
    pub target: Value,
    pub handlers: Vec<Handler>,
    pub pc: usize,
    pub base: usize,
    pub role: Role,
    /// Quando acabar, volta-se ao Rust.
    pub is_last: bool,
}

/// Uma chamada a uma função do Rust. Os argumentos ficam na pilha.
#[derive(Clone, Copy)]
pub struct Call {
    pub base: usize,
    pub count: usize,
    /// Com `new`, a função com que se chamou.
    pub target: Option<Ref>,
    pub function: Ref,
}

/// Como parou uma função.
pub enum Outcome {
    Return(Value),
    Yield(Value),
    Await(Value),
}

/// Algo para fazer logo que o programa pare.
pub enum Job {
    Wake { waiter: Waiter, is_broken: bool, value: Value },
    /// Uma promessa que se resolveu com outra coisa que tem `then`.
    Follow { promise: Ref, target: Value, then: Value },
    Call { function: Value, arguments: Vec<Value> },
}

/// Os objetos de onde os outros herdam.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(usize)]
pub enum Proto {
    Object,
    Function,
    Array,
    Text,
    Number,
    Bool,
    Symbol,
    BigInt,
    Error,
    TypeError,
    RangeError,
    SyntaxError,
    ReferenceError,
    UriError,
    EvalError,
    AggregateError,
    Promise,
    Regex,
    Date,
    Map,
    Set,
    WeakMap,
    WeakSet,
    Iterator,
    ListIterator,
    Generator,
    AsyncGenerator,
    AsyncFunction,
    GeneratorFunction,
    AsyncGeneratorFunction,
    Buffer,
    View,
    /// O primeiro dos nove tipos de números; os outros vêm a seguir.
    Int8,
    Last = Proto::Int8 as usize + 12,
}

pub struct Machine {
    pub names: Names,
    pub heap: Heap,
    pub stack: Vec<Value>,
    pub frames: Vec<Frame>,
    /// Os objetos feitos há pouco, que talvez ainda não estejam presos a nada.
    pub temps: Vec<Ref>,
    pub global: Ref,
    /// Os `let`, `const` e `class` de fora das funções.
    pub lexical: Properties,
    pub known: [Ref; Proto::Last as usize],
    /// A função que percorre as listas: se ninguém lhe mexeu, há um atalho.
    pub list_values: Ref,
    /// O `then` das promessas, idem.
    pub promise_then: Ref,
    /// O que quem usa isto quer guardar.
    pub roots: Vec<Value>,
    pub jobs: VecDeque<Job>,
    pub modules: Vec<Module>,
    pub host: Option<Box<dyn Any>>,
    pub host_hooks: Option<Hooks>,
    /// Como se arranja um módulo com `import()`.
    pub importer: Option<fn(&mut Machine, Text, &Rc<Code>) -> Answer>,
    /// O valor de um `return` que está a sair de um gerador.
    pub returning: Value,
    templates: Vec<(Rc<Code>, u32, Ref)>,
    /// Os textos que o `typeof` já respondeu, para não se fazer um de cada vez.
    kinds: Vec<(&'static str, Text)>,
    /// Abaixo deste endereço já não há pilha do processador que chegue.
    pub floor: usize,
    /// Quantos bytes o programa ainda pode pedir, e quantos nunca se gastam.
    pub spare: fn() -> usize,
    pub reserve: usize,
    /// Pergunta de vez em quando se é para parar.
    pub watch: Option<fn() -> bool>,
    pub ticks: u32,
    pub is_stopped: bool,
    /// Promessas que correram mal sem ninguém a tratar disso, e o que se diz delas.
    pub unhandled: Vec<Ref>,
    /// Quem quer saber delas, com a promessa e a razão. Tem de estar em `roots`.
    pub refused: Value,
    pub complaints: Vec<String>,
    /// As listas que se estão a passar a texto.
    pub joining: Vec<Ref>,
    pub symbols: Vec<(Text, Key)>,
    /// Os milésimos de segundo desde 1970, e os segundos de lá passados para a hora daqui.
    pub clock: fn() -> f64,
    pub zone: fn(u64) -> u64,
    /// As expressões regulares já feitas: as páginas fazem as mesmas muitas vezes.
    pub regexes: Vec<Rc<Regex>>,
    /// O último texto em que uma expressão regular procurou, já em bocados de 16 bits.
    pub searched: Option<(Text, Rc<Vec<u16>>)>,
    /// O estado dos números ao calhas.
    pub random: u64,
    /// O que usa de fora uma função que não usa nada: partilhado, para não se pedir memória.
    no_outside: Rc<[Ref]>,
}

const MOST_FRAMES: usize = 7000;
/// Quanta pilha tem de sobrar para se ler e compilar uma função.
const COMPILING_STACK: usize = 128 << 10;
/// De quantas em quantas voltas se pergunta se é para parar.
const TICKS: u32 = 20_000;
/// A memória que tem de sobrar para o resto do Navegador: um `Vec` que dobra pede muita de uma vez.
pub const MEMORY_RESERVE: usize = 48 << 20;

impl Machine {
    /// Uma máquina sem nada lá dentro; `library::new` faz uma completa.
    pub fn bare(floor: usize) -> Self {
        let mut heap = Heap::new();
        let object = heap.add(Class::Plain, None);
        Self {
            names: Names::new(),
            heap,
            stack: Vec::with_capacity(1024),
            frames: Vec::new(),
            temps: Vec::new(),
            global: object,
            lexical: Properties::default(),
            known: [object; Proto::Last as usize],
            list_values: object,
            promise_then: object,
            roots: Vec::new(),
            jobs: VecDeque::new(),
            modules: Vec::new(),
            host: None,
            host_hooks: None,
            importer: None,
            returning: Value::Undefined,
            templates: Vec::new(),
            kinds: Vec::new(),
            floor,
            watch: None,
            spare: || usize::MAX,
            reserve: MEMORY_RESERVE,
            ticks: 0,
            is_stopped: false,
            unhandled: Vec::new(),
            refused: Value::Undefined,
            complaints: Vec::new(),
            joining: Vec::new(),
            symbols: Vec::new(),
            clock: || 0.0,
            zone: |seconds| seconds,
            regexes: Vec::new(),
            searched: None,
            random: 0x9e37_79b9_7f4a_7c15,
            no_outside: Rc::from([]),
        }
    }

    pub fn proto(&self, proto: Proto) -> Ref {
        self.known[proto as usize]
    }

    // Fazer objetos.

    pub fn add(&mut self, class: Class, parent: Ref) -> Ref {
        let object = self.heap.add(class, Some(parent));
        self.temps.push(object);
        object
    }

    pub fn object(&mut self) -> Ref {
        self.add(Class::Plain, self.proto(Proto::Object))
    }

    pub fn list(&mut self, items: Vec<Value>) -> Ref {
        self.heap.fresh += items.len() / 8;
        self.add(Class::Array(items), self.proto(Proto::Array))
    }

    pub fn cell(&mut self, value: Value) -> Ref {
        self.add(Class::Cell(value), self.known[0])
    }

    pub fn native(&mut self, name: Key, length: u8, function: Native, data: Vec<Value>) -> Ref {
        self.add(Class::Native { function, data, name, length, is_constructor: false }, self.proto(Proto::Function))
    }

    /// Uma função que responde com o que guardou.
    pub fn quick(&mut self, function: Native, data: Vec<Value>) -> Value {
        self.native(names::EMPTY, 1, function, data).into()
    }

    // O lixo.

    /// Deita fora tudo o que já ninguém alcança.
    pub fn collect(&mut self) {
        let heap = &mut self.heap;
        heap.mark_all(&self.stack);
        heap.mark_all(&self.roots);
        heap.mark_value(&self.returning);
        for frame in &self.frames {
            heap.mark(frame.function);
            heap.mark_value(&frame.this);
            heap.mark_value(&frame.target);
        }
        let one_by_one = [self.global, self.list_values, self.promise_then];
        one_by_one.iter().chain(&self.temps).chain(&self.unhandled).chain(&self.known).for_each(|object| heap.mark(*object));
        self.lexical.iter().for_each(|property| heap.mark_value(&property.value));
        self.templates.iter().for_each(|(_, _, object)| heap.mark(*object));
        for job in &self.jobs {
            match job {
                Job::Wake { waiter, value, .. } => {
                    heap.mark_waiter(waiter);
                    heap.mark_value(value);
                }
                Job::Follow { promise, target, then } => {
                    heap.mark(*promise);
                    heap.mark_value(target);
                    heap.mark_value(then);
                }
                Job::Call { function, arguments } => {
                    heap.mark_value(function);
                    heap.mark_all(arguments);
                }
            }
        }
        self.modules.iter().for_each(|module| module.mark(heap));
        heap.follow();
        heap.sweep();
    }

    /// Um sítio onde tudo o que está vivo está à vista.
    fn rest(&mut self, mark: usize) -> Answer<()> {
        self.temps.truncate(mark);
        if self.heap.fresh > self.heap.limit || self.is_short() {
            self.collect();
            // Nem deitando o lixo fora: a página pára antes de o programa morrer sem memória.
            if self.is_short() {
                self.is_stopped = true;
            }
        }
        self.ticks += 1;
        if self.ticks > TICKS {
            self.ticks = 0;
            if self.watch.is_some_and(|watch| watch()) {
                self.is_stopped = true;
            }
        }
        if self.is_stopped {
            return Err(Value::Undefined);
        }
        Ok(())
    }

    fn is_short(&self) -> bool {
        (self.spare)() < self.reserve
    }

    /// Antes de pedir muito de uma vez: um `RangeError` em vez de o programa morrer.
    /// Diz-lhe como saber quanta memória há. Numa máquina pequena não se guarda tanta, ou nada corria.
    pub fn watch_memory(&mut self, spare: fn() -> usize) {
        (self.spare, self.reserve) = (spare, MEMORY_RESERVE.min(spare() / 6));
    }

    pub fn room(&mut self, bytes: usize) -> Answer<()> {
        if bytes > 64 << 10 && (self.spare)().saturating_sub(self.reserve) < bytes {
            return Err(self.range_error("Out of memory"));
        }
        Ok(())
    }

    // Chamar.

    pub fn this(&self, call: &Call) -> Value {
        self.stack[call.base - 1].clone()
    }

    pub fn argument(&self, call: &Call, at: usize) -> Value {
        if at < call.count { self.stack[call.base + at].clone() } else { Value::Undefined }
    }

    pub fn arguments(&self, call: &Call) -> Vec<Value> {
        self.stack[call.base..call.base + call.count].to_vec()
    }

    /// O que a função guardou quando foi feita.
    pub fn data(&self, call: &Call, at: usize) -> Value {
        match &self.heap[call.function].class {
            Class::Native { data, .. } => data.get(at).cloned().unwrap_or_default(),
            _ => Value::Undefined,
        }
    }

    fn is_too_deep(&self) -> bool {
        let here = 0u8;
        (&raw const here as usize) < self.floor || self.frames.len() > MOST_FRAMES
    }

    pub fn call(&mut self, function: &Value, this: &Value, arguments: &[Value]) -> Answer {
        let height = self.stack.len();
        self.stack.push(function.clone());
        self.stack.push(this.clone());
        self.stack.extend_from_slice(arguments);
        self.finish_call(height, arguments.len(), None)
    }

    pub fn construct(&mut self, function: Ref, arguments: &[Value], target: Ref) -> Answer {
        let height = self.stack.len();
        self.stack.push(function.into());
        self.stack.push(target.into());
        self.stack.extend_from_slice(arguments);
        self.finish_call(height, arguments.len(), Some(target))
    }

    fn finish_call(&mut self, height: usize, count: usize, target: Option<Ref>) -> Answer {
        let frames = self.frames.len();
        let result = match self.enter(count, target, true) {
            Ok(true) => self.run().map(|outcome| match outcome {
                Outcome::Return(value) | Outcome::Yield(value) | Outcome::Await(value) => value,
            }),
            Ok(false) => Ok(self.stack.pop().unwrap_or_default()),
            Err(thrown) => Err(thrown),
        };
        self.frames.truncate(frames);
        self.stack.truncate(height);
        if let Ok(Value::Object(object)) | Err(Value::Object(object)) = &result {
            self.temps.push(*object);
        }
        result
    }

    /// Chama o que está na pilha: `[função, this, argumentos...]`. Verdadeiro se ficou uma função
    /// à espera de correr; falso se já está feito e o resultado ficou na pilha.
    fn enter(&mut self, count: usize, target: Option<Ref>, is_last: bool) -> Answer<bool> {
        let base = self.stack.len() - count;
        let Value::Object(function) = self.stack[base - 2] else { return Err(self.not_function(base, target.is_some())) };
        match &self.heap[function].class {
            Class::Closure(closure) => {
                let mut code = closure.code.clone();
                if code.lazy.is_some() {
                    code = self.compile_late(function, &code)?;
                }
                let Class::Closure(closure) = &self.heap[function].class else { return Err(self.not_function(base, false)) };
                if let Some(target) = target {
                    let can = !code.is_async && !code.is_generator && matches!(code.sort, Sort::Normal | Sort::Constructor | Sort::Derived);
                    if !can {
                        return Err(self.not_function(base, true));
                    }
                    let fields = closure.fields;
                    let this = if code.sort == Sort::Derived {
                        Value::Empty
                    } else {
                        let parent = self.proto_of(target, Proto::Object)?;
                        let this = Value::from(self.add(Class::Plain, parent));
                        if let Some(fields) = fields {
                            self.init_fields(fields, &this)?;
                        }
                        this
                    };
                    self.push_frame(code, function, base, this, target.into(), Role::Construct, is_last)?;
                    return Ok(true);
                }
                if code.is_class {
                    let name = self.names.text(code.name).show();
                    return Err(self.type_error(format!("Class constructor {name} cannot be invoked without 'new'")));
                }
                let mut this = self.stack[base - 1].clone();
                if !code.is_strict && this.is_nothing() {
                    this = self.global.into();
                }
                let is_plain = !code.is_generator && !code.is_async;
                let (is_async, is_generator) = (code.is_async, code.is_generator);
                self.push_frame(code, function, base, this, Value::Undefined, Role::Normal, is_last || !is_plain)?;
                if is_plain {
                    return Ok(true);
                }
                let result = if is_generator { self.new_generator(function, is_async)? } else { self.start_async() };
                self.stack.truncate(base - 2);
                self.stack.push(result);
                Ok(false)
            }
            Class::Native { function: native, is_constructor, .. } => {
                let native = *native;
                if target.is_some() && !is_constructor {
                    return Err(self.not_function(base, true));
                }
                if self.is_too_deep() {
                    return Err(self.too_deep());
                }
                let mark = self.temps.len();
                let result = native(self, &Call { base, count, target, function })?;
                self.temps.truncate(mark);
                self.stack.truncate(base - 2);
                self.stack.push(result);
                Ok(false)
            }
            Class::Bound { target: inside, this, arguments } => {
                let (inside, this, arguments) = (*inside, this.clone(), arguments.clone());
                let more = arguments.len();
                self.stack[base - 2] = inside.into();
                self.stack.splice(base..base, arguments);
                let target = target.map(|target| if target == function { inside } else { target });
                self.stack[base - 1] = target.map_or(this, Value::from);
                self.enter(count + more, target, is_last)
            }
            Class::Proxy { target: inside, handler } => {
                let (inside, handler) = (*inside, *handler);
                let arguments = self.stack[base..].to_vec();
                let this = self.stack[base - 1].clone();
                let trap = self.get(handler, if target.is_some() { names::CONSTRUCT } else { names::APPLY })?;
                let result = match (trap.is_nothing(), target) {
                    (true, None) => self.call(&inside.into(), &this, &arguments)?,
                    (true, Some(target)) => self.construct(inside, &arguments, if target == function { inside } else { target })?,
                    (false, None) => {
                        let list = self.list(arguments);
                        self.call(&trap, &handler.into(), &[inside.into(), this, list.into()])?
                    }
                    (false, Some(target)) => {
                        let list = self.list(arguments);
                        self.call(&trap, &handler.into(), &[inside.into(), list.into(), target.into()])?
                    }
                };
                self.stack.truncate(base - 2);
                self.stack.push(result);
                Ok(false)
            }
            _ => Err(self.not_function(base, target.is_some())),
        }
    }

    /// Compila a função na primeira vez que a chamam, e ela fica já com o que saiu.
    fn compile_late(&mut self, function: Ref, stub: &Rc<Code>) -> Answer<Rc<Code>> {
        let code = match stub.real.get() {
            Some(code) => code.clone(),
            None => {
                // Ler precisa de bastante pilha do processador, mais do que uma chamada.
                let here = 0u8;
                if (&raw const here as usize) < self.floor.saturating_add(COMPILING_STACK) {
                    return Err(self.too_deep());
                }
                let is_module = self.modules.iter().any(|module| module.address == stub.source.name);
                let code = compiler::compile_lazy(stub, &mut self.names, is_module).map_err(|text| self.error(Proto::SyntaxError, text))?;
                stub.real.get_or_init(|| code).clone()
            }
        };
        if let Class::Closure(closure) = &mut self.heap[function].class {
            closure.code = code.clone();
        }
        Ok(code)
    }

    fn too_deep(&mut self) -> Value {
        self.error(Proto::RangeError, "Maximum call stack size exceeded")
    }

    /// A queixa de quando se chama algo que não é uma função.
    fn not_function(&mut self, base: usize, is_new: bool) -> Value {
        let name = self.frames.last().and_then(|frame| {
            let place = frame.code.calls.binary_search_by_key(&(frame.pc as u32), |(at, _)| *at).ok()?;
            let names = &frame.code.calls[place].1;
            Some(names.iter().map(|name| self.names.text(*name).show().trim_start_matches(names::PRIVATE).into()).collect::<Vec<String>>().join("."))
        });
        let name = name.unwrap_or_else(|| self.preview(&self.stack[base - 2]));
        self.type_error(format!("{name} is not a {}", if is_new { "constructor" } else { "function" }))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_frame(&mut self, code: Rc<Code>, function: Ref, base: usize, this: Value, target: Value, role: Role, is_last: bool) -> Answer<()> {
        if self.is_too_deep() {
            return Err(self.too_deep());
        }
        let params = code.params as usize;
        let given = self.stack.len() - base;
        let arguments = code.arguments.map(|slot| {
            let list = self.list(self.stack[base..].to_vec());
            // Parece uma lista mas não é: `arguments` não tem `map` nem `forEach`.
            self.heap[list].parent = Some(self.proto(Proto::Object));
            let values = self.list_values;
            self.heap[list].properties.set(names::ITERATOR, values.into(), HIDDEN);
            self.heap[list].properties.set(names::TO_STRING_TAG, "Arguments".into(), HIDDEN);
            if !code.is_strict {
                self.heap[list].properties.set(names::CALLEE, function.into(), HIDDEN);
            }
            (slot, list)
        });
        let rest = code.rest.map(|slot| {
            let from = self.stack.len().min(base + params);
            let items = self.stack[from..].to_vec();
            (slot, self.list(items))
        });
        if given > params {
            self.stack.truncate(base + params);
        }
        self.stack.resize(base + code.locals as usize, Value::Undefined);
        for (slot, list) in arguments.into_iter().chain(rest) {
            self.stack[base + slot as usize] = list.into();
        }
        self.frames.push(Frame { code, function, this, target, handlers: Vec::new(), pc: 0, base, role, is_last });
        Ok(())
    }

    /// De onde herda o que `target` faz com `new`.
    pub fn proto_of(&mut self, target: Ref, otherwise: Proto) -> Answer<Ref> {
        let parent = self.get(target, names::PROTOTYPE)?;
        Ok(parent.object().unwrap_or_else(|| self.proto(otherwise)))
    }

    // Correr.

    /// Corre a função de cima até ela acabar ou parar.
    pub fn run(&mut self) -> Answer<Outcome> {
        let depth = self.frames.len();
        let mark = self.temps.len();
        // Quem chama daqui sem ciclos (um `map`, um `from`) também tem de ver a memória.
        if self.is_short() {
            if let Err(thrown) = self.rest(mark) {
                self.unwind(thrown, depth)?;
            }
        }
        loop {
            match self.steps(mark) {
                Ok(outcome) => {
                    self.temps.truncate(mark);
                    return Ok(outcome);
                }
                Err(thrown) => self.unwind(thrown, depth)?,
            }
        }
    }

    /// Continua a função de cima como se isto se tivesse atirado onde ela parou.
    pub fn run_throwing(&mut self, thrown: Value) -> Answer<Outcome> {
        self.unwind(thrown, self.frames.len())?;
        self.run()
    }

    /// Procura quem apanhe isto. `depth` é a última função que é da nossa conta.
    fn unwind(&mut self, mut thrown: Value, depth: usize) -> Answer<()> {
        while self.frames.len() >= depth {
            let Some(frame) = self.frames.last_mut() else { break };
            let base = frame.base;
            while let Some(handler) = if self.is_stopped { None } else { frame.handlers.pop() } {
                let height = base + handler.height as usize;
                match handler.trap {
                    Trap::Catch(_, false) if matches!(thrown, Value::Empty) => {}
                    Trap::Catch(target, _) => {
                        frame.pc = target as usize;
                        self.stack.truncate(height);
                        self.stack.push(thrown);
                        return Ok(());
                    }
                    Trap::Close(slot) => {
                        let iterator = self.stack[base + slot as usize].clone();
                        self.stack.push(thrown);
                        // O que correr mal a fechar não interessa: já há uma queixa melhor.
                        let _ = self.close_iterator(&iterator);
                        thrown = self.stack.pop().unwrap_or_default();
                        return self.unwind(thrown, depth);
                    }
                }
            }
            self.frames.pop();
            self.stack.truncate(base - 2);
        }
        Err(thrown)
    }

    fn pop(&mut self) -> Value {
        self.stack.pop().unwrap_or_default()
    }

    /// Troca os `count` valores de cima por este.
    fn replace(&mut self, count: usize, value: Value) {
        let height = self.stack.len() - count;
        self.stack.truncate(height);
        self.stack.push(value);
    }

    fn top(&self) -> &Value {
        &self.stack[self.stack.len() - 1]
    }

    /// O que está `depth` valores abaixo do de cima.
    fn under(&self, depth: usize) -> Value {
        self.stack[self.stack.len() - 1 - depth].clone()
    }

    fn cell_value(&self, cell: &Value) -> Value {
        match cell {
            Value::Object(cell) => match &self.heap[*cell].class {
                Class::Cell(value) => value.clone(),
                _ => Value::Object(*cell),
            },
            value => value.clone(),
        }
    }

    fn set_cell(&mut self, cell: &Value, value: Value) {
        if let Value::Object(cell) = cell {
            if let Class::Cell(place) = &mut self.heap[*cell].class {
                *place = value;
            }
        }
    }

    fn not_ready(&mut self, name: Key) -> Value {
        if name == names::THIS {
            return self.error(Proto::ReferenceError, "Must call super constructor in derived class before accessing 'this' or returning from derived constructor");
        }
        let name = self.names.text(name).show();
        self.error(Proto::ReferenceError, format!("Cannot access '{name}' before initialization"))
    }

    fn push_handler(&mut self, trap: Trap) {
        let height = self.stack.len();
        if let Some(frame) = self.frames.last_mut() {
            frame.handlers.push(Handler { trap, height: (height - frame.base) as u32 });
        }
    }

    /// O coração: uma instrução de cada vez, até acabar, parar ou correr mal.
    fn steps(&mut self, mark: usize) -> Answer<Outcome> {
        let Some(frame) = self.frames.last() else { return Ok(Outcome::Return(Value::Undefined)) };
        let mut code = frame.code.clone();
        let (mut pc, mut base) = (frame.pc, frame.base);
        let mut outside = self.outside(frame.function);
        // Muda para a função que ficou em cima.
        macro_rules! switch {
            () => {
                if let Some(frame) = self.frames.last() {
                    code = frame.code.clone();
                    (pc, base) = (frame.pc, frame.base);
                    outside = self.outside(frame.function);
                }
            };
        }
        macro_rules! save {
            () => {
                if let Some(frame) = self.frames.last_mut() {
                    frame.pc = pc;
                }
            };
        }
        // Uma conta com dois números, ou o caminho mais demorado para tudo o resto.
        macro_rules! numbers {
            ($work:expr, $slow:expr) => {{
                let height = self.stack.len();
                let result = match (&self.stack[height - 2], &self.stack[height - 1]) {
                    (Value::Number(left), Value::Number(right)) => Value::from($work(*left, *right)),
                    (left, right) => {
                        let (left, right) = (left.clone(), right.clone());
                        save!();
                        $slow(self, &left, &right)?
                    }
                };
                // `pop` fica em linha; `truncate` chamava uma função por cada conta.
                self.stack.pop();
                self.stack[height - 2] = result;
            }};
        }
        macro_rules! whole {
            ($kind:expr, $work:expr) => {
                numbers!(|left, right| f64::from($work(to_int32(left), to_int32(right))), |machine: &mut Self, left: &Value, right: &Value| machine.bits(left, right, $kind, $work))
            };
        }
        macro_rules! compare {
            ($work:expr, $order:expr) => {
                numbers!($work, |machine: &mut Self, left: &Value, right: &Value| machine.compare(left, right).map(|order| Value::from(order.is_some_and($order))))
            };
        }
        macro_rules! jump_if {
            ($target:expr, $test:expr) => {
                if $test {
                    pc = $target as usize;
                } else {
                    self.stack.pop();
                }
            };
        }
        loop {
            let op = code.ops[pc];
            pc += 1;
            match op {
                Op::Undefined => self.stack.push(Value::Undefined),
                Op::Null => self.stack.push(Value::Null),
                Op::True => self.stack.push(Value::Bool(true)),
                Op::False => self.stack.push(Value::Bool(false)),
                Op::Empty => self.stack.push(Value::Empty),
                Op::Small(number) => self.stack.push(Value::Number(number.into())),
                Op::Constant(place) => self.stack.push(match &code.constants[place as usize] {
                    Constant::Number(number) => Value::Number(*number),
                    Constant::BigInt(big) => Value::BigInt(big.clone()),
                    Constant::Text(text) => Value::Text(text.clone()),
                }),
                Op::Regex(place) => {
                    save!();
                    if let (Constant::Text(pattern), Constant::Text(flags)) = (&code.constants[place as usize], &code.constants[place as usize + 1]) {
                        let regex = self.new_regex(pattern, flags)?;
                        self.stack.push(regex.into());
                    }
                }
                Op::Pop => drop(self.stack.pop()),
                Op::Dup => self.stack.push(self.under(0)),
                Op::DupTwo => {
                    let from = self.stack.len() - 2;
                    self.stack.extend_from_within(from..);
                }
                Op::Swap => {
                    let height = self.stack.len();
                    self.stack.swap(height - 1, height - 2);
                }
                Op::Under | Op::UnderThree => {
                    let from = self.stack.len() - if matches!(op, Op::Under) { 3 } else { 4 };
                    self.stack[from..].rotate_right(1);
                }

                Op::Local(slot) => self.stack.push(self.stack[base + slot as usize].clone()),
                Op::LocalLocal(slot) => {
                    self.stack.push(self.stack[base + slot as usize].clone());
                    if let Op::Local(next) = code.ops[pc] {
                        pc += 1;
                        self.stack.push(self.stack[base + next as usize].clone());
                    }
                }
                Op::LocalMember(slot) => {
                    let Op::Member(key) = code.ops[pc] else {
                        self.stack.push(self.stack[base + slot as usize].clone());
                        continue;
                    };
                    pc += 1;
                    save!();
                    let value = match &self.stack[base + slot as usize] {
                        Value::Object(object) => {
                            let object = *object;
                            self.get(object, key)?
                        }
                        other => {
                            let other = other.clone();
                            self.get_of(&other, key)?
                        }
                    };
                    self.stack.push(value);
                }
                Op::SmallCase(_) | Op::ConstantCase(_) => {
                    let test = match op {
                        Op::SmallCase(number) => Value::Number(number.into()),
                        Op::ConstantCase(place) => match &code.constants[place as usize] {
                            Constant::Number(number) => Value::Number(*number),
                            Constant::BigInt(big) => Value::BigInt(big.clone()),
                            Constant::Text(text) => Value::Text(text.clone()),
                        },
                        _ => Value::Undefined,
                    };
                    if let Op::Case(target) = code.ops[pc] {
                        if same(self.top(), &test) {
                            self.stack.pop();
                            pc = target as usize;
                        } else {
                            pc += 1;
                        }
                    }
                }
                Op::SameJump | Op::NotSameJump => {
                    let height = self.stack.len();
                    let holds = same(&self.stack[height - 2], &self.stack[height - 1]) == matches!(op, Op::SameJump);
                    self.stack.pop();
                    self.stack.pop();
                    if let Op::JumpIfFalse(target) = code.ops[pc] {
                        pc = if holds { pc + 1 } else { target as usize };
                    }
                }
                Op::LessJump => {
                    let height = self.stack.len();
                    let holds = match (&self.stack[height - 2], &self.stack[height - 1]) {
                        (Value::Number(left), Value::Number(right)) => left < right,
                        (left, right) => {
                            let (left, right) = (left.clone(), right.clone());
                            save!();
                            self.compare(&left, &right)?.is_some_and(|order| order.is_lt())
                        }
                    };
                    self.stack.pop();
                    self.stack.pop();
                    if let Op::JumpIfFalse(target) = code.ops[pc] {
                        pc = if holds { pc + 1 } else { target as usize };
                    }
                }
                Op::LocalChecked(slot) => {
                    let value = self.stack[base + slot as usize].clone();
                    if matches!(value, Value::Empty) {
                        save!();
                        return Err(self.not_ready(code.local_name(slot, pc)));
                    }
                    self.stack.push(value);
                }
                Op::SetLocal(slot) => self.stack[base + slot as usize] = self.under(0),
                Op::PutLocal(slot) => {
                    let value = self.pop();
                    self.stack[base + slot as usize] = value;
                }
                Op::Bump(by, slot) => {
                    let place = &mut self.stack[base + slot as usize];
                    if let Value::Number(number) = place {
                        *number += f64::from(by);
                    } else {
                        let value = place.clone();
                        save!();
                        let next = self.unary_slow(if by > 0 { Op::Increment } else { Op::Decrement }, &value)?;
                        self.stack[base + slot as usize] = next;
                    }
                }
                Op::Clear(slot) => self.stack[base + slot as usize] = Value::Empty,
                Op::MakeCell(slot) => {
                    let value = core::mem::take(&mut self.stack[base + slot as usize]);
                    let cell = self.cell(value);
                    self.stack[base + slot as usize] = cell.into();
                }
                Op::CopyCell(slot) => {
                    let value = self.cell_value(&self.stack[base + slot as usize]);
                    let cell = self.cell(value);
                    self.stack[base + slot as usize] = cell.into();
                }
                Op::Cell(slot) => {
                    let value = self.cell_value(&self.stack[base + slot as usize]);
                    if matches!(value, Value::Empty) {
                        save!();
                        return Err(self.not_ready(code.local_name(slot, pc)));
                    }
                    self.stack.push(value);
                }
                Op::SetCell(slot) | Op::FillCell(slot) => {
                    let cell = self.stack[base + slot as usize].clone();
                    if matches!(op, Op::SetCell(_)) {
                        if matches!(self.cell_value(&cell), Value::Empty) {
                            save!();
                            return Err(self.not_ready(code.local_name(slot, pc)));
                        }
                        self.set_cell(&cell, self.under(0));
                    } else {
                        let value = self.pop();
                        self.set_cell(&cell, value);
                    }
                }
                Op::Outside(index) => {
                    let value = match &self.heap[outside[index as usize]].class {
                        Class::Cell(value) => value.clone(),
                        _ => Value::Undefined,
                    };
                    if matches!(value, Value::Empty) {
                        save!();
                        return Err(self.not_ready(code.captures[index as usize].key));
                    }
                    self.stack.push(value);
                }
                Op::SetOutside(index) | Op::FillOutside(index) => {
                    let cell = outside[index as usize].into();
                    if matches!(op, Op::SetOutside(_)) {
                        if matches!(self.cell_value(&cell), Value::Empty) {
                            save!();
                            return Err(self.not_ready(code.captures[index as usize].key));
                        }
                        self.set_cell(&cell, self.under(0));
                    } else {
                        let value = self.pop();
                        self.set_cell(&cell, value);
                    }
                }
                Op::Global(key) | Op::GlobalOrNothing(key) => {
                    save!();
                    let value = self.global_value(key, matches!(op, Op::Global(_)))?;
                    self.stack.push(value);
                }
                Op::SetGlobal(key) => {
                    save!();
                    let value = self.under(0);
                    self.set_global(key, value, code.is_strict)?;
                }
                Op::DeclareGlobal(key) => {
                    if self.own(self.global, key).is_none() {
                        let global = self.global;
                        self.heap[global].properties.set(key, Value::Undefined, WRITABLE | ENUMERABLE);
                    }
                }
                Op::DeclareLexical(key) | Op::DeclareConstant(key) => {
                    let cell = self.cell(Value::Empty);
                    self.lexical.set(key, cell.into(), if matches!(op, Op::DeclareConstant(_)) { 0 } else { WRITABLE });
                }
                Op::FillGlobal(key) => {
                    let value = self.pop();
                    if let Some(property) = self.lexical.get(key) {
                        let cell = property.value.clone();
                        self.set_cell(&cell, value);
                    }
                }
                Op::GlobalThis => self.stack.push(if code.is_strict && !code.imports.is_empty() { Value::Undefined } else { self.global.into() }),
                Op::CheckUnset => {
                    let value = self.pop();
                    if !matches!(self.cell_value(&value), Value::Empty) {
                        save!();
                        return Err(self.error(Proto::ReferenceError, "Super constructor may only be called once"));
                    }
                }

                Op::HasName(key) => {
                    save!();
                    let object = self.under(0);
                    let object = self.to_object(&object)?;
                    let mut has = self.has(object, key)?;
                    if has {
                        let hidden = self.get(object, names::UNSCOPABLES)?;
                        has = hidden.object().is_none() || !self.get_of(&hidden, key)?.is_true();
                    }
                    self.stack.push(has.into());
                }
                Op::Member(key) => {
                    save!();
                    let value = match self.top() {
                        Value::Object(object) => {
                            let object = *object;
                            self.get(object, key)?
                        }
                        other => {
                            let other = other.clone();
                            self.get_of(&other, key)?
                        }
                    };
                    let height = self.stack.len();
                    self.stack[height - 1] = value;
                }
                Op::Method(key) => {
                    save!();
                    let object = self.under(0);
                    let function = match &object {
                        Value::Object(object) => self.get(*object, key)?,
                        other => self.get_of(other, key)?,
                    };
                    let height = self.stack.len();
                    self.stack[height - 1] = function;
                    self.stack.push(object);
                }
                Op::SetMember(key) | Op::PutMember(key) => {
                    save!();
                    let (object, value) = (self.under(1), self.under(0));
                    self.put(&object, key, value, code.is_strict)?;
                    if matches!(op, Op::SetMember(_)) {
                        let value = self.pop();
                        self.replace(1, value);
                    } else {
                        self.stack.truncate(self.stack.len() - 2);
                    }
                }
                Op::Index => {
                    let height = self.stack.len();
                    let value = match self.quick_index(height - 2) {
                        Some(value) => value,
                        None => {
                            save!();
                            let (object, index) = (self.under(1), self.under(0));
                            self.index_of(&object, &index)?
                        }
                    };
                    self.stack.pop();
                    self.stack[height - 2] = value;
                }
                Op::IndexMethod => {
                    save!();
                    let (object, index) = (self.under(1), self.under(0));
                    let function = self.index_of(&object, &index)?;
                    self.replace(2, function);
                    self.stack.push(object);
                }
                Op::SetIndex | Op::PutIndex => {
                    save!();
                    if !self.quick_set_index() {
                        let (object, index, value) = (self.under(2), self.under(1), self.under(0));
                        if object.is_nothing() {
                            let index = self.preview(&index);
                            let object = self.preview(&object);
                            return Err(self.type_error(format!("Cannot set properties of {object} (setting '{index}')")));
                        }
                        let key = self.to_key(&index)?;
                        self.put(&object, key, value, code.is_strict)?;
                    }
                    if matches!(op, Op::SetIndex) {
                        let value = self.pop();
                        self.replace(2, value);
                    } else {
                        self.stack.truncate(self.stack.len() - 3);
                    }
                }
                Op::DeleteMember(_) | Op::DeleteIndex => {
                    save!();
                    let (object, key, count) = match op {
                        Op::DeleteMember(key) => (self.under(0), key, 1),
                        _ => {
                            let index = self.under(0);
                            (self.under(1), self.to_key(&index)?, 2)
                        }
                    };
                    let object = self.to_object(&object)?;
                    let is_gone = self.delete(object, key)?;
                    if !is_gone && code.is_strict {
                        let key = self.show_key(key);
                        let what = self.describe(object);
                        return Err(self.type_error(format!("Cannot delete property '{key}' of {what}")));
                    }
                    self.replace(count, is_gone.into());
                }
                Op::SuperIndex => {
                    save!();
                    let (this, home, index) = (self.under(2), self.under(1), self.under(0));
                    let key = self.to_key(&index)?;
                    let parent = home.object().and_then(|home| self.heap[home].parent);
                    let value = match parent {
                        Some(parent) => self.get_from(parent, key, &this)?,
                        None => Value::Undefined,
                    };
                    self.replace(3, value);
                }
                Op::HasPrivate => {
                    save!();
                    let (name, object) = (self.under(1), self.under(0));
                    let key = self.to_key(&name)?;
                    let Value::Object(object) = object else {
                        let (key, object) = (self.show_key(key), self.preview(&object));
                        return Err(self.type_error(format!("Cannot use 'in' operator to search for '{key}' in {object}")));
                    };
                    let has = self.heap[object].properties.get(key).is_some();
                    self.replace(2, has.into());
                }
                Op::NewPrivate(written) => {
                    let key = self.names.private(written);
                    self.stack.push(Value::Symbol(key));
                }
                Op::ToKey => {
                    if !matches!(self.top(), Value::Number(_) | Value::Text(_) | Value::Symbol(_) | Value::BigInt(_)) {
                        save!();
                        let value = self.under(0);
                        let key = self.to_key(&value)?;
                        let value = self.key_value(key);
                        self.replace(1, value);
                    }
                }

                Op::Array(count) => {
                    let items = self.stack.split_off(self.stack.len() - count as usize);
                    let list = self.list(items);
                    self.stack.push(list.into());
                }
                Op::Push | Op::PushHole => {
                    let value = if matches!(op, Op::Push) { self.pop() } else { Value::Empty };
                    if let Value::Object(list) = *self.top() {
                        if let Class::Array(items) = &mut self.heap[list].class {
                            items.push(value);
                        }
                    }
                }
                Op::PushAll => {
                    save!();
                    let source = self.under(0);
                    let list = self.under(1).object();
                    let mut at = 0;
                    self.each(&source, |machine, value| {
                        machine.room_for_item(at)?;
                        at += 1;
                        if let Some(Class::Array(items)) = list.map(|list| &mut machine.heap[list].class) {
                            items.push(value);
                        }
                        Ok(true)
                    })?;
                    self.stack.pop();
                }
                Op::Object => {
                    let object = self.object();
                    self.stack.push(object.into());
                }
                Op::DefineMember(key) => {
                    let value = self.pop();
                    if let Value::Object(object) = *self.top() {
                        self.heap[object].properties.set(key, value, OPEN);
                    }
                }
                Op::DefineIndex | Op::DefineMethod(_) | Op::DefineGetter(_) | Op::DefineSetter(_) => {
                    save!();
                    let (object, index, value) = (self.under(2), self.under(1), self.under(0));
                    let key = self.to_key(&index)?;
                    if let Value::Object(object) = object {
                        self.define_op(op, object, key, value)?;
                    }
                    self.stack.truncate(self.stack.len() - 2);
                }
                Op::SetParent => {
                    let parent = self.pop();
                    if let (Value::Object(object), Value::Object(_) | Value::Null) = (self.under(0), &parent) {
                        self.heap[object].parent = parent.object();
                    }
                }
                Op::CopyAll => {
                    save!();
                    let source = self.under(0);
                    if let Value::Object(target) = self.under(1) {
                        self.copy_all(target, &source, &[])?;
                    }
                    self.stack.pop();
                }
                Op::Rest(count) => {
                    save!();
                    let from = self.stack.len() - count as usize;
                    let source = self.stack[from - 1].clone();
                    let mut taken = Vec::new();
                    for at in from..self.stack.len() {
                        let value = self.stack[at].clone();
                        taken.push(self.to_key(&value)?);
                    }
                    let rest = self.object();
                    self.copy_all(rest, &source, &taken)?;
                    self.replace(count as usize + 1, rest.into());
                }
                Op::Closure(place) => {
                    let inner = code.functions[place as usize].clone();
                    let captured = inner.captures.iter().map(|capture| {
                        let at = capture.index as usize;
                        if capture.is_local { self.stack[base + at].object().unwrap_or(Ref(0)) } else { outside[at] }
                    });
                    let outside = if inner.captures.is_empty() { self.no_outside.clone() } else { captured.collect() };
                    let closure = Closure { outside, code: inner, home: None, fields: None };
                    let proto = match (closure.code.is_async, closure.code.is_generator) {
                        (false, false) => Proto::Function,
                        (true, false) => Proto::AsyncFunction,
                        (false, true) => Proto::GeneratorFunction,
                        (true, true) => Proto::AsyncGeneratorFunction,
                    };
                    let function = self.add(Class::Closure(closure), self.proto(proto));
                    self.stack.push(function.into());
                }
                Op::Class => {
                    save!();
                    self.make_class()?;
                }
                Op::ClassFields => {
                    let fields = self.pop();
                    if let (Value::Object(constructor), Value::Object(home), Value::Object(fields)) = (self.under(1), self.under(0), fields) {
                        self.set_home(fields, home);
                        self.put_aside_private_methods(fields, home);
                        if let Class::Closure(closure) = &mut self.heap[constructor].class {
                            closure.fields = Some(fields);
                        }
                    }
                }
                Op::Baptise => {
                    if let Value::Object(function) = self.under(0) {
                        let name = self.under(1);
                        self.baptise(function, &name, "");
                    }
                }
                Op::TemplateObject(place) => {
                    let found = self.templates.iter().find(|(from, at, _)| Rc::ptr_eq(from, &code) && *at == place).map(|(_, _, object)| *object);
                    let object = match found {
                        Some(object) => object,
                        None => {
                            let parts = &code.templates[place as usize];
                            let cooked = parts.iter().map(|(text, _)| text.clone().map_or(Value::Undefined, Value::Text)).collect();
                            let raw = parts.iter().map(|(_, raw)| Value::Text(raw.clone())).collect();
                            let (cooked, raw) = (self.list(cooked), self.list(raw));
                            self.heap[cooked].properties.set(names::RAW, raw.into(), 0);
                            // Ninguém lhes pode mexer, e há sites que o confirmam.
                            self.restrict(raw, true);
                            self.restrict(cooked, true);
                            self.templates.push((code.clone(), place, cooked));
                            cooked
                        }
                    };
                    self.stack.push(object.into());
                }
                Op::Concat(count) => {
                    save!();
                    let from = self.stack.len() - count as usize;
                    let mut whole: Option<Text> = None;
                    for at in from..self.stack.len() {
                        let value = self.stack[at].clone();
                        let text = self.to_text(&value)?;
                        self.room(4 * (text.len() + whole.as_ref().map_or(0, Text::len)))?;
                        whole = Some(whole.map_or_else(|| text.clone(), |whole| whole.concat(&text)));
                    }
                    self.replace(count as usize, whole.unwrap_or_else(|| "".into()).into());
                }

                Op::Add => numbers!(|left, right| left + right, Self::add_values),
                Op::Sub => numbers!(|left, right| left - right, |machine: &mut Self, left: &Value, right: &Value| machine.arithmetic(left, right, Work::Sub, |left, right| left - right)),
                Op::Mul => numbers!(|left, right| left * right, |machine: &mut Self, left: &Value, right: &Value| machine.arithmetic(left, right, Work::Mul, |left, right| left * right)),
                Op::Div => numbers!(|left, right| left / right, |machine: &mut Self, left: &Value, right: &Value| machine.arithmetic(left, right, Work::Div, |left, right| left / right)),
                Op::Rem => numbers!(remainder, |machine: &mut Self, left: &Value, right: &Value| machine.arithmetic(left, right, Work::Rem, remainder)),
                Op::Pow => numbers!(power, |machine: &mut Self, left: &Value, right: &Value| machine.arithmetic(left, right, Work::Pow, power)),
                Op::BitAnd => whole!(Work::And, |left: i32, right: i32| left & right),
                Op::BitOr => whole!(Work::Or, |left: i32, right: i32| left | right),
                Op::BitXor => whole!(Work::Xor, |left: i32, right: i32| left ^ right),
                Op::Shl => whole!(Work::Shl, |left: i32, right: i32| left.wrapping_shl(right as u32)),
                Op::Shr => whole!(Work::Shr, |left: i32, right: i32| left.wrapping_shr(right as u32)),
                Op::ShrUnsigned => whole!(Work::ShrUnsigned, |left: i32, right: i32| (left as u32).wrapping_shr(right as u32)),
                Op::Less => compare!(|left, right| left < right, |order| order.is_lt()),
                Op::Greater => compare!(|left, right| left > right, |order| order.is_gt()),
                Op::LessOrEqual => compare!(|left, right| left <= right, |order| order.is_le()),
                Op::GreaterOrEqual => compare!(|left, right| left >= right, |order| order.is_ge()),
                Op::Same | Op::NotSame => {
                    let height = self.stack.len();
                    let is_same = same(&self.stack[height - 2], &self.stack[height - 1]);
                    self.stack.pop();
                    self.stack[height - 2] = (is_same == (matches!(op, Op::Same))).into();
                }
                Op::Equal | Op::NotEqual => {
                    save!();
                    let (left, right) = (self.under(1), self.under(0));
                    let is_equal = self.loosely_equal(&left, &right)?;
                    self.replace(2, (is_equal == (matches!(op, Op::Equal))).into());
                }
                Op::In => {
                    save!();
                    let (index, object) = (self.under(1), self.under(0));
                    let Value::Object(object) = object else {
                        let (index, object) = (self.preview(&index), self.preview(&object));
                        return Err(self.type_error(format!("Cannot use 'in' operator to search for '{index}' in {object}")));
                    };
                    let key = self.to_key(&index)?;
                    let has = self.has(object, key)?;
                    self.replace(2, has.into());
                }
                Op::InstanceOf => {
                    save!();
                    let (value, class) = (self.under(1), self.under(0));
                    let is_one = self.is_instance(&value, &class)?;
                    self.replace(2, is_one.into());
                }
                Op::Not => {
                    let result = !self.top().is_true();
                    self.replace(1, result.into());
                }
                Op::Negate | Op::ToNumber | Op::BitNot | Op::Increment | Op::Decrement => {
                    let result = match self.top() {
                        Value::Number(number) => unary(op, *number).into(),
                        other => {
                            let other = other.clone();
                            save!();
                            self.unary_slow(op, &other)?
                        }
                    };
                    self.replace(1, result);
                }
                Op::TypeOf => {
                    let kind = self.type_of(self.top());
                    let kind = self.kind_text(kind);
                    self.replace(1, Value::Text(kind));
                }

                Op::Jump(target) => pc = target as usize,
                Op::Loop(target) => {
                    pc = target as usize;
                    if self.heap.fresh > self.heap.limit || self.ticks >= TICKS || self.is_stopped || self.is_short() {
                        save!();
                        self.rest(mark)?;
                    }
                    self.ticks += 1;
                }
                Op::JumpIfFalse(target) => {
                    let value = self.pop();
                    if !value.is_true() {
                        pc = target as usize;
                    }
                }
                Op::JumpIfTrue(target) => {
                    let value = self.pop();
                    if value.is_true() {
                        pc = target as usize;
                    }
                }
                Op::And(target) => jump_if!(target, !self.top().is_true()),
                Op::Or(target) => jump_if!(target, self.top().is_true()),
                Op::OrNothing(target) => jump_if!(target, !self.top().is_nothing()),
                Op::Default(target) => jump_if!(target, !self.top().is_undefined()),
                Op::JumpIfNothing(target) => {
                    if self.top().is_nothing() {
                        self.stack.pop();
                        pc = target as usize;
                    }
                }
                Op::Case(target) => {
                    let test = self.pop();
                    if same(self.top(), &test) {
                        self.stack.pop();
                        pc = target as usize;
                    }
                }

                Op::Call(_) | Op::CallAll | Op::New(_) | Op::NewAll => {
                    save!();
                    let count = match op {
                        Op::Call(count) | Op::New(count) => count as usize,
                        _ => self.spread(),
                    };
                    let target = match op {
                        Op::New(_) | Op::NewAll => Some(self.under(count).object().ok_or(()).or_else(|()| Err(self.not_function(self.stack.len() - count, true)))?),
                        _ => None,
                    };
                    if self.enter(count, target, false)? {
                        if self.heap.fresh > self.heap.limit || self.is_short() {
                            self.rest(mark)?;
                        }
                        switch!();
                    }
                }
                Op::Return => {
                    let mut value = self.pop();
                    if let Some(frame) = self.frames.pop() {
                        self.stack.truncate(frame.base - 2);
                        if frame.role == Role::Construct && value.object().is_none() {
                            value = frame.this;
                        }
                        if frame.is_last {
                            return Ok(Outcome::Return(value));
                        }
                    }
                    self.stack.push(value);
                    switch!();
                }
                Op::Choose => {
                    let this = self.pop();
                    if self.top().object().is_none() {
                        let this = self.cell_value(&this);
                        save!();
                        if !self.top().is_undefined() {
                            return Err(self.type_error("Derived constructors may only return object or undefined"));
                        }
                        if matches!(this, Value::Empty) {
                            return Err(self.not_ready(names::THIS));
                        }
                        self.replace(1, this);
                    }
                }
                Op::This | Op::Target | Op::Active | Op::Home => {
                    let value = self.frames.last().map_or(Value::Undefined, |frame| match op {
                        Op::This => frame.this.clone(),
                        Op::Target => frame.target.clone(),
                        Op::Active => frame.function.into(),
                        _ => match &self.heap[frame.function].class {
                            Class::Closure(closure) => closure.home.map_or(Value::Undefined, Value::from),
                            _ => Value::Undefined,
                        },
                    });
                    self.stack.push(value);
                }
                Op::ParentOf => {
                    let parent = self.top().object().and_then(|function| self.heap[function].parent);
                    self.replace(1, parent.map_or(Value::Undefined, Value::from));
                }
                Op::InitFields => {
                    let function = self.pop().object();
                    let fields = function.and_then(|function| match &self.heap[function].class {
                        Class::Closure(closure) => closure.fields,
                        _ => None,
                    });
                    if let Some(fields) = fields {
                        save!();
                        let this = self.under(0);
                        self.init_fields(fields, &this)?;
                    }
                }
                Op::Throw => {
                    save!();
                    return Err(self.pop());
                }
                Op::Fail(failure, place) => {
                    save!();
                    let text = match &code.constants[place as usize] {
                        Constant::Text(text) => text.show(),
                        Constant::Number(_) | Constant::BigInt(_) => String::new(),
                    };
                    return Err(self.error(if failure == Failure::Type { Proto::TypeError } else { Proto::ReferenceError }, text));
                }
                Op::Catch(target) => self.push_handler(Trap::Catch(target, false)),
                Op::Finally(target) => self.push_handler(Trap::Catch(target, true)),
                Op::EndTry | Op::EndIterate => {
                    if let Some(frame) = self.frames.last_mut() {
                        frame.handlers.pop();
                    }
                }
                Op::Require => {
                    if self.top().is_nothing() {
                        save!();
                        let what = self.preview(self.top());
                        return Err(self.type_error(format!("Cannot destructure '{what}' as it is {what}.")));
                    }
                }

                Op::Iterate(slot) | Op::IterateAsync(slot) | Op::IterateNames(slot) => {
                    save!();
                    let source = self.under(0);
                    let iterator = match op {
                        Op::Iterate(_) => self.iterate(&source)?,
                        Op::IterateAsync(_) => self.iterate_async(&source)?,
                        _ => self.iterate_names(&source)?.into(),
                    };
                    self.stack[base + slot as usize] = iterator;
                    self.stack.pop();
                    self.push_handler(Trap::Close(slot));
                }
                Op::Next(slot, target) => {
                    save!();
                    match self.advance(base + slot as usize)? {
                        Some(value) => self.stack.push(value),
                        None => pc = target as usize,
                    }
                }
                Op::Step(slot) => {
                    save!();
                    let value = self.advance(base + slot as usize)?.unwrap_or_default();
                    self.stack.push(value);
                }
                Op::Collect(slot) => {
                    save!();
                    let list = self.list(Vec::new());
                    self.stack.push(list.into());
                    while let Some(value) = self.advance(base + slot as usize)? {
                        if let Class::Array(items) = &mut self.heap[list].class {
                            items.push(value);
                        }
                    }
                }
                Op::AskNext(slot) => {
                    save!();
                    let iterator = self.stack[base + slot as usize].clone();
                    let answer = self.ask_next(&iterator)?;
                    self.stack.push(answer);
                }
                Op::Unpack(target) => {
                    save!();
                    let answer = self.under(0);
                    let Value::Object(answer) = answer else {
                        let answer = self.preview(&answer);
                        return Err(self.type_error(format!("Iterator result {answer} is not an object")));
                    };
                    if self.get(answer, names::DONE)?.is_true() {
                        self.stack.pop();
                        pc = target as usize;
                    } else {
                        let value = self.get(answer, names::VALUE)?;
                        self.replace(1, value);
                    }
                }
                Op::Close(slot) => {
                    save!();
                    let iterator = self.stack[base + slot as usize].clone();
                    self.close_iterator(&iterator)?;
                }
                Op::AskClose(slot) => {
                    save!();
                    let iterator = self.stack[base + slot as usize].clone();
                    let answer = match self.get_of(&iterator, names::RETURN)? {
                        Value::Undefined | Value::Null => Value::Undefined,
                        method => self.call(&method, &iterator, &[])?,
                    };
                    self.stack.push(answer);
                }
                Op::Delegate(slot, target) => {
                    save!();
                    let received = self.under(0);
                    let iterator = self.stack[base + slot as usize].clone();
                    let (value, is_done) = self.delegate(&iterator, &received)?;
                    self.replace(1, value);
                    if is_done {
                        self.stack[base + slot as usize] = Value::Undefined;
                        pc = target as usize;
                    }
                }
                Op::Yield => {
                    save!();
                    let value = self.pop();
                    return Ok(Outcome::Yield(value));
                }
                Op::Await => {
                    save!();
                    let value = self.pop();
                    return Ok(Outcome::Await(value));
                }

                Op::Import => {
                    save!();
                    let name = self.under(0);
                    let name = self.to_text(&name)?;
                    let answer = match self.importer {
                        Some(importer) => importer(self, name, &code)?,
                        None => return Err(self.type_error("Cannot load modules here")),
                    };
                    self.replace(1, answer);
                }
                Op::ImportMeta => {
                    let meta = self.object();
                    let name = code.source.name.clone();
                    self.heap[meta].properties.set(names::URL, name.into(), OPEN);
                    self.stack.push(meta.into());
                }
            }
        }
    }

    fn kind_text(&mut self, kind: &'static str) -> Text {
        if let Some((_, text)) = self.kinds.iter().find(|(known, _)| *known == kind) {
            return text.clone();
        }
        let text = Text::from(kind);
        self.kinds.push((kind, text.clone()));
        text
    }

    fn outside(&self, function: Ref) -> Rc<[Ref]> {
        match &self.heap[function].class {
            Class::Closure(closure) => closure.outside.clone(),
            _ => self.no_outside.clone(),
        }
    }

    /// Abre a lista de argumentos que está em cima da pilha. Devolve quantos são.
    fn spread(&mut self) -> usize {
        let list = self.pop();
        let items = match list.object().map(|list| &self.heap[list].class) {
            Some(Class::Array(items)) => items.clone(),
            _ => Vec::new(),
        };
        let count = items.len();
        self.stack.extend(items.into_iter().map(|item| if matches!(item, Value::Empty) { Value::Undefined } else { item }));
        count
    }

    /// `lista[número]` e `texto[número]`, o caso de quase sempre.
    fn quick_index(&self, at: usize) -> Option<Value> {
        let Value::Number(number) = self.stack[at + 1] else { return None };
        let index = number as usize;
        if index as f64 != number {
            return None;
        }
        match &self.stack[at] {
            Value::Object(object) => match &self.heap[*object].class {
                Class::Array(items) => items.get(index).filter(|value| !matches!(value, Value::Empty)).cloned(),
                Class::View { .. } => self.view_get(*object, index),
                _ => None,
            },
            Value::Text(text) => (index < text.len()).then(|| text.slice(index, index + 1).into()),
            _ => None,
        }
    }

    /// `lista[número] = valor`, com `[lista, número, valor]` na pilha.
    fn quick_set_index(&mut self) -> bool {
        let height = self.stack.len();
        let (Value::Object(object), Value::Number(number)) = (&self.stack[height - 3], &self.stack[height - 2]) else { return false };
        let (object, index) = (*object, *number as usize);
        if index as f64 != *number {
            return false;
        }
        let value = self.stack[height - 1].clone();
        let object = &mut self.heap[object];
        let Class::Array(items) = &mut object.class else { return false };
        if object.is_closed {
            return false;
        }
        if index == items.len() {
            items.push(value);
            return true;
        }
        match items.get_mut(index) {
            Some(place) if !matches!(place, Value::Empty) => {
                *place = value;
                true
            }
            _ => false,
        }
    }

    pub fn global_value(&mut self, key: Key, must_exist: bool) -> Answer {
        if let Some(property) = self.lexical.get(key) {
            let value = self.cell_value(&property.value);
            return if matches!(value, Value::Empty) { Err(self.not_ready(key)) } else { Ok(value) };
        }
        let global = self.global;
        if let Some(Property { value, .. }) = self.heap[global].properties.get(key) {
            if !matches!(value, Value::Accessor(..)) {
                return Ok(value.clone());
            }
        }
        if must_exist && !self.has(global, key)? {
            let name = self.names.text(key).show();
            return Err(self.error(Proto::ReferenceError, format!("{name} is not defined")));
        }
        self.get(global, key)
    }

    fn set_global(&mut self, key: Key, value: Value, is_strict: bool) -> Answer<()> {
        if let Some(property) = self.lexical.get(key) {
            let (cell, flags) = (property.value.clone(), property.flags);
            if matches!(self.cell_value(&cell), Value::Empty) {
                return Err(self.not_ready(key));
            }
            if flags & WRITABLE == 0 {
                return Err(self.type_error("Assignment to constant variable."));
            }
            self.set_cell(&cell, value);
            return Ok(());
        }
        let global = self.global;
        if is_strict && !self.has(global, key)? {
            let name = self.names.text(key).show();
            return Err(self.error(Proto::ReferenceError, format!("{name} is not defined")));
        }
        self.put(&global.into(), key, value, is_strict)
    }

    /// `[pai, construtor]` fica `[construtor, protótipo]`.
    fn make_class(&mut self) -> Answer<()> {
        let (parent, constructor) = (self.under(1), self.under(0));
        let Value::Object(function) = constructor else { return Ok(()) };
        let above = match &parent {
            Value::Empty => Some(self.proto(Proto::Object)),
            Value::Null => None,
            Value::Object(parent) if self.is_constructor(*parent) => {
                let above = self.get(*parent, names::PROTOTYPE)?;
                self.heap[function].parent = Some(*parent);
                if !matches!(above, Value::Object(_) | Value::Null) {
                    return Err(self.type_error("Class extends value does not have valid prototype property undefined"));
                }
                above.object()
            }
            other => {
                let other = self.preview(other);
                return Err(self.type_error(format!("Class extends value {other} is not a constructor or null")));
            }
        };
        let home = self.object();
        self.heap[home].parent = above;
        self.heap[home].properties.set(names::CONSTRUCTOR, constructor.clone(), HIDDEN);
        self.finish_lazy(function);
        self.heap[function].properties.set(names::PROTOTYPE, home.into(), 0);
        self.set_home(function, home);
        self.replace(2, constructor);
        self.stack.push(home.into());
        Ok(())
    }

    /// Dá a um objeto acabado de fazer os métodos privados da classe, e depois os campos.
    fn init_fields(&mut self, fields: Ref, this: &Value) -> Answer<()> {
        let held = match &self.heap[fields].class {
            Class::Closure(closure) => closure.fields,
            _ => None,
        };
        if let (Some(held), Value::Object(object)) = (held, this) {
            let methods: Vec<_> = self.heap[held].properties.iter().cloned().collect();
            for method in methods {
                self.define_private(*object, method.key, method.value, method.flags)?;
            }
        }
        self.call(&fields.into(), this, &[]).map(drop)
    }

    /// Os métodos privados não ficam no protótipo, que não os tem: vão para um objeto à parte,
    /// que a função dos campos guarda no sítio onde as classes guardam os campos delas.
    fn put_aside_private_methods(&mut self, fields: Ref, home: Ref) {
        let methods: Vec<_> = self.heap[home].properties.iter().filter(|property| property.key.is_private()).cloned().collect();
        if methods.is_empty() {
            return;
        }
        let held = self.object();
        for method in methods {
            self.heap[home].properties.remove(method.key);
            self.heap[held].properties.set(method.key, method.value, method.flags);
        }
        if let Class::Closure(closure) = &mut self.heap[fields].class {
            closure.fields = Some(held);
        }
    }

    /// Um objeto só recebe uma vez cada nome privado.
    fn define_private(&mut self, object: Ref, key: Key, value: Value, flags: u8) -> Answer<()> {
        if self.heap[object].properties.get(key).is_some() {
            let name = self.show_key(key);
            return Err(self.type_error(format!("Cannot initialize {name} twice on the same object")));
        }
        self.heap[object].properties.set(key, value, flags);
        Ok(())
    }

    fn set_home(&mut self, function: Ref, home: Ref) {
        if let Class::Closure(closure) = &mut self.heap[function].class {
            closure.home = Some(home);
        }
    }

    /// Dá nome a uma função que não o tem.
    fn baptise(&mut self, function: Ref, name: &Value, before: &str) {
        let is_nameless = match &self.heap[function].class {
            Class::Closure(closure) => closure.code.name == names::EMPTY || !before.is_empty(),
            _ => false,
        };
        if !is_nameless {
            return;
        }
        let name = match name {
            Value::Symbol(key) if key.is_private() => self.names.text(*key).show().trim_start_matches(names::PRIVATE).into(),
            Value::Symbol(key) => format!("[{}]", self.names.text(*key).show()),
            other => self.preview(other),
        };
        self.finish_lazy(function);
        self.heap[function].properties.set(names::NAME, format!("{before}{name}").into(), CONFIGURABLE);
    }

    fn define_op(&mut self, op: Op, object: Ref, key: Key, value: Value) -> Answer<()> {
        let function = value.object();
        match op {
            Op::DefineIndex if key.is_private() => return self.define_private(object, key, value, OPEN),
            Op::DefineIndex => return self.define(object, key, value, OPEN).map(drop),
            Op::DefineMethod(flags) => {
                if let Some(function) = function {
                    self.set_home(function, object);
                }
                self.finish_lazy(object);
                // Um método privado não se pode escrever por cima.
                self.define(object, key, value, if key.is_private() { 0 } else { flags })?;
            }
            Op::DefineGetter(flags) | Op::DefineSetter(flags) => {
                let is_getter = op == Op::DefineGetter(flags);
                if let Some(function) = function {
                    self.set_home(function, object);
                    let name = self.key_value(key);
                    self.baptise(function, &name, if is_getter { "get " } else { "set " });
                }
                let old = match self.own(object, key) {
                    Some(Property { value: Value::Accessor(get, set), .. }) => (get, set),
                    _ => (None, None),
                };
                let new = if is_getter { Value::Accessor(function, old.1) } else { Value::Accessor(old.0, function) };
                self.define(object, key, new, flags)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Junta texto a um que se está a fazer, sem o copiar.
    pub fn build(&self, action: impl FnOnce(&mut Builder)) -> Text {
        let mut out = Builder::default();
        action(&mut out);
        out.finish()
    }
}

/// Um número do JavaScript como inteiro de 32 bits, a dar a volta se não couber.
pub fn to_int32(number: f64) -> i32 {
    let small = number as i32;
    if f64::from(small) == number {
        return small;
    }
    let bits = number.to_bits();
    let exponent = (bits >> 52 & 0x7ff) as i32 - 1075;
    // Demasiado grande para lhe sobrarem bits cá em baixo, ou `NaN`, ou infinito.
    if exponent > 31 || exponent < -52 {
        return 0;
    }
    let mantissa = bits & ((1 << 52) - 1) | 1 << 52;
    let whole = if exponent >= 0 { (mantissa as u32).wrapping_shl(exponent as u32) } else { (mantissa >> -exponent) as u32 };
    let whole = if number < 0.0 { whole.wrapping_neg() } else { whole };
    whole as i32
}

pub fn remainder(left: f64, right: f64) -> f64 {
    // Dois inteiros, o que quase sempre acontece, dividem-se numa instrução.
    let (whole, by) = (left as i64, right as i64);
    if whole as f64 == left && by as f64 == right && whole > 0 && by > 0 {
        return (whole % by) as f64;
    }
    left % right
}

pub fn power(base: f64, exponent: f64) -> f64 {
    use crate::maths;
    if exponent.is_nan() || (base == 1.0 || base == -1.0) && exponent.is_infinite() {
        return f64::NAN;
    }
    maths::pow(base, exponent)
}

fn unary(op: Op, number: f64) -> f64 {
    match op {
        Op::Negate => -number,
        Op::BitNot => f64::from(!to_int32(number)),
        Op::Increment => number + 1.0,
        Op::Decrement => number - 1.0,
        _ => number,
    }
}

impl Machine {
    /// As contas de um só número quando não é um número normal.
    fn unary_slow(&mut self, op: Op, value: &Value) -> Answer {
        let value = self.to_primitive(value, Hint::Number)?;
        // O `+` à frente de um `BigInt` queixa-se: cai no `to_number`.
        if let (Value::BigInt(big), false) = (&value, matches!(op, Op::ToNumber)) {
            let one = Big::from_u64(1);
            let result = match op {
                Op::Negate => big.negate(),
                Op::BitNot => big.not(),
                Op::Increment => big.add(&one),
                _ => big.sub(&one),
            };
            return Ok(self.big(result));
        }
        Ok(unary(op, self.to_number(&value)?).into())
    }

    /// As contas com bits quando não são dois números normais.
    fn bits<R>(&mut self, left: &Value, right: &Value, kind: Work, work: fn(i32, i32) -> R) -> Answer
    where
        f64: From<R>,
    {
        let left = self.to_primitive(left, Hint::Number)?;
        let right = self.to_primitive(right, Hint::Number)?;
        if matches!(left, Value::BigInt(_)) || matches!(right, Value::BigInt(_)) {
            return self.arithmetic(&left, &right, kind, |_, _| 0.0);
        }
        let (left, right) = (self.to_number(&left)?, self.to_number(&right)?);
        Ok(f64::from(work(to_int32(left), to_int32(right))).into())
    }
}
