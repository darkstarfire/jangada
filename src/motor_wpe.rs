//! O que muda do WebKitGTK para o WPE WebKit (feature `motor-wpe`): a plataforma da Jangada.
//! O resto do motor (sessão, scripts, sinais, downloads) é o `motor.rs`, igual nos dois.
//!
//! - A `GloveDisplay` (uma por processo) e o `WPEToplevel` da janela: as páginas nascem
//!   nelas (`no_construtor`, `nova_pagina`). Ao subir o motor, a Jangada pergunta ao
//!   compositor a placa e os formatos da GPU (`gpu::negociar`): com eles, o motor desenha
//!   na GPU (DMA-BUF); sem, na CPU (SHM).
//! - [`Lugar`]: a página na janela do glove-ui. Cada aba tem uma subsuperfície embaixo da
//!   janela, que aparece pelo buraco transparente que a Jangada deixa no lugar da página
//!   (como o `NativeHost` do GTK: o que a Jangada desenha por cima continua por cima). A
//!   escolhida fica mapeada e posta no lugar; as outras saem da tela (o motor para de
//!   desenhá-las) com o tamanho certo. Sem GPU, o quadro da CPU é desenhado no buraco.
//! - A entrada da janela vira eventos do WPE (`entrada.rs`), menos os atalhos da Jangada;
//!   o mouse anota onde está (o menu de contexto abre ali) e o clique fecha a janelinha
//!   de extensão.
//! - A área de transferência e o arrastar são os do glove-ui: copiar, recortar e colar na
//!   página passam por aqui (o WPE não tem área de transferência própria sem uma
//!   `WPEClipboard`).

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use glib::translate::{from_glib_none, ToGlibPtr};
use glove_ui::paint::draw::{rgba, solid};
use glove_ui::paint::tiny_skia::Pixmap;
use glove_ui::{Cursor, Rect, Ui};
use wpe_platform::{ToplevelExt, ToplevelState, ViewExt};

use crate::entrada::Entrada;
use crate::gpu::{self, Gpu};
use crate::motor::{wk, Pagina, WebView, AVISOS, CLIQUE_NA_PAGINA};
use crate::plataforma::{depurar, GloveDisplay, GloveToplevel, GloveView, QUADRO_NOVO, TELA_CHEIA};
use crate::motor::prelude::*;

thread_local! {
    /// A plataforma da Jangada para o motor (uma por processo).
    static DISPLAY: GloveDisplay = GloveDisplay::new();
    /// A janela, para o motor: o WebKit só desenha a página que está numa janela, e é dela
    /// que a página tira a escala da tela.
    static JANELA: GloveToplevel = DISPLAY.with(|d| {
        let t: GloveToplevel = glib::Object::builder().property("display", d).build();
        t.state_changed(ToplevelState::ACTIVE);
        t
    });
    /// Algo mudou e a janela precisa de um quadro (`motor::redesenhar`).
    static QUADRO: Cell<bool> = const { Cell::new(false) };
    /// O compositor deu placa e formatos: as páginas vão pela GPU.
    static GPU: Cell<bool> = const { Cell::new(false) };
    /// O que a página pediu à área de transferência (só a janela fala com ela).
    static AREA: RefCell<Vec<Pedido>> = const { RefCell::new(Vec::new()) };
    /// A lista de um `<select>` aberta (o WPE não desenha a dele): a página, a lista, onde
    /// ela fica na página e se a janela já a mostrou.
    static LISTA: RefCell<Option<(glib::WeakRef<WebView>, wk::OptionMenu, (i32, i32, i32, i32), bool)>> = const { RefCell::new(None) };
    /// Um `<input type=file>` pedindo arquivo (o WPE não tem a janela de escolher).
    static ARQUIVO: RefCell<Option<(glib::WeakRef<WebView>, wk::FileChooserRequest, bool)>> = const { RefCell::new(None) };
}

/// Um pedido para a área de transferência do glove-ui.
enum Pedido {
    Copiar(String),
    CopiarArquivo(PathBuf),
    Colar(glib::WeakRef<WebView>),
}

/// O motor (`motor::redesenhar`) pede um quadro.
pub fn pedir_quadro() {
    QUADRO.set(true);
}

/// A janela precisa de um quadro (e o pedido é atendido).
pub fn quadro_pedido() -> bool {
    QUADRO.replace(false) | QUADRO_NOVO.replace(false)
}

/// Sobe a plataforma (de `motor::iniciar`). `gpu`: a placa de vídeo pode desenhar
/// (Preferências e `JANGADA_NO_GPU`); `JANGADA_WPE_SHM=1` também força a CPU.
pub fn iniciar(gpu: bool) {
    let motivo = if !gpu {
        Some("a placa de vídeo está desligada (Preferências ou JANGADA_NO_GPU)".to_string())
    } else if std::env::var_os("JANGADA_WPE_SHM").is_some() {
        Some("JANGADA_WPE_SHM pedido".to_string())
    } else {
        match gpu::negociar() {
            Ok(n) => {
                if depurar() {
                    eprintln!("jangada: caminho DMA-BUF/GPU: placa {} (render {}), formatos: {}", n.placa.0, n.placa.1.as_deref().unwrap_or("-"), n.formatos_texto());
                }
                DISPLAY.with(|d| d.usar_gpu(&n.placa.0, n.placa.1.as_deref(), n.formatos));
                GPU.set(true);
                None
            }
            Err(m) => Some(m),
        }
    };
    if let Some(m) = motivo {
        if depurar() {
            eprintln!("jangada: caminho SHM/CPU: {m}");
        }
    }
}

/// O construtor de toda `WebView`: ela nasce na plataforma da Jangada.
pub fn no_construtor(b: wk::WebViewBuilder) -> wk::WebViewBuilder {
    DISPLAY.with(|d| b.display(d))
}

/// A página de uma aba nova: na janela, fora da tela até ser escolhida. E o que o WPE deixa
/// para a plataforma: a lista do `<select>` e o escolher arquivo.
pub fn nova_pagina(view: &WebView, _p: &Rc<RefCell<Pagina>>) {
    if let Some(v) = view.wpe_view() {
        JANELA.with(|j| v.set_toplevel(Some(j)));
        v.set_visible(true);
    }
    view.connect_show_option_menu(|v, menu, r| {
        let velha = LISTA.with(|l| l.borrow_mut().replace((v.downgrade(), menu.clone(), r.geometry(), false)));
        if let Some((_, m, _, _)) = velha {
            m.close();
        }
        pedir_quadro();
        true
    });
    view.connect_run_file_chooser(|v, req| {
        let velho = ARQUIVO.with(|a| a.borrow_mut().replace((v.downgrade(), req.clone(), false)));
        if let Some((_, r, _)) = velho {
            r.cancel();
        }
        pedir_quadro();
        true
    });
}

/// Um item da lista de um `<select>`: (texto, pode escolher, é o escolhido, é título de
/// grupo).
pub type ItemDaLista = (String, bool, bool, bool);

/// A lista que a página `view` abriu e ainda não foi mostrada: os itens e onde fica (na
/// página, em pontos). Só uma vez: a janela a mostra.
pub fn lista_pedida(view: &WebView) -> Option<(Vec<ItemDaLista>, (i32, i32, i32, i32))> {
    LISTA.with(|l| {
        let mut l = l.borrow_mut();
        let (w, m, r, mostrada) = l.as_mut()?;
        if *mostrada || w.upgrade().as_ref() != Some(view) {
            return None;
        }
        *mostrada = true;
        let itens = (0..m.n_items())
            .filter_map(|i| m.item(i))
            .map(|mut it| {
                let grupo = it.is_group_label();
                let texto = it.label().map(|t| t.to_string()).unwrap_or_default();
                let texto = if it.is_group_child() { format!("   {texto}") } else { texto };
                (texto, it.is_enabled() && !grupo, it.is_selected(), grupo)
            })
            .collect();
        Some((itens, *r))
    })
}

/// A pessoa escolheu o item `i` da lista (ou fechou sem escolher: `None`).
pub fn escolher_na_lista(i: Option<u32>) {
    if let Some((_, m, _, _)) = LISTA.with(|l| l.borrow_mut().take()) {
        if let Some(i) = i {
            m.activate_item(i);
        }
        m.close();
    }
}

/// Há uma lista aberta (mostrada) esperando a escolha.
pub fn lista_aberta() -> bool {
    LISTA.with(|l| l.borrow().as_ref().is_some_and(|x| x.3))
}

/// A página `view` pediu um arquivo e a janela ainda não abriu a folha. Só uma vez.
pub fn arquivo_pedido(view: &WebView) -> bool {
    ARQUIVO.with(|a| {
        let mut a = a.borrow_mut();
        match a.as_mut() {
            Some((w, _, aberta)) if !*aberta && w.upgrade().as_ref() == Some(view) => {
                *aberta = true;
                true
            }
            _ => false,
        }
    })
}

/// O arquivo escolhido na folha (ou `None`: cancelou).
pub fn arquivo_escolhido(caminho: Option<PathBuf>) {
    let Some((_, req, _)) = ARQUIVO.with(|a| a.borrow_mut().take()) else { return };
    match caminho {
        Some(c) => req.select_files(&[&c.to_string_lossy()]),
        None => req.cancel(),
    }
}

/// A janelinha de uma extensão: como uma aba (a janela a põe no lugar dela).
pub fn nova_janelinha(view: &WebView) {
    if let Some(v) = view.wpe_view() {
        JANELA.with(|j| v.set_toplevel(Some(j)));
        v.set_visible(true);
    }
}

/// O ícone do site: o WPE dá os ícones da página (`page-icons`); vale o menor com pelo
/// menos 32 px (nítido nos 16 pontos da aba em 2×) ou o maior que houver.
pub fn ligar_icone(view: &WebView, c: impl Fn(&dyn Fn(&mut Pagina)) + 'static) {
    view.connect_page_icons_notify(move |v| {
        let Some(lista) = v.page_icons() else { return };
        let mut melhor: Option<wk::Image> = None;
        for i in 0..lista.length() {
            let Some(im) = lista.get(i) else { continue };
            let w = im.width();
            if w <= 0 || w > 512 || im.height() > 512 {
                continue;
            }
            let troca = match &melhor {
                None => true,
                Some(m) => {
                    let mw = m.width();
                    (mw < 32 && w > mw) || (w >= 32 && w < mw)
                }
            };
            if troca {
                melhor = Some(im);
            }
        }
        let Some(im) = melhor else { return };
        let (w, h, linha) = (im.width(), im.height(), im.stride() as usize);
        let Some(bytes) = im.as_bytes() else { return };
        // ARGB32 pré-multiplicado (B, G, R, A na memória) → RGBA.
        let mut buf = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            let Some(l) = bytes.get(y * linha..y * linha + w as usize * 4) else { return };
            for px in l.chunks_exact(4) {
                buf.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
        }
        c(&|p| {
            p.favicon = Some((buf.clone(), w, h));
            p.favicon_novo = true;
        });
    });
}

/// A cor de fundo do motor (o que a página ainda não pintou), de uma cor do CSS.
pub fn cor_de_fundo(view: &WebView, css: &str) {
    let mut c = wk::ffi::WebKitColor { red: 0.0, green: 0.0, blue: 0.0, alpha: 1.0 };
    let Ok(t) = std::ffi::CString::new(css) else { return };
    // SAFETY: `c` e `t` vivem durante a chamada; a cor é copiada para o `Color`.
    let ok = unsafe { wk::ffi::webkit_color_parse(&mut c, t.as_ptr()) } != 0;
    if !ok {
        return;
    }
    c.alpha = 1.0;
    let mut cor: wk::Color = unsafe { from_glib_none(&c as *const wk::ffi::WebKitColor) };
    view.set_background_color(&mut cor);
}

/// "Copiar Imagem": o arquivo baixado vai para a área de transferência do glove-ui (ele
/// oferece a imagem em PNG e o arquivo). Devolve se o pedido entrou.
pub fn copiar_arquivo_de_imagem(caminho: &Path) -> bool {
    AREA.with(|a| a.borrow_mut().push(Pedido::CopiarArquivo(caminho.to_path_buf())));
    pedir_quadro();
    true
}

/// Imprimir e salvar em PDF: o WPE não tem `PrintOperation` (docs/PORTE-WPE.md, fase 4).
pub fn para_pdf(_view: &WebView, _destino: &Path, imprimir: bool) {
    let msg = if imprimir { glove_config::tr!("Imprimir ainda não funciona com o motor WPE.") } else { glove_config::tr!("Salvar em PDF ainda não funciona com o motor WPE.") };
    AVISOS.with(|a| a.borrow_mut().push(msg.to_string()));
    pedir_quadro();
}

/// As Ferramentas do Desenvolvedor: o WPE não tem o inspetor numa janela (fase 4).
pub fn inspecionar(_view: &WebView) {
    AVISOS.with(|a| a.borrow_mut().push(glove_config::tr!("As Ferramentas do Desenvolvedor ainda não abrem com o motor WPE.").to_string()));
    pedir_quadro();
}

/// Um comando de edição na página. Copiar, recortar e colar passam pela área de
/// transferência do glove-ui; o resto (desfazer, selecionar tudo) é do motor.
pub fn editar(view: &WebView, cmd: &str) {
    match cmd {
        "Copy" | "Cut" => {
            const SELECAO: &str = "(function(){var e=document.activeElement;while(e&&e.shadowRoot&&e.shadowRoot.activeElement)e=e.shadowRoot.activeElement;if(e&&(e.tagName==='INPUT'||e.tagName==='TEXTAREA')&&typeof e.selectionStart==='number')return e.value.substring(e.selectionStart,e.selectionEnd);return String(getSelection())})()";
            let (v, recortar) = (view.clone(), cmd == "Cut");
            view.evaluate_javascript(SELECAO, Some(crate::motor::MUNDO), None, None::<&gio::Cancellable>, move |r| {
                let t = r.ok().map(|v| v.to_str().to_string()).unwrap_or_default();
                if t.is_empty() {
                    return;
                }
                AREA.with(|a| a.borrow_mut().push(Pedido::Copiar(t)));
                if recortar {
                    v.execute_editing_command("Delete");
                }
                pedir_quadro();
            });
        }
        "Paste" => {
            AREA.with(|a| a.borrow_mut().push(Pedido::Colar(view.downgrade())));
            pedir_quadro();
        }
        _ => view.execute_editing_command(cmd),
    }
}

/// Dá o teclado à página.
pub fn focar(view: &WebView) {
    if let Some(v) = view.wpe_view() {
        v.focus_in();
    }
}

/// A página está com o teclado.
pub fn tem_foco(view: &WebView) -> bool {
    view.wpe_view().is_some_and(|v| v.has_focus())
}

/// Um ícone (PNG, JPEG, WebP) como RGBA pré-multiplicado: (pixels, largura, altura).
pub fn imagem_rgba(caminho: &Path) -> Option<(Vec<u8>, i32, i32)> {
    let pm = glove_ui::image::decode(caminho).ok()?;
    Some((pm.data().to_vec(), pm.width() as i32, pm.height() as i32))
}

/// A página na janela do glove-ui (o equivalente do `NativeHost` do GTK).
pub struct Lugar {
    janela: glove_ui::WaylandWindow,
    gpu: Option<Rc<Gpu>>,
    /// As páginas com subsuperfície: (a página, o número dela na `Gpu`).
    paginas: Vec<(glib::WeakRef<WebView>, u32)>,
    entrada: Entrada,
    /// O último quadro da CPU da página escolhida (sem GPU).
    quadro: Option<(glib::WeakRef<WebView>, Pixmap)>,
    /// A escala dada à janela do motor.
    escala: f64,
    /// Colar pedido: a página que recebe o que chegar.
    colar: Option<glib::WeakRef<WebView>>,
    /// A janela estava em tela cheia (o que o motor já sabe).
    cheia: bool,
}

impl Lugar {
    /// O lugar das páginas nesta janela (do primeiro quadro em diante).
    pub fn da_janela(ui: &Ui) -> Option<Lugar> {
        let janela = ui.wayland()?;
        let gpu = if GPU.get() {
            match Gpu::conectar(&janela.connection) {
                Ok(g) => Some(g),
                Err(m) => {
                    eprintln!("jangada: a GPU não ligou na janela ({m}); as páginas vêm pela CPU");
                    None
                }
            }
        } else {
            None
        };
        Some(Lugar { janela, gpu, paginas: Vec::new(), entrada: Entrada::default(), quadro: None, escala: 0.0, colar: None, cheia: false })
    }

    /// O número da subsuperfície da página (criada na primeira vez).
    fn sub(&mut self, view: &WebView) -> Option<(Rc<Gpu>, u32)> {
        let g = self.gpu.clone()?;
        self.paginas.retain(|(w, _)| w.upgrade().is_some());
        if let Some((_, id)) = self.paginas.iter().find(|(w, _)| w.upgrade().as_ref() == Some(view)) {
            return Some((g, *id));
        }
        let sup = view.wpe_view()?.downcast::<GloveView>().ok()?;
        let id = g.nova_pagina(&self.janela.surface, sup.upcast_ref(), true);
        sup.usar_gpu(g.clone(), id);
        self.paginas.push((view.downgrade(), id));
        Some((g, id))
    }

    /// Põe a página no lugar `area` (pontos). `escolhida`: a que aparece; as outras saem da
    /// tela (o motor para de desenhá-las), mas ficam no tamanho certo.
    pub fn pôr(&mut self, view: &WebView, area: Rect, escala: f32, escolhida: bool) {
        let Some(v) = view.wpe_view() else { return };
        if (self.escala - escala as f64).abs() > 0.001 {
            self.escala = escala as f64;
            JANELA.with(|j| j.scale_changed(escala as f64));
        }
        let (w, h) = (area.w.round() as i32, area.h.round() as i32);
        if w > 0 && h > 0 && (v.width(), v.height()) != (w, h) && (escolhida || v.width() == 0) {
            v.resized(w, h);
        }
        if escolhida {
            if !v.is_mapped() {
                v.map();
            }
            if let Some((g, id)) = self.sub(view) {
                g.posicionar(id, area.x.round() as i32, area.y.round() as i32, w, h);
            }
        } else {
            if v.is_mapped() {
                v.unmap();
            }
            // (Só a que já tem subsuperfície: uma aba por trás que nunca apareceu não ganha.)
            let id = self.paginas.iter().find(|(w, _)| w.upgrade().as_ref() == Some(view)).map(|(_, id)| *id);
            if let (Some(g), Some(id)) = (&self.gpu, id) {
                g.esconder(id);
            }
        }
    }

    /// Uma página que ainda se mede (a janelinha de extensão): mapeada no tamanho de `fora`,
    /// mas fora da tela (uma subsuperfície fora da janela apareceria além dela).
    pub fn medir(&mut self, view: &WebView, fora: Rect, escala: f32) {
        let Some(v) = view.wpe_view() else { return };
        let _ = escala;
        let (w, h) = (fora.w.round() as i32, fora.h.round() as i32);
        if (v.width(), v.height()) != (w, h) {
            v.resized(w, h);
        }
        if !v.is_mapped() {
            v.map();
        }
        if let Some((g, id)) = self.sub(view) {
            g.esconder(id);
        }
    }

    /// A página saiu da janela (a aba fechou).
    pub fn tirar(&mut self, view: &WebView) {
        if let Some(i) = self.paginas.iter().position(|(w, _)| w.upgrade().as_ref() == Some(view)) {
            let (_, id) = self.paginas.remove(i);
            if let Some(g) = &self.gpu {
                g.remover(id);
            }
        }
        if let Some(v) = view.wpe_view() {
            v.unmap();
        }
    }

    /// O lugar da página no desenho da janela: o buraco por onde a subsuperfície aparece
    /// ou, sem GPU, o quadro da CPU. (E, a cada quadro, a área de transferência e a tela
    /// cheia que a página pediu.)
    pub fn desenhar(&mut self, ui: &mut Ui, view: Option<&WebView>, area: Rect) {
        self.area_de_transferencia(ui);
        // A tela cheia que a página pediu vai para a janela; o motor sabe quando o
        // compositor confirma (a página espera o estado da janela para seguir).
        if let Some(f) = TELA_CHEIA.take() {
            ui.set_fullscreen(f);
        }
        if ui.is_fullscreen() != self.cheia {
            self.cheia = ui.is_fullscreen();
            let estado = if self.cheia { ToplevelState::ACTIVE | ToplevelState::FULLSCREEN } else { ToplevelState::ACTIVE };
            JANELA.with(|j| j.state_changed(estado));
        }
        let sup = view.and_then(|v| v.wpe_view()).and_then(|v| v.downcast::<GloveView>().ok());
        if let (Some(view), Some(sup)) = (view, &sup) {
            if let Some(q) = sup.tomar_quadro() {
                self.quadro = Some((view.downgrade(), q));
            }
        }
        let cpu = self.quadro.as_ref().filter(|(w, _)| w.upgrade().as_ref() == view && sup.as_ref().is_some_and(|s| s.gpu().is_none() || self.gpu.is_none()));
        match cpu {
            Some((_, q)) => ui.c.blit_pixmap(q, area.x, area.y),
            None if self.gpu.is_some() => ui.c.clear_rect(area.x, area.y, area.w, area.h),
            None => ui.c.fill_rect(area.x, area.y, area.w, area.h, &solid(rgba(255, 255, 255, 255))),
        }
    }

    /// A entrada do quadro para a página `view` (na `area`): mouse, rolagem e, com
    /// `teclado`, as teclas que a Jangada não usou (`usadas`). E a área de transferência e
    /// os arquivos soltos.
    pub fn entrada(&mut self, ui: &mut Ui, view: Option<&WebView>, pagina: Option<&Rc<RefCell<Pagina>>>, area: Rect, teclado: bool, usadas: &[String]) {
        ui.drop_as_copy();
        let Some(view) = view else { return };
        if let Some((caminhos, (x, y))) = ui.take_drop() {
            if area.contains((x, y)) {
                crate::arquivos::soltar(view, caminhos, (x - area.x) as f64, (y - area.y) as f64);
            }
        }
        let Some(v) = view.wpe_view() else { return };
        let (mx, my) = ui.pointer();
        if area.contains((mx, my)) {
            if let Some(p) = pagina {
                if let Ok(mut p) = p.try_borrow_mut() {
                    p.mouse = (mx - area.x, my - area.y);
                }
            }
            if ui.mouse_pressed() && crate::ponte::POPUP.with(|p| p.borrow().is_some()) {
                CLIQUE_NA_PAGINA.set(true);
            }
            // Um clique na página com a lista de um `<select>` aberta: ela fechou sem
            // escolha (o menu do Glove some ao clicar fora).
            if ui.mouse_pressed() && lista_aberta() {
                escolher_na_lista(None);
            }
            if let Ok(sup) = v.clone().downcast::<GloveView>() {
                ui.set_cursor(match sup.cursor().as_str() {
                    "pointer" => Cursor::Hand,
                    "text" => Cursor::Text,
                    _ => Cursor::Arrow,
                });
            }
        }
        self.entrada.encaminhar(ui, &v, area, teclado, usadas);
    }

    /// Os pedidos da página para a área de transferência e o que chegou dela.
    fn area_de_transferencia(&mut self, ui: &mut Ui) {
        for p in AREA.with(|a| std::mem::take(&mut *a.borrow_mut())) {
            match p {
                Pedido::Copiar(t) => ui.copy(&t),
                Pedido::CopiarArquivo(c) => ui.copy_files(&[c], false),
                Pedido::Colar(v) => {
                    self.colar = Some(v);
                    ui.request_paste_files();
                }
            }
        }
        if let Some(t) = ui.take_paste() {
            let Some(v) = self.colar.take().and_then(|w| w.upgrade()) else { return };
            let caminhos = crate::arquivos::caminhos_da_lista(&t);
            if !caminhos.is_empty() && t.lines().all(|l| l.trim().is_empty() || l.starts_with("file://")) {
                crate::arquivos::colar_arquivos(&v, caminhos);
            } else {
                crate::arquivos::colar_texto(&v, &t);
            }
        }
    }

    /// Trata o que o compositor mandou para as páginas (quadros mostrados, buffers soltos).
    pub fn despachar(&self) {
        if let Some(g) = &self.gpu {
            g.despachar();
        }
    }

    /// Há quadros andando pela GPU (a batida fica rápida enquanto isso).
    pub fn ocupado(&self) -> bool {
        self.gpu.as_ref().is_some_and(|g| g.ocupado())
    }
}

/// Apaga os dados dos sites. Pela ffi: o `clear` da crate `wpe-webkit` 2.54.3 está vazio
/// (`WebsiteDataManagerExtManual::clear` não chama o motor).
pub fn apagar_dados(dm: &wk::WebsiteDataManager) {
    // SAFETY: o gerente vive durante a chamada; sem retorno nem cancelamento (NULL).
    unsafe {
        wk::ffi::webkit_website_data_manager_clear(dm.to_glib_none().0, wk::WebsiteDataTypes::ALL.bits(), 0, std::ptr::null_mut(), None, std::ptr::null_mut());
    }
}

/// O que um pedido de câmera/microfone pede: (áudio, vídeo, a tela).
pub fn midia(m: &wk::UserMediaPermissionRequest) -> (bool, bool, bool) {
    let p = m.to_glib_none().0;
    // SAFETY: só leem o pedido, vivo durante a chamada.
    unsafe {
        (
            wk::ffi::webkit_user_media_permission_is_for_audio_device(p) != 0,
            wk::ffi::webkit_user_media_permission_is_for_video_device(p) != 0,
            wk::ffi::webkit_user_media_permission_is_for_display_device(p) != 0,
        )
    }
}

/// A batida da GLib no laço do glove-ui (o WPE despacha tudo pelo `GMainContext`).
pub fn girar_glib() {
    let ctx = glib::MainContext::default();
    let mut n = 0;
    while n < 64 && ctx.iteration(false) {
        n += 1;
    }
}
