//! Junta as palavras em instruções e contas, na ordem em que se fazem.

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use super::lexer::{mistake, Mistake, Piece, Placed, Token};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Equal,
    Different,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    And,
    Or,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub line: u32,
    pub kind: ExprKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(String),
    /// Bocados de texto a juntar.
    Join(Vec<Expr>),
    Name(String),
    List(Vec<Expr>),
    /// Um dicionário: chaves e valores.
    Map(Vec<(Expr, Expr)>),
    /// Uma estrutura nova, com os seus campos.
    Make(String, Vec<(String, Expr)>),
    Negate(Box<Expr>),
    Not(Box<Expr>),
    Binary(Operator, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Field(Box<Expr>, String),
    /// `nome => conta`, o que `map` e companhia fazem a cada coisa de uma lista.
    Arrow(Vec<String>, Box<Expr>),
}

/// As funções que recebem uma lista e uma seta.
pub const ARROW_CALLS: [&str; 7] = ["map", "filter", "sort", "any", "all", "count", "find"];

/// Os nomes e a conta de uma chamada destas. O nome de uma função também serve de seta:
/// `nomes.map(upper)` é `nomes.map(nome => upper(nome))`.
pub fn arrow<'a>(name: &str, arguments: &'a [Expr]) -> Option<(Vec<String>, Cow<'a, Expr>)> {
    let [_, Expr { line, kind }] = arguments else { return None };
    if !ARROW_CALLS.contains(&name) {
        return None;
    }
    match kind {
        ExprKind::Arrow(names, body) => Some((names.clone(), Cow::Borrowed(body))),
        // `find` também procura um valor, que pode ser uma variável.
        ExprKind::Name(function) if name != "find" => {
            let item = Expr { line: *line, kind: ExprKind::Name(String::new()) };
            let call = Expr { line: *line, kind: ExprKind::Call(function.clone(), Vec::from([item])) };
            Some((Vec::from([String::new()]), Cow::Owned(call)))
        }
        _ => None,
    }
}

/// Um tipo tal como está escrito.
#[derive(Clone, Debug, PartialEq)]
pub enum TypeName {
    Name(String),
    List(Box<TypeName>),
    Map(Box<TypeName>, Box<TypeName>),
}

pub type Block = Vec<Statement>;

#[derive(Clone, Debug, PartialEq)]
pub struct Statement {
    pub line: u32,
    pub kind: StatementKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StatementKind {
    Let(String, Option<TypeName>, Expr),
    /// `None` é um `=` simples; senão é `+=` e companhia.
    Assign(Expr, Option<Operator>, Expr),
    If(Vec<(Expr, Block)>, Block),
    While(Expr, Block),
    Loop(Block),
    /// De um número a outro; o último pode contar ou não.
    Count(String, Expr, Expr, bool, Block),
    /// Com dois nomes, o primeiro fica com o lugar ou a chave.
    Each(String, Option<String>, Expr, Block),
    /// O que está noutro ficheiro. `sources.rs` troca isto pelo que lá está.
    Use(String),
    Break,
    Continue,
    Return(Option<Expr>),
    Do(Expr),
    /// Instruções com variáveis só delas.
    Block(Block),
    /// Um `let` que já se fez: a variável existe e fica como está. Ver `reload.rs`.
    Kept(Box<Statement>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub line: u32,
    pub name: String,
    pub parameters: Vec<(String, TypeName)>,
    pub result: Option<TypeName>,
    pub body: Block,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Structure {
    pub line: u32,
    pub name: String,
    pub fields: Vec<(String, TypeName)>,
}

#[derive(Clone, Default, Debug)]
pub struct Program {
    pub structures: Vec<Structure>,
    pub functions: Vec<Function>,
    /// O que está fora das funções corre por ordem, do princípio ao fim.
    pub main: Block,
}

const KEYWORDS: [&str; 19] = [
    "match", "let", "fn", "struct", "if", "else", "while", "loop", "for", "in", "break", "continue", "return", "true", "false", "and", "or", "not", "use",
];

/// Até onde podem ir coisas dentro de coisas, para não encher a pilha.
const MAX_DEPTH: usize = 80;

pub fn parse(tokens: &[Placed]) -> Result<Program> {
    let mut parser = Parser { tokens, at: 0, depth: 0, no_structures: false, no_arrows: false };
    let mut program = Program::default();
    loop {
        parser.skip_newlines();
        match parser.token() {
            Token::End => return Ok(program),
            Token::Name(name) if name == "fn" => program.functions.push(parser.function()?),
            Token::Name(name) if name == "use" => program.main.push(parser.other_file()?),
            Token::Name(name) if name == "struct" => program.structures.push(parser.structure()?),
            _ => program.main.push(parser.statement()?),
        }
    }
}

struct Parser<'a> {
    tokens: &'a [Placed],
    at: usize,
    depth: usize,
    /// Na condição de um `if`, a chaveta abre o bloco e não uma estrutura.
    no_structures: bool,
    /// Num caso de um `match`, a seta vem depois do valor.
    no_arrows: bool,
}

type Result<T> = core::result::Result<T, Mistake>;

impl Parser<'_> {
    fn token(&self) -> &Token {
        &self.tokens[self.at.min(self.tokens.len() - 1)].token
    }

    fn line(&self) -> u32 {
        self.tokens[self.at.min(self.tokens.len() - 1)].line
    }

    fn unexpected<T>(&self, wanted: &str) -> Result<T> {
        mistake(self.line(), alloc::format!("esperava {wanted} e apareceu {}", self.token().describe()))
    }

    fn accept(&mut self, symbol: &str) -> bool {
        let found = matches!(self.token(), Token::Symbol(other) if *other == symbol);
        self.at += usize::from(found);
        found
    }

    fn accept_word(&mut self, word: &str) -> bool {
        let found = matches!(self.token(), Token::Name(other) if other == word);
        self.at += usize::from(found);
        found
    }

    fn expect(&mut self, symbol: &str) -> Result<()> {
        if self.accept(symbol) { Ok(()) } else { self.unexpected(symbol) }
    }

    fn skip_newlines(&mut self) {
        while matches!(self.token(), Token::Newline) || self.accept(";") {
            if matches!(self.token(), Token::Newline) {
                self.at += 1;
            }
        }
    }

    fn name(&mut self, what: &str) -> Result<String> {
        match self.token() {
            Token::Name(name) if KEYWORDS.contains(&name.as_str()) => {
                mistake(self.line(), alloc::format!("{name} é uma palavra da linguagem; escolhe outro nome"))
            }
            Token::Name(name) => {
                let name = name.clone();
                self.at += 1;
                Ok(name)
            }
            _ => self.unexpected(what),
        }
    }

    /// Faz algo um nível mais dentro.
    fn deeper<T>(&mut self, action: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.depth >= MAX_DEPTH {
            return mistake(self.line(), "há coisas dentro de coisas a mais; parte isto em funções");
        }
        self.depth += 1;
        let result = action(self);
        self.depth -= 1;
        result
    }

    fn type_name(&mut self) -> Result<TypeName> {
        self.deeper(|parser| {
            if parser.accept("[") {
                let inside = parser.type_name()?;
                let value = if parser.accept(":") { Some(parser.type_name()?) } else { None };
                parser.expect("]")?;
                return Ok(match value {
                    Some(value) => TypeName::Map(Box::new(inside), Box::new(value)),
                    None => TypeName::List(Box::new(inside)),
                });
            }
            parser.name("um tipo").map(TypeName::Name)
        })
    }

    /// `nome: tipo` separados por vírgulas ou linhas, até `end`.
    fn typed_names(&mut self, end: &str) -> Result<Vec<(String, TypeName)>> {
        let mut names = Vec::new();
        loop {
            self.skip_newlines();
            if self.accept(end) {
                return Ok(names);
            }
            let name = self.name("um nome")?;
            self.expect(":")?;
            names.push((name, self.type_name()?));
            if !self.accept(",") && !matches!(self.token(), Token::Newline) {
                self.expect(end)?;
                return Ok(names);
            }
        }
    }

    fn other_file(&mut self) -> Result<Statement> {
        let line = self.line();
        self.at += 1;
        let Token::Text(pieces) = self.token() else { return self.unexpected("o nome de um ficheiro entre aspas") };
        let [Piece::Plain(name)] = &pieces[..] else { return self.unexpected("só o nome de um ficheiro") };
        let kind = StatementKind::Use(name.clone());
        self.at += 1;
        Ok(Statement { line, kind })
    }

    fn function(&mut self) -> Result<Function> {
        let line = self.line();
        self.at += 1;
        let name = self.name("o nome da função")?;
        self.expect("(")?;
        let parameters = self.typed_names(")")?;
        let result = if self.accept("->") { Some(self.type_name()?) } else { None };
        Ok(Function { line, name, parameters, result, body: self.block()? })
    }

    fn structure(&mut self) -> Result<Structure> {
        let line = self.line();
        self.at += 1;
        let name = self.name("o nome da estrutura")?;
        if !name.starts_with(char::is_uppercase) {
            return mistake(line, "o nome de uma estrutura começa por maiúscula");
        }
        self.skip_newlines();
        self.expect("{")?;
        Ok(Structure { line, name, fields: self.typed_names("}")? })
    }

    fn block(&mut self) -> Result<Block> {
        self.skip_newlines();
        let start = self.line();
        self.expect("{")?;
        self.deeper(|parser| {
            let outside = core::mem::replace(&mut parser.no_structures, false);
            let mut statements = Vec::new();
            loop {
                parser.skip_newlines();
                if parser.accept("}") {
                    parser.no_structures = outside;
                    return Ok(statements);
                }
                if matches!(parser.token(), Token::End) {
                    return mistake(start, "falta fechar esta chaveta");
                }
                statements.push(parser.statement()?);
            }
        })
    }

    fn condition(&mut self) -> Result<Expr> {
        let outside = core::mem::replace(&mut self.no_structures, true);
        let condition = self.expression();
        self.no_structures = outside;
        condition
    }

    fn statement(&mut self) -> Result<Statement> {
        let line = self.line();
        let word = match self.token() {
            Token::Name(name) => name.clone(),
            _ => String::new(),
        };
        let known = ["match", "let", "if", "while", "loop", "for", "break", "continue", "return", "fn", "struct", "use"].contains(&word.as_str());
        self.at += usize::from(known);
        let kind = match word.as_str() {
            "let" => {
                let name = self.name("um nome")?;
                let kind = if self.accept(":") { Some(self.type_name()?) } else { None };
                self.expect("=")?;
                StatementKind::Let(name, kind, self.expression()?)
            }
            "if" => {
                let mut cases = Vec::new();
                cases.push((self.condition()?, self.block()?));
                let otherwise = loop {
                    // O `else` pode vir na linha a seguir à chaveta.
                    let before = self.at;
                    self.skip_newlines();
                    if !self.accept_word("else") {
                        self.at = before;
                        break Vec::new();
                    }
                    if !self.accept_word("if") {
                        break self.block()?;
                    }
                    cases.push((self.condition()?, self.block()?));
                };
                return Ok(Statement { line, kind: StatementKind::If(cases, otherwise) });
            }
            "while" => return Ok(Statement { line, kind: StatementKind::While(self.condition()?, self.block()?) }),
            "loop" => return Ok(Statement { line, kind: StatementKind::Loop(self.block()?) }),
            "for" => {
                let name = self.name("um nome")?;
                let second = if self.accept(",") { Some(self.name("um nome")?) } else { None };
                if !self.accept_word("in") {
                    return self.unexpected("in");
                }
                let first = self.condition()?;
                let inclusive = self.accept("..=");
                let kind = if inclusive || self.accept("..") {
                    let last = self.condition()?;
                    if second.is_some() {
                        return mistake(line, "ao contar só há um nome, como em for i in 0..10");
                    }
                    StatementKind::Count(name, first, last, inclusive, self.block()?)
                } else {
                    StatementKind::Each(name, second, first, self.block()?)
                };
                return Ok(Statement { line, kind });
            }
            "match" => return self.choice(line),
            "break" => StatementKind::Break,
            "continue" => StatementKind::Continue,
            "return" => {
                let empty = matches!(self.token(), Token::Newline | Token::Symbol("}" | ";"));
                StatementKind::Return(if empty { None } else { Some(self.expression()?) })
            }
            "fn" => return mistake(line, "uma função não pode estar dentro de outra coisa"),
            "use" => return mistake(line, "use não pode estar dentro de outra coisa"),
            "struct" => return mistake(line, "uma estrutura não pode estar dentro de outra coisa"),
            _ => {
                let target = self.expression()?;
                let operator = match self.token() {
                    Token::Symbol("=") => Some(None),
                    Token::Symbol("+=") => Some(Some(Operator::Add)),
                    Token::Symbol("-=") => Some(Some(Operator::Subtract)),
                    Token::Symbol("*=") => Some(Some(Operator::Multiply)),
                    Token::Symbol("/=") => Some(Some(Operator::Divide)),
                    _ => None,
                };
                match operator {
                    None => StatementKind::Do(target),
                    Some(operator) => {
                        self.at += 1;
                        self.skip_newlines();
                        StatementKind::Assign(target, operator, self.expression()?)
                    }
                }
            }
        };
        match self.token() {
            Token::Newline | Token::Symbol(";" | "}") | Token::End => Ok(Statement { line, kind }),
            _ => self.unexpected("o fim da linha"),
        }
    }

    /// `match valor { 1, 2 => ..., 3..=9 => ..., else => ... }` é uma fila de `if`, com o
    /// valor feito uma vez só.
    fn choice(&mut self, line: u32) -> Result<Statement> {
        let value = self.condition()?;
        self.skip_newlines();
        self.expect("{")?;
        let subject = || Box::new(Expr { line, kind: ExprKind::Name(String::new()) });
        let mut cases = Vec::new();
        let mut otherwise = Vec::new();
        loop {
            self.skip_newlines();
            if self.accept("}") {
                break;
            }
            if matches!(self.token(), Token::End) {
                return mistake(line, "falta fechar a chaveta deste match");
            }
            if self.accept_word("else") {
                self.expect("=>")?;
                otherwise = self.case()?;
                self.skip_newlines();
                if !self.accept("}") {
                    return self.unexpected("o fim do match, porque else é o último caso,");
                }
                break;
            }
            let mut condition: Option<Expr> = None;
            let mut count = 0;
            loop {
                count += 1;
                if count > 100 {
                    return mistake(line, "este caso tem valores a mais");
                }
                let line = self.line();
                let compare = |operator, value| Expr { line, kind: ExprKind::Binary(operator, subject(), Box::new(value)) };
                let first = self.pattern()?;
                let inclusive = self.accept("..=");
                let one = if inclusive || self.accept("..") {
                    let last = compare(if inclusive { Operator::LessOrEqual } else { Operator::Less }, self.pattern()?);
                    Expr { line, kind: ExprKind::Binary(Operator::And, Box::new(compare(Operator::GreaterOrEqual, first)), Box::new(last)) }
                } else {
                    compare(Operator::Equal, first)
                };
                condition = Some(match condition {
                    Some(before) => Expr { line, kind: ExprKind::Binary(Operator::Or, Box::new(before), Box::new(one)) },
                    None => one,
                });
                if !self.accept(",") {
                    break;
                }
                self.skip_newlines();
            }
            self.expect("=>")?;
            cases.extend(condition.map(|condition| Ok((condition, self.case()?))).transpose()?);
            if cases.len() > 400 {
                return mistake(line, "este match tem casos a mais");
            }
        }
        if cases.is_empty() {
            return mistake(line, "este match não tem nenhum caso, como 1 => print(\"um\")");
        }
        let block = Vec::from([
            Statement { line, kind: StatementKind::Let(String::new(), None, value) },
            Statement { line, kind: StatementKind::If(cases, otherwise) },
        ]);
        Ok(Statement { line, kind: StatementKind::Block(block) })
    }

    fn pattern(&mut self) -> Result<Expr> {
        let outside = core::mem::replace(&mut self.no_arrows, true);
        let value = self.expression();
        self.no_arrows = outside;
        value
    }

    /// O que se faz num caso: um bloco, ou uma instrução só.
    fn case(&mut self) -> Result<Block> {
        self.skip_newlines();
        if matches!(self.token(), Token::Symbol("{")) {
            return self.block();
        }
        self.deeper(|parser| Ok(Vec::from([parser.statement()?])))
    }

    fn expression(&mut self) -> Result<Expr> {
        self.binary(0)
    }

    /// O operador que vem a seguir, e com que força agarra.
    fn operator(&self) -> Option<(Operator, u8)> {
        Some(match self.token() {
            Token::Symbol("||") => (Operator::Or, 1),
            Token::Symbol("&&") => (Operator::And, 2),
            Token::Name(name) if name == "or" => (Operator::Or, 1),
            Token::Name(name) if name == "and" => (Operator::And, 2),
            Token::Symbol("==") => (Operator::Equal, 3),
            Token::Symbol("!=") => (Operator::Different, 3),
            Token::Symbol("<") => (Operator::Less, 3),
            Token::Symbol("<=") => (Operator::LessOrEqual, 3),
            Token::Symbol(">") => (Operator::Greater, 3),
            Token::Symbol(">=") => (Operator::GreaterOrEqual, 3),
            Token::Symbol("+") => (Operator::Add, 4),
            Token::Symbol("-") => (Operator::Subtract, 4),
            Token::Symbol("*") => (Operator::Multiply, 5),
            Token::Symbol("/") => (Operator::Divide, 5),
            Token::Symbol("%") => (Operator::Remainder, 5),
            _ => return None,
        })
    }

    fn binary(&mut self, weakest: u8) -> Result<Expr> {
        let mut left = self.deeper(Self::unary)?;
        let mut length = 0;
        while let Some((operator, strength)) = self.operator().filter(|(_, strength)| *strength > weakest) {
            let line = self.line();
            self.at += 1;
            // Uma conta pode continuar na linha de baixo depois do sinal.
            self.skip_newlines();
            let right = self.deeper(|parser| parser.binary(strength))?;
            left = Expr { line, kind: ExprKind::Binary(operator, Box::new(left), Box::new(right)) };
            if strength == 3 && self.operator().is_some_and(|(_, next)| next == 3) {
                return mistake(line, "não se podem comparar três coisas de uma vez; usa and");
            }
            // Cada operação fica dentro da seguinte.
            length += 1;
            if length > 400 {
                return mistake(line, "esta conta é comprida demais");
            }
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr> {
        let line = self.line();
        if self.accept("-") {
            let inside = self.deeper(Self::unary)?;
            return Ok(match inside.kind {
                ExprKind::Int(value) => Expr { line, kind: ExprKind::Int(value.wrapping_neg()) },
                ExprKind::Float(value) => Expr { line, kind: ExprKind::Float(-value) },
                _ => Expr { line, kind: ExprKind::Negate(Box::new(inside)) },
            });
        }
        if self.accept("!") {
            return Ok(Expr { line, kind: ExprKind::Not(Box::new(self.deeper(Self::unary)?)) });
        }
        if self.accept_word("not") {
            // `not a == b` nega a comparação inteira.
            return Ok(Expr { line, kind: ExprKind::Not(Box::new(self.deeper(|parser| parser.binary(2))?)) });
        }
        self.postfix()
    }

    /// Valores separados por vírgulas, até `end`.
    fn values(&mut self, end: &str) -> Result<Vec<Expr>> {
        let outside = core::mem::replace(&mut self.no_structures, false);
        let mut values = Vec::new();
        while !self.accept(end) {
            values.push(self.expression()?);
            if !self.accept(",") {
                self.expect(end)?;
                break;
            }
        }
        self.no_structures = outside;
        Ok(values)
    }

    /// Depois de um parêntese reto. O que distingue um dicionário são os dois pontos.
    fn list_or_map(&mut self) -> Result<ExprKind> {
        if self.accept(":") {
            self.expect("]")?;
            return Ok(ExprKind::Map(Vec::new()));
        }
        let outside = core::mem::replace(&mut self.no_structures, false);
        let (mut items, mut pairs, mut is_map) = (Vec::new(), Vec::new(), false);
        while !self.accept("]") {
            let first = self.expression()?;
            if items.is_empty() && pairs.is_empty() {
                is_map = self.accept(":");
            } else if is_map {
                self.expect(":")?;
            }
            if is_map {
                pairs.push((first, self.expression()?));
            } else {
                items.push(first);
            }
            if !self.accept(",") {
                self.expect("]")?;
                break;
            }
        }
        self.no_structures = outside;
        Ok(if is_map { ExprKind::Map(pairs) } else { ExprKind::List(items) })
    }

    fn postfix(&mut self) -> Result<Expr> {
        let mut value = self.primary()?;
        let mut length = 0;
        loop {
            let line = self.line();
            let kind = if self.accept("[") {
                let outside = core::mem::replace(&mut self.no_structures, false);
                let index = self.expression()?;
                self.no_structures = outside;
                self.expect("]")?;
                ExprKind::Index(Box::new(value), Box::new(index))
            } else if self.accept(".") {
                let name = self.name("o nome de um campo")?;
                if self.accept("(") {
                    // `lista.push(4)` é o mesmo que `push(lista, 4)`.
                    let mut arguments = alloc::vec![value];
                    arguments.extend(self.values(")")?);
                    ExprKind::Call(name, arguments)
                } else {
                    ExprKind::Field(Box::new(value), name)
                }
            } else {
                return Ok(value);
            };
            value = Expr { line, kind };
            length += 1;
            if length > 100 {
                return mistake(line, "esta conta é comprida demais");
            }
        }
    }

    /// Os nomes antes de uma seta: `nome =>` ou `(lugar, nome) =>`.
    fn arrow_names(&mut self) -> Option<Vec<String>> {
        let tokens = |at: usize| self.tokens.get(self.at + at).map(|placed| &placed.token);
        let name = |at: usize| match tokens(at) {
            Some(Token::Name(name)) if !KEYWORDS.contains(&name.as_str()) => Some(name.clone()),
            _ => None,
        };
        let symbol = |at: usize, wanted: &str| matches!(tokens(at), Some(Token::Symbol(symbol)) if *symbol == wanted);
        let (names, len) = if symbol(1, "=>") {
            (Vec::from([name(0)?]), 2)
        } else if symbol(0, "(") && symbol(2, ")") && symbol(3, "=>") {
            (Vec::from([name(1)?]), 4)
        } else if symbol(0, "(") && symbol(2, ",") && symbol(4, ")") && symbol(5, "=>") {
            (Vec::from([name(1)?, name(3)?]), 6)
        } else {
            return None;
        };
        self.at += len;
        Some(names)
    }

    fn primary(&mut self) -> Result<Expr> {
        let line = self.line();
        if let Some(names) = if self.no_arrows { None } else { self.arrow_names() } {
            self.skip_newlines();
            let body = self.deeper(Self::expression)?;
            return Ok(Expr { line, kind: ExprKind::Arrow(names, Box::new(body)) });
        }
        let token = self.token().clone();
        self.at += 1;
        let kind = match token {
            Token::Int(value) => ExprKind::Int(value),
            Token::Float(value) => ExprKind::Float(value),
            Token::Text(pieces) => self.text(line, pieces)?,
            Token::Symbol("(") => {
                let outside = core::mem::replace(&mut self.no_structures, false);
                let inside = self.expression()?;
                self.no_structures = outside;
                self.expect(")")?;
                return Ok(inside);
            }
            Token::Symbol("[") => self.list_or_map()?,
            Token::Name(name) => match name.as_str() {
                "true" => ExprKind::Bool(true),
                "false" => ExprKind::Bool(false),
                word if KEYWORDS.contains(&word) => {
                    self.at -= 1;
                    return self.unexpected("um valor");
                }
                _ if self.accept("(") => ExprKind::Call(name, self.values(")")?),
                _ if !self.no_structures && name.starts_with(char::is_uppercase) && self.accept("{") => {
                    let mut fields = Vec::new();
                    loop {
                        self.skip_newlines();
                        if self.accept("}") {
                            break;
                        }
                        let field = self.name("o nome de um campo")?;
                        self.expect(":")?;
                        fields.push((field, self.expression()?));
                        if !self.accept(",") && !matches!(self.token(), Token::Newline) {
                            self.expect("}")?;
                            break;
                        }
                    }
                    ExprKind::Make(name, fields)
                }
                _ => ExprKind::Name(name),
            },
            _ => {
                self.at -= 1;
                return self.unexpected("um valor");
            }
        };
        Ok(Expr { line, kind })
    }

    fn text(&mut self, line: u32, pieces: Vec<Piece>) -> Result<ExprKind> {
        let mut parts = Vec::new();
        for piece in pieces {
            match piece {
                Piece::Plain(text) => parts.push(Expr { line, kind: ExprKind::Text(text) }),
                Piece::Code(tokens) => {
                    let mut inside = Parser { tokens: &tokens, at: 0, depth: self.depth + 1, no_structures: false, no_arrows: false };
                    parts.push(inside.deeper(|parser| parser.expression())?);
                    inside.skip_newlines();
                    if !matches!(inside.token(), Token::End) {
                        return inside.unexpected("a chaveta que fecha");
                    }
                }
            }
        }
        // Um texto sem contas é só um texto.
        if let [Expr { kind: ExprKind::Text(text), .. }] = &parts[..] {
            return Ok(ExprKind::Text(text.clone()));
        }
        Ok(ExprKind::Join(parts))
    }
}
