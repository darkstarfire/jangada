#!/bin/sh
# Compila a Jangada com o motor WPE e gera o .deb num contêiner Debian trixie (o Glove OS
# é ele). O trixie só tem o WPE 2.48, sem a WPE Platform: o motor WPE 2.54 é compilado à
# parte (ci/motor-slackware.sh, guardado no cache do CI em motor-debian/) e vai junto no
# pacote, em /usr/lib/jangada/motor. O resto do que ele usa (GStreamer, libsoup 3, ICU…)
# é do Debian, e as dependências do pacote saem do dpkg-shlibdeps (empacotar.sh).
set -e
cd "$(dirname "$0")/.."
. ci/comum.sh
export DEBIAN_FRONTEND=noninteractive
apt-get update
# O que o WPE WebKit pede para compilar (o Build-Depends do wpewebkit do Debian, sem a API
# antiga, mais o que a 2.54 pede a mais: libhyphen e enchant), o WebRTC (OpenSSL, o
# gst-plugins-bad), e o da Jangada (o clang: o bindgen do xkbcommon-sys, no motor WPE).
# O motor é o do submódulo motor/wpewebkit (o git o busca, se faltar); a harfbuzz-subset
# do PDF vetorial vem no libharfbuzz-dev.
apt-get install -y --no-install-recommends build-essential pkg-config cmake ninja-build \
    gperf unifdef ruby perl python3 ca-certificates curl git xz-utils patchelf dpkg-dev \
    binutils fontconfig fonts-dejavu-core clang libclang-dev \
    libglib2.0-dev libsoup-3.0-dev libxml2-dev libxslt1-dev libsqlite3-dev libgcrypt20-dev \
    libtasn1-6-dev libicu-dev libharfbuzz-dev libfreetype-dev libfontconfig-dev \
    libenchant-2-dev libhyphen-dev libjpeg-dev libpng-dev libwebp-dev liblcms2-dev \
    libjxl-dev libwoff-dev libopenjp2-7-dev libcairo2-dev \
    libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libgstreamer-plugins-bad1.0-dev \
    libgbm-dev libdrm-dev libepoxy-dev libwayland-dev wayland-protocols libxkbcommon-dev \
    libatk-bridge2.0-dev libatk1.0-dev libseccomp-dev libsystemd-dev libudev-dev \
    libexpat1-dev zlib1g-dev libssl-dev
motor_raiz="$PWD/motor-debian"
# O SRTP do WebRTC é o do Debian (o plugin srtp do gstreamer1.0-plugins-bad).
MOTOR_SRTP=sistema JANGADA_MOTOR_TIPO=wpe sh ci/motor-slackware.sh "$motor_raiz"
usar_motor "$motor_raiz"
instalar_rust
git config --global --add safe.directory "*"
JANGADA_MOTOR="$MOTOR" ./empacotar.sh
unset LD_LIBRARY_PATH
ls -l pacotes/
dpkg-deb -f pacotes/jangada_*.deb Depends
# O apt instala as dependências do pacote (as bibliotecas do motor, o GStreamer): confere.
apt-get install -y ./pacotes/jangada_*.deb
conferir
# O gst-inspect-1.0, para a conferência dos plugins do WebRTC (o contêiner não o tem).
apt-get install -y --no-install-recommends gstreamer1.0-tools
conferir_motor
