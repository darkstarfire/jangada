#!/bin/bash
# Mede a Jangada com o motor WPE numa página: a CPU de todos os processos (a Jangada, o da
# página, o da rede) e o ritmo dos quadros pela GPU, e o mesmo pela CPU (SHM) para
# comparar. Precisa da sessão Wayland com a tela acesa (com ela apagada, o compositor não
# desenha e não há quadros). Usa um perfil temporário e a janela privada: o perfil de
# verdade não é tocado.
#
#   ci/medir-wpe.sh URL [SEGUNDOS] [BINÁRIO]
#
# Durante a medida, use a página como for medir (role, dê play no vídeo, entre na chamada).
# A janela precisa estar visível: o compositor não manda quadros a uma janela escondida
# (outra área de trabalho, minimizada, tela apagada), e a medida diz quando foi isso.
#
# Sem a tela (travada ou apagada), um compositor sem tela dá os quadros a 60 Hz. Ele não
# pode ficar com o socket `wayland-0`: os programas GTK e Qt de uma sessão X11 tentam
# primeiro o `wayland-0` e abririam nele, invisíveis. Segure a trava do `wayland-0` antes:
#   flock -n "$XDG_RUNTIME_DIR/wayland-0.lock" sleep 3600 &
#   WLR_BACKENDS=headless WLR_RENDERER=gles2 WLR_RENDER_DRM_DEVICE=/dev/dri/renderD128 labwc &
#   WAYLAND_DISPLAY=wayland-N ci/medir-wpe.sh URL
# (wayland-N: o socket que ele criou, o primeiro livre depois do 0; a escala lá é 1.)
# BINÁRIO: o padrão é o release em target/wpe (cargo build --release --no-default-features
# --features motor-wpe --target-dir target/wpe). Um build de depuração mede bem mais CPU.
#
# Os logs ficam em $TMPDIR/medir-wpe.* (o caminho sai no fim); os perfis temporários saem.
set -euo pipefail

url=${1:?"uso: $0 URL [SEGUNDOS] [BINÁRIO]"}
seg=${2:-10}
bin=${3:-target/wpe/release/jangada}
[ -x "$bin" ] || { echo "falta o binário $bin" >&2; exit 1; }
tmp=$(mktemp -d "${TMPDIR:-/tmp}/medir-wpe.XXXXXX")
# Os perfis saem; os logs ficam para ver o que aconteceu.
trap 'rm -rf "$tmp"/gpu "$tmp"/shm; echo "logs: $tmp"' EXIT
tck=$(getconf CLK_TCK)
escudos=${XDG_CACHE_HOME:-$HOME/.cache}/jangada/shields
[ -s "$escudos/filters.txt" ] || echo "aviso: sem filtros compilados em $escudos; a medida inclui compilá-los" >&2

arvore() { echo "$1"; for c in $(pgrep -P "$1"); do arvore "$c"; done; }
tiques() { local t=0; for p in $(arvore "$1"); do [ -r /proc/$p/stat ] && t=$((t + $(awk '{print $14+$15}' /proc/$p/stat))); done; echo "$t"; }
de() { local t=0; for p in $(arvore "$1"); do [ "$(cat /proc/$p/comm 2>/dev/null)" = "$2" ] && t=$((t + $(awk '{print $14+$15}' /proc/$p/stat))); done; echo "$t"; }

medir() {
    local rotulo=$1; shift
    mkdir -p "$tmp/$rotulo/jangada"
    # Os filtros dos escudos já compilados do perfil de verdade: sem eles, um perfil novo
    # baixa as listas e o WebKit as compila (uns 6 s de CPU na Jangada), e a medida seria
    # disso, não da página.
    if [ -s "$escudos/filters.txt" ]; then
        cp -r "$escudos" "$tmp/$rotulo/jangada/shields"
    fi
    # JANGADA_WPE_DEBUG=2: uma linha por quadro entregue ao compositor e por quadro mostrado
    # por ele, com o tempo desde que a Jangada subiu.
    env XDG_DATA_HOME="$tmp/$rotulo" XDG_CONFIG_HOME="$tmp/$rotulo" XDG_CACHE_HOME="$tmp/$rotulo" JANGADA_WPE_DEBUG=2 "$@" "$bin" --private "$url" >"$tmp/$rotulo.log" 2>&1 &
    local pid=$!
    sleep 4
    local a aj aw
    a=$(tiques $pid); aj=$(de $pid jangada); aw=$(de $pid WPEWebProcess)
    sleep "$seg"
    local b bj bw
    b=$(tiques $pid); bj=$(de $pid jangada); bw=$(de $pid WPEWebProcess)
    kill $pid 2>/dev/null; wait $pid 2>/dev/null || true
    printf '%-4s CPU total %3d%% de um núcleo (jangada %d%%, WPEWebProcess %d%%)\n' "$rotulo" \
        $(( (b - a) * 100 / tck / seg )) $(( (bj - aj) * 100 / tck / seg )) $(( (bw - aw) * 100 / tck / seg ))
    # Os quadros dentro da medida (de 4 s a 4 s + SEGUNDOS desde que a Jangada subiu): os
    # entregues ao compositor (GPU) ou desenhados pela janela (SHM), e os que o compositor
    # disse ter mostrado.
    awk -v ini=4000 -v fim=$(( 4000 + seg * 1000 )) -v seg="$seg" '
        /quadro (GPU|SHM) entregue/ { t=$(NF-1)+0; if (t>=ini && t<=fim) { n++; if (ant && t-ant>maior) maior=t-ant; ant=t } }
        /quadro (GPU|SHM) na tela/ { t=$(NF-1)+0; if (t>=ini && t<=fim) tela++ }
        /quadro (GPU|SHM) entregue/ { total++ }
        END {
            # Mostrados: na GPU, o `frame` do compositor para a página; no SHM (sem superfície
            # da página), os que a janela desenhou.
            printf "     quadros: %d entregues (%.1f/s), %d mostrados (%s), maior intervalo %d ms; %d desde a abertura\n", n, n/seg, tela, (FILENAME ~ /shm/ ? "desenhados pela janela" : "pelo compositor"), maior, total
            if (total == 0) print "     nenhum quadro desde a abertura: a página não chegou a desenhar (veja o log)"
            else if (n == 0) print "     nenhum quadro na medida: a página ficou parada (nada mudou na tela) ou a janela parou de receber quadros"
            else if (tela == 0) print "     o compositor não mostrou nenhum: a janela estava escondida (outra área de trabalho, minimizada, tela apagada)"
        }' "$tmp/$rotulo.log"
    # O caminho escolhido (sem a lista inteira de formatos) e o formato que o motor usou.
    { grep -m1 -E "caminho" "$tmp/$rotulo.log" || true; } | awk -F', formatos: ' '{ if (NF > 1) { n = split($2, f, " "); printf "%s, %d formatos (o primeiro: %s)\n", $1, n, f[1] } else print $1 }'
    { grep -m1 -E "buffer DMA-BUF novo|quadros .* por SHM" "$tmp/$rotulo.log" || true; } | cut -c1-160
    { grep -m3 -E "recusou|Failed|GBM|ERROR|panicked" "$tmp/$rotulo.log" || true; } | cut -c1-160
}

echo "== $url, $seg s"
medir gpu
medir shm JANGADA_WPE_SHM=1
