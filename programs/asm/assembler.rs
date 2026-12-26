//! De um texto em Assembly para um programa pronto a pôr em memória. Lê-se tudo uma vez
//! para saber onde fica cada coisa, e só depois se escrevem as instruções.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::abi::LINE_BITS;
use super::encode::{condition, Encoder, Value};
use super::macros::{self, Line, Macro};
use super::places::{beside, place};
use super::syntax::{tokens, versioned, Class, Expr, Known, Operand, Reader, Register, Token};

/// Onde está o erro, a contar do um e com o ficheiro como em `places.rs`, e o que é.
#[derive(Debug, PartialEq)]
pub struct Mistake {
    pub line: u32,
    pub text: String,
}

type Result<T> = core::result::Result<T, String>;

const PAGE: u64 = 4096;
/// O código e os dados que vão no ficheiro, e a memória a zeros.
const MAX_SIZE: usize = 8 << 20;
const MAX_EMPTY: u64 = 64 << 20;
/// Macros dentro de macros, e quantas linhas se fazem ao todo: mais é um engano que não acaba.
const MAX_DEPTH: usize = 40;
const MAX_STEPS: usize = 2_000_000;
const MAX_FILES: usize = 200;

/// A linha de dentro de uma macro, e o nome dela, que deu origem a isto.
type Origin = Option<(Rc<str>, u32)>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Section {
    Text,
    Data,
    /// Só se sabe o tamanho: começa a zeros.
    Empty,
}

/// Um número ou um sítio, antes de se saber onde ficam as partes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    section: Option<Section>,
    number: i64,
}

enum Piece {
    Instruction(String, Vec<Operand>),
    /// `ldr x0, =conta`, com o número da constante guardada ao fim do código.
    Load(Register, usize),
    /// Números deste tamanho em bytes.
    Numbers(usize, Vec<Expr>),
}

struct Statement {
    /// Uma macro conta como a linha onde foi escrita.
    line: u32,
    origin: Origin,
    section: Section,
    offset: u64,
    /// Quantas linhas com `1:` já houve, para saber quais estão para trás.
    order: usize,
    piece: Piece,
}

/// Uma constante grande, guardada ao pé do código que a usa.
struct Constant {
    line: u32,
    origin: Origin,
    size: usize,
    value: Expr,
    here: Place,
    order: usize,
    offset: u64,
}

/// O programa montado.
#[derive(Debug, Default)]
pub struct Assembled {
    pub base: u64,
    pub text: Vec<u8>,
    pub data: Vec<u8>,
    /// Quantos bytes a zeros vêm a seguir aos dados.
    pub empty: u64,
    pub entry: u64,
    /// O número de cada instrução e a linha dela.
    pub places: Vec<(u32, u32)>,
}

impl Assembled {
    pub fn data_address(&self) -> u64 {
        self.base + (self.text.len() as u64).next_multiple_of(PAGE)
    }
}

/// Porque se parou: por causa desta linha, ou de outra que ela mandou fazer.
enum Stop {
    Here(String),
    Inside(Mistake),
}

impl From<String> for Stop {
    fn from(text: String) -> Self {
        Self::Here(text)
    }
}

impl From<&str> for Stop {
    fn from(text: &str) -> Self {
        Self::Here(text.into())
    }
}

impl From<Mistake> for Stop {
    fn from(mistake: Mistake) -> Self {
        Self::Inside(mistake)
    }
}

struct Assembler<'a> {
    /// Os nomes que já vêm feitos.
    constants: &'a [(&'a str, i64)],
    /// Os ficheiros de que o programa é feito, e quem vai buscar os outros.
    files: &'a mut Vec<String>,
    read: &'a mut dyn FnMut(&str) -> Result<Vec<u8>>,
    known: Known,
    macros: BTreeMap<String, Rc<Macro>>,
    /// Quantas macros já se usaram, e quantas linhas já se fizeram.
    uses: u32,
    steps: usize,
    origin: Origin,
    names: BTreeMap<String, Place>,
    /// Os sítios com número, pela ordem em que aparecem.
    near: Vec<(u32, Place)>,
    section: Section,
    text: Vec<u8>,
    data: Vec<u8>,
    empty: u64,
    statements: Vec<Statement>,
    pool: Vec<Constant>,
    /// As constantes daqui para trás já têm sítio.
    settled: usize,
}

/// O que não muda nada aqui, mas aparece em programas feitos para outros sítios.
const IGNORED: [&str; 14] =
    [".global", ".globl", ".type", ".size", ".extern", ".local", ".weak", ".hidden", ".cpu", ".arch", ".file", ".ident", ".arch_extension", ".p2alignl"];

impl Assembler<'_> {
    fn bytes(&mut self) -> Result<&mut Vec<u8>> {
        match self.section {
            Section::Text => Ok(&mut self.text),
            Section::Data => Ok(&mut self.data),
            Section::Empty => Err("a .bss começa toda a zeros: aqui só cabe .space. Para guardar valores usa .data".into()),
        }
    }

    fn offset(&self) -> u64 {
        match self.section {
            Section::Text => self.text.len() as u64,
            Section::Data => self.data.len() as u64,
            Section::Empty => self.empty,
        }
    }

    fn here(&self) -> Place {
        Place { section: Some(self.section), number: self.offset() as i64 }
    }

    /// Mais bytes nesta parte.
    fn grow(&mut self, count: u64, fill: u8) -> Result<()> {
        if self.section == Section::Empty {
            self.empty = self.empty.checked_add(count).filter(|size| *size <= MAX_EMPTY).ok_or("isso é memória a mais")?;
            return Ok(());
        }
        let bytes = self.bytes()?;
        let size = usize::try_from(count).ok().and_then(|count| bytes.len().checked_add(count)).filter(|size| *size <= MAX_SIZE);
        bytes.resize(size.ok_or("o programa é grande demais")?, fill);
        Ok(())
    }

    fn align(&mut self, to: u64) -> Result<()> {
        let missing = self.offset().next_multiple_of(to) - self.offset();
        if self.section == Section::Text && missing % 4 == 0 {
            for _ in 0..missing / 4 {
                self.grow(0, 0)?;
                self.text.extend_from_slice(&0xd503_201f_u32.to_le_bytes());
            }
            return Ok(());
        }
        self.grow(missing, 0)
    }

    /// Faz uma conta. `here` é o sítio onde ela está escrita e `order` quantos números de
    /// sítio havia antes.
    fn work_out(&self, expr: &Expr, here: Place, order: usize) -> Result<Place> {
        let plain = |number| Place { section: None, number };
        Ok(match expr {
            Expr::Number(number) => plain(*number),
            Expr::Here => here,
            Expr::Name(name) => match self.names.get(name) {
                Some(place) => *place,
                None => {
                    let known = self.constants.iter().find(|(other, _)| other == name).map(|(_, number)| plain(*number));
                    known.ok_or_else(|| missing(name))?
                }
            },
            Expr::Near(number, ahead) => {
                let (before, after) = self.near.split_at(order.min(self.near.len()));
                let is_it = |(other, _): &&(u32, Place)| other == number;
                let found = if *ahead { after.iter().find(is_it) } else { before.iter().rev().find(is_it) };
                found.map(|(_, place)| *place).ok_or_else(|| alloc::format!("não há nenhum {number}: {}", if *ahead { "daqui para baixo" } else { "daqui para cima" }))?
            }
            Expr::Unary(sign, inside) => {
                let inside = self.work_out(inside, here, order)?;
                match *sign {
                    "+" => inside,
                    _ if inside.section.is_some() => return Err("com um endereço só se pode somar e subtrair".into()),
                    "!" => plain((inside.number == 0).into()),
                    "-" => plain(inside.number.wrapping_neg()),
                    _ => plain(!inside.number),
                }
            }
            Expr::Binary(operator, left, right) => {
                let (left, right) = (self.work_out(left, here, order)?, self.work_out(right, here, order)?);
                let (a, b) = (left.number, right.number);
                match (*operator, left.section, right.section) {
                    ("+", section, None) | ("+", None, section) => Place { section, number: a.wrapping_add(b) },
                    ("-", section, None) => Place { section, number: a.wrapping_sub(b) },
                    ("-", Some(one), Some(other)) if one == other => plain(a.wrapping_sub(b)),
                    // Uma comparação certa vale -1, como no clang, e as outras contas de sim ou não 1.
                    ("==" | "!=" | "<>" | "<" | "<=" | ">" | ">=", one, other) if one == other => {
                        let holds = match *operator {
                            "==" => a == b,
                            "<" => a < b,
                            "<=" => a <= b,
                            ">" => a > b,
                            ">=" => a >= b,
                            _ => a != b,
                        };
                        plain(-i64::from(holds))
                    }
                    (_, None, None) => plain(match *operator {
                        "*" => a.wrapping_mul(b),
                        "/" | "%" if b == 0 => return Err("não se pode dividir por zero".into()),
                        "/" => a.wrapping_div(b),
                        "%" => a.wrapping_rem(b),
                        "<<" | ">>" if !(0..64).contains(&b) => return Err("só se pode deslocar de 0 a 63".into()),
                        "<<" => a << b,
                        ">>" => ((a as u64) >> b) as i64,
                        "&" => a & b,
                        "|" => a | b,
                        "&&" => (a != 0 && b != 0).into(),
                        "||" => (a != 0 || b != 0).into(),
                        _ => a ^ b,
                    }),
                    _ => return Err("com endereços só se pode somar um número, ou subtrair dois da mesma parte".into()),
                }
            }
        })
    }

    /// Uma conta que já tem de se poder fazer, porque dela depende onde fica o resto.
    fn now(&self, expr: &Expr) -> Result<i64> {
        let place = self.work_out(expr, self.here(), self.near.len())?;
        if place.section.is_some() { Err("aqui tem de ser um número, e não um endereço".into()) } else { Ok(place.number) }
    }

    fn define(&mut self, name: &str, place: Place) -> Result<()> {
        if Register::named(name).is_some() {
            return Err(alloc::format!("{name} é um registo: escolhe outro nome"));
        }
        if self.names.insert(name.to_string(), place).is_some() {
            let hint = if self.origin.is_some() { ". Numa macro usa 1: ou acaba o nome com \\@" } else { "" };
            return Err(alloc::format!("já há outro {name}{hint}"));
        }
        Ok(())
    }

    /// Um nome de `.set`, que pode ir mudando de valor pelo programa abaixo.
    fn change(&mut self, name: &str, place: Place) -> Result<()> {
        let version = match self.known.versions.get(name) {
            Some(version) => version + 1,
            None => {
                self.define(name, place)?;
                0
            }
        };
        self.known.versions.insert(name.into(), version);
        self.names.insert(name.into(), place);
        self.names.insert(versioned(name, version), place);
        Ok(())
    }

    fn push(&mut self, line: u32, piece: Piece, size: usize) -> Result<()> {
        self.bytes()?;
        self.statements.push(Statement { line, origin: self.origin.clone(), section: self.section, offset: self.offset(), order: self.near.len(), piece });
        self.grow(size as u64, 0)
    }

    /// Põe aqui as constantes que os `ldr x0, =conta` pediram.
    fn settle(&mut self) -> Result<()> {
        let section = core::mem::replace(&mut self.section, Section::Text);
        for index in self.settled..self.pool.len() {
            let size = self.pool[index].size as u64;
            self.grow(self.offset().next_multiple_of(size) - self.offset(), 0)?;
            self.pool[index].offset = self.text.len() as u64;
            self.grow(size, 0)?;
        }
        self.settled = self.pool.len();
        self.section = section;
        Ok(())
    }

    fn statement(&mut self, line: u32, words: &[Token]) -> Result<()> {
        // Pode haver vários nomes antes da instrução.
        let mut words = words;
        loop {
            match words {
                [Token::Word(name), Token::Symbol(":"), rest @ ..] => {
                    self.define(name, self.here())?;
                    words = rest;
                }
                [Token::Number(number), Token::Symbol(":"), rest @ ..] => {
                    let number = u32::try_from(*number).map_err(|_| "esse número é grande demais")?;
                    self.near.push((number, self.here()));
                    words = rest;
                }
                _ => break,
            }
        }
        // A fila de nomes empresta-se a quem lê, e volta no fim.
        let known = core::mem::take(&mut self.known);
        let changes = self.one(line, words, &known);
        self.known = known;
        if let Some((name, value)) = changes? {
            self.change(&name, value)?;
        }
        Ok(())
    }

    /// Uma linha já sem os nomes do princípio. Devolve os que ela muda.
    fn one(&mut self, line: u32, words: &[Token], known: &Known) -> Result<Option<(String, Place)>> {
        let mut reader = Reader::new(words, known);
        match words {
            [] => return Ok(None),
            [Token::Word(name), Token::Symbol("="), ..] => {
                (reader.next(), reader.next());
                let value = reader.expression()?;
                reader.finish()?;
                let value = self.work_out(&value, self.here(), self.near.len())?;
                return Ok(Some((name.clone(), value)));
            }
            _ => {}
        }
        let name = reader.word()?.to_ascii_lowercase();
        if name.starts_with('.') {
            return self.directive(line, &name, &mut reader);
        }
        let operands = reader.operands()?;
        if self.section != Section::Text {
            return Err("isto é uma instrução, e aqui estão os dados: falta .text antes".into());
        }
        if self.text.len() % 4 != 0 {
            return Err("uma instrução tem de começar num múltiplo de 4: põe .balign 4 antes".into());
        }
        let piece = match &operands[..] {
            [Operand::Register(register), Operand::Literal(value)] if name == "ldr" && !register.is_stack => self.load(line, *register, value)?,
            _ => Piece::Instruction(name, operands),
        };
        self.push(line, piece, 4)?;
        Ok(None)
    }

    /// Um número grande não cabe numa instrução: ou é dos que cabem num `mov`, ou
    /// guarda-se ao fim do código e lê-se de lá.
    fn load(&mut self, line: u32, register: Register, value: &Expr) -> Result<Piece> {
        if register.is_general() {
            if let Ok(Place { section: None, number }) = self.work_out(value, self.here(), self.near.len()) {
                let size = if register.class == Class::X { 4 } else { 2 };
                if (0..size).any(|place| number & !(0xffff << (place * 16)) == 0) {
                    let operands = Vec::from([Operand::Register(register), Operand::Number(Expr::Number(number))]);
                    return Ok(Piece::Instruction("mov".into(), operands));
                }
            }
        }
        let size = match register.class {
            Class::X | Class::D => 8,
            Class::W | Class::S => 4,
            _ => return Err("assim só se enchem registos x, w, d ou s".into()),
        };
        // Um nome vale sempre o mesmo; `1f` e `.` dependem do sítio.
        let same = |other: &Constant| other.size == size && other.value == *value && matches!(value, Expr::Name(_) | Expr::Number(_));
        let index = match self.pool[self.settled..].iter().position(same) {
            Some(index) => self.settled + index,
            None => {
                self.pool.push(Constant { line, origin: self.origin.clone(), size, value: value.clone(), here: self.here(), order: self.near.len(), offset: 0 });
                self.pool.len() - 1
            }
        };
        Ok(Piece::Load(register, index))
    }

    fn directive(&mut self, line: u32, name: &str, reader: &mut Reader) -> Result<Option<(String, Place)>> {
        match name {
            ".text" => self.section = Section::Text,
            ".data" | ".rodata" => self.section = Section::Data,
            ".bss" => self.section = Section::Empty,
            ".section" => {
                let name = reader.word()?;
                self.section = match name {
                    _ if name.starts_with(".text") => Section::Text,
                    _ if name.starts_with(".bss") => Section::Empty,
                    _ if name.starts_with(".data") || name.starts_with(".rodata") => Section::Data,
                    _ => return Err("só há .text, .data, .rodata e .bss".into()),
                };
                return Ok(None);
            }
            ".align" | ".p2align" | ".balign" => {
                let number = reader.expression()?;
                let number = self.now(&number)?;
                let to = if name == ".balign" { Some(number) } else { (0..=12).contains(&number).then(|| 1 << number) };
                let to = to.filter(|to| (1..=4096).contains(to) && to & (to - 1) == 0).ok_or("só dá para potências de 2, até 4096")?;
                self.align(to as u64)?;
            }
            ".byte" | ".hword" | ".short" | ".2byte" | ".word" | ".long" | ".int" | ".4byte" | ".quad" | ".xword" | ".8byte" => {
                let size = match name {
                    ".byte" => 1,
                    ".hword" | ".short" | ".2byte" => 2,
                    ".quad" | ".xword" | ".8byte" => 8,
                    _ => 4,
                };
                let mut numbers = Vec::from([reader.expression()?]);
                while reader.accept(",") {
                    numbers.push(reader.expression()?);
                }
                let count = numbers.len() * size;
                self.push(line, Piece::Numbers(size, numbers), count)?;
            }
            ".double" | ".float" | ".single" => loop {
                let value = match reader.float() {
                    Some(value) => value,
                    None => {
                        let value = reader.expression()?;
                        self.now(&value)? as f64
                    }
                };
                self.grow(0, 0)?;
                let is_double = name == ".double";
                let bytes = self.bytes()?;
                if is_double {
                    bytes.extend_from_slice(&value.to_le_bytes());
                } else {
                    bytes.extend_from_slice(&(value as f32).to_le_bytes());
                }
                if !reader.accept(",") {
                    break;
                }
            },
            ".ascii" | ".asciz" | ".string" => loop {
                let Some(Token::Text(text)) = reader.next() else { return Err("aqui vai um texto entre aspas".into()) };
                self.grow(0, 0)?;
                let bytes = self.bytes()?;
                bytes.extend_from_slice(text);
                bytes.extend((name != ".ascii").then_some(0));
                if !reader.accept(",") {
                    break;
                }
            },
            ".space" | ".skip" | ".zero" => {
                let count = reader.expression()?;
                let count = u64::try_from(self.now(&count)?).map_err(|_| "não se pode guardar espaço negativo")?;
                let fill = if reader.accept(",") { Some(reader.expression()?) } else { None };
                let fill = fill.map_or(Ok(0), |fill| self.now(&fill))?;
                self.grow(count, fill as u8)?;
            }
            ".incbin" => {
                let Some(Token::Text(name)) = reader.next() else { return Err("a seguir vem o nome do ficheiro, entre aspas".into()) };
                let name = String::from_utf8_lossy(name).into_owned();
                let mut limits = [0, i64::MAX];
                for limit in &mut limits {
                    if reader.accept(",") {
                        let value = reader.expression()?;
                        *limit = self.now(&value)?;
                    }
                }
                let data = self.fetch(line, &name)?.1;
                let [skip, count] = limits.map(|limit| usize::try_from(limit).unwrap_or(usize::MAX));
                let data = data.get(skip..).ok_or_else(|| alloc::format!("{name} só tem {} bytes", data.len()))?;
                let data = &data[..count.min(data.len())];
                self.bytes()?;
                self.grow(0, 0)?;
                if self.offset() as usize + data.len() > MAX_SIZE {
                    return Err("o programa é grande demais".into());
                }
                self.bytes()?.extend_from_slice(data);
            }
            ".equ" | ".set" | ".equiv" => {
                let name = reader.word()?;
                reader.expect(",")?;
                let value = reader.expression()?;
                let value = self.work_out(&value, self.here(), self.near.len())?;
                reader.finish()?;
                return Ok(Some((name.into(), value)));
            }
            ".ltorg" | ".pool" => self.settle()?,
            _ if IGNORED.contains(&name) || name.starts_with(".cfi_") => return Ok(None),
            ".endm" | ".endmacro" | ".endr" | ".endif" | ".else" | ".elseif" => return Err(alloc::format!("este {name} está a mais")),
            ".exitm" | ".altmacro" => return Err(alloc::format!("ainda não sei fazer {name}")),
            _ => return Err(alloc::format!("não conheço {name}")),
        }
        reader.finish()?;
        Ok(None)
    }

    /// Junta a um erro de dentro de uma macro o sítio de onde ele vem.
    fn explain(&self, text: String, origin: &Origin) -> String {
        let Some((name, line)) = origin else { return text };
        let (file, line) = place(self.files, *line);
        let file = if self.files.first().is_some_and(|first| first == file) { String::new() } else { alloc::format!("{file}, ") };
        alloc::format!("{text} ({file}linha {line}, dentro de {name})")
    }

    /// Um ficheiro que se vai juntar a este, com o nome visto de onde se está.
    fn fetch(&mut self, line: u32, name: &str) -> Result<(String, Vec<u8>)> {
        let path = beside(place(self.files, line).0, name);
        let data = (self.read)(&path).map_err(|reason| alloc::format!("não consegui ler {name}: {reason}"))?;
        Ok((path, data))
    }

    fn file(&mut self, name: &str, source: &str, depth: usize) -> core::result::Result<(), Mistake> {
        let number = (self.files.len() as u32) << LINE_BITS;
        self.files.push(name.into());
        if source.len() >= 1 << LINE_BITS {
            return Err(Mistake { line: number | 1, text: "este ficheiro é grande demais".into() });
        }
        let source = without_comments(source).map_err(|mistake| Mistake { line: number | mistake.line, ..mistake })?;
        self.run(&macros::lines(&source, number), None, depth)
    }

    /// Faz estas linhas por ordem. Se vierem de uma macro, `call` é o nome dela e a linha
    /// onde foi escrita, que é a que conta.
    fn run(&mut self, lines: &[Line], call: Option<(&Rc<str>, u32)>, depth: usize) -> core::result::Result<(), Mistake> {
        let mut at = 0;
        while let Some(line) = lines.get(at) {
            self.origin = call.map(|(name, _)| (name.clone(), line.place));
            let origin = self.origin.clone();
            let place = call.map_or(line.place, |(_, place)| place);
            let step = self.step(lines, at, call, place, depth);
            at = step.map_err(|stop| match stop {
                Stop::Here(text) => Mistake { line: place, text: self.explain(text, &origin) },
                Stop::Inside(mistake) => mistake,
            })?;
        }
        Ok(())
    }

    /// Faz a linha `at`, e as que lhe pertencem. Devolve a seguinte.
    fn step(&mut self, lines: &[Line], at: usize, call: Option<(&Rc<str>, u32)>, place: u32, depth: usize) -> core::result::Result<usize, Stop> {
        self.steps += 1;
        if self.steps > MAX_STEPS || depth > MAX_DEPTH {
            return Err("isto nunca mais acaba: há uma macro ou um ficheiro a chamar-se a si próprio?".into());
        }
        let text = &*lines[at].text;
        let head = macros::head(text);
        let word = head.word.to_ascii_lowercase();
        let rest = head.rest;
        let used = self.macros.get(head.word).cloned();
        if used.is_none() && macros::closing(&word).is_none() && !matches!(word.as_str(), ".include" | ".purgem" | ".unreq") && !rest.starts_with(".req") {
            self.statement(place, &tokens(text)?)?;
            return Ok(at + 1);
        }
        self.statement(place, &tokens(head.labels)?)?;
        if let Some(used) = used {
            let name: Rc<str> = head.word.into();
            let values = used.arguments(&name, rest)?;
            let body = macros::expand(&used.body, &values, Some(self.uses));
            self.uses += 1;
            self.run(&body, Some((&name, place)), depth + 1)?;
            return Ok(at + 1);
        }
        match word.as_str() {
            ".include" => {
                let name = rest.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).ok_or("a seguir vem o nome do ficheiro, entre aspas")?;
                if self.files.len() >= MAX_FILES {
                    return Err("são ficheiros a mais".into());
                }
                let (path, source) = self.fetch(place, name)?;
                let source = String::from_utf8(source).map_err(|_| alloc::format!("{name} não é texto"))?;
                self.file(&path, &source, depth + 1)?;
                return Ok(at + 1);
            }
            ".purgem" => {
                self.macros.remove(rest).ok_or_else(|| alloc::format!("não há nenhuma macro {rest}"))?;
                return Ok(at + 1);
            }
            ".unreq" => {
                let name = rest.to_ascii_lowercase();
                if self.known.vectors.remove(&name).is_none() {
                    self.known.aliases.remove(&name).ok_or_else(|| missing(rest))?;
                }
                return Ok(at + 1);
            }
            _ if rest.starts_with(".req") => {
                let register = rest[4..].trim();
                if Register::named(head.word).is_some() || self.names.contains_key(head.word) {
                    return Err(alloc::format!("já há outro {}", head.word).into());
                }
                if let Some(number) = self.known.vector(register) {
                    self.known.vectors.insert(word, number);
                    return Ok(at + 1);
                }
                let register = self.known.register(register).ok_or_else(|| alloc::format!("{register} não é um registo"))?;
                self.known.aliases.insert(word, register);
                return Ok(at + 1);
            }
            _ => {}
        }
        let (body, next) = macros::block(lines, at + 1, &word)?;
        match word.as_str() {
            ".macro" => {
                let (name, parameters) = rest.split_once(|letter: char| letter.is_whitespace() || letter == ',').unwrap_or((rest, ""));
                if macros::head(name).word != name || name.is_empty() || name.starts_with('.') {
                    return Err("a seguir a .macro vem o nome dela".into());
                }
                let made = Macro { parameters: macros::parameters(parameters)?, body: body.to_vec() };
                if self.macros.insert(name.into(), Rc::new(made)).is_some() {
                    return Err(alloc::format!("já há outra macro {name}").into());
                }
            }
            ".rept" => {
                let count = self.number(rest)?;
                if count < 0 {
                    return Err("não se pode repetir menos de zero vezes".into());
                }
                for _ in 0..count {
                    // Mesmo sem nada lá dentro, isto tem de acabar um dia.
                    self.steps += 1;
                    if self.steps > MAX_STEPS {
                        return Err("são repetições a mais".into());
                    }
                    self.run(body, call, depth + 1)?;
                }
            }
            ".irp" | ".irpc" => {
                let (name, list) = rest.split_once(',').or_else(|| rest.split_once(' ')).unwrap_or((rest, ""));
                let values = if word == ".irp" { macros::values(list) } else { list.trim().chars().map(String::from).collect() };
                for value in values {
                    self.run(&macros::expand(body, &[(name.trim().into(), value)], None), call, depth + 1)?;
                }
            }
            _ => {
                for (question, lines) in macros::branches(body)? {
                    let is_it = match question {
                        // O primeiro ramo é o do próprio .if, e o último pode ser o .else.
                        None if core::ptr::eq(lines.as_ptr(), body.as_ptr()) => self.is_true(&word, rest)?,
                        None => true,
                        Some(line) => self.number(macros::head(&line.text).rest)? != 0,
                    };
                    if is_it {
                        self.run(lines, call, depth + 1)?;
                        break;
                    }
                }
            }
        }
        Ok(next)
    }

    fn number(&self, text: &str) -> Result<i64> {
        let words = tokens(text)?;
        let mut reader = Reader::new(&words, &self.known);
        let value = reader.expression()?;
        reader.finish()?;
        self.now(&value)
    }

    /// Responde a um `.if`, seja ele qual for.
    fn is_true(&self, word: &str, text: &str) -> Result<bool> {
        let same = || -> Result<bool> {
            let (one, other) = text.split_once(',').ok_or_else(|| alloc::format!("{word} compara dois textos, com uma vírgula pelo meio"))?;
            Ok(one.trim() == other.trim())
        };
        let exists = || self.names.contains_key(text) || self.constants.iter().any(|(name, _)| *name == text);
        Ok(match word {
            ".ifdef" => exists(),
            ".ifndef" | ".ifnotdef" => !exists(),
            ".ifb" => text.is_empty(),
            ".ifnb" => !text.is_empty(),
            ".ifc" => same()?,
            ".ifnc" => !same()?,
            ".if" | ".ifne" => self.number(text)? != 0,
            ".ifeq" => self.number(text)? == 0,
            ".ifgt" => self.number(text)? > 0,
            ".ifge" => self.number(text)? >= 0,
            ".iflt" => self.number(text)? < 0,
            ".ifle" => self.number(text)? <= 0,
            _ => return Err(alloc::format!("não conheço {word}")),
        })
    }

    /// A segunda volta: já se sabe onde fica tudo.
    fn write(mut self, base: u64) -> core::result::Result<Assembled, Mistake> {
        let data_base = base + (self.text.len() as u64).next_multiple_of(PAGE);
        // Os zeros vêm logo a seguir aos dados.
        let empty_base = data_base + (self.data.len() as u64).next_multiple_of(16);
        let start = |section| match section {
            None => 0,
            Some(Section::Text) => base,
            Some(Section::Data) => data_base,
            Some(Section::Empty) => empty_base,
        };
        let (mut text, mut data) = (core::mem::take(&mut self.text), core::mem::take(&mut self.data));
        let mut places = Vec::new();
        for statement in &self.statements {
            let Statement { line, origin, section, offset, order, piece } = statement;
            let here = Place { section: Some(*section), number: *offset as i64 };
            let address = start(Some(*section)) as i64 + here.number;
            let wrong = |text| Mistake { line: *line, text: self.explain(text, origin) };
            let value_at = |expr: &Expr, here: Place| {
                let place = self.work_out(expr, here, *order)?;
                Ok(Value { number: place.number.wrapping_add(start(place.section) as i64), is_address: place.section.is_some() })
            };
            let value = |expr: &Expr| value_at(expr, here);
            let encoder = Encoder { here: address, value: &value };
            let at = *offset as usize;
            let code = match piece {
                Piece::Instruction(name, operands) => encoder.encode(name, operands).map_err(wrong)?,
                Piece::Load(register, index) => {
                    let place = Operand::Number(Expr::Number(self.pool[*index].offset as i64 - here.number));
                    encoder.encode("ldr", &[Operand::Register(*register), place]).map_err(wrong)?
                }
                Piece::Numbers(size, numbers) => {
                    let out = if *section == Section::Text { &mut text } else { &mut data };
                    for (index, number) in numbers.iter().enumerate() {
                        let here = Place { number: here.number + (index * size) as i64, ..here };
                        let number = value_at(number, here).and_then(|value| fitting(value, *size)).map_err(wrong)?;
                        out[at + index * size..][..*size].copy_from_slice(&number.to_le_bytes()[..*size]);
                    }
                    continue;
                }
            };
            places.push((*offset as u32 / 4, *line));
            text[at..at + 4].copy_from_slice(&code.to_le_bytes());
        }
        for constant in &self.pool {
            let value = self.work_out(&constant.value, constant.here, constant.order).and_then(|place| {
                let number = place.number.wrapping_add(start(place.section) as i64);
                fitting(Value { number, is_address: place.section.is_some() }, constant.size)
            });
            let value = value.map_err(|text| Mistake { line: constant.line, text: self.explain(text, &constant.origin) })?;
            text[constant.offset as usize..][..constant.size].copy_from_slice(&value.to_le_bytes()[..constant.size]);
        }
        let empty = if self.empty > 0 { empty_base + self.empty - data_base - data.len() as u64 } else { 0 };
        let entry = ["_start", "main"].iter().find_map(|name| self.names.get(*name)).filter(|place| place.section == Some(Section::Text));
        let entry = base + entry.map_or(0, |place| place.number as u64);
        Ok(Assembled { base, text, data, empty, entry, places })
    }
}

fn fitting(value: Value, size: usize) -> Result<i64> {
    let bits = size as u32 * 8;
    if value.is_address && size < 8 {
        return Err("um endereço ocupa 8 bytes: usa .quad, ou um registo x".into());
    }
    let fits = bits == 64 || (-(1i64 << (bits - 1))..1i64 << bits).contains(&value.number);
    if fits { Ok(value.number) } else { Err(alloc::format!("{} não cabe em {size} bytes", value.number)) }
}

fn missing(name: &str) -> String {
    if condition(name).is_some() {
        return alloc::format!("{name} é uma condição e aqui não serve");
    }
    match name.as_bytes().first() {
        Some(b'x' | b'w') if name[1..].bytes().all(|digit| digit.is_ascii_digit()) && name.len() > 1 => alloc::format!("não há registo {name}: vão de 0 a 30"),
        Some(b'v' | b'q' | b'h' | b'b') if name[1..].bytes().all(|digit| digit.is_ascii_digit()) && name.len() > 1 => alloc::format!("ainda não sei usar o registo {name}"),
        _ => alloc::format!("não encontro {name}"),
    }
}

/// Tira os comentários, que podem ocupar várias linhas, sem mexer no que está entre aspas.
fn without_comments(source: &str) -> core::result::Result<String, Mistake> {
    let mut out = String::with_capacity(source.len());
    let mut letters = source.chars().peekable();
    let (mut line, mut quote) = (1, None);
    // Só espaços desde o princípio da linha.
    let mut fresh = true;
    while let Some(letter) = letters.next() {
        if letter == '\n' {
            (line, quote) = (line + 1, None);
            fresh = true;
            out.push(letter);
            continue;
        }
        let next = letters.peek().copied();
        match (quote, letter, next) {
            (Some(_), '\\', Some(after)) if after != '\n' => {
                out.push(letter);
                out.push(after);
                letters.next();
                continue;
            }
            (Some(open), _, _) if letter == open => quote = None,
            (None, '"', _) => quote = Some('"'),
            (None, '\'', Some(after)) => {
                // '"' e '/' são letras, e não o princípio de outra coisa.
                out.push(letter);
                if after != '\\' && after != '\n' {
                    out.push(after);
                    letters.next();
                }
                fresh = false;
                continue;
            }
            (None, '/', Some('/')) => {
                while letters.next_if(|letter| *letter != '\n').is_some() {}
                continue;
            }
            (None, '#', _) if fresh => {
                while letters.next_if(|letter| *letter != '\n').is_some() {}
                continue;
            }
            (None, '/', Some('*')) => {
                letters.next();
                let (start, mut last) = (line, ' ');
                loop {
                    let Some(letter) = letters.next() else { return Err(Mistake { line: start, text: "falta fechar este comentário com */".into() }) };
                    if letter == '\n' {
                        line += 1;
                        out.push(letter);
                    }
                    if (last, letter) == ('*', '/') {
                        break;
                    }
                    last = letter;
                }
                out.push(' ');
                continue;
            }
            _ => {}
        }
        fresh &= letter.is_whitespace();
        out.push(letter);
    }
    Ok(out)
}

/// Monta um programa para ficar a partir de `base`. `read` vai buscar os ficheiros que ele
/// juntar, e `files` fica com os nomes de todos, pela ordem dos números deles.
pub fn assemble(
    name: &str,
    source: &str,
    constants: &[(&str, i64)],
    base: u64,
    files: &mut Vec<String>,
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>>,
) -> core::result::Result<Assembled, Mistake> {
    let mut assembler = Assembler {
        constants,
        files,
        read,
        known: Known::default(),
        macros: BTreeMap::new(),
        uses: 0,
        steps: 0,
        origin: None,
        names: BTreeMap::new(),
        near: Vec::new(),
        section: Section::Text,
        text: Vec::new(),
        data: Vec::new(),
        empty: 0,
        statements: Vec::new(),
        pool: Vec::new(),
        settled: 0,
    };
    assembler.file(name, source, 0)?;
    let end = |text: &str| Mistake { line: 0, text: text.into() };
    if assembler.settle().is_err() || assembler.text.len() > MAX_SIZE {
        return Err(end("o programa é grande demais"));
    }
    if assembler.statements.iter().all(|statement| statement.section != Section::Text) {
        return Err(end("este programa não tem nenhuma instrução"));
    }
    assembler.write(base)
}
