# Navegador do vibeOS — Favoritos, Histórico e WebSockets (Entrega Gemini)

## O que foi entregue

1. **Favoritos Persistentes (`Ctrl+D`, `Ctrl+B`, `vibe://favoritos`)**
   - Módulo [programs/navegador/library.rs](../programs/navegador/library.rs) + integração em [programs/navegador.rs](../programs/navegador.rs).
   - Guardados em `/sites/favoritos.txt` (formato `<url>\t<título>`).
   - `Ctrl+D` guarda ou remove a página atual dos favoritos com confirmação na barra de estado (`"Guardado nos favoritos"` / `"Removido dos favoritos"`).
   - `Ctrl+B` ou navegar para `vibe://favoritos` abre uma página HTML interna com links clicáveis (com escaping HTML seguro e navegação cruzada para o histórico).

2. **Histórico Persistente (`Ctrl+H`, `vibe://historico`)**
   - Guardado automaticamente em `/sites/historico.txt` (últimas 100 páginas visitadas, mais recente primeiro, sem duplicar recarregamentos consecutivos).
   - Suporta tanto páginas Web (`http://`/`https://`) como ficheiros locais (`/nota.html`), ignorando iframes e recarregamentos automáticos de pré-visualização.
   - `Ctrl+H` ou navegar para `vibe://historico` abre o histórico clicável.

3. **Auditoria de WebSockets (RFC 6455) e APIs Web Modernas**
   - Confirmado que o motor do Navegador já implementa `WebSocket` (RFC 6455 em `programs/navegador/dom/sockets.js` + `transfers.rs`), `fetch`, `localStorage`, `indexedDB`, `URL`/`URLSearchParams`, `atob`/`btoa`, `queueMicrotask` e `structuredClone`.
   - Criada prova automatizada end-to-end em QEMU (`tests/smoke_navegador_extra.py`) que valida `new WebSocket("ws://10.0.2.2:<porta>/ws")` contra um servidor RFC 6455 real, confirmando envio (`"ola-ws"`), receção em `onmessage` e atualização do DOM (`"eco:ola-ws"`).

## Como testar

```bash
# Compilar o Navegador e o kernel
make build/programs/navegador build/vibeos.elf

# Teste dedicado de Favoritos, Histórico e WebSockets em QEMU (25 verificações)
python3 tests/smoke_navegador_extra.py qemu-system-aarch64 build/vibeos.elf

# Suíte completa do Navegador em QEMU
make smoke-browser
```

## Atalhos no Navegador
- `Ctrl+D`: guardar / remover página atual nos favoritos
- `Ctrl+B`: abrir `vibe://favoritos`
- `Ctrl+H`: abrir `vibe://historico`
