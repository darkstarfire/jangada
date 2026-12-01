# Jangada → WPE WebKit: progresso e lacunas para a paridade

Relatório de auditoria (1º de dezembro de 2026), sobre a branch
`port/wpe-webkit-glove-ui-fork`. Complementa o `docs/PORTE-WPE.md`.

O resumo:
- **Pronto:** a base do motor. A página carrega, aparece pela GPU a 60 quadros/s com 23%
  de um núcleo, e voltar, avançar, recarregar e parar funcionam.
- **Fora do `jangada-wpe` hoje:** quase todo o navegador. Ele só compila `motor_comum` e
  `src/wpe/`.
- **Defeito encontrado:** os cliques e a rolagem estão deslocados pela escala da tela, como
  explico na seção 3.

## Andamento das fases

| Fase | Estado | Commit |
|---|---|---|
| 0: destravar | **Feita** (falta a conferência com a mão) | ver 0.1 |
| 1: o motor WPE com a superfície do `motor.rs` | **Feita** (o navegador inteiro compila e abre no WPE) | ver 1.1 |
| 2: a janela do navegador inteira no WPE | **Feita** (falta a conferência com a mão) | ver 2.1 |
| 3: entrada e laço de eventos | **Feita**, menos IME e toque (o Glove não oferece) | ver 3.1 |
| 4: lacunas do WPE | **Feita**: imprimir/PDF e copiar imagem; inspetor parcial (o sandbox) | ver 4.1 |
| 5: desempenho | **Parcial**: release medido na carga, na animação e no YouTube (sem tela); o erro GBM e a CPU no YouTube resolvidos (5.2); rolagem e WebRTC com a mão pedem a tela acesa | ver 5.1 e 5.2 |
| 6: build e pacotes | **Feita** como opção (`JANGADA_MOTOR_TIPO=wpe`); o padrão continua o WebKitGTK | ver 6.1 |

### 0.1 Fase 0
- `src/wpe/entrada.rs`: sem a escala (coordenadas e rolagem em pontos, como a plataforma
  Wayland do WPE); a conversão ficou em `na_pagina` e `rolagem`, com testes.
- `src/wpe/main.rs`: o erro de carregamento vai numa faixa entre a barra e a página (a
  página desce 26 pt), fora da subsuperfície. `src/wpe/aba.rs`: a página de erro do
  próprio WebKit (que carrega com o endereço que falhou) não apaga mais o aviso.
  Conferido rodando: `https://nao-existe.invalid` → área 1100×694 pt pela GPU.
- `-DBWRAP_EXECUTABLE=/usr/bin/bwrap`: registrado aqui e no `docs/PORTE-WPE.md`; entra
  no `ci/motor-slackware.sh` na Fase 6. Recompilar o pacote do sistema fica com quem
  mantém a máquina (hoje há o link `/usr/local/bin/bwrap`).
- Submódulo: alinhado nesta branch (`darkstarfire/glove-ui`, `jangada/wpe-dmabuf`).
- **Teste manual pendente** (sessão Wayland): o critério da seção 5, Fase 0.

### 1.1 Fase 1
- `src/motor.rs` ficou **genérico** (`wk` = `webkit6` ou `wpe_webkit`; o GTK em `cfg`) em vez
  de um `motor_wpe.rs` com 1700 linhas repetidas: as duas crates têm a mesma API. O que
  é só do WPE está em `src/motor_wpe.rs` (a plataforma: página na janela, entrada, área
  de transferência, `<select>`, escolher arquivo, ícone, cor de fundo). Diferenças das
  crates: ver `docs/PORTE-WPE.md`, 3.1 (inclui um defeito do `wpe-webkit`: o
  `WebsiteDataManager::clear` não faz nada; a Jangada chama a ffi).
- Todos os sinais do `motor.rs` valem no WPE: diálogos, permissões, `create` (com recusa)
  e `decide-policy`, menu de contexto, tela cheia, notificações, processo caído, busca,
  downloads, scripts e mundos, `jangada-extension://`, filtros, modo escuro. E os do WPE:
  `show-option-menu` e `run-file-chooser`.
- `src/main.rs` compila nos dois motores e fala com a página por `motor::Lugar`,
  `motor::{focar, tem_foco, editar}`; `ponte.rs`, `escudos.rs`, `arquivos.rs`,
  `ajustes.rs`, `torrent.rs` sem `webkit6`. O binário de teste `jangada-wpe` saiu: o
  `jangada` com `--features motor-wpe` é o navegador inteiro.
- Testes: GTK 33, WPE 39 (os dois limpos, sem avisos).
- **Ficou para a sessão Wayland** (a tela estava travada e apagada durante a fase:
  sem `frame` do compositor): a página animando, cliques, teclas, colar, `<select>`,
  enviar arquivo, a janelinha das extensões.
- **Sem saída no WPE 2.54**: imprimir/PDF e o inspetor numa janela (avisam e ficam para a
  Fase 4).

### 2.1 Fase 2
- Quase toda veio com a Fase 1 (o `main.rs` é o mesmo nos dois motores): a janela no
  glove-ui Wayland sem `NativeHost`; várias abas (cada uma com a subsuperfície dela; as de
  trás desmapeadas e com `attach(None)`, e as que nunca apareceram nem ganham uma); a
  janela privada (um processo à parte com `--private`, como no GTK); `ponte.rs` e
  `escudos.rs` sem `webkit6`.
- A janelinha das extensões: uma página a mais no mesmo esquema das abas (subsuperfície
  embaixo da janela, aparecendo pelo buraco que a moldura dela deixa), e não um
  `xdg_popup`: é o mesmo desenho do GTK (a janelinha fica dentro da janela) e a entrada
  vai para ela com o mouse em cima ou o teclado nela.
- Arquivos soltos (`wl_data_device` do glove-ui, `ui.take_drop`) e colados: entregues à
  página como `File`s (`arquivos.rs`).
- **Tela cheia** (um vídeo): no WPE o motor pede à `WPEToplevel` e espera o estado
  `FULLSCREEN` da janela. A Jangada tem agora uma `GloveToplevel` que repassa o pedido à
  janela, e o glove-ui ganhou `Ui::set_fullscreen`/`Ui::is_fullscreen`
  (`xdg_toplevel.set_fullscreen`); o estado confirmado pelo compositor volta ao motor.
- **Teste manual pendente** (sessão Wayland com a tela acesa): trocar de aba, fechar,
  janelinha de extensão, soltar arquivo, tela cheia de vídeo, `<select>`, enviar arquivo.

### 3.1 Fase 3
- glove-ui: `Ui::raw_keys()` (tecla apertada, repetida e solta, com o código do teclado,
  o keysym, o texto composto e o atalho), `Ui::scroll_from_touchpad()` e
  `App::fd_redraw`. A Jangada manda à página keydown/keyup de verdade, com o keycode do
  XKB (evdev + 8) e a repetição; com tecla morta, o caractere composto ("´" + "a" = "á");
  um atalho da Jangada não chega à página, nem a tecla solta dele. A rolagem do touchpad
  vai marcada como touchpad.
- O estado da janela para o motor segue o foco do compositor (`ACTIVE`) e a tela cheia.
- **A GLib dentro do laço do glove-ui** (`motor_wpe::LacoGlib`): a thread principal
  prepara o contexto e pergunta descritores e prazo, uma thread auxiliar faz o `poll` e
  avisa por um pipe observado pelo glove-ui, e a principal despacha. Sem batida: com uma
  página parada, a Jangada gastou 0 tiques de CPU em 8 s (com a batida antiga, 4).
  `JANGADA_WPE_BATIDA=1` volta à batida.
- **Bloqueios externos**: IME (`zwp_text_input_v3`): o Glove não oferece o protocolo
  (`wayland-info`), então o `GloveIme` continua vazio; toque: o seat desta máquina não
  tem toque e o glove-ui não trata `wl_touch` (não dá para conferir aqui).
- Testes: GTK 33, WPE 41 (+2: tecla morta, atalho engolido), glove-ui 13.

### 4.1 Fase 4
- **Imprimir e salvar em PDF** (Ctrl+P, menu, e o `window.print()` da página): o
  `snapshot` do documento inteiro vira um PDF em folhas A4 (`src/wpe/pdf.rs`: a página em
  fatias, imagens RGB com `FlateDecode`); para imprimir, a folha Imprimir do glove-ui manda
  o PDF ao CUPS, como no GTK. Conferido: uma página longa deu 2 folhas A4 válidas
  (`pdfinfo`), com o conteúdo certo. Limite: o texto do PDF não fica selecionável (é a
  imagem da página).
- `window.print()`: um script no começo de cada página troca o `print` por uma mensagem à
  Jangada (o WPE não tem o sinal `print`).
- **Ferramentas do Desenvolvedor**: o WPE não abre o inspetor numa janela; com elas
  ligadas nas Preferências (ou com `--debug PORTA`), o inspetor remoto do motor sobe num
  servidor só deste computador e o Ctrl+Shift+I o abre numa aba. **Parcial**: o servidor
  responde, mas o processo da página não se registra nele (`RemoteInspector failed to
  connect … This call is not available inside the sandbox`: o sandbox do WebKit bloqueia
  o D-Bus do processo da página até o servidor). Só aparece com o sandbox desligado
  (`WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1`), o que a Jangada não faz.
- **Copiar imagem**: o arquivo da imagem vai para a área de transferência do glove-ui
  (`ui.copy_files`), que oferece a imagem em PNG e o arquivo.
- Testes: WPE 45 (+4 do PDF), GTK 33.

### 5.1 Fase 5
- Build release do WPE (`--release --target-dir target/wpe`, para não sobrescrever o
  release do GTK que os pacotes usam): sem avisos, 9 min 39 s com metade dos núcleos,
  binário de 21 MB.
- Medido (tela apagada: sem quadros, só o que não depende do compositor), carregando
  `pt.wikipedia.org/wiki/Jangada`, a árvore toda de processos nos 10 primeiros segundos:

  | build | CPU na carga | depois de 12 s |
  |---|---|---|
  | release | 5,8 s de CPU | Jangada 0; `WPEWebProcess` 2 ms/s |
  | depuração | 8,0 s de CPU | (igual: o motor é o do sistema) |

- `ci/medir-wpe.sh URL [SEGUNDOS]`: a medida para a sessão com a tela acesa (GPU contra
  SHM, CPU por processo e quadros/s, perfil temporário). **Pendente** (precisa da tela):
  rolagem em página real, vídeo 1080p, WebRTC.
- `WPEScreen`: a tela daqui é 1920×1080 a 59,999 Hz; sem tela declarada o WebKit usa o
  temporizador de 60 Hz, a mesma taxa. O ganho de verdade seria um `WPEScreenSyncObserver`
  no ritmo do `frame` do compositor (sem ele, o `WPEScreen` só repetiria os 60 Hz): fica
  para depois.
- Sincronização explícita: o Glove não tem `wp_linux_drm_syncobj_v1` nem
  `zwp_linux_explicit_synchronization_v1` (`wayland-info`); a implícita do DMA-BUF segue.
  **Bloqueio externo.**
- O `failed` do DMA-BUF continua sem acontecer aqui (o compositor aceita os formatos que
  oferece): o caminho escrito devolve o buffer ao motor e avisa no log; forçar a recusa
  arrisca um erro de protocolo que derruba a conexão do glove-ui, então não foi provocado.

### 5.2 O erro GBM de 400x300 e a CPU no YouTube
Sintomas (release, `JANGADA_WPE_DEBUG=1`, `ci/medir-wpe.sh https://www.youtube.com 15`):
`Failed to create GBM buffer of size 400x300: no valid format found` repetido (e
`1100x688` depois); 22 quadros/s em média com quedas a 1–14; 79% de CPU, 67% na Jangada.

- **Erro GBM, causa**: a `JANELA` (o `WPEToplevel`) aceitava uma página só (`max-views`
  padrão 1). A partir da segunda página (a janelinha de extensão, medida fora da tela em
  400×300 pt, e a segunda aba), o `set_toplevel` falhava calado: a página ficava sem
  escala e sem formatos (`wpe_view_get_preferred_buffer_formats` é `NULL` sem toplevel), e
  o `AcceleratedSurface::RenderTargetEGLImage::create` do WebKit falhava a cada quadro com
  `fourcc` 0. Achado pela desmontagem da `libWPEWebKit` (a mensagem sai quando o formato
  escolhido é 0), pelo código do `AcceleratedSurface.cpp`/`WPEView.cpp` da 2.54 e
  reproduzido abrindo a janelinha do uBlockTube: `toplevel` continuava `None` depois do
  `set_toplevel`. **Correção**: `max-views = u32::MAX` (`src/motor_wpe.rs`). Depois: a
  janelinha sai pela GPU com 500×375 px (escala 1.25) e nenhum erro GBM em janelinha,
  duas abas ou YouTube.
- **CPU, causa**: perfil por amostras (`gdb`, release com símbolos) e CPU por thread: a
  thread principal da Jangada passa 38 de 40 amostras no `epoll_wait`; a CPU era da
  thread `ListStore Queue` do WebKit compilando as regras dos escudos (6 s de CPU nos
  primeiros 10 s). O `ci/medir-wpe.sh` usa um perfil temporário, sem os filtros
  compilados: a medida era da compilação, não da página. No perfil de verdade os filtros
  ficam em `~/.cache/jangada/shields/compiled` (compilados em 29/11, valem para os dois
  motores, mesma versão 2.54.3). **Correção** no script: copia os filtros compilados
  para o perfil temporário (e avisa quando não há).
- **Quadros, causa**: o log contava quadros pelo tempo todo, inclusive com a página
  parada (sem dano o motor não manda quadro): uma página estática aparecia como
  "1 quadros/s". **Correção** (`src/wpe/gpu.rs`): o ritmo só enquanto anima (mais de
  0,5 s sem quadro recomeça a conta) e o maior intervalo entre quadros, que é onde
  aparece um engasgo; o script mostra o pior intervalo.
- **Números** (release, labwc headless a 60 Hz porque a tela do Glove estava travada,
  15 s):

  | página | antes | depois |
  |---|---|---|
  | YouTube (vídeo) | Jangada 55%, 19 quadros/s (perfil novo) | Jangada 1%, `WPEWebProcess` 47% |
  | YouTube (início) | — | Jangada 0%, total 5% (página parada) |
  | animação rAF | — | 61 quadros/s, Jangada 3%, total 11% |
  | animação, SHM | — | Jangada 31%, total 51% |

- Ficou: a medida com a mão na tela acesa do Glove (escala 1.25), rolando o YouTube e
  com o vídeo em 1080p. O vídeo gasta no processo da página (a decodificação), não na
  Jangada.

### 6.1 Fase 6
- `JANGADA_MOTOR_TIPO=wpe` em `preparar.sh` (confere `wpe-webkit-2.0 >= 2.54` e
  `wpe-platform-2.0`, compila com `motor-wpe`, anota o motor na árvore), nos quatro
  empacotadores (dependências: `libwpewebkit-2.0-1 (>= 2.54)`, `wpewebkit >= 2.54`,
  `wpewebkit`; `@MOTOR@` no `debian/control`) e no `ci/motor-slackware.sh` (o
  `wpewebkit-2.54.3`, soma do `.sums` de wpewebkit.org, com `-DPORT=WPE
  -DENABLE_WPE_PLATFORM=ON`, sem as plataformas prontas do WPE nem a API antiga). Os
  processos do motor conferidos pelo `ci/slackware.sh` seguem o motor.
- Conferido aqui: `JANGADA_MOTOR_TIPO=wpe CARGO_TARGET_DIR=target/wpe ./preparar.sh`
  monta a árvore (o binário WPE gera os ícones; o `SOURCE` diz o motor) e o `Depends` do
  `.deb` sai certo nos dois motores.
- **Não conferido**: a compilação do motor WPE no CI (horas) e se os `wpewebkit` das
  distribuições trazem a WPE Platform (sem ela a Jangada WPE não compila).
- **O binário principal continua o do WebKitGTK.** A troca fica para quando a paridade
  fechar: a conferência com a mão na sessão Wayland (fases 0 a 3), o inspetor (o sandbox)
  e o IME (o compositor).

### O que falta para trocar o motor padrão
1. Na sessão Wayland com a tela acesa: a lista das fases 0 a 3 (página pela GPU, cliques,
   rolagem, teclas e acentos, colar, `<select>`, enviar arquivo, janelinha, tela cheia) e
   `ci/medir-wpe.sh` em páginas reais (rolagem, vídeo 1080p, WebRTC).
2. Recompilar o pacote do WPE do sistema com `-DBWRAP_EXECUTABLE=/usr/bin/bwrap` (e tirar
   o link `/usr/local/bin/bwrap`).
3. O inspetor com o sandbox ligado (ver 4.1) e o IME quando o Glove tiver
   `zwp_text_input_v3`; o toque no glove-ui (`wl_touch`) quando houver onde testar.
4. Um `WPEScreenSyncObserver` no ritmo do compositor; a sincronização explícita quando o
   Glove tiver o protocolo.
5. O PR do glove-ui (`jangada/wpe-dmabuf`) para o repositório de origem, ou o fork como
   endereço oficial do submódulo.

## 1. Estado do Git

| Repositório / branch | Situação |
|---|---|
| Jangada `port/wpe-webkit-glove-ui-fork` (**ativa**, no GitHub) | 7 commits sobre o `master`. O último aponta o submódulo para `darkstarfire/glove-ui` |
| Jangada `port/wpe-webkit` (no GitHub) | Os mesmos 6 commits do porte. O submódulo ainda aponta para `fabioaacarneiro/glove-ui`, onde o commit `6608a3a` não existe: um clone novo com submódulos falha |
| Jangada `backup/port-wpe-antes-do-autor` (só local) | Cópia de antes da troca de autor. Pode apagar |
| glove-ui `jangada/wpe-dmabuf` (no fork `darkstarfire/glove-ui`) | `6608a3a`: `Ui::wayland()`, `App::events_dispatched`, reexport de `wayland_client` (+35 linhas) |

Commits do porte: `2fc7ad2` auditoria, `c0ddb15` fronteira `motor_comum`, `069c7c2`
primeiro corte, `24989ab` a página aparece, `3efb267` GPU/DMA-BUF, `63e03ec`
documentação, `962b849` submódulo do fork. Todos com o autor `darkstarfire`. O
`docs/PORTE-WPE.md` está atualizado até a GPU (seção 3.4 e estado na seção 4).

## 2. O que já está feito

**Build e testes**
- Build padrão (WebKitGTK): sem mudança, 33 testes passando.
- glove-ui, com e sem GTK: 13 testes passando.
- `jangada-wpe` (`--no-default-features --features motor-wpe`): sem avisos, 7 testes
  passando.
- Compilar com os dois motores juntos para num `compile_error!`.

**Fronteira do motor** (`src/motor_comum.rs`)
- Tipos comuns: `Estado`, `Dialogo`, `Contexto`, `AGENTE`.
- O contrato `PaginaWeb` é implementado pelos dois motores (`motor.rs:1693+` e
  `wpe/aba.rs:176+`).
- No `main.rs` só os atalhos de navegação passam pelo contrato. As outras ~57 chamadas
  `motor::*` seguem presas ao WebKitGTK.

**Plataforma e renderização** (`src/wpe/plataforma.rs`, `gpu.rs`, `aba.rs`)
- `GloveDisplay`, `GloveView` e `GloveIme` são subclasses da WPE Platform. Contornei dois
  problemas da crate: o `create_view` (posse do objeto) e o `get_drm_device` (fixo e
  vazando memória).
- Um `WPEToplevel` por janela: sem ele a página não desenha.
- Escala: vai por `scale_changed`, e o quadro chega em pixels (1375×900 para 1100×720
  pontos na escala 1.25). Escala fracionária funciona assim; só testei 1.25.
- **Caminho da GPU:**
  - o feedback do `zwp_linux_dmabuf_v1` v4+ dá a placa (`card0`/`renderD128`) e os
    formatos;
  - a Jangada oferece `AR24`/`XR24`/`AB24`/`XB24` com os modificadores do compositor, e o
    WebKit escolhe `XR24` + `INTEL_Y_TILED_CCS`;
  - a página vai numa subsuperfície dessincronizada, sem entrada, com `wp_viewport`;
  - o `wl_buffer` é criado de forma assíncrona, uma vez por buffer;
  - `frame` vira `buffer_rendered` e `release` vira `buffer_released`.
- **Medido** (`jangada-wpe` em build de depuração, WebKit do sistema):
  - 60 quadros/s numa animação por `requestAnimationFrame`;
  - descritores estáveis em 27 s;
  - 23% de CPU contra 101% (e menos de 3 quadros/s) pelo SHM.
- **Fallback SHM/CPU:** automático quando falta protocolo, placa ou formato, ou com
  `JANGADA_WPE_SHM=1`.
- **Diagnóstico** com `JANGADA_WPE_DEBUG=1`: caminho escolhido, formatos, buffers,
  quadros/s e carregamento.

**Ciclo de eventos**
- A GLib gira na batida do glove-ui: 8 ms com a página ativa e 33 ms parada.
- A fila Wayland da página é tratada em `App::events_dispatched`.

**Janela** (`src/wpe/main.rs`)
- Barra de endereço com Enter. Aceita `http(s)`, `about:`, `data:`; o resto vira busca no
  DuckDuckGo.
- Atalhos: Alt+←/→, F5/Ctrl+R, Esc para parar.
- Mostra o erro de carregamento e o cursor que a página pede (mãozinha e texto).

**Entrada** (`src/wpe/entrada.rs`)
- Mouse: entrar, sair, mover; botões esquerdo, meio e direito com contagem de cliques;
  rolagem.
- Teclado: teclas especiais como keysyms, atalhos com Ctrl/Alt/Super e texto digitado.
- **Nada disso foi conferido com a mão na janela.**

## 3. Defeito encontrado na auditoria (corrigido na Fase 0)

Arquivo `src/wpe/entrada.rs:50`, `:60` e `:92`. A entrada multiplica as coordenadas e a
rolagem pela `escala`. Isso estava certo quando a superfície ficava em pixels. Desde o
commit `24989ab`, a view está em pontos, e a plataforma Wayland do próprio WPE
(`WPEWaylandSeat.cpp`) manda coordenadas lógicas.

Efeito previsto: na escala 1.25, os cliques caem 25% mais longe da origem da página e a
rolagem fica 25% mais rápida. A correção é tirar a multiplicação. O sinal da rolagem
(`SINAL_ROLAGEM = -1`) bate com o do WPE, que inverte o eixo do Wayland.

## 4. Matriz de paridade

Legenda: **Pronto** · **Parcial** · **Pendente** · **Em aberto** (lacuna da API ou
depende de teste manual).

### 4.1 Navegação, abas e janelas

| Recurso (Jangada atual) | `jangada-wpe` | Onde / observação |
|---|---|---|
| Carregar, voltar, avançar, recarregar, parar | **Pronto** | `PaginaWeb` em `wpe/aba.rs` |
| Recarregar sem cache (Ctrl+Shift+R) | **Parcial** | `recarregar_tudo` existe; sem atalho em `wpe/main.rs` |
| Barra: sugestões, favoritos, histórico, buscas recentes, buscador configurável | **Pendente** | `main.rs::sugestoes_para`, `endereco`; a do WPE é mínima |
| Várias abas (Ctrl+T/W/Tab, fixar, reabrir, ordem, faixa) | **Pendente** | `AbaWpe` única. O `Gpu` já aceita várias subsuperfícies (`nova_pagina` → id), mas não esconde nem troca |
| Várias janelas / janela privada (Ctrl+Shift+N) | **Pendente** | `Motor::new(None)` já cria sessão efêmera; falta UI e várias `WaylandWindow` |
| Título e progresso na interface | **Parcial** | O `Estado` recebe os dois; a janela não mostra título nem barra de progresso |
| Favicon | **Pendente** | O WPE não tem `favicon` na `WebView`; vai por `page-icons` / `WebsiteDataManager` |
| Zoom (Ctrl +/−/0) | **Pendente** | `definir_zoom` existe; agora não conflita mais com a escala |
| Escala da tela (inclusive fracionária) | **Pronto** | `scale_changed`; conferida só em 1.25 |
| Diálogos JS (alert, confirm, prompt) | **Pendente** | `connect_script_dialog` existe na crate |
| Permissões (câmera, microfone, localização, notificação, pointer lock) | **Pendente** | `connect_permission_request` / `query_permission_state` |
| Pop-ups / `window.open` / nova aba por clique do meio | **Pendente** / **Em aberto** | `connect_create` exige devolver uma `WebView` (não dá para recusar sem ffi); `decide-policy` não ligado |
| Menu de contexto | **Pendente** | `connect_context_menu` + `HitTestResult` iguais; o menu é do glove-ui |
| Lista do `<select>` | **Pendente** | O WPE entrega por `connect_show_option_menu`, o app desenha; a Jangada não liga |
| Escolher arquivo para upload | **Pendente** | `connect_run_file_chooser`; o glove-ui tem `FileBrowser` |
| Buscar na página (Ctrl+F) | **Pendente** | `FindController` igual |
| Tela cheia (vídeo, F11) | **Pendente** | O `WPEToplevel` base não implementa `set_fullscreen`; precisa de subclasse + `xdg_toplevel.set_fullscreen` do glove-ui |
| Notificações da página | **Pendente** | `connect_show_notification` |
| Processo da página caiu (recuperar) | **Pendente** | `connect_web_process_terminated` |
| Código-fonte (Ctrl+U) | **Pendente** | `main_resource().data()` igual |
| Ferramentas do desenvolvedor (Ctrl+Shift+I) | **Em aberto** | Sem `WebInspector` no WPE; hoje só o inspetor remoto (`WEBKIT_INSPECTOR_HTTP_SERVER`) |
| Imprimir / salvar PDF (Ctrl+P) | **Em aberto** | Não existe `PrintOperation` no WPE |
| Buffer recusado pela GPU durante o uso | **Em aberto** | `failed` devolve o buffer e avisa no log; não troca para SHM (o processo escolhe ao nascer) e nunca foi exercitado |

### 4.2 Ponte JS ↔ Jangada e extensões

| Recurso | `jangada-wpe` | Observação |
|---|---|---|
| `extensoes.rs` (manifesto, instalação, armazenamento) | **Pendente** (portável) | Não depende do motor; falta só entrar no binário |
| Scripts por mundo, mensagens (`UserContentManager`, `register_script_message_handler`) | **Pendente** | API igual na crate `wpe-webkit` |
| Esquema `jangada-extension://` (`register_uri_scheme`, seguro e com CORS) | **Pendente** | `WebContext` existe no WPE |
| `ponte.rs` (respostas às extensões) | **Pendente** | `Origem { view: webkit6::WebView }`: precisa ficar genérico ou ganhar versão WPE |
| Pop-up das extensões (`janelinha`) | **Pendente** | Hoje é uma `WebView` numa janelinha GTK; no WPE pede outra `WPEView` numa `xdg_popup` com subsuperfície própria |
| `set_cors_allowlist`, `evaluate_javascript` no mundo da extensão | **Pendente** | API igual |

### 4.3 Privacidade, dados e mídia

| Recurso | `jangada-wpe` | Observação |
|---|---|---|
| Sessão persistente, cookies em SQLite, ITP desligado | **Pronto** | `wpe/aba.rs::Motor::new` |
| Política de cookies de terceiros (`aplicar_cookies`) | **Pendente** | `CookieAcceptPolicy` igual |
| Escudos (`escudos.rs`: `UserContentFilterStore`, filtros por site) | **Pendente** | Tipos iguais no `wpe-webkit`; o módulo usa `webkit6` |
| Modo escuro (`UserStyleSheet`), "não rastrear", cor de fundo | **Pendente** | API igual; `set_background_color` usa `wpe_webkit::Color` |
| Senhas: autopreenchimento + `chaveiro.rs` (Secret Service) | **Pendente** | `chaveiro` independe do motor; o preenchimento usa `evaluate_javascript` |
| Downloads (lista, destino, cancelar, tentar de novo) | **Pendente** | `NetworkSession::connect_download_started` / `Download` iguais |
| Torrent (`torrent.rs`) + `magnet:` | **Pendente** | O módulo independe do motor; falta o desvio no `decide-policy` |
| Soltar arquivos na página (`arquivos.rs`) | **Pendente** | Hoje é `gtk::DropTarget`; no WPE seria o arrastar do glove-ui (`wl_data_device`) + o mesmo JS |
| Importar dados (`importar.rs`; cookies via `soup::Cookie`) | **Pendente** | Precisa do crate `soup3` + `CookieManager::add_cookie` |
| Ajustes e página inicial (`ajustes.rs`, `inicio.rs`) | **Pendente** (portáveis) | Independem do motor |
| Apagar dados de navegação | **Pendente** | `WebsiteDataManager::clear` igual |
| Copiar imagem | **Pendente** | Hoje via `gdk::Texture`; precisa de outro caminho até a área de transferência |
| Área de transferência da página (Ctrl+C/V dentro do site) | **Pendente** / **Em aberto** | A `GloveDisplay` não implementa `get_clipboard`; o atalho chega à página, mas não deve sair dela para o sistema (não testado) |
| Áudio, vídeo, WebRTC, MSE, EME | **Em aberto** | Ajustes ligados; GStreamer presente; nada testado |
| Corretor ortográfico (pt_BR, en_US) | **Pendente** | Conferir se o WPE do pacote tem o enchant |

### 4.4 Interface e composição com o glove-ui

| Item | Estado | Observação |
|---|---|---|
| O que o glove-ui desenha sobre a área da página | **Parcial** | Fica embaixo da subsuperfície. O erro de carregamento já vai numa faixa fora dela (Fase 0); listas e menus (superfícies próprias) ficam por cima |
| Redimensionar | **Parcial** | O quadro antigo aparece esticado até chegar o novo; não testado com a mão |
| Cursores | **Parcial** | Só "pointer"/"text" → `Hand`/`Text`; o resto vira seta (o glove-ui não tem mais formas) |
| Entrada | **Parcial** | O defeito de escala da seção 3. Tecla apertada e solta no mesmo quadro, sem keycode; sem toque, sem IME (`GloveIme` vazio); acentos dependem do texto composto pelo glove-ui |
| Janela ativa | **Pendente** | `ToplevelState::ACTIVE` fixo, não segue o foco |
| Imagem pela GPU na tela | **Em aberto** | Sem `screencopy` no Glove; só um olho confere cores, nitidez e alinhamento |

### 4.5 Desempenho, build e pacotes

| Item | Estado | Observação |
|---|---|---|
| CPU com animação simples | **Pronto** (medido) | 23% de um núcleo: 7% Jangada, 16% `WPEWebProcess` |
| CPU em página real (rolar YouTube, notícias) | **Em aberto** | Não medido |
| A GLib na batida de 8 ms | **Parcial** | Custa ~7% com a página animando; o certo é a GLib entrar no laço do glove-ui (doc 3.3) |
| Build release do `jangada-wpe` medido | **Pendente** | As medidas foram em build de depuração |
| Flags do WPE no pacote Slackware | **Parcial** | `ENABLE_WPE_LEGACY_API=OFF` já feito; falta `-DBWRAP_EXECUTABLE=/usr/bin/bwrap` (hoje há um link `/usr/local/bin/bwrap` de contorno) |
| `preparar.sh`, `ci/*.sh`, `.github/workflows/*`, `debian/control`, `empacotar-*.sh` | **Pendente** | Nenhum cita o WPE; todos exigem WebKitGTK 6.0 + GTK 4 |
| `ci/motor-slackware.sh` para o WPE | **Pendente** | Descrito no doc (1.5), não feito |
| Submódulo no GitHub | **Parcial** | Só a branch `-glove-ui-fork` clona; falta PR para `fabioaacarneiro/glove-ui` ou decidir o fork |

## 5. Plano de conclusão

**Fase 0: destravar o que já existe** (curta)
- **O que fazer:**
  - corrigir a escala em `src/wpe/entrada.rs`;
  - mostrar o erro de carregamento fora da área da página (na barra) ou tirar a
    subsuperfície enquanto há erro;
  - recompilar o WPE com `-DBWRAP_EXECUTABLE`;
  - decidir o caminho do submódulo (PR upstream ou fork).
- **Critério de pronto:** com `JANGADA_WPE_DEBUG=1` numa página real:
  - clique em link, campo de texto, rolagem no sentido e na velocidade certos;
  - Ctrl+A/C/V dentro do campo;
  - acentos;
  - Alt+←/→;
  - cursor de mãozinha;
  - imagem nítida e sem cores trocadas.
- **Riscos:** precisa de alguém na sessão Wayland.

**Fase 1: o motor WPE com a mesma superfície do `motor.rs`**
- **O que fazer:** criar `src/motor_wpe.rs` espelhando `motor.rs`, com:
  - sinais: diálogos, permissões, `create`/`decide-policy`, menu de contexto,
    `show-option-menu`, `run-file-chooser`, tela cheia, notificações, processo caído,
    busca, downloads;
  - `UserContentManager`, mundos, esquema `jangada-extension://`, filtros, folha escura.
  - Depois, passar as ~57 chamadas `motor::*` do `main.rs` para o `PaginaWeb` e para
    funções comuns.
- **Critério de pronto:** o `main.rs` compila com os dois motores escolhidos pela feature,
  sem `webkit6` fora do `motor.rs`.
- **Riscos:**
  - `connect_create` sem recusa (contornar com `decide-policy`/ffi);
  - `<select>` e escolha de arquivo precisam de UI própria;
  - favicon por outra API.

**Fase 2: a janela do navegador inteira no WPE**
- **O que fazer:**
  - o `main.rs` no glove-ui Wayland (sem `NativeHost`);
  - várias abas: uma subsuperfície por aba, escondendo as de trás com `attach(None)`;
  - várias janelas e janela privada;
  - pop-up das extensões numa `xdg_popup` com `WPEView` própria;
  - soltar arquivos pelo `wl_data_device`;
  - `ponte.rs` e `escudos.rs` sem `webkit6`.
- **Critério de pronto:** os recursos das tabelas 4.1 a 4.3 marcados como Pronto, exceto
  as lacunas da Fase 4; e o `cargo test` dos dois binários passando.
- **Riscos:**
  - **glove-ui:** a ordem e o recorte das subsuperfícies com os desenhos por cima;
  - **WPE:** a área de transferência da página (`WPEClipboard` ↔ `wl_data_device`).

**Fase 3: entrada e laço de eventos completos** (glove-ui)
- **O que fazer:**
  - um gancho de entrada crua no `ui/` (tecla apertada e solta com keycode/keysym,
    repetição, `axis_source`, toque);
  - IME por `zwp_text_input_v3` no `GloveIme`;
  - o estado ativo da janela seguindo o foco;
  - a GLib integrada ao calloop no lugar da batida.
- **Critério de pronto:**
  - jogos e editores web recebem keydown/keyup corretos;
  - CJK e acentos compostos funcionam;
  - CPU perto de 0% com a página parada.
- **Riscos:** o Glove precisa oferecer `zwp_text_input_v3` (conferir com `wayland-info`).

**Fase 4: lacunas do WPE**
- **O que fazer:**
  - **Imprimir/PDF:** gerar PDF pela página, com `window.print()` interceptado +
    renderização própria, ou uma ferramenta externa.
  - **Ferramentas do desenvolvedor:** o inspetor remoto aberto numa aba.
  - **Copiar imagem:** por pixels.
- **Critério de pronto:** Ctrl+P e Ctrl+Shift+I fazem algo útil e documentado.
- **Riscos:** sem API equivalente no WPE 2.54.

**Fase 5: desempenho**
- **O que fazer:**
  - medir em build release, em páginas reais (rolagem, vídeo 1080p, WebRTC);
  - testar o `WPEScreen` com a taxa real da tela;
  - sincronização explícita quando o Glove tiver `wp_linux_drm_syncobj_v1`;
  - exercitar o `failed` do DMA-BUF.
- **Critério de pronto:** rolagem a 60 quadros/s e CPU abaixo da do WebKitGTK nas mesmas
  páginas.
- **Riscos:** driver/compositor; tamanho do vídeo com subsuperfícies.

**Fase 6: build e pacotes**
- **O que fazer:**
  - `preparar.sh`, `ci/*`, `ci/motor-slackware.sh` com `-DPORT=WPE` e as flags certas;
  - workflows e dependências dos pacotes (`wpewebkit`, `libwpewebkit-2.0-1`);
  - trocar o binário principal quando a paridade fechar.
- **Critério de pronto:** um pacote instalável em cada distribuição que roda o
  `jangada-wpe` como `jangada`.
- **Riscos:**
  - o WPE 2.54 empacotado nas distribuições (versão e Platform API ligada);
  - o caminho do `bwrap` no pacote.
