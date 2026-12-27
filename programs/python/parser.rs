//! Recursive-descent parser for the native vibeOS Python 3 interpreter (`no_std` + `alloc`).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::lexer::{self, FStrPart, SyntaxError, Token, TokenKind};

#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub default: Option<Expr>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExceptHandler {
    pub exc_types: Vec<String>,
    pub name: Option<String>,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WithItem {
    pub expr: Expr,
    pub target: Option<Target>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportItem {
    pub name: String,
    pub alias: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Name(String),
    Attr { obj: Expr, name: String },
    Index { obj: Expr, index: Expr },
    Tuple(Vec<Target>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum StmtKind {
    Expr(Expr),
    Assign {
        targets: Vec<Target>,
        value: Expr,
    },
    AugAssign {
        target: Target,
        op: BinOp,
        value: Expr,
    },
    If {
        branches: Vec<(Expr, Vec<Stmt>)>,
        else_body: Vec<Stmt>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
        else_body: Vec<Stmt>,
    },
    For {
        target: Target,
        iter: Expr,
        body: Vec<Stmt>,
        else_body: Vec<Stmt>,
    },
    Def {
        name: String,
        params: Vec<Param>,
        body: Vec<Stmt>,
    },
    Class {
        name: String,
        base: Option<Expr>,
        body: Vec<Stmt>,
    },
    Return(Option<Expr>),
    Break,
    Continue,
    Pass,
    Global(Vec<String>),
    With {
        items: Vec<WithItem>,
        body: Vec<Stmt>,
    },
    Try {
        body: Vec<Stmt>,
        handlers: Vec<ExceptHandler>,
        else_body: Vec<Stmt>,
        finally_body: Vec<Stmt>,
    },
    Assert {
        test: Expr,
        msg: Option<Expr>,
    },
    Raise(Option<Expr>),
    Del(Vec<Target>),
    Import(Vec<ImportItem>),
    FromImport {
        module: String,
        items: Vec<ImportItem>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub line: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Mod,
    Pow,
    BitOr,
    BitAnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Pos,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp {
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    In,
    NotIn,
    Is,
    IsNot,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompClause {
    pub target: Target,
    pub iter: Expr,
    pub ifs: Vec<Expr>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParsedFStrPart {
    Text(String),
    Expr {
        expr: Expr,
        spec: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    FStr(Vec<ParsedFStrPart>),
    Name(String),
    List(Vec<Expr>),
    Tuple(Vec<Expr>),
    Dict(Vec<(Expr, Expr)>),
    Set(Vec<Expr>),
    ListComp {
        elt: Box<Expr>,
        clauses: Vec<CompClause>,
    },
    DictComp {
        key: Box<Expr>,
        value: Box<Expr>,
        clauses: Vec<CompClause>,
    },
    Lambda {
        params: Vec<Param>,
        body: Box<Expr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        left: Box<Expr>,
        op: BinOp,
        right: Box<Expr>,
    },
    BoolOp {
        op: BoolOp,
        values: Vec<Expr>,
    },
    Compare {
        left: Box<Expr>,
        ops: Vec<(CmpOp, Expr)>,
    },
    Ternary {
        body: Box<Expr>,
        cond: Box<Expr>,
        else_body: Box<Expr>,
    },
    Call {
        func: Box<Expr>,
        args: Vec<Expr>,
        kwargs: Vec<(String, Expr)>,
    },
    Index {
        obj: Box<Expr>,
        index: Box<Expr>,
    },
    Slice {
        obj: Box<Expr>,
        start: Option<Box<Expr>>,
        stop: Option<Box<Expr>>,
        step: Option<Box<Expr>>,
    },
    Attr {
        obj: Box<Expr>,
        name: String,
    },
}

pub fn parse(tokens: &[Token]) -> Result<Vec<Stmt>, SyntaxError> {
    let mut parser = Parser {
        tokens,
        pos: 0,
        func_depth: 0,
        loop_depth: 0,
    };
    parser.parse_module()
}

pub fn parse_source(source: &str) -> Result<Vec<Stmt>, SyntaxError> {
    let tokens = lexer::tokenize(source)?;
    parse(&tokens)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    func_depth: usize,
    loop_depth: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .unwrap_or_else(|| self.tokens.last().expect("lexer emits Eof"))
    }

    fn peek_at(&self, offset: usize) -> Option<&Token> {
        self.tokens.get(self.pos + offset)
    }

    fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    fn line(&self) -> usize {
        self.peek().line
    }

    fn bump(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn check(&self, kind: &TokenKind) -> bool {
        self.peek_kind() == kind
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, kind: &TokenKind, what: &str) -> Result<Token, SyntaxError> {
        if self.check(kind) {
            Ok(self.bump())
        } else {
            Err(SyntaxError::new(
                self.line(),
                alloc::format!("expected {what}"),
            ))
        }
    }

    fn expect_name(&mut self, what: &str) -> Result<(String, usize), SyntaxError> {
        let tok = self.peek().clone();
        if let TokenKind::Name(name) = tok.kind {
            self.bump();
            Ok((name, tok.line))
        } else {
            Err(SyntaxError::new(
                tok.line,
                alloc::format!("expected {what}"),
            ))
        }
    }

    fn parse_module(&mut self) -> Result<Vec<Stmt>, SyntaxError> {
        let mut stmts = Vec::new();
        while !self.check(&TokenKind::Eof) {
            if self.eat(&TokenKind::Newline) {
                continue;
            }
            stmts.extend(self.parse_stmt()?);
        }
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Vec<Stmt>, SyntaxError> {
        match self.peek_kind() {
            TokenKind::If => Ok(vec![self.parse_if()?]),
            TokenKind::While => Ok(vec![self.parse_while()?]),
            TokenKind::For => Ok(vec![self.parse_for()?]),
            TokenKind::Def => Ok(vec![self.parse_def()?]),
            TokenKind::Class => Ok(vec![self.parse_class()?]),
            TokenKind::With => Ok(vec![self.parse_with()?]),
            TokenKind::Try => Ok(vec![self.parse_try()?]),
            _ => self.parse_simple_stmt_line(),
        }
    }

    fn parse_simple_stmt_line(&mut self) -> Result<Vec<Stmt>, SyntaxError> {
        let mut stmts = Vec::new();
        loop {
            stmts.push(self.parse_small_stmt()?);
            if self.eat(&TokenKind::Semicolon) {
                if matches!(self.peek_kind(), TokenKind::Newline | TokenKind::Eof) {
                    break;
                }
                continue;
            }
            break;
        }
        match self.peek_kind() {
            TokenKind::Newline => {
                self.bump();
            }
            TokenKind::Eof => {}
            _ => {
                return Err(SyntaxError::new(
                    self.line(),
                    "invalid syntax: expected newline",
                ));
            }
        }
        Ok(stmts)
    }

    fn parse_small_stmt(&mut self) -> Result<Stmt, SyntaxError> {
        let line = self.line();
        match self.peek_kind() {
            TokenKind::Pass => {
                self.bump();
                Ok(Stmt { kind: StmtKind::Pass, line })
            }
            TokenKind::Break => {
                self.bump();
                if self.loop_depth == 0 {
                    return Err(SyntaxError::new(line, "'break' outside loop"));
                }
                Ok(Stmt { kind: StmtKind::Break, line })
            }
            TokenKind::Continue => {
                self.bump();
                if self.loop_depth == 0 {
                    return Err(SyntaxError::new(line, "'continue' not properly in loop"));
                }
                Ok(Stmt { kind: StmtKind::Continue, line })
            }
            TokenKind::Return => {
                self.bump();
                if self.func_depth == 0 {
                    return Err(SyntaxError::new(line, "'return' outside function"));
                }
                let val = if matches!(
                    self.peek_kind(),
                    TokenKind::Newline | TokenKind::Semicolon | TokenKind::Eof
                ) {
                    None
                } else {
                    Some(self.parse_tuple_or_expr()?)
                };
                Ok(Stmt { kind: StmtKind::Return(val), line })
            }
            TokenKind::Global => {
                self.bump();
                let mut names = Vec::new();
                loop {
                    let (name, _) = self.expect_name("variable name")?;
                    names.push(name);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                Ok(Stmt { kind: StmtKind::Global(names), line })
            }
            TokenKind::Assert => {
                self.bump();
                let test = self.parse_expr()?;
                let msg = if self.eat(&TokenKind::Comma) {
                    Some(self.parse_expr()?)
                } else {
                    None
                };
                Ok(Stmt { kind: StmtKind::Assert { test, msg }, line })
            }
            TokenKind::Raise => {
                self.bump();
                let expr = if matches!(
                    self.peek_kind(),
                    TokenKind::Newline | TokenKind::Semicolon | TokenKind::Eof
                ) {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                Ok(Stmt { kind: StmtKind::Raise(expr), line })
            }
            TokenKind::Del => {
                self.bump();
                let targets = self.parse_del_targets()?;
                Ok(Stmt { kind: StmtKind::Del(targets), line })
            }
            TokenKind::Import => {
                self.bump();
                let items = self.parse_import_items()?;
                Ok(Stmt { kind: StmtKind::Import(items), line })
            }
            TokenKind::From => {
                self.bump();
                let module = self.parse_dotted_name("module name")?;
                self.expect(&TokenKind::Import, "'import'")?;
                let items = self.parse_from_import_items()?;
                Ok(Stmt { kind: StmtKind::FromImport { module, items }, line })
            }
            _ => {
                let first = self.parse_tuple_or_expr()?;
                if let Some(op) = self.peek_aug_assign() {
                    self.bump();
                    let target = expr_to_target(first)?;
                    let value = self.parse_tuple_or_expr()?;
                    return Ok(Stmt {
                        kind: StmtKind::AugAssign { target, op, value },
                        line,
                    });
                }
                if self.check(&TokenKind::Eq) {
                    let mut targets = vec![expr_to_target(first)?];
                    while self.eat(&TokenKind::Eq) {
                        let rhs = self.parse_tuple_or_expr()?;
                        if self.check(&TokenKind::Eq) {
                            targets.push(expr_to_target(rhs)?);
                        } else {
                            return Ok(Stmt {
                                kind: StmtKind::Assign { targets, value: rhs },
                                line,
                            });
                        }
                    }
                    unreachable!()
                }
                Ok(Stmt { kind: StmtKind::Expr(first), line })
            }
        }
    }

    fn peek_aug_assign(&self) -> Option<BinOp> {
        match self.peek_kind() {
            TokenKind::PlusEq => Some(BinOp::Add),
            TokenKind::MinusEq => Some(BinOp::Sub),
            TokenKind::StarEq => Some(BinOp::Mul),
            TokenKind::SlashEq => Some(BinOp::Div),
            TokenKind::DoubleSlashEq => Some(BinOp::FloorDiv),
            TokenKind::PercentEq => Some(BinOp::Mod),
            _ => None,
        }
    }

    fn parse_suite(&mut self) -> Result<Vec<Stmt>, SyntaxError> {
        if self.eat(&TokenKind::Newline) {
            self.expect(&TokenKind::Indent, "indented block")?;
            let mut stmts = Vec::new();
            while !matches!(self.peek_kind(), TokenKind::Dedent | TokenKind::Eof) {
                if self.eat(&TokenKind::Newline) {
                    continue;
                }
                stmts.extend(self.parse_stmt()?);
            }
            self.expect(&TokenKind::Dedent, "dedent")?;
            if stmts.is_empty() {
                return Err(SyntaxError::new(self.line(), "expected indented block"));
            }
            Ok(stmts)
        } else {
            self.parse_simple_stmt_line()
        }
    }

    fn parse_if(&mut self) -> Result<Stmt, SyntaxError> {
        let line = self.bump().line; // 'if'
        let mut branches = Vec::new();
        let cond = self.parse_expr()?;
        self.expect(&TokenKind::Colon, "':'")?;
        let body = self.parse_suite()?;
        branches.push((cond, body));

        while self.eat(&TokenKind::Elif) {
            let cond = self.parse_expr()?;
            self.expect(&TokenKind::Colon, "':'")?;
            let body = self.parse_suite()?;
            branches.push((cond, body));
        }

        let else_body = if self.eat(&TokenKind::Else) {
            self.expect(&TokenKind::Colon, "':'")?;
            self.parse_suite()?
        } else {
            Vec::new()
        };

        Ok(Stmt {
            kind: StmtKind::If { branches, else_body },
            line,
        })
    }

    fn parse_while(&mut self) -> Result<Stmt, SyntaxError> {
        let line = self.bump().line; // 'while'
        let cond = self.parse_expr()?;
        self.expect(&TokenKind::Colon, "':'")?;
        self.loop_depth += 1;
        let body = self.parse_suite();
        self.loop_depth -= 1;
        let body = body?;
        let else_body = if self.eat(&TokenKind::Else) {
            self.expect(&TokenKind::Colon, "':'")?;
            self.parse_suite()?
        } else {
            Vec::new()
        };
        Ok(Stmt {
            kind: StmtKind::While { cond, body, else_body },
            line,
        })
    }

    fn parse_for(&mut self) -> Result<Stmt, SyntaxError> {
        let line = self.bump().line; // 'for'
        let target = self.parse_target_list()?;
        self.expect(&TokenKind::In, "'in'")?;
        let iter = self.parse_tuple_or_expr()?;
        self.expect(&TokenKind::Colon, "':'")?;
        self.loop_depth += 1;
        let body = self.parse_suite();
        self.loop_depth -= 1;
        let body = body?;
        let else_body = if self.eat(&TokenKind::Else) {
            self.expect(&TokenKind::Colon, "':'")?;
            self.parse_suite()?
        } else {
            Vec::new()
        };
        Ok(Stmt {
            kind: StmtKind::For { target, iter, body, else_body },
            line,
        })
    }

    fn parse_def(&mut self) -> Result<Stmt, SyntaxError> {
        let line = self.bump().line; // 'def'
        let (name, _) = self.expect_name("function name")?;
        self.expect(&TokenKind::LParen, "'('")?;
        let mut params = Vec::new();
        let mut seen_default = false;
        while !self.check(&TokenKind::RParen) {
            let (pname, pline) = self.expect_name("parameter name")?;
            let default = if self.eat(&TokenKind::Eq) {
                seen_default = true;
                Some(self.parse_expr()?)
            } else {
                if seen_default {
                    return Err(SyntaxError::new(
                        pline,
                        "non-default argument follows default argument",
                    ));
                }
                None
            };
            params.push(Param { name: pname, default });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "')'")?;
        self.expect(&TokenKind::Colon, "':'")?;
        let saved_loop = self.loop_depth;
        self.loop_depth = 0;
        self.func_depth += 1;
        let body = self.parse_suite();
        self.func_depth -= 1;
        self.loop_depth = saved_loop;
        Ok(Stmt {
            kind: StmtKind::Def { name, params, body: body? },
            line,
        })
    }

    fn parse_class(&mut self) -> Result<Stmt, SyntaxError> {
        let line = self.bump().line; // 'class'
        let (name, _) = self.expect_name("class name")?;
        let base = if self.eat(&TokenKind::LParen) {
            let expr = if self.check(&TokenKind::RParen) {
                None
            } else {
                Some(self.parse_expr()?)
            };
            self.expect(&TokenKind::RParen, "')'")?;
            expr
        } else {
            None
        };
        self.expect(&TokenKind::Colon, "':'")?;
        let saved_loop = self.loop_depth;
        let saved_func = self.func_depth;
        self.loop_depth = 0;
        self.func_depth = 0;
        let body = self.parse_suite();
        self.func_depth = saved_func;
        self.loop_depth = saved_loop;
        Ok(Stmt {
            kind: StmtKind::Class { name, base, body: body? },
            line,
        })
    }

    fn parse_with(&mut self) -> Result<Stmt, SyntaxError> {
        let line = self.bump().line; // 'with'
        let mut items = Vec::new();
        loop {
            let expr = self.parse_expr()?;
            let target = if self.eat(&TokenKind::As) {
                Some(self.parse_single_target()?)
            } else {
                None
            };
            items.push(WithItem { expr, target });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::Colon, "':'")?;
        let body = self.parse_suite()?;
        Ok(Stmt {
            kind: StmtKind::With { items, body },
            line,
        })
    }

    fn parse_try(&mut self) -> Result<Stmt, SyntaxError> {
        let line = self.bump().line; // 'try'
        self.expect(&TokenKind::Colon, "':'")?;
        let body = self.parse_suite()?;
        let mut handlers = Vec::new();
        while self.eat(&TokenKind::Except) {
            let mut exc_types = Vec::new();
            let mut name = None;
            if !self.check(&TokenKind::Colon) {
                if self.eat(&TokenKind::LParen) {
                    while !self.check(&TokenKind::RParen) {
                        let (t, _) = self.expect_name("exception type")?;
                        exc_types.push(t);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(&TokenKind::RParen, "')'")?;
                } else {
                    let (t, _) = self.expect_name("exception type")?;
                    exc_types.push(t);
                }
                if self.eat(&TokenKind::As) {
                    let (n, _) = self.expect_name("exception variable name")?;
                    name = Some(n);
                }
            }
            self.expect(&TokenKind::Colon, "':'")?;
            let hbody = self.parse_suite()?;
            handlers.push(ExceptHandler { exc_types, name, body: hbody });
        }
        let else_body = if !handlers.is_empty() && self.eat(&TokenKind::Else) {
            self.expect(&TokenKind::Colon, "':'")?;
            self.parse_suite()?
        } else {
            Vec::new()
        };
        let finally_body = if self.eat(&TokenKind::Finally) {
            self.expect(&TokenKind::Colon, "':'")?;
            self.parse_suite()?
        } else {
            Vec::new()
        };
        if handlers.is_empty() && finally_body.is_empty() {
            return Err(SyntaxError::new(
                line,
                "expected 'except' or 'finally' block",
            ));
        }
        Ok(Stmt {
            kind: StmtKind::Try { body, handlers, else_body, finally_body },
            line,
        })
    }

    fn parse_del_targets(&mut self) -> Result<Vec<Target>, SyntaxError> {
        let mut targets = Vec::new();
        loop {
            let expr = self.parse_expr()?;
            targets.push(expr_to_target(expr)?);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
            if matches!(
                self.peek_kind(),
                TokenKind::Newline | TokenKind::Semicolon | TokenKind::Eof
            ) {
                break;
            }
        }
        Ok(targets)
    }

    fn parse_dotted_name(&mut self, what: &str) -> Result<String, SyntaxError> {
        let (mut name, _) = self.expect_name(what)?;
        while self.eat(&TokenKind::Dot) {
            let (part, _) = self.expect_name(what)?;
            name.push('.');
            name.push_str(&part);
        }
        Ok(name)
    }

    fn parse_import_items(&mut self) -> Result<Vec<ImportItem>, SyntaxError> {
        let mut items = Vec::new();
        loop {
            let name = self.parse_dotted_name("module name")?;
            let alias = if self.eat(&TokenKind::As) {
                Some(self.expect_name("alias name")?.0)
            } else {
                None
            };
            items.push(ImportItem { name, alias });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        Ok(items)
    }

    fn parse_from_import_items(&mut self) -> Result<Vec<ImportItem>, SyntaxError> {
        let paren = self.eat(&TokenKind::LParen);
        let mut items = Vec::new();
        loop {
            if paren && self.check(&TokenKind::RParen) {
                break;
            }
            let (name, _) = self.expect_name("import name")?;
            let alias = if self.eat(&TokenKind::As) {
                Some(self.expect_name("alias name")?.0)
            } else {
                None
            };
            items.push(ImportItem { name, alias });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        if paren {
            self.expect(&TokenKind::RParen, "')'")?;
        }
        if items.is_empty() {
            return Err(SyntaxError::new(self.line(), "expected import name"));
        }
        Ok(items)
    }

    fn parse_target_list(&mut self) -> Result<Target, SyntaxError> {
        let first = self.parse_single_target()?;
        if !self.check(&TokenKind::Comma) {
            return Ok(first);
        }
        let mut items = vec![first];
        while self.eat(&TokenKind::Comma) {
            if matches!(
                self.peek_kind(),
                TokenKind::In | TokenKind::Colon | TokenKind::RParen
            ) {
                break;
            }
            items.push(self.parse_single_target()?);
        }
        Ok(Target::Tuple(items))
    }

    fn parse_single_target(&mut self) -> Result<Target, SyntaxError> {
        if self.eat(&TokenKind::LParen) {
            let t = self.parse_target_list()?;
            self.expect(&TokenKind::RParen, "')'")?;
            return Ok(t);
        }
        if self.eat(&TokenKind::LBracket) {
            let mut items = Vec::new();
            while !self.check(&TokenKind::RBracket) {
                items.push(self.parse_single_target()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(&TokenKind::RBracket, "']'")?;
            return Ok(Target::Tuple(items));
        }
        let expr = self.parse_postfix()?;
        expr_to_target(expr)
    }

    fn parse_tuple_or_expr(&mut self) -> Result<Expr, SyntaxError> {
        let line = self.line();
        let first = self.parse_expr()?;
        if !self.check(&TokenKind::Comma) {
            return Ok(first);
        }
        let mut items = vec![first];
        while self.eat(&TokenKind::Comma) {
            if matches!(
                self.peek_kind(),
                TokenKind::Newline
                    | TokenKind::Semicolon
                    | TokenKind::Eof
                    | TokenKind::Eq
                    | TokenKind::Colon
                    | TokenKind::RParen
                    | TokenKind::RBracket
                    | TokenKind::RBrace
            ) {
                break;
            }
            items.push(self.parse_expr()?);
        }
        Ok(Expr { kind: ExprKind::Tuple(items), line })
    }

    fn parse_expr(&mut self) -> Result<Expr, SyntaxError> {
        if self.check(&TokenKind::Lambda) {
            return self.parse_lambda();
        }
        let line = self.line();
        let expr = self.parse_or()?;
        if self.eat(&TokenKind::If) {
            let cond = self.parse_or()?;
            self.expect(&TokenKind::Else, "'else'")?;
            let else_body = self.parse_expr()?;
            return Ok(Expr {
                kind: ExprKind::Ternary {
                    body: Box::new(expr),
                    cond: Box::new(cond),
                    else_body: Box::new(else_body),
                },
                line,
            });
        }
        Ok(expr)
    }

    fn parse_lambda(&mut self) -> Result<Expr, SyntaxError> {
        let line = self.bump().line; // 'lambda'
        let mut params = Vec::new();
        let mut seen_default = false;
        while !self.check(&TokenKind::Colon) {
            let (pname, pline) = self.expect_name("parameter name")?;
            let default = if self.eat(&TokenKind::Eq) {
                seen_default = true;
                Some(self.parse_expr()?)
            } else {
                if seen_default {
                    return Err(SyntaxError::new(
                        pline,
                        "non-default argument follows default argument",
                    ));
                }
                None
            };
            params.push(Param { name: pname, default });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::Colon, "':'")?;
        let body = self.parse_expr()?;
        Ok(Expr {
            kind: ExprKind::Lambda {
                params,
                body: Box::new(body),
            },
            line,
        })
    }

    fn parse_or(&mut self) -> Result<Expr, SyntaxError> {
        let line = self.line();
        let first = self.parse_and()?;
        if !self.check(&TokenKind::Or) {
            return Ok(first);
        }
        let mut values = vec![first];
        while self.eat(&TokenKind::Or) {
            values.push(self.parse_and()?);
        }
        Ok(Expr {
            kind: ExprKind::BoolOp { op: BoolOp::Or, values },
            line,
        })
    }

    fn parse_and(&mut self) -> Result<Expr, SyntaxError> {
        let line = self.line();
        let first = self.parse_not()?;
        if !self.check(&TokenKind::And) {
            return Ok(first);
        }
        let mut values = vec![first];
        while self.eat(&TokenKind::And) {
            values.push(self.parse_not()?);
        }
        Ok(Expr {
            kind: ExprKind::BoolOp { op: BoolOp::And, values },
            line,
        })
    }

    fn parse_not(&mut self) -> Result<Expr, SyntaxError> {
        if self.check(&TokenKind::Not) {
            let line = self.bump().line;
            let expr = self.parse_not()?;
            return Ok(Expr {
                kind: ExprKind::Unary { op: UnaryOp::Not, expr: Box::new(expr) },
                line,
            });
        }
        self.parse_compare()
    }

    fn parse_compare(&mut self) -> Result<Expr, SyntaxError> {
        let line = self.line();
        let left = self.parse_bitor()?;
        let mut ops = Vec::new();
        loop {
            let op = match self.peek_kind() {
                TokenKind::EqEq => {
                    self.bump();
                    CmpOp::Eq
                }
                TokenKind::NotEq => {
                    self.bump();
                    CmpOp::NotEq
                }
                TokenKind::Lt => {
                    self.bump();
                    CmpOp::Lt
                }
                TokenKind::LtEq => {
                    self.bump();
                    CmpOp::LtEq
                }
                TokenKind::Gt => {
                    self.bump();
                    CmpOp::Gt
                }
                TokenKind::GtEq => {
                    self.bump();
                    CmpOp::GtEq
                }
                TokenKind::In => {
                    self.bump();
                    CmpOp::In
                }
                TokenKind::Not if matches!(self.peek_at(1).map(|t| &t.kind), Some(TokenKind::In)) => {
                    self.bump();
                    self.bump();
                    CmpOp::NotIn
                }
                TokenKind::Is => {
                    self.bump();
                    if self.eat(&TokenKind::Not) {
                        CmpOp::IsNot
                    } else {
                        CmpOp::Is
                    }
                }
                _ => break,
            };
            let right = self.parse_bitor()?;
            ops.push((op, right));
        }
        if ops.is_empty() {
            Ok(left)
        } else {
            Ok(Expr {
                kind: ExprKind::Compare { left: Box::new(left), ops },
                line,
            })
        }
    }

    fn parse_bitor(&mut self) -> Result<Expr, SyntaxError> {
        let mut left = self.parse_bitand()?;
        while self.check(&TokenKind::Pipe) {
            let line = self.bump().line;
            let right = self.parse_bitand()?;
            left = Expr {
                kind: ExprKind::Binary {
                    left: Box::new(left),
                    op: BinOp::BitOr,
                    right: Box::new(right),
                },
                line,
            };
        }
        Ok(left)
    }

    fn parse_bitand(&mut self) -> Result<Expr, SyntaxError> {
        let mut left = self.parse_add()?;
        while self.check(&TokenKind::Amp) {
            let line = self.bump().line;
            let right = self.parse_add()?;
            left = Expr {
                kind: ExprKind::Binary {
                    left: Box::new(left),
                    op: BinOp::BitAnd,
                    right: Box::new(right),
                },
                line,
            };
        }
        Ok(left)
    }

    fn parse_add(&mut self) -> Result<Expr, SyntaxError> {
        let mut left = self.parse_mul()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => break,
            };
            let line = self.bump().line;
            let right = self.parse_mul()?;
            left = Expr {
                kind: ExprKind::Binary {
                    left: Box::new(left),
                    op,
                    right: Box::new(right),
                },
                line,
            };
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<Expr, SyntaxError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                TokenKind::DoubleSlash => BinOp::FloorDiv,
                TokenKind::Percent => BinOp::Mod,
                _ => break,
            };
            let line = self.bump().line;
            let right = self.parse_unary()?;
            left = Expr {
                kind: ExprKind::Binary {
                    left: Box::new(left),
                    op,
                    right: Box::new(right),
                },
                line,
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, SyntaxError> {
        match self.peek_kind() {
            TokenKind::Minus => {
                let line = self.bump().line;
                let expr = self.parse_unary()?;
                Ok(Expr {
                    kind: ExprKind::Unary { op: UnaryOp::Neg, expr: Box::new(expr) },
                    line,
                })
            }
            TokenKind::Plus => {
                let line = self.bump().line;
                let expr = self.parse_unary()?;
                Ok(Expr {
                    kind: ExprKind::Unary { op: UnaryOp::Pos, expr: Box::new(expr) },
                    line,
                })
            }
            _ => self.parse_power(),
        }
    }

    fn parse_power(&mut self) -> Result<Expr, SyntaxError> {
        let left = self.parse_postfix()?;
        if self.check(&TokenKind::DoubleStar) {
            let line = self.bump().line;
            // Right-associative and binds tighter than unary on LHS (`-2 ** 2 == -4`),
            // while allowing unary on RHS (`2 ** -1 == 0.5`).
            let right = self.parse_unary()?;
            return Ok(Expr {
                kind: ExprKind::Binary {
                    left: Box::new(left),
                    op: BinOp::Pow,
                    right: Box::new(right),
                },
                line,
            });
        }
        Ok(left)
    }

    fn parse_postfix(&mut self) -> Result<Expr, SyntaxError> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek_kind() {
                TokenKind::LParen => {
                    let line = self.bump().line;
                    let (args, kwargs) = self.parse_call_args()?;
                    expr = Expr {
                        kind: ExprKind::Call {
                            func: Box::new(expr),
                            args,
                            kwargs,
                        },
                        line,
                    };
                }
                TokenKind::LBracket => {
                    let line = self.bump().line;
                    expr = self.parse_subscript(expr, line)?;
                }
                TokenKind::Dot => {
                    let line = self.bump().line;
                    let (name, _) = self.expect_name("attribute name")?;
                    expr = Expr {
                        kind: ExprKind::Attr { obj: Box::new(expr), name },
                        line,
                    };
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_call_args(&mut self) -> Result<(Vec<Expr>, Vec<(String, Expr)>), SyntaxError> {
        let mut args = Vec::new();
        let mut kwargs = Vec::new();
        let mut seen_kw = false;
        while !self.check(&TokenKind::RParen) {
            if let TokenKind::Name(_) = self.peek_kind() {
                if matches!(self.peek_at(1).map(|t| &t.kind), Some(TokenKind::Eq)) {
                    let (name, _) = self.expect_name("keyword name")?;
                    self.bump(); // '='
                    let val = self.parse_expr()?;
                    kwargs.push((name, val));
                    seen_kw = true;
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                    continue;
                }
            }
            if seen_kw {
                return Err(SyntaxError::new(
                    self.line(),
                    "positional argument follows keyword argument",
                ));
            }
            args.push(self.parse_expr()?);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "')'")?;
        Ok((args, kwargs))
    }

    fn parse_subscript(&mut self, obj: Expr, line: usize) -> Result<Expr, SyntaxError> {
        let start = if self.check(&TokenKind::Colon) {
            None
        } else {
            Some(Box::new(self.parse_expr()?))
        };
        if !self.eat(&TokenKind::Colon) {
            self.expect(&TokenKind::RBracket, "']'")?;
            return Ok(Expr {
                kind: ExprKind::Index {
                    obj: Box::new(obj),
                    index: start.expect("non-slice index"),
                },
                line,
            });
        }
        let stop = if matches!(self.peek_kind(), TokenKind::Colon | TokenKind::RBracket) {
            None
        } else {
            Some(Box::new(self.parse_expr()?))
        };
        let step = if self.eat(&TokenKind::Colon) {
            if self.check(&TokenKind::RBracket) {
                None
            } else {
                Some(Box::new(self.parse_expr()?))
            }
        } else {
            None
        };
        self.expect(&TokenKind::RBracket, "']'")?;
        Ok(Expr {
            kind: ExprKind::Slice {
                obj: Box::new(obj),
                start,
                stop,
                step,
            },
            line,
        })
    }

    fn parse_primary(&mut self) -> Result<Expr, SyntaxError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::None => {
                self.bump();
                Ok(Expr { kind: ExprKind::None, line: tok.line })
            }
            TokenKind::True => {
                self.bump();
                Ok(Expr { kind: ExprKind::Bool(true), line: tok.line })
            }
            TokenKind::False => {
                self.bump();
                Ok(Expr { kind: ExprKind::Bool(false), line: tok.line })
            }
            TokenKind::Int(v) => {
                self.bump();
                Ok(Expr { kind: ExprKind::Int(v), line: tok.line })
            }
            TokenKind::Float(v) => {
                self.bump();
                Ok(Expr { kind: ExprKind::Float(v), line: tok.line })
            }
            TokenKind::Str(_) | TokenKind::FStr(_) => self.parse_string_concat(),
            TokenKind::Name(name) => {
                self.bump();
                Ok(Expr { kind: ExprKind::Name(name), line: tok.line })
            }
            TokenKind::LParen => {
                self.bump();
                if self.eat(&TokenKind::RParen) {
                    return Ok(Expr { kind: ExprKind::Tuple(Vec::new()), line: tok.line });
                }
                let first = self.parse_expr()?;
                if self.eat(&TokenKind::Comma) {
                    let mut items = vec![first];
                    while !self.check(&TokenKind::RParen) {
                        items.push(self.parse_expr()?);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(&TokenKind::RParen, "')'")?;
                    Ok(Expr { kind: ExprKind::Tuple(items), line: tok.line })
                } else {
                    self.expect(&TokenKind::RParen, "')'")?;
                    Ok(first)
                }
            }
            TokenKind::LBracket => self.parse_list_or_comp(),
            TokenKind::LBrace => self.parse_dict_or_set(),
            _ => Err(SyntaxError::new(tok.line, "invalid syntax")),
        }
    }

    fn parse_string_concat(&mut self) -> Result<Expr, SyntaxError> {
        let first_line = self.line();
        let mut has_fstr = false;
        let mut parts: Vec<ParsedFStrPart> = Vec::new();
        let mut plain = String::new();

        while matches!(self.peek_kind(), TokenKind::Str(_) | TokenKind::FStr(_)) {
            match self.bump().kind {
                TokenKind::Str(s) => {
                    if has_fstr {
                        if !s.is_empty() {
                            parts.push(ParsedFStrPart::Text(s));
                        }
                    } else {
                        plain.push_str(&s);
                    }
                }
                TokenKind::FStr(fparts) => {
                    if !has_fstr {
                        has_fstr = true;
                        if !plain.is_empty() {
                            parts.push(ParsedFStrPart::Text(core::mem::take(&mut plain)));
                        }
                    }
                    for part in fparts {
                        match part {
                            FStrPart::Text(t) => parts.push(ParsedFStrPart::Text(t)),
                            FStrPart::Expr { source, line, spec } => {
                                let tokens = lexer::tokenize_from(&source, line)?;
                                let mut sub = Parser {
                                    tokens: &tokens,
                                    pos: 0,
                                    func_depth: self.func_depth,
                                    loop_depth: self.loop_depth,
                                };
                                let expr = sub.parse_expr()?;
                                if !matches!(
                                    sub.peek_kind(),
                                    TokenKind::Newline | TokenKind::Eof
                                ) {
                                    return Err(SyntaxError::new(line, "invalid syntax in f-string"));
                                }
                                parts.push(ParsedFStrPart::Expr { expr, spec });
                            }
                        }
                    }
                }
                _ => unreachable!(),
            }
        }

        if has_fstr {
            Ok(Expr { kind: ExprKind::FStr(parts), line: first_line })
        } else {
            Ok(Expr { kind: ExprKind::Str(plain), line: first_line })
        }
    }

    fn parse_comp_clauses(&mut self) -> Result<Vec<CompClause>, SyntaxError> {
        let mut clauses = Vec::new();
        while self.eat(&TokenKind::For) {
            let target = self.parse_target_list()?;
            self.expect(&TokenKind::In, "'in'")?;
            let iter = self.parse_or()?;
            let mut ifs = Vec::new();
            while self.eat(&TokenKind::If) {
                ifs.push(self.parse_or()?);
            }
            clauses.push(CompClause { target, iter, ifs });
        }
        Ok(clauses)
    }

    fn parse_list_or_comp(&mut self) -> Result<Expr, SyntaxError> {
        let line = self.bump().line; // '['
        if self.eat(&TokenKind::RBracket) {
            return Ok(Expr { kind: ExprKind::List(Vec::new()), line });
        }
        let first = self.parse_expr()?;
        if self.check(&TokenKind::For) {
            let clauses = self.parse_comp_clauses()?;
            self.expect(&TokenKind::RBracket, "']'")?;
            return Ok(Expr {
                kind: ExprKind::ListComp {
                    elt: Box::new(first),
                    clauses,
                },
                line,
            });
        }
        let mut items = vec![first];
        while self.eat(&TokenKind::Comma) {
            if self.check(&TokenKind::RBracket) {
                break;
            }
            items.push(self.parse_expr()?);
        }
        self.expect(&TokenKind::RBracket, "']'")?;
        Ok(Expr { kind: ExprKind::List(items), line })
    }

    fn parse_dict_or_set(&mut self) -> Result<Expr, SyntaxError> {
        let line = self.bump().line; // '{'
        if self.eat(&TokenKind::RBrace) {
            return Ok(Expr { kind: ExprKind::Dict(Vec::new()), line });
        }
        let first = self.parse_expr()?;
        if !self.eat(&TokenKind::Colon) {
            let mut items = vec![first];
            while self.eat(&TokenKind::Comma) {
                if self.check(&TokenKind::RBrace) {
                    break;
                }
                items.push(self.parse_expr()?);
            }
            self.expect(&TokenKind::RBrace, "'}'")?;
            return Ok(Expr { kind: ExprKind::Set(items), line });
        }
        let first_val = self.parse_expr()?;
        if self.check(&TokenKind::For) {
            let clauses = self.parse_comp_clauses()?;
            self.expect(&TokenKind::RBrace, "'}'")?;
            return Ok(Expr {
                kind: ExprKind::DictComp {
                    key: Box::new(first),
                    value: Box::new(first_val),
                    clauses,
                },
                line,
            });
        }
        let mut entries = vec![(first, first_val)];
        while self.eat(&TokenKind::Comma) {
            if self.check(&TokenKind::RBrace) {
                break;
            }
            let key = self.parse_expr()?;
            self.expect(&TokenKind::Colon, "':'")?;
            let val = self.parse_expr()?;
            entries.push((key, val));
        }
        self.expect(&TokenKind::RBrace, "'}'")?;
        Ok(Expr { kind: ExprKind::Dict(entries), line })
    }
}

fn expr_to_target(expr: Expr) -> Result<Target, SyntaxError> {
    let line = expr.line;
    match expr.kind {
        ExprKind::Name(name) => Ok(Target::Name(name)),
        ExprKind::Attr { obj, name } => Ok(Target::Attr { obj: *obj, name }),
        ExprKind::Index { obj, index } => Ok(Target::Index { obj: *obj, index: *index }),
        ExprKind::Tuple(items) | ExprKind::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(expr_to_target(item)?);
            }
            Ok(Target::Tuple(out))
        }
        ExprKind::None | ExprKind::Bool(_) | ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Str(_) => {
            Err(SyntaxError::new(line, "cannot assign to literal"))
        }
        _ => Err(SyntaxError::new(line, "cannot assign to expression")),
    }
}
