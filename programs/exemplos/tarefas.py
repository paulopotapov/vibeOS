# Gestor de tarefas persistente para o vibeOS.
# Corre-se no terminal:
#   cd /exemplos
#   python tarefas.py add Comprar pao
#   python tarefas.py list
#   python tarefas.py done 1
#   python tarefas.py del 1
import db, sys

DB_PATH = "tarefas.db"
TABLE = "tarefas"


def tabela_existe():
    try:
        return TABLE in db.tables(DB_PATH)
    except Exception:
        return False


def garantir_tabela():
    if not tabela_existe():
        db.create_table(DB_PATH, TABLE)


def mostrar_ajuda():
    print("Uso:")
    print("  python tarefas.py add <titulo>")
    print("  python tarefas.py list")
    print("  python tarefas.py done <id>")
    print("  python tarefas.py del <id>")


def ler_id(texto):
    try:
        return int(texto)
    except ValueError:
        return None


def cmd_add(args):
    titulo = " ".join(args).strip()
    if titulo == "":
        print("Erro: indique o titulo da tarefa.")
        mostrar_ajuda()
        sys.exit(1)
    garantir_tabela()
    task_id = db.insert(DB_PATH, TABLE, {"titulo": titulo, "feita": False})
    print("Criada #" + str(task_id) + ": " + titulo)


def cmd_list():
    if not tabela_existe():
        print("Sem tarefas.")
        return
    tarefas = db.select(DB_PATH, TABLE)
    if len(tarefas) == 0:
        print("Sem tarefas.")
        return
    for tarefa in tarefas:
        marca = "x" if tarefa.get("feita", False) else " "
        task_id = str(tarefa.get("id", "?"))
        titulo = str(tarefa.get("titulo", ""))
        print("[" + marca + "] #" + task_id + " " + titulo)


def cmd_done(args):
    if len(args) != 1:
        mostrar_ajuda()
        sys.exit(1)
    task_id = ler_id(args[0])
    if task_id is None:
        print("Erro: id invalido: " + args[0])
        sys.exit(1)
    if not tabela_existe() or not db.update(DB_PATH, TABLE, task_id, {"feita": True}):
        print("Tarefa #" + str(task_id) + " nao encontrada.")
        sys.exit(1)
    print("Concluida #" + str(task_id))


def cmd_del(args):
    if len(args) != 1:
        mostrar_ajuda()
        sys.exit(1)
    task_id = ler_id(args[0])
    if task_id is None:
        print("Erro: id invalido: " + args[0])
        sys.exit(1)
    if not tabela_existe() or not db.delete(DB_PATH, TABLE, task_id):
        print("Tarefa #" + str(task_id) + " nao encontrada.")
        sys.exit(1)
    print("Apagada #" + str(task_id))


def main():
    args = sys.argv[1:]
    if len(args) == 0:
        mostrar_ajuda()
        sys.exit(1)
    cmd = args[0]
    rest = args[1:]
    if cmd == "add":
        cmd_add(rest)
    elif cmd == "list":
        cmd_list()
    elif cmd == "done":
        cmd_done(rest)
    elif cmd == "del":
        cmd_del(rest)
    elif cmd == "-h" or cmd == "--help" or cmd == "help":
        mostrar_ajuda()
    else:
        print("Comando desconhecido: " + cmd)
        mostrar_ajuda()
        sys.exit(1)


if __name__ == "__main__":
    main()
