"""O navegador numa janela, contra um site a correr aqui: vê-se o que ele pede ao
servidor e o que aparece no ecrã."""

import http.server
import pathlib
import re
import ssl
import sys
import tempfile
import threading
import time
import zlib

from certificates import AUTHORITY, P256, RSA, SITE, Certificates
from smoke_desktop import corner, eventually
from vm import Desktop, check

LINK, GOOD, WARNING, PAPER, PLUM = 0xB9B3EE, 0x4FD18B, 0xF2B84B, 0xFBFBFD, 0x8E4585
# A ligação é a primeira coisa de cada página, para se saber onde clicar.
INDEX = """<!doctype html><title>Início</title><a href="pasta/dois.html">Página dois</a>
<form action=/procura><input name=q placeholder="procura"><input type=hidden name=h value="a&amp;b"></form>
<form action=/entrar method=post><input name=nome><input type=password name=chave><button name=b value=1>Entrar</button></form>""" + "<p>linha" * 100


def png(width: int, height: int, color: int) -> bytes:
    """Uma imagem toda da mesma cor."""
    def chunk(kind: bytes, data: bytes) -> bytes:
        return len(data).to_bytes(4, "big") + kind + data + zlib.crc32(kind + data).to_bytes(4, "big")

    size = width.to_bytes(4, "big") + height.to_bytes(4, "big")
    rows = (b"\0" + color.to_bytes(3, "big") * width) * height
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", size + b"\x08\2\0\0\0") + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def gif(size: int, colors: list[int], wait: int, forever: bool) -> bytes:
    """Um quadrado que muda de cor de `wait` em `wait` centésimos."""
    # Os pontos são todos o número zero; o 4 recomeça a lista de códigos e o 5 acaba.
    codes = [4, 0, 0] * (size * size // 2) + [5]
    bits = sum(code << 3 * at for at, code in enumerate(codes))
    packed = bits.to_bytes(len(codes) * 3 // 8 + 1, "little")
    blocks = b"".join(bytes([len(packed[at:at + 255])]) + packed[at:at + 255] for at in range(0, len(packed), 255))
    side = size.to_bytes(2, "little")
    frames = b"".join(
        b"!\xf9\4\0" + wait.to_bytes(2, "little") + b"\0\0,\0\0\0\0" + side + side + b"\x81" + color.to_bytes(3, "big") + b"\0" * 9 + b"\2" + blocks + b"\0"
        for color in colors)
    return b"GIF89a" + side + side + b"\0\0\0" + (b"!\xff\x0bNETSCAPE2.0\3\1\0\0\0" if forever else b"") + frames + b";"


PAGES = {
    "/": ("text/html; charset=utf-8", INDEX),
    "/pasta/dois.html": ("text/html", "<title>Dois</title><p><a href='../tres'>Três</a>"),
    "/tres": ("text/html", "<p><a href='/ficheiro.bin'>um ficheiro</a>"),
    "/ficheiro.bin": ("application/octet-stream", "\0\1\2dados"),
    "/estragada": ("text/html", "<table><tr><td>" * 3000 + "</b></p><select><option>&#xffffffff;<!-- "),
    "/raiz.pem": ("text/plain", ""),
    "/fotos": ("text/html", "<img src=ameixa.png width=200 height=100><img src=ameixa.png width=50><img src=falta.png alt=falta><img src=lenta>"),
    "/ameixa.png": ("image/png", png(100, 60, PLUM)),
}
# Uma página que conta ao servidor tudo o que lhe acontece.
# Uma linha de cada vez, sempre no mesmo sítio, para o rato as encontrar.
FIELDS = """<!DOCTYPE html><style>body, form { margin: 0 } form > * { position: absolute; left: 0; margin: 0; width: 200px }</style><form action=/procura>
<input type=range name=b max=10 value=2 style="top: 5px; height: 16px"><input type=date name=d style="top: 50px; height: 22px">
<select multiple name=l size=4 style="top: 100px"><option>um<option>dois<option>tres<option>quatro</select>
<input type=number name=n value=5 style="top: 210px; height: 22px"></form>"""
PROGRAM = """<!doctype html><title>Programa</title><a href=/nunca id=a>carrega</a> <form id=f><input id=i></form><p id=p>
<script src=/codigo.js></script>
<script type=module>import { dois } from "/modulo.js"; diz("modulo", dois);</script>
<script>
a.onclick = event => { event.preventDefault(); diz("clique"); i.focus(); history.pushState(1, "", "/programa/dois"); };
i.oninput = () => diz("letra", i.value);
f.onsubmit = event => { event.preventDefault(); diz("enter"); };
onpopstate = () => diz("voltou", location.pathname);
onload = () => setTimeout(() => diz("tempo", document.readyState), 200);
fetch("/dados").then(answer => answer.json()).then(all => { p.textContent = all.nome; diz("dados", all.nome); });
fetch("OUTRO/fechado").then(() => diz("fechado", "abriu"), () => diz("fechado", "recusado"));
fetch("OUTRO/aberto").then(answer => answer.text()).then(text => diz("aberto", text));
localStorage.nome = "rui";
</script>"""
FOREVER = """<a href=/nunca id=a>carrega</a><script src=/codigo.js></script><script>
diz("guardado", localStorage.nome);
a.onclick = () => { diz("eterno").then(() => { for (;;); }); return false; };
</script>"""
PAGES["/codigo.js"] = ("text/javascript", "const diz = (what, more = '') => fetch(`/diz?${what}=${more}`);")
PAGES["/modulo.js"] = ("text/javascript", "import um from './pasta/um.js'; export const dois = um * 2;")
PAGES["/pasta/um.js"] = ("text/javascript", "export default 1;")
PAGES["/avisopreload"] = ("text/html", """<link id="late" rel="preload" as="style" href="/avisopreload.css">
<div id="notice"></div><script>
const link = document.getElementById("late");
link.addEventListener("load", () => {
    if (link.rel === "preload" && link.sheet === null) {
        fetch("/diz?preload=pronto");
        link.rel = "stylesheet";
    } else if (link.sheet && link.sheet.ownerNode === link
            && getComputedStyle(document.getElementById("notice")).height === "80px") {
        fetch("/diz?folha=aplicada");
    }
});
</script>""")
PAGES["/avisopreload.css"] = ("text/css", "#notice { height: 80px }")
PAGES["/dados"] = ("application/json", '{"nome": "ana"}')
PAGES["/eterno"] = ("text/html", FOREVER)
# Enquanto a folha não chega desenha-se o campo que já lá estava: fechava o navegador no claude.ai.
PAGES["/campo"] = ("text/html", """<input value=um><script src=/codigo.js></script><script>onload = () => setTimeout(() => {
const link = document.createElement("link"); link.rel = "stylesheet"; link.href = "/campo.css"; link.onload = () => diz("folha"); document.head.append(link); }, 300)</script>""")
PAGES["/campo.css"] = ("text/css", "input { color: red }")
asked: list[str] = []


class Site(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_: object) -> None:
        pass

    def do_GET(self) -> None:
        asked.append(self.path)
        if self.path == "/lenta":
            time.sleep(20)
        if self.path in ("/aberto", "/fechado"):
            asked.append(f"{self.path} {self.headers.get('Origin')} {self.headers.get('Cookie')}")
        kind, text = PAGES.get(self.path, ("text/html", "<p>nada"))
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Set-Cookie", "visto=sim")
        if self.path == "/aberto":
            self.send_header("Access-Control-Allow-Origin", "*")
        # No TLS, distinguir o fim do corpo de uma ligação cortada.
        if isinstance(self.connection, ssl.SSLSocket):
            self.send_header("Content-Length", str(len(text if isinstance(text, bytes) else text.encode())))
        self.end_headers()
        self.wfile.write(text if isinstance(text, bytes) else text.encode())

    def do_POST(self) -> None:
        body = self.rfile.read(int(self.headers["Content-Length"])).decode()
        asked.append(f"{self.path} {body} {self.headers.get('Cookie')}")
        self.send_response(303)
        self.send_header("Location", "/tres")
        self.send_header("Content-Length", "0")
        self.end_headers()


class Patient(Site):
    """Aceita vários pedidos pela mesma ligação."""
    protocol_version = "HTTP/1.1"
    visits = 0

    def setup(self) -> None:
        Patient.visits += 1
        super().setup()

    def do_GET(self) -> None:
        asked.append(self.path)
        kind, body = PAGES[self.path]
        body = body if isinstance(body, bytes) else body.encode()
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def starve(qemu: str, image: str) -> None:
    """Numa máquina pequena abre janelas até não caber mais nenhuma: o sistema tem de continuar."""
    page = "<body style='margin:0'><p style='margin:0;height:200px;background:url(/exemplos/nave.png) center/90000%,red'></p><p style='margin:0;width:60px;height:40px;border-radius:50%;box-shadow:0 0 9px 9999px #00f'></p><p style='margin:0;height:80px;background:#0a0'></p>"
    with tempfile.TemporaryDirectory() as folder, Desktop(qemu, image, folder, memory="96M") as vm:
        vm.boot()
        vm.save("/grande.html", page)
        vm.run("open /grande.html")
        eventually("uma imagem de fundo e uma sombra enormes não gastam a memória", lambda: vm.picture().count(0x00AA00, (0, 0, vm.WIDTH, vm.HEIGHT)) > 5_000)
        for _ in range(16):
            vm.run("open /exemplos/cores.html")
            time.sleep(0.4)
        vm.save("/z.txt", "ainda cá estou")
        check("sem memória para mais janelas, o sistema continua", "ainda cá estou" in vm.run("cat /z.txt"), vm.run("log"))
        count = vm.run("tasks").count("navegador")
        check("e houve janelas que não couberam", 3 < count < 17, str(count))


def main(qemu: str, image: str) -> None:
    with tempfile.TemporaryDirectory() as folder:
        run(qemu, image, folder)


def run(qemu: str, image: str, folder: str) -> None:
    make = Certificates(folder)
    make.make("raiz", RSA, AUTHORITY)
    make.make("casa", P256, SITE + "IP:10.0.2.2", "raiz")
    PAGES["/raiz.pem"] = ("text/plain", pathlib.Path(make.path("raiz.pem")).read_text())
    site, safe, patient = (http.server.ThreadingHTTPServer(("127.0.0.1", 0), kind) for kind in (Site, Site, Patient))
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(*make.chain("casa"))
    for server in (safe, patient):
        server.socket = context.wrap_socket(server.socket, server_side=True)
    for server in (site, safe, patient):
        threading.Thread(target=server.serve_forever, daemon=True).start()
    home, secure = f"10.0.2.2:{site.server_port}", f"10.0.2.2:{safe.server_port}"

    extra = ("-netdev", "user,id=net", "-device", "virtio-net-device,netdev=net", "-device", "virtio-rng-device")
    with Desktop(qemu, image, folder, extra=extra) as vm:
        vm.boot()
        check("há rede", "respondeu" in vm.run("ping 10.0.2.2", timeout=30))
        vm.run("mkdir /certificados")
        vm.run(f"fetch http://{home}/raiz.pem /certificados/teste.pem")

        def went(what: str, path: str, action) -> None:
            """Faz algo e espera que o servidor receba este pedido."""
            asked.clear()
            action()
            eventually(what, lambda: path in asked)
            time.sleep(0.4)

        def link() -> None:
            vm.click(*vm.picture().find(LINK))

        def address(text: str) -> None:
            vm.keys("ctrl-l", "ctrl-u")
            for letter in text:
                vm.keys({".": "dot", ":": "shift-dot", "/": "shift-7"}.get(letter, letter))
                time.sleep(0.02)
            vm.keys("ret")

        went("abre um endereço", "/", lambda: vm.run(f"open http://{home}/"))
        eventually("numa janela", lambda: corner(vm))
        x, y = vm.window()
        vm.keys("ctrl-t", "ctrl-1", "ctrl-w")
        check("abre, troca e fecha abas", vm.run("tasks").count("navegador") == 1, vm.run("tasks"))
        vm.keys("ctrl-l", "ctrl-u")
        vm.keys("v", "i", "b", "e", "shift-dot", "shift-7", "shift-7", "t", "r", "a", "n", "s", "f", "e", "r", "e", "n", "c", "i", "a", "s")
        vm.keys("ret")
        check("vibe://transferencias abre o Gestor", "navegador" in vm.run("tasks"), vm.run("tasks"))
        vm.keys("ctrl-l", "ctrl-u")
        for letter in f"http://{home}/":
            vm.keys({".": "dot", ":": "shift-dot", "/": "shift-7"}.get(letter, letter))
            time.sleep(0.02)
        vm.keys("ret")
        time.sleep(0.5)
        bar = (x + 150, y, 200, 76)
        check("avisa que não é seguro", vm.picture().count(WARNING, bar) > 8)
        went("uma ligação", "/pasta/dois.html", link)
        went("uma ligação para outra pasta", "/tres", link)
        vm.keys("backspace")
        vm.keys("backspace")
        time.sleep(0.3)
        went("voltou atrás duas vezes sem pedir nada", "/pasta/dois.html", link)
        vm.keys("backspace")

        # Tab salta para o primeiro campo.
        vm.keys("tab")
        vm.type("vinho verde")
        went("um formulário", "/procura?q=vinho+verde&h=a%26b", lambda: vm.keys("ret"))
        vm.keys("backspace")
        vm.keys("tab", "tab")
        vm.type("rui")
        vm.keys("tab")
        vm.type("1234")
        asked.clear()
        vm.keys("ret")
        time.sleep(0.5)
        check("não envia a chave por HTTP", not any(path.startswith("/entrar") for path in asked))
        went("formulário seguro", "/", lambda: address(f"https://{secure}/"))
        vm.keys("tab", "tab")
        vm.type("rui")
        vm.keys("tab")
        vm.type("1234")
        went("outro, por POST e com o cookie", "/entrar nome=rui&chave=1234&b=1 visto=sim", lambda: vm.keys("ret"))
        check("e segue para onde o mandam", "/tres" in asked)

        went("o preload avisa quando a folha chega", "/diz?preload=pronto", lambda: address(f"{home}/avisopreload"))
        eventually("a folha promovida está disponível e aplica-se", lambda: "/diz?folha=aplicada" in asked)

        # Barras, datas, listas e cores, sem programa nenhum.
        PAGES["/campos"] = ("text/html", FIELDS)
        went("uma página com campos de todos os tipos", "/campos", lambda: address(f"{home}/campos"))
        time.sleep(0.5)
        vm.drag((x + 10, y + 76 + 13), (x + 210, y + 76 + 60))
        # A data escreve-se com os números do teclado, ou escolhe-se no calendário.
        vm.click(x + 14, y + 76 + 60)
        vm.keys("esc")
        vm.type("24122026")
        vm.click(x + 180, y + 76 + 60)
        vm.keys("right", "ret")
        vm.click(x + 30, y + 76 + 110)
        vm.hold("ctrl", True)
        vm.click(x + 30, y + 76 + 150)
        vm.hold("ctrl", False)
        vm.click(x + 30, y + 76 + 220)
        vm.keys("up", "up", "down")
        went("mexem-se com o rato e com o teclado", "/procura?b=10&d=2026-12-25&l=um&l=tres&n=6", lambda: vm.keys("ret"))
        vm.keys("backspace")
        time.sleep(0.5)

        # Uma página com programas, pelo terminal, com uma janela a tapar o resto.
        vm.run("abrir /exemplos/festa.html")
        page = vm.run("ler")
        # O número de um botão vem antes do nome, e o de um campo depois.
        pick = lambda name: (re.search(rf"\w+ (\d+)\] {name}", page) or re.search(rf"{name}[^\[]*\[\w+ (\d+)", page))[1]
        for name, text in (("De quem", "Ana"), ("Dia", "2027-01-02"), ("Hora", "21:30"), ("Pessoas", "20"), ("O que levar", "Bolo, Gelo"), ("Cor do", "#336699")):
            vm.run(f"escrever {pick(name)} {text}")
        told = vm.run("ler")
        check("os programas ouvem cada campo", "Sábado, 2 de janeiro, às 21:30" in told and "Somos 20" in told and "*Bolo*, Sumos, Balões, Música, *Gelo*" in told, told)
        check("a cor chega à página", vm.picture().count(0x336699, (x + 600, y + 76, 340, 340)) > 40_000)
        check("e uma data que não há não serve", "não serve" in vm.run(f"escrever {pick('Dia')} 2027-02-30"))
        vm.run(f"clicar {pick('Marcar')}")
        told = vm.run("ler")
        check("a janela tapa o resto da página", "Está marcada!" in told and "De quem" not in told, told)
        check("que deixa de responder", "por trás da janela" in vm.run(f"clicar {pick('Limpar')}"))
        vm.keys("ret")
        time.sleep(0.5)
        told = vm.run("ler")
        check("e Enter fecha-a", "21:30 ✓" in told and "Está marcada!" not in told, told)
        went("volta-se à internet", "/tres", lambda: address(f"{home}/tres"))

        went("um ficheiro que não é página", "/ficheiro.bin", link)
        check("fica guardado", "ficheiro.bin" in vm.run("ls /transferencias"), vm.run("ls /"))

        before = vm.picture().count(LINK, (x, y, 960, 500))
        went("escreve-se o endereço", "/", lambda: address(f"{home}/"))
        check("aparece a página", vm.picture().count(LINK, (x, y, 960, 500)) != before)
        vm.keys("end")
        time.sleep(0.3)
        check("desce até ao fim", vm.picture().count(LINK, (x, y, 960, 500)) == 0)
        vm.keys("home")

        PAGES["/longa"] = ("text/html", "<p>agulha</p>" + "<p>palha</p>" * 200 + "<p>uma agulha</p>")
        went("uma página comprida", "/longa", lambda: address(f"{home}/longa"))
        # A primeira linha da página, e o que está por baixo dela.
        first, rest = (x, y + 76, 200, 60), (x, y + 136, 900, 504)
        marked = lambda color: vm.picture().count(color, rest)

        def is_first_marked() -> bool:
            # Numa imagem só: em duas, a página pode mudar entre elas.
            picture = vm.picture()
            return picture.count(0xFFB84D, first) > 300 and picture.count(0xFFB84D, rest) == 0

        vm.keys("ctrl-f")
        vm.type("agulha")
        eventually("Ctrl+F acende o que encontra", is_first_marked)
        vm.keys("ret")
        eventually("e Enter desce até ao seguinte", lambda: marked(0xFFB84D) > 300)
        vm.keys("esc")
        eventually("Escape apaga tudo", lambda: marked(0xFFB84D) == 0)

        PAGES["/texto"] = ("text/html", "<p>Uma frase bonita<p><form action=/procura><input name=q></form><p><a href=/longa>longe</a>")
        went("uma página com texto", "/texto", lambda: address(f"{home}/texto"))
        field = lambda: vm.picture().find(0xA9AFC2)
        # O menu abre com o canto no rato: a primeira linha fica logo por baixo.
        pick = lambda left, top, row=0: (vm.right(left, top), time.sleep(0.3), vm.click(left + 40, top + 20 + 28 * row), time.sleep(0.3))
        # Da segunda palavra até ao fim.
        vm.drag((x + 44 + 39, y + 108), (x + 500, y + 108))
        eventually("arrastar escolhe texto", lambda: vm.picture().count(0xCDC7FF, (x, y + 76, 900, 80)) > 300)
        vm.keys("ctrl-c")
        left, top = field()
        pick(left + 20, top + 10)
        went("copia-se, e cola-se com o botão direito", "/procura?q=frase+bonita", lambda: vm.keys("ret"))
        vm.keys("backspace")
        time.sleep(0.3)
        left, top = vm.picture().find(LINK)
        pick(left + 5, top - 5, 1)
        vm.keys("tab", "ctrl-u", "ctrl-v")
        went("copia-se o endereço de uma ligação", f"/procura?q=http%3A%2F%2F{home.replace(':', '%3A')}%2Flonga", lambda: vm.keys("ret"))
        vm.keys("backspace")

        went("https", "/", lambda: address(f"https://{secure}/"))
        check("mostra que é seguro", vm.picture().count(GOOD, bar) > 8 and vm.picture().count(WARNING, bar) == 0)

        # Quatro imagens ao mesmo tempo aproveitam a ligação da página, e a página seguinte uma delas.
        PAGES["/muitas"] = ("text/html", "".join(f"<img src={number}.png>" for number in range(4)))
        PAGES.update({f"/{number}.png": ("image/png", png(10 + number, 10, GOOD)) for number in range(4)})
        went("mais imagens por https", "/3.png", lambda: address(f"https://10.0.2.2:{patient.server_port}/muitas"))
        check("não se abrem ligações a mais", Patient.visits <= 4, Patient.visits)
        before = Patient.visits
        went("e a página seguinte também", "/", lambda: address(f"https://10.0.2.2:{patient.server_port}/"))
        check("sem abrir mais nenhuma", Patient.visits == before, Patient.visits)

        # A de um lado ao outro, a encolhida pela largura, e uma que nunca chega.
        plum = lambda size: lambda: vm.picture().count(PLUM, (x, y, 960, 500)) == size
        vm.move(x + 700, y + 400)
        went("uma página com imagens", "/fotos", lambda: address(f"{home}/fotos"))
        eventually("mostra-as no tamanho certo", plum(200 * 100 + 50 * 30))
        check("pede cada uma só uma vez", asked.count("/ameixa.png") == 1, str(asked))
        eventually("uma que não chega", lambda: "/lenta" in asked)
        went("não encrava nada", "/ameixa.png", lambda: address(f"{home}/ameixa.png"))
        eventually("uma imagem sozinha", plum(100 * 60))
        vm.run(f"fetch http://{home}/ameixa.png /ameixa.png")
        address("/ameixa.png")
        time.sleep(0.5)
        check("e uma do disco", plum(100 * 60)())

        # Fotografias WebP, que têm de sair com os pontos certos, e imagens que se mexem.
        samples = pathlib.Path(__file__).parent / "imagens"
        photos = {"foto.webp": (97, 10), "foto-simples.webp": (90, 120), "exata.webp": (64, 260), "ecra.webp": (120, 340)}
        PAGES.update({f"/{name}": ("image/webp", (samples / name).read_bytes()) for name in photos})
        PAGES["/roda.gif"] = ("image/gif", gif(30, [0x9a1b2c, 0x1b9a2c, 0x2c1b9a], 12, True))
        PAGES["/para.gif"] = ("image/gif", gif(30, [0x7b6a10, 0x107b6a], 20, False))
        PAGES["/vivas"] = ("text/html", """<style>* { margin: 0 } img, i { position: absolute; left: 0 } i { left: 400px; top: 200px; width: 90px; height: 60px; background: url(roda.gif) }</style>
            <picture><source type=image/avif srcset=nunca><source media="(min-width: 5000px)" srcset=nunca><source srcset="nunca.avif 900w, foto.webp 400w"><img src=nunca style="top: 10px"></picture>""" + "".join(f"<img src={name} style='top: {top}px'>" for name, (_, top) in list(photos.items())[1:]) + """
            <img src=roda.gif style="left: 200px; top: 10px"><img src=para.gif style="left: 300px; top: 10px"><i></i>
            <img src=roda.gif style="left: 200px; top: 60px; opacity: .8"><div style="position: absolute; left: 200px; top: 60px; width: 30px; height: 30px; background: #345678"></div>""")
        went("uma página com fotografias WebP", "/ecra.webp", lambda: address(f"{home}/vivas"))

        def looks_right(name: str) -> bool:
            (width, top), dots, picture = photos[name], (samples / f"{name}.rgba").read_bytes(), vm.picture()
            for row in range(len(dots) // 4 // width):
                line = dots[row * width * 4:][:width * 4]
                start = ((y + 76 + top + row) * picture.width + x) * 3
                if picture.pixels[start:start + width * 3] != bytes(value for at, value in enumerate(line) if at % 4 < 3):
                    return False
            return True

        for name in photos:
            eventually(f"{name} sai com os pontos todos certos", lambda: looks_right(name))
        check("e só se pede a versão que se vai usar", "/nunca" not in asked and "/nunca.avif" not in asked, str(asked))
        turns = set()
        eventually("um GIF anda sozinho", lambda: turns.add(vm.picture().at(x + 210, y + 76 + 20)) or turns >= {0x9a1b2c, 0x1b9a2c, 0x2c1b9a})
        turns.clear()
        eventually("e também num fundo", lambda: turns.add(vm.picture().at(x + 480, y + 76 + 250)) or turns >= {0x9a1b2c, 0x1b9a2c, 0x2c1b9a})
        check("o que vem depois fica por cima dela", vm.picture().count(0x345678, (x + 200, y + 76 + 60, 30, 30)) == 900)
        eventually("outro só dá uma volta, e fica na última", lambda: vm.picture().at(x + 310, y + 76 + 20) == 0x107b6a)
        time.sleep(0.6)
        check("e já não sai de lá", vm.picture().at(x + 310, y + 76 + 20) == 0x107b6a)

        # Cinquenta degradês, que têm de ficar como no Chromium. Só se perdoam os arredondamentos,
        # e os sítios onde a cor muda de repente.
        samples = pathlib.Path(__file__).parent / "paginas" / "degrades"
        PAGES["/degrades"] = ("text/html", (samples / "degrades.html").read_text())
        PAGES["/degrades.png"] = ("image/png", (samples / "degrades.png").read_bytes())
        PAGES["/chromium"] = ("text/html", "<style>* { margin: 0 }</style><img src=degrades.png>")
        area = (x, y + 76, 896, 404)
        went("os degradês que o Chromium pintou", "/degrades.png", lambda: address(f"{home}/chromium"))
        eventually("que são uma imagem", lambda: vm.picture().at(x + 12, y + 76 + 12) != 0xffffff)
        time.sleep(0.5)
        theirs = vm.picture().part(area)
        went("e os mesmos, pintados aqui", "/degrades", lambda: address(f"{home}/degrades"))

        def is_alike() -> bool:
            away = [abs(ours - other) for ours, other in zip(vm.picture().part(area), theirs)]
            return max(away) > 0 and sum(one > 24 for one in away) < 200 and sum(one > 3 for one in away) < 4000

        eventually("são iguais", is_alike)

        # O mesmo com os cantos, as bordas e as sombras. Aqui as curvas têm os pontos das beiras um
        # bocadinho diferentes, e as bolinhas mais pequenas não calham no mesmo sítio.
        samples = pathlib.Path(__file__).parent / "paginas" / "cantos"
        PAGES["/cantos"] = ("text/html", (samples / "cantos.html").read_text())
        PAGES["/cantos.png"] = ("image/png", (samples / "cantos.png").read_bytes())
        PAGES["/chromium2"] = ("text/html", "<style>* { margin: 0 }</style><img src=cantos.png>")
        went("as sombras que o Chromium pintou", "/cantos.png", lambda: address(f"{home}/chromium2"))
        eventually("que são outra imagem", lambda: vm.picture().at(x + 12 + 25, y + 76 + 12 + 17) == 0x4488FF)
        time.sleep(0.5)
        theirs = vm.picture().part(area)
        went("e as mesmas, pintadas aqui", "/cantos", lambda: address(f"{home}/cantos"))

        def is_near(most: int = 7000) -> bool:
            away = [abs(ours - other) for ours, other in zip(vm.picture().part(area), theirs)]
            return max(away) > 0 and sum(one > 24 for one in away) < most and sum(one > 3 for one in away) < 25_000

        eventually("são quase iguais", is_near)

        # E com os filtros, os recortes, as máscaras e as misturas de cores.
        samples = pathlib.Path(__file__).parent / "paginas" / "filtros"
        PAGES["/filtros"] = ("text/html", (samples / "filtros.html").read_text())
        PAGES["/filtros.png"] = ("image/png", (samples / "filtros.png").read_bytes())
        PAGES["/chromium3"] = ("text/html", "<style>* { margin: 0 }</style><img src=filtros.png>")
        went("os filtros que o Chromium pintou", "/filtros.png", lambda: address(f"{home}/chromium3"))
        eventually("que são outra imagem ainda", lambda: vm.picture().at(x + 12 + 39, y + 76 + 5 * 88 + 72) == 0x0000FF)
        time.sleep(0.5)
        area = (x, y + 76, 944, 528)
        theirs = vm.picture().part(area)
        went("e os mesmos, feitos aqui", "/filtros", lambda: address(f"{home}/filtros"))
        eventually("também são quase iguais", lambda: is_near(1500))

        # As folhas de estilo, uma dentro da outra, e o que elas pedem.
        PAGES["/vestida"] = ("text/html", "<link rel=stylesheet href=/estilos/uma.css><header>cimo</header><main>meio</main><aside></aside>")
        PAGES["/estilos/uma.css"] = ("text/css", "@import 'outra.css'; main { height: 3000px } aside { position: fixed; left: 0; bottom: 0; width: 60px; height: 40px }")
        PAGES["/estilos/outra.css"] = ("text/css", "aside { background: #123456 } header { width: 100px; height: 50px; background: url(../fundo.png) center/cover }")
        PAGES["/fundo.png"] = ("image/png", png(30, 30, 0x654321))
        size = lambda color: vm.picture().count(color, (x, y, 960, 620))
        went("uma página com folhas de estilo", "/estilos/outra.css", lambda: address(f"{home}/vestida"))
        eventually("com o que elas pedem", lambda: "/fundo.png" in asked)
        # As letras tapam um bocadinho.
        eventually("vê-se tudo", lambda: 60 * 40 - 200 <= size(0x123456) <= 60 * 40 and 100 * 50 - 200 <= size(0x654321) <= 100 * 50)
        vm.keys("end")
        eventually("e o que está preso à janela não desce", lambda: size(0x654321) == 0 and size(0x123456) >= 60 * 40 - 200)

        # Uma cor e uma imagem no fundo da página inteira: a cor fica por baixo.
        PAGES["/forrada"] = ("text/html", "<style>body { margin: 0; background: #123456 url(fundo.png) center top / cover no-repeat }</style>olá")
        went("uma página forrada com uma imagem", "/forrada", lambda: address(f"{home}/forrada"))
        # Só fica a cor na risca onde se anda para cima e para baixo.
        eventually("a cor não a tapa", lambda: size(0x654321) > 940 * 540 and size(0x123456) <= 12 * 544)

        # Uma página que dá tanto que fazer que nunca acaba de se pintar também recebe as imagens dela.
        PAGES["/pesada"] = ("text/html", """<style>body { margin: 0; height: 900px; background: #234567 url(tardia.png) } @keyframes anda { to { background: #ff0000 } }
            div { height: 400px; background: #0000ff; filter: blur(20px); animation: anda 3s linear infinite alternate }</style><div></div><div></div>""")
        PAGES["/tardia.png"] = ("image/png", png(40, 40, 0x765432))
        went("uma página que nunca para quieta", "/pesada", lambda: address(f"{home}/pesada"))
        eventually("também recebe o fundo", lambda: "/tardia.png" in asked)

        # Um menu que só se abre com o rato por cima, com um desenho que está escondido noutro sítio.
        PAGES["/desenhada"] = ("text/html", """<style>* { margin: 0; padding: 0 } li { width: 100px; height: 40px; list-style: none } li:hover { background: #135724 }
            li ul { display: none } li:hover ul { display: block; position: absolute; left: 100px; top: 0 } a { display: block; height: 40px; background: #246813 }</style>
            <svg style="display: none"><symbol id=q viewBox="0 0 2 2"><path d="M0 0h2v2H0z"/></symbol></svg><ul><li><ul><li><a href=/nunca></a></ul></ul>
            <button style="color: #975310; margin-top: 80px"><svg width=30 height=30 fill=currentColor><use href="#q"/></svg></button><img src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='20' height='20'%3E%3Crect width='20' height='20' fill='%23864209'/%3E%3C/svg%3E">""")
        vm.move(x + 600, y + 400)
        went("uma página com desenhos", "/desenhada", lambda: address(f"{home}/desenhada"))
        eventually("veem-se num botão, com a cor dele", lambda: size(0x975310) == 30 * 30)
        eventually("e os que vêm no endereço", lambda: size(0x864209) == 20 * 20)
        check("o menu está fechado", size(0x246813) == 0)
        vm.move(x + 50, y + 76 + 20)
        eventually("abre-se com o rato por cima", lambda: size(0x246813) == 100 * 40)
        vm.move(x + 120, y + 76 + 20)
        time.sleep(0.5)
        check("e não se fecha quando se vai para dentro dele", size(0x246813) > 100 * 40 - 400, size(0x246813))
        went("dá para carregar", "/nunca", lambda: vm.click(x + 140, y + 76 + 20))

        # Coisas que se mexem, rodam e mudam de tamanho.
        PAGES["/mexida"] = ("text/html", """<style>* { margin: 0 } body { height: 400px } div { position: absolute; width: 40px; height: 40px }
            @keyframes abre { from { width: 10px } to { width: 90px } } @keyframes gira { to { transform: rotate(360deg) } }
            #a { left: 20px; top: 20px; background: #a1b213; transition: transform .4s } #a:hover { transform: scale(2) }
            #b { left: 200px; top: 20px; background: #c3d415; animation: abre .5s linear forwards }
            #c { left: 400px; top: 20px; background: #e5f617; animation: gira 1s linear infinite }
            #d { left: 200px; top: 200px; width: 60px; height: 60px; background: #1728a9; overflow: hidden }
            #d div { left: 0; top: 0; width: 60px; height: 30px; background: #3948ba; transform: rotate(90deg); transform-origin: 30px 30px }</style>
            <div id=a></div><div id=b onanimationend="fetch('/diz?acabou=' + event.animationName)"></div><div id=c></div><div id=d><div></div></div>""")
        vm.move(x + 600, y + 400)
        went("uma página que se mexe", "/mexida", lambda: address(f"{home}/mexida"))
        eventually("uma animação chega ao fim, e fica lá", lambda: size(0xc3d415) == 90 * 40)
        eventually("e diz que acabou", lambda: "/diz?acabou=abre" in asked)
        turns = {size(0xe5f617) for _ in range(6)}
        check("outra não para de rodar", len(turns) > 1 and all(1300 <= one <= 1600 for one in turns), str(turns))
        check("uma caixa rodada corta-se pela de fora", size(0x3948ba) == 30 * 60 and size(0x1728a9) == 30 * 60, f"{size(0x3948ba)} {size(0x1728a9)}")
        check("nada mexe sem o rato", size(0xa1b213) == 40 * 40)
        vm.move(x + 40, y + 76 + 40)
        # O rato tapa um bocado, e os lados ficam macios.
        eventually("com o rato por cima, cresce", lambda: 78 * 78 - 300 <= size(0xa1b213) <= 80 * 80)
        vm.move(x + 600, y + 400)
        eventually("e volta ao que era", lambda: size(0xa1b213) == 40 * 40)

        # As letras que a página traz: a primeira falta, a segunda serve, e a terceira ninguém a usa.
        PAGES["/letras"] = ("text/html", """<style>* { margin: 0 } body { font: 100px/1.2 A; color: #7a1fa2 } @font-face { font-family: A; src: url(/falta.woff2), url(/letra.woff2) }
            @font-face { font-family: B; src: url(/nunca.woff2) }</style><span id=s>olá</span><script src=/codigo.js></script>
            <script>diz("antes", s.offsetWidth); document.fonts.ready.then(() => diz("depois", s.offsetWidth));</script>""")
        PAGES["/letra.woff2"] = ("font/woff2", (pathlib.Path(__file__).parent.parent / "programs/exemplos/caveat.woff2").read_bytes())
        went("uma página com letras dela", "/letras", lambda: address(f"{home}/letras"))
        eventually("lê-se com as da casa até elas chegarem", lambda: "/diz?antes=133" in asked)
        eventually("e depois com as dela", lambda: "/diz?depois=96" in asked)
        check("só pede as que usa", "/nunca.woff2" not in asked and asked.count("/letra.woff2") == 1, str(asked))
        eventually("e veem-se", lambda: 300 < size(0x7a1fa2) < 2500)

        # Um jogo: a folha pinta-se por programas, que sabem quando se carrega e quando se larga.
        PAGES["/jogo"] = ("text/html", """<style>* { margin: 0 } body { height: 400px }</style><canvas id=c width=400 height=200></canvas><img id=i><script>
            const p = c.getContext("2d"), down = new Set(); let x = 20, w = 40, at = null;
            onkeydown = (event) => { down.add(event.key); if (event.key === " ") { i.src = c.toDataURL(); } };
            onkeyup = (event) => { down.delete(event.key); fetch("/diz?largou=" + event.key); };
            c.onmousedown = (event) => { at = event.offsetX; };
            onmousemove = (event) => { if (event.buttons && at !== null) [w, at] = [w + event.offsetX - at, event.offsetX]; };
            onmouseup = () => { at = null; };
            requestAnimationFrame(function step() {
              if (down.has("ArrowRight")) x = Math.min(x + 2, 200);
              p.fillStyle = "#0a5b1c"; p.fillRect(0, 0, 400, 200); p.fillStyle = "#e1a27d"; p.fillRect(x, 50, w, 40);
              requestAnimationFrame(step);
            });</script>""")
        went("um jogo", "/jogo", lambda: address(f"{home}/jogo"))
        place = lambda color: vm.picture().find(color)[0] - x
        eventually("pinta-se", lambda: size(0xe1a27d) == 40 * 40 and place(0xe1a27d) == 20)
        vm.hold("right", True)
        eventually("com uma seta em baixo, anda", lambda: place(0xe1a27d) == 200)
        check("e ainda não a largou", "/diz?largou=ArrowRight" not in asked)
        vm.hold("right", False)
        eventually("sabe quando se larga", lambda: "/diz?largou=ArrowRight" in asked)
        vm.drag((x + 220, y + 76 + 70), (x + 270, y + 76 + 70))
        vm.move(x + 600, y + 400)
        eventually("e arrasta-se com o rato", lambda: size(0xe1a27d) == 90 * 40)
        vm.keys("spc")
        eventually("e a folha também serve de imagem", lambda: size(0xe1a27d) == 2 * 90 * 40)

        # Os programas das páginas.
        told = lambda what: lambda: f"/diz?{what}" in asked
        PAGES["/programa"] = ("text/html", PROGRAM.replace("OUTRO", f"https://{secure}"))
        PAGES["/aberto"] = ("text/plain", "bem")
        went("uma página com programas", "/programa", lambda: address(f"{home}/programa"))
        eventually("correm, e um módulo vai buscar outro", told("modulo=2"))
        eventually("contam o tempo", told("tempo=complete"))
        eventually("vão buscar dados", told("dados=ana"))
        eventually("não leem o que outro site não deixa", told("fechado=recusado"))
        eventually("mas sim o que ele deixa", told("aberto=bem"))
        check("sem lhe mostrar os cookies", f"/aberto http://{home} None" in asked, str(asked))
        link()
        eventually("sabem dos cliques, e a ligação não se segue", told("clique="))
        vm.type("ola")
        eventually("e das letras", told("letra=ola"))
        vm.keys("ret")
        eventually("e do Enter", told("enter="))
        vm.click(x + 20, y + 53)
        eventually("andar para trás fica na mesma página", told("voltou=/programa"))
        check("sem ir a lado nenhum", "/nunca" not in asked and asked.count("/programa") == 1, str(asked))
        went("outra página", "/eterno", lambda: address(f"{home}/eterno"))
        eventually("sabe o que a primeira guardou", told("guardado=rui"))
        link()
        eventually("um programa que nunca acaba", told("eterno="))
        time.sleep(2.5)
        vm.keys("esc")
        time.sleep(0.5)
        went("para com Escape, e a página continua viva", "/nunca", link)
        vm.keys("backspace")
        eventually("voltar a uma página com programas pede-a outra vez", lambda: asked.count("/eterno") == 1)

        went("uma folha que chega depois, numa página com campos", "/diz?folha=", lambda: address(f"{home}/campo"))
        asked.clear()
        address(f"{home}/lenta")
        eventually("uma página que não chega", lambda: "/lenta" in asked)
        went("não encrava o resto", "/raiz.pem", lambda: vm.run(f"fetch http://{home}/raiz.pem"))

        went("uma página toda estragada", "/estragada", lambda: vm.run(f"open http://{home}/estragada"))
        time.sleep(1)
        went("não o faz parar", "/", lambda: address(f"{home}/"))

        for number in range(2):
            x, y = vm.window()
            vm.click(x + 18, y - 16)
            vm.click(x + 18, y - 16)
        eventually("fecham-se as duas janelas", lambda: "avegador" not in vm.run("tasks"))
        time.sleep(1.2)
        check("e as ligações", "; 0 ligacoes" in vm.run("net"), vm.run("net"))

        # O navegador já é outro, mas os sites sabem o que lá deixaram.
        check("o que um site guarda fica no disco", f"http+{home.replace(':', '=')}.txt" in vm.run("ls /sites"), vm.run("ls /sites"))
        went("abre-se outra vez", "/eterno", lambda: vm.run(f"open http://{home}/eterno"))
        eventually("e ele lembra-se", told("guardado=rui"))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
    starve(sys.argv[1], sys.argv[2])
