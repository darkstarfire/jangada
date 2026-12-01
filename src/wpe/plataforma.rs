//! A plataforma da Jangada para o WPE (WPE Platform API): o motor desenha cada quadro da
//! página num buffer e entrega aqui (`render_buffer`); a janela do glove-ui o põe na tela.
//!
//! - [`GloveDisplay`] (subclasse de `WPEDisplay`): o motor pede a ela as superfícies das
//!   páginas (`create_view`), os formatos de buffer e a placa de vídeo.
//! - [`GloveView`] (subclasse de `WPEView`): a superfície de uma página. Guarda o último
//!   quadro até a janela pegá-lo ([`GloveView::tomar_quadro`]) e devolve o buffer ao motor
//!   (`buffer_rendered` + `buffer_released`), que só então desenha o próximo.
//!
//! Primeiro passo: o quadro é copiado para um `Pixmap` (CPU) e desenhado no `Canvas` do
//! glove-ui. O caminho rápido (o buffer DMA-BUF numa `wl_subsurface`, sem cópia) pede
//! `zwp_linux_dmabuf_v1` e subsuperfícies no glove-ui (docs/PORTE-WPE.md, 3.2).

use std::cell::{Cell, OnceCell, RefCell};
use std::ffi::{CStr, CString};

use glib::prelude::*;
use glib::subclass::prelude::*;
use glove_ui::paint::tiny_skia::Pixmap;
use wpe_platform::{Buffer, BufferExt, BufferFormats, BufferSHM, InputMethodContext, View, ViewExt};

thread_local! {
    /// Chegou quadro novo de alguma página (a janela redesenha).
    pub static QUADRO_NOVO: Cell<bool> = const { Cell::new(false) };
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct GloveDisplay {
        /// O nó da placa de vídeo que o motor usa (`JANGADA_WPE_DRM`).
        pub no: OnceCell<CString>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GloveDisplay {
        const NAME: &'static str = "JangadaGloveDisplay";
        type Type = super::GloveDisplay;
        type ParentType = wpe_platform::Display;
    }

    impl ObjectImpl for GloveDisplay {}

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
            // Nenhum formato DMA-BUF preferido: o motor escolhe (e, sem EGL, desenha em
            // memória comum, o `BufferSHM`).
            None
        }

        fn device_node(&self) -> &CStr {
            self.no.get_or_init(|| {
                let no = std::env::var("JANGADA_WPE_DRM").unwrap_or_else(|_| "/dev/dri/renderD128".into());
                CString::new(no).unwrap_or_default()
            })
        }
    }

    #[derive(Default)]
    pub struct GloveView {
        /// O último quadro que o motor entregou e a janela ainda não pegou.
        pub quadro: RefCell<Option<Buffer>>,
        /// O cursor que a página pediu ("pointer", "text"…).
        pub cursor: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GloveView {
        const NAME: &'static str = "JangadaGloveView";
        type Type = super::GloveView;
        type ParentType = View;
    }

    impl ObjectImpl for GloveView {}

    impl wpe_platform::ViewImpl for GloveView {
        fn render_buffer(&self, buffer: Buffer, _dano: &[wpe_platform::ffi::WPERectangle]) {
            // Um quadro que a janela não chegou a mostrar é trocado pelo novo (e devolvido
            // ao motor, senão ele espera para sempre).
            if let Some(velho) = self.quadro.replace(Some(buffer)) {
                let v = self.obj();
                v.buffer_rendered(&velho);
                v.buffer_released(&velho);
            }
            QUADRO_NOVO.set(true);
        }

        fn set_cursor_from_name(&self, nome: &str) {
            *self.cursor.borrow_mut() = nome.to_string();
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
    /// O método de entrada (ainda vazio).
    pub struct GloveIme(ObjectSubclass<imp::GloveIme>) @extends InputMethodContext;
}

impl GloveDisplay {
    pub fn new() -> Self {
        glib::Object::new()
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
    pub fn tomar_quadro(&self) -> Option<Pixmap> {
        let buffer = self.imp().quadro.take()?;
        let pm = para_pixmap(&buffer);
        self.buffer_rendered(&buffer);
        self.buffer_released(&buffer);
        pm
    }

    /// O cursor que a página pediu por último.
    pub fn cursor(&self) -> String {
        self.imp().cursor.borrow().clone()
    }
}

/// O buffer do motor (ARGB8888, pré-multiplicado: B, G, R, A na memória) num `Pixmap`
/// (R, G, B, A pré-multiplicado). O SHM vem com a largura da linha dele; o resto (DMA-BUF)
/// o próprio motor mapeia (`import_to_pixels`), em linhas sem folga.
fn para_pixmap(buffer: &Buffer) -> Option<Pixmap> {
    let (w, h) = (buffer.width(), buffer.height());
    if w <= 0 || h <= 0 {
        return None;
    }
    let (dados, linha) = match buffer.downcast_ref::<BufferSHM>() {
        Some(shm) => (shm.data()?, shm.stride() as usize),
        None => (buffer.import_to_pixels().ok()?, w as usize * 4),
    };
    let mut pm = Pixmap::new(w as u32, h as u32)?;
    let largura = w as usize * 4;
    let destino = pm.data_mut();
    for y in 0..h as usize {
        let Some(origem) = dados.get(y * linha..y * linha + largura) else { break };
        let d = &mut destino[y * largura..(y + 1) * largura];
        for (o, px) in origem.chunks_exact(4).zip(d.chunks_exact_mut(4)) {
            px.copy_from_slice(&[o[2], o[1], o[0], o[3]]);
        }
    }
    Some(pm)
}

