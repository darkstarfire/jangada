# Compilar e rodar a Jangada com o motor WPE

O guia prático do porte WPE (branch `jangada-WPEWebKit`). Explica como compilar o WPE
WebKit, compilar a Jangada com ele, as variáveis de ambiente que valem e as armadilhas já
encontradas. O porte em si (arquitetura, decisões) está em [`PORTE-WPE.md`](PORTE-WPE.md);
o estado e as medidas, em [`RELATORIO-PARIDADE-WPE.md`](RELATORIO-PARIDADE-WPE.md).

O motor padrão da Jangada continua o **WebKitGTK 6.0**. O WPE é uma opção de compilação.

## 0. O caminho curto

Numa máquina com o WPE WebKit 2.54+ instalado com a WPE Platform (seção 1), Rust 1.89+ e
os pacotes de desenvolvimento das bibliotecas (seção 2):

```sh
git clone --recurse-submodules -b jangada-WPEWebKit https://github.com/darkstarfire/jangada.git
cd jangada
pkg-config --modversion wpe-webkit-2.0 wpe-platform-2.0   # 2.54.3 e 2.54.3

# Depuração (target/debug/jangada)
cargo build --no-default-features --features motor-wpe
# Release, numa pasta à parte para não apagar o release do GTK (target/wpe/release/jangada)
cargo build --release --no-default-features --features motor-wpe --target-dir target/wpe
# Testes
cargo test --no-default-features --features motor-wpe

# Numa sessão Wayland (o Glove, ou outro compositor com DMA-BUF)
target/wpe/release/jangada https://wpewebkit.org
```

## 1. O WPE WebKit

### 1.1 A versão e o que é obrigatório

- **Versão:** 2.54.3, a mesma do WebKitGTK que a Jangada usa. As crates `wpe-webkit` e
  `wpe-platform` 2.54.3 pedem `wpe-webkit-2.0 >= 2.54` e `wpe-platform-2.0` no
  `pkg-config`, e o `preparar.sh` confere os dois.
- **A WPE Platform API é obrigatória** (`-DENABLE_WPE_PLATFORM=ON`). A Jangada implementa a
  plataforma dela: `GloveDisplay`, `GloveView`, `GloveToplevel`, `GloveScreen` e
  `GloveSyncObserver`, em `src/wpe/plataforma.rs` e `src/wpe/ritmo.rs`. Sem
  `wpe-platform-2.0` a Jangada não compila.
- **A API antiga não é usada** (`-DENABLE_WPE_LEGACY_API=OFF`). A `libwpe` e o
  `wpebackend-fdo` não fazem falta. Nesta máquina eles estão instalados (`libwpe-1.16.3`,
  `wpebackend-fdo-1.16.0`), mas a Jangada não os usa.
- **As plataformas prontas do WPE** (Wayland, DRM, Headless) também não são usadas: a da
  Wayland abre a própria janela xdg, e a Jangada desenha na janela do glove-ui. Elas podem
  ficar ligadas (o pacote desta máquina as tem) ou desligadas (a receita do CI).
- **GBM e libdrm** (`-DUSE_GBM=ON`, `-DUSE_LIBDRM=ON`, ligados por padrão no WPE): o
  caminho da GPU depende deles. É por eles que o motor desenha em buffers DMA-BUF
  (`WPEBufferDMABuf`) para a placa que o compositor indica (`WPEDRMDevice`). Sem eles a
  página só vem pela CPU (SHM).

### 1.2 As duas receitas

**A do CI** (`ci/motor-slackware.sh` com `JANGADA_MOTOR_TIPO=wpe`): o motor que vai dentro
do pacote do Slackware, em `/usr/lib/jangada/motor`. Ele baixa `wpewebkit-2.54.3.tar.xz`
de wpewebkit.org e confere a soma fixada no script. Também compila o `unifdef` 2.12
(com `-std=gnu17`), que o Slackware não tem. As opções:

```sh
cmake -S . -B build -GNinja \
    -DPORT=WPE -DENABLE_WPE_PLATFORM=ON -DENABLE_WPE_PLATFORM_WAYLAND=OFF \
    -DENABLE_WPE_PLATFORM_DRM=OFF -DENABLE_WPE_PLATFORM_HEADLESS=OFF -DENABLE_WPE_LEGACY_API=OFF \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX=/usr/lib/jangada/motor -DCMAKE_INSTALL_LIBDIR=lib -DCMAKE_INSTALL_LIBEXECDIR=libexec \
    -DENABLE_DOCUMENTATION=OFF -DENABLE_INTROSPECTION=OFF -DENABLE_MINIBROWSER=OFF -DENABLE_WEBDRIVER=OFF \
    -DENABLE_BUBBLEWRAP_SANDBOX=OFF -DENABLE_GAMEPAD=OFF -DENABLE_SPEECH_SYNTHESIS=OFF -DENABLE_JOURNALD_LOG=OFF \
    -DUSE_LIBBACKTRACE=OFF -DUSE_SYSPROF_CAPTURE=OFF -DUSE_AVIF=OFF
ninja -C build -j $(( $(nproc) / 2 ))     # metade dos núcleos (no mínimo 2)
```

- Sem a caixa de areia (`-DENABLE_BUBBLEWRAP_SANDBOX=OFF`), porque o Slackware não tem o
  bubblewrap.
- O script diz "umas duas horas na primeira vez" (no CI). Com o motor WPE, a configuração
  do CMake foi rodada até o fim, nesta máquina, com o tarball conferido pela soma do script
  (RELATORIO-PARIDADE-WPE.md, 7.11). Ficaram ligados `ENABLE_WPE_PLATFORM`, `USE_GBM`,
  `USE_LIBDRM` e `USE_GSTREAMER`, e desligados a API antiga, as plataformas prontas e o
  bubblewrap. O CMake não ignorou nenhuma das opções passadas. A compilação inteira não
  coube aqui: 4 núcleos e uns 20 GB de disco. Ela roda no job manual `slackware` do
  workflow `wpe.yml`.
- **O WebRTC vem ligado no motor do pacote** (RELATORIO-PARIDADE-WPE.md, 7.25):
  `-DENABLE_WEB_RTC=ON -DUSE_LIBRICE=OFF`. Sem a caixa de areia (o Slackware não tem o
  bubblewrap), o ICE fica com a libnice do Slackware, no processo da página, que vê a rede
  de verdade; a librice, que o Slackware não tem, só é obrigatória com a caixa de areia
  (como no WPE desta máquina, abaixo). O resto vem do Slackware (o webrtcbin, o dtls e o
  sctp do `gst-plugins-bad-free`, e o OpenSSL 3), menos o SRTP:
  - **`ci/srtp-motor.sh`** compila a libsrtp2 2.5.0 (com o OpenSSL, para o AES-GCM) e só o
    plugin `srtp` do gst-plugins-bad 1.28.9 (os dois conferidos pela soma) e os põe no
    motor: `lib/libsrtp2.so.1` e `lib/gstreamer-1.0/libgstsrtp.so` (o rpath é o do motor,
    sem cabeçalhos nem `.pc`). Leva segundos e roda antes do motor: antes, confere pelo
    `pkg-config` o `gstreamer-webrtc-1.0`, o `gstreamer-rtp-1.0`, o OpenSSL 3 e a libnice
    (`nice`), e para com a lista do que falta; e confere que o GStreamer do sistema é o
    1.28 ou mais novo;
  - a Jangada, com o motor do pacote, põe `lib/gstreamer-1.0` dele no `GST_PLUGIN_PATH`
    (ou no `GST_PLUGIN_PATH_1_0`, se houver), como já fazia com o `LD_LIBRARY_PATH`;
  - o `ci/slackware.sh` grava o rpath também no plugin e, depois de instalar o pacote,
    confere que os plugins `webrtc`, `nice`, `dtls`, `sctp` e `srtp` carregam.

  **`ENABLE_WEB_RTC=OFF`** compila sem o WebRTC (sem essas dependências; só o
  `RTCPeerConnection` falta), com outra marca no cache (`wpe-2.54.3-sem-webrtc`). O job
  `slackware` do `wpe.yml` passa `ENABLE_WEB_RTC=ON`; as chaves do cache dos dois
  workflows incluem o `ci/srtp-motor.sh`. Conferido aqui: o `ci/srtp-motor.sh` inteiro
  (o plugin carrega, com o `srtpenc` e o `srtpdec`), a mensagem quando falta dependência e
  o CMake do motor com o WebRTC, sem opção ignorada. Falta a compilação inteira no CI e
  uma chamada com o motor do pacote.
- **`MOTOR_SO_CONFIGURAR=1`** para o script depois do CMake e deixa o log em
  `PASTA/cmake.log`. **`MOTOR_CODIGO=ARQUIVO`** usa um tarball já baixado, conferido pela
  mesma soma. O `unifdef` só é compilado quando não há um instalado.

**A desta máquina** (`~/Downloads/src/wpewebkit/wpewebkit.SlackBuild`, pacote
`wpewebkit-2.54.3-x86_64-1_SBo`): o WPE do sistema, em `/usr`, usado em todos os testes
do porte. As opções:

```sh
cmake -B build -G Ninja \
  -DPORT=WPE -DCMAKE_BUILD_TYPE=Release \
  -DBWRAP_EXECUTABLE=/usr/bin/bwrap \
  -DCMAKE_INSTALL_PREFIX=/usr -DCMAKE_INSTALL_LIBDIR=lib64 \
  -DENABLE_WPE_PLATFORM=ON -DENABLE_WPE_LEGACY_API=OFF \
  -DENABLE_WPE_PLATFORM_WAYLAND=ON -DENABLE_WPE_PLATFORM_HEADLESS=ON \
  -DUSE_GBM=ON -DUSE_LIBDRM=ON \
  -DUSE_LIBBACKTRACE=OFF -DUSE_SYSTEM_SYSPROF_CAPTURE=NO \
  -DENABLE_DOCUMENTATION=OFF -DENABLE_INTROSPECTION=OFF -DENABLE_GAMEPAD=OFF \
  -DUSE_AVIF=ON -DUSE_JPEGXL=ON \
  -DENABLE_WEB_RTC=ON -DUSE_GSTREAMER_WEBRTC=ON -DUSE_LIBRICE=ON \
  -DCMAKE_C_FLAGS="-O2 -g0 -fPIC" -DCMAKE_CXX_FLAGS="-O2 -g0 -fPIC" \
  -DCMAKE_SHARED_LINKER_FLAGS="-fuse-ld=mold" -DCMAKE_EXE_LINKER_FLAGS="-fuse-ld=mold"
ninja -C build -j4          # NUMJOBS, padrão -j4
```

- **A caixa de areia está ligada** (o padrão), com `-DBWRAP_EXECUTABLE=/usr/bin/bwrap`.
  O WebKit grava esse caminho na biblioteca (conferido com `strings`). Sem a opção, ele
  gravava o primeiro `bwrap` do `PATH` de quem compilou. Aqui é o `/usr/local/bin/bwrap`,
  que vem antes no `PATH` e é outro programa. A caixa de areia também usa o
  `xdg-dbus-proxy` (em `/usr/bin`).
- **O ligador é o mold**, e o `-g0` deixa as bibliotecas sem símbolos de depuração. Os
  dois aliviam a memória e o tempo da ligação, a parte mais pesada da compilação. Com o ld
  padrão, use menos tarefas paralelas (a receita do CI usa metade dos núcleos).
- **O WebRTC está ligado** (pacote `wpewebkit-2.54.3-x86_64-3_SBo`, RELATORIO 7.24). Os
  cuidados:
  - o `-DUSE_GSTREAMER_WEBRTC=ON` sozinho não liga nada: sem `-DENABLE_WEB_RTC=ON` o
    CMake o desliga calado (o pacote `-1` saiu assim, sem `RTCPeerConnection`);
  - **`-DUSE_LIBRICE=ON` é obrigatório com a caixa de areia**: sem ele, o ICE roda com a
    libnice dentro do processo da página, que fica num namespace de rede só com o `lo`, e
    a conexão nunca sai de "new". Com a librice (`rice-proto`/`rice-io` 0.4.3, como o
    WebKitGTK daqui), o ICE vai para o processo de rede;
  - ao rodar, o GStreamer precisa dos plugins `webrtc`, `nice`, `dtls`, `sctp` e `srtp`.
    O `srtp` pede a **libsrtp2** (SlackBuilds) e o `gst-plugins-bad-free` recompilado
    depois dela, com `-D wpe=disabled` (o plugin `wpe` do GStreamer usa a API antiga,
    desligada neste WPE, e não compila).
- Instala os processos em `/usr/libexec/wpe-webkit-2.0/`: `WPEWebProcess`,
  `WPENetworkProcess` e `WPEGPUProcess`.

### 1.3 O que a compilação do WPE WebKit pede

- **Ferramentas:** CMake, Ninja, um compilador C++ recente (GCC ou Clang), `pkg-config`,
  Perl, Python 3, Ruby, `gperf` e `unifdef`. O Slackware não traz o `unifdef`; o CI o
  compila, e nesta máquina ele está em `unifdef-2.12-x86_64-1_SBo`. O mold é opcional.
- **Bibliotecas** (com os cabeçalhos): são as que o `libWPEWebKit-2.0.so` desta máquina
  pede (`readelf -d`):

  | Área | Bibliotecas |
  |---|---|
  | GLib e rede | glib/gio/gobject/gmodule 2, libsoup 3, libxml2, libxslt, sqlite3, libgcrypt/libgpg-error, libtasn1 |
  | Texto e fontes | ICU (`libicu*`), harfbuzz e harfbuzz-icu, freetype, fontconfig, enchant-2 (corretor), hyphen |
  | Imagens | libjpeg, libpng, libwebp (e demux/mux), lcms2; libavif e libjxl só com `USE_AVIF`/`USE_JPEGXL` |
  | Mídia | GStreamer 1.0 (core, base, app, audio, video, gl, allocators, pbutils, tag, fft) |
  | Gráficos e entrada | libgbm, libdrm, libepoxy, wayland-client/-server/-egl, libxkbcommon, libinput e libudev (as plataformas prontas), atk/atk-bridge (acessibilidade) |
  | Sistema | libseccomp (caixa de areia), elogind (o libsystemd daqui), expat, zlib |

### 1.4 O que o WPE pede para rodar

- **As bibliotecas acima** e os **processos do motor** em `libexec/wpe-webkit-2.0/`.
- **Os plugins do GStreamer** para áudio e vídeo. Os pacotes da Jangada pedem: no `.deb`,
  `gstreamer1.0-plugins-good`, `gstreamer1.0-plugins-bad` e `gstreamer1.0-libav`
  (`debian/control`); no `.rpm`, `gstreamer1-plugins-good`,
  `gstreamer1-plugins-bad-free` e `gstreamer1-plugin-openh264`.
- **Para a caixa de areia** (quando o motor foi compilado com ela): o `bwrap` no caminho
  gravado e o `xdg-dbus-proxy`.
- **Fontes** pelo fontconfig.
- **Para a câmera:** o PipeWire e o portal de câmera (`org.freedesktop.portal.Camera`)
  rodando na sessão, nos dois motores. No WPE 2.54 a câmera ainda não aparece de jeito
  nenhum (o caminho está desligado no código do WebKit; vem com a próxima versão estável).
  Ver a seção 6 e RELATORIO-PARIDADE-WPE.md, 7.28.
- **Uma placa com GBM e um compositor com DMA-BUF**, para o caminho da GPU. Sem eles o
  motor desenha na CPU (SHM).
- **O motor dentro do pacote** (Slackware): `ci/slackware.sh` grava com o `patchelf` o
  caminho `/usr/lib/jangada/motor/lib` nos processos e bibliotecas do motor. Sem isso os
  processos não acham as bibliotecas e a página fica preta. Sem o `patchelf`, depende-se
  de a Jangada ajustar o `LD_LIBRARY_PATH` (seção 4.3).

## 2. A Jangada com o motor WPE

### 2.1 O que a compilação pede

- **Rust 1.89 ou mais novo**, edição 2024. O `rust-version` está no `Cargo.toml`; o do
  glove-ui pede 1.86. Testado com o rustc 1.100.1.
- **O submódulo `ui/`**: o glove-ui do fork `darkstarfire/glove-ui`, branch `jangada/roda`
  (`.gitmodules`): o `main` do `fabioaacarneiro/glove-ui` (que tem o porte desde os PRs #3 e
  #4) mais os degraus da roda, até eles irem para lá (RELATORIO-PARIDADE-WPE.md, 7.21). Clone com `--recurse-submodules`, ou rode
  `git submodule update --init --recursive`. Num clone feito antes de uma troca de
  endereço, rode antes `git submodule sync`. O `preparar.sh` faz isso sozinho se faltar o
  `ui/Cargo.toml`.
- **A feature `motor-wpe`**, sempre com `--no-default-features`: o padrão é a `motor-gtk`,
  e as duas não convivem (o `main.rs` para com `compile_error!` com as duas ou com
  nenhuma).
  A `motor-wpe` liga as crates `wpe-webkit` e `wpe-platform` 2.54.3, `glib`/`gio` 0.22,
  `soup3` 0.9, `wayland-protocols` 0.32, `libc` e `miniz_oxide` 0.8. O glove-ui entra sem
  a feature `gtk` (Wayland puro).
- **O clang (a `libclang`)**: a `wpe-platform` puxa o `xkbcommon-sys`, que gera os
  bindings com o bindgen na compilação. Sem a `libclang` o build para no script dele
  ("failed to run custom build command for `xkbcommon-sys`"). Só o motor WPE pede: no
  GTK esse crate não entra. Foi o que derrubou a primeira rodada do `wpe.yml`.
- **No `pkg-config`**, os `-sys` usam o `system-deps` e param o build se faltar algum:
  `wpe-webkit-2.0 >= 2.54`, `wpe-platform-2.0` e `libsoup-3.0`. O resto (Wayland,
  xkbcommon, fontconfig/freetype do glove-ui, D-Bus pelo `zbus`) é o que o glove-ui e a
  Jangada já pedem no motor GTK. O SQLite vem dentro do `rusqlite` (`bundled`).
- **Conferir os tipos sem o WPE instalado**: o `system-deps` aceita pular o `pkg-config`.
  Só o `cargo check` funciona assim, porque nada é ligado:

  ```sh
  SYSTEM_DEPS_WPE_WEBKIT_2_0_NO_PKG_CONFIG=1 SYSTEM_DEPS_WPE_WEBKIT_2_0_LIB=WPEWebKit-2.0 \
  SYSTEM_DEPS_WPE_PLATFORM_2_0_NO_PKG_CONFIG=1 SYSTEM_DEPS_WPE_PLATFORM_2_0_LIB=WPEPlatform-2.0 \
    cargo check --no-default-features --features motor-wpe
  ```

### 2.2 Os comandos e onde fica cada binário

| O quê | Comando | Binário |
|---|---|---|
| GTK, depuração | `cargo build` | `target/debug/jangada` |
| GTK, release | `cargo build --release` | `target/release/jangada` |
| WPE, depuração | `cargo build --no-default-features --features motor-wpe` | `target/debug/jangada` |
| WPE, release | `cargo build --release --no-default-features --features motor-wpe --target-dir target/wpe` | `target/wpe/release/jangada` |
| Testes GTK / WPE | `cargo test` / `cargo test --no-default-features --features motor-wpe` | |
| Testes do glove-ui | `cd ui && cargo test -p glove-ui` (e `--features gtk`) | |

- **Os dois motores usam o mesmo `target/debug/jangada`**: o último compilado sobrescreve
  o outro. Antes de rodar ou testar o WPE em depuração, compile o WPE de novo.
- **O release do WPE fica em `target/wpe`**, porque um `cargo build --release` comum é o do
  GTK. É dele que o `ci/medir-wpe.sh` parte. Uma tela cinza vinha daqui: o release do GTK
  rodado achando que era o do WPE (RELATORIO-PARIDADE-WPE.md, 7.5).
- **O build de depuração** mede bem mais CPU que o release. As medidas de desempenho são no
  release.

### 2.3 Os pacotes

- **`JANGADA_MOTOR_TIPO=wpe ./preparar.sh PASTA`**:
  - confere o `wpe-webkit-2.0 >= 2.54` e o `wpe-platform-2.0`;
  - compila com `--no-default-features --features motor-wpe`;
  - monta a árvore e anota `wpe` no arquivo `motor` da pasta.
  
  Ele compila em `target/wpe` (ou no `CARGO_TARGET_DIR`), sem tocar no release do GTK
  em `target/release`.
- **`JANGADA_MOTOR=PASTA`**: o motor compilado à parte, que vai junto no pacote em
  `/usr/lib/jangada/motor`. É o caso do Slackware, que não tem o motor.
- **`empacotar.sh`** (`.deb`, depende de `libwpewebkit-2.0-1 (>= 2.54)`),
  **`empacotar-rpm.sh`** (`wpewebkit >= 2.54`), **`empacotar-arch.sh`** (`wpewebkit`) e
  **`empacotar-slackware.sh`**: leem o motor anotado pelo `preparar.sh`.
- **`ci/slackware.sh`**:
  1. compila o motor (`ci/motor-slackware.sh`, com cache);
  2. grava o caminho das bibliotecas com o `patchelf`;
  3. compila a Jangada contra a pasta do motor (`PKG_CONFIG_PATH`,
     `PKG_CONFIG_SYSROOT_DIR`, `RUSTFLAGS` com `-rpath /usr/lib/jangada/motor/lib`);
  4. confere com `ldd` se os processos `WPE*Process` acham todas as bibliotecas.
- **Conferido aqui** (7.11): `JANGADA_MOTOR_TIPO=wpe ./empacotar-slackware.sh` com o WPE
  do sistema.
  - O `.tgz` tem o binário do WPE, que liga só `libWPEWebKit-2.0` e nenhuma biblioteca do
    GTK, e o `ldd` acha tudo.
  - Ele tem também o `.desktop`, os 8 ícones, o `README` e o `SOURCE`, que diz "motor WPE
    WebKit do sistema".
  - O binário extraído roda `--version` e `--icons`.
  - A descrição diz se o motor vem junto ou é o do sistema.
- **As distribuições** (o job `distros` do `wpe.yml`, rodada de 1º/12):

  | Imagem | Pacote | WPE Platform | Serve para a Jangada |
  |---|---|---|---|
  | `archlinux:latest` | `wpewebkit` 2.54.3 | sim | sim |
  | `debian:sid` | `libwpewebkit-2.0-dev` 2.54.4 | sim | sim |
  | `debian:trixie` | `libwpewebkit-2.0-dev` 2.48.3 | não | não |
  | `ubuntu:latest` (26.04) | nenhum `wpewebkit` no `apt-cache search` | não | não |
  | `fedora:44` | nenhum `wpewebkit` no `dnf search` | não | não |

  Os pacotes com o motor WPE só servem hoje no Arch e no Debian sid:
  - o `.deb`, que pede `libwpewebkit-2.0-1 (>= 2.54)`, não instala no trixie nem no
    Ubuntu;
  - o `.rpm`, que pede `wpewebkit >= 2.54`, não instala no Fedora 44;
  - nas outras, o motor teria de ir junto, como no Slackware.

### 2.5 O CI (`.github/workflows/wpe.yml`)

O workflow do motor WPE roda a cada push e pull request na branch `jangada-WPEWebKit`, ou
à mão:
- **`rust`** (contêiner Arch, com o submódulo e o clang):
  - confere o `wpe-webkit-2.0 >= 2.54` e o `wpe-platform-2.0`;
  - compila e testa com `--no-default-features --features motor-wpe`, com `--locked` e
    `RUSTFLAGS="-D warnings"`;
  - testa o glove-ui sem GTK;
  - roda o clippy, só informando o número de avisos.
- **`distros`** (Arch, Debian sid e trixie, Ubuntu, Fedora 44): instala o pacote de
  desenvolvimento do WPE e diz se ele traz a WPE Platform. Só informa: uma distribuição sem
  ela não derruba o workflow.
- **`slackware`** (só à mão, com a opção marcada):
  - o pacote do Slackware com o motor WPE compilado junto (`ci/slackware.sh` com
    `JANGADA_MOTOR_TIPO=wpe`);
  - um cache do motor separado do do WebKitGTK;
  - o pacote vai como artefato, não para a release.

Desde a 2.2.5, os pacotes publicados (`release.yml`, `slackware.yml`) saem com o motor WPE:
- **.deb** (`ci/debian.sh`) e **.rpm** (`ci/fedora.sh`): o motor compilado no contêiner do
  Debian trixie e do Fedora (`ci/motor-slackware.sh` com `MOTOR_SRTP=sistema`: o SRTP é o
  plugin do gst-plugins-bad deles) vai junto em `/usr/lib/jangada/motor`. As dependências
  saem do `dpkg-shlibdeps` e dos Requires automáticos do rpm, sem as bibliotecas do motor;
- **Arch** (`ci/arch.sh`): depende do `wpewebkit` do Arch;
- **Slackware** (`slackware.yml`): o mesmo motor e a mesma chave de cache do job manual
  acima.

A compilação padrão (`cargo build`) continua com o WebKitGTK.

### 2.4 Medir

`ci/medir-wpe.sh URL [SEGUNDOS] [BINÁRIO]`. Mede a CPU de todos os processos e os quadros
entregues e mostrados, pela GPU e pela CPU, num perfil temporário e na janela privada. O
binário padrão é `target/wpe/release/jangada`. O cabeçalho do script explica como medir
num compositor sem tela sem tomar o `wayland-0`.

## 3. Opções da linha de comando

| Opção | Efeito |
|---|---|
| `URL...` | Abre os endereços em abas (na janela já aberta, se houver uma; pelo socket `$XDG_RUNTIME_DIR/jangada.sock`) |
| `--private` | Uma janela privada, em outro processo; não manda os endereços para a janela normal |
| `--debug [PORTA]` | O inspetor do motor em `http://127.0.0.1:PORTA` (padrão 9222), só neste computador. Vale só ao abrir a Jangada |
| `--install ORIGEM [--yes]` | Instala uma extensão (pasta, `.zip` ou link do GitHub); `--yes` não pergunta |
| `--extensions` | Lista as extensões instaladas |
| `--remove ID` | Remove uma extensão |
| `--version`, `--help` | |
| `--icons PASTA` | (Interno, do `preparar.sh`) gera os ícones nos tamanhos do tema |
| `--torrent-daemon` | (Interno) o ajudante dos torrents, que a Jangada liga sozinha |

## 4. Variáveis de ambiente

### 4.1 Do motor WPE (só no binário `motor-wpe`)

| Variável | Valores | Efeito e quando usar |
|---|---|---|
| `JANGADA_WPE_DEBUG` | `1` (ou qualquer valor), `2` | Com qualquer valor:<br>• o caminho escolhido (GPU ou CPU, e por quê), a placa e os formatos oferecidos;<br>• cada buffer DMA-BUF novo, o tamanho mostrado e os quadros/s da GPU;<br>• as recusas do compositor;<br>• a tela e o ritmo dos quadros;<br>• as abas que vão para trás ou para a frente;<br>• os passos do menu de contexto.<br>Com `2`, também uma linha por quadro entregue e mostrado, com o tempo, e os tiques/s do ritmo; é o que o `ci/medir-wpe.sh` lê. |
| `JANGADA_WPE_SHM` | qualquer valor | Força a CPU (`BufferSHM`) em vez do DMA-BUF. Use quando o caminho da GPU falhar, por exemplo com um buffer recusado na NVIDIA, que não mapeia o buffer para a CPU. |
| `JANGADA_WPE_RITMO` | `temporizador`, `compositor` | O ritmo dos quadros:<br>• `temporizador`: o de 60 Hz fixo do WebKit, como antes da 7.8;<br>• `compositor`: pula o vblank da placa e usa o ritmo do compositor;<br>• sem a variável: o vblank da placa quando o compositor diz o tamanho físico da tela; senão, o do compositor. |
| `JANGADA_WPE_RECUSAR_DMABUF` | `1`, `todos` | Só para testar o recuo:<br>• `1` faz de conta que o compositor recusou o primeiro formato que o motor usar;<br>• `todos` recusa todos. |
| `JANGADA_WPE_BATIDA` | qualquer valor | Não liga o `LacoGlib` (a GLib acordada pelo descritor dela) e fica só na batida do glove-ui. Só para depurar o laço de eventos. |

### 4.2 Da Jangada (os dois motores)

| Variável | Valores | Efeito |
|---|---|---|
| `JANGADA_NO_GPU` | qualquer valor | A placa de vídeo desligada, como na opção das Preferências. No WPE, a página vem pela CPU. |
| `JANGADA_CPU_PAINT` | qualquer valor | O motor pinta a página na CPU (põe `WEBKIT_SKIA_ENABLE_CPU_RENDERING=1` se ela não estiver posta). |
| `JANGADA_DEBUG` | qualquer valor | O log das cargas de página (`load-changed`) e dos downloads prontos. |
| `JANGADA_USER_AGENT` | um texto | Outra identificação do navegador, para testar como um site a trata. |
| `JANGADA_FEATURES` | `Nome=0,Outro=1` | Liga ou desliga os recursos internos do motor (feature flags do WebKit). O último pedido vale. |
| `JANGADA_LIST_FEATURES` | qualquer valor | Lista todos os recursos do motor com o estado (`Nome=0/1`). |
| `JANGADA_SYNC_SCROLL` | qualquer valor | A rolagem junto com o desenho (desliga `AsyncFrameScrolling` e `ThreadedScrolling`). |
| `JANGADA_FEATURES=UseDamagingInformationForCompositing=1` | — | No WPE, volta o redesenho parcial do motor (a Jangada o desliga: um buffer ficava com uma região antiga e piscava, RELATORIO 7.27). Só para comparar. |

### 4.3 Do WebKit, do sistema e da sessão

| Variável | Efeito |
|---|---|
| `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR` | O compositor da janela. O binário WPE só roda em Wayland. |
| `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME` | Onde ficam o perfil (`jangada/` em `~/.local/share`), os ajustes e o cache, com os filtros compilados dos escudos em `~/.cache/jangada/shields`. Apontar para uma pasta temporária dá um perfil limpo (é o que o `ci/medir-wpe.sh` faz). |
| `LD_LIBRARY_PATH` | A Jangada põe `/usr/lib/jangada/motor/lib` na frente **só quando ela mesma carregou o motor dessa pasta** (lido em `/proc/self/maps`). Ver as armadilhas. |
| `WEBKIT_INSPECTOR_HTTP_SERVER` | O inspetor remoto (`127.0.0.1:PORTA`). A Jangada o põe com `--debug` e, no WPE, com as Ferramentas do Desenvolvedor ligadas. Com ele posto, as ferramentas do desenvolvedor ficam ligadas. |
| `WEBKIT_SKIA_ENABLE_CPU_RENDERING` | Do WebKit: pintar na CPU (ver `JANGADA_CPU_PAINT`). |
| `WEBKIT_FORCE_VBLANK_TIMER` | Do WebKit (não da Jangada): com qualquer valor diferente de `0`, o temporizador no lugar de qualquer observador de vblank. |
| `GSK_RENDERER` | **Só no motor GTK**: a Jangada põe `ngl` (OpenGL) se não estiver posta; `vulkan` volta ao padrão do GTK. |
| `GLOVE_DEFAULT_MALLOC` | A Jangada a põe sempre (o ajuste de memória do glove-ui é para os programas de uma thread só do Glove). |

### 4.4 Do glove-ui (a janela)

| Variável | Efeito |
|---|---|
| `GLOVE_MENU_SOCKET` | O socket dos menus do Glove (barra de menus global, menus de contexto, área de transferência). O Glove passa aos programas que ele abre. Sem ela, o glove-ui procura `$XDG_RUNTIME_DIR/glove-menus-<WAYLAND_DISPLAY>`. Sem nenhum dos dois, menus e alertas são desenhados dentro da janela. |
| `GLOVE_LANG` | O idioma da interface (antes de `LC_ALL`, `LC_MESSAGES` e `LANG`). |
| `GLOVE_CONFIG_DIR` | A pasta da configuração do Glove (de onde vem o tema, por exemplo), no lugar de `$XDG_CONFIG_HOME/glove`. |
| `GLOVE_POPUP_IN_WINDOW` | A lista suspensa desenhada dentro da janela (o jeito antigo). |
| `GLOVE_ALERT_SHEET` | Os alertas como folha dentro da janela (o jeito antigo). |
| `GLOVE_FULL_REDRAW` | Cada quadro da janela pintado inteiro, sem o desenho parcial. |
| `GLOVE_CHECK_DAMAGE` | `1`: confere o desenho parcial contra o inteiro; uma pasta: guarda as duas imagens. |
| `GLOVE_PROF` | Uma linha `PROF` por quadro da janela (tempo de desenho e envio, área mudada). |
| `GLOVE_LOCALES` | Na **compilação** do glove-ui: outra pasta de traduções (`en.po`, `es.po`…). |

### 4.5 Da compilação e do empacotamento

| Variável | Onde | Efeito |
|---|---|---|
| `JANGADA_MOTOR_TIPO` | `preparar.sh`, `ci/motor-slackware.sh`, `ci/slackware.sh` | `gtk` (padrão) ou `wpe`. |
| `JANGADA_MOTOR` | `preparar.sh` | A pasta do motor compilado à parte, que vai junto no pacote. |
| `MOTOR_SO_CONFIGURAR` | `ci/motor-slackware.sh` | Para depois do CMake (confere as opções e as dependências em minutos). |
| `MOTOR_CODIGO` | `ci/motor-slackware.sh` | O código do motor já baixado (conferido pela soma do script). |
| `CARGO_TARGET_DIR` | `preparar.sh`, cargo | Onde o cargo põe os binários. |
| `PKG_CONFIG_PATH`, `PKG_CONFIG_SYSROOT_DIR`, `RUSTFLAGS` | `ci/slackware.sh` | Compilar contra um motor fora do sistema. |
| `SYSTEM_DEPS_*` | `system-deps` | Pular o `pkg-config` num `cargo check` (seção 2.1). |
| `VERSION`, `BUILD`, `TAG`, `NUMJOBS`, `TMP`, `OUTPUT` | `wpewebkit.SlackBuild` desta máquina | As variáveis comuns dos SlackBuilds. `NUMJOBS` é `-j4` por padrão. |

## 5. Checklist de um ambiente que funciona

1. `pkg-config --modversion wpe-webkit-2.0 wpe-platform-2.0` mostra 2.54 ou mais novo.
2. A sessão é Wayland: `WAYLAND_DISPLAY` e `XDG_RUNTIME_DIR` postos. O binário WPE não
   abre em X11.
3. O caminho da GPU pede ao compositor `wl_subcompositor`, `wp_viewporter`,
   `zwp_linux_dmabuf_v1` v4+ com feedback, a placa em `/sys/dev/char` e algum formato de
   8 bits. O Glove e o labwc (os dois usados nos testes) têm tudo. Com `JANGADA_WPE_DEBUG=1`
   a primeira linha diz o caminho e, sendo CPU, o motivo.
4. No Glove: a barra de menus aparece também com a Jangada aberta de outro terminal, desde
   que o `WAYLAND_DISPLAY` seja o do Glove (seção 4.4).
5. Para medir sem tela: um compositor headless, com a trava do `wayland-0` segura antes
   (`ci/medir-wpe.sh`).
6. A higiene de recursos (a parte 4 da Regra Manteiga, `PORTE-WPE.md` seção 0): abrir e
   fechar dezenas de abas (Ctrl+T, Ctrl+W) não muda os descritores de
   `/proc/$(pidof jangada)/fd` (nenhum `/dmabuf:` a mais por aba) nem a memória (`VmRSS`
   em `/proc/PID/status`). Um número que cresce a cada aba é uma página que ficou viva
   depois de fechada (RELATORIO 7.26).

## 6. Armadilhas conhecidas

- **O motor do pacote e o do sistema juntos.** Uma Jangada compilada aqui, numa máquina com
  o pacote da Jangada instalado, punha `/usr/lib/jangada/motor/lib` no `LD_LIBRARY_PATH`
  dos processos do motor sempre que a pasta existia. A janela usava o WebKit do sistema e
  os processos o do pacote: "Received invalid message" e a página cinza. Hoje a pasta só
  entra se o próprio processo carregou o motor dela (RELATORIO-PARIDADE-WPE.md, 7.5).
- **O release errado.** `cargo build --release` é o GTK; o WPE é
  `target/wpe/release/jangada`. Em depuração, os dois dividem `target/debug/jangada`.
- **Sem `GLOVE_MENU_SOCKET`**, de outro terminal: antes, a barra mostrava só "Jangada" e
  "Janela". Hoje o socket é achado pelo `WAYLAND_DISPLAY`. Com um `WAYLAND_DISPLAY` que
  não é o do Glove, os menus ficam dentro da janela.
- **O `bwrap` gravado no motor.** O WebKit grava o caminho do `bwrap` na compilação. Sem
  `-DBWRAP_EXECUTABLE`, ele grava o primeiro do `PATH` de quem compilou, que pode ser
  outro programa (aqui, `/usr/local/bin/bwrap`).
- **NVIDIA e a CPU.** O driver não mapeia para a CPU um buffer ladrilhado
  (`gbm_bo_map failed`), e o GBM dela recusa buffers lineares. O último degrau do recuo
  (pela CPU) deixa a página sem quadro. Para usar a CPU, abra com `JANGADA_WPE_SHM=1`.
- **O vblank da placa na NVIDIA com o X.** O `drmWaitVBlank` falha sem ser o dono da tela.
  O ritmo fica no do compositor (RELATORIO-PARIDADE-WPE.md, 7.8).
- **O compositor sem tela no `wayland-0`.** Os programas GTK e Qt de uma sessão X11 tentam
  primeiro o `wayland-0` e abririam lá, invisíveis. Segure a trava dele antes
  (`flock -n "$XDG_RUNTIME_DIR/wayland-0.lock" sleep 3600 &`).
- **A tela travada ou apagada.** O Glove só devolve o `frame` de 2 em 2 s, e as medidas de
  quadros saem erradas. O `ci/medir-wpe.sh` avisa quando o compositor não mostrou nenhum
  quadro.
- **O inspetor com a caixa de areia.** A página não se registra no inspetor remoto com a
  caixa de areia ligada, porque o D-Bus é bloqueado (RELATORIO-PARIDADE-WPE.md, 4.1).
- **O pacote do Slackware sem o `patchelf`.** Os processos do motor não acham as
  bibliotecas dele (página preta), a não ser pelo ajuste do `LD_LIBRARY_PATH`.
- **O SRTP some numa atualização do sistema.** O `gst-plugins-bad-free` oficial do Slackware
  não tem o plugin `srtp`, e um `slackpkg upgrade-all` troca o pacote compilado aqui (com o
  SRTP) pelo oficial. Sem o `srtpenc`, toda chamada WebRTC com mídia quebra nos dois
  motores (erros de `dtlssrtpenc` e `certificate != NULL` no processo da página). Confira
  com `gst-inspect-1.0 srtpenc`; para evitar, ponha `gst-plugins-bad-free` em
  `/etc/slackpkg/blacklist` e compile com um `BUILD` diferente do oficial
  (RELATORIO-PARIDADE-WPE.md, 7.28). O motor do pacote leva o SRTP dele
  (`ci/srtp-motor.sh`) e não depende disso.
- **A câmera no WPE 2.54.** O WebKit 2.54 só lista câmeras pelo portal de câmera e o
  PipeWire, e no WPE esse caminho está desligado no código: `getUserMedia({video: true})`
  dá `OverconstrainedError` mesmo com `/dev/video0` funcionando. Já saiu no WebKit atual.
  Nos dois motores, a câmera pede o PipeWire e o portal de câmera rodando
  (`IsCameraPresent` em `org.freedesktop.portal.Camera`) (RELATORIO-PARIDADE-WPE.md, 7.28).
