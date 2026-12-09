#!/bin/sh
# Gera o .rpm da Jangada em pacotes/ (Fedora e as da mesma família). A árvore dos
# arquivos vem de preparar.sh; o rpmbuild só monta o pacote.
#
#   ./empacotar-rpm.sh
set -e
cd "$(dirname "$0")"
die() { echo "empacotar-rpm.sh: $*" >&2; exit 1; }
command -v rpmbuild >/dev/null || die "falta o rpmbuild (pacote rpm-build)"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
./preparar.sh "$tmp/raiz"
raiz="$tmp/raiz"
v=$(cat "$raiz/versao"); rm -f "$raiz/versao"
motor=$(cat "$raiz/motor"); rm -f "$raiz/motor"
# As dependências do motor (JANGADA_MOTOR_TIPO e JANGADA_MOTOR no preparar.sh). Com o
# motor junto (o WPE do CI: ci/fedora.sh), as bibliotecas que ele usa saem do rpm sozinho
# (os Requires automáticos), menos as do próprio motor: essas não viram dependência nem
# são oferecidas ao sistema.
motor_pasta="$raiz/usr/lib/jangada/motor"
excluir=""
if [ "$motor" = wpe ] && [ -d "$motor_pasta" ]; then
    motor_nome="WPE WebKit"
    # Os plugins do GStreamer que o motor carrega ao rodar (o WebRTC: nice e o srtp do bad).
    motor_deps="gstreamer1-plugins-base libnice-gstreamer1"
    motor_desc="the WPE WebKit engine (wpewebkit.org with Jangada's patches,
github.com/darkstarfire/wpewebkit, shipped in /usr/lib/jangada/motor)"
    # Os nomes das bibliotecas do motor (libWPEWebKit-2.0, libsrtp2…), com o ponto escapado.
    nomes=$(find "$motor_pasta/lib" -name '*.so*' \( -type f -o -type l \) | sed -e 's|.*/||' -e 's/\.so.*//' | sort -u | sed 's/[.+]/\\\\&/g' | paste -sd'|' -)
    excluir="%global __requires_exclude ^($nomes)\\\\.so
%global __provides_exclude_from ^/usr/lib/jangada/motor/.*\$"
elif [ "$motor" = wpe ]; then
    motor_nome="WPE WebKit"
    motor_deps="wpewebkit >= 2.54"
    motor_desc="the system WPE WebKit engine"
else
    motor_nome="WebKitGTK"
    motor_deps="webkitgtk6.0 >= 2.42 gtk4 >= 4.14"
    motor_desc="the system WebKitGTK engine (kept up to date by the
distribution)"
fi
top="$tmp/rpm"
mkdir -p "$top/SPECS" "$top/BUILD" "$top/RPMS" "$top/SOURCES" "$top/SRPMS" "$top/BUILDROOT"
# A lista dos arquivos, para o %files.
lista="$tmp/lista"
# Só os arquivos: os diretórios são dos pacotes do sistema (filesystem, hicolor…) ou se
# criam com os arquivos.
(cd "$raiz" && find . -type f -o -type l | sed 's|^\.||') > "$lista"
sed -i -e '/^%dir /!s|^/|%attr(-,root,root) /|' "$lista"
cat > "$top/SPECS/jangada.spec" <<SPEC
Name: jangada
Version: $v
Release: 1
Summary: Jangada, the Glove OS web browser ($motor_nome engine)
License: GPL-3.0-or-later
URL: https://github.com/fabioaacarneiro/jangada
Requires: $motor_deps glib2 libxkbcommon systemd-libs gstreamer1-plugins-good gstreamer1-plugins-bad-free gstreamer1-plugin-openh264
Provides: glove-web
Obsoletes: glove-web < 1.0.0
Recommends: wl-clipboard curl gstreamer1-plugin-libav pipewire-gstreamer
%global debug_package %{nil}
$excluir
%description
The browser of the Glove desktop: $motor_desc with Glove's own window, tabs, address bar
and pages, in the classic or the modern look. Video codecs come from GStreamer (H.264 by
OpenH264; the full set with the RPM Fusion gstreamer1-plugin-libav).

%install
cp -a $raiz/. %{buildroot}/

%files -f $lista
SPEC
rpmbuild --define "_topdir $top" --define "_build_id_links none" -bb "$top/SPECS/jangada.spec" >/dev/null
mkdir -p pacotes
rpm=$(ls "$top"/RPMS/*/jangada-"$v"-1.*.rpm | head -1)
cp "$rpm" pacotes/
echo "==> Pacote: pacotes/$(basename "$rpm")"
