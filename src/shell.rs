//! Os comandos do terminal. Cada um acaba em bem ou com um erro com nome, e
//! fica no registo.

use alloc::borrow::Cow;
use alloc::collections::BTreeSet;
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
  rm <nome>              apaga; rm -r apaga uma pasta com tudo
  lixeira [listar|apagar <nome>|restaurar <id>|esvaziar]  lixeira com recuperacao
  mv <de> <para>         muda o nome ou o sitio
  cp <de> <para>         copia
  zip <novo.zip> <nomes>     mete ficheiros e pastas num .zip
  unzip <ficheiro> [pasta]   desfaz um .zip numa pasta nova; unzip -l so mostra o que tem
  cd [pasta], pwd        muda de pasta, mostra a atual
  find <texto> [ficheiro ou pasta]   as linhas onde aparece
  sort, unique, count, first [n], last [n]   por ordem, sem repetir, contar, pontas
  a | b                  da ao segundo o que o primeiro mostra: ls | find vibe
  a > ficheiro           guarda o que o comando mostra; >> acrescenta
  run <ficheiro>         corre os comandos de um ficheiro, um por linha
Rede
  net                    endereco e o que ja passou pela rede
  dns <endereco ou auto> quem traduz nomes em enderecos
  ping <nome>            ve se outro computador responde
  fetch <endereco> [ficheiro]   mostra ou guarda uma pagina da internet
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
  mem, uptime, date      memoria, tempo ligado, data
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
  open <o que for>       abre uma app, um ficheiro ou uma pasta numa janela
  pin <ficheiro.vibe>    poe um programa teu na barra de baixo; unpin tira-o
  profile                onde gastou o tempo o ultimo programa que escreveste
  screenshot [ficheiro]  tira uma fotografia ao ecra; a tecla F12 tambem
  record [ficheiro.gif]  grava o ecra, e outra vez para parar; Shift+F12 tambem
  wallpaper <imagem>     muda o fundo; ou noite, mar, poente, floresta, grafite, aurora
  theme [escuro|claro|contraste]  mostra ou muda o tema das barras e janelas
  keyboard <pt ou us>    lingua do teclado das janelas
  log                    ultimos acontecimentos
  sleep <ms>, echo <texto>, ticks
  demo, loop             tarefas a revezar-se; uma tarefa presa
Setas: linhas anteriores. Ctrl+C: interrompe o comando.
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

/// Lê e executa comandos para sempre. Começa por correr `program`, se o houver, na
/// pasta onde ele está.
pub fn run(program: Option<String>) -> ! {
    let mut shell = Shell { directory: String::from("/") };
    if program.is_none() {
        run_startup(&mut shell);
    } else if let Some((directory, name)) = program.as_deref().and_then(|path| path.rsplit_once('/')) {
        shell.directory = fs::clean(directory);
        let player = if name.to_lowercase().ends_with(".wav") { "play" } else { rights::language(name).unwrap_or("vibe") };
        let command = alloc::format!("{player} \"{name}\"");
        show!("{name}\n");
        record(&command, || run_in_task(&mut shell, &command));
    }
    let mut history = History::default();
    let mut keyboard = Keyboard::default();
    loop {
        let prompt = match shell.directory.as_str() {
            "/" => String::from("vibeOS> "),
            directory => alloc::format!("vibeOS {directory}> "),
        };
        let Some(line) = keyboard.read_line(&prompt, &history) else { continue };
        history.add(&line);
        match line.trim() {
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

/// Corre um programa .vibe ou .s sem haver terminal à vista. Devolve o que ele mostrou, e se
/// correu bem. Se tentar ler do teclado, não há nada.
pub fn run_quietly(path: &str) -> (String, bool) {
    let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
    let mut shell = Shell { directory: fs::clean(directory) };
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
        let pipeline = pipes::split(line).ok_or_else(|| invalid("falta um comando a volta de |, ou um nome a seguir a >"))?;
        let mut text = None;
        for (index, command) in pipeline.commands.iter().enumerate() {
            let captures = index + 1 < pipeline.commands.len() || pipeline.file.is_some();
            // Um ficheiro de comandos no meio pode mexer nisto, por isso é sempre à volta
            // de um comando de cada vez.
            terminal::join_up(text.take(), captures);
            let result = self.execute(command, depth);
            let shown = if captures { terminal::take_capture() } else { None };
            terminal::join_up(None, false);
            if result.is_err() {
                // O que ele disse pode explicar o que correu mal.
                show!("{}", shown.unwrap_or_default());
                return result;
            }
            if captures {
                text = Some(shown.ok_or_else(|| failure(Error::NoRoom, "e texto a mais para passar de um comando para outro"))?);
            }
        }
        let Some((name, append)) = pipeline.file else { return Ok(()) };
        self.put(&first_word(name).0, append, &text.unwrap_or_default())
    }

    /// `depth` conta os ficheiros de comandos que se chamam uns aos outros.
    fn execute(&mut self, command: &str, depth: usize) -> Result<(), Failure> {
        #[cfg(crash_test)]
        if let Some(kind) = command.strip_prefix("crash ") {
            crate::crash_test::provoke(kind);
            return Ok(());
        }
        let (name, argument) = command.split_once(' ').unwrap_or((command, ""));
        let argument = argument.trim();
        match name {
            "find" | "sort" | "count" | "first" | "last" | "unique" => return self.use_text(name, &words(argument)),
            "ls" | "cat" | "edit" | "mkdir" | "rm" | "mv" | "cp" | "cd" | "zip" | "unzip" => return self.use_files(name, &words(argument)),
            "write" | "append" => return self.write(name == "append", argument),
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
            "net" if argument.is_empty() => show_network()?,
            "dns" => {
                if !network::set_dns(argument) {
                    return Err(invalid("usa dns 1.1.1.1, ou dns auto para o que a rede disser"));
                }
                settings::set("dns", argument)?;
            }
            "ping" => ping(argument)?,
            "fetch" => self.fetch(argument)?,
            "echo" => show!("{argument}\n"),
            "calc" => calculate(argument)?,
            "sleep" => match argument.parse() {
                Ok(milliseconds) if milliseconds <= 10_000 => {
                    scheduler::sleep_ms(milliseconds);
                    show!("Acordei\n");
                }
                _ => return Err(invalid("usa sleep <ms> com 0 a 10000")),
            },
            "kill" => match argument.parse() {
                Ok(id) if scheduler::kill(id) => {
                    // Se estiver a correr noutro CPU, demora um instante.
                    let end = scheduler::deadline(500);
                    while scheduler::is_alive(id) && clock::counter() < end {
                        scheduler::sleep_ms(1);
                    }
                }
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
            "uptime" => {
                let elapsed = clock::milliseconds();
                show!("uptime: {}.{:03} s\n", elapsed / 1_000, elapsed % 1_000);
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
        let (url, name) = first_word(argument);
        let (url, response) = network::fetch(&url).map_err(|reason| failure(Error::Network, reason))?;
        if response.status != 200 {
            return Err(failure(Error::Network, alloc::format!("{} respondeu {}", url.show(), response.status)));
        }
        if name.is_empty() {
            show_text(&response.text());
        } else {
            let path = self.path(&first_word(name).0);
            files::with(|fs| fs.write(&path, &response.body))?;
            show!("{} bytes guardados em {path}\n", response.body.len());
        }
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

    /// Há um programa com este nome, no disco ou vindo com o sistema?
    fn is_program(&self, name: &str) -> bool {
        let is_file = || files::with(|fs| fs.stat(&self.path(name))).is_ok_and(|node| node.kind == Kind::File);
        built_in::find(name).is_some() || (name.contains('/') || rights::language(name).is_some()) && is_file()
    }

    /// Corre um programa e espera que acabe.
    fn run_program(&self, name: &str, arguments: &str) -> Result<(), Failure> {
        if let Some(language) = rights::language(name) {
            return self.run_program(language, &alloc::format!("\"{name}\" {arguments}"));
        }
        let (id, outcome) = {
            let read;
            let image = match built_in::find(name) {
                Some(image) => image,
                None => {
                    read = files::with(|fs| fs.read(&self.path(name)))?;
                    &read
                }
            };
            // O Ctrl+C passa a ser para o programa; este comando fica para contar
            // como ele acabou.
            let named = arguments.split_whitespace().map(|word| self.path(word)).collect();
            let rights = match built_in::find(name) {
                Some(_) => Rights::built_in(name, arguments, false, named),
                None => Rights::stranger(&self.path(name), named),
            };
            let _guard = IrqGuard::new();
            let (id, outcome) = program::start(name, image, arguments, &self.directory, rights).map_err(|refusal| match refusal {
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
    fn run_file(&mut self, name: &str, depth: usize) -> Result<(), Failure> {
        if depth >= 4 {
            return Err(invalid("ficheiros de comandos a chamarem-se uns aos outros"));
        }
        let data = files::with(|fs| fs.read(&self.path(&first_word(name).0)))?;
        let text = String::from_utf8_lossy(&data);
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            self.execute_line(line, depth + 1).map_err(|Failure { error, reason }| {
                failure(error, alloc::format!("linha {}, \"{line}\": {reason}", number + 1))
            })?;
        }
        Ok(())
    }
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
    let entries: Vec<_> = files::with(|fs| fs.list(path))?
        .into_iter()
        .filter(|entry| !(is_root && entry.name == ".lixeira"))
        .collect();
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
        let line = keyboard.read_line("calc> ", &history).unwrap_or_default();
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
            Some(address) => alloc::format!("{} ({} ligacoes)", network::show_ip(address.ip), status.connections),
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
