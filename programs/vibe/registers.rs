//! Escolhe as variáveis que vale a pena ter num registo: as que mais se leem, sobretudo
//! dentro de ciclos. Percorre a função pela mesma ordem do compilador, por isso basta
//! saber que a terceira variável a aparecer é uma delas.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use super::parser::{self, Block, Expr, ExprKind, Program, Statement, StatementKind};

/// Quantas variáveis podem estar ao mesmo tempo em registos.
const REGISTERS: usize = 9;
/// Um ciclo conta como se desse estas voltas.
const LAPS: i64 = 8;
const MAX_WEIGHT: i64 = 1 << 20;

#[derive(Clone, Copy, Default)]
pub struct Choice {
    pub register: bool,
    /// Não se chama nenhuma função do programa enquanto ela existe: ninguém lhe estraga o
    /// registo.
    pub undisturbed: bool,
}

/// Uma variável, e entre que momentos existe.
struct Life {
    name: String,
    /// Quantas leituras se poupam.
    score: i64,
    from: usize,
    to: usize,
}

struct Walk<'a> {
    is_function: &'a dyn Fn(&str) -> bool,
    lives: Vec<Life>,
    scopes: Vec<Vec<usize>>,
    /// O que custam, em cada momento, as chamadas a funções do programa.
    calls: Vec<i64>,
    weight: i64,
    in_main: bool,
}

/// Uma escolha por cada variável da função, pela ordem em que o compilador as cria.
/// `is_function` diz se um nome é de uma função do programa.
pub fn choose(parameters: &[&str], body: &Block, in_main: bool, is_function: &dyn Fn(&str) -> bool) -> Vec<Choice> {
    let mut walk = Walk { is_function, lives: Vec::new(), scopes: Vec::from([Vec::new()]), calls: Vec::from([0]), weight: 1, in_main };
    for name in parameters {
        // É preciso ir buscá-la à pilha pelo menos uma vez.
        let life = walk.declare(name);
        walk.lives[life].score = -2;
    }
    walk.block(body);
    walk.close();
    // Quanto custam todas as chamadas até cada momento.
    let mut before = Vec::from([0]);
    for cost in &walk.calls {
        before.push(before[before.len() - 1] + cost);
    }
    let calls = |life: &Life| before[life.to + 1] - before[life.from];
    let scores: Vec<i64> = walk.lives.iter().map(|life| life.score - calls(life)).collect();
    let better = |a: usize, b: usize| (scores[a], b) > (scores[b], a);
    let lives = &walk.lives;
    let choice = |index: usize| {
        let life = &lives[index];
        let meets = |other: usize| lives[other].from <= life.to && life.from <= lives[other].to;
        let rivals = || (0..lives.len()).filter(|other| *other != index && meets(*other) && better(*other, index));
        Choice { register: scores[index] > 0 && rivals().take(REGISTERS).count() < REGISTERS, undisturbed: calls(life) == 0 }
    };
    (0..lives.len()).map(choice).collect()
}

impl Walk<'_> {
    fn now(&self) -> usize {
        self.calls.len() - 1
    }

    fn declare(&mut self, name: &str) -> usize {
        self.calls.push(0);
        let now = self.now();
        self.lives.push(Life { name: String::from(name), score: 0, from: now, to: usize::MAX });
        let index = self.lives.len() - 1;
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(index);
        }
        index
    }

    fn close(&mut self) {
        let now = self.now();
        for index in self.scopes.pop().unwrap_or_default() {
            self.lives[index].to = now;
        }
        self.calls.push(0);
    }

    fn read(&mut self, name: &str) {
        let found = self.scopes.iter().rev().flat_map(|scope| scope.iter().rev()).find(|index| self.lives[**index].name == name);
        if let Some(index) = found {
            self.lives[*index].score += 2 * self.weight;
        }
    }

    fn block(&mut self, block: &Block) {
        block.iter().for_each(|statement| self.statement(statement));
    }

    fn inner_block(&mut self, block: &Block) {
        self.scopes.push(Vec::new());
        self.block(block);
        self.close();
    }

    /// Um ciclo. `head` é o que se faz em cada volta antes do miolo.
    fn repeat(&mut self, head: impl FnOnce(&mut Self), block: &Block) {
        let weight = self.weight;
        self.weight = (weight * LAPS).min(MAX_WEIGHT);
        head(self);
        self.inner_block(block);
        self.weight = weight;
    }

    fn statement(&mut self, statement: &Statement) {
        match &statement.kind {
            StatementKind::Let(name, _, value) => {
                self.expression(value);
                // As de fora de tudo estão na mesa, onde todas as funções as veem.
                if !self.in_main || self.scopes.len() > 1 {
                    self.declare(name);
                }
            }
            StatementKind::Assign(target, operator, value) => {
                match &target.kind {
                    ExprKind::Name(_) if operator.is_none() => {}
                    _ => self.expression(target),
                }
                self.expression(value);
            }
            StatementKind::If(cases, otherwise) => {
                for (condition, block) in cases {
                    self.expression(condition);
                    self.inner_block(block);
                }
                self.inner_block(otherwise);
            }
            StatementKind::While(condition, block) => self.repeat(|walk| walk.expression(condition), block),
            StatementKind::Loop(block) => self.repeat(|_| {}, block),
            StatementKind::Count(name, first, last, _, block) => {
                self.scopes.push(Vec::new());
                let (counter, limit) = (self.declare(""), self.declare(""));
                self.expression(first);
                self.expression(last);
                self.repeat(
                    |walk| {
                        walk.lives[counter].score += 4 * walk.weight;
                        walk.lives[limit].score += 2 * walk.weight;
                        walk.declare(name);
                    },
                    block,
                );
                self.close();
            }
            StatementKind::Each(name, second, list, block) => {
                self.scopes.push(Vec::new());
                let (items, counter, others) = (self.declare(""), self.declare(""), self.declare(""));
                self.expression(list);
                self.repeat(
                    |walk| {
                        walk.lives[items].score += 4 * walk.weight;
                        walk.lives[counter].score += 6 * walk.weight;
                        // Só serve nos dicionários, e com dois nomes.
                        walk.lives[others].score += i64::from(second.is_some());
                        walk.declare(name);
                        if let Some(second) = second {
                            walk.declare(second);
                        }
                    },
                    block,
                );
                self.close();
            }
            StatementKind::Return(Some(value)) | StatementKind::Do(value) => self.expression(value),
            StatementKind::Block(block) => self.inner_block(block),
            StatementKind::Kept(statement) => self.statement(statement),
            StatementKind::Use(_) | StatementKind::Break | StatementKind::Continue | StatementKind::Return(None) => {}
        }
    }

    fn expression(&mut self, value: &Expr) {
        match &value.kind {
            ExprKind::Name(name) => self.read(name),
            ExprKind::Call(name, _) if (self.is_function)(name) => {
                parts(value).into_iter().for_each(|part| self.expression(part));
                // Depois é preciso ir buscar tudo outra vez.
                let weight = self.weight;
                if let Some(cost) = self.calls.last_mut() {
                    *cost += 2 * weight;
                }
            }
            ExprKind::Call(name, arguments) => match parser::arrow(name, arguments) {
                Some((names, body)) => self.arrow(&arguments[0], &names, &body),
                None => parts(value).into_iter().for_each(|part| self.expression(part)),
            },
            _ => parts(value).into_iter().for_each(|part| self.expression(part)),
        }
    }

    /// Também é um ciclo.
    fn arrow(&mut self, list: &Expr, names: &[String], body: &Expr) {
        self.scopes.push(Vec::new());
        let (items, counter, out) = (self.declare(""), self.declare(""), self.declare(""));
        self.expression(list);
        self.repeat(
            |walk| {
                walk.lives[items].score += 4 * walk.weight;
                walk.lives[counter].score += 6 * walk.weight;
                walk.lives[out].score += 2 * walk.weight;
                // Só existem até ao fim da conta, que é o que o ciclo tem.
                walk.scopes.push(Vec::new());
                for name in names {
                    walk.declare(name);
                }
                walk.expression(body);
                walk.close();
            },
            &Vec::new(),
        );
        self.close();
    }
}

/// As contas de que uma conta é feita.
pub fn parts(value: &Expr) -> Vec<&Expr> {
    match &value.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Text(_) | ExprKind::Name(_) => Vec::new(),
        ExprKind::Join(parts) | ExprKind::List(parts) | ExprKind::Call(_, parts) => parts.iter().collect(),
        ExprKind::Map(pairs) => pairs.iter().flat_map(|(key, value)| [key, value]).collect(),
        ExprKind::Make(_, fields) => fields.iter().map(|(_, value)| value).collect(),
        ExprKind::Negate(inside) | ExprKind::Not(inside) | ExprKind::Field(inside, _) | ExprKind::Arrow(_, inside) => Vec::from([&**inside]),
        ExprKind::Binary(_, left, right) | ExprKind::Index(left, right) => Vec::from([&**left, &**right]),
    }
}

/// Os nomes das variáveis que alguma instrução do programa muda.
pub fn changed(program: &Program) -> BTreeSet<&str> {
    fn look<'a>(block: &'a Block, names: &mut BTreeSet<&'a str>) {
        for statement in block {
            match &statement.kind {
                StatementKind::Assign(Expr { kind: ExprKind::Name(name), .. }, ..) => drop(names.insert(name)),
                StatementKind::If(cases, otherwise) => {
                    cases.iter().for_each(|(_, block)| look(block, names));
                    look(otherwise, names);
                }
                StatementKind::Block(block) | StatementKind::While(_, block) | StatementKind::Loop(block) | StatementKind::Count(_, _, _, _, block) | StatementKind::Each(_, _, _, block) => look(block, names),
                _ => {}
            }
        }
    }
    let mut names = BTreeSet::new();
    look(&program.main, &mut names);
    program.functions.iter().for_each(|function| look(&function.body, &mut names));
    names
}

/// Esta conta chama alguma função do programa?
pub fn calls_functions(value: &Expr, is_function: &dyn Fn(&str) -> bool) -> bool {
    matches!(&value.kind, ExprKind::Call(name, _) if is_function(name)) || parts(value).into_iter().any(|part| calls_functions(part, is_function))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vibe::parser::Function;
    use crate::vibe::{lexer, parser};

    /// As variáveis da primeira função que ficam em registos.
    fn chosen(source: &str) -> Vec<bool> {
        let program = parser::parse(&lexer::split_from(source, 1).ok().unwrap()).ok().unwrap();
        let Function { parameters, body, .. } = &program.functions[0];
        let names: Vec<&str> = parameters.iter().map(|(name, _)| name.as_str()).collect();
        choose(&names, body, false, &|name| name == "f").iter().map(|choice| choice.register).collect()
    }

    #[test]
    fn busy_variables_win() {
        assert_eq!(chosen("fn f(a: int, b: int) { while a > 0 { a -= b } }"), [true, true]);
        // Usada uma vez não compensa, e depois de cada chamada era preciso lê-la outra vez.
        assert_eq!(chosen("fn f(a: int, b: int) { let c = a\nwhile true { f(b, 1) } }"), [false, false, false]);
        // O contador e o limite de um ciclo, e o nome dele, que ninguém usa.
        assert_eq!(chosen("fn f() { for i in 0..9 { } }"), [true, true, false]);
    }

    #[test]
    fn there_are_only_so_many() {
        let lets: String = (0..12).map(|i| format!("let v{i} = 0\n")).collect();
        let uses: String = (0..12).map(|i| format!("v{i} += {}\n", format!("v{i} + ").repeat(i) + "1")).collect();
        let chosen = chosen(&format!("fn f() {{ {lets} while true {{ {uses} }} }}"));
        assert_eq!(chosen.iter().filter(|chosen| **chosen).count(), 9);
        assert!(!chosen[0] && !chosen[2] && chosen[3]);
    }

    #[test]
    fn blocks_share_registers() {
        let blocks: String = (0..12).map(|i| format!("if true {{ let v{i} = 1\nprint(v{i}, v{i}) }}\n")).collect();
        assert!(chosen(&format!("fn f() {{ {blocks} }}")).iter().all(|chosen| *chosen));
    }
}
