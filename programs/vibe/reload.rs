//! Troca o código de um programa com janela sem o recomeçar: o novo entra logo no ciclo em
//! que o antigo ia, com as variáveis como estavam.
//!
//! Do que está antes do ciclo só se faz outra vez o que faz falta: as variáveis novas, as
//! que passaram a começar com outro valor, e as que são só uma conta entre constantes.

use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use super::compiler::{Structure, Type};
use super::parser::{Expr, ExprKind, Program, Statement, StatementKind};
use super::registers;

/// Um ciclo que mostra imagens, desses em que um jogo passa a vida.
fn is_frames(statement: &Statement) -> bool {
    fn shows(value: &Expr) -> bool {
        matches!(&value.kind, ExprKind::Call(name, _) if name == "frame") || registers::parts(value).into_iter().any(shows)
    }
    fn any(block: &[Statement]) -> bool {
        block.iter().any(|statement| match &statement.kind {
            StatementKind::Let(_, _, value) | StatementKind::Do(value) | StatementKind::Assign(_, _, value) => shows(value),
            StatementKind::If(cases, otherwise) => cases.iter().any(|(condition, block)| shows(condition) || any(block)) || any(otherwise),
            StatementKind::Block(block) => any(block),
            _ => is_frames(statement),
        })
    }
    match &statement.kind {
        StatementKind::While(condition, block) => shows(condition) || any(block),
        StatementKind::Loop(block) => any(block),
        _ => false,
    }
}

/// Está escrito o mesmo, seja em que linha for?
fn same(a: &Expr, b: &Expr) -> bool {
    let alike = match (&a.kind, &b.kind) {
        (ExprKind::Int(a), ExprKind::Int(b)) => a == b,
        (ExprKind::Float(a), ExprKind::Float(b)) => a == b,
        (ExprKind::Bool(a), ExprKind::Bool(b)) => a == b,
        (ExprKind::Text(a), ExprKind::Text(b)) | (ExprKind::Name(a), ExprKind::Name(b)) => a == b,
        (ExprKind::Call(a, _), ExprKind::Call(b, _)) | (ExprKind::Field(_, a), ExprKind::Field(_, b)) => a == b,
        (ExprKind::Make(a, x), ExprKind::Make(b, y)) => a == b && x.iter().map(|(name, _)| name).eq(y.iter().map(|(name, _)| name)),
        (ExprKind::Binary(a, ..), ExprKind::Binary(b, ..)) => a == b,
        (ExprKind::Arrow(a, _), ExprKind::Arrow(b, _)) => a == b,
        (a, b) => core::mem::discriminant(a) == core::mem::discriminant(b),
    };
    let (a, b) = (registers::parts(a), registers::parts(b));
    alike && a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
}

/// Uma conta que dá sempre o mesmo, só com números, textos e outras destas.
fn is_steady(value: &Expr, steady: &BTreeSet<&str>, others: &BTreeSet<&str>) -> bool {
    let fine = match &value.kind {
        ExprKind::Name(name) => steady.contains(name.as_str()) || !others.contains(name.as_str()),
        ExprKind::List(_) | ExprKind::Map(_) | ExprKind::Make(..) | ExprKind::Call(..) | ExprKind::Index(..) | ExprKind::Field(..) | ExprKind::Arrow(..) => false,
        _ => true,
    };
    fine && registers::parts(value).into_iter().all(|part| is_steady(part, steady, others))
}

/// O programa novo, pronto a continuar o antigo, e os nomes das variáveis que ficam com o
/// valor que tinham. `line` é a linha em que o antigo ia, fora das funções.
pub fn resume(old: &Program, line: u32, mut new: Program) -> Option<(Program, Vec<String>)> {
    // As linhas de cada ficheiro vão por ordem, e um ficheiro nunca se mete no meio de um ciclo.
    let file = |line: u32| line >> super::abi::LINE_BITS;
    let at = old.main.iter().rposition(|statement| file(statement.line) == file(line) && statement.line <= line)?;
    if !is_frames(&old.main[at]) {
        return None;
    }
    let number = old.main[..at].iter().filter(|statement| is_frames(statement)).count();
    let start = new.main.iter().enumerate().filter(|(_, statement)| is_frames(statement)).nth(number)?.0;

    let mut kept = Vec::new();
    let mut again = Vec::new();
    {
        let changed = registers::changed(&new);
        let (mut steady, mut others) = (BTreeSet::new(), BTreeSet::new());
        for statement in &new.main[..start] {
            let StatementKind::Let(name, kind, value) = &statement.kind else {
                again.push(false);
                continue;
            };
            let before = old.main[..at].iter().find_map(|statement| match &statement.kind {
                StatementKind::Let(other, kind, value) if other == name => Some((kind, value)),
                _ => None,
            });
            let is_constant = !changed.contains(name.as_str()) && is_steady(value, &steady, &others);
            others.insert(name);
            if is_constant {
                steady.insert(name.as_str());
            }
            let as_before = before.is_some_and(|(other, before)| kind == other && same(value, before));
            again.push(is_constant || !as_before);
            if !is_constant && as_before {
                kept.push(name.clone());
            }
        }
    }
    let rest = new.main.split_off(start);
    let first = core::mem::take(&mut new.main).into_iter().zip(again).filter_map(|(statement, again)| match statement {
        _ if again => Some(statement),
        Statement { line, kind: StatementKind::Let(..) } => Some(Statement { line, kind: StatementKind::Kept(Box::new(statement)) }),
        _ => None,
    });
    new.main = first.chain(rest).collect();
    Some((new, kept))
}

/// Um valor deste tipo do programa antigo serve ao novo?
pub fn same_type((a, old): (&Type, &[Structure]), (b, new): (&Type, &[Structure])) -> bool {
    fn look(a: &Type, old: &[Structure], b: &Type, new: &[Structure], seen: &mut Vec<(usize, usize)>) -> bool {
        match (a, b) {
            (Type::List(a), Type::List(b)) => look(a, old, b, new, seen),
            (Type::Map(key, a), Type::Map(other, b)) => key == other && look(a, old, b, new, seen),
            (Type::Structure(a), Type::Structure(b)) => {
                // Uma estrutura pode ter-se a si própria lá dentro.
                if seen.contains(&(*a, *b)) {
                    return true;
                }
                seen.push((*a, *b));
                let (a, b) = (&old[*a], &new[*b]);
                a.name == b.name && a.fields.len() == b.fields.len() && a.fields.iter().zip(&b.fields).all(|((name, a), (other, b))| name == other && look(a, old, b, new, seen))
            }
            (a, b) => a == b,
        }
    }
    look(a, old, b, new, &mut Vec::new())
}
