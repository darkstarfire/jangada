#!/bin/sh
# Compila a Jangada com o motor WPE e gera o .rpm num contêiner Fedora
# (.github/workflows/release.yml). O Fedora não tem o WPE WebKit: o motor WPE 2.54 é
# compilado à parte (ci/motor-slackware.sh, guardado no cache do CI em motor-fedora/) e vai
# junto no pacote, em /usr/lib/jangada/motor. O resto do que ele usa (GStreamer, libsoup 3,
# ICU…) é do Fedora, e o rpm tira as dependências das bibliotecas sozinho.
set -e
cd "$(dirname "$0")/.."
. ci/comum.sh
# O que o WPE WebKit pede para compilar (o ruby com o rubygems: sem ele o ruby nem abre, e
# os pacotes fracos não vêm), o WebRTC (OpenSSL, o gst-plugins-bad-free) e o
# da Jangada (o clang: o bindgen do xkbcommon-sys, no motor WPE). O motor é o do submódulo
# motor/wpewebkit (o git o busca, se faltar); a harfbuzz-subset do PDF vetorial vem no
# harfbuzz-devel.
dnf install -y --setopt=install_weak_deps=False \
    gcc gcc-c++ make cmake ninja-build gperf unifdef ruby rubygems perl python3 pkgconf-pkg-config \
    rpm-build curl ca-certificates findutils tar gzip which xz git patchelf clang clang-devel \
    fontconfig dejavu-sans-fonts \
    glib2-devel libsoup3-devel libxml2-devel libxslt-devel sqlite-devel libgcrypt-devel \
    libtasn1-devel libicu-devel harfbuzz-devel freetype-devel fontconfig-devel \
    enchant2-devel hyphen-devel libjpeg-turbo-devel libpng-devel libwebp-devel lcms2-devel \
    libjxl-devel woff2-devel openjpeg2-devel cairo-devel \
    gstreamer1-devel gstreamer1-plugins-base-devel gstreamer1-plugins-bad-free-devel \
    mesa-libgbm-devel libdrm-devel libepoxy-devel wayland-devel wayland-protocols-devel \
    libxkbcommon-devel at-spi2-core-devel atk-devel at-spi2-atk-devel libseccomp-devel \
    systemd-devel expat-devel \
    zlib-ng-compat-devel openssl-devel
# As bibliotecas do Ruby que os geradores do motor usam (json, yaml, erb): no Fedora são
# pacotes à parte. Num dnf separado, que pula os nomes que não existirem: um nome diferente
# não derruba o resto. (O getoptlong, que saiu do Ruby 4 e o Fedora não empacota, só é
# usado pelo libpas/export.rb, que a compilação não roda.)
dnf install -y --setopt=install_weak_deps=False --skip-unavailable \
    ruby-default-gems rubygem-json rubygem-psych rubygem-erb
ruby -e 'require "json"; require "yaml"; require "erb"; puts "ruby: as bibliotecas dos geradores carregam"'
motor_raiz="$PWD/motor-fedora"
# O SRTP do WebRTC é o do Fedora (o plugin srtp do gstreamer1-plugins-bad-free).
MOTOR_SRTP=sistema JANGADA_MOTOR_TIPO=wpe sh ci/motor-slackware.sh "$motor_raiz"
usar_motor "$motor_raiz"
instalar_rust
git config --global --add safe.directory "*"
JANGADA_MOTOR="$MOTOR" ./empacotar-rpm.sh
unset LD_LIBRARY_PATH
ls pacotes/jangada-*.rpm
rpm -qpR pacotes/jangada-*.rpm
# O dnf instala também as dependências do pacote: confere os nomes e as bibliotecas.
dnf install -y --setopt=install_weak_deps=False ./pacotes/jangada-*.rpm
conferir
conferir_motor
