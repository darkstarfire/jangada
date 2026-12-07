# O vazamento de cercas do driver da NVIDIA

Ao redimensionar a janela, o processo da página do WebKit (`WPEWebProcess` ou
`WebKitWebProcess`) fica com cercas de GPU (`sync_file`) abertas que nunca fecham. Quando os
descritores do processo acabam, o WebKit não consegue mais criar os buffers do tamanho novo, e
a página congela no último quadro. Na Jangada, isso apareceu como o vídeo do YouTube que parou
depois de um minuto redimensionando (`RELATORIO-PARIDADE-WPE.md`, 7.19).

O defeito é do driver: o WebKit fecha toda cerca que cria, e o mesmo padrão de uso fora do
WebKit não vaza. A Jangada não consegue consertar; ela só adia o esgotamento e se recupera
dele (veja "O que a Jangada faz").

## Onde foi visto

| | |
|---|---|
| Placa | NVIDIA GeForce GT 1030 (2 GB) |
| Driver | 580.196.07 (módulo do kernel e EGL) |
| egl-wayland / egl-gbm | 1.1.24 / 1.1.3 |
| Kernel | Linux 7.2.9 |
| Sistema | Slackware 16.0 |
| Motor | WPE WebKit 2.54.3 e WebKitGTK 2.54.3 (os dois vazam) |
| libdrm / GBM | 2.4.134 / Mesa 26.3.1 |
| Compositor | labwc em Wayland sem tela (testes); Glove (onde o usuário viu) |

## Como medir

Conte as cercas abertas em cada processo da página:

```sh
for p in $(pgrep -x WPEWebProcess); do
  echo "$p: $(ls -l /proc/$p/fd | grep -c sync_file) cercas, limite $(awk '/Max open files/{print $4}' /proc/$p/limits)"
done
```

(No WebKitGTK, o processo se chama `WebKitWebProcess`.)

Abra um vídeo do YouTube, anote o número, arraste a borda da janela por alguns segundos e
conte de novo.

## O que foi medido

- **Parado, não vaza.** Com o vídeo tocando e a janela quieta, o processo fica com uns 237
  `sync_file`, sem mudar: amostras a cada 10 s, por 70 s, deram 235 a 237.
- **Redimensionando, vaza.** Cada tamanho novo deixa de 1,5 a 3 cercas a mais. Elas não
  voltam com o tempo, nem trocando de aba, nem com a página parada.
- **No fim, os descritores acabam.** Na falha, o processo estava com **4095 de 4096**
  descritores, 4025 deles `sync_file`. O log traz uma vez "Failed to create EGL image for
  DMABufs with size 748x648" (`AcceleratedSurface.cpp`), e daí em diante a página não manda
  mais quadros. A memória da placa estava longe do fim: 740 MiB de 2 GB.
- **O WebKitGTK vaza igual:** 176 → 207 cercas no mesmo teste. Não é coisa do porte WPE nem
  da Jangada.
- **`__NV_DISABLE_EXPLICIT_SYNC=1` não muda nada.** Essa variável foi sugerida num relato
  parecido no fórum da NVIDIA.
- **O tempo até congelar depende do limite de arquivos.** O processo da página herda o limite
  da Jangada. Com 4096, uns 4 minutos de arrasto contínuo; com 1024 (o padrão da sessão do
  Glove), cerca de um minuto.

## Por que é o driver

**O WebKit fecha toda cerca que cria.** O rastreador `driver-nvidia/rastro.py`, carregado no
gdb dentro do processo da página, conta as chamadas a `eglCreateSync` e `eglDestroySync`.
Ele usa os ponteiros que o libepoxy resolveu, porque um ponto de parada pelo nome, no glvnd,
não pega as chamadas. Num redimensionamento com vazamento, ele contou **350 criadas, 350
destruídas, nenhuma viva**. As cercas que sobram abertas não são `EGLSync` do WebKit: o
driver as abre por conta própria e não fecha.

**O mesmo padrão, isolado, não vaza.** O programa `driver-nvidia/cerca.c` repete, em laço, o
que o compositor do WebKit faz com cercas e alvos. Resultado de 1000 voltas de cada modo
(número de `sync_file` abertos no fim; começa em 0):

| Modo | O que imita | surfaceless | GBM |
|---|---|---|---|
| 0 | cerca de GL (`GLFence::create`) | 1 | 1 |
| 1 | cerca nativa exportada, descritor fechado | 1 | 1 |
| 2 | cerca nativa exportada e reimportada (a cerca de soltura do buffer) | 2 | 2 |
| 3 | cerca de GL esperada no cliente | 1 | |
| 4 | cerca de GL esperada no servidor (o ladrilho) | 2 | |
| 5 | cerca de GL sem `glFlush` | 1 | |
| 6 | alvo novo a cada volta (bo GBM → dma-buf → EGLImage → FBO) e cerca nativa | 0 | 0 |
| 7 | alvo novo a cada volta e cerca de GL | 0 | 0 |

Os 1 ou 2 que sobram são fixos: com 10 voltas sobra o mesmo tanto. Nada cresce com o número
de voltas. Então o vazamento depende de alguma situação que só a composição do WebKit cria e
que o programa ainda não reproduz: talvez vários contextos e threads (o compositor, os
ladrilhos e o vídeo), ou o buffer passado ao processo da interface.

## O que a Jangada faz

Detalhes em `RELATORIO-PARIDADE-WPE.md`, 7.19:

1. **Sobe o limite de arquivos** até o rígido (no máximo 65536) antes de o motor nascer, nos
   dois motores (`src/main.rs`). No Glove, de 1024 para 4096: quatro vezes mais arrasto antes
   de esgotar.
2. **Vigia a página** (`src/wpe/gpu.rs`): se o motor não manda o quadro do tamanho novo, a
   Jangada o "cutuca" com um `buffer_rendered`, e ele tenta criar os buffers de novo. Uma
   falha passageira se resolve assim.
3. **Encerra o processo esgotado:** depois de três cutucadas sem quadro (uns 15 s), a aba vai
   para "A página parou de responder", e Tentar de Novo a recarrega num processo novo.

Com arrasto contínuo por mais de uns 4 minutos, o processo ainda esgota. A diferença é que a
aba vai para a página de erro, em vez de congelar sem aviso.

## Como saber se um driver novo resolveu

Com o driver novo, abra um vídeo, conte as cercas, arraste a borda por um minuto e conte de
novo. Se o número volta ao de antes (perto de 237 com o YouTube), o vazamento acabou.
Nesse caso, a vigia e o encerramento continuam úteis para falhas passageiras, mas a seção
7.19 e este documento precisam ser atualizados.

## O relato à NVIDIA

Ainda não foi enviado. O lugar é o fórum de Linux da NVIDIA (developer.nvidia.com), com o
`nvidia-bug-report.sh` anexado. Vale citar o relato parecido sobre vazamento no caminho de
sincronização explícita
(<https://forums.developer.nvidia.com/t/host-memory-leak-in-wayland-explicit-sync-present-path-eglgears-wayland-repro-rtx-5080-610-43-02/371770>).
Ao WebKit, o pedido é outro: que o processo da página suba o próprio limite flexível
(<https://bugs.webkit.org/show_bug.cgi?id=289994>).

Rascunho, em inglês, sem dados pessoais:

> **sync_file fds leak in WebKit web process on window resize (580.196.07)**
>
> On a GeForce GT 1030 with driver 580.196.07 (Wayland, labwc), every resize of a
> WebKitGTK or WPE WebKit 2.54.3 window leaves 1.5–3 `sync_file` descriptors open in the web
> process. They are never closed. After a few minutes of resizing, the process hits
> RLIMIT_NOFILE (4095/4096 fds, 4025 of them `sync_file`). `eglCreateImage` for the
> DMA-BUF render target then fails, and the page stops rendering.
>
> - Idle (video playing, no resize) the count is stable at ~237.
> - Tracing `eglCreateSync`/`eglDestroySync` in the web process with gdb: 350 created,
>   350 destroyed, none alive. The leaked fds are not application EGLSyncs.
> - A standalone program reproducing WebKit's fence usage (GL and native fences, export and
>   import, a new GBM/dma-buf render target per iteration, surfaceless and GBM platforms)
>   does not leak over 1000 iterations.
> - `__NV_DISABLE_EXPLICIT_SYNC=1` makes no difference.
>
> Steps: open a video page in WebKitGTK or WPE WebKit, then count
> `ls -l /proc/<pid>/fd | grep -c sync_file` before and after dragging the window edge for
> 30 s.
>
> nvidia-bug-report.log.gz attached.
