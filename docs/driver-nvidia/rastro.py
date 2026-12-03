# rastro.py: conta os EGLSync criados e destruídos num processo da página do WebKit; no fim,
# a pilha de quem criou os que sobraram (veja docs/DRIVER-NVIDIA.md). Uso, com PID o
# WPEWebProcess já com a página aberta:
#
#   SAIDA=saida.txt gdb -p PID -batch -ex "set pagination off" \
#     -ex "handle SIGINT stop nopass" -ex "handle SIGPIPE nostop noprint pass" \
#     -x rastro.py -ex continue -ex "python gdb.relatorio()"
#
# Redimensione a janela algumas vezes e mande SIGINT ao PID: o relatório vai para $SAIDA.
import gdb, collections, os
vivos = {}
conta = collections.Counter()
def pilha():
    f = gdb.newest_frame().older(); r = []
    while f is not None and len(r) < 8:
        r.append(f.pc()); f = f.older()
    return tuple(r)
class Fim(gdb.FinishBreakpoint):
    def __init__(self, pil):
        super().__init__(gdb.newest_frame(), internal=True); self.pil = pil
    def stop(self):
        v = int(self.return_value) if self.return_value is not None else 0
        conta['volta'] += 1
        if v: vivos[v] = self.pil
        return False
    def out_of_scope(self): pass
class Cria(gdb.Breakpoint):
    def stop(self):
        conta['cria'] += 1
        try:
            Fim(pilha())
        except Exception as e:
            conta['erro ' + str(e)[:60]] += 1
        return False
class Destroi(gdb.Breakpoint):
    def stop(self):
        conta['destroi'] += 1
        v = int(gdb.parse_and_eval("$rsi")); vivos.pop(v, None); return False
def alvo(n):
    v = int(gdb.parse_and_eval(f"*(unsigned long*)&epoxy_{n}"))
    gdb.write(f"{n} -> {v:#x} {gdb.execute(f'info symbol {v}', to_string=True).strip()}\n")
    return f"*{v:#x}"
for n in ("eglCreateSync", "eglCreateSyncKHR"): Cria(alvo(n), internal=True)
for n in ("eglDestroySync", "eglDestroySyncKHR"): Destroi(alvo(n), internal=True)
def relatorio():
    c = collections.Counter(vivos.values())
    with open(os.environ["SAIDA"], "w") as f:
        f.write(f"vivos: {len(vivos)} {dict(conta)}\n")
        for p, n in c.most_common(8):
            f.write(f"== {n}\n" + "\n".join(gdb.execute(f"info symbol {a}", to_string=True).strip() + f"  {a:#x}" for a in p) + "\n")
gdb.relatorio = relatorio
