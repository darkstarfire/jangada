#!/bin/sh
# Gera o .tgz do Slackware da Jangada em pacotes/. A árvore dos arquivos vem de
# preparar.sh; o Slackware não resolve dependências, então a descrição diz o que o
# sistema precisa (instale pelo slackpkg se faltar).
#
#   ./empacotar-slackware.sh
set -e
cd "$(dirname "$0")"
die() { echo "empacotar-slackware.sh: $*" >&2; exit 1; }
command -v tar >/dev/null || die "falta o tar"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
./preparar.sh "$tmp/raiz"
raiz="$tmp/raiz"
v=$(cat "$raiz/versao"); rm -f "$raiz/versao"
motor=$(cat "$raiz/motor"); rm -f "$raiz/motor"
motor_nome=WebKitGTK
# O que o motor usa do Slackware (o WPE não usa o GTK 4).
motor_usa="gtk4, glib2, libsoup3, gstreamer e os plugins (base, good,"
if [ "$motor" = wpe ]; then
    motor_nome="WPE WebKit"
    motor_usa="glib2, libsoup3, gstreamer e os plugins (base, good,"
fi
# O motor vem junto (JANGADA_MOTOR no preparar.sh, o caso do Slackware) ou é o do sistema.
if [ -d "$raiz/usr/lib/jangada/motor" ]; then
    onde="junto (em /usr/lib/jangada/motor); o resto é do Slackware -current:"
else
    onde="do sistema (instale-o à parte); o resto é do Slackware -current:"
fi
mkdir -p "$raiz/install"
cat > "$raiz/install/slack-desc" <<DESC
jangada: jangada (o navegador do Glove OS)
jangada:
jangada: Navegador com o motor $motor_nome e a janela do Glove. O motor vem
jangada: $onde
jangada: $motor_usa
jangada: bad-free, libav), icu4c, harfbuzz, libwebp, woff2, libsecret, mesa.
jangada: Para o Slackware 15.0, use a Jangada 1.15 (motor do Chromium).
jangada:
jangada: https://github.com/fabioaacarneiro/jangada
jangada:
DESC
mkdir -p pacotes
# A marca dos pacotes de terceiros (nome-versão-arquitetura-construção_marca), como o
# slackpkg+ espera.
saida="$PWD/pacotes/jangada-$v-x86_64-1_glove.tgz"
tar -czf "$saida" --owner=0 --group=0 --numeric-owner -C "$raiz" .
echo "==> Pacote: $saida"
