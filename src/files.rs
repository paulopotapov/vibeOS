//! Os ficheiros do kernel: o sistema de ficheiros em cima do disco que houver,
//! usado por uma tarefa de cada vez.

use crate::disk::Disk;
use crate::fs::{self, Error, Fs, BLOCK};
use crate::sync::Mutex;
use crate::{clock, show};

enum Files {
    /// O disco tem algo que não é nosso ou está estragado; não se toca nele.
    Closed(Option<Disk>, Error),
    Open(Fs<Disk>),
}

static FILES: Mutex<Files> = Mutex::new(Files::Closed(None, Error::Disk));

/// Abre o disco. Um disco vazio é preparado; um com outra coisa fica como está.
pub fn init() {
    let mut disk = Disk::open();
    let permanent = disk.is_permanent();
    let files = if is_blank(&mut disk) {
        format(disk)
    } else {
        match Fs::mount(disk, clock::date) {
            Ok(fs) => Files::Open(fs),
            Err((disk, error)) => Files::Closed(Some(disk), error),
        }
    };
    let mut current = FILES.lock();
    *current = files;
    match &mut *current {
        Files::Open(fs) => {
            // Uma versão por arranque: há sempre para onde voltar. Se não couber,
            // paciência, os ficheiros continuam bem.
            let _ = fs.ensure_version("arranque");
            show!("DISCO OK{}\n", if permanent { "" } else { " (so em memoria: perde-se ao desligar)" });
        }
        Files::Closed(_, error) => show!("DISCO FECHADO: {}. O comando format apaga-o e comeca de novo.\n", explain(*error)),
    }
}

fn is_blank(disk: &mut Disk) -> bool {
    let mut data = [0; BLOCK];
    (0..2).all(|block| fs::Disk::read(disk, block, &mut data) && data.iter().all(|byte| *byte == 0))
}

fn format(disk: Disk) -> Files {
    match Fs::format(disk, clock::date) {
        Ok(mut fs) => {
            // Um disco novo já traz por onde começar. Se não couber, fica sem isso.
            let _ = add_examples(&mut fs);
            Files::Open(fs)
        }
        Err(error) => Files::Closed(None, error),
    }
}

macro_rules! example {
    ($name:literal) => {
        ($name, include_bytes!(concat!("../programs/exemplos/", $name)) as &[u8])
    };
}

const EXAMPLES: [(&str, &[u8]); 51] = [
    example!("guia.pdf"),
    example!("linguagem.md"),
    example!("ola.vibe"),
    example!("adivinha.vibe"),
    example!("bolas.vibe"),
    example!("tijolos.vibe"),
    example!("fractal.vibe"),
    example!("musica.vibe"),
    example!("palavras.vibe"),
    example!("piano.vibe"),
    example!("servidor.vibe"),
    example!("invasores.vibe"),
    example!("labirinto.vibe"),
    example!("despesas.vibe"),
    example!("minas.vibe"),
    example!("loja.html"),
    example!("cafe.html"),
    example!("estrelas.html"),
    example!("cores.html"),
    example!("sombras.html"),
    example!("vidro.html"),
    example!("festa.html"),
    example!("memoria.html"),
    example!("acampamento.html"),
    example!("serra.webp"),
    example!("luz.webp"),
    example!("fogueira.gif"),
    example!("piano.html"),
    example!("caixinha.mp3"),
    example!("jornal.html"),
    example!("fraunces.woff2"),
    example!("caveat.woff2"),
    example!("letras-licenca.txt"),
    example!("assembly.md"),
    example!("ola.s"),
    example!("bola.s"),
    example!("raquete.s"),
    example!("fogo.s"),
    example!("ajuda.s"),
    example!("nave.png"),
    example!("invasor1.png"),
    example!("invasor2.png"),
    example!("explosao.png"),
    example!("relatorio.py"),
    example!("servidor.py"),
    example!("janela.py"),
    example!("dados.txt"),
    example!("tarefas.py"),
    example!("agente.py"),
    example!("painel.py"),
    example!("webapp.py"),
];

/// Põe os exemplos em /exemplos. Os que já lá estiverem ficam como novos.
pub fn add_examples(fs: &mut Fs<Disk>) -> Result<(), Error> {
    if fs.stat("/exemplos").is_err() {
        fs.make_directory("/exemplos")?;
    }
    EXAMPLES.iter().try_for_each(|(name, data)| fs.write(&alloc::format!("/exemplos/{name}"), data))
}

/// Usa os ficheiros. Mais nenhuma tarefa lhes mexe até `action` acabar.
pub fn with<T>(action: impl FnOnce(&mut Fs<Disk>) -> Result<T, Error>) -> Result<T, Error> {
    match &mut *FILES.lock() {
        Files::Open(fs) => action(fs),
        Files::Closed(_, error) => Err(*error),
    }
}

/// Um número que muda sempre que algo muda no disco.
pub fn generation() -> u32 {
    match &*FILES.lock() {
        Files::Open(fs) => fs.generation(),
        Files::Closed(..) => 0,
    }
}

/// Apaga o disco todo. Só funciona num que o kernel não conseguiu abrir.
pub fn reset() -> Result<(), Error> {
    let mut files = FILES.lock();
    match &mut *files {
        Files::Open(_) => Err(Error::AlreadyExists),
        Files::Closed(disk, error) => {
            let disk = disk.take().ok_or(*error)?;
            *files = format(disk);
            match &*files {
                Files::Open(_) => Ok(()),
                Files::Closed(_, error) => Err(*error),
            }
        }
    }
}

pub fn explain(error: Error) -> &'static str {
    match error {
        Error::NotFound => "nao existe",
        Error::AlreadyExists => "ja existe",
        Error::NotDirectory => "nao e uma pasta",
        Error::IsDirectory => "e uma pasta",
        Error::NotEmpty => "a pasta tem coisas la dentro",
        Error::BadName => "esse nome nao serve",
        Error::InsideItself => "uma pasta nao cabe dentro de si propria",
        Error::Full => "o disco esta cheio",
        Error::TooBig => "nao cabe na memoria",
        Error::TooDeep => "pastas dentro de pastas a mais",
        Error::Damaged => "o que esta no disco esta estragado",
        Error::Unformatted => "o disco tem dados que nao sao do vibeOS",
        Error::Disk => "o disco nao respondeu",
    }
}
