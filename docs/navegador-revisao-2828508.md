# Revisão do navegador a partir de 2828508

## Aviso de cookies

No ChatGPT, a folha de recurso em `noscript` era retirada quando o JavaScript arrancava. A folha restante chegava por HTTP 200, mas a ligação de preload ficava sem o evento de conclusão. Sem a promoção da ligação pelo JavaScript da página, o contentor fixo tinha `top: 61px` e `bottom: auto`, e o diálogo ficava com 32 px.

O navegador entrega um evento de conclusão aos preloads de folhas recolhidos ao abrir a página. Só o elemento com `rel=stylesheet` aplica o CSS. A propriedade `link.sheet` passa a identificar a folha carregada e o seu elemento de origem. O acesso às regras de folhas externas permanece indisponível. A implementação não cobre toda a semântica de CSSOM nem preloads inseridos mais tarde.

O caso pequeno `tests/paginas/estilos/aviso.html` compara a geometria do contentor, do scroll e do diálogo com o Chromium. O teste em QEMU verifica o evento de preload, a promoção para stylesheet, a consulta de `link.sheet` e o estilo aplicado.

Na página real, a captura final mostra a descrição e os dois botões. A consola ainda regista um erro no posicionamento por âncoras do site. O teste visual parou antes de carregar em qualquer botão do aviso ou de usar a caixa de conversa.

## Membros privados

Retirei a implementação alternativa só dos ficheiros do motor de JavaScript. Depois apliquei, por ordem, as alterações de `1a04a9b`, `a39293d`, `aa7008b` e `c501564`, preservando a implementação de NamedNodeMap que já estava no ramo.

A saída das 69 linhas de `tests/js/privados.js` é igual à do Node v26.8.2. A suite de páginas do navegador inclui `tests/paginas/web/privados.html`. Ficam fora desta validação outros casos da norma, incluindo a ordem de avaliação quando nomes calculados de métodos e campos estão intercalados.

## Teste visual no Mac

Na pasta desta revisão, correr `make desktop SHARE=`. No terminal `vibeOS>`, escrever `abrir https://chatgpt.com/`. Na janela QEMU, verificar o título, a descrição e os dois botões do aviso.

## Resultado das verificações

`make test` passou com 229 testes do anfitrião, um teste de desempenho ignorado conforme a configuração anterior, os testes de assembler e 10 de PDF. `claude.ai/login` abriu e respondeu a `ler`. O recurso Google Identity devolveu HTTP 403. Não houve tentativa de autenticação.

`make smoke-browser` passou, incluindo a transição de preload para stylesheet, o teste HTTPS do formulário e as verificações de cookies e de memória.
