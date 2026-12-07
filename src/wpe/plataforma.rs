//! A plataforma da Jangada para o WPE (WPE Platform API): o motor desenha cada quadro da
//! página num buffer e entrega aqui (`render_buffer`); a janela do glove-ui o põe na tela.
//!
//! - [`GloveDisplay`] (subclasse de `WPEDisplay`): o motor pede a ela as superfícies das
//!   páginas (`create_view`); sem placa de vídeo declarada, o motor desenha em memória comum.
//! - [`GloveView`] (subclasse de `WPEView`): a superfície de uma página. Guarda o último
//!   quadro até a janela pegá-lo ([`GloveView::tomar_quadro`]) e devolve o buffer ao motor
//!   (`buffer_rendered` + `buffer_released`), que só então desenha o próximo.
//!
//! - [`GloveToplevel`] (subclasse de `WPEToplevel`): a janela, para o motor. Todas as
//!   páginas ficam nela (`max-views` sem limite), e a tela cheia que uma página pede vai
//!   para a janela do glove-ui.
//! - [`GloveIme`]: o método de entrada, vazio (o Glove não tem `zwp_text_input_v3`).
//!
//! Dois caminhos para o quadro: com a GPU (o compositor deu placa e formatos), o buffer
//! DMA-BUF vai para a subsuperfície da página sem cópia (`gpu.rs`, docs/PORTE-WPE.md 3.4);
//! sem ela, o quadro da memória comum (SHM) é copiado para um `Pixmap` e desenhado no
//! `Canvas` do glove-ui.

use std::cell::{Cell, RefCell};
use std::ffi::CStr;
use std::rc::Rc;

use glib::prelude::*;
use glib::subclass::prelude::*;
use glove_ui::paint::tiny_skia::Pixmap;
use glib::translate::{from_glib_borrow, Borrowed, IntoGlibPtr, ToGlibPtr};
use wpe_platform::{Buffer, BufferDMABuf, BufferExt, ClipboardExt, BufferFormatUsage, BufferFormats, BufferFormatsBuilder, BufferSHM, DRMDevice, InputMethodContext, View, ViewExt};

use crate::gpu::Gpu;

thread_local! {
    /// Chegou quadro novo de alguma página (a janela redesenha).
    pub static QUADRO_NOVO: Cell<bool> = const { Cell::new(false) };
    /// O motor pediu tela cheia (ou sair dela) à janela: a janela do glove-ui atende.
    pub static TELA_CHEIA: Cell<Option<bool>> = const { Cell::new(None) };
    /// O texto que o motor copiou (Copiar e Recortar da página, `execCommand('copy')`,
    /// `navigator.clipboard`): a janela o põe na área de transferência do glove-ui.
    pub static COPIADO: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// A placa do compositor e os formatos (fourcc, modificador) que ele aceita.
type PlacaEFormatos = (DRMDevice, Vec<(u32, u64)>);

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct GloveDisplay {
        /// O caminho da GPU: a placa do compositor e os formatos que ele aceita. Sem isso
        /// (`None`), o motor desenha na CPU (`BufferSHM`).
        pub gpu: RefCell<Option<PlacaEFormatos>>,
        /// A área de transferência do motor (`get_clipboard`), criada na primeira vez.
        pub area: std::cell::OnceCell<wpe_platform::Clipboard>,
        /// Os formatos de agora, que a janela do motor dá às páginas (`GloveToplevel`):
        /// refeitos quando o recuo troca os formatos (a `WPEDisplay` guarda os dela para
        /// sempre na primeira consulta).
        pub atuais: RefCell<Option<BufferFormats>>,
        /// A tela da janela (a única), para o ritmo dos quadros (`ritmo.rs`).
        pub tela: crate::ritmo::GloveScreen,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GloveDisplay {
        const NAME: &'static str = "JangadaGloveDisplay";
        type Type = super::GloveDisplay;
        type ParentType = wpe_platform::Display;

        fn class_init(klass: &mut Self::Class) {
            // A crate liga `get_drm_device` sempre (com um nó fixo, e vaza um
            // `WPEDRMDevice` por chamada) e `get_preferred_buffer_formats` com o que o
            // `DisplayImpl` der. Com placa e sem formato, o processo da página escolhe a
            // GPU e não consegue criar o buffer ("Failed to create GBM buffer … no valid
            // format found"). Aqui os dois respondem juntos pelo `gpu`: placa e formatos
            // do compositor, ou nenhum dos dois (e o motor desenha na CPU).
            // SAFETY: a classe desta subclasse começa pela `WPEDisplayClass`, e isto roda
            // depois do `class_init` da crate, antes de existir qualquer instância.
            unsafe {
                let k = &mut *(klass as *mut Self::Class as *mut wpe_platform::ffi::WPEDisplayClass);
                k.get_drm_device = Some(placa);
                k.get_preferred_buffer_formats = Some(formatos);
                k.get_clipboard = Some(area_de_transferencia);
                k.get_n_screens = Some(quantas_telas);
                k.get_screen = Some(tela_da_display);
            }
        }
    }

    /// `WPEDisplayClass::get_n_screens`: uma tela, a da janela do glove-ui.
    unsafe extern "C" fn quantas_telas(_: *mut wpe_platform::ffi::WPEDisplay) -> std::ffi::c_uint {
        1
    }

    /// `WPEDisplayClass::get_screen` (transfer none: a display fica com ela).
    unsafe extern "C" fn tela_da_display(display: *mut wpe_platform::ffi::WPEDisplay, i: std::ffi::c_uint) -> *mut wpe_platform::ffi::WPEScreen {
        // SAFETY: como em `placa`.
        let d: Borrowed<wpe_platform::Display> = unsafe { from_glib_borrow(display) };
        match d.downcast_ref::<super::GloveDisplay>() {
            Some(g) if i == 0 => g.imp().tela.upcast_ref::<wpe_platform::Screen>().to_glib_none().0,
            _ => std::ptr::null_mut(),
        }
    }

    /// `WPEToplevelClass::get_screen` (transfer none): a tela da display. É dela que o motor
    /// tira o observador do vblank (o ritmo dos quadros); sem tela, ele usava o temporizador
    /// fixo de 60 Hz.
    unsafe extern "C" fn tela_da_janela(toplevel: *mut wpe_platform::ffi::WPEToplevel) -> *mut wpe_platform::ffi::WPEScreen {
        // SAFETY: o motor só chama isto com a própria `GloveToplevel`.
        let t: Borrowed<wpe_platform::Toplevel> = unsafe { from_glib_borrow(toplevel) };
        let Some(d) = wpe_platform::ToplevelExt::display(&*t) else { return std::ptr::null_mut() };
        match d.downcast_ref::<super::GloveDisplay>() {
            Some(g) => g.imp().tela.upcast_ref::<wpe_platform::Screen>().to_glib_none().0,
            None => std::ptr::null_mut(),
        }
    }

    impl ObjectImpl for GloveDisplay {
        fn constructed(&self) {
            self.parent_constructed();
            // O que a janela entrega à página: mouse e teclado (o glove-ui não passa toque).
            // Sem isto o motor diz à página que não há nenhum (`pointer: none`, `hover:
            // none`), o retrato de um navegador automatizado: o YouTube negava o atestado
            // (BotGuard) e o vídeo parava ao avançar (RELATORIO-PARIDADE-WPE 7.18).
            wpe_platform::DisplayExt::set_available_input_devices(&*self.obj(), super::DISPOSITIVOS);
        }
    }

    impl wpe_platform::DisplayImpl for GloveDisplay {
        fn create_view(&self) -> &View {
            let v: super::GloveView = glib::Object::builder().property("display", &*self.obj()).build();
            // O motor fica com esta referência (o C pede a posse; a crate só sabe
            // emprestar): ela nunca é solta daqui, e o `Box` vazado é só o ponteiro.
            Box::leak(Box::new(v.upcast::<View>()))
        }

        fn create_input_method_context(&self) -> &InputMethodContext {
            // Sem IME por enquanto (falta `zwp_text_input_v3` no glove-ui): um contexto
            // que não faz nada, também entregue ao motor.
            let c: super::GloveIme = glib::Object::new();
            Box::leak(Box::new(c.upcast::<InputMethodContext>()))
        }

        fn preferred_dmabuf_formats(&self) -> Option<BufferFormats> {
            let gpu = self.gpu.borrow();
            let (placa, lista) = gpu.as_ref()?;
            let b = BufferFormatsBuilder::new(Some(placa));
            b.append_group(None, BufferFormatUsage::Rendering);
            for &(f, m) in lista {
                b.append_format(f, m);
            }
            b.end()
        }

        // Exigido pela crate, mas fora da classe (`class_init`): a placa vem do `gpu`.

        fn device_node(&self) -> &CStr {
            c""
        }
    }

    /// `WPEDisplayClass::get_drm_device` (transfer none: a placa fica no `gpu`).
    unsafe extern "C" fn placa(display: *mut wpe_platform::ffi::WPEDisplay) -> *mut wpe_platform::ffi::WPEDRMDevice {
        // SAFETY: o motor só chama isto com a própria `GloveDisplay`.
        let d: Borrowed<wpe_platform::Display> = unsafe { from_glib_borrow(display) };
        let Some(d) = d.downcast_ref::<super::GloveDisplay>() else { return std::ptr::null_mut() };
        match d.imp().gpu.borrow().as_ref() {
            Some((p, _)) => p.to_glib_none().0,
            None => std::ptr::null_mut(),
        }
    }

    /// `WPEDisplayClass::get_clipboard` (transfer none: a display fica com ela). Sem ela o
    /// motor não tem onde pôr o que copia: Copiar e Recortar da página (que vale em qualquer
    /// frame, também num iframe de outro site) não chegavam a lugar nenhum. É a
    /// `WPEClipboard` comum, que guarda o conteúdo; quando o motor a muda (`change-count`),
    /// o texto vai para a janela (`COPIADO`) e dela para a área de transferência do glove-ui.
    unsafe extern "C" fn area_de_transferencia(display: *mut wpe_platform::ffi::WPEDisplay) -> *mut wpe_platform::ffi::WPEClipboard {
        // SAFETY: como em `placa`.
        let d: Borrowed<wpe_platform::Display> = unsafe { from_glib_borrow(display) };
        let Some(g) = d.downcast_ref::<super::GloveDisplay>() else { return std::ptr::null_mut() };
        let area = g.imp().area.get_or_init(|| {
            let a = wpe_platform::Clipboard::new(g);
            a.connect_change_count_notify(|a| {
                let Some(texto) = a.content().and_then(|c| c.text()) else { return };
                if texto.is_empty() {
                    return;
                }
                COPIADO.with(|c| *c.borrow_mut() = Some(texto.to_string()));
                QUADRO_NOVO.set(true);
            });
            a
        });
        area.to_glib_none().0
    }

    /// `WPEDisplayClass::get_preferred_buffer_formats` (transfer full).
    unsafe extern "C" fn formatos(display: *mut wpe_platform::ffi::WPEDisplay) -> *mut wpe_platform::ffi::WPEBufferFormats {
        // SAFETY: como em `placa`.
        let d: Borrowed<wpe_platform::Display> = unsafe { from_glib_borrow(display) };
        let Some(d) = d.downcast_ref::<super::GloveDisplay>() else { return std::ptr::null_mut() };
        match wpe_platform::DisplayImpl::preferred_dmabuf_formats(d.imp()) {
            Some(f) => f.into_glib_ptr(),
            None => std::ptr::null_mut(),
        }
    }

    #[derive(Default)]
    pub struct GloveView {
        /// O caminho da GPU desta página: a ligação e o número da subsuperfície.
        pub gpu: RefCell<Option<(Rc<Gpu>, u32)>>,
        /// O último quadro (tipo e tamanho) avisado no log.
        pub visto: Cell<(bool, i32, i32)>,
        /// O último quadro que o motor entregou e a janela ainda não pegou.
        pub quadro: RefCell<Option<Buffer>>,
        /// O cursor que a página pediu ("pointer", "text"…).
        pub cursor: RefCell<String>,
        /// A página (o `WebView`) desta janela do motor, para a [`Gpu`] encerrar o processo
        /// dela quando ele não desenha mais (`gpu::vigia`).
        pub pagina: RefCell<Option<glib::WeakRef<wpe_webkit::WebView>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GloveView {
        const NAME: &'static str = "JangadaGloveView";
        type Type = super::GloveView;
        type ParentType = View;
    }

    impl ObjectImpl for GloveView {}

    impl wpe_platform::ViewImpl for GloveView {
        fn render_buffer(&self, buffer: Buffer, dano: &[wpe_platform::ffi::WPERectangle]) {
            let dmabuf = buffer.downcast_ref::<BufferDMABuf>();
            let tipo = (dmabuf.is_some(), buffer.width(), buffer.height());
            if super::depurar() && self.visto.replace(tipo) != tipo {
                let caminho = if dmabuf.is_some() { "DMA-BUF/GPU" } else { "SHM/CPU" };
                eprintln!("jangada: quadros {}x{} px por {caminho} ({})", tipo.1, tipo.2, buffer.type_().name());
            }
            let gpu = self.gpu.borrow().clone();
            if let Some((gpu, id)) = gpu {
                if let Some(d) = dmabuf {
                    let dano: Vec<[i32; 4]> = dano.iter().map(|r| [r.x, r.y, r.width, r.height]).collect();
                    if gpu.apresentar(id, d, &dano) {
                        return;
                    }
                }
                // Um quadro na memória comum, ou um DMA-BUF que o compositor recusou (o motor
                // o mapeia para a CPU, `para_pixmap`): a janela desenha, e a subsuperfície sai.
                gpu.esconder(id);
            }
            self.obj().quadro_pela_cpu(buffer);
        }

        fn set_cursor_from_name(&self, nome: &str) {
            *self.cursor.borrow_mut() = nome.to_string();
        }
    }

    /// `WPEToplevelClass::get_preferred_buffer_formats` (transfer none): os formatos de agora
    /// da display (`GloveDisplay::atuais`, que fica com eles).
    unsafe extern "C" fn formatos_da_janela(toplevel: *mut wpe_platform::ffi::WPEToplevel) -> *mut wpe_platform::ffi::WPEBufferFormats {
        // SAFETY: o motor só chama isto com a própria `GloveToplevel`.
        let t: Borrowed<wpe_platform::Toplevel> = unsafe { from_glib_borrow(toplevel) };
        let Some(d) = wpe_platform::ToplevelExt::display(&*t) else { return std::ptr::null_mut() };
        let Some(d) = d.downcast_ref::<super::GloveDisplay>() else { return std::ptr::null_mut() };
        let mut atuais = d.imp().atuais.borrow_mut();
        if atuais.is_none() {
            *atuais = wpe_platform::DisplayImpl::preferred_dmabuf_formats(d.imp());
        }
        match atuais.as_ref() {
            Some(f) => f.to_glib_none().0,
            None => std::ptr::null_mut(),
        }
    }

    /// A janela, para o motor: a tela cheia que uma página pede (um vídeo) vai para a
    /// janela do glove-ui.
    #[derive(Default)]
    pub struct GloveToplevel;

    #[glib::object_subclass]
    impl ObjectSubclass for GloveToplevel {
        const NAME: &'static str = "JangadaGloveToplevel";
        type Type = super::GloveToplevel;
        type ParentType = wpe_platform::Toplevel;

        fn class_init(klass: &mut Self::Class) {
            // Os formatos ficam com a display (que os guarda uma vez): o da crate pede um
            // `WPEBufferFormats` novo à display a cada chamada e nunca o solta.
            // SAFETY: como na `GloveDisplay`.
            unsafe {
                let k = &mut *(klass as *mut Self::Class as *mut wpe_platform::ffi::WPEToplevelClass);
                k.get_preferred_buffer_formats = Some(formatos_da_janela);
                k.get_screen = Some(tela_da_janela);
            }
        }
    }

    impl ObjectImpl for GloveToplevel {}

    impl wpe_platform::ToplevelImpl for GloveToplevel {
        fn set_fullscreen(&self, cheia: bool) -> bool {
            TELA_CHEIA.set(Some(cheia));
            QUADRO_NOVO.set(true);
            true
        }
    }

    #[derive(Default)]
    pub struct GloveIme;

    #[glib::object_subclass]
    impl ObjectSubclass for GloveIme {
        const NAME: &'static str = "JangadaGloveIme";
        type Type = super::GloveIme;
        type ParentType = InputMethodContext;
    }

    impl ObjectImpl for GloveIme {}

    impl wpe_platform::InputMethodContextImpl for GloveIme {
        fn focus_in(&self) {}
        fn focus_out(&self) {}
        fn set_cursor_area(&self, _x: i32, _y: i32, _w: i32, _h: i32) {}
        fn set_surrounding(&self, _texto: &str, _cursor: u32, _selecao: u32) {}
        fn preedit_string(&self) -> Option<wpe_platform::PreeditString> {
            None
        }
        fn reset(&self) {}
    }
}

glib::wrapper! {
    /// A ligação do motor com a janela do glove-ui (uma por janela).
    pub struct GloveDisplay(ObjectSubclass<imp::GloveDisplay>) @extends wpe_platform::Display;
}

glib::wrapper! {
    /// A superfície de uma página.
    pub struct GloveView(ObjectSubclass<imp::GloveView>) @extends View;
}

glib::wrapper! {
    /// A janela, para o motor.
    pub struct GloveToplevel(ObjectSubclass<imp::GloveToplevel>) @extends wpe_platform::Toplevel;
}

glib::wrapper! {
    /// O método de entrada (ainda vazio).
    pub struct GloveIme(ObjectSubclass<imp::GloveIme>) @extends InputMethodContext;
}

/// `JANGADA_WPE_DEBUG=1`: conta no terminal o que a plataforma recebe do motor.
pub fn depurar() -> bool {
    thread_local!(static D: bool = std::env::var_os("JANGADA_WPE_DEBUG").is_some());
    D.with(|d| *d)
}

/// `JANGADA_WPE_DEBUG=2`: também uma linha por quadro (entregue ao compositor, mostrado por
/// ele, ou desenhado pela CPU), com o tempo desde que a plataforma subiu. É o que o
/// `ci/medir-wpe.sh` conta.
pub fn depurar_quadros() -> bool {
    thread_local!(static D: bool = std::env::var("JANGADA_WPE_DEBUG").is_ok_and(|v| v == "2"));
    D.with(|d| *d)
}

/// Milissegundos desde a primeira chamada (a plataforma subindo).
pub fn ms() -> u128 {
    static INICIO: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    INICIO.get_or_init(std::time::Instant::now).elapsed().as_millis()
}

/// Os dispositivos de entrada que a página vê (as media queries `pointer`, `hover` e
/// `any-pointer`): os que a janela do glove-ui repassa ao motor (`entrada.rs`).
const DISPOSITIVOS: wpe_platform::AvailableInputDevices =
    wpe_platform::AvailableInputDevices::MOUSE.union(wpe_platform::AvailableInputDevices::KEYBOARD);

impl GloveDisplay {
    pub fn new() -> Self {
        glib::Object::new()
    }

    /// Os formatos que sobraram depois de uma recusa do compositor: a janela do motor os
    /// dá às páginas na próxima consulta (`atuais`). Devolve se mudou algo.
    pub fn trocar_formatos(&self, novos: Vec<(u32, u64)>) -> bool {
        let mut gpu = self.imp().gpu.borrow_mut();
        let Some((_, formatos)) = gpu.as_mut() else { return false };
        if *formatos == novos || novos.is_empty() {
            return false;
        }
        *formatos = novos;
        drop(gpu);
        self.imp().atuais.borrow_mut().take();
        true
    }

    /// A tela da janela, para o motor (o ritmo dos quadros).
    pub fn tela(&self) -> &crate::ritmo::GloveScreen {
        &self.imp().tela
    }

    /// Os formatos oferecidos ao motor agora.
    pub fn formatos(&self) -> Vec<(u32, u64)> {
        self.imp().gpu.borrow().as_ref().map(|(_, f)| f.clone()).unwrap_or_default()
    }

    /// Liga o caminho da GPU (antes de criar as páginas): a placa do compositor (nó
    /// primário e render) e os formatos (fourcc, modificador) que ele aceita.
    pub fn usar_gpu(&self, primario: &str, render: Option<&str>, formatos: Vec<(u32, u64)>) {
        *self.imp().gpu.borrow_mut() = Some((DRMDevice::new(primario, render), formatos));
    }
}

impl Default for GloveDisplay {
    fn default() -> Self {
        Self::new()
    }
}

impl GloveView {
    /// Pega o quadro novo (se houver) como um `Pixmap` RGBA pré-multiplicado e o devolve
    /// ao motor. `None`: nada novo desde a última vez.
    ///
    /// Um DMA-BUF que a CPU não lê depois da terceira recusa do compositor leva ao
    /// [`Modo::SemCaminho`](crate::gpu::Modo::SemCaminho): o buffer volta ao motor sem o aviso
    /// de quadro mostrado, e ele para de desenhar (em vez de mandar o próximo na hora, para
    /// falhar de novo).
    ///
    /// `destino`: o último quadro guardado desta página. Do mesmo tamanho, o novo é escrito
    /// por cima dele (`Some(None)`), sem alocar outro a cada quadro; senão vem um novo
    /// (`Some(Some(..))`). Se a leitura falhar, ele fica como estava.
    pub fn tomar_quadro(&self, destino: Option<&mut Pixmap>) -> Option<Option<Pixmap>> {
        let buffer = self.imp().quadro.take()?;
        let lido = para_pixmap(&buffer, destino);
        let modo = match (self.gpu(), buffer.is::<BufferDMABuf>()) {
            (Some((g, _)), true) => g.leitura(lido.is_ok(), lido.as_ref().err().map(String::as_str).unwrap_or("")),
            (Some((g, _)), false) => g.modo(),
            (None, _) => crate::gpu::Modo::Normal,
        };
        if modo != crate::gpu::Modo::SemCaminho {
            self.buffer_rendered(&buffer);
        }
        self.buffer_released(&buffer);
        lido.ok()
    }

    /// Um quadro que a janela desenha (SHM, ou um DMA-BUF recusado pelo compositor).
    pub fn quadro_pela_cpu(&self, buffer: Buffer) {
        if depurar_quadros() {
            eprintln!("jangada: quadro SHM entregue {} ms", ms());
        }
        // Sem caminho (a CPU não lê os buffers do motor): o quadro só volta, e o motor fica
        // parado (`tomar_quadro`).
        if self.gpu().is_some_and(|(g, _)| g.modo() == crate::gpu::Modo::SemCaminho) {
            self.buffer_released(&buffer);
            QUADRO_NOVO.set(true);
            return;
        }
        // Um quadro que a janela não chegou a mostrar é trocado pelo novo (e devolvido
        // ao motor, senão ele espera para sempre).
        if let Some(velho) = self.imp().quadro.replace(Some(buffer)) {
            self.buffer_rendered(&velho);
            self.buffer_released(&velho);
        }
        QUADRO_NOVO.set(true);
    }

    /// Manda os quadros DMA-BUF da página `pagina` para a subsuperfície `id` de `gpu`.
    pub fn usar_gpu(&self, gpu: Rc<Gpu>, id: u32, pagina: &wpe_webkit::WebView) {
        *self.imp().gpu.borrow_mut() = Some((gpu, id));
        *self.imp().pagina.borrow_mut() = Some(pagina.downgrade());
    }

    /// Encerra o processo da página: ela passa à página de erro da Jangada ("A página parou
    /// de responder", com Tentar de Novo), que a recarrega num processo novo.
    pub fn encerrar_pagina(&self) {
        let pagina = self.imp().pagina.borrow().as_ref().and_then(|p| p.upgrade());
        if let Some(p) = pagina {
            wpe_webkit::WebViewExt::terminate_web_process(&p);
        }
    }

    /// A ligação da GPU desta página e o número da subsuperfície dela.
    pub fn gpu(&self) -> Option<(Rc<Gpu>, u32)> {
        self.imp().gpu.borrow().clone()
    }

    /// O cursor que a página pediu por último.
    pub fn cursor(&self) -> String {
        self.imp().cursor.borrow().clone()
    }
}

/// O buffer do motor (ARGB8888, pré-multiplicado: B, G, R, A na memória) num `Pixmap`
/// (R, G, B, A pré-multiplicado). O SHM vem com a largura da linha dele; o resto (DMA-BUF)
/// o próprio motor mapeia (`import_to_pixels`), em linhas sem folga.
///
/// `Err`: o motivo de não ter lido (um DMA-BUF que o driver não mapeia para a CPU).
///
/// `destino` do mesmo tamanho: escrito por cima (`Ok(None)`), igual a um novo; senão,
/// `Ok(Some(novo))`.
fn para_pixmap(buffer: &Buffer, destino: Option<&mut Pixmap>) -> Result<Option<Pixmap>, String> {
    let (w, h) = (buffer.width(), buffer.height());
    if w <= 0 || h <= 0 {
        return Err(format!("quadro vazio ({w}x{h})"));
    }
    let (dados, linha) = match buffer.downcast_ref::<BufferSHM>() {
        Some(shm) => (shm.data().ok_or("o quadro SHM sem dados")?, shm.stride() as usize),
        None => (buffer.import_to_pixels().map_err(|e| e.to_string())?, w as usize * 4),
    };
    let mut novo = None;
    let pm = match destino {
        Some(d) if (d.width(), d.height()) == (w as u32, h as u32) => d,
        _ => novo.insert(Pixmap::new(w as u32, h as u32).ok_or("sem memória para o quadro")?),
    };
    let largura = w as usize * 4;
    let destino = pm.data_mut();
    for y in 0..h as usize {
        let Some(origem) = dados.get(y * linha..y * linha + largura) else {
            // Faltaram linhas: o resto transparente, como num quadro novo.
            destino[y * largura..].fill(0);
            break;
        };
        let d = &mut destino[y * largura..(y + 1) * largura];
        for (o, px) in origem.as_chunks::<4>().0.iter().zip(d.as_chunks_mut::<4>().0) {
            px.copy_from_slice(&[o[2], o[1], o[0], o[3]]);
        }
    }
    Ok(novo)
}

#[cfg(test)]
mod testes {
    use super::*;
    use wpe_platform::DisplayExt;
    use wpe_platform::AvailableInputDevices;

    /// A página vê o mouse e o teclado da janela (sem eles: `pointer: none`, `hover: none`,
    /// e o YouTube negava o atestado e parava o vídeo no avanço) e não vê toque.
    #[test]
    fn a_pagina_ve_mouse_e_teclado() {
        let d = GloveDisplay::new();
        let disp = d.available_input_devices();
        assert!(disp.contains(AvailableInputDevices::MOUSE | AvailableInputDevices::KEYBOARD));
        assert!(!disp.contains(AvailableInputDevices::TOUCHSCREEN));
    }

    /// O quadro escrito por cima do guardado (do mesmo tamanho) sai igual a um novo; de outro
    /// tamanho, vem um novo. Com linhas faltando, o resto fica transparente nos dois.
    #[test]
    fn quadro_por_cima_do_guardado_sai_igual() {
        let d = GloveDisplay::new();
        let px: Vec<u8> = (0..3 * 2 * 4).map(|i| i as u8 * 9).collect();
        let shm = wpe_platform::BufferSHM::new(&d, 3, 2, wpe_platform::PixelFormat::Argb8888, &glib::Bytes::from(&px[..]), 12);
        let b: &Buffer = shm.upcast_ref();
        let novo = para_pixmap(b, None).unwrap().unwrap();
        let mut guardado = Pixmap::new(3, 2).unwrap();
        guardado.fill(glove_ui::paint::tiny_skia::Color::from_rgba8(1, 2, 3, 255));
        assert!(para_pixmap(b, Some(&mut guardado)).unwrap().is_none(), "escrito por cima");
        assert_eq!(guardado.data(), novo.data());
        let mut outro = Pixmap::new(4, 2).unwrap();
        assert!(para_pixmap(b, Some(&mut outro)).unwrap().is_some_and(|p| p.data() == novo.data()), "outro tamanho: um novo");
        // Só a primeira linha nos dados.
        let curto = wpe_platform::BufferSHM::new(&d, 3, 2, wpe_platform::PixelFormat::Argb8888, &glib::Bytes::from(&px[..12]), 12);
        let novo = para_pixmap(curto.upcast_ref(), None).unwrap().unwrap();
        let mut guardado = Pixmap::new(3, 2).unwrap();
        guardado.fill(glove_ui::paint::tiny_skia::Color::from_rgba8(1, 2, 3, 255));
        assert!(para_pixmap(curto.upcast_ref(), Some(&mut guardado)).unwrap().is_none());
        assert_eq!(guardado.data(), novo.data());
        assert!(novo.data()[12..].iter().all(|&b| b == 0));
    }
}
