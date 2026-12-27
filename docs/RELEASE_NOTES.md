# vibeOS — Notas de Lançamento (`feat/os-evolution`)

## Funcionalidades entregues

### 1. Sistema de Temas Global (`src/desktop.rs`, `src/shell.rs`, `src/apps/preferences.rs`)
- Modos **`escuro`**, **`claro`** e **`contraste`** (alto contraste), persistidos em `/definicoes.txt`.
- Comando `theme [escuro|claro|contraste]` na shell e botões dedicados nas **Definições**.

### 2. Centro de Notificações Clicável & Fluxo `F12` (`src/notifications.rs`, `src/desktop.rs`)
- Histórico persistente em memória das últimas 30 notificações com indicador **`Avisos (N)`** na barra superior e atalho **`Alt+N`**.
- Notificações com ficheiro associado (como capturas de ecrã via `F12`) mostram indicador `>` e abrem diretamente o ficheiro ao clicar.
- Botão **`Limpar`** para esvaziar os avisos.

### 3. Controlo de Volume & Mute na Barra Superior (`src/desktop.rs`)
- Indicador clicável **`Som XX%` / `Mudo`** na barra superior (clique alterna mudo, scroll ajusta `±5%`, atalhos `Alt+=` e `Alt+-`).

### 4. Gestor de Janelas Moderno (`src/desktop.rs`)
- **`Alt+Tab` / `Ctrl+Tab`** para alternar entre janelas abertas (restaurando minimizadas automaticamente).
- **Minimizar para a Dock** (`Alt+M` ou botão âmbar na barra de título) com indicador âmbar na dock e restauro por clique sem duplicar janelas.
- **Split-Screen & Maximizar**: `Alt+Left`, `Alt+Right`, `Alt+Up` (alterna maximizar/restaurar) e `Alt+Down`.

### 5. Arranque Automático, `sysinfo` e Reutilização Imediata de Portas (`src/shell.rs`, `src/network.rs`)
- **`/arranque.sh`**: executado automaticamente uma vez no arranque interativo, ignorando comentários `#` e sem interromper o arranque em caso de erro.
- Comando **`startup`** (`startup`, `startup add <cmd>`, `startup clear`).
- Comando **`sysinfo`**: resumo estruturado de tema, tempo ligado, memória, disco, rede e tarefas.
- Correção em `src/network.rs`: `Server::open` liberta servidores terminados antes de `listen(port)`, eliminando falhas transitórias ao reiniciar rapidamente servidores na mesma porta.

### 6. Python 3 Nativo & Servidor HTTP/Web (`programs/python.rs`, `programs/python/`, `programs/exemplos/`)
- Interpretador Python 3 nativo `#![no_std]` integrado no Terminal e no Editor (`Ctrl+R`, destaque de sintaxe e erros por linha, interrupção por `Ctrl+C`).
- `http.serve` com suporte a corpo `POST` (`Content-Length`), handlers de 2 ou 3 argumentos, `http.json_response`, `http.html_response`, `http.parse_query`, cliente `http.get`/`http.post` e `python -m http.server`.
- Biblioteca nativa: `json`, `math`, `os`/`os.path`, `sys`, `time`, `http`, `random`, `ui` (janelas nativas), `csv`, `re`, `datetime`, `vibeos`, `collections`, `itertools`, `db` (base de dados persistente), `hashlib`, `base64`, `urllib.parse`.
- Exemplos prontos em `/exemplos/`: `relatorio.py`, `servidor.py`, `janela.py`, `tarefas.py`, `agente.py`, `painel.py`, `webapp.py`.

### 7. Navegador com Favoritos, Histórico e WebSockets (`programs/navegador/`)
- Favoritos persistentes em `/sites/favoritos.txt` (`Ctrl+D`, `Ctrl+B`, `vibe://favoritos`).
- Histórico persistente em `/sites/historico.txt` (`Ctrl+H`, `vibe://historico`).
- Validação ponta-a-ponta de `WebSocket` (RFC 6455) em QEMU.

## Verificação

```bash
make build/vibeos.elf
make test
python3 tests/smoke_theme.py qemu-system-aarch64 build/vibeos.elf
python3 tests/smoke_unified.py qemu-system-aarch64 build/vibeos.elf
python3 tests/smoke_sysinfo.py qemu-system-aarch64 build/vibeos.elf
python3 tests/smoke_wm.py qemu-system-aarch64 build/vibeos.elf
make smoke-python
python3 tests/smoke_navegador_extra.py qemu-system-aarch64 build/vibeos.elf
```
