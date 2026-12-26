# Segurança do vibeOS — passagem de trabalho ao Claude

Base revista em 26 de dezembro de 2026 no ramo `claude/project-thread-oczck2`, commit `1395875803adafa9ec3ab50092e20221c0a1faf5`. Para comparar com a base, usar `git diff 1395875 HEAD`. A alteração mantém o navegador experimental. Continua a ser prudente usar só contas de teste.

## Alterações e decisões

| Área | Comportamento e localização |
| --- | --- |
| Navegação | Em `programs/navegador.rs`, `load` deixou de repetir o GET em HTTP quando a porta HTTPS recusa a ligação. Um erro de página deixa de ter indicador verde. HTTP explícito continua disponível. `request` recusa subrecursos HTTP de páginas HTTPS. |
| Formulários | `Browser::submit` inspeciona os campos antes de codificar. Com `Field::Secret`, exige página HTTPS, POST e destino com o mesmo esquema, nome e porta. Bloqueia também outro destino HTTPS, mesmo legítimo. Não há exceção por confirmação. Scripts com acesso ao campo continuam a poder ler o seu valor. |
| Redirecionamentos | Em `src/http.rs`, `Request::send` recusa qualquer descida HTTPS para HTTP e 307/308 para outra origem com corpo ou método diferente de GET/HEAD. Os erros têm mensagens no navegador, no kernel e em `programs/vibe/runtime.rs`. |
| Cookies | `Cookies::learn` limita ao anfitrião exato e impede que HTTP substitua ou apague cookies Secure com o mesmo nome. Controlos ASCII são recusados. Navegações GET entre origens excluem Strict. Pedidos de páginas web a outra origem que sejam POST ou subrecursos não recebem cookies. É uma política conservadora, sem lista de sufixos públicos e sem suporte completo a SameSite=None, SSO ou partilha entre subdomínios. |
| Entropia | `src/random.rs` recusa respostas virtio vazias ou demasiado grandes e verifica o prazo exterior. A nova chamada `SECURE_RANDOM` (44, em `src/abi.rs` e `src/syscalls.rs`) dá 32 bits de `random::fill` ou erro. `scripts.rs`, `dom.rs` e `dom/network.js` propagam a falha a getRandomValues e randomUUID. O destino só é copiado no fim. A chamada antiga RANDOM mantém o comportamento não criptográfico. Reconstruir kernel e navegador juntos. |
| Limites | `src/tls/mod.rs` permite até oito CCS antes do Finished do servidor, zero depois. Máximo de 16 certificados não vazios verificado durante a leitura da lista. Limite de 128 registos sem entregar dados por leitura. AES-GCM recusa processar mais registos com a mesma chave após 2^24, sem iniciar KeyUpdate. O KeyUpdate recebido continua suportado. |
| Tempo | `Stream::now_ms` usa o relógio monotónico nas implementações de produção. Verificação de 30 s durante as leituras do handshake e de cada leitura TLS, 120 s por resposta HTTP, 16 respostas provisórias e orçamento de 64 KiB para trailers. As verificações ocorrem entre leituras. Uma chamada bloqueante pode ultrapassar o prazo até regressar. O relógio predefinido dos streams simulados é zero. |
| X.509 | `src/tls/x509.rs` rejeita extensões repetidas, datas impossíveis, inteiros de série não canónicos e bytes excedentes nas estruturas de extensões processadas. Não é uma implementação integral do perfil PKIX. |

## Revogação e confiança

`src/network.rs` lê ficheiros locais com extensão `.crl` em `/certificados` separadamente das autoridades. Instalar apenas listas completas e diretas em DER, no máximo 32 listas e 4 MiB no total. Para converter uma lista PEM usar `openssl crl -in lista.pem -outform DER -out emissor.crl`. Substituir a versão antiga quando renovar. Listas inválidas podem interromper ligações. A leitura falhada do diretório, salvo diretório ausente, também impede o HTTPS.

Em `Certificate::allowed_by_crl` a correspondência é pelo nome DER do emissor e a assinatura é verificada com a chave do emissor da cadeia. Verificam-se thisUpdate, nextUpdate, cRLSign do intermediário se keyUsage existir e o número de série da folha ou intermediário. Listas delta, indiretas ou de âmbito restrito não são suportadas. Uma lista aplicável inválida ou caducada bloqueia a cadeia. Emissores diferentes com o mesmo nome podem levar a recusas conservadoras.

**Sem lista para o emissor, o estado continua desconhecido e a cadeia pode ser aceite.** Não foram incluídas listas públicas nem um serviço de distribuição. A próxima prioridade é assegurar cobertura e renovação autenticada, proteção contra versões antigas e decisão explícita quando não há dados atuais. As ligações já abertas não são revalidadas ao alterar ficheiros. Não apresentar este mecanismo como cobertura geral de revogação ou como OCSP.

O ficheiro original `src/tls/roots.bin` foi reproduzido byte a byte com `certifi/cacert.pem` da distribuição certifi 2026.11.20 no PyPI, sem alterar as raízes. Isto demonstra equivalência, não a história da geração original. A partir do PEM extraído, correr `python3 tools/roots.py caminho/cacert.pem --check`. Para atualizações, rever as inclusões e exclusões, atualizar o hash e versão em `tools/roots.py`, regenerar sem --check e repetir a comparação.

- SHA-256 do PEM `bb92c6ac31c92f4f553bffd6bf093db02c858c23e111b0b4df9bafa3fdbe00d1`
- SHA-256 do binário com 112 entradas `9433260d14eb85374c701c4ffc51825a954c2a364cf81fed0f31ce5d2db8ca8e`

## Validação

- `make test` compila testes do anfitrião, assembler e PDF. Os testes novos estão em `tests/host.rs`, `tests/scripts.rs`, `tests/secure.rs` e nos módulos TLS. Incluem contagem de pedidos em redirecionamentos, política de cookies, prazo simulado, WebCrypto indisponível, extensões repetidas, calendário, CCS e contador AES.
- `make test-https` usa OpenSSL e certificados temporários. `VIBE_TEST_CRL` só é lido pelo cliente de teste. Em `tests/secure.py` correr os casos CRL antes da simulação de corrupção de tráfego. A primeira tentativa após essa simulação falhou no caso válido. A ordem atual isola o teste de revogação do estado dessas ligações.
- `make smoke-browser` e `make smoke-network` exercitam a imagem ARM64 em QEMU. O servidor de teste do navegador indica Content-Length em HTTPS para o fim do corpo não depender do encerramento do socket. O teste verifica ausência do POST de palavra-passe em HTTP e receção com cookie em HTTPS.
- Ainda falta injetar respostas vazias de virtio-rng em QEMU, verificar a instalação e renovação de CRL no disco da VM e testar fluxos reais de autenticação federada com contas descartáveis. Não houve auditoria independente das alterações nem prova de tempo constante.

Referências de projeto — [RFC 8446](https://www.rfc-editor.org/rfc/rfc8446.html) e [RFC 5280](https://www.rfc-editor.org/rfc/rfc5280.html).

### Resultado nesta revisão

Compilação ARM64 concluída. A execução conjunta de `make -j3 test-https test smoke-browser smoke-network` terminou com código 0, incluindo os testes HTTPS com OpenSSL, os dois cenários QEMU, 202 testes do anfitrião, os testes de assembler e 10 de PDF. Depois de acrescentar os dois últimos casos de cookies Strict e prazo, recompilei `tests/host.rs` com as opções de `make test` e os 204 testes passaram. O comando de verificação das raízes confirmou as 112 entradas. Não foi executado o alvo mais amplo `make check`.
