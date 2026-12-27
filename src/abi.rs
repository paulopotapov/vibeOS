//! O que os programas podem pedir ao kernel. Este ficheiro é usado dos dois lados.
//!
//! O número do pedido vai em x8 e os argumentos em x0 a x5, e faz-se `svc #0`. A
//! resposta vem em x0; um número negativo é um dos erros abaixo.

/// exit(código). Não volta.
pub const EXIT: u64 = 0;
/// write(texto, tamanho): mostra texto UTF-8 no terminal.
pub const WRITE: u64 = 1;
/// read_line(destino, espaço, pergunta, tamanho): uma linha escrita no terminal, sem o Enter. A seguir a um
/// |, uma linha do que o comando anterior mostrou, ou `NOT_FOUND` quando acabarem.
pub const READ_LINE: u64 = 2;
/// sleep(milissegundos)
pub const SLEEP: u64 = 3;
/// time(): milissegundos desde que se ligou.
pub const TIME: u64 = 4;
/// memory(bytes): mais memória, a zeros, sempre a seguir à anterior. Devolve onde.
pub const MEMORY: u64 = 5;
/// arguments(destino, espaço): o que se escreveu a seguir ao nome do programa.
pub const ARGUMENTS: u64 = 6;
/// file_read(nome, tamanho, destino, espaço): devolve o tamanho do ficheiro todo.
pub const FILE_READ: u64 = 7;
/// file_write(nome, tamanho, dados, tamanho)
pub const FILE_WRITE: u64 = 8;
/// file_revision(nome, tamanho): versão do conteúdo guardado, sem ler o ficheiro.
pub const FILE_REVISION: u64 = 45;
/// window_open(título, tamanho, largura, altura): só uma por programa.
pub const WINDOW_OPEN: u64 = 9;
/// window_event(espera em milissegundos): um acontecimento, ou zero se não houver.
pub const WINDOW_EVENT: u64 = 10;
/// window_show(): mostra o que se desenhou.
pub const WINDOW_SHOW: u64 = 11;
/// window_show_part(sítio, tamanho): o mesmo, mas só um retângulo dela, com os dois números de
/// cada um juntos como no `DRAW`. O resto do que se desenhou fica à espera.
pub const WINDOW_SHOW_PART: u64 = 40;
/// draw(forma, x | y << 32, largura | altura << 32, cor, texto ou pontos, tamanho)
pub const DRAW: u64 = 12;
/// random(): 63 bits ao acaso.
pub const RANDOM: u64 = 13;
/// 32 bits criptográficos ou erro se não houver entropia.
pub const SECURE_RANDOM: u64 = 44;
/// file_read_at(nome, tamanho, offset, tamanho, destino, espaço): lê só este intervalo.
pub const FILE_READ_AT: u64 = 46;
/// file_append(nome, tamanho, dados, tamanho): acrescenta dados ao fim do ficheiro.
pub const FILE_APPEND: u64 = 47;
/// file_list(pasta, tamanho, destino, espaço): devolve um nome por linha.
pub const FILE_LIST: u64 = 48;
/// date(segundos): segundos desde 1970. Com um número que não seja zero, passa essa hora
/// para a do sítio de quem está a usar isto.
pub const DATE: u64 = 14;

/// code(instruções, tamanho): copia-as para um sítio onde se podem executar, e onde
/// já não se podem mudar. Devolve onde.
pub const CODE: u64 = 15;
/// stack_limit(): o endereço mais baixo da pilha.
pub const STACK_LIMIT: u64 = 16;

/// net_open(nome, tamanho, porta, segura, impaciente): liga a outro computador, com a
/// ligação cifrada se `segura` não for zero. Devolve o número da ligação. Se `impaciente`
/// for 1, um Escape ou o fechar da janela dá `INTERRUPTED`; se for 2, qualquer coisa.
pub const NET_OPEN: u64 = 17;
/// net_read(ligação, destino, espaço, impaciente): espera por dados. Zero é o fim.
pub const NET_READ: u64 = 18;
/// net_write(ligação, dados, tamanho)
pub const NET_WRITE: u64 = 19;
/// net_close(ligação)
pub const NET_CLOSE: u64 = 20;
/// net_listen(porta): passa a atender quem ligar para lá. Só uma por programa.
pub const NET_LISTEN: u64 = 21;
/// net_accept(espera em milissegundos): a ligação de quem ligou.
pub const NET_ACCEPT: u64 = 22;

/// window_title(título, tamanho): muda o título da janela.
pub const WINDOW_TITLE: u64 = 23;
/// paste(destino, espaço): o que está copiado. Só responde uma vez, depois de um Ctrl+V:
/// um programa não pode andar a espreitar. Escolher `PASTE_LABEL` num menu vale o mesmo.
pub const PASTE: u64 = 24;
pub const PASTE_LABEL: &str = "Colar";
/// folder(nome, tamanho): cria uma pasta.
pub const FOLDER: u64 = 25;

/// sound_tones(notas, quantas): toca-as sem esperar que acabem. `NOT_FOUND` se não
/// houver placa de som.
pub const SOUND_TONES: u64 = 26;
/// sound_samples(som, quantos): som já gravado, `SOUND_RATE` pares de 16 bits por
/// segundo. Espera até caber.
pub const SOUND_SAMPLES: u64 = 27;
/// sound_left(): milissegundos até acabar tudo o que este programa pediu.
pub const SOUND_LEFT: u64 = 28;
/// sound_stop(): cala o que este programa ainda tinha para tocar.
pub const SOUND_STOP: u64 = 29;

/// watch(nomes, tamanho, sítios, quantos, código, linha): conta o tempo gasto em cada
/// linha. Os nomes são os ficheiros do programa, um por linha; os sítios são pares de 32
/// bits, a instrução em que começa cada linha e o número dela, com o do ficheiro acima de
/// `LINE_BITS`; `linha` é onde está sempre escrita a linha em que se vai. Pedir outra vez
/// deita fora o que havia: o programa trocou o código.
pub const WATCH: u64 = 32;
pub const LINE_BITS: u32 = 20;

/// load(programa, tamanho, argumentos, tamanho): põe na memória um programa inteiro, em formato
/// ELF, que tem de ficar entre `LOADED` e `LOADED_END`. Os argumentos passam a ser estes. Devolve
/// onde começa; quem pede é que salta para lá.
pub const LOAD: u64 = 36;
pub const LOADED: u64 = 0x44_0000_0000;
pub const LOADED_END: u64 = 0x48_0000_0000;

/// inspector(função): quem compila os próprios programas dá aqui a função que sabe dizer quanto
/// valem as variáveis. Pede-se antes de `WATCH`. Quando alguém os quiser parar no princípio de uma
/// linha, ela é chamada com a instrução em que se vai, contada desde o princípio do código, e a
/// moldura da função; responde com `STOPPED` e não volta.
pub const INSPECTOR: u64 = 41;
/// stopped(texto, tamanho): a função em que se vai e, em cada uma das linhas seguintes, o nome de
/// uma variável, um tab e quanto vale. Quando houver ordem para isso, o programa segue de onde
/// parou.
pub const STOPPED: u64 = 42;

/// report(texto, tamanho): deixa um recado a quem pôs o programa a correr.
pub const REPORT: u64 = 30;

/// values(texto, tamanho): quanto valem agora as variáveis do programa, uma por linha: o
/// número da linha onde se fizeram, um espaço e o valor. O Editor mostra-as. Devolve 1 se os
/// ficheiros do programa mudaram desde a última vez.
pub const VALUES: u64 = 33;

/// window_menu(x, y, nomes, tamanho): abre um menu com o canto aí. Um nome por linha; uma
/// linha vazia é um risco. A resposta vem num `EVENT_CHOSEN`. Só depois de um clique ou do
/// botão direito, e uma vez por cada um.
pub const WINDOW_MENU: u64 = 34;
/// copy(texto, tamanho): deixa-o copiado, para colar noutro sítio. Só responde uma vez,
/// depois de um Ctrl+C ou de se escolher algo num menu.
pub const COPY: u64 = 35;

/// order(destino, espaço): a ordem que escreveram no terminal para esta janela, ou
/// `NOT_FOUND`. Quem pedir isto uma vez passa a recebê-las, e um `EVENT_ORDER` avisa de cada
/// uma. Só para o navegador.
pub const ORDER: u64 = 37;
/// answer(correu bem, texto, tamanho): o que aconteceu com a última ordem.
pub const ANSWER: u64 = 38;

/// pointer(forma): como se vê o rato por cima desta janela, uma de `POINTER_`. Quem pedir isto
/// uma vez passa a receber `EVENT_POINT`.
pub const POINTER: u64 = 39;
pub const POINTER_ARROW: u64 = 0;
pub const POINTER_HAND: u64 = 1;
pub const POINTER_BEAM: u64 = 2;

/// given(destino, espaço): mais um bocado do que o comando anterior mostrou, se este
/// estiver a seguir a um |. Zero é o fim, e `NOT_FOUND` se não houver comando anterior.
pub const GIVEN: u64 = 31;

/// open(texto, tamanho): abre um endereço da internet no navegador, ou um PDF no leitor. Só para
/// os programas do sistema, e uma vez por cada clique, Enter ou escolha num menu.
pub const OPEN: u64 = 43;

/// Com isto à frente dos argumentos, o `vibe` e o `asm` só conferem o programa que vem a seguir.
pub const CHECK: &str = "--conferir\n";

pub const SOUND_RATE: u32 = 48_000;
/// Quantas notas podem ir num pedido.
pub const MAX_TONES: usize = 2_000;

/// Uma nota para `SOUND_TONES`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub wave: u32,
    /// De 0 a 100.
    pub volume: u32,
    /// Em milésimos de hertz.
    pub frequency: u32,
    /// Milissegundos até começar, e quantos dura.
    pub delay: u32,
    pub duration: u32,
}

pub const WAVE_SINE: u32 = 0;
pub const WAVE_SQUARE: u32 = 1;
pub const WAVE_TRIANGLE: u32 = 2;
pub const WAVE_SAW: u32 = 3;
pub const WAVE_NOISE: u32 = 4;
/// Começa no tom pedido e desce depressa, como um bombo.
pub const WAVE_DRUM: u32 = 5;

/// Formas para `DRAW`.
pub const FILL: u64 = 0;
/// A mesma coisa, com cantos redondos.
pub const ROUNDED: u64 = 1;
/// Centro em (x, y); a largura é o raio.
pub const CIRCLE: u64 = 2;
/// De (x, y) a (largura, altura).
pub const LINE: u64 = 3;
/// A altura é o tamanho das letras; com 1 na largura, são mais grossas.
pub const TEXT: u64 = 4;
/// Uma imagem: um número 0xRRGGBB por ponto, linha a linha.
pub const PIXELS: u64 = 5;
/// Igual, mas 0xAARRGGBB: com A abaixo de 255 vê-se o que está por baixo.
pub const SPRITE: u64 = 6;
/// Um retângulo com cantos redondos, bordas e transparência. Depois da cor vão o que
/// `panel_shape` faz e, se for para mudar de cor pelo caminho, `PANEL_FADES` com a segunda cor.
pub const PANEL: u64 = 7;
pub const PANEL_FADES: u64 = 1 << 32;
/// A cor muda da esquerda para a direita, em vez de cima para baixo.
pub const PANEL_ACROSS: u64 = 1 << 33;
/// A partir daqui só se pinta dentro desta área.
pub const CLIP: u64 = 8;
/// Daqui para a frente pinta-se numa folha à parte, deste tamanho e desta cor, que ninguém vê.
/// O (x, y) é o sítio da janela onde fica o canto dela.
pub const LAYER: u64 = 9;
/// Deita fora a última folha dessas e copia-a para o programa, um número 0xRRGGBB por ponto.
pub const LAYER_TAKE: u64 = 10;
/// Copia para o programa o que já está pintado nesta área, um número 0xRRGGBB por ponto. O que fica
/// fora da janela (ou da folha à parte) é preto.
pub const PEEK: u64 = 11;

/// Quanto se vê da cor (255 é toda), o raio dos cantos, os que ficam direitos (um bit cada:
/// em cima à esquerda, em cima à direita, em baixo à direita, em baixo à esquerda) e a
/// grossura do traço, ou zero se for para encher.
#[allow(dead_code)]
pub const fn panel_shape(alpha: u32, radius: u32, square: u8, edge: u32) -> u64 {
    (alpha & 0xff | (radius & 0xfff) << 8 | (edge & 0xfff) << 20) as u64 | (square as u64 & 15) << 32
}

/// Erros.
pub const BAD_ARGUMENT: i64 = -1;
pub const NOT_FOUND: i64 = -2;
pub const NO_ROOM: i64 = -3;
pub const REFUSED: i64 = -4;
pub const INTERRUPTED: i64 = -5;
/// O utilizador não deixa, ou não é coisa que um programa possa fazer.
pub const DENIED: i64 = -6;
/// Erros da rede.
pub const NO_NETWORK: i64 = -10;
pub const NO_SUCH_NAME: i64 = -11;
pub const NO_ANSWER: i64 = -12;
pub const NOBODY_THERE: i64 = -13;
pub const CUT: i64 = -14;
pub const NOT_SECURE: i64 = -15;
pub const DAMAGED: i64 = -16;
pub const UNTRUSTED: i64 = -17;
pub const WRONG_NAME: i64 = -18;
pub const EXPIRED: i64 = -19;

/// Um acontecimento é `tipo << 56 | a << 28 | b`, com 28 bits cada.
pub const EVENT_KEY: u64 = 1; // a: letra ou tecla especial; b: 1 com shift
pub const EVENT_PRESS: u64 = 2; // a: x; b: y
pub const EVENT_DRAG: u64 = 3;
pub const EVENT_RELEASE: u64 = 4;
pub const EVENT_WHEEL: u64 = 5;
pub const EVENT_RESIZED: u64 = 6; // a: largura; b: altura
pub const EVENT_CLOSE: u64 = 7;
pub const EVENT_LIFT: u64 = 8; // a: a tecla que se largou
pub const EVENT_MENU: u64 = 9; // o botão direito; a: x; b: y
pub const EVENT_CHOSEN: u64 = 10; // o que se escolheu num menu; a: o número da linha, a contar do zero
pub const EVENT_ORDER: u64 = 11; // há uma ordem à espera em `ORDER`
pub const EVENT_POINT: u64 = 12; // o rato anda por cima; a: x; b: y, ou -1 os dois se já saiu

pub const fn event(kind: u64, a: i32, b: i32) -> u64 {
    const MASK: u64 = (1 << 28) - 1;
    kind << 56 | (a as u64 & MASK) << 28 | b as u64 & MASK
}

/// Tipo, a e b. Só os programas precisam disto.
#[allow(dead_code)]
pub const fn split_event(event: u64) -> (u64, i32, i32) {
    (event >> 56, (event >> 28 << 4) as i32 >> 4, (event << 4) as i32 >> 4)
}

/// Teclas especiais: ficam depois do último carácter Unicode.
pub const KEY_CTRL: u32 = 0x20_0000; // mais a letra
pub const KEY_ENTER: u32 = 0x11_0001;
pub const KEY_TAB: u32 = 0x11_0002;
pub const KEY_BACKSPACE: u32 = 0x11_0003;
pub const KEY_DELETE: u32 = 0x11_0004;
pub const KEY_ESCAPE: u32 = 0x11_0005;
pub const KEY_UP: u32 = 0x11_0006;
pub const KEY_DOWN: u32 = 0x11_0007;
pub const KEY_LEFT: u32 = 0x11_0008;
pub const KEY_RIGHT: u32 = 0x11_0009;
pub const KEY_HOME: u32 = 0x11_000a;
pub const KEY_END: u32 = 0x11_000b;
pub const KEY_PAGE_UP: u32 = 0x11_000c;
pub const KEY_PAGE_DOWN: u32 = 0x11_000d;
