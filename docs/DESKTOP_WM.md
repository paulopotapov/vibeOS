# Gestão de Janelas Moderna no Desktop — Entrega Gemini

## O que foi entregue (`src/desktop.rs`)

1. **Alternar entre janelas (`Alt+Tab` e `Ctrl+Tab`)**
   - Alterna o foco entre janelas abertas na mesa ativa, trazendo-as para a frente e restaurando automaticamente se estiverem minimizadas.

2. **Minimizar janelas para a Dock**
   - Botão âmbar (`0xF2B84B`) na barra de título (sem deslocar os botões Fechar `0xFF6B6B` e Maximizar `0x4FD18B`).
   - Atalho **`Alt+M`** (não colide com `Ctrl+M` do Navegador).
   - Janelas minimizadas continuam vivas, mostram um ponto âmbar na dock e são restauradas ao clicar no ícone da dock (sem duplicar a app) ou via `Alt+Tab` / `Ctrl+Tab`.

3. **Split-Screen & Maximizar**
   - **`Alt+Left`**: encosta a janela à metade esquerda do ecrã.
   - **`Alt+Right`**: encosta a janela à metade direita do ecrã.
   - **`Alt+Up`**: alterna entre maximizar e restaurar o tamanho anterior.
   - **`Alt+Down`**: restaura o tamanho anterior.

## Como testar

```bash
make build/vibeos.elf
make test
python3 tests/smoke_wm.py qemu-system-aarch64 build/vibeos.elf
```
