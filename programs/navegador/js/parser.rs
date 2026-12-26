//! Percebe um programa. Pelo caminho aponta que nomes se fazem em cada bloco, e quais são
//! usados por funções que ficam lá dentro.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use super::lexer::{self, Lexer, Token};
use super::names::{self, Key, Names};
use super::text::Text;
use super::tree::*;

pub struct Mistake {
    pub text: String,
    pub line: u32,
}

type Parsed<T> = Result<T, Mistake>;

/// Um bloco que ainda se está a ler.
#[derive(Default)]
struct Live {
    names: Vec<(Key, Kind)>,
    /// Onde está cada um, quando já são muitos: um pacote tem milhares no mesmo bloco.
    places: BTreeMap<Key, usize>,
    /// Os nomes usados, e se foi numa função lá de dentro.
    seen: Vec<(Key, bool)>,
    is_function: bool,
    /// O do nome que um `catch` apanha: um `var` pode repeti-lo.
    is_catch: bool,
    /// Os nomes que só lá estão por causa de uma função escrita num bloco de dentro.
    hoisted: Vec<Key>,
}

/// Até quantos nomes se procura um a um.
const FEW: usize = 16;

impl Live {
    fn find(&self, key: Key) -> Option<usize> {
        if self.names.len() > FEW { self.places.get(&key).copied() } else { self.names.iter().position(|(other, _)| *other == key) }
    }

    fn add(&mut self, key: Key, kind: Kind) {
        self.names.push((key, kind));
        if self.names.len() > FEW {
            let done = self.places.len();
            self.places.extend(self.names.iter().enumerate().skip(done).map(|(at, (key, _))| (*key, at)));
        }
    }
}

/// Onde se está.
#[derive(Clone, Copy, Default)]
struct Mode {
    is_async: bool,
    is_generator: bool,
    is_strict: bool,
    /// `in` não conta como sinal: está-se no princípio de um `for`.
    no_in: bool,
}

pub struct Parser<'a> {
    lexer: Lexer<'a>,
    names: &'a mut Names,
    token: Token,
    /// Onde acabou a palavra anterior.
    before: usize,
    scopes: Vec<Live>,
    mode: Mode,
    is_module: bool,
    links: Links,
    /// Quantas coisas estão umas dentro das outras: a pilha não é infinita.
    depth: usize,
    /// Os `with` à volta: os nomes das variáveis onde estão os objetos deles.
    withs: Vec<Key>,
    /// Onde acabou a palavra anterior, em linhas.
    before_line: u32,
    /// Os nomes de fora que o último bloco a fechar usou.
    free: Vec<Key>,
    /// As funções por compilar que se viram, e as que já se conheciam de uma leitura anterior.
    found: Vec<Rc<Lazy>>,
    known: &'a [Rc<Lazy>],
    /// A que se está a ler agora para compilar: essa não se deixa para depois.
    wanted: Option<usize>,
    /// A próxima função é chamada logo (`(function(){})()`): não vale a pena adiá-la.
    eager: bool,
    /// Está-se a declarar com `let`, `const`, `class` ou `var`: repetir pode ser um erro.
    checking: bool,
    clash: Option<Key>,
}

/// Uma função mais curta do que isto compila-se logo: não se ganha nada em adiá-la.
const SHORT: usize = 120;

/// O que se sabe de uma função quando se começa a lê-la.
#[derive(Clone, Copy)]
struct Begin {
    at: usize,
    line: u32,
    is_arrow: bool,
    mark: usize,
    eager: bool,
}

/// Como começam essas variáveis. Ninguém consegue escrever um nome destes.
const WITH: &str = "%with";

const DEEPEST: usize = 400;

/// Os nomes que não se podem dar a uma variável.
fn is_reserved(key: Key) -> bool {
    (names::BREAK..=names::ENUM).contains(&key)
}

/// Os sinais entre dois valores: quanto maior o número, mais apertam.
fn strength(sign: &str) -> u8 {
    match sign {
        "??" => 1,
        "||" => 2,
        "&&" => 3,
        "|" => 4,
        "^" => 5,
        "&" => 6,
        "==" | "!=" | "===" | "!==" => 7,
        "<" | ">" | "<=" | ">=" | "in" | "instanceof" => 8,
        "<<" | ">>" | ">>>" => 9,
        "+" | "-" => 10,
        "*" | "/" | "%" => 11,
        "**" => 12,
        _ => 0,
    }
}

fn new<'a>(source: &'a str, names: &'a mut Names, mode: Mode, is_module: bool, known: &'a [Rc<Lazy>]) -> Parser<'a> {
    let nothing = Token { kind: lexer::Kind::End, text: None, start: 0, line: 1, after_line: false };
    Parser {
        lexer: Lexer::new(source),
        names,
        token: nothing,
        before: 0,
        scopes: Vec::new(),
        mode,
        is_module,
        links: Links::default(),
        depth: 0,
        withs: Vec::new(),
        before_line: 1,
        free: Vec::new(),
        found: Vec::new(),
        known,
        wanted: None,
        eager: false,
        checking: false,
        clash: None,
    }
}

/// Lê outra vez uma função que se tinha deixado para depois.
pub fn parse_lazy(source: &str, names: &mut Names, lazy: &Lazy, is_module: bool) -> Parsed<Rc<Function>> {
    let mode = Mode { is_strict: lazy.outer_strict, ..Mode::default() };
    let mut parser = new(source, names, mode, is_module, &lazy.inner);
    (parser.lexer.at, parser.lexer.line, parser.wanted) = (lazy.at, lazy.at_line, Some(lazy.at));
    parser.advance()?;
    parser.scopes.push(Live { is_function: true, ..Live::default() });
    if !lazy.is_arrow {
        return Ok(Rc::new(parser.rest_of_function(lazy.name, lazy.sort, lazy.is_async, lazy.is_generator, lazy.source.0)?));
    }
    match parser.assignment()? {
        Expr::Function(function) => Ok(function),
        _ => parser.unexpected(),
    }
}

pub fn parse(source: &str, names: &mut Names, is_module: bool) -> Parsed<Program> {
    let mode = Mode { is_strict: is_module, is_async: is_module, ..Mode::default() };
    let mut parser = new(source, names, mode, is_module, &[]);
    parser.advance()?;
    parser.scopes.push(Live { is_function: true, ..Live::default() });
    let mut body = Vec::new();
    parser.mode.is_strict |= parser.asks_strict();
    while parser.token.kind != lexer::Kind::End {
        body.push(parser.statement()?);
    }
    let mut scope = parser.leave_function(Sort::Arrow);
    // Dar o que se importou é passar adiante a variável do outro módulo, não fazer uma nova.
    for export in &mut parser.links.exports {
        let Export::Own { local, name } = *export else { continue };
        let Some(&(_, module)) = parser.links.imports.iter().find(|(key, _)| *key == local) else { continue };
        if let Some(Kind::Import(theirs)) = scope.names.iter().find(|declared| declared.key == local).map(|declared| declared.kind) {
            *export = Export::From { module, theirs, name };
        }
    }
    // O que se dá aos outros módulos tem de ser visto por eles.
    for declared in &mut scope.names {
        declared.captured |= parser.links.exports.iter().any(|export| matches!(export, Export::Own { local, .. } if *local == declared.key));
    }
    let function = Function {
        name: names::EMPTY,
        params: Vec::new(),
        rest: None,
        body,
        scope,
        sort: Sort::Normal,
        is_async: is_module,
        is_generator: false,
        is_strict: parser.mode.is_strict,
        source: (0, source.len()),
        line: 1,
        lazy: None,
    };
    Ok(Program { function: Rc::new(function), links: parser.links })
}

impl Parser<'_> {
    fn error<T>(&self, text: impl Into<String>) -> Parsed<T> {
        Err(Mistake { text: text.into(), line: self.token.line })
    }

    fn unexpected<T>(&self) -> Parsed<T> {
        match &self.token.kind {
            lexer::Kind::End => self.error("Unexpected end of input"),
            lexer::Kind::Name(name) => self.error(alloc::format!("Unexpected identifier '{}'", self.names.text(*name).show())),
            lexer::Kind::Sign(sign) => self.error(alloc::format!("Unexpected token '{sign}'")),
            lexer::Kind::Number(_) | lexer::Kind::BigInt(_) => self.error("Unexpected number"),
            lexer::Kind::Text => self.error("Unexpected string"),
            _ => self.error("Unexpected token"),
        }
    }

    fn advance(&mut self) -> Parsed<Token> {
        (self.before, self.before_line) = (self.lexer.at, self.lexer.line);
        let next = self.lexer.next(self.names).map_err(|text| Mistake { text, line: self.lexer.line })?;
        Ok(core::mem::replace(&mut self.token, next))
    }

    /// A palavra a seguir a esta, sem sair daqui.
    fn peek(&mut self) -> Parsed<Token> {
        let (at, line) = (self.lexer.at, self.lexer.line);
        let next = self.lexer.next(self.names);
        (self.lexer.at, self.lexer.line) = (at, line);
        next.map_err(|text| Mistake { text, line })
    }

    fn is(&self, sign: &str) -> bool {
        matches!(&self.token.kind, lexer::Kind::Sign(other) if *other == sign)
    }

    fn is_word(&self, key: Key) -> bool {
        self.token.kind == lexer::Kind::Name(key)
    }

    fn eat(&mut self, sign: &str) -> Parsed<bool> {
        let found = self.is(sign);
        if found {
            self.advance()?;
        }
        Ok(found)
    }

    fn eat_word(&mut self, key: Key) -> Parsed<bool> {
        let found = self.is_word(key);
        if found {
            self.advance()?;
        }
        Ok(found)
    }

    fn expect(&mut self, sign: &str) -> Parsed<()> {
        if self.eat(sign)? { Ok(()) } else { self.unexpected() }
    }

    /// O fim de uma instrução, com ou sem ponto e vírgula.
    fn semicolon(&mut self) -> Parsed<()> {
        if self.eat(";")? || self.is("}") || self.token.kind == lexer::Kind::End || self.token.after_line {
            return Ok(());
        }
        self.unexpected()
    }

    fn deeper<T>(&mut self, action: impl FnOnce(&mut Self) -> Parsed<T>) -> Parsed<T> {
        if self.depth >= DEEPEST {
            return self.error("Too much nesting");
        }
        self.depth += 1;
        let result = action(self);
        self.depth -= 1;
        result
    }

    // Os nomes.

    fn see(&mut self, key: Key) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.seen.push((key, false));
            // O nome pode ser de um deles.
            scope.seen.extend(self.withs.iter().map(|key| (*key, false)));
        }
    }

    /// O nome privado que está numa variável da classe, para servir de índice.
    fn private(&mut self, key: Key) -> Expr {
        self.see(key);
        Expr::Name(key)
    }

    /// Um `let` não pode repetir um nome do seu bloco, nem um `var` atravessar um que o tenha.
    fn clashes(&self, key: Key, kind: Kind) -> bool {
        if kind != Kind::Var {
            return self.scopes.last().is_some_and(|scope| scope.find(key).is_some() && !scope.hoisted.contains(&key));
        }
        for scope in self.scopes.iter().rev() {
            if !scope.is_catch && scope.find(key).is_some_and(|at| matches!(scope.names[at].1, Kind::Let | Kind::Const)) {
                return true;
            }
            if scope.is_function {
                break;
            }
        }
        false
    }

    fn declare(&mut self, key: Key, kind: Kind) {
        if self.checking && self.clashes(key, kind) {
            self.clash = Some(key);
        }
        let mut scopes = self.scopes.iter_mut().rev();
        let scope = if kind == Kind::Var { scopes.find(|scope| scope.is_function) } else { scopes.next() };
        if let Some(scope) = scope {
            match scope.find(key) {
                // Um `var` com o nome de um parâmetro é o mesmo.
                Some(at) if kind == Kind::Var => _ = at,
                Some(at) => scope.names[at].1 = kind,
                None => scope.add(key, kind),
            }
        }
    }

    fn declare_all(&mut self, pattern: &Pattern, kind: Kind) {
        match pattern {
            Pattern::Name(key) => self.declare(*key, kind),
            Pattern::Place(_) => {}
            Pattern::Object(slots, rest) => {
                slots.iter().for_each(|(_, slot)| self.declare_all(&slot.pattern, kind));
                rest.iter().for_each(|rest| self.declare_all(rest, kind));
            }
            Pattern::Array(slots, rest) => {
                slots.iter().flatten().for_each(|slot| self.declare_all(&slot.pattern, kind));
                rest.iter().for_each(|rest| self.declare_all(rest, kind));
            }
        }
    }

    fn declare_checked(&mut self, pattern: &Pattern, kind: Kind) -> Parsed<()> {
        self.checking = true;
        self.declare_all(pattern, kind);
        self.checking = false;
        match self.clash.take() {
            Some(key) => self.error(format!("Identifier '{}' has already been declared", self.names.text(key).show())),
            None => Ok(()),
        }
    }

    fn enter(&mut self) {
        self.scopes.push(Live::default());
    }

    fn leave(&mut self) -> Scope {
        self.leave_with(false)
    }

    fn leave_function(&mut self, sort: Sort) -> Scope {
        // Cada função tem estes, menos as setas, que usam os de quem as fez.
        if sort != Sort::Arrow {
            if let Some(scope) = self.scopes.last_mut() {
                for key in [names::THIS, names::ARGUMENTS, names::TARGET, names::ACTIVE, names::HOME] {
                    if scope.seen.iter().any(|(other, _)| *other == key) && !scope.names.iter().any(|(other, _)| *other == key) {
                        scope.add(key, if key == names::THIS { Kind::Const } else { Kind::Var });
                    }
                }
            }
        }
        self.leave_with(true)
    }

    fn leave_with(&mut self, is_function: bool) -> Scope {
        let Some(mut live) = self.scopes.pop() else { return Scope::default() };
        live.seen.sort_unstable();
        // Se foi usado das duas maneiras, fica a de dentro de uma função.
        live.seen.reverse();
        live.seen.dedup_by_key(|(key, _)| *key);
        // Estão por ordem, ao contrário.
        let captured = |key: Key| live.seen.binary_search_by(|(other, _)| key.cmp(other)).is_ok_and(|at| live.seen[at].1);
        let names: Vec<Declared> = live.names.iter().map(|(key, kind)| Declared { key: *key, kind: *kind, captured: captured(*key) }).collect();
        let free = live.seen.iter().filter(|(key, _)| live.find(*key).is_none());
        if is_function {
            self.free = free.clone().map(|(key, _)| *key).collect();
        }
        if let Some(outer) = self.scopes.last_mut() {
            outer.seen.extend(free.map(|(key, captured)| (*key, *captured || is_function)));
        }
        Scope { names }
    }

    // As instruções.

    fn asks_strict(&self) -> bool {
        self.token.kind == lexer::Kind::Text && self.token.text.as_ref().is_some_and(|text| text.is("use strict"))
    }

    fn statement(&mut self) -> Parsed<Line> {
        let number = self.token.line;
        let statement = self.deeper(Self::statement_inside)?;
        Ok(Line { number, statement })
    }

    fn block(&mut self) -> Parsed<Line> {
        let number = self.token.line;
        self.expect("{")?;
        self.enter();
        let body = self.lines()?;
        Ok(Line { number, statement: Statement::Block(self.leave(), body) })
    }

    /// Até ao `}`.
    fn lines(&mut self) -> Parsed<Vec<Line>> {
        let mut body = Vec::new();
        while !self.eat("}")? {
            if self.token.kind == lexer::Kind::End {
                return self.unexpected();
            }
            if let Some(is_awaited) = self.is_using()? {
                body.push(self.using(is_awaited)?);
                break;
            }
            body.push(self.statement()?);
        }
        Ok(body)
    }

    /// Se aqui começa um `using x` (falso) ou um `await using x` (verdadeiro).
    fn is_using(&mut self) -> Parsed<Option<bool>> {
        let using = self.names.intern(&"using".into());
        let is_awaited = self.is_word(names::AWAIT);
        if !is_awaited && !self.is_word(using) {
            return Ok(None);
        }
        let (at, line) = (self.lexer.at, self.lexer.line);
        let mut next = self.lexer.next(self.names);
        if is_awaited && matches!(&next, Ok(token) if token.kind == lexer::Kind::Name(using) && !token.after_line) {
            next = self.lexer.next(self.names);
        } else if is_awaited {
            next = Err("".into());
        }
        (self.lexer.at, self.lexer.line) = (at, line);
        let is_name = matches!(next, Ok(Token { kind: lexer::Kind::Name(name), after_line: false, .. }) if name != names::IN && name != names::INSTANCEOF);
        Ok(is_name.then_some(is_awaited))
    }

    /// `using a = b; resto` é `const s = __using(); try { const a = s.use(b); resto }
    /// catch (e) { s.fail(e) } finally { s.end() }`. Come o `}` do bloco.
    fn using(&mut self, is_awaited: bool) -> Parsed<Line> {
        let number = self.token.line;
        if is_awaited {
            self.advance()?;
        }
        self.advance()?;
        let [stack, error, make, take, fail, end] = ["\0using", "\0failure", "__using", "use", "fail", "end"].map(|text| self.names.intern(&text.into()));
        let call = |method, arguments| Expr::Call(Box::new(Expr::Member(Box::new(Expr::Name(stack)), method, false)), arguments, false, number);
        let line = |statement| Line { number, statement };
        self.enter();
        self.declare(stack, Kind::Const);
        self.enter();
        let mut all = self.variables(Kind::Const)?;
        self.semicolon()?;
        for (_, value) in all.iter_mut() {
            if let Some(given) = value.take() {
                *value = Some(call(take, Vec::from([given, if is_awaited { Expr::True } else { Expr::False }])));
            }
        }
        let mut inner = Vec::from([line(Statement::Declare(Kind::Const, all))]);
        inner.extend(self.lines()?);
        let body = line(Statement::Block(self.leave(), inner));
        self.enter();
        self.declare(error, Kind::Let);
        let caught = line(Statement::Expr(call(fail, Vec::from([Expr::Name(error)]))));
        let catch = (self.leave(), Some(Pattern::Name(error)), Box::new(line(Statement::Block(Scope::default(), Vec::from([caught])))));
        let mut last = call(end, Vec::new());
        if is_awaited {
            last = Expr::Await(Box::new(last));
        }
        let finally = line(Statement::Block(Scope::default(), Vec::from([line(Statement::Expr(last))])));
        let start = line(Statement::Declare(Kind::Const, Vec::from([(Pattern::Name(stack), Some(Expr::Call(Box::new(Expr::Name(make)), Vec::new(), false, number)))])));
        let tried = line(Statement::Try { body: Box::new(body), catch: Some(catch), finally: Some(Box::new(finally)) });
        Ok(line(Statement::Block(self.leave(), Vec::from([start, tried]))))
    }

    fn in_parentheses(&mut self) -> Parsed<Expr> {
        self.expect("(")?;
        let value = self.expression()?;
        self.expect(")")?;
        Ok(value)
    }

    fn is_let(&mut self) -> Parsed<bool> {
        if !self.is_word(names::LET) {
            return Ok(false);
        }
        let next = self.peek()?;
        Ok(match next.kind {
            lexer::Kind::Name(name) => !matches!(name, names::IN | names::INSTANCEOF) && (name != names::OF || !self.mode.no_in),
            lexer::Kind::Sign(sign) => matches!(sign, "[" | "{"),
            _ => false,
        })
    }

    fn statement_inside(&mut self) -> Parsed<Statement> {
        let word = match self.token.kind {
            lexer::Kind::Sign("{") => return Ok(self.block()?.statement),
            lexer::Kind::Sign(";") => {
                self.advance()?;
                return Ok(Statement::Nothing);
            }
            lexer::Kind::Name(word) => word,
            _ => names::EMPTY,
        };
        if self.is_let()? {
            self.advance()?;
            return self.declaration(Kind::Let);
        }
        match word {
            names::VAR | names::CONST => {
                self.advance()?;
                self.declaration(if word == names::VAR { Kind::Var } else { Kind::Const })
            }
            names::FUNCTION => self.function_statement(false),
            names::ASYNC if matches!(self.peek()?, Token { kind: lexer::Kind::Name(names::FUNCTION), after_line: false, .. }) => {
                self.advance()?;
                self.function_statement(true)
            }
            names::CLASS => {
                let class = self.class()?;
                let Some(name) = class.name else { return self.error("Unexpected token") };
                self.declare_checked(&Pattern::Name(name), Kind::Let)?;
                Ok(Statement::Class(name, Box::new(class)))
            }
            names::WITH => {
                self.advance()?;
                if self.mode.is_strict {
                    return self.error("Strict mode code may not include a with statement");
                }
                let object = self.in_parentheses()?;
                let key = self.names.intern(&format!("{WITH}{}", self.withs.len()).into());
                self.enter();
                if let Some(scope) = self.scopes.last_mut() {
                    scope.names.push((key, Kind::Var));
                }
                self.withs.push(key);
                let body = self.statement();
                self.withs.pop();
                Ok(Statement::With(object, self.leave(), Box::new(body?)))
            }
            names::IF => {
                self.advance()?;
                let test = self.in_parentheses()?;
                let yes = Box::new(self.statement()?);
                let no = if self.eat_word(names::ELSE)? { Some(Box::new(self.statement()?)) } else { None };
                Ok(Statement::If(test, yes, no))
            }
            names::FOR => self.for_statement(),
            names::WHILE => {
                self.advance()?;
                Ok(Statement::While(self.in_parentheses()?, Box::new(self.statement()?)))
            }
            names::DO => {
                self.advance()?;
                let body = Box::new(self.statement()?);
                if !self.eat_word(names::WHILE)? {
                    return self.unexpected();
                }
                let test = self.in_parentheses()?;
                self.eat(";")?;
                Ok(Statement::DoWhile(body, test))
            }
            names::BREAK | names::CONTINUE => {
                self.advance()?;
                let label = match self.token.kind {
                    lexer::Kind::Name(label) if !self.token.after_line && !is_reserved(label) => {
                        self.advance()?;
                        Some(label)
                    }
                    _ => None,
                };
                self.semicolon()?;
                Ok(if word == names::BREAK { Statement::Break(label) } else { Statement::Continue(label) })
            }
            names::RETURN => {
                self.advance()?;
                let is_empty = self.is(";") || self.is("}") || self.token.after_line || self.token.kind == lexer::Kind::End;
                let value = if is_empty { None } else { Some(self.expression()?) };
                self.semicolon()?;
                Ok(Statement::Return(value))
            }
            names::THROW => {
                self.advance()?;
                let value = self.expression()?;
                self.semicolon()?;
                Ok(Statement::Throw(value))
            }
            names::TRY => self.try_statement(),
            names::SWITCH => self.switch(),
            names::DEBUGGER => {
                self.advance()?;
                self.semicolon()?;
                Ok(Statement::Nothing)
            }
            names::IMPORT if !matches!(self.peek()?.kind, lexer::Kind::Sign("(" | ".")) => self.import(),
            names::EXPORT => self.export(),
            _ => {
                let is_label = word != names::EMPTY && !is_reserved(word) && self.peek()?.kind == lexer::Kind::Sign(":");
                if is_label {
                    self.advance()?;
                    self.advance()?;
                    return Ok(Statement::Labelled(word, Box::new(self.statement()?)));
                }
                let value = self.expression()?;
                self.semicolon()?;
                Ok(Statement::Expr(value))
            }
        }
    }

    fn function_statement(&mut self, is_async: bool) -> Parsed<Statement> {
        let function = self.function(is_async, true)?;
        if let Some(at) = self.scopes.iter().rposition(|scope| scope.is_function) {
            if at + 1 < self.scopes.len() && self.scopes[at].find(function.name).is_none() {
                self.scopes[at].hoisted.push(function.name);
            }
        }
        self.declare(function.name, Kind::Var);
        self.see(function.name);
        Ok(Statement::Function(Rc::new(function)))
    }

    /// Os nomes a seguir a `var`, `let` ou `const`.
    fn variables(&mut self, kind: Kind) -> Parsed<Vec<(Pattern, Option<Expr>)>> {
        let mut all = Vec::new();
        loop {
            let pattern = self.pattern()?;
            self.declare_checked(&pattern, kind)?;
            let value = if self.eat("=")? { Some(self.named(&pattern)?) } else { None };
            all.push((pattern, value));
            if !self.eat(",")? {
                return Ok(all);
            }
        }
    }

    /// Um valor para guardar aqui: uma função sem nome fica com o da variável.
    fn named(&mut self, pattern: &Pattern) -> Parsed<Expr> {
        let value = self.assignment()?;
        Ok(match pattern {
            Pattern::Name(name) => baptise(value, *name),
            _ => value,
        })
    }

    fn declaration(&mut self, kind: Kind) -> Parsed<Statement> {
        let all = self.variables(kind)?;
        self.semicolon()?;
        Ok(Statement::Declare(kind, all))
    }

    fn for_statement(&mut self) -> Parsed<Statement> {
        self.advance()?;
        let is_awaited = self.eat_word(names::AWAIT)?;
        self.expect("(")?;
        self.enter();
        let old = core::mem::replace(&mut self.mode.no_in, true);
        let number = self.token.line;
        let is_let = self.is_let()?;
        let kind = match self.token.kind {
            lexer::Kind::Name(names::VAR) => Some(Kind::Var),
            lexer::Kind::Name(names::CONST) => Some(Kind::Const),
            _ => is_let.then_some(Kind::Let),
        };
        let mut start = None;
        let mut target = None;
        if let Some(kind) = kind {
            self.advance()?;
            let mut all = self.variables(kind)?;
            if (self.is_word(names::OF) || self.is_word(names::IN)) && all.len() == 1 {
                target = all.pop().map(|(pattern, _)| pattern);
            } else {
                start = Some(Statement::Declare(kind, all));
            }
        } else if !self.is(";") {
            let value = self.expression()?;
            if self.is_word(names::OF) || self.is_word(names::IN) {
                target = Some(self.to_pattern(value)?);
            } else {
                start = Some(Statement::Expr(value));
            }
        }
        self.mode.no_in = old;
        if let Some(pattern) = target {
            let what = match self.eat_word(names::IN)? {
                true => Each::In,
                false if is_awaited => Each::Awaited,
                false => Each::Of,
            };
            let source = if what == Each::In {
                self.expression()?
            } else {
                self.advance()?;
                self.assignment()?
            };
            self.expect(")")?;
            let body = Box::new(self.statement()?);
            return Ok(Statement::Each { scope: self.leave(), kind, pattern, what, source, body });
        }
        self.expect(";")?;
        let test = if self.is(";") { None } else { Some(self.expression()?) };
        self.expect(";")?;
        let step = if self.is(")") { None } else { Some(self.expression()?) };
        self.expect(")")?;
        let body = Box::new(self.statement()?);
        let start = start.map(|statement| Box::new(Line { number, statement }));
        Ok(Statement::For { scope: self.leave(), start, test, step, body })
    }

    fn try_statement(&mut self) -> Parsed<Statement> {
        self.advance()?;
        let body = Box::new(self.block()?);
        let mut catch = None;
        if self.eat_word(names::CATCH)? {
            self.enter();
            if let Some(scope) = self.scopes.last_mut() {
                scope.is_catch = true;
            }
            let mut pattern = None;
            if self.eat("(")? {
                let place = self.pattern()?;
                self.declare_all(&place, Kind::Let);
                self.expect(")")?;
                pattern = Some(place);
            }
            let body = Box::new(self.block()?);
            catch = Some((self.leave(), pattern, body));
        }
        let finally = if self.eat_word(names::FINALLY)? { Some(Box::new(self.block()?)) } else { None };
        if catch.is_none() && finally.is_none() {
            return self.error("Missing catch or finally after try");
        }
        Ok(Statement::Try { body, catch, finally })
    }

    fn switch(&mut self) -> Parsed<Statement> {
        self.advance()?;
        let value = self.in_parentheses()?;
        self.expect("{")?;
        self.enter();
        let mut cases = Vec::new();
        while !self.eat("}")? {
            let test = if self.eat_word(names::DEFAULT)? {
                None
            } else if self.eat_word(names::CASE)? {
                Some(self.expression()?)
            } else {
                return self.unexpected();
            };
            self.expect(":")?;
            let mut body = Vec::new();
            while !self.is_word(names::CASE) && !self.is_word(names::DEFAULT) && !self.is("}") {
                body.push(self.statement()?);
            }
            cases.push(Case { test, body });
        }
        Ok(Statement::Switch(value, self.leave(), cases))
    }

    // Os módulos.

    fn module_name(&mut self) -> Parsed<usize> {
        let Token { kind: lexer::Kind::Text, text: Some(text), .. } = self.advance()? else { return self.unexpected() };
        // `with { type: "json" }` não muda nada aqui.
        if self.eat_word(names::WITH)? {
            self.expression()?;
        }
        self.semicolon()?;
        let known = self.links.modules.iter().position(|other| *other == text);
        Ok(known.unwrap_or_else(|| {
            self.links.modules.push(text);
            self.links.modules.len() - 1
        }))
    }

    /// Um nome qualquer, mesmo reservado, ou entre aspas.
    fn any_name(&mut self) -> Parsed<Key> {
        match self.advance()? {
            Token { kind: lexer::Kind::Name(name), .. } => Ok(name),
            Token { kind: lexer::Kind::Text, text: Some(text), .. } => Ok(self.names.intern(&text)),
            _ => self.unexpected(),
        }
    }

    /// `{ a, b as c }`: o primeiro nome e o segundo.
    fn name_list(&mut self) -> Parsed<Vec<(Key, Key)>> {
        self.expect("{")?;
        let mut all = Vec::new();
        while !self.eat("}")? {
            let first = self.any_name()?;
            let second = if self.eat_word(names::AS)? { self.any_name()? } else { first };
            all.push((first, second));
            if !self.is("}") {
                self.expect(",")?;
            }
        }
        Ok(all)
    }

    fn import(&mut self) -> Parsed<Statement> {
        if !self.is_module {
            return self.error("Cannot use import statement outside a module");
        }
        self.advance()?;
        if self.token.kind == lexer::Kind::Text {
            self.module_name()?;
            return Ok(Statement::Nothing);
        }
        let mut wanted = Vec::new();
        if let lexer::Kind::Name(name) = self.token.kind {
            self.advance()?;
            wanted.push((Some(names::DEFAULT), name));
            self.eat(",")?;
        }
        if self.eat("*")? {
            self.eat_word(names::AS)?;
            wanted.push((None, self.any_name()?));
        } else if self.is("{") {
            wanted.extend(self.name_list()?.into_iter().map(|(theirs, own)| (Some(theirs), own)));
        }
        if !self.eat_word(names::FROM)? {
            return self.unexpected();
        }
        let module = self.module_name()?;
        for (theirs, own) in wanted {
            self.declare(own, Kind::Import(theirs));
            self.links.imports.push((own, module));
        }
        Ok(Statement::Nothing)
    }

    fn export(&mut self) -> Parsed<Statement> {
        if !self.is_module {
            return self.error("Unexpected token 'export'");
        }
        self.advance()?;
        if self.eat("*")? {
            let name = if self.eat_word(names::AS)? { Some(self.any_name()?) } else { None };
            self.eat_word(names::FROM)?;
            let module = self.module_name()?;
            self.links.exports.push(match name {
                Some(name) => Export::From { module, theirs: None, name },
                None => Export::All { module },
            });
            return Ok(Statement::Nothing);
        }
        if self.is("{") {
            let all = self.name_list()?;
            if self.eat_word(names::FROM)? {
                let module = self.module_name()?;
                self.links.exports.extend(all.into_iter().map(|(theirs, name)| Export::From { module, theirs: Some(theirs), name }));
            } else {
                self.semicolon()?;
                for (local, name) in all {
                    self.see(local);
                    self.links.exports.push(Export::Own { local, name });
                }
            }
            return Ok(Statement::Nothing);
        }
        if self.eat_word(names::DEFAULT)? {
            let is_function = self.is_word(names::FUNCTION) || self.is_word(names::ASYNC) && self.peek()?.kind == lexer::Kind::Name(names::FUNCTION);
            if is_function || self.is_word(names::CLASS) {
                let statement = if self.is_word(names::CLASS) {
                    let class = self.class()?;
                    match class.name {
                        Some(name) => {
                            self.declare(name, Kind::Let);
                            Ok((name, Statement::Class(name, Box::new(class))))
                        }
                        None => Err(Expr::Class(Box::new(class))),
                    }
                } else {
                    let is_async = self.eat_word(names::ASYNC)?;
                    let mut function = self.function(is_async, false)?;
                    // Mesmo sem nome, a função existe antes de o módulo correr.
                    if function.name == names::EMPTY {
                        function.name = names::DEFAULT;
                    }
                    self.declare(function.name, Kind::Var);
                    Ok((function.name, Statement::Function(Rc::new(function))))
                };
                return Ok(match statement {
                    Ok((local, statement)) => {
                        self.links.exports.push(Export::Own { local, name: names::DEFAULT });
                        statement
                    }
                    Err(value) => self.default_value(value),
                });
            }
            let value = self.assignment()?;
            self.semicolon()?;
            return Ok(self.default_value(baptise(value, names::DEFAULT)));
        }
        // `export const a = 1` e companhia.
        let known = self.scopes.last().map_or(0, |scope| scope.names.len());
        let statement = self.statement_inside()?;
        if let Statement::Function(function) = &statement {
            self.links.exports.push(Export::Own { local: function.name, name: function.name });
        } else {
            let new: Vec<Key> = self.scopes.last().map_or(Vec::new(), |scope| scope.names[known..].iter().map(|(key, _)| *key).collect());
            self.links.exports.extend(new.into_iter().map(|key| Export::Own { local: key, name: key }));
        }
        Ok(statement)
    }

    /// O valor de um `export default` guarda-se numa variável que não se pode escrever.
    fn default_value(&mut self, value: Expr) -> Statement {
        self.declare(names::DEFAULT, Kind::Let);
        self.links.exports.push(Export::Own { local: names::DEFAULT, name: names::DEFAULT });
        Statement::ExportDefault(value)
    }

    // As funções.

    /// A partir de `function`.
    fn function(&mut self, is_async: bool, needs_name: bool) -> Parsed<Function> {
        let start = self.token.start;
        self.advance()?;
        let is_generator = self.eat("*")?;
        let mut name = names::EMPTY;
        if let lexer::Kind::Name(found) = self.token.kind {
            self.advance()?;
            name = found;
        } else if needs_name {
            return self.unexpected();
        }
        self.rest_of_function(name, Sort::Normal, is_async, is_generator, start)
    }

    /// Se a função que começa aqui já se conhece de uma leitura anterior, salta-a.
    fn skip_known(&mut self, is_arrow: bool) -> Parsed<Option<Function>> {
        if self.known.is_empty() {
            return Ok(None);
        }
        let Ok(place) = self.known.binary_search_by_key(&self.token.start, |lazy| lazy.at) else { return Ok(None) };
        let lazy = self.known[place].clone();
        if lazy.is_arrow != is_arrow {
            return Ok(None);
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.seen.extend(lazy.free.iter().map(|key| (*key, true)));
        }
        (self.lexer.at, self.lexer.line) = (lazy.end, lazy.end_line);
        self.advance()?;
        self.found.push(lazy.clone());
        Ok(Some(Function {
            name: lazy.name,
            params: Vec::new(),
            rest: None,
            body: Vec::new(),
            scope: Scope::default(),
            sort: lazy.sort,
            is_async: lazy.is_async,
            is_generator: lazy.is_generator,
            is_strict: lazy.is_strict,
            source: lazy.source,
            line: lazy.line,
            lazy: Some(lazy),
        }))
    }

    /// A partir dos parênteses.
    fn rest_of_function(&mut self, name: Key, sort: Sort, is_async: bool, is_generator: bool, start: usize) -> Parsed<Function> {
        if let Some(function) = self.skip_known(false)? {
            return Ok(Function { name, source: (start, function.source.1), ..function });
        }
        let line = self.token.line;
        let begin = Begin { at: self.token.start, line, is_arrow: false, mark: self.found.len(), eager: core::mem::take(&mut self.eager) };
        let old = self.mode;
        self.mode = Mode { is_async, is_generator, is_strict: old.is_strict, no_in: false };
        self.scopes.push(Live { is_function: true, ..Live::default() });
        self.expect("(")?;
        let mut params = Vec::new();
        let mut rest = None;
        while !self.eat(")")? {
            if self.eat("...")? {
                let pattern = self.pattern()?;
                self.declare_all(&pattern, Kind::Var);
                rest = Some(pattern);
            } else {
                let pattern = self.pattern()?;
                self.declare_all(&pattern, Kind::Var);
                let default = if self.eat("=")? { Some(self.named(&pattern)?) } else { None };
                params.push(Slot { pattern, default });
            }
            if !self.is(")") {
                self.expect(",")?;
            }
        }
        self.body(name, params, rest, sort, start, line, old, begin)
    }

    /// O corpo entre chavetas, com os parâmetros já lidos. No fim volta ao modo `old`.
    #[allow(clippy::too_many_arguments)]
    fn body(&mut self, name: Key, params: Vec<Slot>, rest: Option<Pattern>, sort: Sort, start: usize, line: u32, old: Mode, begin: Begin) -> Parsed<Function> {
        self.expect("{")?;
        self.mode.is_strict |= self.asks_strict();
        let body = self.lines()?;
        let source = (start, self.before);
        self.finish_function(name, params, rest, body, sort, source, line, old, begin)
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_function(
        &mut self, name: Key, params: Vec<Slot>, rest: Option<Pattern>, body: Vec<Line>, sort: Sort, source: (usize, usize), line: u32, old: Mode, begin: Begin,
    ) -> Parsed<Function> {
        let scope = self.leave_function(sort);
        let Mode { is_async, is_generator, is_strict, .. } = core::mem::replace(&mut self.mode, old);
        let is_later = !begin.eager && self.wanted != Some(begin.at) && self.withs.is_empty() && source.1 - source.0 >= SHORT;
        if !is_later {
            return Ok(Function { name, params, rest, body, scope, sort, is_async, is_generator, is_strict, source, line, lazy: None });
        }
        let lazy = Rc::new(Lazy {
            at: begin.at,
            at_line: begin.line,
            end: self.before,
            end_line: self.before_line,
            is_arrow: begin.is_arrow,
            outer_strict: old.is_strict,
            sort,
            is_async,
            is_generator,
            is_strict,
            name,
            source,
            line,
            params: params.len() as u32,
            length: params.iter().take_while(|slot| slot.default.is_none()).count() as u32,
            free: core::mem::take(&mut self.free),
            inner: self.found.split_off(begin.mark),
        });
        self.found.push(lazy.clone());
        let (params, body, scope) = (Vec::new(), Vec::new(), Scope::default());
        Ok(Function { name, params, rest: None, body, scope, sort, is_async, is_generator, is_strict, source, line, lazy: Some(lazy) })
    }

    /// O que vem a seguir a `=>`. O que se leu desde `seen` é da seta e não de onde ela está.
    fn arrow(&mut self, params: Vec<Expr>, is_async: bool, seen: usize, begin: Begin) -> Parsed<Expr> {
        let (line, start) = (self.token.line, begin.at);
        let begin = Begin { eager: core::mem::take(&mut self.eager), ..begin };
        self.expect("=>")?;
        let inner = self.scopes.last_mut().map_or(Vec::new(), |scope| scope.seen.split_off(seen));
        self.scopes.push(Live { is_function: true, seen: inner, ..Live::default() });
        let old = self.mode;
        self.mode = Mode { is_async, is_generator: false, ..old };
        let mut slots = Vec::new();
        let mut rest = None;
        for param in params {
            if let Expr::Spread(pattern) = param {
                rest = Some(self.to_pattern(*pattern)?);
            } else {
                slots.push(self.to_slot(param)?);
            }
        }
        slots.iter().for_each(|slot| self.declare_all(&slot.pattern, Kind::Var));
        rest.iter().for_each(|rest| self.declare_all(rest, Kind::Var));
        if self.is("{") {
            self.mode.no_in = false;
            return Ok(Expr::Function(Rc::new(self.body(names::EMPTY, slots, rest, Sort::Arrow, start, line, old, begin)?)));
        }
        let value = self.assignment()?;
        let body = Vec::from([Line { number: line, statement: Statement::Return(Some(value)) }]);
        let function = self.finish_function(names::EMPTY, slots, rest, body, Sort::Arrow, (start, self.before), line, old, begin)?;
        Ok(Expr::Function(Rc::new(function)))
    }

    fn property_name(&mut self) -> Parsed<Name> {
        let token = self.advance()?;
        Ok(match token.kind {
            lexer::Kind::Name(name) | lexer::Kind::Private(name) => Name::Fixed(name),
            lexer::Kind::Text => Name::Fixed(self.names.key(&token.text.unwrap_or_else(|| Text::from("")))),
            lexer::Kind::Number(number) if number >= 0.0 && number < 2147483648.0 && f64::from(number as u32) == number => Name::Fixed(Key::at(number as u32)),
            lexer::Kind::Number(number) => Name::Worked(Expr::Number(number)),
            lexer::Kind::Sign("[") => {
                let old = core::mem::replace(&mut self.mode.no_in, false);
                let value = self.assignment()?;
                self.mode.no_in = old;
                self.expect("]")?;
                Name::Worked(value)
            }
            _ => return self.unexpected(),
        })
    }

    /// Se isto é `get`, `static` ou `async` à frente de um nome, e não o próprio nome.
    fn is_prefix(&mut self, key: Key) -> Parsed<bool> {
        if !self.is_word(key) {
            return Ok(false);
        }
        let next = self.peek()?;
        let is_name = !matches!(next.kind, lexer::Kind::Sign("(" | "=" | ";" | "}" | "," | ":") | lexer::Kind::End);
        Ok(is_name && !(key == names::ASYNC && next.after_line))
    }

    fn method(&mut self, name: &Name, sort: Sort, is_async: bool, is_generator: bool, start: usize) -> Parsed<Function> {
        let own = if let Name::Fixed(name) = name { *name } else { names::EMPTY };
        self.rest_of_function(own, sort, is_async, is_generator, start)
    }

    fn object(&mut self) -> Parsed<Expr> {
        self.expect("{")?;
        let old = core::mem::replace(&mut self.mode.no_in, false);
        let mut all = Vec::new();
        while !self.eat("}")? {
            all.push(self.property()?);
            if !self.is("}") {
                self.expect(",")?;
            }
        }
        self.mode.no_in = old;
        Ok(Expr::Object(all))
    }

    fn property(&mut self) -> Parsed<Property> {
        let start = self.token.start;
        if self.eat("...")? {
            return Ok(Property { name: Name::Fixed(names::EMPTY), role: Role::Spread, value: self.assignment()?, is_method: false });
        }
        let is_async = self.is_prefix(names::ASYNC)?;
        if is_async {
            self.advance()?;
        }
        let is_generator = self.eat("*")?;
        let mut role = Role::Value;
        for (word, other) in [(names::GET, Role::Getter), (names::SET, Role::Setter)] {
            if !is_async && !is_generator && role == Role::Value && self.is_prefix(word)? {
                self.advance()?;
                role = other;
            }
        }
        let own = if let lexer::Kind::Name(name) = self.token.kind { Some(name) } else { None };
        let name = self.property_name()?;
        if self.is("(") || role != Role::Value || is_async || is_generator {
            let function = self.method(&name, Sort::Method, is_async, is_generator, start)?;
            return Ok(Property { name, role, value: Expr::Function(Rc::new(function)), is_method: true });
        }
        if self.eat(":")? {
            let value = self.assignment()?;
            let value = if let Name::Fixed(name) = name { baptise(value, name) } else { value };
            return Ok(Property { name, role, value, is_method: false });
        }
        let Some(own) = own.filter(|own| !is_reserved(*own)) else { return self.unexpected() };
        self.see(own);
        if self.eat("=")? {
            let value = baptise(self.assignment()?, own);
            return Ok(Property { name, role: Role::Default, value, is_method: false });
        }
        Ok(Property { name, role, value: Expr::Name(own), is_method: false })
    }

    /// Uma função que ninguém escreveu, para os campos de uma classe.
    fn field_function(&mut self, body: Vec<Line>, line: u32, scope: Scope) -> Option<Rc<Function>> {
        (!body.is_empty()).then(|| {
            Rc::new(Function {
                name: names::EMPTY,
                params: Vec::new(),
                rest: None,
                body,
                scope,
                sort: Sort::Method,
                is_async: false,
                is_generator: false,
                is_strict: true,
                source: (0, 0),
                line,
                lazy: None,
            })
        })
    }

    fn class(&mut self) -> Parsed<Class> {
        let (start, line) = (self.token.start, self.token.line);
        self.advance()?;
        let was_strict = core::mem::replace(&mut self.mode.is_strict, true);
        self.enter();
        let mut name = None;
        if let lexer::Kind::Name(found) = self.token.kind {
            if found != names::EXTENDS {
                self.advance()?;
                self.declare(found, Kind::Const);
                name = Some(found);
            }
        }
        let parent = if self.eat_word(names::EXTENDS)? { Some(self.postfix()?) } else { None };
        self.expect("{")?;
        let mut constructor = None;
        let mut members = Vec::new();
        let mut privates = Vec::new();
        let mut field_names: Vec<(Key, Expr)> = Vec::new();
        let mut has_private_methods = false;
        let (mut fields, mut static_fields) = (Vec::new(), Vec::new());
        // Os campos correm como se estivessem dentro de um método.
        let live = || Live { is_function: true, ..Live::default() };
        let (mut own_scope, mut static_scope) = (live(), live());
        while !self.eat("}")? {
            if self.eat(";")? {
                continue;
            }
            let start = self.token.start;
            let number = self.token.line;
            let is_static = self.is_prefix(names::STATIC)?;
            if is_static {
                self.advance()?;
                if self.is("{") {
                    self.scopes.push(core::mem::replace(&mut static_scope, live()));
                    let old = core::mem::replace(&mut self.mode, Mode { is_strict: true, ..Mode::default() });
                    static_fields.push(self.block()?);
                    self.mode = old;
                    static_scope = self.scopes.pop().unwrap_or_default();
                    continue;
                }
            }
            let is_async = self.is_prefix(names::ASYNC)?;
            if is_async {
                self.advance()?;
            }
            let is_generator = self.eat("*")?;
            let mut role = Role::Value;
            for (word, other) in [(names::GET, Role::Getter), (names::SET, Role::Setter)] {
                if !is_async && !is_generator && role == Role::Value && self.is_prefix(word)? {
                    self.advance()?;
                    role = other;
                }
            }
            let is_own = matches!(self.token.kind, lexer::Kind::Name(names::CONSTRUCTOR) | lexer::Kind::Text) && !is_static;
            let private = match self.token.kind {
                lexer::Kind::Private(key) => Some(key),
                _ => None,
            };
            let mut name = self.property_name()?;
            if let Some(key) = private {
                // `get #a` e `set #a` são o mesmo nome.
                if !privates.contains(&key) {
                    privates.push(key);
                    self.declare(key, Kind::Const);
                }
            }
            if self.is("(") {
                let is_constructor = is_own && role == Role::Value && matches!(name, Name::Fixed(names::CONSTRUCTOR));
                let sort = match is_constructor {
                    true if parent.is_some() => Sort::Derived,
                    true => Sort::Constructor,
                    false => Sort::Method,
                };
                let function = Rc::new(self.method(&name, sort, is_async, is_generator, start)?);
                if let Some(key) = private {
                    has_private_methods |= !is_static;
                    name = Name::Worked(self.private(key));
                }
                if is_constructor {
                    constructor = Some(function);
                } else {
                    members.push(Member::Method { name, role, is_static, function });
                }
                continue;
            }
            // Um campo: `nome = valor`, que se faz para cada objeto.
            let mut worked = None;
            if private.is_none() {
                if let Name::Worked(value) = name {
                    let key = self.names.intern_ascii(&alloc::format!("%field{}", field_names.len()));
                    self.declare(key, Kind::Const);
                    field_names.push((key, value));
                    worked = Some(key);
                    name = Name::Fixed(key);
                }
            }
            let scope = if is_static { &mut static_scope } else { &mut own_scope };
            self.scopes.push(core::mem::replace(scope, live()));
            self.see(names::THIS);
            let old = core::mem::replace(&mut self.mode, Mode { is_strict: true, ..Mode::default() });
            let value = if self.eat("=")? { self.assignment()? } else { Expr::Unary("void", Box::new(Expr::Null)) };
            self.mode = old;
            self.semicolon()?;
            let value = match name {
                Name::Fixed(name) if worked.is_none() => baptise(value, name),
                _ => value,
            };
            if let Some(key) = private.or(worked) {
                name = Name::Worked(self.private(key));
            }
            let property = Property { name, role: Role::Value, value, is_method: false };
            let define = Expr::Call(Box::new(Expr::Name(names::FIELDS)), Vec::from([Expr::Object(Vec::from([property]))]), false, number);
            let line = Line { number, statement: Statement::Expr(define) };
            let scope = self.scopes.pop().unwrap_or_default();
            if is_static {
                static_fields.push(line);
                static_scope = scope;
            } else {
                fields.push(line);
                own_scope = scope;
            }
        }
        let source = (start, self.before);
        self.scopes.push(own_scope);
        let scope = self.leave_function(Sort::Method);
        // Os métodos privados entram em cada objeto quando entram os campos, haja campos ou não.
        if has_private_methods && fields.is_empty() {
            fields.push(Line { number: line, statement: Statement::Expr(Expr::Number(0.0)) });
        }
        let fields = self.field_function(fields, line, scope);
        self.scopes.push(static_scope);
        let scope = self.leave_function(Sort::Method);
        let static_fields = self.field_function(static_fields, line, scope);
        let scope = self.leave();
        self.mode.is_strict = was_strict;
        Ok(Class { name, parent, constructor, members, privates, field_names, fields, static_fields, scope, source })
    }

    // Os padrões.

    /// Um padrão com nomes novos.
    fn pattern(&mut self) -> Parsed<Pattern> {
        let value = match self.token.kind {
            lexer::Kind::Name(name) if !is_reserved(name) => {
                self.advance()?;
                return Ok(Pattern::Name(name));
            }
            lexer::Kind::Sign("[") => self.array()?,
            lexer::Kind::Sign("{") => self.object()?,
            _ => return self.unexpected(),
        };
        self.to_pattern(value)
    }

    fn to_slot(&mut self, value: Expr) -> Parsed<Slot> {
        Ok(match value {
            Expr::Assign(pattern, default) => Slot { pattern: *pattern, default: Some(*default) },
            value => Slot { pattern: self.to_pattern(value)?, default: None },
        })
    }

    /// Afinal isto não era um valor, era o sítio onde guardar um.
    fn to_pattern(&mut self, value: Expr) -> Parsed<Pattern> {
        Ok(match value {
            Expr::Name(name) => Pattern::Name(name),
            Expr::Member(_, _, false) | Expr::Index(_, _, false) | Expr::SuperMember(_) => Pattern::Place(value),
            Expr::Parenthesised(value) if !matches!(*value, Expr::Object(_) | Expr::Array(_)) => self.to_pattern(*value)?,
            Expr::Array(items) => {
                let mut slots = Vec::new();
                let mut rest = None;
                for item in items {
                    match item {
                        Expr::Hole => slots.push(None),
                        Expr::Spread(pattern) => rest = Some(Box::new(self.to_pattern(*pattern)?)),
                        item => slots.push(Some(self.to_slot(item)?)),
                    }
                }
                Pattern::Array(slots, rest)
            }
            Expr::Object(properties) => {
                let mut slots = Vec::new();
                let mut rest = None;
                for Property { name, role, value, .. } in properties {
                    match (role, &name) {
                        (Role::Spread, _) => rest = Some(Box::new(self.to_pattern(value)?)),
                        (Role::Default, Name::Fixed(own)) => slots.push((Name::Fixed(*own), Slot { pattern: Pattern::Name(*own), default: Some(value) })),
                        (Role::Value, _) => slots.push((name, self.to_slot(value)?)),
                        _ => return self.error("Invalid destructuring assignment target"),
                    }
                }
                Pattern::Object(slots, rest)
            }
            _ => return self.error("Invalid left-hand side in assignment"),
        })
    }

    // Os valores.

    fn expression(&mut self) -> Parsed<Expr> {
        let first = self.assignment()?;
        if !self.is(",") {
            return Ok(first);
        }
        let mut all = Vec::from([first]);
        while self.eat(",")? {
            all.push(self.assignment()?);
        }
        Ok(Expr::Sequence(all))
    }

    fn assignment(&mut self) -> Parsed<Expr> {
        self.deeper(Self::assignment_inside)
    }

    fn assignment_inside(&mut self) -> Parsed<Expr> {
        if let Some(function) = self.skip_known(true)? {
            return Ok(Expr::Function(Rc::new(function)));
        }
        let begin = Begin { at: self.token.start, line: self.token.line, is_arrow: true, mark: self.found.len(), eager: false };
        let seen = self.scopes.last().map_or(0, |scope| scope.seen.len());
        if self.mode.is_generator && self.is_word(names::YIELD) {
            self.advance()?;
            let ends = self.token.after_line || matches!(self.token.kind, lexer::Kind::Sign(")" | "]" | "}" | "," | ";" | ":") | lexer::Kind::End);
            if ends || self.is_word(names::IN) || self.is_word(names::OF) {
                return Ok(Expr::Yield(None));
            }
            let is_all = self.eat("*")?;
            let value = Box::new(self.assignment()?);
            return Ok(if is_all { Expr::YieldAll(value) } else { Expr::Yield(Some(value)) });
        }
        // `async x => ...` e `async (x) => ...`
        if self.is_word(names::ASYNC) {
            let next = self.peek()?;
            if let (lexer::Kind::Name(name), false) = (&next.kind, next.after_line) {
                if *name != names::FUNCTION && !is_reserved(*name) && *name != names::OF {
                    let name = *name;
                    self.advance()?;
                    self.advance()?;
                    return self.arrow(Vec::from([Expr::Name(name)]), true, seen, begin);
                }
            }
        }
        let left = self.conditional()?;
        if self.is("=>") && !self.token.after_line {
            let (params, is_async) = match left {
                Expr::Name(name) => (Vec::from([Expr::Name(name)]), false),
                Expr::Parenthesised(inside) => match *inside {
                    Expr::Sequence(all) => (all, false),
                    Expr::Hole => (Vec::new(), false),
                    one => (Vec::from([one]), false),
                },
                Expr::Call(callee, params, false, _) if matches!(*callee, Expr::Name(names::ASYNC)) => (params, true),
                _ => return self.unexpected(),
            };
            return self.arrow(params, is_async, seen, begin);
        }
        let lexer::Kind::Sign(sign) = self.token.kind else { return Ok(left) };
        if sign == "=" {
            let pattern = self.to_pattern(left)?;
            self.advance()?;
            let value = self.named(&pattern)?;
            return Ok(Expr::Assign(Box::new(pattern), Box::new(value)));
        }
        let Some(operator) = sign.strip_suffix('=').filter(|operator| !operator.is_empty() && !matches!(sign, "==" | "!=" | "===" | "!==" | "<=" | ">=")) else {
            return Ok(left);
        };
        if !matches!(left, Expr::Name(_) | Expr::Member(_, _, false) | Expr::Index(_, _, false) | Expr::SuperMember(_)) {
            return self.error("Invalid left-hand side in assignment");
        }
        self.advance()?;
        let value = self.assignment()?;
        let value = if let (Expr::Name(name), "&&" | "||" | "??") = (&left, operator) { baptise(value, *name) } else { value };
        Ok(Expr::AssignWith(operator, Box::new(left), Box::new(value)))
    }

    fn conditional(&mut self) -> Parsed<Expr> {
        let test = self.binary(0)?;
        if !self.eat("?")? {
            return Ok(test);
        }
        let old = core::mem::replace(&mut self.mode.no_in, false);
        let yes = self.assignment()?;
        self.mode.no_in = old;
        self.expect(":")?;
        let no = self.assignment()?;
        Ok(Expr::Conditional(Box::new(test), Box::new(yes), Box::new(no)))
    }

    /// Sinais mais fortes do que `least`.
    fn binary(&mut self, least: u8) -> Parsed<Expr> {
        let mut left = if let lexer::Kind::Private(name) = self.token.kind {
            self.advance()?;
            if !self.eat_word(names::IN)? {
                return self.unexpected();
            }
            self.see(name);
            Expr::HasPrivate(name, Box::new(self.binary(8)?))
        } else {
            self.unary()?
        };
        loop {
            let sign = match self.token.kind {
                lexer::Kind::Sign(sign) => sign,
                lexer::Kind::Name(names::IN) if !self.mode.no_in => "in",
                lexer::Kind::Name(names::INSTANCEOF) => "instanceof",
                _ => return Ok(left),
            };
            let force = strength(sign);
            if force <= least {
                return Ok(left);
            }
            self.advance()?;
            // `2 ** 3 ** 2` começa pela direita.
            let right = self.deeper(|parser| parser.binary(if sign == "**" { force - 1 } else { force }))?;
            left = match sign {
                "&&" | "||" | "??" => Expr::Logical(sign, Box::new(left), Box::new(right)),
                _ => Expr::Binary(sign, Box::new(left), Box::new(right)),
            };
        }
    }

    fn unary(&mut self) -> Parsed<Expr> {
        let sign = match self.token.kind {
            lexer::Kind::Sign(sign @ ("!" | "-" | "+" | "~")) => sign,
            lexer::Kind::Sign(sign @ ("++" | "--")) => {
                self.advance()?;
                let target = self.deeper(Self::unary)?;
                return self.update(sign, true, target);
            }
            lexer::Kind::Name(names::TYPEOF) => "typeof",
            lexer::Kind::Name(names::VOID) => "void",
            lexer::Kind::Name(names::DELETE) => {
                self.advance()?;
                return Ok(Expr::Delete(Box::new(self.deeper(Self::unary)?)));
            }
            lexer::Kind::Name(names::AWAIT) if self.mode.is_async => {
                self.advance()?;
                return Ok(Expr::Await(Box::new(self.deeper(Self::unary)?)));
            }
            _ => {
                let value = self.postfix()?;
                if let (lexer::Kind::Sign(sign @ ("++" | "--")), false) = (&self.token.kind, self.token.after_line) {
                    let sign = *sign;
                    self.advance()?;
                    return self.update(sign, false, value);
                }
                return Ok(value);
            }
        };
        self.advance()?;
        self.eager |= sign == "!" && self.is_word(names::FUNCTION);
        let value = self.deeper(Self::unary)?;
        Ok(match (sign, value) {
            ("-", Expr::Number(number)) => Expr::Number(-number),
            (sign, value) => Expr::Unary(sign, Box::new(value)),
        })
    }

    fn update(&mut self, sign: &'static str, is_prefix: bool, target: Expr) -> Parsed<Expr> {
        let target = if let Expr::Parenthesised(inside) = target { *inside } else { target };
        if !matches!(target, Expr::Name(_) | Expr::Member(_, _, false) | Expr::Index(_, _, false) | Expr::SuperMember(_)) {
            return self.error("Invalid left-hand side expression in postfix operation");
        }
        Ok(Expr::Update { sign, is_prefix, target: Box::new(target) })
    }

    fn arguments(&mut self) -> Parsed<Vec<Expr>> {
        self.expect("(")?;
        let old = core::mem::replace(&mut self.mode.no_in, false);
        let mut all = Vec::new();
        while !self.eat(")")? {
            all.push(if self.eat("...")? { Expr::Spread(Box::new(self.assignment()?)) } else { self.assignment()? });
            if !self.is(")") {
                self.expect(",")?;
            }
        }
        self.mode.no_in = old;
        Ok(all)
    }

    /// Um valor com tudo o que vem agarrado: `.a`, `[b]`, `(c)`.
    fn postfix(&mut self) -> Parsed<Expr> {
        let line = self.token.line;
        let mut value = if self.is_word(names::NEW) { self.new_expression()? } else { self.primary()? };
        let mut is_chain = false;
        loop {
            value = match self.token.kind {
                lexer::Kind::Sign(".") => {
                    self.advance()?;
                    match self.advance()?.kind {
                        lexer::Kind::Name(name) => Expr::Member(Box::new(value), name, false),
                        lexer::Kind::Private(name) => Expr::Index(Box::new(value), Box::new(self.private(name)), false),
                        _ => return self.unexpected(),
                    }
                }
                lexer::Kind::Sign("?.") => {
                    self.advance()?;
                    is_chain = true;
                    match self.token.kind {
                        lexer::Kind::Sign("(") => Expr::Call(Box::new(value), self.arguments()?, true, line),
                        lexer::Kind::Sign("[") => Expr::Index(Box::new(value), Box::new(self.index()?), true),
                        lexer::Kind::Name(name) => {
                            self.advance()?;
                            Expr::Member(Box::new(value), name, true)
                        }
                        lexer::Kind::Private(name) => {
                            self.advance()?;
                            Expr::Index(Box::new(value), Box::new(self.private(name)), true)
                        }
                        _ => return self.unexpected(),
                    }
                }
                lexer::Kind::Sign("[") => Expr::Index(Box::new(value), Box::new(self.index()?), false),
                lexer::Kind::Sign("(") => {
                    let line = self.token.line;
                    Expr::Call(Box::new(value), self.arguments()?, false, line)
                }
                lexer::Kind::Template => Expr::Tagged(Box::new(value), self.template()?),
                _ => return Ok(if is_chain { Expr::Chain(Box::new(value)) } else { value }),
            };
        }
    }

    /// `[b]`
    fn index(&mut self) -> Parsed<Expr> {
        self.expect("[")?;
        let old = core::mem::replace(&mut self.mode.no_in, false);
        let value = self.expression()?;
        self.mode.no_in = old;
        self.expect("]")?;
        Ok(value)
    }

    fn new_expression(&mut self) -> Parsed<Expr> {
        let line = self.token.line;
        self.advance()?;
        if self.eat(".")? {
            self.advance()?;
            self.see(names::TARGET);
            return Ok(Expr::Name(names::TARGET));
        }
        let mut callee = if self.is_word(names::NEW) { self.deeper(Self::new_expression)? } else { self.primary()? };
        loop {
            callee = match self.token.kind {
                lexer::Kind::Sign(".") => {
                    self.advance()?;
                    match self.advance()?.kind {
                        lexer::Kind::Name(name) => Expr::Member(Box::new(callee), name, false),
                        lexer::Kind::Private(name) => Expr::Index(Box::new(callee), Box::new(self.private(name)), false),
                        _ => return self.unexpected(),
                    }
                }
                lexer::Kind::Sign("[") => Expr::Index(Box::new(callee), Box::new(self.index()?), false),
                _ => break,
            };
        }
        let arguments = if self.is("(") { self.arguments()? } else { Vec::new() };
        Ok(Expr::New(Box::new(callee), arguments, line))
    }

    /// Um modelo entre `` ` ``: a palavra atual é o princípio dele.
    fn template(&mut self) -> Parsed<Template> {
        let mut template = Template { parts: Vec::new(), values: Vec::new() };
        loop {
            let line = self.lexer.line;
            let (text, raw, is_last) = self.lexer.template().map_err(|text| Mistake { text, line })?;
            template.parts.push((text, raw));
            self.advance()?;
            if is_last {
                return Ok(template);
            }
            let old = core::mem::replace(&mut self.mode.no_in, false);
            template.values.push(self.expression()?);
            self.mode.no_in = old;
            if !self.is("}") {
                return self.unexpected();
            }
            self.lexer.at = self.token.start + 1;
            self.lexer.line = self.token.line;
        }
    }

    fn array(&mut self) -> Parsed<Expr> {
        self.expect("[")?;
        let old = core::mem::replace(&mut self.mode.no_in, false);
        let mut all = Vec::new();
        while !self.eat("]")? {
            if self.eat(",")? {
                all.push(Expr::Hole);
                continue;
            }
            all.push(if self.eat("...")? { Expr::Spread(Box::new(self.assignment()?)) } else { self.assignment()? });
            if !self.is("]") {
                self.expect(",")?;
            }
        }
        self.mode.no_in = old;
        Ok(Expr::Array(all))
    }

    /// `( ... )`, que ainda pode ser o princípio de uma seta.
    fn parenthesised(&mut self) -> Parsed<Expr> {
        self.expect("(")?;
        self.eager |= matches!(self.token.kind, lexer::Kind::Name(names::FUNCTION) | lexer::Kind::Sign("("));
        let old = core::mem::replace(&mut self.mode.no_in, false);
        let mut all = Vec::new();
        let mut only_arrow = self.is(")");
        while !self.is(")") {
            if self.eat("...")? {
                let pattern = self.pattern_value()?;
                all.push(Expr::Spread(Box::new(pattern)));
                only_arrow = true;
            } else {
                all.push(self.assignment()?);
            }
            if !self.eat(",")? {
                break;
            }
            only_arrow |= self.is(")");
        }
        self.expect(")")?;
        self.mode.no_in = old;
        if only_arrow && !self.is("=>") {
            return self.unexpected();
        }
        let inside = match all.len() {
            0 => Expr::Hole,
            1 => all.remove(0),
            _ => Expr::Sequence(all),
        };
        Ok(Expr::Parenthesised(Box::new(inside)))
    }

    /// Um padrão, ainda por perceber.
    fn pattern_value(&mut self) -> Parsed<Expr> {
        match self.token.kind {
            lexer::Kind::Sign("[") => self.array(),
            lexer::Kind::Sign("{") => self.object(),
            lexer::Kind::Name(name) => {
                self.advance()?;
                Ok(Expr::Name(name))
            }
            _ => self.unexpected(),
        }
    }

    fn primary(&mut self) -> Parsed<Expr> {
        match self.token.kind {
            lexer::Kind::BigInt(ref big) => {
                let big = big.clone();
                self.advance()?;
                Ok(Expr::BigInt(big))
            }
            lexer::Kind::Number(number) => {
                self.advance()?;
                Ok(Expr::Number(number))
            }
            lexer::Kind::Text => {
                let text = self.advance()?.text;
                Ok(Expr::Text(text.unwrap_or_else(|| Text::from(""))))
            }
            lexer::Kind::Template => Ok(Expr::Template(self.template()?)),
            lexer::Kind::Sign("(") => self.parenthesised(),
            lexer::Kind::Sign("[") => self.array(),
            lexer::Kind::Sign("{") => self.object(),
            lexer::Kind::Sign("/" | "/=") => {
                let (start, line) = (self.token.start, self.token.line);
                let (pattern, flags) = self.lexer.regex(start).map_err(|text| Mistake { text, line })?;
                self.advance()?;
                Ok(Expr::Regex(pattern, flags))
            }
            lexer::Kind::Name(name) => self.word(name),
            _ => self.unexpected(),
        }
    }

    fn word(&mut self, name: Key) -> Parsed<Expr> {
        match name {
            names::FUNCTION => return Ok(Expr::Function(Rc::new(self.named_function(false)?))),
            names::ASYNC if matches!(self.peek()?, Token { kind: lexer::Kind::Name(names::FUNCTION), after_line: false, .. }) => {
                self.advance()?;
                return Ok(Expr::Function(Rc::new(self.named_function(true)?)));
            }
            names::CLASS => return Ok(Expr::Class(Box::new(self.class()?))),
            names::SUPER => {
                let line = self.token.line;
                self.advance()?;
                self.see(names::THIS);
                if self.is("(") {
                    [names::ACTIVE, names::TARGET].into_iter().for_each(|key| self.see(key));
                    return Ok(Expr::SuperCall(self.arguments()?, line));
                }
                self.see(names::HOME);
                let name = if self.is("[") {
                    Name::Worked(self.index()?)
                } else {
                    self.expect(".")?;
                    Name::Fixed(self.any_name()?)
                };
                return Ok(Expr::SuperMember(Box::new(name)));
            }
            names::IMPORT => {
                self.advance()?;
                if self.eat(".")? {
                    self.advance()?;
                    return Ok(Expr::ImportMeta);
                }
                let mut arguments = self.arguments()?;
                return if arguments.is_empty() { self.unexpected() } else { Ok(Expr::Import(Box::new(arguments.remove(0)))) };
            }
            _ if is_reserved(name) && !matches!(name, names::NULL | names::TRUE | names::FALSE) => return self.unexpected(),
            _ => {}
        }
        self.advance()?;
        Ok(match name {
            names::NULL => Expr::Null,
            names::TRUE => Expr::True,
            names::FALSE => Expr::False,
            name => {
                self.see(name);
                Expr::Name(name)
            }
        })
    }

    /// Uma função no meio de um valor: se tiver nome, só se vê lá dentro.
    fn named_function(&mut self, is_async: bool) -> Parsed<Function> {
        self.enter();
        let mut function = self.function(is_async, false)?;
        let name = function.name;
        // Quem se chama a si própria encontra-se numa variável como as outras.
        let calls_itself = name != names::EMPTY && self.scopes.last().is_some_and(|scope| scope.seen.iter().any(|(key, _)| *key == name));
        if calls_itself {
            if let Some(scope) = self.scopes.last_mut() {
                scope.seen.retain(|(key, _)| *key != name);
            }
            function.scope.names.push(Declared { key: name, kind: Kind::Itself, captured: true });
        }
        self.leave();
        Ok(function)
    }
}

/// Dá este nome a uma função que não o tem.
fn baptise(value: Expr, name: Key) -> Expr {
    match value {
        Expr::Function(function) if function.name == names::EMPTY => match Rc::try_unwrap(function) {
            Ok(function) => Expr::Function(Rc::new(Function { name, ..function })),
            Err(function) => Expr::Function(function),
        },
        Expr::Class(mut class) if class.name.is_none() => {
            class.name = Some(name);
            Expr::Class(class)
        }
        value => value,
    }
}
