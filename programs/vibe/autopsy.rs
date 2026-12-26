//! Quando um programa para com um erro, ou porque o mandaram parar, mostra a linha, o que lá valia cada variável, e
//! por onde se chegou a ela.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use super::compiler::{Known, Notes, Place};
use super::places;
use super::system;

/// Quantas chamadas se mostram a contar do erro, e quantas a contar do princípio.
const NEAR: usize = 3;
const FAR: usize = 2;
/// Letras de cada valor que se mostram.
const MAX_VALUE: usize = 60;

pub struct Scene<'a> {
    pub names: &'a [String],
    pub notes: &'a Notes,
    /// Onde está o código, e a parte da pilha que ele já usou.
    pub code: Range<usize>,
    pub stack: Range<usize>,
    pub table: &'a [u64],
}

/// Uma função a meio: a instrução em que ia, e a moldura dela na pilha.
#[derive(Clone, Copy)]
struct Call {
    at: u32,
    frame: usize,
}

impl Scene<'_> {
    /// As funções que estão a meio, a começar pela última. `frame` é a moldura de quem
    /// pergunta: cada uma guarda a de quem a chamou e o sítio onde voltar.
    fn calls(&self, frame: usize) -> impl Iterator<Item = Call> + '_ {
        let first = self.notes.functions.first().map_or(0, |(start, _)| *start);
        let mut frame = frame;
        core::iter::from_fn(move || loop {
            if !self.stack.contains(&frame) || !self.stack.contains(&(frame + 15)) || frame % 16 != 0 {
                return None;
            }
            let [next, back] = unsafe { *(frame as *const [usize; 2]) };
            // A pilha cresce para baixo: quem chamou está sempre acima.
            if next <= frame {
                return None;
            }
            frame = next;
            // A chamada é a instrução antes de onde se volta, e pode ser a última de todas.
            let call = back.wrapping_sub(4);
            if self.code.contains(&call) {
                let at = ((call - self.code.start) / 4) as u32;
                return (at >= first).then_some(Call { at: self.notes.origin(at), frame });
            }
        })
    }

    fn value(&self, place: Place, frame: usize) -> Option<i64> {
        let address = match place {
            Place::Local(number) => frame - 8 * (number + 1),
            Place::Parameter(number) => frame + 8 * (2 + 2 * number),
            Place::Table(slot, _) => return self.table.get(slot).map(|value| *value as i64),
        };
        self.stack.contains(&address).then(|| unsafe { *(address as *const i64) })
    }

    /// "a = [1], n = 3": o que valem os nomes que aparecem nesta linha.
    fn values(&self, call: Call, main: Option<Call>, line: &str, describe: &dyn Fn(i64, usize) -> String) -> String {
        let mut out = String::new();
        let words = line.split(|letter: char| !letter.is_alphanumeric() && letter != '_').filter(|word| !word.is_empty());
        let mut done: Vec<&str> = Vec::new();
        for word in words {
            if done.contains(&word) {
                continue;
            }
            done.push(word);
            // As de dentro escondem as de fora. As de fora só existem se o programa já lá passou.
            let known = self.notes.variables.iter().rev().filter(|known| known.name == word);
            let seen = known.clone().find(|known| !matches!(known.place, Place::Table(..)) && known.range.contains(&call.at));
            let seen = seen.or_else(|| known.clone().find(|known| matches!(known.place, Place::Table(..)) && main.is_some_and(|main| known.range.start <= main.at)));
            let Some(known) = seen else { continue };
            let Some(value) = self.value(known.place, call.frame).filter(|value| *value != 0 || !known.is_object) else { continue };
            let mut text = describe(value, known.kind);
            if let Some((end, _)) = text.char_indices().nth(MAX_VALUE) {
                text.truncate(end);
                text.push_str("...");
            }
            out.push_str(if out.is_empty() { "" } else { ", " });
            out.push_str(&alloc::format!("{word} = {text}"));
        }
        out
    }

    /// Quantas funções estão a meio, a contar com o que está fora delas, e até onde se
    /// chegou nisso.
    pub fn reached(&self, frame: usize) -> (usize, u32) {
        self.calls(frame).fold((0, 0), |(count, _), call| (count + 1, call.at))
    }

    /// As variáveis que existem na instrução `at` de uma função com esta moldura: as dela, pela
    /// ordem em que se fizeram, e as de fora de todas que já têm valor.
    pub fn variables(&self, at: u32, frame: usize) -> Vec<(&Known, i64)> {
        let here = Call { at, frame };
        let main = self.calls(frame).last().unwrap_or(here);
        let is_global = |known: &Known| matches!(known.place, Place::Table(..));
        let mut own: Vec<(&Known, i64)> = Vec::new();
        // As de dentro escondem as de fora.
        let known = || self.notes.variables.iter().rev();
        let inner = known().filter(|known| !is_global(known) && known.range.contains(&at));
        let outer = known().filter(|known| is_global(known) && known.range.start <= main.at);
        for known in inner.chain(outer) {
            let value = self.value(known.place, frame).filter(|value| *value != 0 || !known.is_object);
            if let Some(value) = value.filter(|_| own.iter().all(|(other, _)| other.name != known.name)) {
                own.push((known, value));
            }
        }
        own.sort_by_key(|(known, _)| (is_global(known), known.range.start));
        own
    }

    /// Mostra tudo no terminal. Devolve o que valiam as variáveis da linha do erro, que
    /// é `line`. `describe` escreve um valor, dado o número do tipo.
    pub fn show(&self, frame: usize, line: u32, describe: &dyn Fn(i64, usize) -> String) -> String {
        let (count, main) = self.calls(frame).fold((0, None), |(count, _), call| (count + 1, Some(call)));
        let mut first = String::new();
        let mut before = "";
        for (index, call) in self.calls(frame).enumerate() {
            let line = if index == 0 { line } else { self.notes.line(call.at) };
            let name = self.notes.function(call.at);
            if index >= NEAR && index + FAR < count {
                if index == NEAR {
                    println!("  ... e mais {} chamadas pelo meio", count - NEAR - FAR);
                }
                before = name;
                continue;
            }
            if index > 0 {
                let place = places::whereabouts(self.names, line);
                println!("  {before} foi chamada em {place}", place = place.trim_end());
            }
            before = name;
            let (file, number) = places::place(self.names, line);
            let source = system::read_file(file).ok().and_then(|text| String::from_utf8(text).ok()).unwrap_or_default();
            let Some(text) = source.lines().nth(number as usize - 1) else { continue };
            println!("    {}", text.trim());
            let values = self.values(call, main, text, describe);
            if !values.is_empty() {
                println!("    {values}");
            }
            if index == 0 {
                first = values;
            }
        }
        first
    }
}
