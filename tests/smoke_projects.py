"""Fluxo completo de projetos no vibeOS: importação HTTPS, revisões locais,
restauro seguro com backup e exportação de .patch aplicável com git apply."""

import http.server
import pathlib
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import zipfile

from certificates import AUTHORITY, P256, RSA, SITE, Certificates
from smoke_desktop import eventually, opening
from vm import Desktop, check

INITIAL_README = "# Exemplo\n\nRepositorio inicial.\n"
INITIAL_OLA = "Ola do repositorio!\n"
INITIAL_HTML = "<title>Exemplo</title><p>antes</p>\n"
NETWORK = "user,id=net"

ROOT = b""
ARCHIVE = b""


class Server(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_: object) -> None:
        pass

    def do_GET(self) -> None:
        body = {"/raiz.pem": ROOT, "/exemplo.zip": ARCHIVE}.get(self.path)
        self.send_response(200 if body is not None else 404)
        self.send_header("Content-Type", "application/zip" if self.path.endswith(".zip") else "application/x-pem-file")
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        if body:
            self.wfile.write(body)


def names(server: socket.socket) -> None:
    """Resolve apenas casa.teste para 10.0.2.2 (o anfitrião visto da VM)."""
    while True:
        try:
            data, client = server.recvfrom(1000)
        except OSError:
            return
        known = data[12:].startswith(b"\x04casa\x05teste\0")
        head = data[:2] + (b"\x81\x80" if known else b"\x81\x83") + b"\0\x01" + (b"\0\x01" if known else b"\0\0") + b"\0\0\0\0"
        answer = b"\xc0\x0c\0\x01\0\x01\0\0\0\x3c\0\x04" + bytes([10, 0, 2, 2]) if known else b""
        server.sendto(head + data[12:] + answer, client)


def make_repo_and_zip(base: pathlib.Path) -> tuple[pathlib.Path, pathlib.Path]:
    repo = base / "exemplo"
    (repo / "src").mkdir(parents=True)
    (repo / "README.md").write_text(INITIAL_README, encoding="utf-8")
    (repo / "src" / "ola.txt").write_text(INITIAL_OLA, encoding="utf-8")
    (repo / "index.html").write_text(INITIAL_HTML, encoding="utf-8")

    def git(*args: str) -> None:
        subprocess.run(["git", *args], cwd=repo, check=True, capture_output=True, text=True)

    git("init")
    git("config", "user.email", "teste@vibeos.local")
    git("config", "user.name", "Teste vibeOS")
    git("add", "README.md", "src/ola.txt", "index.html")
    git("commit", "-m", "inicial")

    archive = base / "exemplo.zip"
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("exemplo-main/", b"")
        zf.writestr("exemplo-main/README.md", (repo / "README.md").read_bytes())
        zf.writestr("exemplo-main/index.html", INITIAL_HTML.encode())
        zf.writestr("exemplo-main/src/", b"")
        zf.writestr("exemplo-main/src/ola.txt", (repo / "src" / "ola.txt").read_bytes())
    return repo, archive


def start_https(cert_dir: pathlib.Path) -> tuple[http.server.ThreadingHTTPServer, bytes]:
    make = Certificates(str(cert_dir))
    make.make("raiz", RSA, AUTHORITY)
    make.make("meio", P256, AUTHORITY, "raiz")
    make.make("casa", P256, SITE + "DNS:casa.teste", "meio")
    root_pem = pathlib.Path(make.path("raiz.pem")).read_bytes()

    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_3
    context.load_cert_chain(*make.chain("casa", "meio"))

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    server.handle_error = lambda *_: None
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, root_pem


def main(qemu: str, image: str) -> None:
    global ROOT, ARCHIVE
    with tempfile.TemporaryDirectory() as folder:
        tmp = pathlib.Path(folder)
        repo, archive = make_repo_and_zip(tmp)
        ARCHIVE = archive.read_bytes()

        share_dir = tmp / "partilha"
        share_dir.mkdir()

        cert_dir = tmp / "certs"
        cert_dir.mkdir()
        https_server, ROOT = start_https(cert_dir)
        http_server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
        threading.Thread(target=http_server.serve_forever, daemon=True).start()

        dns = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        dns.bind(("127.0.0.1", 0))
        threading.Thread(target=names, args=(dns,), daemon=True).start()

        extra = (
            "-netdev", NETWORK,
            "-device", "virtio-net-device,netdev=net",
            "-device", "virtio-rng-device",
            "-fsdev", f"local,id=partilha,path={share_dir},security_model=none",
            "-device", "virtio-9p-device,fsdev=partilha,mount_tag=partilha",
        )
        try:
            with Desktop(qemu, image, folder, extra=extra) as vm:
                boot = vm.boot()
                check("arranca com rede", "\nREDE OK\n" in boot)
                check("arranca com partilha", "\nPARTILHA OK\n" in boot)

                vm.run(f"dns 10.0.2.2:{dns.getsockname()[1]}")
                vm.run("mkdir /certificados")
                ca_fetch = vm.run(f"fetch http://10.0.2.2:{http_server.server_port}/raiz.pem /certificados/teste.pem")
                check("instala autoridade de teste", "ERRO" not in ca_fetch, ca_fetch)

                bad_http = vm.run("projeto importar http://casa.teste/exemplo.zip")
                check("recusa http://", "ERRO" in bad_http and "https://" in bad_http, bad_http)

                bad_creds = vm.run("projeto importar https://user:pass@casa.teste/exemplo.zip")
                check("recusa credenciais no URL", "ERRO" in bad_creds and "credenciais" in bad_creds, bad_creds)

                url = f"https://casa.teste:{https_server.server_port}/exemplo.zip"
                imported = vm.run(f"projeto importar {url}", timeout=60)
                check("importa projeto por https", "OK importado: exemplo (/projetos/exemplo)" in imported, imported)

                listed = vm.run("projeto listar")
                check("lista projeto importado", "exemplo" in listed, listed)

                running = vm.run("projeto correr /projetos/exemplo")
                check("abre a pré-visualização do projeto importado", "/projetos/exemplo/index.html" in running, running)
                eventually("mostra o HTML importado", lambda: "antes" in vm.run("ler"))
                opening(vm, "Editor", lambda: vm.run("open editor /projetos/exemplo/index.html"))
                vm.keys("end")
                vm.type("depois")
                vm.keys("ctrl-s")
                eventually("o Editor guarda o HTML do projeto", lambda: "depois" in vm.run("cat /projetos/exemplo/index.html"))
                eventually("a mesma pré-visualização mostra a mudança", lambda: "depois" in vm.run("ler"))
                check("só existe uma janela do navegador", vm.run("tasks").count("navegador") == 1)

                check("edita README.md", vm.run("write /projetos/exemplo/README.md Ola do vibeOS!") == "")
                check("cria novo.txt", vm.run("write /projetos/exemplo/novo.txt ficheiro criado no vibeOS") == "")

                status = vm.run("projeto estado /projetos/exemplo")
                check("estado lista M README.md e A novo.txt", "M README.md" in status and "A novo.txt" in status, status)

                diff = vm.run("projeto diff /projetos/exemplo")
                check(
                    "diff mostra alteracao em README.md",
                    "diff --git a/README.md b/README.md" in diff and "+Ola do vibeOS!" in diff,
                    diff,
                )

                saved = vm.run('projeto guardar "edita readme e cria novo" /projetos/exemplo')
                check("guarda revisao r1", "OK revisao r1 guardada" in saved, saved)

                check("faz alteracao pendente", vm.run("write /projetos/exemplo/README.md alteracao pendente") == "")

                restored_r0 = vm.run("projeto restaurar r0 /projetos/exemplo")
                check(
                    "restaura r0 guardando pendentes em r2",
                    "OK restaurado para r0" in restored_r0 and "alteracoes pendentes guardadas em r2" in restored_r0,
                    restored_r0,
                )

                readme_r0 = vm.run("cat /projetos/exemplo/README.md")
                check("README.md volta ao conteudo de r0", readme_r0 == INITIAL_README, repr(readme_r0))

                history = vm.run("projeto historico /projetos/exemplo")
                check(
                    "historico lista r2, r1 e r0",
                    "r2 " in history and "r1 " in history and "r0 " in history,
                    history,
                )

                restored_r1 = vm.run("projeto restaurar r1 /projetos/exemplo")
                check("restaura r1", "OK restaurado para r1" in restored_r1, restored_r1)

                exported = vm.run("projeto exportar /projetos/exemplo r1 --partilha")
                check(
                    "exporta r1 para a partilha Mac",
                    "OK exportado r1:" in exported and "Partilha Mac: exemplo-r1.patch" in exported,
                    exported,
                )
        finally:
            https_server.shutdown()
            https_server.server_close()
            http_server.shutdown()
            http_server.server_close()
            dns.close()

        patch = share_dir / "exemplo-r1.patch"
        check("patch existe e nao esta vazio", patch.is_file() and patch.stat().st_size > 0, str(patch))

        checked = subprocess.run(["git", "apply", "--check", str(patch)], cwd=repo, capture_output=True, text=True)
        check("git apply --check passa", checked.returncode == 0, checked.stderr + patch.read_text(encoding="utf-8", errors="replace"))

        applied = subprocess.run(["git", "apply", str(patch)], cwd=repo, capture_output=True, text=True)
        check("git apply aplica o patch", applied.returncode == 0, applied.stderr)

        readme_after = (repo / "README.md").read_text(encoding="utf-8")
        novo_after = (repo / "novo.txt").read_text(encoding="utf-8")
        check("o HTML editado chegou ao Git do Mac", (repo / "index.html").read_text() == INITIAL_HTML.rstrip() + "depois\n")
        check("README.md atualizado no repo Mac", readme_after == "Ola do vibeOS!\n", repr(readme_after))
        check("novo.txt criado no repo Mac", novo_after == "ficheiro criado no vibeOS\n", repr(novo_after))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
