//! `nomes.filter(nome => len(nome) > 3)`: o ciclo escreve-se logo ali, com a conta no meio.
//! Por isso ela vê as variáveis todas à volta, e não há funções para guardar.

use super::*;

impl Compiler {
    /// Faz `body` com cada coisa da lista. O resultado fica em x0.
    pub(super) fn call_arrow(&mut self, name: &str, list: &Expr, names: &[String], body: &Expr, hint: Option<&Type>, line: u32) -> Result<Type> {
        let before = (self.locals, self.held.len());
        let (items, _) = self.hidden(Type::Text, line)?;
        let (counter, choice) = self.hidden(Type::Int, line)?;
        let (out, _) = self.hidden(if name == "count" { Type::Int } else { Type::Text }, line)?;
        let inside = match self.expression(list, None)? {
            Type::List(inside) => *inside,
            Type::Text => {
                self.call("@letters", line);
                Type::Text
            }
            Type::Map(..) => return mistake(line, alloc::format!("{name} anda por listas; num dicionário usa keys(...) ou values(...)")),
            other => return mistake(line, alloc::format!("{name} anda por listas e isto é {}", self.show(&other))),
        };
        self.keep_in(X(0), &items);
        self.number(0, 0);
        self.keep_in(X(0), &counter);
        // De que é a lista nova só se sabe depois da conta.
        let made = self.code.len();
        match name {
            "map" | "sort" | "filter" => {
                self.number(0, inside.is_object().into());
                self.call("@list", line);
                self.keep_in(X(0), &out);
            }
            "count" => self.keep_in(X(0), &out),
            _ => {}
        }

        let start = self.code.len();
        self.maybe_collect(line)?;
        let end = self.past_end(&items, &counter);
        let known = self.notes.variables.len();
        self.scopes.push(Vec::new());
        let mut item = None;
        for (index, name) in names.iter().enumerate() {
            let variable = if index + 1 < names.len() {
                let at = self.reach(&counter, 2);
                let variable = self.declare_variable(name, Type::Int, line)?;
                self.keep_in(at, &variable);
                variable
            } else {
                let at = self.item_of(&items, &counter, &inside);
                let variable = self.declare_variable(name, inside.clone(), line)?;
                self.keep_in(at, &variable);
                variable
            };
            item = Some(variable);
        }
        let mut found = Vec::new();
        let mut kind = inside;
        match name {
            "map" | "sort" => {
                let wanted = match hint {
                    Some(Type::List(wanted)) if name == "map" => Some(&**wanted),
                    _ => None,
                };
                let (given, mut at) = self.value(body, wanted)?;
                kind = given;
                match (wanted, &kind) {
                    (_, Type::Nothing) => return mistake(body.line, "isto não dá nenhum valor; para só fazer algo com cada coisa usa for"),
                    (Some(Type::Float), Type::Int) => {
                        at = self.convert_at(&kind, &Type::Float, at, line)?;
                        kind = Type::Float;
                    }
                    (_, kind) if name == "sort" && !matches!(kind, Type::Int | Type::Float | Type::Text | Type::Bool) => {
                        return mistake(body.line, alloc::format!("só se ordena por números ou por textos e isto é {}", self.show(kind)));
                    }
                    _ => {}
                }
                self.push_to(&out, at, line);
                self.code[made] = movz(0, kind.is_object().into(), 0);
            }
            "filter" | "count" => {
                let skip = self.jump(body, false)?;
                match &item {
                    Some(item) if name == "filter" => {
                        let at = self.reach(item, 1);
                        self.push_to(&out, at, line);
                    }
                    _ => self.step(&out),
                }
                self.land(&skip, line)?;
            }
            // Destas sai-se assim que se sabe.
            _ => found = self.jump(body, name != "all")?,
        }
        self.scopes.pop();
        self.forget(known);
        self.advance(&counter, choice);
        self.back_to(start);
        self.land(&[end], line)?;

        let result = match name {
            "map" | "filter" => {
                let at = self.reach(&out, 0);
                self.settle(at, X(0));
                Type::List(Box::new(kind))
            }
            "sort" => {
                let (items, keys) = (self.reach(&items, 0), self.reach(&out, 1));
                self.settle(items, X(0));
                self.settle(keys, X(1));
                let number = self.type_number(&kind);
                self.number(2, number as i64);
                self.call("@sort_by", line);
                Type::Nothing
            }
            "count" => {
                let at = self.reach(&out, 0);
                self.settle(at, X(0));
                Type::Int
            }
            _ => {
                self.number(0, if name == "find" { -1 } else { (name == "all").into() });
                let done = self.hole(b(0));
                self.land(&found, line)?;
                if name == "find" {
                    let at = self.reach(&counter, 0);
                    self.settle(at, X(0));
                } else {
                    self.number(0, (name == "any").into());
                }
                self.land(&[done], line)?;
                if name == "find" { Type::Int } else { Type::Bool }
            }
        };
        self.let_go(before);
        Ok(result)
    }

    /// Junta um valor ao fim de uma lista.
    fn push_to(&mut self, list: &Variable, value: At, line: u32) {
        self.settle(value, X(1));
        let list = self.reach(list, 0);
        self.settle(list, X(0));
        self.call("push", line);
    }
}
