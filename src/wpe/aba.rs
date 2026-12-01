//! Uma aba com o WPE WebKit: a `WebView` na plataforma da Jangada ([`GloveDisplay`]), os
//! sinais do motor escrevendo no [`Estado`] (o mesmo do `motor_comum`) e o contrato
//! [`PaginaWeb`] que o núcleo usa.
//!
//! Quase tudo o que o `motor.rs` faz com o WebKitGTK passa para cá trocando o crate (a
//! tabela de docs/PORTE-WPE.md, 2.3); aqui está só o necessário para abrir um site.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use glib::prelude::*;
use wpe_platform::{Toplevel, ToplevelExt, ToplevelState, ViewExt};
use wpe_webkit::{LoadEvent, NetworkSession, Settings, WebView, WebViewExt};

use crate::motor_comum::{Estado, PaginaWeb, AGENTE};
use crate::plataforma::{GloveDisplay, GloveView};

/// A sessão (cookies, cache) e os ajustes das abas de uma janela.
pub struct Motor {
    pub display: GloveDisplay,
    /// A janela, para o motor: o WebKit só desenha a página que está numa janela
    /// (`ActivityState::IsInWindow`), e é dela que a página tira a escala da tela.
    pub janela: Toplevel,
    pub sessao: NetworkSession,
    pub ajustes: Settings,
}

impl Motor {
    /// `dados`: a pasta dos dados (separada da do WebKitGTK enquanto os dois existirem);
    /// `None`: sessão só na memória (janela privada).
    pub fn new(dados: Option<&Path>) -> Self {
        let sessao = match dados {
            Some(d) => {
                let c = glib::user_cache_dir().join("jangada/WPE");
                let _ = std::fs::create_dir_all(d);
                let _ = std::fs::create_dir_all(&c);
                let s = NetworkSession::new(Some(&d.to_string_lossy()), Some(&c.to_string_lossy()));
                if let Some(cm) = s.cookie_manager() {
                    cm.set_persistent_storage(&d.join("cookies.sqlite").to_string_lossy(), wpe_webkit::CookiePersistentStorage::Sqlite);
                }
                s
            }
            None => NetworkSession::new_ephemeral(),
        };
        sessao.set_itp_enabled(false);
        let ajustes = Settings::new();
        ajustes.set_enable_developer_extras(std::env::var_os("WEBKIT_INSPECTOR_HTTP_SERVER").is_some());
        ajustes.set_enable_smooth_scrolling(true);
        ajustes.set_javascript_can_open_windows_automatically(false);
        ajustes.set_enable_media_stream(true);
        ajustes.set_enable_webrtc(true);
        ajustes.set_enable_mediasource(true);
        ajustes.set_enable_encrypted_media(true);
        ajustes.set_media_playback_requires_user_gesture(false);
        ajustes.set_enable_site_specific_quirks(true);
        ajustes.set_user_agent(Some(AGENTE));
        let display = GloveDisplay::new();
        let janela = Toplevel::builder().display(&display).build();
        janela.state_changed(ToplevelState::ACTIVE);
        Motor { display, janela, sessao, ajustes }
    }

    pub fn nova_aba(&self, url: &str) -> AbaWpe {
        let view = WebView::builder().display(&self.display).network_session(&self.sessao).settings(&self.ajustes).build();
        let estado = Rc::new(RefCell::new(Estado { endereco: url.to_string(), carregando: !url.is_empty(), ..Default::default() }));
        ligar(&view, &estado);
        if let Some(v) = view.wpe_view() {
            v.set_toplevel(Some(&self.janela));
            v.set_visible(true);
            v.map();
        }
        if !url.is_empty() {
            view.load_uri(url);
        }
        AbaWpe { view, estado, tamanho: (0, 0, 0.0) }
    }
}

pub struct AbaWpe {
    pub view: WebView,
    pub estado: Rc<RefCell<Estado>>,
    /// O tamanho dado à superfície (pontos) e a escala.
    tamanho: (i32, i32, f64),
}

impl AbaWpe {
    /// A superfície da página (a `GloveView` que o motor pediu à `GloveDisplay`).
    pub fn superficie(&self) -> Option<GloveView> {
        self.view.wpe_view().and_then(|v| v.downcast::<GloveView>().ok())
    }

    /// A área da página mudou: `w`×`h` pontos na escala `escala` (pixels por ponto). A
    /// superfície fica em pontos e a escala vai para a janela do motor, que desenha em
    /// pixels (o quadro chega com `w*escala`×`h*escala`).
    pub fn redimensionar(&mut self, w: f32, h: f32, escala: f32) {
        let t = (w.round() as i32, h.round() as i32, escala as f64);
        if t == self.tamanho || t.0 <= 0 || t.1 <= 0 || t.2 <= 0.0 {
            return;
        }
        self.tamanho = t;
        if crate::plataforma::depurar() {
            eprintln!("jangada-wpe: superfície {}x{} (escala {escala})", t.0, t.1);
        }
        if let Some(v) = self.view.wpe_view() {
            if let Some(j) = v.toplevel() {
                j.scale_changed(t.2);
            }
            v.resized(t.0, t.1);
        }
    }
}

/// Os sinais do motor para o estado da aba.
fn ligar(view: &WebView, estado: &Rc<RefCell<Estado>>) {
    let com = {
        let fraco = Rc::downgrade(estado);
        move |f: &dyn Fn(&mut Estado)| {
            if let Some(e) = fraco.upgrade() {
                if let Ok(mut e) = e.try_borrow_mut() {
                    f(&mut e);
                    e.mudou();
                    if crate::plataforma::depurar() {
                        eprintln!("jangada-wpe: {} «{}» carregando={} {:.0}% erro={:?}", e.endereco.chars().take(60).collect::<String>(), e.titulo, e.carregando, e.progresso * 100.0, e.erro);
                    }
                }
            }
        }
    };
    {
        let c = com.clone();
        view.connect_title_notify(move |v| {
            let t = v.title().map(|t| t.to_string()).unwrap_or_default();
            c(&|e| e.titulo = t.clone());
        });
    }
    {
        let c = com.clone();
        view.connect_uri_notify(move |v| {
            let u = v.uri().map(|u| u.to_string()).unwrap_or_default();
            let (b, f) = (v.can_go_back(), v.can_go_forward());
            c(&|e| {
                e.endereco = u.clone();
                e.voltar = b;
                e.avancar = f;
            });
        });
    }
    {
        let c = com.clone();
        view.connect_is_loading_notify(move |v| {
            let l = v.is_loading();
            let (b, f) = (v.can_go_back(), v.can_go_forward());
            c(&|e| {
                e.carregando = l;
                e.voltar = b;
                e.avancar = f;
            });
        });
    }
    {
        let c = com.clone();
        view.connect_estimated_load_progress_notify(move |v| {
            let p = v.estimated_load_progress();
            c(&|e| e.progresso = p);
        });
    }
    {
        let c = com.clone();
        view.connect_load_changed(move |v, ev| {
            if ev == LoadEvent::Started {
                // A página de erro do próprio WebKit carrega com o endereço que falhou: o
                // aviso só sai quando a navegação é para outro lugar.
                let u = v.uri().map(|u| u.to_string()).unwrap_or_default();
                c(&|e| {
                    if e.erro.as_ref().is_some_and(|(falhou, _)| *falhou != u) {
                        e.erro = None;
                    }
                });
            }
        });
    }
    {
        let c = com.clone();
        view.connect_load_failed(move |_, _, uri, err| {
            if err.matches(wpe_webkit::NetworkError::Cancelled) || err.matches(wpe_webkit::PolicyError::FrameLoadInterruptedByPolicyChange) {
                return false;
            }
            let (u, m) = (uri.to_string(), err.message().to_string());
            c(&|e| e.erro = Some((u.clone(), m.clone())));
            false
        });
    }
}

impl PaginaWeb for WebView {
    fn carregar(&self, url: &str) {
        self.load_uri(url);
    }
    fn recarregar(&self) {
        self.reload();
    }
    fn recarregar_tudo(&self) {
        self.reload_bypass_cache();
    }
    fn parar(&self) {
        self.stop_loading();
    }
    fn voltar(&self) {
        self.go_back();
    }
    fn avancar(&self) {
        self.go_forward();
    }
    fn pode_voltar(&self) -> bool {
        self.can_go_back()
    }
    fn pode_avancar(&self) -> bool {
        self.can_go_forward()
    }
    fn carregando(&self) -> bool {
        self.is_loading()
    }
    fn endereco(&self) -> String {
        self.uri().map(|u| u.to_string()).unwrap_or_default()
    }
    fn titulo(&self) -> String {
        self.title().map(|t| t.to_string()).unwrap_or_default()
    }
    fn zoom(&self) -> f64 {
        self.zoom_level()
    }
    fn definir_zoom(&self, fator: f64) {
        self.set_zoom_level(fator);
    }
    fn executar(&self, js: &str, mundo: Option<&str>) {
        self.evaluate_javascript(js, mundo, None, None::<&gio::Cancellable>, |_| {});
    }
    fn encerrar(&self) {
        self.terminate_web_process();
    }
}
