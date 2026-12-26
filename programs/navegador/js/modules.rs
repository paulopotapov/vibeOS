//! Os módulos: programas que dão variáveis uns aos outros.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use super::code::{Code, Source};
use super::compiler;
use super::machine::{Machine, Proto};
use super::names::{self, Key};
use super::parser;
use super::tree::{Export, Links};
use super::value::*;

#[derive(Clone, PartialEq)]
pub enum Stage {
    /// Percebido, mas ainda não correu.
    Ready,
    Started,
}

pub struct Module {
    pub address: String,
    code: Rc<Code>,
    links: Links,
    /// Que módulo é cada um dos que ele pede. `None` se ainda não chegou.
    pub needs: Vec<Option<usize>>,
    /// As variáveis que ele dá.
    cells: Vec<(Key, Ref)>,
    namespace: Option<Ref>,
    stage: Stage,
    /// Parado à espera de correr, com as funções já feitas, e a promessa de quando acabar.
    task: Option<(Ref, Ref)>,
    /// A promessa de quando acabar de correr.
    done: Option<Ref>,
}

impl Module {
    pub fn mark(&self, heap: &mut Heap) {
        self.cells.iter().map(|(_, cell)| cell).chain(&self.namespace).chain(&self.done).chain(self.task.iter().flat_map(|(task, result)| [task, result])).for_each(|object| heap.mark(*object));
    }

    /// Os endereços do que ele pede, como estão escritos.
    pub fn wants(&self) -> Vec<String> {
        self.links.modules.iter().map(|name| name.show()).collect()
    }
}

impl Machine {
    /// Percebe um programa. As queixas já vêm prontas para se atirar.
    pub fn compile(&mut self, name: &str, text: &str, is_module: bool) -> Answer<(Rc<Code>, Links)> {
        let program = match parser::parse(text, &mut self.names, is_module) {
            Ok(program) => program,
            Err(mistake) => {
                let error = self.error(Proto::SyntaxError, mistake.text);
                if let Value::Object(error) = error {
                    let text = format!("{}\n    at {name}:{}", self.describe_error(error), mistake.line);
                    self.heap[error].properties.set(names::STACK, text.into(), HIDDEN);
                }
                return Err(error);
            }
        };
        let source = Source { name: name.into(), text: text.into() };
        let code = compiler::compile(&program, source, &mut self.names, is_module).map_err(|text| self.error(Proto::SyntaxError, text))?;
        Ok((code, program.links))
    }

    pub fn closure(&mut self, code: Rc<Code>) -> Ref {
        let closure = Closure { code, outside: Rc::from([]), home: None, fields: None };
        self.add(Class::Closure(closure.into()), self.proto(Proto::Function))
    }

    /// Corre um programa e responde o que vale a última linha dele.
    pub fn eval(&mut self, name: &str, text: &str) -> Answer {
        let (code, _) = self.compile(name, text, false)?;
        let function = self.closure(code);
        let global = self.global.into();
        self.call(&function.into(), &global, &[])
    }

    pub fn find_module(&self, address: &str) -> Option<usize> {
        self.modules.iter().position(|module| module.address == address)
    }

    /// Junta um módulo aos que já se conhecem.
    pub fn add_module(&mut self, address: &str, text: &str) -> Answer<usize> {
        let (code, links) = self.compile(address, text, true)?;
        let cells = code.exports.iter().map(|exported| (exported.name, exported.slot, exported.is_var)).collect::<Vec<_>>();
        let mut own: Vec<(u32, Ref)> = Vec::new();
        let mut all = Vec::new();
        for (name, slot, is_var) in cells {
            // Uma variável pode ter vários nomes cá fora.
            let known = own.iter().find(|(other, _)| *other == slot).map(|(_, cell)| *cell);
            let cell = known.unwrap_or_else(|| self.cell(if is_var { Value::Undefined } else { Value::Empty }));
            own.push((slot, cell));
            all.push((name, cell));
        }
        let needs = links.modules.iter().map(|_| None).collect();
        self.modules.push(Module { address: address.into(), code, links, needs, cells: all, namespace: None, stage: Stage::Ready, task: None, done: None });
        Ok(self.modules.len() - 1)
    }

    /// Onde vive o que o módulo dá com este nome.
    fn find_export(&mut self, module: usize, name: Key, depth: usize) -> Option<Ref> {
        let inside = self.modules.get(module).filter(|_| depth < 100)?;
        if let Some((_, cell)) = inside.cells.iter().find(|(other, _)| *other == name) {
            return Some(*cell);
        }
        let mut all = Vec::new();
        for export in &inside.links.exports {
            match export {
                Export::From { module, theirs, name: own } if *own == name => {
                    let from = inside.needs.get(*module).copied().flatten()?;
                    return match theirs {
                        Some(theirs) => {
                            let theirs = *theirs;
                            self.find_export(from, theirs, depth + 1)
                        }
                        None => {
                            let namespace = self.namespace(from);
                            Some(self.cell(namespace.into()))
                        }
                    };
                }
                Export::All { module } => all.extend(inside.needs.get(*module).copied().flatten()),
                _ => {}
            }
        }
        if name == names::DEFAULT {
            return None;
        }
        all.into_iter().find_map(|from| self.find_export(from, name, depth + 1))
    }

    fn export_names(&self, module: usize, out: &mut Vec<Key>, depth: usize) {
        let Some(inside) = self.modules.get(module).filter(|_| depth < 100) else { return };
        for export in &inside.links.exports {
            match export {
                Export::Own { name, .. } | Export::From { name, .. } if depth == 0 || *name != names::DEFAULT => out.push(*name),
                Export::All { module } => {
                    if let Some(from) = inside.needs.get(*module).copied().flatten() {
                        self.export_names(from, out, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }

    /// O módulo como objeto, para `import * as nome`.
    pub fn namespace(&mut self, module: usize) -> Ref {
        if let Some(namespace) = self.modules[module].namespace {
            return namespace;
        }
        let namespace = self.object();
        self.heap[namespace].parent = None;
        self.modules[module].namespace = Some(namespace);
        let mut all = Vec::new();
        self.export_names(module, &mut all, 0);
        let texts = &self.names;
        all.sort_by_key(|name| texts.text(*name));
        all.dedup();
        for name in all {
            if let Some(cell) = self.find_export(module, name, 0) {
                let getter = self.native(name, 0, read_cell, Vec::from([cell.into()]));
                self.heap[namespace].properties.set(name, Value::Accessor(Some(getter), None), ENUMERABLE);
            }
        }
        self.heap[namespace].properties.set(names::TO_STRING_TAG, "Module".into(), 0);
        self.heap[namespace].is_closed = true;
        namespace
    }

    /// Prepara este módulo e os que ele pede, antes de algum deles correr. Assim, mesmo em
    /// círculo, as funções de uns já existem quando os outros as chamam.
    fn prepare(&mut self, module: usize) {
        let mut all = Vec::from([module]);
        let mut at = 0;
        while let Some(module) = all.get(at).copied() {
            at += 1;
            let inside = &self.modules[module];
            if inside.stage != Stage::Ready || inside.task.is_some() {
                continue;
            }
            all.extend(inside.needs.iter().flatten().filter(|need| !all.contains(need)).copied().collect::<Vec<_>>());
            match self.instantiate(module) {
                Ok(task) => self.modules[module].task = Some(task),
                Err(thrown) => {
                    let done = self.promise();
                    self.modules[module].done = Some(done);
                    self.modules[module].stage = Stage::Started;
                    self.reject(done, thrown);
                }
            }
        }
    }

    /// Corre um módulo, depois dos que ele pede. Responde a promessa de quando acabar.
    pub fn run_module(&mut self, module: usize) -> Ref {
        self.prepare(module);
        if let Some(done) = self.modules[module].done {
            return done;
        }
        let done = self.promise();
        self.modules[module].done = Some(done);
        self.modules[module].stage = Stage::Started;
        let needs = self.modules[module].needs.clone();
        // Os que pedem uns aos outros em círculo já começaram, e não se espera por eles.
        let mut waiting = Vec::new();
        for need in needs.into_iter().flatten() {
            if self.modules[need].stage == Stage::Ready {
                self.run_module(need);
            }
            if let Some(other) = self.modules[need].done {
                match &self.heap[other].class {
                    Class::Promise(inside) => match &inside.state {
                        State::Broken(reason) => {
                            let reason = reason.clone();
                            self.reject(done, reason);
                            return done;
                        }
                        State::Pending if !self.is_circular(need, module) => waiting.push(other),
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
        if waiting.is_empty() {
            self.start_module(module, done);
            return done;
        }
        // Algum ainda está a meio de um `await`: este só começa depois.
        let left = self.cell(waiting.len().into());
        for other in waiting {
            let start = self.quick(
                |machine, call| {
                    let (Value::Object(left), Value::Number(module), Value::Object(done)) = (machine.data(call, 0), machine.data(call, 1), machine.data(call, 2)) else {
                        return Ok(Value::Undefined);
                    };
                    let mut is_last = false;
                    if let Class::Cell(Value::Number(left)) = &mut machine.heap[left].class {
                        *left -= 1.0;
                        is_last = *left == 0.0;
                    }
                    if is_last {
                        machine.start_module(module as usize, done);
                    }
                    Ok(Value::Undefined)
                },
                Vec::from([left.into(), module.into(), done.into()]),
            );
            let fail = self.resolvers(done).1;
            self.wait(other, Waiter::Then { kept: start, broken: fail, next: None });
        }
        done
    }

    /// `from` também acaba por pedir `wanted`?
    fn is_circular(&self, from: usize, wanted: usize) -> bool {
        let mut seen = Vec::from([from]);
        let mut at = 0;
        while let Some(module) = seen.get(at).copied() {
            at += 1;
            for need in self.modules[module].needs.iter().flatten() {
                if *need == wanted {
                    return true;
                }
                if !seen.contains(need) {
                    seen.push(*need);
                }
            }
        }
        false
    }

    fn start_module(&mut self, module: usize, done: Ref) {
        let Some((task, result)) = self.modules[module].task else { return self.resolve(done, Value::Undefined) };
        let (keep, fail) = self.resolvers(done);
        self.wait(result, Waiter::Then { kept: keep, broken: fail, next: None });
        self.continue_task(task, Resume::Next, Value::Undefined);
        // Se não teve de esperar por nada, já se sabe como acabou.
        if let Class::Promise(inside) = &self.heap[result].class {
            match inside.state.clone() {
                State::Kept(_) => self.resolve(done, Value::Undefined),
                State::Broken(reason) => self.reject(done, reason),
                State::Pending => {}
            }
        }
    }

    /// Liga as variáveis do módulo às dos outros e faz as funções dele.
    fn instantiate(&mut self, module: usize) -> Answer<(Ref, Ref)> {
        let code = self.modules[module].code.clone();
        let mut slots: Vec<(u32, Value)> = Vec::new();
        for (exported, (_, cell)) in code.exports.iter().zip(&self.modules[module].cells) {
            slots.push((exported.slot, (*cell).into()));
        }
        for (slot, from, theirs) in &code.imports {
            let need = self.modules[module].needs.get(*from).copied().flatten();
            let Some(need) = need else {
                let wanted = self.modules[module].wants().get(*from).cloned().unwrap_or_default();
                return Err(self.type_error(format!("Failed to resolve module specifier \"{wanted}\"")));
            };
            let value = match theirs {
                None => self.namespace(need),
                Some(name) => match self.find_export(need, *name, 0) {
                    Some(cell) => cell,
                    None => {
                        let (address, name) = (self.modules[need].address.clone(), self.names.text(*name).show());
                        return Err(self.error(Proto::SyntaxError, format!("The requested module '{address}' does not provide an export named '{name}'")));
                    }
                },
            };
            slots.push((*slot, value.into()));
        }
        let function = self.closure(code);
        self.start_paused(function, &slots)
    }
}

/// O valor de uma variável de outro módulo.
fn read_cell(machine: &mut Machine, call: &super::machine::Call) -> Answer {
    let Value::Object(cell) = machine.data(call, 0) else { return Ok(Value::Undefined) };
    match &machine.heap[cell].class {
        Class::Cell(Value::Empty) => Err(machine.error(Proto::ReferenceError, "Cannot access a module variable before initialization")),
        Class::Cell(value) => Ok(value.clone()),
        _ => Ok(Value::Undefined),
    }
}
