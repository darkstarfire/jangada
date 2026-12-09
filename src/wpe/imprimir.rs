//! Imprimir e salvar em PDF no WPE: o PDF vetorial do próprio motor (texto, fontes e
//! links de verdade, com o `@media print` e o `@page` da página), pela API que o remendo
//! do motor acrescenta (`motor/wpewebkit`): `webkit_web_view_print_to_pdf` e o sinal
//! `print` do `window.print()`.
//!
//! A API não existe num WPE sem o remendo (o da distribuição): ela é procurada no motor
//! carregado (`dlsym`) e, sem ela, imprimir dá um erro explícito, nunca um PDF de imagem.
//!
//! A thread da janela só começa a operação e recebe o resultado: o motor desenha as
//! páginas no processo da página, e o arquivo é gravado numa thread à parte, primeiro com
//! outro nome e depois renomeado (um PDF pela metade nunca aparece com o nome final). Um
//! PDF por vez. O PDF de imprimir fica em `$XDG_RUNTIME_DIR/jangada` (memória, nunca no
//! disco, também na janela privada) e é apagado quando a folha Imprimir fecha.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use glib::translate::{from_glib_full, ToGlibPtr};

use crate::motor::{wk, WebView, AVISOS};
use crate::motor::prelude::*;

/// A folha A4 em pontos (1/72 de polegada), em pé.
const A4: (f64, f64) = (595.276, 841.89);
/// A margem de cada lado: 1 cm (o `@page` da página manda, se tiver).
const MARGEM: f64 = 28.35;

thread_local! {
    /// Um PDF sendo gerado (só um por vez).
    static GERANDO: Cell<bool> = const { Cell::new(false) };
}

/// Para onde vai o PDF.
pub enum Destino {
    /// A folha Imprimir (o arquivo de [`arquivo_de_impressao`]).
    Imprimir,
    /// Salvar como PDF neste arquivo.
    Salvar(PathBuf),
}

type ImprimirParaPdf = unsafe extern "C" fn(
    *mut wk::ffi::WebKitWebView,
    f64,
    f64,
    glib::ffi::gboolean,
    f64,
    f64,
    f64,
    f64,
    f64,
    *mut gio::ffi::GCancellable,
    gio::ffi::GAsyncReadyCallback,
    glib::ffi::gpointer,
);
type ImprimirParaPdfFim = unsafe extern "C" fn(*mut wk::ffi::WebKitWebView, *mut gio::ffi::GAsyncResult, *mut *mut glib::ffi::GError) -> *mut glib::ffi::GBytes;

/// As duas funções do remendo no motor carregado, se ele as tiver.
fn api() -> Option<(ImprimirParaPdf, ImprimirParaPdfFim)> {
    static API: OnceLock<Option<(usize, usize)>> = OnceLock::new();
    let (a, b) = (*API.get_or_init(|| {
        // SAFETY: dlsym com nomes terminados em zero; RTLD_DEFAULT procura nas bibliotecas
        // já carregadas (a libWPEWebKit está ligada à Jangada).
        let achar = |nome: &std::ffi::CStr| unsafe { libc::dlsym(libc::RTLD_DEFAULT, nome.as_ptr()) } as usize;
        let (a, b) = (achar(c"webkit_web_view_print_to_pdf"), achar(c"webkit_web_view_print_to_pdf_finish"));
        (a != 0 && b != 0).then_some((a, b))
    }))?;
    // SAFETY: os símbolos têm exatamente estas assinaturas (WebKitWebView.h do remendo).
    Some(unsafe { (std::mem::transmute::<usize, ImprimirParaPdf>(a), std::mem::transmute::<usize, ImprimirParaPdfFim>(b)) })
}

/// O motor carregado imprime em PDF (tem o remendo).
pub fn disponivel() -> bool {
    api().is_some()
}

/// O PDF de imprimir desta Jangada: `$XDG_RUNTIME_DIR/jangada/imprimir-<pid>.pdf`.
pub fn arquivo_de_impressao() -> PathBuf {
    pasta_temporaria().join(format!("imprimir-{}.pdf", std::process::id()))
}

/// `$XDG_RUNTIME_DIR/jangada` (a pasta temporária do sistema, se não houver o runtime).
fn pasta_temporaria() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("jangada")
}

/// A folha Imprimir fechou: o PDF dela sai da memória.
pub fn impressao_fechada() {
    let _ = std::fs::remove_file(arquivo_de_impressao());
}

/// Apaga os PDFs de impressão de Jangadas que já fecharam (numa thread à parte).
pub fn limpar_restos() {
    let _ = std::thread::Builder::new().name("jangada-restos".into()).spawn(|| {
        let Ok(itens) = std::fs::read_dir(pasta_temporaria()) else { return };
        for item in itens.flatten() {
            let nome = item.file_name().to_string_lossy().into_owned();
            let Some(pid) = nome.strip_prefix("imprimir-").and_then(|r| r.split('.').next()).and_then(|p| p.parse::<u32>().ok()) else { continue };
            if pid != std::process::id() && !Path::new(&format!("/proc/{pid}")).exists() {
                let _ = std::fs::remove_file(item.path());
            }
        }
    });
}

/// A aba mostra um PDF (o visualizador do motor): o recurso principal dela.
fn pdf_da_aba(view: &WebView) -> Option<wk::WebResource> {
    let recurso = view.main_resource()?;
    let tipo = recurso.response()?.mime_type()?;
    matches!(tipo.as_str(), "application/pdf" | "application/x-pdf").then_some(recurso)
}

/// A mensagem de falha de cada destino.
fn falhou(d: &Destino) -> String {
    match d {
        Destino::Imprimir => glove_config::tr!("Não foi possível preparar a impressão."),
        Destino::Salvar(_) => glove_config::tr!("Não foi possível salvar o PDF."),
    }
    .to_string()
}

/// Gera o PDF da página de `view` para `destino`. Começa a operação já (dentro do sinal
/// `print`, o motor imprime o frame que chamou `window.print()`, com a página como ela
/// se preparou para imprimir); o resultado chega depois, como aviso ou como a folha
/// Imprimir. Devolve se a operação começou.
///
/// Se a aba mostra um PDF, vão os bytes do arquivo original (nunca uma reimpressão do
/// visualizador), também pelo botão de imprimir do visualizador.
pub fn gerar(view: &WebView, destino: Destino) -> bool {
    if let Some(recurso) = pdf_da_aba(view) {
        if GERANDO.get() {
            aviso(glove_config::tr!("Já há um PDF sendo preparado.").to_string());
            return false;
        }
        GERANDO.set(true);
        recurso.data(None::<&gio::Cancellable>, move |r| match r {
            Ok(bytes) => gravar(glib::Bytes::from_owned(bytes), destino),
            Err(e) => {
                GERANDO.set(false);
                aviso(format!("{} {}", falhou(&destino), e.message()));
            }
        });
        return true;
    }
    let Some((comecar, _)) = api() else {
        aviso(format!("{} {}", falhou(&destino), glove_config::tr!("Este motor WPE não gera PDF (falta o remendo de impressão).")));
        return false;
    };
    if GERANDO.get() {
        aviso(glove_config::tr!("Já há um PDF sendo preparado.").to_string());
        return false;
    }
    GERANDO.set(true);
    let pronto: Box<dyn FnOnce(Result<glib::Bytes, glib::Error>)> = Box::new(move |r| {
        match r {
            Ok(pdf) => gravar(pdf, destino),
            Err(e) => {
                GERANDO.set(false);
                aviso(format!("{} {}", falhou(&destino), e.message()));
            }
        }
    });
    let dados = Box::into_raw(Box::new(pronto)) as glib::ffi::gpointer;
    // SAFETY: `view` vive durante a chamada (o motor guarda a própria referência até o
    // fim); `dados` é devolvido uma vez só, no `terminou`.
    unsafe {
        comecar(
            view.to_glib_none().0,
            A4.0,
            A4.1,
            glib::ffi::GFALSE,
            MARGEM,
            MARGEM,
            MARGEM,
            MARGEM,
            1.0,
            std::ptr::null_mut(),
            Some(terminou),
            dados,
        );
    }
    true
}

/// O motor terminou: o PDF ou o erro vão para o fecho guardado em `dados`.
unsafe extern "C" fn terminou(objeto: *mut glib::gobject_ffi::GObject, resultado: *mut gio::ffi::GAsyncResult, dados: glib::ffi::gpointer) {
    // SAFETY: `dados` é o Box criado em `gerar`, devolvido aqui uma única vez.
    let pronto = unsafe { Box::from_raw(dados as *mut Box<dyn FnOnce(Result<glib::Bytes, glib::Error>)>) };
    let Some((_, fim)) = api() else { return };
    let mut erro: *mut glib::ffi::GError = std::ptr::null_mut();
    // SAFETY: o objeto é a WebKitWebView da operação; o resultado é o dela.
    let bytes = unsafe { fim(objeto as *mut wk::ffi::WebKitWebView, resultado, &mut erro) };
    let r = if bytes.is_null() {
        Err(if erro.is_null() { glib::Error::new(glib::FileError::Failed, "") } else { unsafe { from_glib_full(erro) } })
    } else {
        Ok(unsafe { from_glib_full(bytes) })
    };
    pronto(r);
}

/// Grava o PDF numa thread à parte e avisa a janela.
fn gravar(pdf: glib::Bytes, destino: Destino) {
    glib::MainContext::default().spawn_local(async move {
        let caminho = match &destino {
            Destino::Imprimir => arquivo_de_impressao(),
            Destino::Salvar(c) => c.clone(),
        };
        let alvo = caminho.clone();
        let gravado = gio::spawn_blocking(move || gravar_arquivo(&pdf, &alvo)).await.unwrap_or_else(|_| Err("thread".into()));
        GERANDO.set(false);
        match (gravado, destino) {
            (Ok(()), Destino::Imprimir) => {
                crate::motor::IMPRIMIR.with(|i| *i.borrow_mut() = Some(caminho));
                crate::motor::redesenhar();
            }
            (Ok(()), Destino::Salvar(_)) => {
                let nome = caminho.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                aviso(glove_config::tr!("PDF salvo em Downloads: {}", nome));
            }
            (Err(e), Destino::Imprimir) => aviso(format!("{} {e}", glove_config::tr!("Não foi possível preparar a impressão."))),
            (Err(e), Destino::Salvar(_)) => aviso(format!("{} {e}", glove_config::tr!("Não foi possível salvar o PDF."))),
        }
    });
}

/// Confere que é um PDF e grava em `caminho` sem nunca deixar um arquivo pela metade.
fn gravar_arquivo(pdf: &[u8], caminho: &Path) -> Result<(), String> {
    // O cabeçalho nos primeiros 1024 bytes e o %%EOF nos últimos 1024 (a especificação
    // permite bytes antes do cabeçalho e depois do fim, que PDFs reais às vezes têm).
    let inicio = &pdf[..pdf.len().min(1024)];
    let fim = &pdf[pdf.len().saturating_sub(1024)..];
    if !inicio.windows(5).any(|w| w == b"%PDF-") || !fim.windows(5).any(|w| w == b"%%EOF") {
        return Err(glove_config::tr!("O motor devolveu um PDF inválido.").to_string());
    }
    let pasta = caminho.parent().ok_or("sem pasta")?;
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    let nome = caminho.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let parcial = pasta.join(format!(".{nome}.parcial"));
    let r = (|| {
        let mut f = std::fs::File::create(&parcial)?;
        std::io::Write::write_all(&mut f, pdf)?;
        f.sync_all()?;
        std::fs::rename(&parcial, caminho)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&parcial);
    }
    r.map_err(|e| e.to_string())
}

/// Um aviso na barra de baixo.
fn aviso(msg: String) {
    AVISOS.with(|a| a.borrow_mut().push(msg));
    crate::motor::redesenhar();
}

/// O `window.print()` da página (qualquer frame, inclusive o visualizador de PDF): o sinal
/// `print` do motor remendado. O PDF começa dentro do sinal, e a página espera por ele.
pub fn ligar_window_print(view: &WebView) {
    view.connect_local("print", false, |args| {
        if let Some(v) = args.first().and_then(|a| a.get::<WebView>().ok()) {
            gerar(&v, Destino::Imprimir);
        }
        Some(true.to_value())
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn grava_so_pdf_inteiro() {
        let pasta = std::env::temp_dir().join(format!("jangada-teste-pdf-{}", std::process::id()));
        let arq = pasta.join("a.pdf");
        assert!(gravar_arquivo(b"nao e pdf", &arq).is_err());
        assert!(gravar_arquivo(b"%PDF-1.4\nsem fim", &arq).is_err());
        // Um PDF real com bytes antes do cabeçalho e depois do fim.
        let mut real = b"\xef\xbb\xbf".to_vec();
        real.extend_from_slice(b"%PDF-1.7\n1 0 obj\nendobj\n%%EOF\n");
        real.extend_from_slice(&[b'\n'; 200]);
        gravar_arquivo(&real, &pasta.join("real.pdf")).unwrap();
        assert!(!arq.exists());
        gravar_arquivo(b"%PDF-1.4\n1 0 obj\nendobj\n%%EOF\n", &arq).unwrap();
        assert!(arq.exists());
        assert!(!pasta.join(".a.pdf.parcial").exists());
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn arquivo_de_impressao_leva_o_pid() {
        let a = arquivo_de_impressao();
        assert!(a.to_string_lossy().ends_with(&format!("jangada/imprimir-{}.pdf", std::process::id())));
    }
}
