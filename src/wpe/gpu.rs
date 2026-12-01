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
    /// O tamanho do último buffer mostrado (pixels), para o log.
    px: (i32, i32),
}

/// O que fazer com o motor depois de soltar o estado (chamar o motor dentro do despacho
/// poderia voltar para cá).
enum Acao {
    Desenhado(View, Buffer),
    Solto(View, Buffer),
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
    /// O compositor recusou algum buffer.
    falhou: bool,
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
        let lig = Ligacao { qh: qh.clone(), compositor, subcompositor, viewporter, dmabuf, paginas: HashMap::new(), proxima: 1, depois: Vec::new(), falhou: false };
        Ok(Rc::new(Gpu {
            conn: conn.clone(),
            fila: RefCell::new(fila),
            estado: RefCell::new(lig),
            soltos: Rc::default(),
            proximo_buffer: Cell::new(1),
            ultimo_quadro: Cell::new(None),
            contagem: Cell::new((0, None, Duration::ZERO)),
        }))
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
        e.paginas.insert(id, Pagina { id, superficie, sub, viewport, view: view.downgrade(), buffers: HashMap::new(), na_tela: None, quadros: 0, esperando: None, area: (0, 0, 0, 0), px: (0, 0) });
        drop(e);
        let _ = self.conn.flush();
        id
    }

    /// A área da página na janela (pontos). A posição vale no próximo `commit` da janela; o
    /// tamanho, já.
    pub fn posicionar(&self, id: u32, x: i32, y: i32, w: i32, h: i32) {
        let mut e = self.estado.borrow_mut();
        let qh = e.qh.clone();
        let compositor = e.compositor.clone();
        let Some(p) = e.paginas.get_mut(&id) else { return };
        if p.area == (x, y, w, h) || w <= 0 || h <= 0 {
            return;
        }
        if (p.area.0, p.area.1) != (x, y) {
            p.sub.set_position(x, y);
        }
        p.viewport.set_destination(w, h);
        // A página é opaca: o compositor não precisa desenhar o que fica embaixo.
        let opaca = compositor.create_region(&qh, ());
        opaca.add(0, 0, w, h);
        p.superficie.set_opaque_region(Some(&opaca));
        opaca.destroy();
        p.superficie.commit();
        p.area = (x, y, w, h);
        drop(e);
        let _ = self.conn.flush();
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

    /// Tira a página da tela (ex.: o motor mandou um quadro SHM, desenhado pela janela).
    pub fn esconder(&self, id: u32) {
        let mut e = self.estado.borrow_mut();
        let Some(p) = e.paginas.get_mut(&id) else { return };
        if p.na_tela.is_none() && p.px == (0, 0) {
            return;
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

    /// Mostra o quadro `buffer` da página `id` com o dano `dano` (pixels do buffer; vazio:
    /// tudo). Devolve `false` se este buffer não pode ir pela GPU (o compositor o recusou):
    /// quem chamou o devolve ao motor.
    pub fn apresentar(&self, id: u32, buffer: &BufferDMABuf, dano: &[[i32; 4]]) -> bool {
        self.limpar_soltos();
        // Sem `zwp_linux_explicit_synchronization`, a sincronização é a implícita do
        // DMA-BUF: a cerca do motor (se veio) só é fechada.
        let cerca = buffer.take_rendering_fence();
        if cerca >= 0 {
            // SAFETY: `take_rendering_fence` passa a posse do descritor.
            drop(unsafe { OwnedFd::from_raw_fd(cerca) });
        }
        let chave = self.chave(buffer.upcast_ref());
        let mut e = self.estado.borrow_mut();
        let qh = e.qh.clone();
        let dmabuf = e.dmabuf.clone();
        let Some(p) = e.paginas.get_mut(&id) else { return false };
        let b: Buffer = buffer.clone().upcast();
        match p.buffers.get(&chave) {
            Some(r) if r.falhou => return false,
            Some(Registro { wl: Some(wl), .. }) => {
                let wl = wl.clone();
                mostrar(p, &qh, &wl, b, dano);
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
            None => {
                if depurar() {
                    let planos: Vec<String> = (0..buffer.n_planes()).map(|i| format!("{}+{}/{}", i, buffer.offset(i), buffer.stride(i))).collect();
                    eprintln!(
                        "jangada: buffer DMA-BUF novo {}x{} {} {} planos [{}]",
                        b.width(),
                        b.height(),
                        nome_formato(buffer.format()),
                        nome_modificador(buffer.modifier()),
                        planos.join(" ")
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
        true
    }

    /// Trata o que chegou na fila da Jangada (quadros mostrados, buffers soltos, buffers
    /// criados). Chamar depois de cada rodada de eventos do glove-ui e na batida.
    pub fn despachar(&self) {
        self.limpar_soltos();
        {
            let (Ok(mut fila), Ok(mut e)) = (self.fila.try_borrow_mut(), self.estado.try_borrow_mut()) else { return };
            if let Err(erro) = fila.dispatch_pending(&mut e) {
                eprintln!("jangada: fila Wayland da página: {erro}");
            }
        }
        let _ = self.conn.flush();
        self.fazer_depois();
    }

    /// Há quadros andando (a batida da GLib fica rápida enquanto isso).
    pub fn ocupado(&self) -> bool {
        self.ultimo_quadro.get().is_some_and(|t| t.elapsed() < Duration::from_millis(300))
    }

    /// O compositor recusou algum buffer (o log já disse qual).
    pub fn falhou(&self) -> bool {
        self.estado.borrow().falhou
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
            if let Some(r) = e.paginas.get_mut(&id).and_then(|p| p.buffers.remove(&chave)) {
                if let Some(wl) = r.wl {
                    wl.destroy();
                }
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
            }
        }
    }
}

/// Põe `wl` (o buffer `chave`) na subsuperfície e pede o aviso de quadro mostrado.
fn mostrar(p: &mut Pagina, qh: &QueueHandle<Ligacao>, wl: &WlBuffer, buffer: Buffer, dano: &[[i32; 4]]) {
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
    p.quadros += 1;
    p.superficie.frame(qh, (p.id, p.quadros));
    p.superficie.commit();
    let px = (buffer.width(), buffer.height());
    if px != p.px && depurar() {
        eprintln!("jangada: GPU mostrando {}x{} px na área {}x{} pt", px.0, px.1, p.area.2, p.area.3);
    }
    p.px = px;
    // Só o último quadro é avisado como mostrado (como na plataforma Wayland do WPE).
    p.na_tela = Some((p.quadros, buffer));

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
                    r.tabela = dados.chunks_exact(16).map(|c| (u32::from_ne_bytes(c[0..4].try_into().unwrap()), u64::from_ne_bytes(c[8..16].try_into().unwrap()))).collect();
                }
            }
            Event::MainDevice { device } => {
                if let Ok(b) = <[u8; 8]>::try_from(device.as_slice()) {
                    r.principal = Some(u64::from_ne_bytes(b));
                }
            }
            Event::TrancheFormats { indices } => {
                for i in indices.chunks_exact(2).map(|c| u16::from_ne_bytes([c[0], c[1]]) as usize) {
                    if let Some(&f) = r.tabela.get(i) {
                        if !r.formatos.contains(&f) {
                            r.formatos.push(f);
                        }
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
        let Some(p) = st.paginas.get_mut(&id) else { return };
        match ev {
            Event::Created { buffer } => {
                let _ = buffer.data::<OnceLock<(u32, u64)>>().map(|d| d.set((id, chave)));
                let Some(r) = p.buffers.get_mut(&chave) else {
                    // O motor já soltou este buffer.
                    buffer.destroy();
                    return;
                };
                r.wl = Some(buffer.clone());
                if p.esperando.as_ref().is_some_and(|e| e.0 == chave) {
                    let (_, b, dano) = p.esperando.take().unwrap();
                    mostrar(p, qh, &buffer, b, &dano);
                }
            }
            Event::Failed => {
                eprintln!("jangada: o compositor recusou um buffer DMA-BUF da página (formato/modificador?); rode com JANGADA_WPE_SHM=1 para usar a CPU");
                st.falhou = true;
                if let Some(r) = p.buffers.get_mut(&chave) {
                    r.falhou = true;
                }
                if p.esperando.as_ref().is_some_and(|e| e.0 == chave) {
                    let (_, b, _) = p.esperando.take().unwrap();
                    if let Some(v) = p.view.upgrade() {
                        st.depois.push(Acao::Desenhado(v.clone(), b.clone()));
                        st.depois.push(Acao::Solto(v, b));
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
        if !matches!(ev, wl_callback::Event::Done { .. }) {
            return;
        }
        let Some(p) = st.paginas.get_mut(&id) else { return };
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
    fn formatos_na_ordem_da_jangada() {
        let ar24 = fourcc(b"AR24");
        let xr24 = fourcc(b"XR24");
        let ab4h = fourcc(b"AB4H");
        let do_compositor = [(ab4h, 0), (xr24, 0), (ar24, 2), (ar24, 0), (ar24, 2)];
        assert_eq!(escolher_formatos(&do_compositor), vec![(ar24, 2), (ar24, 0), (xr24, 0)]);
        assert!(escolher_formatos(&[(ab4h, 0)]).is_empty());
    }
}
