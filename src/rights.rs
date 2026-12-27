//! O que cada programa pode fazer sem perguntar. Aqui só se decide; quem pergunta e
//! guarda as respostas é `permissions.rs`.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::{self, Display};

/// Onde ficam as respostas que são para sempre.
pub const PATH: &str = "/permissoes.txt";
/// Quem puder mudar isto pode dar a si próprio o que quiser, ou fingir que é um site.
const PROTECTED: [&str; 4] = [PATH, "/definicoes.txt", "/certificados", SITES];
/// As únicas pastas onde o navegador escreve: o que se descarrega, e o que os sites guardam.
const DOWNLOADS: &str = "/transferencias";
const SITES: &str = "/sites";
/// Ao fim de tantas negas, um programa deixa de poder insistir.
const PATIENCE: usize = 3;

/// Algo que um programa quer fazer. Os nomes dos ficheiros já vêm inteiros e limpos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish<'a> {
    Read(&'a str),
    Write(&'a str),
    /// Falar com este computador.
    Connect(&'a str),
    /// Atender quem ligar para esta porta.
    Listen(u16),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Yes,
    No,
    /// É preciso perguntar a quem está a usar o computador.
    Ask,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// O que o utilizador escreve linha a linha: é como se fosse ele.
    User,
    /// Vem com o sistema e só precisa de ler ficheiros.
    Reader,
    Browser,
    /// Um programa que alguém escreveu.
    Stranger,
}

/// O que um programa que está a correr pode fazer.
pub struct Rights {
    kind: Kind,
    /// O ficheiro do programa. O `vibe`, o `asm` e o `python` só o dizem ao lê-lo.
    who: Option<String>,
    /// Ainda só corre o compilador, que não faz nada pelas costas.
    compiling: bool,
    /// Ficheiros que o utilizador escreveu a seguir ao nome do programa.
    named: Vec<String>,
    /// As respostas desta vez.
    yes: Vec<String>,
    no: Vec<String>,
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// `path` é esta pasta ou está lá dentro?
fn is_under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// O programa do sistema que sabe correr este ficheiro, se for um dos que se escrevem aqui.
pub fn language(path: &str) -> Option<&'static str> {
    if path.ends_with(".vibe") {
        Some("vibe")
    } else if path.ends_with(".s") {
        Some("asm")
    } else if path.ends_with(".py") {
        Some("python")
    } else {
        None
    }
}

fn is_program(path: &str) -> bool {
    language(path).is_some()
}

impl Display for Wish<'_> {
    /// Como se guarda: sem o nome do ficheiro, só a pasta, para não perguntar por cada um.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let folder = |path| Some(parent(path)).filter(|folder| !folder.is_empty()).unwrap_or("/");
        match self {
            Self::Read(path) => write!(f, "ler {}", folder(path)),
            // Mudar um programa é poder fazer tudo o que ele pode: pergunta-se por cada um.
            Self::Write(path) if is_program(path) => write!(f, "mudar {path}"),
            Self::Write(path) => write!(f, "mudar {}", folder(path)),
            Self::Connect(host) => write!(f, "ligar {host}"),
            Self::Listen(port) => write!(f, "atender {port}"),
        }
    }
}

impl Rights {
    /// Para um programa que vem com o sistema. `named` são os ficheiros que lhe deram.
    pub fn built_in(name: &str, arguments: &str, checking: bool, named: Vec<String>) -> Self {
        let kind = match name {
            "navegador" => Kind::Browser,
            "vibe" | "python" if arguments.trim().is_empty() => Kind::User,
            "vibe" | "asm" | "python" if !checking => Kind::Stranger,
            _ => Kind::Reader,
        };
        Self { kind, who: None, compiling: kind == Kind::Stranger, named, yes: Vec::new(), no: Vec::new() }
    }

    /// Para um programa que está no disco.
    pub fn stranger(path: &str, named: Vec<String>) -> Self {
        Self { kind: Kind::Stranger, who: Some(path.to_string()), compiling: false, named, yes: Vec::new(), no: Vec::new() }
    }

    /// Só o navegador cumpre as ordens que se escrevem no terminal.
    #[allow(dead_code)] // Nos testes não há terminal.
    pub fn takes_orders(&self) -> bool {
        self.kind == Kind::Browser
    }

    /// Só os que vêm com o sistema podem abrir outras apps.
    #[allow(dead_code)] // Nos testes não há apps.
    pub fn opens_apps(&self) -> bool {
        matches!(self.kind, Kind::Browser | Kind::Reader)
    }

    /// O programa vai começar a correr código que não veio com o sistema.
    pub fn stop_compiling(&mut self) {
        self.compiling = false;
    }

    pub fn who(&self) -> &str {
        self.who.as_deref().unwrap_or("?")
    }

    /// `saved` são as respostas guardadas no disco. Só se lê se fizer falta.
    pub fn judge(&mut self, wish: Wish<'_>, saved: impl FnOnce() -> String) -> Verdict {
        let allow = |yes: bool| if yes { Verdict::Yes } else { Verdict::No };
        match self.kind {
            Kind::User => return Verdict::Yes,
            Kind::Reader => return allow(match wish {
                Wish::Read(_) => true,
                Wish::Write(path) => self.named.iter().any(|named| named == path),
                _ => false,
            }),
            Kind::Browser => {
                return allow(match wish {
                    Wish::Read(_) | Wish::Connect(_) => true,
                    Wish::Write(path) => is_under(path, DOWNLOADS) || is_under(path, SITES),
                    Wish::Listen(_) => false,
                })
            }
            Kind::Stranger => {}
        }
        if let (true, Wish::Read(path)) = (self.compiling, wish) {
            // O primeiro que se lê é o programa, e os outros são os que ele junta.
            let who = self.who.get_or_insert_with(|| path.to_string());
            if who == path || is_program(path) {
                return Verdict::Yes;
            }
        }
        if let Wish::Read(path) | Wish::Write(path) = wish {
            let changes = matches!(wish, Wish::Write(_));
            if changes && PROTECTED.iter().any(|place| is_under(path, place)) {
                return Verdict::No;
            }
            let home = parent(self.who());
            // Na raiz estão as pastas de toda a gente: só contam os ficheiros soltos.
            let is_home = if home.is_empty() { parent(path).is_empty() } else { is_under(path, home) };
            let is_private = PROTECTED.iter().any(|place| is_under(path, place));
            if is_home && !is_private && !(changes && is_program(path)) || self.named.iter().any(|named| named == path) {
                return Verdict::Yes;
            }
        }
        let answer = wish.to_string();
        if self.yes.contains(&answer) {
            return Verdict::Yes;
        }
        let saved = saved();
        let mine = |line: &str| line.split_once(" = ").filter(|(who, _)| *who == self.who()).is_some_and(|(_, what)| what == answer || what == ALL);
        if saved.lines().any(mine) {
            return Verdict::Yes;
        }
        if self.no.contains(&answer) || self.no.len() >= PATIENCE {
            return Verdict::No;
        }
        Verdict::Ask
    }

    pub fn remember(&mut self, wish: Wish<'_>, yes: bool) {
        if yes { &mut self.yes } else { &mut self.no }.push(wish.to_string());
    }

    /// A linha a guardar no disco, se puder ser: com nomes esquisitos, uma linha podia
    /// ler-se de outra maneira.
    pub fn line(&self, wish: Wish<'_>) -> Option<String> {
        line(self.who(), &wish.to_string())
    }
}

/// Pode fazer tudo.
pub const ALL: &str = "tudo";

pub fn line(who: &str, what: &str) -> Option<String> {
    let clean = |text: &str| !text.chars().any(char::is_control);
    (clean(who) && clean(what) && !who.contains(" = ")).then(|| alloc::format!("{who} = {what}"))
}
