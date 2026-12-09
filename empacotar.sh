#!/bin/sh
# Gera o pacote .deb da Jangada em pacotes/ (Debian, Ubuntu e o Glove OS).
#
#   ./empacotar.sh
#
# A árvore dos arquivos vem de preparar.sh (a mesma dos outros formatos). O pacote
# substitui o glove-web (o nome de antes) e vira o navegador padrão do sistema
# (x-www-browser).
#
# Com o motor junto (JANGADA_MOTOR no preparar.sh, o motor WPE do CI: ci/debian.sh), as
# dependências das bibliotecas saem do dpkg-shlibdeps, que lê os programas e as
# bibliotecas do pacote: o pacote só instala onde elas existem (o Debian trixie e o Glove
# OS, onde o motor foi compilado).
set -e
cd "$(dirname "$0")"
die() { echo "empacotar.sh: $*" >&2; exit 1; }
command -v dpkg-deb >/dev/null || die "falta o dpkg-deb"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
./preparar.sh "$tmp/raiz"
raiz="$tmp/raiz"
v=$(cat "$raiz/versao"); rm -f "$raiz/versao"
motor=$(cat "$raiz/motor"); rm -f "$raiz/motor"
motor_pasta="$raiz/usr/lib/jangada/motor"
# As dependências do motor (JANGADA_MOTOR_TIPO e JANGADA_MOTOR no preparar.sh).
if [ -d "$motor_pasta" ]; then
    command -v dpkg-shlibdeps >/dev/null || die "falta o dpkg-shlibdeps (dpkg-dev)"
    # Os programas e as bibliotecas ELF do pacote (a Jangada e o motor).
    elfs=""
    for f in $(find "$raiz/usr/lib/jangada" -type f); do
        [ "$(head -c4 "$f" | tail -c3)" = ELF ] && elfs="$elfs $f"
    done
    # O dpkg-shlibdeps pede um debian/control; as bibliotecas do próprio motor (-l) não
    # viram dependência.
    mkdir -p "$tmp/shlibs/debian"
    printf 'Source: jangada\n\nPackage: jangada\nArchitecture: amd64\n' > "$tmp/shlibs/debian/control"
    # shellcheck disable=SC2086
    libs=$(cd "$tmp/shlibs" && dpkg-shlibdeps -O --ignore-missing-info -l"$motor_pasta/lib" -l"$motor_pasta/lib/gstreamer-1.0" $elfs 2>"$tmp/shlibs.log" | sed -n 's/^shlibs:Depends=//p') \
        || { cat "$tmp/shlibs.log" >&2; die "o dpkg-shlibdeps falhou"; }
    [ -n "$libs" ] || { cat "$tmp/shlibs.log" >&2; die "o dpkg-shlibdeps não achou nenhuma dependência"; }
    # Os plugins do GStreamer que o motor carrega ao rodar (o WebRTC: nice e o srtp do bad).
    motor_deps="$libs, gstreamer1.0-plugins-base, gstreamer1.0-nice"
elif [ "$motor" = wpe ]; then
    motor_deps="libwpewebkit-2.0-1 (>= 2.54)"
else
    motor_deps="libwebkitgtk-6.0-4 (>= 2.42), libjavascriptcoregtk-6.0-1, libgtk-4-1 (>= 4.14)"
fi
mkdir -p "$raiz/DEBIAN"
cp debian/postinst debian/prerm "$raiz/DEBIAN/"
chmod 755 "$raiz/DEBIAN/postinst" "$raiz/DEBIAN/prerm"
size=$(du -sk "$raiz" | cut -f1)
# A descrição diz o motor (o do sistema ou o que vem junto).
sed -e "s/@VERSAO@/$v/" -e "s/@TAMANHO@/$size/" -e "s/@MOTOR@/$motor_deps/" -e '/^Description:/,$d' debian/control > "$raiz/DEBIAN/control"
if [ "$motor" = wpe ] && [ -d "$motor_pasta" ]; then
    cat >> "$raiz/DEBIAN/control" <<'DESC'
Description: Jangada, the Glove OS web browser (WPE WebKit engine)
 The browser of the Glove desktop: the WPE WebKit engine (wpewebkit.org with Jangada's
 patches, github.com/darkstarfire/wpewebkit, shipped in /usr/lib/jangada/motor) with
 Glove's own window, tabs, address bar and pages (start page, errors), in the classic or
 the modern look. The GPU draws the pages; video codecs come from GStreamer (H.264
 included). Ad and tracker shields, private windows, passwords in the system keyring,
 extensions. Printing and Save as PDF make vector PDFs with selectable text and links.
DESC
elif [ "$motor" = wpe ]; then
    cat >> "$raiz/DEBIAN/control" <<'DESC'
Description: Jangada, the Glove OS web browser (WPE WebKit engine)
 The browser of the Glove desktop: the system WPE WebKit engine with Glove's own window,
 tabs, address bar and pages (start page, errors), in the classic or the modern look.
 The GPU draws the pages; video codecs come from GStreamer (H.264 included). Ad and
 tracker shields, private windows, passwords in the system keyring, extensions.
DESC
else
    sed -n '/^Description:/,$p' debian/control >> "$raiz/DEBIAN/control"
fi
mkdir -p pacotes
f="pacotes/jangada_${v}_amd64.deb"
dpkg-deb --root-owner-group -Zxz --build "$raiz" "$f" >/dev/null
echo "==> Pacote: $f"
