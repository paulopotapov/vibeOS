# vibeOS Unificado — Entrega Gemini (`gemini/vibeos-unificado`)

Esta branch unifica todas as entregas Gemini num único kernel compilável e testado em QEMU:
- **Projetos & Git** (`src/project.rs`, `src/diff.rs`, `src/apps/projects.rs`, `projeto` na shell)
- **Python 3 Nativo** (`programs/python.rs`, `programs/python/`, stdlib `json`, `math`, `os`, `sys`, `time`, `http`, `random`, `ui`, `csv`, `re`, `datetime`, `vibeos`, `collections`, `itertools`, `db`, `hashlib`, `base64`, `urllib.parse`, `-m http.server`, `-m new`, e exemplos em `/exemplos/`)
- **Navegador com Favoritos, Histórico e WebSockets** (`Ctrl+D`/`Ctrl+B`/`Ctrl+H`, `vibe://favoritos`, `vibe://historico`, `smoke_navegador_extra.py`)
- **Gestor de Janelas Moderno** (`Alt+Tab`/`Ctrl+Tab`, minimizar para a dock com `Alt+M` ou botão âmbar, split-screen `Alt+Left`/`Alt+Right`/`Alt+Up`/`Alt+Down`)
- **Centro de Notificações Persistente** (`src/notifications.rs`, `Avisos (N)` na barra superior, `Alt+N`, botão `Limpar`)
- **Controlo de Volume & Mute na Barra Superior** (`Som XX%` / `Mudo` clicável, scroll `±5%`, `Alt+=` / `Alt+-`)

## Como testar

```bash
make build/vibeos.elf
make test
python3 tests/smoke_unified.py qemu-system-aarch64 build/vibeos.elf
python3 tests/smoke_wm.py qemu-system-aarch64 build/vibeos.elf
make smoke-python
python3 tests/smoke_navegador_extra.py qemu-system-aarch64 build/vibeos.elf
```
