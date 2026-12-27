# Aplicacao web completa (HTML + API REST JSON + db) no vibeOS.
# Corre-se no terminal: python /exemplos/webapp.py
import http, db, json

DB_PATH = "notas.db"
TABLE = "notas"
HTML = (
    "<!doctype html><html><head><meta charset='utf-8'><title>Notas</title>"
    "<style>body{font-family:sans-serif;background:#0f172a;color:#e2e8f0;padding:2em;max-width:600px}"
    "li{padding:4px 0}input,button{padding:6px 10px;margin-top:8px}</style></head><body>"
    "<h1>Notas vibeOS</h1><ul id='lista'></ul>"
    "<form id='f'><input id='t' placeholder='Nova nota' required> <button>Guardar</button></form>"
    "<script>const l=document.getElementById('lista');"
    "function carregar(){fetch('/api/notas').then(r=>r.json()).then(ns=>{"
    "l.innerHTML='';ns.forEach(n=>{const li=document.createElement('li');"
    "li.textContent='#'+n.id+' '+n.texto;l.appendChild(li);});});}"
    "document.getElementById('f').onsubmit=e=>{e.preventDefault();const t=document.getElementById('t');"
    "fetch('/api/notas',{method:'POST',headers:{'Content-Type':'application/json'},"
    "body:JSON.stringify({texto:t.value})}).then(()=>{t.value='';carregar();});};"
    "carregar();</script></body></html>"
)


def atender(metodo, caminho, corpo):
    rota = caminho.split("?")[0]
    if rota == "/" and metodo == "GET":
        return http.html_response(HTML)
    if rota == "/api/notas" and metodo == "GET":
        notas = db.select(DB_PATH, TABLE) if TABLE in db.tables(DB_PATH) else []
        return http.json_response(notas)
    if rota == "/api/notas" and metodo == "POST":
        try:
            dados = json.loads(corpo)
        except ValueError:
            return http.json_response({"erro": "json invalido"}, status=400)
        texto = str(dados.get("texto", "")).strip() if isinstance(dados, dict) else ""
        if texto == "":
            return http.json_response({"erro": "texto obrigatorio"}, status=400)
        if TABLE not in db.tables(DB_PATH):
            db.create_table(DB_PATH, TABLE)
        nota_id = db.insert(DB_PATH, TABLE, {"texto": texto})
        return http.json_response({"id": nota_id, "texto": texto}, status=201)
    return http.json_response({"erro": "nao encontrado"}, status=404)


print("Webapp Python na porta 8000. Ctrl+C para parar.")
http.serve(8000, atender)
