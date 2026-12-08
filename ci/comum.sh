# Trechos comuns aos scripts que geram os pacotes da Jangada nas outras distribuições
# (ci/fedora.sh, ci/arch.sh, ci/slackware.sh). Para ser lido com ". ci/comum.sh".

# O Rust: o do sistema, se já houver um novo o bastante (o Slackware -current traz o dele
# na série d); senão, o do rustup. Com o do sistema não existe ~/.cargo/env: ler esse
# arquivo sem conferir derrubava o pacote do Slackware depois de horas compilando o motor.
instalar_rust() {
    minimo=$(sed -n 's/^rust-version = "1\.\([0-9]*\).*/\1/p' Cargo.toml | head -1)
    atual=$(rustc --version 2>/dev/null | sed -n 's/^rustc 1\.\([0-9]*\)\..*/\1/p')
    if command -v cargo >/dev/null 2>&1 && [ -n "$atual" ] && [ "$atual" -ge "${minimo:-0}" ]; then
        echo "==> Rust do sistema: $(rustc --version)"
        return 0
    fi
    # (IPv4: no contêiner do Slackware o IPv6 não sai.)
    if command -v curl >/dev/null 2>&1 && curl -V >/dev/null 2>&1; then
        curl -4 --proto '=https' --tlsv1.2 -sSf --retry 3 https://sh.rustup.rs | sh -s -- -y --profile minimal
    else
        wget -4 -q -O /tmp/rustup-init "https://static.rust-lang.org/rustup/dist/$(uname -m)-unknown-linux-gnu/rustup-init"
        chmod +x /tmp/rustup-init
        /tmp/rustup-init -y --profile minimal
    fi
    . "$HOME/.cargo/env"
}

# Depois de instalar o pacote gerado: os arquivos estão no lugar e o programa acha todas
# as bibliotecas (um pacote com dependência errada falha aqui, e não no computador de quem
# baixou).
conferir() {
    for f in /usr/bin/jangada /usr/lib/jangada/jangada /usr/share/applications/jangada.desktop \
             /usr/share/icons/hicolor/48x48/apps/jangada.png; do
        [ -e "$f" ] || { echo "ERRO: o pacote não instalou $f"; exit 1; }
    done
    falta=$(ldd /usr/lib/jangada/jangada | grep "not found" || true)
    [ -z "$falta" ] || { echo "ERRO: a Jangada não acha:"; echo "$falta"; exit 1; }
    # O programa abre (sem tela: só gera os ícones e sai).
    d=$(mktemp -d)
    /usr/lib/jangada/jangada --icons "$d" || { echo "ERRO: a Jangada não abre"; exit 1; }
    rm -rf "$d"
    echo "Pacote conferido: instalado, com todas as bibliotecas."
}

# O motor WPE compilado à parte que vai junto no pacote (ci/motor-slackware.sh), no Debian e
# no Fedora: nenhum dos dois tem o WPE 2.54 com a WPE Platform. Grava nos processos e nas
# bibliotecas dele onde ficam as outras (/usr/lib/jangada/motor/lib, fora das pastas do
# sistema: sem isso a página fica preta) e prepara a compilação da Jangada contra ele.
#   usar_motor PASTA     (PASTA: a raiz que o ci/motor-slackware.sh deixou)
# Depois: MOTOR aponta o motor (para o JANGADA_MOTOR do preparar.sh).
usar_motor() {
    MOTOR="$1/usr/lib/jangada/motor"
    [ -f "$MOTOR/VERSAO" ] || { echo "ERRO: sem o motor em $MOTOR"; exit 1; }
    for f in "$MOTOR"/libexec/*/* "$MOTOR"/lib/*.so.* "$MOTOR"/lib/gstreamer-1.0/*.so; do
        [ -f "$f" ] && [ ! -L "$f" ] && patchelf --set-rpath /usr/lib/jangada/motor/lib "$f"
    done
    # Os .pc dizem /usr/lib/jangada/motor (onde o motor fica instalado): uma cópia deles
    # aponta a pasta daqui. (Não o PKG_CONFIG_SYSROOT_DIR: ele mudaria também os caminhos
    # das bibliotecas do sistema.)
    pc=$(mktemp -d)
    for f in "$MOTOR"/lib/pkgconfig/*.pc; do
        sed "s|/usr/lib/jangada/motor|$MOTOR|g" "$f" > "$pc/$(basename "$f")"
    done
    export PKG_CONFIG_PATH="$pc${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
    # O programa procura o motor no lugar instalado; na compilação, os ícones o rodam antes.
    export RUSTFLAGS="-C link-args=-Wl,-rpath,/usr/lib/jangada/motor/lib"
    export LD_LIBRARY_PATH="$MOTOR/lib"
    export JANGADA_MOTOR_TIPO=wpe
    pkg-config --modversion wpe-webkit-2.0 wpe-platform-2.0
}

# Depois de instalar o pacote com o motor junto: os processos do motor (o da página, o da
# rede e o da GPU) estão no lugar e acham todas as bibliotecas sem o LD_LIBRARY_PATH.
conferir_motor() {
    for f in /usr/lib/jangada/motor/libexec/wpe-webkit-2.0/WPEWebProcess \
             /usr/lib/jangada/motor/libexec/wpe-webkit-2.0/WPENetworkProcess \
             /usr/lib/jangada/motor/libexec/wpe-webkit-2.0/WPEGPUProcess; do
        [ -x "$f" ] || { echo "ERRO: falta $f"; exit 1; }
        falta=$(ldd "$f" | grep "not found" || true)
        [ -z "$falta" ] || { echo "ERRO: $f não acha:"; echo "$falta"; exit 1; }
    done
    # O WebRTC: os plugins do GStreamer que o motor usa (os da distribuição).
    for p in webrtc nice dtls sctp srtp; do
        gst-inspect-1.0 "$p" >/dev/null 2>&1 || { echo "ERRO: o WebRTC do motor não acha o plugin $p do GStreamer"; exit 1; }
    done
    echo "Motor WPE conferido: os processos acham as bibliotecas, e o WebRTC os plugins."
}
