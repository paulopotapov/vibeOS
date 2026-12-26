//! Transforma um programa já percebido em instruções.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::OnceCell;

use super::code::{Capture, Code, Constant, Exported, Failure, Op, Pending, Source};
use super::names::{self, Key, Names};
use super::parser;
use super::text::Text;
use super::tree::{self, Case, Class, Declared, Each, Export, Expr, Kind, Lazy, Line, Member, Name, Pattern, Program, Property, Role, Scope, Slot, Sort, Statement};
use super::value::{CONFIGURABLE, ENUMERABLE, WRITABLE};

#[derive(Clone, Copy)]
struct Local {
    key: Key,
    slot: u32,
    kind: Kind,
    /// Vive no monte porque outra função também a usa.
    is_cell: bool,
    /// Já tem valor de certeza.
    is_ready: bool,
    /// A que tinha o mesmo nome e ficou tapada.
    hides: Option<u32>,
}

/// O que há à volta de uma instrução, para quando se salta para fora.
#[derive(Clone)]
enum Around<'a> {
    /// Onde se pode fazer `break` e, nos ciclos, `continue`: os saltos ainda por acertar.
    Exit { labels: Vec<Key>, is_loop: bool, breaks: Vec<usize>, continues: Vec<usize> },
    /// O iterador nesta posição, e se é preciso esperar por ele.
    Iterator(u32, bool),
    /// Uma armadilha do `try`, sem mais nada a fazer.
    Trap,
    /// E quantas variáveis se viam onde ele está escrito.
    Finally(&'a Line, usize),
}

struct Function<'a> {
    ops: Vec<Op>,
    constants: Vec<Constant>,
    functions: Vec<Rc<Code>>,
    templates: Vec<Vec<(Option<Text>, Text)>>,
    captures: Vec<Capture>,
    /// De que espécie é cada variável que veio de fora.
    kinds: Vec<Kind>,
    locals: Vec<Local>,
    /// Onde está a última variável de cada nome, e cada uma das que vêm de fora.
    places: BTreeMap<Key, u32>,
    outer: BTreeMap<Key, u32>,
    next: u32,
    most: u32,
    around: Vec<Around<'a>>,
    lines: Vec<(u32, u32)>,
    calls: Vec<(u32, Vec<Key>)>,
    local_names: Vec<(u32, u32, Key)>,
    /// A última posição para onde se salta.
    target: usize,
    /// Os saltos dos `?.` que não encontram nada, por acertar.
    chains: Vec<Vec<usize>>,
    sort: Sort,
    is_async: bool,
    is_generator: bool,
}

impl Function<'_> {
    fn add(&mut self, mut local: Local) {
        local.hides = self.places.insert(local.key, self.locals.len() as u32);
        self.locals.push(local);
    }

    fn local(&self, key: Key) -> Option<&Local> {
        self.places.get(&key).map(|at| &self.locals[*at as usize])
    }

    /// Ficam só as `count` primeiras.
    fn keep(&mut self, count: usize) {
        while self.locals.len() > count {
            if let Some(local) = self.locals.pop() {
                match local.hides {
                    Some(before) => self.places.insert(local.key, before),
                    None => self.places.remove(&local.key),
                };
            }
        }
    }
}

enum Place {
    Local(Local),
    Outside(u32, Kind),
    Global,
}

pub struct Compiler<'a> {
    names: &'a mut Names,
    source: Rc<Source>,
    all: Vec<Function<'a>>,
    /// As variáveis dos `with` à volta.
    withs: Vec<Key>,
    /// As variáveis de fora da função que se vai compilar, quando foi deixada para depois.
    preset: Option<(Vec<Capture>, Vec<Kind>)>,
}

/// Uma coisa que não se consegue fazer: a mensagem.
type Done<T = ()> = Result<T, String>;

/// Junta os pares de instruções que mais se repetem.
fn fuse(ops: &mut [Op]) {
    let mut at = 0;
    while at + 1 < ops.len() {
        let fused = match (ops[at], ops[at + 1]) {
            (Op::Local(slot), Op::Member(_)) => Some(Op::LocalMember(slot)),
            (Op::Local(slot), Op::Local(_)) if !matches!(ops.get(at + 2), Some(Op::Member(_))) => Some(Op::LocalLocal(slot)),
            (Op::Small(number), Op::Case(_)) => Some(Op::SmallCase(number)),
            (Op::Constant(place), Op::Case(_)) => Some(Op::ConstantCase(place)),
            (Op::Same, Op::JumpIfFalse(_)) => Some(Op::SameJump),
            (Op::NotSame, Op::JumpIfFalse(_)) => Some(Op::NotSameJump),
            (Op::Less, Op::JumpIfFalse(_)) => Some(Op::LessJump),
            _ => None,
        };
        match fused {
            Some(fused) => {
                ops[at] = fused;
                at += 2;
            }
            None => at += 1,
        }
    }
}

/// Compila agora uma função que se tinha deixado para depois.
pub fn compile_lazy(stub: &Code, names: &mut Names, is_module: bool) -> Done<Rc<Code>> {
    let Some(pending) = &stub.lazy else { return Err("Not lazy".into()) };
    let mut function = parser::parse_lazy(&stub.source.text, names, &pending.info, is_module).map_err(|mistake| mistake.text)?;
    if pending.itself {
        if let Some(function) = Rc::get_mut(&mut function) {
            function.scope.names.push(Declared { key: pending.info.name, kind: Kind::Itself, captured: true });
        }
    }
    // As variáveis de fora já se sabem: têm de ficar pela mesma ordem.
    let preset = Some((stub.captures.clone(), pending.kinds.clone()));
    let mut compiler = Compiler { names, source: stub.source.clone(), all: Vec::new(), withs: Vec::new(), preset };
    let mut code = compiler.function(&function)?;
    (code.name, code.range, code.is_class) = (stub.name, stub.range, stub.is_class);
    Ok(Rc::new(code))
}

/// O programa inteiro. Com `is_module`, o que se importa e exporta fica em variáveis.
pub fn compile(program: &Program, source: Source, names: &mut Names, is_module: bool) -> Done<Rc<Code>> {
    let mut compiler = Compiler { names, source: Rc::new(source), all: Vec::new(), withs: Vec::new(), preset: None };
    let function = &program.function;
    compiler.begin(function);
    let (mut imports, mut exports) = (Vec::new(), Vec::new());
    if is_module {
        compiler.open(&function.scope, true);
        for local in compiler.now().locals.clone() {
            if let Kind::Import(theirs) = local.kind {
                let module = program.links.imports.iter().find(|(key, _)| *key == local.key).map_or(0, |(_, module)| *module);
                imports.push((local.slot, module, theirs));
            }
        }
        for export in &program.links.exports {
            if let Export::Own { local, name } = export {
                let found = compiler.now().locals.iter().find(|one| one.key == *local).copied();
                let found = found.ok_or_else(|| format!("Export '{}' is not defined in module", compiler.names.text(*local).show()))?;
                exports.push(Exported { slot: found.slot, name: *name, is_var: found.kind == Kind::Var });
            }
        }
        // Quem prepara o módulo é que faz estas variáveis, para os outros já as verem.
        let is_exported = |slot: &u32| exports.iter().any(|exported| exported.slot == *slot);
        compiler.now().ops.retain(|op| !matches!(op, Op::Clear(slot) | Op::MakeCell(slot) if is_exported(slot)));
    } else {
        for Declared { key, kind, .. } in &function.scope.names {
            compiler.emit(match kind {
                Kind::Var => Op::DeclareGlobal(*key),
                Kind::Const => Op::DeclareConstant(*key),
                _ => Op::DeclareLexical(*key),
            });
        }
    }
    compiler.hoist(&function.body)?;
    if is_module {
        // Pára aqui: as funções de todos os módulos têm de existir antes de algum correr.
        compiler.emit(Op::Undefined);
        compiler.emit(Op::Yield);
        compiler.emit(Op::Pop);
    }
    let (last, first) = function.body.split_last().map_or((None, &function.body[..]), |(last, first)| (Some(last), first));
    first.iter().try_for_each(|line| compiler.line(line))?;
    match last {
        // Um programa vale o que valer a última linha.
        Some(Line { statement: Statement::Expr(value), number }) if !is_module => {
            compiler.mark(*number);
            compiler.expr(value)?;
            compiler.emit(Op::Return);
        }
        Some(line) => compiler.line(line)?,
        None => {}
    }
    let mut code = compiler.finish(function);
    (code.imports, code.exports) = (imports, exports);
    Ok(Rc::new(code))
}

impl<'a> Compiler<'a> {
    fn now(&mut self) -> &mut Function<'a> {
        self.all.last_mut().expect("há sempre uma função")
    }

    fn begin(&mut self, function: &tree::Function) {
        let (captures, kinds) = self.preset.take().unwrap_or_default();
        let outer = captures.iter().enumerate().map(|(at, capture)| (capture.key, at as u32)).collect();
        self.all.push(Function {
            ops: Vec::new(),
            constants: Vec::new(),
            functions: Vec::new(),
            templates: Vec::new(),
            captures,
            kinds,
            locals: Vec::new(),
            places: BTreeMap::new(),
            outer,
            next: 0,
            most: 0,
            around: Vec::new(),
            lines: Vec::from([(0, function.line)]),
            calls: Vec::new(),
            local_names: Vec::new(),
            target: 0,
            chains: Vec::new(),
            sort: function.sort,
            is_async: function.is_async,
            is_generator: function.is_generator,
        });
    }

    fn finish(&mut self, function: &tree::Function) -> Code {
        self.emit(Op::Undefined);
        self.finish_return();
        let done = self.all.pop().expect("há sempre uma função");
        let mut code = self.empty_code(function);
        (code.ops, code.constants, code.functions, code.templates, code.captures) = (done.ops, done.constants, done.functions, done.templates, done.captures);
        (code.params, code.locals) = (function.params.len() as u32, done.most);
        code.length = function.params.iter().take_while(|slot| slot.default.is_none()).count() as u32;
        (code.local_names, code.lines, code.calls) = (done.local_names, done.lines, done.calls);
        fuse(&mut code.ops);
        code.ops.shrink_to_fit();
        code.constants.shrink_to_fit();
        code.functions.shrink_to_fit();
        code.lines.shrink_to_fit();
        code.local_names.shrink_to_fit();
        code.calls.shrink_to_fit();
        code
    }

    // Instruções e saltos.

    fn emit(&mut self, op: Op) -> usize {
        let function = self.now();
        let at = function.ops.len();
        if op == Op::Pop && function.target != at {
            // Guardar e a seguir deitar fora faz-se de uma vez.
            let merged = match function.ops.last() {
                Some(Op::SetLocal(slot)) => Some(Op::PutLocal(*slot)),
                Some(Op::SetMember(key)) => Some(Op::PutMember(*key)),
                Some(Op::SetIndex) => Some(Op::PutIndex),
                _ => None,
            };
            if let Some(merged) = merged {
                function.ops[at - 1] = merged;
                return at - 1;
            }
        }
        function.ops.push(op);
        at
    }

    /// Esta linha é a das instruções que vêm a seguir.
    fn mark(&mut self, line: u32) {
        let function = self.now();
        let at = function.ops.len() as u32;
        match function.lines.last_mut() {
            Some((_, last)) if *last == line => {}
            Some((from, last)) if *from == at => *last = line,
            _ => function.lines.push((at, line)),
        }
    }

    fn here(&mut self) -> usize {
        let function = self.now();
        function.target = function.ops.len();
        function.target
    }

    /// Acerta um salto que já se escreveu para aqui.
    fn land(&mut self, jump: usize) {
        let here = self.here();
        self.aim(jump, here);
    }

    fn land_all(&mut self, jumps: Vec<usize>) {
        jumps.into_iter().for_each(|jump| self.land(jump));
    }

    fn aim(&mut self, jump: usize, to: usize) {
        let to = to as u32;
        match &mut self.now().ops[jump] {
            Op::Jump(target)
            | Op::Loop(target)
            | Op::JumpIfFalse(target)
            | Op::JumpIfTrue(target)
            | Op::And(target)
            | Op::Or(target)
            | Op::OrNothing(target)
            | Op::JumpIfNothing(target)
            | Op::Default(target)
            | Op::Case(target)
            | Op::Catch(target)
            | Op::Finally(target)
            | Op::Next(_, target)
            | Op::Unpack(target)
            | Op::Delegate(_, target) => *target = to,
            other => unreachable!("{other:?} não salta"),
        }
    }

    fn number(&mut self, number: f64) {
        let small = number as i32;
        if f64::from(small).to_bits() == number.to_bits() {
            self.emit(Op::Small(small));
            return;
        }
        let place = self.constant(Constant::Number(number));
        self.emit(Op::Constant(place));
    }

    fn constant(&mut self, constant: Constant) -> u32 {
        let constants = &mut self.now().constants;
        constants.push(constant);
        constants.len() as u32 - 1
    }

    fn text(&mut self, text: &Text) {
        let place = self.constant(Constant::Text(text.clone()));
        self.emit(Op::Constant(place));
    }

    fn fail(&mut self, failure: Failure, text: &str) {
        let place = self.constant(Constant::Text(text.into()));
        self.emit(Op::Fail(failure, place));
    }

    /// O nome de uma propriedade, como valor.
    fn key(&mut self, key: Key) {
        match key.position() {
            Some(position) => self.number(position.into()),
            None => {
                let text = self.names.text(key);
                self.text(&text);
            }
        }
    }

    // As variáveis.

    /// Uma variável sem nome.
    fn slot(&mut self) -> u32 {
        let function = self.now();
        function.next += 1;
        function.most = function.most.max(function.next);
        function.next - 1
    }

    /// Entra num bloco: faz as variáveis dele. Devolve o que é preciso para sair.
    fn open(&mut self, scope: &Scope, is_function: bool) -> (usize, u32) {
        let old = (self.now().locals.len(), self.now().next);
        for Declared { key, kind, captured } in &scope.names {
            let slot = self.slot();
            let is_import = matches!(kind, Kind::Import(_));
            let is_ready = matches!(kind, Kind::Var | Kind::Itself) || is_import;
            self.now().add(Local { key: *key, slot, kind: *kind, is_cell: *captured || matches!(kind, Kind::Import(Some(_))), is_ready, hides: None });
            self.call_it(slot, *key);
            if !is_ready {
                self.emit(Op::Clear(slot));
            } else if !is_function {
                self.emit(Op::Undefined);
                self.emit(Op::PutLocal(slot));
            }
            if *captured && !matches!(kind, Kind::Import(Some(_))) {
                self.emit(Op::MakeCell(slot));
            }
        }
        old
    }

    fn call_it(&mut self, slot: u32, key: Key) {
        let function = self.now();
        function.local_names.push((function.ops.len() as u32, slot, key));
    }

    fn close(&mut self, (locals, next): (usize, u32)) {
        self.now().keep(locals);
        self.now().next = next;
    }

    fn find(&mut self, key: Key) -> Place {
        if let Some(local) = self.now().local(key) {
            return Place::Local(*local);
        }
        let last = self.all.len() - 1;
        match self.find_outside(last, key) {
            Some((index, kind)) => Place::Outside(index, kind),
            None => Place::Global,
        }
    }

    /// Procura à volta da função `inside`, e trá-la até ela.
    fn find_outside(&mut self, inside: usize, key: Key) -> Option<(u32, Kind)> {
        if let Some(&found) = self.all[inside].outer.get(&key) {
            return Some((found, self.all[inside].kinds[found as usize]));
        }
        let outer = inside.checked_sub(1)?;
        let local = self.all[outer].local(key).copied();
        let (is_local, index, kind) = match local {
            Some(local) => (true, local.slot, local.kind),
            None => {
                let (index, kind) = self.find_outside(outer, key)?;
                (false, index, kind)
            }
        };
        let function = &mut self.all[inside];
        function.captures.push(Capture { key, is_local, index });
        function.kinds.push(kind);
        let at = function.captures.len() as u32 - 1;
        function.outer.insert(key, at);
        Some((at, kind))
    }

    /// Os `with` entre aqui e o sítio onde este nome foi feito.
    fn withs_before(&self, key: Key) -> Vec<Key> {
        if self.withs.is_empty() || matches!(key, names::THIS | names::TARGET | names::ACTIVE | names::HOME) || self.withs.contains(&key) {
            return Vec::new();
        }
        let locals = self.all.iter().rev().flat_map(|function| function.locals.iter().rev());
        locals.map(|local| local.key).take_while(|other| *other != key).filter(|other| self.withs.contains(other)).collect()
    }

    /// Faz `found` se o nome for de um dos `with`, com o objeto dele em cima da pilha, e senão `otherwise`.
    fn through_withs(&mut self, key: Key, found: impl Fn(&mut Self), otherwise: impl FnOnce(&mut Self) -> Done) -> Done {
        let mut ends = Vec::new();
        for with in self.withs_before(key) {
            self.load_plain(with);
            self.emit(Op::HasName(key));
            let missing = self.emit(Op::JumpIfFalse(0));
            found(self);
            ends.push(self.emit(Op::Jump(0)));
            self.land(missing);
            self.emit(Op::Pop);
        }
        otherwise(self)?;
        if !ends.is_empty() {
            self.land_all(ends);
        }
        Ok(())
    }

    fn load(&mut self, key: Key) {
        let found = |compiler: &mut Self| _ = compiler.emit(Op::Member(key));
        let _ = self.through_withs(key, found, |compiler| {
            compiler.load_plain(key);
            Ok(())
        });
    }

    fn load_plain(&mut self, key: Key) {
        let op = match self.find(key) {
            Place::Local(Local { slot, is_cell: true, .. }) => Op::Cell(slot),
            Place::Local(Local { slot, is_ready: true, .. }) => Op::Local(slot),
            Place::Local(Local { slot, .. }) => Op::LocalChecked(slot),
            Place::Outside(index, _) => Op::Outside(index),
            Place::Global => match key {
                names::THIS => Op::GlobalThis,
                names::TARGET | names::UNDEFINED => Op::Undefined,
                _ => Op::Global(key),
            },
        };
        self.emit(op);
    }

    /// Guarda o que está em cima da pilha, e deixa-o lá.
    fn store(&mut self, key: Key) {
        let found = |compiler: &mut Self| {
            compiler.emit(Op::Swap);
            compiler.emit(Op::SetMember(key));
        };
        let _ = self.through_withs(key, found, |compiler| {
            compiler.store_plain(key);
            Ok(())
        });
    }

    fn store_plain(&mut self, key: Key) {
        let place = self.find(key);
        let kind = match &place {
            Place::Local(local) => local.kind,
            Place::Outside(_, kind) => *kind,
            Place::Global => Kind::Var,
        };
        match kind {
            Kind::Const | Kind::Import(_) => return self.fail(Failure::Type, "Assignment to constant variable."),
            Kind::Itself => return,
            Kind::Var | Kind::Let => {}
        }
        let op = match place {
            Place::Local(Local { slot, is_cell: true, .. }) => Op::SetCell(slot),
            Place::Local(Local { slot, is_ready, .. }) => {
                if !is_ready {
                    self.emit(Op::LocalChecked(slot));
                    self.emit(Op::Pop);
                }
                Op::SetLocal(slot)
            }
            Place::Outside(index, _) => Op::SetOutside(index),
            Place::Global => Op::SetGlobal(key),
        };
        self.emit(op);
    }

    /// Dá o primeiro valor a uma variável, e tira-o da pilha.
    fn fill(&mut self, key: Key) {
        let op = match self.find(key) {
            Place::Local(Local { slot, is_cell: true, .. }) => Op::FillCell(slot),
            Place::Local(Local { slot, .. }) => {
                let function = self.now();
                if let Some(&at) = function.places.get(&key) {
                    function.locals[at as usize].is_ready = true;
                }
                Op::PutLocal(slot)
            }
            Place::Outside(index, _) => Op::FillOutside(index),
            Place::Global => Op::FillGlobal(key),
        };
        self.emit(op);
    }

    // As funções.

    fn closure(&mut self, function: &'a tree::Function) -> Done {
        let code = self.function(function)?;
        self.closure_of(code);
        Ok(())
    }

    fn closure_of(&mut self, code: Code) {
        let functions = &mut self.now().functions;
        functions.push(Rc::new(code));
        let place = functions.len() as u32 - 1;
        self.emit(Op::Closure(place));
    }

    /// Uma função que só se compila quando a chamarem: por agora só se sabe o que ela usa de fora.
    fn stub(&mut self, function: &tree::Function, lazy: &Rc<Lazy>) -> Code {
        self.begin(function);
        let last = self.all.len() - 1;
        let itself = function.scope.names.iter().any(|declared| declared.kind == Kind::Itself);
        for key in &lazy.free {
            if !(itself && *key == lazy.name) {
                self.find_outside(last, *key);
            }
        }
        let kinds = core::mem::take(&mut self.now().kinds);
        let captures = core::mem::take(&mut self.now().captures);
        self.all.pop();
        let mut code = self.empty_code(function);
        (code.captures, code.params, code.length) = (captures, lazy.params, lazy.length);
        code.lazy = Some(Box::new(Pending { info: lazy.clone(), kinds, itself }));
        code
    }

    fn empty_code(&self, function: &tree::Function) -> Code {
        Code {
            name: function.name,
            ops: Vec::new(),
            constants: Vec::new(),
            functions: Vec::new(),
            templates: Vec::new(),
            captures: Vec::new(),
            params: 0,
            length: 0,
            locals: 0,
            arguments: None,
            rest: None,
            sort: function.sort,
            is_async: function.is_async,
            is_generator: function.is_generator,
            is_strict: function.is_strict,
            is_class: false,
            local_names: Vec::new(),
            lines: Vec::new(),
            calls: Vec::new(),
            source: self.source.clone(),
            range: function.source,
            imports: Vec::new(),
            exports: Vec::new(),
            lazy: None,
            real: OnceCell::new(),
        }
    }

    fn function(&mut self, function: &'a tree::Function) -> Done<Code> {
        if let Some(lazy) = &function.lazy {
            return Ok(self.stub(function, lazy));
        }
        self.begin(function);
        // Primeiro os parâmetros, que já vêm na pilha pela ordem deles.
        let params: Vec<u32> = function.params.iter().map(|_| self.slot()).collect();
        let mut arguments = None;
        let mut named = Vec::new();
        for (slot, param) in params.iter().zip(&function.params) {
            if let Pattern::Name(key) = param.pattern {
                named.push((key, *slot));
            }
        }
        for Declared { key, kind, captured } in &function.scope.names {
            // Com nomes repetidos ganha o último.
            let given = named.iter().rev().find(|(name, _)| name == key).map(|(_, slot)| *slot);
            let slot = given.unwrap_or_else(|| self.slot());
            let is_ready = matches!(kind, Kind::Var | Kind::Itself) || *key == names::THIS && function.sort != Sort::Derived;
            let start = match *key {
                _ if given.is_some() => None,
                names::THIS if function.sort != Sort::Derived => Some(Op::This),
                names::ARGUMENTS => {
                    arguments = Some(slot);
                    None
                }
                names::TARGET => Some(Op::Target),
                names::ACTIVE => Some(Op::Active),
                names::HOME => Some(Op::Home),
                _ if *kind == Kind::Itself => Some(Op::Active),
                _ => None,
            };
            if let Some(start) = start {
                self.emit(start);
                self.emit(Op::PutLocal(slot));
            } else if !is_ready {
                self.emit(Op::Clear(slot));
            }
            if *captured {
                self.emit(Op::MakeCell(slot));
            }
            self.now().add(Local { key: *key, slot, kind: *kind, is_cell: *captured, is_ready, hides: None });
            self.call_it(slot, *key);
        }
        for (slot, param) in params.iter().zip(&function.params) {
            let is_plain = matches!(param.pattern, Pattern::Name(_));
            if is_plain && param.default.is_none() {
                continue;
            }
            if let (Pattern::Name(key), Some(default)) = (&param.pattern, &param.default) {
                self.load(*key);
                let given = self.emit(Op::Default(0));
                self.expr(default)?;
                self.land(given);
                self.store(*key);
                self.emit(Op::Pop);
                continue;
            }
            self.emit(Op::Local(*slot));
            self.slot_value(param)?;
            self.pattern(&param.pattern, Some(Kind::Var))?;
        }
        let rest = match &function.rest {
            Some(pattern) => {
                let slot = self.slot();
                self.emit(Op::Local(slot));
                self.pattern(pattern, Some(Kind::Var))?;
                Some(slot)
            }
            None => None,
        };
        self.hoist(&function.body)?;
        self.body(&function.body)?;
        let mut code = self.finish(function);
        (code.arguments, code.rest) = (arguments, rest);
        Ok(code)
    }

    /// As funções de um bloco existem logo desde o princípio dele.
    fn hoist(&mut self, body: &'a [Line]) -> Done {
        for line in body {
            if let Statement::Function(function) = &line.statement {
                self.closure(function)?;
                self.store(function.name);
                self.emit(Op::Pop);
            }
        }
        Ok(())
    }

    fn body(&mut self, body: &'a [Line]) -> Done {
        body.iter().try_for_each(|line| self.line(line))
    }

    /// O valor a devolver está na pilha, e já se arrumou tudo à volta.
    fn finish_return(&mut self) {
        if self.now().sort == Sort::Derived {
            match self.find(names::THIS) {
                Place::Local(Local { slot, .. }) => {
                    self.emit(Op::Local(slot));
                }
                _ => {
                    self.emit(Op::Empty);
                }
            }
            self.emit(Op::Choose);
        }
        self.emit(Op::Return);
    }

    // As instruções do programa.

    fn line(&mut self, line: &'a Line) -> Done {
        self.mark(line.number);
        self.labelled(line, Vec::new())
    }

    fn exit(&mut self, labels: Vec<Key>, is_loop: bool) {
        self.now().around.push(Around::Exit { labels, is_loop, breaks: Vec::new(), continues: Vec::new() });
    }

    /// Acaba um ciclo: os `break` vêm dar aqui.
    fn end_exit(&mut self) {
        if let Some(Around::Exit { breaks, .. }) = self.now().around.pop() {
            self.land_all(breaks);
        }
    }

    /// Os `continue` vêm dar aqui.
    fn land_continues(&mut self) {
        if let Some(Around::Exit { continues, .. }) = self.now().around.last_mut() {
            let jumps = core::mem::take(continues);
            self.land_all(jumps);
        }
    }

    fn labelled(&mut self, line: &'a Line, mut labels: Vec<Key>) -> Done {
        match &line.statement {
            Statement::Nothing | Statement::Function(_) => {}
            Statement::Expr(value) => self.effect(value)?,
            Statement::Declare(kind, all) => {
                for (pattern, value) in all {
                    match value {
                        Some(value) => self.expr(value)?,
                        None if *kind == Kind::Var => continue,
                        None => {
                            self.emit(Op::Undefined);
                        }
                    }
                    self.pattern(pattern, Some(*kind))?;
                }
            }
            Statement::Class(name, class) => {
                self.class(class)?;
                self.fill(*name);
            }
            Statement::Return(value) => {
                match value {
                    Some(value) => self.expr(value)?,
                    None => {
                        self.emit(Op::Undefined);
                    }
                }
                if self.now().is_async && self.now().is_generator {
                    self.emit(Op::Await);
                }
                self.leave(0)?;
                self.finish_return();
            }
            Statement::If(test, yes, no) => {
                let otherwise = self.test(test, false)?;
                self.line(yes)?;
                match no {
                    Some(no) => {
                        let end = self.emit(Op::Jump(0));
                        self.land_all(otherwise);
                        self.line(no)?;
                        self.land(end);
                    }
                    None => self.land_all(otherwise),
                }
            }
            Statement::For { scope, start, test, step, body } => {
                let old = self.open(scope, false);
                if let Some(start) = start {
                    self.line(start)?;
                }
                self.exit(labels, true);
                let first = self.here();
                let out = match test {
                    Some(test) => self.test(test, false)?,
                    None => Vec::new(),
                };
                self.line(body)?;
                self.land_continues();
                // Cada volta tem as suas variáveis, se alguém ficar a olhar para elas.
                for local in self.now().locals[old.0..].to_vec() {
                    if local.is_cell {
                        self.emit(Op::CopyCell(local.slot));
                    }
                }
                self.mark(line.number);
                if let Some(step) = step {
                    self.effect(step)?;
                }
                self.emit(Op::Loop(first as u32));
                self.land_all(out);
                self.end_exit();
                self.close(old);
            }
            Statement::Each { scope, kind, pattern, what, source, body } => self.each(labels, scope, *kind, pattern, *what, source, body)?,
            Statement::While(test, body) => {
                self.exit(labels, true);
                let first = self.here();
                let out = self.test(test, false)?;
                self.line(body)?;
                self.land_continues();
                self.emit(Op::Loop(first as u32));
                self.land_all(out);
                self.end_exit();
            }
            Statement::DoWhile(body, test) => {
                self.exit(labels, true);
                let first = self.here();
                self.line(body)?;
                self.land_continues();
                let out = self.test(test, false)?;
                self.emit(Op::Loop(first as u32));
                self.land_all(out);
                self.end_exit();
            }
            Statement::Break(label) => self.jump_out(*label, false)?,
            Statement::Continue(label) => self.jump_out(*label, true)?,
            Statement::Throw(value) => {
                self.expr(value)?;
                self.emit(Op::Throw);
            }
            Statement::Try { body, catch, finally } => self.try_statement(body, catch.as_ref(), finally.as_deref())?,
            Statement::Switch(value, scope, cases) => self.switch(labels, value, scope, cases)?,
            Statement::Labelled(label, body) => {
                labels.push(*label);
                let is_loop = matches!(
                    body.statement,
                    Statement::For { .. } | Statement::Each { .. } | Statement::While(..) | Statement::DoWhile(..) | Statement::Labelled(..) | Statement::Switch(..)
                );
                if is_loop {
                    self.mark(body.number);
                    return self.labelled(body, labels);
                }
                self.exit(labels, false);
                self.line(body)?;
                self.end_exit();
            }
            Statement::Block(scope, body) => {
                let old = self.open(scope, false);
                self.hoist(body)?;
                self.body(body)?;
                self.close(old);
            }
            Statement::With(object, scope, body) => {
                self.expr(object)?;
                let old = self.open(scope, false);
                let Some(Declared { key, .. }) = scope.names.first() else { return Ok(()) };
                let key = *key;
                self.fill(key);
                self.withs.push(key);
                let done = self.line(body);
                self.withs.pop();
                self.close(old);
                done?;
            }
            Statement::ExportDefault(value) => {
                self.expr(value)?;
                self.fill(names::DEFAULT);
            }
        }
        Ok(())
    }

    /// Arruma o que há à volta, de dentro para fora, até só faltarem `until`.
    fn leave(&mut self, until: usize) -> Done {
        let whole = self.now().around.clone();
        for at in (until..whole.len()).rev() {
            match &whole[at] {
                Around::Exit { .. } => {}
                Around::Trap => {
                    self.emit(Op::EndTry);
                }
                Around::Iterator(slot, is_awaited) => {
                    self.emit(Op::EndIterate);
                    if *is_awaited {
                        self.emit(Op::AskClose(*slot));
                        self.emit(Op::Await);
                        self.emit(Op::Pop);
                    } else {
                        self.emit(Op::Close(*slot));
                    }
                }
                Around::Finally(line, seen) => {
                    self.emit(Op::EndTry);
                    // Um `return` lá dentro só arruma o que está mais para fora, e as variáveis
                    // de cá de dentro não se veem lá.
                    let kept = self.now().around.split_off(at);
                    let hidden = self.now().locals[*seen..].to_vec();
                    self.now().keep(*seen);
                    self.line(line)?;
                    self.now().around.extend(kept);
                    let function = self.now();
                    hidden.into_iter().for_each(|local| function.add(local));
                }
            }
        }
        Ok(())
    }

    fn jump_out(&mut self, label: Option<Key>, is_continue: bool) -> Done {
        let found = self.now().around.iter().rposition(|around| match around {
            Around::Exit { labels, is_loop, .. } => match label {
                Some(label) => labels.contains(&label) && (*is_loop || !is_continue),
                // Um `switch` também se deixa com `break`, mas um bloco com nome não.
                None if is_continue => *is_loop,
                None => *is_loop || labels.contains(&names::SWITCH),
            },
            _ => false,
        });
        let Some(found) = found else {
            return Err(if is_continue { "Illegal continue statement" } else { "Illegal break statement" }.into());
        };
        // Um `continue` não larga o iterador do próprio ciclo.
        let is_each = matches!(self.now().around.get(found + 1), Some(Around::Iterator(..)));
        self.leave(found + if is_continue && is_each { 2 } else { 1 })?;
        let jump = self.emit(Op::Jump(0));
        if let Around::Exit { breaks, continues, .. } = &mut self.now().around[found] {
            if is_continue { continues } else { breaks }.push(jump);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn each(&mut self, labels: Vec<Key>, scope: &Scope, kind: Option<Kind>, pattern: &'a Pattern, what: Each, source: &'a Expr, body: &'a Line) -> Done {
        let next = self.now().next;
        let slot = self.slot();
        self.expr(source)?;
        self.emit(match what {
            Each::In => Op::IterateNames(slot),
            Each::Of => Op::Iterate(slot),
            Each::Awaited => Op::IterateAsync(slot),
        });
        self.exit(labels, true);
        let first = self.here();
        let end = if what == Each::Awaited {
            self.emit(Op::AskNext(slot));
            self.emit(Op::Await);
            self.emit(Op::Unpack(0))
        } else {
            let slot = u16::try_from(slot).map_err(|_| "Too many variables")?;
            self.emit(Op::Next(slot, 0))
        };
        self.now().around.push(Around::Iterator(slot, what == Each::Awaited));
        let old = self.open(scope, false);
        self.pattern(pattern, kind)?;
        self.line(body)?;
        self.close(old);
        self.now().around.pop();
        self.land_continues();
        self.emit(Op::Loop(first as u32));
        self.land(end);
        self.emit(Op::EndIterate);
        self.end_exit();
        self.now().next = next;
        Ok(())
    }

    fn try_statement(&mut self, body: &'a Line, catch: Option<&'a (Scope, Option<Pattern>, Box<Line>)>, finally: Option<&'a Line>) -> Done {
        let next = self.now().next;
        let outer = finally.map(|line| {
            let trap = self.emit(Op::Finally(0));
            let seen = self.now().locals.len();
            self.now().around.push(Around::Finally(line, seen));
            (trap, line)
        });
        if let Some((scope, pattern, handler)) = catch {
            let trap = self.emit(Op::Catch(0));
            self.now().around.push(Around::Trap);
            self.line(body)?;
            self.now().around.pop();
            self.emit(Op::EndTry);
            let end = self.emit(Op::Jump(0));
            self.land(trap);
            let thrown = self.slot();
            self.emit(Op::PutLocal(thrown));
            let old = self.open(scope, false);
            if let Some(pattern) = pattern {
                self.emit(Op::Local(thrown));
                self.pattern(pattern, Some(Kind::Let))?;
            }
            self.line(handler)?;
            self.close(old);
            self.land(end);
        } else {
            self.line(body)?;
        }
        if let Some((trap, line)) = outer {
            self.now().around.pop();
            self.emit(Op::EndTry);
            self.line(line)?;
            let end = self.emit(Op::Jump(0));
            self.land(trap);
            let thrown = self.slot();
            self.emit(Op::PutLocal(thrown));
            self.line(line)?;
            self.emit(Op::Local(thrown));
            self.emit(Op::Throw);
            self.land(end);
        }
        self.now().next = next;
        Ok(())
    }

    fn switch(&mut self, mut labels: Vec<Key>, value: &'a Expr, scope: &Scope, cases: &'a [Case]) -> Done {
        self.expr(value)?;
        let old = self.open(scope, false);
        // `switch` nunca é o nome de um bloco: aqui quer dizer que aceita um `break` sozinho.
        labels.push(names::SWITCH);
        self.exit(labels, false);
        for case in cases {
            self.hoist(&case.body)?;
        }
        let mut entries = Vec::new();
        for case in cases {
            if let Some(test) = &case.test {
                self.expr(test)?;
                entries.push(Some(self.emit(Op::Case(0))));
            } else {
                entries.push(None);
            }
        }
        self.emit(Op::Pop);
        let otherwise = self.emit(Op::Jump(0));
        let ready = self.now().locals.clone();
        for (case, entry) in cases.iter().zip(entries) {
            self.land(entry.unwrap_or(otherwise));
            self.body(&case.body)?;
            // Pode-se entrar a meio, sem passar pelas variáveis de trás.
            self.now().locals.clone_from(&ready);
        }
        if cases.iter().all(|case| case.test.is_some()) {
            self.land(otherwise);
        }
        self.end_exit();
        self.close(old);
        Ok(())
    }

    // Os padrões.

    /// Guarda aqui o que está em cima da pilha, e tira-o de lá.
    fn pattern(&mut self, pattern: &'a Pattern, kind: Option<Kind>) -> Done {
        match pattern {
            Pattern::Name(key) => match kind {
                Some(Kind::Let | Kind::Const) => self.fill(*key),
                _ => {
                    self.store(*key);
                    self.emit(Op::Pop);
                }
            },
            Pattern::Place(place) => {
                match place {
                    Expr::Member(object, key, _) => {
                        self.expr(object)?;
                        self.emit(Op::Swap);
                        self.emit(Op::SetMember(*key));
                    }
                    Expr::Index(object, index, _) => {
                        self.expr(object)?;
                        self.emit(Op::Swap);
                        self.expr(index)?;
                        self.emit(Op::Swap);
                        self.emit(Op::SetIndex);
                    }
                    Expr::SuperMember(name) => {
                        self.load(names::THIS);
                        self.emit(Op::Swap);
                        self.name(name)?;
                        self.emit(Op::Swap);
                        self.emit(Op::SetIndex);
                    }
                    _ => return Err("Invalid assignment target".into()),
                }
                self.emit(Op::Pop);
            }
            Pattern::Object(slots, rest) => {
                self.emit(Op::Require);
                if let Some(rest) = rest {
                    let next = self.now().next;
                    let source = self.slot();
                    self.emit(Op::PutLocal(source));
                    // Os nomes ficam na pilha, para o fim saber o que já saiu.
                    self.emit(Op::Local(source));
                    for (name, slot) in slots {
                        self.name(name)?;
                        if matches!(name, Name::Worked(_)) {
                            self.emit(Op::ToKey);
                        }
                        self.emit(Op::Dup);
                        self.emit(Op::Local(source));
                        self.emit(Op::Swap);
                        self.emit(Op::Index);
                        self.slot_value(slot)?;
                        self.pattern(&slot.pattern, kind)?;
                    }
                    self.emit(Op::Rest(slots.len() as u32));
                    self.pattern(rest, kind)?;
                    self.now().next = next;
                    return Ok(());
                }
                for (name, slot) in slots {
                    self.emit(Op::Dup);
                    self.get(name)?;
                    self.slot_value(slot)?;
                    self.pattern(&slot.pattern, kind)?;
                }
                self.emit(Op::Pop);
            }
            Pattern::Array(slots, rest) => {
                let next = self.now().next;
                let iterator = self.slot();
                self.emit(Op::Iterate(iterator));
                for slot in slots {
                    self.emit(Op::Step(iterator));
                    match slot {
                        Some(slot) => {
                            self.slot_value(slot)?;
                            self.pattern(&slot.pattern, kind)?;
                        }
                        None => {
                            self.emit(Op::Pop);
                        }
                    }
                }
                if let Some(rest) = rest {
                    self.emit(Op::Collect(iterator));
                    self.pattern(rest, kind)?;
                }
                self.emit(Op::EndIterate);
                self.emit(Op::Close(iterator));
                self.now().next = next;
            }
        }
        Ok(())
    }

    /// Troca `undefined` pelo valor que se usa quando falta.
    fn slot_value(&mut self, slot: &'a Slot) -> Done {
        if let Some(default) = &slot.default {
            let given = self.emit(Op::Default(0));
            self.expr(default)?;
            self.land(given);
        }
        Ok(())
    }

    // Os valores.

    fn name(&mut self, name: &'a Name) -> Done {
        match name {
            Name::Fixed(key) => self.key(*key),
            Name::Worked(value) => self.expr(value)?,
        }
        Ok(())
    }

    /// Troca o objeto que está na pilha por esta propriedade dele.
    fn get(&mut self, name: &'a Name) -> Done {
        match name {
            Name::Fixed(key) => {
                self.emit(Op::Member(*key));
            }
            Name::Worked(value) => {
                self.expr(value)?;
                self.emit(Op::Index);
            }
        }
        Ok(())
    }

    /// Só interessa o que faz, não o que vale.
    fn effect(&mut self, value: &'a Expr) -> Done {
        match value {
            Expr::Update { sign, target, .. } => {
                if let Expr::Name(key) = &**target {
                    if let Place::Local(Local { slot, is_cell: false, is_ready: true, kind: Kind::Var | Kind::Let, .. }) = self.find(*key) {
                        self.emit(Op::Bump(if *sign == "++" { 1 } else { -1 }, slot));
                        return Ok(());
                    }
                }
                self.update(sign, true, target)?;
            }
            Expr::Sequence(all) => return all.iter().try_for_each(|value| self.effect(value)),
            Expr::Parenthesised(inside) => return self.effect(inside),
            Expr::Logical(sign @ ("&&" | "||"), left, right) => {
                let skip = self.test(left, *sign == "||")?;
                self.effect(right)?;
                self.land_all(skip);
                return Ok(());
            }
            value => self.expr(value)?,
        }
        self.emit(Op::Pop);
        Ok(())
    }

    /// Salta se o valor for como `when`; senão segue. Devolve os saltos por acertar.
    fn test(&mut self, value: &'a Expr, when: bool) -> Done<Vec<usize>> {
        match value {
            Expr::Parenthesised(inside) => return self.test(inside, when),
            Expr::Unary("!", inside) => return self.test(inside, !when),
            Expr::True if !when => return Ok(Vec::new()),
            Expr::Logical(sign @ ("&&" | "||"), left, right) => {
                // Com `||`, um lado verdadeiro chega; com `&&`, um lado falso chega.
                let enough = *sign == "||";
                if enough == when {
                    let mut jumps = self.test(left, when)?;
                    jumps.extend(self.test(right, when)?);
                    return Ok(jumps);
                }
                let skip = self.test(left, enough)?;
                let jumps = self.test(right, when)?;
                self.land_all(skip);
                return Ok(jumps);
            }
            _ => {}
        }
        self.expr(value)?;
        Ok(Vec::from([self.emit(if when { Op::JumpIfTrue(0) } else { Op::JumpIfFalse(0) })]))
    }

    fn expr(&mut self, value: &'a Expr) -> Done {
        match value {
            Expr::Number(number) => self.number(*number),
            Expr::BigInt(big) => {
                let place = self.constant(Constant::BigInt(big.clone()));
                self.emit(Op::Constant(place));
            }
            Expr::Text(text) => self.text(text),
            Expr::Regex(pattern, flags) => {
                let place = self.constant(Constant::Text(pattern.clone()));
                self.constant(Constant::Text(flags.clone()));
                self.emit(Op::Regex(place));
            }
            Expr::Template(template) => {
                let mut count = 0;
                for (at, (text, _)) in template.parts.iter().enumerate() {
                    let text = text.as_ref().ok_or("Invalid escape sequence in template")?;
                    if !text.is_empty() || template.values.is_empty() {
                        self.text(text);
                        count += 1;
                    }
                    if let Some(value) = template.values.get(at) {
                        self.expr(value)?;
                        count += 1;
                    }
                }
                self.emit(Op::Concat(count));
            }
            Expr::Tagged(callee, template) => {
                self.callee(callee)?;
                self.now().templates.push(template.parts.clone());
                let place = self.now().templates.len() as u32 - 1;
                self.emit(Op::TemplateObject(place));
                template.values.iter().try_for_each(|value| self.expr(value))?;
                self.emit(Op::Call(template.values.len() as u32 + 1));
            }
            Expr::Name(key) => self.load(*key),
            Expr::Null => drop(self.emit(Op::Null)),
            Expr::True => drop(self.emit(Op::True)),
            Expr::False => drop(self.emit(Op::False)),
            Expr::Hole => drop(self.emit(Op::Undefined)),
            Expr::Array(items) => self.array(items)?,
            Expr::Object(properties) => self.object(properties)?,
            Expr::Function(function) => self.closure(function)?,
            Expr::Class(class) => self.class(class)?,
            Expr::Unary(sign, value) => {
                if let ("typeof", Expr::Name(key)) = (*sign, &**value) {
                    if matches!(self.find(*key), Place::Global) && !matches!(*key, names::UNDEFINED | names::THIS) {
                        let found = |compiler: &mut Self| _ = compiler.emit(Op::Member(*key));
                        self.through_withs(*key, found, |compiler| {
                            compiler.emit(Op::GlobalOrNothing(*key));
                            Ok(())
                        })?;
                        self.emit(Op::TypeOf);
                        return Ok(());
                    }
                }
                self.expr(value)?;
                match *sign {
                    "!" => self.emit(Op::Not),
                    "-" => self.emit(Op::Negate),
                    "+" => self.emit(Op::ToNumber),
                    "~" => self.emit(Op::BitNot),
                    "typeof" => self.emit(Op::TypeOf),
                    _ => {
                        self.emit(Op::Pop);
                        self.emit(Op::Undefined)
                    }
                };
            }
            Expr::Delete(value) => self.delete(value)?,
            Expr::Update { sign, is_prefix, target } => self.update(sign, *is_prefix, target)?,
            Expr::Binary(sign, left, right) => {
                self.expr(left)?;
                self.expr(right)?;
                self.emit(binary(sign));
            }
            Expr::HasPrivate(key, object) => {
                self.load(*key);
                self.expr(object)?;
                self.emit(Op::HasPrivate);
            }
            Expr::Logical(sign, left, right) => {
                self.expr(left)?;
                let skip = self.emit(match *sign {
                    "&&" => Op::And(0),
                    "||" => Op::Or(0),
                    _ => Op::OrNothing(0),
                });
                self.expr(right)?;
                self.land(skip);
            }
            Expr::Assign(pattern, value) => match &**pattern {
                Pattern::Name(key) => {
                    self.expr(value)?;
                    self.store(*key);
                }
                Pattern::Place(Expr::Member(object, key, _)) => {
                    self.expr(object)?;
                    self.expr(value)?;
                    self.emit(Op::SetMember(*key));
                }
                Pattern::Place(Expr::Index(object, index, _)) => {
                    self.expr(object)?;
                    self.expr(index)?;
                    self.expr(value)?;
                    self.emit(Op::SetIndex);
                }
                pattern => {
                    self.expr(value)?;
                    self.emit(Op::Dup);
                    self.pattern(pattern, None)?;
                }
            },
            Expr::AssignWith(sign, target, value) => self.assign_with(sign, target, value)?,
            Expr::Conditional(test, yes, no) => {
                let otherwise = self.test(test, false)?;
                self.expr(yes)?;
                let end = self.emit(Op::Jump(0));
                self.land_all(otherwise);
                self.expr(no)?;
                self.land(end);
            }
            Expr::Call(callee, arguments, is_optional, line) => {
                if matches!(**callee, Expr::Name(names::FIELDS)) {
                    return self.field(arguments);
                }
                self.callee(callee)?;
                if *is_optional {
                    self.emit(Op::Swap);
                    self.skip_if_nothing(true);
                    self.emit(Op::Swap);
                }
                self.arguments(arguments, *line, Op::Call, Op::CallAll)?;
                self.name_call(callee);
            }
            Expr::New(callee, arguments, line) => {
                self.expr(callee)?;
                self.emit(Op::Dup);
                self.arguments(arguments, *line, Op::New, Op::NewAll)?;
                self.name_call(callee);
            }
            Expr::Member(object, key, is_optional) => {
                self.expr(object)?;
                if *is_optional {
                    self.skip_if_nothing(false);
                }
                self.emit(Op::Member(*key));
            }
            Expr::Index(object, index, is_optional) => {
                self.expr(object)?;
                if *is_optional {
                    self.skip_if_nothing(false);
                }
                self.expr(index)?;
                self.emit(Op::Index);
            }
            Expr::Chain(inside) => {
                self.now().chains.push(Vec::new());
                self.expr(inside)?;
                self.end_chain(Op::Undefined);
            }
            Expr::SuperCall(arguments, line) => {
                self.load(names::ACTIVE);
                self.emit(Op::ParentOf);
                self.load(names::TARGET);
                self.arguments(arguments, *line, Op::New, Op::NewAll)?;
                self.init_this();
            }
            Expr::SuperMember(name) => {
                self.super_start(name)?;
                self.emit(Op::SuperIndex);
            }
            Expr::Sequence(all) => {
                let (last, first) = all.split_last().ok_or("Empty sequence")?;
                first.iter().try_for_each(|value| self.effect(value))?;
                self.expr(last)?;
            }
            Expr::Spread(_) => return Err("Unexpected token '...'".into()),
            Expr::Yield(value) => {
                match value {
                    Some(value) => self.expr(value)?,
                    None => drop(self.emit(Op::Undefined)),
                }
                if self.now().is_async {
                    self.emit(Op::Await);
                }
                self.emit(Op::Yield);
            }
            Expr::YieldAll(value) => self.yield_all(value)?,
            Expr::Await(value) => {
                self.expr(value)?;
                self.emit(Op::Await);
            }
            Expr::Import(value) => {
                self.expr(value)?;
                self.emit(Op::Import);
            }
            Expr::ImportMeta => drop(self.emit(Op::ImportMeta)),
            Expr::Parenthesised(inside) => self.expr(inside)?,
        }
        Ok(())
    }

    /// O `this` que veio do `super()` fica guardado, e ganha os campos desta classe.
    fn init_this(&mut self) {
        let op = match self.find(names::THIS) {
            Place::Local(Local { slot, is_cell, .. }) => {
                self.emit(Op::Local(slot));
                self.emit(Op::CheckUnset);
                if is_cell { Op::FillCell(slot) } else { Op::PutLocal(slot) }
            }
            Place::Outside(index, _) => Op::FillOutside(index),
            Place::Global => Op::Pop,
        };
        self.emit(Op::Dup);
        self.emit(op);
        self.load(names::ACTIVE);
        self.emit(Op::InitFields);
    }

    /// `[this, casa, nome]`
    fn super_start(&mut self, name: &'a Name) -> Done {
        self.load(names::THIS);
        self.load(names::HOME);
        self.name(name)
    }

    fn yield_all(&mut self, value: &'a Expr) -> Done {
        let next = self.now().next;
        let slot = self.slot();
        self.expr(value)?;
        if self.now().is_async {
            self.emit(Op::IterateAsync(slot));
            let first = self.here();
            self.emit(Op::AskNext(slot));
            self.emit(Op::Await);
            let end = self.emit(Op::Unpack(0));
            self.emit(Op::Yield);
            self.emit(Op::Pop);
            self.emit(Op::Loop(first as u32));
            self.land(end);
            self.emit(Op::Undefined);
        } else {
            self.emit(Op::Iterate(slot));
            self.emit(Op::Undefined);
            let first = self.here();
            let end = self.emit(Op::Delegate(u16::try_from(slot).map_err(|_| "Too many variables")?, 0));
            self.emit(Op::Yield);
            self.emit(Op::Loop(first as u32));
            self.land(end);
        }
        self.emit(Op::EndIterate);
        self.now().next = next;
        Ok(())
    }

    /// Se o objeto não existir, a cadeia toda vale `undefined`.
    /// Com `has_this`, está por baixo dele o `this` da chamada.
    fn skip_if_nothing(&mut self, has_this: bool) {
        if !has_this {
            let jump = self.emit(Op::JumpIfNothing(0));
            if let Some(chain) = self.now().chains.last_mut() {
                chain.push(jump);
            }
            return;
        }
        // Aqui há mais um valor para tirar.
        let good = self.emit(Op::OrNothing(0));
        self.emit(Op::Pop);
        let jump = self.emit(Op::Jump(0));
        if let Some(chain) = self.now().chains.last_mut() {
            chain.push(jump);
        }
        self.land(good);
    }

    fn end_chain(&mut self, otherwise: Op) {
        let jumps = self.now().chains.pop().unwrap_or_default();
        if jumps.is_empty() {
            return;
        }
        let end = self.emit(Op::Jump(0));
        self.land_all(jumps);
        self.emit(otherwise);
        self.land(end);
    }

    /// Guarda o nome do que se acabou de chamar, para a queixa se não for uma função.
    fn name_call(&mut self, callee: &Expr) {
        let mut whole = Vec::new();
        let mut at = callee;
        loop {
            match at {
                Expr::Member(object, key, _) => {
                    whole.push(*key);
                    at = object;
                }
                // `a.#b` é um índice pela variável que guarda o nome privado.
                Expr::Index(object, index, _) => match **index {
                    Expr::Name(key) if self.names.text(key).get(0) == Some(names::PRIVATE as u16) => {
                        whole.push(key);
                        at = object;
                    }
                    _ => break,
                },
                _ => break,
            }
        }
        match at {
            Expr::Name(key) => whole.push(*key),
            _ => whole.push(names::SOMETHING),
        }
        if whole.len() > 1 || whole[0] != names::SOMETHING {
            whole.reverse();
            let function = self.now();
            function.calls.push((function.ops.len() as u32, whole));
        }
    }

    /// Uma função a chamar, e por cima dela o `this`.
    fn callee(&mut self, callee: &'a Expr) -> Done {
        match callee {
            Expr::Member(object, key, is_optional) => {
                self.expr(object)?;
                if *is_optional {
                    self.skip_if_nothing(false);
                }
                self.emit(Op::Method(*key));
            }
            Expr::Index(object, index, is_optional) => {
                self.expr(object)?;
                if *is_optional {
                    self.skip_if_nothing(false);
                }
                self.expr(index)?;
                self.emit(Op::IndexMethod);
            }
            Expr::SuperMember(name) => {
                self.super_start(name)?;
                self.emit(Op::SuperIndex);
                self.load(names::THIS);
            }
            Expr::Parenthesised(inside) if matches!(**inside, Expr::Member(..) | Expr::Index(..)) => self.callee(inside)?,
            // `(a?.b)()` guarda o `this`.
            Expr::Chain(inside) => {
                self.now().chains.push(Vec::new());
                self.callee(inside)?;
                let jumps = self.now().chains.pop().unwrap_or_default();
                let end = self.emit(Op::Jump(0));
                self.land_all(jumps);
                self.emit(Op::Undefined);
                self.emit(Op::Undefined);
                self.land(end);
            }
            Expr::Name(key) => self.through_withs(
                *key,
                |compiler| _ = compiler.emit(Op::Method(*key)),
                |compiler| {
                    compiler.load_plain(*key);
                    compiler.emit(Op::Undefined);
                    Ok(())
                },
            )?,
            callee => {
                self.expr(callee)?;
                self.emit(Op::Undefined);
            }
        }
        Ok(())
    }

    fn arguments(&mut self, arguments: &'a [Expr], line: u32, plain: fn(u32) -> Op, spread: Op) -> Done {
        let op = if arguments.iter().any(|argument| matches!(argument, Expr::Spread(_))) {
            self.array(arguments)?;
            spread
        } else {
            arguments.iter().try_for_each(|argument| self.expr(argument))?;
            plain(arguments.len() as u32)
        };
        self.mark(line);
        self.emit(op);
        Ok(())
    }

    fn array(&mut self, items: &'a [Expr]) -> Done {
        let plain = items.iter().take_while(|item| !matches!(item, Expr::Spread(_) | Expr::Hole)).take(256).count();
        items[..plain].iter().try_for_each(|item| self.expr(item))?;
        self.emit(Op::Array(plain as u32));
        for item in &items[plain..] {
            match item {
                Expr::Hole => self.emit(Op::PushHole),
                Expr::Spread(all) => {
                    self.expr(all)?;
                    self.emit(Op::PushAll)
                }
                item => {
                    self.expr(item)?;
                    self.emit(Op::Push)
                }
            };
        }
        Ok(())
    }

    fn object(&mut self, properties: &'a [Property]) -> Done {
        self.emit(Op::Object);
        for Property { name, role, value, is_method } in properties {
            match (role, name) {
                (Role::Spread, _) => {
                    self.expr(value)?;
                    self.emit(Op::CopyAll);
                }
                (Role::Value, Name::Fixed(names::PROTO)) if !is_method && !matches!(value, Expr::Name(names::PROTO)) => {
                    self.expr(value)?;
                    self.emit(Op::SetParent);
                }
                (Role::Value, Name::Fixed(key)) if !is_method => {
                    self.expr(value)?;
                    self.emit(Op::DefineMember(*key));
                }
                (Role::Default, _) => return Err("Invalid shorthand property initializer".into()),
                (role, name) => {
                    self.name(name)?;
                    let is_worked = matches!(name, Name::Worked(_));
                    if is_worked {
                        self.emit(Op::ToKey);
                    }
                    self.expr(value)?;
                    if is_worked && matches!(value, Expr::Function(_) | Expr::Class(_)) {
                        self.emit(Op::Baptise);
                    }
                    let open = WRITABLE | ENUMERABLE | CONFIGURABLE;
                    self.emit(match role {
                        Role::Getter => Op::DefineGetter(ENUMERABLE | CONFIGURABLE),
                        Role::Setter => Op::DefineSetter(ENUMERABLE | CONFIGURABLE),
                        _ if *is_method => Op::DefineMethod(open),
                        _ => Op::DefineIndex,
                    });
                }
            }
        }
        Ok(())
    }

    /// `%fields({ nome: valor })`, que o tradutor inventou.
    fn field(&mut self, arguments: &'a [Expr]) -> Done {
        let [Expr::Object(properties)] = arguments else { return Err("Invalid field".into()) };
        for Property { name, value, .. } in properties {
            self.load(names::THIS);
            self.name(name)?;
            self.expr(value)?;
            self.emit(Op::DefineIndex);
        }
        Ok(())
    }

    fn class(&mut self, class: &'a Class) -> Done {
        let old = self.open(&class.scope, false);
        for &name in &class.privates {
            self.emit(Op::NewPrivate(name));
            self.fill(name);
        }
        match &class.parent {
            Some(parent) => self.expr(parent)?,
            None => drop(self.emit(Op::Empty)),
        }
        let name = class.name.unwrap_or(names::EMPTY);
        let mut code = match &class.constructor {
            Some(constructor) => self.function(constructor)?,
            None => self.default_constructor(class.parent.is_some()),
        };
        (code.name, code.range, code.is_class) = (name, class.source, true);
        self.closure_of(code);
        self.emit(Op::Class);
        for Member::Method { name, role, is_static, function } in &class.members {
            if *is_static {
                self.emit(Op::Swap);
            }
            self.name(name)?;
            if matches!(name, Name::Worked(_)) {
                self.emit(Op::ToKey);
            }
            self.closure(function)?;
            if matches!(name, Name::Worked(_)) {
                self.emit(Op::Baptise);
            }
            self.emit(match role {
                Role::Getter => Op::DefineGetter(CONFIGURABLE),
                Role::Setter => Op::DefineSetter(CONFIGURABLE),
                _ => Op::DefineMethod(WRITABLE | CONFIGURABLE),
            });
            if *is_static {
                self.emit(Op::Swap);
            }
        }
        for (name, value) in &class.field_names {
            self.expr(value)?;
            self.emit(Op::ToKey);
            self.fill(*name);
        }
        if let Some(fields) = &class.fields {
            self.closure(fields)?;
            self.emit(Op::ClassFields);
        }
        self.emit(Op::Pop);
        // O nome da classe já se pode usar nos campos dela.
        if let Some(name) = class.name.filter(|name| class.scope.names.iter().any(|declared| declared.key == *name)) {
            self.emit(Op::Dup);
            self.fill(name);
        }
        if let Some(fields) = &class.static_fields {
            self.emit(Op::Dup);
            self.closure(fields)?;
            // A casa dos campos da classe é a própria classe: `[classe, classe, função]`.
            self.emit(Op::Swap);
            self.emit(Op::Call(0));
            self.emit(Op::Pop);
        }
        self.close(old);
        Ok(())
    }

    /// `constructor(...tudo) { super(...tudo) }`
    fn default_constructor(&mut self, is_derived: bool) -> Code {
        let sort = if is_derived { Sort::Derived } else { Sort::Constructor };
        let function = tree::Function {
            name: names::EMPTY,
            params: Vec::new(),
            rest: None,
            body: Vec::new(),
            scope: Scope::default(),
            sort: Sort::Constructor,
            is_async: false,
            is_generator: false,
            is_strict: true,
            source: (0, 0),
            line: 0,
            lazy: None,
        };
        self.begin(&function);
        let mut rest = None;
        if is_derived {
            let slot = self.slot();
            rest = Some(slot);
            self.emit(Op::Active);
            self.emit(Op::ParentOf);
            self.emit(Op::Target);
            self.emit(Op::Local(slot));
            self.emit(Op::NewAll);
            self.emit(Op::Active);
            self.emit(Op::InitFields);
            self.emit(Op::Return);
        }
        let mut code = self.finish(&function);
        (code.sort, code.rest) = (sort, rest);
        code
    }

    fn delete(&mut self, value: &'a Expr) -> Done {
        match value {
            Expr::Member(object, key, is_optional) => {
                self.expr(object)?;
                if *is_optional {
                    self.skip_if_nothing(false);
                }
                self.emit(Op::DeleteMember(*key));
            }
            Expr::Index(object, index, is_optional) => {
                self.expr(object)?;
                if *is_optional {
                    self.skip_if_nothing(false);
                }
                self.expr(index)?;
                self.emit(Op::DeleteIndex);
            }
            Expr::Chain(inside) => {
                self.now().chains.push(Vec::new());
                self.delete(inside)?;
                self.end_chain(Op::True);
            }
            Expr::Parenthesised(inside) => self.delete(inside)?,
            Expr::Name(key) if matches!(self.find(*key), Place::Global) => {
                self.emit(Op::GlobalThis);
                self.emit(Op::DeleteMember(*key));
            }
            Expr::Name(_) => drop(self.emit(Op::False)),
            value => {
                self.effect(value)?;
                self.emit(Op::True);
            }
        }
        Ok(())
    }

    /// `++a` e `a++`.
    fn update(&mut self, sign: &str, is_prefix: bool, target: &'a Expr) -> Done {
        let step = if sign == "++" { Op::Increment } else { Op::Decrement };
        // O valor antigo passa para baixo do que falta, se for ele que se quer.
        let change = |compiler: &mut Self, under: Option<Op>| {
            if is_prefix {
                compiler.emit(step);
                return;
            }
            compiler.emit(Op::ToNumber);
            compiler.emit(Op::Dup);
            under.map(|under| compiler.emit(under));
            compiler.emit(step);
        };
        match target {
            Expr::Name(key) => {
                self.load(*key);
                change(self, None);
                self.store(*key);
            }
            Expr::Member(object, key, _) => {
                self.expr(object)?;
                self.emit(Op::Dup);
                self.emit(Op::Member(*key));
                // `[objeto, velho, velho]` fica `[velho, objeto, velho]`.
                change(self, Some(Op::Under));
                self.emit(Op::SetMember(*key));
            }
            Expr::Index(object, index, _) => {
                self.expr(object)?;
                self.expr(index)?;
                self.index_update(is_prefix, step);
            }
            Expr::SuperMember(name) => {
                self.load(names::THIS);
                self.name(name)?;
                self.index_update(is_prefix, step);
            }
            _ => return Err("Invalid left-hand side expression in postfix operation".into()),
        }
        if !is_prefix {
            self.emit(Op::Pop);
        }
        Ok(())
    }

    fn index_update(&mut self, is_prefix: bool, step: Op) {
        self.emit(Op::ToKey);
        self.emit(Op::DupTwo);
        self.emit(Op::Index);
        if !is_prefix {
            self.emit(Op::ToNumber);
            self.emit(Op::Dup);
            self.emit(Op::UnderThree);
        }
        self.emit(step);
        self.emit(Op::SetIndex);
    }

    fn assign_with(&mut self, sign: &'static str, target: &'a Expr, value: &'a Expr) -> Done {
        let short = match sign {
            "&&" => Some(Op::And(0)),
            "||" => Some(Op::Or(0)),
            "??" => Some(Op::OrNothing(0)),
            _ => None,
        };
        let load = |compiler: &mut Self| {
            match target {
                Expr::Name(key) => compiler.load(*key),
                Expr::Member(object, key, _) => {
                    compiler.expr(object)?;
                    compiler.emit(Op::Dup);
                    compiler.emit(Op::Member(*key));
                }
                Expr::Index(object, index, _) => {
                    compiler.expr(object)?;
                    compiler.expr(index)?;
                    compiler.emit(Op::ToKey);
                    compiler.emit(Op::DupTwo);
                    compiler.emit(Op::Index);
                }
                Expr::SuperMember(name) => {
                    compiler.load(names::THIS);
                    compiler.name(name)?;
                    compiler.emit(Op::ToKey);
                    compiler.emit(Op::DupTwo);
                    compiler.emit(Op::Index);
                }
                _ => return Err(String::from("Invalid left-hand side in assignment")),
            }
            Ok(())
        };
        load(self)?;
        let skip = short.map(|short| self.emit(short));
        self.expr(value)?;
        if skip.is_none() {
            self.emit(binary(sign));
        }
        // Quantos valores ficam por baixo, para limpar se não se guardar nada.
        let extra = match target {
            Expr::Name(key) => {
                self.store(*key);
                0
            }
            Expr::Member(_, key, _) => {
                self.emit(Op::SetMember(*key));
                1
            }
            _ => {
                self.emit(Op::SetIndex);
                2
            }
        };
        if let Some(skip) = skip {
            if extra == 0 {
                self.land(skip);
                return Ok(());
            }
            let end = self.emit(Op::Jump(0));
            self.land(skip);
            for _ in 0..extra {
                self.emit(Op::Swap);
                self.emit(Op::Pop);
            }
            self.land(end);
        }
        Ok(())
    }
}

fn binary(sign: &str) -> Op {
    match sign {
        "+" => Op::Add,
        "-" => Op::Sub,
        "*" => Op::Mul,
        "/" => Op::Div,
        "%" => Op::Rem,
        "**" => Op::Pow,
        "&" => Op::BitAnd,
        "|" => Op::BitOr,
        "^" => Op::BitXor,
        "<<" => Op::Shl,
        ">>" => Op::Shr,
        ">>>" => Op::ShrUnsigned,
        "<" => Op::Less,
        ">" => Op::Greater,
        "<=" => Op::LessOrEqual,
        ">=" => Op::GreaterOrEqual,
        "==" => Op::Equal,
        "!=" => Op::NotEqual,
        "===" => Op::Same,
        "!==" => Op::NotSame,
        "in" => Op::In,
        _ => Op::InstanceOf,
    }
}
