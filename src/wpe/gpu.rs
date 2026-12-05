//! O caminho da GPU: os buffers DMA-BUF que o WPE desenha vão direto para o compositor,
//! numa subsuperfície da janela do glove-ui por cima da área da página, sem cópia na CPU.
//!
//! - [`negociar`]: numa conexão Wayland própria e curta (antes de existir a janela: as abas
//!   da última vez nascem antes dela), lê o feedback padrão do `zwp_linux_dmabuf_v1` (v4+):
//!   a placa principal do compositor (vira o `WPEDRMDevice` da `GloveDisplay`) e os
//!   formatos/modificadores que ele aceita (viram os `WPEBufferFormats`). Sem algum deles
//!   (ou sem `wl_subcompositor`/`wp_viewporter`): `Err`, e a Jangada fica no caminho SHM/CPU.
//! - [`Gpu::conectar`]: na conexão do glove-ui ([`glove_ui::WaylandWindow`]), com uma fila
//!   de eventos própria, liga `wl_compositor`, `wl_subcompositor`, `wp_viewporter` e
//!   `zwp_linux_dmabuf_v1` para apresentar.
//! - [`Gpu::nova_pagina`]: a subsuperfície da página (dessincronizada, sem entrada: o
//!   mouse e o teclado continuam indo para a janela) com um `wp_viewport` (o buffer em
//!   pixels, a área em pontos). Embaixo da janela (o navegador: a página aparece pelo
//!   buraco transparente que a janela deixa, e o que a Jangada desenha por cima dela, como
//!   as sugestões e os balões, fica por cima) ou em cima.
//! - [`Gpu::apresentar`]: cada `WPEBufferDMABuf` vira um `wl_buffer` uma vez só
//!   (`zwp_linux_buffer_params_v1.create`, assíncrono: um formato recusado não derruba a
//!   conexão) e é reaproveitado enquanto o motor o usar. O quadro vai com o dano que o
//!   motor mandou; o `frame` do compositor vira `buffer_rendered` (o motor desenha o
//!   próximo) e o `release` do `wl_buffer` vira `buffer_released` (o motor pode reusá-lo).
//!
//! A fila é tratada em [`Gpu::despachar`], chamado pelo glove-ui depois de cada rodada de
//! eventos (`App::events_dispatched`) e na batida da GLib.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use glib::prelude::*;
use glove_ui::wayland_client::globals::{registry_queue_init, GlobalListContents};
use glove_ui::wayland_client::protocol::{wl_buffer::{self, WlBuffer}, wl_callback::{self, WlCallback}, wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry::WlRegistry, wl_subcompositor::WlSubcompositor, wl_subsurface::WlSubsurface, wl_surface::WlSurface};
use glove_ui::wayland_client::{event_created_child, Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1::{self, ZwpLinuxBufferParamsV1},
    zwp_linux_dmabuf_feedback_v1::{self, ZwpLinuxDmabufFeedbackV1},
    zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
};
use wayland_protocols::wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter};
use wpe_platform::{Buffer, BufferDMABuf, BufferExt, View, ViewExt};

use crate::plataforma::depurar;

const fn fourcc(c: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*c)
}

/// Os formatos oferecidos ao motor, na ordem de preferência: os de 8 bits por canal que o
/// WebKit desenha (com e sem alfa). Os de 10 bits e os de 16 bits o compositor aceita,
/// mas a página não ganha nada com eles e alguns drivers não os desenham com GL.
pub const FORMATOS: [u32; 4] = [fourcc(b"AR24"), fourcc(b"XR24"), fourcc(b"AB24"), fourcc(b"XB24")];

const MOD_LINEAR: u64 = 0;
const MOD_INVALID: u64 = 0x00ff_ffff_ffff_ffff;

/// "AR24" a partir do fourcc.
pub fn nome_formato(f: u32) -> String {
    f.to_le_bytes().iter().map(|&b| if b.is_ascii_graphic() { b as char } else { '?' }).collect()
}

/// O nome de um modificador DRM: os comuns pelo nome; o resto pelo fabricante (os 8 bits
/// de cima, `drm_fourcc.h`) e o código dele em hexadecimal ("NVIDIA:0x4fe010" é o bloco
/// linear da NVIDIA, não um erro).
pub fn nome_modificador(m: u64) -> String {
    match m {
        MOD_LINEAR => "LINEAR".into(),
        MOD_INVALID => "INVALID (implícito)".into(),
        0x0100_0000_0000_0001 => "INTEL_X_TILED".into(),
        0x0100_0000_0000_0002 => "INTEL_Y_TILED".into(),
        0x0100_0000_0000_0004 => "INTEL_Y_TILED_CCS".into(),
        _ => {
            let fabricante = match m >> 56 {
                0x01 => "INTEL",
                0x02 => "AMD",
                0x03 => "NVIDIA",
                0x04 => "SAMSUNG",
                0x05 => "QCOM",
                0x06 => "VIVANTE",
                0x07 => "BROADCOM",
                0x08 => "ARM",
                0x09 => "ALLWINNER",
                0x0a => "AMLOGIC",
                _ => return format!("{m:#018x}"),
            };
            format!("{fabricante}:{:#x}", m & 0x00ff_ffff_ffff_ffff)
        }
    }
}

/// Os formatos do compositor que vão para o motor: só os de [`FORMATOS`], nessa ordem, com
/// os modificadores na ordem do compositor (a preferência dele), sem repetir.
pub fn escolher_formatos(do_compositor: &[(u32, u64)]) -> Vec<(u32, u64)> {
    let mut out = Vec::new();
    for f in FORMATOS {
        for &(g, m) in do_compositor {
            if g == f && !out.contains(&(g, m)) {
                out.push((g, m));
            }
        }
    }
    out
}

/// Os nós `/dev/dri` de uma placa a partir do `dev_t` do feedback: (primário, render).
fn nos_da_placa(dev: u64) -> Option<(String, Option<String>)> {
    let (maior, menor) = (libc::major(dev as libc::dev_t), libc::minor(dev as libc::dev_t));
    let mut primario = None;
    let mut render = None;
    for e in std::fs::read_dir(format!("/sys/dev/char/{maior}:{menor}/device/drm")).ok()?.flatten() {
        let nome = e.file_name().to_string_lossy().into_owned();
        if nome.starts_with("card") {
            primario = Some(format!("/dev/dri/{nome}"));
        } else if nome.starts_with("renderD") {
            render = Some(format!("/dev/dri/{nome}"));
        }
    }
    // Sem nó primário (só render): o render faz as duas vezes.
    match (primario, render) {
        (Some(p), r) => Some((p, r)),
        (None, Some(r)) => Some((r.clone(), Some(r))),
        (None, None) => None,
    }
}

/// O feedback padrão do `zwp_linux_dmabuf_v1` sendo lido.
#[derive(Default)]
struct Retorno {
    /// A tabela de formatos (fourcc, modificador) que os índices das faixas apontam.
    tabela: Vec<(u32, u64)>,
    principal: Option<u64>,
    formatos: Vec<(u32, u64)>,
    pronto: bool,
}

/// Um buffer do motor e o `wl_buffer` dele.
struct Registro {
    wl: Option<WlBuffer>,
    buffer: glib::WeakRef<Buffer>,
    falhou: bool,
}

/// A subsuperfície de uma página.
struct Pagina {
    id: u32,
    superficie: WlSurface,
    sub: WlSubsurface,
    /// A superfície da janela (a mãe da subsuperfície), para subir a página ao topo.
    pai: WlSurface,
    viewport: WpViewport,
    view: glib::WeakRef<View>,
    buffers: HashMap<u64, Registro>,
    /// O quadro mostrado por último, à espera do `frame` do compositor.
    na_tela: Option<(u64, Buffer)>,
    quadros: u64,
    /// Um quadro esperando o `wl_buffer` dele ficar pronto (com o dano).
    esperando: Option<(u64, Buffer, Vec<[i32; 4]>)>,
    /// Posição e tamanho da área (pontos).
    area: (i32, i32, i32, i32),
    /// O tamanho do último buffer mostrado (pixels): `(0, 0)` sem quadro na subsuperfície.
    px: (i32, i32),
    /// A escala da janela (pixels do buffer por ponto), para pôr o quadro no tamanho dele.
    escala: f64,
    /// O primeiro quadro da página, retido fora da tela ([`RETER_O_PRIMEIRO`]): o
    /// `wl_buffer`, o buffer do motor, o dano e quando chegou.
    retido: Option<(WlBuffer, Buffer, Vec<[i32; 4]>, Instant)>,
    /// O tamanho do último buffer que o motor mandou (pixels): `(0, 0)` sem nenhum, ou com
    /// a página desenhada pela janela (a [`vigia`] não olha).
    recebido: (i32, i32),
    /// A última novidade da página para a [`vigia`]: um quadro, um tamanho novo ou uma
    /// cutucada.
    novidade: Instant,
    /// Quantas vezes a [`vigia`] cutucou o motor sem o quadro vir.
    cutucadas: u32,
}

/// Quanto o primeiro quadro de uma página fica retido esperando o segundo. O motor compõe o
/// primeiro quadro de uma página que aparece pela primeira vez (uma aba aberta atrás) antes
/// de pintar os ladrilhos dela: ele vem vazio, preto em XR24, e o segundo (uns 85 ms depois)
/// já traz a página. Retido, ele não aparece; o segundo toma o lugar dele. Se o segundo não
/// vier (uma página que só manda um), ele entra depois deste tempo.
const RETER_O_PRIMEIRO: Duration = Duration::from_millis(150);

/// O que fazer com um quadro que chega à subsuperfície.
#[derive(Debug, PartialEq, Eq)]
enum Chegada {
    /// O primeiro da página: fica retido fora da tela.
    Reter,
    /// Vai para a tela, e o retido (se houver) volta ao motor sem ter aparecido.
    Mostrar { soltar_retido: bool },
}

/// A regra da [`Chegada`]: `quadros` é quantos a página já pôs na tela.
fn chegada(quadros: u64, tem_retido: bool) -> Chegada {
    if quadros == 0 && !tem_retido {
        Chegada::Reter
    } else {
        Chegada::Mostrar { soltar_retido: tem_retido }
    }
}

/// O retido já esperou demais (e entra na tela)?
fn retido_venceu(desde: Instant, agora: Instant) -> bool {
    agora.duration_since(desde) >= RETER_O_PRIMEIRO
}

/// Quanto falta para o primeiro dos retidos (chegados em `desdes`) vencer; `None` sem
/// retido. É o prazo do temporizador que o põe na tela: com o laço da GLib (sem batida),
/// nada mais acordava a Jangada se a página só mandasse um quadro, e ele ficava retido (a
/// cor de fundo no lugar da página) até o mouse mexer.
fn proximo_vencimento(desdes: impl Iterator<Item = Instant>, agora: Instant) -> Option<Duration> {
    desdes.map(|d| RETER_O_PRIMEIRO.saturating_sub(agora.saturating_duration_since(d))).min()
}

/// Quanto a [`vigia`] espera o quadro do tamanho novo antes da primeira cutucada.
const VIGIA: Duration = Duration::from_secs(1);
/// O maior intervalo entre cutucadas (elas dobram até ele).
const VIGIA_MAX: Duration = Duration::from_secs(16);

/// Depois de tantas cutucadas sem quadro, no prazo seguinte (uns 15 s depois de a página
/// parar: 1 + 2 + 4 + 8), o processo da página não consegue mais desenhar e é encerrado
/// ([`depois_da_vigia`]).
const CUTUCADAS_ATE_ENCERRAR: u32 = 3;

/// O que a [`vigia`] faz quando o prazo vence.
#[derive(Debug, PartialEq, Eq)]
enum Vigiar {
    /// Um `buffer_rendered`: o motor tenta de novo.
    Cutucar,
    /// O processo da página esgotou o que precisa para criar buffers (no WebKit 2.54 com a
    /// NVIDIA, os descritores: o driver deixa uma cerca `sync_file` aberta a cada tanto do
    /// redimensionamento, e o processo chega ao limite de arquivos abertos). Cutucar não
    /// adianta mais: encerrado, ele vai para a página de erro, e Tentar de Novo recarrega
    /// num processo novo, no lugar de a página ficar congelada sem aviso.
    Encerrar,
}

/// A [`Vigiar`] depois de `cutucadas` cutucadas sem quadro.
fn depois_da_vigia(cutucadas: u32) -> Vigiar {
    if cutucadas >= CUTUCADAS_ATE_ENCERRAR { Vigiar::Encerrar } else { Vigiar::Cutucar }
}

/// O intervalo depois de `cutucadas` cutucadas sem quadro: 1, 2, 4, 8, 16, 16… s.
fn espera_da_vigia(cutucadas: u32) -> Duration {
    (VIGIA * 2u32.pow(cutucadas.min(4))).min(VIGIA_MAX)
}

/// Quando cutucar o motor de uma página (`buffer_rendered` sem quadro); `None`: ele não
/// espera nada da Jangada.
///
/// Ao mudar de tamanho, o motor joga fora os buffers do tamanho velho e cria os do novo
/// (`AcceleratedSurface::SwapChain`). Se a criação falha ("Failed to create EGL image for
/// DMABufs": no WebKit 2.54 com a NVIDIA, o processo da página sem descritores livres,
/// [`Vigiar::Encerrar`]), o compositor do motor desenha sem buffer, não manda quadro, e
/// fica esperando o `frame done` desse quadro que não foi: a página congela para sempre no
/// último quadro (o vídeo segue no som e no relógio). Um `buffer_rendered` é esse `frame
/// done`: o motor tenta de novo (uma falha de passagem se resolve na primeira cutucada).
///
/// Só cutuca quem deve um quadro: o último que chegou (`recebido`, pixels) não tem o
/// tamanho da área (`area`, pontos, na `escala`; um pixel de folga, o arredondamento da
/// escala fracionária), e a Jangada não segura nenhum quadro dela (`devendo`: um na tela à
/// espera do `frame` do compositor, ou um esperando o `wl_buffer`; aí quem espera é ela).
/// Fora disso o motor está parado de verdade (a página sem animação) ou desenhando, e a
/// cutucada seria um `frame done` fora de hora.
fn vigia(recebido: (i32, i32), area: (i32, i32), escala: f64, devendo: bool, novidade: Instant, cutucadas: u32) -> Option<Instant> {
    if devendo || recebido == (0, 0) || area.0 <= 0 || area.1 <= 0 {
        return None;
    }
    let esperado = ((area.0 as f64 * escala).ceil() as i32, (area.1 as f64 * escala).ceil() as i32);
    if (recebido.0 - esperado.0).abs() <= 1 && (recebido.1 - esperado.1).abs() <= 1 {
        return None;
    }
    Some(novidade + espera_da_vigia(cutucadas))
}

/// O que fazer com o `wl_buffer` que o compositor criou (`created`): `pagina`, se a página
/// ainda existe; `registro`, se o buffer do motor ainda está com ela. Sem os dois, ele é
/// destruído (antes, o de uma aba fechada enquanto o compositor o criava ficava vivo no
/// compositor, com a memória da GPU dele, até a Jangada fechar).
fn guardar_o_criado(pagina: bool, registro: bool) -> bool {
    pagina && registro
}

/// O pedaço do buffer (`px`, pixels) que aparece na área (`area`, pontos) e o tamanho dele
/// na janela (pontos): o quadro vai no tamanho em que foi desenhado, cortado no que passa da
/// área, nunca esticado. Enquanto a janela é redimensionada, o motor ainda manda quadros do
/// tamanho de antes por um instante; esticados até a área nova (o `wp_viewport` com o
/// destino da área), a página toda se deformava e voltava a cada passo do arrasto (o efeito
/// "elástico"). Uma diferença de até um pixel (o arredondamento da escala fracionária) não
/// corta nada.
fn recorte(px: (i32, i32), area: (i32, i32), escala: f64) -> ((f64, f64), (i32, i32)) {
    let k = if escala > 0.0 { escala } else { 1.0 };
    let lado = |px: i32, pt: i32| {
        let cabe = pt as f64 * k;
        let fonte = if px as f64 <= cabe + 1.0 { px as f64 } else { cabe };
        (fonte, ((fonte / k).round() as i32).clamp(1, pt.max(1)))
    };
    let ((fw, dw), (fh, dh)) = (lado(px.0, area.0), lado(px.1, area.1));
    ((fw, fh), (dw, dh))
}

/// O que fazer com o motor depois de soltar o estado (chamar o motor dentro do despacho
/// poderia voltar para cá).
enum Acao {
    Desenhado(View, Buffer),
    Solto(View, Buffer),
    /// O compositor recusou o buffer que esperava: ele vai pela CPU (a janela o desenha).
    PelaCpu(View, Buffer),
    /// A [`vigia`]: o motor espera um `frame done` de um quadro que não mandou.
    Cutucar(View),
    /// A [`vigia`] desistiu: o processo da página é encerrado ([`Vigiar::Encerrar`]).
    Encerrar(View),
}

/// O estado da fila de eventos da Jangada na conexão do glove-ui.
struct Ligacao {
    qh: QueueHandle<Ligacao>,
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    viewporter: WpViewporter,
    dmabuf: ZwpLinuxDmabufV1,
    paginas: HashMap<u32, Pagina>,
    proxima: u32,
    depois: Vec<Acao>,
    /// O que fazer com os buffers depois de o compositor recusar algum.
    modo: Modo,
    /// Os formatos (fourcc, modificador) oferecidos ao motor que o compositor ainda não
    /// recusou.
    oferecidos: Vec<(u32, u64)>,
    /// Os que ele recusou (um buffer novo com um deles nem vai ao compositor).
    recusados: Vec<(u32, u64)>,
    /// Um formato saiu da lista e a display ainda não avisou o motor.
    trocar_formatos: bool,
}

/// O recuo depois de o compositor recusar `fm`: ele sai dos oferecidos e entra nos
/// recusados; sem nenhum oferecido (ou com [`MAX_RECUSAS`] recusados), tudo pela CPU.
fn recuar(oferecidos: &mut Vec<(u32, u64)>, recusados: &mut Vec<(u32, u64)>, fm: (u32, u64)) -> Modo {
    if !recusados.contains(&fm) {
        recusados.push(fm);
    }
    oferecidos.retain(|f| *f != fm);
    // Três formatos recusados: o compositor deve recusar todos (refazer os buffers a cada
    // tentativa custa um quadro).
    if recusados.len() >= MAX_RECUSAS {
        oferecidos.clear();
    }
    if oferecidos.is_empty() { Modo::Cpu } else { Modo::Normal }
}

/// Quantos formatos recusados antes de passar tudo para a CPU.
const MAX_RECUSAS: usize = 3;

/// O recuo quando o compositor recusa um buffer DMA-BUF (`failed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    /// Pela GPU. Cada formato e modificador recusado sai da lista do motor, que refaz os
    /// buffers com o próximo (como no feedback do DMA-BUF); os que ainda chegarem com o
    /// recusado vão pela CPU.
    Normal,
    /// O compositor recusou todos: os quadros vão pela CPU (a janela lê os pixels do motor
    /// e os desenha). Precisa de um driver que mapeie os buffers da GPU para a CPU (o Mesa
    /// mapeia; o da NVIDIA não: nem os ladrilhados, nem o LINEAR, que ela nem cria).
    Cpu,
    /// O último degrau: pela CPU, e ela não conseguiu ler um quadro do motor (o driver não
    /// mapeia os buffers dele, [`depois_da_leitura`]). O tipo de buffer do motor é escolhido
    /// quando a Jangada sobe (a placa vai para todos os processos da página), então não há
    /// outro caminho nesta sessão: a página fica parada (o motor não recebe mais o aviso de
    /// quadro mostrado e para de desenhar), e a janela mostra o aviso para abrir a Jangada
    /// com `JANGADA_WPE_SHM=1` ou `JANGADA_NO_GPU=1`. Antes, a janela tentava ler cada quadro,
    /// falhava, e o motor desenhava o próximo na hora: uns 1100 quadros perdidos por segundo,
    /// com a página em branco.
    SemCaminho,
}

/// O modo depois de a janela tentar ler um quadro DMA-BUF pela CPU (`leu`): no [`Modo::Cpu`],
/// a primeira leitura que falha leva ao [`Modo::SemCaminho`], sem nova tentativa. Os outros
/// modos não mudam (no [`Modo::Normal`] a CPU só lê um buffer recusado, e um buffer
/// recusado que ela não lê não diz nada dos formatos que sobram).
pub fn depois_da_leitura(modo: Modo, leu: bool) -> Modo {
    match modo {
        Modo::Cpu if !leu => Modo::SemCaminho,
        m => m,
    }
}

/// O aviso do [`Modo::SemCaminho`], no log (sempre) e na área da página.
pub const AVISO_SEM_CAMINHO: &str = "O compositor recusou os buffers da placa de vídeo, e eles não podem ser lidos pela CPU (o driver não os mapeia). Abra a Jangada com JANGADA_WPE_SHM=1 (a página desenhada na memória comum) ou com JANGADA_NO_GPU=1 (sem a placa de vídeo).";

impl Ligacao {
    /// O compositor recusou um buffer com o formato `fm`: ele sai da lista e o motor é
    /// avisado (`trocar_formatos`); sem nenhum na lista, tudo pela CPU.
    fn recusou(&mut self, fm: (u32, u64), simulado: bool) {
        if self.modo == Modo::SemCaminho {
            // Uma recusa atrasada não reabre o caminho da CPU (que já não leu).
            if !self.recusados.contains(&fm) {
                self.recusados.push(fm);
            }
            return;
        }
        let antes = self.modo;
        self.modo = recuar(&mut self.oferecidos, &mut self.recusados, fm);
        if self.modo == Modo::Normal {
            self.trocar_formatos = true;
        }
        let simulado = if simulado { " (simulado)" } else { "" };
        let quem = format!("{}:{}", nome_formato(fm.0), nome_modificador(fm.1));
        if self.modo == Modo::Cpu && antes != Modo::Cpu {
            eprintln!("jangada: o compositor recusou o buffer DMA-BUF {quem} da página{simulado} e nenhum outro formato sobrou; as páginas passam a vir pela CPU (se ficarem sem quadro, abra com JANGADA_WPE_SHM=1)");
        } else if self.modo == Modo::Normal {
            eprintln!("jangada: o compositor recusou o buffer DMA-BUF {quem} da página{simulado}; o motor passa ao próximo formato ({} sobram)", self.oferecidos.len());
        }
        crate::plataforma::QUADRO_NOVO.set(true);
    }
}

pub struct Gpu {
    conn: Connection,
    fila: RefCell<EventQueue<Ligacao>>,
    estado: RefCell<Ligacao>,
    /// Buffers do motor que acabaram (o `wl_buffer` deles é destruído na próxima vez).
    soltos: Rc<RefCell<Vec<(u32, u64)>>>,
    proximo_buffer: Cell<u64>,
    ultimo_quadro: Cell<Option<Instant>>,
    /// Quadros desde o último aviso do ritmo no log, quando ele começou e o maior
    /// intervalo entre dois quadros nele.
    contagem: Cell<(u32, Option<Instant>, Duration)>,
    /// A própria `Gpu`, para o temporizador dos retidos.
    eu: std::rc::Weak<Gpu>,
    /// Há um temporizador armado para os retidos ([`proximo_vencimento`]).
    vencimento: Cell<bool>,
    /// O prazo do temporizador da [`vigia`], se armado.
    vigiando: Cell<Option<Instant>>,
}

/// O que o compositor oferece para a GPU.
pub struct Negociado {
    /// A placa do compositor: (nó primário, nó render).
    pub placa: (String, Option<String>),
    /// Os formatos oferecidos ao motor (fourcc, modificador).
    pub formatos: Vec<(u32, u64)>,
}

impl Negociado {
    /// Os formatos para o log ("AR24:LINEAR AR24:INTEL_X_TILED …").
    pub fn formatos_texto(&self) -> String {
        self.formatos.iter().map(|&(f, m)| format!("{}:{}", nome_formato(f), nome_modificador(m))).collect::<Vec<_>>().join(" ")
    }
}

/// A consulta do feedback (numa conexão só para ela).
struct Consulta {
    retorno: Retorno,
}

/// Pergunta ao compositor (numa conexão própria, fechada em seguida) a placa e os formatos
/// da GPU. `Err`: o motivo para ficar na CPU.
pub fn negociar() -> Result<Negociado, String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("sem Wayland: {e}"))?;
    let (globais, mut fila) = registry_queue_init::<Consulta>(&conn).map_err(|e| format!("registro Wayland: {e}"))?;
    let qh = fila.handle();
    let tem = |nome: &str, v: u32| globais.contents().with_list(|l| l.iter().any(|g| g.interface == nome && g.version >= v));
    if !tem("wl_subcompositor", 1) {
        return Err("o compositor não tem wl_subcompositor".into());
    }
    if !tem("wp_viewporter", 1) {
        return Err("o compositor não tem wp_viewporter".into());
    }
    if !tem("wl_compositor", 4) {
        return Err("o compositor não tem wl_compositor v4+".into());
    }
    let dmabuf: ZwpLinuxDmabufV1 = globais.bind(&qh, 4..=5, ()).map_err(|_| "o compositor não tem zwp_linux_dmabuf_v1 v4+ (feedback)".to_string())?;
    let mut c = Consulta { retorno: Retorno::default() };
    let feedback = dmabuf.get_default_feedback(&qh, ());
    for _ in 0..4 {
        if c.retorno.pronto {
            break;
        }
        fila.roundtrip(&mut c).map_err(|e| format!("feedback do DMA-BUF: {e}"))?;
    }
    feedback.destroy();
    dmabuf.destroy();
    let _ = conn.flush();
    if !c.retorno.pronto {
        return Err("o compositor não mandou o feedback do DMA-BUF".into());
    }
    let dev = c.retorno.principal.ok_or("o feedback do DMA-BUF não diz a placa")?;
    let placa = nos_da_placa(dev).ok_or_else(|| format!("a placa {dev:#x} do compositor não está em /sys/dev/char"))?;
    let formatos = escolher_formatos(&c.retorno.formatos);
    if formatos.is_empty() {
        let todos: Vec<String> = c.retorno.formatos.iter().map(|f| nome_formato(f.0)).collect();
        return Err(format!("nenhum formato de 8 bits entre os do compositor ({})", todos.join(" ")));
    }
    Ok(Negociado { placa, formatos })
}

/// `JANGADA_WPE_RECUSAR_DMABUF` (teste do recuo): `1` recusa o primeiro formato e
/// modificador que o motor usar (os outros passam), `todos` recusa todos.
fn recusar_para_testar(fm: (u32, u64)) -> bool {
    thread_local! {
        static R: Option<String> = std::env::var("JANGADA_WPE_RECUSAR_DMABUF").ok();
        static PRIMEIRO: Cell<Option<(u32, u64)>> = const { Cell::new(None) };
    }
    R.with(|r| match r.as_deref() {
        Some("todos") => true,
        Some(_) => PRIMEIRO.with(|p| {
            let primeiro = p.get().unwrap_or(fm);
            p.set(Some(primeiro));
            primeiro == fm
        }),
        None => false,
    })
}

/// A chave de um buffer do motor (guardada no próprio objeto).
const CHAVE: &str = "jangada-gpu-buffer";

impl Gpu {
    /// Liga a apresentação pela GPU na conexão do glove-ui (depois de [`negociar`]).
    pub fn conectar(conn: &Connection) -> Result<Rc<Gpu>, String> {
        let (globais, fila) = registry_queue_init::<Ligacao>(conn).map_err(|e| format!("registro Wayland: {e}"))?;
        let qh = fila.handle();
        let compositor: WlCompositor = globais.bind(&qh, 4..=6, ()).map_err(|_| "o compositor não tem wl_compositor v4+".to_string())?;
        let subcompositor: WlSubcompositor = globais.bind(&qh, 1..=1, ()).map_err(|_| "o compositor não tem wl_subcompositor".to_string())?;
        let viewporter: WpViewporter = globais.bind(&qh, 1..=1, ()).map_err(|_| "o compositor não tem wp_viewporter".to_string())?;
        let dmabuf: ZwpLinuxDmabufV1 = globais.bind(&qh, 3..=5, ()).map_err(|_| "o compositor não tem zwp_linux_dmabuf_v1".to_string())?;
        let lig = Ligacao { qh: qh.clone(), compositor, subcompositor, viewporter, dmabuf, paginas: HashMap::new(), proxima: 1, depois: Vec::new(), modo: Modo::Normal, oferecidos: Vec::new(), recusados: Vec::new(), trocar_formatos: false };
        Ok(Rc::new_cyclic(|eu| Gpu {
            conn: conn.clone(),
            fila: RefCell::new(fila),
            estado: RefCell::new(lig),
            soltos: Rc::default(),
            proximo_buffer: Cell::new(1),
            ultimo_quadro: Cell::new(None),
            contagem: Cell::new((0, None, Duration::ZERO)),
            eu: eu.clone(),
            vencimento: Cell::new(false),
            vigiando: Cell::new(None),
        }))
    }

    /// Arma o temporizador que põe na tela o primeiro retido que vencer (um por vez).
    fn armar_vencimento(&self) {
        if self.vencimento.get() {
            return;
        }
        let Ok(e) = self.estado.try_borrow() else { return };
        let Some(prazo) = proximo_vencimento(e.paginas.values().filter_map(|p| p.retido.as_ref().map(|r| r.3)), Instant::now()) else { return };
        drop(e);
        self.vencimento.set(true);
        let eu = self.eu.clone();
        // Um milissegundo a mais: no disparo, ele já venceu.
        glib::timeout_add_local_once(prazo + Duration::from_millis(1), move || {
            if let Some(g) = eu.upgrade() {
                g.vencimento.set(false);
                g.despachar();
            }
        });
        // A fonte nova vale no próximo `poll` da GLib: fora do despacho dela (o `created`
        // vem na fila do Wayland), o `poll` em andamento não a conhece (`LacoGlib`).
        glib::MainContext::default().wakeup();
    }

    /// O próximo prazo da [`vigia`] entre as páginas na tela.
    fn proxima_vigia(&self) -> Option<Instant> {
        let e = self.estado.try_borrow().ok()?;
        e.paginas
            .values()
            .filter(|p| p.view.upgrade().is_some_and(|v| v.is_mapped()))
            .filter_map(|p| vigia(p.recebido, (p.area.2, p.area.3), p.escala, p.na_tela.is_some() || p.esperando.is_some(), p.novidade, p.cutucadas))
            .min()
    }

    /// Arma o temporizador da [`vigia`] para o próximo prazo (se for antes do armado).
    fn armar_vigia(&self) {
        let Some(prazo) = self.proxima_vigia() else { return };
        if self.vigiando.get().is_some_and(|armado| armado <= prazo) {
            return;
        }
        self.vigiando.set(Some(prazo));
        let eu = self.eu.clone();
        glib::timeout_add_local_once(prazo.saturating_duration_since(Instant::now()) + Duration::from_millis(1), move || {
            if let Some(g) = eu.upgrade() {
                if g.vigiando.get() == Some(prazo) {
                    g.vigiando.set(None);
                }
                g.vigiar();
            }
        });
        glib::MainContext::default().wakeup();
    }

    /// Cutuca o motor das páginas cujo prazo da [`vigia`] venceu, e arma o próximo.
    fn vigiar(&self) {
        let agora = Instant::now();
        {
            let Ok(mut e) = self.estado.try_borrow_mut() else { return };
            let mut acoes = Vec::new();
            for p in e.paginas.values_mut() {
                let Some(v) = p.view.upgrade().filter(|v| v.is_mapped()) else { continue };
                let devendo = p.na_tela.is_some() || p.esperando.is_some();
                if !vigia(p.recebido, (p.area.2, p.area.3), p.escala, devendo, p.novidade, p.cutucadas).is_some_and(|t| t <= agora) {
                    continue;
                }
                match depois_da_vigia(p.cutucadas) {
                    Vigiar::Cutucar => {
                        p.cutucadas += 1;
                        p.novidade = agora;
                        if depurar() {
                            eprintln!("jangada: aba {}: o motor não mandou o quadro do tamanho novo ({}x{} pt, o último {}x{} px); cutucado ({}ª vez)", p.id, p.area.2, p.area.3, p.recebido.0, p.recebido.1, p.cutucadas);
                        }
                        acoes.push(Acao::Cutucar(v));
                    }
                    Vigiar::Encerrar => {
                        // Sempre no log: é a página de erro sem outra explicação.
                        eprintln!("jangada: aba {}: o motor não desenha mais ({} cutucadas sem o quadro de {}x{} pt); o processo da página é encerrado", p.id, p.cutucadas, p.area.2, p.area.3);
                        // A vigia para até o próximo quadro (o do processo novo).
                        p.recebido = (0, 0);
                        p.cutucadas = 0;
                        acoes.push(Acao::Encerrar(v));
                    }
                }
            }
            e.depois.extend(acoes);
        }
        self.fazer_depois();
        self.armar_vigia();
    }

    /// Uma subsuperfície para a página `view`, filha de `pai` (a janela). Devolve o número
    /// dela.
    pub fn nova_pagina(&self, pai: &WlSurface, view: &View, embaixo: bool) -> u32 {
        let mut e = self.estado.borrow_mut();
        let qh = e.qh.clone();
        let superficie = e.compositor.create_surface(&qh, ());
        let sub = e.subcompositor.get_subsurface(&superficie, pai, &qh, ());
        if embaixo {
            // Vale no próximo commit da janela.
            sub.place_below(pai);
        }
        // Dessincronizada: os quadros da página vão para a tela sem esperar a janela.
        sub.set_desync();
        let viewport = e.viewporter.get_viewport(&superficie, &qh, ());
        // Sem área de entrada: o mouse passa para a janela (o glove-ui encaminha à página).
        let nada = e.compositor.create_region(&qh, ());
        superficie.set_input_region(Some(&nada));
        nada.destroy();
        superficie.commit();
        let id = e.proxima;
        e.proxima += 1;
        e.paginas.insert(id, Pagina { id, superficie, sub, pai: pai.clone(), viewport, view: view.downgrade(), buffers: HashMap::new(), na_tela: None, quadros: 0, esperando: None, area: (0, 0, 0, 0), px: (0, 0), escala: 1.0, retido: None, recebido: (0, 0), novidade: Instant::now(), cutucadas: 0 });
        drop(e);
        let _ = self.conn.flush();
        id
    }

    /// A área da página na janela (pontos) e a escala da janela. A posição vale no próximo
    /// `commit` da janela; o tamanho, já.
    pub fn posicionar(&self, id: u32, x: i32, y: i32, w: i32, h: i32, escala: f64) {
        let mut e = self.estado.borrow_mut();
        let (qh, compositor) = (e.qh.clone(), e.compositor.clone());
        let Some(p) = e.paginas.get_mut(&id) else { return };
        if (p.area == (x, y, w, h) && p.escala == escala) || w <= 0 || h <= 0 {
            return;
        }
        if (p.area.0, p.area.1) != (x, y) {
            p.sub.set_position(x, y);
        }
        if (p.area.2, p.area.3, p.escala) != (w, h, escala) {
            // Um tamanho novo: o motor tem um quadro dele para mandar.
            p.novidade = Instant::now();
            p.cutucadas = 0;
        }
        p.area = (x, y, w, h);
        p.escala = escala;
        ajustar(p, &compositor, &qh);
        p.superficie.commit();
        drop(e);
        let _ = self.conn.flush();
        self.armar_vigia();
    }

    /// Quanto da área (pontos, a partir do canto de cima à esquerda) o quadro na
    /// subsuperfície cobre; `None` sem quadro. O resto, a janela pinta com o fundo da página
    /// (no meio de um redimensionamento, até o motor mandar o quadro do tamanho novo).
    pub fn coberto(&self, id: u32) -> Option<(i32, i32)> {
        let e = self.estado.borrow();
        let p = e.paginas.get(&id)?;
        (p.px != (0, 0)).then(|| recorte(p.px, (p.area.2, p.area.3), p.escala).1)
    }

    /// A página acabou (a aba fechou): a subsuperfície e os buffers dela saem.
    pub fn remover(&self, id: u32) {
        let mut e = self.estado.borrow_mut();
        let Some(p) = e.paginas.remove(&id) else { return };
        for r in p.buffers.into_values() {
            if let Some(wl) = r.wl {
                wl.destroy();
            }
        }
        p.viewport.destroy();
        p.sub.destroy();
        p.superficie.destroy();
        drop(e);
        let _ = self.conn.flush();
    }

    /// A área da página na janela (pontos), e se ela tem um quadro na subsuperfície.
    pub fn area(&self, id: u32) -> Option<((i32, i32, i32, i32), bool)> {
        self.estado.borrow().paginas.get(&id).map(|p| (p.area, p.px != (0, 0)))
    }

    /// A aba foi para trás: o último quadro fica na subsuperfície, embaixo da escolhida
    /// (que cobre a área toda, opaca). Quando a aba volta, ele aparece na hora: o motor não
    /// manda quadro novo de uma página que não mudou, e sem ele o furo da janela ficava
    /// transparente até a página mudar. O quadro é avisado ao motor como mostrado (ele não
    /// espera o `frame` de uma página fora da tela); o buffer só volta quando o compositor o
    /// soltar, no próximo quadro dela.
    pub fn para_tras(&self, id: u32) {
        let mut e = self.estado.borrow_mut();
        let Some(p) = e.paginas.get_mut(&id) else { return };
        if let (Some((_, b)), Some(v)) = (p.na_tela.take(), p.view.upgrade()) {
            if depurar() {
                eprintln!("jangada: aba {id} para trás, com o quadro {}x{} px guardado", p.px.0, p.px.1);
            }
            e.depois.push(Acao::Desenhado(v, b));
        }
        drop(e);
        self.fazer_depois();
    }

    /// A aba foi escolhida: a subsuperfície dela sobe para cima das outras páginas (ainda
    /// embaixo da janela), e cobre o que as de trás guardam. Vale no próximo commit da
    /// janela.
    pub fn para_frente(&self, id: u32) {
        let e = self.estado.borrow();
        let Some(p) = e.paginas.get(&id) else { return };
        if depurar() {
            eprintln!("jangada: aba {id} para a frente (quadro guardado: {}x{} px)", p.px.0, p.px.1);
        }
        p.sub.place_below(&p.pai);
        drop(e);
        let _ = self.conn.flush();
    }

    /// Tira a página da tela (ex.: o motor mandou um quadro SHM, desenhado pela janela).
    pub fn esconder(&self, id: u32) {
        let mut e = self.estado.borrow_mut();
        let Some(p) = e.paginas.get_mut(&id) else { return };
        // O primeiro quadro retido não vai mais aparecer aqui: volta ao motor.
        if let (Some((_, b, _, _)), Some(v)) = (p.retido.take(), p.view.upgrade()) {
            e.depois.push(Acao::Solto(v, b));
            drop(e);
            self.fazer_depois();
            e = self.estado.borrow_mut();
        }
        let Some(p) = e.paginas.get_mut(&id) else { return };
        // Fora da subsuperfície (desenhada pela janela, ou atrás): a vigia não olha.
        p.recebido = (0, 0);
        if p.na_tela.is_none() && p.px == (0, 0) {
            return;
        }
        if depurar() {
            eprintln!("jangada: aba {id} fora da tela (sem quadro guardado)");
        }
        p.superficie.attach(None, 0, 0);
        p.superficie.commit();
        p.px = (0, 0);
        if let (Some((_, b)), Some(v)) = (p.na_tela.take(), p.view.upgrade()) {
            e.depois.push(Acao::Desenhado(v, b));
        }
        drop(e);
        let _ = self.conn.flush();
        self.fazer_depois();
    }

    /// Os primeiros quadros retidos que esperaram demais vão para a tela (chamado a cada
    /// despacho, e pelo temporizador de [`Gpu::armar_vencimento`] quando nada mais acorda a
    /// Jangada).
    fn vencer_retidos(&self) {
        let Ok(mut e) = self.estado.try_borrow_mut() else { return };
        let (qh, compositor) = (e.qh.clone(), e.compositor.clone());
        let agora = Instant::now();
        for p in e.paginas.values_mut() {
            if p.retido.as_ref().is_some_and(|r| retido_venceu(r.3, agora)) {
                mostrar_o_retido(p, &compositor, &qh);
            }
        }
    }

    /// Mostra o quadro `buffer` da página `id` com o dano `dano` (pixels do buffer; vazio:
    /// tudo). Devolve `false` se este buffer não pode ir pela GPU (o compositor o recusou):
    /// quem chamou o devolve ao motor.
    pub fn apresentar(&self, id: u32, buffer: &BufferDMABuf, dano: &[[i32; 4]]) -> bool {
        self.limpar_soltos();
        // Depois das recusas (`Modo`), o que não pode ir ao compositor vai pela CPU: o motor
        // continua desenhando em DMA-BUF (o tipo é escolhido quando o processo da página
        // nasce), e a janela lê os pixels dele.
        let fm = (buffer.format(), buffer.modifier());
        if self.modo() != Modo::Normal || self.estado.borrow().recusados.contains(&fm) {
            return false;
        }
        // Sem `zwp_linux_explicit_synchronization`, a sincronização é a implícita do
        // DMA-BUF: a cerca do motor (se veio) só é fechada.
        let cerca = buffer.take_rendering_fence();
        if cerca >= 0 {
            // SAFETY: `take_rendering_fence` passa a posse do descritor.
            drop(unsafe { OwnedFd::from_raw_fd(cerca) });
        }
        let chave = self.chave(buffer.upcast_ref());
        let mut e = self.estado.borrow_mut();
        let (qh, compositor) = (e.qh.clone(), e.compositor.clone());
        let dmabuf = e.dmabuf.clone();
        let Some(p) = e.paginas.get_mut(&id) else { return false };
        let b: Buffer = buffer.clone().upcast();
        p.recebido = (b.width(), b.height());
        p.novidade = Instant::now();
        p.cutucadas = 0;
        match p.buffers.get(&chave) {
            Some(r) if r.falhou => return false,
            Some(Registro { wl: Some(wl), .. }) => {
                let wl = wl.clone();
                let acoes = mostrar(p, &compositor, &qh, &wl, b, dano);
                e.depois.extend(acoes);
            }
            Some(_) => {
                // Ainda sendo criado: mostra quando ficar pronto (o que esperava antes
                // volta ao motor).
                if let (Some((_, velho, _)), Some(v)) = (p.esperando.take(), p.view.upgrade()) {
                    e.depois.push(Acao::Desenhado(v.clone(), velho.clone()));
                    e.depois.push(Acao::Solto(v, velho));
                }
                if let Some(p) = e.paginas.get_mut(&id) {
                    p.esperando = Some((chave, b, dano.to_vec()));
                }
            }
            None if recusar_para_testar(fm) => {
                // `JANGADA_WPE_RECUSAR_DMABUF`: faz de conta que o compositor recusou (o
                // `failed` do `zwp_linux_buffer_params_v1`), para exercitar o recuo.
                e.recusou(fm, true);
                return false;
            }
            None => {
                if depurar() {
                    let planos: Vec<String> = (0..buffer.n_planes()).map(|i| format!("{}+{}/{}", i, buffer.offset(i), buffer.stride(i))).collect();
                    eprintln!(
                        "jangada: buffer DMA-BUF novo {}x{} {} {} planos [{}] ({} da página vivos)",
                        b.width(),
                        b.height(),
                        nome_formato(buffer.format()),
                        nome_modificador(buffer.modifier()),
                        planos.join(" "),
                        p.buffers.len() + 1
                    );
                }
                let params = dmabuf.create_params(&qh, (id, chave));
                let m = buffer.modifier();
                for i in 0..buffer.n_planes() {
                    // SAFETY: o descritor é do buffer, vivo enquanto `buffer` existir; o
                    // Wayland duplica o que manda.
                    let fd = unsafe { std::os::fd::BorrowedFd::borrow_raw(buffer.fd(i)) };
                    params.add(fd.as_fd(), i, buffer.offset(i), buffer.stride(i), (m >> 32) as u32, m as u32);
                }
                params.create(b.width(), b.height(), buffer.format(), zwp_linux_buffer_params_v1::Flags::empty());
                p.buffers.insert(chave, Registro { wl: None, buffer: b.downgrade(), falhou: false });
                p.esperando = Some((chave, b.clone(), dano.to_vec()));
                // Quando o motor soltar o buffer, o `wl_buffer` dele vai junto.
                let soltos = self.soltos.clone();
                b.add_weak_ref_notify_local(move || soltos.borrow_mut().push((id, chave)));
            }
        }
        drop(e);
        let agora = Instant::now();
        let antes = self.ultimo_quadro.replace(Some(agora));
        if depurar() {
            // O ritmo só enquanto a página anima: um intervalo de mais de meio segundo é a
            // página parada (sem dano, sem quadro), não um engasgo; a conta recomeça. Com
            // o maior intervalo da janela, que é onde aparece um engasgo.
            let (n, desde, maior) = self.contagem.get();
            let intervalo = antes.map(|a| agora.duration_since(a)).unwrap_or_default();
            match desde {
                Some(d) if intervalo <= Duration::from_millis(500) => {
                    let maior = maior.max(intervalo);
                    let passou = agora.duration_since(d);
                    if passou >= Duration::from_secs(2) {
                        eprintln!("jangada: GPU {:.0} quadros/s (maior intervalo {} ms)", (n + 1) as f64 / passou.as_secs_f64(), maior.as_millis());
                        self.contagem.set((0, Some(agora), Duration::ZERO));
                    } else {
                        self.contagem.set((n + 1, Some(d), maior));
                    }
                }
                _ => self.contagem.set((0, Some(agora), Duration::ZERO)),
            }
        }
        let _ = self.conn.flush();
        self.fazer_depois();
        self.armar_vencimento();
        self.armar_vigia();
        true
    }

    /// Trata o que chegou na fila da Jangada (quadros mostrados, buffers soltos, buffers
    /// criados). Chamar depois de cada rodada de eventos do glove-ui e na batida.
    pub fn despachar(&self) {
        self.limpar_soltos();
        self.vencer_retidos();
        {
            let (Ok(mut fila), Ok(mut e)) = (self.fila.try_borrow_mut(), self.estado.try_borrow_mut()) else { return };
            if let Err(erro) = fila.dispatch_pending(&mut e) {
                eprintln!("jangada: fila Wayland da página: {erro}");
            }
        }
        let _ = self.conn.flush();
        self.fazer_depois();
        // Um retido novo (o `created` do buffer dele veio agora) ou um que ainda espera.
        self.armar_vencimento();
    }

    /// Há quadros andando (a batida da GLib fica rápida enquanto isso).
    pub fn ocupado(&self) -> bool {
        self.ultimo_quadro.get().is_some_and(|t| t.elapsed() < Duration::from_millis(300))
    }

    /// O degrau do recuo em que está (o log diz quando muda).
    pub fn modo(&self) -> Modo {
        self.estado.borrow().modo
    }

    /// A janela tentou ler pela CPU um quadro DMA-BUF (`leu`; `erro`: o motivo da falha).
    /// Devolve o modo seguinte ([`depois_da_leitura`]); ao chegar ao [`Modo::SemCaminho`],
    /// diz no log, uma vez.
    pub fn leitura(&self, leu: bool, erro: &str) -> Modo {
        let Ok(mut e) = self.estado.try_borrow_mut() else { return Modo::Cpu };
        let antes = e.modo;
        e.modo = depois_da_leitura(antes, leu);
        if e.modo == Modo::SemCaminho && antes != Modo::SemCaminho {
            eprintln!("jangada: {AVISO_SEM_CAMINHO}");
            if depurar() {
                eprintln!("jangada: a leitura do quadro DMA-BUF pela CPU: {erro}");
            }
            crate::plataforma::QUADRO_NOVO.set(true);
        }
        e.modo
    }

    /// Os formatos oferecidos ao motor (vêm da negociação).
    pub fn formatos_oferecidos(&self, formatos: Vec<(u32, u64)>) {
        self.estado.borrow_mut().oferecidos = formatos;
    }

    /// Um formato recusado saiu da lista: os que sobram, para a display oferecer ao motor
    /// (uma vez por troca).
    pub fn tomar_troca_de_formatos(&self) -> Option<Vec<(u32, u64)>> {
        let mut e = self.estado.try_borrow_mut().ok()?;
        std::mem::take(&mut e.trocar_formatos).then(|| e.oferecidos.clone())
    }

    fn chave(&self, b: &Buffer) -> u64 {
        // SAFETY: a chave é sempre um `u64` guardado aqui mesmo.
        if let Some(k) = unsafe { b.data::<u64>(CHAVE) } {
            return unsafe { *k.as_ref() };
        }
        let k = self.proximo_buffer.get();
        self.proximo_buffer.set(k + 1);
        unsafe { b.set_data(CHAVE, k) };
        k
    }

    fn limpar_soltos(&self) {
        let soltos = std::mem::take(&mut *self.soltos.borrow_mut());
        if soltos.is_empty() {
            return;
        }
        let Ok(mut e) = self.estado.try_borrow_mut() else {
            self.soltos.borrow_mut().extend(soltos);
            return;
        };
        for (id, chave) in soltos {
            if let Some(r) = e.paginas.get_mut(&id).and_then(|p| p.buffers.remove(&chave))
                && let Some(wl) = r.wl
            {
                wl.destroy();
            }
        }
    }

    fn fazer_depois(&self) {
        let acoes = match self.estado.try_borrow_mut() {
            Ok(mut e) => std::mem::take(&mut e.depois),
            Err(_) => return,
        };
        for a in acoes {
            match a {
                Acao::Desenhado(v, b) => v.buffer_rendered(&b),
                Acao::Solto(v, b) => v.buffer_released(&b),
                Acao::Cutucar(v) => {
                    // O motor não olha o buffer do `buffer-rendered` (só manda o `frame
                    // done`); um de 1x1 na memória comum, já que os dele podem ter ido.
                    if let Some(d) = v.display() {
                        let b = wpe_platform::BufferSHM::new(&d, 1, 1, wpe_platform::PixelFormat::Argb8888, &glib::Bytes::from_static(&[0; 4]), 4);
                        v.buffer_rendered(b.upcast_ref::<Buffer>());
                    }
                }
                Acao::Encerrar(v) => {
                    if let Ok(gv) = v.downcast::<crate::plataforma::GloveView>() {
                        gv.encerrar_pagina();
                    }
                }
                Acao::PelaCpu(v, b) => match v.downcast::<crate::plataforma::GloveView>() {
                    Ok(gv) => gv.quadro_pela_cpu(b),
                    Err(v) => {
                        v.buffer_rendered(&b);
                        v.buffer_released(&b);
                    }
                },
            }
        }
    }
}

/// Um quadro do motor para a subsuperfície: o primeiro da página fica retido (ver
/// [`RETER_O_PRIMEIRO`]); os outros vão para a tela. Devolve o que avisar ao motor.
fn mostrar(p: &mut Pagina, compositor: &WlCompositor, qh: &QueueHandle<Ligacao>, wl: &WlBuffer, buffer: Buffer, dano: &[[i32; 4]]) -> Vec<Acao> {
    let mut acoes = Vec::new();
    match chegada(p.quadros, p.retido.is_some()) {
        Chegada::Reter => {
            if depurar() {
                eprintln!("jangada: aba {}: o primeiro quadro retido, à espera do segundo", p.id);
            }
            // Para o motor ele foi mostrado (e desenha o próximo); o buffer fica aqui até
            // o segundo tomar o lugar dele.
            if let Some(v) = p.view.upgrade() {
                acoes.push(Acao::Desenhado(v, buffer.clone()));
            }
            p.retido = Some((wl.clone(), buffer, dano.to_vec(), Instant::now()));
            return acoes;
        }
        Chegada::Mostrar { soltar_retido } => {
            if soltar_retido {
                // Nunca foi ao compositor: volta ao motor já.
                if let (Some((_, velho, _, _)), Some(v)) = (p.retido.take(), p.view.upgrade()) {
                    acoes.push(Acao::Solto(v, velho));
                }
            }
        }
    }
    anexar(p, compositor, qh, wl, (buffer.width(), buffer.height()), dano);
    // Só o último quadro é avisado como mostrado (como na plataforma Wayland do WPE).
    p.na_tela = Some((p.quadros, buffer));
    acoes
}

/// O quadro retido esperou demais (a página só mandou um): vai para a tela. O motor já o
/// tem como mostrado.
fn mostrar_o_retido(p: &mut Pagina, compositor: &WlCompositor, qh: &QueueHandle<Ligacao>) {
    let Some((wl, buffer, dano, _)) = p.retido.take() else { return };
    if depurar() {
        eprintln!("jangada: aba {}: o segundo quadro não veio; o primeiro vai para a tela", p.id);
    }
    // O dano dele valia contra o quadro de antes, que não estava na subsuperfície: tudo.
    let _ = dano;
    anexar(p, compositor, qh, &wl, (buffer.width(), buffer.height()), &[]);
}

/// O quadro na área: o pedaço do buffer e o tamanho dele ([`recorte`]), e a região opaca
/// (só o que o quadro cobre: o resto da área é o furo da janela, que ela pinta). Vale no
/// próximo `commit` da subsuperfície.
fn ajustar(p: &Pagina, compositor: &WlCompositor, qh: &QueueHandle<Ligacao>) {
    let (w, h) = if p.px == (0, 0) {
        (p.area.2, p.area.3)
    } else {
        let ((fw, fh), dest) = recorte(p.px, (p.area.2, p.area.3), p.escala);
        p.viewport.set_source(0.0, 0.0, fw, fh);
        dest
    };
    p.viewport.set_destination(w, h);
    // A página é opaca: o compositor não precisa desenhar o que fica embaixo.
    let opaca = compositor.create_region(qh, ());
    opaca.add(0, 0, w, h);
    p.superficie.set_opaque_region(Some(&opaca));
    opaca.destroy();
}

/// Põe `wl` (de `px` pixels) na subsuperfície e pede o aviso de quadro mostrado.
fn anexar(p: &mut Pagina, compositor: &WlCompositor, qh: &QueueHandle<Ligacao>, wl: &WlBuffer, px: (i32, i32), dano: &[[i32; 4]]) {
    if crate::plataforma::depurar_quadros() {
        eprintln!("jangada: quadro GPU entregue {} ms", crate::plataforma::ms());
    }
    p.superficie.attach(Some(wl), 0, 0);
    if dano.is_empty() {
        p.superficie.damage_buffer(0, 0, i32::MAX, i32::MAX);
    } else {
        for &[x, y, w, h] in dano {
            p.superficie.damage_buffer(x, y, w, h);
        }
    }
    let antes = std::mem::replace(&mut p.px, px);
    if px != antes {
        // O corte e o tamanho do quadro mudam com o tamanho do buffer.
        ajustar(p, compositor, qh);
        // O primeiro quadro da página (ou o primeiro depois de ela sair da tela), ou um de
        // outro tamanho (um redimensionamento): a janela pintava a cor de fundo no furo, ou
        // no que o quadro de antes não cobria, e precisa desenhar de novo.
        crate::plataforma::QUADRO_NOVO.set(true);
        if depurar() {
            eprintln!("jangada: GPU mostrando {}x{} px na área {}x{} pt", px.0, px.1, p.area.2, p.area.3);
        }
    }
    p.quadros += 1;
    p.superficie.frame(qh, (p.id, p.quadros));
    p.superficie.commit();
}

impl Dispatch<WlRegistry, GlobalListContents> for Ligacao {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

/// Os objetos sem eventos que importem aqui.
macro_rules! sem_eventos {
    ($($t:ty),*) => {$(
        impl Dispatch<$t, ()> for Ligacao {
            fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
sem_eventos!(WlCompositor, WlSubcompositor, WlSubsurface, WlSurface, WlRegion, WpViewporter, WpViewport, ZwpLinuxDmabufV1);

impl Dispatch<WlRegistry, GlobalListContents> for Consulta {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for Consulta {
    fn event(_: &mut Self, _: &ZwpLinuxDmabufV1, _: <ZwpLinuxDmabufV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwpLinuxDmabufFeedbackV1, ()> for Consulta {
    fn event(st: &mut Self, _: &ZwpLinuxDmabufFeedbackV1, ev: zwp_linux_dmabuf_feedback_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use zwp_linux_dmabuf_feedback_v1::Event;
        let r = &mut st.retorno;
        match ev {
            Event::FormatTable { fd, size } => {
                // A tabela: (fourcc u32, folga u32, modificador u64) por entrada. Lida com
                // `pread` (o descritor é compartilhado: nada de mexer na posição dele).
                let mut dados = vec![0u8; size as usize];
                if std::fs::File::from(fd).read_exact_at(&mut dados, 0).is_ok() {
                    r.tabela = dados.as_chunks::<16>().0.iter().map(|c| (u32::from_ne_bytes(c[0..4].try_into().unwrap()), u64::from_ne_bytes(c[8..16].try_into().unwrap()))).collect();
                }
            }
            Event::MainDevice { device } => {
                if let Ok(b) = <[u8; 8]>::try_from(device.as_slice()) {
                    r.principal = Some(u64::from_ne_bytes(b));
                }
            }
            Event::TrancheFormats { indices } => {
                for i in indices.as_chunks::<2>().0.iter().map(|c| u16::from_ne_bytes([c[0], c[1]]) as usize) {
                    if let Some(&f) = r.tabela.get(i)
                        && !r.formatos.contains(&f)
                    {
                        r.formatos.push(f);
                    }
                }
            }
            Event::Done => r.pronto = true,
            _ => {}
        }
    }
}

impl Dispatch<ZwpLinuxBufferParamsV1, (u32, u64)> for Ligacao {
    fn event(st: &mut Self, params: &ZwpLinuxBufferParamsV1, ev: zwp_linux_buffer_params_v1::Event, &(id, chave): &(u32, u64), _: &Connection, qh: &QueueHandle<Self>) {
        use zwp_linux_buffer_params_v1::Event;
        params.destroy();
        if let Event::Created { buffer } = &ev {
            let pagina = st.paginas.get(&id);
            if !guardar_o_criado(pagina.is_some(), pagina.is_some_and(|p| p.buffers.contains_key(&chave))) {
                // A aba fechou, ou o motor já soltou este buffer.
                buffer.destroy();
                return;
            }
        }
        let compositor = st.compositor.clone();
        let Some(p) = st.paginas.get_mut(&id) else { return };
        match ev {
            Event::Created { buffer } => {
                let _ = buffer.data::<OnceLock<(u32, u64)>>().map(|d| d.set((id, chave)));
                let Some(r) = p.buffers.get_mut(&chave) else { return };
                r.wl = Some(buffer.clone());
                if p.esperando.as_ref().is_some_and(|e| e.0 == chave) {
                    let (_, b, dano) = p.esperando.take().unwrap();
                    let acoes = mostrar(p, &compositor, qh, &buffer, b, &dano);
                    st.depois.extend(acoes);
                }
            }
            Event::Failed => {
                let mut fm = None;
                if let Some(r) = p.buffers.get_mut(&chave) {
                    r.falhou = true;
                    fm = r.buffer.upgrade().and_then(|b| b.downcast::<BufferDMABuf>().ok()).map(|b| (b.format(), b.modifier()));
                }
                if p.esperando.as_ref().is_some_and(|e| e.0 == chave) {
                    let (_, b, _) = p.esperando.take().unwrap();
                    if let Some(v) = p.view.upgrade() {
                        st.depois.push(Acao::PelaCpu(v, b));
                    }
                }
                match fm {
                    Some(fm) => st.recusou(fm, false),
                    // O buffer já tinha saído: sem saber o formato, tudo pela CPU.
                    None => {
                        st.oferecidos.clear();
                        if st.modo != Modo::SemCaminho {
                            st.modo = Modo::Cpu;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    event_created_child!(Ligacao, ZwpLinuxBufferParamsV1, [
        zwp_linux_buffer_params_v1::EVT_CREATED_OPCODE => (WlBuffer, OnceLock::<(u32, u64)>::new()),
    ]);
}

impl Dispatch<WlBuffer, OnceLock<(u32, u64)>> for Ligacao {
    fn event(st: &mut Self, _: &WlBuffer, ev: wl_buffer::Event, dados: &OnceLock<(u32, u64)>, _: &Connection, _: &QueueHandle<Self>) {
        if !matches!(ev, wl_buffer::Event::Release) {
            return;
        }
        let Some(&(id, chave)) = dados.get() else { return };
        let Some(p) = st.paginas.get(&id) else { return };
        if let (Some(b), Some(v)) = (p.buffers.get(&chave).and_then(|r| r.buffer.upgrade()), p.view.upgrade()) {
            st.depois.push(Acao::Solto(v, b));
        }
    }
}

impl Dispatch<WlCallback, (u32, u64)> for Ligacao {
    fn event(st: &mut Self, _: &WlCallback, ev: wl_callback::Event, &(id, quadro): &(u32, u64), _: &Connection, _: &QueueHandle<Self>) {
        let wl_callback::Event::Done { callback_data: ms } = ev else { return };
        let Some(p) = st.paginas.get_mut(&id) else { return };
        // A fase dos tiques do ritmo dos quadros (`ritmo.rs`): a hora em que o compositor
        // mostrou o quadro.
        crate::ritmo::compositor_mostrou(ms);
        if crate::plataforma::depurar_quadros() {
            eprintln!("jangada: quadro GPU na tela {} ms", crate::plataforma::ms());
        }
        if p.na_tela.as_ref().is_some_and(|(q, _)| *q == quadro) {
            let (_, b) = p.na_tela.take().unwrap();
            if let Some(v) = p.view.upgrade() {
                st.depois.push(Acao::Desenhado(v, b));
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nomes() {
        assert_eq!(nome_formato(fourcc(b"AR24")), "AR24");
        assert_eq!(nome_modificador(0), "LINEAR");
        assert_eq!(nome_modificador(0x0100_0000_0000_0002), "INTEL_Y_TILED");
        // O bloco linear da NVIDIA (o que o Glove oferece na placa dela) e um da AMD.
        assert_eq!(nome_modificador(0x0300_0000_004f_e010), "NVIDIA:0x4fe010");
        assert_eq!(nome_modificador(0x0200_0000_0000_1234), "AMD:0x1234");
        assert_eq!(nome_modificador(0x7f00_0000_0000_0001), "0x7f00000000000001");
    }

    #[test]
    fn o_primeiro_quadro_fica_retido_ate_o_segundo() {
        // A página nunca mostrou nada: o primeiro (vazio no motor) fica retido.
        assert_eq!(chegada(0, false), Chegada::Reter);
        // O segundo toma o lugar dele, que volta ao motor sem ter aparecido.
        assert_eq!(chegada(0, true), Chegada::Mostrar { soltar_retido: true });
        // Depois, todos vão direto (a aba que volta mostra o que guardou, sem esperar).
        assert_eq!(chegada(5, false), Chegada::Mostrar { soltar_retido: false });
        // Sem o segundo, o retido entra depois de 150 ms.
        let t = Instant::now();
        assert!(!retido_venceu(t, t + Duration::from_millis(100)));
        assert!(retido_venceu(t, t + RETER_O_PRIMEIRO));
    }

    #[test]
    fn a_vigia_cutuca_o_motor_que_nao_mandou_o_tamanho_novo() {
        let t = Instant::now();
        // O último quadro tem o tamanho da área: nada a esperar (a página parada).
        assert_eq!(vigia((1100, 648), (1100, 648), 1.0, false, t, 0), None);
        assert_eq!(vigia((2200, 1296), (1100, 648), 2.0, false, t, 0), None);
        // Escala fracionária: 551 pt a 1,25 são 688,75 px; o motor desenha 689 (ou 688).
        assert_eq!(vigia((689, 600), (551, 480), 1.25, false, t, 0), None);
        assert_eq!(vigia((688, 600), (551, 480), 1.25, false, t, 0), None);
        // A janela mudou (a área é 748, o último quadro 1079) e o quadro novo não veio:
        // cutuca um segundo depois da novidade (o último redimensionamento).
        assert_eq!(vigia((1079, 648), (748, 648), 1.0, false, t, 0), Some(t + VIGIA));
        // A Jangada segura um quadro dela (à espera do compositor): quem espera é ela.
        assert_eq!(vigia((1079, 648), (748, 648), 1.0, true, t, 0), None);
        // Sem quadro nenhum ainda (a página carregando) ou sem área: nada.
        assert_eq!(vigia((0, 0), (748, 648), 1.0, false, t, 0), None);
        assert_eq!(vigia((1079, 648), (0, 648), 1.0, false, t, 0), None);
        // Sem o quadro depois da cutucada, as próximas dobram até 16 s.
        assert_eq!(vigia((1079, 648), (748, 648), 1.0, false, t, 1), Some(t + Duration::from_secs(2)));
        assert_eq!(espera_da_vigia(3), Duration::from_secs(8));
        assert_eq!(espera_da_vigia(4), VIGIA_MAX);
        assert_eq!(espera_da_vigia(40), VIGIA_MAX);
        // Três cutucadas sem quadro, e mais 8 s (uns 15 s): o processo da página é encerrado.
        assert_eq!(depois_da_vigia(0), Vigiar::Cutucar);
        assert_eq!(depois_da_vigia(2), Vigiar::Cutucar);
        assert_eq!(depois_da_vigia(CUTUCADAS_ATE_ENCERRAR), Vigiar::Encerrar);
    }

    #[test]
    fn o_retido_tem_prazo_para_entrar() {
        let t = Instant::now();
        // Sem retido, nenhum temporizador.
        assert_eq!(proximo_vencimento(std::iter::empty(), t), None);
        // O prazo é o do mais antigo: chegou há 100 ms, faltam 50.
        let agora = t + Duration::from_millis(100);
        assert_eq!(proximo_vencimento([t, t + Duration::from_millis(90)].into_iter(), agora), Some(Duration::from_millis(50)));
        // Já vencido: agora (o disparo o põe na tela).
        assert_eq!(proximo_vencimento([t].into_iter(), t + Duration::from_secs(1)), Some(Duration::ZERO));
    }

    #[test]
    fn o_quadro_vai_no_tamanho_dele_nunca_esticado() {
        // O quadro do tamanho da área (escala 1 e 2): inteiro, no tamanho da área.
        assert_eq!(recorte((1000, 600), (1000, 600), 1.0), ((1000.0, 600.0), (1000, 600)));
        assert_eq!(recorte((2000, 1200), (1000, 600), 2.0), ((2000.0, 1200.0), (1000, 600)));
        // A janela cresceu (o motor ainda manda 1000x600): o quadro fica em 1000x600, não
        // esticado até 1200x700.
        assert_eq!(recorte((1000, 600), (1200, 700), 1.0), ((1000.0, 600.0), (1000, 600)));
        assert_eq!(recorte((2000, 1200), (1200, 700), 2.0), ((2000.0, 1200.0), (1000, 600)));
        // A janela diminuiu: o quadro é cortado na área, não espremido.
        assert_eq!(recorte((1000, 600), (900, 500), 1.0), ((900.0, 500.0), (900, 500)));
        assert_eq!(recorte((2000, 1200), (900, 650), 2.0), ((1800.0, 1200.0), (900, 600)));
        // Escala fracionária: 551 pt a 1,25 são 688,75 px, e o motor desenha 689. Um pixel a
        // mais é arredondamento: o quadro vai inteiro, na área.
        assert_eq!(recorte((689, 500), (551, 400), 1.25), ((689.0, 500.0), (551, 400)));
        // Sem escala ainda (0): como 1.
        assert_eq!(recorte((800, 600), (1000, 600), 0.0), ((800.0, 600.0), (800, 600)));
    }

    #[test]
    fn o_buffer_criado_para_uma_aba_fechada_sai() {
        // A página e o buffer do motor ainda lá: fica.
        assert!(guardar_o_criado(true, true));
        // O motor soltou o buffer antes de o compositor terminar.
        assert!(!guardar_o_criado(true, false));
        // A aba fechou enquanto o compositor o criava (antes ele ficava vivo no compositor).
        assert!(!guardar_o_criado(false, false));
    }

    #[test]
    fn recuo_tira_o_recusado_e_desiste_na_terceira() {
        let (a, b, c, e) = ((1, 10), (1, 11), (2, 0), (2, 1));
        let mut oferecidos = vec![a, b, c, e];
        let mut recusados = Vec::new();
        assert_eq!(recuar(&mut oferecidos, &mut recusados, a), Modo::Normal);
        assert_eq!(oferecidos, vec![b, c, e]);
        // O mesmo de novo (um buffer que ainda estava a caminho) não conta duas vezes.
        assert_eq!(recuar(&mut oferecidos, &mut recusados, a), Modo::Normal);
        assert_eq!(recuar(&mut oferecidos, &mut recusados, b), Modo::Normal);
        assert_eq!(oferecidos, vec![c, e]);
        // O terceiro diferente: tudo pela CPU.
        assert_eq!(recuar(&mut oferecidos, &mut recusados, c), Modo::Cpu);
        assert!(oferecidos.is_empty());
        // Com um só oferecido, a primeira recusa já leva à CPU.
        let mut so_um = vec![a];
        assert_eq!(recuar(&mut so_um, &mut Vec::new(), a), Modo::Cpu);
    }

    #[test]
    fn a_terceira_recusa_sem_leitura_pela_cpu_para_a_pagina() {
        let (a, b, c) = ((fourcc(b"AR24"), 1), (fourcc(b"AR24"), 2), (fourcc(b"XR24"), 1));
        let mut oferecidos = vec![a, b, c, (fourcc(b"XR24"), 2)];
        let mut recusados = Vec::new();
        // As duas primeiras recusas: o motor passa ao próximo formato.
        assert_eq!(recuar(&mut oferecidos, &mut recusados, a), Modo::Normal);
        assert_eq!(recuar(&mut oferecidos, &mut recusados, b), Modo::Normal);
        // A terceira: tudo pela CPU, mesmo com um formato sobrando.
        let modo = recuar(&mut oferecidos, &mut recusados, c);
        assert_eq!(modo, Modo::Cpu);
        assert!(oferecidos.is_empty());
        // A CPU leu: continua pela CPU (um driver que mapeia, como o Mesa).
        assert_eq!(depois_da_leitura(modo, true), Modo::Cpu);
        // A CPU não leu (a NVIDIA não mapeia): sem caminho, de uma vez, e não sai mais dele,
        // nem com uma leitura que dê certo depois.
        let parado = depois_da_leitura(modo, false);
        assert_eq!(parado, Modo::SemCaminho);
        assert_eq!(depois_da_leitura(parado, false), Modo::SemCaminho);
        assert_eq!(depois_da_leitura(parado, true), Modo::SemCaminho);
        // Antes da terceira recusa, uma leitura que falha (de um buffer recusado) não muda o
        // modo: os formatos que sobram ainda podem ir pela GPU.
        assert_eq!(depois_da_leitura(Modo::Normal, false), Modo::Normal);
        // O aviso diz o que fazer.
        assert!(AVISO_SEM_CAMINHO.contains("JANGADA_WPE_SHM=1") && AVISO_SEM_CAMINHO.contains("JANGADA_NO_GPU=1"));
    }

    #[test]
    fn formatos_na_ordem_da_jangada() {
        let ar24 = fourcc(b"AR24");
        let xr24 = fourcc(b"XR24");
        let ab4h = fourcc(b"AB4H");
        let do_compositor = [(ab4h, 0), (xr24, 0), (ar24, 2), (ar24, 0), (ar24, 2)];
        assert_eq!(escolher_formatos(&do_compositor), vec![(ar24, 2), (ar24, 0), (xr24, 0)]);
        assert!(escolher_formatos(&[(ab4h, 0)]).is_empty());
    }
}
