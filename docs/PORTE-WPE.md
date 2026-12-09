# O porte da Jangada para o WPE WebKit

Estado: **em andamento** (branch `jangada-WPEWebKit`). O motor oficial continua sendo o
WebKitGTK 6.0; o WPE entra atrás da feature `motor-wpe` (o mesmo binário `jangada`,
compilado com `--no-default-features --features motor-wpe`), até poder substituir o
WebKitGTK.

**Para compilar e rodar** (o WPE WebKit e as opções dele, as dependências, os comandos,
as variáveis de ambiente e as armadilhas): [`COMPILAR-WPE.md`](COMPILAR-WPE.md).

Por que o WPE: a Jangada roda só em Wayland, e o WebKitGTK traz junto o GTK 4 inteiro (a
janela do glove-ui vira uma janela do GTK, a página é um widget do GTK, a entrada passa
pelos controladores do GTK). O WPE WebKit 2.40+ tem a **WPE Platform API**: o próprio app
diz ao motor onde a página aparece (uma `WPEDisplay`/`WPEView` dele) e recebe os quadros
prontos (`WPEBuffer`). Com isso a página entra na janela Wayland do glove-ui sem GTK.

---

## 0. A Regra Manteiga

O critério de fluidez e integridade de todo o porte: nenhuma análise, correção ou
otimização está concluída sem mostrar, por medida, inspeção do ciclo de vida ou teste,
que cumpre as quatro partes.

1. **Fluidez contínua (zero trancos).** A rolagem (a roda do mouse em degraus, o touchpad
   em pixels), as animações, a troca de abas e o redimensionamento andam suaves e
   proporcionais, sem saltos, engasgos nem eventos acumulados no laço principal. Como se
   mede: os quadros do `requestAnimationFrame` e os de quanto a página andou em cada um
   (RELATORIO 7.21), e o ritmo da GPU (`JANGADA_WPE_DEBUG=1`: quadros/s e o maior
   intervalo).
2. **Integridade visual (zero rasgos).** Nenhum quadro incompleto vai para a tela, nenhum
   buffer em voo é reusado antes de o compositor soltá-lo, e nenhuma cópia pela CPU
   acontece ao mesmo tempo que o motor desenha. Como se garante: o buffer só volta ao
   motor no `wl_buffer.release` (e o `buffer_rendered` no `frame` do compositor); a cerca
   de render do motor é esperada pelo próprio WebKit antes do `render_buffer` (3.4,
   RELATORIO 7.21 e 7.27); e cada quadro do motor WPE redesenha o buffer inteiro (o
   redesenho parcial deixava uma região antiga num dos buffers: RELATORIO 7.27).
3. **Falha determinística (zero laço em falso).** Um caminho de aceleração ou um recurso
   que falha sem volta é encerrado com um diagnóstico claro e a CPU parada, nunca tentado
   de novo a cada quadro. Exemplo: a terceira recusa de DMA-BUF sem mapeamento para a CPU
   (`gpu::Modo::SemCaminho`, RELATORIO 7.22).
4. **Higiene de recursos (zero vazamento).** Ponteiros da FFI, referências GObject/GLib,
   buffers gráficos e descritores são soltos por inteiro e sempre no mesmo ponto, ao
   encerrar ou ao mudar de estado. Como se confere: abrir e fechar dezenas de abas e olhar
   os descritores (`/proc/PID/fd`, por tipo), a memória e se a página (`WebView`) e a
   janela do motor (`GloveView`) são finalizadas (RELATORIO 7.26). As garantias de cada
   recurso estão em 3.6.

## 1. Auditoria da Jangada

### 1.1 Dependências do motor (`Cargo.toml`, `Cargo.lock`)

| Crate | Versão | Para quê |
|---|---|---|
| `webkit6` | 0.6 (feature `v2_42`) | WebKitGTK 6.0: `WebView`, `NetworkSession`, `Settings`, `UserContentManager`… |
| `glove-ui` (feature `gtk`) | 0.2.105 (submódulo `ui/`) | a janela GTK 4 com o desenho do Glove e o `NativeHost` |
| `gtk4` 0.11 / `glib` 0.22.11 / `gio` 0.22.11 | (do glove-ui e do webkit6) | ciclo de eventos, `gdk::Texture`, controladores, impressão |
| `soup` (via `webkit6::soup`) | 3.x | `Cookie` e `SameSitePolicy` na importação de cookies |

O ambiente tem o WebKitGTK **2.54.3** (`pkg-config --modversion webkitgtk-6.0`), GStreamer
1.28.8, wayland-client 1.26.0, libsoup 3.8.1 e epoxy 1.5.10. **Não tem o WPE**: não há
`wpe-webkit-2.0`, `wpe-platform-2.0` nem `libwpe` no pkg-config, nem GIR do WebKit
(só as do GStreamer e do Soup em `/usr/share/gir-1.0`).

### 1.2 O motor (`src/motor.rs`, 1693 linhas)

Estado global (`thread_local!`): `MOTOR: Option<Motor { sessao: NetworkSession, ajustes:
Settings, filtros: Vec<UserContentFilter>, escuro: Option<UserStyleSheet> }>`, `NOVAS_ABAS`,
`AVISOS`, `DOWNLOADS`, `COPIAR_IMAGEM`, `INICIO` (scripts `document_start` por
`WeakRef<WebView>`), `IMPRIMIR`, `PERMISSOES`, `ABAS`, `ORDEM`, `PERMITIDAS`,
`CLIQUE_NA_PAGINA`, `GOOGLE`, `ABRIR_TORRENTS`.

A aba é `Pagina { view: WebView, … }` (`pub type Shared = Rc<RefCell<Pagina>>`). Os sinais
escrevem na `Pagina` e chamam `glove_ui::redraw_soon()`; a janela lê no quadro seguinte.

**Inicialização (`iniciar`)**
- `NetworkSession::new(dados, cache)` / `new_ephemeral()` (janela privada);
  `cookie_manager().set_persistent_storage(…, CookiePersistentStorage::Sqlite)`;
  `website_data_manager().set_favicons_enabled(true)`;
  `connect_download_started` → `novo_download`.
- `WebContext::default()`: `security_manager().register_uri_scheme_as_secure/
  as_cors_enabled(ESQUEMA)`, `register_uri_scheme("jangada-extension", servir_extensao)`,
  `set_cache_model(WebBrowser)`, `set_spell_checking_enabled/languages(["pt_BR","en_US"])`.
- `Settings`: `set_hardware_acceleration_policy(Always|Never)` (`JANGADA_NO_GPU`),
  `enable_developer_extras`, `enable_smooth_scrolling`,
  `enable_back_forward_navigation_gestures`, `javascript_can_open_windows_automatically
  (false)`, `enable_media_stream`, `enable_webrtc`, `enable_mediasource`,
  `enable_encrypted_media`, `media_playback_requires_user_gesture(false)`,
  `enable_site_specific_quirks`, `set_user_agent(AGENTE)`; feature flags por
  `Settings::all_features()` / `set_feature_enabled` (`AggressiveTileRetention`,
  `JANGADA_FEATURES`, `JANGADA_SYNC_SCROLL`, `JANGADA_LIST_FEATURES`).
- `aplicar_cookies`: `CookieAcceptPolicy::{NoThirdParty, Always}`, `set_itp_enabled(false)`.

**Conteúdo e scripts (`conteudo`, `extensoes_no_inicio`, `scripts_das_extensoes`,
`preparar_pagina_de_extensao`, `janelinha`)**
- `UserContentManager::register_script_message_handler(MUNDO="jangada", Some(MUNDO))`
  e `connect_script_message_received` (mundo da Jangada, um mundo por extensão,
  `CANAL_PAGINAS` das páginas de extensão); `unregister_script_message_handler`.
- `UserScript::new` / `UserScript::for_world` (`TopFrame`/`AllFrames`, `Start`/`End`):
  `NAO_RASTREAR`, `PRONTO`/`MOUSE_PRESO`, `COR_DE_FUNDO`, a API das extensões,
  `ponte::MEDIR_POPUP`; `remove_script`.
- `UserStyleSheet` (modo escuro, `UserStyleLevel::User`).
- `UserContentFilter` (escudos, `add_filter`/`remove_all_filters` por site).
- `evaluate_javascript(js, Some(mundo), Some(url), None, cb)` (senhas, extensões,
  seleção do menu de contexto).
- `set_cors_allowlist` (hosts das extensões).

**Sinais da `WebView` (`ligar`)**: `title`, `uri`, `is-loading`,
`estimated-load-progress`, `favicon` (`gdk::Texture::download`, BGRA→RGBA),
`mouse-target-changed` (link sob o mouse, com espera de 120 ms), `context-menu`
(`HitTestResult`; o menu é o da Jangada), `script-dialog` (`ScriptDialogType`,
`confirm_set_confirmed`, `prompt_get_default_text`), `permission-request`
(`UserMediaPermissionRequest` + `user_media_permission_is_for_{audio,video,display}_device`,
`GeolocationPermissionRequest`, `NotificationPermissionRequest`,
`PointerLockPermissionRequest`), `close`, `create` (`NavigationAction`, `related_view`,
bloqueio de pop-ups), `decide-policy` (`PolicyDecisionType::{NavigationAction,
NewWindowAction, Response}`, `ResponsePolicyDecision::is_mime_type_supported` → `download`,
`magnet:` → torrent, guarda do `jangada-extension://`, botão do meio/Ctrl → aba por trás,
`gdk::ModifierType` sobre `acao.modifiers()`), `load-changed` (`LoadEvent::Started`),
`load-failed` (`NetworkError::Cancelled`, `PolicyError::FrameLoadInterruptedByPolicyChange`),
`enter/leave-fullscreen`, `show-notification`, `web-process-terminated`,
`FindController::{counted-matches, found-text, failed-to-find-text}`.

**GTK direto na página**: `gtk::EventControllerMotion` (posição do mouse, fase Capture),
`gtk::EventControllerLegacy` (clique fecha a janelinha), `gtk::EventControllerKey` (Esc na
janelinha), `set_hexpand/vexpand`, `view.set_background_color(gdk::RGBA)`,
`gtk::DropTarget` em `arquivos::ligar_soltar` (arquivos soltos viram eventos JS).

**Downloads (`novo_download`, `copiar_download`, `baixar_url`, `tentar_de_novo`…)**:
`Download::{decide-destination, received-data, finished, failed}`,
`set_destination`, `cancel`, `NetworkSession::download_uri`; lista em JSON.

**Outros**: `PrintOperation` + `gtk::PrintSettings`/`PageSetup` (PDF e imprimir),
`CookieManager::add_cookie` com `soup::Cookie` (importar), `WebsiteDataManager::clear
(WebsiteDataTypes::ALL)`, `terminate_web_process` + `run_dispose` (fechar aba),
`inspector().show()` (ferramentas do desenvolvedor), `main_resource().data()` (código-fonte),
`set_zoom_level`, `webkit6::functions::{major,minor,micro}_version` (janela Sobre).

### 1.3 O núcleo e os outros módulos

Contagem das referências diretas (`grep`):

| Módulo | `webkit6` | `gtk/gdk/glib/gio` | `motor::` | `WebView` |
|---|---:|---:|---:|---:|
| `main.rs` (4219 l.) | 5 | 11 | 57 | 4 |
| `motor.rs` | 23 | 40 | — | 29 |
| `ponte.rs` (API das extensões) | 2 | 7 | 15 | 11 |
| `arquivos.rs` (soltar arquivos) | 2 | 21 | 0 | 6 |
| `escudos.rs` (adblock → filtros) | 7 | 11 | 2 | 0 |
| `senhas.rs`, `ajustes.rs` | 0 | ≤2 | 1 | 0 |
| `extensoes.rs`, `chaveiro.rs`, `importar.rs`, `torrent.rs`, `inicio.rs` | 0 | ≤1 | 0 | 0 |

- `main.rs` guarda `host: Option<glove_ui::NativeHost>` e põe cada `WebView` nele
  (`NativeHost::place/remove`, `ui.native_host()`), usa `p.view.set_zoom_level`,
  `terminate_web_process`, `has_focus`, `webkit6::ScriptDialog` no estado do diálogo e
  `webkit6::gio::File::for_path`. Todo o resto passa por funções do `motor`.
- `ponte.rs` (`Origem::{Conteudo, Pagina}{ view: WebView, … }`, `POPUP`) devolve respostas
  às extensões com `evaluate_javascript` no mundo delas.
- `escudos.rs` compila as listas (crate `adblock` → formato do Safari) com
  `UserContentFilterStore::{new, load, save}`: igual no WPE.
- `extensoes.rs`, `chaveiro.rs` (zbus/Secret Service), `importar.rs`, `torrent.rs`
  (librqbit num processo à parte), `inicio.rs`: **independentes do motor**.

### 1.4 O glove-ui (submódulo `ui/`, v0.2.105)

Desde o 0.2.90 o glove-ui põe os blocos das camadas de rolagem em subsuperfícies dele
(`GLOVE_NO_GPU_LAYERS=1` desliga) e, desde o 0.2.93, pinta a janela pela placa com
OpenGL ES (`GLOVE_NO_GPU_WINDOW=1` volta à CPU). O buraco que a Jangada abre para a
página (`clear_rect`) continua transparente nos dois modos (RELATORIO-PARIDADE-WPE.md,
7.13).

A janela da Jangada desenha a própria moldura. No WPE, a alça de redimensionar do glove-ui
aparece no canto de baixo à direita, por cima da página, e o clique nela não vai para a
página (`entrada::no_puxador`); no GTK ela fica escondida. No backend Wayland, a janela
também se redimensiona por uma faixa de 5 pontos dentro das bordas, que o glove-ui dá às janelas com decoração do
cliente (`resize_edge`, no `main` do Fabio desde o PR #4).
No GTK, é a margem invisível do GTK. O Glove 0.15.41 ou mais novo também dá uma borda dele
logo fora da janela (RELATORIO-PARIDADE-WPE.md, 7.14).

Dois backends, escolhidos pela feature `gtk` do crate `glove-ui`:

- **`platform.rs` (Wayland puro, padrão)**: smithay-client-toolkit 0.21 + calloop.
  `xdg_toplevel`/`xdg_popup`, `wl_shm` (`SlotPool`), escala fracionada
  (`wp_fractional_scale_v1` + `wp_viewporter`), teclado (`KeyboardHandler`, keysym →
  `KeyPress { key, combo }` + texto), ponteiro (`PointerHandler`, `Axis.absolute` →
  `Input.scroll/scroll_x`), cursores por nome (`Ui::set_cursor`), área de transferência e
  arrastar arquivos (`wl_data_device`). **Não tem**: `wl_subsurface`, `zwp_linux_dmabuf_v1`,
  `wl_touch`, `zwp_text_input_v3`, nem eventos crus de tecla solta. Ganchos para o app:
  `App::{tick, on_tick, tick_redraw, watch_fd, fd_ready_on}`, `Ui::watch_fd`,
  `glove_ui::run`. (Para o caminho da GPU, 3.4, o glove-ui ganhou `Ui::wayland()` →
  `WaylandWindow { connection, surface }`, `App::events_dispatched` e o reexport
  `glove_ui::wayland_client`: a subsuperfície e o DMA-BUF ficam na Jangada.)
- **`gtk_platform.rs` (feature `gtk`, o da Jangada hoje)**: cada janela é uma
  `gtk::Window`; o desenho do kit vira texturas em faixas (`Pintura`), e embaixo fica o
  `NativeHost` onde vão os widgets do sistema; `Canvas::clear_rect` abre o buraco por onde
  a página aparece e recebe a entrada direto do GTK. `redraw_soon()` acorda a janela de
  fora do kit.

O que o app vê da entrada (`ui::Input`, `Ui::{pointer, mouse_pressed, mouse_released,
mouse_down, click_count, scroll_in, scroll_x_in, right_clicked, middle_button, keys, typed,
native_focus}`) é **de alto nível**: posição, botões do quadro, rolagem acumulada, teclas
especiais já formatadas e o texto digitado. Para o WPE isso basta num primeiro passo
(veja 3.2), mas teclas soltas, códigos de hardware, toque e IME pedem um gancho novo no
glove-ui.

Desenho: `Ui.c: &mut Canvas` (`glove_paint::draw::Canvas` sobre `tiny_skia::Pixmap`,
pré-multiplicado), `Canvas::blit_pixmap(&Pixmap, x, y)` copia pixels prontos.

### 1.5 Build, CI e pacotes

- `preparar.sh`: exige `pkg-config --exists webkitgtk-6.0`, `cargo build --release`, grava
  o `SOURCE` com a versão do WebKitGTK.
- `ci/arch.sh`, `ci/fedora.sh`, `.github/workflows/release.yml`: pacotes de
  desenvolvimento do WebKitGTK 6.0 + GTK 4.
- `ci/motor-slackware.sh`: compila o **WebKitGTK 2.54.3** (`-DPORT=GTK -DUSE_GTK4=ON`,
  conferido por SHA-256) em `/usr/lib/jangada/motor`, com metade dos núcleos;
  `ci/slackware.sh` aponta o pkg-config para lá. `.github/workflows/slackware.yml` guarda o
  motor em cache por versão.
- `debian/control`, `empacotar-arch.sh`, `empacotar-rpm.sh`, `empacotar-slackware.sh`:
  dependem de `libwebkitgtk-6.0-4`/`webkitgtk-6.0`/`webkitgtk6.0` e `gtk4`.

Para o WPE (a receita inteira, com as opções do CI e as do pacote desta máquina, em
[`COMPILAR-WPE.md`](COMPILAR-WPE.md), 1.2): o mesmo `motor-slackware.sh` serve com `-DPORT=WPE -DENABLE_WPE_PLATFORM=ON
-DENABLE_WPE_PLATFORM_WAYLAND=OFF -DENABLE_WPE_PLATFORM_DRM=OFF -DENABLE_WPE_PLATFORM_HEADLESS=OFF`
(a plataforma é a da Jangada) e sem `-DUSE_GTK4`; os pacotes passam a depender de
`wpewebkit` (Arch), `wpewebkit` / `wpewebkit-devel` (Fedora 41+), `libwpewebkit-2.0-1`
(Debian/Ubuntu recentes).

**Feito (fase 6)**: `JANGADA_MOTOR_TIPO=wpe` escolhe o WPE em todo o caminho do pacote, e o
padrão continua o WebKitGTK:
- `preparar.sh` confere o `wpe-webkit-2.0 >= 2.54` e o `wpe-platform-2.0`, compila com
  `--no-default-features --features motor-wpe` e anota o motor na árvore (`motor`);
- `empacotar.sh` (`libwpewebkit-2.0-1 (>= 2.54)`), `empacotar-rpm.sh` (`wpewebkit >=
  2.54`), `empacotar-arch.sh` (`wpewebkit`) e `empacotar-slackware.sh` declaram o motor
  anotado (no `.deb`, `debian/control` tem `@MOTOR@`);
- `ci/motor-slackware.sh` compila o `wpewebkit-2.54.3` (soma do `.sums` de wpewebkit.org)
  com `-DPORT=WPE -DENABLE_WPE_PLATFORM=ON`, sem as plataformas prontas do WPE (Wayland,
  DRM, headless) nem a API antiga (`-DENABLE_WPE_LEGACY_API=OFF`) e com o WebRTC
  (`-DENABLE_WEB_RTC=ON -DUSE_LIBRICE=OFF`, RELATORIO 7.25: o ICE pela libnice do Slackware,
  sem a caixa de areia; a libsrtp2 e o plugin `srtp` vão junto no motor, pelo
  `ci/srtp-motor.sh`; `ENABLE_WEB_RTC=OFF` desliga, com a marca `wpe-VERSÃO-sem-webrtc`); a
  marca do cache é `wpe-VERSÃO`; `ci/slackware.sh` confere os processos `WPE*Process` e os
  plugins do WebRTC. Com o motor do pacote, a Jangada põe a pasta dos plugins dele
  (`/usr/lib/jangada/motor/lib/gstreamer-1.0`) no `GST_PLUGIN_PATH`. O `enable_webrtc` dos
  `Settings` fica ligado: num motor sem WebRTC ele não faz nada, e o `RTCPeerConnection`
  simplesmente não existe na página.
- **Não conferido aqui**: a compilação do motor no CI (umas duas horas) e se os pacotes
  `wpewebkit` das distribuições vêm com a WPE Platform ligada (sem ela a Jangada não
  compila: `wpe-platform-2.0` falta). O binário principal **continua** o do WebKitGTK até
  a paridade fechar (docs/RELATORIO-PARIDADE-WPE.md).

---

## 2. O WPE WebKit e o ecossistema Rust

### 2.1 Versão e API

- O WPE segue as mesmas versões do WebKitGTK; o alvo é o **2.54.3** (o mesmo motor que a
  Jangada já compila no Slackware). pkg-config: `wpe-webkit-2.0` (WebKit),
  `wpe-platform-2.0` (WPE Platform); o JavaScriptCore vem dentro do `wpe-webkit-2.0`
  (o `wpe-jsc-sys` pede esse mesmo nome).
- **WPE Platform API** (`wpe/wpe-platform.h`): `WPEDisplay` (conexão com o sistema:
  formatos de buffer, DRM, teclado, telas, área de transferência), `WPEView` (a superfície
  de uma página: tamanho, escala, foco, mapeada/visível, `render_buffer`, eventos),
  `WPEToplevel` (a janela; opcional), `WPEBuffer{DMABuf,SHM}`, `WPEEvent` (ponteiro,
  rolagem, teclado, toque), `WPEKeymap`, `WPEInputMethodContext`, `WPEClipboard`,
  `WPEScreen`, `WPEGestureController`. Plataformas prontas: Wayland, DRM, Headless — mas
  a de Wayland cria **a própria** janela xdg; para entrar na janela do glove-ui a Jangada
  implementa a dela (subclasses de `WPEDisplay` e `WPEView`).
- **WebKit** (`wpe/webkit.h`, mesma API do WebKitGTK, prefixo `webkit_`): `WebKitWebView`
  (`display`, `wpe_view`), `WebKitSettings`, `WebKitUserContentManager`,
  `WebKitNetworkSession`, `WebKitDownload`, `WebKitURISchemeRequest`,
  `WebKitUserContentFilterStore`, `WebKitFindController`, JavaScriptCore (`JSCValue`).

### 2.2 Crates

No crates.io (baixadas em `~/.cargo/registry`, lidas para este relatório), todas
**2.54.3**, glib/gio **0.22** (as mesmas da Jangada hoje):

| Crate | O que é | Sistema |
|---|---|---|
| `wpe-webkit` / `wpe-webkit-sys` | WebKit (WebView, Settings, …) | `wpe-webkit-2.0 >= 2.54` |
| `wpe-platform` / `wpe-platform-sys` | WPE Platform, com **subclasses** de `Display`, `View`, `Toplevel`, `InputMethodContext` | `wpe-platform-2.0 >= 2` |
| `wpe-jsc` (reexportado como `wpe_webkit` → `wpe_java_script_core`) | JavaScriptCore (`Value` das mensagens) | `wpe-webkit-2.0` |
| `soup3` 0.9 (o `soup` da `wpe-webkit`) | libsoup 3 (cookies) | `libsoup-3.0` |

Os `-sys` usam `system-deps` 9: sem a biblioteca, o build script para. Para **conferir os
tipos sem o WPE instalado** (o que este ambiente faz), o `system-deps` aceita pular o
pkg-config (o `cargo check` não liga nada):

```sh
SYSTEM_DEPS_WPE_WEBKIT_2_0_NO_PKG_CONFIG=1 SYSTEM_DEPS_WPE_WEBKIT_2_0_LIB=WPEWebKit-2.0 \
SYSTEM_DEPS_WPE_PLATFORM_2_0_NO_PKG_CONFIG=1 SYSTEM_DEPS_WPE_PLATFORM_2_0_LIB=WPEPlatform-2.0 \
  cargo check -j $(( $(nproc) / 2 )) --no-default-features --features motor-wpe
```

Com o WPE instalado, nada disso: `cargo build --no-default-features --features motor-wpe`.
(O binário de teste `jangada-wpe` das primeiras fases saiu: é o próprio `jangada`. Os
comandos de hoje estão em [`COMPILAR-WPE.md`](COMPILAR-WPE.md), 2.2.)

Cuidados encontrados lendo as crates:
- `DisplayImpl::create_view(&self) -> &View`: o C espera a posse (transfer full) e a crate
  passa uma referência emprestada. A Jangada entrega uma referência que nunca solta
  (vazada de propósito, 8 bytes por aba), que é a que o motor recebe.
- `DisplayImpl::device_node()` é obrigatório e a crate **sempre** liga `get_drm_device`
  (um `wpe_drm_device_new` novo, vazado, a cada chamada, com um nó fixo). Com placa e sem
  formatos DMA-BUF, o processo da página escolhe a GPU e falha ("Failed to create GBM
  buffer … no valid format found"), sem quadro nenhum. A `GloveDisplay` troca as duas
  entradas da classe no próprio `class_init` (depois do da crate) por funções suas que
  respondem juntas: a placa e os formatos do compositor (caminho da GPU, 3.4) ou nenhum
  dos dois (o motor desenha em `BufferSHM`).
- `DisplayImpl` desliga `get_egl_display`, `get_keymap`, `get_screen`: sem tela
  declarada o motor usa 60 Hz; sem keymap, só o `keyval` dos eventos vale. A Jangada põe
  a tela pelo `class_init` (`get_n_screens`/`get_screen` na display, `get_screen` na
  janela) e o observador do vblank dela (`src/wpe/ritmo.rs`; RELATORIO-PARIDADE-WPE.md,
  7.8): a crate também não traz a subclasse de `Screen` nem de `ScreenSyncObserver`.
- Sem `WPEToplevel` a página carrega mas **nunca desenha** (o WebKit só pinta o que está
  `IsInWindow`). O `WPEToplevel` não é abstrato: `Toplevel::builder().display(..)`
  basta, e é por ele que vai a escala (`scale_changed`) e o estado ativo (`state_changed`).
- `WebView::connect_create` exige devolver uma `WebView` (não `Option`): para recusar
  uma janela é preciso a ffi direto (ou ignorar no `decide-policy`, NewWindowAction).
- `Buffer::import_to_pixels()` funciona para SHM e DMA-BUF (o motor faz o mapeamento):
  caminho simples e lento, bom para o primeiro passo.

GStreamer (áudio/vídeo/WebRTC): o WPE usa o mesmo GStreamer 1.x do WebKitGTK; com a
plataforma própria o vídeo vai no mesmo quadro (sem `waylandsink`). Dependências gráficas:
libepoxy, libgbm/libdrm (DMA-BUF), libxkbcommon, Skia (embutido no WebKit 2.46+).

### 2.3 Equivalência WebKitGTK → WPE WebKit

✅ direto (mesma API, outro crate) · 🔧 adaptação · ⚠️ lacuna/risco

| Funcionalidade da Jangada | WebKitGTK (`webkit6`) | WPE (`wpe-webkit`/`wpe-platform`) | |
|---|---|---|---|
| Sessão, cookies SQLite, sessão privada | `NetworkSession::new/new_ephemeral`, `CookieManager` | iguais | ✅ |
| Cookies importados | `add_cookie(soup::Cookie)` | igual (`soup` 0.9) | ✅ |
| Prevenção de rastreamento | `set_itp_enabled(false)` | igual | ✅ |
| Esquema `jangada-extension://` | `WebContext::register_uri_scheme`, `SecurityManager` | iguais | ✅ |
| Cache, corretor ortográfico | `set_cache_model`, `set_spell_checking_*` | iguais | ✅ |
| Ajustes (mídia, WebRTC, MSE, EME, quirks, UA, devtools, rolagem suave) | `Settings::set_*` | iguais | ✅ |
| Feature flags | `Settings::all_features/set_feature_enabled` | iguais | ✅ |
| Aceleração por GPU | `set_hardware_acceleration_policy` | não existe: depende da `WPEDisplay` (DRM/EGL ou SHM) | 🔧 |
| Gestos de voltar/avançar | `set_enable_back_forward_navigation_gestures` | não existe: `WPEGestureController` ou a própria Jangada | 🔧 |
| Scripts, mundos isolados, mensagens | `UserContentManager`, `UserScript::for_world`, `script-message-received` (`javascriptcore::Value`) | iguais (`wpe_java_script_core::Value`) | ✅ |
| Estilos (modo escuro) | `UserStyleSheet` | igual | ✅ |
| Escudos | `UserContentFilterStore`, `add_filter` | iguais | ✅ |
| `evaluate_javascript` em mundo | igual | igual | ✅ |
| CORS das extensões | `set_cors_allowlist` | igual | ✅ |
| Título, endereço, carregando, progresso | `notify::*` | iguais | ✅ |
| Favicon | `favicon` → `gdk::Texture` | não há `favicon`: `page-icons` (`ImageList` de `wpe_webkit::Image` com bytes) ou `FaviconDatabase` | 🔧 |
| Link sob o mouse, menu de contexto | `mouse-target-changed`, `context-menu` + `HitTestResult` | iguais | ✅ |
| Posição do mouse para o menu | `gtk::EventControllerMotion` | a Jangada já sabe (ela manda os eventos) | 🔧 (mais simples) |
| Diálogos JS | `script-dialog` | igual | ✅ |
| Permissões | `permission-request` + tipos | iguais | ✅ |
| Janelas novas / pop-ups | `create` → `Option<Widget>` | `create` → `WebView` (crate não deixa recusar) | ⚠️ |
| Políticas (download por MIME, magnet, Ctrl/meio) | `decide-policy` | igual; modificadores são `wpe_platform::Modifiers` e não `gdk::ModifierType` | 🔧 |
| Erros de carga, processo caído | `load-failed`, `web-process-terminated` | iguais | ✅ |
| Tela cheia | `enter/leave-fullscreen` | iguais + `WPEToplevel` (a Jangada esconde as barras) | 🔧 |
| Notificações | `show-notification` | igual | ✅ |
| Buscar na página | `FindController` | igual | ✅ |
| Downloads | `Download` + sinais | iguais | ✅ |
| Copiar imagem | `gdk::Texture::from_filename` + clipboard GTK | decodificar com o glove-ui (`zune-jpeg`, `image-webp`, PNG) + `wl_data_device` | 🔧 |
| Imprimir / salvar PDF | `PrintOperation` + `gtk::PrintSettings` | **não existe no WPE 2.54**: o motor remendado da Jangada (`motor/wpewebkit`) acrescenta `webkit_web_view_print_to_pdf` e o sinal `print` (`wpe/imprimir.rs`) | ✅ no motor remendado (PDF vetorial) / ⚠️ no WPE do sistema (erro explícito) |
| Ferramentas do desenvolvedor | `inspector().show()` | `toggle_inspector()` + inspetor remoto (`WEBKIT_INSPECTOR_HTTP_SERVER`) | 🔧 |
| Código-fonte | `main_resource().data()` | igual | ✅ |
| Zoom | `set_zoom_level` | igual | ✅ |
| Cor de fundo enquanto pinta | `set_background_color(gdk::RGBA)` | `set_background_color(wpe_webkit::Color)` | 🔧 |
| Fechar aba | `terminate_web_process` + `run_dispose` | `terminate_web_process` + soltar a `WebView` | ✅ |
| **Página na janela** | widget no `NativeHost` (GTK compõe) | `WPEView` da Jangada: `render_buffer` entrega o quadro; a Jangada o põe na janela: DMA-BUF numa `wl_subsurface` (3.4) ou, sem GPU, cópia no `Canvas` | ✅ GPU / 🔧 CPU |
| **Entrada na página** | o GTK entrega direto | a Jangada cria `WPEEvent`s (ponteiro, rolagem, teclado, toque) a partir do glove-ui | 🔧 / ⚠️ (o `Ui` não tem tecla solta, keycode nem toque) |
| Cursor da página | o GTK troca | `ViewImpl::set_cursor_from_name` → `Ui::set_cursor` | 🔧 |
| Arrastar arquivos para a página | `gtk::DropTarget` + JS | `wl_data_device` do glove-ui + o mesmo JS de `arquivos.rs` | 🔧 |
| IME (acentos compostos, CJK) | GTK IM | `WPEInputMethodContext` + `zwp_text_input_v3` (faltam no glove-ui) | ⚠️ |
| Área de transferência da página | GTK | `WPEClipboard` da `WPEDisplay` ↔ `wl_data_device` | ⚠️ (não ligado ainda) |
| Ciclo de eventos | o do GTK (GLib) | o WPE precisa do `GMainContext`; o glove-ui Wayland usa calloop | 🔧 (veja 3.3) |
| Versão do motor (Sobre) | `webkit6::functions::*_version` | `wpe_webkit::functions::*_version` | ✅ |

---

## 3. A arquitetura do porte

### 3.1 A fronteira do motor

Um binário, `jangada`, e um motor por vez, escolhido pela feature: `motor-gtk` (o padrão:
`webkit6` + `glove-ui/gtk`) ou `motor-wpe` (`wpe-webkit` + `wpe-platform` + `glib`/`gio` +
`soup3` + `wayland-protocols`, glove-ui **sem** GTK):
`cargo build --no-default-features --features motor-wpe`. Os dois juntos (ou nenhum)
param num `compile_error!` do `main.rs`.

- `src/motor.rs`: **o mesmo nos dois motores.** As crates `webkit6` e `wpe-webkit` vêm da
  mesma GIR e têm a mesma API: o módulo usa `wk` (a crate do motor escolhido), `glib`,
  `gio` e `motor::prelude` (o `webkit6` tem um `prelude`; o `wpe-webkit` põe as traits na
  raiz), e o resto do programa só fala com `crate::motor`. O que é do GTK fica em `cfg`
  (o `NativeHost`, os controladores de evento da página, `gdk::Texture`, `gdk::RGBA`,
  `PrintOperation`, o inspetor, `HardwareAccelerationPolicy`); o que é do WPE chama o
  `motor_wpe.rs`. Diferenças das crates resolvidas aqui:
  - `create`: pelo GObject (`connect_local`), para poder devolver `None` (recusar) nos
    dois (a crate do WPE só deixa devolver uma `WebView`);
  - os métodos da `NavigationAction` pedem `&mut` no WPE;
  - o construtor da `WebView` não é exportado pelo `webkit6` (`construir!`, uma macro);
  - `functions::*_version` e `user_media_permission_is_for_*`: pela ffi no WPE;
  - `WebsiteDataManager::clear` da crate `wpe-webkit` **está vazio** (não chama o motor):
    pela ffi (`motor_wpe::apagar_dados`).
- `src/motor_wpe.rs`: a plataforma da Jangada para o WPE (3.2).
- O contrato comum para o `main.rs`: `motor::Lugar` (onde as páginas ficam na janela:
  `da_janela`, `pôr`, `medir`, `tirar`, `desenhar`, `entrada`), `motor::{focar, tem_foco,
  editar, imagem_rgba, versao, redesenhar, NOME}`. No GTK, `Lugar` é o `NativeHost`.
- `src/motor_comum.rs`: `Dialogo`, `Contexto`, `AGENTE`, `Estado`, `PaginaWeb`.
- Os outros módulos (`ponte`, `escudos`, `arquivos`, `ajustes`, `torrent`) usam
  `crate::motor::{wk, glib, gio, WebView, redesenhar}`: nenhum `webkit6` fora do
  `motor.rs`. O `arquivos.rs` tem a parte do GTK (`DropTarget`, a área de transferência
  do GDK) e a do WPE (texto e arquivos colados, arquivos soltos, entregues à página).

### 3.2 A plataforma do WPE (`src/motor_wpe.rs`, `src/wpe/`)

- `motor_wpe.rs`:
  - a `GloveDisplay` (uma por processo) e o `WPEToplevel` da janela; ao subir o motor,
    `gpu::negociar` (3.4) decide GPU ou CPU;
  - `Lugar`: cada aba ganha uma subsuperfície **embaixo** da janela, que aparece pelo
    buraco transparente que a Jangada deixa no lugar da página (o mesmo `clear_rect` do
    GTK). Assim tudo o que a Jangada desenha por cima da página (sugestões da barra, o
    balão do link, a janelinha das extensões, a faixa de pergunta) continua por cima. A
    aba escolhida fica mapeada, no lugar e em cima das irmãs (`Gpu::para_frente`); as
    outras são desmapeadas (o motor para de desenhá-las), mas guardam o último quadro na
    subsuperfície, embaixo da escolhida (`Gpu::para_tras`): o motor não manda quadro novo
    de uma página que não mudou, e a aba que volta aparece com ele na hora
    (RELATORIO-PARIDADE-WPE.md, 7.9). Com a janela de outro tamanho, a aba de trás sai da
    tela (`esconder`), porque a subsuperfície não é recortada pela janela. O primeiro
    quadro de uma página (que o motor compõe vazio) fica retido até o segundo, ou até
    150 ms: um temporizador da GLib (`Gpu::armar_vencimento`) acorda a Jangada para pô-lo
    na tela quando a página manda um só. A janelinha
    de extensão é uma página a mais no mesmo esquema (`medir` enquanto ela se mede, fora
    da tela). Sem GPU, o último quadro da CPU de cada aba é desenhado no lugar do buraco.
  - a entrada: o mouse e as teclas da janela vão para a página escolhida (ou para a
    janelinha, com o mouse em cima ou o teclado nela), menos os atalhos da Jangada
    (`main.rs::teclas` usa o `native_key` do GTK); o mouse anota onde está (o menu de
    contexto abre ali) e o clique fecha a janelinha. A página em que um botão desceu fica
    com o mouse até ele subir (a captura implícita do Wayland), mesmo que ele passe para a
    janelinha; a página que o mouse deixa recebe a saída (`PointerLeave`) e o fim da
    rolagem do touchpad (`Entrada::alvo_do_mouse`, RELATORIO-PARIDADE-WPE.md, 7.12).
    A `GloveDisplay` anuncia ao motor o mouse e o teclado
    (`wpe_display_set_available_input_devices`). Sem isso, a página via `pointer: none` e
    `hover: none`, como num navegador automatizado, e o YouTube negava o atestado do
    BotGuard: o vídeo parava ao avançar (RELATORIO-PARIDADE-WPE.md, 7.18).
  - a língua das páginas (`navigator.language`, `Accept-Language`): a do locale (`LC_ALL`,
    `LC_CTYPE`, `LANG`), por `webkit_web_context_set_preferred_languages`
    (`motor_wpe::idioma_das_paginas`). O WebKitGTK a tira do `setlocale` que o `gtk_init`
    faz; no WPE ninguém o faz, e as páginas viam `en-US`.
  - a área de transferência é a do glove-ui (o WPE não tem uma sem `WPEClipboard`): Ctrl+C
    e Ctrl+X leem a seleção por script e vão para `ui.copy`; Ctrl+V pede
    `ui.request_paste_files` e entrega à página texto (o evento `paste` com
    `clipboardData` e, se ninguém tratar, `insertText`) ou arquivos (`File`s, como no
    GTK). Arquivos soltos na janela (`ui.take_drop`) viram `dragenter`/`dragover`/`drop`.
    Copiar imagem: o arquivo baixado vai para `ui.copy_files`.
  - a lista do `<select>` (`show-option-menu`) vira um menu de contexto do Glove embaixo
    do campo; o `<input type=file>` (`run-file-chooser`) abre a folha Abrir do glove-ui
    (um arquivo por vez).
  - o ícone do site: `page-icons` (o WPE não tem `favicon`); a cor de fundo: `WebKitColor`
    pela ffi.
  - imprimir e PDF (`wpe/imprimir.rs`, RELATORIO-PARIDADE-WPE.md, 7.29): o PDF vetorial do
    próprio motor, pela API que o remendo de `motor/wpewebkit` acrescenta
    (`webkit_web_view_print_to_pdf`, procurada no motor carregado com `dlsym`): texto e
    fontes de verdade (em subconjunto, `harfbuzz-subset`), links clicáveis, fotos em JPEG,
    `@media print` e `@page`. O `window.print()` de qualquer frame chega pelo sinal `print`
    do motor, e a página espera o PDF. Uma aba que mostra um PDF (o visualizador PDF.js)
    salva e imprime o arquivo original. Num WPE sem o remendo (o da distribuição), imprimir
    dá um erro explícito; o gerador antigo, de imagens (`wpe/pdf.rs`), saiu.
  - inspetor: só o remoto (`WEBKIT_INSPECTOR_HTTP_SERVER`, ligado ao abrir se as
    Ferramentas do Desenvolvedor estiverem ligadas), aberto numa aba; o sandbox do WebKit
    impede o processo da página de se registrar nele (ver o relatório, 4.1).
  - a tela cheia: a `GloveToplevel` (a janela, para o motor) recebe o pedido da página e o
    passa à janela (`Ui::set_fullscreen`); quando o compositor confirma
    (`Ui::is_fullscreen`), o estado `FULLSCREEN` volta ao motor, que só então segue.
- `wpe/plataforma.rs`: `GloveDisplay`, `GloveView` (DMA-BUF para a subsuperfície, SHM
  para a janela, o cursor pedido), `GloveIme` (vazio).
- `wpe/gpu.rs`: a negociação e a apresentação (3.4). Ela também vigia a página na tela
  (`vigia`): se o motor não manda o quadro do tamanho novo, a Jangada o cutuca com um
  `buffer_rendered`, porque o compositor do WebKit fica esperando o `frame done` de um
  quadro que não conseguiu criar. Sem quadro depois de três cutucadas, o processo da
  página é encerrado e a aba vai para a página de erro (RELATORIO 7.19).
- `main.rs`: o limite flexível de arquivos abertos sobe até o rígido (no máximo 65536)
  antes de o motor nascer. Os processos dele o herdam, e o driver da NVIDIA deixa cercas
  `sync_file` abertas no processo da página a cada redimensionamento (RELATORIO 7.19,
  `DRIVER-NVIDIA.md`).
- `wpe/entrada.rs`: `ui::Input` → `wpe_platform::Event` (movimento, botões 1/2/3 com
  contagem de cliques, a roda em degraus e o touchpad em pixels, teclas especiais e texto
  digitado como keysyms), em pontos.

### 3.3 O ciclo de eventos

O WPE despacha tudo pelo `GMainContext` padrão; o glove-ui Wayland dorme no calloop. A
GLib entra no laço do glove-ui sem batida (`motor_wpe::LacoGlib`):

1. a thread principal (dona do contexto, `g_main_context_acquire`) prepara o contexto e
   pergunta os descritores e o prazo (`g_main_context_prepare` + `query`);
2. uma thread auxiliar faz o `poll` desses descritores com esse prazo e escreve num pipe;
3. o glove-ui observa o pipe (`Ui::watch_fd`); a Jangada confere e despacha
   (`g_main_context_check` + `dispatch`) e volta ao passo 1. Só redesenha se o motor
   pediu (`App::fd_redraw`).

Uma fonte nova posta pela thread principal acorda o contexto (o descritor de acordar
dele está no `poll`). Os eventos Wayland da página ficam numa fila da Jangada na conexão
do glove-ui e são tratados em `App::events_dispatched`. Medido: página parada, 0 tiques de
CPU em 8 s (a batida antiga, 8 ms carregando e 33 ms parada, gastava 4).
`JANGADA_WPE_BATIDA=1` volta à batida (para comparar ou se o laço falhar).

A entrada (`wpe/entrada.rs`): as teclas cruas do glove-ui (`Ui::raw_keys`) viram
keydown/keyup com o keycode do XKB (evdev + 8, como a plataforma Wayland do WPE) e o
keysym; a repetição vira keydown repetido; com tecla morta, vai o caractere composto. A
rolagem do touchpad vai como `InputSource::Touchpad`, em pixels (deltas precisos). A roda
vai em degraus, sem deltas precisos (`Ui::wheel_steps_in`, do `axis_value120` ou do
`axis_discrete`), como na plataforma Wayland do WPE: o WebKit anima cada degrau (a rolagem
suave). Em pixels, ele aplicava cada salto de uma vez, e a página andava aos trancos
(RELATORIO 7.21). Faltam: IME (o Glove não tem
`zwp_text_input_v3`) e toque (o glove-ui não trata `wl_touch`).

### 3.4 O caminho da GPU (DMA-BUF)

A página vai para o compositor sem passar pela CPU da Jangada: o WebKit desenha com GL num
buffer DMA-BUF, e esse buffer vira um `wl_buffer` de uma subsuperfície da janela.

```
WPEWebProcess (GL) ──DMA-BUF──► GloveView::render_buffer ──► Gpu::apresentar
                                                              │ wl_buffer (1× por buffer)
janela do glove-ui (wl_surface, barra e moldura)              ▼
   └─ wl_subsurface da página (desync, sem entrada, wp_viewport: px → pontos)
        frame ──► buffer_rendered (o motor desenha o próximo)
        release ─► buffer_released (o motor pode reusar o buffer)
```

- **Quem faz o quê**: o glove-ui só empresta a conexão e a superfície da janela
  (`Ui::wayland()`) e avisa depois de cada rodada de eventos (`App::events_dispatched`).
  Tudo o mais fica em `src/wpe/gpu.rs`, numa fila de eventos própria
  (`registry_queue_init` na mesma conexão): `wl_compositor` v4+, `wl_subcompositor`,
  `wp_viewporter`, `zwp_linux_dmabuf_v1` v4+.
- **Negociação** (`Gpu::conectar`, no primeiro quadro da janela e antes de criar a
  `WebView`): o feedback padrão do `zwp_linux_dmabuf_v1` dá a placa principal (`dev_t` →
  `/sys/dev/char/M:m/device/drm` → `/dev/dri/cardN` + `renderDN`) e a tabela de formatos
  (lida com `pread`, sem mexer na posição do descritor). A Jangada oferece ao motor só os
  de 8 bits (`AR24`, `XR24`, `AB24`, `XB24`, nessa ordem) com os modificadores na ordem do
  compositor. A `GloveDisplay` responde com isso a `get_drm_device` (transfer none) e
  `get_preferred_buffer_formats` (um `WPEBufferFormats` por chamada, grupo de uso
  `RENDERING`).
- **Nesta máquina** (Glove, Intel, `renderD128`): o compositor oferece `AR24/XR24/AB24/XB24`
  em `LINEAR`, `INTEL_X_TILED`, `INTEL_Y_TILED`, `INTEL_Y_TILED_CCS` e `INVALID`; o WebKit
  escolhe `XR24` + `INTEL_Y_TILED_CCS` (2 planos: a cor e a compressão), e o compositor o
  aceita. São 2 buffers em rodízio.
- **Ciclo de vida**: cada `WPEBufferDMABuf` ganha uma chave (guardada no próprio objeto)
  e um `wl_buffer` criado uma vez, de forma assíncrona (`zwp_linux_buffer_params_v1.create`
  → `created`/`failed`: um buffer recusado não derruba a conexão, como faria o
  `create_immed`). Os descritores são do motor: o Wayland duplica o que manda. Quando o
  motor solta o buffer (o objeto acaba), um aviso de referência fraca põe a chave numa
  lista e o `wl_buffer` é destruído na próxima vez. Só o último quadro mostrado espera o
  `frame` (como na plataforma Wayland do próprio WPE); o `release` de cada `wl_buffer`
  devolve aquele buffer. As chamadas ao motor saem depois do despacho, com o estado solto.
- **Sincronização**: o Glove não tem `zwp_linux_explicit_synchronization_v1`, e a
  `GloveDisplay` não pede sincronização explícita. Assim, o processo da interface do
  WebKit espera a cerca de render do quadro (`m_fenceMonitor`, sem travar o laço) antes do
  `render_buffer`: o buffer chega à Jangada já desenhado. Uma cerca que ainda venha nele é
  só fechada (RELATORIO 7.27).
- **Redesenho**: no motor WPE, `UseDamagingInformationForCompositing` sai (cada quadro
  redesenha o buffer inteiro, `motor::recursos_padrao`); o dano de cada quadro continua
  indo ao compositor (`damage_buffer`). Com o redesenho parcial, um buffer ficava com a
  região antiga e piscava a cada quadro (RELATORIO 7.27).
- **Escala**: o buffer vem em pixels (escala do `WPEToplevel`) e o `wp_viewport` o mostra
  em pontos, no tamanho em que foi desenhado (`recorte`): cortado no que passa da área,
  nunca esticado. Enquanto a janela é redimensionada, o quadro de antes fica no tamanho
  dele, e a janela pinta o fundo da página no que ele não cobre (`Gpu::coberto`,
  `furo_e_sobras`) até o motor mandar o quadro novo. A posição da subsuperfície vale no
  próximo commit da janela.
- **Volta para a CPU** (o caminho SHM de antes, sem mudança):
  - sem `wl_subcompositor`, `wp_viewporter`, `zwp_linux_dmabuf_v1` v4+, feedback, placa
    em `/sys` ou nenhum formato de 8 bits: a `GloveDisplay` não declara placa nem
    formatos, e o motor desenha em `BufferSHM` (o log diz o motivo);
  - `JANGADA_WPE_SHM=1` força a CPU;
  - um quadro SHM que chegue com a GPU ligada tira a subsuperfície da frente, e a janela
    o desenha.
  - Um buffer recusado pelo compositor (`failed`) volta ao motor sem ir para a tela, e o
    recuo é determinístico (`gpu::Modo`, RELATORIO 7.22):
    1. nas duas primeiras recusas, o formato recusado sai da lista e o motor refaz os
       buffers com o próximo, pela GPU (`Normal`);
    2. na terceira (ou sem formato sobrando), tudo pela CPU: a janela lê os pixels do
       motor (`import_to_pixels`) e os desenha (`Cpu`);
    3. se a CPU não lê um quadro (o driver não mapeia os buffers: a NVIDIA), não há nova
       tentativa (`SemCaminho`, `depois_da_leitura`): o buffer volta ao motor sem o aviso
       de quadro mostrado, o motor para de desenhar, o log diz uma vez (sempre, não só com
       `JANGADA_WPE_DEBUG`) e a área da página mostra o aviso para abrir a Jangada com
       `JANGADA_WPE_SHM=1` ou `JANGADA_NO_GPU=1`. Com `JANGADA_WPE_DEBUG`, o log traz
       também o erro da leitura.

    Trocar os processos da página para a memória comum no meio da sessão não dá: o WebKit
    decide o transporte dos buffers pela placa da display, lida uma vez só
    (`drmMainDevice`), e o tipo de buffer quando o processo nasce.
- **Log** (`JANGADA_WPE_DEBUG=1`): o caminho escolhido (ou o motivo de ficar na CPU), a
  placa e os formatos oferecidos; o tipo e o tamanho dos quadros quando mudam; cada
  buffer DMA-BUF novo (formato, modificador, planos com offset/stride); o tamanho
  mostrado; o ritmo (quadros/s a cada 2 s enquanto a página anima, com o maior intervalo
  entre dois quadros; mais de meio segundo sem quadro é a página parada, e a conta
  recomeça, em vez de aparecer como "1 quadros/s").
- **Ritmo dos quadros** (`src/wpe/ritmo.rs`, RELATORIO-PARIDADE-WPE.md 7.8): a tela do
  motor (`GloveScreen`) com os Hz que o compositor anuncia para a saída da janela
  (`Ui::screen()`). O observador do vblank é o da placa quando o compositor diz o tamanho
  físico; senão, a thread `jangada-ritmo`, na fase da hora dos `frame` da página.
  `JANGADA_WPE_RITMO=temporizador` volta ao temporizador de 60 Hz do WebKit, e
  `JANGADA_WPE_RITMO=compositor` pula o vblank da placa. O log diz o nível, a tela e
  quando o observador liga e desliga (e os tiques/s com `JANGADA_WPE_DEBUG=2`).

### 3.5 A janela do motor aceita todas as páginas (o erro "GBM 400x300")

- **Sintoma**: `Failed to create GBM buffer of size 400x300: no valid format found` ao abrir
  a janelinha de uma extensão (400×300 é o tamanho em que ela se mede, fora da tela), e
  o mesmo com 1100x688 numa segunda aba.
- **Causa**: o `WPEToplevel` aceita uma página só se ninguém disser outra coisa
  (`max-views` vale 1). A `JANELA` da Jangada nascia assim: a primeira aba entrava, e o
  `wpe_view_set_toplevel` das outras páginas (abas, janelinha) não fazia nada, sem aviso.
  Uma página sem janela não tem escala (fica em 1, daí 400×300 e não 500×375 px) nem
  formatos: `wpe_view_get_preferred_buffer_formats` devolve `NULL` sem toplevel, o
  processo da página recebe a lista vazia e o `SwapChain::setupBufferFormat` do WebKit
  não acha formato (`fourcc` 0 → "no valid format found" a cada quadro).
- **Correção**: a `JANELA` nasce com `max-views = u32::MAX` (`src/motor_wpe.rs`). A
  janelinha passa a sair pela GPU com 500×375 px (escala 1.25), sem erro.

---

### 3.6 O ciclo de vida dos recursos

O que cada recurso tem de dono, e onde ele é solto (a parte 4 da Regra Manteiga,
conferida na auditoria do RELATORIO 7.26):

- **A página (`WebView`) e a janela do motor (`GloveView`).** A aba (`Pagina`) tem a única
  referência forte que a Jangada guarda. Nenhum sinal guarda uma: os canais de mensagens
  do `UserContentManager` (`motor::ao_receber`), o soltar arquivos do GTK (a página vem do
  widget do `DropTarget`) e as listas da janela (`Lugar::paginas`, os quadros guardados,
  a lista do `<select>`, o escolher arquivo, a entrada) usam referências fracas. Ao fechar
  (`motor::fechar_pagina`): o processo da página encerra (se for só dela) e o `run_dispose`
  solta os sinais da própria página; a página é finalizada em seguida, e com ela a
  `GloveView`, o último buffer e o descritor dele.
- **Os buffers do motor (`WPEBuffer`, DMA-BUF e SHM).** Os descritores são do buffer (a
  cerca de render é um `UnixFileDescriptor` dele: a Jangada só a toma com
  `take_rendering_fence` e a fecha na hora, num `OwnedFd`). O `wl_buffer` de cada um é
  destruído quando o motor solta o buffer (`add_weak_ref_notify_local` → `limpar_soltos`),
  quando a criação chega depois de a aba fechar (`guardar_o_criado`) e quando a aba sai
  (`Gpu::remover`, com a subsuperfície, o viewport e a superfície). O que o motor usa para
  a CPU (`import_to_pixels`) é copiado para um `Pixmap` e o buffer volta a ele.
- **Os descritores da Jangada.** O pipe do laço da GLib (`LacoGlib`, dois `File`s com
  `O_CLOEXEC`), a tabela de formatos do compositor (um `File` lido com `pread` e fechado), a
  cerca (`OwnedFd`). Nenhum `RawFd` fica sem dono.
- **As threads.** A do `poll` da GLib (sai quando o canal fecha; se ela não nasce, o
  contexto da GLib é solto e a batida continua), a do ritmo (`jangada-ritmo`: o `dispose`
  do observador a acorda e espera ela sair antes de o objeto sumir) e as de rede e disco
  (escudos, torrent), que só falam com a janela por canais e travas. As travas são lidas
  mesmo envenenadas (`unwrap_or_else(into_inner)`): uma thread que cai não derruba a
  janela.

## 4. Estado (branch `jangada-WPEWebKit`, com o `master` até `2ed8df3`)

### O que compila e roda (conferido nesta máquina, WPE 2.54.3 instalado)
- Os quatro builds (WebKitGTK e WPE, depuração e release) sem avisos; `cargo test`:
  40 testes no WebKitGTK, 82 no WPE e 20 no glove-ui, todos passando (RELATORIO 7.26 e 7.27).
- `cargo build --no-default-features --features motor-wpe`: o **navegador inteiro**
  (`jangada`) no WPE.
- `jangada --private https://example.com` (WPE) abre pelo caminho da GPU: a página na
  área de 1100×688 pontos embaixo das barras da Jangada, quadros `XR24` +
  `INTEL_Y_TILED_CCS` de 1375×860 px.
- Medido antes (o corte vertical, mesma plataforma), numa animação por
  `requestAnimationFrame` (build de depuração, 6 s, a árvore toda de processos):

  | caminho | quadros/s | CPU total | Jangada | `WPEWebProcess` |
  |---|---|---|---|---|
  | DMA-BUF/GPU | 60 | 23% de um núcleo | 7% | 16% |
  | SHM/CPU (`JANGADA_WPE_SHM=1`) | menos de 3 | 101% | 99% | 1% |

  No SHM a Jangada converte e copia cada quadro duas vezes e o glove-ui ainda procura o
  que mudou: a janela não dá conta, e a página espera.
- Medido na release (2026-12-01, compositor sem tela: labwc headless a 60 Hz, escala 1,
  15 s, `ci/medir-wpe.sh` com os filtros dos escudos já compilados):

  | página | quadros/s (GPU) | Jangada | `WPEWebProcess` |
  |---|---|---|---|
  | animação `requestAnimationFrame` | 61 | 3% | 7% |
  | vídeo no YouTube | o do vídeo | 1% | 47% (decodificação) |
  | animação pela CPU (`JANGADA_WPE_SHM=1`) | — | 31% | 20% |

  Os 67% da Jangada medidos antes no YouTube eram o WebKit compilando as regras dos
  escudos (thread `ListStore Queue`, uns 6 s de CPU): o perfil temporário do script não
  tinha os filtros compilados. No perfil de verdade isso só acontece na primeira abertura
  e quando as listas são atualizadas. O script agora copia os filtros já compilados.
- Com a tela travada e apagada (DPMS do Glove), o compositor não desenha e não manda
  `frame` a ninguém: a página para no primeiro quadro até a tela acender (normal; não é
  falha do caminho da GPU).
- `JANGADA_WPE_DEBUG=1` mostra o caminho, os formatos, os buffers e o ritmo (3.4).

O WPE do sistema precisa de: `-DENABLE_WPE_PLATFORM=ON -DENABLE_WPE_LEGACY_API=OFF` (sem
isso o `.pc` exige a libwpe) e o `bwrap` no caminho gravado na biblioteca
(`-DBWRAP_EXECUTABLE=/usr/bin/bwrap`; sem o `bwrap` nesse caminho o processo da página
aborta em "Failed to start dbus proxy"). Resolvido nesta máquina em 1º/12: o WPE do
sistema foi recompilado assim e instalado, e grava `/usr/bin/bwrap` (o
`/usr/local/bin/bwrap` de contorno não é mais usado).

- Na placa NVIDIA (driver 580, labwc sem tela): o motor escolhe `XR24` com o bloco linear
  da NVIDIA (`NVIDIA:0xcdb014`); uma animação dá 60,8 quadros/s pela GPU, todos mostrados.
  Os cliques, o menu das extensões e a medida foram reproduzidos e conferidos assim, com um
  mouse virtual e capturas de tela (`docs/RELATORIO-PARIDADE-WPE.md`, 7.2).

- Onde fica cada binário: `cargo build` e `cargo build --release` montam o motor padrão
  (WebKitGTK) em `target/debug` e `target/release`; o WPE em release vai para
  `target/wpe/release/jangada` (`--no-default-features --features motor-wpe --target-dir
  target/wpe`). O `target/debug/jangada` é o do último `cargo build`, de qualquer motor.

### O que ainda não foi conferido (pede a sessão Wayland com alguém olhando)
- **A imagem na tela pelo caminho da GPU**: o Glove não tem captura de tela
  (`screencopy`), então daqui só se confere que o compositor aceita os buffers e manda
  `frame`/`release` no ritmo. Cores, a compressão `Y_TILED_CCS`, a nitidez na escala
  1.25 e o alinhamento com a barra precisam de olho.
- A CPU rolando uma página real (YouTube, notícias): a medida acima é uma animação simples.
- O `failed` do compositor (buffer recusado) nunca aconteceu de verdade aqui. O recuo (o
  formato recusado sai, o motor passa ao próximo; na terceira, pela CPU) foi exercitado
  com a recusa simulada (`JANGADA_WPE_RECUSAR_DMABUF=1` ou `=todos`; relatório, 7.4).
- O que o glove-ui desenha por cima da área da página (qualquer coisa desenhada no
  `Canvas` ali) fica **embaixo** da subsuperfície. O erro de carregamento vai numa
  faixa entre a barra e a página; as listas e menus do glove-ui são superfícies
  próprias e ficam por cima.
- A entrada com a mão na janela: cliques, rolagem, texto digitado, teclas mortas, atalhos,
  o cursor da página. (As coordenadas e a rolagem vão em pontos,
  sem a escala, como na plataforma Wayland do WPE: corrigido depois de a view passar a
  ficar em pontos.)
- Drivers sem modificadores ou com só `INVALID`, várias placas (o compositor numa, o
  motor noutra) e o `zwp_linux_dmabuf_v1` v3 (sem feedback: fica na CPU).
- Os recursos do navegador inteiro no WPE (abas, janelinha das extensões, `<select>`,
  enviar e soltar arquivos, tela cheia, diálogos, permissões, downloads): compilam e
  passam nos testes, mas não foram vistos com a mão.
- Sem toque (o glove-ui não trata `wl_touch`) e sem IME (o Glove não tem
  `zwp_text_input_v3`; o `GloveIme` fica vazio).

### Próximos passos
O andamento das fases 0 a 6 e o que falta para o WPE virar o motor padrão estão em
`docs/RELATORIO-PARIDADE-WPE.md` ("O que falta para trocar o motor padrão").

O flick nas miniaturas dos relacionados do YouTube (RELATORIO 7.27), conferido no Glove
em 7/12 (67 s de gravação sem nenhum flick). Num vídeo gravado no Glove, duas
miniaturas da faixa lateral apareciam e sumiam a cada quadro. A causa provável é o
redesenho parcial do WebKit 2.54, que deixava a região antiga num dos dois buffers que
revezavam. No WPE cada quadro agora redesenha o buffer inteiro, sem custo medido.
