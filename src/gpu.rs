//! O ecrã: uma placa gráfica virtio usada da forma mais simples. O kernel pinta
//! numa zona da RAM e pede à placa que mostre as partes que mudaram.

use alloc::vec::Vec;

use crate::arch::IrqGuard;
use crate::canvas::{Canvas, Rect};
use crate::memory;
use crate::scheduler;
use crate::virtio::{self, Device, Kind, Part, Queue};

const GET_DISPLAY_INFO: u32 = 0x100;
const CREATE_2D: u32 = 0x101;
const SET_SCANOUT: u32 = 0x103;
const FLUSH: u32 = 0x104;
const TRANSFER_TO_HOST: u32 = 0x105;
const ATTACH_BACKING: u32 = 0x106;
const OK_NO_DATA: u32 = 0x1100;
const OK_DISPLAY_INFO: u32 = 0x1101;
const FORMAT_BGRX: u32 = 2;
/// Só há uma imagem, com este número.
const IMAGE: u32 = 1;
const HEADER_WORDS: usize = 6;
const TIMEOUT_MS: u64 = 2_000;

pub struct Screen {
    device: Device,
    queue: Queue,
    /// Metade para o pedido, metade para a resposta. Nunca é libertada, porque a
    /// placa lhe mexe sozinha.
    page: usize,
    dead: bool,
    pub width: i32,
    pub height: i32,
}

impl Screen {
    pub fn open() -> Option<Self> {
        let device = *virtio::find(Kind::Graphics).first()?;
        device.negotiate(0)?;
        let queue = Queue::new(device, 0, 16)?;
        let page = memory::zeroed_pages(1)?.as_ptr() as usize;
        device.start();
        let mut screen = Self { device, queue, page, dead: false, width: 0, height: 0 };
        let answer = screen.command(GET_DISPLAY_INFO, &[], 12, OK_DISPLAY_INFO)?;
        let (width, height) = (answer[HEADER_WORDS + 2] as i32, answer[HEADER_WORDS + 3] as i32);
        let sensible = (320..=4096).contains(&width) && (200..=4096).contains(&height);
        (screen.width, screen.height) = if sensible { (width, height) } else { (1280, 800) };
        Some(screen)
    }

    /// Liga a imagem ao ecrã. `canvas` tem de ter o tamanho do ecrã, e os pontos
    /// dele de existir para sempre no mesmo sítio.
    pub fn attach(&mut self, canvas: &Canvas) -> Option<()> {
        let (width, height) = (self.width as u32, self.height as u32);
        self.command(CREATE_2D, &[IMAGE, FORMAT_BGRX, width, height], 0, OK_NO_DATA)?;
        let pixels = canvas.pixels();
        let address = pixels.as_ptr() as u64;
        let backing = [IMAGE, 1, address as u32, (address >> 32) as u32, size_of_val(pixels) as u32, 0];
        self.command(ATTACH_BACKING, &backing, 0, OK_NO_DATA)?;
        self.command(SET_SCANOUT, &[0, 0, width, height, 0, IMAGE], 0, OK_NO_DATA)?;
        Some(())
    }

    /// Mostra o que foi pintado nesta zona.
    pub fn show(&mut self, area: Rect) {
        let area = area.meet(&Rect::new(0, 0, self.width, self.height));
        if area.is_empty() {
            return;
        }
        let place = [area.x as u32, area.y as u32, area.w as u32, area.h as u32];
        let offset = ((area.y * self.width + area.x) * 4) as u32;
        let transfer = [place[0], place[1], place[2], place[3], offset, 0, IMAGE, 0];
        let flush = [place[0], place[1], place[2], place[3], IMAGE, 0];
        let _ = self.command(TRANSFER_TO_HOST, &transfer, 0, OK_NO_DATA);
        let _ = self.command(FLUSH, &flush, 0, OK_NO_DATA);
    }

    /// Envia um pedido e espera pela resposta, com `extra` palavras a seguir ao
    /// cabeçalho.
    fn command(&mut self, kind: u32, body: &[u32], extra: usize, expected: u32) -> Option<Vec<u32>> {
        if self.dead {
            return None;
        }
        let request = self.page as *mut u32;
        let answer = (self.page + 2048) as *mut u32;
        let words = HEADER_WORDS + body.len();
        unsafe {
            for index in 0..HEADER_WORDS {
                request.add(index).write_volatile(if index == 0 { kind } else { 0 });
            }
            for (index, word) in body.iter().enumerate() {
                request.add(HEADER_WORDS + index).write_volatile(*word);
            }
            answer.write_volatile(0);
        }
        self.queue.submit(&[
            Part::Send { address: request as usize, len: words * 4 },
            // A resposta mais comprida, a do ecrã, tem 16 descrições de 24 bytes.
            Part::Receive { address: answer as usize, len: 24 + 16 * 24 },
        ])?;
        self.queue.notify();
        let deadline = scheduler::deadline(TIMEOUT_MS);
        let _guard = IrqGuard::new();
        while self.queue.finished().is_none() {
            if !self.device.wait(Some(deadline)) {
                self.dead = true;
                return None;
            }
        }
        let answer: Vec<u32> = (0..HEADER_WORDS + extra).map(|index| unsafe { answer.add(index).read_volatile() }).collect();
        (answer[0] == expected).then_some(answer)
    }
}
