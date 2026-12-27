//! Os comandos do terminal. Cada um acaba em bem ou com um erro com nome, e
//! fica no registo.

use alloc::borrow::Cow;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::hint::spin_loop;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::arch::IrqGuard;
use crate::calc::{self, Calculator};
use crate::calendar::Date;
use crate::fs::{self, Kind};
use crate::keyboard::Layout;
use crate::keys::UNREADABLE;
use crate::line::History;
use crate::log::{self, Error};
use crate::program::{self, Ending, Refusal};
use crate::rights::{self, Rights};
use crate::sync::Mutex;
use crate::terminal::{self, Keyboard};
use crate::{apps, archives, built_in, clock, desktop, diff, edit, film, files, interrupts, memory, network, orders, permissions, pipes, profile, project, scheduler, settings, share, show, sound, trash, wallpaper};

const HELP: &str = "\
Ficheiros
  ls [pasta]             o que ha numa pasta
  cat <ficheiro>         mostra um ficheiro
  edit <ficheiro>        abre no editor; Ctrl+S guarda, Ctrl+Q sai
  write <ficheiro> <texto>   cria ou substitui
  append <ficheiro> <texto>  acrescenta uma linha
  mkdir <pasta>          cria uma pasta
  touch <ficheiro>       cria um ficheiro vazio sem mexer no que ja existe
  tree [pasta]           mostra a arvore de ficheiros e pastas
  du [pasta]             tamanho total em bytes e KiB
  rm <nome>              apaga; rm -r apaga uma pasta com tudo
  lixeira [listar|apagar <nome>|restaurar <id>|esvaziar]  lixeira com recuperacao
  mv <de> <para>         muda o nome ou o sitio
  cp <de> <para>         copia
  zip <novo.zip> <nomes>     mete ficheiros e pastas num .zip
  unzip <ficheiro> [pasta]   desfaz um .zip numa pasta nova; unzip -l so mostra o que tem
  cd [pasta], pwd        muda de pasta, mostra a atual
  find <texto> [ficheiro ou pasta]   as linhas onde aparece
  grep, wc, head [n], tail [n]   o mesmo que find, count, first, last
  sort, unique, count, first [n], last [n]   por ordem, sem repetir, contar, pontas
  a | b                  da ao segundo o que o primeiro mostra: ls | find vibe
  a > ficheiro           guarda o que o comando mostra; >> acrescenta
  a < ficheiro           da o ficheiro a entrada do comando: count < dados.txt
  run <ficheiro> [args]  corre os comandos; $1..$9 e $@ sao os argumentos
  diff <f1> <f2>         diff unificado entre dois ficheiros
  tr <de> <para> [ficheiro]   troca caracteres (ex.: a-z A-Z), com ficheiro ou |
  cut -d <sep> -f <n> [ficheiro]   a coluna n (1-based) de cada linha
  nl [ficheiro]          numera as linhas de um ficheiro ou pipe
  seq <fim>, seq <inicio> <fim>   numeros inteiros, um por linha
  sed s/<de>/<para>/[g] [ficheiro]   troca texto em cada linha; g troca todas
  xargs <comando>        corre o comando uma vez por cada linha nao vazia do pipe
  basename <caminho>, dirname <caminho>   nome do ficheiro, pasta pai
  tee [-a] <ficheiro>    copia a entrada do pipe para o ficheiro e para a saida
  watch <segundos> <comando>   repete o comando a cada tanto tempo ate Ctrl+C
Scripting
  if <cmd> ; then ... [else ...] fi   executa um bloco conforme o resultado
  for <var> in <lista> ; do ... done  repete para cada palavra, com $<var>
  while <cmd> ; do ... done  repete enquanto o comando correr bem
  break, continue        sai do ciclo ou salta para a volta seguinte
  nome() { ... }         define uma funcao; $1..$9 e $@ sao os argumentos
  return [codigo]        acaba a funcao com esse codigo (0 e bom)
  $(comando)             o que o comando mostra, para usar dentro de outro
  $((a + b))             conta simples com inteiros (+, -, *, /)
  set NOME=valor         guarda uma variavel so nesta sessao
  read <var>             le uma linha (pipe ou teclado) para a variavel
  test -f <ficheiro>, test -d <pasta>, test \"a\" = \"b\"   condicoes para if
  test -eq, -ne, -lt, -le, -gt, -ge, -z, -n   compares numeros e textos vazios
Rede
  net                    endereco e o que ja passou pela rede
  net renew              pede um novo DHCP e atualiza IP, gateway e DNS
  dns <endereco ou auto> quem traduz nomes em enderecos
  ping <nome>            ve se outro computador responde
  fetch <endereco> [ficheiro]   mostra ou guarda uma pagina da internet
  fetch -X POST -d \"dados\" [-H \"Content-Type: ...\"] <url>   pede uma API REST/JSON
  pkg install <url> <nome>   descarrega um .py ou .vibe para /bin
  pkg list                   lista os pacotes instalados em /bin
  pkg remove <nome>          apaga um pacote de /bin; corre-se pelo nome
Navegador
  abrir <sitio>          abre uma pagina no navegador, ou palavras para procurar
  ler                    a pagina em texto, com um numero em cada coisa que se usa
  clicar <numero>        carrega num botao, numa ligacao ou numa caixa
  escrever <numero> <texto>  escreve num campo, ou escolhe uma opcao de uma lista
  enviar <numero>        como carregar em Enter nesse campo
  voltar, avancar        a pagina anterior, a seguinte
  numeros                mostra ou esconde os numeros por cima da pagina
  pdf [nome]             guarda a pagina que la esta em PDF, nas transferencias
Som
  play <ficheiro ou notas>   toca um .wav, uma .musica, ou: play do re mi:2
  volume [0 a 100]       mostra ou muda o volume
Voltar atras
  save [nome]            guarda o disco como esta agora
  versions               versoes guardadas
  restore <numero>       volta a uma versao
Sistema
  calc [conta]           calculadora
  sysinfo                resumo do sistema (tema, memoria, disco, rede, tarefas)
  diagnostico [caminho] [--partilha]  guarda relatorio do sistema e ultimos logs
  startup [add <cmd>|clear]  mostra, acrescenta ou apaga /arranque.sh
  disk, verify           espaco no disco; confirma que esta tudo inteiro
  df                     espaco total, usado e livre, em KiB/MiB e percentagem
  mem, free, date        memoria RAM total, usada e livre; data
  uptime                 ha quanto tempo o sistema esta ligado (Hh Mm Ss)
  backup <pasta>         guarda a pasta num backup-<nome>.zip com nome unico
  <ficheiro.vibe>        corre um programa escrito por ti
  <ficheiro.s>           monta e corre Assembly; asm -o jogo jogo.s faz dele um programa
  vibe                   escreve a linguagem linha a linha e ve logo o resultado
  python [ficheiro.py]   corre um programa Python, ou escreve linha a linha
  examples               volta a por os exemplos em /exemplos
  programs               programas que vem com o sistema; corre-se pelo nome
  share [pasta]          a pasta partilhada com o teu computador
  share get <nome> [para]    traz de la um ficheiro ou uma pasta
  share put <nome> [para]    manda para la; share put -f troca o que la estiver
  permissions            o que deixaste cada programa fazer
  permissions allow <programa>, permissions forget <programa>   tudo; volta a perguntar
  tasks, kill <id>       tarefas; acaba com uma
  every <segundos> <comando>  agenda um comando para correr sempre, em segundo plano
  jobs [stop <id>]       lista ou para as tarefas agendadas; kill <id> tambem
  open <o que for>       abre uma app, um ficheiro ou uma pasta numa janela
  pin <ficheiro.vibe>    poe um programa teu na barra de baixo; unpin tira-o
  profile                onde gastou o tempo o ultimo programa que escreveste
  screenshot [ficheiro]  tira uma fotografia ao ecra; a tecla F12 tambem
  record [ficheiro.gif]  grava o ecra, e outra vez para parar; Shift+F12 tambem
  wallpaper <imagem>     muda o fundo; ou noite, mar, poente, floresta, grafite, aurora
  theme [escuro|claro|contraste]  mostra ou muda o tema das barras e janelas
  keyboard <pt ou us>    lingua do teclado das janelas
  which <nome>           diz se e alias, comando built-in ou ficheiro
  history                comandos anteriores; history clear limpa-os
  alias <nome> <comando>  cria um atalho; alias lista, unalias remove
  export NOME=valor      guarda a variavel na sessao e em /.env
  env                    lista as variaveis ativas (NOME=valor)
  unset NOME             apaga a variavel e atualiza /.env
  log                    ultimos acontecimentos
  sleep <ms>, echo <texto>, ticks
  demo, loop             tarefas a revezar-se; uma tarefa presa
Setas: linhas anteriores. Ctrl+R: procura no historico. Tab: completa. Ctrl+C: interrompe o comando.
";

/// Porque falhou um comando. A razão fica vazia quando o nome já diz tudo.
struct Failure {
    error: Error,
    reason: Cow<'static, str>,
}

fn failure(error: Error, reason: impl Into<Cow<'static, str>>) -> Failure {
    Failure { error, reason: reason.into() }
}

fn invalid(reason: impl Into<Cow<'static, str>>) -> Failure {
    failure(Error::InvalidValue, reason)
}

fn unknown() -> Failure {
    failure(Error::UnknownCommand, "")
}

impl From<fs::Error> for Failure {
    fn from(error: fs::Error) -> Self {
        failure(Error::Files, files::explain(error))
    }
}

fn no_room() -> Failure {
    failure(Error::NoRoom, "nao cabem mais tarefas")
}

fn show_unpacked(done: Result<(String, usize), &'static str>) -> Result<(), Failure> {
    let (folder, count) = done.map_err(invalid)?;
    show_text(&alloc::format!("{folder}: {count} ficheiros"));
    Ok(())
}

const STARTUP_SCRIPT: &str = "/arranque.sh";
static STARTUP_RAN: AtomicBool = AtomicBool::new(false);

pub(crate) const HISTORY_NAME: &str = ".historico";
const HISTORY_PATH: &str = "/.historico";
pub(crate) const ALIASES_NAME: &str = ".aliases";
const ALIASES_PATH: &str = "/.aliases";
pub(crate) const ENV_NAME: &str = ".env";
const ENV_PATH: &str = "/.env";

const MAX_JOBS: usize = 8;
const MAX_LOOP_ITERATIONS: usize = 100_000;
const MAX_FUNCTION_DEPTH: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    Next,
    Break,
    Continue,
    Return(i64),
}

struct ScheduledJob {
    id: scheduler::Id,
    seconds: u64,
    interval_ms: u64,
    command: String,
    directory: String,
    aliases: BTreeMap<String, String>,
    variables: BTreeMap<String, String>,
}

static JOBS: Mutex<Vec<ScheduledJob>> = Mutex::new(Vec::new());

const COMMANDS: &[&str] = &[
    "abrir", "alias", "append", "avancar", "avançar", "backup", "basename", "calc", "cat", "cd", "clicar", "count", "cp", "cut", "date", "demo", "df", "diagnostico", "diff",
    "dirname", "disk", "dns", "du", "echo", "edit", "enviar", "env", "every", "examples", "export", "fetch", "find", "first", "format", "free", "grep", "head", "help", "history", "jobs", "keyboard",
    "kill", "last", "ler", "lixeira", "log", "loop", "ls", "mem", "mkdir", "mv", "net", "nl", "numeros", "números", "open", "pdf",
    "permissions", "ping", "pin", "pkg", "play", "profile", "programs", "projeto", "pwd", "python", "record", "restore", "rm",
    "read",    "run", "save", "screenshot", "sed", "seq", "set", "share", "sleep", "sort", "startup", "sysinfo", "tail", "tasks", "tee", "test", "theme", "ticks", "touch", "tr", "tree", "unalias", "unique", "unpin", "unset", "unzip",
    "watch", "xargs",
    "uptime", "verify", "versions", "vibe", "voltar", "volume", "wallpaper", "wc", "which", "write", "zip", "ola", "relogio",
    "navegador", "leitor", "asm", "asneiras",
];

/// As linhas que ficam no histórico do prompt, guardadas no disco.
fn remembered(text: &str) -> bool {
    !text.is_empty() && text != "history" && text != "history clear"
}

fn load_history() -> History {
    let mut history = History::default();
    if let Ok(data) = files::with(|fs| fs.read(HISTORY_PATH)) {
        for line in String::from_utf8_lossy(&data).lines() {
            history.add(line);
        }
    }
    history
}

fn save_history(history: &History) -> Result<(), fs::Error> {
    let mut text = String::new();
    for line in history.lines() {
        text.push_str(line);
        text.push('\n');
    }
    files::with(|fs| fs.write(HISTORY_PATH, text.as_bytes()))
}

fn load_aliases() -> BTreeMap<String, String> {
    let mut aliases = BTreeMap::new();
    if let Ok(data) = files::with(|fs| fs.read(ALIASES_PATH)) {
        for line in String::from_utf8_lossy(&data).lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((name, command)) = line.split_once('=') else { continue };
            let (name, command) = (name.trim(), command.trim());
            if !name.is_empty() && !command.is_empty() {
                aliases.insert(String::from(name), String::from(command));
            }
        }
    }
    aliases
}

fn save_aliases(aliases: &BTreeMap<String, String>) -> Result<(), fs::Error> {
    let mut text = String::new();
    for (name, command) in aliases {
        text.push_str(name);
        text.push('=');
        text.push_str(command);
        text.push('\n');
    }
    files::with(|fs| fs.write(ALIASES_PATH, text.as_bytes()))
}

fn valid_env_name(name: &str) -> bool {
    let mut letters = name.chars();
    matches!(letters.next(), Some(letter) if letter.is_ascii_alphabetic() || letter == '_')
        && letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

fn load_env() -> BTreeMap<String, String> {
    let mut variables = BTreeMap::new();
    if let Ok(data) = files::with(|fs| fs.read(ENV_PATH)) {
        for line in String::from_utf8_lossy(&data).lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((name, value)) = line.split_once('=') else { continue };
            let name = name.trim();
            if valid_env_name(name) {
                variables.insert(String::from(name), String::from(value.trim()));
            }
        }
    }
    variables
}

fn save_env(variables: &BTreeMap<String, String>) -> Result<(), fs::Error> {
    let mut text = String::new();
    for (name, value) in variables {
        text.push_str(name);
        text.push('=');
        text.push_str(value);
        text.push('\n');
    }
    files::with(|fs| fs.write(ENV_PATH, text.as_bytes()))
}

fn valid_alias_name(name: &str) -> bool {
    !name.is_empty()
        && name != "alias"
        && name != "unalias"
        && name.chars().all(|letter| letter.is_alphanumeric() || matches!(letter, '_' | '-' | '.'))
}

fn complete_word(word: &str, first: bool, directory: &str, aliases: &BTreeMap<String, String>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    if first {
        for command in COMMANDS {
            if command.starts_with(word) && !found.iter().any(|old| old == command) {
                found.push(String::from(*command));
            }
        }
        for name in aliases.keys() {
            if name.starts_with(word) && !found.iter().any(|old| old == name) {
                found.push(name.clone());
            }
        }
    }
    if let Ok(entries) = files::with(|fs| fs.list(directory)) {
        for entry in entries {
            if entry.name.starts_with('.') && !word.starts_with('.') {
                continue;
            }
            if !entry.name.starts_with(word) {
                continue;
            }
            let name = if entry.node.kind == Kind::Directory {
                alloc::format!("{}/", entry.name)
            } else {
                entry.name
            };
            if !found.iter().any(|old| *old == name) {
                found.push(name);
            }
        }
    }
    found
}

/// Lê e executa comandos para sempre, com o histórico guardado entre sessões.
fn prompt_loop(mut shell: Shell) -> ! {
    shell.history = load_history();
    shell.aliases = load_aliases();
    shell.variables = load_env();
    let mut keyboard = Keyboard::default();
    loop {
        let prompt = match shell.directory.as_str() {
            "/" => String::from("vibeOS> "),
            directory => alloc::format!("vibeOS {directory}> "),
        };
        let line = {
            let directory = shell.directory.as_str();
            let aliases = &shell.aliases;
            let completer = |word: &str, first: bool| complete_word(word, first, directory, aliases);
            keyboard.read_line(&prompt, &shell.history, Some(&completer))
        };
        let Some(line) = line else { continue };
        let text = line.trim();
        if remembered(text) {
            shell.history.add(&line);
            if save_history(&shell.history).is_err() {
                show!("nao consegui guardar o historico\n");
            }
        }
        match text {
            "" => {}
            // Ver o registo não conta como acontecimento: assim, consultá-lo
            // muitas vezes não apaga o que interessa.
            "log" => log::show(log::CAPACITY),
            text if text.contains(UNREADABLE) => {
                record("(linha ilegivel)", || Err(failure(Error::InvalidText, "a linha nao e UTF-8")));
            }
            command => record(command, || run_in_task(&mut shell, command)),
        }
    }
}

/// Inicia o terminal já dentro desta pasta.
pub fn run_directory(directory: String) -> ! {
    prompt_loop(Shell { directory: fs::clean(&directory), history: History::default(), aliases: BTreeMap::new(), variables: BTreeMap::new(), functions: BTreeMap::new(), positional: Vec::new() })
}

/// Lê e executa comandos para sempre. Começa por correr `program`, se o houver, na
/// pasta onde ele está.
pub fn run(program: Option<String>) -> ! {
    let mut shell = Shell { directory: String::from("/"), history: History::default(), aliases: BTreeMap::new(), variables: BTreeMap::new(), functions: BTreeMap::new(), positional: Vec::new() };
    if program.is_none() {
        run_startup(&mut shell);
    } else if let Some((directory, name)) = program.as_deref().and_then(|path| path.rsplit_once('/')) {
        shell.directory = fs::clean(directory);
        let player = if name.to_lowercase().ends_with(".wav") { "play" } else { rights::language(name).unwrap_or("vibe") };
        let command = alloc::format!("{player} \"{name}\"");
        show!("{name}\n");
        record(&command, || run_in_task(&mut shell, &command));
    }
    prompt_loop(shell)
}

/// Corre um programa .vibe ou .s sem haver terminal à vista. Devolve o que ele mostrou, e se
/// correu bem. Se tentar ler do teclado, não há nada.
pub fn run_quietly(path: &str) -> (String, bool) {
    let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
    let mut shell = Shell { directory: fs::clean(directory), history: History::default(), aliases: BTreeMap::new(), variables: BTreeMap::new(), functions: BTreeMap::new(), positional: Vec::new() };
    terminal::join_up(Some(String::new()), true);
    let result = shell.execute(&alloc::format!("{} \"{name}\"", rights::language(name).unwrap_or("vibe")), 0);
    terminal::set_command(None);
    let mut text = terminal::take_capture().unwrap_or_else(|| String::from("mostrou texto a mais"));
    terminal::join_up(None, false);
    if let Err(failure) = &result {
        // Quando o programa não diz porque parou, diz-se aqui.
        if matches!(failure.error, Error::Interrupted) {
            text.push_str("alguém o parou a meio");
        } else if text.is_empty() {
            text.push_str(&failure.reason);
        }
    }
    (text, result.is_ok())
}

/// Corre um comando e regista-o: primeiro que começou, depois como acabou.
fn record(what: &str, action: impl FnOnce() -> Result<(), Failure>) {
    // O que se escreve numa página pode ser uma palavra-passe: isso não fica no registo.
    let kept = match what.strip_prefix("escrever ") {
        Some(rest) => &what[..what.len() - rest.split_once(' ').map_or(0, |(_, text)| text.len())],
        None => what,
    };
    let event = log::begin(format_args!("{kept}"));
    match action() {
        Ok(()) => log::finish(event, Ok(())),
        Err(Failure { error, reason }) => {
            log::finish(event, Err((error, format_args!("{reason}"))));
            if let Error::Refused = error {
                show!("falhou: {reason}\n");
            } else if reason.is_empty() {
                show!("ERRO {}: \"{what}\"\n", error.name());
            } else {
                show!("ERRO {}: {reason}\n", error.name());
            }
        }
    }
}

/// O que se mantém de um comando para o outro.
struct Shell {
    /// Pasta atual, sempre a começar por `/`.
    directory: String,
    /// Comandos anteriores do prompt, também guardados no disco.
    history: History,
    /// Atalhos de comandos guardados em `/.aliases`.
    aliases: BTreeMap<String, String>,
    /// Variáveis de ambiente guardadas em `/.env`.
    variables: BTreeMap<String, String>,
    /// Funções de shell definidas em scripts.
    functions: BTreeMap<String, Vec<pipes::Node>>,
    /// Argumentos posicionais da função ou do script atual.
    positional: Vec<String>,
}

struct Job<'a> {
    shell: &'a mut Shell,
    command: &'a str,
    result: Option<Result<(), Failure>>,
}

/// Cada comando corre numa tarefa sua, para o Ctrl+C poder acabar com ele.
fn run_in_task(shell: &mut Shell, command: &str) -> Result<(), Failure> {
    // O terminal fica à espera, por isso `job` existe até a tarefa acabar.
    let mut job = Job { shell, command, result: None };
    let id = {
        // O comando só começa depois de o terminal saber quem interromper.
        let _guard = IrqGuard::new();
        let id = scheduler::spawn(command, run_job, &raw mut job as usize).ok_or_else(no_room)?;
        terminal::set_command(Some(id));
        id
    };
    scheduler::join(id);
    terminal::set_command(None);
    // Se o interromperam a meio, pode ter ficado isto por arrumar.
    terminal::join_up(None, false);
    job.result.take().unwrap_or_else(|| {
        // Desfaz o que o comando possa ter deixado no ecrã.
        show!("\x1b[?1049l\x1b[?25h\x1b[0m^C\n");
        Err(failure(Error::Interrupted, "alguem o parou a meio"))
    })
}

extern "C" fn run_job(job: usize) {
    let job = unsafe { &mut *(job as *mut Job) };
    job.result = Some(job.shell.execute_line(job.command, 0));
}

/// Acaba com uma tarefa e, se for uma agendada, tira-a da lista depois de parar.
fn stop_task(id: scheduler::Id) -> bool {
    if !scheduler::kill(id) {
        return false;
    }
    // Se estiver a correr noutro CPU, demora um instante.
    let end = scheduler::deadline(500);
    while scheduler::is_alive(id) && clock::counter() < end {
        scheduler::sleep_ms(1);
    }
    JOBS.lock().retain(|job| job.id != id);
    true
}

/// A tarefa de `every`: dorme o intervalo, corre o comando, e repete.
extern "C" fn run_scheduled(_: usize) {
    let id = scheduler::current_id();
    let job = {
        let jobs = JOBS.lock();
        jobs.iter().find(|job| job.id == id).map(|job| {
            (job.interval_ms, job.command.clone(), job.directory.clone(), job.aliases.clone(), job.variables.clone())
        })
    };
    let Some((interval_ms, command, directory, aliases, variables)) = job else { return };
    let mut shell = Shell { directory, history: History::default(), aliases, variables, functions: BTreeMap::new(), positional: Vec::new() };
    loop {
        scheduler::sleep_ms(interval_ms);
        let _ = shell.execute_line(&command, 0);
    }
}

/// Separa as palavras. Entre aspas, um nome pode ter espaços.
fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    for letter in text.chars() {
        match letter {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            ' ' if !quoted => words.extend(word.take()),
            other => word.get_or_insert_default().push(other),
        }
    }
    words.extend(word);
    words
}

/// Separa palavras aceitando aspas simples e duplas e escapes dentro delas.
fn fetch_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for letter in text.chars() {
        if escaped {
            word.get_or_insert_default().push(letter);
            escaped = false;
            continue;
        }
        if letter == '\\' && quote != Some('\'') {
            escaped = true;
            continue;
        }
        match quote {
            Some(open) if letter == open => quote = None,
            Some(_) => word.get_or_insert_default().push(letter),
            None if letter == '"' || letter == '\'' => {
                quote = Some(letter);
                word.get_or_insert_default();
            }
            None if letter.is_whitespace() => words.extend(word.take()),
            None => word.get_or_insert_default().push(letter),
        }
    }
    words.extend(word);
    words
}

/// Segundos em milissegundos, aceitando inteiros e decimais simples.
fn seconds_ms(text: &str) -> Option<u64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let whole = if whole.is_empty() { 0 } else { whole.parse::<u64>().ok()? };
    let mut milliseconds = whole.checked_mul(1_000)?;
    if !fraction.is_empty() {
        if !fraction.chars().all(|letter| letter.is_ascii_digit()) {
            return None;
        }
        let mut scale = 100u64;
        let mut extra = 0u64;
        for letter in fraction.chars() {
            if scale == 0 {
                break;
            }
            extra = extra.checked_add((letter as u8 - b'0') as u64 * scale)?;
            scale /= 10;
        }
        milliseconds = milliseconds.checked_add(extra)?;
    }
    (milliseconds > 0).then_some(milliseconds)
}

/// Lê `s/<de>/<para>/[g]` e devolve o texto a trocar, o novo texto e se é global.
fn parse_sed(expression: &str) -> Option<(String, String, bool)> {
    let chars: Vec<char> = expression.chars().collect();
    if chars.first() != Some(&'s') || chars.len() < 3 {
        return None;
    }
    let delimiter = chars[1];
    if delimiter.is_alphanumeric() || delimiter.is_whitespace() {
        return None;
    }
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut index = 2;
    while index < chars.len() {
        let letter = chars[index];
        if letter == '\\' && index + 1 < chars.len() {
            let next = chars[index + 1];
            if next == delimiter {
                current.push(delimiter);
            } else {
                current.push('\\');
                current.push(next);
            }
            index += 2;
            continue;
        }
        if letter == delimiter {
            segments.push(core::mem::take(&mut current));
            index += 1;
            continue;
        }
        current.push(letter);
        index += 1;
    }
    segments.push(current);
    if segments.len() < 2 || segments.len() > 3 {
        return None;
    }
    let flags = segments.get(2).map(String::as_str).unwrap_or("");
    if !flags.is_empty() && flags != "g" {
        return None;
    }
    Some((segments[0].clone(), segments[1].clone(), flags == "g"))
}

fn replace_first(line: &str, from: &str, to: &str) -> String {
    match line.find(from) {
        Some(at) => {
            let mut result = String::with_capacity(line.len() - from.len() + to.len());
            result.push_str(&line[..at]);
            result.push_str(to);
            result.push_str(&line[at + from.len()..]);
            result
        }
        None => String::from(line),
    }
}

fn basename_of(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return String::from("/");
    }
    String::from(trimmed.rsplit('/').next().unwrap_or(trimmed))
}

fn dirname_of(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return String::from("/");
    }
    match trimmed.rfind('/') {
        None => String::from("."),
        Some(0) => String::from("/"),
        Some(at) => {
            let parent = trimmed[..at].trim_end_matches('/');
            if parent.is_empty() {
                String::from("/")
            } else {
                String::from(parent)
            }
        }
    }
}

/// Tira as aspas que envolvem um argumento, sem partir o que está lá dentro.
fn unquote(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut quote: Option<char> = None;
    for letter in text.chars() {
        match quote {
            Some(open) if letter == open => quote = None,
            Some(_) => out.push(letter),
            None if letter == '\'' || letter == '"' => quote = Some(letter),
            None => out.push(letter),
        }
    }
    out
}

/// A primeira palavra e o resto do texto tal como está.
fn first_word(text: &str) -> (String, &str) {
    let (end, skip) = match text.strip_prefix('"') {
        Some(inside) => (inside.find('"').map_or(text.len(), |end| end + 2), 1),
        None => (text.find(' ').unwrap_or(text.len()), 0),
    };
    let word = text[skip..end].trim_end_matches('"');
    (String::from(word), text[end..].strip_prefix(' ').unwrap_or(&text[end..]))
}

/// Manda o navegador fazer isto e mostra o que aconteceu.
fn browse(name: &str, argument: &str) -> Result<(), Failure> {
    if !desktop::is_running() {
        return Err(invalid("esta maquina nao tem ecra; arranca com make desktop"));
    }
    if name == "abrir" && argument.is_empty() {
        return Err(invalid("falta dizer o que abrir, por exemplo abrir example.com"));
    }
    let answer = orders::give(alloc::format!("{name} {argument}").trim(), name == "abrir").map_err(|reason| failure(Error::Refused, reason))?;
    show_text(&answer);
    Ok(())
}

impl Shell {
    fn path(&self, name: &str) -> String {
        let whole = if name.starts_with('/') { String::from(name) } else { alloc::format!("{}/{name}", self.directory) };
        fs::clean(&whole)
    }

    /// Uma linha inteira, que pode ter vários comandos.
    fn execute_line(&mut self, line: &str, depth: usize) -> Result<(), Failure> {
        self.execute_pipeline(line, depth, false).map(|_| ())
    }

    /// Corre uma linha guardando o que ela mostrar, para `$(...)`.
    fn execute_line_capture(&mut self, line: &str, depth: usize) -> Result<String, Failure> {
        Ok(self.execute_pipeline(line, depth, true)?.unwrap_or_default())
    }

    fn execute_pipeline(&mut self, line: &str, depth: usize, final_capture: bool) -> Result<Option<String>, Failure> {
        // `write` e `append` guardam o texto tal como foi escrito, para se poder
        // escrever um script com $(...), $((...)) e $1 sem eles correrem já.
        let first = line.trim_start().split(|letter: char| letter.is_whitespace()).next().unwrap_or("");
        let expanded_line = if first == "write" || first == "append" { String::from(line) } else { self.expand_line(line, depth)? };
        let pipeline = pipes::split(&expanded_line).ok_or_else(|| invalid("falta um comando a volta de |, ou um nome a seguir a >"))?;
        let mut text = match pipeline.input {
            Some(name) => {
                let path = self.path(&first_word(name).0);
                let data = files::with(|fs| fs.read(&path))?;
                Some(String::from_utf8_lossy(&data).into_owned())
            }
            None => None,
        };
        let mut output = None;
        for (index, command) in pipeline.commands.iter().enumerate() {
            let last = index + 1 == pipeline.commands.len();
            let captures = !last || pipeline.file.is_some() || final_capture;
            // Um ficheiro de comandos no meio pode mexer nisto, por isso é sempre à volta
            // de um comando de cada vez.
            terminal::join_up(text.take(), captures);
            let result = self.expand_alias(command).and_then(|expanded| {
                let first = expanded.trim_start().split(|letter: char| letter.is_whitespace()).next().unwrap_or("");
                if first == "write" || first == "append" {
                    Ok(expanded)
                } else {
                    self.expand_line(&expanded, depth)
                }
            });
            let result = match result {
                Ok(expanded) => self.execute(&expanded, depth),
                Err(error) => Err(error),
            };
            let shown = if captures { terminal::take_capture() } else { None };
            terminal::join_up(None, false);
            if result.is_err() {
                // O que ele disse pode explicar o que correu mal.
                show!("{}", shown.unwrap_or_default());
                return result.map(|_| None);
            }
            if captures {
                let shown = shown.ok_or_else(|| failure(Error::NoRoom, "e texto a mais para passar de um comando para outro"))?;
                if last && final_capture && pipeline.file.is_none() {
                    output = Some(shown.clone());
                }
                text = Some(shown);
            }
        }
        if let Some((name, append)) = pipeline.file {
            let data = text.unwrap_or_default();
            self.put(&first_word(name).0, append, &data)?;
            return Ok(if final_capture { Some(String::new()) } else { None });
        }
        Ok(if final_capture { output.or(text).or_else(|| Some(String::new())) } else { None })
    }

    /// `depth` conta os ficheiros de comandos que se chamam uns aos outros.
    fn execute(&mut self, command: &str, depth: usize) -> Result<(), Failure> {
        #[cfg(crash_test)]
        if let Some(kind) = command.strip_prefix("crash ") {
            crate::crash_test::provoke(kind);
            return Ok(());
        }
        let trimmed = command.trim_start();
        if let Some(equal) = trimmed.find('=') {
            let variable = &trimmed[..equal];
            if valid_env_name(variable) {
                let value = unquote(&trimmed[equal + 1..]);
                self.variables.insert(String::from(variable), value);
                return Ok(());
            }
        }
        let (name, argument) = command.split_once(' ').unwrap_or((command, ""));
        let argument = argument.trim();
        if let Some(body) = self.functions.get(name).cloned() {
            return self.call_function(name, &body, argument, depth);
        }
        match name {
            "find" | "grep" | "sort" | "count" | "wc" | "first" | "head" | "last" | "tail" | "unique" => {
                let canonical = match name {
                    "grep" => "find",
                    "wc" => "count",
                    "head" => "first",
                    "tail" => "last",
                    other => other,
                };
                return self.use_text(canonical, &words(argument));
            }
            "ls" | "cat" | "edit" | "mkdir" | "rm" | "mv" | "cp" | "cd" | "zip" | "unzip" => return self.use_files(name, &words(argument)),
            "write" | "append" => return self.write(name == "append", argument),
            "touch" => return self.touch(argument),
            "tree" => return self.tree(argument),
            "du" => return self.du(argument),
            "which" => return self.which(argument),
            "run" => return self.run_file(argument, depth),
            "save" => {
                let label = if argument.is_empty() { "guardada a mao" } else { argument };
                files::with(|fs| fs.save_version(label))?;
                show!("Guardado. versions mostra as versoes que ha.\n");
            }
            "restore" => {
                let number = argument.parse().map_err(|_| invalid("usa restore <numero>; ve os numeros com versions"))?;
                files::with(|fs| fs.restore(number))?;
                // A pasta onde se estava pode não existir nesta versão.
                self.directory = String::from("/");
                show!("O disco voltou a versao {number}. O que havia antes tambem ficou guardado.\n");
            }
            "abrir" | "ler" | "clicar" | "escrever" | "enviar" | "voltar" | "avancar" | "avançar" | "numeros" | "números" | "pdf" => browse(name, argument)?,
            "open" => self.open_window(argument)?,
            "history" => match argument {
                "" => {
                    for line in self.history.lines() {
                        show_text(line);
                    }
                }
                "clear" => {
                    self.history.clear();
                    if save_history(&self.history).is_err() {
                        show!("nao consegui limpar o historico no disco\n");
                    }
                }
                _ => return Err(invalid("usa history ou history clear")),
            },
            "alias" => {
                let (alias_name, alias_command) = first_word(argument);
                if alias_name.is_empty() {
                    for (name, command) in &self.aliases {
                        show!("{name} = {command}\n");
                    }
                } else if alias_command.is_empty() {
                    return Err(invalid("usa alias <nome> <comando>"));
                } else if !valid_alias_name(&alias_name) {
                    return Err(invalid("nome de alias invalido"));
                } else {
                    self.aliases.insert(alias_name, String::from(alias_command));
                    if save_aliases(&self.aliases).is_err() {
                        show!("nao consegui guardar os aliases\n");
                    }
                }
            }
            "unalias" => {
                let (alias_name, rest) = first_word(argument);
                if alias_name.is_empty() || !rest.is_empty() {
                    return Err(invalid("usa unalias <nome>"));
                }
                if self.aliases.remove(&alias_name).is_none() {
                    return Err(invalid("esse alias nao existe"));
                }
                if save_aliases(&self.aliases).is_err() {
                    show!("nao consegui guardar os aliases\n");
                }
            },
            "export" => return self.export(argument),
            "unset" => return self.unset(argument),
            "env" => return self.print_env(argument),
            "keyboard" => {
                let layout = Layout::from_name(argument).ok_or_else(|| invalid("usa keyboard pt ou keyboard us"))?;
                settings::set("teclado", argument)?;
                desktop::set_layout(layout);
            }
            "theme" => {
                if argument.is_empty() {
                    show!("{}\n", desktop::theme_name());
                } else {
                    if !desktop::set_theme(argument) {
                        return Err(invalid("usa theme escuro, theme claro ou theme contraste"));
                    }
                    settings::set("tema", desktop::theme_name())?;
                }
            }
            "startup" => self.startup(argument)?,
            "wallpaper" => {
                let name = if wallpaper::is_scene(argument) { argument.into() } else { self.path(argument) };
                desktop::set_wallpaper(&name).map_err(invalid)?;
            }
            "pin" | "unpin" if !argument.is_empty() => {
                if !desktop::is_running() {
                    return Err(invalid("esta maquina nao tem ecra; arranca com make desktop"));
                }
                let path = self.path(&first_word(argument).0);
                if name == "pin" { apps::pinned::pin(&path) } else { apps::pinned::unpin(&path) }.map_err(invalid)?;
            }
            "examples" => files::with(files::add_examples)?,
            "net" => return self.net(argument),
            "dns" => {
                if !network::set_dns(argument) {
                    return Err(invalid("usa dns 1.1.1.1, ou dns auto para o que a rede disser"));
                }
                settings::set("dns", argument)?;
            }
            "ping" => ping(argument)?,
            "fetch" => self.fetch(argument)?,
            "echo" => show!("{}\n", unquote(argument)),
            "set" => return self.set_variable(argument),
            "read" => return self.read_variable(argument),
            "test" => return self.test(argument),
            "calc" => calculate(argument)?,
            "sleep" => match argument.parse() {
                Ok(milliseconds) if milliseconds <= 10_000 => {
                    scheduler::sleep_ms(milliseconds);
                    show!("Acordei\n");
                }
                _ => return Err(invalid("usa sleep <ms> com 0 a 10000")),
            },
            "every" => return self.every(argument),
            "jobs" => return self.jobs(argument),
            "backup" => return self.backup(argument),
            "pkg" => return self.pkg(argument),
            "diff" => return self.diff(argument),
            "tr" => return self.translate(argument),
            "cut" => return self.cut(argument),
            "nl" => return self.number_lines(argument),
            "seq" => return self.sequence(argument),
            "sed" => return self.sed(argument),
            "xargs" => return self.xargs(argument, depth),
            "basename" => return self.path_part(argument, false),
            "dirname" => return self.path_part(argument, true),
            "tee" => return self.tee(argument),
            "watch" => return self.watch(argument, depth),
            "kill" => match argument.parse() {
                Ok(id) if stop_task(id) => {}
                Ok(_) => return Err(invalid("essa tarefa nao existe ou o kernel precisa dela")),
                Err(_) => return Err(invalid("usa kill <id>; ve os numeros com tasks")),
            },
            "volume" => match argument.parse() {
                Ok(volume) if volume <= 100 => sound::set_volume(volume, false),
                _ if argument.is_empty() => show!("{}\n", sound::volume().0),
                _ => return Err(invalid("usa volume <0 a 100>")),
            },
            "permissions" => self.permissions(argument)?,
            "projeto" => self.project(argument)?,
            "diagnostico" => self.diagnostics(argument)?,
            "lixeira" => self.trash(argument)?,
            "share" => self.share(argument)?,
            "profile" if argument.is_empty() => show_profile()?,
            "screenshot" => {
                let path = (!argument.is_empty()).then(|| self.path(&first_word(argument).0));
                if !desktop::is_running() {
                    return Err(invalid("esta maquina nao tem ecra; arranca com make desktop"));
                }
                show!("{}\n", desktop::save_photograph(path.as_deref())?);
            }
            "record" => {
                let path = (!argument.is_empty()).then(|| self.path(&first_word(argument).0));
                if !desktop::is_running() {
                    return Err(invalid("esta maquina nao tem ecra; arranca com make desktop"));
                }
                match desktop::record(None, path.as_deref()).map_err(invalid)? {
                    None => show!("A gravar. Escreve record outra vez para parar.\n"),
                    Some(film) => show!("{}\n", film::finished(film).map_err(invalid)?),
                }
            }
            "programs" if argument.is_empty() => built_in::PROGRAMS.iter().for_each(|(name, _)| show!("{name}\n")),
            _ if self.is_program(name) => self.run_program(name, argument)?,
            // Os restantes não aceitam nada a seguir ao nome.
            _ if !argument.is_empty() => return Err(unknown()),
            "help" => show!("{HELP}"),
            "pwd" => show!("{}\n", self.directory),
            "versions" => show_versions()?,
            "disk" => {
                let (used, total) = files::with(|fs| Ok(fs.usage()))?;
                show!("disco: {} KiB usados de {} KiB, a contar com as versoes guardadas\n", used / 1024, total / 1024);
            }
            "df" => {
                let (used, total) = files::with(|fs| Ok(fs.usage()))?;
                let free = total.saturating_sub(used);
                let percent = if total == 0 { 0 } else { used.saturating_mul(100) / total };
                show!(
                    "df: total {} KiB ({} MiB), usado {} KiB ({} MiB), livre {} KiB ({} MiB) ({}% usado)\n",
                    total / 1024,
                    total / (1024 * 1024),
                    used / 1024,
                    used / (1024 * 1024),
                    free / 1024,
                    free / (1024 * 1024),
                    percent,
                );
            }
            "verify" => {
                let blocks = files::with(|fs| fs.verify())?;
                show!("Li {blocks} blocos e estao todos inteiros.\n");
            }
            "format" => {
                files::reset().map_err(|error| match error {
                    fs::Error::AlreadyExists => invalid("este disco esta bom; format so apaga um que nao abra"),
                    other => other.into(),
                })?;
                show!("Disco pronto e vazio.\n");
            }
            "mem" => show_memory(),
            "sysinfo" => show_sysinfo(),
            "free" => show_free(),
            "uptime" => {
                let elapsed = clock::milliseconds() / 1_000;
                let hours = elapsed / 3_600;
                let minutes = elapsed % 3_600 / 60;
                let seconds = elapsed % 60;
                show!("uptime: {hours}h {minutes}m {seconds}s\n");
            }
            "date" => show!("{} UTC\n", Date(clock::date())),
            "ticks" => show!("ticks: {}; outras IRQ: {}\n", interrupts::ticks(), interrupts::unexpected()),
            "tasks" => show_tasks(),
            "demo" => demo()?,
            "loop" => {
                let id = scheduler::spawn("presa", stuck, 0).ok_or_else(no_room)?;
                show!("A tarefa {id} ficou presa. O resto continua; kill {id} acaba com ela.\n");
            }
            _ => return Err(unknown()),
        }
        Ok(())
    }

    fn export(&mut self, argument: &str) -> Result<(), Failure> {
        let parts = words(argument);
        if parts.is_empty() {
            return Err(invalid("usa export NOME=valor"));
        }
        for part in &parts {
            let Some((name, value)) = part.split_once('=') else {
                return Err(invalid("usa export NOME=valor"));
            };
            if !valid_env_name(name) {
                return Err(invalid("nome de variavel invalido"));
            }
            self.variables.insert(String::from(name), String::from(value));
        }
        if save_env(&self.variables).is_err() {
            show!("nao consegui guardar as variaveis\n");
        }
        Ok(())
    }

    fn unset(&mut self, argument: &str) -> Result<(), Failure> {
        let parts = words(argument);
        if parts.is_empty() {
            return Err(invalid("usa unset NOME"));
        }
        for name in parts {
            self.variables.remove(&name);
        }
        if save_env(&self.variables).is_err() {
            show!("nao consegui guardar as variaveis\n");
        }
        Ok(())
    }

    fn print_env(&self, argument: &str) -> Result<(), Failure> {
        if !argument.is_empty() {
            return Err(invalid("usa env"));
        }
        for (name, value) in &self.variables {
            show!("{name}={value}\n");
        }
        Ok(())
    }

    fn read_variable(&mut self, argument: &str) -> Result<(), Failure> {
        let (name, rest) = first_word(argument);
        if name.is_empty() || !rest.is_empty() {
            return Err(invalid("usa read <var>"));
        }
        if !valid_env_name(&name) {
            return Err(invalid("nome de variavel invalido"));
        }
        let line = match terminal::given_line() {
            Some(Some(line)) => line,
            Some(None) => return Err(failure(Error::ProgramFailed, "fim da entrada")),
            None => {
                let mut keyboard = Keyboard::default();
                keyboard
                    .read_line("", &History::default(), None)
                    .ok_or_else(|| failure(Error::Interrupted, "alguem o parou a meio"))?
            }
        };
        self.variables.insert(name, line);
        Ok(())
    }

    fn set_variable(&mut self, argument: &str) -> Result<(), Failure> {
        let Some((name, value)) = argument.trim().split_once('=') else {
            return Err(invalid("usa set NOME=valor"));
        };
        let name = name.trim();
        if !valid_env_name(name) {
            return Err(invalid("nome de variavel invalido"));
        }
        self.variables.insert(String::from(name), String::from(value.trim()));
        Ok(())
    }

    fn test(&self, argument: &str) -> Result<(), Failure> {
        let parts = words(argument);
        let truth = match parts.as_slice() {
            [flag, path] if flag == "-f" => matches!(files::with(|fs| fs.stat(&self.path(path))), Ok(node) if node.kind == Kind::File),
            [flag, path] if flag == "-d" => matches!(files::with(|fs| fs.stat(&self.path(path))), Ok(node) if node.kind == Kind::Directory),
            [flag, path] if flag == "-e" => files::with(|fs| fs.stat(&self.path(path))).is_ok(),
            [flag, path] if flag == "-z" => path.is_empty(),
            [flag, path] if flag == "-n" => !path.is_empty(),
            [left, operator, right] if operator == "=" || operator == "==" => left == right,
            [left, operator, right] if operator == "!=" => left != right,
            [left, operator, right] if operator == "-eq" || operator == "-ne" || operator == "-lt" || operator == "-le" || operator == "-gt" || operator == "-ge" => {
                let left: i64 = left.parse().map_err(|_| invalid("test precisa de numeros"))?;
                let right: i64 = right.parse().map_err(|_| invalid("test precisa de numeros"))?;
                match operator.as_str() {
                    "-eq" => left == right,
                    "-ne" => left != right,
                    "-lt" => left < right,
                    "-le" => left <= right,
                    "-gt" => left > right,
                    _ => left >= right,
                }
            }
            [value] => !value.is_empty(),
            _ => return Err(invalid("usa test -f <ficheiro>, test -d <pasta> ou test \"a\" = \"b\"")),
        };
        if truth {
            Ok(())
        } else {
            Err(failure(Error::ProgramFailed, "teste falso"))
        }
    }

    /// Expande variaveis, contas e `$(...)` numa linha ou comando.
    fn expand_line(&mut self, line: &str, depth: usize) -> Result<String, Failure> {
        let variables = self.expand_variables(line);
        let arithmetic = {
            let store = &self.variables;
            pipes::expand_arithmetic_with(&variables, |name| store.get(name).and_then(|value| value.trim().parse::<i64>().ok()))
        }
        .map_err(invalid)?;
        let mut captured_error: Option<Failure> = None;
        let expanded = pipes::expand_commands(&arithmetic, |command| match self.capture_command(command, depth) {
            Ok(text) => text,
            Err(error) => {
                captured_error = Some(error);
                String::new()
            }
        })
        .map_err(invalid)?;
        if let Some(error) = captured_error {
            return Err(error);
        }
        Ok(expanded)
    }

    fn capture_command(&mut self, command: &str, depth: usize) -> Result<String, Failure> {
        if depth >= 4 {
            return Err(invalid("comandos dentro de comandos"));
        }
        let result = terminal::preserving(|| self.execute_line_capture(command.trim(), depth + 1));
        let text = result?;
        Ok(String::from(text.trim_end_matches(|letter| letter == '\n' || letter == '\r')))
    }

    fn expand_variables(&self, line: &str) -> String {
        self.expand_variables_mode(line, true)
    }

    /// Expande variaveis; com `positional` falso, `$1..$9` e `$@` ficam como estão.
    fn expand_variables_mode(&self, line: &str, positional: bool) -> String {
        let mut result = String::with_capacity(line.len());
        let mut letters = line.chars().peekable();
        while let Some(letter) = letters.next() {
            if letter != '$' {
                result.push(letter);
                continue;
            }
            match letters.peek().copied() {
                Some('@') => {
                    letters.next();
                    if positional {
                        for (index, argument) in self.positional.iter().enumerate() {
                            if index > 0 {
                                result.push(' ');
                            }
                            result.push_str(argument);
                        }
                    } else {
                        result.push_str("$@");
                    }
                }
                Some(digit @ '1'..='9') => {
                    letters.next();
                    if positional {
                        let index = usize::from(digit as u8 - b'1');
                        if let Some(argument) = self.positional.get(index) {
                            result.push_str(argument);
                        }
                    } else {
                        result.push('$');
                        result.push(digit);
                    }
                }
                Some(next) if next.is_ascii_alphabetic() || next == '_' => {
                    let mut name = String::new();
                    while let Some(&next) = letters.peek() {
                        if next.is_ascii_alphanumeric() || next == '_' {
                            name.push(next);
                            letters.next();
                        } else {
                            break;
                        }
                    }
                    match self.variables.get(&name) {
                        Some(value) => result.push_str(value),
                        None => {
                            result.push('$');
                            result.push_str(&name);
                        }
                    }
                }
                _ => result.push('$'),
            }
        }
        result
    }

    fn diff(&self, argument: &str) -> Result<(), Failure> {
        let parts = words(argument);
        if parts.len() != 2 {
            return Err(invalid("usa diff <ficheiro1> <ficheiro2>"));
        }
        let old = files::with(|fs| fs.read(&self.path(&parts[0])))?;
        let new = files::with(|fs| fs.read(&self.path(&parts[1])))?;
        let changes = diff::unified_diff(&parts[0], Some(&old), Some(&new));
        if !changes.is_empty() {
            show_text(&changes);
        }
        Ok(())
    }

    fn translate(&self, argument: &str) -> Result<(), Failure> {
        let parts = words(argument);
        if parts.len() < 2 || parts.len() > 3 {
            return Err(invalid("usa tr <de> <para> [ficheiro]"));
        }
        let from = expand_set(&parts[0]);
        let to = expand_set(&parts[1]);
        if from.is_empty() {
            return Err(invalid("tr precisa de caracteres para trocar"));
        }
        let text = self.text(parts.get(2).map(String::as_str))?;
        let mut result = String::with_capacity(text.len());
        for letter in text.chars() {
            match from.iter().position(|other| *other == letter) {
                Some(index) => {
                    if let Some(replacement) = to.get(index).or_else(|| to.last()) {
                        result.push(*replacement);
                    }
                }
                None => result.push(letter),
            }
        }
        show_text(&result);
        Ok(())
    }

    fn cut(&self, argument: &str) -> Result<(), Failure> {
        let parts = words(argument);
        let (mut delimiter, mut field, mut file) = (None::<String>, None::<usize>, None::<String>);
        let mut index = 0;
        while index < parts.len() {
            let part = &parts[index];
            if part == "-d" || part == "--delimiter" {
                index += 1;
                delimiter = Some(parts.get(index).ok_or_else(|| invalid("usa cut -d <sep> -f <n> [ficheiro]"))?.clone());
            } else if let Some(value) = part.strip_prefix("-d").filter(|value| !value.is_empty()) {
                delimiter = Some(String::from(value));
            } else if part == "-f" || part == "--fields" {
                index += 1;
                let value = parts.get(index).ok_or_else(|| invalid("usa cut -d <sep> -f <n> [ficheiro]"))?;
                let number: usize = value.parse().map_err(|_| invalid("usa cut -d <sep> -f <n> [ficheiro]"))?;
                if number == 0 {
                    return Err(invalid("a coluna comeca em 1"));
                }
                field = Some(number);
            } else if let Some(value) = part.strip_prefix("-f").filter(|value| !value.is_empty()) {
                let number: usize = value.parse().map_err(|_| invalid("usa cut -d <sep> -f <n> [ficheiro]"))?;
                if number == 0 {
                    return Err(invalid("a coluna comeca em 1"));
                }
                field = Some(number);
            } else if part.starts_with('-') {
                return Err(invalid("usa cut -d <sep> -f <n> [ficheiro]"));
            } else if file.is_none() {
                file = Some(part.clone());
            } else {
                return Err(invalid("usa cut -d <sep> -f <n> [ficheiro]"));
            }
            index += 1;
        }
        let delimiter = delimiter.ok_or_else(|| invalid("usa cut -d <sep> -f <n> [ficheiro]"))?;
        let delimiter = match delimiter.strip_prefix('\'').and_then(|value| value.strip_suffix('\'')) {
            Some(value) => String::from(value),
            None => delimiter,
        };
        let field = field.ok_or_else(|| invalid("usa cut -d <sep> -f <n> [ficheiro]"))?;
        if delimiter.is_empty() {
            return Err(invalid("o separador nao pode ser vazio"));
        }
        let text = self.text(file.as_deref())?;
        let mut result = String::new();
        for line in text.lines() {
            result.push_str(line.split(delimiter.as_str()).nth(field - 1).unwrap_or(""));
            result.push('\n');
        }
        show_text(&result);
        Ok(())
    }

    fn number_lines(&self, argument: &str) -> Result<(), Failure> {
        let (name, rest) = first_word(argument);
        if !rest.is_empty() {
            return Err(invalid("usa nl [ficheiro]"));
        }
        let text = self.text((!name.is_empty()).then_some(name.as_str()))?;
        let mut result = String::new();
        for (index, line) in text.lines().enumerate() {
            result.push_str(&alloc::format!("{}  {}\n", index + 1, line));
        }
        show_text(&result);
        Ok(())
    }

    fn sequence(&self, argument: &str) -> Result<(), Failure> {
        let usage = "usa seq [inicio] <fim>";
        let parts = words(argument);
        let (start, end) = match parts.as_slice() {
            [end] => (1i64, end.parse::<i64>().map_err(|_| invalid(usage))?),
            [start, end] => (start.parse::<i64>().map_err(|_| invalid(usage))?, end.parse::<i64>().map_err(|_| invalid(usage))?),
            _ => return Err(invalid(usage)),
        };
        if start <= end {
            let count = end as i128 - start as i128 + 1;
            if count > 1_000_000 {
                return Err(invalid("sequencia demasiado longa"));
            }
            for value in start..=end {
                show!("{value}\n");
            }
        }
        Ok(())
    }

    fn sed(&self, argument: &str) -> Result<(), Failure> {
        let usage = "usa sed s/<de>/<para>/[g] [ficheiro]";
        let parts = fetch_words(argument);
        let Some(expression) = parts.first() else {
            return Err(invalid(usage));
        };
        if parts.len() > 2 {
            return Err(invalid(usage));
        }
        let (from, to, global) = parse_sed(expression).ok_or_else(|| invalid(usage))?;
        if from.is_empty() {
            return Err(invalid("sed precisa de texto para trocar"));
        }
        let text = self.text(parts.get(1).map(String::as_str))?;
        let mut result = String::new();
        for line in text.lines() {
            if global {
                result.push_str(&line.replace(&from, &to));
            } else {
                result.push_str(&replace_first(line, &from, &to));
            }
            result.push('\n');
        }
        show_text(&result);
        Ok(())
    }

    fn xargs(&mut self, argument: &str, depth: usize) -> Result<(), Failure> {
        let command = argument.trim();
        if command.is_empty() {
            return Err(invalid("usa xargs <comando>"));
        }
        let text = terminal::given().ok_or_else(|| invalid("xargs precisa de entrada de um pipe"))?;
        for line in text.lines() {
            let item = line.trim();
            if item.is_empty() {
                continue;
            }
            if scheduler::is_doomed() {
                return Err(failure(Error::Interrupted, "alguem o parou a meio"));
            }
            let full = alloc::format!("{command} {item}");
            let result = terminal::preserving(|| self.execute_line_capture(&full, depth + 1));
            let output = result?;
            show!("{output}");
        }
        Ok(())
    }

    fn path_part(&self, argument: &str, parent: bool) -> Result<(), Failure> {
        let parts = fetch_words(argument);
        let [path] = parts.as_slice() else {
            return Err(invalid(if parent { "usa dirname <caminho>" } else { "usa basename <caminho>" }));
        };
        if path.is_empty() {
            return Err(invalid("o caminho nao pode ser vazio"));
        }
        let value = if parent { dirname_of(path) } else { basename_of(path) };
        show!("{value}\n");
        Ok(())
    }

    fn tee(&self, argument: &str) -> Result<(), Failure> {
        let parts = fetch_words(argument);
        let (append, name) = match parts.as_slice() {
            [name] => (false, name.as_str()),
            [flag, name] if flag == "-a" => (true, name.as_str()),
            _ => return Err(invalid("usa tee [-a] <ficheiro>")),
        };
        let text = terminal::given().ok_or_else(|| invalid("tee precisa de entrada de um pipe"))?;
        self.put(name, append, &text)?;
        show!("{text}");
        Ok(())
    }

    fn watch(&mut self, argument: &str, depth: usize) -> Result<(), Failure> {
        let trimmed = argument.trim();
        let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
        let seconds = &trimmed[..end];
        let command = trimmed[end..].trim_start();
        let interval = seconds_ms(seconds).ok_or_else(|| invalid("usa watch <segundos> <comando>"))?;
        if command.is_empty() {
            return Err(invalid("usa watch <segundos> <comando>"));
        }
        loop {
            if scheduler::is_doomed() {
                return Err(failure(Error::Interrupted, "alguem o parou a meio"));
            }
            match self.execute_line(command, depth + 1) {
                Ok(()) => {}
                Err(Failure { error: Error::Interrupted, .. }) => {
                    return Err(failure(Error::Interrupted, "alguem o parou a meio"));
                }
                Err(_) => {}
            }
            if scheduler::is_doomed() {
                return Err(failure(Error::Interrupted, "alguem o parou a meio"));
            }
            scheduler::sleep_ms(interval);
        }
    }

    fn backup(&self, argument: &str) -> Result<(), Failure> {
        let (name, rest) = first_word(argument);
        if name.is_empty() || !rest.is_empty() {
            return Err(invalid("usa backup <pasta>"));
        }
        let source = self.path(&name);
        if files::with(|fs| fs.stat(&source))?.kind != Kind::Directory {
            return Err(fs::Error::NotDirectory.into());
        }
        let folder = fs::split(&source).last().copied().unwrap_or("disco");
        let prefix = if self.directory == "/" { String::from("/") } else { alloc::format!("{}/", self.directory) };
        let mut candidate = alloc::format!("{prefix}backup-{folder}.zip");
        let mut number = 2u32;
        loop {
            match files::with(|fs| fs.stat(&candidate)) {
                Err(fs::Error::NotFound) => break,
                Ok(_) => {
                    if number > 10_000 {
                        return Err(invalid("ja ha demasiados backups desta pasta"));
                    }
                    candidate = alloc::format!("{prefix}backup-{folder}-{number}.zip");
                    number += 1;
                }
                Err(error) => return Err(error.into()),
            }
        }
        let saved = archives::pack(&[source], Some(candidate)).map_err(invalid)?;
        show!("Backup criado em {saved}\n");
        Ok(())
    }

    fn every(&self, argument: &str) -> Result<(), Failure> {
        let (seconds_text, command) = first_word(argument);
        let seconds: u64 = seconds_text.parse().map_err(|_| invalid("usa every <segundos> <comando>"))?;
        let interval_ms = seconds.checked_mul(1_000).filter(|ms| *ms > 0).ok_or_else(|| invalid("usa every <segundos> <comando>"))?;
        if command.is_empty() {
            return Err(invalid("usa every <segundos> <comando>"));
        }
        let mut jobs = JOBS.lock();
        jobs.retain(|job| scheduler::is_alive(job.id));
        if jobs.len() >= MAX_JOBS {
            return Err(failure(Error::NoRoom, "nao cabem mais tarefas agendadas"));
        }
        let id = scheduler::spawn(&alloc::format!("every {seconds}s"), run_scheduled, 0).ok_or_else(no_room)?;
        jobs.push(ScheduledJob {
            id,
            seconds,
            interval_ms,
            command: String::from(command),
            directory: self.directory.clone(),
            aliases: self.aliases.clone(),
            variables: self.variables.clone(),
        });
        show!("Tarefa {id} agendada a cada {seconds} s: {command}\n");
        Ok(())
    }

    fn jobs(&self, argument: &str) -> Result<(), Failure> {
        if argument.is_empty() {
            let mut jobs = JOBS.lock();
            jobs.retain(|job| scheduler::is_alive(job.id));
            if jobs.is_empty() {
                show!("sem tarefas agendadas\n");
                return Ok(());
            }
            show!(" id  intervalo  comando\n");
            for job in jobs.iter() {
                show!("{:>3}  {:>7}s  {}\n", job.id, job.seconds, job.command);
            }
            return Ok(());
        }
        let (action, rest) = first_word(argument);
        let (id_text, extra) = first_word(&rest);
        if action != "stop" || id_text.is_empty() || !extra.is_empty() {
            return Err(invalid("usa jobs ou jobs stop <id>"));
        }
        let id: scheduler::Id = id_text.parse().map_err(|_| invalid("usa jobs stop <id>"))?;
        if !stop_task(id) {
            return Err(invalid("essa tarefa nao existe ou o kernel precisa dela"));
        }
        Ok(())
    }

    fn expand_alias(&self, command: &str) -> Result<String, Failure> {
        let mut current = String::from(command.trim_start());
        for _ in 0..16 {
            let (name, rest) = first_word(&current);
            let Some(value) = self.aliases.get(&name) else { return Ok(current) };
            current = if rest.is_empty() {
                value.clone()
            } else {
                alloc::format!("{value} {rest}")
            };
        }
        Err(invalid("aliases em ciclo"))
    }

    fn touch(&self, argument: &str) -> Result<(), Failure> {
        let (name, rest) = first_word(argument);
        if name.is_empty() || !rest.is_empty() {
            return Err(invalid("usa touch <ficheiro>"));
        }
        let path = self.path(&name);
        let exists = match files::with(|fs| fs.stat(&path)) {
            Ok(node) if node.kind == Kind::Directory => return Err(fs::Error::IsDirectory.into()),
            Ok(_) => true,
            Err(fs::Error::NotFound) => false,
            Err(error) => return Err(error.into()),
        };
        if !exists {
            files::with(|fs| fs.write(&path, &[]))?;
        }
        Ok(())
    }

    fn tree(&self, argument: &str) -> Result<(), Failure> {
        let path = if argument.is_empty() {
            self.directory.clone()
        } else {
            self.path(&first_word(argument).0)
        };
        show_tree(&path)
    }

    fn du(&self, argument: &str) -> Result<(), Failure> {
        let path = if argument.is_empty() {
            self.directory.clone()
        } else {
            self.path(&first_word(argument).0)
        };
        let total = disk_usage(&path, 0)?;
        show!("{total} bytes ({} KiB)\n", total / 1024);
        Ok(())
    }

    fn which(&self, argument: &str) -> Result<(), Failure> {
        let (name, rest) = first_word(argument);
        if name.is_empty() || !rest.is_empty() {
            return Err(invalid("usa which <nome>"));
        }
        if let Some(expansion) = self.aliases.get(&name) {
            show!("{name} e um alias para: {expansion}\n");
            return Ok(());
        }
        if COMMANDS.contains(&name.as_str()) || built_in::find(&name).is_some() {
            show!("{name} e um comando built-in\n");
            return Ok(());
        }
        if let Some(resolved) = self.find_program(&name).filter(|resolved| resolved != &name) {
            show!("{name} e um ficheiro: {resolved}\n");
            return Ok(());
        }
        let path = self.path(&name);
        match files::with(|fs| fs.stat(&path)) {
            Ok(node) if node.kind == Kind::File => show!("{name} e um ficheiro: {path}\n"),
            Ok(_) => return Err(invalid("e uma pasta, nao um comando")),
            Err(fs::Error::NotFound) => return Err(invalid("comando nao encontrado")),
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    fn open_window(&self, name: &str) -> Result<(), Failure> {
        if !desktop::is_running() {
            return Err(invalid("esta maquina nao tem ecra; arranca com make desktop"));
        }
        if name.is_empty() {
            return Err(invalid("falta dizer o que abrir"));
        }
        if let Some(file) = name.strip_prefix("editor ") {
            let path = self.path(&first_word(file.trim_start()).0);
            if files::with(|fs| fs.stat(&path))?.kind != Kind::File {
                return Err(invalid("o Editor precisa de um ficheiro"));
            }
            apps::open_editor(&path);
        } else if name.contains("://") {
            apps::open_address(name);
        } else if !apps::launch_named(name) {
            let path = self.path(&first_word(name).0);
            match files::with(|fs| fs.stat(&path))?.kind {
                Kind::Directory => apps::open_folder(&path),
                Kind::File => apps::open_file(&path),
            }
        }
        Ok(())
    }

    fn use_files(&mut self, name: &str, arguments: &[String]) -> Result<(), Failure> {
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        match (name, &arguments[..]) {
            ("ls", []) => list(&self.directory)?,
            ("ls", [path]) => list(&self.path(path))?,
            ("cat", []) => show_text(&self.text(None)?),
            ("cat", [path]) => {
                let data = files::with(|fs| fs.read(&self.path(path)))?;
                show_text(&String::from_utf8_lossy(&data));
            }
            ("edit", [path]) => {
                let path = self.path(path);
                edit::run(&path).map_err(|error| match error {
                    Some(error) => error.into(),
                    None => failure(Error::InvalidText, "este ficheiro nao e texto"),
                })?;
            }
            ("mkdir", [path]) => files::with(|fs| fs.make_directory(&self.path(path)))?,
            ("rm", [path]) => files::with(|fs| fs.remove(&self.path(path), false))?,
            ("rm", ["-r", path]) => files::with(|fs| {
                fs.ensure_version(&alloc::format!("antes de rm -r {path}"))?;
                fs.remove(&self.path(path), true)
            })?,
            ("mv", [from, to]) => {
                let old = self.path(from);
                let new = files::with(|fs| {
                    let to = inside(fs, self.path(to), from);
                    fs.rename(&old, &to)?;
                    Ok(to)
                })?;
                apps::pinned::renamed(&old, &new);
            }
            ("cp", [from, to]) => files::with(|fs| {
                let data = fs.read(&self.path(from))?;
                let to = inside(fs, self.path(to), from);
                fs.write(&to, &data)
            })?,
            ("cd", []) => self.directory = String::from("/"),
            ("cd", [path]) => {
                let path = self.path(path);
                if files::with(|fs| fs.stat(&path))?.kind != Kind::Directory {
                    return Err(fs::Error::NotDirectory.into());
                }
                self.directory = path;
            }
            ("zip", [to, rest @ ..]) if !rest.is_empty() => {
                let paths: Vec<String> = rest.iter().map(|path| self.path(path)).collect();
                archives::pack(&paths, Some(self.path(to))).map_err(invalid)?;
            }
            ("unzip", ["-l", path]) => {
                for entry in archives::list(&self.path(path)).map_err(invalid)? {
                    show!("{:>10}  ", entry.size);
                    show_text(&entry.path);
                }
            }
            ("unzip", [path]) => show_unpacked(archives::unpack(&self.path(path), None))?,
            ("unzip", [path, to]) => show_unpacked(archives::unpack(&self.path(path), Some(self.path(to))))?,
            _ => return Err(invalid("faltam ou sobram nomes; ve com help")),
        }
        Ok(())
    }

    /// O texto de um ficheiro ou, sem nome, o que o comando anterior mostrou.
    fn text(&self, name: Option<&str>) -> Result<String, Failure> {
        let Some(name) = name else {
            return terminal::given().ok_or_else(|| invalid("diz um ficheiro, ou junta com | a seguir a outro comando"));
        };
        let data = files::with(|fs| fs.read(&self.path(name)))?;
        Ok(String::from_utf8_lossy(&data).into_owned())
    }

    /// Comandos que leem texto e mostram uma parte dele.
    fn use_text(&self, name: &str, arguments: &[String]) -> Result<(), Failure> {
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let number = |text: &str| text.parse::<usize>().ok();
        match (name, &arguments[..]) {
            ("find", [wanted]) => pipes::find(&self.text(None)?, wanted).for_each(|(_, line)| show_text(line)),
            ("find", [wanted, place]) => {
                let path = self.path(place);
                if files::with(|fs| fs.stat(&path))?.kind == Kind::Directory {
                    return search(&path, wanted, 0);
                }
                pipes::find(&self.text(Some(place))?, wanted).for_each(|(_, line)| show_text(line));
            }
            ("sort", [] | [_]) => pipes::sort(&self.text(arguments.first().copied())?).into_iter().for_each(show_text),
            ("unique", [] | [_]) => {
                let text = self.text(arguments.first().copied())?;
                let mut seen = BTreeSet::new();
                text.lines().filter(|line| seen.insert(*line)).for_each(show_text);
            }
            ("count", [] | [_]) => {
                let (lines, words, letters) = pipes::count(&self.text(arguments.first().copied())?);
                show!("{lines} linhas, {words} palavras, {letters} letras\n");
            }
            ("first" | "last", [] | [_] | [_, _]) => {
                let count = arguments.iter().find_map(|word| number(word)).unwrap_or(10);
                let text = self.text(arguments.iter().find(|word| number(word).is_none()).copied())?;
                let skip = if name == "last" { text.lines().count().saturating_sub(count) } else { 0 };
                text.lines().skip(skip).take(count).for_each(show_text);
            }
            _ => return Err(invalid("faltam ou sobram coisas; ve com help")),
        }
        Ok(())
    }

    fn fetch(&self, argument: &str) -> Result<(), Failure> {
        let usage = "usa fetch [-X POST] [-d \"dados\"] [-H \"Cabecalho: valor\"] <url> [ficheiro]";
        let parts = fetch_words(argument);
        let (mut method, mut data, mut headers, mut positional) = (None::<String>, None::<String>, Vec::new(), Vec::new());
        let mut index = 0;
        while index < parts.len() {
            match parts[index].as_str() {
                "-X" | "--request" => {
                    index += 1;
                    method = Some(parts.get(index).ok_or_else(|| invalid(usage))?.clone());
                }
                "-d" | "--data" => {
                    index += 1;
                    data = Some(parts.get(index).ok_or_else(|| invalid(usage))?.clone());
                }
                "-H" | "--header" => {
                    index += 1;
                    let line = parts.get(index).ok_or_else(|| invalid(usage))?;
                    let Some((name, value)) = line.split_once(':') else {
                        return Err(invalid("usa -H \"Cabecalho: valor\""));
                    };
                    if name.trim().is_empty() {
                        return Err(invalid("o cabecalho precisa de um nome"));
                    }
                    headers.push((String::from(name.trim()), String::from(value.trim())));
                }
                part if part.starts_with('-') => return Err(invalid(usage)),
                part => positional.push(String::from(part)),
            }
            index += 1;
        }
        if positional.is_empty() || positional.len() > 2 {
            return Err(invalid(usage));
        }
        let custom = method.is_some() || data.is_some() || !headers.is_empty();
        let (url, response) = if custom {
            let method_text = method.as_deref().unwrap_or(if data.is_some() { "POST" } else { "GET" });
            let body = data.as_deref().unwrap_or("");
            let request = crate::http::Request { method: method_text, headers, body: body.as_bytes(), ..Default::default() };
            network::fetch_request(request, &positional[0]).map_err(|reason| failure(Error::Network, reason))?
        } else {
            network::fetch(&positional[0]).map_err(|reason| failure(Error::Network, reason))?
        };
        if !(200..300).contains(&response.status) {
            return Err(failure(Error::Network, alloc::format!("{} respondeu {}", url.show(), response.status)));
        }
        if positional.len() == 1 {
            show_text(&response.text());
        } else {
            let path = self.path(&positional[1]);
            files::with(|fs| fs.write(&path, &response.body))?;
            show!("{} bytes guardados em {path}\n", response.body.len());
        }
        Ok(())
    }

    fn net(&self, argument: &str) -> Result<(), Failure> {
        match argument.trim() {
            "" => show_network(),
            "renew" => {
                network::renew().map_err(|error| failure(Error::Network, network::explain(error)))?;
                show!("DHCP renovado.\n");
                show_network()
            }
            _ => Err(invalid("usa net ou net renew")),
        }
    }

    fn pkg(&self, argument: &str) -> Result<(), Failure> {
        let parts = words(argument);
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        match parts[..] {
            ["list"] => {
                let mut names: Vec<String> = Vec::new();
                match files::with(|fs| fs.list("/bin")) {
                    Ok(entries) => {
                        for entry in entries {
                            if entry.node.kind != Kind::File {
                                continue;
                            }
                            let name = entry.name.strip_suffix(".py").or_else(|| entry.name.strip_suffix(".vibe")).unwrap_or(&entry.name);
                            if !names.iter().any(|old| old == name) {
                                names.push(String::from(name));
                            }
                        }
                    }
                    Err(fs::Error::NotFound) => {}
                    Err(error) => return Err(error.into()),
                }
                names.sort();
                if names.is_empty() {
                    show!("(nenhum pacote instalado)\n");
                } else {
                    for name in names {
                        show!("{name}\n");
                    }
                }
                Ok(())
            }
            ["install", url, name] => self.pkg_install(url, name),
            ["remove", name] => self.pkg_remove(name),
            _ => Err(invalid("usa pkg install <url> <nome>, pkg list ou pkg remove <nome>")),
        }
    }

    fn pkg_install(&self, url: &str, name: &str) -> Result<(), Failure> {
        if name.is_empty() || name.contains('/') || name.contains("..") {
            return Err(invalid("nome de pacote invalido"));
        }
        let url_path = url.split(['?', '#']).next().unwrap_or(url);
        let filename = if name.ends_with(".py") || name.ends_with(".vibe") {
            String::from(name)
        } else if url_path.ends_with(".py") {
            alloc::format!("{name}.py")
        } else if url_path.ends_with(".vibe") {
            alloc::format!("{name}.vibe")
        } else {
            return Err(invalid("o nome ou o endereco tem de acabar em .py ou .vibe"));
        };
        let stem = filename.strip_suffix(".py").or_else(|| filename.strip_suffix(".vibe")).unwrap_or("");
        if stem.is_empty() || stem.contains("..") || !stem.chars().all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-' | '.')) {
            return Err(invalid("nome de pacote invalido"));
        }
        let (url, response) = network::fetch(url).map_err(|reason| failure(Error::Network, reason))?;
        if !(200..300).contains(&response.status) {
            return Err(failure(Error::Network, alloc::format!("{} respondeu {}", url.show(), response.status)));
        }
        let path = alloc::format!("/bin/{filename}");
        files::with(|fs| {
            match fs.stat("/bin") {
                Ok(node) if node.kind == Kind::Directory => {}
                Ok(_) => return Err(fs::Error::NotDirectory),
                Err(fs::Error::NotFound) => fs.make_directory("/bin")?,
                Err(error) => return Err(error),
            }
            fs.write(&path, &response.body)
        })?;
        show!("{filename} instalado em {path} ({} bytes)\n", response.body.len());
        Ok(())
    }

    fn pkg_remove(&self, name: &str) -> Result<(), Failure> {
        if name.is_empty() || name.contains('/') || name.contains("..") {
            return Err(invalid("nome de pacote invalido"));
        }
        let candidates: Vec<String> = if name.ends_with(".py") || name.ends_with(".vibe") {
            Vec::from([alloc::format!("/bin/{name}")])
        } else {
            Vec::from([alloc::format!("/bin/{name}.py"), alloc::format!("/bin/{name}.vibe")])
        };
        let mut removed = false;
        for candidate in candidates {
            match files::with(|fs| fs.remove(&candidate, false)) {
                Ok(()) => removed = true,
                Err(fs::Error::NotFound) => {}
                Err(error) => return Err(error.into()),
            }
        }
        if !removed {
            return Err(invalid("esse pacote nao existe"));
        }
        show!("{name} removido de /bin\n");
        Ok(())
    }

    /// O que se deixou cada programa fazer.
    fn permissions(&self, argument: &str) -> Result<(), Failure> {
        let (action, name) = first_word(argument);
        let who = self.path(&first_word(name).0);
        match (action.as_str(), name.is_empty()) {
            ("", _) => show_text(&permissions::saved()),
            ("allow", false) if files::with(|fs| fs.stat(&who))?.kind == Kind::File => {
                if !permissions::allow_all(&who)? {
                    return Err(invalid("esse nome tem letras que nao se podem guardar"));
                }
            }
            ("forget", false) if permissions::forget(&who)? == 0 => return Err(invalid("nao ha nada guardado sobre esse programa")),
            ("forget", false) => {}
            _ => return Err(invalid("usa permissions, permissions allow jogo.vibe ou permissions forget jogo.vibe")),
        }
        Ok(())
    }

    /// Gera um relatório de diagnóstico em texto simples e, opcionalmente, envia-o para a partilha.
    fn diagnostics(&self, argument: &str) -> Result<(), Failure> {
        let mut to_share = false;
        let mut path_arg: Option<String> = None;
        for arg in words(argument) {
            if arg == "--partilha" {
                to_share = true;
            } else if path_arg.is_none() {
                path_arg = Some(arg);
            } else {
                return Err(invalid("usa diagnostico [caminho] [--partilha]"));
            }
        }
        let local_path = match path_arg {
            Some(path) => self.path(&path),
            None => String::from("/diagnostico.txt"),
        };
        let share_name = if to_share {
            let name = share::last_name(&local_path);
            if name.is_empty() {
                return Err(invalid("caminho invalido para partilha"));
            }
            Some(name)
        } else {
            None
        };

        let mut report = String::from("=== Diagnostico vibeOS ===\n");
        report.push_str(&sysinfo_text());
        report.push_str("\n=== Projetos ===\n");
        match project::list_projects() {
            Ok(list) if list.is_empty() => report.push_str("Sem projetos em /projetos\n"),
            Ok(list) => {
                for p in list {
                    report.push_str(&alloc::format!("{}  r{}  {}  {}\n", p.name, p.head, p.path, p.url));
                }
            }
            Err(e) => report.push_str(&alloc::format!("Erro ao listar projetos: {e}\n")),
        }
        report.push_str("\n=== Registo ===\n");
        terminal::join_up(Some(String::new()), true);
        log::show(log::CAPACITY);
        let logs = terminal::take_capture().unwrap_or_default();
        terminal::join_up(None, false);
        report.push_str(&logs);

        let bytes = report.as_bytes();
        files::with(|fs| fs.write(&local_path, bytes))?;
        show!("OK diagnostico guardado em {local_path} ({} bytes)\n", bytes.len());
        if let Some(share_name) = share_name {
            share::send(&local_path, &share_name, true).map_err(|e| {
                failure(Error::Files, alloc::format!("diagnostico guardado em {local_path}, mas falhou o envio para a partilha: {e}"))
            })?;
            show!("Partilha Mac: {share_name}\n");
        }
        Ok(())
    }

    /// Gere a lixeira em `/.lixeira` (listar, apagar, restaurar e esvaziar).
    fn trash(&self, argument: &str) -> Result<(), Failure> {
        let args = words(argument);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match &args[..] {
            [] | ["listar"] => {
                let items = trash::list().map_err(invalid)?;
                if items.is_empty() {
                    show!("Lixeira vazia.\n");
                } else {
                    for item in items {
                        show!("#{}  {}  (de {})\n", item.id, item.name, item.original);
                    }
                }
            }
            ["apagar", path] => {
                let item = trash::put(&self.path(path)).map_err(invalid)?;
                show!("OK movido para a lixeira (#{})\n", item.id);
            }
            ["restaurar", id] => {
                let id = id.trim_start_matches('#').parse::<u32>().map_err(|_| invalid("usa lixeira restaurar <id>"))?;
                let path = trash::restore(id).map_err(invalid)?;
                show!("OK restaurado para {path}\n");
            }
            ["esvaziar"] => {
                let count = trash::empty().map_err(invalid)?;
                show!("OK lixeira esvaziada ({count} itens)\n");
            }
            _ => return Err(invalid("usa lixeira [listar|apagar <caminho>|restaurar <id>|esvaziar]")),
        }
        Ok(())
    }

    /// Copia de e para a pasta partilhada com o computador.
    fn share(&self, argument: &str) -> Result<(), Failure> {
        let words = words(argument);
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let count = |count: usize| if count == 1 { String::from("1 ficheiro") } else { alloc::format!("{count} ficheiros") };
        let refuse = |reason: &'static str| failure(Error::Files, reason);
        match words[..] {
            ["get", from, ref rest @ ..] if rest.len() < 2 => {
                let name = share::last_name(from);
                let to = files::with(|fs| Ok(fs::clean(&inside(fs, self.path(rest.first().unwrap_or(&".")), &name))))?;
                show!("{} em {to}\n", count(share::bring(from, &to).map_err(refuse)?));
            }
            ["put", ref rest @ ..] if !rest.is_empty() => {
                let replace = rest[0] == "-f";
                let (from, to) = match rest[usize::from(replace)..] {
                    [from] => (self.path(from), share::last_name(&self.path(from))),
                    [from, to] => (self.path(from), String::from(to)),
                    _ => return Err(invalid("usa share put <nome>")),
                };
                show!("{} na partilha, em {to}\n", count(share::send(&from, &to, replace).map_err(refuse)?));
            }
            [] | [_] if !matches!(words.first(), Some(&"get" | &"put")) => {
                for item in share::list(words.first().unwrap_or(&"")).map_err(refuse)? {
                    match item.is_directory {
                        true => show!("          {}/\n", item.name),
                        false => show!("{:>8}  {}\n", item.size, item.name),
                    }
                }
            }
            _ => return Err(invalid("usa share, share get <nome> ou share put <nome>")),
        }
        Ok(())
    }

    /// Encontra um programa pelo nome: built-in, ficheiro indicado, ou em /bin.
    fn find_program(&self, name: &str) -> Option<String> {
        if built_in::find(name).is_some() {
            return Some(String::from(name));
        }
        let direct = self.path(name);
        if (name.contains('/') || rights::language(name).is_some())
            && files::with(|fs| fs.stat(&direct)).is_ok_and(|node| node.kind == Kind::File)
        {
            return Some(String::from(name));
        }
        if !name.contains('/') && rights::language(name).is_none() {
            for extension in [".py", ".vibe"] {
                let candidate = alloc::format!("/bin/{name}{extension}");
                if files::with(|fs| fs.stat(&candidate)).is_ok_and(|node| node.kind == Kind::File) {
                    return Some(candidate);
                }
            }
        }
        None
    }

    /// Há um programa com este nome, no disco ou vindo com o sistema?
    fn is_program(&self, name: &str) -> bool {
        self.find_program(name).is_some()
    }

    /// Corre um programa e espera que acabe.
    fn run_program(&self, name: &str, arguments: &str) -> Result<(), Failure> {
        let resolved = if built_in::find(name).is_some() { String::from(name) } else { self.find_program(name).ok_or_else(unknown)? };
        if built_in::find(&resolved).is_none() {
            if let Some(language) = rights::language(&resolved) {
                return self.run_program(language, &alloc::format!("\"{resolved}\" {arguments}"));
            }
        }
        let (id, outcome) = {
            let read;
            let image = match built_in::find(&resolved) {
                Some(image) => image,
                None => {
                    read = files::with(|fs| fs.read(&self.path(&resolved)))?;
                    &read
                }
            };
            // O Ctrl+C passa a ser para o programa; este comando fica para contar
            // como ele acabou.
            let named = arguments.split_whitespace().map(|word| self.path(word)).collect();
            let rights = match built_in::find(&resolved) {
                Some(_) => Rights::built_in(&resolved, arguments, false, named),
                None => Rights::stranger(&self.path(&resolved), named),
            };
            let _guard = IrqGuard::new();
            let (id, outcome) = program::start(&resolved, image, arguments, &self.directory, rights).map_err(|refusal| match refusal {
                Refusal::NotProgram => failure(Error::InvalidValue, "isto nao e um programa do vibeOS"),
                Refusal::NoRoom => failure(Error::NoRoom, "o programa nao cabe na memoria"),
            })?;
            terminal::set_command(Some(id));
            (id, outcome)
        };
        scheduler::join(id);
        match outcome.get() {
            Ending::Exited(0) => Ok(()),
            Ending::Exited(code) => Err(failure(Error::ProgramFailed, alloc::format!("acabou com o codigo {code}"))),
            Ending::Failed(reason) => Err(failure(Error::ProgramFailed, String::from(reason.as_str()))),
            Ending::Killed => Err(failure(Error::Interrupted, "alguem o parou a meio")),
        }
    }

    fn project(&self, argument: &str) -> Result<(), Failure> {
        let args = words(argument);
        let Some(action) = args.first().map(String::as_str) else {
            show!(
                "Uso: projeto <comando> [opcoes]\n\
                 \x20 importar <url> [nome]          importa repositorio publico HTTPS\n\
                 \x20 listar                         lista projetos em /projetos\n\
                 \x20 estado [caminho]               mostra alteracoes pendentes\n\
                 \x20 diff [caminho] [rev]           mostra diff unificado (Git)\n\
                 \x20 guardar <msg> [caminho]        cria uma revisao local\n\
                 \x20 historico [caminho]            lista revisoes locais\n\
                 \x20 restaurar <rev> [caminho]      restaura revisao (guarda pendentes)\n\
                 \x20 exportar [caminho] [rev] [--partilha]  exporta .patch para Git\n\
                 \x20 abrir [caminho]                abre na app Projetos\n\
                 \x20 correr [pasta]                 pre-visualiza index.html\n\
                 \x20 ver-mac <porta>                abre um servidor do Mac ja a correr\n"
            );
            return Ok(());
        };
        let resolve = |arg: Option<&String>| -> String {
            match arg {
                Some(p) => self.path(p),
                None => self.directory.clone(),
            }
        };
        match action {
            "importar" => {
                let Some(url) = args.get(1) else {
                    return Err(invalid("usa projeto importar <url-https> [nome]"));
                };
                let name = args.get(2).map(String::as_str);
                let mut last_kib = usize::MAX;
                let mut on_progress = |p: project::Progress| match p {
                    project::Progress::Connecting => show!("A ligar...\n"),
                    project::Progress::Downloading { bytes, .. } => {
                        let kib = bytes / 1024;
                        if last_kib == usize::MAX || kib >= last_kib + 64 {
                            last_kib = kib;
                            show!("A transferir: {kib} KiB\n");
                        }
                    }
                    project::Progress::Unpacking { done, total } => {
                        if done == total || done == 1 {
                            show!("A extrair: {done}/{total} ficheiros\n");
                        }
                    }
                    project::Progress::SavingBaseline => show!("A guardar base local...\n"),
                };
                let is_cancelled = || scheduler::is_doomed();
                let info = project::import(url, name, &mut on_progress, &is_cancelled).map_err(|reason| {
                    if scheduler::is_doomed() {
                        failure(Error::Interrupted, reason)
                    } else {
                        failure(Error::InvalidValue, reason)
                    }
                })?;
                show!("OK importado: {} ({})\n", info.name, info.path);
            }
            "listar" => {
                let list = project::list_projects().map_err(|e| failure(Error::InvalidValue, e))?;
                if list.is_empty() {
                    show!("Sem projetos em /projetos\n");
                } else {
                    for p in list {
                        show!("{}  r{}  {}  {}\n", p.name, p.head, p.path, p.url);
                    }
                }
            }
            "estado" => {
                let path = resolve(args.get(1));
                let report = project::status(&path).map_err(|e| failure(Error::InvalidValue, e))?;
                show!(
                    "Projeto: {} ({})\nOrigem: {}\nRevisao atual: r{} (ultima: r{})\n",
                    report.project.name,
                    report.project.path,
                    report.project.url,
                    report.project.head,
                    report.project.latest
                );
                if report.changes.is_empty() {
                    show!("Sem alteracoes pendentes.\n");
                } else {
                    for c in &report.changes {
                        let tag = match c.kind {
                            diff::ChangeKind::Added => "A",
                            diff::ChangeKind::Modified => "M",
                            diff::ChangeKind::Deleted => "D",
                        };
                        show!("{tag} {}\n", c.path);
                    }
                }
            }
            "diff" => {
                let (path, rev) = match (args.get(1), args.get(2)) {
                    (Some(a), Some(b)) => (self.path(a), Some(b.trim_start_matches('r').parse::<u32>().map_err(|_| invalid("numero de revisao invalido"))?)),
                    (Some(a), None) => {
                        if let Ok(r) = a.trim_start_matches('r').parse::<u32>() {
                            if project::is_project(&self.directory) {
                                (self.directory.clone(), Some(r))
                            } else {
                                (self.path(a), None)
                            }
                        } else {
                            (self.path(a), None)
                        }
                    }
                    _ => (self.directory.clone(), None),
                };
                let text = project::diff(&path, rev).map_err(|e| failure(Error::InvalidValue, e))?;
                if text.is_empty() {
                    show!("Sem diferencas.\n");
                } else {
                    show!("{text}");
                    if !text.ends_with('\n') {
                        show!("\n");
                    }
                }
            }
            "guardar" | "rever" => {
                let Some(message) = args.get(1) else {
                    return Err(invalid("usa projeto guardar \"mensagem\" [caminho]"));
                };
                let path = resolve(args.get(2));
                let rev = project::commit(&path, message).map_err(|e| failure(Error::InvalidValue, e))?;
                show!("OK revisao r{} guardada: {}\n", rev.id, rev.message);
            }
            "historico" | "log" => {
                let path = resolve(args.get(1));
                let revs = project::history(&path).map_err(|e| failure(Error::InvalidValue, e))?;
                for r in revs {
                    show!("r{} (pai r{})  {}\n", r.id, r.parent, r.message);
                }
            }
            "restaurar" => {
                let Some(rev_arg) = args.get(1) else {
                    return Err(invalid("usa projeto restaurar <rev> [caminho]"));
                };
                let rev_id = rev_arg.trim_start_matches('r').parse::<u32>().map_err(|_| invalid("numero de revisao invalido"))?;
                let path = resolve(args.get(2));
                let res = project::restore(&path, rev_id).map_err(|e| failure(Error::InvalidValue, e))?;
                if let Some(backup) = res.backup_rev {
                    show!("OK restaurado para r{} (alteracoes pendentes guardadas em r{})\n", res.restored, backup);
                } else {
                    show!("OK restaurado para r{}\n", res.restored);
                }
            }
            "exportar" => {
                let mut to_share = false;
                let mut positional = Vec::new();
                for a in args.iter().skip(1) {
                    if a == "--partilha" || a == "--mac" {
                        to_share = true;
                    } else {
                        positional.push(a);
                    }
                }
                let (path, rev) = match (positional.first(), positional.get(1)) {
                    (Some(a), Some(b)) => (self.path(a), Some(b.trim_start_matches('r').parse::<u32>().map_err(|_| invalid("numero de revisao invalido"))?)),
                    (Some(a), None) => {
                        if let Ok(r) = a.trim_start_matches('r').parse::<u32>() {
                            if project::is_project(&self.directory) {
                                (self.directory.clone(), Some(r))
                            } else {
                                (self.path(a), None)
                            }
                        } else {
                            (self.path(a), None)
                        }
                    }
                    _ => (self.directory.clone(), None),
                };
                let res = project::export_patch(&path, rev, to_share).map_err(|e| failure(Error::InvalidValue, e))?;
                show!(
                    "OK exportado r{}: {} ({} bytes, {} ficheiros)\n",
                    res.rev_id,
                    res.local_path,
                    res.bytes,
                    res.files_changed
                );
                if let Some(sp) = res.share_path {
                    show!("Partilha Mac: {sp}\n");
                }
            }
            "correr" => {
                if args.len() > 2 || !desktop::is_running() {
                    return Err(invalid("usa projeto correr [pasta] no ambiente de trabalho"));
                }
                let path = resolve(args.get(1));
                let entry = project::preview_entry(&path).map_err(|why| failure(Error::Refused, why))?;
                apps::preview_html(&entry);
                show!("A pré-visualizar {entry}\n");
            }
            "ver-mac" => {
                if args.len() != 2 || !desktop::is_running() {
                    return Err(invalid("usa projeto ver-mac <porta> no ambiente de trabalho"));
                }
                let port = args[1].parse::<u16>().ok().filter(|port| *port != 0).ok_or_else(|| invalid("porta inválida"))?;
                let url = alloc::format!("http://10.0.2.2:{port}/");
                apps::open_address(&url);
                show!("A abrir o servidor do Mac em {url}\n");
            }
            "abrir" => {
                if !desktop::is_running() {
                    return Err(invalid("esta maquina nao tem ecra; arranca com make desktop"));
                }
                let path = args.get(1).map(|p| self.path(p));
                apps::start(apps::PROJECTS, path.as_deref());
            }
            _ => return Err(invalid("subcomando desconhecido; usa projeto para ver ajuda")),
        }
        Ok(())
    }

    fn write(&self, append: bool, argument: &str) -> Result<(), Failure> {
        let (name, text) = first_word(argument);
        if name.is_empty() {
            return Err(invalid("falta o nome do ficheiro"));
        }
        self.put(&name, append, &alloc::format!("{text}\n"))
    }

    fn put(&self, name: &str, append: bool, text: &str) -> Result<(), Failure> {
        let path = self.path(name);
        files::with(|fs| {
            let mut data = match fs.read(&path) {
                Ok(data) if append => data,
                Err(error) if append && error != fs::Error::NotFound => return Err(error),
                _ => Vec::new(),
            };
            data.extend(text.bytes());
            fs.write(&path, &data)
        })?;
        Ok(())
    }

    fn startup(&self, argument: &str) -> Result<(), Failure> {
        if argument.is_empty() {
            match files::with(|fs| fs.read(STARTUP_SCRIPT)) {
                Ok(data) => {
                    let text = String::from_utf8_lossy(&data);
                    if text.trim().is_empty() {
                        show!("(vazio)\n");
                    } else {
                        show_text(&text);
                    }
                }
                Err(fs::Error::NotFound) => show!("(sem script de arranque em {STARTUP_SCRIPT})\n"),
                Err(error) => return Err(error.into()),
            }
            return Ok(());
        }
        let (action, rest) = first_word(argument);
        let rest = rest.trim();
        match action.as_str() {
            "add" if !rest.is_empty() => {
                files::with(|fs| {
                    let mut data = match fs.read(STARTUP_SCRIPT) {
                        Ok(data) => data,
                        Err(fs::Error::NotFound) => Vec::new(),
                        Err(error) => return Err(error),
                    };
                    if !data.is_empty() && !data.ends_with(b"\n") {
                        data.push(b'\n');
                    }
                    data.extend(rest.bytes());
                    data.push(b'\n');
                    fs.write(STARTUP_SCRIPT, &data)
                })?;
                show!("Adicionado a {STARTUP_SCRIPT}: {rest}\n");
            }
            "clear" if rest.is_empty() => match files::with(|fs| fs.remove(STARTUP_SCRIPT, false)) {
                Ok(()) => show!("Removido {STARTUP_SCRIPT}.\n"),
                Err(fs::Error::NotFound) => show!("{STARTUP_SCRIPT} nao existia.\n"),
                Err(error) => return Err(error.into()),
            },
            _ => return Err(invalid("usa startup, startup add <comando> ou startup clear")),
        }
        Ok(())
    }

    /// Corre cada linha como se tivesse sido escrita. Para na primeira que falhar.
    fn run_file(&mut self, argument: &str, depth: usize) -> Result<(), Failure> {
        if depth >= 4 {
            return Err(invalid("ficheiros de comandos a chamarem-se uns aos outros"));
        }
        let parts = words(argument);
        let Some(name) = parts.first() else {
            return Err(invalid("usa run <ficheiro> [argumentos]"));
        };
        let args = &parts[1..];
        let data = files::with(|fs| fs.read(&self.path(name)))?;
        let text = String::from_utf8_lossy(&data);
        let nodes = pipes::parse_script(&text)
            .map_err(|error| failure(Error::InvalidValue, alloc::format!("linha {}, {}", error.line, error.reason)))?;
        let previous = core::mem::replace(&mut self.positional, args.to_vec());
        let mut result = Ok(());
        for node in &nodes {
            match self.run_node(node, depth + 1) {
                Ok(Flow::Next) => {}
                Ok(Flow::Return(code)) => {
                    if code != 0 {
                        result = Err(failure(Error::ProgramFailed, alloc::format!("voltou com o codigo {code}")));
                    }
                    break;
                }
                Ok(Flow::Break | Flow::Continue) => {
                    result = Err(invalid("break ou continue fora de um ciclo"));
                    break;
                }
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
        }
        self.positional = previous;
        result
    }

    fn run_nodes(&mut self, nodes: &[pipes::Node], depth: usize) -> Result<Flow, Failure> {
        for node in nodes {
            let flow = self.run_node(node, depth)?;
            if flow != Flow::Next {
                return Ok(flow);
            }
        }
        Ok(Flow::Next)
    }

    fn run_node(&mut self, node: &pipes::Node, depth: usize) -> Result<Flow, Failure> {
        match node {
            pipes::Node::Command { line, text } => {
                self.execute_line(text, depth).map_err(|Failure { error, reason }| {
                    failure(error, alloc::format!("linha {line}, \"{}\": {reason}", text.trim()))
                })?;
                Ok(Flow::Next)
            }
            pipes::Node::If { condition, then_body, else_body, .. } => {
                let body = if self.execute_line(condition, depth).is_ok() { then_body } else { else_body };
                self.run_nodes(body, depth)
            }
            pipes::Node::For { line, variable, list, body } => {
                let expanded = self.expand_line(list, depth).map_err(|Failure { error, reason }| {
                    failure(error, alloc::format!("linha {line}, \"for {variable} in {list}\": {reason}"))
                })?;
                let mut iterations = 0usize;
                for item in fetch_words(&expanded) {
                    if scheduler::is_doomed() {
                        return Err(failure(Error::Interrupted, "alguem o parou a meio"));
                    }
                    iterations += 1;
                    if iterations > MAX_LOOP_ITERATIONS {
                        return Err(invalid("ciclo demasiado longo"));
                    }
                    self.variables.insert(variable.clone(), item);
                    match self.run_nodes(body, depth)? {
                        Flow::Next => {}
                        Flow::Continue => continue,
                        Flow::Break => break,
                        flow @ Flow::Return(_) => return Ok(flow),
                    }
                }
                Ok(Flow::Next)
            }
            pipes::Node::While { condition, body, .. } => {
                let mut iterations = 0usize;
                loop {
                    if scheduler::is_doomed() {
                        return Err(failure(Error::Interrupted, "alguem o parou a meio"));
                    }
                    if iterations >= MAX_LOOP_ITERATIONS {
                        return Err(invalid("ciclo demasiado longo"));
                    }
                    match self.execute_line(condition, depth) {
                        Ok(()) => {}
                        Err(Failure { error: Error::Interrupted, .. }) => {
                            return Err(failure(Error::Interrupted, "alguem o parou a meio"));
                        }
                        Err(_) => break,
                    }
                    iterations += 1;
                    match self.run_nodes(body, depth)? {
                        Flow::Next | Flow::Continue => {}
                        Flow::Break => break,
                        flow @ Flow::Return(_) => return Ok(flow),
                    }
                }
                Ok(Flow::Next)
            }
            pipes::Node::Function { name, body, .. } => {
                self.functions.insert(name.clone(), body.clone());
                Ok(Flow::Next)
            }
            pipes::Node::Break { .. } => Ok(Flow::Break),
            pipes::Node::Continue { .. } => Ok(Flow::Continue),
            pipes::Node::Return { line, value } => {
                let code = match value {
                    None => 0,
                    Some(expression) => {
                        let expanded = self.expand_line(expression, depth).map_err(|Failure { error, reason }| {
                            failure(error, alloc::format!("linha {line}, \"return {expression}\": {reason}"))
                        })?;
                        let trimmed = expanded.trim();
                        if trimmed.is_empty() {
                            0
                        } else {
                            trimmed.parse::<i64>().map_err(|_| {
                                failure(Error::InvalidValue, alloc::format!("linha {line}, return precisa de um numero"))
                            })?
                        }
                    }
                };
                Ok(Flow::Return(code))
            }
        }
    }

    fn call_function(&mut self, name: &str, body: &[pipes::Node], argument: &str, depth: usize) -> Result<(), Failure> {
        if depth >= MAX_FUNCTION_DEPTH {
            return Err(invalid("funcoes a chamarem-se umas as outras"));
        }
        let args = fetch_words(argument);
        let previous = core::mem::replace(&mut self.positional, args);
        let result = self.run_nodes(body, depth + 1);
        self.positional = previous;
        match result? {
            Flow::Next | Flow::Return(0) => Ok(()),
            Flow::Return(code) => Err(failure(Error::ProgramFailed, alloc::format!("funcao {name} voltou com o codigo {code}"))),
            Flow::Break | Flow::Continue => Err(invalid("break ou continue fora de um ciclo")),
        }
    }
}

fn show_tree(path: &str) -> Result<(), Failure> {
    let node = files::with(|fs| fs.stat(path))?;
    if node.kind == Kind::File {
        show!("{path}\n");
        return Ok(());
    }
    show!("{path}\n");
    tree_children(path, "", 0)
}

fn tree_children(path: &str, prefix: &str, depth: usize) -> Result<(), Failure> {
    if depth >= 30 {
        return Ok(());
    }
    let mut entries = files::with(|fs| fs.list(path))?;
    entries.retain(|entry| entry.name != HISTORY_NAME && entry.name != ALIASES_NAME && entry.name != ENV_NAME);
    for (index, entry) in entries.iter().enumerate() {
        let last = index + 1 == entries.len();
        let branch = if last { "└── " } else { "├── " };
        let suffix = if entry.node.kind == Kind::Directory { "/" } else { "" };
        show!("{prefix}{branch}{}{suffix}\n", entry.name);
        if entry.node.kind == Kind::Directory {
            let next = alloc::format!("{prefix}{}", if last { "    " } else { "│   " });
            let child = fs::clean(&alloc::format!("{path}/{}", entry.name));
            tree_children(&child, &next, depth + 1)?;
        }
    }
    Ok(())
}

fn disk_usage(path: &str, depth: usize) -> Result<u64, Failure> {
    let node = files::with(|fs| fs.stat(path))?;
    if node.kind == Kind::File {
        return Ok(node.size);
    }
    if depth >= 30 {
        return Ok(0);
    }
    let mut total = 0u64;
    for entry in files::with(|fs| fs.list(path))? {
        let child = fs::clean(&alloc::format!("{path}/{}", entry.name));
        total = total.saturating_add(match entry.node.kind {
            Kind::Directory => disk_usage(&child, depth + 1)?,
            Kind::File => entry.node.size,
        });
    }
    Ok(total)
}

/// Expande um conjunto de caracteres como `a-z`, `A-Z` ou `0-9`, com escapes simples.
fn expand_set(pattern: &str) -> Vec<char> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut set = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '\\' && index + 1 < chars.len() {
            index += 1;
            set.push(match chars[index] {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                other => other,
            });
            index += 1;
            continue;
        }
        if index + 2 < chars.len() && chars[index + 1] == '-' {
            let (start, end) = (chars[index] as u32, chars[index + 2] as u32);
            if start <= end && end - start < 256 {
                for code in start..=end {
                    if let Some(letter) = char::from_u32(code) {
                        set.push(letter);
                    }
                }
                index += 3;
                continue;
            }
        }
        set.push(chars[index]);
        index += 1;
    }
    set
}

/// Mover ou copiar para uma pasta que existe é pôr lá dentro com o mesmo nome.
fn inside<D: fs::Disk>(fs: &mut fs::Fs<D>, to: String, from: &str) -> String {
    match (fs.stat(&to), fs::split(from).last()) {
        (Ok(node), Some(name)) if node.kind == Kind::Directory => alloc::format!("{to}/{name}"),
        _ => to,
    }
}

/// Procura em todos os ficheiros de texto de uma pasta e das que estão lá dentro.
fn search(path: &str, wanted: &str, depth: usize) -> Result<(), Failure> {
    for entry in files::with(|fs| fs.list(path))? {
        let inside = fs::clean(&alloc::format!("{path}/{}", entry.name));
        if entry.node.kind == Kind::Directory {
            // Pastas assim tão fundas não foram feitas por gente.
            if depth < 30 {
                search(&inside, wanted, depth + 1)?;
            }
            continue;
        }
        if let Ok(text) = String::from_utf8(files::with(|fs| fs.read(&inside))?) {
            pipes::find(&text, wanted).for_each(|(number, line)| show_text(&alloc::format!("{inside}:{number}: {line}")));
        }
    }
    Ok(())
}

/// Mostra texto de fora sem deixar que ele mexa no terminal.
fn show_text(text: &str) {
    let mut last = '\n';
    for line in text.split_inclusive('\n') {
        let clean: String = line.chars().map(|letter| if letter.is_control() && !"\n\t".contains(letter) { '.' } else { letter }).collect();
        show!("{clean}");
        last = clean.chars().last().unwrap_or(last);
    }
    if last != '\n' {
        show!("\n");
    }
}

fn list(path: &str) -> Result<(), Failure> {
    let is_root = fs::clean(path) == "/";
    let mut entries = files::with(|fs| fs.list(path))?;
    if is_root {
        entries.retain(|entry| entry.name != ".lixeira" && entry.name != HISTORY_NAME && entry.name != ALIASES_NAME && entry.name != ENV_NAME);
    }
    if entries.is_empty() {
        show!("(vazia)\n");
    }
    for entry in entries {
        let date = Date(entry.node.modified);
        match entry.node.kind {
            Kind::Directory => show!("{date}      pasta  {}/\n", entry.name),
            Kind::File => show!("{date} {:>10}  {}\n", entry.node.size, entry.name),
        }
    }
    Ok(())
}

fn show_versions() -> Result<(), Failure> {
    let versions: Vec<_> = files::with(|fs| Ok(fs.versions().cloned().collect()))?;
    for version in versions {
        show!("{:>6}  {}  {}\n", version.generation, Date(version.time), version.label);
    }
    show!("restore <numero> volta a uma delas.\n");
    Ok(())
}

fn calculate(sum: &str) -> Result<(), Failure> {
    let mut calculator = Calculator::default();
    if !sum.is_empty() {
        show!("{}\n", calculator.evaluate(sum).map_err(invalid)?);
        return Ok(());
    }
    show!("{}Uma linha vazia sai.\n", calc::HELP);
    let mut history = History::default();
    let mut keyboard = Keyboard::default();
    loop {
        let line = keyboard.read_line("calc> ", &history, None).unwrap_or_default();
        if line.trim().is_empty() {
            return Ok(());
        }
        history.add(&line);
        match calculator.evaluate(&line) {
            Ok(result) => show!("{result}\n"),
            Err(reason) => show!("{reason}\n"),
        }
    }
}

fn show_network() -> Result<(), Failure> {
    let status = network::status().ok_or_else(|| failure(Error::Network, "esta maquina nao tem placa de rede"))?;
    let mac: Vec<_> = status.mac.iter().map(|byte| alloc::format!("{byte:02x}")).collect();
    show!("placa    {}\n", mac.join(":"));
    match status.address {
        None => show!("endereco ainda nao ha; estou a pedir um\n"),
        Some(address) => {
            show!("endereco {}\n", network::show_ip(address.ip));
            show!("saida    {}\n", address.gateway.map_or("nenhuma".into(), network::show_ip));
        }
    }
    if let Some((ip, port)) = status.dns {
        show!("nomes    {}:{port}\n", network::show_ip(ip));
    }
    show!("chegaram {} bytes, sairam {}; {} ligacoes abertas\n", status.received, status.sent, status.connections);
    Ok(())
}

fn ping(name: &str) -> Result<(), Failure> {
    let explain = |error| failure(Error::Network, network::explain(error));
    if name.is_empty() {
        return Err(invalid("diz a quem, por exemplo ping 10.0.2.2"));
    }
    let ip = network::resolve(name).map_err(explain)?;
    let mut lost = None;
    for turn in 0..4 {
        if turn > 0 {
            scheduler::sleep_ms(500);
        }
        match network::ping(ip) {
            Ok(time) => show!("{} respondeu em {time} ms\n", network::show_ip(ip)),
            Err(error) => {
                show!("{} nao respondeu\n", network::show_ip(ip));
                lost = Some(error);
            }
        }
    }
    lost.map_or(Ok(()), |error| Err(explain(error)))
}

fn run_startup(shell: &mut Shell) {
    if STARTUP_RAN.swap(true, Ordering::SeqCst) {
        return;
    }
    let Ok(data) = files::with(|fs| fs.read(STARTUP_SCRIPT)) else {
        return;
    };
    let text = String::from_utf8_lossy(&data);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match line {
            "log" => log::show(log::CAPACITY),
            text if text.contains(UNREADABLE) => {
                record("(linha ilegivel)", || Err(failure(Error::InvalidText, "a linha nao e UTF-8")));
            }
            command => record(command, || run_in_task(shell, command)),
        }
    }
}

fn sysinfo_text() -> String {
    let elapsed = clock::milliseconds();
    let mem = memory::usage();
    let free_kib = mem.capacity.saturating_sub(mem.used) / 1024;
    let total_kib = mem.capacity / 1024;
    let disk = match files::with(|fs| Ok(fs.usage())) {
        Ok((used, total)) => alloc::format!("{} KiB usados / {} KiB", used / 1024, total / 1024),
        Err(error) => String::from(files::explain(error)),
    };
    let net = match network::status() {
        None => String::from("sem placa"),
        Some(status) => match status.address {
            Some(address) => alloc::format!("{} ({} ligacoes) cache-dns {}", network::show_ip(address.ip), status.connections, network::dns_cache_len()),
            None => alloc::format!("a pedir endereco ({} ligacoes)", status.connections),
        },
    };
    alloc::format!(
        "Tema: {}\nTempo ligado: {}.{:03} s\nMemoria: {free_kib} KiB livres / {total_kib} KiB\nDisco: {disk}\nRede: {net}\nTarefas: {}\n",
        desktop::theme_name(),
        elapsed / 1_000,
        elapsed % 1_000,
        scheduler::list().count(),
    )
}

fn show_sysinfo() {
    show!("{}", sysinfo_text());
}

fn show_memory() {
    let usage = memory::usage();
    show!(
        "memoria: {} KiB usados de {} KiB, em {} pedacos; maximo ate agora: {} KiB\n",
        usage.used / 1024,
        usage.capacity / 1024,
        usage.blocks,
        usage.peak / 1024,
    );
}

fn show_free() {
    let usage = memory::usage();
    let free = usage.capacity.saturating_sub(usage.used);
    show!(
        "free: RAM total {} KiB ({} MiB), usado {} KiB ({} MiB), livre {} KiB ({} MiB)\n",
        usage.capacity / 1024,
        usage.capacity / (1024 * 1024),
        usage.used / 1024,
        usage.used / (1024 * 1024),
        free / 1024,
        free / (1024 * 1024),
    );
}

fn show_tasks() {
    terminal::write_str(" id  nome                  estado      CPU\n");
    for task in scheduler::list() {
        show!(
            "{:>3}  {:<20}  {:<9} {:>4}.{:03} s\n",
            task.id,
            task.name.as_str(),
            task.state,
            task.milliseconds / 1_000,
            task.milliseconds % 1_000,
        );
    }
    show!("trocas: {}\n", scheduler::switches());
}

/// Nenhuma das duas tarefas cede a vez. Se as letras saem misturadas, é o
/// relógio que as está a obrigar a trocar.
fn demo() -> Result<(), Failure> {
    let a = scheduler::spawn("tarefa A", letters, usize::from(b'A')).ok_or_else(no_room)?;
    let b = scheduler::spawn("tarefa B", letters, usize::from(b'B')).ok_or_else(no_room);
    scheduler::join(a);
    scheduler::join(b?);
    terminal::write_str("\n");
    Ok(())
}

extern "C" fn letters(letter: usize) {
    let letter = [letter as u8];
    for _ in 0..16 {
        let start = clock::milliseconds();
        while clock::milliseconds() - start < 8 {
            spin_loop();
        }
        terminal::write_str(core::str::from_utf8(&letter).unwrap_or("?"));
    }
}

extern "C" fn stuck(_: usize) {
    loop {
        spin_loop();
    }
}

/// As linhas em que o último programa mais trabalhou.
fn show_profile() -> Result<(), Failure> {
    const SHOWN: usize = 10;
    let nothing = || invalid("ainda nao correu nenhum programa teu, ou mudou entretanto");
    let profile = profile::last().ok_or_else(nothing)?;
    let path = profile.name();
    let (text, node) = files::with(|fs| Ok((fs.read(path)?, fs.stat(path)?)))?;
    let text = String::from_utf8_lossy(&text);
    let mut heat = profile.heat(path, Some(node)).ok_or_else(nothing)?;
    let seconds = |time: u64| alloc::format!("{},{}", time / 1000, time / 100 % 10);
    show!("{path}: {} s a trabalhar em {} s\n", seconds(heat.busy), seconds(heat.elapsed));
    heat.lines.sort_by_key(|(line, time)| (core::cmp::Reverse(*time), *line));
    for (line, time) in heat.lines.iter().copied().take(SHOWN) {
        show!("{:>4}%  linha {:<4} {}\n", heat.percent(time), line + 1, text.lines().nth(line).unwrap_or_default().trim());
    }
    Ok(())
}
