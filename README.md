# vibeOS

vibeOS é o projeto da potapov.AI para construir um sistema operativo de raiz, pensado para pessoas que programam com agentes de IA. Tem kernel próprio, escrito em Assembly e Rust: não usa Linux nem código de outro sistema.

Corre em **ARM64, na máquina virtual `virt` do QEMU**. Ainda não corre num computador verdadeiro.

## Experimentar

Requer `clang`, Rust com o alvo `aarch64-unknown-none`, `make` e `qemu-system-aarch64`.

```sh
rustup target add aarch64-unknown-none
make desktop   # com ecrã, teclado e rato, numa janela da QEMU
make run       # só o terminal, sem ecrã
```

O terminal da porta série funciona nos dois casos; `help` mostra os comandos. Os ficheiros ficam em `disk.img`, na raiz do projeto, e sobrevivem a desligar a VM. Para sair, fecha a janela da QEMU ou acaba com o processo: `Ctrl+C` no terminal interrompe o comando que está a correr dentro do vibeOS, não a VM.

## O que já faz

- **Ambiente de trabalho**: janelas que se arrastam, mudam de tamanho e se encostam aos lados (com o rato ou `Alt` e uma seta), doca, `Alt+Tab`, `Alt+F4`. Teclado português ou americano (`keyboard pt`, `keyboard us`).
- **Apps**: Ficheiros, Navegador, Editor, Terminal, Calculadora, Folha, Notas, Desenho, Música, Cobra, Tarefas e Definições, onde se muda o fundo, o som, o teclado, a hora e o que cada programa pode fazer.
- **Uma linguagem própria**: escreve-se um ficheiro `.vibe` no Editor e corre-se com `Ctrl+R`. É passado a código de máquina ali mesmo, dentro do vibeOS. O Editor mostra os erros enquanto se escreve, completa os nomes com `Tab`, vai ter com o sítio onde foram escritos (`Ctrl+B`), lembra o que cada função recebe e arruma os espaços e as linhas (`Ctrl+I`). **Muda-se o código com o jogo a correr**: guardar (`Ctrl+S`) troca-o na hora, sem recomeçar nem perder os pontos. **E afina-se com o rato**: carrega num número ou numa cor do programa e puxa; o jogo muda enquanto puxas. Com o programa a correr, vê-se ao lado de cada variável quanto ela vale. **E anda devagar, se quiseres**: `Ctrl+P` corre uma linha de cada vez e mostra as variáveis a mudar, e um clique no número de uma linha marca onde parar. `Ctrl+T` mostra quanto tempo gasta cada linha, e se ele parar com um erro o Editor vai ter com a linha. O terminal diz quanto valia cada variável e por que funções se lá chegou. No terminal, `vibe` sozinho corre cada linha assim que se escreve. `notas.filter(n => n > 9)` e companhia fazem uma conta a cada coisa de uma lista. Os jogos podem usar imagens feitas no Desenho, e as apps têm botões, campos de texto, barras e listas que se arrumam sozinhos. Há exemplos em `/exemplos`, como `invasores.vibe`, `minas.vibe`, `despesas.vibe` (uma app em 50 linhas) e um labirinto em 3D, `labirinto.vibe`, e [linguagem.md](programs/exemplos/linguagem.md) explica-a.
- **Assembly lá dentro**: escreve um `.s` no Editor e corre-o com `Ctrl+R`. O assembler é do próprio vibeOS e percebe o ARM64 como o clang o escreve. Mostra os erros a vermelho enquanto se escreve, completa com `Tab` as instruções e os nomes, e diz em baixo, em português, o que faz a linha onde se está: `b.le conta` é "se x19 <= 5, salta para conta". `brk #1` mostra os registos ao lado da linha e continua; se o programa rebentar, vê-se a linha, a razão e os registos. `asm -o jogo jogo.s` faz dele um programa à parte. Para começar há a nota "Aprender Assembly" e, em `/exemplos`, `ola.s`, `bola.s`, o jogo `raquete.s`, `assembly.md` e `fogo.s`, um fogo de 130 mil pontos que faz as contas de 16 de cada vez. Tem macros, `.include` e nomes para os registos; `ajuda.s` traz as macros mais úteis já feitas. **`Ctrl+P` corre-o uma linha de cada vez**, com os registos ao lado e os que mudaram a amarelo; um clique no número de uma linha faz o programa parar sempre que lá chega.
- **Programas isolados**: correm em EL0, cada um com a sua memória. Um programa que faça asneira acaba só ele, e o terminal diz porquê.
- **Ficheiros .zip**: nos Ficheiros, abrir um desfá-lo numa pasta nova, e "Fazer .zip" mete lá o que estiver escolhido. No terminal são `zip` e `unzip`.
- **Espreitar**: nos Ficheiros, a tecla Espaço mostra logo a imagem, o texto ou o que há na pasta ou no .zip, e as setas passam ao seguinte.
- **Botão direito**: abre um menu com o que se pode fazer ali, nos Ficheiros, nos textos, no Navegador, no título das janelas, na barra de baixo e no fundo.
- **Mesas de trabalho**: há três, cada uma com as suas janelas. `Ctrl+Alt` e uma seta passam para a do lado, com `Shift` levam a janela da frente, e as bolinhas ao meio da barra de cima fazem o mesmo.
- **A barra de baixo é tua**: nos Ficheiros escolhe um programa `.vibe` e carrega em "Pôr na barra" (ou `pin jogo.vibe` no terminal). Fica ao pé das apps, com o nome da janela dele e uma das imagens que usa, e abre sem terminal. Arrasta-os para lhes trocar a ordem, ou para fora da barra para os tirar de lá.
- **Permissões**: um programa mexe à vontade na pasta dele. Para ler ou mudar outras, ligar-se a um site ou atender ligações, o sistema pergunta-te: não, só desta vez ou sempre. `permissions` mostra o que deixaste, `permissions allow jogo.vibe` deixa tudo e `permissions forget jogo.vibe` volta atrás.
- **Rede**: endereço automático, `ping`, nomes, e páginas http e https com `fetch`. Um programa `.vibe` também pode servir páginas: com `/exemplos/servidor.vibe` a correr e autorizado, abre `http://localhost:8000` no teu computador.
- **Navegador**: páginas da internet ou do disco, com imagens (PNG, JPEG, WebP e GIF, também as que se mexem), ligações, tabelas, formulários e procura na página (`Ctrl+F`). O texto escolhe-se com o rato e copia-se com `Ctrl+C`; uma tabela cola-se direitinha na Folha. `Ctrl+P` guarda qualquer página em PDF, em folhas A4, e abre-o no Leitor. Corre os programas que as páginas trazem (JavaScript), com um motor feito aqui de raiz: páginas feitas com React, Vue ou jQuery funcionam. **Está pronto para uma IA o usar ao teu lado**: no terminal, `abrir`, `ler`, `clicar 3` e `escrever 1 ténis` mexem na página à tua frente e respondem com o que aconteceu, ou porque falhou. [O guia do navegador](docs/navegador.md) explica tudo com exemplos, e a loja a fingir em `/exemplos/loja.html` dá para experimentar sem internet. Mostra as cores e a arrumação que cada site pede (CSS): `/exemplos/cafe.html` é uma página para experimentar e mudar, e `/exemplos/cores.html` mostra o que se faz só com cores que se tornam noutras. `/exemplos/sombras.html` faz o mesmo com cantos redondos, bordas e sombras, e `/exemplos/vidro.html` com vidro fosco, recortes e filtros. Os formulários têm calendário, horas, barras, cores e listas: `/exemplos/festa.html` tem-nos todos. Os ícones e desenhos (SVG) aparecem, os menus abrem-se com o rato por cima, e o que um site guarda fica em `/sites`, num ficheiro de texto que podes ler ou apagar. As animações andam, e as coisas podem rodar e crescer: `/exemplos/memoria.html` é um jogo da memória com cartas que voam e se viram. Os jogos e desenhos que os sites fazem num `<canvas>` também funcionam: experimenta `/exemplos/estrelas.html`. As fotografias e as imagens animadas veem-se em `/exemplos/acampamento.html`. Cada site aparece com as letras que traz, como o jornal em `/exemplos/jornal.html`, e os que não trazem nenhumas com umas normais. As músicas (MP3 e WAV) e os sons dos jogos ouvem-se, com um botão para calar tudo: `/exemplos/piano.html` toca-se com as teclas. `Escape` para uma página que não se cala. Corre isolado, como qualquer programa.
- **Leitor de PDF**: abre os PDFs dos Ficheiros e os que se encontram no Navegador, com as letras, cores e imagens que trazem. Procura-se com `Ctrl+F`, vai-se a uma página com `Ctrl+G`, os capítulos ficam ao lado, e o texto escolhe-se com o rato e copia-se com `Ctrl+C`. As ligações funcionam, e se o ficheiro tiver palavra-passe, ele pede-a. Experimenta com `/exemplos/guia.pdf`, um guia do vibeOS em quatro páginas. Ainda não mostra imagens guardadas em JPEG 2000 ou JBIG2 (aparecem em alguns livros digitalizados), nem preenche formulários. Corre isolado, como qualquer programa.
- **Som**: a app Música faz batidas e melodias em quadrados. No terminal, `play do re mi:2` toca notas e `play musica.wav` um ficheiro; os programas `.vibe` também podem tocar. O volume está na barra de cima. Precisa da QEMU 8.2 ou mais nova.
- **Ficheiros com versões**: o disco guarda versões inteiras e volta a qualquer uma, com `save`, `versions` e `restore` ou no botão Versões. Apagar uma pasta guarda uma versão antes. Desligar a meio de uma escrita não estraga nada.
- **Procurar**: `Ctrl+Espaço`, ou carregar em vibeOS no canto, abre uma linha que encontra apps, ficheiros pelo nome ou pelo que têm escrito, programas para correr e faz contas.
- **Notas**: ficheiros `.md` que já se veem arranjados enquanto se escreve, com tarefas, imagens e ligações de umas para as outras (`[[Outra nota]]`). Um bocado de código `.vibe` corre dentro da própria nota e o que mostra aparece por baixo. Guardam-se sozinhas em `/notas`. Uma delas, "Aprender a programar", ensina a linguagem com programas que se correm ali.
- **Folha de cálculo**: a app Folha faz contas com as células (`=soma(A1:A9)*2`, `=se(B1>10; B1; 0)`), que se escrevem carregando nelas, e mostra um gráfico do que estiver selecionado. `Ctrl+D` repete a primeira linha nas de baixo. Lê e guarda `.csv`.
- **Pasta partilhada**: o que puseres na pasta `partilha`, ao lado do `Makefile`, aparece no vibeOS no botão Computador dos Ficheiros e no comando `share`, e dá para trazer e mandar ficheiros. `make desktop SHARE=~/outra` partilha outra pasta e `SHARE=` nenhuma. Os programas não lhe chegam.
- **Fotografias ao ecrã**: F12, ou `screenshot` no terminal. Ficam em `/capturas`, em PNG, e o Desenho abre-as, recorta-as e risca-as.
- **Gravar o ecrã**: Shift+F12 começa a gravar e outra vez para. Sai um GIF em `/capturas`, que abre em qualquer lado e se pode mandar a alguém. Para gravar só uma janela, carrega com o botão direito na barra dela. No terminal é `record`. Enquanto grava vê-se um ponto vermelho em cima, que não aparece no filme.
- **Terminal**: comandos que se juntam (`ls | find vibe | count`, `date > hoje.txt`), histórico, edição de linha, `Ctrl+C`, `edit`, `calc`, `tasks`, `kill` e um registo do que correu e do que falhou (`log`).
- **Crashes à vista**: se o kernel parar, o motivo e os últimos acontecimentos aparecem no ecrã e na porta série.

As outras apps que vêm com o sistema correm dentro do kernel. Se uma rebentar, quase sempre acaba só ela, mas não há nada que a impeça de estragar memória dos outros.

O HTTPS usa TLS 1.3 escrito de raiz aqui. Usa-o para aprender e ler páginas. Evita contas reais. A confiança vem da lista incluída e das autoridades que colocares em `/certificados`. O sistema verifica listas de revogação locais em DER com a extensão `.crl`. Sem lista para um emissor, a revogação fica por verificar. Não há atualização automática nem suporte para TLS 1.2. Consulta [os limites e os testes de segurança](SECURITY_HANDOFF.md).

Ainda não tem contas: quem se senta ao teclado é o dono.

## Como está feito

Assembly, onde o processador obriga ou onde compensa ([porquê](ASSEMBLY_SCOPE.md)):

- `boot.s` deixa só o primeiro CPU continuar (os outros entram por `cpus.s`), entra em EL1, limpa `.bss`, prepara a pilha e chama `kernel_main`.
- `mmu.s` liga a memória virtual.
- `exceptions.s` trata `svc` e manda os erros do processador para uma pilha própria, onde o kernel ainda consegue explicar o que aconteceu.
- `irq.s` guarda o estado completo da tarefa interrompida e faz a entrada e a saída dos programas em EL0; `context_switch.s` troca de tarefa.
- `sound.s` mistura os sons, oito amostras de cada vez.
- `canvas.s` pinta imagens com partes transparentes, oito pontos de cada vez.
- `aes.s` cifra e marca o que passa em https, com as instruções próprias do processador.
- `demo_kernel.s` é a demonstração antiga, só em Assembly.

Rust, em `src/`:

- **Base**: `machine` e `dtb` perguntam à VM que memória e dispositivos tem. `paging` constrói as tabelas: código que não se altera, dados que não se executam e uma página de guarda por baixo de cada pilha. `heap` reserva e liberta memória.
- **Tarefas**: `scheduler` corre a tarefa que menos CPU gastou e o relógio obriga-as a trocar 100 vezes por segundo. `cpus` liga os outros CPUs, que tiram trabalho da mesma fila: várias tarefas correm mesmo ao mesmo tempo. `sync` guarda o que várias usam. Um `IrqGuard` (em `arch`) garante que mais nenhum CPU mexe no mesmo.
- **Ficheiros**: `fs` nunca escreve por cima do que está em uso (copy-on-write) e confirma uma soma de cada bloco que lê. `disk` e `virtio` falam com o disco.
- **Pasta partilhada**: `share` pede à QEMU os ficheiros do computador pelo protocolo 9P e copia-os de um lado para o outro.
- **Programas**: `program` e `elf` põem um ficheiro a correr em EL0, `syscalls` responde aos pedidos dele e `abi` é a lista desses pedidos. `profile` vê, a cada toque do relógio, em que linha vai um programa. `registers` mostra os registos de um que parou. `rights` decide o que cada um pode fazer sem perguntar, e `permissions` pergunta e guarda as respostas em `/permissoes.txt`, onde nenhum programa escreve. O código deles está em `programs/`: `system.rs` é o lado de lá dos pedidos, `vibe/` é o compilador da linguagem (`registers` escolhe as variáveis que ficam nos registos do processador, para as contas irem mais depressa) e `navegador/` lê o HTML e arruma a página. Dentro deste, `css/` percebe as folhas de estilo e decide o aspeto de cada etiqueta, `boxes` faz as caixas, `layout` diz onde ficam, `painter` desenha-as, `shapes` são as contas das formas e dos traços, `svg` pinta os desenhos feitos com eles, `audio/` é a mesa de mistura dos sites (a soma e o corte final em Assembly, em `audio.s`) e lê os MP3, e `speakers` leva o som à placa; `easel` é o quadro onde os jogos pintam (`<canvas>`, com as linhas de pontos em Assembly, em `easel.s`) e `brush` liga-o ao JavaScript, `faces/` abre os ficheiros de letras que as páginas trazem, mede-as e pinta-as, `bend` pinta o que está rodado ou aumentado (a linha que o faz está em Assembly, em `bend.s`), `saved` guarda no disco o que os sites pedem e `sheets` vai buscar as folhas que a página pede. `js/` percebe e corre JavaScript, `dom/` é o que os programas de uma página veem dela, `scripts` diz quando correm, `print` passa a página a PDF, com `folds` a dizer por onde se parte, `board` a desviar para o papel o que se pintava na janela e `press` a escrever o ficheiro, `reader` passa a página a texto e dá os números, e `orders` cumpre o que chega do terminal, que o kernel lhe entrega em `src/orders.rs`.
- **Leitor de PDF**: `programs/leitor.rs` é a janela e as teclas, e o resto está em `programs/pdf/`. `things` lê as peças do ficheiro, `book` junta-as em páginas e conserta os que vêm estragados, `lock` abre os que têm palavra-passe, `filters` e `fax` desfazem a compressão, `press` cumpre as ordens de desenho de cada página, `letters` trata das letras, `photos` das imagens, `fades` dos degradês e `ink` põe a tinta no papel, com as linhas de pontos em Assembly, em `ink.s`. As letras para os PDFs e as páginas que não as trazem estão em `programs/letras/`, com as licenças ao lado.
- **Assembler** (`programs/asm`): `macros` desdobra as macros, `syntax` lê as linhas, `encode` faz de cada instrução os 32 bits dela, `assembler` decide onde fica tudo e `image` junta o ficheiro. `tests/asm_random.py` compara-o com o clang, instrução a instrução.
- **Rede**: `net/` são os protocolos, do ARP ao TCP, sem saber nada da placa: os testes ligam dois por um cabo simulado que perde pacotes. `nic` é o driver, `network` a tarefa que trata de tudo e `http` pede as páginas.
- **https**: `crypto/` são as contas (SHA-2, ChaCha20-Poly1305, AES-GCM, X25519, e confirmar assinaturas RSA e ECDSA), `tls/` a conversa e os certificados. `random` faz números secretos a partir do acaso que a VM dá. `tools/roots.py` renova a lista de autoridades.
- **Ecrã**: `gpu` e `input` são os drivers; `canvas` desenha; `font` são letras próprias, feitas de traços; `desktop` junta as janelas. Cada app em `src/apps/` corre na sua tarefa e pinta a sua janela: se encravar, o resto continua e o segundo clique em fechar acaba com ela.
- **Som**: em `sound/`, `mixer` faz as notas e junta tudo o que está a tocar, e `card` é o driver. As notas escritas em texto são lidas do lado dos programas, em `programs/music.rs`.
- **Texto**: `editor` é o núcleo comum ao editor da janela e ao do terminal. `screen` é o ecrã de um terminal. `keyboard` e `keys` transformam teclas em letras.

## Testar

```sh
make check          # tudo
make test           # as peças que não precisam de VM
make test-https     # o https contra servidores bons, maus e mal configurados
make smoke          # arranque, terminal, relógio, preempção e tarefas
make smoke-disk     # ficheiros, versões, editor e cortes de energia
make smoke-desktop  # usa as apps com o rato e o teclado e vê o ecrã
make smoke-browser  # o navegador, contra um site a correr aqui
make smoke-reader   # o Leitor de PDF, com as páginas comparadas ponto por ponto
make smoke-orders   # o navegador usado só pelo terminal, e se responde a verdade
make smoke-programs # programas isolados, e tudo o que não conseguem estragar
make smoke-vibe     # a linguagem e os seus erros
make smoke-network  # páginas, nomes e um servidor
make smoke-sound   # grava o que sai pelas colunas e confirma as notas
make smoke-log      # erros com nome e o que aparece em cada tipo de crash
make smoke-asm      # a demonstração antiga
```

Os testes correm no QEMU, com a virtualização ARM desligada e ligada. A imagem principal fica em `build/vibeos.elf`.

O TSK e o Tsuki Code vivem no repositório [potapov.AI](https://github.com/paulopotapov/potapov.AI).
