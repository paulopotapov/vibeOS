"""Usa o navegador só a partir do terminal: abrir, ler, clicar, escrever, e ver se a resposta
diz a verdade."""

import http.server
import sys
import tempfile
import threading
import time

from smoke_desktop import eventually
from vm import Desktop, check

BADGE = 0xFFB000
asked: list[str] = []

PAGES = {
    "/": '<title>Entrada</title><h1>Olá</h1><p>Vai à <a href="/loja">loja</a> ou <a href="/nada">a lado nenhum</a>.<p>'
    '<form action="/entrar" method="post"><label>Nome <input name="nome"></label> <label>Senha <input type="password" name="senha"></label> <button>Entrar</button></form>',
    "/loja": "<title>Loja</title><button disabled>Comprar</button>",
    "/entrar": "<title>Entraste</title><p>Olá outra vez.",
    # Um elemento que não é um botão mas ouve cliques, e outro que só responde passado um bocado.
    "/programa": '<title>Programa</title><div id="a">Conta</div><p id="b">0</p><button id="c" type="button">Devagar</button><p id="d"></p>'
    '<script>let vezes = 0; a.addEventListener("click", () => { b.textContent = ++vezes; });'
    'c.onclick = () => setTimeout(async () => { d.textContent = await (await fetch("/dados")).text(); }, 300)</script>',
    "/dados": "já cá está",
}


class Site(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_: object) -> None:
        pass

    def do_GET(self) -> None:
        asked.append(self.path)
        if self.path == "/lenta":
            time.sleep(30)
        page = PAGES.get(self.path)
        body = (page or "<title>Nada</title>Não há nada aqui.").encode()
        self.send_response(200 if page else 404)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self) -> None:
        asked.append(self.path + " " + self.rfile.read(int(self.headers["Content-Length"])).decode())
        self.path = "/entrar"
        self.do_GET()


def main(qemu: str, image: str) -> None:
    site = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=site.serve_forever, daemon=True).start()
    home = f"http://10.0.2.2:{site.server_port}"
    extra = ("-netdev", "user,id=net", "-device", "virtio-net-device,netdev=net", "-device", "virtio-rng-device")
    with tempfile.TemporaryDirectory() as folder, Desktop(qemu, image, folder, extra=extra) as vm:
        vm.boot()

        def says(what: str, command: str, *wanted: str) -> None:
            answer = vm.run(command, timeout=30)
            check(what, all(text in answer for text in wanted), answer)

        def exactly(what: str, command: str, wanted: str) -> None:
            answer = vm.run(command, timeout=30).strip()
            check(what, answer == wanted, answer)

        exactly("sem navegador", "ler", "falhou: o navegador não está aberto; usa abrir <sítio>")
        exactly("abre a loja dos exemplos", "abrir /exemplos/loja.html", 'Abriu "Loja de ténis"\n/exemplos/loja.html')
        says("lê-a em texto limpo", "ler", "PÁGINA: Loja de ténis\nENDEREÇO: /exemplos/loja.html\n\n# Loja de ténis\n\n[campo 1] Procurar: (vazio)", "- Ténis azuis, 49,90 euros [botão 3] Juntar ao carrinho\n")
        check("sem os programas dela", "function" not in vm.run("ler"))
        exactly("um clique que muda a página", "clicar 3", 'Carreguei no botão 3 "Juntar ao carrinho". Mudou na página:\n+ [link 8] Ver o carrinho (1)\n- [link 7] Ver o carrinho (0)')
        exactly("um número que já não existe", "clicar 7", "falhou: o que tinha o número 7 já não está na página; usa ler para ver os números")
        exactly("um que nunca existiu", "clicar 99", "falhou: não há nada com o número 99; usa ler para ver os números")
        says("escreve num campo, e a página responde", "escrever 1 corrida", 'Escrevi no campo 1 "Procurar".', "- Chinelos, 12,50 euros [botão 6]")
        says("o que volta traz o mesmo número", "escrever 1", "+ Chinelos, 12,50 euros [botão 6]")
        exactly("escolhe uma opção", "escrever 2 41", 'Escolhi "41" na escolha 2 "Tamanho".')
        exactly("que tem de existir", "escrever 2 50", 'falhou: não há a opção "50"; há 37, 38, 39, 40, 41')
        exactly("num botão não se escreve", "escrever 3 ola", "falhou: aí não se escreve; usa clicar")
        exactly("uma ligação dentro da página", "clicar 8", 'Abriu "Carrinho"\n/exemplos/loja.html#carrinho')
        says("com o que lá se pôs", "ler | find ténis", "1 x Ténis azuis, tamanho 41 [botão 9] Tirar")
        says("a página diz alguma coisa", "clicar 10", 'A página diz: "Obrigado! Seriam 49,90 euros."')
        exactly("um botão desligado", "clicar 10", "falhou: o botão 10 está desligado")
        exactly("volta atrás", "voltar", 'Abriu "Loja de ténis"\n/exemplos/loja.html')

        badges = lambda: vm.picture().count(BADGE, (0, 100, Desktop.WIDTH, 600))
        time.sleep(1.5)
        check("os números estão escondidos", badges() == 0, badges())
        exactly("mostram-se", "numeros", "Os números estão à vista na página.")
        eventually("por cima da página", lambda: badges() > 400)
        exactly("e escondem-se", "numeros nao", "Os números estão escondidos.")
        eventually("sem deixar nada", lambda: badges() == 0)
        vm.click(*vm.window())
        vm.keys("ctrl-n")
        eventually("também com Ctrl+N", lambda: badges() > 400)
        vm.keys("ctrl-n")

        exactly("uma página da rede", f"abrir {home}/", f'Abriu "Entrada"\n{home}/')
        exactly("que não existe", "clicar 2", "falhou: o site respondeu 404: essa página não existe")
        exactly("e volta-se", "voltar", f'Abriu "Entrada"\n{home}/')
        exactly("e segue-se outra", "clicar 1", f'Abriu "Loja"\n{home}/loja')
        exactly("com um botão que nunca se liga", "clicar 1", "falhou: o botão 1 está desligado")
        vm.run("voltar")
        exactly("escreve o nome", "escrever 3 Ana Maria", 'Escrevi no campo 3 "Nome".')
        exactly("e a senha", "escrever 4 segredo", 'Escrevi no campo 4 "Senha".')
        says("que não se lê", "ler", '[campo 3]: "Ana Maria"', "[campo 4]: (escondido)")
        check("nem fica no registo", "segredo" not in vm.run("log"))
        exactly("e manda com Enter", "enviar 4", f'Abriu "Entraste"\n{home}/entrar')
        check("o site recebeu tudo", "/entrar nome=Ana+Maria&senha=segredo" in asked, str(asked))

        exactly("um site que não existe", "abrir http://10.0.2.2:1/", "falhou: ninguém atende nesse endereço")
        vm.run(f"abrir {home}/programa")
        exactly("o que ouve cliques também é um botão", "clicar 1", 'Carreguei no botão 1 "Conta". Mudou na página:\n+ 1\n- 0')
        exactly("espera pelo que a página vai buscar", "clicar 2", 'Carreguei no botão 2 "Devagar". Mudou na página:\n+ já cá está')

        vm.send(f"abrir {home}/lenta\r")
        eventually("uma página que não chega", lambda: "/lenta" in asked)
        vm.send("\x03")
        vm.until("vibeOS> ")
        vm.keys("esc")
        time.sleep(0.5)
        exactly("Ctrl+C larga-a, e Escape desiste dela", "clicar 1", 'Carreguei no botão 1 "Conta". Mudou na página:\n+ 2\n- 1')

        x, y = vm.window()
        vm.click(x + 18, y - 16)
        eventually("fecha-se a janela", lambda: "avegador" not in vm.run("tasks"))
        exactly("e deixa de haver a quem dar ordens", "ler", "falhou: o navegador não está aberto; usa abrir <sítio>")

        # Numa janela do Terminal, ficam as duas lado a lado e continua-se a escrever.
        vm.run("open terminal")
        eventually("abre-se um terminal", lambda: vm.picture().count(0xD8DBE8, (0, 60, Desktop.WIDTH, 600)) > 50)
        time.sleep(0.5)
        for letter in "abrir /exemplos/loja.html\nclicar 3\nnumeros\n":
            vm.keys({"/": "shift-7", " ": "spc", ".": "dot", "\n": "ret"}.get(letter, letter))
        half = Desktop.WIDTH // 2
        eventually("o navegador à esquerda", lambda: vm.picture().count(BADGE, (0, 100, half, 600)) > 400)
        check("e o terminal à direita", vm.picture().count(0xD8DBE8, (half, 60, half, 600)) > 300 and vm.window()[0] >= half)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
