"""Ficheiros num disco verdadeiro da VM: ficam lá depois de desligar, dá para
voltar atrás e aguentam que a VM seja desligada a meio de uma escrita."""

import random
import re
import sys
import tempfile
import zipfile
import time
from pathlib import Path

from vm import VM, check


def disk(path: Path) -> tuple[str, ...]:
    return (
        "-global", "virtio-mmio.force-legacy=false",
        "-drive", f"file={path},if=none,format=raw,id=disk", "-device", "virtio-blk-device,drive=disk",
    )


def new_disk(folder: Path, name: str) -> Path:
    path = folder / name
    with path.open("wb") as file:
        file.truncate(10 << 20)
    return path


def pipes(vm: VM) -> None:
    """Comandos juntos com | e >. Não deixa nada no disco."""
    vm.run("mkdir juntos")
    vm.save("juntos/a", "banana\npera\nBanana\n10\n9")
    check("find num ficheiro", vm.run("find banana juntos/a") == "banana\nBanana\n")
    check("find numa pasta", vm.run("find PERA juntos") == "/juntos/a:2: pera\n")
    check("três comandos juntos", vm.run("cat juntos/a | find an | count") == "2 linhas, 2 palavras, 14 letras\n")
    check("first, last e sort", vm.run("cat juntos/a | sort | first 3 | last 2") == "9\nbanana\n")
    vm.run("echo um > juntos/b")
    vm.run("echo dois | cat >> juntos/b")
    vm.run("cat juntos/b | cat | sort > juntos/b")
    check("> guarda e >> acrescenta", vm.run("cat juntos/b") == "dois\num\n")
    shown = vm.run("echo x | cat nada | count > juntos/c")
    check("um erro a meio para tudo", "ERRO" in shown and "ERRO" in vm.run("cat juntos/c"), shown)
    check("e o terminal fica bom", vm.run("echo ola") == "ola\n" and "ERRO" in vm.run("count"))
    vm.save("juntos/soma.vibe", 'let soma = 0\nfor linha in lines() { if is_number(linha) { soma += int(linha) } }\nprint("soma {soma}")')
    check("um programa recebe o que vem de trás", vm.run("cat juntos/a | juntos/soma.vibe") == "soma 19\n")
    vm.save("juntos/eco.vibe", 'while true { print("<{input()}>") }')
    check("linha a linha também", vm.run("cat juntos/a | first 2 | juntos/eco.vibe | last 1") == "<pera>\n")
    vm.save("juntos/sem_fim.vibe", 'while true { print("sem fim") }')
    vm.send("juntos/sem_fim.vibe | count\r")
    vm.until("count\n")
    time.sleep(0.3)
    vm.send("\x03")
    vm.until("vibeOS> ")
    check("Ctrl+C a meio não estraga o terminal", vm.run("echo ola") == "ola\n")
    vm.save("juntos/comandos", "echo a | cat\necho b")
    check("um ficheiro de comandos no meio", vm.run("run juntos/comandos | sort") == "a\nb\n")
    scripting(vm)
    automation(vm)
    filters(vm)
    vm.run("rm -r juntos")


def filters(vm: VM) -> None:
    """sed, xargs, basename e dirname, com ficheiros e pipes."""
    vm.save("juntos/sed.txt", "banana\nbanana")
    check("sed sem g", vm.run("sed s/a/o/ juntos/sed.txt") == "bonana\nbonana\n")
    check("sed com g", vm.run("sed s/a/o/g juntos/sed.txt") == "bonono\nbonono\n")
    check("sed em pipe", vm.run("cat juntos/sed.txt | sed s/a/X/g | first 1") == "bXnXnX\n")
    check("xargs", vm.run("seq 3 | xargs echo item") == "item 1\nitem 2\nitem 3\n")
    check("xargs em pipe", vm.run("seq 3 | xargs echo | count") == "3 linhas, 3 palavras, 6 letras\n")
    check("basename", vm.run("basename /pasta/coisa.txt") == "coisa.txt\n" and vm.run("basename /pasta/") == "pasta\n")
    check("dirname", vm.run("dirname /pasta/coisa.txt") == "/pasta\n" and vm.run("dirname /") == "/\n" and vm.run("dirname coisa.txt") == ".\n")


def automation(vm: VM) -> None:
    """seq, tee e watch, incluindo o Ctrl+C para parar o watch."""
    check("seq", vm.run("seq 5") == "1\n2\n3\n4\n5\n")
    check("seq com inicio", vm.run("seq 2 5") == "2\n3\n4\n5\n")
    vm.save("juntos/seqs", "for i in $(seq 3); do\n  echo \"n $i\"\ndone")
    check("for com seq", vm.run("run juntos/seqs") == "n 1\nn 2\nn 3\n")
    check("tee", vm.run("echo ola | tee juntos/t.txt") == "ola\n" and vm.run("cat juntos/t.txt") == "ola\n")
    check("tee -a", vm.run("echo mais | tee -a juntos/t.txt") == "mais\n" and vm.run("cat juntos/t.txt") == "ola\nmais\n")
    vm.send("watch 1 echo tick\r")
    vm.until("watch 1 echo tick\n", timeout=10)
    vm.until("tick\n", timeout=10)
    vm.send("\x03")
    vm.until("vibeOS> ", timeout=10)
    check("watch para com Ctrl+C", vm.run("echo vivo") == "vivo\n")


def scripting(vm: VM) -> None:
    """Scripts com blocos, if/else, for, substituição de comandos e contas."""
    vm.save("juntos/script", "\n".join([
        "set N=$(wc < juntos/a)",
        "if test -f juntos/a; then",
        "  echo \"tem $(echo ficheiro)\"",
        "else",
        "  echo errado",
        "fi",
        "if test -d juntos/ausente; then",
        "  echo errado",
        "else",
        "  echo \"sem pasta\"",
        "fi",
        "for i in 2 3; do",
        "  echo \"dobro $((i * 2))\"",
        "done",
        "echo \"N=$N\"",
    ]))
    shown = vm.run("run juntos/script", timeout=30)
    check("if/else, for, $(...) e $((...))", shown == "tem ficheiro\nsem pasta\ndobro 4\ndobro 6\nN=5 linhas, 5 palavras, 24 letras\n", shown)
    vm.save("juntos/script2", "\n".join([
        "i=0",
        "while test $i -lt 5; do",
        "  i=$((i + 1))",
        "  if test $i -eq 2; then continue; fi",
        "  if test $i -eq 4; then break; fi",
        "  echo \"w $i\"",
        "done",
        "for n in um dois tres quatro; do",
        "  if test $n = \"dois\"; then continue; fi",
        "  if test $n = \"quatro\"; then break; fi",
        "  echo \"f $n\"",
        "done",
        "soma() {",
        "  echo \"s $(( $1 + $2 ))\"",
        "  return 0",
        "}",
        "ola() { echo \"$1 e $@\"; }",
        "soma 2 3",
        "ola a b",
        "echo \"linha lida\" | read linha",
        "echo \"r $linha\"",
    ]))
    shown = vm.run("run juntos/script2", timeout=30)
    check("while, break, continue, funcoes, test -lt e read", shown == "w 1\nw 3\nf um\nf tres\ns 5\na e a b\nr linha lida\n", shown)


def names(listing: str) -> list[str]:
    return re.findall(r"^\S+ \S+ +(?:\d+|pasta)  (.+)$", listing, re.M)


def everyday(qemu: str, image: str, path: Path) -> None:
    with VM(qemu, image, extra=disk(path)) as vm:
        check("disco vazio preparado sozinho", "\nDISCO OK\n" in vm.boot())
        check("um disco novo só traz os exemplos", names(vm.run("ls")) == ["exemplos/"] and "ola.vibe" in names(vm.run("ls exemplos")))
        vm.run("rm -r exemplos")
        vm.run("write ola.txt olá mundo")
        vm.run("append ola.txt segunda linha")
        check("escrever e ler", vm.run("cat ola.txt") == "olá mundo\nsegunda linha\n")
        vm.run("mkdir pasta")
        check("cp para uma pasta", vm.run("cp ola.txt pasta") == "")
        check("mv muda o nome", vm.run('mv ola.txt "nome com espaços"') == "")
        pipes(vm)
        check("ls", names(vm.run("ls")) == ["nome com espaços", "pasta/"])
        vm.send("cd pasta\r")
        check("cd muda o prompt", "vibeOS /pasta> " in vm.until("/pasta> "))
        vm.send("cat ../pasta/ola.txt\r")
        check("caminhos com ..", "segunda linha\n" in vm.until("/pasta> "))
        check("cd sem nada volta ao inicio", vm.run("cd") == "")
        check("data", re.fullmatch(r"\d\d/\d\d/20\d\d \d\d:\d\d:\d\d UTC\n", vm.run("date")))
        for command, reason in [
            ("cat nada", "nao existe"), ("cat pasta", "e uma pasta"), ("rm pasta", "a pasta tem coisas la dentro"),
            ("mkdir pasta", "ja existe"), ("mv pasta pasta", "uma pasta nao cabe dentro de si propria"),
        ]:
            check(f"{command}: {reason}", vm.run(command) == f"ERRO ficheiros: {reason}\n")
        check("format recusa um disco bom", "ERRO valor_invalido" in vm.run("format"))
        vm.run("write lista echo um")
        vm.run("append lista # comentario")
        vm.run("append lista calc 6*7")
        vm.run("append lista asneira")
        check("run para no erro e diz onde", vm.run("run lista") == 'um\n42\nERRO comando_desconhecido: linha 4, "asneira": \n')

    with VM(qemu, image, extra=disk(path)) as vm:
        vm.boot()
        check("os ficheiros ficam depois de desligar", names(vm.run("ls")) == ["lista", "nome com espaços", "pasta/"])
        vm.run("save antes da asneira")
        vm.run("write lista estragado")
        vm.run("rm -r pasta")
        number = re.search(r"^ *(\d+)  .*  antes da asneira$", vm.run("versions"), re.M)
        check("a versao aparece na lista", number)
        vm.run(f"restore {number[1]}")
        check("restore traz tudo de volta", vm.run("cat lista").startswith("echo um\n") and vm.run("cat pasta/ola.txt"))
        check("verify", re.fullmatch(r"Li \d+ blocos e estao todos inteiros\.\n", vm.run("verify")))


def editing(qemu: str, image: str, path: Path) -> None:
    """O editor dentro do terminal, com as teclas como um terminal as manda."""
    with VM(qemu, image, extra=disk(path)) as vm:
        vm.boot()
        vm.send("edit nota.txt\r")
        check("o editor ocupa o ecrã", "\x1b[?1049h" in vm.until("/nota.txt"))
        # Escreve duas linhas, sobe, vai ao fim e acrescenta.
        vm.send("um\rdois\x1b[A\x1b[F!")
        vm.send("\x03")  # Ctrl+C não pode deitar fora o que se escreveu
        vm.send("\x11")
        vm.until("Ha coisas por guardar")
        vm.send("\x13")
        vm.until("Guardado.")
        vm.send("por guardar\x11")
        vm.until("Ha coisas por guardar")
        vm.send("\x11")
        check("sai e devolve o ecrã", "\x1b[?1049l" in vm.until("vibeOS> "))
        check("ficou o que se guardou", vm.run("cat nota.txt") == "um!\ndois\n")
        # Shift+End seleciona a primeira linha, Ctrl+X corta, Ctrl+V cola duas vezes.
        vm.send("edit nota.txt\r\x1b[1;2F\x18\x16\x16\x13")
        vm.until("Guardado.")
        vm.send("\x11")
        vm.until("vibeOS> ")
        check("cortar e colar", vm.run("cat nota.txt") == "um!um!\ndois\n")
        vm.send("edit nota.txt\r\x06dois\rx\x13")
        vm.until("Guardado.")
        vm.send("\x11")
        vm.until("vibeOS> ")
        check("procurar", vm.run("cat nota.txt") == "um!um!\nx\n")


def power_cuts(qemu: str, image: str, path: Path) -> None:
    """Desliga a VM à bruta enquanto escreve sempre os mesmos dois ficheiros."""
    dice = random.Random(1)
    for _ in range(6):
        with VM(qemu, image, extra=disk(path)) as vm:
            check("arranca depois de um corte", "\nDISCO OK\n" in vm.boot())
            check("disco inteiro depois de um corte", "todos inteiros" in vm.run("verify"))
            if "a" in names(vm.run("ls")):
                check("o ficheiro nao ficou a meio", re.fullmatch(r"(x+\d+)\1*\n", vm.run("cat a").replace(" ", "")))
            for number in range(40):
                vm.send(f"write a {f'{chr(120) * 20}{number} ' * 20}\rrm b\rcp a b\r")
            for _ in range(dice.randrange(5, 60)):
                vm.until("vibeOS> ")


def zipped(vm: VM, outside: Path, big: bytes) -> None:
    """Ficheiros .zip, feitos aqui e lidos lá e ao contrário."""
    text = "".join(f"linha {number}\n" for number in range(20_000))
    with zipfile.ZipFile(outside / "de fora.zip", "w", zipfile.ZIP_DEFLATED) as made:
        made.writestr("projeto/ler.txt", text)
        made.writestr("projeto/vazia/", "")
        made.writestr("projeto/foto.bin", big, zipfile.ZIP_STORED)
        made.writestr("__MACOSX/projeto/._ler.txt", "lixo")
    vm.run('share get "de fora.zip"')
    check("unzip -l mostra o que tem", vm.run('unzip -l "de fora.zip"').split()[1::2] == ["projeto/ler.txt", "projeto/vazia", "projeto/foto.bin"], vm.run('unzip -l "de fora.zip"'))
    check("unzip desfaz numa pasta nova", vm.run('unzip "de fora.zip"') == "/projeto: 2 ficheiros\n")
    vm.run('unzip "de fora.zip"')
    vm.run('zip feito.zip projeto olá.txt', timeout=30)
    vm.run("share put feito.zip")
    with zipfile.ZipFile(outside / "feito.zip") as made:
        check("o computador lê os nossos", made.testzip() is None)
        names = ["olá.txt", "projeto/", "projeto/foto.bin", "projeto/ler.txt", "projeto/vazia/"]
        check("com tudo lá dentro", sorted(made.namelist()) == names, str(made.namelist()))
        check("igual ao que era", made.read("projeto/ler.txt").decode() == text and made.read("projeto/foto.bin") == big)
        check("e apertado", made.getinfo("projeto/ler.txt").compress_size < len(text) / 3.5)
        check("com a data certa", made.getinfo("olá.txt").date_time[0] >= 2024)
    check("à segunda vez usa outro nome", "projeto 2/" in vm.run("ls"))
    check("não troca o que já existe", "já existe" in vm.run("zip feito.zip olá.txt"))
    broken = bytearray((outside / "de fora.zip").read_bytes())
    broken[200] ^= 0xFF
    (outside / "mau.zip").write_bytes(broken)
    vm.run("share get mau.zip")
    check("um estragado não deixa restos", "estragado" in vm.run("unzip mau.zip") and "projeto 3/" not in vm.run("ls"))
    vm.run('unzip "de fora.zip" "outra vez"')
    check("com o nome que se quiser", vm.run('ls "outra vez"').split()[-1:] == ["projeto/"], vm.run('ls "outra vez"'))
    check("nem outra coisa qualquer", "não é um .zip" in vm.run("unzip olá.txt"))


def shared(qemu: str, image: str, path: Path) -> None:
    """A pasta partilhada com o computador, nos dois sentidos."""
    outside = path.parent / "partilha"
    (outside / "fotos").mkdir(parents=True)
    (outside / "olá.txt").write_text("viva\n")
    big = random.Random(2).randbytes(1_000_001)
    (outside / "fotos" / "grande.bin").write_bytes(big)
    (outside / "fora").symlink_to(path.parent / "nao_existe")
    share = ("-fsdev", f"local,id=partilha,path={outside},security_model=none", "-device", "virtio-9p-device,fsdev=partilha,mount_tag=partilha")
    with VM(qemu, image, extra=(*disk(path), *share)) as vm:
        check("encontra a pasta partilhada", "\nPARTILHA OK\n" in vm.boot())
        check("share mostra o que lá está", vm.run("share") == "          fotos/\n       5  olá.txt\n", vm.run("share"))
        check("share get traz um ficheiro", vm.run("share get olá.txt") == "1 ficheiro em /olá.txt\n" and vm.run("cat olá.txt") == "viva\n")
        vm.run("share get fotos")
        check("e uma pasta inteira", "1000001  grande.bin" in vm.run("ls fotos"))
        check("share put manda uma pasta", vm.run("share put fotos copia/") == "1 ficheiro na partilha, em copia/\n")
        check("e chega igual", (outside / "copia" / "grande.bin").read_bytes() == big)
        vm.run("write olá.txt outra")
        check("não troca o que lá está", vm.run("share put olá.txt") == "ERRO ficheiros: ja existe\n" and (outside / "olá.txt").read_text() == "viva\n")
        vm.run("share put -f olá.txt")
        check("só com -f", (outside / "olá.txt").read_text() == "outra\n")
        (outside / "olá.txt").write_text("nova\n")
        vm.run("share get olá.txt")
        check("trazer por cima guarda uma versão antes", vm.run("cat olá.txt") == "nova\n" and "antes de trazer olá.txt" in vm.run("versions"))
        zipped(vm, outside, big)
        check("não se sai da pasta", vm.run("share ../") == "ERRO ficheiros: nome invalido\n")
        check("o que não existe", vm.run("share get nada") == "ERRO ficheiros: nao existe\n")
    with VM(qemu, image, extra=disk(path)) as vm:
        check("sem partilha", "PARTILHA" not in vm.boot() and vm.run("share") == "ERRO ficheiros: nao ha nenhuma pasta partilhada\n")


def foreign(qemu: str, image: str, path: Path) -> None:
    path.write_bytes(b"dados de outra pessoa" * 1000 + bytes(8 << 20))
    before = path.read_bytes()
    with VM(qemu, image, extra=disk(path)) as vm:
        check("um disco com outra coisa nao e tocado", "DISCO FECHADO: o disco tem dados que nao sao do vibeOS" in vm.boot())
        check("sem disco nao ha ficheiros", "ERRO ficheiros" in vm.run("write a b") and path.read_bytes() == before)
        vm.run("format")
        vm.run("write a b")
        check("format deixa-o pronto", vm.run("cat a") == "b\n")


if __name__ == "__main__":
    qemu, image = sys.argv[1:3]
    with tempfile.TemporaryDirectory() as folder:
        everyday(qemu, image, new_disk(Path(folder), "normal.img"))
        editing(qemu, image, new_disk(Path(folder), "editor.img"))
        power_cuts(qemu, image, new_disk(Path(folder), "cortes.img"))
        shared(qemu, image, new_disk(Path(folder), "partilhado.img"))
        foreign(qemu, image, Path(folder) / "alheio.img")
