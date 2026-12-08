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
        // Todas as páginas na mesma janela (abas e janelinha): o padrão do WPE é uma só, e a
        // segunda ficava sem janela, sem escala e sem formatos ("Failed to create GBM buffer
        // … no valid format found").
        let t: GloveToplevel = glib::Object::builder().property("display", d).property("max-views", u32::MAX).build();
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
    static LISTA: RefCell<Option<ListaAberta>> = const { RefCell::new(None) };
    /// Um `<input type=file>` pedindo arquivo (o WPE não tem a janela de escolher).
    static ARQUIVO: RefCell<Option<(glib::WeakRef<WebView>, wk::FileChooserRequest, bool)>> = const { RefCell::new(None) };
}

/// Um retângulo na página: (x, y, largura, altura), em pontos.
type Retangulo = (i32, i32, i32, i32);

/// A lista de um `<select>` aberta: a página, a lista, onde ela fica e se já foi mostrada.
type ListaAberta = (glib::WeakRef<WebView>, wk::OptionMenu, Retangulo, bool);

/// Um pedido para a área de transferência do glove-ui.
enum Pedido {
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
    // O relógio dos quadros no log (`JANGADA_WPE_DEBUG=2`) começa aqui.
    let _ = crate::plataforma::ms();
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
    if let Some(m) = motivo
        && depurar()
    {
        eprintln!("jangada: caminho SHM/CPU: {m}");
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
    // window.print(): o motor do WPE não imprime sozinho; a página chama a Jangada (um
    // canal no mundo da página: só pede a folha Imprimir, como o print() faz em qualquer
    // navegador).
    if let Some(ucm) = view.user_content_manager() {
        if ucm.register_script_message_handler(CANAL_IMPRIMIR, None) {
            let v = view.downgrade();
            ucm.connect_script_message_received(Some(CANAL_IMPRIMIR), move |_, _| {
                if let Some(v) = v.upgrade() {
                    crate::motor::imprimir(&v, &crate::ajustes::pasta());
                }
            });
        }
        let js = format!("window.print=function(){{try{{window.webkit.messageHandlers.{CANAL_IMPRIMIR}.postMessage('')}}catch(e){{}}}};");
        ucm.add_script(&wk::UserScript::new(&js, wk::UserContentInjectedFrames::TopFrame, wk::UserScriptInjectionTime::Start, &[], &[]));
    }
    view.connect_run_file_chooser(|v, req| {
        let velho = ARQUIVO.with(|a| a.borrow_mut().replace((v.downgrade(), req.clone(), false)));
        if let Some((_, r, _)) = velho {
            r.cancel();
        }
        pedir_quadro();
        true
    });
}

/// Uma página sem a janela do glove-ui (o `--render-mail`): na janela do motor, mapeada
/// com `w`×`h` pontos e na escala `escala`.
pub fn pagina_solta(view: &WebView, w: i32, h: i32, escala: f64) {
    let Some(v) = view.wpe_view() else { return };
    JANELA.with(|j| {
        v.set_toplevel(Some(j));
        j.scale_changed(escala);
    });
    v.set_visible(true);
    if (v.width(), v.height()) != (w, h) {
        v.resized(w, h);
    }
    if !v.is_mapped() {
        v.map();
    }
}

/// O canal do `window.print()` (no mundo da página).
const CANAL_IMPRIMIR: &str = "jangadaImprimir";

/// Um item da lista de um `<select>`: (texto, pode escolher, é o escolhido, é título de
/// grupo).
pub type ItemDaLista = (String, bool, bool, bool);

/// A lista que a página `view` abriu e ainda não foi mostrada: os itens e onde fica (na
/// página, em pontos). Só uma vez: a janela a mostra.
pub fn lista_pedida(view: &WebView) -> Option<(Vec<ItemDaLista>, Retangulo)> {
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

/// Um clique numa página fecha a janelinha de extensão? `janelinha`: `None` sem janelinha
/// aberta; `Some(true)` se a página clicada é a própria janelinha. Só um clique noutra
/// página (a aba) a fecha, como o controlador de clique das abas no WebKitGTK. O clique
/// dentro dela vai para ela: antes ele também a fechava no quadro seguinte, antes do
/// soltar chegar, e nenhuma escolha da janelinha (uma caixa, um botão) funcionava.
fn fecha_a_janelinha(janelinha: Option<bool>) -> bool {
    janelinha == Some(false)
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
            for px in l.as_chunks::<4>().0 {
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

/// A cor de fundo do motor numa página (a que ele usa antes de a página pintar).
fn fundo_de(view: &WebView) -> glove_ui::paint::Color {
    let mut c = wk::Color::new(1.0, 1.0, 1.0, 1.0);
    view.background_color(&mut c);
    // SAFETY: o `Color` é um `WebKitColor` (quatro `f64`) vivo durante a leitura.
    let k = unsafe { *glib::translate::ToGlibPtr::<*const wk::ffi::WebKitColor>::to_glib_none(&c).0 };
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    rgba(b(k.red), b(k.green), b(k.blue), 255)
}

/// "Copiar Imagem": o arquivo baixado vai para a área de transferência do glove-ui (ele
/// oferece a imagem em PNG e o arquivo). Devolve se o pedido entrou.
pub fn copiar_arquivo_de_imagem(caminho: &Path) -> bool {
    AREA.with(|a| a.borrow_mut().push(Pedido::CopiarArquivo(caminho.to_path_buf())));
    pedir_quadro();
    true
}

/// Imprimir e salvar em PDF. O WPE não tem `PrintOperation`: a página vira imagens e as
/// imagens viram um PDF em folhas A4 (`pdf.rs`). Para imprimir, a folha Imprimir do
/// glove-ui manda o PDF para a impressora (CUPS), como no GTK.
///
/// Uma página que cabe em [`LIMITE_DE_UMA_CAPTURA`] sai de uma captura só do documento
/// inteiro (a mais fiel). Uma maior sai tela por tela: a página rola, cada tela é
/// capturada e só a parte nova dela entra no PDF; os elementos fixos e grudados (`fixed`,
/// `sticky`: cabeçalhos, botões flutuantes) aparecem só na primeira. No fim a página volta
/// para onde estava. A compressão roda fora da thread principal, e na memória ficam uma
/// tela e uma folha por vez.
pub fn para_pdf(view: &WebView, destino: &Path, imprimir: bool) {
    let (view, destino) = (view.clone(), destino.to_path_buf());
    glib::MainContext::default().spawn_local(async move {
        let pdf = gerar_pdf(&view).await;
        let ok = match pdf {
            Some(bytes) => {
                let caminho = destino.clone();
                gio::spawn_blocking(move || std::fs::write(&caminho, bytes).is_ok()).await.unwrap_or(false)
            }
            None => false,
        };
        if !ok {
            let msg = if imprimir { glove_config::tr!("Não foi possível preparar a impressão.") } else { glove_config::tr!("Não foi possível salvar o PDF.") };
            AVISOS.with(|a| a.borrow_mut().push(msg.to_string()));
        } else if imprimir {
            crate::motor::IMPRIMIR.with(|i| *i.borrow_mut() = Some(destino.clone()));
        } else {
            let nome = destino.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            AVISOS.with(|a| a.borrow_mut().push(glove_config::tr!("PDF salvo em Downloads: {}", nome)));
        }
        pedir_quadro();
    });
}

/// O tamanho (em bytes, 4 por pixel) até onde a página sai de uma captura só: 64 MB, uma
/// página de 1100 px de largura com uns 15 mil de altura.
const LIMITE_DE_UMA_CAPTURA: f64 = 64.0 * 1024.0 * 1024.0;

/// Um PDF de no máximo tantas telas (uma página que não acaba, como uma rolagem infinita,
/// para aqui).
const MAX_TELAS: usize = 400;

/// As medidas da página: largura e altura do documento, a tela (largura, altura), onde ela
/// está e a escala.
const MEDIDAS: &str = "(function(){var d=document.documentElement,b=document.body;return [d.scrollWidth,Math.max(d.scrollHeight,b?b.scrollHeight:0),innerWidth,innerHeight,scrollX,scrollY,devicePixelRatio].join(',')})()";

/// Esconde o que fica fixo na tela (do jeito da página, sem mexer no layout).
const ESCONDER_FIXOS: &str = "(function(){if(!document.getElementById('jangada-pdf')){var s=document.createElement('style');s.id='jangada-pdf';s.textContent='[data-jangada-pdf]{visibility:hidden!important}';document.documentElement.appendChild(s)}var t=document.body?document.body.querySelectorAll('*'):[];for(var i=0;i<t.length;i++){var p=getComputedStyle(t[i]).position;if(p==='fixed'||p==='sticky')t[i].setAttribute('data-jangada-pdf','')}})()";

/// Desfaz o `ESCONDER_FIXOS` e volta a página para (x, y).
fn restaurar(x: f64, y: f64) -> String {
    format!("(function(){{var s=document.getElementById('jangada-pdf');if(s)s.remove();document.querySelectorAll('[data-jangada-pdf]').forEach(function(e){{e.removeAttribute('data-jangada-pdf')}});scrollTo({x},{y})}})()")
}

/// O PDF da página (os bytes), ou `None` se o motor não deu a imagem.
async fn gerar_pdf(view: &WebView) -> Option<Vec<u8>> {
    let js = |s: String| {
        let v = view.clone();
        async move { v.evaluate_javascript_future(&s, Some(crate::motor::MUNDO), None).await.ok().map(|r| r.to_str().to_string()) }
    };
    let m: Vec<f64> = js(MEDIDAS.to_string()).await?.split(',').filter_map(|n| n.parse().ok()).collect();
    let [dw, dh, vw, vh, sx, sy, dpr] = m[..] else { return None };
    let (vh, dpr) = (vh.max(1.0), dpr.max(0.1));
    // Uma captura só, se couber.
    if dw.max(vw) * dpr * dh * dpr * 4.0 <= LIMITE_DE_UMA_CAPTURA {
        let im = view.snapshot_future(wk::SnapshotRegion::FullDocument, wk::SnapshotOptions::NONE).await.ok()?;
        let (w, h, linha) = (im.width().max(0) as usize, im.height().max(0) as usize, im.stride() as usize);
        let bytes = im.as_bytes()?;
        return gio::spawn_blocking(move || crate::pdf::de_imagem(&bytes, w, h, linha)).await.ok();
    }
    // Tela por tela: as faixas vão para uma thread que monta e comprime as folhas.
    let (enviar, receber) = std::sync::mpsc::channel::<(glib::Bytes, usize, usize, usize, usize)>();
    let montador = std::thread::Builder::new()
        .name("jangada-pdf".into())
        .spawn(move || {
            let mut m: Option<crate::pdf::Montador> = None;
            for (b, w, linha, y0, y1) in receber {
                m.get_or_insert_with(|| crate::pdf::Montador::novo(w)).faixa(&b, w, linha, y0, y1);
            }
            m.map(|m| m.terminar()).unwrap_or_default()
        })
        .ok()?;
    let mut feito = 0.0_f64;
    for tela in 0..MAX_TELAS {
        let real: f64 = js(format!("scrollTo({sx},{feito});scrollY")).await.and_then(|r| r.parse().ok()).unwrap_or(feito);
        let Ok(im) = view.snapshot_future(wk::SnapshotRegion::Visible, wk::SnapshotOptions::NONE).await else { break };
        let (w, h, linha) = (im.width().max(0) as usize, im.height().max(0) as usize, im.stride() as usize);
        let Some(bytes) = im.as_bytes() else { break };
        // Só o que ainda não entrou: a última tela, encostada no fim, repete parte da anterior.
        let px = h as f64 / vh;
        let y0 = (((feito - real).max(0.0)) * px).round() as usize;
        let y1 = (((dh - real).min(vh)) * px).round() as usize;
        if y1 > y0 && enviar.send((bytes, w, linha, y0, y1)).is_err() {
            break;
        }
        feito = real + vh;
        if tela == 0 {
            let _ = js(ESCONDER_FIXOS.to_string()).await;
        }
        if feito >= dh {
            break;
        }
    }
    let _ = js(restaurar(sx, sy)).await;
    drop(enviar);
    let pdf = gio::spawn_blocking(move || montador.join().ok()).await.ok().flatten()?;
    (!pdf.is_empty()).then_some(pdf)
}

thread_local! {
    /// A porta do inspetor remoto (`WEBKIT_INSPECTOR_HTTP_SERVER`), se ligado ao abrir.
    static INSPETOR: Cell<Option<u16>> = const { Cell::new(None) };
}

/// A língua das páginas (`navigator.language`, `Accept-Language`): a do locale, como o
/// WebKitGTK (o `gtk_init` chama `setlocale`, e o WebKit lê o `LC_CTYPE`). No WPE ninguém
/// chama, o locale fica "C" e as páginas viam `en-US` (o YouTube em inglês).
pub fn idioma_das_paginas() -> Option<String> {
    idioma_do_locale(|v| std::env::var(v).ok())
}

/// A língua pelo ambiente, na ordem do `setlocale(LC_CTYPE, "")`: `LC_ALL`, `LC_CTYPE`,
/// `LANG` ("pt_BR.UTF-8" → "pt-BR"). `None` no locale "C" (fica o padrão do motor).
fn idioma_do_locale(var: impl Fn(&str) -> Option<String>) -> Option<String> {
    let valor = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().filter_map(var).find(|s| !s.is_empty())?;
    let base = valor.split(['.', '@']).next().unwrap_or("");
    (!base.is_empty() && base != "C" && base != "POSIX").then(|| base.replace('_', "-"))
}

/// Antes de o motor subir (só no começo do `main`, sem outras threads): com as Ferramentas
/// do Desenvolvedor ligadas, o inspetor do motor fica num servidor HTTP só deste computador
/// (o WPE não abre o inspetor numa janela). `porta`: a do `--debug`, ou uma livre.
pub fn preparar_inspetor(porta: Option<u16>, ligadas: bool) -> Option<u16> {
    let porta = match porta {
        Some(p) => p,
        None if ligadas => std::net::TcpListener::bind("127.0.0.1:0").ok()?.local_addr().ok()?.port(),
        None => return None,
    };
    INSPETOR.set(Some(porta));
    Some(porta)
}

/// As Ferramentas do Desenvolvedor: o inspetor remoto do motor numa aba nova (a lista das
/// páginas; escolhida uma, o inspetor dela).
pub fn inspecionar(_view: &WebView) {
    match INSPETOR.get() {
        Some(p) => {
            crate::motor::NOVAS_ABAS.with(|n| n.borrow_mut().push((format!("http://127.0.0.1:{p}/"), false, None)));
        }
        None => AVISOS.with(|a| a.borrow_mut().push(glove_config::tr!("Ligue as Ferramentas do Desenvolvedor nas Preferências e reabra a Jangada.").to_string())),
    }
    pedir_quadro();
}

/// Um comando de edição na página. Copiar, recortar e colar passam pela área de
/// transferência do glove-ui; o resto (desfazer, selecionar tudo) é do motor.
pub fn editar(view: &WebView, cmd: &str) {
    match cmd {
        // Copiar e recortar pelo motor: a seleção de qualquer frame (também num iframe de
        // outro site, que o JavaScript daqui não lê), com o que estiver em foco (campo, texto
        // rico). O motor põe o texto na área de transferência dele (`plataforma`,
        // `get_clipboard`), e a janela o passa ao glove-ui.
        "Copy" | "Cut" => view.execute_editing_command(cmd),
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
    /// O último quadro da CPU de cada página (sem GPU): a aba que volta aparece com ele
    /// na hora (o motor não manda quadro novo de uma página que não mudou).
    quadros: Guardados<glib::WeakRef<WebView>, Pixmap>,
    /// A escala dada à janela do motor.
    escala: f64,
    /// Colar pedido: a página que recebe o que chegar.
    colar: Option<glib::WeakRef<WebView>>,
    /// A janela estava em tela cheia e ativa (o que o motor já sabe).
    cheia: bool,
    ativa: bool,
}

/// O furo da janela para o quadro da página, que cobre `coberto` (pontos, a partir do canto de
/// cima à esquerda da `area`), e as faixas da área que ele não cobre (à direita e embaixo).
fn furo_e_sobras(area: Rect, coberto: Option<(i32, i32)>) -> (Rect, Vec<Rect>) {
    let Some((cw, ch)) = coberto else { return (area, Vec::new()) };
    // (Menos de meio ponto é o arredondamento: o furo vai até a borda.)
    let lado = |c: i32, a: f32| if a - c as f32 >= 0.5 { c as f32 } else { a };
    let (w, h) = (lado(cw, area.w), lado(ch, area.h));
    let mut sobras = Vec::new();
    if w < area.w {
        sobras.push(Rect { x: area.x + w, y: area.y, w: area.w - w, h: area.h });
    }
    if h < area.h {
        sobras.push(Rect { x: area.x, y: area.y + h, w, h: area.h - h });
    }
    (Rect { x: area.x, y: area.y, w, h }, sobras)
}

/// A página vai para o tamanho `novo` da área (pontos)? `atual`: o tamanho da `WPEView`
/// dela. A janela redimensionada (pela borda do glove-ui ou pelo compositor) muda a área: a
/// escolhida segue na hora (o motor desenha no tamanho novo, e a subsuperfície dela vai junto
/// em `Gpu::posicionar`); as de trás ficam no tamanho em que estavam (o motor não as redesenha
/// à toa) e seguem quando voltam, menos a que nunca teve tamanho (uma aba aberta atrás).
fn redimensionar_pagina(atual: (i32, i32), novo: (i32, i32), escolhida: bool) -> bool {
    novo.0 > 0 && novo.1 > 0 && atual != novo && (escolhida || atual.0 == 0)
}

/// A aba que vai para trás guarda o último quadro na subsuperfície (`Gpu::para_tras`)?
/// Só com um quadro lá e na mesma área da janela de agora: com a janela de outro tamanho, a
/// subsuperfície (que o compositor não recorta pela janela) apareceria fora dela, e a aba
/// sai da tela (`Gpu::esconder`); quando ela volta, o tamanho novo faz o motor desenhar.
fn guardar_atras(dela: (i32, i32, i32, i32), agora: (i32, i32, i32, i32), com_quadro: bool) -> bool {
    com_quadro && dela == agora
}

/// O último de cada um: um valor por chave, o novo no lugar do velho.
pub struct Guardados<K, V>(Vec<(K, V)>);

impl<K, V> Default for Guardados<K, V> {
    fn default() -> Self {
        Guardados(Vec::new())
    }
}

impl<K: PartialEq, V> Guardados<K, V> {
    pub fn guardar(&mut self, k: K, v: V) {
        self.0.retain(|(c, _)| *c != k);
        self.0.push((k, v));
    }

    /// O valor da primeira chave que passa em `achar`.
    pub fn de(&self, achar: impl Fn(&K) -> bool) -> Option<&V> {
        self.0.iter().find(|(k, _)| achar(k)).map(|(_, v)| v)
    }

    /// Como [`Guardados::de`], para mudar o valor no lugar.
    pub fn de_mut(&mut self, achar: impl Fn(&K) -> bool) -> Option<&mut V> {
        self.0.iter_mut().find(|(k, _)| achar(k)).map(|(_, v)| v)
    }

    pub fn reter(&mut self, ficar: impl Fn(&K) -> bool) {
        self.0.retain(|(k, _)| ficar(k));
    }
}

impl Lugar {
    /// O lugar das páginas nesta janela (do primeiro quadro em diante).
    pub fn da_janela(ui: &Ui) -> Option<Lugar> {
        let janela = ui.wayland()?;
        let gpu = if GPU.get() {
            match Gpu::conectar(&janela.connection) {
                Ok(g) => {
                    g.formatos_oferecidos(DISPLAY.with(|d| d.formatos()));
                    Some(g)
                }
                Err(m) => {
                    eprintln!("jangada: a GPU não ligou na janela ({m}); as páginas vêm pela CPU");
                    None
                }
            }
        } else {
            None
        };
        Some(Lugar { janela, gpu, paginas: Vec::new(), entrada: Entrada::default(), quadros: Guardados::default(), escala: 0.0, colar: None, cheia: false, ativa: true })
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
        sup.usar_gpu(g.clone(), id, view);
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
        if redimensionar_pagina((v.width(), v.height()), (w, h), escolhida) {
            v.resized(w, h);
        }
        let lugar = (area.x.round() as i32, area.y.round() as i32, w, h);
        if escolhida {
            // A aba que volta sobe para cima das outras; o último quadro dela está lá.
            let voltou = !v.is_mapped();
            if voltou {
                v.map();
            }
            if let Some((g, id)) = self.sub(view) {
                if voltou {
                    g.para_frente(id);
                    QUADRO_NOVO.set(true);
                }
                g.posicionar(id, lugar.0, lugar.1, w, h, escala as f64);
            }
        } else {
            if v.is_mapped() {
                v.unmap();
            }
            // (Só a que já tem subsuperfície: uma aba por trás que nunca apareceu não ganha.)
            let id = self.paginas.iter().find(|(w, _)| w.upgrade().as_ref() == Some(view)).map(|(_, id)| *id);
            if let (Some(g), Some(id)) = (&self.gpu, id) {
                match g.area(id) {
                    Some((dela, com_quadro)) if guardar_atras(dela, lugar, com_quadro) => g.para_tras(id),
                    _ => g.esconder(id),
                }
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
        // O estado da janela para o motor: ativa (segue o foco do teclado do compositor) e
        // em tela cheia.
        let estado = (ui.is_fullscreen(), ui.window_active());
        if estado != (self.cheia, self.ativa) {
            (self.cheia, self.ativa) = estado;
            let mut s = ToplevelState::empty();
            if self.ativa {
                s |= ToplevelState::ACTIVE;
            }
            if self.cheia {
                s |= ToplevelState::FULLSCREEN;
            }
            JANELA.with(|j| j.state_changed(s));
        }
        let sup = view.and_then(|v| v.wpe_view()).and_then(|v| v.downcast::<GloveView>().ok());
        if let (Some(view), Some(sup)) = (view, &sup)
            && let Some(q) = sup.tomar_quadro(self.quadros.de_mut(|w| w.upgrade().as_ref() == Some(view)))
        {
            // No caminho SHM a página não tem superfície própria (nem `frame` do
            // compositor): o quadro aparece quando a janela o desenha, aqui.
            if crate::plataforma::depurar_quadros() {
                eprintln!("jangada: quadro SHM na tela {} ms", crate::plataforma::ms());
            }
            // Escrito por cima do guardado (do mesmo tamanho), ou um novo no lugar dele.
            if let Some(q) = q {
                self.quadros.guardar(view.downgrade(), q);
            }
        }
        // O quadro da CPU aparece sem GPU, para uma página sem subsuperfície, ou depois de o
        // compositor recusar um DMA-BUF (`Gpu::falhou`).
        let modo = self.gpu.as_ref().map(|g| g.modo());
        let pela_cpu = modo.is_none_or(|m| m != gpu::Modo::Normal);
        self.recuo();
        // (As páginas fechadas saem.)
        self.quadros.reter(|w| w.upgrade().is_some());
        let cpu = view.filter(|_| sup.as_ref().is_some_and(|s| s.gpu().is_none() || pela_cpu)).and_then(|v| self.quadros.de(|w| w.upgrade().as_ref() == Some(v)));
        // Pela GPU, a janela abre um furo onde a subsuperfície da página aparece. Uma página
        // que ainda não mandou quadro nenhum (a aba aberta atrás, que aparece pela primeira
        // vez) deixaria o furo transparente: até o primeiro quadro, a janela pinta a cor de
        // fundo do motor (o primeiro quadro pede outro desenho da janela, que abre o furo).
        let id = view.and_then(|v| self.paginas.iter().find(|(w, _)| w.upgrade().as_ref() == Some(v)).map(|(_, id)| *id));
        let coberto = match (&self.gpu, id) {
            (Some(g), Some(id)) => g.coberto(id),
            _ => None,
        };
        let sem_quadro = view.is_some() && coberto.is_none();
        match cpu {
            Some(q) => ui.c.blit_pixmap(q, area.x, area.y),
            // Sem caminho para o quadro (o compositor recusou os buffers da placa, e a CPU não
            // os lê): o aviso no lugar da página, em vez de uma área em branco sem explicação.
            None if modo == Some(gpu::Modo::SemCaminho) && view.is_some() => {
                ui.c.fill_rect(area.x, area.y, area.w, area.h, &solid(rgba(255, 255, 255, 255)));
                let largura = (area.w - 48.0).clamp(120.0, 560.0);
                let caixa = Rect::new(area.x + (area.w - largura) / 2.0, area.y + 40.0, largura, (area.h - 40.0).max(60.0));
                ui.area(caixa, |ui| {
                    ui.label_ex(glove_config::tr!("A página não pode aparecer"), 15.0, true, rgba(20, 20, 20, 255));
                    ui.space(6.0);
                    ui.paragraph(glove_config::tr(gpu::AVISO_SEM_CAMINHO));
                });
            }
            None if !pela_cpu && sem_quadro => {
                let cor = view.map(fundo_de).unwrap_or(rgba(255, 255, 255, 255));
                if crate::plataforma::depurar_quadros() {
                    eprintln!("jangada: a página ainda sem quadro: a janela pinta o fundo dela");
                }
                // A cor da página, sem a troca do tema escuro da janela (que a escureceria).
                let antes = std::mem::replace(&mut ui.c.dark_remap, false);
                ui.c.fill_rect(area.x, area.y, area.w, area.h, &solid(cor));
                ui.c.dark_remap = antes;
            }
            None if !pela_cpu => {
                // O furo só onde o quadro da página está; no que ele não cobre (a janela
                // cresceu e o motor ainda não mandou o quadro do tamanho novo), o fundo dela,
                // em vez de um buraco para a área de trabalho.
                let (furo, sobras) = furo_e_sobras(area, coberto);
                ui.c.clear_rect(furo.x, furo.y, furo.w, furo.h);
                if !sobras.is_empty() {
                    let cor = view.map(fundo_de).unwrap_or(rgba(255, 255, 255, 255));
                    let antes = std::mem::replace(&mut ui.c.dark_remap, false);
                    for r in sobras {
                        ui.c.fill_rect(r.x, r.y, r.w, r.h, &solid(cor));
                    }
                    ui.c.dark_remap = antes;
                }
            }
            None => ui.c.fill_rect(area.x, area.y, area.w, area.h, &solid(rgba(255, 255, 255, 255))),
        }
    }

    /// A entrada do quadro para a página `view` (na `area`): mouse, rolagem e, com
    /// `teclado`, as teclas que a Jangada não usou (`usadas`). E a área de transferência e
    /// os arquivos soltos.
    pub fn entrada(&mut self, ui: &mut Ui, view: Option<&WebView>, pagina: Option<&Rc<RefCell<Pagina>>>, area: Rect, teclado: bool, usadas: &[String]) {
        ui.drop_as_copy();
        let Some(view) = view else { return };
        if let Some((caminhos, (x, y))) = ui.take_drop()
            && area.contains((x, y))
        {
            crate::arquivos::soltar(view, caminhos, (x - area.x) as f64, (y - area.y) as f64);
        }
        let Some(v) = view.wpe_view() else { return };
        // A tela em que a janela está, com os Hz que o compositor anuncia: o ritmo dos
        // quadros do motor (`ritmo.rs`).
        if let Some(t) = ui.screen() {
            DISPLAY.with(|d| d.tela().atualizar(&t));
        }
        let (mx, my) = ui.pointer();
        if area.contains((mx, my)) {
            if let Some(p) = pagina
                && let Ok(mut p) = p.try_borrow_mut()
            {
                p.mouse = (mx - area.x, my - area.y);
            }
            if ui.mouse_pressed() && fecha_a_janelinha(crate::ponte::POPUP.with(|p| p.borrow().as_ref().map(|p| p.view == *view))) {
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

    /// O menu de contexto foi para o Glove (ele fica com o mouse e com o soltar do botão
    /// direito).
    pub fn menu_de_contexto_aberto(&mut self) {
        self.entrada.esquecer_direito();
    }

    /// Os pedidos da página para a área de transferência e o que chegou dela.
    fn area_de_transferencia(&mut self, ui: &mut Ui) {
        // O que o motor copiou (Copiar, Recortar, a página por `execCommand`/`clipboard`).
        if let Some(t) = crate::plataforma::COPIADO.with(|c| c.borrow_mut().take()) {
            ui.copy(&t);
        }
        for p in AREA.with(|a| std::mem::take(&mut *a.borrow_mut())) {
            match p {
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
        self.recuo();
    }

    /// Depois de uma recusa do compositor (`gpu::Modo`): a display passa a oferecer só os
    /// formatos que sobraram, e a janela do motor avisa as páginas, que refazem os buffers
    /// delas com o próximo.
    fn recuo(&self) {
        let Some(novos) = self.gpu.as_ref().and_then(|g| g.tomar_troca_de_formatos()) else { return };
        if DISPLAY.with(|d| d.trocar_formatos(novos)) {
            JANELA.with(|j| j.preferred_buffer_formats_changed());
            // O motor só refaz os buffers no próximo quadro, e uma página parada não
            // desenharia de novo (ficaria sem o quadro recusado): um pixel a menos de altura
            // pede o quadro, e o próximo `pôr` devolve o tamanho certo.
            for v in self.paginas.iter().filter_map(|(w, _)| w.upgrade()).filter_map(|v| v.wpe_view()) {
                if v.height() > 1 {
                    v.resized(v.width(), v.height() - 1);
                }
            }
            QUADRO.set(true);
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

/// O laço da GLib (por onde o WPE despacha tudo: as mensagens dos processos da página, os
/// temporizadores) dentro do laço do glove-ui (calloop), sem batida: a thread principal
/// prepara o contexto e pergunta os descritores e o prazo (`g_main_context_prepare` e
/// `query`); uma thread auxiliar faz o `poll` deles e avisa por um pipe, que o glove-ui
/// observa (`Ui::watch_fd`); a thread principal confere e despacha (`check` e `dispatch`)
/// e prepara de novo. Parada, a Jangada não acorda.
///
/// O `poll` da thread auxiliar usa o prazo calculado no último `prepare`. Uma fonte que a
/// própria thread principal anexa fora do despacho da GLib (um `timeout_add_local`, um
/// `idle_add_local` ou um `spawn_local` feito ao tratar a entrada ou o quadro do glove-ui)
/// **não** acorda o contexto: a GLib só sinaliza o descritor de acordar quando quem anexa
/// é outra thread. Sem aviso, a fonte ficaria esperando até o prazo antigo (às vezes
/// infinito). Por isso a janela marca o trabalho feito fora da GLib ([`LacoGlib::marcar`])
/// e, no fim de cada rodada de eventos, [`LacoGlib::acordar_se_preciso`] chama o
/// `g_main_context_wakeup`: o `poll` volta, e o contexto é preparado de novo com as fontes
/// novas. (O `g_source_set_ready_time`, que os temporizadores do WebKit usam, acorda
/// sozinho.)
pub struct LacoGlib {
    pipe: std::fs::File,
    pedir: std::sync::mpsc::Sender<(Vec<glib::ffi::GPollFD>, i32)>,
    voltou: std::sync::mpsc::Receiver<Vec<glib::ffi::GPollFD>>,
    fds: Vec<glib::ffi::GPollFD>,
    prioridade: i32,
    /// A janela trabalhou fora da GLib desde a última rodada (pode ter anexado fontes).
    trabalho: Cell<bool>,
}

impl LacoGlib {
    /// Liga o laço (na thread principal, dona do contexto padrão). `None`: sem pipe ou
    /// sem o contexto (a batida continua).
    pub fn novo() -> Option<LacoGlib> {
        use std::os::fd::FromRawFd;
        let mut p = [0i32; 2];
        // SAFETY: `p` recebe os dois descritores, que passam a ser dos `File`s.
        if unsafe { libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 {
            return None;
        }
        let (ler, escrever) = unsafe { (std::fs::File::from_raw_fd(p[0]), std::fs::File::from_raw_fd(p[1])) };
        // SAFETY: o contexto padrão existe sempre; a thread principal fica com ele.
        if unsafe { glib::ffi::g_main_context_acquire(glib::ffi::g_main_context_default()) } == 0 {
            return None;
        }
        let (pedir, pedidos) = std::sync::mpsc::channel::<(Vec<glib::ffi::GPollFD>, i32)>();
        let (devolver, voltou) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("jangada-glib-poll".into())
            .spawn(move || {
                use std::io::Write;
                for (mut fds, prazo) in pedidos {
                    // SAFETY: `GPollFD` é o `pollfd` do POSIX; o vetor vive durante a chamada.
                    unsafe { libc::poll(fds.as_mut_ptr() as *mut libc::pollfd, fds.len() as libc::nfds_t, prazo) };
                    if devolver.send(fds).is_err() {
                        break;
                    }
                    let _ = (&escrever).write(&[1]);
                }
            });
        if thread.is_err() {
            // Sem a thread, a batida continua: o contexto volta a ser de quem o pegar.
            // SAFETY: o `acquire` acima deu certo nesta thread.
            unsafe { glib::ffi::g_main_context_release(glib::ffi::g_main_context_default()) };
            return None;
        }
        let mut l = LacoGlib { pipe: ler, pedir, voltou, fds: Vec::new(), prioridade: 0, trabalho: Cell::new(false) };
        l.armar();
        Some(l)
    }

    /// A janela trabalhou fora do despacho da GLib (um quadro, uma tecla, um atalho):
    /// pode ter anexado fontes que o `poll` em andamento não conhece.
    pub fn marcar(&self) {
        self.trabalho.set(true);
    }

    /// No fim da rodada de eventos: se houve trabalho fora da GLib, acorda o `poll` para o
    /// contexto ser preparado de novo (com as fontes novas e o prazo delas). Uma volta a
    /// mais por quadro, e nenhuma com a janela parada.
    pub fn acordar_se_preciso(&self) {
        if self.trabalho.replace(false) {
            glib::MainContext::default().wakeup();
        }
    }

    /// O descritor que o glove-ui observa.
    pub fn fd(&self) -> std::os::fd::RawFd {
        use std::os::fd::AsRawFd;
        self.pipe.as_raw_fd()
    }

    /// Prepara o contexto e manda os descritores e o prazo para o `poll`.
    fn armar(&mut self) {
        // SAFETY: o contexto é desta thread (`acquire`); os vetores vivem durante as chamadas.
        let prazo = unsafe {
            let ctx = glib::ffi::g_main_context_default();
            let mut prioridade = 0;
            glib::ffi::g_main_context_prepare(ctx, &mut prioridade);
            let mut prazo = -1;
            loop {
                let n = glib::ffi::g_main_context_query(ctx, prioridade, &mut prazo, self.fds.as_mut_ptr(), self.fds.len() as i32) as usize;
                if n <= self.fds.len() {
                    self.fds.truncate(n);
                    break;
                }
                self.fds.resize(n, glib::ffi::GPollFD { fd: -1, events: 0, revents: 0 });
            }
            self.prioridade = prioridade;
            prazo
        };
        let _ = self.pedir.send((self.fds.clone(), prazo));
    }

    /// O pipe avisou: confere, despacha e prepara de novo. Devolve se algo rodou.
    pub fn despachar(&mut self) -> bool {
        use std::io::Read;
        let mut lixo = [0u8; 64];
        while matches!((&self.pipe).read(&mut lixo), Ok(n) if n > 0) {}
        let Ok(fds) = self.voltou.try_recv() else { return false };
        self.fds = fds;
        // SAFETY: como em `armar`.
        let rodou = unsafe {
            let ctx = glib::ffi::g_main_context_default();
            let pronto = glib::ffi::g_main_context_check(ctx, self.prioridade, self.fds.as_mut_ptr(), self.fds.len() as i32) != 0;
            if pronto {
                glib::ffi::g_main_context_dispatch(ctx);
            }
            pronto
        };
        self.armar();
        rodou
    }
}

/// A batida da GLib no laço do glove-ui (o WPE despacha tudo pelo `GMainContext`): só
/// antes de o `LacoGlib` ligar (e com `JANGADA_WPE_BATIDA=1`).
pub fn girar_glib() {
    let ctx = glib::MainContext::default();
    let mut n = 0;
    while n < 64 && ctx.iteration(false) {
        n += 1;
    }
}

#[cfg(test)]
mod testes {
    use super::{fecha_a_janelinha, furo_e_sobras, guardar_atras, idioma_do_locale, redimensionar_pagina, Guardados, Rect};

    #[test]
    fn a_lingua_das_paginas_vem_do_locale() {
        let amb = |pares: &'static [(&'static str, &'static str)]| move |v: &str| pares.iter().find(|(n, _)| *n == v).map(|(_, x)| x.to_string());
        assert_eq!(idioma_do_locale(amb(&[("LANG", "pt_BR.UTF-8")])).as_deref(), Some("pt-BR"));
        // LC_ALL vence; o LC_MESSAGES não conta (o WebKit lê o LC_CTYPE).
        assert_eq!(idioma_do_locale(amb(&[("LC_ALL", "es_ES@euro"), ("LANG", "pt_BR.UTF-8")])).as_deref(), Some("es-ES"));
        assert_eq!(idioma_do_locale(amb(&[("LC_MESSAGES", "de_DE"), ("LC_CTYPE", "fr_FR.UTF-8")])).as_deref(), Some("fr-FR"));
        // Vazio passa para a próxima; "C" e nada: o padrão do motor.
        assert_eq!(idioma_do_locale(amb(&[("LC_ALL", ""), ("LANG", "en_GB")])).as_deref(), Some("en-GB"));
        assert_eq!(idioma_do_locale(amb(&[("LANG", "C.UTF-8")])), None);
        assert_eq!(idioma_do_locale(amb(&[])), None);
    }

    #[test]
    fn a_aba_de_tras_guarda_o_quadro() {
        let area = (0, 92, 1100, 688);
        // Na mesma área e com quadro: fica na subsuperfície, e volta na hora.
        assert!(guardar_atras(area, area, true));
        // Sem quadro nenhum (nunca desenhou): nada a guardar.
        assert!(!guardar_atras(area, area, false));
        // A janela mudou de tamanho com ela atrás: sai da tela (senão vazaria da janela).
        assert!(!guardar_atras(area, (0, 92, 900, 500), true));
    }

    #[test]
    fn a_janela_redimensionada_leva_a_pagina_junto() {
        // A janela ficou menor (arrastada pela borda): a aba escolhida vai para a área nova.
        assert!(redimensionar_pagina((1100, 688), (912, 560), true));
        // As de trás ficam como estavam até voltar (e então seguem, escolhidas).
        assert!(!redimensionar_pagina((1100, 688), (912, 560), false));
        // A aba aberta atrás, que nunca teve tamanho, já nasce no da área.
        assert!(redimensionar_pagina((0, 0), (912, 560), false));
        // O mesmo tamanho, ou uma área vazia (a janela minimizada, um quadro de medida): nada.
        assert!(!redimensionar_pagina((912, 560), (912, 560), true));
        assert!(!redimensionar_pagina((912, 560), (0, 560), true));
    }

    #[test]
    fn o_quadro_velho_nao_estica_no_redimensionar() {
        let area = Rect { x: 0.0, y: 40.0, w: 1000.0, h: 600.0 };
        // O quadro do tamanho da área: o furo é a área toda.
        assert_eq!(furo_e_sobras(area, Some((1000, 600))), (area, vec![]));
        // Sem quadro: a área toda (a janela pinta o fundo no lugar do furo).
        assert_eq!(furo_e_sobras(area, None), (area, vec![]));
        // A janela cresceu e o quadro ainda é o de antes (800x500): o furo só nele, o resto
        // com o fundo da página, à direita e embaixo, sem sobrepor.
        let (furo, sobras) = furo_e_sobras(area, Some((800, 500)));
        assert_eq!(furo, Rect { x: 0.0, y: 40.0, w: 800.0, h: 500.0 });
        assert_eq!(sobras, vec![Rect { x: 800.0, y: 40.0, w: 200.0, h: 600.0 }, Rect { x: 0.0, y: 540.0, w: 800.0, h: 100.0 }]);
        // Meio ponto a menos é arredondamento da escala, não uma sobra.
        let fracao = Rect { w: 1000.4, ..area };
        assert_eq!(furo_e_sobras(fracao, Some((1000, 600))), (fracao, vec![]));
    }

    #[test]
    fn os_quadros_da_cpu_por_aba() {
        // Sem GPU: cada aba com o último quadro dela; trocar de aba não perde o da outra.
        let mut q: Guardados<&str, u32> = Guardados::default();
        q.guardar("vermelha", 1);
        q.guardar("azul", 2);
        q.guardar("vermelha", 3);
        assert_eq!(q.de(|k| *k == "vermelha"), Some(&3));
        assert_eq!(q.de(|k| *k == "azul"), Some(&2));
        // A aba fechada sai.
        q.reter(|k| *k != "azul");
        assert_eq!(q.de(|k| *k == "azul"), None);
        assert_eq!(q.de(|k| *k == "vermelha"), Some(&3));
    }

    #[test]
    fn o_clique_na_janelinha_nao_a_fecha() {
        // Sem janelinha aberta: nada a fechar.
        assert!(!fecha_a_janelinha(None));
        // O clique numa caixa ou botão da própria janelinha vai para ela.
        assert!(!fecha_a_janelinha(Some(true)));
        // Um clique na aba fecha a janelinha.
        assert!(fecha_a_janelinha(Some(false)));
    }
}
