#!/bin/sh
# O motor da Jangada no Slackware: o Slackware não traz o WebKitGTK, então ele é
# compilado aqui (do código publicado em webkitgtk.org, conferido pela soma) e vai junto
# no pacote da Jangada, em /usr/lib/jangada/motor. O resto (GTK 4, GStreamer, libsoup 3…)
# é o do Slackware -current.
#
#   sh ci/motor-slackware.sh PASTA
#
# Deixa a árvore em PASTA/usr/lib/jangada/motor. Se ela já existe com a mesma versão (o
# cache do CI), não compila de novo. Leva umas duas horas na primeira vez.
#
# JANGADA_MOTOR_TIPO=wpe: o WPE WebKit (wpewebkit.org) com a WPE Platform API e sem as
# plataformas prontas dele (a plataforma é a da Jangada) nem a API antiga (libwpe), em vez
# do WebKitGTK (docs/PORTE-WPE.md, docs/COMPILAR-WPE.md).
#
# MOTOR_SO_CONFIGURAR=1: para depois do CMake (confere as opções e as dependências em
# minutos, sem as horas da compilação) e deixa o log dele em PASTA/cmake.log.
# MOTOR_CODIGO=ARQUIVO: o código do motor já baixado (conferido pela mesma soma).
#
# O WebRTC (RTCPeerConnection, chamadas de vídeo pelo navegador) vem ligado
# (RELATORIO-PARIDADE-WPE.md, 7.25). A compilação pede o gstreamer-webrtc-1.0
# (gst-plugins-bad) e o OpenSSL 3; ao rodar, o motor usa a pilha do WebRTC do GStreamer:
# - o webrtcbin, o dtls e o sctp do gst-plugins-bad do Slackware;
# - o ICE pela libnice do Slackware (o plugin nice vem com ela), no processo da página: sem
#   a caixa de areia, ele vê a rede de verdade. Sem a librice (USE_LIBRICE=OFF), que o
#   Slackware não tem; ela só é obrigatória com a caixa de areia;
# - o SRTP: a libsrtp2 e o plugin srtp, que o Slackware não tem, vão junto no motor
#   (ci/srtp-motor.sh, que também confere o resto antes da compilação).
# ENABLE_WEB_RTC=OFF: o motor sem o WebRTC (menor, sem essas dependências; só o
# RTCPeerConnection falta).
# MOTOR_SRTP=sistema: o SRTP é o da distribuição (o plugin srtp do gst-plugins-bad dela,
# como no Debian e no Fedora), e o ci/srtp-motor.sh não roda.
# O script serve também ao Debian e ao Fedora (ci/debian.sh, ci/fedora.sh): o motor WPE
# vai junto nos pacotes deles, porque nenhum dos dois tem o WPE 2.54 com a WPE Platform.
set -e
cd "$(dirname "$0")/.."
destino=${1:?uso: sh ci/motor-slackware.sh PASTA}
# A versão do motor (a mesma linha das distribuições; subir aqui a cada correção).
WEBKIT=2.54.3
WEBKIT_SHA256=2779c1b46f88762e8400650271ba14452dc4e30b37059981552d8b562b7d0862
# A sha512 do mesmo arquivo: o endereço dele no cache de fontes do Fedora, o segundo
# endereço, se o webkitgtk.org não responder. A soma conferida continua a sha256 acima.
WEBKIT_SHA512=92421344d97b6c6be6a69cb26863afa124b95b26b9787df3da5997fd5428b400c58fc9b5997c20b2949216d028a1be3b3cd7d4ca20e5bdf3fb6fa6b1ad6525d4
# O WPE WebKit da mesma versão (a soma é a publicada em wpewebkit.org, no .sums).
WPE_SHA256=787afd32ae23eac061621465390f44a462e874a9ebaba0b65521d7237fa8a5e4
tipo=${JANGADA_MOTOR_TIPO:-gtk}
webrtc=${ENABLE_WEB_RTC:-ON}
case $webrtc in
    ON | OFF) ;;
    *) echo "motor-slackware.sh: ENABLE_WEB_RTC deve ser ON ou OFF" >&2; exit 1 ;;
esac
case $tipo in
    gtk) nome=WebKitGTK; pacote=webkitgtk; soma=$WEBKIT_SHA256; site=https://webkitgtk.org/releases
        espelho=https://src.fedoraproject.org/repo/pkgs/webkitgtk/webkitgtk-$WEBKIT.tar.xz/sha512/$WEBKIT_SHA512/webkitgtk-$WEBKIT.tar.xz ;;
    wpe) nome="WPE WebKit"; pacote=wpewebkit; soma=$WPE_SHA256; site=https://wpewebkit.org/releases; espelho="" ;;
    *) echo "motor-slackware.sh: JANGADA_MOTOR_TIPO deve ser gtk ou wpe" >&2; exit 1 ;;
esac
UNIFDEF=2.12
UNIFDEF_SHA256=43ce0f02ecdcdc723b2475575563ddb192e988c886d368260bc0a63aee3ac400
# Baixa do primeiro endereço que responder e confere pela soma fixada aqui (IPv4: no
# contêiner o IPv6 não sai). Mais de um endereço: o servidor do unifdef costuma derrubar a
# conexão, e sem outro a compilação inteira parava ali.
#   baixar ARQUIVO SOMA ENDEREÇO...
baixar() {
    # Nomes só desta função: o sh não tem variável local, e um `soma` aqui trocava a soma do
    # motor pela do unifdef (baixado antes, pela mesma função) e nenhum download batia.
    arquivo=$1
    b_soma=$2
    shift 2
    # Cada endereço tem três tentativas: um download que chega truncado ou estragado (o curl
    # não acusa, só a soma) já derrubou a compilação inteira; agora ele é baixado de novo.
    for endereco in "$@"; do
        for tentativa in 1 2 3; do
            rm -f "$arquivo"
            if curl -4 -fsSL --retry 3 --retry-all-errors --max-time 900 -o "$arquivo" "$endereco" || wget -4 -q -O "$arquivo" "$endereco"; then
                echo "$b_soma  $arquivo" | sha256sum -c - && return 0
                echo "motor-slackware.sh: $arquivo veio com a soma errada (tentativa $tentativa de 3)" >&2
                # O que chegou no lugar (uma página HTML de bloqueio, um arquivo cortado): o log diz.
                echo "motor-slackware.sh: chegaram $(wc -c < "$arquivo") bytes: $(file -b "$arquivo" 2>/dev/null || head -c 200 "$arquivo" | tr -c "[:print:]" " ")" >&2
            fi
            [ "$tentativa" = 3 ] || sleep 10
        done
        echo "motor-slackware.sh: não veio de $endereco" >&2
    done
    echo "motor-slackware.sh: não consegui baixar $arquivo" >&2
    return 1
}
motor="$destino/usr/lib/jangada/motor"
# A marca da árvore: o motor e a versão (o cache do CI de um não serve para o outro).
marca=$WEBKIT
[ "$tipo" = wpe ] && marca="wpe-$WEBKIT"
# Sem o WebRTC, outra marca: um motor não serve no lugar do outro.
[ "$webrtc" = OFF ] && marca="$marca-sem-webrtc"
if [ -f "$motor/VERSAO" ] && [ "$(cat "$motor/VERSAO")" = "$marca" ]; then
    echo "==> Motor $nome $WEBKIT já compilado (cache)"
    exit 0
fi
rm -rf "$destino"
mkdir -p "$destino"
# O SRTP do WebRTC antes do motor: confere as dependências do WebRTC em segundos, e não
# depois das horas da compilação.
if [ "$webrtc" = ON ] && [ "${MOTOR_SRTP:-}" != sistema ]; then
    sh ci/srtp-motor.sh "$destino"
fi
trab=$(mktemp -d)
trap 'rm -rf "$trab"' EXIT
cd "$trab"
# O unifdef (a compilação do WebKit precisa; o Slackware não tem). Já instalado, fica o
# que há (instalar em /usr/local pede root fora do contêiner).
if ! command -v unifdef >/dev/null 2>&1; then
baixar "unifdef-$UNIFDEF.tar.xz" "$UNIFDEF_SHA256" \
    "https://dotat.at/prog/unifdef/unifdef-$UNIFDEF.tar.xz" \
    "https://sources.voidlinux.org/unifdef-$UNIFDEF/unifdef-$UNIFDEF.tar.xz"
tar xf "unifdef-$UNIFDEF.tar.xz"
# C17: no C23 (o GCC do -current), `constexpr` virou palavra reservada e o unifdef a usa como nome.
make -s -C "unifdef-$UNIFDEF" CFLAGS="-O2 -std=gnu17" prefix=/usr/local install >/dev/null
fi
# O código do motor (a soma é a publicada no site dele, no .sums da versão).
if [ -n "$MOTOR_CODIGO" ]; then
    cp "$MOTOR_CODIGO" "$pacote-$WEBKIT.tar.xz"
    echo "$soma  $pacote-$WEBKIT.tar.xz" | sha256sum -c -
else
    # shellcheck disable=SC2086
    baixar "$pacote-$WEBKIT.tar.xz" "$soma" "$site/$pacote-$WEBKIT.tar.xz" $espelho
fi
tar xf "$pacote-$WEBKIT.tar.xz"
cd "$pacote-$WEBKIT"
# A parte do porte: o GTK 4 ou a WPE Platform (sem as plataformas prontas do WPE nem a API
# antiga, a libwpe: a Jangada traz a plataforma dela, docs/PORTE-WPE.md).
if [ "$tipo" = wpe ]; then
    porte="-DPORT=WPE -DENABLE_WPE_PLATFORM=ON -DENABLE_WPE_PLATFORM_WAYLAND=OFF -DENABLE_WPE_PLATFORM_DRM=OFF -DENABLE_WPE_PLATFORM_HEADLESS=OFF -DENABLE_WPE_LEGACY_API=OFF"
else
    porte="-DPORT=GTK -DUSE_GTK4=ON"
fi
# Só o que a Jangada usa (sem documentação, MiniBrowser, WebDriver, gamepad, voz). A
# caixa de areia do motor (bubblewrap) fica de fora: o Slackware não a tem. (Onde ela
# existir, o motor precisa do caminho certo dela: -DBWRAP_EXECUTABLE=/usr/bin/bwrap.)
# shellcheck disable=SC2086
cmake -S . -B build -GNinja \
    $porte -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX=/usr/lib/jangada/motor -DCMAKE_INSTALL_LIBDIR=lib -DCMAKE_INSTALL_LIBEXECDIR=libexec \
    -DENABLE_DOCUMENTATION=OFF -DENABLE_INTROSPECTION=OFF -DENABLE_MINIBROWSER=OFF -DENABLE_WEBDRIVER=OFF \
    -DENABLE_BUBBLEWRAP_SANDBOX=OFF -DENABLE_GAMEPAD=OFF -DENABLE_SPEECH_SYNTHESIS=OFF -DENABLE_JOURNALD_LOG=OFF \
    -DUSE_LIBBACKTRACE=OFF -DUSE_SYSPROF_CAPTURE=OFF -DUSE_AVIF=OFF \
    -DENABLE_WEB_RTC="$webrtc" -DUSE_LIBRICE=OFF \
    >"$destino/cmake.log" 2>&1 || { tail -60 "$destino/cmake.log"; echo "motor-slackware.sh: o CMake do motor falhou (log em $destino/cmake.log)" >&2; exit 1; }
# Uma opção que o CMake não conhece (escrita errada, ou que não existe neste porte) passa
# calada: o aviso dele vai para a saída.
if grep -q "Manually-specified variables were not used" "$destino/cmake.log"; then
    echo "AVISO: opções que o CMake do motor não usou:"
    sed -n '/Manually-specified variables were not used/,/^$/p' "$destino/cmake.log" | sed -n '2,$p' | grep -v '^$'
fi
if [ -n "$MOTOR_SO_CONFIGURAR" ]; then
    echo "==> CMake do $nome $WEBKIT pronto (MOTOR_SO_CONFIGURAR; log em $destino/cmake.log)"
    exit 0
fi
# Metade dos núcleos (a ligação das bibliotecas grandes pede muita memória).
n=$(( $(nproc) / 2 ))
[ "$n" -ge 2 ] || n=2
ninja -C build -j "$n"
DESTDIR="$destino" ninja -C build install >/dev/null
strip --strip-unneeded "$motor"/lib/*.so.* 2>/dev/null || true
printf '%s\n' "$marca" > "$motor/VERSAO"
echo "==> Motor $nome $WEBKIT em $motor"
