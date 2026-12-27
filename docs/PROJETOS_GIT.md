# Projetos e Git no vibeOS — Entrega Gemini

## O que foi entregue

Percurso completo de gestão de projetos e revisões no vibeOS, desde a importação de um repositório público por HTTPS até à exportação de um `.patch` aplicável pelo Git no Mac:

1. **Motor de Diff e Patch (`src/diff.rs`)**
   - Diff unificado compatível com `git apply` (`diff --git`, `new file mode 100644`, `deleted file mode 100644`, `---`/`+++`, hunks `@@ -a,b +c,d @@` com 3 linhas de contexto, `\ No newline at end of file` e deteção de binários).
   - Algoritmo LCS com limite de memória para `#![no_std]` e fallback seguro para ficheiros grandes.
   - Formatação de `.patch` (`format_patch`) testada diretamente contra `git apply`.

2. **Núcleo de Projetos, Importação HTTPS e Revisões (`src/project.rs`)**
   - **Importação HTTPS nativa (`project::import`)**: suporta URLs públicos HTTPS de GitHub (`https://github.com/<owner>/<repo>[/tree/<ref>]`), GitLab e arquivos `.zip` diretos.
     - Recusa `http://`, `ssh://`, `git@`, `file://` e credenciais embutidas (`user:pass@`).
     - Nunca executa código do repositório importado nem pede credenciais.
     - Reporta progresso em tempo real (`Connecting`, `Downloading`, `Unpacking`, `SavingBaseline`) e suporta cancelamento limpo (`Ctrl+C` no Terminal / `Esc` ou fechar janela na app), revertendo a pasta parcial em caso de erro ou cancelamento.
   - **Revisões locais em `.vibeproj/`**: guarda a base importada (`r0`) e cada revisão local (`r1`, `r2`, ...) em `/projetos/<nome>/.vibeproj/`.
   - **Restauro seguro (`project::restore`)**: antes de restaurar uma revisão anterior, verifica se existem alterações pendentes; se existirem, guarda-as automaticamente numa revisão de backup (`backup: alterações pendentes antes de restaurar r<N>`) para nunca perder trabalho.
   - **Exportação para Git (`project::export_patch`)**: gera um `.patch` cumulativo (`r0 -> rev`) em `/projetos/<nome>-r<rev>.patch` e, opcionalmente (`--partilha` / `Computador`), copia-o diretamente para a pasta partilhada do Mac via VirtIO-9P (`partilha/`).

3. **Interface Gráfica — App `Projetos` (`src/apps/projects.rs`, `src/apps/mod.rs`)**
   - Registada na barra de aplicações (`APPS`).
   - Vistas de **Projetos**, **Alterações/Ficheiros** (clicar abre ficheiros no **Editor** ou pastas nos **Ficheiros**), **Diff** (com cores `+`/`-`/`@@` e scroll) e **Histórico** (clicar restaura com backup automático).
   - Importação por URL HTTPS com cartão de progresso e cancelamento por `Esc`, criação de revisões locais e exportação de `.patch` (incluindo envio automático para `partilha/` quando ativa).
   - Atualização automática via `files::generation()` quando ficheiros são editados no Editor ou Terminal.

4. **Interface de Terminal e Agente (`src/shell.rs`)**
   - Comando `projeto` com saída textual estruturada e determinística (sem depender de ler o ecrã):
     - `projeto importar <url-https> [nome]`
     - `projeto listar`
     - `projeto estado [caminho]`
     - `projeto diff [caminho] [rev]`
     - `projeto guardar "<mensagem>" [caminho]`
     - `projeto historico [caminho]`
     - `projeto restaurar <rev> [caminho]`
     - `projeto exportar [caminho] [rev] [--partilha]`
     - `projeto abrir [caminho]`

5. **Testes (`tests/host.rs`, `tests/smoke_projects.py`, `Makefile`)**
   - Testes unitários de `src/diff.rs` integrados em `make test`.
   - Teste end-to-end em QEMU (`make smoke-projects`): cria um repositório Git real no Mac, serve-o por HTTPS TLS 1.3, importa-o dentro do vibeOS, valida recusas de segurança, edita e cria ficheiros, verifica estado/diff, guarda `r1`, cria alterações pendentes, restaura `r0` confirmando o backup automático `r2`, volta a `r1`, exporta para `partilha/` e confirma com `git apply --check` e `git apply` no Mac que o repositório fica idêntico.

## Arquitetura: o que corre no vibeOS vs no Mac

- **100% nativo no vibeOS**:
  - Transferência HTTPS (TLS 1.3), descompressão `.zip`, escrita em `vibeFS`, deteção de alterações (`estado`), cálculo de `diff` unificado, histórico de revisões locais (`.vibeproj/`), restauro seguro com backup automático, geração do ficheiro `.patch` e cópia via VirtIO-9P para `partilha/`.
- **No Mac (integração explícita e opcional)**:
  - Aplicação do ficheiro `.patch` exportado em `partilha/<projeto>-r<rev>.patch` sobre o repositório Git no Mac com `git apply <ficheiro.patch>`.
  - Não existe nenhum daemon obrigatório no Mac nem execução automática de comandos no host.

## Como testar

```bash
# Compilar o kernel
make build/vibeos.elf

# Testes unitários no host (inclui diff.rs)
make test

# Teste end-to-end em QEMU + validação com git apply no Mac
make smoke-projects

# Arranque interativo com ambiente gráfico e pasta partilha/
make desktop
```

## O que ficou por resolver / próximos passos

- **Ficheiros binários em `.patch`**: o diff deteta binários e emite `Binary files ... differ`, mas ainda não gera patches binários (`GIT binary patch` base85) aplicáveis pelo `git apply`.
- **Tarballs (`.tar.gz`)**: a importação nativa usa `.zip` (suportado por GitHub, GitLab e servidores diretos); repositórios que só exponham `.tar.gz` ou protocolo Git smart-HTTP (`git-upload-pack`) ainda não são suportados nativamente.
- **Cancelamento de importação no teste QEMU**: o cancelamento está implementado em `project::import` (via `scheduler::is_doomed()` / `Esc`), mas `smoke_projects.py` ainda não inclui um caso dedicado de interrupção a meio da transferência (como `/calado` em `smoke_network.py`).
- **Botão contextual em `Ficheiros`**: a app `Projetos` abre pastas nos `Ficheiros` e ficheiros no `Editor`, mas a app `Ficheiros` ainda não mostra um atalho contextual `"Projeto"` quando navega para dentro de uma pasta com `.vibeproj/`.
