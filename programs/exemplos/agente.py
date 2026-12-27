# Agente de IA nativo para o vibeOS (via HTTP, ex.: Ollama no Mac).
# Corre-se no terminal:
#   cd /exemplos
#   python agente.py Explica o que e um kernel
#   python agente.py --model llama3.2 --file /exemplos/dados.txt Resume este ficheiro
#   python agente.py --history
import http, json, db, sys, vibeos

DB_PATH = "agente.db"
TABLE = "historico"
DEFAULT_URL = "http://10.0.2.2:11434/api/generate"
DEFAULT_MODEL = "llama3.2"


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
    print("  python agente.py --history")
    print("  python agente.py [--url <url>] [--model <model>] [--file <path>] <prompt...>")
    print("")
    print("Padrao:")
    print("  url:   " + DEFAULT_URL)
    print("  model: " + DEFAULT_MODEL)


def mostrar_historico():
    if not tabela_existe():
        print("Sem historico.")
        return
    registos = db.select(DB_PATH, TABLE)
    if len(registos) == 0:
        print("Sem historico.")
        return
    for item in registos:
        item_id = str(item.get("id", "?"))
        data = str(item.get("data", ""))
        pergunta = str(item.get("prompt", ""))
        resposta = str(item.get("resposta", ""))
        print("#" + item_id + " [" + data + "]")
        print("  Pergunta: " + pergunta)
        print("  Resposta: " + resposta)


def parse_args(args):
    url = DEFAULT_URL
    model = DEFAULT_MODEL
    file_path = None
    history = False
    prompt_parts = []
    fim_opcoes = False

    i = 0
    while i < len(args):
        arg = args[i]
        if not fim_opcoes and arg == "--":
            fim_opcoes = True
        elif not fim_opcoes and (arg == "-h" or arg == "--help"):
            return {"help": True}
        elif not fim_opcoes and arg == "--history":
            history = True
        elif not fim_opcoes and arg == "--url":
            i = i + 1
            if i >= len(args):
                return {"error": "Falta o valor de --url."}
            url = args[i]
        elif not fim_opcoes and arg == "--model":
            i = i + 1
            if i >= len(args):
                return {"error": "Falta o valor de --model."}
            model = args[i]
        elif not fim_opcoes and arg == "--file":
            i = i + 1
            if i >= len(args):
                return {"error": "Falta o valor de --file."}
            file_path = args[i]
        elif not fim_opcoes and arg.startswith("--"):
            return {"error": "Opcao desconhecida: " + arg}
        else:
            prompt_parts.append(arg)
        i = i + 1

    return {
        "help": False,
        "error": None,
        "history": history,
        "url": url,
        "model": model,
        "file": file_path,
        "prompt": " ".join(prompt_parts).strip(),
    }


def extrair_resposta(body):
    try:
        data = json.loads(body)
    except ValueError:
        return body
    if isinstance(data, dict):
        for chave in ("response", "reply", "text"):
            valor = data.get(chave)
            if valor is not None and str(valor) != "":
                return str(valor)
    return body


def main():
    opts = parse_args(sys.argv[1:])
    if opts.get("help", False):
        mostrar_ajuda()
        return
    if opts.get("error") is not None:
        print("Erro: " + opts["error"])
        mostrar_ajuda()
        sys.exit(1)
    if opts["history"]:
        mostrar_historico()
        return

    prompt = opts["prompt"]
    if prompt == "":
        print("Erro: indique um prompt.")
        mostrar_ajuda()
        sys.exit(1)

    full_prompt = prompt
    file_path = opts["file"]
    if file_path is not None:
        try:
            with open(file_path, "r") as ficheiro:
                conteudo = ficheiro.read()
        except Exception as e:
            print("Erro ao ler ficheiro '" + file_path + "': " + str(e))
            sys.exit(1)
        full_prompt = "Ficheiro (" + file_path + "):\n" + conteudo + "\n\nPergunta:\n" + prompt

    url = opts["url"]
    model = opts["model"]
    payload = json.dumps({"model": model, "prompt": full_prompt, "stream": False})

    try:
        resp = http.post(url, payload)
    except Exception as e:
        print("Erro ao contactar " + url + ": " + str(e))
        sys.exit(1)

    if isinstance(resp, dict):
        status = resp.get("status", 0)
        body = str(resp.get("body", ""))
        if status >= 400:
            print("Erro HTTP " + str(status) + ": " + body)
            sys.exit(1)
    else:
        body = str(resp)

    answer = extrair_resposta(body)

    garantir_tabela()
    data_iso = vibeos.date()["iso"]
    db.insert(DB_PATH, TABLE, {"prompt": prompt, "resposta": answer, "data": data_iso})

    print(answer)


if __name__ == "__main__":
    main()
