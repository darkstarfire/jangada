#!/bin/sh
# Compila a Jangada com o motor WPE e gera o pacote do Arch (.pkg.tar.zst) num contêiner
# Arch. O Arch tem o WPE WebKit 2.54 com a WPE Platform (wpewebkit): o pacote depende dele,
# e não leva o motor do submódulo motor/wpewebkit. Sem os remendos da Jangada, imprimir e
# salvar uma página em PDF dão um erro explícito (wpe/imprimir.rs); salvar ou imprimir um
# PDF aberto numa aba (o arquivo original) funciona.
set -e
cd "$(dirname "$0")/.."
. ci/comum.sh
# (O clang: o bindgen do xkbcommon-sys, no motor WPE.)
pacman -Syu --noconfirm --needed base-devel rust clang pkgconf curl zstd git fontconfig ttf-dejavu \
    libxkbcommon systemd-libs wpewebkit libsoup3 glib2 wayland
pkg-config --modversion wpe-webkit-2.0 wpe-platform-2.0
JANGADA_MOTOR_TIPO=wpe ./empacotar-arch.sh
ls pacotes/jangada-*.pkg.tar.zst
# O pacman instala as dependências do pacote (os plugins do GStreamer etc.).
pacman -U --noconfirm pacotes/jangada-*.pkg.tar.zst
conferir
