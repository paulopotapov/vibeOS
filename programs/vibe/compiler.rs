//! Confere os tipos e escreve logo o código de máquina, numa só passagem.
//!
//! O resultado de cada conta fica em x0, ou em d0 se tiver vírgula; o que é preciso guardar
//! entretanto vai para outro registo, ou para a pilha se pelo meio se chamar alguém. Quem
//! chama uma função empilha os valores e tira-os no fim. Em x28 está a mesa: o que as
//! funções da linguagem e as variáveis de fora precisam.
//!
//! As variáveis mais usadas de cada função andam em x19 a x27 e d8 a d15 (`registers.rs`
//! escolhe-as). O que se guarda nelas vai também sempre para o lugar delas na pilha: é lá
//! que se procura o lixo e que se vê o que valiam quando algo corre mal. Uma função
//! estraga os registos de quem a chama, que depois os vai buscar outra vez à pilha.

mod arrows;

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

use super::arm::*;
use super::builtins::{self, Builtin, Kind, BUILTINS, COLORS};
use super::lexer::{mistake, Mistake};
use super::registers::{self, Choice};
use super::parser::{self, Block, Expr, ExprKind, Function, Operator, Program, Statement, StatementKind, TypeName};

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

/// Os registos das variáveis, e os que guardam contas a meio: quantos há e o primeiro.
const HELD: Range<Reg> = 19..28;
const HELD_FLOATS: Range<Reg> = 8..16;
const WAITING: Range<Reg> = 10..16;
const FIRST_WAITING_FLOAT: Reg = 16;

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

/// O registo onde está um valor. Um número com vírgula pode estar em qualquer dos dois tipos.
#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    X(Reg),
    D(Reg),
}

use At::{D, X};

impl At {
    /// É o registo de uma variável, em que mais ninguém mexe?
    fn is_held(self) -> bool {
        match self {
            X(register) => HELD.contains(&register),
            D(register) => HELD_FLOATS.contains(&register),
        }
    }
}

/// O que uma conta deixa: um valor, ou só as marcas de uma comparação.
enum Outcome {
    Value(Type, At),
    Flags(u32),
}

/// Um valor à espera enquanto se faz outra conta.
struct Waiting {
    at: At,
    /// Onde se há de escrever como se guarda, quantas chamadas já havia, e quantos estavam
    /// à espera antes deste.
    saved: Option<(usize, usize, Reg)>,
}

#[derive(Clone)]
struct Variable {
    name: String,
    kind: Type,
    place: Place,
    /// O registo dela, se tiver um.
    held: Option<At>,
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
    /// As de fora que têm sempre o mesmo número.
    constants: BTreeMap<String, (i64, Type)>,
    // O que é de cada função:
    scopes: Vec<Vec<Variable>>,
    locals: usize,
    most_locals: usize,
    loops: Vec<Loop>,
    /// Saltos para quando algo corre mal: onde, porquê, em que linha, e o registo com o
    /// lugar que não existe.
    failures: Vec<(usize, u32, u32, Reg)>,
    /// Números com vírgula a pôr a seguir à função, e quem os quer ler.
    numbers: Vec<(usize, u64)>,
    /// O que fazer a cada variável, pela ordem em que aparecem.
    choices: Vec<Choice>,
    declared: usize,
    /// As que estão agora em registos.
    held: Vec<(Place, At)>,
    /// Chamadas escritas até agora.
    calls_made: usize,
    /// Valores à espera.
    waiting: Reg,
    /// A última instrução, se deixou o resultado em x0 ou d0 e pode ir logo para outro lado.
    fresh: Option<(usize, At)>,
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
            constants: BTreeMap::new(),
            scopes: Vec::new(),
            locals: 0,
            most_locals: 0,
            loops: Vec::new(),
            failures: Vec::new(),
            numbers: Vec::new(),
            choices: Vec::new(),
            declared: 0,
            held: Vec::new(),
            calls_made: 0,
            waiting: 0,
            fresh: None,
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
        if !self.live {
            self.find_constants(program);
        }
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
#[derive(Clone)]
enum Simple {
    Number(i64, Type),
    Text(String),
    /// `true` se for preciso ver se já tem valor.
    Variable(Variable, bool),
}

impl Simple {
    fn kind(&self) -> Type {
        match self {
            Simple::Number(_, kind) => kind.clone(),
            Simple::Text(_) => Type::Text,
            Simple::Variable(variable, _) => variable.kind.clone(),
        }
    }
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

    /// `let LADO = 20`, se ninguém o mudar, não é preciso ir ler à memória.
    fn find_constants(&mut self, program: &Program) {
        let changed = registers::changed(program);
        for statement in &program.main {
            let StatementKind::Let(name, wanted, value) = &statement.kind else { continue };
            let found = constant(value, &|name| self.constants.get(name).cloned());
            if let (Some(found), None, false) = (found, wanted, changed.contains(&name.as_str())) {
                self.constants.insert(name.clone(), found);
            }
        }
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
        self.fresh = None;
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

    fn load_at(&mut self, at: At, place: Place) {
        let whole = |base, index| match at {
            X(register) => ldr(register, base, index),
            D(register) => ldr_float(register, base, index),
        };
        match place {
            Place::Local(number) if number < 32 => {
                let offset = 8 * (number as u32 + 1);
                self.emit(match at {
                    X(register) => ldr_below(register, FRAME, offset),
                    D(register) => ldr_float_below(register, FRAME, offset),
                });
            }
            Place::Local(number) => {
                self.number(TEMP, 8 * (number as i64 + 1));
                self.emit(sub(TEMP, FRAME, TEMP));
                self.emit(whole(TEMP, 0));
            }
            Place::Parameter(number) => self.emit(whole(FRAME, 2 + 2 * number as u32)),
            Place::Table(slot, _) if slot < 4096 => self.emit(whole(TABLE, slot as u32)),
            Place::Table(slot, _) => {
                self.number(TEMP, slot as i64);
                self.emit(match at {
                    X(register) => ldr_at(register, TABLE, TEMP),
                    D(register) => ldr_float_at(register, TABLE, TEMP),
                });
            }
        }
    }

    fn store(&mut self, at: At, place: Place) {
        let whole = |base, index| match at {
            X(register) => str(register, base, index),
            D(register) => str_float(register, base, index),
        };
        match place {
            Place::Local(number) if number < 32 => {
                let offset = 8 * (number as u32 + 1);
                self.emit(match at {
                    X(register) => str_below(register, FRAME, offset),
                    D(register) => str_float_below(register, FRAME, offset),
                });
            }
            Place::Local(number) => {
                self.number(TEMP, 8 * (number as i64 + 1));
                self.emit(sub(TEMP, FRAME, TEMP));
                self.emit(whole(TEMP, 0));
            }
            Place::Parameter(number) => self.emit(whole(FRAME, 2 + 2 * number as u32)),
            Place::Table(slot, _) if slot < 4096 => self.emit(whole(TABLE, slot as u32)),
            Place::Table(slot, _) => {
                self.number(TEMP, slot as i64);
                self.emit(match at {
                    X(register) => str_at(register, TABLE, TEMP),
                    D(register) => str_float_at(register, TABLE, TEMP),
                });
            }
        }
    }

    /// Guarda um valor numa variável: no registo dela, se tiver um, e no lugar dela.
    fn keep_in(&mut self, at: At, variable: &Variable) {
        let at = match variable.held {
            Some(held) => {
                self.settle(at, held);
                held
            }
            None => at,
        };
        self.store(at, variable.place);
    }

    // ---- Registos ----

    /// Uma instrução que deixa o resultado em x0 ou d0.
    fn give(&mut self, instruction: u32, at: At) -> At {
        self.emit(instruction);
        self.fresh = Some((self.code.len() - 1, at));
        at
    }

    /// Passa um valor de um registo para outro.
    fn settle(&mut self, from: At, to: At) {
        if from == to {
            return;
        }
        let last = self.code.len().wrapping_sub(1);
        match (from, to) {
            // Quem fez a conta pode deixá-la logo no sítio certo.
            (X(_), X(register)) | (D(_), D(register)) if self.fresh == Some((last, from)) => {
                self.code[last] = self.code[last] & !31 | register;
                self.fresh = None;
            }
            (X(from), X(to)) => self.emit(mov(to, from)),
            (D(from), D(to)) => self.emit(fmov(to, from)),
            (X(from), D(to)) => self.emit(to_float_register(to, from)),
            (D(from), X(to)) => self.emit(from_float_register(to, from)),
        }
    }

    /// O registo inteiro onde está um valor; `spare` serve se ele não estiver num.
    fn whole(&mut self, at: At, spare: Reg) -> Reg {
        match at {
            X(register) => register,
            D(_) => {
                self.settle(at, X(spare));
                spare
            }
        }
    }

    /// O registo com vírgula onde está um número; um inteiro passa a ter vírgula.
    fn float(&mut self, at: At, kind: &Type, spare: Reg) -> Reg {
        match at {
            D(register) => register,
            X(register) if *kind == Type::Int => {
                self.emit(int_to_float(spare, register));
                spare
            }
            X(_) => {
                self.settle(at, D(spare));
                spare
            }
        }
    }

    /// Põe dois valores em x0 e x1, para uma função da linguagem.
    fn pair(&mut self, first: At, second: At) {
        let second = if second == X(0) {
            self.emit(mov(2, 0));
            X(2)
        } else {
            second
        };
        self.settle(first, X(0));
        self.settle(second, X(1));
    }

    /// Deixa um valor à espera enquanto se faz outra conta. Tem de se tirar com `take`, o
    /// último a entrar primeiro.
    fn wait(&mut self, at: At) -> Waiting {
        if at.is_held() {
            return Waiting { at, saved: None };
        }
        // Só depois da outra conta se sabe se chega um registo.
        let hole = self.hole(0);
        self.waiting += 1;
        Waiting { at, saved: Some((hole, self.calls_made, self.waiting - 1)) }
    }

    /// Diz onde está agora; `spare` serve se for preciso ir buscá-lo à pilha.
    fn take(&mut self, waiting: Waiting, spare: Reg) -> At {
        let Some((hole, calls, before)) = waiting.saved else { return waiting.at };
        self.waiting = before;
        let quiet = self.calls_made == calls && WAITING.start + before < WAITING.end;
        let (code, at) = match (waiting.at, quiet) {
            (X(from), true) => (mov(WAITING.start + before, from), X(WAITING.start + before)),
            (D(from), true) => (fmov(FIRST_WAITING_FLOAT + before, from), D(FIRST_WAITING_FLOAT + before)),
            (X(from), false) => (push(from), X(spare)),
            (D(from), false) => (push_float(from), D(spare)),
        };
        self.code[hole] = code;
        if !quiet {
            self.emit(if let X(_) = at { pop(spare) } else { pop_float(spare) });
        }
        at
    }

    /// Dá um registo a uma variável nova, se valer a pena e houver algum livre.
    fn hold(&mut self, kind: &Type, place: Place) -> (Option<At>, Choice) {
        let choice = self.choices.get(self.declared).copied().unwrap_or_default();
        self.declared += 1;
        let is_free = |at: &At| !self.held.iter().any(|(_, other)| other == at);
        let at = match kind {
            _ if !choice.register => None,
            Type::Float => HELD_FLOATS.map(D).find(is_free),
            _ => HELD.map(X).find(is_free),
        };
        self.held.extend(at.map(|at| (place, at)));
        (at, choice)
    }

    /// Tira da pilha estes valores todos.
    fn release(&mut self, count: usize) {
        if count > 0 {
            self.emit(add_number(SP, SP, 16 * count as u32));
        }
    }

    /// Salta para o fim da função, onde se diz o que correu mal.
    fn fail_if(&mut self, instruction: u32, reason: u32, line: u32) {
        self.fail_with(instruction, reason, line, 2);
    }

    /// O mesmo, com o número que interessa em `register`.
    fn fail_with(&mut self, instruction: u32, reason: u32, line: u32, register: Reg) {
        let at = self.hole(instruction);
        self.failures.push((at, reason, line, register));
    }

    fn call_number(&mut self, number: usize, line: u32) {
        // Se correr mal, é preciso saber dizer onde.
        self.number(TEMP, line.into());
        self.emit(str(TEMP, TABLE, builtins::LINE as u32));
        self.calls_made += 1;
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
        (self.locals, self.most_locals, self.declared) = (0, 0, 0);
        let names: Vec<&str> = parameters.iter().map(|(name, _)| name.as_str()).collect();
        self.choices = registers::choose(&names, body, self.in_main, &|name| self.is_function(name));
        self.held.clear();
        let count = parameters.len();
        let mut variables = Vec::new();
        for (index, (name, kind)) in parameters.into_iter().enumerate() {
            let place = Place::Parameter(count - 1 - index);
            let held = self.hold(&kind, place).0;
            variables.push(Variable { name, kind, place, held });
        }
        let known = self.notes.variables.len();
        self.scopes = alloc::vec![variables];
        for Variable { name, kind, place, .. } in self.scopes[0].clone() {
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
        self.fetch();
        let ends = self.block(body)?;
        LEAVE.into_iter().for_each(|instruction| self.emit(instruction));
        // A pilha anda sempre de 16 em 16.
        self.code[size] = movz(TEMP, (self.most_locals * 8).next_multiple_of(16) as u32, 0);
        self.forget(known);
        for (at, reason, line, register) in core::mem::take(&mut self.failures) {
            self.notes.detours.push((self.code.len() as u32, at as u32));
            self.land(&[at], line)?;
            if register != 2 {
                self.emit(mov(2, register));
            }
            self.number(0, reason.into());
            self.number(1, line.into());
            self.call("@fail", line);
        }
        if !self.numbers.is_empty() && self.code.len() % 2 == 1 {
            self.emit(0);
        }
        let mut known: Vec<(u64, usize)> = Vec::new();
        for (at, number) in core::mem::take(&mut self.numbers) {
            let place = known.iter().find(|(other, _)| *other == number).map_or(self.code.len(), |(_, place)| *place);
            if place == self.code.len() {
                known.push((number, place));
                self.emit(number as u32);
                self.emit((number >> 32) as u32);
            }
            self.aim(at, place, line)?;
        }
        Ok(ends)
    }

    fn is_function(&self, name: &str) -> bool {
        self.functions.iter().any(|function| function.name == name)
    }

    /// Vai buscar à pilha as variáveis que andam em registos.
    fn fetch(&mut self) {
        for (place, at) in self.held.clone() {
            self.load_at(at, place);
        }
    }

    /// As variáveis que apareceram depois destas deixam os registos.
    fn let_go(&mut self, (locals, held): (usize, usize)) {
        self.locals = locals;
        self.held.truncate(held);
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

    /// Uma variável sem nome, para o compilador.
    fn hidden(&mut self, kind: Type, line: u32) -> Result<(Variable, Choice)> {
        let place = self.new_local(line)?;
        let (held, choice) = self.hold(&kind, place);
        Ok((Variable { name: String::new(), kind, place, held }, choice))
    }

    /// Uma variável nova. As de fora de tudo são de todas as funções.
    fn declare_variable(&mut self, name: &str, kind: Type, line: u32) -> Result<Variable> {
        let name = name.to_string();
        if self.in_main && self.scopes.len() == 1 {
            if let Some(old) = self.globals.iter().position(|variable| variable.name == name) {
                if !self.live {
                    return mistake(line, alloc::format!("{name} já existe; para mudar o valor, tira o let"));
                }
                let old = self.globals.remove(old);
                // As funções que usam a antiga passam a ver esta, se for do mesmo tipo.
                if old.kind == kind {
                    self.globals.push(old.clone());
                    return Ok(old);
                }
            }
            let place = Place::Table(self.new_slot(), false);
            self.know(name.clone(), &kind, place);
            let variable = Variable { name, kind, place, held: None };
            self.globals.push(variable.clone());
            return Ok(variable);
        }
        let place = self.new_local(line)?;
        self.know(name.clone(), &kind, place);
        let held = self.hold(&kind, place).0;
        let variable = Variable { name, kind, place, held };
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(variable.clone());
        }
        Ok(variable)
    }

    fn find_variable(&self, name: &str) -> Option<Variable> {
        let local = self.scopes.iter().rev().find_map(|scope| scope.iter().rev().find(|variable| variable.name == name));
        if let Some(variable) = local {
            return Some(variable.clone());
        }
        let variable = self.globals.iter().find(|variable| variable.name == name)?;
        let Place::Table(slot, _) = variable.place else { return None };
        // Uma função pode correr antes de a variável ter valor, e uma linha pode parar
        // antes de lho dar. Num número lê-se
        // zero; num objeto é preciso ver se já lá está.
        let place = Place::Table(slot, (self.live || !self.in_main) && variable.kind.is_object());
        Some(Variable { place, ..variable.clone() })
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
        let (before, known) = ((self.locals, self.held.len()), self.notes.variables.len());
        self.scopes.push(Vec::new());
        let ends = self.block(block);
        self.scopes.pop();
        self.forget(known);
        self.let_go(before);
        ends
    }

    /// Diz se depois disto nunca se segue em frente.
    fn statement(&mut self, statement: &Statement) -> Result<bool> {
        let line = statement.line;
        match &statement.kind {
            StatementKind::Let(name, wanted, value) => {
                let wanted = wanted.as_ref().map(|kind| self.resolve(kind, line)).transpose()?;
                let (found, mut at) = self.value(value, wanted.as_ref())?;
                let kind = match wanted {
                    Some(wanted) => {
                        at = self.convert_at(&found, &wanted, at, line)?;
                        wanted
                    }
                    None if found == Type::Nothing => return mistake(line, "isto não dá nenhum valor para guardar"),
                    None => found,
                };
                let variable = self.declare_variable(name, kind, line)?;
                self.keep_in(at, &variable);
            }
            StatementKind::Assign(target, operator, value) => self.assign(target, *operator, value, line)?,
            StatementKind::If(cases, otherwise) => {
                let mut ends = !otherwise.is_empty();
                let mut done = Vec::new();
                for (condition, block) in cases {
                    let next = self.jump(condition, false)?;
                    let block_ends = self.inner_block(block)?;
                    ends &= block_ends;
                    if !block_ends {
                        done.push(self.hole(b(0)));
                    }
                    self.land(&next, line)?;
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
                let end = self.jump(condition, false)?;
                let state = self.repeat(block)?;
                self.mark(line);
                state.continues.iter().try_for_each(|at| self.aim(*at, start, line))?;
                self.back_to(start);
                self.land(&end, line)?;
                self.land(&state.breaks, line)?;
            }
            StatementKind::Count(name, first, last, inclusive, block) => {
                let before = (self.locals, self.held.len());
                let (counter, choice) = self.hidden(Type::Int, line)?;
                let (limit, _) = self.hidden(Type::Int, line)?;
                for (value, variable) in [(first, &counter), (last, &limit)] {
                    let (kind, at) = self.value(value, None)?;
                    if kind != Type::Int {
                        return mistake(line, alloc::format!("for conta com inteiros e isto é {}", self.show(&kind)));
                    }
                    self.keep_in(at, variable);
                }
                let next = |compiler: &mut Self| {
                    let (counter, limit) = (compiler.reach(&counter, 0), compiler.reach(&limit, 1));
                    let (counter, limit) = (compiler.whole(counter, 0), compiler.whole(limit, 1));
                    compiler.emit(cmp(counter, limit));
                    compiler.hole(b_if(if *inclusive { GT } else { GE }, 0))
                };
                let value = |compiler: &mut Self, _| compiler.reach(&counter, 0);
                self.count(&[(name, Type::Int)], (&counter, choice), block, line, next, value)?;
                self.let_go(before);
            }
            StatementKind::Each(name, second, list, block) => {
                let before = (self.locals, self.held.len());
                // São listas de seja o que for: basta que não sejam números com vírgula.
                let (items, _) = self.hidden(Type::Text, line)?;
                let (counter, choice) = self.hidden(Type::Int, line)?;
                let (others, _) = self.hidden(Type::Text, line)?;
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
                            self.keep_in(X(0), &others);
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
                self.keep_in(X(0), &items);
                self.number(0, 0);
                self.keep_in(X(0), &counter);
                let next = |compiler: &mut Self| {
                    compiler.past_end(&items, &counter)
                };
                let single = second.is_none();
                let kinds: Vec<Type> = names.iter().map(|(_, kind)| kind.clone()).collect();
                let value = |compiler: &mut Self, index: usize| {
                    if !is_map && !single && index == 0 {
                        return compiler.reach(&counter, 2);
                    }
                    compiler.item_of(if is_map && index == 1 { &others } else { &items }, &counter, &kinds[index])
                };
                self.count(&names, (&counter, choice), block, line, next, value)?;
                self.let_go(before);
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
            StatementKind::Block(block) => return self.inner_block(block),
            StatementKind::Kept(statement) => {
                // Só para saber de que tipo é: passa-se por cima.
                let skip = self.hole(b(0));
                self.statement(statement)?;
                self.land(&[skip], line)?;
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

    /// Um ciclo com contador. `next` salta para o fim quando não há mais, e `value` diz
    /// onde está o que fica nesta volta em cada um dos nomes.
    fn count(
        &mut self, names: &[(&str, Type)], (counter, choice): (&Variable, Choice), block: &Block, line: u32,
        next: impl FnOnce(&mut Self) -> usize, value: impl Fn(&mut Self, usize) -> At,
    ) -> Result<()> {
        let start = self.code.len();
        self.maybe_collect(line)?;
        let end = next(self);
        let known = self.notes.variables.len();
        self.scopes.push(Vec::new());
        for (index, (name, kind)) in names.iter().enumerate() {
            let at = value(self, index);
            let variable = self.declare_variable(name, kind.clone(), line)?;
            self.keep_in(at, &variable);
        }
        let state = self.repeat(block)?;
        self.scopes.pop();
        self.forget(known);
        self.mark(line);
        self.land(&state.continues, line)?;
        self.advance(counter, choice);
        self.back_to(start);
        self.land(&[end], line)?;
        self.land(&state.breaks, line)
    }

    /// Soma um a uma variável.
    fn step(&mut self, variable: &Variable) {
        let at = self.reach(variable, 0);
        let register = self.whole(at, 0);
        let at = self.give(add_number(0, register, 1), X(0));
        self.keep_in(at, variable);
    }

    /// Passa o contador de um ciclo à volta seguinte.
    fn advance(&mut self, counter: &Variable, choice: Choice) {
        match counter.held {
            // Num registo em que ninguém mexe não é preciso guardá-lo também na pilha.
            Some(X(register)) if choice.undisturbed => self.emit(add_number(register, register, 1)),
            _ => self.step(counter),
        }
    }

    /// Salta se o contador já passou do fim da lista.
    fn past_end(&mut self, items: &Variable, counter: &Variable) -> usize {
        let (items, counter) = (self.reach(items, 1), self.reach(counter, 2));
        let (items, counter) = (self.whole(items, 1), self.whole(counter, 2));
        self.emit(ldr(3, items, 1));
        self.emit(cmp(counter, 3));
        self.hole(b_if(HS, 0))
    }

    /// O que está na lista no lugar do contador.
    fn item_of(&mut self, items: &Variable, counter: &Variable, kind: &Type) -> At {
        let (items, counter) = (self.reach(items, 1), self.reach(counter, 2));
        let (items, counter) = (self.whole(items, 1), self.whole(counter, 2));
        self.emit(ldr(1, items, 0));
        self.item(counter, kind)
    }

    fn assign(&mut self, target: &Expr, operator: Option<Operator>, value: &Expr, line: u32) -> Result<()> {
        match &target.kind {
            ExprKind::Name(name) => {
                let Some(variable) = self.find_variable(name) else {
                    return mistake(line, alloc::format!("{name} ainda não existe; escreve let {name} = ..."));
                };
                let (found, at) = match operator {
                    None => self.value(value, Some(&variable.kind))?,
                    Some(operator) => {
                        let outcome = self.binary(operator, target, value, line)?;
                        self.settled(outcome)
                    }
                };
                let at = self.convert_at(&found, &variable.kind, at, line)?;
                self.keep_in(at, &variable);
            }
            ExprKind::Index(list, index) => {
                // O que não muda entretanto pode ler-se só no fim, quando faz falta.
                let steady = !self.calls_functions(value);
                let late_index = self.simple(index).filter(|index| steady && index.kind() == Type::Int);
                let late_list = self.simple(list).filter(|_| steady && !self.calls_functions(index));
                let (found, list_at) = match &late_list {
                    Some(list) => (list.kind(), None),
                    None => self.value(list, None).map(|(kind, at)| (kind, Some(at)))?,
                };
                let kind = match found {
                    Type::List(kind) => *kind,
                    map @ Type::Map(..) => {
                        match (list_at, late_list) {
                            (Some(at), _) => self.settle(at, X(0)),
                            (None, Some(list)) => {
                                let (_, at) = self.load_simple(list, 0, line);
                                self.settle(at, X(0));
                            }
                            _ => {}
                        }
                        return self.assign_key(&map, index, operator, value, line);
                    }
                    Type::Text => return mistake(line, "não se muda uma letra de um texto; faz um texto novo"),
                    other => return mistake(line, alloc::format!("isto não é uma lista, é {}", self.show(&other))),
                };
                let mut list_waits = list_at.map(|at| self.wait(at));
                let mut index_waits = None;
                if late_index.is_none() {
                    let at = self.index(index)?;
                    index_waits = Some(self.wait(at));
                }
                let mut now = None;
                if operator.is_some() {
                    let index = self.arrive(index_waits, late_index.as_ref(), 2, line);
                    let list = self.arrive(list_waits, late_list.as_ref(), 1, line);
                    // Continuam a ser precisos depois.
                    list_waits = late_list.is_none().then(|| self.wait(X(list)));
                    index_waits = late_index.is_none().then(|| self.wait(X(index)));
                    self.bounds(list, index, line);
                    now = Some(self.item(index, &kind));
                }
                let at = self.change(operator, &kind, now, value, line)?;
                let index = self.arrive(index_waits, late_index.as_ref(), 2, line);
                let list = self.arrive(list_waits, late_list.as_ref(), 1, line);
                self.bounds(list, index, line);
                self.emit(match at {
                    X(register) => str_at(register, 1, index),
                    D(register) => str_float_at(register, 1, index),
                });
            }
            ExprKind::Field(object, name) => {
                let late = self.simple(object).filter(|_| !self.calls_functions(value));
                let (found, at) = match &late {
                    Some(object) => (object.kind(), None),
                    None => self.value(object, None).map(|(kind, at)| (kind, Some(at)))?,
                };
                let (kind, field) = self.field(&found, name, target.line)?;
                let waits = at.map(|at| self.wait(at));
                let mut now = None;
                if operator.is_some() {
                    let object = match (at, &late) {
                        (Some(at), _) => self.whole(at, 1),
                        (None, _) => self.arrive(None, late.as_ref(), 1, line),
                    };
                    self.emit(ldr(1, object, 0));
                    now = Some(self.read_field(&kind, field));
                }
                let at = self.change(operator, &kind, now, value, line)?;
                let object = self.arrive(waits, late.as_ref(), 1, line);
                self.emit(ldr(1, object, 0));
                self.emit(match at {
                    X(register) => str(register, 1, field),
                    D(register) => str_float(register, 1, field),
                });
            }
            _ => return mistake(line, "só se muda uma variável, um campo ou um lugar de uma lista"),
        }
        Ok(())
    }

    /// O registo com um valor que estava à espera, ou que se deixou para ler só agora.
    fn arrive(&mut self, waiting: Option<Waiting>, late: Option<&Simple>, spare: Reg, line: u32) -> Reg {
        let at = match (waiting, late) {
            (Some(waiting), _) => self.take(waiting, spare),
            (None, Some(late)) => self.load_simple(late.clone(), spare, line).1,
            (None, None) => X(spare),
        };
        self.whole(at, spare)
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
        let at = self.change(operator, kind, operator.map(|_| X(0)), value, line)?;
        self.settle(at, X(2));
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

    /// O valor novo de um sítio. `now` é onde está o que lá está, se for preciso.
    fn change(&mut self, operator: Option<Operator>, kind: &Type, now: Option<At>, value: &Expr, line: u32) -> Result<At> {
        let (found, at) = match (operator, now) {
            (Some(operator), Some(now)) => {
                let outcome = self.combine(operator, kind, now, value, line)?;
                self.settled(outcome)
            }
            _ => self.value(value, Some(kind))?,
        };
        self.convert_at(&found, kind, at, line)
    }

    // ---- Contas ----

    /// Passa um valor de um tipo para outro. Só de int para float; o resto tem de ser igual.
    fn convert_at(&mut self, found: &Type, wanted: &Type, at: At, line: u32) -> Result<At> {
        if found == wanted {
            return Ok(at);
        }
        if (found, wanted) == (&Type::Int, &Type::Float) {
            let register = self.whole(at, 0);
            return Ok(self.give(int_to_float(0, register), D(0)));
        }
        let advice = match (found, wanted) {
            (Type::Float, Type::Int) => "; usa int(...) ou round(...)",
            (_, Type::Text) => "; usa text(...)",
            _ => "",
        };
        mistake(line, alloc::format!("aqui é preciso {} e isto é {}{advice}", self.show(wanted), self.show(found)))
    }

    /// O mesmo com o que está em x0, que lá fica.
    fn convert(&mut self, found: &Type, wanted: &Type, line: u32) -> Result<()> {
        let at = self.convert_at(found, wanted, X(0), line)?;
        self.settle(at, X(0));
        Ok(())
    }


    /// Salta se a condição for `when`. Devolve os saltos, por acertar.
    fn jump(&mut self, value: &Expr, when: bool) -> Result<Vec<usize>> {
        Ok(match &value.kind {
            ExprKind::Not(inside) => self.jump(inside, !when)?,
            ExprKind::Binary(operator @ (Operator::And | Operator::Or), left, right) => {
                // Num `and` basta um falso para se saber o resultado; num `or`, um verdadeiro.
                let enough = *operator == Operator::Or;
                let decided = self.jump(left, enough)?;
                let mut jumps = self.jump(right, when)?;
                if when == enough {
                    jumps.extend(decided);
                } else {
                    self.land(&decided, value.line)?;
                }
                jumps
            }
            _ => match self.outcome(value, None)? {
                Outcome::Flags(condition) => Vec::from([self.hole(b_if(if when { condition } else { condition ^ 1 }, 0))]),
                Outcome::Value(Type::Bool, at) => {
                    let register = self.whole(at, 0);
                    Vec::from([self.hole(if when { cbnz(register, 0) } else { cbz(register, 0) })])
                }
                Outcome::Value(found, _) => return self.not_bool(&found, value.line),
            },
        })
    }

    fn not_bool<T>(&self, found: &Type, line: u32) -> Result<T> {
        mistake(line, alloc::format!("aqui é preciso verdadeiro ou falso e isto é {}", self.show(found)))
    }

    /// Um valor verdadeiro ou falso.
    fn condition(&mut self, value: &Expr) -> Result<At> {
        match self.value(value, None)? {
            (Type::Bool, at) => Ok(at),
            (found, _) => self.not_bool(&found, value.line),
        }
    }

    /// Um número para escolher um lugar.
    fn index(&mut self, value: &Expr) -> Result<At> {
        match self.value(value, None)? {
            (Type::Int, at) => Ok(at),
            (found, _) => mistake(value.line, alloc::format!("o lugar numa lista é um int e isto é {}", self.show(&found))),
        }
    }

    /// Confirma que o lugar existe na lista e deixa em x1 os dados dela.
    fn bounds(&mut self, list: Reg, index: Reg, line: u32) {
        self.emit(ldr(3, list, 1));
        self.emit(cmp(index, 3));
        self.fail_with(b_if(HS, 0), builtins::FAIL_INDEX, line, index);
        self.emit(ldr(1, list, 0));
    }

    /// Lê um lugar dos dados que estão em x1.
    fn item(&mut self, index: Reg, kind: &Type) -> At {
        match kind {
            Type::Float => self.give(ldr_float_at(0, 1, index), D(0)),
            _ => self.give(ldr_at(0, 1, index), X(0)),
        }
    }

    /// O mesmo com um campo de uma estrutura.
    fn read_field(&mut self, kind: &Type, field: u32) -> At {
        match kind {
            Type::Float => self.give(ldr_float(0, 1, field), D(0)),
            _ => self.give(ldr(0, 1, field), X(0)),
        }
    }

    /// O tipo do campo `name` de um valor deste tipo, e onde está.
    fn field(&self, found: &Type, name: &str, line: u32) -> Result<(Type, u32)> {
        let Type::Structure(number) = found else {
            return mistake(line, alloc::format!("um {} não tem campos", self.show(found)));
        };
        let fields = &self.structures[*number].fields;
        let Some(index) = fields.iter().position(|(field, _)| field == name) else {
            let names: Vec<_> = fields.iter().map(|(field, _)| field.as_str()).collect();
            return mistake(line, alloc::format!("{} não tem {name}; tem {}", self.structures[*number].name, names.join(", ")));
        };
        Ok((fields[index].1.clone(), index as u32))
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
        // Fora das funções, um nome só existe a partir do `let` dele.
        let is_other = |name: &str| {
            self.scopes.iter().flatten().any(|variable| variable.name == name) || self.in_main && !self.globals.iter().any(|variable| variable.name == name)
        };
        if let Some((number, kind)) = constant(value, &|name| self.constants.get(name).filter(|_| !is_other(name)).cloned()) {
            return Some(Simple::Number(number, kind));
        }
        Some(match &value.kind {
            ExprKind::Text(text) => Simple::Text(text.clone()),
            ExprKind::Name(name) => match self.find_variable(name) {
                Some(variable) => {
                    let unsure = matches!(variable.place, Place::Table(_, true));
                    Simple::Variable(variable, unsure)
                }
                None if name == "pi" => Simple::Number(core::f64::consts::PI.to_bits() as i64, Type::Float),
                None => Simple::Number(COLORS.iter().find(|(color, _)| color == name)?.1, Type::Int),
            },
            _ => return None,
        })
    }

    /// Diz onde está um valor destes; `spare` é o registo a usar se for preciso ir buscá-lo.
    fn load_simple(&mut self, value: Simple, spare: Reg, line: u32) -> (Type, At) {
        let kind = value.kind();
        let at = match value {
            Simple::Number(value, Type::Float) => {
                let at = self.hole(ldr_float_near(spare, 0));
                self.numbers.push((at, value as u64));
                D(spare)
            }
            Simple::Number(value, _) => {
                let start = self.code.len();
                self.number(spare, value);
                if spare == 0 && self.code.len() == start + 1 {
                    self.fresh = Some((start, X(0)));
                }
                X(spare)
            }
            Simple::Text(text) => {
                let slot = self.text_slot(&text);
                self.table_load(spare, slot);
                X(spare)
            }
            Simple::Variable(variable, unsure) => {
                let at = self.reach(&variable, spare);
                if let (true, X(register)) = (unsure, at) {
                    self.fail_if(cbz(register, 0), builtins::FAIL_UNSET, line);
                }
                at
            }
        };
        (kind, at)
    }

    /// Onde está uma variável; `spare` é o registo a usar se ela não tiver um.
    fn reach(&mut self, variable: &Variable, spare: Reg) -> At {
        if let Some(at) = variable.held {
            return at;
        }
        let at = if variable.kind == Type::Float { D(spare) } else { X(spare) };
        self.load_at(at, variable.place);
        if spare == 0 {
            self.fresh = Some((self.code.len() - 1, at));
        }
        at
    }

    fn calls_functions(&self, value: &Expr) -> bool {
        registers::calls_functions(value, &|name| self.is_function(name))
    }

    /// Faz a conta e deixa o resultado em x0. `hint` é o tipo de que se está à
    /// espera; só ajuda onde o valor não diz tudo, como numa lista vazia.
    fn expression(&mut self, value: &Expr, hint: Option<&Type>) -> Result<Type> {
        let (kind, at) = self.value(value, hint)?;
        self.settle(at, X(0));
        Ok(kind)
    }

    /// Faz a conta e diz onde ficou: em x0, em d0, ou no registo de uma variável.
    fn value(&mut self, value: &Expr, hint: Option<&Type>) -> Result<(Type, At)> {
        let outcome = self.outcome(value, hint)?;
        Ok(self.settled(outcome))
    }

    /// Passa as marcas de uma comparação a um valor.
    fn settled(&mut self, outcome: Outcome) -> (Type, At) {
        match outcome {
            Outcome::Value(kind, at) => (kind, at),
            Outcome::Flags(condition) => (Type::Bool, self.give(cset(0, condition), X(0))),
        }
    }

    fn outcome(&mut self, value: &Expr, hint: Option<&Type>) -> Result<Outcome> {
        let line = value.line;
        if let Some(simple) = self.simple(value) {
            let (kind, at) = self.load_simple(simple, 0, line);
            return Ok(Outcome::Value(kind, at));
        }
        let kind = match &value.kind {
            ExprKind::Name(name) if self.is_function(name) || BUILTINS.iter().any(|builtin| builtin.name == name) => {
                return mistake(line, alloc::format!("{name} é uma função; faltam os parênteses"));
            }
            ExprKind::Name(name) => return mistake(line, alloc::format!("não conheço {name}")),
            ExprKind::Arrow(..) => return mistake(line, "uma seta só se dá a map, filter, sort, any, all, count ou find, a seguir à lista"),
            ExprKind::Join(parts) => self.join(parts, "", line)?,
            ExprKind::List(items) => self.list(items, hint, line)?,
            ExprKind::Map(pairs) => self.map(pairs, hint, line)?,
            ExprKind::Make(name, fields) => self.make(name, fields, line)?,
            ExprKind::Negate(inside) => {
                let (kind, at) = self.value(inside, hint)?;
                let at = match kind {
                    Type::Int => {
                        let register = self.whole(at, 0);
                        self.give(sub(0, ZERO, register), X(0))
                    }
                    Type::Float => {
                        let register = self.float(at, &kind, 0);
                        self.give(fneg(0, register), D(0))
                    }
                    _ => return mistake(line, alloc::format!("o sinal - é para números e isto é {}", self.show(&kind))),
                };
                return Ok(Outcome::Value(kind, at));
            }
            ExprKind::Not(inside) => {
                return Ok(match self.outcome(inside, None)? {
                    Outcome::Flags(condition) => Outcome::Flags(condition ^ 1),
                    Outcome::Value(Type::Bool, at) => {
                        self.settle(at, X(0));
                        self.emit(flip(0));
                        Outcome::Value(Type::Bool, X(0))
                    }
                    Outcome::Value(found, _) => return self.not_bool(&found, inside.line),
                });
            }
            ExprKind::Binary(operator @ (Operator::And | Operator::Or), left, right) => {
                let at = self.condition(left)?;
                self.settle(at, X(0));
                let skip = self.hole(if *operator == Operator::And { cbz(0, 0) } else { cbnz(0, 0) });
                let at = self.condition(right)?;
                self.settle(at, X(0));
                self.land(&[skip], line)?;
                Type::Bool
            }
            ExprKind::Binary(operator, left, right) => return self.binary(*operator, left, right, line),
            ExprKind::Call(name, arguments) => {
                if let Some((kind, at)) = self.short(name, arguments, line)? {
                    return Ok(Outcome::Value(kind, at));
                }
                match parser::arrow(name, arguments).filter(|_| !self.is_function(name)) {
                    Some((names, body)) => self.call_arrow(name, &arguments[0], &names, &body, hint, line)?,
                    None => self.call_named(name, arguments, line)?,
                }
            }
            ExprKind::Index(list, index) => {
                // A lista só se lê depois do lugar, se entretanto ninguém a puder trocar.
                let late = self.simple(list).filter(|_| !self.calls_functions(index));
                let (kind, at) = match &late {
                    Some(list) => (list.kind(), None),
                    None => self.value(list, None).map(|(kind, at)| (kind, Some(at)))?,
                };
                if let Type::Map(_, value) = &kind {
                    let at = match (at, late) {
                        (None, Some(list)) => self.load_simple(list, 0, line).1,
                        (at, _) => at.unwrap_or(X(0)),
                    };
                    self.settle(at, X(0));
                    self.emit(push(0));
                    self.key(&kind, index)?;
                    self.emit(mov(1, 0));
                    self.emit(pop(0));
                    let number = self.type_number(&kind);
                    self.number(2, number as i64);
                    self.call("@look", line);
                    return Ok(Outcome::Value((**value).clone(), X(0)));
                }
                let waits = at.map(|at| self.wait(at));
                let index = self.index(index)?;
                let list = self.arrive(waits, late.as_ref(), 1, line);
                match kind {
                    Type::List(inside) => {
                        let index = self.whole(index, 2);
                        self.bounds(list, index, line);
                        let at = self.item(index, &inside);
                        return Ok(Outcome::Value(*inside, at));
                    }
                    Type::Text => {
                        self.pair(X(list), index);
                        self.call("@letter", line);
                        Type::Text
                    }
                    other => return mistake(line, alloc::format!("isto não é uma lista, é {}", self.show(&other))),
                }
            }
            ExprKind::Field(object, name) => {
                let (found, at) = self.value(object, None)?;
                let (kind, field) = self.field(&found, name, line)?;
                let object = self.whole(at, 1);
                self.emit(ldr(1, object, 0));
                let at = self.read_field(&kind, field);
                return Ok(Outcome::Value(kind, at));
            }
            // Os outros são todos simples.
            _ => return mistake(line, "não percebo este valor"),
        };
        Ok(Outcome::Value(kind, X(0)))
    }

    /// As funções da linguagem que cabem em poucas instruções escrevem-se logo ali. `None`
    /// se não for uma delas; se afinal não servir para estes tipos, chama-se a normal.
    fn short(&mut self, name: &str, arguments: &[Expr], line: u32) -> Result<Option<(Type, At)>> {
        use Type::{Float, Int};
        if self.is_function(name) {
            return Ok(None);
        }
        match (name, arguments) {
            ("min" | "max", [first, second]) => {
                let (first, a) = self.value(first, None)?;
                let waits = self.wait(a);
                let (second, b) = self.value(second, None)?;
                let a = self.take(waits, 1);
                match (&first, &second) {
                    (Int, Int) => {
                        let (a, b) = (self.whole(a, 1), self.whole(b, 0));
                        self.emit(cmp(a, b));
                        Ok(Some((Int, self.give(csel(0, a, b, if name == "min" { LT } else { GT }), X(0)))))
                    }
                    (Int | Float, Int | Float) => {
                        let (a, b) = (self.float(a, &first, 3), self.float(b, &second, 2));
                        Ok(Some((Float, self.give(if name == "min" { fmin(0, a, b) } else { fmax(0, a, b) }, D(0)))))
                    }
                    _ => {
                        // Não há nenhuma que sirva: o erro diz o que recebe.
                        self.call_pushed(name, Vec::from([first, second]), line)?;
                        Ok(None)
                    }
                }
            }
            ("abs" | "sqrt" | "int" | "float" | "floor" | "round" | "len", [only]) => {
                let (kind, at) = self.value(only, None)?;
                let result = match (name, &kind) {
                    ("int", Int) | ("float", Float) => return Ok(Some((kind, at))),
                    ("float", Int) => Float,
                    ("abs", Int) => {
                        let register = self.whole(at, 0);
                        self.emit(cmp_number(register, 0));
                        return Ok(Some((Int, self.give(csneg(0, register, register, GE), X(0)))));
                    }
                    ("abs", Float) | ("sqrt", Int | Float) => {
                        let register = self.float(at, &kind, 0);
                        return Ok(Some((Float, self.give(if name == "abs" { fabs(0, register) } else { fsqrt(0, register) }, D(0)))));
                    }
                    ("floor" | "round", Int) => return Ok(Some((Int, at))),
                    ("int" | "floor" | "round", Float) => {
                        let register = self.float(at, &kind, 0);
                        self.emit(fcmp(register, register));
                        self.fail_if(b_if(VS, 0), builtins::FAIL_NOT_NUMBER, line);
                        let instruction = match name {
                            "int" => truncate(0, register),
                            "floor" => floor(0, register),
                            _ => round(0, register),
                        };
                        return Ok(Some((Int, self.give(instruction, X(0)))));
                    }
                    ("len", Type::List(_)) => {
                        let register = self.whole(at, 0);
                        return Ok(Some((Int, self.give(ldr(0, register, 1), X(0)))));
                    }
                    _ => {
                        self.settle(at, X(0));
                        self.emit(push(0));
                        return self.call_pushed(name, Vec::from([kind]), line).map(|kind| Some((kind, X(0))));
                    }
                };
                let register = self.whole(at, 0);
                Ok(Some((result, self.give(int_to_float(0, register), D(0)))))
            }
            ("rgb", [_, _, _]) => {
                let mut color = None;
                for part in arguments {
                    let waits = color.map(|at| self.wait(at));
                    let (kind, at) = self.value(part, None)?;
                    if kind != Int {
                        return mistake(line, alloc::format!("rgb recebe (int, int, int) e aqui tem um {}", self.show(&kind)));
                    }
                    // Cada parte fica entre 0 e 255.
                    let part = self.whole(at, 0);
                    self.emit(no_less_than_zero(0, part));
                    self.emit(movz(2, 255, 0));
                    self.emit(cmp(0, 2));
                    self.emit(csel(0, 0, 2, LT));
                    if let Some(waits) = waits {
                        let before = self.take(waits, 1);
                        let before = self.whole(before, 1);
                        self.emit(or_shifted(0, 0, before, 8));
                    }
                    color = Some(X(0));
                }
                Ok(color.map(|at| (Int, at)))
            }
            _ => Ok(None),
        }
    }

    fn binary(&mut self, operator: Operator, left: &Expr, right: &Expr, line: u32) -> Result<Outcome> {
        let (first, at) = self.value(left, None)?;
        self.combine(operator, &first, at, right, line)
    }

    /// Uma conta entre um valor já feito e outro por fazer.
    fn combine(&mut self, operator: Operator, first: &Type, at: At, right: &Expr, line: u32) -> Result<Outcome> {
        if let Some(simple) = self.simple(right) {
            if let (Type::Int, X(register), Simple::Number(number, Type::Int)) = (first, at, &simple) {
                if let Some(outcome) = self.with_number(operator, register, *number) {
                    return Ok(outcome);
                }
            }
            let (second, other) = self.load_simple(simple, 1, right.line);
            return self.operate(operator, first, at, &second, other, line);
        }
        let waits = self.wait(at);
        // `lista == []` só se percebe pelo outro lado.
        let (second, other) = self.value(right, Some(first))?;
        let at = self.take(waits, 1);
        self.operate(operator, first, at, &second, other, line)
    }

    /// Uma conta entre um inteiro e um número que já se sabe qual é. `None` se não houver
    /// uma maneira melhor do que a normal.
    fn with_number(&mut self, operator: Operator, left: Reg, number: i64) -> Option<Outcome> {
        use Operator::*;
        let small = u32::try_from(number.unsigned_abs()).ok().filter(|small| *small < 4096);
        let power = (number > 1 && number & (number - 1) == 0).then(|| number.trailing_zeros());
        let instruction = match (operator, small, power) {
            (Add | Subtract, Some(small), _) if (operator == Add) == (number >= 0) => add_number(0, left, small),
            (Add | Subtract, Some(small), _) => sub_number(0, left, small),
            (Multiply, _, Some(power)) => shift_left(0, left, power),
            (Divide | Remainder, _, Some(power)) => {
                // Um negativo arredonda para cima, para zero: junta-se-lhe o divisor menos um.
                self.emit(shift_right(1, left, 63));
                self.emit(add_high(1, left, 1, 64 - power));
                if operator == Divide {
                    shift_right(0, 1, power)
                } else {
                    self.emit(shift_right(1, 1, power));
                    sub_shifted(0, left, 1, power)
                }
            }
            (Divide | Remainder, ..) if number != 0 => {
                self.number(1, number);
                if operator == Divide {
                    sdiv(0, left, 1)
                } else {
                    self.emit(sdiv(2, left, 1));
                    msub(0, 2, 1, left)
                }
            }
            (Equal | Different | Less | LessOrEqual | Greater | GreaterOrEqual, Some(small), _) if number >= 0 => {
                self.emit(cmp_number(left, small));
                return Some(Outcome::Flags(condition(operator)));
            }
            _ => return None,
        };
        Some(Outcome::Value(Type::Int, self.give(instruction, X(0))))
    }

    /// Uma conta entre dois valores já feitos.
    fn operate(&mut self, operator: Operator, left: &Type, a: At, right: &Type, b: At, line: u32) -> Result<Outcome> {
        use Operator::*;
        let compares = matches!(operator, Equal | Different | Less | LessOrEqual | Greater | GreaterOrEqual);
        let equality = matches!(operator, Equal | Different);
        let whole = condition(operator);
        match (left, right) {
            (Type::Int, Type::Int) => {
                let (a, b) = (self.whole(a, 1), self.whole(b, 0));
                let instruction = match operator {
                    Add => add(0, a, b),
                    Subtract => sub(0, a, b),
                    Multiply => mul(0, a, b),
                    Divide | Remainder => {
                        self.fail_if(cbz(b, 0), builtins::FAIL_DIVISION, line);
                        if operator == Divide {
                            sdiv(0, a, b)
                        } else {
                            self.emit(sdiv(2, a, b));
                            msub(0, 2, b, a)
                        }
                    }
                    _ => {
                        self.emit(cmp(a, b));
                        return Ok(Outcome::Flags(whole));
                    }
                };
                Ok(Outcome::Value(Type::Int, self.give(instruction, X(0))))
            }
            (Type::Int | Type::Float, Type::Int | Type::Float) => {
                let (a, b) = (self.float(a, left, 3), self.float(b, right, 2));
                let instruction = match operator {
                    Add => fadd(0, a, b),
                    Subtract => fsub(0, a, b),
                    Multiply => fmul(0, a, b),
                    Divide => fdiv(0, a, b),
                    Remainder => {
                        self.emit(from_float_register(0, a));
                        self.emit(from_float_register(1, b));
                        self.call("@remainder", line);
                        return Ok(Outcome::Value(Type::Float, X(0)));
                    }
                    _ => {
                        self.emit(fcmp(a, b));
                        // Estas duas dão falso quando um dos lados não é um número.
                        return Ok(Outcome::Flags(match operator {
                            Less => MI,
                            LessOrEqual => LS,
                            _ => whole,
                        }));
                    }
                };
                Ok(Outcome::Value(Type::Float, self.give(instruction, D(0))))
            }
            (Type::Text, Type::Text) if operator == Add || compares => {
                self.pair(a, b);
                if operator == Add {
                    self.call("@concat", line);
                    return Ok(Outcome::Value(Type::Text, X(0)));
                }
                self.call("@compare", line);
                self.emit(cmp_number(0, 0));
                Ok(Outcome::Flags(whole))
            }
            (Type::Bool, Type::Bool) if equality => {
                let (a, b) = (self.whole(a, 1), self.whole(b, 0));
                self.emit(cmp(a, b));
                Ok(Outcome::Flags(whole))
            }
            (Type::List(_) | Type::Map(..) | Type::Structure(_), _) if equality && left == right => {
                self.pair(a, b);
                let number = self.type_number(left);
                self.number(2, number as i64);
                self.call("@equal", line);
                if operator == Different {
                    self.emit(flip(0));
                }
                Ok(Outcome::Value(Type::Bool, X(0)))
            }
            (Type::Text, _) | (_, Type::Text) if operator == Add => {
                mistake(line, "para juntar outra coisa a um texto usa chavetas: \"tens {pontos} pontos\"")
            }
            _ => mistake(line, alloc::format!("não se pode fazer esta conta entre {} e {}", self.show(left), self.show(right))),
        }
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
                None if parser::ARROW_CALLS.contains(&name) => alloc::format!("{name} recebe uma lista e o que fazer a cada coisa, como em {name}(notas, nota => nota > 9)"),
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
        self.call_pushed(name, kinds, line)
    }

    /// Chama a função da linguagem que serve a estes valores, que já estão na pilha.
    fn call_pushed(&mut self, name: &str, kinds: Vec<Type>, line: u32) -> Result<Type> {
        let candidates: Vec<(usize, &'static Builtin)> =
            BUILTINS.iter().enumerate().filter(|(_, builtin)| builtin.name == name && builtin.parameters.len() == kinds.len()).collect();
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
                self.emit(int_to_float(0, index as Reg));
                self.emit(from_float_register(index as Reg, 0));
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
        self.calls_made += 1;
        if self.live {
            self.table_load(CALL, slot);
            self.emit(blr(CALL));
        } else {
            let at = self.hole(0);
            self.calls.push((at, number));
        }
        self.release(arguments.len());
        // Ela usou os mesmos registos.
        self.fetch();
        Ok(result)
    }
}

/// A condição que dá verdade a uma comparação de inteiros.
fn condition(operator: Operator) -> u32 {
    match operator {
        Operator::Equal => EQ,
        Operator::Different => NE,
        Operator::Less => LT,
        Operator::LessOrEqual => LE,
        Operator::Greater => GT,
        _ => GE,
    }
}

/// O valor de uma conta que dá sempre o mesmo, e o tipo dele. `known` diz o de um nome.
fn constant(value: &Expr, known: &dyn Fn(&str) -> Option<(i64, Type)>) -> Option<(i64, Type)> {
    use Operator::*;
    let float = |value: f64| Some((value.to_bits() as i64, Type::Float));
    match &value.kind {
        ExprKind::Int(value) => Some((*value, Type::Int)),
        ExprKind::Float(value) => float(*value),
        ExprKind::Bool(value) => Some(((*value).into(), Type::Bool)),
        ExprKind::Name(name) => known(name),
        ExprKind::Negate(inside) => match constant(inside, known)? {
            (value, Type::Int) => Some((value.wrapping_neg(), Type::Int)),
            (value, Type::Float) => float(-f64::from_bits(value as u64)),
            _ => None,
        },
        ExprKind::Binary(operator @ (Add | Subtract | Multiply | Divide), left, right) => {
            // Primeiro a da direita: numa conta comprida é ela que diz logo que não.
            let (b, right) = constant(right, known)?;
            let (a, left) = constant(left, known)?;
            let real = |value: i64, kind: &Type| match kind {
                Type::Int => Some(value as f64),
                Type::Float => Some(f64::from_bits(value as u64)),
                _ => None,
            };
            if (&left, &right) == (&Type::Int, &Type::Int) {
                let result = match operator {
                    Add => a.wrapping_add(b),
                    Subtract => a.wrapping_sub(b),
                    Multiply => a.wrapping_mul(b),
                    // Por zero é um erro, mas só quando lá se chegar.
                    _ if b == 0 => return None,
                    _ => a.wrapping_div(b),
                };
                return Some((result, Type::Int));
            }
            let (a, b) = (real(a, &left)?, real(b, &right)?);
            float(match operator {
                Add => a + b,
                Subtract => a - b,
                Multiply => a * b,
                _ => a / b,
            })
        }
        _ => None,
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
