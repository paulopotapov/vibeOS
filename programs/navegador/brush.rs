//! Liga o cavalete (`easel`) aos programas das páginas: cada coisa que se pode pedir ao
//! `getContext("2d")` é uma função daqui. O pouco que é mais fácil em JavaScript está em
//! `dom/canvas.js`.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::any::Any;
use core::cell::RefCell;

use super::css::look::{Cap, Join};
use super::dom::{node_of, world, wrap};
use super::easel::{self, Color, Easel, Fade, Path, Pattern, State, Step, Way, ALIGNS, BASES, MODES};
use super::js::library::Methods;
use super::js::machine::{Call, Machine};
use super::js::value::*;
use super::picture::Picture;
use super::picture_writer;
use super::shapes::{Matrix, TURN};

pub type Canvas = Rc<RefCell<Easel>>;
/// Uma propriedade: o nome, como se lê e como se escreve.
type Property = (&'static str, Native, Native);

/// O que está dentro de um destes objetos, se for da espécie que se quer.
pub fn held<T: Any>(machine: &Machine, value: &Value) -> Option<Rc<T>> {
    match &machine.heap[value.object()?].class {
        Class::Held(inside) => inside.clone().downcast().ok(),
        _ => None,
    }
}

pub fn hold<T: Any>(machine: &mut Machine, inside: T, parent: Ref) -> Value {
    machine.add(Class::Held(Rc::new(inside)), parent).into()
}

/// De quem herdam os objetos novos: os programas dizem-no uma vez, no princípio.
fn parent(machine: &mut Machine, name: &str) -> Ref {
    let known = machine.known[0];
    world(machine).parent(name).unwrap_or(known)
}

/// Um erro dos que só as páginas têm.
fn failure(machine: &mut Machine, name: &str, text: &str) -> Value {
    let make = parent(machine, "easel.failure");
    machine.call(&make.into(), &Value::Undefined, &[name.into(), text.into()]).unwrap_or_else(|thrown| thrown)
}

/// O cavalete em que se pediu isto.
fn this(machine: &mut Machine, call: &Call) -> Answer<Canvas> {
    let value = machine.this(call);
    match held::<Canvas>(machine, &value) {
        Some(canvas) => Ok((*canvas).clone()),
        None => Err(machine.type_error("Illegal invocation")),
    }
}

/// Os primeiros números do pedido. Nada, se algum deles não prestar: nesse caso não se faz nada.
fn floats<const N: usize>(machine: &mut Machine, call: &Call) -> Answer<Option<[f32; N]>> {
    floats_from(machine, call, 0)
}

fn floats_from<const N: usize>(machine: &mut Machine, call: &Call, start: usize) -> Answer<Option<[f32; N]>> {
    let mut out = [0.0; N];
    let mut is_good = true;
    for (at, out) in out.iter_mut().enumerate() {
        let value = machine.number_argument(call, start + at)?;
        is_good &= value.is_finite();
        *out = value.clamp(-1.0e9, 1.0e9) as f32;
    }
    Ok(is_good.then_some(out))
}

/// Muda o pincel, se os números prestarem.
fn change<const N: usize>(machine: &mut Machine, call: &Call, work: impl FnOnce(&mut Easel, [f32; N])) -> Answer {
    let canvas = this(machine, call)?;
    if let Some(numbers) = floats(machine, call)? {
        work(&mut canvas.borrow_mut(), numbers);
    }
    Ok(Value::Undefined)
}

/// O mesmo, para o que deixa tinta na folha.
fn paint<const N: usize>(machine: &mut Machine, call: &Call, work: impl FnOnce(&mut Easel, [f32; N])) -> Answer {
    world(machine).is_wet = true;
    change(machine, call, work)
}

/// Mais um passo no caminho que se anda a fazer, ou num `Path2D`.
fn step<const N: usize>(machine: &mut Machine, call: &Call, make: impl FnOnce([f32; N]) -> Step) -> Answer {
    let Some(numbers) = floats(machine, call)? else { return Ok(Value::Undefined) };
    add(machine, call, make(numbers))
}

fn add(machine: &mut Machine, call: &Call, step: Step) -> Answer {
    let value = machine.this(call);
    if let Some(path) = held::<Path>(machine, &value) {
        path.borrow_mut().push(step);
    } else {
        this(machine, call)?.borrow_mut().step(&step);
    }
    Ok(Value::Undefined)
}

/// Um caminho dado em vez do que se anda a fazer, e onde continuam os outros argumentos.
fn path(machine: &Machine, call: &Call) -> (Option<Path>, usize) {
    match held::<Path>(machine, &machine.argument(call, 0)) {
        Some(path) => ((Some((*path).clone())), 1),
        None => (None, 0),
    }
}

fn is_even_odd(machine: &mut Machine, call: &Call, at: usize) -> Answer<bool> {
    Ok(matches!(machine.argument(call, at), Value::Text(_)) && machine.text_argument(call, at)?.show() == "evenodd")
}

/// `transform(a, b, c, d, e, f)`, ou um objeto com esses nomes.
fn matrix(machine: &mut Machine, call: &Call) -> Answer<Option<Matrix>> {
    let Value::Object(object) = machine.argument(call, 0) else {
        return Ok(if call.count == 0 { Some(Matrix::SAME) } else { floats(machine, call)?.map(Matrix) });
    };
    let mut out = Matrix::SAME;
    for (name, out) in ["a", "b", "c", "d", "e", "f"].into_iter().zip(&mut out.0) {
        let value = machine.get_named(object, name)?;
        if !matches!(value, Value::Undefined) {
            *out = machine.to_number(&value)? as f32;
        }
    }
    Ok(out.0.iter().all(|value| value.is_finite()).then_some(out))
}

/// Uma imagem da página, ou a folha de um cavalete.
enum Source {
    Picture(Rc<Picture>),
    Canvas(Canvas),
}

impl Source {
    /// Faz algo com os pontos, a largura e a altura.
    fn with<T>(&self, work: impl FnOnce(&[u32], usize, usize) -> T) -> T {
        match self {
            Source::Picture(picture) => work(&picture.pixels, picture.width, picture.height),
            Source::Canvas(canvas) => {
                let canvas = canvas.borrow();
                work(&canvas.dots, canvas.width, canvas.height)
            }
        }
    }
}

/// O que se quer desenhar. Nada, se for uma imagem que ainda não chegou.
fn source(machine: &mut Machine, value: &Value) -> Answer<Option<Source>> {
    let Some(node) = node_of(machine, value) else {
        return Err(machine.type_error("The provided value is not of type '(CSSImageValue or HTMLImageElement or HTMLCanvasElement)'"));
    };
    let page = world(machine);
    let canvas = page.easels.get(&node).cloned().map(Source::Canvas);
    Ok(canvas.or_else(|| page.originals.get(&node).cloned().map(Source::Picture)))
}

fn draw(machine: &mut Machine, call: &Call) -> Answer {
    let canvas = this(machine, call)?;
    let Some(mut source) = source(machine, &machine.argument(call, 0))? else { return Ok(Value::Undefined) };
    // Uma folha desenhada em si mesma: desenha-se como estava antes.
    if matches!(&source, Source::Canvas(other) if Rc::ptr_eq(other, &canvas)) {
        source = source.with(|dots, width, height| Source::Picture(Rc::new(Picture { width, height, pixels: dots.to_vec() })));
    }
    let (wide, tall) = source.with(|_, width, height| (width as f32, height as f32));
    let places = match call.count {
        9.. => floats_from::<8>(machine, call, 1)?.map(|[sx, sy, sw, sh, x, y, w, h]| ([sx, sy, sw, sh], [x, y, w, h])),
        5.. => floats_from::<4>(machine, call, 1)?.map(|to| ([0.0, 0.0, wide, tall], to)),
        3.. => floats_from::<2>(machine, call, 1)?.map(|[x, y]| ([0.0, 0.0, wide, tall], [x, y, wide, tall])),
        _ => return Err(machine.type_error("Failed to execute 'drawImage' on 'CanvasRenderingContext2D': parameters are missing")),
    };
    world(machine).is_wet = true;
    if let Some((from, to)) = places {
        source.with(|dots, width, height| canvas.borrow_mut().draw(dots, (width, height), from, to));
    }
    Ok(Value::Undefined)
}

/// Vê se as letras que o pincel quer são das que a página trouxe. As que ainda não chegaram
/// ficam pedidas.
fn find_letters(machine: &mut Machine, canvas: &Canvas) {
    let letters = &mut canvas.borrow_mut().now.letters;
    letters.hand = world(machine).styles.book.hand(&letters.families, letters.weight, letters.is_slanted);
}

fn write(machine: &mut Machine, call: &Call, is_stroke: bool) -> Answer {
    // Uma linha é uma linha: o que a partia passa a espaço.
    let text = machine.text_argument(call, 0)?.show().replace(['\n', '\r', '\t', '\u{c}'], " ");
    let widest = if call.count > 3 && !matches!(machine.argument(call, 3), Value::Undefined) { Some(machine.number_argument(call, 3)? as f32) } else { None };
    let canvas = this(machine, call)?;
    find_letters(machine, &canvas);
    if let Some([x, y]) = floats_from(machine, call, 1)? {
        world(machine).is_wet = true;
        canvas.borrow_mut().write(&text, (x, y), widest, is_stroke);
    }
    Ok(Value::Undefined)
}

fn color(machine: &mut Machine, color: &Color) -> Value {
    match color {
        Color::Plain(color) => easel::show(*color)[..].into(),
        Color::Fade(fade) => {
            let parent = parent(machine, "easel.fade");
            hold(machine, fade.clone(), parent)
        }
        Color::Pattern(pattern) => {
            let parent = parent(machine, "easel.pattern");
            hold(machine, pattern.clone(), parent)
        }
    }
}

/// A cor, a mudança de cor ou a imagem que se quer usar. Nada se não se perceber: fica a que estava.
fn new_color(machine: &mut Machine, call: &Call) -> Answer<Option<Color>> {
    let value = machine.argument(call, 0);
    if let Some(fade) = held::<Rc<RefCell<Fade>>>(machine, &value) {
        return Ok(Some(Color::Fade((*fade).clone())));
    }
    if let Some(pattern) = held::<Rc<RefCell<Pattern>>>(machine, &value) {
        return Ok(Some(Color::Pattern((*pattern).clone())));
    }
    Ok(easel::color(&machine.text_argument(call, 0)?.show()).map(Color::Plain))
}

fn read<T: Into<Value>>(machine: &mut Machine, call: &Call, get: impl FnOnce(&State) -> T) -> Answer {
    let canvas = this(machine, call)?;
    let value = get(&canvas.borrow().now).into();
    Ok(value)
}

/// Muda um número do pincel. O que não prestar fica como estava.
fn set(machine: &mut Machine, call: &Call, work: impl FnOnce(&mut State, f32)) -> Answer {
    change(machine, call, |easel, [value]| work(&mut easel.now, value))
}

/// Escolhe um nome de entre alguns.
fn choose<T: Copy>(machine: &mut Machine, call: &Call, names: &[(&'static str, T)], work: impl FnOnce(&mut State, (&'static str, T))) -> Answer {
    let text = machine.text_argument(call, 0)?.show();
    let canvas = this(machine, call)?;
    if let Some(found) = names.iter().find(|(name, _)| *name == text) {
        work(&mut canvas.borrow_mut().now, *found);
    }
    Ok(Value::Undefined)
}

const CAPS: [(&str, Cap); 3] = [("butt", Cap::Flat), ("round", Cap::Round), ("square", Cap::Square)];
const JOINS: [(&str, Join); 3] = [("miter", Join::Miter), ("round", Join::Round), ("bevel", Join::Bevel)];

fn name_of<T: PartialEq>(names: &[(&'static str, T)], value: T) -> &'static str {
    names.iter().find(|(_, other)| *other == value).map_or("", |found| found.0)
}

/// `value` como os programas o escreveram: 0.1 é 0.1, e não o mais perto que cabe em metade.
fn number(value: f32) -> f64 {
    alloc::format!("{value}").parse().unwrap_or(0.0)
}

const PROPERTIES: &[Property] = &[
    (
        "fillStyle",
        |machine, call| {
            let now = this(machine, call)?.borrow().now.fill.clone();
            Ok(color(machine, &now))
        },
        |machine, call| {
            let (new, canvas) = (new_color(machine, call)?, this(machine, call)?);
            new.into_iter().for_each(|new| canvas.borrow_mut().now.fill = new);
            Ok(Value::Undefined)
        },
    ),
    (
        "strokeStyle",
        |machine, call| {
            let now = this(machine, call)?.borrow().now.stroke.clone();
            Ok(color(machine, &now))
        },
        |machine, call| {
            let (new, canvas) = (new_color(machine, call)?, this(machine, call)?);
            new.into_iter().for_each(|new| canvas.borrow_mut().now.stroke = new);
            Ok(Value::Undefined)
        },
    ),
    ("lineWidth", |machine, call| read(machine, call, |now| number(now.width)), |machine, call| {
        set(machine, call, |now, value| now.width = if value > 0.0 { value } else { now.width })
    }),
    ("miterLimit", |machine, call| read(machine, call, |now| number(now.miter)), |machine, call| {
        set(machine, call, |now, value| now.miter = if value > 0.0 { value } else { now.miter })
    }),
    ("lineDashOffset", |machine, call| read(machine, call, |now| number(now.dash_start)), |machine, call| set(machine, call, |now, value| now.dash_start = value)),
    ("lineCap", |machine, call| read(machine, call, |now| name_of(&CAPS, now.cap)), |machine, call| choose(machine, call, &CAPS, |now, found| now.cap = found.1)),
    ("lineJoin", |machine, call| read(machine, call, |now| name_of(&JOINS, now.join)), |machine, call| choose(machine, call, &JOINS, |now, found| now.join = found.1)),
    ("globalAlpha", |machine, call| read(machine, call, |now| number(now.alpha)), |machine, call| {
        set(machine, call, |now, value| now.alpha = if (0.0..=1.0).contains(&value) { value } else { now.alpha })
    }),
    ("globalCompositeOperation", |machine, call| read(machine, call, |now| name_of(&MODES, now.mode)), |machine, call| {
        choose(machine, call, &MODES, |now, found| now.mode = found.1)
    }),
    ("shadowColor", |machine, call| read(machine, call, |now| easel::show(now.shadow)), |machine, call| {
        let (new, canvas) = (easel::color(&machine.text_argument(call, 0)?.show()), this(machine, call)?);
        new.into_iter().for_each(|new| canvas.borrow_mut().now.shadow = new);
        Ok(Value::Undefined)
    }),
    ("shadowBlur", |machine, call| read(machine, call, |now| number(now.blur)), |machine, call| {
        set(machine, call, |now, value| now.blur = if value >= 0.0 { value } else { now.blur })
    }),
    ("shadowOffsetX", |machine, call| read(machine, call, |now| number(now.shift.0)), |machine, call| set(machine, call, |now, value| now.shift.0 = value)),
    ("shadowOffsetY", |machine, call| read(machine, call, |now| number(now.shift.1)), |machine, call| set(machine, call, |now, value| now.shift.1 = value)),
    ("imageSmoothingEnabled", |machine, call| read(machine, call, |now| now.is_smooth), |machine, call| {
        let (is_smooth, canvas) = (machine.argument(call, 0).is_true(), this(machine, call)?);
        canvas.borrow_mut().now.is_smooth = is_smooth;
        Ok(Value::Undefined)
    }),
    (
        "font",
        |machine, call| {
            let name = this(machine, call)?.borrow().now.letters.name.clone();
            Ok(name[..].into())
        },
        |machine, call| {
            let (text, canvas) = (machine.text_argument(call, 0)?.show(), this(machine, call)?);
            canvas.borrow_mut().now.letters.read(&text);
            Ok(Value::Undefined)
        },
    ),
    ("textAlign", |machine, call| read(machine, call, |now| now.letters.align), |machine, call| {
        choose(machine, call, &ALIGNS, |now, found| now.letters.align = found.0)
    }),
    ("textBaseline", |machine, call| read(machine, call, |now| now.letters.base), |machine, call| {
        choose(machine, call, &BASES, |now, found| now.letters.base = found.0)
    }),
    (
        "letterSpacing",
        |machine, call| {
            let gap = this(machine, call)?.borrow().now.letters.gap;
            Ok(alloc::format!("{gap}px")[..].into())
        },
        |machine, call| {
            let (text, canvas) = (machine.text_argument(call, 0)?.show(), this(machine, call)?);
            if let Some(gap) = text.trim().strip_suffix("px").and_then(|gap| gap.parse::<f32>().ok()).filter(|gap| gap.is_finite()) {
                canvas.borrow_mut().now.letters.gap = gap;
            }
            Ok(Value::Undefined)
        },
    ),
];

/// Os passos de um caminho, que servem tanto ao cavalete como a um `Path2D`.
const STEPS: Methods<'static> = &[
    ("moveTo", 2, |machine, call| step(machine, call, |[x, y]| Step::Go((x, y)))),
    ("lineTo", 2, |machine, call| step(machine, call, |[x, y]| Step::Line((x, y)))),
    ("bezierCurveTo", 6, |machine, call| step(machine, call, |[a, b, c, d, x, y]| Step::Curve((a, b), (c, d), (x, y)))),
    ("quadraticCurveTo", 4, |machine, call| step(machine, call, |[a, b, x, y]| Step::Bend((a, b), (x, y)))),
    ("rect", 4, |machine, call| step(machine, call, |[x, y, w, h]| Step::Box((x, y), (w, h)))),
    ("closePath", 0, |machine, call| add(machine, call, Step::Close)),
    ("arc", 5, |machine, call| {
        let Some([x, y, radius, from, to]) = floats(machine, call)? else { return Ok(Value::Undefined) };
        check(machine, &[radius])?;
        let is_back = machine.argument(call, 5).is_true();
        add(machine, call, Step::Round((x, y), (radius, radius), 0.0, from, to, is_back))
    }),
    ("ellipse", 7, |machine, call| {
        let Some([x, y, rx, ry, turned, from, to]) = floats(machine, call)? else { return Ok(Value::Undefined) };
        check(machine, &[rx, ry])?;
        let is_back = machine.argument(call, 7).is_true();
        add(machine, call, Step::Round((x, y), (rx, ry), turned, from, to, is_back))
    }),
    ("arcTo", 5, |machine, call| {
        let Some([a, b, x, y, radius]) = floats(machine, call)? else { return Ok(Value::Undefined) };
        check(machine, &[radius])?;
        add(machine, call, Step::Corner((a, b), (x, y), radius))
    }),
    ("roundRect", 4, |machine, call| {
        let Some([x, y, w, h]) = floats(machine, call)? else { return Ok(Value::Undefined) };
        let radii = match machine.argument(call, 4) {
            Value::Undefined => Vec::from([Value::from(0.0)]),
            Value::Object(object) if matches!(machine.heap[object].class, Class::Array(_)) => machine.items(&object.into())?,
            one => Vec::from([one]),
        };
        let mut numbers = Vec::new();
        for radius in &radii {
            // Também se pode dar um ponto; aqui os cantos são sempre redondos por igual.
            let radius = if let Value::Object(point) = radius { machine.get_named(*point, "x")? } else { radius.clone() };
            numbers.push(machine.to_number(&radius)? as f32);
        }
        if !numbers.iter().all(|radius| radius.is_finite()) {
            return Ok(Value::Undefined);
        }
        if numbers.iter().any(|radius| *radius < 0.0) {
            return Err(machine.range_error("The radius provided is negative."));
        }
        let radii = match numbers[..] {
            [all] => [all; 4],
            [a, b] => [a, b, a, b],
            [a, b, c] => [a, b, c, b],
            [a, b, c, d] => [a, b, c, d],
            _ => return Err(machine.range_error("radii must be a list of one to four values")),
        };
        add(machine, call, Step::Soft((x, y), (w, h), radii))
    }),
];

/// Um raio não pode ser menos do que nada.
fn check(machine: &mut Machine, radii: &[f32]) -> Answer<()> {
    if radii.iter().any(|radius| *radius < 0.0) { Err(failure(machine, "IndexSizeError", "The radius provided is negative.")) } else { Ok(()) }
}

const METHODS: Methods<'static> = &[
    ("save", 0, |machine, call| change(machine, call, |easel, []| easel.save())),
    ("restore", 0, |machine, call| change(machine, call, |easel, []| easel.restore())),
    ("reset", 0, |machine, call| paint(machine, call, |easel, []| easel.reset(easel.width, easel.height))),
    ("beginPath", 0, |machine, call| change(machine, call, |easel, []| easel.begin())),
    ("translate", 2, |machine, call| change(machine, call, |easel, [x, y]| easel.turn(easel.now.matrix.with(Matrix([1.0, 0.0, 0.0, 1.0, x, y]))))),
    ("scale", 2, |machine, call| change(machine, call, |easel, [x, y]| easel.turn(easel.now.matrix.with(Matrix([x, 0.0, 0.0, y, 0.0, 0.0]))))),
    ("rotate", 1, |machine, call| {
        let angle = machine.number_argument(call, 0)?;
        change(machine, call, |easel, [_]| {
            let (sin, cos) = (super::maths::sin(angle) as f32, super::maths::cos(angle) as f32);
            easel.turn(easel.now.matrix.with(Matrix([cos, sin, -sin, cos, 0.0, 0.0])));
        })
    }),
    ("transform", 6, |machine, call| {
        let matrix = matrix(machine, call)?;
        change(machine, call, |easel, []| matrix.into_iter().for_each(|matrix| easel.turn(easel.now.matrix.with(matrix))))
    }),
    ("setTransform", 6, |machine, call| {
        let matrix = matrix(machine, call)?;
        change(machine, call, |easel, []| matrix.into_iter().for_each(|matrix| easel.turn(matrix)))
    }),
    ("resetTransform", 0, |machine, call| change(machine, call, |easel, []| easel.turn(Matrix::SAME))),
    ("fillRect", 4, |machine, call| paint(machine, call, |easel, [x, y, w, h]| easel.fill_rect((x, y), (w, h)))),
    ("strokeRect", 4, |machine, call| paint(machine, call, |easel, [x, y, w, h]| easel.stroke_rect((x, y), (w, h)))),
    ("clearRect", 4, |machine, call| paint(machine, call, |easel, [x, y, w, h]| easel.clear_rect((x, y), (w, h)))),
    ("fill", 0, |machine, call| {
        let (path, next) = path(machine, call);
        let is_even_odd = is_even_odd(machine, call, next)?;
        paint(machine, call, |easel, []| easel.fill(path.as_ref(), is_even_odd))
    }),
    ("stroke", 0, |machine, call| {
        let (path, _) = path(machine, call);
        paint(machine, call, |easel, []| easel.stroke(path.as_ref()))
    }),
    ("clip", 0, |machine, call| {
        let (path, next) = path(machine, call);
        let is_even_odd = is_even_odd(machine, call, next)?;
        change(machine, call, |easel, []| easel.clip(path.as_ref(), is_even_odd))
    }),
    ("isPointInPath", 2, |machine, call| {
        let (path, next) = path(machine, call);
        let (at, is_even_odd) = (floats_from::<2>(machine, call, next)?, is_even_odd(machine, call, next + 2)?);
        let canvas = this(machine, call)?;
        let is_in = at.is_some_and(|[x, y]| canvas.borrow().has(path.as_ref(), (x, y), is_even_odd, false));
        Ok(is_in.into())
    }),
    ("isPointInStroke", 2, |machine, call| {
        let (path, next) = path(machine, call);
        let at = floats_from::<2>(machine, call, next)?;
        let canvas = this(machine, call)?;
        let is_in = at.is_some_and(|[x, y]| canvas.borrow().has(path.as_ref(), (x, y), false, true));
        Ok(is_in.into())
    }),
    ("setLineDash", 1, |machine, call| {
        let mut dashes = Vec::new();
        for value in machine.items(&machine.argument(call, 0))? {
            dashes.push(machine.to_number(&value)? as f32);
        }
        if dashes.len() % 2 == 1 {
            dashes.extend_from_within(..);
        }
        change(machine, call, |easel, []| {
            if dashes.iter().all(|dash| dash.is_finite() && *dash >= 0.0) {
                easel.now.dashes = Rc::from(dashes);
            }
        })
    }),
    ("getLineDash", 0, |machine, call| {
        let dashes = this(machine, call)?.borrow().now.dashes.iter().map(|dash| number(*dash).into()).collect();
        Ok(machine.list(dashes).into())
    }),
    ("drawImage", 3, draw),
    ("fillText", 3, |machine, call| write(machine, call, false)),
    ("strokeText", 3, |machine, call| write(machine, call, true)),
    ("createLinearGradient", 4, |machine, call| {
        let numbers = floats(machine, call)?;
        fade(machine, numbers.map(|[x, y, tx, ty]| Way::Line((x, y), (tx, ty))))
    }),
    ("createRadialGradient", 6, |machine, call| {
        let numbers = floats(machine, call)?;
        check(machine, &numbers.map_or([0.0; 2], |all: [f32; 6]| [all[2], all[5]]))?;
        fade(machine, numbers.map(|[x, y, r, tx, ty, tr]| Way::Rings((x, y, r), (tx, ty, tr))))
    }),
    ("createConicGradient", 3, |machine, call| {
        let numbers = floats(machine, call)?;
        fade(machine, numbers.map(|[angle, x, y]| Way::Around(angle % TURN as f32, (x, y))))
    }),
    ("createPattern", 2, |machine, call| {
        let Some(source) = source(machine, &machine.argument(call, 0))? else { return Ok(Value::Null) };
        let repeats = match &machine.text_argument(call, 1)?.show()[..] {
            "repeat-x" => (true, false),
            "repeat-y" => (false, true),
            "no-repeat" => (false, false),
            _ => (true, true),
        };
        let pattern = source.with(|dots, width, height| Pattern { width, height, dots: dots.to_vec(), repeats, matrix: Matrix::SAME });
        let parent = parent(machine, "easel.pattern");
        Ok(hold(machine, Rc::new(RefCell::new(pattern)), parent))
    }),
];

fn fade(machine: &mut Machine, way: Option<Way>) -> Answer {
    let Some(way) = way else { return Err(machine.type_error("The provided double value is non-finite.")) };
    let parent = parent(machine, "easel.fade");
    Ok(hold(machine, Rc::new(RefCell::new(Fade { way, stops: Vec::new() })), parent))
}

const FADES: Methods<'static> = &[("addColorStop", 2, |machine, call| {
    let value = machine.this(call);
    let Some(fade) = held::<Rc<RefCell<Fade>>>(machine, &value) else { return Err(machine.type_error("Illegal invocation")) };
    let (at, text) = (machine.number_argument(call, 0)?, machine.text_argument(call, 1)?.show());
    if !(0.0..=1.0).contains(&at) {
        return Err(failure(machine, "IndexSizeError", "The offset provided is outside the range (0.0, 1.0)."));
    }
    let Some(color) = easel::color(&text) else {
        return Err(failure(machine, "SyntaxError", &alloc::format!("The value provided ('{text}') could not be parsed as a color.")));
    };
    fade.borrow_mut().add(at as f32, color);
    Ok(Value::Undefined)
})];

const PATTERNS: Methods<'static> = &[("setTransform", 1, |machine, call| {
    let value = machine.this(call);
    let Some(pattern) = held::<Rc<RefCell<Pattern>>>(machine, &value) else { return Err(machine.type_error("Illegal invocation")) };
    if let Some(matrix) = matrix(machine, call)? {
        pattern.borrow_mut().matrix = matrix;
    }
    Ok(Value::Undefined)
})];

const PATHS: Methods<'static> = &[("addPath", 1, |machine, call| {
    let value = machine.this(call);
    let (Some(path), Some(other)) = (held::<Path>(machine, &value), held::<Path>(machine, &machine.argument(call, 0))) else {
        return Err(machine.type_error("parameter 1 is not of type 'Path2D'"));
    };
    let mut onto = Matrix::SAME;
    if let Value::Object(object) = machine.argument(call, 1) {
        for (name, out) in ["a", "b", "c", "d", "e", "f"].into_iter().zip(&mut onto.0) {
            let value = machine.get_named(object, name)?;
            *out = machine.to_number(&value)? as f32;
        }
    }
    let steps = other.borrow().clone();
    path.borrow_mut().push(Step::Path(steps, onto));
    Ok(Value::Undefined)
})];

/// O que o `canvas.js` pede ao navegador.
pub const BRIDGE: Methods<'static> = &[
    // Diz de quem herdam os objetos de cada espécie, e dá-lhes o que sabem fazer.
    ("teach", 5, |machine, call| {
        for (at, name) in ["easel", "easel.path", "easel.fade", "easel.pattern", "easel.failure"].into_iter().enumerate() {
            let Value::Object(parent) = machine.argument(call, at) else { continue };
            machine.roots.push(parent.into());
            world(machine).set_parent(name, parent);
            let methods: &[Methods] = match at {
                0 => &[METHODS, STEPS],
                1 => &[PATHS, STEPS],
                2 => &[FADES],
                3 => &[PATTERNS],
                _ => &[],
            };
            methods.iter().for_each(|methods| machine.set_methods(parent, methods));
            for (name, get, set) in if at == 0 { PROPERTIES } else { &[] } {
                machine.set_property(parent, name, *get, *set);
            }
        }
        Ok(Value::Undefined)
    }),
    // O pincel do cavalete de um `<canvas>`.
    ("easel", 1, |machine, call| {
        let Some(node) = node_of(machine, &machine.argument(call, 0)) else { return Ok(Value::Null) };
        let (w, h) = sheet(machine, call, node)?;
        let page = world(machine);
        let canvas = page.easels.entry(node).or_insert_with(|| Rc::new(RefCell::new(Easel::new(w, h)))).clone();
        page.is_wet = true;
        let parent = parent(machine, "easel");
        let brush = hold(machine, canvas, parent);
        let canvas = wrap(machine, node);
        if let Value::Object(brush) = brush {
            machine.set_named(brush, "canvas", canvas);
        }
        Ok(brush)
    }),
    // As medidas da folha mudaram: começa outra, em branco.
    ("resize", 1, |machine, call| {
        let Some(node) = node_of(machine, &machine.argument(call, 0)) else { return Ok(Value::Undefined) };
        let (w, h) = sheet(machine, call, node)?;
        let page = world(machine);
        if let Some(canvas) = page.easels.get(&node) {
            canvas.borrow_mut().reset(w, h);
            page.is_wet = true;
        }
        Ok(Value::Undefined)
    }),
    ("path", 1, |machine, call| {
        let from = held::<Path>(machine, &machine.argument(call, 0)).map(|path| path.borrow().clone());
        let steps = match (from, machine.argument(call, 0)) {
            (Some(steps), _) => steps,
            (None, Value::Undefined) => Vec::new(),
            (None, _) => Vec::from([Step::Follow(machine.text_argument(call, 0)?.show())]),
        };
        let parent = parent(machine, "easel.path");
        Ok(hold(machine, Rc::new(RefCell::new(steps)), parent))
    }),
    ("matrix", 1, |machine, call| {
        let Some(canvas) = held::<Canvas>(machine, &machine.argument(call, 0)) else { return Ok(Value::Null) };
        let numbers = canvas.borrow().now.matrix.0.iter().map(|value| f64::from(*value).into()).collect();
        Ok(machine.list(numbers).into())
    }),
    // Se há letras por chegar. As que o texto dado usa, se houver algum, passam a fazer falta.
    ("missing", 2, |machine, call| {
        let mut letters = Easel::new(1, 1).now.letters;
        letters.read(&machine.text_argument(call, 0)?.show());
        let text = machine.text_argument(call, 1)?.show();
        let page = world(machine);
        page.settle();
        if let Some(hand) = page.styles.book.hand(&letters.families, letters.weight, letters.is_slanted).filter(|_| call.count > 1) {
            hand.line(&text, letters.size, 0.0);
        }
        Ok(page.styles.book.next().is_some().into())
    }),
    // A largura de um texto, quanto sobem e descem as letras dele, e a que distância da linha
    // delas fica a altura pedida.
    ("measure", 2, |machine, call| {
        let Some(canvas) = held::<Canvas>(machine, &machine.argument(call, 0)) else { return Ok(Value::Null) };
        let text = machine.text_argument(call, 1)?.show();
        find_letters(machine, &canvas);
        let letters = canvas.borrow().now.letters.clone();
        let (up, down, base) = letters.heights();
        let numbers = [letters.width(&text), letters.size, up, down, base].map(|value| number(value).into());
        Ok(machine.list(numbers.into()).into())
    }),
    ("dots", 5, |machine, call| {
        let (canvas, place) = (held::<Canvas>(machine, &machine.argument(call, 0)), floats_from::<4>(machine, call, 1)?);
        let (Some(canvas), Some([x, y, w, h])) = (canvas, place) else { return Ok(Value::Null) };
        if w as usize * h as usize > easel::MAX_DOTS {
            return Err(machine.range_error("Out of memory at ImageData creation"));
        }
        let bytes = canvas.borrow().read((x as i32, y as i32), (w as usize, h as usize));
        Ok(machine.bytes(bytes).into())
    }),
    ("putDots", 9, |machine, call| {
        let (canvas, bytes) = (held::<Canvas>(machine, &machine.argument(call, 0)), machine.read_bytes(&machine.argument(call, 1)));
        let numbers = floats_from::<7>(machine, call, 2)?;
        if let (Some(canvas), Some(bytes), Some(numbers)) = (canvas, bytes, numbers) {
            let [width, x, y, left, top, w, h] = numbers.map(|value| value as i32);
            world(machine).is_wet = true;
            canvas.borrow_mut().put(&bytes, width, (x, y), (left, top, w, h));
        }
        Ok(Value::Undefined)
    }),
    // A folha como uma imagem PNG. Sem folha, nada.
    ("png", 1, |machine, call| {
        let value = machine.argument(call, 0);
        let Some(source) = source(machine, &value)? else { return Ok(Value::Null) };
        let bytes = source.with(|dots, width, _| (!dots.is_empty()).then(|| picture_writer::png(width, dots, true)));
        Ok(bytes.map_or(Value::Null, |bytes| machine.bytes(bytes).into()))
    }),
];

/// O tamanho que se pede para uma folha, ou o que a etiqueta diz.
fn sheet(machine: &mut Machine, call: &Call, node: usize) -> Answer<(usize, usize)> {
    if let Some([w, h]) = floats_from::<2>(machine, call, 1)?.filter(|_| call.count > 1) {
        return Ok((w as usize, h as usize));
    }
    let element = &world(machine).document.nodes[node];
    Ok(natural(element.attribute("width"), element.attribute("height")))
}

/// O tamanho da folha de um `<canvas>`: o que ele diz, ou o de costume.
pub fn natural(width: Option<&str>, height: Option<&str>) -> (usize, usize) {
    let size = |text: Option<&str>, usual: usize| {
        let text = text.unwrap_or("").trim_start();
        let digits = text.trim_start_matches('+');
        let end = digits.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(digits.len());
        digits[..end].parse::<usize>().ok().map_or(usual, |size| size.min(1 << 15))
    };
    (size(width, 300), size(height, 150))
}
