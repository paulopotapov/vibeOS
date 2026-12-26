//! As ordens que se dão ao navegador escrevendo no terminal: abrir uma página, lê-la, carregar
//! num botão. O navegador cumpre-as à vista de todos e responde com o que aconteceu.

use alloc::string::String;
use alloc::vec::Vec;

use crate::desktop::{self, WindowId};
use crate::scheduler::{self, Id};
use crate::sync::Mutex;
use crate::{apps, clock, terminal};

/// Quanto se espera por uma resposta, em milésimos. Uma página lenta pode demorar.
const PATIENCE: u64 = 120_000;
/// E quanto se espera que o navegador se abra.
const START: u64 = 20_000;
const PAUSE: u64 = 15;

struct Order {
    id: u32,
    window: WindowId,
    /// Quem a deu. Se já não existir, ninguém está à espera da resposta.
    owner: Id,
    text: String,
    is_taken: bool,
    /// O que aconteceu, ou porque é que falhou.
    answer: Option<Result<String, String>>,
}

struct Desk {
    /// As janelas que cumprem ordens.
    listening: Vec<WindowId>,
    orders: Vec<Order>,
    last: u32,
}

static DESK: Mutex<Desk> = Mutex::new(Desk { listening: Vec::new(), orders: Vec::new(), last: 0 });

impl Desk {
    fn tidy(&mut self) {
        self.listening.retain(|window| desktop::exists(*window));
        self.orders.retain(|order| scheduler::is_alive(order.owner));
    }
}

/// A próxima ordem para esta janela, que a partir de agora passa a recebê-las.
pub fn take(window: WindowId) -> Option<String> {
    let mut desk = DESK.lock();
    desk.tidy();
    if !desk.listening.contains(&window) {
        desk.listening.push(window);
    }
    let order = desk.orders.iter_mut().find(|order| order.window == window && !order.is_taken)?;
    order.is_taken = true;
    Some(order.text.clone())
}

/// A resposta à ordem que esta janela tem em mãos.
pub fn answer(window: WindowId, answer: Result<String, String>) {
    if let Some(order) = DESK.lock().orders.iter_mut().find(|order| order.window == window && order.is_taken && order.answer.is_none()) {
        order.answer = Some(answer);
    }
}

fn listener() -> Option<WindowId> {
    let mut desk = DESK.lock();
    desk.tidy();
    desktop::nearest(&desk.listening)
}

/// Dá uma ordem ao navegador que estiver mais à frente e espera que ele a cumpra. Se não
/// houver nenhum e for para abrir uma página, abre-se um.
pub fn give(text: &str, may_start: bool) -> Result<String, String> {
    let viewer = terminal::viewer(scheduler::terminal());
    let window = match listener() {
        Some(window) => window,
        None if may_start => start(viewer)?,
        None => return Err(String::from("o navegador não está aberto; usa abrir <sítio>")),
    };
    // Vê-se o que acontece, mas quem escreve continua no terminal.
    desktop::bring_behind(window, viewer);
    let id = {
        let mut desk = DESK.lock();
        desk.last += 1;
        let id = desk.last;
        desk.orders.push(Order { id, window, owner: scheduler::current_id(), text: String::from(text), is_taken: false, answer: None });
        id
    };
    desktop::send_order(window);
    let end = clock::milliseconds() + PATIENCE;
    let result = loop {
        scheduler::sleep_ms(PAUSE);
        let answer = DESK.lock().orders.iter_mut().find(|order| order.id == id).and_then(|order| order.answer.take());
        if let Some(answer) = answer {
            break answer;
        }
        if !desktop::exists(window) {
            break Err(String::from("o navegador fechou-se"));
        }
        if clock::milliseconds() > end {
            break Err(String::from("o navegador não respondeu a tempo"));
        }
    };
    DESK.lock().orders.retain(|order| order.id != id);
    result
}

/// Abre um navegador, ao lado do terminal onde se escreveu.
fn start(viewer: Option<WindowId>) -> Result<WindowId, String> {
    viewer.into_iter().for_each(|viewer| desktop::keep_in_front(viewer, START));
    apps::launch_named("Navegador");
    let end = clock::milliseconds() + START;
    while clock::milliseconds() < end {
        scheduler::sleep_ms(PAUSE);
        if let Some(window) = listener() {
            if let Some(viewer) = viewer {
                desktop::keep_in_front(viewer, 0);
                desktop::put_side_by_side(window, viewer);
            }
            return Ok(window);
        }
    }
    Err(String::from("o navegador não se abriu"))
}
