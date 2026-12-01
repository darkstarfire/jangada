//! jangada-wpe: o primeiro corte do porte para o WPE WebKit (docs/PORTE-WPE.md).
//!
//! Uma janela do glove-ui em Wayland puro (sem GTK), com a barra de endereço e uma página
//! do WPE embaixo: a página desenha num buffer da plataforma da Jangada
//! (`plataforma.rs`), a janela copia o quadro para o desenho dela, e o mouse e o teclado
//! da janela viram eventos do WPE (`entrada.rs`).
//!
//!   jangada-wpe [ENDEREÇO]
//!
//! Compila com `cargo build --no-default-features --features motor-wpe --bin jangada-wpe`
//! (precisa do `wpe-webkit-2.0` e do `wpe-platform-2.0` 2.54 instalados).

#[cfg(feature = "motor-gtk")]
compile_error!("o jangada-wpe usa o glove-ui em Wayland puro: compile com --no-default-features --features motor-wpe");

#[path = "../motor_comum.rs"]
mod motor_comum;

mod aba;
mod entrada;
mod plataforma;

use std::time::Duration;

use glib::prelude::*;
use glove_ui::paint::draw::{rgba, solid};
use glove_ui::{App, Cursor, Rect, Ui, WindowOptions};

use aba::{AbaWpe, Motor};
use entrada::Entrada;
use motor_comum::PaginaWeb;

/// A altura da barra de endereço.
const BARRA_H: f32 = 40.0;

struct JangadaWpe {
    /// Mantém a sessão e a plataforma vivas enquanto a janela existir.
    _motor: Motor,
    aba: AbaWpe,
    /// O texto da barra de endereço.
    barra: String,
    /// A versão do estado da aba já mostrada.
    visto: u64,
    /// O último quadro da página (mostrado de novo enquanto não chega outro).
    quadro: Option<glove_ui::paint::Pixmap>,
    entrada: Entrada,
}

impl JangadaWpe {
    fn new(url: &str) -> Self {
        let dados = glib::user_data_dir().join("jangada/WPE");
        let motor = Motor::new(Some(&dados));
        let aba = motor.nova_aba(url);
        JangadaWpe { _motor: motor, aba, barra: url.to_string(), visto: 0, quadro: None, entrada: Entrada::default() }
    }
}

/// O que se digita na barra virando um endereço (busca, quando não parece um).
fn endereco(texto: &str) -> String {
    let t = texto.trim();
    if t.contains("://") || t.starts_with("about:") {
        t.to_string()
    } else if t.contains('.') && !t.contains(' ') {
        format!("https://{t}")
    } else {
        let q: String = t.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect();
        format!("https://duckduckgo.com/?q={q}")
    }
}

impl App for JangadaWpe {
    fn ui(&mut self, ui: &mut Ui) {
        let (w, h, escala) = (ui.c.w, ui.c.h, ui.c.scale);
        // A barra: o endereço (Enter carrega) e o estado da página.
        ui.c.fill_rect(0.0, 0.0, w, BARRA_H, &solid(if ui.theme.dark { rgba(40, 40, 44, 255) } else { rgba(236, 236, 236, 255) }));
        let (estado_url, carregando, erro, versao) = {
            let e = self.aba.estado.borrow();
            (e.endereco.clone(), e.carregando, e.erro.clone(), e.versao)
        };
        if versao != self.visto && !ui.has_focus() {
            self.barra = estado_url;
        }
        self.visto = versao;
        let (_, enter) = ui.text_field_in(Rect::new(10.0, 8.0, w - 20.0, 24.0), &mut self.barra, false);
        if enter {
            let url = endereco(&self.barra);
            self.aba.view.carregar(&url);
            self.barra = url;
        }
        for k in ui.keys() {
            match k.combo.as_str() {
                "Alt+Left" => self.aba.view.voltar(),
                "Alt+Right" => self.aba.view.avancar(),
                "F5" | "Ctrl+R" => self.aba.view.recarregar(),
                "Escape" if carregando => self.aba.view.parar(),
                _ => {}
            }
        }

        // A página.
        let area = Rect::new(0.0, BARRA_H, w, (h - BARRA_H).max(1.0));
        self.aba.redimensionar(area.w, area.h, escala);
        let Some(sup) = self.aba.superficie() else { return };
        if let Some(q) = sup.tomar_quadro() {
            self.quadro = Some(q);
        }
        match &self.quadro {
            Some(q) => ui.c.blit_pixmap(q, area.x, area.y),
            None => ui.c.fill_rect(area.x, area.y, area.w, area.h, &solid(rgba(255, 255, 255, 255))),
        }
        if let Some((u, m)) = erro {
            ui.fonts.draw(ui.c, &format!("{u}: {m}"), 16.0, area.y + 24.0, 13.0, false, rgba(160, 30, 30, 255));
        }
        if area.contains(ui.pointer()) {
            ui.set_cursor(match sup.cursor().as_str() {
                "pointer" => Cursor::Hand,
                "text" => Cursor::Text,
                _ => Cursor::Arrow,
            });
        }
        let teclado = !ui.has_focus();
        self.entrada.encaminhar(ui, sup.upcast_ref(), area, escala, teclado);
    }

    /// O WPE despacha tudo pela GLib, e o glove-ui (Wayland) dorme no calloop: por
    /// enquanto a GLib gira aqui a cada batida (docs/PORTE-WPE.md, 3.3).
    fn tick(&self) -> Option<Duration> {
        let ativo = self.aba.estado.borrow().carregando || plataforma::QUADRO_NOVO.get();
        Some(Duration::from_millis(if ativo { 8 } else { 33 }))
    }

    fn on_tick(&mut self) {
        let ctx = glib::MainContext::default();
        let mut n = 0;
        while n < 64 && ctx.iteration(false) {
            n += 1;
        }
    }

    fn tick_redraw(&mut self) -> bool {
        plataforma::QUADRO_NOVO.replace(false) || self.aba.estado.borrow().versao != self.visto
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::args().nth(1).map(|a| endereco(&a)).unwrap_or_else(|| "https://duckduckgo.com/".into());
    let opts = WindowOptions { title: "Jangada (WPE)".into(), app_id: "glove.Browser".into(), size: (1100, 760), fixed: false, min_size: Some((480, 320)) };
    glove_ui::run(opts, JangadaWpe::new(&url))
}

#[cfg(test)]
mod testes {
    use super::endereco;

    #[test]
    fn barra() {
        assert_eq!(endereco("exemplo.com"), "https://exemplo.com");
        assert_eq!(endereco("http://a.b/c"), "http://a.b/c");
        assert_eq!(endereco("olá mundo"), "https://duckduckgo.com/?q=ol%C3%A1+mundo");
    }
}
