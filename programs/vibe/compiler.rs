//! Confere os tipos e escreve logo o código de máquina, numa só passagem.
//!
//! O resultado de cada conta fica em x0; o que é preciso guardar entretanto vai para
//! a pilha. Quem chama uma função empilha os valores e tira-os no fim. Em x28 está a
//! mesa: o que as funções da linguagem e as variáveis de fora precisam.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

use super::arm::*;
use super::builtins::{self, Builtin, Kind, BUILTINS, COLORS};
use super::lexer::{mistake, Mistake};
use super::parser::{Block, Expr, ExprKind, Function, Operator, Program, Statement, StatementKind, TypeName};

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    Nothing,
    Int,
    Float,
    Bool,
    Text,
    List(Box<Type>),
    /// Um dicionário: de que são as chaves e os valores.
    Map(Box<Type>, Box<Type>),
    /// O número da estrutura.
    Structure(usize),
}

impl Type {
    /// O valor é o endereço de um objeto?
    pub fn is_object(&self) -> bool {
        matches!(self, Type::Text | Type::List(_) | Type::Map(..) | Type::Structure(_))
    }
}

#[derive(Clone)]
pub struct Structure {
    pub name: String,
    pub fields: Vec<(String, Type)>,
}

pub struct Compiled {
    pub code: Vec<u32>,
    /// Quantos números tem a mesa.
    pub slots: usize,
    /// Textos do programa, e onde pôr cada um na mesa.
    pub texts: Vec<(usize, String)>,
    /// Os tipos de que o código fala por número.
    pub types: Vec<Type>,
    pub structures: Vec<Structure>,
    /// Onde pôr na mesa o endereço de cada função, contado em instruções. Só quando se
    /// escreve linha a linha.
    pub functions: Vec<(usize, usize)>,
    pub notes: Notes,
}

/// O que se guarda sobre o código para depois o explicar. Conta-se tudo em instruções.
#[derive(Clone, Default)]
pub struct Notes {
    /// Onde começa cada linha, e o número dela.
    pub lines: Vec<[u32; 2]>,
    /// Onde começa cada função. A primeira é o que está fora de todas, e não tem nome.
    pub functions: Vec<(u32, String)>,
    pub variables: Vec<Known>,
    /// Quando algo corre mal salta-se para o fim da função: de onde para onde.
    detours: Vec<(u32, u32)>,
}

/// Uma variável e a parte do código em que ela existe.
#[derive(Clone)]
pub struct Known {
    pub name: String,
    pub kind: usize,
    pub is_object: bool,
    pub place: Place,
    pub range: Range<u32>,
}

impl Notes {
    /// A instrução que interessa quando se está em `at`.
    pub fn origin(&self, at: u32) -> u32 {
        let next = self.detours.partition_point(|(stub, _)| *stub <= at);
        let detour = next.checked_sub(1).map(|index| self.detours[index]);
        // Depois do último desvio de uma função começa a seguinte.
        detour.filter(|(stub, _)| self.function_number(*stub) == self.function_number(at)).map_or(at, |(_, from)| from)
    }

    pub fn line(&self, at: u32) -> u32 {
        let next = self.lines.partition_point(|[start, _]| *start <= at);
        next.checked_sub(1).map_or(1, |index| self.lines[index][1])
    }

    fn function_number(&self, at: u32) -> usize {
        self.functions.partition_point(|(start, _)| *start <= at).saturating_sub(1)
    }

    pub fn function(&self, at: u32) -> &str {
        self.functions.get(self.function_number(at)).map_or("", |(_, name)| name)
    }
}

type Result<T> = core::result::Result<T, Mistake>;

/// O registo que aponta para a mesa, e os que servem para contas de passagem.
const TABLE: Reg = 28;
const TEMP: Reg = 9;
const CALL: Reg = 16;

/// Quantos valores se empilham de cada vez para fazer uma lista.
const CHUNK: usize = 200;
const MAX_LOCALS: usize = 4_000;

#[derive(Clone)]
struct Signature {
    name: String,
    parameters: Vec<Type>,
    result: Type,
    /// Onde está o endereço dela na mesa, se se escreve linha a linha.
    slot: usize,
}

#[derive(Clone, Copy)]
pub enum Place {
    /// Abaixo da moldura da função.
    Local(usize),
    /// Empilhado por quem chamou; conta a partir do último.
    Parameter(usize),
    /// Na mesa. `true` se pode ainda não ter valor.
    Table(usize, bool),
}

#[derive(Clone)]
struct Variable {
    name: String,
    kind: Type,
    place: Place,
}

/// Saltos por acertar para o fim e para a volta seguinte.
#[derive(Clone, Default)]
struct Loop {
    breaks: Vec<usize>,
    continues: Vec<usize>,
}

/// Guarda-se de uma linha para a outra quando se escreve no terminal: o que já existe
/// continua a existir.
#[derive(Clone)]
pub struct Compiler {
    /// Escreve-se linha a linha. As funções chamam-se pela mesa, para se poderem trocar,
    /// e o valor de uma conta solta mostra-se.
    live: bool,
    structures: Vec<Structure>,
    functions: Vec<Signature>,
    types: Vec<Type>,
    slots: usize,
    texts: BTreeMap<String, usize>,
    /// Os que ainda não foram para a mesa.
    new_texts: Vec<String>,
    code: Vec<u32>,
    /// Chamadas a funções do programa, por acertar.
    calls: Vec<(usize, usize)>,
    globals: Vec<Variable>,
    // O que é de cada função:
    scopes: Vec<Vec<Variable>>,
    locals: usize,
    most_locals: usize,
    loops: Vec<Loop>,
    /// Saltos para quando algo corre mal: onde, porquê e em que linha.
    failures: Vec<(usize, u32, u32)>,
    notes: Notes,
    result: Type,
    in_main: bool,
}

struct Names<'a>(&'a Type, &'a [Structure]);

impl fmt::Display for Names<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Type::Nothing => out.write_str("nada"),
            Type::Int => out.write_str("int"),
            Type::Float => out.write_str("float"),
            Type::Bool => out.write_str("bool"),
            Type::Text => out.write_str("text"),
            Type::List(inside) => write!(out, "[{}]", Names(inside, self.1)),
            Type::Map(key, value) => write!(out, "[{}: {}]", Names(key, self.1), Names(value, self.1)),
            Type::Structure(number) => out.write_str(&self.1[*number].name),
        }
    }
}

pub fn compile(program: &Program) -> Result<Compiled> {
    Compiler::new(false).add(program)
}

impl Compiler {
    pub fn new(live: bool) -> Self {
        Self {
            live,
            structures: Vec::new(),
            functions: Vec::new(),
            types: Vec::new(),
            slots: builtins::FUNCTIONS + BUILTINS.len(),
            texts: BTreeMap::new(),
            new_texts: Vec::new(),
            code: Vec::new(),
            calls: Vec::new(),
            globals: Vec::new(),
            scopes: Vec::new(),
            locals: 0,
            most_locals: 0,
            loops: Vec::new(),
            failures: Vec::new(),
            notes: Notes::default(),
            result: Type::Nothing,
            in_main: true,
        }
    }

    /// Junta mais um bocado ao programa. Se tiver erros, este compilador já não serve:
    /// é preciso ter guardado uma cópia de antes.
    pub fn add(&mut self, program: &Program) -> Result<Compiled> {
        (self.in_main, self.result) = (true, Type::Nothing);
        let numbers = self.declare(program)?;
        // O Rust entra por aqui, com a mesa em x0. O programa começa logo a seguir.
        for instruction in [push(30), push(TABLE), mov(TABLE, 0), bl(4), pop(TABLE), pop(30), RET] {
            self.emit(instruction);
        }
        self.notes.functions.push((self.code.len() as u32, String::new()));
        self.function(Vec::new(), &program.main, 1)?;
        self.in_main = false;
        let mut addresses = Vec::new();
        for (number, function) in numbers.into_iter().zip(&program.functions) {
            addresses.push((self.functions[number].slot, self.code.len()));
            self.notes.functions.push((self.code.len() as u32, function.name.clone()));
            self.result = self.functions[number].result.clone();
            let names = function.parameters.iter().map(|(name, _)| name.clone());
            let parameters = names.zip(self.functions[number].parameters.iter().cloned()).collect();
            let ends = self.function(parameters, &function.body, function.line)?;
            if !ends && self.result != Type::Nothing {
                return mistake(function.line, alloc::format!("a função {} pode chegar ao fim sem devolver nada", function.name));
            }
        }
        for (at, function) in core::mem::take(&mut self.calls) {
            self.code[at] = bl(addresses[function].1 as i32 - at as i32);
        }
        let texts = self.new_texts.drain(..).map(|text| (self.texts[&text], text)).collect();
        Ok(Compiled {
            code: core::mem::take(&mut self.code),
            slots: self.slots,
            texts,
            types: self.types.clone(),
            structures: self.structures.clone(),
            functions: addresses,
            notes: core::mem::take(&mut self.notes),
        })
    }
}

/// Um valor que se carrega para qualquer registo sem mexer nos outros.
enum Simple {
    Number(i64, Type),
    Text(String),
    Variable(Type, Place),
}

impl Compiler {
    /// Toma nota de todas as estruturas e funções, para se poderem usar antes de
    /// aparecerem. Devolve o número de cada função.
    fn declare(&mut self, program: &Program) -> Result<Vec<usize>> {
        let before = self.structures.len();
        let mut numbers = Vec::new();
        for structure in &program.structures {
            if self.structures.iter().any(|other| other.name == structure.name) {
                return mistake(structure.line, alloc::format!("já há uma estrutura chamada {}", structure.name));
            }
            self.structures.push(Structure { name: structure.name.clone(), fields: Vec::new() });
        }
        for (number, structure) in (before..).zip(&program.structures) {
            for (name, kind) in &structure.fields {
                let kind = self.resolve(kind, structure.line)?;
                let fields = &mut self.structures[number].fields;
                if fields.iter().any(|(other, _)| other == name) {
                    return mistake(structure.line, alloc::format!("o campo {name} aparece duas vezes"));
                }
                if fields.len() >= 500 {
                    return mistake(structure.line, "esta estrutura tem campos a mais");
                }
                fields.push((name.clone(), kind));
            }
        }
        for Function { line, name, parameters, result, .. } in &program.functions {
            let old = self.functions.iter().position(|other| other.name == *name);
            if old.is_some_and(|old| !self.live || numbers.contains(&old)) {
                return mistake(*line, alloc::format!("já há uma função chamada {name}"));
            }
            if ["print", "write"].contains(&name.as_str()) {
                return mistake(*line, alloc::format!("{name} já é uma função da linguagem"));
            }
            if parameters.len() > 100 {
                return mistake(*line, "esta função recebe coisas a mais");
            }
            for (index, (parameter, _)) in parameters.iter().enumerate() {
                if parameters[..index].iter().any(|(other, _)| other == parameter) {
                    return mistake(*line, alloc::format!("{parameter} aparece duas vezes"));
                }
            }
            let parameters = parameters.iter().map(|(_, kind)| self.resolve(kind, *line)).collect::<Result<_>>()?;
            let result = result.as_ref().map_or(Ok(Type::Nothing), |kind| self.resolve(kind, *line))?;
            if let Some(old) = old {
                // Quem já a chama conta com ela como era.
                if (&self.functions[old].parameters, &self.functions[old].result) != (&parameters, &result) {
                    return mistake(*line, alloc::format!("a função {name} já existe e recebia ou devolvia outra coisa; dá-lhe outro nome"));
                }
                numbers.push(old);
                continue;
            }
            numbers.push(self.functions.len());
            let slot = if self.live { self.new_slot() } else { 0 };
            self.functions.push(Signature { name: name.clone(), parameters, result, slot });
        }
        Ok(numbers)
    }

    fn resolve(&self, name: &TypeName, line: u32) -> Result<Type> {
        Ok(match name {
            TypeName::List(inside) => Type::List(Box::new(self.resolve(inside, line)?)),
            TypeName::Map(key, value) => {
                let key = self.resolve(key, line)?;
                self.check_key(&key, line)?;
                Type::Map(Box::new(key), Box::new(self.resolve(value, line)?))
            }
            TypeName::Name(name) => match name.as_str() {
                "int" => Type::Int,
                "float" => Type::Float,
                "bool" => Type::Bool,
                "text" => Type::Text,
                _ => match self.structures.iter().position(|structure| structure.name == *name) {
                    Some(number) => Type::Structure(number),
                    None => return mistake(line, alloc::format!("não conheço o tipo {name}; há int, float, bool, text, listas como [int], dicionários como [text: int] e as tuas estruturas")),
                },
            },
        })
    }

    fn check_key(&self, kind: &Type, line: u32) -> Result<()> {
        if !matches!(kind, Type::Int | Type::Text) {
            return mistake(line, alloc::format!("a chave de um dicionário é um text ou um int, não {}", self.show(kind)));
        }
        Ok(())
    }

    fn show(&self, kind: &Type) -> String {
        Names(kind, &self.structures).to_string()
    }

    fn new_slot(&mut self) -> usize {
        self.slots += 1;
        self.slots - 1
    }

    fn type_number(&mut self, kind: &Type) -> usize {
        self.types.iter().position(|other| other == kind).unwrap_or_else(|| {
            self.types.push(kind.clone());
            self.types.len() - 1
        })
    }

    // ---- Escrever código ----

    fn emit(&mut self, instruction: u32) {
        self.code.push(instruction);
    }

    /// Deixa lugar para um salto, a acertar com `land`.
    fn hole(&mut self, instruction: u32) -> usize {
        self.emit(instruction);
        self.code.len() - 1
    }

    /// Faz estes saltos virem dar aqui.
    fn land(&mut self, holes: &[usize], line: u32) -> Result<()> {
        holes.iter().try_for_each(|at| self.aim(*at, self.code.len(), line))
    }

    fn aim(&mut self, at: usize, target: usize, line: u32) -> Result<()> {
        let distance = target as i32 - at as i32;
        let instruction = &mut self.code[at];
        // O salto simples chega a todo o lado; os que têm condição, só a 1 MiB.
        if *instruction >> 26 == 0b000101 {
            *instruction |= distance as u32 & 0x3ff_ffff;
        } else if distance.unsigned_abs() < 1 << 18 {
            *instruction |= (distance as u32 & 0x7_ffff) << 5;
        } else {
            return mistake(line, "isto é grande demais; parte em funções");
        }
        Ok(())
    }

    fn back_to(&mut self, target: usize) {
        self.emit(b(target as i32 - self.code.len() as i32));
    }

    fn number(&mut self, register: Reg, value: i64) {
        if (-0x1_0000..0).contains(&value) {
            return self.emit(movn(register, !value as u32));
        }
        self.emit(movz(register, (value & 0xffff) as u32, 0));
        for shift in [16, 32, 48] {
            let part = (value >> shift & 0xffff) as u32;
            if part != 0 {
                self.emit(movk(register, part, shift));
            }
        }
    }

    fn table_load(&mut self, register: Reg, slot: usize) {
        if slot < 4096 {
            self.emit(ldr(register, TABLE, slot as u32));
        } else {
            self.number(TEMP, slot as i64);
            self.emit(ldr_at(register, TABLE, TEMP));
        }
    }

    fn load(&mut self, register: Reg, place: Place) {
        match place {
            Place::Local(number) if number < 32 => self.emit(ldr_below(register, FRAME, 8 * (number as u32 + 1))),
            Place::Local(number) => {
                self.number(TEMP, 8 * (number as i64 + 1));
                self.emit(sub(TEMP, FRAME, TEMP));
                self.emit(ldr(register, TEMP, 0));
            }
            Place::Parameter(number) => self.emit(ldr(register, FRAME, 2 + 2 * number as u32)),
            Place::Table(slot, _) => self.table_load(register, slot),
        }
    }

    fn store(&mut self, register: Reg, place: Place) {
        match place {
            Place::Local(number) if number < 32 => self.emit(str_below(register, FRAME, 8 * (number as u32 + 1))),
            Place::Local(number) => {
                self.number(TEMP, 8 * (number as i64 + 1));
                self.emit(sub(TEMP, FRAME, TEMP));
                self.emit(str(register, TEMP, 0));
            }
            Place::Parameter(number) => self.emit(str(register, FRAME, 2 + 2 * number as u32)),
            Place::Table(slot, _) if slot < 4096 => self.emit(str(register, TABLE, slot as u32)),
            Place::Table(slot, _) => {
                self.number(TEMP, slot as i64);
                self.emit(str_at(register, TABLE, TEMP));
            }
        }
    }

    /// Tira da pilha estes valores todos.
    fn release(&mut self, count: usize) {
        if count > 0 {
            self.emit(add_number(SP, SP, 16 * count as u32));
        }
    }

    /// Salta para o fim da função, onde se diz o que correu mal.
    fn fail_if(&mut self, instruction: u32, reason: u32, line: u32) {
        let at = self.hole(instruction);
        self.failures.push((at, reason, line));
    }

    fn call_number(&mut self, number: usize, line: u32) {
        // Se correr mal, é preciso saber dizer onde.
        self.number(TEMP, line.into());
        self.emit(str(TEMP, TABLE, builtins::LINE as u32));
        self.emit(ldr(CALL, TABLE, (builtins::FUNCTIONS + number) as u32));
        self.emit(blr(CALL));
    }

    fn call(&mut self, name: &str, line: u32) {
        if let Some(number) = BUILTINS.iter().position(|builtin| builtin.name == name) {
            self.call_number(number, line);
        }
    }

    /// Deita fora o que já ninguém usa, se estiver na altura. Só se pode fazer entre
    /// instruções, quando tudo o que está a uso está na pilha ou na mesa.
    fn maybe_collect(&mut self, line: u32) -> Result<()> {
        self.emit(ldr(TEMP, TABLE, builtins::COLLECT_SOON as u32));
        let skip = self.hole(cbz(TEMP, 0));
        self.emit(add_number(0, SP, 0));
        self.call("@collect", line);
        self.land(&[skip], line)
    }

    // ---- Funções e variáveis ----

    /// Escreve uma função inteira. Diz se acaba sempre por um `return`.
    fn function(&mut self, parameters: Vec<(String, Type)>, body: &Block, line: u32) -> Result<bool> {
        (self.locals, self.most_locals) = (0, 0);
        let count = parameters.len();
        let parameters = parameters.into_iter().enumerate();
        let variables = parameters.map(|(index, (name, kind))| Variable { name, kind, place: Place::Parameter(count - 1 - index) });
        let known = self.notes.variables.len();
        self.scopes = alloc::vec![variables.collect()];
        for Variable { name, kind, place } in self.scopes[0].clone() {
            self.know(name, &kind, place);
        }
        self.mark(line);
        self.emit(ENTER[0]);
        self.emit(ENTER[1]);
        // Só no fim se sabe quantas variáveis tem.
        let size = self.hole(0);
        self.emit(drop_stack(TEMP));
        self.emit(ldr(TEMP, TABLE, builtins::STACK_LIMIT as u32));
        self.emit(add_number(CALL, SP, 0));
        self.emit(cmp(TEMP, CALL));
        self.fail_if(b_if(HS, 0), builtins::FAIL_STACK, line);
        self.maybe_collect(line)?;
        let ends = self.block(body)?;
        LEAVE.into_iter().for_each(|instruction| self.emit(instruction));
        // A pilha anda sempre de 16 em 16.
        self.code[size] = movz(TEMP, (self.most_locals * 8).next_multiple_of(16) as u32, 0);
        self.forget(known);
        for (at, reason, line) in core::mem::take(&mut self.failures) {
            self.notes.detours.push((self.code.len() as u32, at as u32));
            self.land(&[at], line)?;
            self.number(0, reason.into());
            self.number(1, line.into());
            self.call("@fail", line);
        }
        Ok(ends)
    }

    /// Daqui para a frente existe esta variável.
    fn know(&mut self, name: String, kind: &Type, place: Place) {
        let start = self.code.len() as u32;
        let known = Known { name, kind: self.type_number(kind), is_object: kind.is_object(), place, range: start..u32::MAX };
        self.notes.variables.push(known);
    }

    /// Todas as que apareceram desde `from` deixam de existir.
    fn forget(&mut self, from: usize) {
        let now = self.code.len() as u32;
        self.notes.variables[from..].iter_mut().for_each(|known| known.range.end = known.range.end.min(now));
    }

    fn new_local(&mut self, line: u32) -> Result<Place> {
        if self.locals >= MAX_LOCALS {
            return mistake(line, "esta função tem variáveis a mais");
        }
        self.locals += 1;
        self.most_locals = self.most_locals.max(self.locals);
        Ok(Place::Local(self.locals - 1))
    }

    /// Uma variável nova. As de fora de tudo são de todas as funções.
    fn declare_variable(&mut self, name: &str, kind: Type, line: u32) -> Result<Place> {
        let name = name.to_string();
        if self.in_main && self.scopes.len() == 1 {
            if let Some(old) = self.globals.iter().position(|variable| variable.name == name) {
                if !self.live {
                    return mistake(line, alloc::format!("{name} já existe; para mudar o valor, tira o let"));
                }
                let old = self.globals.remove(old);
                // As funções que usam a antiga passam a ver esta, se for do mesmo tipo.
                if old.kind == kind {
                    let place = old.place;
                    self.globals.push(old);
                    return Ok(place);
                }
            }
            let place = Place::Table(self.new_slot(), false);
            self.know(name.clone(), &kind, place);
            self.globals.push(Variable { name, kind, place });
            return Ok(place);
        }
        let place = self.new_local(line)?;
        self.know(name.clone(), &kind, place);
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(Variable { name, kind, place });
        }
        Ok(place)
    }

    fn find_variable(&self, name: &str) -> Option<(Type, Place)> {
        let local = self.scopes.iter().rev().find_map(|scope| scope.iter().rev().find(|variable| variable.name == name));
        if let Some(variable) = local {
            return Some((variable.kind.clone(), variable.place));
        }
        let variable = self.globals.iter().find(|variable| variable.name == name)?;
        let Place::Table(slot, _) = variable.place else { return None };
        // Uma função pode correr antes de a variável ter valor, e uma linha pode parar
        // antes de lho dar. Num número lê-se
        // zero; num objeto é preciso ver se já lá está.
        Some((variable.kind.clone(), Place::Table(slot, (self.live || !self.in_main) && variable.kind.is_object())))
    }

    // ---- Instruções ----

    /// O que se escrever a seguir é desta linha.
    fn mark(&mut self, line: u32) {
        self.notes.lines.push([self.code.len() as u32, line]);
    }

    fn block(&mut self, block: &Block) -> Result<bool> {
        let mut ends = false;
        for statement in block {
            self.mark(statement.line);
            ends |= self.statement(statement)?;
        }
        Ok(ends)
    }

    /// Um bloco com variáveis só dele.
    fn inner_block(&mut self, block: &Block) -> Result<bool> {
        let (locals, known) = (self.locals, self.notes.variables.len());
        self.scopes.push(Vec::new());
        let ends = self.block(block);
        self.scopes.pop();
        self.forget(known);
        self.locals = locals;
        ends
    }

    /// Diz se depois disto nunca se segue em frente.
    fn statement(&mut self, statement: &Statement) -> Result<bool> {
        let line = statement.line;
        match &statement.kind {
            StatementKind::Let(name, wanted, value) => {
                let wanted = wanted.as_ref().map(|kind| self.resolve(kind, line)).transpose()?;
                let found = self.expression(value, wanted.as_ref())?;
                let kind = match wanted {
                    Some(wanted) => {
                        self.convert(&found, &wanted, line)?;
                        wanted
                    }
                    None if found == Type::Nothing => return mistake(line, "isto não dá nenhum valor para guardar"),
                    None => found,
                };
                let place = self.declare_variable(name, kind, line)?;
                self.store(0, place);
            }
            StatementKind::Assign(target, operator, value) => self.assign(target, *operator, value, line)?,
            StatementKind::If(cases, otherwise) => {
                let mut ends = !otherwise.is_empty();
                let mut done = Vec::new();
                for (condition, block) in cases {
                    self.condition(condition)?;
                    let next = self.hole(cbz(0, 0));
                    ends &= self.inner_block(block)?;
                    done.push(self.hole(b(0)));
                    self.land(&[next], line)?;
                }
                ends &= self.inner_block(otherwise)?;
                self.land(&done, line)?;
                return Ok(ends);
            }
            StatementKind::While(Expr { kind: ExprKind::Bool(true), .. }, block) | StatementKind::Loop(block) => {
                let start = self.code.len();
                self.maybe_collect(line)?;
                let state = self.repeat(block)?;
                self.mark(line);
                state.continues.iter().try_for_each(|at| self.aim(*at, start, line))?;
                self.back_to(start);
                self.land(&state.breaks, line)?;
                return Ok(state.breaks.is_empty());
            }
            StatementKind::While(condition, block) => {
                let start = self.code.len();
                self.maybe_collect(line)?;
                self.condition(condition)?;
                let end = self.hole(cbz(0, 0));
                let state = self.repeat(block)?;
                self.mark(line);
                state.continues.iter().try_for_each(|at| self.aim(*at, start, line))?;
                self.back_to(start);
                self.land(&[end], line)?;
                self.land(&state.breaks, line)?;
            }
            StatementKind::Count(name, first, last, inclusive, block) => {
                let locals = self.locals;
                let (counter, limit) = (self.new_local(line)?, self.new_local(line)?);
                for (value, place) in [(first, counter), (last, limit)] {
                    let kind = self.expression(value, None)?;
                    if kind != Type::Int {
                        return mistake(line, alloc::format!("for conta com inteiros e isto é {}", self.show(&kind)));
                    }
                    self.store(0, place);
                }
                let next = |compiler: &mut Self| {
                    compiler.load(0, counter);
                    compiler.load(1, limit);
                    compiler.emit(cmp(0, 1));
                    compiler.hole(b_if(if *inclusive { GT } else { GE }, 0))
                };
                self.count(&[(name, Type::Int)], counter, block, line, next, |_, _| {})?;
                self.locals = locals;
            }
            StatementKind::Each(name, second, list, block) => {
                let locals = self.locals;
                let (items, counter, others) = (self.new_local(line)?, self.new_local(line)?, self.new_local(line)?);
                let mut names = Vec::from([(name.as_str(), Type::Int)]);
                let mut is_map = false;
                match self.expression(list, None)? {
                    Type::List(inside) => names.push(("", *inside)),
                    Type::Text => {
                        self.call("@letters", line);
                        names.push(("", Type::Text));
                    }
                    Type::Map(key, value) => {
                        // Anda-se por uma cópia: o ciclo pode mexer no dicionário.
                        is_map = true;
                        if second.is_some() {
                            self.emit(push(0));
                            self.call("values", line);
                            self.store(0, others);
                            self.emit(pop(0));
                        }
                        self.call("keys", line);
                        names = Vec::from([(name.as_str(), *key), ("", *value)]);
                    }
                    Type::Int => return mistake(line, "para contar escreve o princípio e o fim, como 0..10"),
                    other => return mistake(line, alloc::format!("for anda por listas e textos e isto é {}", self.show(&other))),
                }
                match second {
                    Some(second) => names[1].0 = second,
                    None if is_map => drop(names.pop()),
                    // Com um nome só, é o que está na lista e não o lugar.
                    None => names = Vec::from([(name.as_str(), names.remove(1).1)]),
                }
                self.store(0, items);
                self.store(ZERO, counter);
                let next = |compiler: &mut Self| {
                    compiler.load(1, items);
                    compiler.load(2, counter);
                    compiler.emit(ldr(3, 1, 1));
                    compiler.emit(cmp(2, 3));
                    let end = compiler.hole(b_if(HS, 0));
                    end
                };
                let single = second.is_none();
                self.count(&names, counter, block, line, next, |compiler, index| {
                    compiler.load(2, counter);
                    if !is_map && !single && index == 0 {
                        return compiler.emit(mov(0, 2));
                    }
                    compiler.load(1, if is_map && index == 1 { others } else { items });
                    compiler.emit(ldr(1, 1, 0));
                    compiler.emit(ldr_at(0, 1, 2));
                })?;
                self.locals = locals;
            }
            StatementKind::Break | StatementKind::Continue => {
                let at = self.hole(b(0));
                let Some(state) = self.loops.last_mut() else { return mistake(line, "isto só se usa dentro de um ciclo") };
                if statement.kind == StatementKind::Break { state.breaks.push(at) } else { state.continues.push(at) }
            }
            StatementKind::Return(value) => {
                let wanted = self.result.clone();
                match value {
                    Some(_) if wanted == Type::Nothing => return mistake(line, "daqui não se devolve nada; falta -> e o tipo a seguir ao nome da função"),
                    Some(value) => {
                        let found = self.expression(value, Some(&wanted))?;
                        self.convert(&found, &wanted, line)?;
                    }
                    None if wanted != Type::Nothing => return mistake(line, alloc::format!("falta o que devolver, um {}", self.show(&wanted))),
                    None => {}
                }
                LEAVE.into_iter().for_each(|instruction| self.emit(instruction));
                return Ok(true);
            }
            // `sources.rs` já os trocou pelo que estava nos ficheiros.
            StatementKind::Use(name) => return mistake(line, alloc::format!("não sei ir buscar {name}")),
            StatementKind::Do(value) if self.live && self.in_main && self.scopes.len() == 1 => {
                let kind = self.expression(value, None)?;
                if kind != Type::Nothing {
                    self.to_text(&kind, line)?;
                    let slot = self.text_slot("\n");
                    self.table_load(1, slot);
                    self.call("@concat", line);
                    self.call("@print", line);
                }
            }
            StatementKind::Do(value) => {
                match &value.kind {
                    ExprKind::Call(name, _) => {
                        self.expression(value, None)?;
                        return Ok(name == "exit" && !self.functions.iter().any(|function| function.name == "exit"));
                    }
                    ExprKind::Binary(Operator::Equal, ..) => return mistake(line, "== compara; para mudar uma variável usa só um ="),
                    _ => return mistake(line, "esta linha não faz nada com o resultado"),
                }
            }
        }
        Ok(false)
    }

    /// O miolo de um ciclo.
    fn repeat(&mut self, block: &Block) -> Result<Loop> {
        self.loops.push(Loop::default());
        self.inner_block(block)?;
        Ok(self.loops.pop().unwrap_or_default())
    }

    /// Um ciclo com contador. `next` salta para o fim quando não há mais, e `value` põe
    /// em x0 o que fica nesta volta em cada um dos nomes.
    fn count(
        &mut self, names: &[(&str, Type)], counter: Place, block: &Block, line: u32,
        next: impl FnOnce(&mut Self) -> usize, value: impl Fn(&mut Self, usize),
    ) -> Result<()> {
        let start = self.code.len();
        self.maybe_collect(line)?;
        let end = next(self);
        let known = self.notes.variables.len();
        self.scopes.push(Vec::new());
        for (index, (name, kind)) in names.iter().enumerate() {
            value(self, index);
            let variable = self.declare_variable(name, kind.clone(), line)?;
            self.store(0, variable);
        }
        let state = self.repeat(block)?;
        self.scopes.pop();
        self.forget(known);
        self.mark(line);
        self.land(&state.continues, line)?;
        self.load(0, counter);
        self.emit(add_number(0, 0, 1));
        self.store(0, counter);
        self.back_to(start);
        self.land(&[end], line)?;
        self.land(&state.breaks, line)
    }

    fn assign(&mut self, target: &Expr, operator: Option<Operator>, value: &Expr, line: u32) -> Result<()> {
        match &target.kind {
            ExprKind::Name(name) => {
                let Some((kind, place)) = self.find_variable(name) else {
                    return mistake(line, alloc::format!("{name} ainda não existe; escreve let {name} = ..."));
                };
                let found = match operator {
                    None => self.expression(value, Some(&kind))?,
                    Some(operator) => self.binary(operator, target, value, line)?,
                };
                self.convert(&found, &kind, line)?;
                self.store(0, place);
            }
            ExprKind::Index(list, index) => {
                let kind = match self.expression(list, None)? {
                    Type::List(kind) => *kind,
                    map @ Type::Map(..) => return self.assign_key(&map, index, operator, value, line),
                    Type::Text => return mistake(line, "não se muda uma letra de um texto; faz um texto novo"),
                    other => return mistake(line, alloc::format!("isto não é uma lista, é {}", self.show(&other))),
                };
                self.emit(push(0));
                self.index(index)?;
                self.emit(push(0));
                if operator.is_some() {
                    self.emit(mov(2, 0));
                    self.emit(ldr(1, SP, 2));
                    self.item(line);
                }
                self.change(operator, &kind, value, line)?;
                self.emit(pop(2));
                self.emit(pop(1));
                self.bounds(line);
                self.emit(str_at(0, 1, 2));
            }
            ExprKind::Field(object, name) => {
                let (kind, field) = self.field(object, name, target.line)?;
                self.emit(push(1));
                if operator.is_some() {
                    self.emit(ldr(0, 1, field));
                }
                self.change(operator, &kind, value, line)?;
                self.emit(pop(1));
                self.emit(str(0, 1, field));
            }
            _ => return mistake(line, "só se muda uma variável, um campo ou um lugar de uma lista"),
        }
        Ok(())
    }

    /// Muda ou acrescenta uma chave do dicionário que está em x0.
    fn assign_key(&mut self, map: &Type, key: &Expr, operator: Option<Operator>, value: &Expr, line: u32) -> Result<()> {
        let Type::Map(_, kind) = map else { return Ok(()) };
        let number = self.type_number(map) as i64;
        self.emit(push(0));
        self.key(map, key)?;
        self.emit(push(0));
        if operator.is_some() {
            self.emit(mov(1, 0));
            self.emit(ldr(0, SP, 2));
            self.number(2, number);
            self.call("@look", line);
        }
        self.change(operator, kind, value, line)?;
        self.emit(mov(2, 0));
        self.emit(pop(1));
        self.emit(pop(0));
        self.number(3, number);
        self.call("@put", line);
        Ok(())
    }

    /// Uma chave para este dicionário.
    fn key(&mut self, map: &Type, value: &Expr) -> Result<()> {
        let Type::Map(key, _) = map else { return Ok(()) };
        let found = self.expression(value, None)?;
        if found != **key {
            return mistake(value.line, alloc::format!("as chaves deste dicionário são {} e isto é {}", self.show(key), self.show(&found)));
        }
        Ok(())
    }

    /// O valor novo de um sítio cujo valor atual está em x0, se for preciso.
    fn change(&mut self, operator: Option<Operator>, kind: &Type, value: &Expr, line: u32) -> Result<()> {
        let found = match operator {
            None => self.expression(value, Some(kind))?,
            Some(operator) => {
                self.emit(push(0));
                let right = self.expression(value, None)?;
                self.emit(pop(1));
                self.operate(operator, kind, &right, line)?
            }
        };
        self.convert(&found, kind, line)
    }

    // ---- Contas ----

    /// Passa o que está em x0 de um tipo para outro. Só de int para float; o resto
    /// tem de ser igual.
    fn convert(&mut self, found: &Type, wanted: &Type, line: u32) -> Result<()> {
        if found == wanted {
            return Ok(());
        }
        if (found, wanted) == (&Type::Int, &Type::Float) {
            self.int_to_float(0);
            return Ok(());
        }
        let advice = match (found, wanted) {
            (Type::Float, Type::Int) => "; usa int(...) ou round(...)",
            (_, Type::Text) => "; usa text(...)",
            _ => "",
        };
        mistake(line, alloc::format!("aqui é preciso {} e isto é {}{advice}", self.show(wanted), self.show(found)))
    }

    fn int_to_float(&mut self, register: Reg) {
        self.emit(int_to_float(0, register));
        self.emit(from_float_register(register, 0));
    }

    fn condition(&mut self, value: &Expr) -> Result<()> {
        let found = self.expression(value, None)?;
        if found != Type::Bool {
            return mistake(value.line, alloc::format!("aqui é preciso verdadeiro ou falso e isto é {}", self.show(&found)));
        }
        Ok(())
    }

    /// Um número para escolher um lugar.
    fn index(&mut self, value: &Expr) -> Result<()> {
        let found = self.expression(value, None)?;
        if found != Type::Int {
            return mistake(value.line, alloc::format!("o lugar numa lista é um int e isto é {}", self.show(&found)));
        }
        Ok(())
    }

    /// A lista está em x1 e o lugar em x2. Confirma que existe e deixa em x1 os dados.
    fn bounds(&mut self, line: u32) {
        self.emit(ldr(3, 1, 1));
        self.emit(cmp(2, 3));
        self.fail_if(b_if(HS, 0), builtins::FAIL_INDEX, line);
        self.emit(ldr(1, 1, 0));
    }

    fn item(&mut self, line: u32) {
        self.bounds(line);
        self.emit(ldr_at(0, 1, 2));
    }

    /// Deixa em x1 os dados do objeto. Devolve o tipo do campo e onde está.
    fn field(&mut self, object: &Expr, name: &str, line: u32) -> Result<(Type, u32)> {
        let found = self.expression(object, None)?;
        let Type::Structure(number) = found else {
            return mistake(line, alloc::format!("um {} não tem campos", self.show(&found)));
        };
        let fields = &self.structures[number].fields;
        let Some(index) = fields.iter().position(|(field, _)| field == name) else {
            let names: Vec<_> = fields.iter().map(|(field, _)| field.as_str()).collect();
            return mistake(line, alloc::format!("{} não tem {name}; tem {}", self.structures[number].name, names.join(", ")));
        };
        let kind = fields[index].1.clone();
        self.emit(ldr(1, 0, 0));
        Ok((kind, index as u32))
    }

    fn text_slot(&mut self, text: &str) -> usize {
        if let Some(slot) = self.texts.get(text) {
            return *slot;
        }
        let slot = self.new_slot();
        self.texts.insert(text.to_string(), slot);
        self.new_texts.push(text.to_string());
        slot
    }

    fn simple(&self, value: &Expr) -> Option<Simple> {
        Some(match &value.kind {
            ExprKind::Int(value) => Simple::Number(*value, Type::Int),
            ExprKind::Float(value) => Simple::Number(value.to_bits() as i64, Type::Float),
            ExprKind::Bool(value) => Simple::Number((*value).into(), Type::Bool),
            ExprKind::Text(text) => Simple::Text(text.clone()),
            ExprKind::Name(name) => match self.find_variable(name) {
                Some((_, Place::Table(_, true))) => return None,
                Some((kind, place)) => Simple::Variable(kind, place),
                None if name == "pi" => Simple::Number(core::f64::consts::PI.to_bits() as i64, Type::Float),
                None => Simple::Number(COLORS.iter().find(|(color, _)| color == name)?.1, Type::Int),
            },
            _ => return None,
        })
    }

    fn load_simple(&mut self, register: Reg, value: Simple) -> Type {
        match value {
            Simple::Number(value, kind) => {
                self.number(register, value);
                kind
            }
            Simple::Text(text) => {
                let slot = self.text_slot(&text);
                self.table_load(register, slot);
                Type::Text
            }
            Simple::Variable(kind, place) => {
                self.load(register, place);
                kind
            }
        }
    }

    /// Faz a conta e deixa o resultado em x0. `hint` é o tipo de que se está à
    /// espera; só ajuda onde o valor não diz tudo, como numa lista vazia.
    fn expression(&mut self, value: &Expr, hint: Option<&Type>) -> Result<Type> {
        if let Some(simple) = self.simple(value) {
            return Ok(self.load_simple(0, simple));
        }
        let line = value.line;
        match &value.kind {
            ExprKind::Name(name) => match self.find_variable(name) {
                Some((kind, place)) => {
                    self.load(0, place);
                    self.fail_if(cbz(0, 0), builtins::FAIL_UNSET, line);
                    Ok(kind)
                }
                None if self.functions.iter().any(|function| function.name == *name) || BUILTINS.iter().any(|builtin| builtin.name == name) => {
                    mistake(line, alloc::format!("{name} é uma função; faltam os parênteses"))
                }
                None => mistake(line, alloc::format!("não conheço {name}")),
            },
            ExprKind::Join(parts) => self.join(parts, "", line),
            ExprKind::List(items) => self.list(items, hint, line),
            ExprKind::Map(pairs) => self.map(pairs, hint, line),
            ExprKind::Make(name, fields) => self.make(name, fields, line),
            ExprKind::Negate(inside) => {
                let kind = self.expression(inside, hint)?;
                match kind {
                    Type::Int => self.emit(sub(0, ZERO, 0)),
                    Type::Float => [to_float_register(0, 0), fneg(0, 0), from_float_register(0, 0)].into_iter().for_each(|code| self.emit(code)),
                    _ => return mistake(line, alloc::format!("o sinal - é para números e isto é {}", self.show(&kind))),
                }
                Ok(kind)
            }
            ExprKind::Not(inside) => {
                self.condition(inside)?;
                self.emit(flip(0));
                Ok(Type::Bool)
            }
            ExprKind::Binary(operator @ (Operator::And | Operator::Or), left, right) => {
                self.condition(left)?;
                let skip = self.hole(if *operator == Operator::And { cbz(0, 0) } else { cbnz(0, 0) });
                self.condition(right)?;
                self.land(&[skip], line)?;
                Ok(Type::Bool)
            }
            ExprKind::Binary(operator, left, right) => self.binary(*operator, left, right, line),
            ExprKind::Call(name, arguments) => self.call_named(name, arguments, line),
            ExprKind::Index(list, index) => {
                let kind = self.expression(list, None)?;
                if let Type::Map(_, value) = &kind {
                    self.emit(push(0));
                    self.key(&kind, index)?;
                    self.emit(mov(1, 0));
                    self.emit(pop(0));
                    let number = self.type_number(&kind);
                    self.number(2, number as i64);
                    self.call("@look", line);
                    return Ok((**value).clone());
                }
                if let Some(simple) = self.simple(index) {
                    self.emit(mov(1, 0));
                    let found = self.load_simple(2, simple);
                    if found != Type::Int {
                        return mistake(line, alloc::format!("o lugar numa lista é um int e isto é {}", self.show(&found)));
                    }
                } else {
                    self.emit(push(0));
                    self.index(index)?;
                    self.emit(mov(2, 0));
                    self.emit(pop(1));
                }
                match kind {
                    Type::List(inside) => {
                        self.item(line);
                        Ok(*inside)
                    }
                    Type::Text => {
                        self.emit(mov(0, 1));
                        self.emit(mov(1, 2));
                        self.call("@letter", line);
                        Ok(Type::Text)
                    }
                    other => mistake(line, alloc::format!("isto não é uma lista, é {}", self.show(&other))),
                }
            }
            ExprKind::Field(object, name) => {
                let (kind, field) = self.field(object, name, line)?;
                self.emit(ldr(0, 1, field));
                Ok(kind)
            }
            // Os outros são todos simples.
            _ => mistake(line, "não percebo este valor"),
        }
    }

    fn binary(&mut self, operator: Operator, left: &Expr, right: &Expr, line: u32) -> Result<Type> {
        let first = self.expression(left, None)?;
        let second = if let Some(simple) = self.simple(right) {
            self.emit(mov(1, 0));
            self.load_simple(0, simple)
        } else {
            self.emit(push(0));
            // `lista == []` só se percebe pelo outro lado.
            let second = self.expression(right, Some(&first))?;
            self.emit(pop(1));
            second
        };
        self.operate(operator, &first, &second, line)
    }

    /// Uma conta entre x1, à esquerda, e x0, à direita.
    fn operate(&mut self, operator: Operator, left: &Type, right: &Type, line: u32) -> Result<Type> {
        use Operator::*;
        let compares = matches!(operator, Equal | Different | Less | LessOrEqual | Greater | GreaterOrEqual);
        let equality = matches!(operator, Equal | Different);
        let whole = match operator {
            Equal => EQ,
            Different => NE,
            Less => LT,
            LessOrEqual => LE,
            Greater => GT,
            _ => GE,
        };
        match (left, right) {
            (Type::Int, Type::Int) => match operator {
                Add => self.emit(add(0, 1, 0)),
                Subtract => self.emit(sub(0, 1, 0)),
                Multiply => self.emit(mul(0, 1, 0)),
                Divide | Remainder => {
                    self.fail_if(cbz(0, 0), builtins::FAIL_DIVISION, line);
                    if operator == Divide {
                        self.emit(sdiv(0, 1, 0));
                    } else {
                        self.emit(sdiv(2, 1, 0));
                        self.emit(msub(0, 2, 0, 1));
                    }
                }
                _ => {
                    self.emit(cmp(1, 0));
                    self.emit(cset(0, whole));
                }
            },
            (Type::Int | Type::Float, Type::Int | Type::Float) => {
                for (number, register, kind) in [(0, 1, left), (1, 0, right)] {
                    self.emit(if *kind == Type::Int { int_to_float(number, register) } else { to_float_register(number, register) });
                }
                match operator {
                    Add => self.emit(fadd(0, 0, 1)),
                    Subtract => self.emit(fsub(0, 0, 1)),
                    Multiply => self.emit(fmul(0, 0, 1)),
                    Divide => self.emit(fdiv(0, 0, 1)),
                    Remainder => {
                        self.emit(from_float_register(0, 0));
                        self.emit(from_float_register(1, 1));
                        self.call("@remainder", line);
                        return Ok(Type::Float);
                    }
                    _ => {
                        self.emit(fcmp(0, 1));
                        // Estas duas dão falso quando um dos lados não é um número.
                        self.emit(cset(0, match operator {
                            Less => MI,
                            LessOrEqual => LS,
                            _ => whole,
                        }));
                        return Ok(Type::Bool);
                    }
                }
                self.emit(from_float_register(0, 0));
                return Ok(Type::Float);
            }
            (Type::Text, Type::Text) if operator == Add || compares => {
                for code in [mov(2, 0), mov(0, 1), mov(1, 2)] {
                    self.emit(code);
                }
                if operator == Add {
                    self.call("@concat", line);
                    return Ok(Type::Text);
                }
                self.call("@compare", line);
                self.emit(cmp(0, ZERO));
                self.emit(cset(0, whole));
            }
            (Type::Bool, Type::Bool) if equality => {
                self.emit(cmp(1, 0));
                self.emit(cset(0, whole));
            }
            (Type::List(_) | Type::Map(..) | Type::Structure(_), _) if equality && left == right => {
                let number = self.type_number(left);
                self.number(2, number as i64);
                self.call("@equal", line);
                if operator == Different {
                    self.emit(flip(0));
                }
            }
            (Type::Text, _) | (_, Type::Text) if operator == Add => {
                return mistake(line, "para juntar outra coisa a um texto usa chavetas: \"tens {pontos} pontos\"");
            }
            _ => return mistake(line, alloc::format!("não se pode fazer esta conta entre {} e {}", self.show(left), self.show(right))),
        }
        Ok(if compares { Type::Bool } else { Type::Int })
    }

    /// Passa a texto o que está em x0.
    fn to_text(&mut self, kind: &Type, line: u32) -> Result<()> {
        if *kind == Type::Nothing {
            return mistake(line, "isto não dá nenhum valor");
        }
        if *kind != Type::Text {
            let number = self.type_number(kind);
            self.number(1, number as i64);
            self.call("@text", line);
        }
        Ok(())
    }

    /// Junta tudo num texto, com `between` pelo meio.
    fn join(&mut self, parts: &[Expr], between: &str, line: u32) -> Result<Type> {
        if parts.len() > CHUNK {
            return mistake(line, "há coisas a mais para juntar de uma vez");
        }
        for part in parts {
            let kind = self.expression(part, None)?;
            self.to_text(&kind, part.line)?;
            self.emit(push(0));
        }
        let slot = self.text_slot(between);
        self.emit(add_number(0, SP, 0));
        self.number(1, parts.len() as i64);
        self.table_load(2, slot);
        self.call("@join", line);
        self.release(parts.len());
        Ok(Type::Text)
    }

    fn list(&mut self, items: &[Expr], hint: Option<&Type>, line: u32) -> Result<Type> {
        let mut kind = match hint {
            Some(Type::List(inside)) => Some((**inside).clone()),
            _ if items.iter().any(|item| matches!(item.kind, ExprKind::Float(_))) => Some(Type::Float),
            _ => None,
        };
        // A lista vai logo para a pilha, e enche-se aos bocados.
        let list = self.hole(0);
        self.call("@list", line);
        self.emit(push(0));
        for items in items.chunks(CHUNK) {
            for item in items {
                let found = self.expression(item, kind.as_ref())?;
                if found == Type::Nothing {
                    return mistake(item.line, "isto não dá nenhum valor para pôr na lista");
                }
                let wanted = kind.get_or_insert(found.clone()).clone();
                self.convert(&found, &wanted, item.line)?;
                self.emit(push(0));
            }
            self.emit(ldr(0, SP, 2 * items.len() as u32));
            self.emit(add_number(1, SP, 0));
            self.number(2, items.len() as i64);
            self.call("@append", line);
            self.release(items.len());
        }
        self.emit(pop(0));
        let Some(kind) = kind else {
            return mistake(line, "não sei o que esta lista vai ter; escreve por exemplo let nomes: [text] = []");
        };
        self.code[list] = movz(0, kind.is_object().into(), 0);
        Ok(Type::List(Box::new(kind)))
    }

    fn map(&mut self, pairs: &[(Expr, Expr)], hint: Option<&Type>, line: u32) -> Result<Type> {
        let mut kinds = match hint {
            Some(Type::Map(key, value)) => Some(((**key).clone(), (**value).clone())),
            _ => None,
        };
        let has_float = pairs.iter().any(|(_, value)| matches!(value.kind, ExprKind::Float(_)));
        let start = self.code.len();
        self.emit(0);
        self.emit(0);
        self.call("@map", line);
        self.emit(push(0));
        for (key, value) in pairs {
            let found_key = self.expression(key, None)?;
            self.emit(push(0));
            let hint = kinds.as_ref().map(|(_, value)| value.clone()).or(has_float.then_some(Type::Float));
            let found = self.expression(value, hint.as_ref())?;
            if found == Type::Nothing {
                return mistake(value.line, "isto não dá nenhum valor para guardar");
            }
            let (wanted_key, wanted) = kinds.get_or_insert((found_key.clone(), hint.unwrap_or(found.clone()))).clone();
            self.check_key(&wanted_key, key.line)?;
            self.convert(&found_key, &wanted_key, key.line)?;
            self.convert(&found, &wanted, value.line)?;
            self.emit(mov(2, 0));
            self.emit(pop(1));
            self.emit(ldr(0, SP, 0));
            let number = self.type_number(&Type::Map(Box::new(wanted_key), Box::new(wanted)));
            self.number(3, number as i64);
            self.call("@put", key.line);
        }
        self.emit(pop(0));
        let Some((key, value)) = kinds else {
            return mistake(line, "não sei o que este dicionário vai ter; escreve por exemplo let idades: [text: int] = [:]");
        };
        self.code[start] = movz(0, key.is_object().into(), 0);
        self.code[start + 1] = movz(1, value.is_object().into(), 0);
        Ok(Type::Map(Box::new(key), Box::new(value)))
    }

    fn make(&mut self, name: &str, values: &[(String, Expr)], line: u32) -> Result<Type> {
        let Some(number) = self.structures.iter().position(|structure| structure.name == name) else {
            return mistake(line, alloc::format!("não conheço a estrutura {name}"));
        };
        let fields = self.structures[number].fields.clone();
        for (index, (field, value)) in values.iter().enumerate() {
            let Some((_, wanted)) = fields.iter().find(|(name, _)| name == field) else {
                return mistake(value.line, alloc::format!("{name} não tem {field}"));
            };
            if values[..index].iter().any(|(other, _)| other == field) {
                return mistake(value.line, alloc::format!("{field} aparece duas vezes"));
            }
            let found = self.expression(value, Some(wanted))?;
            self.convert(&found, wanted, value.line)?;
            self.emit(push(0));
        }
        if let Some((missing, _)) = fields.iter().find(|(field, _)| !values.iter().any(|(name, _)| name == field)) {
            return mistake(line, alloc::format!("falta dizer {missing}"));
        }
        self.number(0, fields.len() as i64);
        self.number(1, fields.iter().any(|(_, kind)| kind.is_object()).into());
        self.call("@record", line);
        self.emit(ldr(1, 0, 0));
        for (index, (field, _)) in values.iter().rev().enumerate() {
            let to = fields.iter().position(|(name, _)| name == field).unwrap_or(0);
            self.emit(ldr(2, SP, 2 * index as u32));
            self.emit(str(2, 1, to as u32));
        }
        // Aos bocados, porque a instrução só soma até 4095.
        for part in values.chunks(CHUNK) {
            self.release(part.len());
        }
        Ok(Type::Structure(number))
    }

    // ---- Chamadas ----

    fn call_named(&mut self, name: &str, arguments: &[Expr], line: u32) -> Result<Type> {
        if let Some(number) = self.functions.iter().position(|function| function.name == name) {
            return self.call_function(number, arguments, line);
        }
        if name == "print" || name == "write" {
            self.join(arguments, " ", line)?;
            if name == "print" {
                let slot = self.text_slot("\n");
                self.table_load(1, slot);
                self.call("@concat", line);
            }
            self.call("@print", line);
            return Ok(Type::Nothing);
        }
        let same_name: Vec<(usize, &'static Builtin)> =
            BUILTINS.iter().enumerate().filter(|(_, builtin)| builtin.name == name && !name.starts_with('@')).collect();
        if same_name.is_empty() {
            return mistake(line, match self.find_variable(name) {
                Some(_) => alloc::format!("{name} é uma variável, não uma função"),
                None => alloc::format!("não conheço a função {name}"),
            });
        }
        let candidates: Vec<_> = same_name.iter().filter(|(_, builtin)| builtin.parameters.len() == arguments.len()).copied().collect();
        if candidates.is_empty() {
            let count = same_name[0].1.parameters.len();
            return mistake(line, alloc::format!("{name} recebe {count} e aqui tem {}", arguments.len()));
        }
        // Os valores vão para a pilha à medida que se fazem. Só depois de saber o tipo
        // de todos é que se escolhe a função.
        let mut kinds: Vec<Type> = Vec::new();
        for (index, argument) in arguments.iter().enumerate() {
            let parameter = candidates[0].1.parameters[index];
            let hint = match (parameter, kinds.first()) {
                (Kind::Item, Some(Type::List(inside))) => Some((**inside).clone()),
                (_, Some(Type::Map(_, value))) if index == 2 => Some((**value).clone()),
                (Kind::Texts, _) => Some(Type::List(Box::new(Type::Text))),
                _ => None,
            };
            let mut kind = self.expression(argument, hint.as_ref())?;
            if parameter == Kind::Any {
                self.to_text(&kind, line)?;
                kind = Type::Text;
            }
            self.emit(push(0));
            kinds.push(kind);
        }
        let exact = candidates.iter().find(|(_, builtin)| fits(builtin, &kinds, false).is_some());
        let Some((number, builtin, item)) = exact
            .or_else(|| candidates.iter().find(|(_, builtin)| fits(builtin, &kinds, true).is_some()))
            .and_then(|(number, builtin)| Some((*number, *builtin, fits(builtin, &kinds, true)?)))
        else {
            let given: Vec<_> = kinds.iter().map(|kind| self.show(kind)).collect();
            let wanted: Vec<_> = candidates.iter().map(|(_, builtin)| signature(builtin)).collect();
            return mistake(line, alloc::format!("{name} recebe {} e aqui tem ({})", wanted.join(" ou "), given.join(", ")));
        };
        for (index, kind) in kinds.iter().enumerate().rev() {
            self.emit(pop(index as Reg));
            let wants_float = match builtin.parameters[index] {
                Kind::Float => true,
                Kind::Item => item == Some(Type::Float),
                Kind::Value => matches!(&item, Some(Type::Map(_, value)) if **value == Type::Float),
                _ => false,
            };
            if wants_float && *kind == Type::Int {
                self.int_to_float(index as Reg);
            }
        }
        if let Some(item) = &item {
            let number = self.type_number(item);
            self.number(kinds.len() as Reg, number as i64);
        }
        self.call_number(number, line);
        let item = item.unwrap_or(Type::Nothing);
        Ok(match builtin.result {
            Kind::Nothing => Type::Nothing,
            Kind::Int => Type::Int,
            Kind::Float => Type::Float,
            Kind::Bool => Type::Bool,
            Kind::Text | Kind::Any => Type::Text,
            Kind::Texts => Type::List(Box::new(Type::Text)),
            Kind::List => Type::List(Box::new(item)),
            Kind::Item | Kind::Map => item,
            Kind::Key | Kind::Keys | Kind::Value | Kind::Values => {
                let Type::Map(key, value) = item else { return Ok(Type::Nothing) };
                match builtin.result {
                    Kind::Key => *key,
                    Kind::Value => *value,
                    Kind::Keys => Type::List(key),
                    _ => Type::List(value),
                }
            }
        })
    }

    fn call_function(&mut self, number: usize, arguments: &[Expr], line: u32) -> Result<Type> {
        let Signature { name, parameters, result, slot } = &self.functions[number];
        if parameters.len() != arguments.len() {
            return mistake(line, alloc::format!("{name} recebe {} e aqui tem {}", parameters.len(), arguments.len()));
        }
        let (parameters, result, slot) = (parameters.clone(), result.clone(), *slot);
        for (argument, wanted) in arguments.iter().zip(&parameters) {
            let found = self.expression(argument, Some(wanted))?;
            self.convert(&found, wanted, argument.line)?;
            self.emit(push(0));
        }
        if self.live {
            self.table_load(CALL, slot);
            self.emit(blr(CALL));
        } else {
            let at = self.hole(0);
            self.calls.push((at, number));
        }
        self.release(arguments.len());
        Ok(result)
    }
}

/// Estes valores servem a esta função? `Some` traz o T dela, se tiver um, ou o tipo do
/// dicionário.
fn fits(builtin: &Builtin, kinds: &[Type], convert: bool) -> Option<Option<Type>> {
    let mut item = None;
    for (parameter, kind) in builtin.parameters.iter().zip(kinds) {
        let int_as_float = convert && *kind == Type::Int;
        let good = match parameter {
            Kind::Nothing => false,
            Kind::Int => *kind == Type::Int,
            Kind::Float => *kind == Type::Float || int_as_float,
            Kind::Bool => *kind == Type::Bool,
            Kind::Text | Kind::Any => *kind == Type::Text,
            Kind::Texts => matches!(kind, Type::List(inside) if **inside == Type::Text),
            Kind::List => {
                let Type::List(inside) = kind else { return None };
                item = Some((**inside).clone());
                true
            }
            Kind::Map => {
                item = Some(kind.clone());
                matches!(kind, Type::Map(..))
            }
            Kind::Key => matches!(&item, Some(Type::Map(key, _)) if **key == *kind),
            Kind::Value => matches!(&item, Some(Type::Map(_, value)) if **value == *kind || int_as_float && **value == Type::Float),
            Kind::Keys | Kind::Values => false,
            Kind::Item => match &item {
                Some(item) => item == kind || int_as_float && *item == Type::Float,
                None => {
                    item = Some(kind.clone());
                    *kind != Type::Nothing
                }
            },
        };
        if !good {
            return None;
        }
    }
    Some(item)
}

/// O que uma função recebe, para mostrar num erro.
fn signature(builtin: &Builtin) -> String {
    let names: Vec<_> = builtin
        .parameters
        .iter()
        .map(|kind| match kind {
            Kind::Nothing => "nada",
            Kind::Int => "int",
            Kind::Float => "float",
            Kind::Bool => "bool",
            Kind::Text => "text",
            Kind::Any => "qualquer coisa",
            Kind::Texts => "[text]",
            Kind::List => "[T]",
            Kind::Item => "T",
            Kind::Map => "[K: V]",
            Kind::Key => "K",
            Kind::Value => "V",
            Kind::Keys => "[K]",
            Kind::Values => "[V]",
        })
        .collect();
    alloc::format!("({})", names.join(", "))
}
