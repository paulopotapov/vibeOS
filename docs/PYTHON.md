# Python nativo no vibeOS — Entrega Gemini

## Decisão de arquitetura: porquê interpretador nativo em Rust em vez de MicroPython

Avaliámos o MicroPython como ponto de partida, mas optámos por um **interpretador Python 3 nativo em Rust `#![no_std]`** (`programs/python.rs` + `programs/python/{lexer,parser,eval}.rs`):

- O MicroPython exige portar uma `libc` bare-metal (`setjmp`/`longjmp`, `malloc`/`free`, `stdio`, `math.h`), um pipeline de cross-compilação C paralelo ao `Makefile` e wrappers para as syscalls do vibeOS.
- O interpretador nativo em Rust compila diretamente com o `Makefile` existente para um ELF estático `aarch64-unknown-none` de ~280 KB embutido no kernel (`src/built_in.rs`), **100% nativo dentro do vibeOS** (sem depender do Python do Mac).
- Integra diretamente com `programs/system.rs`, `Checker` do Editor (`--conferir\n` + `system::report`), permissões (`src/rights.rs`) e interrupção preemptiva por `Ctrl+C`.

## O que foi entregue

1. **Interpretador Python 3 nativo** (`programs/python.rs`, `programs/python/lexer.rs`, `programs/python/parser.rs`, `programs/python/eval.rs`):
   - Blocos por indentação, comentários `#`, números exatos de linha em todos os tokens/AST, f-strings, strings simples/duplas/triplas/raw.
   - Tipos: `None`, `bool`, `int`, `float`, `str`, `list`, `tuple`, `dict`, **`set`** (`set()`, `{1, 2}`, `|`, `&`, `-`, `.add`/`.remove`/`.discard`/`.union`/`.intersection`/`.difference`), funções (`def` com defaults e closures), **classes e orientação a objetos** (`class Nome(Base):`, `__init__`, `self`, herança, métodos ligados, atributos de instância/classe, `isinstance`, `__str__`/`__repr__`), ficheiros (`open` com modos `"r"`, `"w"`, `"a"`, `.read()`, `.readlines()`, `.write()`, `.close()` e `with open(...) as f:`).
   - Controlo de fluxo e expressões: `if`/`elif`/`else`, `while`, `for`, `break`, `continue`, `pass`, `try`/`except`/`else`/`finally`, `raise`, `assert`, `return`, `lambda`, `super()`, list e dict comprehensions, e slicing.
   - Built-ins essenciais (`print`, `len`, `range`, `int`, `float`, `str`, `bool`, `list`, `dict`, `tuple`, `abs`, `min`, `max`, `sum`, `sorted` com `key`/`reverse`, `map`, `filter`, `any`, `all`, `chr`, `ord`, `hex`, `bin`, `oct`, `divmod`, `pow`, `enumerate`, `zip`, `reversed`, `round`, `type`, `isinstance`, `input`, `open`) e métodos de `str`, `list` e `dict`.
   - **CLI completa**: `python ficheiro.py [args]`, `python -c "código" [args]`, `python -m <modulo> [args]` (incluindo **`python -m http.server [porta]`** e **`python -m new <api|gui|cli> <pasta>`** para gerar projetos prontos a correr!), `python --version` / `-V`, `python -` (lê de pipe `|`), e REPL interativo (`python`).
   - **Sistema de `import` real** (`import mod [as alias]`, `from mod import nome [as alias]`): carrega módulos `.py` locais da pasta do projeto e módulos nativos embutidos (`programs/python/stdlib.rs`):
     - `json` (`loads`, `dumps`)
     - `math` (`pi`, `e`, `sqrt`, `sin`, `cos`, `floor`, `ceil`, `fabs`, `pow`)
     - `os` (`mkdir`, `os.path.join`, `os.path.exists`, `os.path.basename`, `os.path.dirname`, `os.path.splitext`)
     - `sys` (`argv`, `exit`)
     - `time` (`time`, `sleep`)
     - `http` (`http.serve(port, handler, max_requests=0)`, `http.get(url)` e `http.post(url, body, content_type="application/json")` sobre sockets e TLS nativos do vibeOS)
     - `random` (`random()`, `randint(a, b)`, `choice(seq)`, `shuffle(lst)` ligado a `system::random`)
     - `ui` (`ui.window(title, width, height)` com `.clear()`, `.rect()`, `.circle()`, `.line()`, `.text()`, `.show()`, `.wait(ms)` e `.close()` sobre janelas nativas do vibeOS)
     - `csv` (`reader`, `format_row`, `dumps`)
     - `re` (`search`, `match`, `findall`, `sub`)
     - `datetime` (`now()`, `today()` ligados ao relógio local do vibeOS, serializáveis em `json.dumps`)
     - `vibeos` (`date()`, `memory()`, `clipboard()`, `copy(text)` — acesso estruturado ao estado do OS)
     - `collections` (`Counter`, `most_common`)
     - `itertools` (`chain`, `islice`, `repeat`, `product`)
     - `db` (`create_table`, `insert`, `select`, `update`, `delete`, `tables` — base de dados documental persistente em disco no `vibeFS`)
     - `hashlib` (`sha256` reutilizando o SHA-256 nativo do kernel)
     - `base64` (`b64encode`, `b64decode`)
     - `urllib.parse` (`quote`, `unquote`, `urlencode`)
   - Erros de sintaxe e execução com **ficheiro e linha exatos** (`File "<ficheiro>", line <N>`) e reporte ao Editor via `system::report`.
   - Modo interativo (REPL `>>> `) quando chamado sem argumentos (`python`).

2. **Integração no vibeOS**:
   - `src/built_in.rs`: binário `python` embutido no kernel.
   - `src/rights.rs`: `.py` reconhecido como linguagem de primeira classe (`rights::language`), permitindo ler e escrever ficheiros na pasta do próprio projeto.
   - `src/editor.rs` e `src/apps/editor.rs`: realce de sintaxe Python (comentários `#`, strings `'...'`/`"..."`, keywords), execução direta com `Correr` / `Ctrl+R`, e destaque visual em vermelho na linha com erro via `Checker`.
   - `src/shell.rs`: execução via `python exemplo.py`, `./exemplo.py` ou `exemplo.py`.

3. **Exemplos incluídos**:
   - `/exemplos/relatorio.py` + `/exemplos/dados.txt`: lê `dados.txt` na pasta do projeto, calcula total, média, mínimo e máximo, imprime o resumo e guarda `/exemplos/resultado.txt`.
   - `/exemplos/servidor.py`: servidor HTTP/API JSON nativo em ~14 linhas (`import http, json, math`) a servir `/` e `/api` na porta `8000` (acessível no Navegador do vibeOS e no Mac em `http://localhost:8000`).
   - `/exemplos/janela.py`: app gráfica nativa interativa em ~24 linhas (`import ui, random`) que abre janela no vibeOS, desenha formas/texto e cria círculos coloridos ao clicar.
   - `/exemplos/tarefas.py`: gestor de tarefas persistente (`add`, `list`, `done`, `del`) construído sobre `import db`.
   - `/exemplos/agente.py`: agente IA nativo (`--url`, `--model`, `--file`, `--history`) ligado a Ollama/LLM por `http.post` com histórico persistente em `agente.db`.
   - `/exemplos/painel.py`: painel gráfico interativo de Sistema & Tarefas (`import ui, db, vibeos, datetime`) com relógio, RAM livre e lista clicável de `tarefas.db`.

4. **Teste repetível em QEMU (`tests/smoke_python.py`, `make smoke-python`)**:
   - 27 verificações automáticas: Terminal, escrita/atualização de ficheiros, `import` multi-ficheiro (`util.py` + `json` + `math` + `os` + `sys`), servidor HTTP em Python respondendo JSON real ao Mac, erros de sintaxe/execução com ficheiro e linha, interrupção `Ctrl+C`, execução no Editor (`Ctrl+R`) e destaque visual de erro na linha 2.

## Como experimentar

```bash
# Compilar o kernel com Python nativo
make build/vibeos.elf

# Correr o teste end-to-end em QEMU (Terminal + Editor + erros + Ctrl+C)
make smoke-python

# Experimentar interativamente no ambiente gráfico
make desktop
```

Dentro do vibeOS:
1. No **Terminal**:
   ```
   examples
   cd /exemplos
   python relatorio.py
   cat resultado.txt
   ```
2. No **Editor**:
   - Abre `/exemplos/relatorio.py`, prime `Ctrl+R` (ou clica em **Correr**), altera uma linha, volta a correr e vê o resultado atualizado.
   - Introduz um erro de sintaxe (ex.: `if True` sem `:`) — o Editor destaca a linha a vermelho e mostra o erro na barra de estado.
   - Para testar interrupção: corre um script com `while True:` / `    pass` no Terminal e prime `Ctrl+C`.

## Limitações conhecidas (primeiro marco)

- Não inclui `pip`, NumPy ou biblioteca padrão completa do CPython.
- Depuração passo-a-passo (`Uma linha` / `Ctrl+P`) continua exclusiva de `.vibe`/`.s`.
