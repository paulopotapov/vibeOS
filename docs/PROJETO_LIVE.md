# Projeto Live

## Importar e correr um site

No terminal do vibeOS:

```text
projeto importar https://github.com/mdn/beginner-html-site-styled demo
projeto correr /projetos/demo
open editor /projetos/demo/index.html
```

Também podes abrir a app **Projetos** na barra, escolher o projeto e carregar em **Correr**. A janela acompanha os ficheiros da pasta enquanto estiveres na sua página inicial. Guarda no Editor com **Ctrl+S** para veres a alteração. Na app **Projetos**, usa **Guardar rev** e **Exportar** para entregar a revisão ao Git no Mac.

## React e TypeScript no Mac

A demo incluída tem um botão que conta cliques. O Node e o Vite correm no Mac. O navegador e a interface correm no vibeOS.

No Terminal do Mac, a partir da raiz deste repositório:

```sh
cd examples/live-react
npm ci --ignore-scripts
npm run build
npm run preview
```

Mantém esse terminal aberto. Noutro terminal do Mac, a partir da raiz do repositório, arranca o vibeOS com `make desktop SHARE=`. Em `vibeOS>`:

```text
projeto ver-mac 5173
```

Carrega no botão e confirma que a contagem muda. O comando `ver-mac` só abre o endereço da VM que aponta para o Mac. Não lança programas no Mac. O servidor da demo escuta apenas na interface local. Para o parar, usa **Ctrl+C** no terminal onde lançaste o Vite. Só inicia código de projetos em que confies.

### Trabalhar no VS Code

Abre a pasta `examples/live-react` no VS Code do Mac. Depois de instalares as dependências, podes usar a tarefa **Projeto Live: servir no Mac para o vibeOS** para compilar e servir a página. O ficheiro do botão está em `src/main.tsx`. Depois de o editares, volta a compilar com a tarefa **Projeto Live: compilar React** e pede a página outra vez no vibeOS. Podes deixar o servidor aberto.

Os ficheiros importados no vibeOS vivem no disco da VM. Para levar uma revisão ao Mac, usa o .patch exportado em **Projetos**. A demo local do Mac pode ser aberta diretamente no VS Code. Nesta etapa não há sincronização automática entre cópias.

## Testes

- `make smoke-projects` importa por HTTPS, abre a pré-visualização, guarda no Editor e confirma o HTML exportado ao aplicar o patch no Git do Mac.
- `make smoke-preview` confirma HTML e CSS na mesma janela depois de guardar.
- `make smoke-live-react` requer as dependências e o build da demo. Inicia o servidor local numa porta de teste e verifica que o botão reage ao clique no vibeOS.

O suporte nativo a Node e Python, e o editor VS Code dentro do próprio vibeOS, ficam para etapas seguintes. A configuração atual usa o VS Code instalado no Mac.

## Resultado desta integração

- Em QEMU, foi possível importar o exemplo público da MDN diretamente do GitHub e abrir a página com `projeto correr`.
- O teste da demo React também altera o texto do botão, recompila e confirma a mudança no Navegador. O servidor de desenvolvimento direto do Vite ainda não montou a demo no vibeOS. Usa o percurso de compilação e pré-visualização acima.
- A tentativa de abrir `vscode.dev` no vibeOS parou antes de carregar a página, com um erro ao estabelecer HTTPS. Ainda não foi possível validar o editor Web.
