//! As imagens da página que se mexem: GIF, WebP e PNG com várias dentro. Só andam
//! enquanto se veem, e cada uma no seu tempo.

use super::picture::reel::Reel;
use super::*;

/// Quantas se mexem numa página, e quantos pontos pode ter cada uma.
const MAX_REELS: usize = 40;
const MAX_REEL_DOTS: usize = 1 << 20;
/// O que não está à vista vê-se de vez em quando se já está.
const LOOK: u64 = 250;
/// Mais atrasada do que isto, já não tenta apanhar o tempo perdido.
const LATE: u64 = 200;

pub struct Moving {
    reel: Reel,
    /// Quando se passa à imagem seguinte.
    due: u64,
    /// Onde aparece: nestes nós, e nos fundos com este endereço.
    pub nodes: Vec<usize>,
    backdrop: Option<String>,
}

impl Page {
    /// Guarda uma imagem que acabou de chegar, se for das que se mexem.
    pub fn watch(&mut self, data: &[u8], nodes: &[usize], backdrop: Option<String>) {
        if self.reels.len() == MAX_REELS {
            return;
        }
        let Some(mut reel) = Reel::open(data, MAX_REEL_DOTS) else { return };
        // A primeira já se está a ver.
        if let Some(wait) = reel.advance() {
            self.reels.push(Moving { reel, due: system::time() + u64::from(wait), nodes: nodes.to_vec(), backdrop });
        }
    }

    /// Este nó passou a ter outra imagem.
    pub fn unwatch(&mut self, node: usize) {
        self.reels.iter_mut().for_each(|moving| moving.nodes.retain(|other| *other != node));
        self.reels.retain(|moving| !moving.nodes.is_empty() || moving.backdrop.is_some());
    }

    /// Quanto falta para alguma mudar.
    pub fn next_reel(&self) -> u64 {
        self.reels.iter().map(|moving| moving.due).min().map_or(u64::MAX, |due| due.saturating_sub(system::time()))
    }

    /// Muda as que já é altura de mudar, se estiverem entre `top` e `bottom`. Diz que bocado
    /// da página ficou diferente.
    pub fn roll(&mut self, (top, bottom): (i32, i32), zoom: f32) -> Option<Area> {
        let now = system::time();
        if self.reels.iter().all(|moving| moving.due > now) {
            return None;
        }
        let mut wet: Option<Area> = None;
        let mut reels = core::mem::take(&mut self.reels);
        reels.retain_mut(|moving| {
            if moving.due > now {
                return true;
            }
            let layout = &self.layout;
            let is_here = |item: &Item| match &item.kind {
                Kind::Picture(node) => moving.nodes.contains(node),
                _ => moving.backdrop.as_ref().is_some_and(|address| self.backdrops_of(item).any(|other| other == *address)),
            };
            let area = |item: &Item| layout.seen(Area { x: item.x, y: item.y, w: item.w, h: item.h }, bend::NEAR, item.bend, 0);
            let is_seen = |area: &Area| area.w > 0 && area.h > 0 && area.y < bottom && area.y + area.h > top;
            let places: Vec<(usize, Area)> = layout.items.iter().enumerate().filter(|(_, item)| is_here(item)).map(|(at, item)| (at, area(item))).filter(|(_, area)| is_seen(area)).collect();
            if places.is_empty() {
                moving.due = now + LOOK;
                return true;
            }
            let Some(wait) = moving.reel.advance() else { return false };
            moving.due = moving.due.max(now.saturating_sub(LATE)) + u64::from(wait);
            let mut done: Vec<Rc<Shown>> = Vec::new();
            for (at, _) in &places {
                let item = &self.layout.items[*at];
                let Kind::Picture(node) = item.kind else { continue };
                // Onde não coube a primeira também não cabem as outras.
                if self.pictures.contains_key(&node) {
                    let count = (item.w * item.h) as usize;
                    let shown = done.iter().find(|shown| shown.width == item.w && shown.pixels.len() == count).cloned().unwrap_or_else(|| self.dress(moving.reel.picture(), item, node, zoom));
                    done.push(shown.clone());
                    self.pictures.insert(node, shown);
                }
            }
            if let Some(address) = &moving.backdrop {
                let new = Rc::new(Image::Dots(moving.reel.picture().clone()));
                if let Some(old) = self.backdrops.insert(address.clone(), Some(new)).flatten() {
                    self.ready.forget(&old);
                }
            }
            wet = places.iter().map(|(_, area)| *area).chain(wet).reduce(Area::join);
            true
        });
        self.reels = reels;
        wet
    }

    /// Uma imagem com o tamanho e a forma com que este nó a mostra.
    fn dress(&self, picture: &Picture, item: &Item, node: usize, zoom: f32) -> Rc<Shown> {
        let (fit, corners, is_blocky) = self.frame_of(item, node);
        Rc::new(Shown::fitted(picture, (item.w, item.h), fit, corners, zoom, is_blocky))
    }

    /// Como uma imagem enche o lugar dela, e quanto se arredondam os cantos.
    pub fn frame_of(&self, item: &Item, node: usize) -> (css::look::Fit, rounds::Corners, bool) {
        let look = self.layout.looks.get(node).and_then(Option::as_ref);
        look.map_or_else(Default::default, |look| (look.fit, layout::corners_within(look, (item.w, item.h)), look.letters.is_blocky))
    }
}
