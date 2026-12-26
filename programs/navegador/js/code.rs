//! As instruções em que um programa se transforma.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::OnceCell;

use super::bigint::Big;
use super::names::Key;
use super::text::Text;
use super::tree::{Kind, Lazy, Sort};

/// Uma instrução. As contas fazem-se numa pilha: `[a, b]` quer dizer que `b` está em cima.
/// Os números são variáveis da função, posições no programa ou nomes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Undefined,
    Null,
    True,
    False,
    Empty,
    Small(i32),
    Constant(u32),
    Regex(u32),
    Pop,
    Dup,
    /// `[a, b]` fica `[a, b, a, b]`.
    DupTwo,
    Swap,
    /// `[a, b, c]` fica `[c, a, b]`.
    Under,
    /// `[a, b, c, d]` fica `[d, a, b, c]`.
    UnderThree,

    // Pares frequentes feitos de uma vez. Só se troca a primeira instrução: a segunda fica onde
    // está, para se ler o que ela traz e para quem salte para lá.
    /// `Local` e `Member`.
    LocalMember(u32),
    /// Dois `Local`.
    LocalLocal(u32),
    /// `Small` ou `Constant` e `Case`.
    SmallCase(i32),
    ConstantCase(u32),
    /// Uma comparação e `JumpIfFalse`.
    SameJump,
    NotSameJump,
    LessJump,

    // Variáveis.
    Local(u32),
    /// Pode ainda não ter valor.
    LocalChecked(u32),
    SetLocal(u32),
    /// Guarda e tira da pilha.
    PutLocal(u32),
    /// Soma este bocadinho a uma variável e deita fora o resultado.
    Bump(i8, u32),
    /// A variável fica sem valor.
    Clear(u32),
    /// A variável passa a viver no monte, com o valor que tem.
    MakeCell(u32),
    /// Uma variável nova com o mesmo valor, para a volta seguinte.
    CopyCell(u32),
    Cell(u32),
    SetCell(u32),
    /// Dá o primeiro valor.
    FillCell(u32),
    Outside(u32),
    SetOutside(u32),
    FillOutside(u32),
    Global(Key),
    /// Sem se queixar se não existir.
    GlobalOrNothing(Key),
    SetGlobal(Key),
    DeclareGlobal(Key),
    DeclareLexical(Key),
    DeclareConstant(Key),
    FillGlobal(Key),
    GlobalThis,
    /// Queixa-se se isto já tiver valor: `super()` só uma vez.
    CheckUnset,

    // Propriedades.
    Member(Key),
    /// `[objeto]` fica `[função, objeto]`.
    Method(Key),
    /// `[objeto, valor]` fica `[valor]`.
    SetMember(Key),
    PutMember(Key),
    Index,
    IndexMethod,
    SetIndex,
    PutIndex,
    DeleteMember(Key),
    DeleteIndex,
    /// `[this, casa, nome]`
    SuperIndex,
    HasPrivate(Key),
    /// O nome de uma propriedade, já trabalhado.
    ToKey,

    // Fazer coisas.
    Array(u32),
    /// `[lista, valor]` fica `[lista]`.
    Push,
    PushHole,
    PushAll,
    Object,
    DefineMember(Key),
    /// `[objeto, nome, valor]` fica `[objeto]`.
    DefineIndex,
    /// `[objeto, nome, função]` fica `[objeto]`. O número são as `ENUMERABLE` e companhia.
    DefineMethod(u8),
    DefineGetter(u8),
    DefineSetter(u8),
    SetParent,
    CopyAll,
    /// `[objeto, nomes...]` fica com um objeto novo com o resto.
    Rest(u32),
    Closure(u32),
    /// `[pai, construtor]` fica `[construtor, protótipo]`.
    Class,
    /// `[construtor, protótipo, campos]` fica `[construtor, protótipo]`.
    ClassFields,
    /// `[nome, função]` fica igual, com a função batizada.
    Baptise,
    TemplateObject(u32),
    /// Junta textos.
    Concat(u32),

    // Contas.
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    ShrUnsigned,
    Less,
    Greater,
    LessOrEqual,
    GreaterOrEqual,
    Equal,
    NotEqual,
    Same,
    NotSame,
    In,
    InstanceOf,
    Not,
    Negate,
    ToNumber,
    BitNot,
    TypeOf,
    Increment,
    Decrement,

    // Saltos.
    Jump(u32),
    /// Para trás: é aqui que se vê se há lixo para deitar fora, ou se alguém mandou parar.
    Loop(u32),
    JumpIfFalse(u32),
    JumpIfTrue(u32),
    /// Diz se o objeto tem este nome, para um `with`, e deixa-o lá.
    HasName(Key),
    /// Se for falso salta e deixa-o lá, senão tira-o.
    And(u32),
    Or(u32),
    /// Se não for `null` nem `undefined` salta e deixa-o lá.
    OrNothing(u32),
    /// Se for `null` ou `undefined`, tira-o e salta.
    JumpIfNothing(u32),
    /// Se não for `undefined` salta e deixa-o lá, senão tira-o.
    Default(u32),
    /// `[a, b]`: se forem iguais tira os dois e salta, senão só tira o `b`.
    Case(u32),

    // Funções.
    Call(u32),
    /// Com os argumentos numa lista.
    CallAll,
    New(u32),
    NewAll,
    Return,
    /// `[valor, this]`: o que devolve um construtor de uma classe que estende outra.
    Choose,
    This,
    Target,
    Active,
    Home,
    /// O pai da função que está em cima.
    ParentOf,
    /// `[this, função]`: põe os campos da classe em `this`.
    InitFields,
    Throw,
    /// O número é o da mensagem.
    Fail(Failure, u32),
    Catch(u32),
    /// Como o `Catch`, mas também apanha um `return` que vem de fora, num gerador.
    Finally(u32),
    EndTry,
    /// `[valor]`: queixa-se se for `null` ou `undefined`.
    Require,

    // Iteradores, cada um guardado numa variável.
    Iterate(u32),
    IterateAsync(u32),
    IterateNames(u32),
    /// Põe o seguinte na pilha, ou salta.
    Next(u16, u32),
    /// O seguinte, ou `undefined`.
    Step(u32),
    /// Uma lista com o resto.
    Collect(u32),
    /// Só pede o seguinte: responde uma promessa.
    AskNext(u32),
    /// Abre `{ value, done }`: põe o valor, ou salta.
    Unpack(u32),
    /// Já não se quer mais.
    Close(u32),
    /// O mesmo, mas deixa na pilha o que ele respondeu.
    AskClose(u32),
    EndIterate,
    /// `[recebido]`: dá-o ao iterador; fica o valor, ou salta com o resultado final.
    Delegate(u16, u32),
    Yield,
    Await,

    Import,
    ImportMeta,
}

impl Op {
    /// O mesmo, com outro nome no sítio do que tiver.
    pub fn renamed(self, new: impl Fn(Key) -> Key) -> Self {
        match self {
            Op::Member(key) => Op::Member(new(key)),
            Op::Method(key) => Op::Method(new(key)),
            Op::SetMember(key) => Op::SetMember(new(key)),
            Op::PutMember(key) => Op::PutMember(new(key)),
            Op::HasPrivate(key) => Op::HasPrivate(new(key)),
            _ => self,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Failure {
    Type,
    Reference,
}

#[derive(Clone)]
pub enum Constant {
    Number(f64),
    BigInt(Rc<Big>),
    Text(Text),
}

/// De onde vem uma variável de fora.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capture {
    pub key: Key,
    /// É uma variável de quem a fez, ou já vinha de mais fora?
    pub is_local: bool,
    pub index: u32,
}

/// Uma função pronta a correr.
pub struct Code {
    pub name: Key,
    pub ops: Vec<Op>,
    pub constants: Vec<Constant>,
    pub functions: Vec<Rc<Code>>,
    pub templates: Vec<Vec<(Option<Text>, Text)>>,
    pub captures: Vec<Capture>,
    /// Quantos valores recebe, e quantos diz que recebe.
    pub params: u32,
    pub length: u32,
    pub locals: u32,
    /// Em que variáveis ficam `arguments` e os argumentos a mais.
    pub arguments: Option<u32>,
    pub rest: Option<u32>,
    pub sort: Sort,
    pub is_async: bool,
    pub is_generator: bool,
    pub is_strict: bool,
    /// É de uma classe: só se chama com `new`.
    pub is_class: bool,
    /// A partir de que instrução cada variável tem que nome, para as queixas.
    pub local_names: Vec<(u32, u32, Key)>,
    /// A partir de que instrução se está em que linha.
    pub lines: Vec<(u32, u32)>,
    pub source: Rc<Source>,
    pub range: (usize, usize),
    /// Que nome tem o que se chama em cada chamada.
    pub calls: Vec<(u32, Vec<Key>)>,
    /// Só nos módulos: que variáveis vêm de fora e que variáveis se dão.
    pub imports: Vec<(u32, usize, Option<Key>)>,
    pub exports: Vec<Exported>,
    /// Uma função que ainda não se compilou, e o que ela é depois de compilada.
    pub(crate) lazy: Option<Box<Pending>>,
    pub(crate) real: OnceCell<Rc<Code>>,
}

/// O que falta para compilar uma função.
pub(crate) struct Pending {
    pub info: Rc<Lazy>,
    /// De que espécie é cada variável de fora.
    pub kinds: Vec<Kind>,
    /// Chama-se a si própria pelo nome.
    pub itself: bool,
}

#[derive(Clone, Copy)]
pub struct Exported {
    pub slot: u32,
    pub name: Key,
    /// Um `var` vale `undefined` antes de se lá chegar; os outros não valem nada.
    pub is_var: bool,
}

pub struct Source {
    pub name: String,
    pub text: String,
}

impl Code {
    pub fn line(&self, at: usize) -> u32 {
        let place = self.lines.partition_point(|(from, _)| *from as usize <= at);
        self.lines[..place].last().map_or(0, |(_, line)| *line)
    }

    pub fn local_name(&self, slot: u32, at: usize) -> Key {
        let found = self.local_names.iter().rev().find(|(from, other, _)| *other == slot && *from as usize <= at);
        found.map_or(super::names::EMPTY, |(_, _, name)| *name)
    }
}
