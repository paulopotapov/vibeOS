//! Guarda uma página em PDF. Arruma-se outra vez para a largura de uma folha de papel, com o que o
//! site preparou para isso, e pinta-se folha a folha.

use super::board::Desk;
use super::folds;
use super::press::{Chapter, Paper, Photo, Press, Target};
use super::rounds::Round;
use super::shapes::Matrix;
use super::*;

/// Uma folha A4 e as margens, em pontos do papel (72 por polegada).
const SHEET: (f32, f32) = (595.28, 841.89);
const MARGIN: f32 = 28.8;
/// O que se pinta à parte leva o dobro dos pontos do ecrã, para não se notarem.
const FINE: i32 = 2;
/// Quantos pontos do papel vale um ponto da página: 96 dos dela são 72 dos dele.
const SCALE: f32 = 0.75 / FINE as f32;
const MAX_SHEETS: usize = 400;
/// Uma fotografia maior do que isto não vai tal como veio.
const MAX_PHOTO: usize = 3 << 20;

/// Um nome de ficheiro para este título.
fn named(title: &str) -> String {
    let mut name = String::new();
    for letter in title.chars() {
        if letter.is_alphanumeric() || "._".contains(letter) {
            name.push(letter);
        } else if !name.ends_with('-') {
            name.push('-');
        }
    }
    let name: String = name.trim_matches(['-', '.', '_']).chars().take(60).collect();
    if name.is_empty() { String::from("página") } else { name }
}

/// O que se diz quando correu bem.
pub fn saved(path: &str, sheets: usize) -> String {
    format!("Guardado em {path}, com {sheets} {}.", if sheets == 1 { "folha" } else { "folhas" })
}

impl Painter<'_> {
    /// Uma fotografia no papel, no sítio dela e cortada como a página pede.
    pub fn photo(&self, press: &mut Press, photo: Photo, item: &Item, node: usize, y: i32) {
        let (fit, corners, _) = self.page.frame_of(item, node);
        let (w, h) = (item.w as f32, item.h as f32);
        let (real_w, real_h) = (photo.width as f32, photo.height as f32);
        let scale = match fit {
            css::look::Fit::Fill => (w / real_w, h / real_h),
            css::look::Fit::Cover => [(w / real_w).max(h / real_h); 2].into(),
            css::look::Fit::Contain => [(w / real_w).min(h / real_h); 2].into(),
            css::look::Fit::None => (FINE as f32, FINE as f32),
        };
        let (wide, tall) = (real_w * scale.0, real_h * scale.1);
        let place = [item.x as f32 + (w - wide) / 2.0, y as f32 + (h - tall) / 2.0, wide, tall];
        let own = Round::new(Area { x: item.x, y, w: item.w, h: item.h }, corners);
        if own.is_square() && wide <= w + 0.5 && tall <= h + 0.5 {
            return press.show(photo, place);
        }
        press.open(&[press::Cut::Round(own)], Matrix::SAME, 1.0, css::veil::Blend::Normal);
        press.show(photo, place);
        press.close();
    }
}

impl Browser {
    /// Guarda a página que se vê num PDF com este nome, ou com o título dela, e diz onde ficou e
    /// quantas folhas tem. É sempre na mesma pasta, a única em que o navegador pode escrever.
    pub fn print(&mut self, name: Option<&str>) -> Result<(String, usize), String> {
        let _ = system::make_folder(DOWNLOADS);
        let name = named(name.map_or(&self.page.title[..], |name| name.strip_suffix(".pdf").unwrap_or(name)));
        let mut names = core::iter::once(format!("{DOWNLOADS}/{name}.pdf")).chain((2..100).map(|number| format!("{DOWNLOADS}/{name}-{number}.pdf")));
        let path = names.find(|path| system::read_file(path).is_err()).ok_or("já há ficheiros a mais com este nome")?;
        self.say("A preparar as folhas...");
        while !self.page.waiting.is_empty() {
            let left = self.page.waiting.len();
            self.load_picture();
            if self.page.waiting.len() >= left {
                break;
            }
        }
        // Tudo o que é da janela fica guardado, e volta no fim.
        let content = |size: f32| ((size - 2.0 * MARGIN) / SCALE) as i32;
        self.paper = Some(css::View { width: content(SHEET.0), height: content(SHEET.1), size: 16 * FINE, is_paper: true });
        let pictures = core::mem::take(&mut self.page.pictures);
        let drawn = core::mem::take(&mut self.page.drawn);
        let (dots, scroll) = (core::mem::take(&mut self.page.dots), core::mem::take(&mut self.page.scroll));
        let result = self.pressed();
        self.paper = None;
        (self.page.pictures, self.page.drawn, self.page.dots, self.page.scroll) = (pictures, drawn, dots, scroll);
        self.page.easels.values().for_each(|easel| easel.borrow_mut().is_wet = true);
        self.page.ready = Ready::default();
        self.status.clear();
        self.lay();
        self.scroll_by(0);
        self.is_old = true;
        let (file, sheets) = result?;
        system::write_file(&path, &file).map_err(|_| "o PDF não cabe no disco")?;
        Ok((path, sheets))
    }

    /// O mesmo, a pedido da pessoa: no fim, abre-se no Leitor.
    pub fn print_and_show(&mut self) {
        self.status = match self.print(None) {
            Ok((path, sheets)) => {
                let told = saved(&path, sheets);
                match &mut self.pending {
                    // Quem deu a ordem no terminal lá continua.
                    Some(pending) => pending.saved.clone_from(&told),
                    None => _ = system::open(&path),
                }
                told
            }
            Err(reason) => format!("Não deu para guardar: {reason}."),
        };
    }

    fn say(&self, text: &str) {
        // Sempre do mesmo tamanho, para não ficar nada do que lá estava antes.
        draw_status(&self.window, &format!("{text:<24}"));
        self.window.show();
    }

    /// O ficheiro, com a página já guardada à parte.
    fn pressed(&mut self) -> Result<(Vec<u8>, usize), String> {
        let view = self.view();
        let mut page = core::mem::replace(&mut self.page, Page::new(Place::Home, Document::parse("")));
        self.load_sheets(&mut page);
        self.page = page;
        self.lay();
        while let Some(address) = self.page.waiting_backdrops.front().cloned() {
            self.load_backdrop();
            if self.page.waiting_backdrops.front() == Some(&address) {
                break;
            }
        }
        // O que não cabe na largura encolhe até caber.
        let width = folds::reach(&self.page.layout).clamp(view.width, view.width * 2);
        let fit = view.width as f32 / width as f32;
        let tall = (view.height as f32 / fit) as i32;
        let paper = Paper { width: SHEET.0, height: SHEET.1, margin: (MARGIN, MARGIN), scale: SCALE * fit };
        let mut desk = Desk::new(Press::new(paper), (width, tall));
        self.load_photos(&mut desk);
        let page = &self.page;
        let slices = folds::folds(&page.document, &page.layout, tall);
        let count = slices.len();
        if count > MAX_SHEETS {
            return Err(format!("a página é comprida demais: dava {count} folhas"));
        }
        let sheet_of = |y: i32| {
            let sheet = slices.partition_point(|slice| slice.top <= y).max(1) - 1;
            (sheet, (y - slices[sheet].top + slices[sheet].lead()).max(0) as f32)
        };
        let links: Vec<(Area, Target)> = folds::links(&page.document, &page.layout).into_iter().filter_map(|(area, link)| {
            let (_, name) = link.split_once('#').unwrap_or((&link, ""));
            let target = match page.join(&link) {
                _ if link.starts_with('#') => None,
                Some(place) if place == page.place && !name.is_empty() => None,
                Some(Place::Web(_)) => Some(Target::Web(page.join(&link)?.show() + &link[link.len() - if name.is_empty() { 0 } else { name.len() + 1 }..])),
                _ if ["mailto:", "tel:"].iter().any(|start| link.starts_with(start)) => Some(Target::Web(link.clone())),
                _ => return None,
            };
            let target = target.or_else(|| {
                let (sheet, y) = sheet_of(self.mark(name)?);
                Some(Target::Sheet(sheet, y))
            })?;
            Some((area, target))
        }).collect();
        let chapters: Vec<Chapter> = folds::titles(&page.document, &page.layout).into_iter().map(|(depth, name, y)| {
            let (sheet, y) = sheet_of(y);
            Chapter { depth, name, sheet, y }
        }).collect();
        // Uma página que não pede cor nenhuma escreve-se em papel branco.
        let color = if page.styles.is_dressed { page.layout.paper } else { 0xff_ffff };
        let (line, search) = (Line::with_text(""), Search::default());
        let entry = Entry::default();
        for (sheet, slice) in slices.iter().enumerate() {
            let (lead, h) = (slice.lead(), slice.bottom - slice.top);
            if count > 1 {
                self.say(&format!("Folha {} de {count}...", sheet + 1));
            }
            desk.press.borrow_mut().start(color, (width, lead + h), slice.rise);
            // Primeiro o cabeçalho que se repete, se houver, e depois o que é desta folha.
            let parts = slice.head.map(|(top, _)| (top, Area { x: 0, y: 0, w: width, h: lead }));
            for (top, view) in parts.into_iter().chain([(slice.top - lead, Area { x: 0, y: lead - slice.rise, w: width, h: h + slice.rise })]) {
                // A conta da altura é a mesma da janela: o que está em `top` fica no cimo da folha.
                self.page.scroll = top + BAR;
                let painter = Painter { window: Board::paper(&self.window, &desk), page: &self.page, focus: Focus::Page, line: &line, search: &search, selection: None, shows_numbers: false, glow: None, hover: None, active: None, entry: &entry };
                painter.run(&self.page.layout.order, 0, view, false);
            }
            let own = links.iter().filter_map(|(area, target)| {
                let seen = area.meet(Area { x: 0, y: slice.top, w: width, h });
                (seen.w > 0 && seen.h > 0).then(|| (Area { y: seen.y - slice.top + lead, ..seen }, target.clone()))
            });
            desk.press.borrow_mut().end(own.collect());
        }
        Ok((desk.press.into_inner().finish(&self.page.title, &chapters), count))
    }

    fn is_veiled(&self, node: usize) -> bool {
        let mut around = core::iter::successors(Some(node), |node| self.page.document.nodes[*node].parent);
        around.any(|node| self.page.layout.looks.get(node).and_then(Option::as_ref).is_some_and(|look| look.veil.is_some()))
    }

    /// As fotografias da página, outra vez de onde vieram: as que se veem estão no tamanho da
    /// janela.
    fn load_photos(&mut self, desk: &mut Desk) {
        let view = self.view();
        let known: Vec<usize> = self.page.layout.items.iter().filter_map(|item| if let Kind::Picture(node) = item.kind { Some(node) } else { None }).collect();
        for (place, mut nodes) in pictures_of(&self.page, &view) {
            nodes.retain(|node| known.contains(node));
            if nodes.is_empty() {
                continue;
            }
            let data = match &place {
                Place::File(path) => system::read_file(path).ok(),
                Place::Web(url) => self.ask(url.clone(), None, Errand::Shy).ok().map(|(_, response)| response.body),
                Place::Data(link) => page::unpack(link),
                Place::Home | Place::Internal(_) | Place::Vibe(_) => None,
            };
            let Some(data) = data else { continue };
            // Com filtros ou máscaras pinta-se à parte, e isso é com os pontos dela.
            let (veiled, plain): (Vec<usize>, Vec<usize>) = nodes.into_iter().partition(|node| self.is_veiled(*node));
            if data.len() <= MAX_PHOTO && !plain.is_empty() {
                if let Some(photo) = desk.press.get_mut().jpeg(&data) {
                    desk.photos.extend(plain.iter().map(|node| (*node, photo)));
                    if veiled.is_empty() {
                        continue;
                    }
                }
            }
            // As outras passam uma a uma, já no tamanho do papel, para não encherem a memória.
            let Some(picture) = Image::read(&data, MAX_DOTS) else { continue };
            for item in &self.page.layout.items {
                let Some(node) = veiled.iter().chain(&plain).find(|node| item.kind == Kind::Picture(**node)) else { continue };
                if desk.photos.contains_key(node) || item.w <= 0 || item.h <= 0 || item.w.saturating_mul(item.h) > MAX_DOTS as i32 {
                    continue;
                }
                let (fit, corners, is_blocky) = self.page.frame_of(item, *node);
                let shown = picture.fitted((item.w, item.h), fit, corners, FINE as f32, is_blocky);
                if veiled.contains(node) {
                    self.page.pictures.insert(*node, Rc::new(shown));
                } else {
                    let photo = desk.press.get_mut().photo(shown.width, &shown.pixels);
                    desk.photos.insert(*node, photo);
                }
            }
        }
    }
}
