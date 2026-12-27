//! Os pedidos que um programa pode fazer ao kernel. Tudo o que vem dele pode ser
//! mentira: cada endereço é confirmado antes de se lhe tocar.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::mem::ManuallyDrop;

use crate::abi::*;
use crate::arch::IrqGuard;
use crate::canvas::{Canvas, Paint, Rect, Style};
use crate::desktop::{self, Event, Window};
use crate::fs;
use crate::http::Stream;
use crate::keys::Key;
use crate::net;
use crate::network::{Line, Server};
use crate::permissions;
use crate::profile::Watch;
use crate::program::{self, Frame, Program, Refusal};
use crate::rights::Wish;
use crate::terminal::{self, Keyboard};
use crate::{apps, clipboard, clock, files, memory, orders, random, scheduler, sound};

/// O maior texto, nome ou bocado de ficheiro que se aceita de uma vez.
const MAX_COPY: usize = 1 << 20;
const MAX_TEXT: usize = 64 << 10;
const MAX_FILE: usize = 16 << 20;
/// Um programa `.vibe` pode ser feito de 200 ficheiros.
const MAX_READINGS: usize = 200;

type Answer = Result<i64, i64>;

/// Um erro dos ficheiros, no número que os programas conhecem.
fn code(error: fs::Error) -> i64 {
    match error {
        fs::Error::NotFound => NOT_FOUND,
        fs::Error::Full | fs::Error::TooBig => NO_ROOM,
        _ => REFUSED,
    }
}

fn sound_code(error: sound::Error) -> i64 {
    match error {
        sound::Error::NoCard => NOT_FOUND,
        sound::Error::NoRoom => NO_ROOM,
    }
}

fn sound_tones(program: &Program, address: u64, count: usize) -> Answer {
    if count > MAX_TONES {
        return Err(NO_ROOM);
    }
    let bytes = program.copy(address, (count * size_of::<Tone>()) as u64, MAX_FILE)?;
    let words: Vec<u32> = bytes.chunks_exact(4).map(|word| u32::from_le_bytes([word[0], word[1], word[2], word[3]])).collect();
    let (tones, _) = words.as_chunks::<5>();
    let tones: Vec<Tone> = tones.iter().map(|&[wave, volume, frequency, delay, duration]| Tone { wave, volume, frequency, delay, duration }).collect();
    sound::play(scheduler::current_id(), None, &tones).map_err(sound_code).map(|()| 0)
}

fn sound_samples(program: &Program, address: u64, count: usize) -> Answer {
    let bytes = program.copy(address, count.checked_mul(4).ok_or(BAD_ARGUMENT)? as u64, MAX_FILE)?;
    let samples: Vec<[i16; 2]> = bytes.chunks_exact(4).map(|pair| [i16::from_le_bytes([pair[0], pair[1]]), i16::from_le_bytes([pair[2], pair[3]])]).collect();
    sound::write(scheduler::current_id(), &samples).map_err(sound_code).map(|()| 0)
}

fn network_code(error: net::Error) -> i64 {
    match error {
        net::Error::NotReady => NO_NETWORK,
        net::Error::NoSuchName => NO_SUCH_NAME,
        net::Error::NoAnswer => NO_ANSWER,
        net::Error::GaveUp => INTERRUPTED,
        net::Error::TooMany => NO_ROOM,
        net::Error::Refused => NOBODY_THERE,
        net::Error::Reset => CUT,
        net::Error::NotSecure | net::Error::NoSecrets => NOT_SECURE,
        net::Error::Damaged => DAMAGED,
        net::Error::Untrusted => UNTRUSTED,
        net::Error::WrongName => WRONG_NAME,
        net::Error::Expired => EXPIRED,
    }
}

pub fn answer(frame: &mut Frame) -> i64 {
    let Some(program) = scheduler::program() else { return REFUSED };
    let [a, b, c, d, e, f, ..] = frame.x;
    let result = match frame.x[8] {
        EXIT => {
            program.exit(a as i64);
            program.close_window();
            scheduler::unprotect();
            scheduler::task_exit()
        }
        WRITE => program.text(a, b).map(|text| {
            terminal::write_str(&text);
            0
        }),
        READ_LINE => read_line(program, a, b, (c, d)),
        SLEEP => {
            let deadline = scheduler::deadline(a.min(1 << 40));
            while !scheduler::is_doomed() && scheduler::wait_until(deadline) {}
            Ok(0)
        }
        TIME => Ok(clock::milliseconds() as i64),
        // Sem bytes nenhuns, é para saber quantos ainda se dão.
        MEMORY if a == 0 => Ok(program.room() as i64),
        MEMORY => program.grow(a as usize).map(|address| address as i64).ok_or(NO_ROOM),
        ARGUMENTS => program.arguments.clone().pipe(|text| program.give(text.as_bytes(), a, b)),
        FILE_REVISION => program.path(a, b).and_then(|path| {
            permissions::check(program, Wish::Read(&path))?;
            files::with(|fs| fs.stat(&path)).map(|node| i64::from(node.revision())).map_err(code)
        }),
        FILE_READ => program.path(a, b).and_then(|path| {
            permissions::check(program, Wish::Read(&path))?;
            let data = files::with(|fs| {
                if fs.stat(&path)?.size > MAX_FILE as u64 {
                    return Err(fs::Error::TooBig);
                }
                Ok((fs.stat(&path)?, fs.read(&path)?))
            });
            let (node, data) = data.map_err(code)?;
            program.readings.retain(|(name, _)| *name != path);
            if program.readings.len() >= MAX_READINGS {
                program.readings.remove(0);
            }
            program.readings.push((path, node));
            program.give(&data, c, d)
        }),
        FILE_READ_AT => program.path(a, b).and_then(|path| {
            permissions::check(program, Wish::Read(&path))?;
            let offset = usize::try_from(c).map_err(|_| BAD_ARGUMENT)?;
            let len = usize::try_from(d).map_err(|_| BAD_ARGUMENT)?;
            if len > MAX_FILE {
                return Err(BAD_ARGUMENT);
            }
            let data = files::with(|fs| fs.read_at(&path, offset, len)).map_err(code)?;
            let room = usize::try_from(f).map_err(|_| BAD_ARGUMENT)?;
            if e > 0 && room > MAX_FILE {
                return Err(BAD_ARGUMENT);
            }
            program.give(&data, e, room as u64)
        }),
        FILE_WRITE => program.path(a, b).and_then(|path| {
            permissions::check(program, Wish::Write(&path))?;
            let data = program.copy(c, d, MAX_FILE)?;
            files::with(|fs| fs.write(&path, &data)).map_err(code)?;
            Ok(0)
        }),
        FILE_APPEND => program.path(a, b).and_then(|path| {
            permissions::check(program, Wish::Write(&path))?;
            let data = program.copy(c, d, MAX_FILE)?;
            files::with(|fs| fs.append(&path, &data)).map_err(code)?;
            Ok(0)
        }),
        FILE_LIST => program.path(a, b).and_then(|path| {
            permissions::check(program, Wish::Read(&path))?;
            let entries = files::with(|fs| fs.list(&path)).map_err(code)?;
            let text = entries.into_iter().map(|entry| entry.name).collect::<Vec<_>>().join("\n");
            program.give(text.as_bytes(), c, d)
        }),
        WINDOW_OPEN => window_open(program, a, b, c, d),
        WINDOW_EVENT => window_event(program, a),
        WINDOW_SHOW => program.window().map(|window| {
            window.show();
            0
        }),
        WINDOW_SHOW_PART => program.window().map(|window| {
            window.show_part(Rect::new(a as i32, (a >> 32) as i32, b as i32, (b >> 32) as i32));
            0
        }),
        DRAW => draw(program, a, (b as i32, (b >> 32) as i32), (c as i32, (c >> 32) as i32), d as u32 & 0xff_ffff, e, f),
        SECURE_RANDOM => {
            let mut bytes = [0; 4];
            if random::fill(&mut bytes) { Ok(u32::from_le_bytes(bytes) as i64) } else { Err(NOT_SECURE) }
        }
        RANDOM => Ok((random::number() >> 1) as i64),
        CODE => program.copy(a, b, MAX_FILE).and_then(|code| {
            program.add_code(&code).map(|address| address as i64).ok_or(NO_ROOM)
        }),
        LOAD => program.copy(a, b, MAX_FILE).and_then(|image| {
            let arguments = program.text(c, d)?;
            let entry = program.load(&image).map_err(|refusal| match refusal {
                Refusal::NotProgram => BAD_ARGUMENT,
                Refusal::NoRoom => NO_ROOM,
            })?;
            program.arguments = arguments;
            Ok(entry as i64)
        }),
        STACK_LIMIT => Ok(program::STACK_BOTTOM as i64),
        NET_OPEN => impatient(program, e, |program| net_open(program, a, b, c, d)),
        NET_READ => impatient(program, d & 3, |program| {
            let mut data = Vec::new();
            data.try_reserve_exact((c as usize).min(MAX_TEXT)).map_err(|_| NO_ROOM).and_then(|()| {
                data.resize((c as usize).min(MAX_TEXT), 0);
                let line = program.connection(a)?;
                // Com o 4, não se espera: sem nada para ler, é `NO_ANSWER`.
                line.set_hurried(d & 4 != 0);
                let count = line.read(&mut data).map_err(network_code)?;
                program.give(&data[..count], b, c)
            })
        }),
        NET_WRITE => program.copy(b, c, MAX_TEXT).and_then(|data| {
            program.connection(a)?.write(&data).map_err(network_code)?;
            Ok(0)
        }),
        NET_CLOSE => program.connections.get_mut(a as usize).and_then(Option::take).map_or(Err(BAD_ARGUMENT), |connection| {
            drop(ManuallyDrop::into_inner(connection));
            Ok(0)
        }),
        NET_LISTEN => match u16::try_from(a) {
            Ok(port) if port > 0 && program.server.is_none() => permissions::check(program, Wish::Listen(port)).and_then(|()| {
                program.server = Some(ManuallyDrop::new(Server::open(port).map_err(network_code)?));
                Ok(0)
            }),
            _ => Err(BAD_ARGUMENT),
        },
        NET_ACCEPT => match &mut program.server {
            Some(server) => server.accept(a.min(1 << 40)).ok_or(NOT_FOUND).and_then(|connection| program.keep(Line::Open(connection))),
            None => Err(REFUSED),
        },
        SOUND_TONES => sound_tones(program, a, b as usize),
        SOUND_SAMPLES => sound_samples(program, a, b as usize),
        SOUND_LEFT => Ok(sound::left(scheduler::current_id()) as i64),
        SOUND_STOP => {
            sound::silence(scheduler::current_id());
            Ok(0)
        }
        REPORT => program.text(a, b).map(|text| {
            match &program.watch {
                Some(watch) => watch.profile.fail(&text),
                None => program.report(text),
            }
            0
        }),
        VALUES => program.text(a, b).map(|text| match &program.watch {
            Some(watch) => {
                watch.profile.set_values(&text);
                watch.profile.has_changed().into()
            }
            None => 0,
        }),
        GIVEN => match terminal::given_part((b as usize).min(MAX_TEXT)) {
            Some(text) => program.give(&text, a, b),
            None => Err(NOT_FOUND),
        },
        INSPECTOR => {
            program.inspector = a;
            Ok(0)
        }
        STOPPED => program.text(a, b).map(|text| {
            program.tell(text);
            0
        }),
        WATCH => watch(program, (a, b), (c, d), e, f),
        DATE if a > 0 => Ok(clock::zone().local(a) as i64),
        DATE => Ok(clock::date() as i64),
        WINDOW_TITLE => program.text(a, b).and_then(|title| {
            program.window()?.set_title(&clean_title(&title));
            Ok(0)
        }),
        PASTE if program.can_paste => {
            program.can_paste = false;
            let text = clipboard::get();
            program.give(text.as_bytes(), a, b).map(|len| len.min(b as i64))
        }
        PASTE => Err(REFUSED),
        COPY if program.can_copy => {
            program.can_copy = false;
            // Uma página inteira ainda é bastante texto.
            program.copy(a, b, MAX_COPY).and_then(|text| {
                *clipboard::open() = String::from_utf8(text).map_err(|_| BAD_ARGUMENT)?;
                Ok(0)
            })
        }
        COPY => Err(REFUSED),
        OPEN if !program.rights.opens_apps() => Err(DENIED),
        OPEN if !core::mem::take(&mut program.can_open) => Err(REFUSED),
        OPEN => program.text(a, b).and_then(|place| {
            if place.starts_with("http://") || place.starts_with("https://") {
                apps::open_address(&place);
            } else if place.starts_with('/') && place.to_lowercase().ends_with(".pdf") {
                apps::open_file(&place);
            } else {
                return Err(BAD_ARGUMENT);
            }
            Ok(0)
        }),
        ORDER | ANSWER if !program.rights.takes_orders() => Err(DENIED),
        ORDER => program.window().map(|window| window.id()).and_then(|window| {
            let text = orders::take(window).ok_or(NOT_FOUND)?;
            program.give(text.as_bytes(), a, b)
        }),
        ANSWER => program.window().map(|window| window.id()).and_then(|window| {
            let text = String::from_utf8(program.copy(b, c, MAX_COPY)?).map_err(|_| BAD_ARGUMENT)?;
            orders::answer(window, if a != 0 { Ok(text) } else { Err(text) });
            Ok(0)
        }),
        POINTER => match a {
            POINTER_ARROW | POINTER_HAND | POINTER_BEAM => program.window().map(|window| {
                window.follow_pointer(a as usize);
                0
            }),
            _ => Err(BAD_ARGUMENT),
        },
        WINDOW_MENU => window_menu(program, a, b, (c, d)),
        FOLDER => program.path(a, b).and_then(|path| {
            permissions::check(program, Wish::Write(&path))?;
            files::with(|fs| fs.make_directory(&path)).map_err(code)?;
            Ok(0)
        }),
        _ => Err(BAD_ARGUMENT),
    };
    result.unwrap_or_else(|error| error)
}

/// Para escrever contas da esquerda para a direita.
trait Pipe: Sized {
    fn pipe<T>(self, action: impl FnOnce(Self) -> T) -> T {
        action(self)
    }
}
impl Pipe for String {}

impl Program {
    /// Copia memória do programa para o kernel.
    fn copy(&self, address: u64, len: u64, limit: usize) -> Result<Vec<u8>, i64> {
        let len = len as usize;
        if len > limit {
            return Err(BAD_ARGUMENT);
        }
        let mut data = Vec::new();
        data.try_reserve_exact(len).map_err(|_| NO_ROOM)?;
        self.space.read(address as usize, len, |part| data.extend_from_slice(part)).ok_or(BAD_ARGUMENT)?;
        Ok(data)
    }

    /// Os pontos de uma imagem, que podem não estar alinhados na memória do programa.
    fn dots(&self, address: u64, count: usize) -> Result<Vec<u32>, i64> {
        if count > MAX_FILE / 4 {
            return Err(BAD_ARGUMENT);
        }
        let mut dots: Vec<u32> = Vec::new();
        dots.try_reserve_exact(count).map_err(|_| NO_ROOM)?;
        let mut filled = 0;
        self.space
            .read(address as usize, count * 4, |part| {
                let to = dots.spare_capacity_mut().as_mut_ptr().cast::<u8>();
                // Os bocados somam `count * 4`, que é o que se pediu acima.
                unsafe { core::ptr::copy_nonoverlapping(part.as_ptr(), to.add(filled), part.len()) };
                filled += part.len();
            })
            .ok_or(BAD_ARGUMENT)?;
        if filled != count * 4 {
            return Err(BAD_ARGUMENT);
        }
        unsafe { dots.set_len(count) };
        Ok(dots)
    }

    fn text(&self, address: u64, len: u64) -> Result<String, i64> {
        String::from_utf8(self.copy(address, len, MAX_TEXT)?).map_err(|_| BAD_ARGUMENT)
    }

    /// O nome de um ficheiro, a contar da pasta do programa.
    fn path(&self, address: u64, len: u64) -> Result<String, i64> {
        let name = self.text(address, len)?;
        Ok(fs::clean(&if name.starts_with('/') { name } else { alloc::format!("{}/{name}", self.directory) }))
    }

    /// Entrega ao programa o que couber de `data`. Devolve o tamanho de tudo.
    fn give(&mut self, data: &[u8], address: u64, room: u64) -> Answer {
        let count = data.len().min(room as usize);
        self.space.write(address as usize, &data[..count]).ok_or(BAD_ARGUMENT)?;
        Ok(data.len() as i64)
    }

    fn connection(&mut self, number: u64) -> Result<&mut Line, i64> {
        self.connections.get_mut(number as usize).and_then(Option::as_deref_mut).ok_or(BAD_ARGUMENT)
    }

    /// Guarda uma ligação e devolve o número dela.
    fn keep(&mut self, connection: Line) -> Answer {
        let index = self.connections.iter().position(Option::is_none).ok_or(NO_ROOM)?;
        self.connections[index] = Some(ManuallyDrop::new(connection));
        Ok(index as i64)
    }

    fn window(&mut self) -> Result<&mut Window, i64> {
        self.window.as_deref_mut().ok_or(REFUSED)
    }

    /// Onde se pinta agora: na janela, ou na folha à parte que está aberta.
    fn surface(&mut self) -> Result<&mut Canvas, i64> {
        let window = self.window.as_deref_mut().ok_or(REFUSED)?;
        Ok(self.layers.last_mut().map_or(&mut window.canvas, |(canvas, _)| canvas))
    }
}

fn read_line(program: &mut Program, address: u64, room: u64, prompt: (u64, u64)) -> Answer {
    if let Some(line) = terminal::given_line() {
        let line = line.ok_or(NOT_FOUND)?;
        return program.give(line.as_bytes(), address, room);
    }
    let prompt = program.text(prompt.0, prompt.1)?;
    let line = Keyboard::default().read_line(&prompt, &program.history, None);
    if let Some(line) = &line {
        program.history.add(line);
    }
    match line {
        Some(line) => program.give(line.as_bytes(), address, room),
        None => Err(INTERRUPTED),
    }
}

fn watch(program: &mut Program, names: (u64, u64), places: (u64, u64), code: u64, line: u64) -> Answer {
    if places.1 > MAX_FILE as u64 {
        return Err(REFUSED);
    }
    let names = program.text(names.0, names.1)?;
    let names = names.lines().map(|name| fs::clean(&if name.starts_with('/') { String::from(name) } else { alloc::format!("{}/{name}", program.directory) }));
    let places = program.copy(places.0, places.1 * 8, MAX_FILE)?;
    let (places, _) = places.as_chunks::<8>();
    let places = places.iter().map(|&[a, b, c, d, e, f, g, h]| (u32::from_le_bytes([a, b, c, d]), u32::from_le_bytes([e, f, g, h])));
    let code = program.code_from(code).ok_or(BAD_ARGUMENT)?;
    let mut address = core::ptr::null();
    if line % 8 != 0 {
        return Err(BAD_ARGUMENT);
    }
    program.space.read(line as usize, 8, |part| address = part.as_ptr().cast::<u64>()).ok_or(BAD_ARGUMENT)?;
    // O que conta é o que ele leu: enquanto compilava, alguém pode ter gravado por cima.
    let files = names.map(|name| {
        let read = program.readings.iter().find(|(other, _)| *other == name).map(|(_, node)| *node);
        let node = read.or_else(|| files::with(|fs| fs.stat(&name)).ok());
        (name, node)
    });
    let files = files.collect();
    // A memória de um programa nunca muda de sítio e só se devolve quando ele acaba.
    let watch = unsafe { Watch::new(files, code, places.collect(), address) };
    let old = {
        let _guard = IrqGuard::new();
        program.watch.replace(watch)
    };
    drop(old);
    program.begin_walk();
    Ok(0)
}

/// Faz algo que espera pela rede, com a impaciência que o programa pediu.
fn impatient(program: &mut Program, level: u64, action: impl FnOnce(&mut Program) -> Answer) -> Answer {
    let window = program.window.as_deref().filter(|_| level > 0).map(|window| window.id());
    scheduler::set_impatience(window.map(|window| (window, level > 1)));
    let answer = action(program);
    scheduler::set_impatience(None);
    answer
}

/// Em `how`, o 1 é por uma ligação segura e o 2 é não esperar que ela se faça.
fn net_open(program: &mut Program, name: u64, len: u64, port: u64, how: u64) -> Answer {
    let name = program.text(name, len)?;
    let port = u16::try_from(port).map_err(|_| BAD_ARGUMENT)?;
    if program.connections.iter().all(Option::is_some) {
        return Err(NO_ROOM);
    }
    permissions::check(program, Wish::Connect(&name.to_lowercase()))?;
    let secure = how & 1 != 0;
    let connection = if how & 2 != 0 { Line::start(&name, port, secure) } else { Line::open(&name, port, secure) }.map_err(network_code)?;
    program.keep(connection)
}

fn window_open(program: &mut Program, title: u64, len: u64, width: u64, height: u64) -> Answer {
    let title = program.text(title, len)?;
    if program.window.is_some() || !desktop::is_running() {
        return Err(REFUSED);
    }
    if !(40..=4096).contains(&width) || !(40..=4096).contains(&height) {
        return Err(BAD_ARGUMENT);
    }
    let window = Window::open(&clean_title(&title), width as i32, height as i32).ok_or(REFUSED)?;
    if program.is_walked() {
        window.move_aside();
    }
    program.window = Some(ManuallyDrop::new(window));
    Ok(0)
}

fn clean_title(title: &str) -> String {
    title.chars().filter(|letter| !letter.is_control()).take(80).collect()
}

fn window_event(program: &mut Program, timeout: u64) -> Answer {
    let window = program.window()?;
    let happened = window.wait_unless(Some(timeout.min(1 << 40)), scheduler::is_doomed);
    program.can_paste |= matches!(happened, Some(Event::Key(Key::Ctrl('v'), _)));
    program.can_copy |= matches!(happened, Some(Event::Key(Key::Ctrl('c' | 'x'), _) | Event::Picked(_)));
    program.can_ask |= matches!(happened, Some(Event::Press(..) | Event::Menu(..)));
    program.can_open |= matches!(happened, Some(Event::Press(..) | Event::Picked(_) | Event::Key(Key::Enter | Key::Ctrl('p'), _)));
    if let Some(Event::Picked(index)) = happened {
        program.can_paste |= program.menu.get(index).is_some_and(|name| name == PASTE_LABEL);
    }
    let window = program.window()?;
    let event = match happened {
        // Só as apps do sistema recebem o nome.
        None | Some(Event::Chosen(_)) => 0,
        Some(Event::Picked(index)) => event(EVENT_CHOSEN, index as i32, 0),
        Some(Event::Menu(x, y)) => event(EVENT_MENU, x, y),
        Some(Event::Key(key, shift)) => event(EVENT_KEY, key_number(key) as i32, shift.into()),
        Some(Event::Lift(key)) => event(EVENT_LIFT, key_number(key) as i32, 0),
        Some(Event::Press(x, y)) => event(EVENT_PRESS, x, y),
        Some(Event::Drag(x, y)) => event(EVENT_DRAG, x, y),
        Some(Event::Release(x, y)) => event(EVENT_RELEASE, x, y),
        Some(Event::Wheel(steps)) => event(EVENT_WHEEL, steps, 0),
        Some(Event::Resized) => {
            let size = window.canvas.bounds();
            event(EVENT_RESIZED, size.w, size.h)
        }
        Some(Event::Point(x, y)) => event(EVENT_POINT, x, y),
        Some(Event::Order) => event(EVENT_ORDER, 0, 0),
        Some(Event::Close) => event(EVENT_CLOSE, 0, 0),
    };
    Ok(event as i64)
}

fn window_menu(program: &mut Program, x: u64, y: u64, (names, len): (u64, u64)) -> Answer {
    const MOST: usize = 24;
    let names: Vec<String> = program.text(names, len)?.lines().map(|name| clean_title(name).chars().take(48).collect()).collect();
    let (Ok(x), Ok(y)) = (i32::try_from(x as i64), i32::try_from(y as i64)) else { return Err(BAD_ARGUMENT) };
    if !(1..=MOST).contains(&names.len()) || x.abs().max(y.abs()) > 10_000 {
        return Err(BAD_ARGUMENT);
    }
    program.window()?;
    // Um menu fica com o rato e o teclado: só aparece a quem acabou de carregar.
    if !core::mem::take(&mut program.can_ask) {
        return Err(REFUSED);
    }
    let items: Vec<(String, Event)> = names.iter().enumerate().map(|(index, name)| (name.clone(), Event::Picked(index))).collect();
    program.window()?.menu(x, y, &items);
    program.menu = names;
    Ok(0)
}

fn key_number(key: Key) -> u32 {
    match key {
        Key::Char(letter) => letter.into(),
        Key::Ctrl(letter) => KEY_CTRL + letter as u32,
        Key::Enter => KEY_ENTER,
        Key::Tab => KEY_TAB,
        Key::Backspace => KEY_BACKSPACE,
        Key::Delete => KEY_DELETE,
        Key::Escape => KEY_ESCAPE,
        Key::Up => KEY_UP,
        Key::Down => KEY_DOWN,
        Key::Left => KEY_LEFT,
        Key::Right => KEY_RIGHT,
        Key::Home => KEY_HOME,
        Key::End => KEY_END,
        Key::PageUp => KEY_PAGE_UP,
        Key::PageDown => KEY_PAGE_DOWN,
    }
}

fn draw(program: &mut Program, shape: u64, (x, y): (i32, i32), (w, h): (i32, i32), color: u32, data: u64, len: u64) -> Answer {
    // Números enormes fariam as contas do desenho dar a volta.
    if [x, y, w, h].iter().any(|value| value.unsigned_abs() > 1 << 15) {
        return Err(BAD_ARGUMENT);
    }
    let (left, top) = program.layers.last().map_or((0, 0), |(_, corner)| *corner);
    match shape {
        LAYER => return open_layer(program, (x, y), (w, h), color),
        LAYER_TAKE => return take_layer(program, data, len),
        _ => {}
    }
    // Numa folha à parte conta-se na mesma a partir do canto da janela.
    let (x, y) = (x - left, y - top);
    let area = Rect::new(x, y, w, h);
    match shape {
        PEEK => return peek(program, area, data, len),
        TEXT => {
            let text = program.text(data, len)?;
            if !(6..=200).contains(&h) {
                return Err(BAD_ARGUMENT);
            }
            let mut glyphs = desktop::glyphs();
            program.surface()?.text(&mut glyphs, x, y, &text, Style { height: h as usize, bold: w & 1 == 1, color });
        }
        PIXELS | SPRITE => {
            if area.is_empty() || len != w as u64 * h as u64 {
                return Err(BAD_ARGUMENT);
            }
            let mut pixels = program.dots(data, len as usize)?;
            let canvas = program.surface()?;
            if shape == SPRITE {
                canvas.blend(&pixels, w, x, y);
            } else {
                pixels.iter_mut().for_each(|dot| *dot &= 0xff_ffff);
                canvas.copy(&Canvas::from_pixels(w, h, pixels), x, y);
            }
        }
        FILL => program.surface()?.fill(area, color),
        ROUNDED => program.surface()?.rounded(area, 8, color, 255),
        CIRCLE if w >= 0 => program.surface()?.circle(x, y, w, color),
        LINE => program.surface()?.line((x, y), (w - left, h - top), color),
        PANEL => {
            let (alpha, radius, edge) = (data as u32 & 0xff, data as i32 >> 8 & 0xfff, (data >> 20) as i32 & 0xfff);
            let to = if len & PANEL_FADES != 0 { len as u32 & 0xff_ffff } else { color };
            program.surface()?.panel(area, (radius, (data >> 32) as u8), edge, Paint { from: color, to, is_across: len & PANEL_ACROSS != 0, alpha });
        }
        CLIP => program.surface()?.set_clip(area),
        _ => return Err(BAD_ARGUMENT),
    }
    Ok(0)
}

/// As folhas à parte que um programa pode ter abertas umas dentro das outras, e o tamanho delas.
const MAX_LAYERS: usize = 6;
const MAX_LAYER: i32 = 1 << 22;

fn open_layer(program: &mut Program, corner: (i32, i32), (w, h): (i32, i32), color: u32) -> Answer {
    program.window()?;
    if w <= 0 || h <= 0 || w > 1 << 14 || h > 1 << 14 || w * h > MAX_LAYER || program.layers.len() >= MAX_LAYERS {
        return Err(BAD_ARGUMENT);
    }
    let count = (w * h) as usize;
    if !memory::has_room(4 * count) {
        return Err(NO_ROOM);
    }
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(count).map_err(|_| NO_ROOM)?;
    pixels.resize(count, color & 0xff_ffff);
    program.layers.push((Canvas::from_pixels(w, h, pixels), corner));
    Ok(0)
}

fn take_layer(program: &mut Program, address: u64, len: u64) -> Answer {
    let (canvas, _) = program.layers.pop().ok_or(REFUSED)?;
    let pixels = canvas.into_pixels();
    give_dots(program, &pixels[..pixels.len().min(len as usize)], address)?;
    Ok(pixels.len() as i64)
}

fn peek(program: &mut Program, area: Rect, address: u64, len: u64) -> Answer {
    if area.is_empty() || len != area.w as u64 * area.h as u64 || len > MAX_LAYER as u64 {
        return Err(BAD_ARGUMENT);
    }
    let mut row = vec![0u32; area.w as usize];
    for y in 0..area.h {
        program.surface()?.peek_row(area.x, area.y + y, &mut row);
        give_dots(program, &row, address.wrapping_add((y * area.w) as u64 * 4))?;
    }
    Ok(0)
}

/// Copia pontos para a memória do programa.
fn give_dots(program: &mut Program, pixels: &[u32], address: u64) -> Result<(), i64> {
    // Os números guardam-se com o byte de baixo primeiro, tal como o programa os lê.
    let bytes = unsafe { core::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), pixels.len() * 4) };
    program.space.write(address as usize, bytes).ok_or(BAD_ARGUMENT)
}
