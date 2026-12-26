//! O que não se faz de uma vez: iteradores, geradores, promessas e funções `async`.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::vec::Vec;

use super::machine::{Call, Job, Machine, Outcome, Proto, Role};
use super::names::{self, Key};
use super::value::*;

impl Machine {
    // Os iteradores.

    fn walk(&mut self, over: Over, walk: Walk) -> Value {
        self.add(Class::Iterator { over, at: 0, walk }, self.proto(Proto::ListIterator)).into()
    }

    /// O iterador de `[...isto]`. Os da linguagem têm um atalho.
    pub fn iterate(&mut self, source: &Value) -> Answer {
        match source {
            Value::Text(text) => return Ok(self.walk(Over::Text(text.clone()), Walk::Values)),
            Value::Object(object) if matches!(self.heap[*object].class, Class::Iterator { .. }) => return Ok(source.clone()),
            Value::Undefined | Value::Null => {
                let what = self.preview(source);
                return Err(self.type_error(format!("{what} is not iterable")));
            }
            _ => {}
        }
        let method = self.get_of(source, names::ITERATOR)?;
        self.iterate_with(source, &method)
    }

    fn iterate_with(&mut self, source: &Value, method: &Value) -> Answer {
        if let Value::Object(object) = source {
            if method.object() == Some(self.list_values) && matches!(self.heap[*object].class, Class::Array(_)) {
                return Ok(self.walk(Over::List(source.clone()), Walk::Values));
            }
        }
        if !self.is_function(method) {
            let what = match source {
                Value::Object(_) => "object".into(),
                other => self.preview(other),
            };
            return Err(self.type_error(format!("{what} is not iterable")));
        }
        let iterator = self.call(method, source, &[])?;
        if iterator.object().is_none() {
            return Err(self.type_error("Result of the Symbol.iterator method is not an object"));
        }
        Ok(iterator)
    }

    pub fn iterate_async(&mut self, source: &Value) -> Answer {
        if !source.is_nothing() {
            let method = self.get_of(source, names::ASYNC_ITERATOR)?;
            if !method.is_nothing() {
                return self.iterate_with(source, &method);
            }
        }
        // Os outros também servem, esperando por cada coisa que dão.
        let iterator = self.iterate(source)?;
        let next = self.quick(
            |machine, call| {
                let iterator = machine.data(call, 0);
                let answer = machine.ask_next(&iterator)?;
                if machine.get_of(&answer, names::DONE)?.is_true() {
                    return Ok(answer);
                }
                let value = machine.get_of(&answer, names::VALUE)?;
                let promise = machine.promise_of(&value);
                let wrap = machine.quick(
                    |machine, call| {
                        let value = machine.argument(call, 0);
                        Ok(machine.answer(value, false))
                    },
                    Vec::new(),
                );
                Ok(machine.then(promise, wrap, Value::Undefined).into())
            },
            Vec::from([iterator.clone()]),
        );
        let close = self.quick(
            |machine, call| {
                let iterator = machine.data(call, 0);
                machine.close_iterator(&iterator).map(|()| Value::Undefined)
            },
            Vec::from([iterator]),
        );
        let wrapper = self.object();
        self.heap[wrapper].properties.set(names::NEXT, next, OPEN);
        self.heap[wrapper].properties.set(names::RETURN, close, OPEN);
        Ok(wrapper.into())
    }

    /// Os nomes de um `for (nome in objeto)`: os dele e os de quem ele herda.
    pub fn iterate_names(&mut self, source: &Value) -> Answer<Ref> {
        let mut all: Vec<Key> = Vec::new();
        let object = if source.is_nothing() { self.object() } else { self.to_object(source)? };
        let mut at = Some(object);
        let mut hidden: Vec<Key> = Vec::new();
        while let Some(object) = at {
            let is_first = all.is_empty() && hidden.is_empty();
            for key in self.keys(object)? {
                if self.names.is_symbol(key) {
                    continue;
                }
                let is_visible = self.own_asking(object, key)?.is_some_and(|property| property.flags & ENUMERABLE != 0);
                if !is_visible {
                    hidden.push(key);
                } else if is_first || !all.contains(&key) && !hidden.contains(&key) {
                    all.push(key);
                }
            }
            at = self.parent_of(object)?;
        }
        let iterator = self.walk(Over::Names(all, object), Walk::Keys);
        Ok(iterator.object().unwrap_or(object))
    }

    /// O valor seguinte de um iterador da linguagem. `None` no fim.
    pub fn next_of(&mut self, iterator: Ref) -> Answer<Option<Value>> {
        let Class::Iterator { over, at, walk } = &mut self.heap[iterator].class else { return Ok(None) };
        let (place, walk) = (*at, *walk);
        *at += 1;
        let pair = match over {
            Over::Done => None,
            Over::Text(text) => {
                let text = text.clone();
                if place >= text.len() {
                    None
                } else {
                    let (_, size) = text.letter(place);
                    if let Class::Iterator { at, .. } = &mut self.heap[iterator].class {
                        *at = place + size;
                    }
                    return Ok(Some(text.slice(place, place + size).into()));
                }
            }
            Over::List(list) => {
                let list = list.object().unwrap_or(Ref(0));
                if place < self.length(list)? {
                    let value = if walk == Walk::Keys { Value::Undefined } else { self.get(list, Key::at(place as u32))? };
                    Some((place.into(), value))
                } else {
                    None
                }
            }
            Over::Table(table) => {
                let table = *table;
                let found = match &self.heap[table].class {
                    Class::Map(table) | Class::Set(table) => {
                        table.all.iter().enumerate().skip(place).find(|(_, (key, _))| !matches!(key, Value::Empty)).map(|(place, pair)| (place, pair.clone()))
                    }
                    _ => None,
                };
                found.map(|(place, pair)| {
                    if let Class::Iterator { at, .. } = &mut self.heap[iterator].class {
                        *at = place + 1;
                    }
                    pair
                })
            }
            Over::Names(all, object) => {
                let Some(key) = all.get(place).copied() else { return Ok(None) };
                let object = *object;
                // Pode ter sido apagado entretanto.
                if !self.has(object, key)? {
                    return self.next_of(iterator);
                }
                return Ok(Some(Value::Text(self.names.text(key))));
            }
            Over::Matches { regex, text, is_global } => {
                let (regex, text, is_global) = (*regex, text.clone(), *is_global);
                let found = self.exec(regex, &text)?;
                if found.is_nothing() || !is_global {
                    self.end_iterator(iterator);
                }
                if let Value::Object(found) = &found {
                    let whole = self.get(*found, Key::at(0))?;
                    if matches!(whole, Value::Text(text) if text.is_empty()) {
                        let last = self.get(regex, names::LAST_INDEX)?;
                        let last = self.to_whole(&last)?;
                        self.heap[regex].properties.set(names::LAST_INDEX, (last + 1.0).into(), WRITABLE);
                    }
                }
                return Ok((!found.is_nothing()).then_some(found));
            }
        };
        let Some((key, value)) = pair else {
            self.end_iterator(iterator);
            return Ok(None);
        };
        Ok(Some(match walk {
            Walk::Keys => key,
            Walk::Values => value,
            Walk::Entries => self.list(Vec::from([key, value])).into(),
        }))
    }

    fn end_iterator(&mut self, iterator: Ref) {
        if let Class::Iterator { over, .. } = &mut self.heap[iterator].class {
            *over = Over::Done;
        }
    }

    /// Avança o iterador guardado nesta posição da pilha. No fim deixa lá `undefined`.
    pub fn advance(&mut self, slot: usize) -> Answer<Option<Value>> {
        let Value::Object(iterator) = self.stack[slot] else { return Ok(None) };
        let result = if matches!(self.heap[iterator].class, Class::Iterator { .. }) {
            self.next_of(iterator)
        } else {
            self.step(iterator)
        };
        // Se foi ele que se queixou, já não é preciso avisá-lo de que acabou.
        if !matches!(result, Ok(Some(_))) {
            self.stack[slot] = Value::Undefined;
        }
        result
    }

    /// Pede o seguinte a um iterador qualquer.
    fn step(&mut self, iterator: Ref) -> Answer<Option<Value>> {
        if let Class::Generator(_) = &self.heap[iterator].class {
            let (value, is_done) = self.resume_generator(iterator, Resume::Next, Value::Undefined)?;
            return Ok((!is_done).then_some(value));
        }
        let answer = self.ask_next(&iterator.into())?;
        let Value::Object(answer) = answer else {
            let answer = self.preview(&answer);
            return Err(self.type_error(format!("Iterator result {answer} is not an object")));
        };
        if self.get(answer, names::DONE)?.is_true() {
            return Ok(None);
        }
        self.get(answer, names::VALUE).map(Some)
    }

    pub fn ask_next(&mut self, iterator: &Value) -> Answer {
        let next = self.get_of(iterator, names::NEXT)?;
        self.call(&next, iterator, &[])
    }

    /// Avisa um iterador de que não se quer mais.
    pub fn close_iterator(&mut self, iterator: &Value) -> Answer<()> {
        let Value::Object(object) = iterator else { return Ok(()) };
        if matches!(self.heap[*object].class, Class::Iterator { .. }) {
            return Ok(());
        }
        let method = self.get(*object, names::RETURN)?;
        if !method.is_nothing() {
            self.call(&method, iterator, &[])?;
        }
        Ok(())
    }

    /// Percorre tudo. A ação responde falso para parar.
    pub fn each(&mut self, source: &Value, mut action: impl FnMut(&mut Self, Value) -> Answer<bool>) -> Answer<()> {
        let iterator = self.iterate(source)?;
        let slot = self.stack.len();
        self.stack.push(iterator);
        while let Some(value) = self.advance(slot)? {
            let iterator = self.stack[slot].clone();
            // O valor tem de continuar vivo enquanto se trata dele.
            self.stack.push(value.clone());
            let result = action(self, value);
            self.stack.truncate(slot + 1);
            match result {
                Ok(true) => {}
                Ok(false) => {
                    self.close_iterator(&iterator)?;
                    break;
                }
                Err(thrown) => {
                    self.stack.push(thrown);
                    let _ = self.close_iterator(&iterator);
                    let thrown = self.stack.pop().unwrap_or_default();
                    self.stack.truncate(slot);
                    return Err(thrown);
                }
            }
        }
        self.stack.truncate(slot);
        Ok(())
    }

    /// Tudo o que ele dá, numa lista.
    pub fn collect_all(&mut self, source: &Value) -> Answer<Ref> {
        let list = self.list(Vec::new());
        let mut at = 0;
        self.each(source, |machine, value| {
            machine.room_for_item(at)?;
            at += 1;
            machine.push_to(list, value);
            Ok(true)
        })?;
        Ok(list)
    }

    /// Um iterador que nunca acaba enche a memória sem que ciclo nenhum dê por isso.
    pub fn room_for_item(&mut self, at: usize) -> Answer<()> {
        if at >= super::objects::LONGEST || at % 1024 == 0 && (self.spare)() < self.reserve {
            return Err(self.range_error("Invalid array length"));
        }
        Ok(())
    }

    pub fn push_to(&mut self, list: Ref, value: Value) {
        if let Class::Array(items) = &mut self.heap[list].class {
            items.push(value);
        }
    }

    /// `{ value, done }`
    pub fn answer(&mut self, value: Value, is_done: bool) -> Value {
        let answer = self.object();
        let properties = &mut self.heap[answer].properties;
        properties.set(names::VALUE, value, OPEN);
        properties.set(names::DONE, is_done.into(), OPEN);
        answer.into()
    }

    // Os geradores.

    /// Guarda a função de cima, com o que ela tem na pilha.
    fn pause(&mut self) -> Generator {
        let Some(frame) = self.frames.pop() else { return Generator::Done };
        let stack = self.stack.split_off(frame.base);
        self.stack.truncate(frame.base - 2);
        Generator::Paused(Box::new(Paused { frame, stack }))
    }

    /// A função acabou de entrar e ainda não correu nada.
    pub fn new_generator(&mut self, function: Ref, is_async: bool) -> Answer {
        let state = self.pause();
        // `pause` tira a função e o `this`, e quem chamou ainda os quer tirar.
        self.stack.extend([Value::Undefined, Value::Undefined]);
        let class = if is_async {
            Class::Async(Box::new(Task { state, promise: function, requests: Some(VecDeque::new()) }))
        } else {
            Class::Generator(state)
        };
        let generator = self.add(class, self.proto(Proto::Object));
        let parent = self.proto_of(function, if is_async { Proto::AsyncGenerator } else { Proto::Generator })?;
        self.heap[generator].parent = Some(parent);
        Ok(generator.into())
    }

    /// Continua uma função parada até ela parar outra vez.
    fn resume(&mut self, paused: Paused, how: Resume, value: Value) -> Answer<Outcome> {
        let Paused { mut frame, stack } = paused;
        let height = self.stack.len();
        let depth = self.frames.len();
        let is_fresh = frame.pc == 0;
        self.stack.extend([frame.function.into(), Value::Undefined]);
        frame.base = self.stack.len();
        self.stack.extend(stack);
        self.frames.push(frame);
        let result = match how {
            Resume::Next => {
                // Da primeira vez ninguém está à espera de um valor.
                if !is_fresh {
                    self.stack.push(value);
                }
                self.run()
            }
            Resume::Throw => self.run_throwing(value),
            Resume::Return => {
                self.returning = value;
                match self.run_throwing(Value::Empty) {
                    Err(Value::Empty) => Ok(Outcome::Return(core::mem::take(&mut self.returning))),
                    result => result,
                }
            }
        };
        // Se parou, quem chamou vai guardar a função; se não, não ficou nada.
        if !matches!(result, Ok(Outcome::Yield(_) | Outcome::Await(_))) {
            self.frames.truncate(depth);
            self.stack.truncate(height);
        }
        result
    }

    /// Continua um gerador. Responde o valor, e se acabou.
    pub fn resume_generator(&mut self, generator: Ref, how: Resume, value: Value) -> Answer<(Value, bool)> {
        let Class::Generator(state) = &mut self.heap[generator].class else {
            return Err(self.type_error("next method called on incompatible receiver"));
        };
        let paused = match core::mem::replace(state, Generator::Running) {
            Generator::Paused(paused) => paused,
            Generator::Running => return Err(self.type_error("Generator is already running")),
            Generator::Done => {
                *state = Generator::Done;
                return match how {
                    Resume::Next => Ok((Value::Undefined, true)),
                    Resume::Return => Ok((value, true)),
                    Resume::Throw => Err(value),
                };
            }
        };
        self.stack.push(generator.into());
        // Ainda nem começou: não há nada para arrumar.
        let result = if paused.frame.pc == 0 && how != Resume::Next {
            if how == Resume::Throw { Err(value) } else { Ok(Outcome::Return(value)) }
        } else {
            self.resume(*paused, how, value)
        };
        let (next, result) = match result {
            Ok(Outcome::Yield(value)) => (self.pause(), Ok((value, false))),
            Ok(Outcome::Return(value) | Outcome::Await(value)) => (Generator::Done, Ok((value, true))),
            Err(thrown) => (Generator::Done, Err(thrown)),
        };
        self.stack.pop();
        if let Class::Generator(state) = &mut self.heap[generator].class {
            *state = next;
        }
        result
    }

    /// `yield*`: dá ao de dentro o que se recebeu.
    pub fn delegate(&mut self, iterator: &Value, received: &Value) -> Answer<(Value, bool)> {
        let Value::Object(object) = iterator else { return Ok((Value::Undefined, true)) };
        match &self.heap[*object].class {
            Class::Generator(_) => return self.resume_generator(*object, Resume::Next, received.clone()),
            Class::Iterator { .. } => return Ok(self.next_of(*object)?.map_or((Value::Undefined, true), |value| (value, false))),
            _ => {}
        }
        let next = self.get(*object, names::NEXT)?;
        let answer = self.call(&next, iterator, &[received.clone()])?;
        let Value::Object(answer) = answer else { return Err(self.type_error("Iterator result is not an object")) };
        let is_done = self.get(answer, names::DONE)?.is_true();
        Ok((self.get(answer, names::VALUE)?, is_done))
    }

    // As promessas.

    pub fn promise(&mut self) -> Ref {
        let promise = Promise { state: State::Pending, waiting: Vec::new(), is_handled: false };
        self.add(Class::Promise(Box::new(promise)), self.proto(Proto::Promise))
    }

    /// Uma promessa já cumprida, ou o próprio valor se já for uma.
    pub fn promise_of(&mut self, value: &Value) -> Ref {
        if let Value::Object(object) = value {
            if matches!(self.heap[*object].class, Class::Promise(_)) {
                return *object;
            }
        }
        let promise = self.promise();
        self.resolve(promise, value.clone());
        promise
    }

    /// Cumpre a promessa com este valor. Se ele for outra promessa, fica à espera dela.
    pub fn resolve(&mut self, promise: Ref, value: Value) {
        let Value::Object(object) = value else { return self.settle(promise, State::Kept(value)) };
        if object == promise {
            let error = self.type_error("Chaining cycle detected for promise #<Promise>");
            return self.settle(promise, State::Broken(error));
        }
        match self.get(object, names::THEN) {
            Ok(then) if self.is_function(&then) => self.jobs.push_back(Job::Follow { promise, target: value, then }),
            Ok(_) => self.settle(promise, State::Kept(value)),
            Err(thrown) => self.settle(promise, State::Broken(thrown)),
        }
    }

    pub fn reject(&mut self, promise: Ref, reason: Value) {
        self.settle(promise, State::Broken(reason));
    }

    fn settle(&mut self, promise: Ref, state: State) {
        let Class::Promise(inside) = &mut self.heap[promise].class else { return };
        if !matches!(inside.state, State::Pending) {
            return;
        }
        inside.state = state.clone();
        let is_unhandled = matches!(state, State::Broken(_)) && !inside.is_handled;
        let waiting = core::mem::take(&mut inside.waiting);
        let (is_broken, value) = match state {
            State::Broken(value) => (true, value),
            State::Kept(value) => (false, value),
            State::Pending => return,
        };
        self.jobs.extend(waiting.into_iter().map(|waiter| Job::Wake { waiter, is_broken, value: value.clone() }));
        if is_unhandled {
            self.unhandled.push(promise);
        }
    }

    pub fn wait(&mut self, promise: Ref, waiter: Waiter) {
        let Class::Promise(inside) = &mut self.heap[promise].class else { return };
        inside.is_handled = true;
        let (is_broken, value) = match &inside.state {
            State::Pending => return inside.waiting.push(waiter),
            State::Kept(value) => (false, value.clone()),
            State::Broken(value) => (true, value.clone()),
        };
        self.jobs.push_back(Job::Wake { waiter, is_broken, value });
    }

    /// As duas funções que se dão a quem faz uma promessa.
    pub fn resolvers(&mut self, promise: Ref) -> (Value, Value) {
        // As duas partilham este objeto: só conta a primeira que se chamar.
        let used = self.cell(false.into());
        let data = || Vec::from([Value::from(promise), used.into()]);
        fn is_first(machine: &mut Machine, call: &Call) -> bool {
            let Value::Object(used) = machine.data(call, 1) else { return false };
            let Class::Cell(used) = &mut machine.heap[used].class else { return false };
            !core::mem::replace(used, true.into()).is_true()
        }
        let keep = self.quick(
            |machine, call| {
                if is_first(machine, call) {
                    if let Value::Object(promise) = machine.data(call, 0) {
                        machine.resolve(promise, machine.argument(call, 0));
                    }
                }
                Ok(Value::Undefined)
            },
            data(),
        );
        let fail = self.quick(
            |machine, call| {
                if is_first(machine, call) {
                    if let Value::Object(promise) = machine.data(call, 0) {
                        machine.reject(promise, machine.argument(call, 0));
                    }
                }
                Ok(Value::Undefined)
            },
            data(),
        );
        (keep, fail)
    }

    /// `promessa.then(...)`
    pub fn then(&mut self, promise: Ref, kept: Value, broken: Value) -> Ref {
        let next = self.promise();
        self.wait(promise, Waiter::Then { kept, broken, next: Some(next) });
        next
    }

    /// Faz tudo o que ficou para quando o programa parasse.
    pub fn run_jobs(&mut self) {
        while let Some(job) = self.jobs.pop_front() {
            if self.is_stopped {
                self.jobs.clear();
                return;
            }
            let mark = self.temps.len();
            match job {
                Job::Wake { waiter: Waiter::Then { kept, broken, next }, is_broken, value } => {
                    let handler = if is_broken { broken } else { kept };
                    let result = match (self.is_function(&handler), is_broken) {
                        (true, _) => {
                            // Presos à pilha: a função pode demorar e o lixo passar entretanto.
                            self.stack.push(next.map_or(Value::Undefined, Value::from));
                            let result = self.call(&handler, &Value::Undefined, &[value]);
                            self.stack.pop();
                            result
                        }
                        (false, false) => Ok(value),
                        (false, true) => Err(value),
                    };
                    match (result, next) {
                        (Ok(value), Some(next)) => self.resolve(next, value),
                        (Err(thrown), Some(next)) => self.reject(next, thrown),
                        (Err(thrown), None) => self.complain(&thrown),
                        (Ok(_), None) => {}
                    }
                }
                Job::Wake { waiter: Waiter::Function(task), is_broken, value } => self.continue_task(task, if is_broken { Resume::Throw } else { Resume::Next }, value),
                Job::Follow { promise, target, then } => {
                    let (keep, fail) = self.resolvers(promise);
                    self.stack.push(fail.clone());
                    let result = self.call(&then, &target, &[keep, fail]);
                    let fail = self.stack.pop().unwrap_or_default();
                    if let Err(thrown) = result {
                        let _ = self.call(&fail, &Value::Undefined, &[thrown]);
                    }
                }
                Job::Call { function, arguments } => {
                    if let Err(thrown) = self.call(&function, &Value::Undefined, &arguments) {
                        self.complain(&thrown);
                    }
                }
            }
            self.temps.truncate(mark);
            if self.heap.fresh > self.heap.limit && self.frames.is_empty() {
                self.collect();
            }
        }
        for promise in core::mem::take(&mut self.unhandled) {
            if let Class::Promise(inside) = &self.heap[promise].class {
                if let (false, State::Broken(reason)) = (inside.is_handled, &inside.state) {
                    let reason = reason.clone();
                    let who = self.refused.clone();
                    if !self.is_function(&who) || self.call(&who, &Value::Undefined, &[promise.into(), reason.clone()]).is_err() {
                        self.complain(&reason);
                    }
                }
            }
        }
    }

    /// Ninguém apanhou este erro: vai para a lista das queixas.
    pub fn complain(&mut self, thrown: &Value) {
        if self.is_stopped {
            return;
        }
        let text = match thrown {
            Value::Object(object) => match self.heap[*object].properties.get(names::STACK) {
                Some(Property { value: Value::Text(text), .. }) => text.show(),
                _ => self.preview(thrown),
            },
            other => self.preview(other),
        };
        self.complaints.push(format!("Uncaught {text}"));
    }

    // As funções `async`.

    /// A função acabou de entrar: corre até ao primeiro `await`. Responde a promessa.
    pub fn start_async(&mut self) -> Value {
        let promise = self.promise();
        let base = self.frames.last().map_or(2, |frame| frame.base);
        // Presa no lugar da função, que já está na lista das que correm.
        self.stack[base - 2] = promise.into();
        let result = self.run();
        let task = Task { state: Generator::Running, promise, requests: None };
        match result {
            Ok(Outcome::Await(value)) => {
                let state = self.pause();
                let task = self.add(Class::Async(Box::new(Task { state, ..task })), self.proto(Proto::Object));
                self.sleep(task, &value);
            }
            Ok(Outcome::Return(value) | Outcome::Yield(value)) => self.resolve(promise, value),
            Err(thrown) => self.reject(promise, thrown),
        }
        // Quem chamou ainda vai tirar a função e o `this`.
        self.stack.truncate(base - 2);
        self.stack.extend([Value::Undefined, Value::Undefined]);
        promise.into()
    }

    /// Começa um módulo, com estas variáveis já feitas: corre até ter as funções prontas,
    /// e fica parado até `continue_task` o mandar seguir. Responde a tarefa e a promessa dela.
    pub(super) fn start_paused(&mut self, function: Ref, slots: &[(u32, Value)]) -> Answer<(Ref, Ref)> {
        let Class::Closure(closure) = &self.heap[function].class else { return Err(Value::Undefined) };
        let code = closure.code.clone();
        let height = self.stack.len();
        self.stack.extend([function.into(), Value::Undefined]);
        self.push_frame(code, function, height + 2, Value::Undefined, Value::Undefined, Role::Normal, true)?;
        for (slot, value) in slots {
            self.stack[height + 2 + *slot as usize] = value.clone();
        }
        let promise = self.promise();
        self.temps.push(promise);
        let result = self.run().map(|_| {
            let state = self.pause();
            let task = self.add(Class::Async(Box::new(Task { state, promise, requests: None })), self.proto(Proto::Object));
            (task, promise)
        });
        self.stack.truncate(height);
        result
    }

    /// A função fica à espera deste valor.
    fn sleep(&mut self, task: Ref, value: &Value) {
        self.temps.push(task);
        let promise = self.promise_of(value);
        self.wait(promise, Waiter::Function(task));
    }

    pub(super) fn continue_task(&mut self, task: Ref, how: Resume, value: Value) {
        let Class::Async(inside) = &mut self.heap[task].class else { return };
        let Generator::Paused(paused) = core::mem::replace(&mut inside.state, Generator::Running) else { return };
        let promise = inside.promise;
        let is_generator = inside.requests.is_some();
        self.stack.push(task.into());
        let result = self.resume(*paused, how, value);
        match result {
            Ok(Outcome::Await(value)) => {
                let state = self.pause();
                self.set_task(task, state);
                self.sleep(task, &value);
            }
            Ok(Outcome::Yield(value)) => {
                let state = self.pause();
                self.set_task(task, state);
                self.finish_request(task, Ok((value, false)));
            }
            Ok(Outcome::Return(value)) => {
                self.set_task(task, Generator::Done);
                if is_generator { self.finish_request(task, Ok((value, true))) } else { self.resolve(promise, value) }
            }
            Err(thrown) => {
                self.set_task(task, Generator::Done);
                if is_generator { self.finish_request(task, Err(thrown)) } else { self.reject(promise, thrown) }
            }
        }
        self.stack.pop();
    }

    fn set_task(&mut self, task: Ref, state: Generator) {
        if let Class::Async(inside) = &mut self.heap[task].class {
            inside.state = state;
        }
    }

    /// Alguém pediu o seguinte a um gerador `async`. Responde a promessa.
    pub fn request(&mut self, task: Ref, how: Resume, value: Value) -> Answer {
        let promise = self.promise();
        let Class::Async(inside) = &mut self.heap[task].class else {
            return Err(self.type_error("next method called on incompatible receiver"));
        };
        let Some(requests) = &mut inside.requests else { return Ok(promise.into()) };
        requests.push_back((how, value, promise));
        if requests.len() == 1 {
            self.serve(task);
        }
        Ok(promise.into())
    }

    /// Trata do pedido mais antigo.
    fn serve(&mut self, task: Ref) {
        let Class::Async(inside) = &self.heap[task].class else { return };
        let Some((how, value, _)) = inside.requests.as_ref().and_then(|requests| requests.front()) else { return };
        let (how, value) = (*how, value.clone());
        let is_fresh = matches!(&inside.state, Generator::Paused(paused) if paused.frame.pc == 0);
        if matches!(inside.state, Generator::Done) || is_fresh && how != Resume::Next {
            self.set_task(task, Generator::Done);
            return self.finish_request(task, match how {
                Resume::Next => Ok((Value::Undefined, true)),
                Resume::Return => Ok((value, true)),
                Resume::Throw => Err(value),
            });
        }
        self.continue_task(task, how, value);
    }

    fn finish_request(&mut self, task: Ref, result: Answer<(Value, bool)>) {
        let Class::Async(inside) = &mut self.heap[task].class else { return };
        let Some((_, _, promise)) = inside.requests.as_mut().and_then(VecDeque::pop_front) else { return };
        match result {
            Ok((value, is_done)) => {
                let answer = self.answer(value, is_done);
                self.resolve(promise, answer);
            }
            Err(thrown) => self.reject(promise, thrown),
        }
        self.serve(task);
    }
}
