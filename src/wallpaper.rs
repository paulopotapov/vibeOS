//! O fundo do ambiente de trabalho: um dos que vêm com o sistema, ou uma imagem.

use alloc::string::{String, ToString};

use crate::canvas::{Canvas, Color, Rect};
use crate::{apps, settings};

const SETTING: &str = "fundo";

/// Um gradiente com luzes suaves. Tudo em milésimos: os sítios, do tamanho do ecrã; os
/// raios, da altura dele.
pub struct Scene {
    pub name: &'static str,
    top: Color,
    bottom: Color,
    lights: [Light; 3],
}

struct Light {
    x: i32,
    y: i32,
    radius: i32,
    color: Color,
    strength: i64,
}

const fn light(x: i32, y: i32, radius: i32, color: Color, strength: i64) -> Light {
    Light { x, y, radius, color, strength }
}

pub const SCENES: [Scene; 6] = [
    Scene {
        name: "Noite",
        top: 0x151726,
        bottom: 0x1d1b33,
        lights: [light(200, 250, 667, 0x5a3fd6, 105), light(800, 750, 750, 0x0f7fa8, 95), light(600, 167, 500, 0xb8407f, 60)],
    },
    Scene {
        name: "Mar",
        top: 0x0b2a44,
        bottom: 0x06182c,
        lights: [light(500, 0, 900, 0x2fa7d6, 130), light(150, 900, 700, 0x0f8f8c, 110), light(900, 700, 600, 0x2b5fd0, 90)],
    },
    Scene {
        name: "Poente",
        top: 0x3a1f52,
        bottom: 0xb4513f,
        lights: [light(700, 800, 700, 0xffb35c, 190), light(200, 500, 800, 0xd0436f, 110), light(900, 100, 600, 0x4a2f8f, 130)],
    },
    Scene {
        name: "Floresta",
        top: 0x10241c,
        bottom: 0x0c1a18,
        lights: [light(250, 200, 700, 0x3f9d5b, 120), light(800, 850, 750, 0x1f6f63, 130), light(650, 250, 500, 0xb9c94a, 50)],
    },
    Scene {
        name: "Grafite",
        top: 0x23252d,
        bottom: 0x16171c,
        lights: [light(300, 200, 800, 0x4b4f5e, 110), light(850, 800, 700, 0x2f3340, 130), light(600, 500, 400, 0x3a3d49, 80)],
    },
    Scene {
        name: "Aurora",
        top: 0x0d1330,
        bottom: 0x0a2030,
        lights: [light(350, 350, 600, 0x34d6a0, 130), light(700, 250, 600, 0x5a6cf0, 130), light(150, 150, 450, 0xb04fd8, 100)],
    },
];

impl Scene {
    /// As contas têm mais finura do que as cores do ecrã, e a sobra espalha-se pelos pontos
    /// vizinhos: assim não se veem degraus entre uma cor e a seguinte.
    pub fn paint(&self, canvas: &mut Canvas, area: Rect) {
        const SPREAD: [[u32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
        let channels = |color: u32| [color >> 16 & 255, color >> 8 & 255, color & 255].map(|value| value << 8);
        let mix = |from: [u32; 3], to: [u32; 3], share: u32| [0, 1, 2].map(|index| (from[index] * (65_536 - share) >> 16) + (to[index] * share >> 16));
        canvas.paint(area, |x, y| {
            let (x, y) = (x - area.x, y - area.y);
            let mut color = mix(channels(self.top), channels(self.bottom), (y * 65_535 / area.h) as u32);
            for light in &self.lights {
                let (from_x, from_y) = (i64::from(x - light.x * area.w / 1000), i64::from(y - light.y * area.h / 1000));
                let limit = i64::from(light.radius * area.h / 1000).pow(2).max(1);
                let near = (limit - from_x * from_x - from_y * from_y).max(0) * 256 / limit;
                if near > 0 {
                    color = mix(color, channels(light.color), (near * near * light.strength >> 8) as u32);
                }
            }
            let extra = SPREAD[y as usize % 4][x as usize % 4] * 16;
            color.into_iter().fold(0, |all, value| all << 8 | (value + extra >> 8).min(255))
        });
    }
}

pub fn is_scene(name: &str) -> bool {
    find(name).is_some()
}

/// O que está escolhido: o nome de um dos de cima, ou de um ficheiro.
pub fn chosen() -> String {
    settings::get(SETTING).unwrap_or_else(|| SCENES[0].name.to_string())
}

fn find(name: &str) -> Option<&'static Scene> {
    SCENES.iter().find(|scene| scene.name.to_lowercase() == name.to_lowercase())
}

pub fn choose(name: &str) -> Result<(), crate::fs::Error> {
    settings::set(SETTING, find(name).map_or(name, |scene| scene.name))
}

/// Pinta o fundo com este nome, ou diz porque não consegue.
pub fn make(name: &str, bounds: Rect) -> Result<Canvas, &'static str> {
    if let Some(scene) = find(name) {
        let mut canvas = Canvas::new(bounds.w, bounds.h);
        scene.paint(&mut canvas, bounds);
        return Ok(canvas);
    }
    let (picture, _) = apps::read_picture(name)?;
    let size = picture.bounds();
    // Ocupa o ecrã todo: o que sobrar de um dos lados corta-se por igual.
    let (mut width, mut height) = (bounds.w, size.h * bounds.w / size.w);
    if height < bounds.h {
        (width, height) = (size.w * bounds.h / size.h, bounds.h);
    }
    if width > 8 * bounds.w || height > 8 * bounds.h {
        return Err("esta imagem é estreita demais para fundo");
    }
    let (skip_x, skip_y) = ((width - bounds.w) / 2, (height - bounds.h) / 2);
    let mut canvas = Canvas::new(bounds.w, bounds.h);
    let pixels = picture.pixels();
    // Cada ponto do ecrã é a média dos da imagem que lhe calham, no máximo 4 por 4.
    let span = |at: i32, new: i32, old: i32| {
        let start = (i64::from(at) * i64::from(old) / i64::from(new)) as i32;
        let end = ((i64::from(at) + 1) * i64::from(old)).div_euclid(i64::from(new)) as i32;
        (start, (end - start).clamp(1, old - start))
    };
    canvas.paint(bounds, |x, y| {
        let (left, across) = span(x + skip_x, width, size.w);
        let (top, down) = span(y + skip_y, height, size.h);
        let (step_x, step_y) = ((across as usize).div_ceil(4), (down as usize).div_ceil(4));
        let (mut sum, mut count) = ([0; 3], 0);
        for row in (top..top + down).step_by(step_y) {
            for column in (left..left + across).step_by(step_x) {
                let dot = pixels[(row * size.w + column) as usize];
                sum = [sum[0] + (dot >> 16 & 255), sum[1] + (dot >> 8 & 255), sum[2] + (dot & 255)];
                count += 1;
            }
        }
        sum.iter().fold(0, |color, sum| color << 8 | sum / count)
    });
    Ok(canvas)
}
