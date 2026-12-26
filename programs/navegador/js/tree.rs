//! Um programa já percebido, antes de se fazer dele instruções.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;

use super::names::Key;
use super::text::Text;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Var,
    Let,
    Const,
    /// Um nome que vem de outro módulo: a variável tem o módulo, e isto é o nome lá dentro.
    /// `None` é o módulo inteiro.
    Import(Option<Key>),
    /// O nome de uma função no meio de um valor: é ela própria.
    Itself,
}

#[derive(Clone, Copy, Debug)]
pub struct Declared {
    pub key: Key,
    pub kind: Kind,
    /// Há uma função lá dentro que a usa: tem de viver mais do que quem a fez.
    pub captured: bool,
}

/// Os nomes feitos num bloco.
#[derive(Default)]
pub struct Scope {
    pub names: Vec<Declared>,
}

pub enum Name {
    Fixed(Key),
    Worked(Expr),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Value,
    Getter,
    Setter,
    /// `...coisa`
    Spread,
    /// `{ a = 1 }`, que só existe quando afinal era um padrão.
    Default,
}

pub struct Property {
    pub name: Name,
    pub role: Role,
    pub value: Expr,
    pub is_method: bool,
}

pub enum Member {
    Method { name: Name, role: Role, is_static: bool, function: Rc<Function> },
}

pub struct Class {
    pub name: Option<Key>,
    pub parent: Option<Expr>,
    pub constructor: Option<Rc<Function>>,
    pub members: Vec<Member>,
    /// Os nomes privados que a classe declara, cada um uma variável dela.
    pub privates: Vec<Key>,
    /// Os nomes entre `[ ]` dos campos: fazem-se uma vez, com a classe, e ficam em variáveis dela.
    pub field_names: Vec<(Key, Expr)>,
    /// Uma função que põe os campos em cada objeto novo, e outra que os põe na própria classe.
    pub fields: Option<Rc<Function>>,
    pub static_fields: Option<Rc<Function>>,
    pub scope: Scope,
    pub source: (usize, usize),
}

pub struct Template {
    /// Cada bocado como se percebe e como está escrito.
    pub parts: Vec<(Option<Text>, Text)>,
    pub values: Vec<Expr>,
}

pub enum Expr {
    Number(f64),
    BigInt(alloc::rc::Rc<super::bigint::Big>),
    Text(Text),
    Regex(Text, Text),
    Template(Template),
    Tagged(Box<Expr>, Template),
    Name(Key),
    Null,
    True,
    False,
    /// Um lugar vazio numa lista.
    Hole,
    Array(Vec<Expr>),
    Object(Vec<Property>),
    Function(Rc<Function>),
    Class(Box<Class>),
    Unary(&'static str, Box<Expr>),
    Delete(Box<Expr>),
    Update { sign: &'static str, is_prefix: bool, target: Box<Expr> },
    Binary(&'static str, Box<Expr>, Box<Expr>),
    /// `#a in b`
    HasPrivate(Key, Box<Expr>),
    Logical(&'static str, Box<Expr>, Box<Expr>),
    Assign(Box<Pattern>, Box<Expr>),
    /// `a += b`, com o sinal sem o igual.
    AssignWith(&'static str, Box<Expr>, Box<Expr>),
    Conditional(Box<Expr>, Box<Expr>, Box<Expr>),
    /// O último diz se é com `?.`, e o número é a linha.
    Call(Box<Expr>, Vec<Expr>, bool, u32),
    New(Box<Expr>, Vec<Expr>, u32),
    Member(Box<Expr>, Key, bool),
    Index(Box<Expr>, Box<Expr>, bool),
    /// Até onde se salta quando um `?.` não encontra nada.
    Chain(Box<Expr>),
    SuperCall(Vec<Expr>, u32),
    SuperMember(Box<Name>),
    Sequence(Vec<Expr>),
    Spread(Box<Expr>),
    Yield(Option<Box<Expr>>),
    YieldAll(Box<Expr>),
    Await(Box<Expr>),
    Import(Box<Expr>),
    ImportMeta,
    /// Entre parênteses: `(a, b)` ainda pode ser o princípio de uma seta.
    Parenthesised(Box<Expr>),
}

pub struct Slot {
    pub pattern: Pattern,
    pub default: Option<Expr>,
}

/// Onde se guarda um valor.
pub enum Pattern {
    Name(Key),
    /// `a.b` ou `a[b]`
    Place(Expr),
    Object(Vec<(Name, Slot)>, Option<Box<Pattern>>),
    Array(Vec<Option<Slot>>, Option<Box<Pattern>>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sort {
    Normal,
    Arrow,
    Method,
    Constructor,
    /// O de uma classe que estende outra: `this` só existe depois do `super()`.
    Derived,
}

pub struct Function {
    pub name: Key,
    pub params: Vec<Slot>,
    pub rest: Option<Pattern>,
    pub body: Vec<Line>,
    pub scope: Scope,
    pub sort: Sort,
    pub is_async: bool,
    pub is_generator: bool,
    pub is_strict: bool,
    /// De onde até onde vai no programa.
    pub source: (usize, usize),
    pub line: u32,
    /// Só se percebeu por alto: o corpo lê-se outra vez quando a chamarem.
    pub lazy: Option<Rc<Lazy>>,
}

/// O que se guarda de uma função que só se compila quando for chamada.
pub struct Lazy {
    /// Onde se começa a ler outra vez: nas setas é o princípio delas, nas outras o `(`.
    pub at: usize,
    pub at_line: u32,
    pub end: usize,
    pub end_line: u32,
    pub is_arrow: bool,
    pub outer_strict: bool,
    pub sort: Sort,
    pub is_async: bool,
    pub is_generator: bool,
    pub is_strict: bool,
    pub name: Key,
    pub source: (usize, usize),
    pub line: u32,
    pub params: u32,
    pub length: u32,
    /// Os nomes de fora que usa.
    pub free: Vec<Key>,
    /// As que ficam lá dentro, por ordem, para as saltar ao ler outra vez.
    pub inner: Vec<Rc<Lazy>>,
}

pub struct Line {
    pub number: u32,
    pub statement: Statement,
}

pub struct Case {
    /// `None` é o `default`.
    pub test: Option<Expr>,
    pub body: Vec<Line>,
}

pub enum Statement {
    Nothing,
    Expr(Expr),
    Declare(Kind, Vec<(Pattern, Option<Expr>)>),
    Function(Rc<Function>),
    Class(Key, Box<Class>),
    Return(Option<Expr>),
    If(Expr, Box<Line>, Option<Box<Line>>),
    For { scope: Scope, start: Option<Box<Line>>, test: Option<Expr>, step: Option<Expr>, body: Box<Line> },
    /// O objeto fica numa variável escondida, a única do bloco.
    With(Expr, Scope, Box<Line>),
    /// `for (... in ...)` e `for (... of ...)`.
    Each { scope: Scope, kind: Option<Kind>, pattern: Pattern, what: Each, source: Expr, body: Box<Line> },
    While(Expr, Box<Line>),
    DoWhile(Box<Line>, Expr),
    Break(Option<Key>),
    Continue(Option<Key>),
    Throw(Expr),
    Try { body: Box<Line>, catch: Option<(Scope, Option<Pattern>, Box<Line>)>, finally: Option<Box<Line>> },
    Switch(Expr, Scope, Vec<Case>),
    Labelled(Key, Box<Line>),
    Block(Scope, Vec<Line>),
    ExportDefault(Expr),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Each {
    In,
    Of,
    /// `for await`
    Awaited,
}

/// O que um módulo dá aos outros.
pub enum Export {
    /// Uma variável deste, e o nome por que os outros a conhecem.
    Own { local: Key, name: Key },
    /// Um nome que vem de outro módulo. `None` é ele todo.
    From { module: usize, theirs: Option<Key>, name: Key },
    All { module: usize },
}

#[derive(Default)]
pub struct Links {
    /// De que módulos precisa.
    pub modules: Vec<Text>,
    /// Que variáveis ficam com que módulos.
    pub imports: Vec<(Key, usize)>,
    pub exports: Vec<Export>,
}

pub struct Program {
    pub function: Rc<Function>,
    pub links: Links,
}
