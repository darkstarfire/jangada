//! `jangada --render-mail`: o motor WPE desenha o HTML de um e-mail para o Correio do Glove.
//!
//! O Correio liga este ajudante uma vez e conversa com ele por linhas JSON:
//!
//! - pedido (entrada padrão): `{"id": 1, "width": 640, "scale": 1.0, "remote": false, "html": "…"}`
//!   (`width` em pontos CSS; `scale` é a da tela; `remote` deixa vir imagens e estilos de fora);
//! - resposta (saída padrão): `{"id": 1, "ok": true, "file": "…", "w": 640, "h": 2210,
//!   "stride": 2560, "css_w": 640, "css_h": 2210, "links": [[x, y, w, h, "https://…"], …]}`.
//!   `file` tem a imagem do documento inteiro (BGRA pré-multiplicado, `stride` bytes por
//!   linha), e quem lê o apaga. Os links vêm em pontos CSS, na página inteira.
//!
//! Script nenhum roda: o HTML vai com uma Content-Security-Policy que não deixa (e, sem
//! `remote`, nem imagens, estilos ou fontes de fora: os rastreadores dos e-mails). A Jangada
//! só mede a página e acha os links, num mundo à parte. Os links não navegam: quem os abre
//! é o Correio.

use std::cell::Cell;
use std::io::{BufRead, Write};
use std::rc::Rc;
use std::time::Duration;

use crate::motor::prelude::*;
use crate::motor::{wk, WebView};

/// A imagem de uma vez só vai até aqui (bytes); acima disso a escala cai até caber.
const LIMITE: f64 = 160.0 * 1024.0 * 1024.0;

/// Mede o documento e acha os links (no mundo da Jangada, fora do da página).
const MEDIR: &str = "(function(){var d=document.documentElement,b=document.body;var h=Math.max(d.scrollHeight,b?b.scrollHeight:0);var w=Math.max(d.scrollWidth,b?b.scrollWidth:0);var l=[];var a=document.querySelectorAll('a[href]');for(var i=0;i<a.length;i++){var rs=a[i].getClientRects();for(var j=0;j<rs.length;j++){var r=rs[j];if(r.width>0&&r.height>0)l.push([r.left+scrollX,r.top+scrollY,r.width,r.height,a[i].href])}}return JSON.stringify({w:w,h:h,links:l})})()";

/// Um pedido do Correio.
struct Pedido {
    id: u64,
    largura: i32,
    escala: f64,
    remoto: bool,
    html: String,
}

fn ler_pedido(linha: &str) -> Option<Pedido> {
    let v: serde_json::Value = serde_json::from_str(linha).ok()?;
    Some(Pedido {
        id: v.get("id")?.as_u64()?,
        largura: v.get("width").and_then(|w| w.as_i64()).unwrap_or(640).clamp(200, 4000) as i32,
        escala: v.get("scale").and_then(|s| s.as_f64()).unwrap_or(1.0).clamp(0.5, 4.0),
        remoto: v.get("remote").and_then(|r| r.as_bool()).unwrap_or(false),
        html: v.get("html")?.as_str()?.to_string(),
    })
}

/// O HTML com a política de segurança e o estilo de partida (o do e-mail vem depois e manda).
fn preparar(html: &str, remoto: bool) -> String {
    let fora = if remoto { "img-src * data: cid:; style-src * 'unsafe-inline'; font-src * data:; media-src *" } else { "img-src data: cid:; style-src 'unsafe-inline'; font-src data:" };
    format!(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'none'; object-src 'none'; frame-src 'none'; {fora}\">\
         <style>html{{background:#fff;padding:4px 8px}}body{{font-family:sans-serif;font-size:14px;line-height:1.4;color:#1a1a1e;margin:14px 18px;overflow-wrap:anywhere}}img{{max-width:100%;height:auto}}pre{{white-space:pre-wrap}}</style>{html}"
    )
}

fn responder(v: serde_json::Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn falhou(id: u64, motivo: &str) {
    responder(serde_json::json!({"id": id, "ok": false, "error": motivo}));
}

/// Desenha um pedido e responde.
async fn desenhar(view: WebView, p: Pedido) {
    crate::motor_wpe::pagina_solta(&view, p.largura, 40, p.escala);
    let pronto = Rc::new(Cell::new(false));
    let sinal = {
        let pronto = pronto.clone();
        view.connect_load_changed(move |_, ev| {
            if ev == wk::LoadEvent::Finished {
                pronto.set(true);
            }
        })
    };
    view.load_html(&preparar(&p.html, p.remoto), Some("about:blank"));
    // Até 20 s (imagens de fora podem demorar).
    let mut espera = 0;
    while !pronto.get() && espera < 1000 {
        glib::timeout_future(Duration::from_millis(20)).await;
        espera += 1;
    }
    view.disconnect(sinal);
    if !pronto.get() {
        return falhou(p.id, "a página não terminou de carregar");
    }
    let medidas = match view.evaluate_javascript_future(MEDIR, Some(crate::motor::MUNDO), None).await {
        Ok(r) => r.to_str().to_string(),
        Err(e) => return falhou(p.id, &e.to_string()),
    };
    let m: serde_json::Value = serde_json::from_str(&medidas).unwrap_or_default();
    let (css_w, css_h) = (m["w"].as_f64().unwrap_or(p.largura as f64).max(1.0), m["h"].as_f64().unwrap_or(1.0).max(1.0));
    // Grande demais de uma vez: a escala cai até caber.
    let bytes = css_w * css_h * p.escala * p.escala * 4.0;
    if bytes > LIMITE {
        let escala = (p.escala * (LIMITE / bytes).sqrt()).max(0.25);
        crate::motor_wpe::pagina_solta(&view, p.largura, 40, escala);
    }
    let im = match view.snapshot_future(wk::SnapshotRegion::FullDocument, wk::SnapshotOptions::NONE).await {
        Ok(im) => im,
        Err(e) => return falhou(p.id, &e.to_string()),
    };
    let (w, h, linha) = (im.width().max(0), im.height().max(0), im.stride().max(0));
    let Some(dados) = im.as_bytes() else { return falhou(p.id, "o motor não deu a imagem") };
    let pasta = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let arquivo = pasta.join(format!("jangada-mail-{}-{}.bgra", std::process::id(), p.id));
    if let Err(e) = std::fs::write(&arquivo, &dados[..]) {
        return falhou(p.id, &e.to_string());
    }
    responder(serde_json::json!({
        "id": p.id, "ok": true, "file": arquivo.to_string_lossy(), "w": w, "h": h, "stride": linha,
        "css_w": css_w, "css_h": css_h, "links": m["links"].clone(),
    }));
}

/// O laço do ajudante: lê os pedidos até a entrada fechar.
pub fn ajudante() -> std::process::ExitCode {
    let ajustes = wk::Settings::new();
    // Nada de script da página; os da Jangada (medir, achar os links) rodam pela API.
    ajustes.set_enable_javascript_markup(false);
    ajustes.set_auto_load_images(true);
    ajustes.set_enable_page_cache(false);
    ajustes.set_enable_webaudio(false);
    ajustes.set_enable_webgl(false);
    ajustes.set_enable_media(false);
    let sessao = wk::NetworkSession::new_ephemeral();
    let view: WebView = crate::motor_wpe::no_construtor(WebView::builder().network_session(&sessao).settings(&ajustes)).build();
    // Os links não navegam (o Correio abre no navegador): só a carga do próprio e-mail passa.
    view.connect_decide_policy(|_, d, tipo| {
        if tipo == wk::PolicyDecisionType::NavigationAction {
            if let Some(n) = d.downcast_ref::<wk::NavigationPolicyDecision>() {
                let mut nav = n.navigation_action();
                let url = nav.as_mut().and_then(|a| a.request()).and_then(|r| r.uri()).map(|u| u.to_string()).unwrap_or_default();
                if url != "about:blank" {
                    d.ignore();
                    return true;
                }
            }
        }
        if tipo == wk::PolicyDecisionType::NewWindowAction {
            d.ignore();
            return true;
        }
        false
    });
    let laco = glib::MainLoop::new(None, false);
    let contexto = glib::MainContext::default();
    // A entrada padrão numa thread; cada pedido vai para o laço da GLib, um de cada vez.
    let (enviar, receber) = std::sync::mpsc::channel::<Pedido>();
    let fila = Rc::new(std::cell::RefCell::new(receber));
    {
        let laco = laco.clone();
        let contexto = contexto.clone();
        std::thread::spawn(move || {
            for linha in std::io::stdin().lock().lines() {
                let Ok(linha) = linha else { break };
                match ler_pedido(&linha) {
                    Some(p) => {
                        if enviar.send(p).is_err() {
                            break;
                        }
                        contexto.invoke(|| {});
                    }
                    None => eprintln!("jangada --render-mail: pedido que não deu para ler"),
                }
            }
            laco.quit();
        });
    }
    {
        let ocupado = Rc::new(Cell::new(false));
        glib::timeout_add_local(Duration::from_millis(15), move || {
            if !ocupado.get() {
                // Só o último pedido na fila vale (a janela mudou de tamanho no meio).
                let mut ultimo = None;
                while let Ok(p) = fila.borrow().try_recv() {
                    if let Some(velho) = ultimo.replace(p) {
                        let velho: Pedido = velho;
                        falhou(velho.id, "trocado por um pedido mais novo");
                    }
                }
                if let Some(p) = ultimo {
                    ocupado.set(true);
                    let (view, ocupado) = (view.clone(), ocupado.clone());
                    glib::MainContext::default().spawn_local(async move {
                        desenhar(view, p).await;
                        ocupado.set(false);
                    });
                }
            }
            glib::ControlFlow::Continue
        });
    }
    laco.run();
    0.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pedido_e_politica() {
        let p = ler_pedido(r#"{"id":7,"width":500,"scale":2,"remote":false,"html":"<p>oi</p>"}"#).unwrap();
        assert_eq!((p.id, p.largura, p.escala, p.remoto, p.html.as_str()), (7, 500, 2.0, false, "<p>oi</p>"));
        assert!(ler_pedido("{}").is_none());
        let fechado = preparar("<p>x</p>", false);
        assert!(fechado.contains("script-src 'none'") && fechado.contains("img-src data: cid:;") && fechado.ends_with("<p>x</p>"));
        assert!(preparar("", true).contains("img-src * data:"));
    }
}
