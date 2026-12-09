# Jangada → WPE WebKit: progresso e lacunas para a paridade

Relatório da branch `jangada-WPEWebKit` (antes `port/wpe-webkit-glove-ui-fork`), atualizado em 4 de dezembro de 2026
depois das fases 0 a 6, dos testes com a tela (7.1 a 7.6), da auditoria do código (7.12),
da sincronização do glove-ui com o upstream (7.13) e do redimensionamento da janela (7.14). Complementa o
`docs/PORTE-WPE.md`. A auditoria original (antes das fases) está no histórico do Git, no
commit `0dc52f1`. Para compilar e rodar o porte (o WPE WebKit, as dependências, os
comandos, as variáveis de ambiente e as armadilhas): `docs/COMPILAR-WPE.md`.

Todo o trabalho segue a **Regra Manteiga** (`docs/PORTE-WPE.md`, seção 0): fluidez
contínua, integridade visual, falha determinística e higiene de recursos, cada mudança
comprovada por medida, inspeção do ciclo de vida ou teste.

O resumo:
- **Pronto:** o navegador inteiro compila e abre no WPE (`--no-default-features
  --features motor-wpe`): abas, janela privada, extensões, escudos, downloads, senhas,
  diálogos, permissões, menu de contexto, tela cheia, imprimir/PDF. A página aparece pela
  GPU (DMA-BUF) e a GLib gira dentro do laço do glove-ui.
- **Conferido no Glove de verdade:** a página pela GPU (debug e release), o clique
  esquerdo virando `click`, o menu de contexto e as ações dele, a barra de menus sem
  `GLOVE_MENU_SOCKET`, a janelinha das extensões com os cliques dentro dela (7.7) e a
  rolagem rápida nos comentários do YouTube (medida: o WPE gasta menos CPU e memória que
  o WebKitGTK). Conferidos sem tela (compositor headless, mouse virtual): os cliques no
  player do YouTube, copiar num iframe
  de outro site, o PDF de página longa e o recuo do buffer recusado.
- **O ritmo dos quadros** segue o compositor (`WPEScreenSyncObserver`, 7.8), e não mais o
  temporizador fixo de 60 Hz do WebKit: sem tela, a 144 Hz, 149 quadros/s contra 60.
- **Trocar de aba** mostra a aba na hora, sem a página transparente (7.9). Conferido no
  Glove de verdade em 2/12, com o glove-ui 0.2.101 e a janela pintada pela placa (7.13).
- **CI do motor WPE:** `.github/workflows/wpe.yml` compila, testa e confere a WPE Platform
  nas distribuições; o pacote do Slackware com o motor WPE foi conferido aqui (7.11).
- **Auditoria do código do porte** (7.12): quatro defeitos corrigidos, cada um com teste:
  - o mouse entre a aba e a janelinha (a saída e o soltar);
  - o primeiro quadro retido sem prazo no laço da GLib;
  - o `wl_buffer` de uma aba fechada;
  - o ritmo depois da volta do relógio do compositor.

  O clippy do WPE caiu de 58 para 44 avisos, nenhum nos arquivos do porte.
- **O glove-ui no 0.2.101** (7.13): os 6 commits do porte foram rebaseados sobre os 17
  novos do `fabioaacarneiro/glove-ui`. Com a janela pintada pela placa, a página continua
  aparecendo pelo buraco (conferido sem tela). O Fabio mesclou o PR (#3), e o submódulo
  passou a apontar para o `main` dele.
- **Validado na sessão do Glove** (2/12, 7.14):
  - a troca de abas sem área transparente;
  - a seleção arrastando, copiar e colar;
  - acentos e cedilha;
  - Ctrl+clique (aba nova) e Shift+clique;
  - a tela cheia pelo botão do vídeo do YouTube, e a saída com Esc;
  - o vídeo em Full HD (1080p).
- **O redimensionamento da janela** (7.14, 7.15): no WPE a janela não tinha por onde ser
  redimensionada. A correção é uma faixa de redimensionar nas bordas, no glove-ui, conferida
  no Glove em 2/12. O Fabio a mesclou (PR #4), e o submódulo voltou ao `main` dele, no
  0.2.105 (7.20). O arrasto
  parecia "elástico": o quadro de antes era esticado até o tamanho novo. Agora ele fica no
  tamanho dele (7.15), o que o Glove confirmou. A alça de redimensionar do canto voltou no
  WPE (7.16). O vídeo do YouTube que parava ao avançar ("Something went wrong") era o
  atestado do BotGuard negado: a página não via mouse; corrigido (7.18). A página que
  congelava no último quadro depois de um minuto redimensionando era o processo dela sem
  descritores: o driver da NVIDIA deixa cercas de GPU abertas a cada redimensionamento, e
  a sessão do Glove dá 1024. A Jangada sobe o limite para o rígido (4096 lá), destrava o
  compositor do motor quando ele não manda o quadro do tamanho novo e, se o processo
  esgotar mesmo assim, o encerra: a aba vai para "A página parou de responder" e Tentar de
  Novo a recarrega (7.19).
- **A fluidez em páginas pesadas** (7.21): a auditoria dos rasgos (a cerca, os buffers, o
  SHM) não achou defeito, e a rolagem de uma página com 13 mil elementos manteve 58
  quadros/s. A roda do mouse andava aos trancos (ia como pixels precisos, sem a animação do
  WebKit: 49% dos quadros parados); agora vai em degraus, como no WPE, e anda a cada quadro.
- **O último degrau do recuo do DMA-BUF** (7.22): na terceira recusa, pela CPU; se a CPU
  não lê o buffer (a NVIDIA), a página para com o aviso de abrir com `JANGADA_WPE_SHM=1` ou
  `JANGADA_NO_GPU=1`, em vez de tentar ler uns 1100 quadros por segundo em branco.
- **O WebRTC** (7.23, 7.24): ligado no WPE desta máquina e conferido (vídeo e canal de
  dados entre duas conexões, nos dois motores). Desde o 7.25, ligado também no motor do
  pacote (`ci/motor-slackware.sh`): o ICE pela libnice do Slackware, e a libsrtp2 com o
  plugin `srtp` junto no motor (`ci/srtp-motor.sh`).
- **A auditoria de todo o código** (7.26), sob a Regra Manteiga: cada aba fechada deixava
  a página inteira viva (os dois motores; no WPE, com um DMA-BUF a mais por aba). Agora o
  `WebView` e a `GloveView` são finalizados ao fechar, e 40 abas abertas e fechadas não
  mudam os descritores nem a memória. Também: as travas do torrent e dos escudos não
  derrubam mais a janela depois de um pânico, e o laço da GLib solta o contexto se a
  thread dele não nasce.
- **O flick nas miniaturas dos relacionados do YouTube** (7.27), visto num vídeo gravado
  no Glove: duas miniaturas da faixa lateral apareciam e sumiam a cada quadro, por quase
  três segundos. A causa provável é o redesenho parcial do WebKit 2.54: cada buffer só
  redesenha o que mudou desde a última vez que foi usado, e uma mudança cujo dano escapou
  ficou de fora de um dos dois buffers que revezavam. No WPE, cada quadro agora redesenha
  o buffer inteiro, sem custo medido. Conferido no Glove em 7/12: nenhum flick em 67 s
  de gravação.
- **Falta:**
  - o arrasto ainda não é suave no Glove, e o vídeo do YouTube fica preto depois de muitos
    redimensionamentos (7.16): a placa de 2 GB enche com o cache de GPU do WebKit, e a
    mesma mensagem pode ter sido o atestado (7.18);
  - o vazamento das cercas de GPU no redimensionamento (7.19) é do driver da NVIDIA 580
    com o WebKit 2.54 (o WebKitGTK vaza igual): falta o relato a eles. As medidas, o
    programa de teste e o rascunho do relato estão em `DRIVER-NVIDIA.md`;
  - o `<select>`, enviar arquivo e soltar arquivos na página;
  - o ritmo dos quadros numa tela de mais de 60 Hz;
  - os pacotes;
  - os bloqueios externos: o IME e a sincronização explícita no Glove, e o inspetor com o
    sandbox.

  A lista inteira está em "O que falta para trocar o motor padrão".
- **O motor padrão continua o WebKitGTK.** O WPE é opção de build
  (`JANGADA_MOTOR_TIPO=wpe`).

As seções das fases (0.1 a 6.1) descrevem cada fase como ela foi feita: `src/wpe/main.rs`
e `src/wpe/aba.rs`, citados na Fase 0, saíram na Fase 1, quando o `jangada` inteiro
passou a rodar no WPE.

## Andamento das fases

| Fase | Estado | Commit |
|---|---|---|
| 0: destravar | **Feita**; a página pela GPU conferida no Glove (7.3, 7.5) | `4ce948f` (ver 0.1) |
| 1: o motor WPE com a superfície do `motor.rs` | **Feita** (o navegador inteiro compila e abre no WPE) | `5e7106d` (ver 1.1) |
| 2: a janela do navegador inteira no WPE | **Feita**; menus, menu de contexto e janelinha conferidos (7.2, 7.3, 7.5); o resto falta com a mão | `9340c67` (ver 2.1) |
| 3: entrada e laço de eventos | **Feita**, menos IME e toque (o Glove não oferece) | `6dddf73` (ver 3.1) |
| 4: lacunas do WPE | **Feita**: imprimir/PDF e copiar imagem; inspetor parcial (o sandbox) | `7c07586` (ver 4.1) |
| 5: desempenho | **Parcial**: release medido na carga, na animação e no YouTube (sem tela); o erro GBM e a CPU no YouTube resolvidos (5.2); a rolagem no YouTube medida (7.6); vídeo 1080p e WebRTC com a tela ainda não | `8ff154d`, `e1bf470` (ver 5.1 e 5.2) |
| 6: build e pacotes | **Feita** como opção (`JANGADA_MOTOR_TIPO=wpe`); o padrão continua o WebKitGTK | `9e8178e` (ver 6.1) |

### 0.1 Fase 0
- `src/wpe/entrada.rs`: sem a escala (coordenadas e rolagem em pontos, como a plataforma
  Wayland do WPE); a conversão ficou em `na_pagina` e `rolagem`, com testes.
- `src/wpe/main.rs`: o erro de carregamento vai numa faixa entre a barra e a página (a
  página desce 26 pt), fora da subsuperfície. `src/wpe/aba.rs`: a página de erro do
  próprio WebKit (que carrega com o endereço que falhou) não apaga mais o aviso.
  Conferido rodando: `https://nao-existe.invalid` → área 1100×694 pt pela GPU.
- `-DBWRAP_EXECUTABLE=/usr/bin/bwrap`: registrado aqui e no `docs/PORTE-WPE.md`; entra
  no `ci/motor-slackware.sh` na Fase 6. Recompilar o pacote do sistema fica com quem
  mantém a máquina. **Resolvido** em 1º/12: o pacote do sistema foi recompilado e
  instalado, e a biblioteca grava `/usr/bin/bwrap`.
- Submódulo: alinhado nesta branch (`darkstarfire/glove-ui`, `jangada/wpe-dmabuf`; desde 2/12, o `main` do `fabioaacarneiro/glove-ui`, 7.13).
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
- (Os dois itens acima foram substituídos pelo PDF vetorial do motor remendado: 7.29.)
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
  rolagem em página real, vídeo 1080p (o WebRTC saiu da lista: fica fora do motor do
  pacote, 7.23).
- `WPEScreen`: a tela daqui é 1920×1080 a 59,999 Hz; sem tela declarada o WebKit usa o
  temporizador de 60 Hz, a mesma taxa. O ganho de verdade seria um `WPEScreenSyncObserver`
  no ritmo do `frame` do compositor (sem ele, o `WPEScreen` só repetiria os 60 Hz): fica
  para depois. (Feito na 7.8.)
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

### 7.1 A auditoria de 1º/12 e as correções antes da tela
Uma auditoria do código depois do merge do `master` achou, antes de qualquer teste com a
tela acesa:

| Achado | Estado | O que mudou |
|---|---|---|
| A GLib não acordava para uma fonte (`timeout_add_local`, `idle_add_local`, `spawn_local`) que a thread principal anexa fora do despacho dela: o `poll` ficava no prazo antigo, às vezes infinito. Provado com um teste em C na GLib 2.90.2 (3 s parado; com `g_main_context_wakeup`, na hora). O `g_source_set_ready_time` do WebKit acorda sozinho | **Corrigido** | `LacoGlib::marcar` em todo quadro, tecla e socket da janela; `LacoGlib::acordar_se_preciso` no fim de cada rodada (`events_dispatched`) chama o `wakeup`. Uma volta a mais por quadro, nenhuma com a janela parada. O comentário que dizia o contrário foi corrigido |
| Os eventos do mouse iam sem modificadores: o Ctrl+clique num link não abria aba nova (`com_ctrl` no `decide-policy`), e o `PointerMove` ia sem o botão segurado (arrastar para selecionar) | **Corrigido** | `src/wpe/entrada.rs`: os modificadores do teclado e `POINTER_BUTTON1/2/3` em todo evento, como o `WPEWaylandSeat`; com um botão segurado, o mouse continua com a página fora da área e o soltar chega a ela |
| O botão direito descia e subia no mesmo quadro | **Corrigido** | glove-ui: `Ui::right_released()`; o direito sobe quando é solto de verdade. `Ui::middle_released()` vale em toda a janela |
| Uma tecla apertada na página ficava presa se o teclado saísse dela; com tecla morta, a subida ia com outro keysym ("a" em vez de "á") | **Corrigido** | As teclas apertadas sobem na página quando o teclado vai para um campo, outra aba ou a janela perde o foco; a subida leva o keysym da descida |
| A rolagem do touchpad nunca avisava o fim do gesto | **Corrigido** | glove-ui: `Ui::scroll_stopped()` (`axis_stop`); a página recebe a rolagem com `is_stop` |
| Copiar lia a seleção só do documento principal | **Parcial** | Desce pelos iframes do mesmo site; num iframe de outro site, nada (precisa de uma `WPEClipboard`). Recortar apaga a seleção do momento da resposta |
| PDF de página muito longa | **Superado** (7.29) | O PDF passou a ser vetorial, do próprio motor: a página não é mais capturada em imagem |
| Comentários desatualizados (`entrada.rs`, `plataforma.rs`, o `ui.rs` do glove-ui) e o `#[allow(unused_mut)]` duplicado no `motor.rs` | **Corrigido** | |

Ficaram como estavam (baixos, sem efeito conhecido): o `wl_buffer` destruído ainda na
tela quando o motor solta o buffer ao redimensionar (pode piscar: conferir com a tela);
os formatos de todas as faixas do feedback DMA-BUF somados; a porta do inspetor
escolhida abrindo e fechando uma porta livre.

Verificado depois das correções: GTK e WPE em debug e em release sem avisos; testes GTK
34, WPE 48 (+2: a tecla solta com o keysym da descida, os botões), `glove-ui` 13 (com e
sem `gtk`). O clippy caiu de 52 para 51 avisos no GTK e de 60 para 58 no WPE (todos de
estilo); o do `glove-ui` ficou em 31.

### 7.2 O primeiro teste com a tela: o menu das extensões, os cliques e a medida
O teste com a tela acesa na sessão Wayland achou três problemas. Os três foram reproduzidos
num labwc sem tela na placa desta máquina (NVIDIA, driver 580), com um mouse virtual
(`zwlr_virtual_pointer_v1`) e capturas de tela (`zwlr_screencopy_v1`), e conferidos
depois da correção do mesmo jeito.

| Problema | Causa | Correção |
|---|---|---|
| Os botões do player do YouTube não respondiam ao clique (o Espaço e selecionar texto funcionavam) | A Jangada mandava os botões com o código do kernel (`BTN_LEFT` = 0x110); o WPE os numera 1, 2 e 3 (`WPE_BUTTON_PRIMARY`, `_MIDDLE`, `_SECONDARY`, `WPEEvent.h`). Para o WebKit, 0x110 não era o botão esquerdo: `pointerdown`, `mousedown`, `pointerup` e `mouseup` chegavam, mas o soltar nunca virava `click`, nem num `<button>` simples. Selecionar texto não depende de `click`, por isso funcionava. Já era assim antes da 7.1 | `src/wpe/entrada.rs`: os botões pela numeração do WPE; a contagem de cliques pela da `WPEView` (`wpe_view_compute_press_count`, como a plataforma Wayland do WPE). Conferido: o `click` chega ao botão e à `div` da página de teste. O direito e o do meio também passam a ser reconhecidos |
| Escolher um item no menu das extensões (a peça) só fechava o menu | Um clique rápido aperta e solta no mesmo quadro: o item abre a janelinha e, no mesmo quadro, a `janelinha()` via o botão apertado fora dela (ela ainda não tem lugar) e fora da âncora (a peça), e a fechava. E o clique atravessava o menu e chegava ao site embaixo dele | `src/main.rs`: o clique que abriu a janelinha não conta como clique fora dela (`popup_nova`); o painel das extensões fica com o mouse, como as sugestões da barra (`painel_rect`). Conferido com aperto e soltura no mesmo quadro: a janelinha abre, Opções abre a aba, e a página não recebe o clique |
| `ci/medir-wpe.sh https://youtube.com 20` dizia "sem quadros pela GPU", com `AR24:0x03000000004fe010` | O script só contava as linhas "GPU N quadros/s", que saem depois de 2 s seguidos de animação: o início do YouTube desenha de vez em quando (medido: 19 quadros em 20 s, intervalos de até 4 s), então não saía linha nenhuma. A medida SHM sempre dizia isso, por definição. `0x03…` é o fabricante NVIDIA (o bloco linear), não um erro: o log só sabia os nomes da Intel | `JANGADA_WPE_DEBUG=2`: uma linha por quadro entregue (GPU ou SHM) e por quadro mostrado pelo compositor. O script conta os dois na medida, separa página parada de janela sem quadros (escondida, tela apagada), resume os formatos, mostra o que o motor usou e os erros, e guarda os logs. Os modificadores saem pelo fabricante ("NVIDIA:0x4fe010") |

Medido assim (labwc sem tela na NVIDIA, 60 Hz, build de depuração, 5 a 20 s):

| página | GPU | SHM |
|---|---|---|
| animação `requestAnimationFrame` | 60,8 quadros/s, todos mostrados; 14% de CPU (Jangada 4%) | 9,8 quadros/s; 116% de CPU (Jangada 109%) |
| início do YouTube | 0,9 quadros/s (a página quase parada); 16% de CPU | 0,1 quadros/s |

Um aviso para quem for medir sem tela numa sessão X11: o compositor sem tela não pode ficar
com o socket `wayland-0`, porque os programas GTK e Qt tentam primeiro ele e abririam lá,
invisíveis. O `ci/medir-wpe.sh` explica como segurar a trava do `wayland-0` antes.

### 7.3 O menu de contexto no Glove e os quadros mostrados no SHM
**Quadros mostrados no SHM.** A medida de `ci/medir-wpe.sh https://youtube.com 20`
dizia "0 mostrados pelo compositor" no SHM. Não era falha de apresentação: no caminho SHM
a página não tem superfície própria, então não existe `frame` do compositor para ela; o
quadro aparece quando a janela do glove-ui o desenha. O script só contava o `frame` da
subsuperfície (GPU). Agora `Lugar::desenhar` registra "quadro SHM na tela" ao desenhar um
quadro novo (`JANGADA_WPE_DEBUG=2`), e o script diz de onde vem a conta ("pelo
compositor" na GPU, "desenhados pela janela" no SHM). Medido sem tela: animação SHM com 50
entregues e 50 desenhados.

**Menu de contexto nos sites.** Comprovado:
- Sem tela (labwc, mouse virtual, um Glove falso no `GLOVE_MENU_SOCKET`): o clique direito
  chega à página como `WPE_BUTTON_SECONDARY`, o motor emite `context-menu` (com o link,
  a imagem, a seleção), a Jangada manda `CTX … CTXEND` com os itens certos, com o clique
  lento e com o rápido (apertar e soltar no mesmo quadro), e a resposta `ACT` executa a
  ação (conferido: Abrir Link em Nova Aba abre a aba).
- No Glove de verdade: o compositor desenha o menu quando recebe o `CTX` daquela janela
  (mandado à mão pelo socket de menus, com o PID da Jangada).
- No Glove de verdade, com entrada real (o Glove aninhado no X11, cliques pelo XTEST só
  na janela dele) e o binário de depois da 7.2: o clique direito num link da página de
  teste e no "Home" do YouTube abre o menu do Glove com os itens certos, de novo no
  segundo clique, e "Abrir Link em Nova Aba" (`ACT ctx-link-aba`) abre a aba. O teste
  em que o menu não apareceu não se repetiu; a causa dele não ficou provada.
- **Defeito achado e corrigido:** com o menu aberto, o Glove fica com o soltar do botão
  direito, e a página nunca o recebia: os eventos seguintes chegavam com o direito
  apertado (`buttons` 2, e 3 num clique esquerdo). Agora, quando o menu vai para o Glove,
  a Jangada tira o direito dos botões segurados (`Entrada::esquecer_direito`). Conferido
  no Glove: depois do menu, o clique esquerdo chega com `buttons` 1 e vira `click`.
- Do lado do Glove (anotado, não corrigido aqui): um menu de contexto pedido por um app
  continua aberto depois de o app fechar.

Com `JANGADA_WPE_DEBUG=1`, cada etapa vai para o terminal ("botão direito na página", "o
motor pediu", "N itens pedidos ao Glove" ou "sem o Glove"): se o menu faltar de novo, o
log diz onde o caminho parou.

### 7.4 As três lacunas: copiar em iframe de outro site, PDF de página longa e o buffer recusado
Conferido sem tela (labwc na NVIDIA, mouse virtual, um Glove falso para o menu).

**Copiar e recortar em qualquer frame.** O motor não tinha onde pôr o que copia: a
`GloveDisplay` não dava uma `WPEClipboard` (`get_clipboard`), então a Jangada lia a seleção
por JavaScript, que não entra num iframe de outro site. Agora a display dá a
`WPEClipboard` comum (`plataforma::area_de_transferencia`); quando o motor a muda
(`change-count`), o texto vai para a área de transferência do glove-ui. Copiar e Recortar
(Ctrl+C/X, o menu) são os comandos do próprio motor (`execute_editing_command`), que valem
no frame em foco, num campo ou num texto rico; o `execCommand('copy')` e o
`navigator.clipboard` da página também chegam ao sistema. O menu de contexto mostra
Copiar quando o motor diz que há seleção (`Contexto::tem_selecao`), mesmo sem o script
ler o texto. Conferido: uma palavra num iframe `data:` copiada e colada numa `textarea`
(pela área de transferência do compositor), e o texto do documento principal também.

**PDF de página longa.** O WPE não tem `WebKitPrintOperation` (a `libWPEWebKit` só exporta
`webkit_settings_*_print_backgrounds`), então o PDF continua sendo imagem. O `pdf.rs`
virou um montador que recebe a página em faixas e fecha cada folha A4 assim que enche.
Uma página de até 64 MB de pixels sai de uma captura só (como antes, sem a cópia extra
dos bytes); uma maior sai tela por tela: a página rola, só a parte nova de cada tela entra,
os elementos `fixed`/`sticky` aparecem só na primeira, e no fim a página volta para onde
estava (até 400 telas). A compressão roda numa thread à parte. Medido numa página de
60 000 px: memória de pico de 630 MB para 130 MB, o mesmo PDF byte a byte (38 folhas), uns
12 s; com um cabeçalho fixo, ele sai só na primeira folha e o conteúdo segue sem buraco.

**Buffer DMA-BUF recusado pelo compositor.** Antes o buffer voltava ao motor e a página
sumia de vez. Agora o formato e modificador recusado sai da lista e a janela do motor dá os
que sobram às páginas (`GloveToplevel::get_preferred_buffer_formats`, porque a
`WPEDisplay` guarda os dela para sempre; `preferred_buffer_formats_changed`): o motor
refaz os buffers com o próximo e continua pela GPU. Uma página parada recebe um quadro
novo (um pixel a menos de altura, desfeito no quadro seguinte). Na terceira recusa, tudo
vai pela CPU: a janela lê os pixels do motor (`import_to_pixels`) e os desenha. Conferido
com `JANGADA_WPE_RECUSAR_DMABUF=1` (o compositor de mentira recusa o primeiro formato):
`XR24:NVIDIA:0xcdb014` recusado, o motor passa para `0x4fe014`, a página volta pela GPU
e o clique funciona. Limite: na NVIDIA o driver não mapeia para a CPU um buffer
ladrilhado (`gbm_bo_map failed`), então o último degrau deixa a página sem quadro (o log
diz para abrir com `JANGADA_WPE_SHM=1`; desde o 7.22 a página para e mostra o aviso, sem
tentar de novo a cada quadro); num driver Mesa o mapeamento existe, mas não foi
conferido aqui. Pedir buffers lineares (`BufferFormatUsage::Mapping`) não serve na NVIDIA:
o GBM dela recusa criá-los (`Invalid argument`).

### 7.5 A tela cinza do release e a barra de menus vazia
**A tela cinza era o motor GTK, não o WPE.** `cargo build --release` monta o motor padrão
(WebKitGTK) em `target/release/jangada`; o release do WPE fica em
`target/wpe/release/jangada` (`--target-dir target/wpe`, para não sobrescrever o do GTK).
Conferido: o release do WPE mostra a página, pela GPU, sem tela e no Glove. A cinza vinha
do release do GTK, e de um defeito da Jangada: o `main()` punha
`/usr/lib/jangada/motor/lib` (o motor que o pacote leva) no `LD_LIBRARY_PATH` sempre que a
pasta existia. Um binário compilado aqui carrega o WebKitGTK do sistema, mas os processos
do motor (página, rede) herdavam a variável e carregavam o do pacote, outra build: os dois
lados não se entendiam (`Received invalid message: 'NetworkProcess_IsGrandfatheredReply'`,
centenas de vezes) e a página nunca chegava (visto em `/proc/<pid>/maps`: a Jangada com
`/usr/lib64/libwebkitgtk-6.0.so`, os processos do motor com
`/usr/lib/jangada/motor/lib/libwebkitgtk-6.0.so`). Agora a pasta só entra quando o próprio
processo carregou o motor dela (`motor_do_pacote`, lido de `/proc/self/maps`), com teste.
Conferido: o release do GTK mostra a página, sem nenhum `invalid message`. O pacote do WPE
não é afetado (a pasta só tem o WebKitGTK).

**A barra de menus vazia era a falta de `GLOVE_MENU_SOCKET`.** O Glove só passa a variável
aos programas que ele abre (o terminal dele); aberta de outro terminal, com só o
`WAYLAND_DISPLAY` do Glove, a Jangada não achava o socket dos menus, e a barra mostrava só
"Jangada" e "Janela" (conferido no Glove). O glove-ui agora acha o socket pelo nome que o
Glove dá a ele, `$XDG_RUNTIME_DIR/glove-menus-<WAYLAND_DISPLAY>` (`glove_menu_socket()`,
nos dois backends, nos menus de contexto e no `COPIAR`), com teste. Conferido no Glove, sem
a variável: a barra mostra Arquivo, Editar, Visualizar, Downloads, Histórico, Favoritos e
Extensões.

### 7.6 Rolar rápido nos comentários do YouTube
O relato era a aba congelar ao rolar rápido, para cima e para baixo, nos comentários de
um vídeo. Testado sem tela (rajadas de 300 a 2 000 eventos de roda e 1 500 de touchpad) e
no Glove de verdade (cliques de roda pelo X11, também com o uBlockTube do perfil da
pessoa): a aba não congelou. Na sessão do Glove, com a pessoa rolando com o mouse, ela
"segurava" e voltava, com o `WPEWebProcess` subindo a uns 40% e a 1,3–1,5 GB.

O que o log quadro a quadro (`JANGADA_WPE_DEBUG=2`) dessa sessão mostrou: os 11 201
quadros que o motor entregou foram todos mostrados pelo Glove, no máximo 69 ms depois; as
seguradas são intervalos de até 4,2 s em que o motor não entregou quadro, com o processo
da página ocupado (sem "não responde"). Ou seja, não é a Jangada nem o compositor: é a
thread principal da página (o YouTube montando comentários). A rolagem assíncrona do
WebKit está ligada no WPE do sistema (`ENABLE_ASYNC_SCROLLING`), mas onde a página tem
ouvintes de roda que não são passivos a rolagem espera pela thread principal.

Medido sem tela, a mesma rajada de 900 eventos nos comentários (build de depuração):

| | CPU do processo da página | quadros/s | maior pausa | memória |
|---|---|---|---|---|
| escudos + uBlockTube | 105% | 45 | 32 ms | 1 073 MB |
| sem escudos, com uBlockTube | 96% | 45 | 35 ms | 952 MB |
| escudos, sem extensão | 94% | 44 | 31 ms | 969 MB |
| sem escudos nem extensão | 97% | 46 | 25 ms | 881 MB |

Os escudos (as regras e a folha cosmética) e o uBlockTube quase não mudam o custo. E o
porte não pesa mais que o motor de hoje: em release, na mesma rajada, o WebKitGTK gastou
141–150% de CPU e 1 531–1 705 MB no processo da página; o WPE, 122–125% e 977–991 MB.
O "congelar" de antes não se repetiu com este binário (as correções de entrada e da GLib
da 7.1 e da 7.2 vieram depois do primeiro teste); se voltar, a Jangada agora avisa no
terminal quando o processo da página deixa de responder e quando volta
(`is-web-process-responsive`), com o endereço.

### 7.7 Os cliques dentro da janelinha das extensões
No Glove de verdade, a janelinha de uma extensão abria (pelo botão dela na barra ou pelo
nome no painel da peça), mas um clique numa caixa ou num botão dela não fazia nada: a
janelinha sumia e a escolha não mudava. Reproduzido no Glove com as extensões da pessoa
(numa cópia do perfil): "Desfoque ligado" no Blur de Contatos e "Desligar bloqueio" no
uBlockTube.

A causa: no WPE é a Jangada que entrega o clique à página (`Lugar::entrada`), e ela
marcava `CLIQUE_NA_PAGINA` em todo clique com uma janelinha aberta, sem ver se a página
clicada era a própria janelinha. No quadro seguinte a `janelinha()` lia a marca como um
clique na aba e fechava a janelinha (e o processo dela) antes de o soltar chegar, então a
página da extensão nunca recebia o `click`. No WebKitGTK a marca vem de um controlador
posto só nas abas, por isso o defeito era só do WPE. Os testes sem tela da 7.2 abriam a
janelinha e as Opções, mas não clicavam dentro dela.

A correção: só um clique noutra página (a aba) fecha a janelinha
(`motor_wpe::fecha_a_janelinha`, com teste). Conferido no Glove com o release do WPE: a
caixa do Blur marca e desmarca com a janelinha aberta, o botão do uBlockTube alterna entre
ligar e desligar, a janelinha aberta pelo painel da peça também recebe o clique, e um
clique na página continua fechando a janelinha.

### 7.8 O ritmo dos quadros pelo compositor (`WPEScreenSyncObserver`)
**Antes:** a janela do motor não dava tela (`wpe_toplevel_get_screen` vazio), então o
WebKit desenhava a página (`requestAnimationFrame`, animações, rolagem) num temporizador
fixo de 60 Hz (`DisplayVBlankMonitorTimer`), fora do ritmo e da fase da tela. Numa tela de
144 Hz a página ficava em 60 quadros/s.

**O que a API do WPE 2.54.3 oferece** (conferido nos cabeçalhos, nos símbolos da
`libWPEWebKit-2.0` e no código do WebKit 2.54.3):
- `WPEScreen` é abstrata. O motor pede a tela à janela (`get_screen` da `WPEToplevel`),
  e a lista de telas à display (`get_n_screens`/`get_screen`, que o `ScreenManager` do
  WebKit lê da display primária).
- O observador vem de `get_sync_observer` da tela. A `WPEScreen` do WPE já traz um, o do
  vblank da placa (`WPEScreenSyncObserverDRM`, com `drmWaitVBlank` numa thread), mas só
  quando acha a saída da placa pelo tamanho físico da tela.
- `WPEScreenSyncObserver` é derivável: a subclasse implementa `start`/`stop` e chama o
  `sync` da base de qualquer thread a cada vblank. O `DisplayVBlankMonitorWPE` do WebKit
  põe nele um callback (`add_callback`) enquanto a página anima, e o tira quando ela para.
  Sem observador, ele avisa ("falling back to timer") e usa o temporizador.
- A crate `wpe-platform` 2.54.3 tem `Screen` e `ScreenSyncObserver`, mas não a subclasse
  delas. A Jangada liga as vfuncs pelo `class_init`, como já fazia com a display e a
  janela do motor.

**O que a Jangada faz agora** (`src/wpe/ritmo.rs`):
- A `GloveDisplay` tem uma tela (`GloveScreen`), e a janela do motor a dá às páginas.
- A tela recebe do glove-ui o que o compositor anuncia para a saída onde a janela está:
  posição, tamanho, milímetros, escala e Hz do modo atual (`Ui::screen()`, novo no
  glove-ui).
- O observador é escolhido em três níveis:
  1. **O vblank da placa:** o da `WPEScreen` do WPE, quando o compositor diz o tamanho
     físico da tela.
  2. **O do compositor:** um `GloveSyncObserver` que, numa thread (`jangada-ritmo`), avisa
     o motor na frequência anunciada. A fase vem dos quadros que o compositor mostra: a
     hora de cada `frame` da subsuperfície da página, passada para o relógio da Jangada
     pela menor diferença vista entre os dois relógios. A cada tique a correção é no
     máximo 1/8 de período, e nunca há rajada depois de um atraso.
  3. **O temporizador do WebKit:** sem observador, com `JANGADA_WPE_RITMO=temporizador`.
- A thread sai no `dispose` do observador, que espera por ela. O `stop` só a põe para
  esperar o próximo `start`.
- `JANGADA_WPE_DEBUG=1` mostra a tela do motor, o nível escolhido e quando o observador
  liga e desliga; `=2` mostra também os tiques por segundo.

**Por que o nível 2 aqui:** o Glove aninhado no X11 anuncia 60 Hz e 0×0 mm (ele não sabe a
tela de verdade), e não tem `wp_presentation`. O vblank da placa também não serve nesta
máquina: um programa de teste com `drmWaitVBlank` no `/dev/dri/card0` falhou nos dois
CRTCs, porque a NVIDIA não deixa esperar o vblank sem ser a dona da tela (que é o X).

**Medido** (build de depuração, e o release nas duas últimas linhas; a página com um `requestAnimationFrame` que move um
quadrado, labwc sem tela com o modo mudado pelo `zwlr_output_manager_v1`; o Glove estava
com a tela travada e o monitor apagado, e aí ele só devolve o `frame` de 2 em 2 s):

| Saída do compositor | Ritmo | Quadros entregues/s | Mostrados/s | Tiques/s |
|---|---|---|---|---|
| 144 Hz | observador do compositor | 149,5 | 149,2 | 152–155 |
| 144 Hz | temporizador do WebKit (`JANGADA_WPE_RITMO=temporizador`) | 59,8 | 60,0 | |
| 60 Hz | observador do compositor | 57,5 | 57,5 | 60–61 |
| 144 Hz, release | observador do compositor | 137,8 | 137,5 | 150–154 |
| 144 Hz, release | temporizador do WebKit | 58,2 | 58,2 | |

O labwc sem tela mostrou mais quadros do que os 144 Hz anunciados, então o ritmo real
dele é mais alto. O observador acompanha a fase dele até o limite de 1/8 de período por
tique (até 164 tiques/s a 144 Hz). Pelo caminho, duas tentativas não serviram:
- Encaixar o tique de uma vez no ponto da grade: dava 66 a 71 tiques/s a 60 Hz, porque o
  `frame` do próprio tique puxava o próximo para mais cedo.
- Usar a hora em que a Jangada recebe o `frame`, e não a hora que vem nele: dava 160
  tiques/s e só 80 quadros/s a 144 Hz, porque o atraso do laço da janela tremia a fase.

No Glove de verdade, com a tela acesa e antes dessas duas correções, o observador já
estava ativo a 60 Hz (o que o Glove anuncia), com 611 quadros entregues e 610 mostrados em
10 s. A versão final ainda não foi conferida lá, porque a tela travou.

Testes (`ritmo::testes`):
- o período pela frequência;
- a fase pela hora do compositor;
- os tiques na grade, com uma simulação de 3 s e atraso variável;
- a escolha do nível e o recuo;
- o observador de verdade ligando, avisando, parando e saindo;
- a tela atualizada pelo `Ui::screen()` com o mesmo observador nas consultas seguintes.

No glove-ui, `tela_pelo_modo_atual`.

### 7.9 A página transparente ao trocar de aba
Com duas abas ou mais, a aba escolhida ficava com a área da página transparente (o que
estava atrás da janela aparecia) por um tempo. Reproduzido no labwc sem tela, com duas
abas de cores diferentes (vermelha e azul), clicando na faixa de abas pelo mouse virtual
e capturando a tela de 16 em 16 ms.

**Medido antes:**
- Na primeira troca, o furo ficou preto (transparente) uns 170 ms, até o quadro novo do
  motor.
- Nas trocas seguintes entre as duas abas, ficou preto até o fim da captura (mais de
  320 ms). Ele só voltava quando algo na página mudava (o mouse passando por cima, uma
  animação).

**As causas:**
1. **O quadro jogado fora:** a aba que ia para trás tinha a subsuperfície esvaziada
   (`Gpu::esconder`, com `attach(None)`), e o último quadro voltava ao motor. Quando a aba
   voltava, ela era mapeada sem buffer nenhum. O motor não manda quadro novo de uma página
   que não mudou: ele conta que a plataforma continue mostrando o último. A janela, por
   cima, deixa um furo transparente onde a página aparece, então até a página mudar o furo
   mostrava o que estava atrás da janela.
2. **O primeiro quadro vazio:** numa aba aberta atrás, que aparece pela primeira vez, o
   primeiro quadro do motor vem vazio. Ele compõe antes de pintar os ladrilhos, e o vazio
   em XR24 é preto. Medido com a hora do sistema no log e nas capturas: a aba subiu 7 ms
   depois do clique, o primeiro quadro chegou 10 ms depois e o segundo 85 ms depois do
   primeiro. As capturas entre os dois quadros são pretas, e as depois do segundo já
   vermelhas.
3. **No caminho SHM**, a janela guardava só o último quadro da CPU, o da última aba. A
   que voltava ficava branca até o motor desenhar de novo.

**A correção** (`src/wpe/gpu.rs`, `src/motor_wpe.rs`):
- **A aba que vai para trás** guarda o último quadro na subsuperfície (`Gpu::para_tras`).
  Para o motor o quadro foi mostrado; o buffer só volta a ele quando o compositor o
  soltar, no próximo quadro da aba.
- **A aba que volta** sobe para cima das irmãs (`Gpu::para_frente`, com o `place_below`
  da janela) e cobre as de trás. Elas ficam embaixo dela, opacas e no mesmo lugar.
- **Janela de outro tamanho:** se a janela mudou de tamanho com a aba atrás, a aba sai da
  tela como antes (`guardar_atras`), porque a subsuperfície não é recortada pela janela e
  vazaria dela. Ao voltar, o tamanho novo faz o motor desenhar.
- **O primeiro quadro de uma página** fica retido fora da tela (`chegada`), e o segundo
  toma o lugar dele. Se o segundo não vier em 150 ms (`RETER_O_PRIMEIRO`), o primeiro
  entra. Enquanto isso continua à vista o que estava: a aba anterior, guardada embaixo.
- **Uma página sem quadro nenhum** e sem nada embaixo: a janela pinta no furo a cor de
  fundo do motor, sem a troca do tema escuro. O primeiro quadro pede outro desenho da
  janela, que abre o furo.
- **Sem GPU**, cada aba guarda o último quadro da CPU (`Guardados`).
- Com `JANGADA_WPE_DEBUG=1` o log diz quando uma aba vai para trás, para a frente ou sai
  da tela, e quando o primeiro quadro fica retido.

**Medido depois** (release, mesmo teste):
- Trocas entre abas já vistas: a aba certa já na primeira captura (uns 145 ms depois do
  clique, que inclui a espera do mouse virtual), sem preto, também com a aba escondida
  15 s.
- A primeira visita de uma aba aberta atrás: sem preto nas três tentativas.
- Sem GPU (`JANGADA_WPE_SHM=1`): as trocas entre abas já vistas são imediatas; na
  primeira visita aparece o branco do fundo do motor até o primeiro quadro da CPU (uns
  200 ms).
- A janelinha de extensão continua abrindo e recebendo o clique.

Testes:
- `a_aba_de_tras_guarda_o_quadro`: guarda na mesma área e com quadro, e esconde quando a
  janela mudou de tamanho;
- `os_quadros_da_cpu_por_aba`;
- `o_primeiro_quadro_fica_retido_ate_o_segundo`: retém, troca, mostra direto depois, e o
  prazo de 150 ms.

Não conferido no Glove de verdade: a tela estava travada.

### 7.10 O guia de compilação (`docs/COMPILAR-WPE.md`)
O que estava espalhado pelos scripts, pelo código e por este relatório virou um guia só:
- **O WPE WebKit:** o que é obrigatório para a Jangada (WPE Platform, GBM e libdrm) e o
  que não faz falta (a `libwpe`, o `wpebackend-fdo` e as plataformas prontas).
- **As duas receitas:** a do CI (`ci/motor-slackware.sh`) e a do pacote desta máquina
  (`wpewebkit.SlackBuild`, com o `-DBWRAP_EXECUTABLE`, o mold e o `-g0`).
- **As dependências:** as de compilação e as bibliotecas que o `libWPEWebKit-2.0` pede
  (pelo `readelf`), mais os plugins do GStreamer.
- **A Jangada com o motor WPE:** Rust, submódulo, features, `pkg-config`, os comandos e
  onde fica cada binário, e o empacotamento com `JANGADA_MOTOR_TIPO`/`JANGADA_MOTOR`.
- **As opções da linha de comando** e todas as variáveis de ambiente lidas pela Jangada,
  pelo glove-ui e pelos scripts, conferidas no código.
- **Um checklist** do ambiente e as armadilhas já encontradas.

Junto, o `PORTE-WPE.md` deixou de mandar compilar o `--bin jangada-wpe`, o binário de
teste das primeiras fases, que saiu.

### 7.11 O empacotamento e o CI do motor WPE
O que as lacunas diziam ("os workflows só com o WebKitGTK", "a compilação do motor WPE
nunca rodada", "não conferido se as distribuições trazem a WPE Platform"), testado e
corrigido nesta máquina. Ela não tem Docker nem Podman, então os contêineres das
distribuições ficam para o CI.

**Corrigido:**
- **`preparar.sh`:** com `JANGADA_MOTOR_TIPO=wpe` ele compilava em `target/release`, por
  cima do release do WebKitGTK. Agora compila em `target/wpe`, a mesma pasta do
  `ci/medir-wpe.sh` e da documentação, a não ser com `CARGO_TARGET_DIR`.
- **`empacotar-slackware.sh`:** a descrição do pacote do WPE pedia o `gtk4`, e dizia que o
  motor vinha junto mesmo quando ele era o do sistema. Agora a lista e o texto seguem o
  motor anotado e a pasta `motor` da árvore.
- **`ci/motor-slackware.sh`:**
  - o `unifdef` só é compilado quando não há um. Antes, o script sempre o instalava em
    `/usr/local`, o que pede root fora do contêiner;
  - o log do CMake fica em `PASTA/cmake.log`, com o fim dele na saída se falhar;
  - avisa as opções que o CMake não usou;
  - `MOTOR_SO_CONFIGURAR=1` para depois do CMake;
  - `MOTOR_CODIGO` aceita um tarball já baixado, conferido pela mesma soma.

**Testado:**
- **A receita do motor WPE, até o fim do CMake**, com o tarball local (a soma do script
  confere com ele):
  - ligados `ENABLE_WPE_PLATFORM`, `USE_GBM`, `USE_LIBDRM`, `USE_GSTREAMER` e
    `ENABLE_VIDEO`;
  - desligados `ENABLE_WPE_LEGACY_API`, as três plataformas prontas e o bubblewrap;
  - nenhuma opção ignorada;
  - o WebRTC sai desligado (`ENABLE_WEB_RTC` OFF por padrão no WPE 2.54; desde o 7.23,
    explícito no script).
  
  A compilação inteira não coube aqui: 4 núcleos e 7 GB de memória livres, horas de
  compilação e uns 20 GB num disco com 38 GB livres. A pasta de trabalho foi apagada pelo
  próprio script.
- **O pacote do Slackware com o motor WPE do sistema** (`JANGADA_MOTOR_TIPO=wpe
  ./empacotar-slackware.sh`), extraído numa pasta à parte, sem instalar:
  - os arquivos (`/usr/bin/jangada` → `../lib/jangada/jangada`, o `.desktop`, os 8 ícones,
    `README.md`, `SOURCE`);
  - o binário liga `libWPEWebKit-2.0`, `libsoup-3.0`, glib/gio/gobject e `libxkbcommon`,
    sem nenhuma do GTK (`readelf -d`), e o `ldd` acha todas;
  - `--version` e `--icons` rodam.
- **Os comandos do job `rust`** rodados aqui, numa pasta à parte (`target/ci`):
  `--locked`, `RUSTFLAGS="-D warnings"`, os testes do motor WPE e os do glove-ui.
- **A sintaxe dos três workflows**, pelo PyYAML: os jobs que compilam fazem o checkout com
  `submodules: recursive`.

**As distribuições**, pelo job `distros` do workflow:
- **Com a WPE Platform:** o Arch (`wpewebkit` 2.54.3) e o Debian sid
  (`libwpewebkit-2.0-dev` 2.54.4).
- **Sem:**
  - o Debian trixie: 2.48.3, sem `wpe-platform-2.0`;
  - o Ubuntu 26.04 (`ubuntu:latest`): nenhum pacote `wpewebkit`;
  - o Fedora 44: nenhum pacote `wpewebkit`.

Então o `.deb` e o `.rpm` com o motor WPE só instalam onde há o WPE 2.54 (Arch, Debian
sid). Nas outras distribuições, o motor teria de ir junto, como no Slackware.

**O workflow novo** (`.github/workflows/wpe.yml`, a cada push na branch):
- `rust`: Arch; compila, testa e passa o clippy no motor WPE;
- `distros`: a WPE Platform em cada distribuição;
- `slackware`: só à mão; o pacote com o motor WPE compilado junto, num cache próprio, como
  artefato.

**No GitHub:**
- **Primeira rodada** (run 46747078293): o job `rust` caiu no `xkbcommon-sys`, que a
  `wpe-platform` puxa e que gera os bindings com o bindgen; sem a `libclang` o script dele
  para. O Ubuntu e o Fedora caíram por não ter o pacote, o que deveria só avisar.
- **Correção:** o `clang` nas dependências do Arch, e a falta do pacote virou aviso, com
  o que a distribuição tem de nome parecido.
- **Segunda rodada** (run 46747703141), toda verde:
  - o `rust` compilou sem avisos e passou nos testes (WPE e glove-ui) em 5 min 45 s;
  - o clippy deu os mesmos 58 avisos daqui.

O job `slackware` (o motor WPE compilado inteiro) não rodou: ele é só à mão.

### 7.12 A auditoria do código do porte (2 de dezembro)
Lidos de ponta a ponta `src/wpe/` (plataforma, ritmo, gpu, entrada, pdf), `src/motor_wpe.rs`,
as partes do motor WPE em `src/main.rs` e `src/motor.rs`, as subclasses de cada vfunc no
crate `wpe-platform` 2.54.3 (quem fica com a referência de cada objeto) e os 6 commits do
glove-ui sobre o 0.2.84.

**Corrigido** (cada um com teste):
- **O mouse entre a aba e a janelinha** (`entrada.rs`, `Entrada::alvo_do_mouse`): a
  `Entrada` é uma só para as duas páginas, e o mouse passava de uma para a outra sem a
  primeira saber:
  - ela nunca recebia o `PointerLeave`, e o `:hover` dela ficava preso;
  - com o botão apertado na aba e solto em cima da janelinha, o soltar ia para a
    janelinha, e a aba seguia selecionando com o mouse solto.

  Agora a página em que o botão desceu fica com o mouse até soltá-lo (a captura implícita
  do Wayland). A que o mouse deixa recebe a saída e o fim da rolagem do touchpad, e a
  página fechada com um botão segurado não deixa o botão preso. O teclado segue a página
  que a janela escolhe. Teste: `o_mouse_passa_da_aba_para_a_janelinha`, com duas
  `GloveView` de verdade anotando os eventos que recebem.
- **O primeiro quadro retido sem prazo** (`gpu.rs`, `Gpu::armar_vencimento`): os 150 ms
  da 7.9 só eram conferidos quando algo acordava a Jangada. Com o laço da GLib não há
  batida, então uma página que manda um quadro só ficava com a cor de fundo no lugar dela
  até o mouse mexer. Agora um temporizador da GLib, armado no prazo do retido mais
  antigo, o põe na tela. Ele acorda o `poll` em andamento, porque o `created` do buffer
  chega fora do despacho da GLib. Teste: `o_retido_tem_prazo_para_entrar`.
- **O `wl_buffer` de uma aba fechada** (`gpu.rs`, o `created` do
  `zwp_linux_buffer_params_v1`): fechar a aba enquanto o compositor criava o buffer
  deixava o `wl_buffer` vivo, com a memória da GPU dele no compositor, até a Jangada
  fechar. Agora ele é destruído. Teste: `o_buffer_criado_para_uma_aba_fechada_sai`.
- **A fase do ritmo quando o relógio do compositor dá a volta** (`ritmo.rs`,
  `fase_do_quadro`): os milissegundos do `frame` têm 32 bits e, no wlroots, contam desde
  que a máquina ligou, então dão a volta em 49,7 dias. Depois da volta, o deslocamento
  velho (o menor visto) ficava para sempre, e a fase caía 49 dias atrás: os tiques
  perdiam a grade do compositor até a Jangada fechar. Agora um salto de mais de 1 s
  recomeça o deslocamento; um `frame` só atrasado não recomeça nada. Teste:
  `o_relogio_do_compositor_da_a_volta`.
- **O clippy nos arquivos do porte:** os 14 avisos de `motor_wpe.rs`, `gpu.rs` e
  `plataforma.rs` saíram:
  - `if` aninhados;
  - `chunks_exact` de tamanho fixo virou `as_chunks`, que pede o Rust 1.88, e o
    `rust-version` já é 1.89;
  - tipos longos ganharam nome.

  O WPE caiu de 58 para 44 avisos. Os que sobram estão no código comum aos dois motores
  (`main.rs`, `motor.rs`, `ponte.rs` e outros), deixado como está para não mexer no GTK
  nesta auditoria.

**Conferido e sem problema:**
- **Referências e objetos:**
  - `create_view` e `create_input_method_context`: o crate empresta o ponteiro
    (`to_glib_none`), e o `Box` vazado é a referência que o C recebe, uma por página;
  - `get_drm_device`, `get_clipboard`, `get_screen` e `get_sync_observer` devolvem
    ponteiros emprestados de objetos que a display e a tela guardam;
  - `get_preferred_buffer_formats` da display entrega a posse; o da janela empresta os
    que a display guarda.
- **Descritores:**
  - a cerca do motor é fechada (`OwnedFd`);
  - os planos do DMA-BUF vão emprestados (o Wayland duplica);
  - a tabela de formatos do feedback é lida com `pread` e fechada;
  - a conexão da negociação fecha ao sair de `negociar`;
  - o pipe do `LacoGlib` tem `O_CLOEXEC`, e cada pedido de `poll` tem uma resposta só.
- **A thread `jangada-ritmo`:** o `dispose` do observador acorda e espera a thread antes
  de o objeto sumir, e o `stop` a deixa dormindo sem tiques. O WebKit solta o observador
  na thread principal, nunca dentro do `sync`, então o `join` não espera a si mesmo.
- **Reentrada:**
  - o que o motor faz em resposta (`buffer_rendered`, `buffer_released`, o quadro pela
    CPU) roda fora dos `RefCell` da `Gpu` (`Acao`, `fazer_depois`);
  - os eventos do Wayland só anotam;
  - o despacho e os retidos usam `try_borrow_mut`.
- **A troca de abas:**
  - a aba de trás guarda o quadro só na mesma área;
  - o retido volta ao motor quando a aba sai da tela;
  - cada `wl_buffer` mostrado tem um `release`, e só o último quadro é avisado como
    mostrado;
  - sem GPU, o último quadro de cada aba fica guardado, e o de uma aba fechada sai.
- **O glove-ui:**
  - as teclas cruas ficam até o quadro que chama o app, também no redesenho parcial e no
    `draw_noted`, e só então são limpas;
  - as telas da janela saem quando o compositor as tira;
  - as subsuperfícies das páginas estão na fila da Jangada, não na do kit.
- **As variáveis:**
  - `JANGADA_NO_GPU` e a placa desligada nas Preferências levam ao SHM;
  - `JANGADA_CPU_PAINT` e o `LD_LIBRARY_PATH` são decididos no começo do `main`, antes de
    qualquer thread;
  - `GLOVE_MENU_SOCKET` vazio cai no socket ao lado do `WAYLAND_DISPLAY`.
- **O processo da página que cai:** os dois motores mostram a mesma página de erro
  (`web-process-terminated` em `motor.rs`).

**Observado, sem mudar:**
- **A memória do SHM:** sem GPU, cada aba guarda um quadro inteiro da janela (uns 3 MB a
  1100×700). Isso é o preço de a aba voltar na hora.
- **O ritmo dos quadros** é global (`PERIODO_NS`, `FASE_NS`): vale uma janela por
  processo, como hoje.

**Testes:** 68 no WPE (eram 64), 35 no GTK, 15 no glove-ui. Sem avisos nos quatro builds.

### 7.13 O glove-ui sincronizado com o `fabioaacarneiro/glove-ui` (0.2.101)
O fork (`jangada/wpe-dmabuf`) estava 17 versões atrás do upstream: os 6 commits do porte
sobre o 0.2.84. Eles foram rebaseados sobre o `upstream/main` (`94d5a6f`, 0.2.101), e o
`main` do fork avançou até ele.

**O que veio do upstream** (0.2.85 a 0.2.101, autor Fabio Carneiro):

| Versão | Commit | O quê |
|---|---|---|
| 0.2.85 | `efd347c` | Cópia do papel de parede de cada monitor para a tela de login |
| 0.2.86 | `0355139` | Abrir e Salvar numa janela própria |
| 0.2.87 | `48a2f88` | A janela de Abrir/Salvar com barra de título |
| 0.2.88 | `29e88bd` | Camada de rolagem retida em blocos |
| 0.2.89 | `5261bc8` | Altura dos blocos escolhida por quem usa |
| 0.2.90 | `3c49a00` | A placa rola os blocos: subsuperfícies embaixo da janela (`GLOVE_NO_GPU_LAYERS=1` desliga) |
| 0.2.91 | `b1c326e` | Sombras dos menus prontas |
| 0.2.92 | `74e098b` | Os blocos de rolagem pintados pela placa |
| 0.2.93 | `49a4486` | A janela dos apps pintada pela placa (`GLOVE_NO_GPU_WINDOW=1` volta à CPU) |
| 0.2.94 | `0e1fbb1` | O desenhista OpenGL ES no glove-paint |
| 0.2.95 | `117933e` | Opção para desenhar sem a placa |
| 0.2.96 | `25601cd` | O programa da placa guardado compilado (~9 MB a menos por app) |
| 0.2.97 | `800723d` | Barras sem a linha vazia nas escalas fracionárias |
| 0.2.98 | `5333016` | O Navegador do Dock volta a ser o globo |
| 0.2.99 | `3653a36` | A janela Abrir mostra o caminho do arquivo |
| 0.2.100 | `39a424c` | Um pedido de acordar mais cedo não é mais engolido por um mais tarde |
| 0.2.101 | `94d5a6f` | A pinça de dois dedos no touchpad (`Ui::pinch_in`) |

**Conflitos:** dois, ambos resolvidos juntando os dois lados.
- **`platform.rs`:** o `Shells` ganhou do upstream as subsuperfícies e o ponteiro do
  `wl_display` (para o EGL), e do porte a conexão (`conn`, para o `Ui::wayland()`).
  Ficaram os três.
- **`ui.rs`:** o `Input::has_events` ganhou do upstream a pinça (`pinch`), e do porte o
  direito solto e o fim da rolagem (`right_released`, `scroll_stop`). Ficaram todos.

Os 6 commits do porte continuam com o autor `darkstarfire`, com novos hashes (ver
"Estado do Git"). Os antigos ficam na tag `jangada-wpe-sobre-0.2.84` do fork, para os
commits antigos da Jangada acharem o submódulo. O `Cargo.lock` da Jangada ganhou o `dlib` e o
`scoped-tls` (o `wayland-sys` com o EGL, para o desenhista da placa).

**Conferido:**
- glove-ui: 16 testes; clippy com 35 avisos, os mesmos do `upstream/main` puro (os
  commits do porte não acrescentam nenhum; os 4 a mais que antes vêm do upstream).
- Jangada: os quatro builds sem avisos; 35 testes no GTK e 68 no WPE; clippy igual (51 e
  44).
- **A janela pela placa com a página pela GPU**, sem tela (labwc headless 1280×800, a
  página vermelha no WPE debug): a página aparece pelo buraco, com a barra e a aba
  desenhadas, nos três modos:
  - o padrão novo (a janela pela placa);
  - `GLOVE_NO_GPU_WINDOW=1` (a janela pela CPU);
  - `JANGADA_WPE_SHM=1` (a página pela CPU).

**No Glove de verdade** (2/12, tela acesa, com este glove-ui): a Jangada abriu e a
troca entre as abas funcionou sem problema aparente, com a janela pintada pela placa por
cima das subsuperfícies das páginas. Também sem problema aparente: o painel das extensões
(abrir, ligar e desligar extensões, fixá-las na barra, tirá-las e fixar de novo), e a
janelinha de uma extensão: aberta pelo botão dela na barra, com a página da extensão
aparecendo, e fechada com um clique fora. Conferido pela pessoa que usa, a olho.

**O arrastar entre a janelinha e a aba** (a correção da 7.12), também conferido no Glove:
com o botão apertado na janelinha e o mouse levado até a aba, a seleção continua na
janelinha, vai até a borda dela sem passar para a aba, e para quando o botão é solto em
cima da aba. Antes, o soltar ia para a outra página, e a seleção seguia o mouse solto.

Com este glove-ui, nada mais da janela pela placa falta conferir no Glove.

**O PR para o Fabio:** https://github.com/fabioaacarneiro/glove-ui/pull/3, aberto em 2/12.
- **Branch:** `jangada/wpe-port` do fork (`07e70c8`, os commits com o e-mail privado do GitHub). Tem os mesmos 6 commits, com
  comentários, nomes internos e mensagens em inglês, como o Fabio escreve desde o 0.2.100.
- **Conteúdo:** o código e as APIs públicas são os mesmos da `jangada/wpe-dmabuf`, que o
  submódulo continua usando.
- **Conferido:** cada commit compila sozinho; os 16 testes passam; o clippy é igual ao do
  `main` (35).
- **Descrição:** abre dizendo que as mudanças são necessárias para o porte da Jangada para
  o WPE.
- **Depois da mesclagem:** o submódulo passa para o `main` do Fabio, e a
  `jangada/wpe-dmabuf` deixa de ser necessária.

**Mesclado** em 2/12 pelo Fabio, num commit de merge (`ec037d4`, 14:02 UTC). Os 6 commits
entraram como foram mandados, e o `main` dele ficou idêntico à branch do PR.

**O submódulo no repositório do Fabio:**
- **Endereço:** o `.gitmodules` aponta para `https://github.com/fabioaacarneiro/glove-ui.git`,
  branch `main`, no `ec037d4`.
- **O fork:** deixou de ser o endereço do submódulo, mas continua existindo:
  - os commits antigos da Jangada apontam para ele, e a tag `jangada-wpe-sobre-0.2.84`
    mantém os de antes do rebase;
  - uma mudança futura no glove-ui vai numa branch dele, como PR para o Fabio.
- **Em quem já clonou:** rodar `git submodule sync && git submodule update --init` leva o
  `ui/` ao endereço novo. No `ui/` desta máquina, o do Fabio é o `origin`, e o fork ficou
  como `fork`.
- **Diferença para a `jangada/wpe-dmabuf`:** o código é o mesmo; só os comentários, os
  nomes internos e as mensagens estão em inglês.

### 7.14 Os testes na sessão do Glove e o redimensionamento da janela
**Validado na sessão do Glove** (2/12, tela acesa, `1050c0e` com o glove-ui `ec037d4`),
pela pessoa que usa:
- a troca de abas, sem área transparente;
- a seleção arrastando, copiar e colar;
- acentos e cedilha (as teclas mortas);
- Ctrl+clique (o link numa aba nova) e Shift+clique (na aba atual);
- a tela cheia pelo botão do vídeo do YouTube, e a saída com Esc;
- o vídeo em Full HD (1080p).

**O que não funcionava:** a janela da Jangada não se redimensionava no WPE.

**A causa:** a janela da Jangada desenha a própria moldura (decoração do cliente), e no WPE
ninguém dava a ela por onde ser redimensionada.
- **No GTK**, o próprio GTK guarda uma margem invisível em volta da janela e redimensiona
  por ela. Por isso a Jangada esconde a alça do canto do kit (`ui.hide_resize_grip()`): a
  alça ficava por cima da página.
- **No WPE**, a janela é do backend Wayland do glove-ui. Ele só tinha essa alça do canto
  (`resize_req`, sempre `BottomRight`), que a Jangada esconde.
- **O compositor:** o Glove dá uma borda de redimensionar logo fora da janela, mas até o
  0.15.40 só às janelas com a barra dele (`if ssd`, em `crates/compositor/src/shell.rs`).
  O 0.15.41 (30/11, `df356db` no repositório do Glove) a estendeu a todas. O Glove desta
  máquina é o **0.15.21** (pacote de 27/11), sem essa borda. O labwc também não dá borda a
  janelas com decoração do cliente.

**O que não era a causa:**
- **As subsuperfícies das páginas:** elas cobrem as bordas da esquerda, da direita e de baixo
  da janela, mas têm a região de entrada vazia (`Gpu::nova_pagina`), então o mouse passa
  para a janela.
- **O caminho do tamanho:** quando o `configure` traz um tamanho novo, a aba escolhida vai
  junto (`WPEView::resized` e a subsuperfície em `Gpu::posicionar`).

**A correção** (no glove-ui, `f58cfbf` na branch `jangada/redimensionar` do fork):
- **A faixa:** janelas com decoração do cliente (o `configure` diz
  `DecorationMode::Client`), de tamanho variável, sem estarem maximizadas nem em tela cheia,
  ganham uma faixa de 5 pontos dentro das bordas. Nos cantos, 16 pontos ao longo da borda
  redimensionam nas duas direções.
- **O clique:** um clique com o botão esquerdo na faixa chama `xdg_toplevel.resize` com a
  borda certa. O app não vê o apertar nem o soltar.
- **O cursor:** vira a seta da borda (`n/s/e/w/nw/ne/sw/se-resize`) assim que o mouse entra
  na faixa.
- **Com o Glove 0.15.41 ou mais novo**, a borda de fora (do compositor) e a de dentro (do
  glove-ui) valem as duas.
- **O que a faixa custa:** ela fica por cima dos 5 pontos da borda da página. É o preço de
  não depender do compositor; a barra de rolagem da página tem uns 15.

**Na Jangada:**
- a regra de qual página segue o tamanho novo saiu do `Lugar::pôr` para a
  `redimensionar_pagina`, com teste;
- o comentário do `hide_resize_grip` diz por onde a janela se redimensiona em cada backend.

**Testes:**
- **No glove-ui:** `resize_band_edges` (cada borda e canto, o meio e fora da janela) e
  `resize_band_only_where_it_belongs` (sem a faixa em janela fixa, decorada pelo
  compositor, maximizada ou em tela cheia).
- **Na Jangada:** `a_janela_redimensionada_leva_a_pagina_junto`.
- **De ponta a ponta, sem tela** (labwc headless 1280×800, o WPE debug, o mouse virtual
  arrastando):

| Arrasto | glove-ui `ec037d4` (antes) | Com a faixa (`f58cfbf`) |
|---|---|---|
| Borda direita, de 1188 a 1000 | não muda (1100×760) | 912×760 |
| Borda de baixo, de 778 a 650 | não muda | 912×632 |
| Borda direita, de 1000 a 1170 (aumentar) | | 1082×760 |
| Canto de cima à esquerda, de (91, 21) a (200, 120) | | 973×661 |

  Em todos, a página acompanhou o tamanho novo, sem sobra para fora da janela nem buraco.

**O submódulo:** a correção ainda não está no `fabioaacarneiro/glove-ui`. O submódulo
aponta para o `f58cfbf` no fork: o `.gitmodules` voltou para
`https://github.com/darkstarfire/glove-ui.git`, branch `jangada/redimensionar`, para um
clone novo achar o commit. Quando o Fabio mesclar, o `.gitmodules` volta para o `main` dele.

**O próximo PR para o `fabioaacarneiro/glove-ui`:** só o `f58cfbf` ("glove-ui: the resize
band in the edges of a window that draws its own frame"), sobre o `main` atual dele
(`ec037d4`). Ele já está em inglês e com o e-mail privado do GitHub. Serve a todo app com
moldura própria no backend Wayland, não só à Jangada. (Desde 7.17 ele é o `5e0c2b5`, sobre
o 0.2.104.)

**No Glove** (2/12): a faixa funciona, a janela é redimensionada pelas bordas. Mas o arrasto
parecia "elástico", o que levou ao 7.15.

### 7.15 O redimensionamento "elástico"

**O sintoma:** no Glove, redimensionando pela faixa, a página parecia elástica: ela se
deformava a cada passo do arrasto e voltava ao normal logo depois.

**A causa:** era a Jangada, não o glove-ui nem o Glove. O `Gpu::posicionar` punha o destino
do `wp_viewport` da subsuperfície da página no tamanho da área nova assim que a janela
mudava. Por um ou dois quadros, o motor ainda mandava o quadro do tamanho de antes, e o
compositor o esticava (ou espremia) até a área nova. O próximo quadro, já do tamanho certo,
voltava ao normal. A `docs/PORTE-WPE.md` já listava isso como não conferido.

**A correção:**
- O quadro vai no tamanho em que o motor o desenhou (`recorte`, em `gpu.rs`): o `wp_viewport`
  recebe a fonte (o pedaço do buffer que cabe na área) e o destino (esse pedaço em pontos).
  Ele é refeito quando a área muda (`posicionar`) e quando chega um buffer de outro tamanho
  (`anexar`, no mesmo commit). Assim:
  - um quadro maior que a área é cortado, não espremido;
  - um quadro menor fica no tamanho dele, não esticado;
  - um pixel a mais (o arredondamento da escala fracionária) não corta nada.
- A região opaca da subsuperfície é só o que o quadro cobre.
- A janela abre o furo só onde o quadro está (`Gpu::coberto`, `furo_e_sobras`, em
  `motor_wpe.rs`). No resto da área, quando a janela cresceu e o quadro novo ainda não veio,
  ela pinta a cor de fundo da página, em vez de deixar um buraco para a área de trabalho.
- Um buffer de outro tamanho pede um novo desenho da janela (`QUADRO_NOVO`), para o furo
  acompanhar.
- Fora do redimensionamento nada muda: o quadro do tamanho da área vai inteiro, como antes.

**Testes:**
- `o_quadro_vai_no_tamanho_dele_nunca_esticado` (`gpu.rs`): escala 1, 2 e 1,25, a janela
  maior e menor que o quadro, e sem escala ainda.
- `o_quadro_velho_nao_estica_no_redimensionar` (`motor_wpe.rs`): o furo e as faixas com o
  fundo, sem sobrepor, e meio ponto de arredondamento sem faixa.
- **De ponta a ponta, sem tela:** labwc headless, a página com uma grade de linhas a cada
  50 px. O mouse virtual arrasta a borda direita de 1188 a 700 e de volta, em 20 passos de
  12 ms, com uma foto da tela atrás da outra durante o arrasto. Cada foto mede o espaço entre
  as linhas e procura buraco (preto da área de trabalho dentro da janela).

| | Fotos com a grade deformada | Espaço entre as linhas | Com buraco |
|---|---|---|---|
| Antes | 32 de 62 | 37 a 48 px diminuindo, 52 a 61 px aumentando | 0 |
| Depois | 0 de 62 | 50 px em todas | 0 |

  Num arrasto lento (passos de 120 ms), as duas versões ficam sem deformação: o motor
  alcança a janela entre um passo e outro. Por isso o efeito aparecia no arrasto feito à
  mão.

**Verificação:** sem avisos nos builds (GTK e WPE, debug e release); testes GTK 35, WPE 71,
glove-ui 18; clippy 51/44, sem piora. O `cargo test` do workspace inteiro do glove-ui tem uma
falha que já está no `main` do Fabio, fora do porte: `glove-i18n`,
`todos_traduzidos_para_ingles`, com "Desligado", "Ligado" e "Não perturbe" sem tradução.

**No Glove** (2/12): o arrasto não parece mais elástico.

### 7.16 A alça do canto, o arrasto pouco suave e o vídeo preto

O teste no Glove depois do 7.15 trouxe três pontos.

**1. A alça de redimensionar no canto de baixo à direita, como nos outros apps do Glove.**
O glove-ui já a tem (`Ui::resize_grip`, 15 pontos), e no backend Wayland ela já pede
`xdg_toplevel.resize` pelo canto. A Jangada a escondia (`hide_resize_grip`) porque no GTK a
página é um widget do GTK por cima do desenho do kit. No WPE a página fica embaixo da
janela, e a alça aparece por cima dela. Então:
- no WPE, a alça aparece, menos em tela cheia; no GTK continua escondida;
- o clique na alça não vai para a página (`entrada::no_puxador`).

Testes:
- `o_canto_do_puxador_nao_e_da_pagina` (`entrada.rs`).
- De ponta a ponta, sem tela: uma página que conta os cliques.
  - O clique na página conta.
  - O clique na alça não conta.
  - O arrasto a partir da alça (fora da faixa de 5 pontos) leva a janela de 1100×720 a
    917×607.

**2. O vídeo do YouTube fica preto depois de muitos redimensionamentos.** Reproduzido sem
tela, com a memória da placa medida (`nvidia-smi`; a placa tem 2 GB):
- Com o YouTube tocando, 20 arrastos rápidos levam a placa de 690 para cerca de 1260 MiB.
- Quem guarda a memória é o processo da página: matar só o `WPEWebProcess` do YouTube baixa
  de 1261 para 551 MiB.
- A Jangada não fica com ela. O log novo de cada buffer DMA-BUF diz quantos a página tem
  vivos, e nunca passou de 2.
- Não é vazamento:
  - numa página leve, a memória sobe uns 270 MiB nos primeiros arrastos e para;
  - fica nisso mesmo 60 s depois de o arrasto parar;
  - com o YouTube, passa de 500 MiB, cai e volta a subir.
  - É um cache de GPU do WebKit com teto. O teto não leva em conta o que sobra na placa, e o
    `libWPEWebKit` não tem variável que o limite.
- Com 1 GB da placa ocupado por outro processo (no lugar do Glove e dos outros apps), o
  player do YouTube parou em 2 de 3 rodadas de 40 a 70 arrastos: "Something went wrong" e a
  área do vídeo escura. O log não teve erro do GStreamer nem processo caído.
- Sem a memória ocupada, ele passou pelas mesmas rodadas tocando.

O que não resolveu: mandar ao motor um tamanho por vez (o próximo só depois do quadro do
anterior). Não mudou o teto da memória nem os quadros da página durante o arrasto, e saiu.

**3. O arrasto não é suave.** Medido sem tela (`GLOVE_PROF`):
- A janela acompanha: a mediana entre os quadros dela durante o arrasto é 17,5 ms.
- A página leve faz um quadro do tamanho novo a cada dois da janela.
- Com o YouTube tocando, a página não faz quadro nenhum até o arrasto parar. Mas aqui o
  vídeo 4K 60 decodificado na CPU já deixa a página em 13 a 20 quadros por segundo, então
  esta medida não serve para o Glove.
- A causa na sessão do Glove ainda não foi achada. Falta o log com `GLOVE_PROF=1` e
  `JANGADA_WPE_DEBUG=1` de um arrasto lá.

**Falta:**
- conferir a alça no Glove;
- o log de um arrasto no Glove;
- a memória da placa (`nvidia-smi`) quando o vídeo ficar preto lá.

**Os ambientes de teste.** No labwc sem tela:
- o vídeo por `file://` dá erro 4 (fonte não suportada);
- por HTTP, ele precisa de um servidor que atenda pedidos com `Range`;
- um vídeo progressivo aparece verde parado pelo sink GL do GStreamer, e com
  `WEBKIT_GST_DISABLE_GL_SINK=1` aparece certo. O YouTube (MSE) aparece certo sem isso.

### 7.17 O glove-ui no 0.2.104 do Fabio

O `fabioaacarneiro/glove-ui` ganhou duas versões em 2/12, nenhuma no backend Wayland
(`platform.rs`) nem no redimensionamento:

| Versão | Commit | O quê |
|---|---|---|
| 0.2.103 | `5aca3bb` | O `.desktop` de um app achado pelo programa que ele roda (`glove-config`) |
| 0.2.104 | `ce4a1c6` | A opção de tema dos apps (`Appearance.app_theming`), o gel desenhado por estilo (`gel_rect_styled`) e o texto pequeno quebrado na largura (`Ui::small_wrapped`) |

A faixa de redimensionar foi rebaseada sobre o `ce4a1c6`, sem conflito: o `f58cfbf` virou
o `5e0c2b5`, ainda com o e-mail privado do GitHub (autor e committer). Mudanças na branch
`jangada/redimensionar` do fork, para onde o submódulo aponta; o `main` do fork foi até o
`ce4a1c6`.

**Verificação:** sem avisos nos builds (GTK e WPE, debug e release); testes GTK 35, WPE 72,
glove-ui 18; clippy 51/44, sem piora.

**O PR:** `fabioaacarneiro/glove-ui#4`, aberto em 2/12 com o `5e0c2b5` sobre o `ce4a1c6`.
Está em inglês, com a assinatura disfarçada e o commit no e-mail privado do GitHub. O GitHub
o dá como mesclável. O clippy do glove-ui fica em 35 avisos, igual ao `main`.

### 7.18 O vídeo do YouTube que para ao avançar: "Something went wrong"

No Glove, ao avançar a linha do tempo de um vídeo do YouTube no WPE, o vídeo parava e a
área ficava escura com uma mensagem. No WebKitGTK não acontecia.

**Reproduzido sem tela** (labwc, `wayland-2`), com o Big Buck Bunny (`aqz-KE-bpKQ`):
- play e, 8 s depois, a tecla `5` do YouTube (salta para 50%): o quadro congela, o círculo
  de carregando fica, e uns 20 s depois vem "Something went wrong. Refresh or try again
  later."
- No WPE, falhou em cerca de metade das rodadas. No GTK, passou nas 5 rodadas.
- As variáveis do caminho do vídeo não mudam nada: `WEBKIT_GST_DISABLE_GL_SINK=1`,
  `WEBKIT_GST_DMABUF_SINK_DISABLED=1`, `JANGADA_WPE_SHM=1` e `JANGADA_NO_GPU=1` falharam
  também, em parte das rodadas.

**O que o log e o inspetor mostraram:**
- O GStreamer recebe o seek (`seekToTarget`) e fica esperando dados; nenhum append no
  `SourceBuffer` depois dele. A rede da máquina não recebe nada até o erro. Não é o player
  do WebKit nem a GPU.
- Pelo inspetor remoto (`--debug`), o `<video>` fica em `seeking=true`, `readyState=1`, com
  o buffer parado antes do salto. A página está visível e com foco.
- Os pedidos de mídia saem (POST `videoplayback`, SABR, a cada 3 s, resposta 200), mas a
  resposta tem só ~107 bytes. Lida no formato UMP, ela traz a parte 58
  (`STREAM_PROTECTION_STATUS`) com o estado **3, ATTESTATION_REQUIRED**. Nas rodadas boas, o
  estado é 1 (OK) e vêm megabytes de mídia.
- O YouTube entrega o começo do vídeo sem atestado (os primeiros ~40 a 60 s). Para o resto
  ele pede o atestado do BotGuard (o "PO token"), que o script da página calcula olhando o
  navegador. Sem ele, o player desiste.

**A causa: a página não via mouse nenhum.** A comparação do que a página vê nos dois
motores (o mesmo WebKit 2.54.3 e o mesmo GStreamer 1.28.9) achou:

| | WPE | GTK |
|---|---|---|
| `(pointer:fine)`, `(hover:hover)` | **falso** | verdadeiro |
| `navigator.language` | `en-US` | `pt-BR` |
| `RTCPeerConnection` | não existe | existe |
| O resto (user agent, tela, WebGL, WebAssembly, fuso, velocidade do JS) | igual | igual |

Sem `pointer` nem `hover` a página parece um navegador automatizado. O motor tira isso da
plataforma (`wpe_display_get_available_input_devices`), e a `GloveDisplay` não anunciava
nada.

**Correções:**
- `wpe/plataforma.rs`: a `GloveDisplay` anuncia mouse e teclado ao nascer (o que a janela
  repassa à página; o glove-ui não passa toque). Teste: `a_pagina_ve_mouse_e_teclado`.
- `motor.rs` e `motor_wpe.rs`: a língua das páginas vem do locale (`LC_ALL`, `LC_CTYPE`,
  `LANG`), como no WebKitGTK, cujo `gtk_init` chama `setlocale`. No WPE ninguém chamava, e
  as páginas viam `en-US`, com o YouTube em inglês. Teste:
  `a_lingua_das_paginas_vem_do_locale`.

**Depois:** 9 rodadas válidas do mesmo teste (uma décima não conectou o inspetor), **0
falhas**, todas com o estado de proteção 1 (OK). Antes, cerca de metade falhava. A página
vê `(pointer:fine)` e `(hover:hover)` verdadeiros, e `navigator.language` é `pt-BR`.

**Verificação:** sem avisos nos builds (GTK e WPE, debug e release); testes GTK 35, WPE 74,
glove-ui 18; clippy 51/44, sem piora.

**Conferido no Glove em 3/12:** avançar e voltar o vídeo, e ele continua tocando.

**Provável também no 7.16:** o "Something went wrong" depois de muitos redimensionamentos
vinha com o vídeo tocando por mais de um minuto, ou seja, já além do trecho sem atestado. A
mensagem é a mesma. É provável que fosse esta causa, mais do que a memória da placa (que
continua medida lá). Falta conferir no Glove.

**O WebRTC** (`RTCPeerConnection`) não existia no WPE desta máquina: o motor foi compilado
sem ele. Desde o 7.24 ele está ligado.

**Para conferir no Glove, se voltar a acontecer:**
- abrir a Jangada com `JANGADA_WPE_DEBUG=1 GST_DEBUG=2,webkitmseplayer:4` e a saída num
  arquivo, avançar o vídeo e fotografar a mensagem;
- com `--debug 9333`, `http://127.0.0.1:9333` mostra o inspetor da página; na aba Rede, a
  resposta curta dos `videoplayback` depois do salto diz se é o atestado de novo.

**Os testes sem tela** ganharam um teclado virtual (`wlctl tecla CÓDIGO`) e uma sonda pelo
inspetor remoto. O inspetor só responde quando a página já subiu.

### 7.19 A página que congela depois de muito redimensionar

No Glove: redimensionando a janela por um minuto com o YouTube tocando, uma pausa, e mais
redimensionamento, o vídeo parou no último quadro (sem tela preta).

**Reproduzido sem tela** (`seek/redim2.sh`: rajadas de 60 s de arrastos pela borda, 8 s de
pausa entre elas). Na 3ª ou 4ª rajada a página para de mandar quadros, para sempre:
- o `<video>` continua: o relógio anda, o som toca até acabar o que tinha, e o YouTube
  segue no estado "tocando"; o número de quadros do vídeo não sobe mais;
- o log traz, uma vez, "Failed to create EGL image for DMABufs with size 748x648", do
  `AcceleratedSurface.cpp` do WebKit;
- o processo da página não está travado: o laço principal dorme no `poll`.

**O que acontece no motor** (lido no código do WebKit 2.54.3):
- A cada tamanho novo, o `SwapChain` joga fora os buffers e cria os do tamanho novo.
- Se a criação falha, o compositor desenha sem buffer, não manda quadro, e fica no estado
  "em andamento" esperando o `frame done` de um quadro que não foi. Nada mais o tira de lá
  (`ThreadedCompositor::frameComplete`).

**Por que a criação falha.** Não é a memória da placa (740 MiB de 2 GB ocupados no momento
da falha). É o processo da página sem descritores:
- ele estava com **4095 de 4096** abertos, 4025 deles `sync_file` (cercas de GPU);
- sem redimensionar, com o vídeo tocando, ficam uns 237, parados;
- redimensionando, crescem 1,5 a 3 por tamanho novo, e não voltam: nem com o tempo, nem
  trocando de aba, nem com a página parada;
- o WebKitGTK vaza igual (176 → 207 no mesmo teste), e `__NV_DISABLE_EXPLICIT_SYNC=1` não
  muda nada;
- o WebKit destrói todo `EGLSync` que cria: contados com o gdb, 350 criados e 350
  destruídos, nenhum vivo;
- um programa isolado com o mesmo padrão (cercas de GL e nativas, alvos novos por dma-buf a
  cada volta, nas plataformas surfaceless e GBM) não vaza.

Ou seja, a cerca fica aberta dentro do driver da NVIDIA (580.196.07), em alguma situação
que só a composição do WebKit cria. Isso foge do alcance da Jangada.

As medidas, o programa de teste (`driver-nvidia/cerca.c`), o rastreador do gdb
(`driver-nvidia/rastro.py`) e o rascunho do relato à NVIDIA estão em `DRIVER-NVIDIA.md`.

**Por que no Glove é rápido:** o processo da página herda o limite de arquivos abertos da
Jangada. Na sessão do Glove ele é **1024** (o rígido é 4096). Aqui os testes tinham 4096 e
levavam uns 4 minutos de arrasto contínuo; com 1024, cerca de um minuto, como no Glove.

**A correção** (o que dá para fazer da Jangada):
1. **O limite de arquivos** (`main.rs`, os dois motores): a Jangada sobe o limite flexível
   até o rígido (no máximo 65536) antes de qualquer processo do motor nascer, como o
   Firefox e o Chromium. No Glove, de 1024 para 4096: quatro vezes mais redimensionamento
   antes de esgotar. Teste: `o_limite_de_arquivos_sobe_ate_o_rigido`.
2. **A vigia** (`gpu.rs`): se a página na tela não manda o quadro do tamanho novo e a
   Jangada não segura nenhum quadro dela, um segundo depois do último redimensionamento a
   Jangada emite um `buffer_rendered`. Para o WebKit, é o `frame done` que faltava, e o
   motor tenta criar os buffers de novo. As próximas tentativas vêm com 2, 4 e 8 s. Uma
   falha de passagem se resolve na primeira cutucada: medido, a página voltou a mandar
   quadros e o vídeo seguiu.
3. **O encerramento** (`gpu.rs`, `plataforma.rs`): se três cutucadas não trazem o quadro
   (uns 15 s parada), o processo está sem descritores, e cutucar não adianta mais. A
   Jangada encerra o processo da página. A aba vai para "A página parou de responder"
   (o caminho de quando o processo cai), e Tentar de Novo a recarrega num processo novo.
   Medido: o processo novo nasceu com 56 descritores, e o vídeo voltou.

Testes: `a_vigia_cutuca_o_motor_que_nao_mandou_o_tamanho_novo` (os prazos, quem deve o
quadro, a escala fracionária e a hora de encerrar).

**Conferido sem tela, com o limite do Glove** (`prlimit --nofile=1024:4096`, 4 rajadas
de 60 s):
- a Jangada subiu o limite do processo da página para 4096;
- a 1ª falha de passagem foi destravada pela vigia;
- quando o processo esgotou, depois de uns 4 minutos de arrasto, a aba foi para a página
  de erro, e Tentar de Novo trouxe o YouTube de volta.

**O que não resolveu:** mandar ao motor um tamanho por vez (o próximo só depois do quadro
do anterior). Os buffers criados caíram pela metade (1018 contra 1978), mas o vazamento
não diminuiu: ele não acompanha o número de tamanhos. Saiu.

**Verificação:** sem avisos nos builds (GTK e WPE, debug e release); testes GTK 36, WPE 76,
glove-ui 18; clippy 51/44, sem piora.

**Falta:**
- conferir no Glove;
- relatar o vazamento à NVIDIA e ao WebKit, com o programa de teste e os números daqui
  (o rascunho está em `DRIVER-NVIDIA.md`).

  Enquanto isso, o arrasto contínuo por mais de uns 4 minutos ainda leva à página de erro,
  no lugar do congelamento.

### 7.20 O submódulo de volta ao `main` do Fabio (0.2.105)

O Fabio mesclou o PR #4 (a faixa de redimensionar, `5e0c2b5`) em 3/12, no merge `ede31b8`,
e lançou o 0.2.105 por cima:

| Versão | Commit | O quê |
|---|---|---|
| (merge do PR #4) | `ede31b8` | A faixa de redimensionar nas bordas da janela que desenha a própria moldura |
| 0.2.105 | `e81c0b1`, `512b3cf` | O formato no painel de salvar, que troca a extensão do nome (`filebrowser.rs`) |

Nada do 0.2.105 toca o backend Wayland nem o redimensionamento. O `.gitmodules` voltou ao
`fabioaacarneiro/glove-ui`, branch `main`, e o submódulo está no `512b3cf`. O `Cargo.lock`
acompanha as crates do glove-ui no 0.2.105. A branch `jangada/redimensionar` do fork não é
mais usada.

**Verificação:** sem avisos nos builds (GTK e WPE, debug e release); testes GTK 36, WPE 76,
glove-ui 18; clippy 51/44, sem piora.

### 7.21 A fluidez da rolagem em páginas pesadas (feeds e comentários) e os rasgos

O pedido: auditar os engasgos (quadros perdidos, atraso da entrada) e os rasgos (buffer
trocado antes da hora) do porte ao rolar páginas pesadas, com feed infinito e centenas de
comentários.

**Como foi medido.** Uma página sintética e pesada, servida da máquina (sem rede, igual em
toda medição):
- 600 comentários com respostas (uns 13 mil elementos);
- avatares em degradê, sombras, ícones SVG e miniaturas;
- um cabeçalho fixo com `backdrop-filter`, uma animação CSS contínua;
- a rolagem infinita (`IntersectionObserver`) e um ouvinte de `scroll` que lê o layout.

A própria página mede, no `requestAnimationFrame`, o intervalo entre quadros e quanto a
rolagem andou em cada quadro. A Jangada mede o ritmo dos quadros entregues ao compositor
(`JANGADA_WPE_DEBUG`). O roteiro, no labwc sem tela (`wayland-2`), com o mouse virtual:
- 16 s de roda a 25 cliques/s;
- 4 s de rajada a 100 cliques/s;
- 3 gestos de touchpad.

**O que a auditoria conferiu, sem defeito:**
- **A cerca de renderização.** A `GloveDisplay` não pede sincronização explícita
  (`use_explicit_sync`). Por isso o processo da interface do WebKit
  (`AcceleratedBackingStore::frame`) espera a cerca do quadro, sem bloquear, antes de
  entregá-lo à Jangada. Um quadro só chega à subsuperfície com a placa já tendo terminado
  de desenhá-lo: o compositor nunca lê um quadro pela metade. O `take_rendering_fence` da
  Jangada fica só por garantia.
- **O ciclo de vida dos buffers.** Um buffer só volta ao motor (`buffer_released`) no
  `wl_buffer.release` do compositor; até lá o motor desenha nos outros da cadeia dele. O
  próximo quadro só é pedido (`buffer_rendered`) no `frame` do compositor, então há no
  máximo um quadro em voo. Cada quadro vai com o próprio dano (`damage_buffer`), o buffer e
  o recorte num `commit` só (atômico). Não há caminho de escrita num buffer que o
  compositor ainda mostra.
- **O caminho SHM/CPU.** Os pixels são copiados para um `Pixmap` antes de o buffer voltar
  ao motor; a janela desenha a cópia. Sem escrita concorrente.
- **O ritmo** (`ritmo.rs`). A thread `jangada-ritmo` segura o `Mutex` só para ler o estado.
  A thread principal só o toca no ligar e no desligar. A fase vem do `frame` do compositor
  por atômicos. Um tique atrasado não vira rajada (`proximo_tique`).
- **O laço da GLib** (`LacoGlib`). Cada aviso do `poll` despacha as fontes prontas da
  maior prioridade, como a GLib manda. Os eventos do Wayland (o `frame` e o `release` da
  página) vêm pelo calloop, fora da GLib, sem disputar com ela.
- **`JANGADA_SYNC_SCROLL` e os recursos do motor:** os mesmos nos dois motores
  (`recursos_do_motor`).

Medido (antes da correção): a página manteve 58 quadros/s, com o `requestAnimationFrame` em
p95 20 ms e p99 22 ms. A thread principal da Jangada ficou em 3% de CPU, e o processo da
página em 14%. Os intervalos de mais de 100 ms entre quadros só aparecem no carregamento da
página (o JavaScript montando os 13 mil elementos), não na rolagem.

**O defeito: a roda do mouse andava aos trancos.** A Jangada mandava a roda ao motor como
a rolagem do touchpad: os pixels somados dos `wl_pointer.axis`, como deltas precisos. Para
o WebKit (`WebEventFactoryWPE.cpp`), deltas precisos são aplicados de uma vez, sem a
animação da rolagem suave. Cada clique da roda fazia a página saltar uns 38 pt num quadro
e parar no seguinte. Medido: **49% dos quadros da rolagem com a página parada**. A
plataforma Wayland do próprio WPE (`WPEWaylandSeat.cpp`) manda a roda em degraus
(`axis_discrete` e `axis_value120`), sem deltas precisos: o WebKit transforma cada degrau
numa linha e a anima.

**A correção:**
- **glove-ui** (`platform.rs`, `ui.rs`): a janela guarda os degraus da roda de cada quadro
  (`Input::wheel_steps`, do `value120`; um compositor velho, do `discrete`; uma roda de
  alta resolução manda frações). `Ui::wheel_steps_in` os entrega. O touchpad não tem
  degraus. Testes: `wheel_steps_from_value120_or_discrete` e `wheel_steps_over_a_rect`.
- **Jangada** (`wpe/entrada.rs`, `evento_de_rolagem`): a roda vai em degraus, sem deltas
  precisos. O touchpad continua em pixels, com o fim do gesto (`is_stop`). Uma roda sem
  degraus (um compositor que não os manda) também continua em pixels. Teste:
  `a_roda_vai_em_degraus_e_o_touchpad_em_pixels`.

O Glove manda o `value120` da roda (libinput), então a correção vale lá.

**Depois** (a mesma página, o mesmo roteiro; antes → depois):

| | Antes | Depois |
|---|---|---|
| Quadros da rolagem pela roda com a página parada | 49% | 1% |
| Passo por quadro na roda a 25 cliques/s | 0 ou 38 pt, alternando | 43 a 52 pt, constante |
| `requestAnimationFrame` na rolagem (p95 / p99) | 20 / 22 ms | 20 / 22 ms |
| Quadros entregues ao compositor | 58 por s | 57 por s |
| CPU: a thread principal / o processo da página | 3% / 14% | 3% / 18% |
| O touchpad | 6% de quadros parados | 3% |

O motor GTK, na mesma página e no mesmo roteiro, tem 1% dos quadros da roda parados (o GTK
já manda a roda em degraus), com a thread principal da Jangada em 9% de CPU: o WPE agora
rola como ele, gastando menos na janela.

Na rajada de 100 cliques/s, a animação acelera para alcançar o alvo (até uns 460 pt num
quadro): é a rolagem suave do WebKit correndo atrás da roda, não um engasgo. O processo da
página gasta um pouco mais porque agora desenha a animação em vez de saltar.

**Validado no Glove** (informado em 5/12): o avanço do vídeo do YouTube (7.18) e o
redimensionamento da janela, na sessão do Glove.

**Verificação:** sem avisos nos builds (GTK e WPE, debug e release); testes GTK 36, WPE 77,
glove-ui 20; clippy 51/44 (o do glove-ui, 35), sem piora.

O commit do glove-ui (`542ade1`) está na branch `jangada/roda` do fork, para onde o
`.gitmodules` aponta, até ir ao Fabio num PR.

**Falta:**
- conferir a roda no Glove, numa página pesada de verdade (os comentários do YouTube), com
  a tela acesa;
- o PR dos degraus da roda no glove-ui do Fabio.

### 7.22 A terceira recusa de DMA-BUF sem mapeamento para a CPU

O pedido: fechar a decisão do último degrau do recuo, quando o compositor recusa os
buffers DMA-BUF da página e a CPU não consegue mapeá-los (a NVIDIA, ou um compositor que
rejeita todos os formatos).

**Reproduzido** (labwc sem tela, `JANGADA_WPE_RECUSAR_DMABUF=todos`, NVIDIA GT 1030):
- três recusas (`XR24:NVIDIA:0xcdb014`, `0x4fe014`, `0x4fe010`), e as páginas passam à CPU;
- a CPU não lê nenhum quadro (`gbm_bo_map failed`): **16 740 leituras falhas em 15 s**. A
  janela devolvia cada quadro ao motor como mostrado, e ele desenhava o próximo na hora,
  para falhar de novo: um laço cego, com a página em branco e sem aviso (o log só com
  `JANGADA_WPE_DEBUG`).

**Por que não há outro caminho nesta sessão:**
- na NVIDIA, o GBM não mapeia o buffer ladrilhado e nem cria o LINEAR (conferido com um
  programa de teste: `gbm_bo_create_with_modifiers2` com `LINEAR` e `gbm_bo_create` com
  `GBM_BO_USE_LINEAR` falham; o ladrilhado importa, mas o `gbm_bo_map` falha);
- o WebKit decide o transporte dos buffers (GPU ou memória comum) pela placa da display,
  lida uma vez só (`drmMainDevice`, `std::call_once`), e o tipo de buffer quando o processo
  da página nasce (`AcceleratedSurface::SwapChain`). Um processo novo da página também
  viria em DMA-BUF.

**A regra adotada** (`gpu::Modo`, determinística):
1. **1ª e 2ª recusa:** o formato sai da lista, o motor refaz os buffers com o próximo,
   pela GPU (`Normal`);
2. **3ª recusa** (ou nenhum formato sobrando): pela CPU (`Cpu`); onde o driver mapeia (o
   Mesa), a página continua aparecendo;
3. **a primeira leitura que falha no `Cpu`:** `SemCaminho` (`depois_da_leitura`), de vez:
   - nenhuma nova tentativa: o buffer volta ao motor sem o aviso de quadro mostrado, e o
     motor para de desenhar (CPU parada: 0% na Jangada e no processo da página);
   - uma linha no log, sempre: o motivo e o que fazer (`JANGADA_WPE_SHM=1` ou
     `JANGADA_NO_GPU=1`); com `JANGADA_WPE_DEBUG`, também o erro da leitura;
   - a área da página mostra "A página não pode aparecer", com o mesmo texto (traduzido no
     `en.po`);
   - uma recusa atrasada do compositor não reabre o caminho da CPU.

Conferido sem tela: com a recusa de todos, uma linha no log, a CPU parada e o aviso na
área da página. Com `JANGADA_WPE_SHM=1`, a mesma página aparece pela memória comum.

Testes: `a_terceira_recusa_sem_leitura_pela_cpu_para_a_pagina` (os degraus, o limite da
terceira recusa, a leitura que dá certo, a que falha, e que o `SemCaminho` não volta), além
do `recuo_tira_o_recusado_e_desiste_na_terceira`, que já havia.

**Verificação:** sem avisos nos builds (GTK e WPE, debug e release); testes GTK 36, WPE 78,
glove-ui 20; clippy 51/44, sem piora.

### 7.23 O WebRTC fora do motor do pacote

O pedido: fechar a decisão do WebRTC no motor WPE do pacote (o item 5 do "O que falta").

**A decisão:** o motor do pacote sai **sem WebRTC**:
- `ci/motor-slackware.sh` passa `-DENABLE_WEB_RTC=OFF` explícito (antes, ficava no padrão
  do WPE 2.54, que é o mesmo; agora não muda calado se o padrão mudar), com
  `ENABLE_WEB_RTC=ON` para ligar (outro valor para o script com erro);
- ligado, a marca do motor no cache vira `wpe-2.54.3-webrtc`, para um motor sem WebRTC já
  compilado não ser reaproveitado;
- o job `slackware` do `wpe.yml` passa `ENABLE_WEB_RTC=OFF` explícito ao contêiner.

**Por quê:**
- o motor fica menor e não depende, ao rodar, da pilha do WebRTC do GStreamer (o
  `webrtcbin` do gst-plugins-bad, a libnice e o plugin dela, a libsrtp, o SCTP), que o
  Slackware não traz inteira;
- a compilação ligada pede ainda o `gstreamer-webrtc-1.0` e o OpenSSL 3
  (`GStreamerChecks.cmake`);
- o impacto é só o `RTCPeerConnection`: chamadas de vídeo e P2P pelo navegador.
  `getUserMedia`, o áudio, o vídeo e o MSE continuam.

**Conferido aqui** (`MOTOR_SO_CONFIGURAR=1`, com o tarball local):
- com `OFF`: "Disabling USE_GSTREAMER_WEBRTC since ENABLE_WEB_RTC is disabled";
- com `ON`: `USE_GSTREAMER_WEBRTC ON`, o `gstreamer-webrtc-1.0` 1.28.9 e o OpenSSL 3.5
  achados;
- nos dois, nenhuma opção ignorada pelo CMake; `ENABLE_WEB_RTC=talvez` para o script com
  a mensagem de erro;
- `bash -n` e `sh -n` nos scripts, e o YAML do workflow lido sem erro.

**Na Jangada:** nada depende do WebRTC. O `enable_webrtc` dos `Settings` (`src/motor.rs`)
continua ligado: num motor sem WebRTC ele não faz nada, e a página só não acha o
`RTCPeerConnection` (os sites testam e mostram o aviso deles). Nenhum teste usa o
WebRTC, e nenhum código Rust mudou.

### 7.24 O WebRTC ligado no WPE desta máquina

Depois do 7.23, o WebRTC passou a ser ligado (é importante num navegador moderno). O
motor do sistema foi recompilado com ele; o do pacote continua desligado por ora.

**O que foi preciso, em ordem:**
1. **O `-DENABLE_WEB_RTC=ON`.** O SlackBuild daqui tinha só o `-DUSE_GSTREAMER_WEBRTC=ON`,
   que depende do primeiro e foi desligado calado pelo CMake: o pacote `-1` não tinha o
   `RTCPeerConnection` (nem a `libgstwebrtc` ligada à biblioteca).
2. **O plugin `srtp` do GStreamer**, que faltava: a libsrtp2 2.5.0 (SlackBuilds; a série
   1.x, a `libsrtp`, é a antiga) e o `gst-plugins-bad-free` recompilado depois dela (pacote
   `-3`). A recompilação parou no plugin `wpe` do GStreamer, que usa a API antiga do WPE
   (`webkit_web_view_backend_new`), desligada aqui: `-D wpe=disabled` (o pacote anterior
   também não o tinha). Agora há os cinco: `webrtc`, `nice`, `dtls`, `sctp` e `srtp`.
3. **A librice** (`-DUSE_LIBRICE=ON`). Com o pacote `-2` (sem ela), o `RTCPeerConnection`
   existia, mas a conexão nunca saía de "new": o ICE rodava com a libnice no processo da
   página, que a caixa de areia põe num namespace de rede próprio só com o `lo` (conferido
   pelo `/proc`), e a libnice ignora o `lo`. Com a librice, o ICE roda no processo de rede,
   como no WebKitGTK daqui (que já a tinha). Pacote `-3`.

**Conferido** (labwc sem tela, uma página local com duas `RTCPeerConnection`: o vídeo de
um `<canvas>` e uma mensagem pelo canal de dados):

| | WPE `-3` | WebKitGTK |
|---|---|---|
| Só o canal de dados | conectado, mensagem entregue | conectado, mensagem entregue |
| Vídeo e dados, `max-bundle` | conectado, VP8 320×240, mensagem entregue | igual |
| Vídeo e dados, `balanced` (o padrão) | o vídeo passa, mas a conexão fica em "connecting" e o canal não abre | igual |

O último caso é um limite do `webrtcbin` do GStreamer ("Balanced bundle policy not
implemented yet"), não do porte: os dois motores falham igual. Os sites de chamada (Meet,
Jitsi, Discord) usam `max-bundle`.

**Falta:** uma chamada real com câmera e microfone no Glove. O WebRTC no motor do pacote
foi ligado no 7.25.

### 7.25 O WebRTC no motor do pacote

O pedido: levar o WebRTC, conferido no 7.24 no motor desta máquina, ao motor do pacote
(`ci/motor-slackware.sh`, no contêiner do Slackware -current).

**O que muda:**
- **O ICE pela libnice, sem a librice.** O motor do pacote é compilado sem a caixa de areia
  (`-DENABLE_BUBBLEWRAP_SANDBOX=OFF`: o Slackware não tem o bubblewrap), então o processo
  da página vê a rede de verdade, e a libnice do Slackware (com o plugin `nice`) serve. A
  librice, obrigatória com a caixa de areia (7.24), não está no Slackware:
  `-DUSE_LIBRICE=OFF` explícito.
- **O SRTP junto no motor** (`ci/srtp-motor.sh`, novo). O Slackware não traz a libsrtp2, e
  o `gst-plugins-bad-free` dele vem sem o plugin `srtp`. O script compila a libsrtp2 2.5.0
  (com o OpenSSL) e só o plugin `srtp` do gst-plugins-bad 1.28.9, os dois conferidos pela
  soma, e os põe em `lib/` e `lib/gstreamer-1.0/` do motor. Roda antes da compilação do
  motor e, antes de baixar qualquer coisa, confere pelo `pkg-config` o resto do WebRTC
  (`gstreamer-webrtc-1.0`, `gstreamer-rtp-1.0`, OpenSSL 3, `nice`) e que o GStreamer do
  sistema é o 1.28 ou mais novo, com a lista do que falta.
- **A Jangada acha o plugin.** Com o motor do pacote (o mesmo teste do `LD_LIBRARY_PATH`),
  ela põe `/usr/lib/jangada/motor/lib/gstreamer-1.0` na frente do `GST_PLUGIN_PATH` (ou do
  `GST_PLUGIN_PATH_1_0`, que o GStreamer lê no lugar dele, se houver). Os processos do
  motor herdam o ambiente. Teste: `a_pasta_do_motor_vai_na_frente_uma_vez`.
- **O CI:** o `ci/slackware.sh` grava o rpath do motor no plugin e, com o pacote instalado,
  confere que os plugins `webrtc`, `nice`, `dtls`, `sctp` e `srtp` carregam; o job
  `slackware` do `wpe.yml` passa `ENABLE_WEB_RTC=ON`; as chaves do cache do motor (no
  `wpe.yml` e no `slackware.yml`, que usa o mesmo script para o WebKitGTK) incluem o
  `ci/srtp-motor.sh`. `ENABLE_WEB_RTC=OFF` continua possível, com a marca
  `…-sem-webrtc`.

**Conferido aqui:**
- o `ci/srtp-motor.sh` inteiro, em 8 s: o plugin carrega (`gst-inspect-1.0` mostra o
  `srtpenc` e o `srtpdec`), liga-se à libsrtp2 do motor, que se liga ao `libcrypto` do
  sistema, e o rpath fica só `/usr/lib/jangada/motor/lib`;
- a mensagem quando falta dependência (com um `pkg-config` vazio);
- o `ci/motor-slackware.sh` até o fim do CMake (`MOTOR_SO_CONFIGURAR=1`): o SRTP montado
  antes, `USE_GSTREAMER_WEBRTC ON` e nenhuma opção ignorada;
- `bash -n` e `sh -n` nos scripts, e o YAML dos dois workflows.

**Não conferido:** a compilação inteira no contêiner (o job manual `slackware`) e uma
chamada com o motor do pacote, ou seja, o ICE pela libnice sem a caixa de areia. No WPE
desta máquina ele não dá para conferir: com a caixa de areia, a libnice só vê o `lo`
(7.24).

**Verificação:** sem avisos nos builds (GTK e WPE, debug e release); testes GTK 37, WPE 79,
glove-ui 20; clippy 51/44, sem piora.

### 7.26 A auditoria de todo o código sob a Regra Manteiga

O pedido: auditar todo o código da Jangada (`src/`, `ci/` e a ligação com o glove-ui) atrás
de vazamentos de memória e de descritores, falhas de ciclo de vida da FFI, do GObject e do
Wayland, corridas, `unwrap`/`expect` perigosos e defeitos latentes, sob a Regra Manteiga
(`PORTE-WPE.md`, seção 0), e conferir tudo de forma dinâmica.

**Como foi feito:**
- **Estático:** os 53 blocos `unsafe` (cada um com a posse do que toca), os `unwrap`/`expect`
  fora dos testes, as travas (`Mutex`, `RwLock`), as threads, os descritores (`OwnedFd`,
  `from_raw_fd`, a cerca de render: o `WPEBuffer` é dono dela, conferido no código do WPE
  2.54.3) e cada sinal que guarda a página (`view.clone()` dentro de um `connect_*`).
- **Dinâmico:** um script abre e fecha 40 abas (Ctrl+T, Ctrl+W, pelo teclado virtual do
  labwc sem tela) e anota, a cada 10, os descritores da Jangada (por tipo), a memória, as
  threads e os processos de página; e, numa versão instrumentada só para isso, se o
  `WebView` e a `GloveView` de cada aba eram finalizados.

**Defeitos encontrados e corrigidos:**

1. **Cada aba fechada deixava a página inteira viva** (os dois motores). Medido: no WPE, um
   descritor `/dmabuf:` a mais por aba (75 → 105 em 30 ciclos), porque a `GloveView` ficava
   com o último buffer; a instrumentação mostrou 7 `GloveView` vivas com uma aba aberta, e
   o `WebView` fechado com 5 referências (9 no WebKitGTK), nunca finalizado. As causas:
   - os canais de mensagens do `UserContentManager` (o mundo da Jangada, o das páginas de
     extensão e o dos scripts de conteúdo) guardavam a página: a página segura o gerente,
     o gerente o sinal, o sinal a página. O `run_dispose` da página solta os sinais dela,
     não os do gerente. Agora todos passam por `motor::ao_receber`, com referência fraca
     (a janelinha já fazia assim, à mão);
   - no WebKitGTK, também o soltar arquivos (`arquivos::ligar_soltar`): os quatro sinais
     do `DropTarget` guardavam a página. Agora a página vem do widget do próprio alvo.

   Depois: o `WebView` e a `GloveView` são finalizados ao fechar a aba, e os 40 ciclos não
   mudam nada:

   | | descritores (ciclo 0 → 40) | memória da Jangada (10 → 40) |
   |---|---|---|
   | WPE, antes | 75 → 105 em 30 ciclos (+1 DMA-BUF por aba) | — |
   | WPE, depois | 74 → 74 (73 cinco segundos depois) | 269 028 → 268 984 kB |
   | WebKitGTK, depois | 83 → 85 → 83 | 472 312 → 472 656 kB |

   No WebKitGTK os descritores não cresciam antes (o quadro não fica com a página), mas a
   página vazava do mesmo jeito. Teste: `o_canal_de_mensagens_nao_segura_a_pagina` (com uma
   referência forte, ele falha).
2. **Uma thread que caísse segurando uma trava derrubava a janela.** As listas do torrent
   (`LISTA`, `ERRO`, `LENDO`) e a dos sites sem escudos (`RwLock`) eram lidas com
   `.unwrap()`: um pânico numa linha à parte envenenava a trava, e a próxima leitura (a
   janela, de segundo em segundo) entrava em pânico também. Agora são lidas mesmo
   envenenadas (os dados são sempre inteiros); e o `LENDO` do torrent volta a `false` num
   `Drop`, também num pânico (antes a lista nunca mais era relida). Teste:
   `a_trava_envenenada_continua_lendo`.
3. **O laço da GLib não soltava o contexto se a thread do `poll` não nascesse.** O
   `g_main_context_acquire` ficava pego e a batida, que assume no lugar, não o tinha. Agora
   ele é solto (`g_main_context_release`) antes de voltar.

**Conferido e sem defeito:**
- os buffers e descritores da GPU (`wl_buffer` destruído quando o motor solta o buffer,
  quando a criação chega depois de a aba fechar e quando a aba sai; a cerca fechada num
  `OwnedFd`; a tabela de formatos lida com `pread` num `File`);
- os `unwrap` que sobram fora dos testes (em `gpu.rs`) vêm depois de conferir que há valor;
- a thread do ritmo (o `dispose` a acorda e espera) e as travas dela (já toleravam o
  envenenamento);
- a janelinha das extensões (referências fracas desde antes) e as listas da janela do WPE
  (todas fracas);
- o `clippy`: os 51/44 avisos são de estilo (`if` aninhados que dá para juntar, `&` a
  mais), nenhum de recurso ou de correção. Aplicados à força, os `if` juntados ficavam com
  o recuo errado (o projeto não usa o `rustfmt`), então ficaram como estão.

**Fica como risco conhecido (só com extensões):** uma mensagem de extensão cujo ouvinte
aceitou responder e nunca respondeu (`ponte::ESPERAS`) guarda a resposta pendente até a
Jangada fechar, como uma porta aberta no Chrome.

**Regra Manteiga:** a parte 4 (higiene de recursos) pela medida acima; as partes 1 a 3
(fluidez, quadros inteiros, falha sem laço em falso) seguem como medidas no 7.21 e no 7.22:
as correções não tocam o caminho dos quadros (só quem segura a página e as travas).

**Verificação:** os quatro builds (WebKitGTK e WPE, depuração e release) sem nenhum aviso; os testes passam (39 no WebKitGTK, 81 no WPE, 20 no glove-ui; dois novos: `o_canal_de_mensagens_nao_segura_a_pagina` e `a_trava_envenenada_continua_lendo`); o `clippy` não piorou (51 no WebKitGTK, 44 no WPE; o glove-ui não mudou, 35).

### 7.27 O flick nas miniaturas dos relacionados do YouTube

O pedido: na sessão real do Glove, com a rolagem e a navegação no YouTube já fluidas,
apareciam flicks pontuais na faixa lateral dos vídeos relacionados, ao lado dos
comentários. Havia um vídeo gravado (`flick_em_comentario_youtube.mp4`, na pasta da
Jangada, fora do Git).

**O que o vídeo mostra.** É uma gravação de celular apontado para a tela: 2,9 s, 854×480,
30 quadros/s, 87 quadros. A página fica parada nos comentários, e o mouse passeia sobre
eles. Os 87 quadros foram extraídos e medidos um a um (a fração de pixels de imagem em
cada miniatura da faixa lateral e a de texto escuro nos comentários):

| quadros | miniaturas 1 a 3 | miniatura 4 | miniatura 5 |
|---|---|---|---|
| ímpares, 1 a 79 | presentes | 43–56% | 11–15% |
| pares, 2 a 78 | presentes | 6–19% (a imagem some; a duração e o título continuam) | 2–8% |
| 80 a 87 | presentes | 40–47% | 11–15% |

As duas últimas miniaturas aparecem e somem **exatamente** a cada quadro da câmera,
durante 79 quadros seguidos, e depois ficam. Só a imagem some: o texto da duração em cima
dela e o título ao lado ficam. Num quadro isolado (o 31), o texto dos comentários aparece
desbotado.

**O que isso quer dizer.** Uma alternância tão regular não é corrida de sincronização (que
seria irregular). É conteúdo determinístico diferente entre dois buffers que revezam a 30
quadros/s, o ritmo de um vídeo do YouTube tocando. Um deles tem a região como era antes
de as duas miniaturas carregarem.

**O que foi descartado** (no código e por medida):
- **A cerca de render.** Com o EGL da NVIDIA (`EGL_ANDROID_native_fence_sync`), o processo
  da página exporta a cerca e não espera a GPU. Mas, sem sincronização explícita na
  display (o padrão da `GloveDisplay`), o processo da interface do WebKit espera a cerca
  antes do `render_buffer` (`AcceleratedBackingStore::frame`, `m_fenceMonitor`), e o buffer
  só chega à Jangada pronto.
- **A devolução dos buffers.** O buffer só volta ao motor no `wl_buffer.release` do
  compositor, e a chave de cada buffer é um contador guardado no próprio `WPEBuffer` (não
  se repete).
- **A janela por cima.** A subsuperfície da página fica embaixo da janela, e a janela
  limpa o furo inteiro a cada quadro dela.
- **O dano do lado do compositor.** A Jangada manda o dano em pixels do buffer
  (`damage_buffer`). O smithay 0.7 do Glove o converte com o recorte e a escala do
  viewport, e o elemento de cantos arredondados do Glove (`cantos::Rounded`) repassa o
  dano e o contador de commits da superfície sem mexer.
- **A reprodução sem tela.** No labwc sem tela, na mesma placa (GT 1030, driver 580), a
  coluna lateral foi comparada captura a captura com o mouse passeando sobre os
  comentários. Nenhuma diferença em escala 1 (60 capturas com a página parada, 60 com o
  vídeo tocando, 80 com miniaturas novas carregando) nem em escala 2, como no Glove (64
  capturas, com o `wlctl` ganhando um comando para mudar a escala da saída).

**A causa provável: o redesenho parcial do WebKit 2.54.** O WPE 2.54 vem com
`PropagateDamagingInformation`, `UnifyDamagedRegions` e
`UseDamagingInformationForCompositing` ligados. Com o último, cada buffer da cadeia de
troca só redesenha o dano acumulado desde a última vez que **ele** foi usado
(`SwapChainDamageTracker`) e confia no resto do que já tinha. Uma mudança cujo dano o
motor não coleta (uma imagem que termina de decodificar, por exemplo) não entra em
nenhum buffer antigo. Só um buffer novo, que o motor cria e pinta por inteiro quando
muda a quantidade de buffers, a mostra. Com dois buffers revezando, um tem a miniatura e
o outro não, até algo danificar aquela região de novo (os quadros 80 a 87). Isso depende
do momento em que o dano escapa, o que explica o labwc não reproduzir.

**A correção.** No motor WPE, a Jangada desliga `UseDamagingInformationForCompositing`
(`motor::recursos_padrao`). Cada quadro redesenha o buffer inteiro: um buffer nunca fica
com uma região antiga. O dano continua indo ao compositor
(`PropagateDamagingInformation`), que segue repintando só o que mudou. O WebKitGTK não
muda (os buffers dele passam pelo GTK, e o flick não foi visto lá).

**O custo** (labwc sem tela, escala 2, uma rajada de 4,8 s de rolagem nos comentários):

| | CPU do processo da página | quadros/s | maior pausa |
|---|---|---|---|
| redesenho parcial (antes), duas rodadas | 143%, 142% | 57, 56 | 35, 55 ms |
| buffer inteiro, por variável, duas rodadas | 142%, 143% | 56, 57 | 45, 42 ms |
| buffer inteiro, o binário novo | 127% | 57 | 43 ms |

Nenhuma piora na fluidez (a parte 1 da Regra Manteiga). E a faixa lateral seguiu estável
em escala 2 com o binário novo (44 comparações).

**Teste:** `o_wpe_redesenha_o_buffer_inteiro`: no WPE o redesenho parcial sai e o dano para
o compositor fica; no WebKitGTK nada muda.

**Conferido no Glove** (7/12, o binário novo): uma gravação de tela do próprio Glove, de
67,7 s (1693 quadros a 25 por segundo), rolando os comentários de dois vídeos do YouTube,
com a faixa lateral e os vídeos tocando. Cada quadro foi comparado com o anterior e o
seguinte, atrás do que muda num quadro e volta no outro: **nenhum** na faixa lateral nem nos
comentários (no vídeo de antes eram 79 seguidos em 2,9 s, só na faixa lateral). O usuário
achou a fluidez boa.

**Se voltar:** comparar com o mesmo cenário do vídeo. Para comparar, o redesenho
parcial volta com `JANGADA_FEATURES=UseDamagingInformationForCompositing=1`. Se o flick
continuar sem ele, a causa está depois da Jangada (no Glove ou na placa), e os próximos
passos são abrir o Glove com `GLOVE_NO_SCANOUT=1` (tudo composto, nada direto nos planos da
placa) e testar com `JANGADA_WPE_SHM=1` (a página pela CPU, desenhada pela janela).

**Regra Manteiga:** parte 2 (nenhum quadro com região antiga) pela correção, com a causa
conferida no código do WebKit; parte 1 (fluidez) pela medida acima.

**Verificação:** os quatro builds (WebKitGTK e WPE, depuração e release) sem nenhum aviso; os testes passam (40 no WebKitGTK, 82 no WPE, 20 no glove-ui; um novo: `o_wpe_redesenha_o_buffer_inteiro`); o `clippy` não piorou (51 no WebKitGTK, 44 no WPE, 35 no glove-ui). Os quadros extraídos do vídeo e as capturas foram apagados.

### 7.28 A câmera e os erros de DTLS/SRTP

O pedido: com a câmera virtual DroidCam ligada (`v4l2loopback`, `/dev/video0`, `YU12`
640×480 a 30 quadros/s, lida sem erro pelo GStreamer do sistema):
- no WPE, `getUserMedia({video: true})` dava `OverconstrainedError`, e nenhum
  `videoinput` aparecia (o microfone, sim);
- no WebKitGTK, a imagem aparecia e congelava, e o processo da página enchia o terminal de
  erros críticos do `webrtcbin` (`tried to set connection-id after disabling DTLS`,
  `self->srtp_enc`, `certificate != NULL` e outros).

**A câmera no WPE: o WebKit 2.54 não lista câmera nenhuma.** No 2.54 a lista de câmeras vem
só do portal de câmera (`org.freedesktop.portal.Camera`) com o PipeWire
(`PipeWireCaptureDeviceManager`); o motor não procura mais o `/dev/video*` pelo v4l2. E, no
WPE, esse caminho está desligado no código:

```cpp
// Source/WebCore/platform/mediastream/gstreamer/PipeWireCaptureDeviceManager.cpp (2.54.3)
#if PLATFORM(WPE)
    callback();
    return;
#endif
```

Com zero câmeras, qualquer pedido de vídeo dá `OverconstrainedError`. O microfone segue pelo
monitor de dispositivos do GStreamer, por isso aparece. Conferido no binário: a
`libwebkitgtk-6.0.so.4` tem o caminho do PipeWire, a `libWPEWebKit-2.0.so.1` não. Não são
a causa: a caixa de areia (ela liga `/dev/video*` ao processo da página), o
`GST_PLUGIN_PATH`, o grupo `video` e os ajustes da Jangada (`enable_media_stream` e
`enable_webrtc` nos dois motores).

No WebKit atual (o `main`, em dezembro de 2026) o bloqueio já saiu: o mesmo código vale para
o WPE. A câmera no WPE chega com a próxima versão estável. Um patch no WPE do sistema não
serve (todas as distros precisariam dele). No motor que a Jangada empacota
(`ci/motor-slackware.sh`), trazer a correção do WebKit atual é possível, porque só afeta o
pacote da Jangada; a decisão ficou para depois.

Nos dois motores, a câmera também pede o PipeWire e o portal de câmera rodando na sessão.
Nesta máquina não roda PipeWire (só `pulseaudio --system`), e o portal responde
`IsCameraPresent = false`.

**Os erros de DTLS/SRTP no WebKitGTK: o plugin `srtp` tinha sumido do sistema.** Uma
atualização do sistema (`slackpkg`, 7/12 às 09:14) trocou o `gst-plugins-bad-free-1.28.9-3`,
compilado aqui com o SRTP (7.24), pelo `-2` oficial, que não o tem. Sem o `srtpenc` e o
`srtpdec`, o `dtlssrtpenc` não monta a parte de dentro: todos os erros do terminal vêm
daí. Isso quebra a mídia de qualquer `RTCPeerConnection`, nos dois motores; o vídeo que vem
pela conexão fica parado no primeiro quadro.

Com o pacote `-3` reinstalado, a página de teste do 7.24 (um canvas animado indo de uma
`RTCPeerConnection` a outra, com vídeo e canal de dados, em `max-bundle`), no labwc sem tela:

| motor | rodadas | ICE e DTLS | quadros de vídeo recebidos | erros `CRITICAL` |
|---|---|---|---|---|
| WebKitGTK | 2 de 2 | conectados | 107 e 122 (VP8, 320×240) | 0 |
| WPE | 8 de 9 | conectados | 106 a 122 | 0 |

A rodada do WPE que falhou foi a primeira: o ICE ficou em `checking` e a página esgotou o
prazo, sem nenhum erro no log. As oito seguintes passaram, inclusive com perfis zerados; a
falha não se repetiu.

A prévia local da câmera (um `getUserMedia` sem conexão) não passa por DTLS nem SRTP. Se
ela congela, a causa é outra (o PipeWire ou o DroidCam), e fica para medir com o PipeWire
rodando.

**Para o sistema não trocar o pacote de novo:** pôr `gst-plugins-bad-free` em
`/etc/slackpkg/blacklist`, e compilar o pacote local com um `BUILD` diferente do oficial (o
SlackBuild local está com `BUILD=2` por padrão).

Nenhum arquivo do código mudou.

### 7.29 O PDF vetorial nativo: o motor WPE remendado (`motor/wpewebkit`)

O PDF do WPE era a imagem da página (7.4): sem texto selecionável, sem links e pesado. O
WPE 2.54.3 não tem nenhum caminho de impressão (a `libWPEWebKit` só exporta
`webkit_settings_*_print_backgrounds`), mas o código do WebKit tem quase tudo: a paginação
com o CSS de impressão (`PrintContext`, `WebPage::beginPrinting`/`computePagesForPrinting`)
compila no WPE, e o gerador de PDF do Skia (`SkPDF`) entra na `libskia` embutida. Faltava
quem os chamasse: no WebKitGTK é a `WebPrintOperationGtk`, presa ao GTK só pelas opções.

**O motor como submódulo.** O código do WPE 2.54.3 (o tarball de wpewebkit.org, conferido
pela soma) virou o submódulo `motor/wpewebkit` (`darkstarfire/wpewebkit`): o commit
`d3f1c4c` é o tarball intacto, e a branch `jangada-impressao-pdf` leva os remendos:
- `WebPrintOperationWPE` (`WebProcess/WebPage/wpe/`): as páginas do `PrintContext` num
  `SkPictureRecorder` cada, e o PDF pelo `SkPDF::MakeDocument`, com papel, margens e escala
  do `PrintInfo` (que ganhou `paperSize` e `PrintMode` no WPE, sem tipos do GTK). Pela API,
  uma página por *idle*; no `window.print()`, todas de uma vez (o processo da página está
  parado na mensagem síncrona, e um laço aninhado travaria os dois lados). A resposta sai
  sempre, também com erro quando a operação é destruída antes do fim. As margens do `@page`
  valem no desenho, como já valiam na paginação. (Dois defeitos da classe do GTK não vieram:
  o `m_pages.clear()` depois de a operação ser destruída, e o fuso dos metadados
  multiplicado por 60 em vez de dividido.)
- As guardas de `PLATFORM(GTK)` da impressão (`DrawPagesForPrinting`, `WebPage`,
  `WebPageProxy`, os erros `WEBKIT_PRINT_ERROR`) passaram a `GTK || WPE`.
- A API: `webkit_web_view_print_to_pdf()`/`_finish()` (o PDF em `GBytes`, sem cópia; uma
  operação por vista; cancelável) e o sinal `WebKitWebView::print` para o `window.print()`:
  a página espera os PDFs que os *handlers* começam e imprime o frame que chamou.
- O Skia: `SK_PDF_USE_HARFBUZZ_SUBSET` com a `harfbuzz-subset` (o componente `Subset` no
  `FindHarfBuzz.cmake`, exigido no WPE): sem ele o PDF levava as fontes inteiras.
  `GraphicsContextSkia` ganhou os links (`setURLForRect`, `setDestinationForRect`,
  `addDestinationAtPoint`, `supportsInternalLinks` pelo `SkAnnotation`), que eram vazios
  também no WebKitGTK; só http(s), `mailto:`, ftp e `tel:`, nunca `javascript:`.
- As fotos: `fEncodingQuality` 85 no `SkPDF`: imagens opacas em JPEG, as com transparência
  em `Flate` com a máscara.
- O WebRTC: `ENABLE_WEB_RTC` ligado por padrão no WPE, e as câmeras pelo portal e o
  PipeWire (o `PipeWireCaptureDeviceManager` devolvia a lista vazia no WPE).

**A Jangada** (`src/wpe/imprimir.rs`): Salvar como PDF, Ctrl+P e o `window.print()` (pelo
sinal `print`, em qualquer frame) passam pela API, procurada no motor carregado (`dlsym`).
A operação começa na hora (dentro do sinal, o PDF pega o que a página preparou no
`beforeprint`); o arquivo é gravado numa thread à parte, primeiro com outro nome, e só se
for um PDF inteiro; um PDF por vez. O de imprimir fica em `$XDG_RUNTIME_DIR/jangada`
(também na janela privada) e sai quando a folha Imprimir fecha; os restos de Jangadas
fechadas saem ao abrir. Uma aba que mostra um PDF (o PDF.js do motor) salva e imprime o
arquivo original (`webkit_web_resource_get_data`), também num motor sem o remendo. Num WPE
sem o remendo, imprimir uma página dá o aviso "Este motor WPE não gera PDF (falta o remendo
de impressão)", nunca um PDF de imagem. Saíram o `wpe/pdf.rs` e a dependência
`miniz_oxide`.

**O CI**: o `ci/motor-slackware.sh` compila o WPE do submódulo (busca-o se faltar, confere
a versão, recusa mudanças fora de um commit, confere a `harfbuzz-subset`) numa pasta
temporária, fora da árvore; o commit do submódulo entra na marca do motor e na chave do
cache dos workflows. O `SOURCE` dos pacotes aponta o código exato do motor modificado
(LGPL). O Arch continua com o `wpewebkit` do sistema, sem o remendo.

**Conferido** (com o motor compilado aqui, instalado à parte): um teste sem tela (a WPE
Platform *headless*) pela API e pelo `window.print()`: PDF A4 sem imagem de página,
`pdffonts` com todas as fontes embutidas em subconjunto e com Unicode (inclusive CJK e
emoji), o texto extraível, o `@media print` aplicado, o texto do `beforeprint` no PDF e o
`@page` nas margens; links `/URI` (http, `mailto:`) e a âncora interna como `/Dest` para a
folha certa; o PDF aberto numa aba igual ao arquivo (`cmp`). Pela Jangada, em páginas
reais: br-linux.org de 3,36 MB para 0,73 MB (as imagens de 3,09 MB para 0,40 MB) com 189
links; a página do uBlock de 184 KB para 123 KB com 26 links; os links clicados funcionam.
A Jangada com o motor WPE compila sem avisos e passa nos testes (81).

**Limites que ficam:** sites sem CSS de impressão que espremem a coluna na largura da folha
(o br-linux.org dá 43 folhas); linhas cortadas entre folhas dentro de *flex* e *grid* (a
fragmentação do WebKit); a câmera sem PipeWire (direto pelo V4L2) ficou para depois.

### O que falta para trocar o motor padrão
1. Na sessão do Glove com a tela acesa, o que ainda não foi conferido com a mão:
   - a alça de redimensionar do canto (7.16);
   - o arrasto ainda pouco suave, e o vídeo preto depois de muitos redimensionamentos
     (7.16): os logs de lá;
   - a página que congelava depois de muito redimensionar (7.19): agora ela não congela
     mais; se o processo esgotar, vai para a página de erro;
   - a lista do `<select>`;
   - enviar arquivo (`<input type="file">`);
   - soltar e colar arquivos na página;
   - a inércia do touchpad;
   - a roda do mouse em degraus, com a rolagem suave, num feed de verdade (7.21);
   - uma chamada WebRTC de verdade, com câmera e microfone (7.24).

   Já conferidos (7.3, 7.5 a 7.7, 7.13, 7.14):
   - a janela redimensionada pela faixa das bordas, sem o efeito elástico;
   - a página pela GPU, os cliques, o menu de contexto e a barra de menus;
   - a rolagem rápida e a janelinha das extensões;
   - a troca de abas, a seleção, copiar e colar;
   - acentos e cedilha, Ctrl+clique e Shift+clique;
   - a tela cheia do vídeo com Esc, e o vídeo em 1080p;
   - avançar e voltar o vídeo do YouTube, que continua tocando (7.18, em 3/12);
   - o redimensionamento da janela (informado em 5/12, 7.21).
2. O inspetor com o sandbox ligado (ver 4.1) e o IME quando o Glove tiver
   `zwp_text_input_v3`; o toque no glove-ui (`wl_touch`) quando houver onde testar.
3. O ritmo dos quadros (7.8) conferido no Glove de verdade com a tela acesa, e numa tela
   de mais de 60 Hz (a troca de abas, 7.9, já foi conferida no Glove em 2/12, 7.13); a sincronização explícita quando o Glove tiver o protocolo.
4. O recuo do buffer recusado conferido num driver Mesa (o último degrau, pela CPU). Na
   NVIDIA a decisão está tomada (7.22): sem mapeamento, a página para com o aviso; ler o
   buffer pela GPU (EGL) seria um caminho a mais, não uma pendência.
5. Os pacotes com o motor WPE (7.11):
   - a compilação inteira do motor WPE, pelo job manual `slackware` do `wpe.yml` (aqui só
     foi até o CMake);
   - o motor junto no `.deb`/`.rpm` para o Debian trixie, o Ubuntu e o Fedora, que não
     têm o WPE 2.54 com a WPE Platform;
   - o WebRTC do motor do pacote (7.25) conferido de verdade: a compilação no CI e uma
     chamada com a libnice, sem a caixa de areia;
   - a câmera no WPE (7.28): o motor remendado (`motor/wpewebkit`, 7.29) lista as câmeras
     pelo portal e o PipeWire, como o WebKitGTK; falta conferir numa sessão com PipeWire.
     No WPE do sistema, ela vem com a próxima versão estável;
   - os pacotes com o motor do submódulo `motor/wpewebkit` (7.29): a compilação no CI
     (Debian, Fedora e Slackware) ainda não rodou.

## 1. Estado do Git

| Repositório / branch | Situação |
|---|---|
| Jangada `jangada-WPEWebKit` (**ativa**, no GitHub; antes `port/wpe-webkit-glove-ui-fork`) | 66 commits sobre o `master`: os do porte, desde o `d16378f` (Jangada 2.2.1), e o merge `4222154` do `master` até o `2ed8df3` (2.2.2, 2.2.3 e `JANGADA_USER_AGENT`) |
| Jangada `port/wpe-webkit` (apagada do GitHub) | Parou em `8b0b7f1`: os 6 commits iniciais e o relatório da auditoria, todos já nesta branch (o relatório como `0dc52f1`). O submódulo dela apontava para `fabioaacarneiro/glove-ui`, onde o commit `6608a3a` não existe, e um clone novo com submódulos falhava |
| glove-ui `main` (no fork) | `ce4a1c6` (0.2.104, 7.17); o `main` do Fabio já está à frente |
| glove-ui `jangada/redimensionar` (no fork) | `5e0c2b5`: a faixa de redimensionar sobre o `ce4a1c6` (7.14, 7.17), mesclada pelo PR #4; não é mais usada (7.20) |
| glove-ui `main` do `fabioaacarneiro/glove-ui` | `512b3cf` (0.2.105, com o merge `ede31b8` do PR #4, 7.20). Antes, `ce4a1c6` (0.2.104, 7.17) e `ec037d4`, o merge do PR #3: o 0.2.101 com os 6 commits do porte em inglês (`aab194a` a `07e70c8`) |
| glove-ui `jangada/roda` (no fork, **o submódulo**) | `542ade1`: os degraus da roda (`Ui::wheel_steps_in`) sobre o `512b3cf` (7.21); o `.gitmodules` aponta para ela até virar PR e ser mesclada |
| glove-ui `jangada/wpe-dmabuf` (no fork `darkstarfire/glove-ui`) | `0caa427`, o que o submódulo apontava até 2/12: 6 commits rebaseados sobre o 0.2.101 do upstream (7.13). `2b2a99b` (`Ui::wayland()`, `App::events_dispatched`), `26ecd8c` (`Ui::set_fullscreen`, `Ui::is_fullscreen`), `43e9466` (`Ui::raw_keys()`, `Ui::scroll_from_touchpad()`, `App::fd_redraw`), `f47b5dd` (`Ui::right_released()`, `Ui::middle_released()`, `Ui::scroll_stopped()`), `1087acf` (`glove_menu_socket()`), `0caa427` (`Ui::screen()`). Os de antes do rebase (`6608a3a` a `118f92f`, sobre o 0.2.84), para que os commits antigos da Jangada achem o submódulo, ficam na tag `jangada-wpe-sobre-0.2.84` do fork |

Commits do porte, do mais antigo ao mais novo, todos com o autor `darkstarfire`:

| Commit | O quê |
|---|---|
| `2fc7ad2` | Auditoria do motor e do glove-ui, e a equivalência WebKitGTK → WPE |
| `c0ddb15` | A fronteira do motor (`motor_comum`) |
| `069c7c2` | O primeiro corte vertical (`jangada-wpe`, feature `motor-wpe`) |
| `24989ab` | A página aparece (`WPEToplevel`, SHM e a escala do motor) |
| `3efb267` | O caminho da GPU (DMA-BUF numa subsuperfície da janela) |
| `63e03ec` | Documenta o caminho da GPU (3.4) e o estado medido |
| `962b849` | Submódulo `ui`: o glove-ui do fork `darkstarfire` |
| `0dc52f1` | Este relatório (a auditoria de antes das fases) |
| `4ce948f` | Fase 0: entrada em pontos e o erro fora da subsuperfície |
| `5e7106d` | Fase 1: o navegador inteiro no motor WPE |
| `9340c67` | Fase 2: abas, janelinha, tela cheia e arquivos |
| `6dddf73` | Fase 3: entrada crua, foco da janela e a GLib no laço do glove-ui |
| `7c07586` | Fase 4: imprimir e PDF, `window.print()` e o inspetor remoto |
| `8ff154d` | Fase 5: release medido e o `ci/medir-wpe.sh` |
| `9e8178e` | Fase 6: build e pacotes com o motor WPE (opção) |
| `e1bf470` | A janela do motor aceita todas as páginas (o erro GBM); medida sem os escudos compilando |
| `0c2117c` | O relatório com o estado depois das fases 0 a 6 |
| `4222154` | Merge do `master` (2.2.2, 2.2.3, `JANGADA_USER_AGENT`); o `escudos.rs` sem `webkit6` |
| `3279cc9`, `a4c2f71`, `e16ab9f` | O relatório: o merge e o `bwrap` do WPE do sistema |
| `969ed76` | As correções da auditoria antes da tela (7.1) e o submódulo em `625098c` |
| `b5323bd` | O clique vira `click`, o menu das extensões abre a janelinha e a medida conta os quadros (7.2) |
| `27c04db`, `05afb92` | Os quadros SHM na medida e o menu de contexto conferido no Glove (7.3) |
| `ec78c20` | Copiar em iframe de outro site, PDF de página longa e o recuo do buffer recusado (7.4) |
| `dbb4cc3` | A tela cinza do release e a barra de menus fora do Glove; o submódulo em `da7bcde` (7.5) |
| `b44b2df` | A rolagem nos comentários do YouTube medida e o aviso de página sem resposta (7.6) |
| `dcfca95` | A branch passa a se chamar `jangada-WPEWebKit` |
| `816fa6c` | Este relatório atualizado com os testes com a tela |
| `4a95113` | Os cliques dentro da janelinha das extensões (7.7) |
| `7e278c6` | O ritmo dos quadros pelo compositor (`WPEScreenSyncObserver`) e o submódulo com `Ui::screen()` (7.8) |
| `726af1d` | A página transparente ao trocar de aba (7.9) |
| `711d6af` | O guia de compilação e execução do porte (`docs/COMPILAR-WPE.md`, 7.10) |
| `9f5a25b`, `2f1dd49` | O empacotamento e o CI do motor WPE (`wpe.yml`) e a correção do clang (7.11) |
| `4a76790` | Os resultados do CI do motor WPE nas distribuições (7.11) |
| `8c96bd4` | A auditoria do código do porte: o mouse entre a aba e a janelinha, o retido com prazo, o `wl_buffer` da aba fechada, a volta do relógio do compositor e o clippy (7.12) |
| `8fe433d` | O glove-ui sincronizado com o upstream (0.2.101) e o submódulo em `0caa427` (7.13) |
| `3ee5f06` | A troca de abas conferida no Glove de verdade com o glove-ui 0.2.101 (7.13) |
| `5739977` | O painel das extensões conferido no Glove com o glove-ui 0.2.101 (7.13) |
| `fe969fb` | A janelinha das extensões conferida no Glove com o glove-ui 0.2.101 (7.13) |
| `db3fe5b` | O arrastar entre a janelinha e a aba conferido no Glove (7.12, 7.13) |
| `9dbb286`, `ae0b404` | O PR do glove-ui aberto no repositório do Fabio (`fabioaacarneiro/glove-ui#3`) e os commits dele com o e-mail privado do GitHub (7.13) |
| `1050c0e` | O PR #3 mesclado; o submódulo no `main` do `fabioaacarneiro/glove-ui` (`ec037d4`, 7.13) |
| `7daf4e6` | O redimensionamento da janela no WPE: o submódulo na faixa de redimensionar do glove-ui (`f58cfbf`), os testes na sessão do Glove (7.14) |
| `3a74de1` | O redimensionamento sem o efeito elástico: o quadro no tamanho dele e o fundo no que ele não cobre (7.15) |
| `33786a1` | A alça de redimensionar do canto no WPE; o vídeo preto e o arrasto pouco suave medidos (7.16) |
| `a06251d`, `ab404ad` | O glove-ui no 0.2.104 do Fabio, com a faixa de redimensionar rebaseada (`5e0c2b5`, 7.17), e o `Cargo.lock` dele |
| `482465c` | O PR da faixa de redimensionar aberto no repositório do Fabio (`fabioaacarneiro/glove-ui#4`, 7.17) |
| `05a5bc8` | O vídeo do YouTube que parava ao avançar: a página vê mouse e teclado, e a língua do locale (7.18) |
| `6edb376` | A correção do 7.18 conferida no Glove |
| `4e5412b` | A página que congelava depois de muito redimensionar: o limite de arquivos, a vigia do quadro e o encerramento do processo esgotado (7.19) |
| `f55c4b3` | O vazamento de cercas do driver da NVIDIA documentado, com o programa de teste e o rascunho do relato (`DRIVER-NVIDIA.md`) |
| `d84e733` | O submódulo de volta ao `main` do Fabio, no 0.2.105, depois do PR #4 mesclado (7.20) |
| `9e6c686` | A roda do mouse em degraus (a rolagem suave) e a auditoria da fluidez e dos rasgos em páginas pesadas (7.21) |
| `5dee529` | A terceira recusa de DMA-BUF sem mapeamento para a CPU: o último degrau para a página com o aviso (7.22) |
| `c6b754f` | O WebRTC fora do motor do pacote: `-DENABLE_WEB_RTC=OFF` explícito no script e no CI, `ENABLE_WEB_RTC=ON` opcional (7.23) |
| `248c98b` | O WebRTC ligado no WPE desta máquina, com a librice, e conferido nos dois motores (7.24) |
| `b5b2ba5` | O WebRTC ligado no motor do pacote: a libnice do Slackware, a libsrtp2 e o plugin `srtp` junto no motor (`ci/srtp-motor.sh`), o `GST_PLUGIN_PATH` da Jangada (7.25) |
| `3c0cc95` | A auditoria de todo o código sob a Regra Manteiga: a página que ficava viva depois de fechar a aba (um DMA-BUF a mais por aba no WPE), as travas envenenadas e o contexto da GLib (7.26) |
| `5f96835` | O flick nas miniaturas dos relacionados do YouTube: no WPE, cada quadro redesenha o buffer inteiro (`UseDamagingInformationForCompositing` desligado) (7.27) |
| `72e358e` | O flick do 7.27 conferido no Glove: 67 s de gravação sem nenhum flick |
| (o seguinte) | A câmera e os erros de DTLS/SRTP: o WebKit 2.54 não lista câmeras no WPE, e o plugin `srtp` que uma atualização do sistema tirou (7.28) |
| branch `jangada-WPEWebKit-pdf-vetorial` | O PDF vetorial nativo: o WPE 2.54.3 como submódulo `motor/wpewebkit` (`darkstarfire/wpewebkit`, branch `jangada-impressao-pdf`) com o remendo de impressão, a Jangada usando a API dele (`src/wpe/imprimir.rs`) e o CI compilando o motor do submódulo (7.29) |

A branch local `backup/port-wpe-antes-do-autor` já foi apagada.

## 2. O que já está feito

**Build e testes** (conferidos de novo em 2 de dezembro de 2026, com o glove-ui 0.2.101, 7.13)
- Padrão (WebKitGTK, `cargo test`): sem avisos, 35 testes passando; clippy com 51 avisos.
- WPE (`cargo test --no-default-features --features motor-wpe`): sem avisos, 68 testes
  passando; clippy com 44 avisos, nenhum em `src/wpe/` nem no `motor_wpe.rs`.
- glove-ui (`cargo test -p glove-ui` no `ui/`): 16 testes passando; clippy com 35 avisos,
  os mesmos do `upstream/main` puro (7.13). O `cargo test` do
  workspace `ui/` inteiro tem uma falha que não é do porte: o `glove-i18n` acha 3 textos
  sem tradução em inglês ("Desligado", "Ligado", "Não perturbe"), vindos do upstream
  desde a 0.2.34 (`a95c143`).
- Os dois motores juntos, ou nenhum, param num `compile_error!` (`src/main.rs`).
- Release do WPE (`--release --target-dir target/wpe`): 9 min 39 s, binário de 21 MB.

**Um motor só no código** (`src/motor.rs`, `src/motor_wpe.rs`, `src/wpe/`)
- `src/motor.rs` (1976 linhas) é **genérico**: `wk` é `webkit6` ou `wpe_webkit`, as duas
  crates têm a mesma API, e o que é só do GTK fica em `cfg(feature = "motor-gtk")`.
  `webkit6` só aparece nele e no `motor_comum.rs`.
- `src/motor_wpe.rs` (1024 linhas) tem só o que é da plataforma do WPE: a página na
  janela (`Lugar`), entrada, área de transferência, `<select>`, escolher arquivo, ícone,
  cor de fundo, PDF, inspetor, a GLib no laço (`LacoGlib`).
- `src/wpe/`: `plataforma.rs` (`GloveDisplay`, `GloveView`, `GloveIme`, `GloveToplevel`),
  `gpu.rs` (DMA-BUF), `entrada.rs` (eventos do glove-ui → WPE), `imprimir.rs` (o PDF
  vetorial do motor remendado, 7.29; antes `pdf.rs`, o PDF de imagens).
- `src/main.rs`, `ponte.rs`, `escudos.rs`, `arquivos.rs`, `ajustes.rs`, `torrent.rs`,
  `extensoes.rs`, `senhas.rs`, `chaveiro.rs`, `importar.rs` e `inicio.rs` entram nos dois
  binários. O `jangada-wpe` de teste saiu: o `jangada` com `--features motor-wpe` é o
  navegador inteiro.
- Contornos da crate `wpe-webkit` 2.54.3: o `WebsiteDataManager::clear` não chama o
  motor, então a Jangada chama a ffi (`motor_wpe::apagar_dados`). O `create_view` e o
  `get_drm_device` da `wpe-platform` também têm contorno (doc 3.2).

**Renderização pela GPU**
- O feedback do `zwp_linux_dmabuf_v1` v4+ dá a placa e os formatos; o WebKit escolhe
  `XR24` + `INTEL_Y_TILED_CCS`. A página vai numa subsuperfície dessincronizada com
  `wp_viewport`, uma por aba.
- A `WPEToplevel` aceita todas as páginas (`max-views = u32::MAX`). Com o padrão (1), a
  segunda página ficava sem toplevel, sem escala e sem formatos, e o WebKit falhava a
  cada quadro com `Failed to create GBM buffer of size 400x300` (doc 3.5).
- SHM pela CPU automático quando falta protocolo, placa ou formato, ou com
  `JANGADA_WPE_SHM=1`. Diagnóstico com `JANGADA_WPE_DEBUG=1`: o ritmo conta só enquanto
  a página anima e mostra o pior intervalo entre quadros.

**Laço de eventos**
- A GLib gira dentro do laço do glove-ui: a thread principal prepara o contexto, uma
  auxiliar faz o `poll` e acorda o glove-ui por um pipe (`App::fd_redraw`). Com a página
  parada: **0 tiques de CPU em 8 s** (com a batida antiga, 4). `JANGADA_WPE_BATIDA=1`
  volta à batida.

**Medidas na release** (labwc headless a 60 Hz, 15 s, `ci/medir-wpe.sh`)

| página | quadros/s | Jangada | `WPEWebProcess` |
|---|---|---|---|
| animação `requestAnimationFrame` (GPU) | 61 | 3% | 7% |
| animação pela CPU (`JANGADA_WPE_SHM=1`) | — | 31% | 20% |
| vídeo no YouTube | o do vídeo | **1%** (antes 55%) | 47% (decodificação) |
| YouTube parado | — | 0% | total 5% |

Os 55% antigos da Jangada no YouTube eram o WebKit compilando as regras dos escudos num
perfil temporário vazio; o script agora copia os filtros já compilados.

**Build e pacotes**
- `JANGADA_MOTOR_TIPO=wpe` em `preparar.sh`, `empacotar.sh` (`.deb`),
  `empacotar-rpm.sh`, `empacotar-arch.sh`, `empacotar-slackware.sh` e
  `ci/motor-slackware.sh` (`wpewebkit-2.54.3`, `-DPORT=WPE -DENABLE_WPE_PLATFORM=ON`).
  Os workflows dos pacotes publicados (`release.yml`, `slackware.yml`) continuam com o
  WebKitGTK; o motor WPE tem o dele, o `wpe.yml` (7.11).

## 3. O defeito da auditoria (corrigido na Fase 0)

A auditoria achou a entrada multiplicando as coordenadas e a rolagem pela escala da tela,
o que estava certo enquanto a superfície ficava em pixels, mas não depois que a view
passou a ficar em pontos (`24989ab`). Na escala 1.25, os cliques caíam 25% mais longe da
origem e a rolagem ficava 25% mais rápida. Corrigido em `4ce948f`: coordenadas e rolagem
em pontos, como a plataforma Wayland do WPE (`WPEWaylandSeat.cpp`), com testes em
`src/wpe/entrada.rs`. Falta conferir com a mão.

## 4. Matriz de paridade

Legenda:
- **Pronto**: feito e conferido rodando.
- **Feito**: o código está no binário WPE e compila; falta a conferência com a mão na
  sessão Wayland de tela acesa.
- **Parcial**: funciona com um limite conhecido.
- **Em aberto**: lacuna do WPE, do Glove ou do glove-ui, ou nunca exercitado.

### 4.1 Navegação, abas e janelas

| Recurso (Jangada atual) | WPE | Onde / observação |
|---|---|---|
| Carregar, voltar, avançar, recarregar, parar | **Pronto** | `motor.rs`, comum aos dois motores |
| Recarregar sem cache (Ctrl+Shift+R) | **Feito** | `main.rs`, o mesmo atalho do GTK |
| Barra: sugestões, favoritos, histórico, buscas recentes, buscador | **Feito** | `main.rs` é o mesmo nos dois motores |
| Várias abas (Ctrl+T/W/Tab, fixar, reabrir, ordem, faixa) | **Pronto** | Uma subsuperfície por aba; as de trás desmapeadas, guardando o último quadro embaixo da escolhida, e a escolhida em cima: a aba que volta aparece na hora, sem o furo transparente (7.9; conferido sem tela, e no Glove de verdade em 2/12 com o glove-ui 0.2.101, 7.13). O primeiro quadro retido entra em 150 ms mesmo com a Jangada parada (7.12) |
| Janela privada (Ctrl+Shift+N) | **Feito** | Processo à parte com `--private`, como no GTK. Conferido abrindo `--private https://example.com` pela GPU |
| Título e progresso | **Feito** | `main.rs` |
| Favicon | **Feito** | Pelo `page-icons` (`motor_wpe::ligar_icone`); o WPE não tem `favicon` na `WebView` |
| Zoom (Ctrl +/−/0) | **Feito** | `zoom_level` igual; não conflita com a escala da tela |
| Escala da tela (inclusive fracionária) | **Pronto** | `scale_changed`; conferida só em 1.25 |
| Diálogos JS (alert, confirm, prompt) | **Feito** | `connect_script_dialog` em `motor.rs` |
| Permissões (câmera, microfone, localização, notificação) | **Feito** | `connect_permission_request`; o pedido de mídia em `motor_wpe::midia` |
| Pop-ups, `window.open`, clique do meio | **Feito** | `create` com recusa e `decide-policy` em `motor.rs` |
| Ctrl+clique (aba nova) e Shift+clique num link | **Pronto** | Conferidos no Glove em 2/12: o Ctrl+clique abre o link numa aba nova, e o Shift+clique na aba atual (7.14). Os eventos do mouse levam os modificadores do teclado desde a auditoria (7.1) |
| Menu de contexto | **Pronto** | `connect_context_menu`; o menu é o do Glove (`CTX`). Conferido no Glove de verdade com entrada real, com as ações; o direito não fica preso depois do menu (7.3) |
| Lista do `<select>` | **Feito** | `show-option-menu`; a lista é desenhada pela Jangada |
| Escolher arquivo para enviar | **Feito** | `run-file-chooser` + o seletor do glove-ui |
| Buscar na página (Ctrl+F) | **Feito** | `FindController` em `motor.rs` |
| Tela cheia (vídeo, F11) | **Pronto** | `GloveToplevel` repassa a `Ui::set_fullscreen`; o estado confirmado pelo compositor volta ao motor. Conferida no Glove em 2/12: o botão de tela cheia do vídeo do YouTube e a saída com Esc (7.14) |
| Notificações da página | **Feito** | `connect_show_notification` |
| Processo da página caiu (recuperar) | **Feito** | `connect_web_process_terminated` |
| Código-fonte (Ctrl+U) | **Feito** | `motor::codigo_fonte` |
| Imprimir / salvar PDF (Ctrl+P, `window.print()`) | **Pronto no motor remendado** | `src/wpe/imprimir.rs` com o motor do submódulo `motor/wpewebkit` (7.29): PDF vetorial A4, texto selecionável, fontes em subconjunto, links clicáveis, fotos em JPEG, `@media print`/`@page`; o `window.print()` de qualquer frame pelo sinal `print`. Uma aba com PDF (PDF.js) salva e imprime o arquivo original. No WPE do sistema (sem o remendo), imprimir uma página dá erro explícito |
| Ferramentas do desenvolvedor (Ctrl+Shift+I) | **Parcial** | Inspetor remoto numa aba. A página não se registra nele com o sandbox ligado (o D-Bus é bloqueado) |
| Buffer recusado pela GPU durante o uso | **Feito** | O formato recusado sai da lista e o motor passa ao próximo, pela GPU (conferido com a recusa simulada). Na terceira, pela CPU: funciona onde o driver mapeia o buffer (Mesa, não conferido). Onde ele não mapeia (a NVIDIA), a decisão do 7.22: sem nova tentativa, o motor para, o log diz uma vez e a área da página mostra o aviso para abrir com `JANGADA_WPE_SHM=1` ou `JANGADA_NO_GPU=1` (antes: uns 1100 quadros perdidos por segundo, com a página em branco) |

### 4.2 Ponte JS ↔ Jangada e extensões

| Recurso | WPE | Observação |
|---|---|---|
| `extensoes.rs` (manifesto, instalação, armazenamento) | **Feito** | Independe do motor; entra nos dois binários |
| Scripts por mundo e mensagens | **Feito** | `UserContentManager` em `motor.rs` |
| Esquema `jangada-extension://` (seguro, com CORS) | **Feito** | `register_uri_scheme` em `motor.rs` |
| `ponte.rs` (respostas às extensões) | **Feito** | Sem `webkit6` |
| Janelinha das extensões | **Pronto** | Uma página a mais numa subsuperfície embaixo da janela, como as abas (não `xdg_popup`). Conferida pela GPU com 500×375 px; aberta pelo menu da peça com um clique rápido, e Opções abre a aba (7.2). Os cliques dentro dela (caixas, botões) conferidos no Glove; antes a fechavam (7.7). Aberta e fechada no Glove com o glove-ui 0.2.101 e a janela pintada pela placa (7.13) |
| `set_cors_allowlist`, `evaluate_javascript` no mundo da extensão | **Feito** | `motor.rs` |

### 4.3 Privacidade, dados e mídia

| Recurso | WPE | Observação |
|---|---|---|
| Sessão persistente, cookies em SQLite, ITP desligado | **Pronto** | `motor.rs` |
| Política de cookies de terceiros | **Feito** | `CookieAcceptPolicy` em `motor.rs` |
| Escudos (`escudos.rs`) | **Feito** | Sem `webkit6`. Os filtros compilados em `~/.cache/jangada/shields/compiled` valem para os dois motores (mesma versão 2.54.3) |
| Modo escuro, "não rastrear", cor de fundo | **Feito** | `UserStyleSheet` em `motor.rs`; a cor em `motor_wpe::cor_de_fundo` |
| Senhas (`senhas.rs`, `chaveiro.rs`) | **Feito** | Independem do motor |
| Downloads (lista, destino, cancelar, tentar de novo) | **Feito** | `connect_download_started` em `motor.rs` |
| Torrent e `magnet:` | **Feito** | O desvio do `magnet:` no `decide-policy` |
| Soltar arquivos na página | **Feito** | `wl_data_device` do glove-ui (`ui.take_drop`) → `arquivos.rs`. O `spawn_local` dele esperava a GLib acordar por outro motivo (7.1, corrigido) |
| Importar dados (`importar.rs`) | **Feito** | Com a crate `soup` na feature `motor-wpe` |
| Ajustes e página inicial | **Feito** | Independem do motor |
| Apagar dados de navegação | **Feito** | Pela ffi (o `clear` da crate não faz nada) |
| Copiar imagem | **Feito** | `ui.copy_files`: o glove-ui oferece PNG e o arquivo |
| Área de transferência da página (Ctrl+C/V no site) | **Pronto** | Copiar e Recortar pelo motor, em qualquer frame (também num iframe de outro site), por uma `WPEClipboard` da display; `execCommand('copy')` e `navigator.clipboard` chegam ao sistema; colar texto e arquivos pelo glove-ui (7.4). Seleção, copiar e colar conferidos no Glove em 2/12 (7.14) |
| Vídeo | **Pronto** | O YouTube toca; em Full HD (1080p) conferido no Glove em 2/12 (7.14). Medido sem tela: 47% de CPU no `WPEWebProcess`. Avançar o vídeo parava por atestado negado (a página não via mouse), corrigido em 7.18 e conferido no Glove em 3/12 |
| Áudio, MSE, EME | **Em aberto** | GStreamer ligado ao `libWPEWebKit`; não testados |
| WebRTC (`RTCPeerConnection`) | **Pronto no motor do sistema; ligado no pacote, sem conferir** | No WPE desta máquina (pacote `-3`, com a librice), duas conexões na mesma página trocam vídeo VP8 e o canal de dados, como no WebKitGTK (7.24). O motor do pacote passou a sair com o WebRTC (7.25): o ICE pela libnice do Slackware (sem a caixa de areia), a libsrtp2 e o plugin `srtp` junto no motor (`ci/srtp-motor.sh`); a receita do SRTP e o CMake conferidos aqui, a compilação inteira e uma chamada com ele não. Limite do GStreamer, igual nos dois motores: com a política padrão (`balanced`), vídeo e dados juntos não conectam; com `max-bundle` (a dos sites de chamada), sim. Falta uma chamada real com câmera e microfone no Glove |
| Câmera (`getUserMedia` com vídeo) | **Ligada no motor remendado, sem conferir; bloqueada no WPE do sistema** | O WebKit 2.54 só lista câmeras pelo portal e o PipeWire, e no WPE esse caminho estava desligado no código (`OverconstrainedError`). O motor do submódulo `motor/wpewebkit` o liga, como no WebKitGTK (7.29); no WPE do sistema, vem com a próxima versão estável. Nos dois motores, pede o PipeWire e o portal de câmera (7.28); sem eles, sem câmera (a câmera direta pelo V4L2 ficou para depois) |
| Corretor ortográfico (pt_BR, en_US) | **Feito** | O WPE do sistema liga o `enchant-2` |

### 4.4 Interface e composição com o glove-ui

| Item | Estado | Observação |
|---|---|---|
| O que o glove-ui desenha sobre a área da página | **Parcial** | Fica embaixo da subsuperfície. O erro de carregamento vai numa faixa fora dela; listas e menus (superfícies próprias) ficam por cima |
| Redimensionar | **Parcial** | A janela não tinha por onde ser redimensionada no WPE: no GTK é a margem do GTK, e o Glove 0.15.21 só dá a borda dele às janelas com a barra dele. A faixa de 5 pontos nas bordas do glove-ui (`f58cfbf`) resolve: conferida sem tela e no Glove em 2/12 (7.14). O quadro de antes não é mais esticado durante o arrasto (7.15, conferido no Glove). A alça do canto aparece no WPE (7.16). Faltam a fluidez do arrasto no Glove e o vídeo que fica preto depois de muitos redimensionamentos (o cache de GPU do WebKit enche a placa de 2 GB, 7.16). A página que congelava depois de um minuto redimensionando (o processo dela sem descritores: o driver da NVIDIA deixa cercas abertas) agora é destravada, e o limite de arquivos sobe de 1024 para 4096 no Glove (7.19) |
| Cursores | **Parcial** | Só "pointer"/"text" → `Hand`/`Text`; o resto vira seta (o glove-ui não tem mais formas) |
| Teclado | **Pronto** | `Ui::raw_keys()`: keydown/keyup com keycode XKB, repetição, teclas mortas ("´" + "a" = "á"); atalhos da Jangada não chegam à página. A tecla solta leva o keysym com que desceu, e as apertadas sobem quando o teclado sai da página (7.1). Acentos e cedilha conferidos no Glove em 2/12 (7.14) |
| Mouse e rolagem | **Feito** | Os botões pela numeração do WPE (1, 2, 3), e não o código do kernel: sem isso o WebKit não fazia `click` (7.2, conferido sem tela). Em pontos, com os modificadores do teclado e os botões segurados (`POINTER_BUTTON1/2/3`) em todo evento; com um botão segurado o mouse continua com a página fora da área (arrastar para selecionar), também em cima da janelinha (conferido no Glove: a seleção na janelinha para ao soltar em cima da aba, 7.13); a página que o mouse deixa (a aba ou a janelinha) recebe a saída (7.12); o botão direito sobe quando é solto de verdade; o fim do gesto do touchpad vai como `is_stop` (7.1); a roda vai em degraus, como na plataforma Wayland do WPE, e o WebKit a anima (a rolagem suave): em pixels ela andava aos trancos, com 49% dos quadros parados (7.21) |
| IME (`zwp_text_input_v3`) | **Em aberto** | O Glove não oferece o protocolo; `GloveIme` vazio |
| Toque | **Em aberto** | O glove-ui não trata `wl_touch` e esta máquina não tem toque |
| Janela ativa | **Feito** | Segue o foco do compositor (`ACTIVE`) e a tela cheia |
| Imagem pela GPU na tela | **Em aberto** | Sem `screencopy` no Glove; só um olho confere cores, nitidez e alinhamento |

### 4.5 Desempenho, build e pacotes

| Item | Estado | Observação |
|---|---|---|
| CPU com animação simples | **Pronto** | Release (Intel): 61 quadros/s, Jangada 3%, `WPEWebProcess` 7%. Depuração (NVIDIA, 7.2): 60,8 quadros/s, 14% |
| CPU com a página parada | **Pronto** | 0 tiques em 8 s (a GLib no laço do glove-ui) |
| CPU em página real | **Parcial** | YouTube sem tela: Jangada 1%. Rolagem rápida nos comentários (7.6): o processo da página com 122–125% de CPU e ~1 GB em release, contra 141–150% e 1,5–1,7 GB no WebKitGTK. 1080p e WebRTC com a tela acesa ainda não medidos |
| Recursos ao fechar a aba (memória, descritores) | **Pronto** | A página (`WebView`) e a janela do motor (`GloveView`) são finalizadas ao fechar a aba; 40 abas abertas e fechadas não mudam os descritores (74) nem a memória da Jangada, nos dois motores. Antes, cada aba fechada ficava viva (no WPE, com um DMA-BUF) (7.26) |
| Quadros sem região antiga (o redesenho parcial do motor) | **Pronto, conferido no Glove** | No WPE cada quadro redesenha o buffer inteiro: o flick das miniaturas dos relacionados no YouTube (dois buffers revezando, um com a região antiga) não volta. Custo medido: nenhum. No Glove, 67 s de gravação sem nenhum flick (7.27) |
| Build release medido | **Pronto** | 9 min 39 s, 21 MB, sem avisos |
| `WPEScreen` / `WPEScreenSyncObserver` | **Feito** | `src/wpe/ritmo.rs`: o vblank da placa quando o compositor diz o tamanho físico; senão, o ritmo e a fase do compositor (`Ui::screen()` e a hora do `frame`); `JANGADA_WPE_RITMO=temporizador` volta ao de 60 Hz do WebKit. Sem tela: a 144 Hz, 149 quadros/s contra 60 com o temporizador (7.8). A fase volta à grade depois da volta do relógio do compositor (7.12). Falta conferir no Glove com a tela acesa |
| Sincronização explícita | **Em aberto** | O Glove não tem `wp_linux_drm_syncobj_v1`; segue a implícita do DMA-BUF |
| `preparar.sh` e `empacotar-*.sh` | **Pronto** | `JANGADA_MOTOR_TIPO=wpe`; conferidos a árvore e o `Depends` do `.deb` |
| `ci/motor-slackware.sh` para o WPE | **Parcial** | `wpewebkit-2.54.3` com `-DPORT=WPE`. O CMake conferido até o fim (opções aceitas, WPE Platform, GBM, libdrm). A compilação inteira fica para o job manual do `wpe.yml` (7.11) |
| Pacote do Slackware com o motor WPE | **Pronto** (com o WPE do sistema) | O `.tgz` conferido sem instalar: o binário do WPE sem GTK, as bibliotecas achadas, `--version` e `--icons` rodando (7.11) |
| Workflows do GitHub | **Pronto** | `wpe.yml`: compilar, testar e o clippy no Arch; a WPE Platform nas distribuições; o pacote do Slackware à mão. Verde no GitHub (run 46747703141). Clippy do WPE: 44 avisos, nenhum nos arquivos do porte (7.12) |
| WPE das distribuições | **Conferido** | Com a WPE Platform: Arch (2.54.3) e Debian sid (2.54.4). Sem: Debian trixie (2.48.3), Ubuntu 26.04 e Fedora 44 (sem pacote) |
| `bwrap` do WPE do sistema | **Pronto** | Recompilado com `-DBWRAP_EXECUTABLE=/usr/bin/bwrap` e instalado em 1º/12: a biblioteca grava `/usr/bin/bwrap` e não depende mais do `/usr/local/bin/bwrap` (que ainda existe e pode sair). O pacote Slackware da Jangada desliga o sandbox, então não precisa |
| Submódulo no GitHub | **Feito** | Os PRs #3 (7.13) e #4 (a faixa de redimensionar, 7.17) foram mesclados; o submódulo aponta para o `main` do `fabioaacarneiro/glove-ui`, no 0.2.105 (7.20) |

## 5. O plano das fases

O plano original das fases 0 a 6 está no commit `0dc52f1` (seção 5). O andamento real
está no começo deste relatório ("Andamento das fases"), e o que ainda falta, em "O que
falta para trocar o motor padrão".
