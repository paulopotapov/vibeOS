//! As funções que já vêm com a linguagem. Esta lista é usada pelo compilador, que
//! precisa de saber o que recebem, e pelo `runtime.rs`, que as faz.

/// O que uma função recebe ou devolve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Nothing,
    Int,
    Float,
    Bool,
    Text,
    /// Seja o que for, já passado a texto.
    Any,
    Texts,
    /// Uma lista de T e um T, em que T é o mesmo em toda a função.
    List,
    Item,
    /// Um dicionário de K para V, uma K, um V, e listas de todas ou de todos.
    Map,
    Key,
    Value,
    Keys,
    Values,
}

pub struct Builtin {
    pub name: &'static str,
    pub parameters: &'static [Kind],
    pub result: Kind,
}

/// `nome na linguagem = função em runtime.rs(recebe) -> devolve`. As que falam de T
/// ou de um dicionário
/// recebem ainda, no fim, o número do tipo dele. As que começam por @ são só para o
/// compilador.
macro_rules! all_builtins {
    ($action:ident) => {
        $action! {
            "@fail" = fail_at() -> Nothing;
            "@collect" = collect() -> Nothing;
            "@text" = to_text() -> Text;
            "@join" = join_pieces() -> Text;
            "@concat" = concat() -> Text;
            "@compare" = compare() -> Int;
            "@equal" = equal() -> Bool;
            "@list" = make_list() -> Nothing;
            "@append" = append() -> Nothing;
            "@map" = make_map() -> Nothing;
            "@put" = put() -> Nothing;
            "@look" = look() -> Nothing;
            "@record" = make_record() -> Nothing;
            "@letter" = letter() -> Text;
            "@letters" = letters() -> Texts;
            "@sort_by" = sort_by() -> Nothing;
            "@remainder" = remainder() -> Float;
            "@print" = print(Text) -> Nothing;

            "input" = input(Any) -> Text;
            "input" = input_plain() -> Text;
            "lines" = given_lines() -> Texts;
            "args" = arguments() -> Texts;
            "exit" = exit() -> Nothing;
            "sleep" = sleep(Int) -> Nothing;
            "time" = time() -> Int;
            "date" = date() -> Int;
            "random" = random(Int) -> Int;
            "read" = read(Text) -> Text;
            "save" = save(Text, Any) -> Nothing;
            "exists" = exists(Text) -> Bool;

            "fetch" = fetch(Text) -> Text;
            "fetch" = fetch_or(Text, Text) -> Text;
            "request" = request(Int) -> Text;
            "reply" = reply(Any) -> Nothing;

            "sound" = sound(Float, Int) -> Nothing;
            "play" = play(Text) -> Nothing;
            "play" = play_at(Text, Int) -> Nothing;
            "playing" = playing() -> Bool;
            "silence" = silence() -> Nothing;

            "int" = int_same(Int) -> Int;
            "int" = int_from_float(Float) -> Int;
            "int" = int_from_text(Text) -> Int;
            "float" = float_same(Float) -> Float;
            "float" = float_from_text(Text) -> Float;
            "text" = text_same(Any) -> Text;
            "is_number" = is_number(Text) -> Bool;
            "char" = char_from_code(Int) -> Text;
            "code" = code_of_char(Text) -> Int;
            "fixed" = fixed(Float, Int) -> Text;

            "abs" = abs_int(Int) -> Int;
            "abs" = abs_float(Float) -> Float;
            "min" = min_int(Int, Int) -> Int;
            "min" = min_float(Float, Float) -> Float;
            "max" = max_int(Int, Int) -> Int;
            "max" = max_float(Float, Float) -> Float;
            "sqrt" = sqrt(Float) -> Float;
            "sin" = sin(Float) -> Float;
            "cos" = cos(Float) -> Float;
            "tan" = tan(Float) -> Float;
            "atan" = atan(Float) -> Float;
            "exp" = exp(Float) -> Float;
            "ln" = ln(Float) -> Float;
            "pow" = pow(Float, Float) -> Float;
            "floor" = floor(Float) -> Int;
            "round" = round(Float) -> Int;

            "len" = len_text(Text) -> Int;
            "len" = len_list(List) -> Int;
            "len" = len_map(Map) -> Int;
            "upper" = upper(Text) -> Text;
            "lower" = lower(Text) -> Text;
            "trim" = trim(Text) -> Text;
            "split" = split(Text, Text) -> Texts;
            "join" = join(Texts, Text) -> Text;
            "replace" = replace(Text, Text, Text) -> Text;
            "starts_with" = starts_with(Text, Text) -> Bool;
            "ends_with" = ends_with(Text, Text) -> Bool;
            "repeat" = repeat(Text, Int) -> Text;
            "contains" = contains_text(Text, Text) -> Bool;
            "contains" = contains_item(List, Item) -> Bool;
            "contains" = contains_key(Map, Key) -> Bool;
            "find" = find_text(Text, Text) -> Int;
            "find" = find_item(List, Item) -> Int;
            "slice" = slice_text(Text, Int, Int) -> Text;
            "slice" = slice_list(List, Int, Int) -> List;

            "push" = push(List, Item) -> Nothing;
            "pop" = pop(List) -> Item;
            "insert" = insert(List, Int, Item) -> Nothing;
            "remove" = remove(List, Int) -> Item;
            "remove" = remove_key(Map, Key) -> Value;
            "clear" = clear_list(List) -> Nothing;
            "clear" = clear_map(Map) -> Nothing;
            "reverse" = reverse(List) -> Nothing;
            "sort" = sort(List) -> Nothing;
            "copy" = copy(List) -> List;
            "copy" = copy_map(Map) -> Map;
            "keys" = keys(Map) -> Keys;
            "values" = values(Map) -> Values;
            "get" = get_key(Map, Key, Value) -> Value;
            "get" = get_item(List, Int, Item) -> Item;
            "sum" = sum(List) -> Item;
            "min" = min_item(List) -> Item;
            "max" = max_item(List) -> Item;
            "fill" = fill(Int, Item) -> List;

            "window" = window(Text, Int, Int) -> Nothing;
            "frame" = frame(Int) -> Bool;
            "width" = width() -> Int;
            "height" = height() -> Int;
            "key" = key() -> Text;
            "clicked" = clicked() -> Bool;
            "mouse_down" = mouse_down() -> Bool;
            "right_clicked" = right_clicked() -> Bool;
            "menu" = menu(Texts) -> Nothing;
            "chosen" = chosen() -> Text;
            "mouse_x" = mouse_x() -> Int;
            "mouse_y" = mouse_y() -> Int;
            "wheel" = wheel() -> Int;
            "clear" = clear_window(Int) -> Nothing;
            "rect" = rect(Float, Float, Float, Float, Int) -> Nothing;
            "box" = rounded(Float, Float, Float, Float, Int) -> Nothing;
            "circle" = circle(Float, Float, Float, Int) -> Nothing;
            "line" = line(Float, Float, Float, Float, Int) -> Nothing;
            "label" = label(Float, Float, Any, Int, Int) -> Nothing;
            "image" = image(Float, Float, Int, List) -> Nothing;
            "draw" = draw(Text, Float, Float) -> Nothing;
            "draw" = draw_sized(Text, Float, Float, Float, Float) -> Nothing;
            "picture_width" = picture_width(Text) -> Int;
            "picture_height" = picture_height(Text) -> Int;
            "held" = held(Text) -> Bool;
            "rgb" = rgb(Int, Int, Int) -> Int;

            "title" = title(Any) -> Nothing;
            "say" = say(Any) -> Nothing;
            "button" = button(Text) -> Bool;
            "button" = button_at(Float, Float, Float, Float, Text) -> Bool;
            "check" = check(Text, Bool) -> Bool;
            "slider" = slider(Text, Int, Int, Int) -> Int;
            "slider" = slider_float(Text, Float, Float, Float) -> Float;
            "field" = field(Text, Text) -> Text;
            "choose" = choose(Texts, Int) -> Int;
            "list" = list(Texts, Int, Int) -> Int;
            "row" = row(Int) -> Nothing;
            "gap" = gap(Int) -> Nothing;
        }
    };
}
#[allow(unused_imports)] // Os testes do computador não usam o runtime.
pub(crate) use all_builtins;

macro_rules! signatures {
    ($($name:literal = $function:ident($($parameter:ident),*) -> $result:ident;)*) => {
        pub const BUILTINS: &[Builtin] = &[
            $(Builtin { name: $name, parameters: &[$(Kind::$parameter),*], result: Kind::$result },)*
        ];
    };
}
all_builtins!(signatures);

/// Cores com nome, e o número pi à parte.
pub const COLORS: [(&str, i64); 11] = [
    ("black", 0x14161f),
    ("white", 0xffffff),
    ("gray", 0x8a90a6),
    ("red", 0xff6b6b),
    ("green", 0x4fd18b),
    ("blue", 0x6c9cff),
    ("yellow", 0xffd54a),
    ("orange", 0xffab5c),
    ("purple", 0xa58bff),
    ("pink", 0xff8fc7),
    ("brown", 0x9c6b4a),
];

/// Porque é que o código gerado parou o programa.
pub const FAIL_DIVISION: u32 = 0;
pub const FAIL_INDEX: u32 = 1;
pub const FAIL_STACK: u32 = 2;
pub const FAIL_UNSET: u32 = 3;
pub const FAIL_NOT_NUMBER: u32 = 4;

/// Os primeiros números da mesa que o código gerado tem sempre à mão, em x28. A
/// seguir vêm os endereços das funções acima, e depois as variáveis e os textos.
pub const STACK_LIMIT: usize = 0;
pub const COLLECT_SOON: usize = 1;
pub const LINE: usize = 2;
pub const FUNCTIONS: usize = 3;
