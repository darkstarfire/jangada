#!/bin/sh
# Compila a Jangada e monta a árvore dos arquivos do pacote numa pasta (a mesma para
# todos os formatos: o .deb, o .rpm, o pacote do Arch e o .tgz do Slackware).
#
#   ./preparar.sh PASTA
#
# O motor é o WebKitGTK 6.0 do sistema (os pacotes dependem dele); a compilação precisa
# dele e do GTK 4 para desenvolvimento (libwebkitgtk-6.0-dev, webkitgtk6.0-devel,
# webkitgtk-6.0). Onde a distribuição não tem o WebKitGTK (o Slackware), JANGADA_MOTOR
# aponta a pasta do motor compilado à parte, que vai junto em /usr/lib/jangada/motor.
# A Jangada fica em /usr/lib/jangada; /usr/bin/jangada aponta para lá.
# Quem chama lê a versão em `versao` (uma linha) dentro da pasta, para o nome do pacote,
# e o motor em `motor` (gtk ou wpe), para as dependências.
#
# JANGADA_MOTOR_TIPO=wpe: o motor WPE WebKit 2.54+ com a WPE Platform API
# (docs/PORTE-WPE.md, docs/COMPILAR-WPE.md), em vez do WebKitGTK. A compilação precisa do
# wpe-webkit-2.0 e do wpe-platform-2.0 para desenvolvimento, e vai para target/wpe (o
# release do WebKitGTK em target/release fica como estava), a não ser com CARGO_TARGET_DIR.
set -e
cd "$(dirname "$0")"
die() { echo "preparar.sh: $*" >&2; exit 1; }
dest=${1:?uso: ./preparar.sh PASTA}
command -v pkg-config >/dev/null || die "falta o pkg-config"
tipo=${JANGADA_MOTOR_TIPO:-gtk}
case $tipo in
    gtk)
        pkg-config --exists webkitgtk-6.0 || die "falta o WebKitGTK 6.0 para desenvolvimento (libwebkitgtk-6.0-dev, webkitgtk6.0-devel ou webkitgtk-6.0)"
        motor_nome="WebKitGTK $(pkg-config --modversion webkitgtk-6.0)"
        recursos=""
        ;;
    wpe)
        pkg-config --exists 'wpe-webkit-2.0 >= 2.54' wpe-platform-2.0 || die "falta o WPE WebKit 2.54+ com a WPE Platform para desenvolvimento (wpe-webkit-2.0 e wpe-platform-2.0)"
        motor_nome="WPE WebKit $(pkg-config --modversion wpe-webkit-2.0)"
        recursos="--no-default-features --features motor-wpe"
        ;;
    *) die "JANGADA_MOTOR_TIPO deve ser gtk ou wpe (veio: $tipo)" ;;
esac
[ -f ui/Cargo.toml ] || git submodule update --init --recursive
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
echo "==> Compilando a Jangada $v ($motor_nome)"
# A pasta dos artefatos: CARGO_TARGET_DIR, se o build usar outra; senão target (WebKitGTK)
# ou target/wpe (WPE).
padrao=target
[ "$tipo" = wpe ] && padrao=target/wpe
alvo=${CARGO_TARGET_DIR:-$padrao}
# shellcheck disable=SC2086
cargo build --release $recursos --target-dir "$alvo"
d=$alvo/release
[ -x "$d/jangada" ] || die "a compilação não deixou o programa"
mkdir -p "$dest"
tmp=$dest
lib="$tmp/usr/lib/jangada"
mkdir -p "$lib" "$tmp/usr/bin" "$tmp/usr/share/doc/jangada" "$tmp/usr/share/applications" "$tmp/usr/share/icons/hicolor"
cp "$d/jangada" "$lib/"
strip --strip-unneeded "$lib/jangada" 2>/dev/null || true
# O motor compilado à parte (só onde a distribuição não o tem).
if [ -n "$JANGADA_MOTOR" ]; then
    [ -d "$JANGADA_MOTOR" ] || die "JANGADA_MOTOR não é uma pasta: $JANGADA_MOTOR"
    mkdir -p "$lib/motor"
    cp -a "$JANGADA_MOTOR"/. "$lib/motor/"
fi
ln -sf ../lib/jangada/jangada "$tmp/usr/bin/jangada"
# O ícone nos tamanhos do tema (menus e lançadores de fora do Glove).
"$d/jangada" --icons "$tmp/usr/share/icons/hicolor" || die "não deu para gerar os ícones"
cat > "$tmp/usr/share/applications/jangada.desktop" <<'DESK'
[Desktop Entry]
Type=Application
Name=Jangada
GenericName=Navegador
GenericName[en]=Web Browser
Comment=O navegador do Glove OS
Comment[en]=The Glove OS web browser
Exec=jangada %U
Icon=jangada
Terminal=false
Categories=Network;WebBrowser;
MimeType=text/html;application/xhtml+xml;x-scheme-handler/http;x-scheme-handler/https;x-scheme-handler/magnet;application/x-bittorrent;
StartupWMClass=jangada
Keywords=web;internet;navegador;browser;
DESK
cp README.md "$tmp/usr/share/doc/jangada/"
site=https://webkitgtk.org/
[ "$tipo" = wpe ] && site=https://wpewebkit.org/
if [ -n "$JANGADA_MOTOR" ] && [ "$tipo" = wpe ]; then
    # O motor WPE que vai junto é o do submódulo motor/wpewebkit: o WPE publicado com os
    # remendos da Jangada. O código exato é o do commit gravado na marca do motor (VERSAO:
    # wpe-VERSÃO-COMMIT), como a LGPL pede para uma biblioteca modificada.
    commit_motor=$(sed -n 's/^wpe-[0-9.]*-\([0-9a-f]*\)$/\1/p' "$JANGADA_MOTOR/VERSAO" 2>/dev/null)
    printf 'Jangada %s: motor %s (LGPL-2.1, em /usr/lib/jangada/motor), compilado do código de\nhttps://github.com/darkstarfire/wpewebkit (commit %s): o WPE WebKit de %s\ncom os remendos da Jangada (impressão em PDF vetorial, WebRTC).\n' "$v" "${motor_nome% *}" "${commit_motor:-desconhecido}" "$site" > "$tmp/usr/share/doc/jangada/SOURCE"
elif [ -n "$JANGADA_MOTOR" ]; then
    printf 'Jangada %s: motor %s (LGPL-2.1, compilado do código de %s, em /usr/lib/jangada/motor).\n' "$v" "${motor_nome% *}" "$site" > "$tmp/usr/share/doc/jangada/SOURCE"
else
    printf 'Jangada %s: motor %s do sistema (LGPL-2.1, %s).\n' "$v" "${motor_nome% *}" "$site" > "$tmp/usr/share/doc/jangada/SOURCE"
fi
find "$tmp/usr" -type d -exec chmod 755 {} +
find "$tmp/usr/share" -type f -exec chmod 644 {} +
chmod 755 "$lib/jangada"
printf '%s\n' "$v" > "$tmp/versao"
printf '%s\n' "$tipo" > "$tmp/motor"
echo "==> Árvore pronta em $dest"
