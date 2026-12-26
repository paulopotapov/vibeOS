//! O som que os programas das páginas fazem tem de ser o que o Chromium faz com os mesmos
//! programas: `cenas.f32` são as amostras que ele deu, uma em cada 53.

use crate::audio::Sound;
use crate::js::value::Value;
use crate::scripts::{with_room, Page};

const SCENES: &str = include_str!("paginas/som/cenas.js");
const EVERY: usize = 53;

fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect()
}

fn look(page: &mut Page, text: &str) -> Value {
    page.machine.eval("teste", text).unwrap_or(Value::Undefined)
}

#[test]
fn sounds_are_the_ones_chromium_makes() {
    with_room(|| {
        let mut page = Page::open(&format!("<script>{SCENES}; const made = {{}}; (async () => {{ for (const name of Object.keys(SCENES)) made[name] = await render(name); }})();</script>"), 1 << 20);
        page.wait(2000.0);
        assert_eq!(page.said, Vec::<String>::new());
        let names = look(&mut page, "Object.keys(SCENES)");
        let names: Vec<String> = page.machine.items(&names).unwrap_or_default().iter().map(|name| page.machine.preview(name).trim_matches(['"', '\'']).to_string()).collect();
        let theirs = floats(include_bytes!("paginas/som/cenas.f32"));
        let mut theirs = theirs.chunks(9600usize.div_ceil(EVERY));
        let mut wrong = Vec::new();
        for name in names {
            for side in 0..2 {
                let ours = look(&mut page, &format!("made.{name}[{side}]"));
                let ours = floats(&page.machine.read_bytes(&ours).unwrap());
                if let Ok(folder) = std::env::var("SOM") {
                    std::fs::write(format!("{folder}/{name}.{side}"), ours.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
                }
                let far = ours.iter().step_by(EVERY).zip(theirs.next().unwrap_or(&[])).map(|(ours, theirs)| (ours - theirs).abs()).fold(0.0, f32::max);
                // O Chromium faz contas menos certas do que as nossas com atrasos que mudam a meio.
                let most = if name == "slide" { 0.02 } else { 0.004 };
                if far > most {
                    wrong.push(format!("{name}.{side}: {far}"));
                }
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
    });
}

/// O que o Chromium tira de cada ficheiro: quantas amostras, quantos lados, e uma em cada 53.
#[test]
fn mp3_files_open_as_in_chromium() {
    for name in ["8000_1_24", "22050_2_96", "44100_2_64", "48000_1_192", "etiqueta"] {
        let read = |kind: &str| std::fs::read(format!("tests/paginas/som/{name}.{kind}")).unwrap();
        let (sides, theirs) = (Sound::read(&read("mp3")).unwrap().open(), floats(&read("f32")));
        assert_eq!([sides[0].len() as f32, sides.len() as f32], theirs[..2], "{name}");
        let ours = sides.iter().flat_map(|side| side.iter().step_by(EVERY));
        let far = ours.zip(&theirs[2..]).map(|(ours, theirs)| (ours - theirs).abs()).fold(0.0, f32::max);
        assert!(far < 1e-4, "{name}: {far}");
    }
}

/// Um ficheiro estragado ou cortado nunca deita nada abaixo.
#[test]
fn broken_songs_are_harmless() {
    let song = include_bytes!("paginas/som/8000_1_24.mp3");
    let mut luck = 7u32;
    let mut next = || {
        luck = luck.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (luck >> 8) as usize
    };
    for round in 0..300 {
        let mut bad = song[..if round % 3 == 0 { next() % song.len() } else { song.len() }].to_vec();
        for _ in 0..next() % 40 {
            let at = next() % bad.len().max(1);
            if let Some(byte) = bad.get_mut(at) {
                *byte = next() as u8;
            }
        }
        if let Some(sound) = Sound::read(&bad) {
            assert!(sound.open().iter().flatten().all(|value| value.is_finite()));
        }
    }
}

/// Um som que volta a entrar numa demora ouve-se outra vez, sempre à mesma distância.
#[test]
fn echoes_come_back_on_time() {
    with_room(|| {
        let source = r#"<script>
            const mesa = new OfflineAudioContext(1, 9600, 48000);
            const toque = new AudioBufferSourceNode(mesa, { buffer: new AudioBuffer({ length: 1, sampleRate: 48000 }) });
            toque.buffer.getChannelData(0)[0] = 1;
            const demora = new DelayNode(mesa, { delayTime: 0.05 }), volta = new GainNode(mesa, { gain: 0.5 });
            toque.connect(demora).connect(volta).connect(demora);
            demora.connect(mesa.destination);
            toque.start();
            mesa.startRendering().then((som) => som.getChannelData(0).forEach((valor, onde) => { if (Math.abs(valor) > 0.01) console.log(onde, valor.toFixed(3)); }));
        </script>"#;
        let mut page = Page::open(source, 1 << 20);
        page.wait(100.0);
        assert_eq!(page.said, ["2400 1.000", "4800 0.500", "7200 0.250"]);
    });
}
