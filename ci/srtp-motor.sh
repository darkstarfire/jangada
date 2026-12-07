#!/bin/sh
# O SRTP do WebRTC do motor no Slackware: o Slackware não traz a libsrtp2, e o
# gst-plugins-bad dele vem sem o plugin srtp (que cifra o áudio e o vídeo das chamadas).
# Os dois vão junto no motor, em /usr/lib/jangada/motor: a libsrtp2 em lib/ e o plugin em
# lib/gstreamer-1.0/ (a Jangada põe essa pasta no GST_PLUGIN_PATH ao rodar com o motor do
# pacote). O resto do WebRTC é do Slackware: o webrtcbin, o dtls e o sctp do
# gst-plugins-bad, e o ICE pela libnice (o plugin nice vem com ela).
#
#   sh ci/srtp-motor.sh PASTA
#
# PASTA é a raiz da árvore do motor (a mesma do ci/motor-slackware.sh). Chamado por ele
# quando o WebRTC está ligado; à parte, serve para conferir a receita em minutos.
set -e
cd "$(dirname "$0")/.."
destino=${1:?uso: sh ci/srtp-motor.sh PASTA}
destino=$(cd "$destino" && pwd)
prefixo=/usr/lib/jangada/motor
# A libsrtp2 (a série 2; a 1.x, libsrtp, é a antiga) e o gst-plugins-bad, conferidos pela
# soma fixada aqui (a do gst-plugins-bad é a do .sha256sum publicado ao lado do tarball).
SRTP=2.5.0
SRTP_SHA256=8a43ef8e9ae2b665292591af62aa1a4ae41e468b6d98d8258f91478735da4e09
GST=1.28.9
GST_SHA256=4a4e0b7bf84f868378c48f143a7ac3a98923b488a5b74f1a35ba46bc3c43f6b1

# O que o WebRTC do motor pede do sistema, antes de compilar qualquer coisa.
falta=""
for m in "gstreamer-webrtc-1.0 >= 1.18.4" "gstreamer-rtp-1.0" "openssl >= 3" "nice"; do
    pkg-config --exists "$m" || falta="$falta  - $m (pkg-config)
"
done
if [ -n "$falta" ]; then
    printf 'srtp-motor.sh: falta, para o WebRTC do motor:\n%s' "$falta" >&2
    echo "srtp-motor.sh: no Slackware, a série l (gst-plugins-bad-free, libnice) e a n (openssl); ou compile o motor com ENABLE_WEB_RTC=OFF" >&2
    exit 1
fi
# O plugin srtp é compilado contra o GStreamer do sistema: o código tem de ser da mesma
# série (1.28) ou de uma anterior a ele.
gst_sistema=$(pkg-config --modversion gstreamer-1.0)
case $gst_sistema in
    1.28.* | 1.29.* | 1.3[0-9].*) ;;
    *) echo "srtp-motor.sh: o GStreamer do sistema é o $gst_sistema; o plugin srtp daqui pede o 1.28 ou mais novo" >&2; exit 1 ;;
esac

trab=$(mktemp -d)
trap 'rm -rf "$trab"' EXIT
cd "$trab"
baixar() { # ARQUIVO SOMA ENDEREÇO
    curl -4 -fsSL --retry 3 -o "$1" "$3" || wget -4 -q -O "$1" "$3" || { echo "srtp-motor.sh: não consegui baixar $1" >&2; return 1; }
    echo "$2  $1" | sha256sum -c - >/dev/null || { echo "srtp-motor.sh: a soma de $1 não confere" >&2; return 1; }
}
baixar "libsrtp-$SRTP.tar.gz" "$SRTP_SHA256" "https://github.com/cisco/libsrtp/archive/v$SRTP/libsrtp-$SRTP.tar.gz"
baixar "gst-plugins-bad-$GST.tar.xz" "$GST_SHA256" "https://gstreamer.freedesktop.org/src/gst-plugins-bad/gst-plugins-bad-$GST.tar.xz"

# A libsrtp2, com o OpenSSL (as cifras AES-GCM que o WebRTC negocia), sem testes nem
# documentação.
tar xzf "libsrtp-$SRTP.tar.gz"
meson setup srtp-build "libsrtp-$SRTP" --prefix="$prefixo" --libdir=lib --buildtype=release \
    -Dcrypto-library=openssl -Dtests=disabled -Ddoc=disabled -Dpcap-tests=disabled >/dev/null
ninja -C srtp-build >/dev/null
DESTDIR="$destino" meson install -C srtp-build --no-rebuild >/dev/null

# Só o plugin srtp do gst-plugins-bad, contra a libsrtp2 de cima e o GStreamer do sistema.
# O .pc da libsrtp2 diz /usr/lib/jangada/motor: uma cópia aponta para a árvore (um sysroot
# do pkg-config valeria também para o GStreamer do sistema). Ao rodar, o plugin acha a
# libsrtp2 em /usr/lib/jangada/motor/lib.
tar xJf "gst-plugins-bad-$GST.tar.xz"
mkdir pc
sed "s|^prefix=.*|prefix=$destino$prefixo|" "$destino$prefixo/lib/pkgconfig/libsrtp2.pc" > pc/libsrtp2.pc
PKG_CONFIG_PATH="$trab/pc${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}" \
meson setup gst-build "gst-plugins-bad-$GST" --buildtype=release -Dauto_features=disabled \
    -Dsrtp=enabled -Dintrospection=disabled -Dexamples=disabled -Dtests=disabled -Ddoc=disabled \
    -Dtools=disabled -Dnls=disabled -Dorc=disabled -Dgpl=disabled \
    -Dc_link_args="-Wl,-rpath,$prefixo/lib" >/dev/null
ninja -C gst-build ext/srtp/libgstsrtp.so >/dev/null
mkdir -p "$destino$prefixo/lib/gstreamer-1.0"
install -m 755 gst-build/ext/srtp/libgstsrtp.so "$destino$prefixo/lib/gstreamer-1.0/"
# O plugin saiu da pasta de compilação, com ela no rpath: fica só a do motor (o
# ci/slackware.sh grava a mesma de novo, também no motor que vem do cache).
if command -v patchelf >/dev/null 2>&1; then
    patchelf --set-rpath "$prefixo/lib" "$destino$prefixo/lib/gstreamer-1.0/libgstsrtp.so"
fi
strip --strip-unneeded "$destino$prefixo/lib/gstreamer-1.0/libgstsrtp.so" "$destino$prefixo"/lib/libsrtp2.so.* 2>/dev/null || true
# O motor só usa a biblioteca: sem os cabeçalhos e o .pc dela.
rm -rf "$destino$prefixo/include/srtp2" "$destino$prefixo/lib/pkgconfig/libsrtp2.pc" "$destino$prefixo/lib/libsrtp2.so"
echo "==> SRTP do motor: libsrtp2 $SRTP e o plugin srtp do GStreamer $GST (sistema: $gst_sistema)"
