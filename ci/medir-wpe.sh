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
# Sem a tela (travada ou apagada), um compositor sem tela dá os quadros a 60 Hz:
#   WLR_BACKENDS=headless WLR_RENDERER=gles2 WLR_RENDER_DRM_DEVICE=/dev/dri/renderD128 labwc &
#   WAYLAND_DISPLAY=wayland-0 ci/medir-wpe.sh URL
# (wayland-0: o socket que ele criou; a escala lá é 1.)
# BINÁRIO: o padrão é o release em target/wpe (cargo build --release --no-default-features
# --features motor-wpe --target-dir target/wpe).
set -euo pipefail

url=${1:?"uso: $0 URL [SEGUNDOS] [BINÁRIO]"}
seg=${2:-10}
bin=${3:-target/wpe/release/jangada}
[ -x "$bin" ] || { echo "falta o binário $bin" >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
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
    env XDG_DATA_HOME="$tmp/$rotulo" XDG_CONFIG_HOME="$tmp/$rotulo" XDG_CACHE_HOME="$tmp/$rotulo" JANGADA_WPE_DEBUG=1 "$@" "$bin" --private "$url" >"$tmp/$rotulo.log" 2>&1 &
    local pid=$!
    sleep 4
    local a aj aw
    a=$(tiques $pid); aj=$(de $pid jangada); aw=$(de $pid WPEWebProcess)
    sleep "$seg"
    local b bj bw
    b=$(tiques $pid); bj=$(de $pid jangada); bw=$(de $pid WPEWebProcess)
    kill $pid 2>/dev/null; wait $pid 2>/dev/null || true
    local q
    q=$({ grep -oE "GPU [0-9]+ quadros/s \(maior intervalo [0-9]+ ms\)" "$tmp/$rotulo.log" || true; } | awk '{s+=$2; n++; g=$6+0; if (g>m) m=g} END {if (n) printf "%.0f quadros/s em média enquanto anima (%d amostras), pior intervalo %d ms", s/n, n, m; else print "sem quadros pela GPU"}')
    printf '%-4s CPU total %3d%% de um núcleo (jangada %d%%, WPEWebProcess %d%%); %s\n' "$rotulo" \
        $(( (b - a) * 100 / tck / seg )) $(( (bj - aj) * 100 / tck / seg )) $(( (bw - aw) * 100 / tck / seg )) "$q"
    grep -m1 -E "caminho" "$tmp/$rotulo.log" | cut -c1-120 || true
}

echo "== $url, $seg s"
medir gpu
medir shm JANGADA_WPE_SHM=1
