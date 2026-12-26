//! Grava o ecrã num GIF. A tarefa do ecrã só copia o bocado que mudou, quando lho pedem; escolher
//! cores e comprimir é outra tarefa que faz, ao ritmo que conseguir.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::abi::WAVE_SINE;
use crate::arch::IrqGuard;
use crate::canvas::{Canvas, Rect};
use crate::movie::{self, Movie};
use crate::sync::Mutex;
use crate::{clock, desktop, files, fs, memory, scheduler, sound};

/// O tempo entre duas imagens, no mínimo.
const PACE: u64 = 66;
/// Um filme maior do que isto para sozinho.
const LONGEST: u64 = 10 * 60 * 1000;
const BIGGEST: usize = 24 << 20;

/// O que mudou, a caminho do filme.
struct Shot {
    area: Rect,
    dots: Vec<u32>,
    time: u64,
}

/// O filme que se está a gravar.
struct Film {
    /// Para se distinguir de outro que comece logo a seguir.
    number: u32,
    /// O bocado do ecrã.
    area: Rect,
    path: String,
    start: u64,
    /// O que mudou e ainda não se copiou.
    changed: Rect,
    /// Já se quer a próxima.
    wanted: bool,
    shot: Option<Shot>,
    /// Quando se pediu para parar.
    end: Option<u64>,
}

static FILM: Mutex<Option<Film>> = Mutex::new(None);
/// Há uma imagem para o filme, ou é para parar.
static NEWS: AtomicBool = AtomicBool::new(false);
/// O último que acabou, e como.
static DONE: Mutex<(u32, Option<Result<String, String>>)> = Mutex::new((0, None));

/// Há quanto tempo se está a gravar, em milésimos.
pub fn since() -> Option<u64> {
    FILM.lock().as_ref().filter(|film| film.end.is_none()).map(|film| clock::milliseconds() - film.start)
}

/// Começa a gravar este bocado do ecrã.
pub fn start(area: Rect, path: Option<&str>) -> Result<(), &'static str> {
    let mut film = FILM.lock();
    if film.is_some() {
        return Err("já se está a gravar");
    }
    if area.is_empty() {
        return Err("esta máquina não tem ecrã");
    }
    if !memory::has_room(movie::cost(area.w as usize, area.h as usize) + (4 << 20)) {
        return Err("não há memória para gravar; fecha alguma coisa");
    }
    let path = path.map_or_else(|| desktop::capture_path("gif"), String::from);
    let number = DONE.lock().0 + 1;
    *film = Some(Film { number, area, path, start: clock::milliseconds(), changed: area, wanted: true, shot: None, end: None });
    drop(film);
    if scheduler::spawn("filme", develop, 0).is_none() {
        *FILM.lock() = None;
        return Err("há tarefas a mais");
    }
    sound::chirp(WAVE_SINE, &[(660, 0, 80), (880, 90, 120)]);
    desktop::refresh();
    Ok(())
}

/// Para de gravar. O ficheiro escreve-se a seguir: devolve o número do filme, para `finished`.
pub fn stop() -> Option<u32> {
    let mut film = FILM.lock();
    let last = film.as_mut().filter(|film| film.end.is_none())?;
    // Ainda se quer o que mudou desde a última imagem.
    (last.end, last.wanted) = (Some(clock::milliseconds()), last.shot.is_none());
    let number = last.number;
    drop(film);
    tell();
    desktop::refresh();
    Some(number)
}

/// Espera que este filme fique guardado, e diz onde, ou porque não ficou.
pub fn finished(number: u32) -> Result<String, String> {
    loop {
        {
            let done = DONE.lock();
            if done.0 >= number {
                return done.1.clone().unwrap_or(Err(String::new()));
            }
        }
        scheduler::sleep_ms(20);
    }
}

/// A tarefa do ecrã acabou de pintar isto. Se já se quiser outra imagem, copia-se o que mudou.
pub fn watch(front: &Canvas, painted: Rect) {
    let mut film = FILM.lock();
    let Some(film) = film.as_mut() else { return };
    film.changed = film.changed.join(&painted.meet(&film.area));
    if !film.wanted || film.changed.is_empty() {
        return;
    }
    let area = core::mem::take(&mut film.changed);
    let mut dots = Vec::with_capacity((area.w * area.h) as usize);
    for y in area.y..area.bottom() {
        let start = (y * front.bounds().w + area.x) as usize;
        dots.extend(front.pixels()[start..start + area.w as usize].iter().map(|dot| dot & 0xff_ffff));
    }
    film.wanted = false;
    film.shot = Some(Shot { area, dots, time: clock::milliseconds() - film.start });
    tell();
}

/// Dorme até ao fim deste tempo, ou até haver alguma coisa a fazer.
fn doze(time: u64) {
    let _guard = IrqGuard::new();
    if !NEWS.swap(false, Ordering::Relaxed) {
        scheduler::wait_on(&raw const NEWS as usize, Some(scheduler::deadline(time)));
    }
}

/// Acorda a tarefa que faz o filme.
fn tell() {
    let _guard = IrqGuard::new();
    NEWS.store(true, Ordering::Relaxed);
    scheduler::wake(&raw const NEWS as usize);
}

/// A tarefa que faz o filme, do princípio ao fim.
extern "C" fn develop(_: usize) {
    let Some((area, start)) = FILM.lock().as_ref().map(|film| (film.area, film.start)) else { return };
    let mut movie = Movie::new(area.w as usize, area.h as usize);
    let mut next = 0;
    // Porque parou sozinho, se parou.
    let mut why = "";
    loop {
        let now = clock::milliseconds();
        let (shot, is_over) = {
            let mut film = FILM.lock();
            let Some(film) = film.as_mut() else { return };
            if now >= next && film.shot.is_none() && !film.wanted && film.end.is_none() {
                film.wanted = true;
                // Pode ter mudado alguma coisa enquanto não se queria.
                if !film.changed.is_empty() {
                    desktop::nudge();
                }
            }
            let is_over = film.end.is_some_and(|end| !film.wanted || now > end + 500);
            (film.shot.take(), is_over)
        };
        if let Some(Shot { area: part, dots, time }) = shot {
            next = now + PACE;
            movie.add(((part.x - area.x) as usize, (part.y - area.y) as usize, part.w as usize), &dots, time);
        } else if is_over {
            break;
        } else {
            doze(if now < next { next - now } else { 200 });
        }
        let reason = if movie.len() > BIGGEST {
            "o filme já é muito grande"
        } else if !memory::has_room(movie.len() / 2 + (4 << 20)) {
            "já quase não há memória"
        } else if now - start > LONGEST {
            "já passaram dez minutos"
        } else {
            continue;
        };
        if stop().is_some() {
            why = reason;
        }
    }
    let data = movie.finish(clock::milliseconds() - start);
    let Some(film) = FILM.lock().take() else { return };
    let result = save(&film.path, &data).map(|()| film.path).map_err(|error| String::from(files::explain(error)));
    drop(data);
    match &result {
        Ok(path) if why.is_empty() => desktop::notify(format_args!("Ficou em {path}")),
        Ok(path) => desktop::notify(format_args!("Parei de gravar: {why}. Ficou em {path}")),
        Err(reason) => desktop::notify(format_args!("Nao guardei o filme: {reason}")),
    }
    *DONE.lock() = (film.number, Some(result));
}

/// Guarda uma coisa que se tirou do ecrã, e faz a pasta delas se ainda não houver.
pub fn save(path: &str, data: &[u8]) -> Result<(), fs::Error> {
    files::with(|fs| {
        if path.starts_with("/capturas/") && fs.stat("/capturas").is_err() {
            fs.make_directory("/capturas")?;
        }
        fs.write(path, data)
    })
}
