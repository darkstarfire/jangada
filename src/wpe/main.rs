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
mod gpu;
mod plataforma;

use std::rc::Rc;
use std::time::Duration;

use glib::prelude::*;
use glove_ui::paint::draw::{rgba, solid};
use glove_ui::{App, Cursor, Rect, Ui, WindowOptions};

use aba::{AbaWpe, Motor};
use entrada::Entrada;
use gpu::Gpu;
use motor_comum::PaginaWeb;
use plataforma::depurar;

/// A altura da barra de endereço.
const BARRA_H: f32 = 40.0;
/// A faixa do aviso de erro, entre a barra e a página (fora da subsuperfície da página:
/// o que o glove-ui desenha embaixo dela não aparece).
const ERRO_H: f32 = 26.0;

struct JangadaWpe {
    /// Mantém a sessão e a plataforma vivas enquanto a janela existir.
    motor: Motor,
    /// A página (criada no primeiro quadro, quando a janela Wayland já existe).
    aba: Option<AbaWpe>,
    /// O caminho da GPU (`None`: a página vem pela CPU).
    gpu: Option<Rc<Gpu>>,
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
        JangadaWpe { motor, aba: None, gpu: None, barra: url.to_string(), visto: 0, quadro: None, entrada: Entrada::default() }
    }

    /// Abre a página: escolhe o caminho (GPU se o compositor der, senão CPU) antes de o
    /// motor perguntar a placa e os formatos.
    fn iniciar(&mut self, ui: &Ui) {
        let janela = ui.wayland();
        let gpu = match (&janela, std::env::var_os("JANGADA_WPE_SHM")) {
            (_, Some(_)) => Err("JANGADA_WPE_SHM pedido".to_string()),
            (None, _) => Err("a janela não é Wayland".to_string()),
            (Some(j), None) => Gpu::conectar(&j.connection),
        };
        match gpu {
            Ok(g) => {
                if depurar() {
                    eprintln!("jangada-wpe: caminho DMA-BUF/GPU: placa {} (render {}), formatos: {}", g.placa.0, g.placa.1.as_deref().unwrap_or("-"), g.formatos_texto());
                }
                self.motor.display.usar_gpu(&g.placa.0, g.placa.1.as_deref(), g.formatos.clone());
                self.gpu = Some(g);
            }
            Err(motivo) => {
                if depurar() {
                    eprintln!("jangada-wpe: caminho SHM/CPU: {motivo}");
                }
            }
        }
        let aba = self.motor.nova_aba(&endereco(&self.barra));
        if let (Some(g), Some(j), Some(sup)) = (&self.gpu, &janela, aba.superficie()) {
            let id = g.nova_pagina(&j.surface, sup.upcast_ref());
            sup.usar_gpu(g.clone(), id);
        }
        self.aba = Some(aba);
    }
}

/// O que se digita na barra virando um endereço (busca, quando não parece um).
fn endereco(texto: &str) -> String {
    let t = texto.trim();
    if t.contains("://") || t.starts_with("about:") || t.starts_with("data:") {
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
        if self.aba.is_none() {
            self.iniciar(ui);
        }
        let Some(aba) = self.aba.as_mut() else { return };
        let (w, h, escala) = (ui.c.w, ui.c.h, ui.c.scale);
        // A barra: o endereço (Enter carrega) e o estado da página.
        ui.c.fill_rect(0.0, 0.0, w, BARRA_H, &solid(if ui.theme.dark { rgba(40, 40, 44, 255) } else { rgba(236, 236, 236, 255) }));
        let (estado_url, carregando, erro, versao) = {
            let e = aba.estado.borrow();
            (e.endereco.clone(), e.carregando, e.erro.clone(), e.versao)
        };
        if versao != self.visto && !ui.has_focus() {
            self.barra = estado_url;
        }
        self.visto = versao;
        let (_, enter) = ui.text_field_in(Rect::new(10.0, 8.0, w - 20.0, 24.0), &mut self.barra, false);
        if enter {
            let url = endereco(&self.barra);
            aba.view.carregar(&url);
            self.barra = url;
        }
        for k in ui.keys() {
            match k.combo.as_str() {
                "Alt+Left" => aba.view.voltar(),
                "Alt+Right" => aba.view.avancar(),
                "F5" | "Ctrl+R" => aba.view.recarregar(),
                "Escape" if carregando => aba.view.parar(),
                _ => {}
            }
        }

        // O aviso de erro, numa faixa própria (a página desce enquanto ele existir).
        let topo = match &erro {
            Some((u, m)) => {
                ui.c.fill_rect(0.0, BARRA_H, w, ERRO_H, &solid(rgba(253, 236, 234, 255)));
                ui.fonts.draw(ui.c, &format!("{u}: {m}"), 12.0, BARRA_H + 17.0, 13.0, false, rgba(160, 30, 30, 255));
                BARRA_H + ERRO_H
            }
            None => BARRA_H,
        };

        // A página.
        let area = Rect::new(0.0, topo, w, (h - topo).max(1.0));
        aba.redimensionar(area.w, area.h, escala);
        let Some(sup) = aba.superficie() else { return };
        if let Some((g, id)) = sup.gpu() {
            // A página está na subsuperfície, por cima desta área.
            g.posicionar(id, area.x.round() as i32, area.y.round() as i32, area.w.round() as i32, area.h.round() as i32);
        }
        // Quadros da CPU: os do caminho SHM (e algum que o motor mande assim mesmo com a
        // GPU ligada, que tira a subsuperfície da frente).
        if let Some(q) = sup.tomar_quadro() {
            self.quadro = Some(q);
        }
        match &self.quadro {
            Some(q) => ui.c.blit_pixmap(q, area.x, area.y),
            None => ui.c.fill_rect(area.x, area.y, area.w, area.h, &solid(rgba(255, 255, 255, 255))),
        }
        if area.contains(ui.pointer()) {
            ui.set_cursor(match sup.cursor().as_str() {
                "pointer" => Cursor::Hand,
                "text" => Cursor::Text,
                _ => Cursor::Arrow,
            });
        }
        let teclado = !ui.has_focus();
        self.entrada.encaminhar(ui, sup.upcast_ref(), area, teclado);
    }

    /// O WPE despacha tudo pela GLib, e o glove-ui (Wayland) dorme no calloop: por
    /// enquanto a GLib gira aqui a cada batida (docs/PORTE-WPE.md, 3.3).
    fn tick(&self) -> Option<Duration> {
        let carregando = self.aba.as_ref().is_some_and(|a| a.estado.borrow().carregando);
        // O quadro novo do motor chega pela GLib: 8 ms enquanto a página desenha ou
        // carrega (medido: 4 ms não dá mais quadros, 60/s nos dois), 33 ms parada.
        let ativo = carregando || plataforma::QUADRO_NOVO.get() || self.gpu.as_ref().is_some_and(|g| g.ocupado());
        let ms = if ativo { 8 } else { 33 };
        Some(Duration::from_millis(ms))
    }

    fn on_tick(&mut self) {
        let ctx = glib::MainContext::default();
        let mut n = 0;
        while n < 64 && ctx.iteration(false) {
            n += 1;
        }
        if let Some(g) = &self.gpu {
            g.despachar();
        }
    }

    fn tick_redraw(&mut self) -> bool {
        let mudou = self.aba.as_ref().is_some_and(|a| a.estado.borrow().versao != self.visto);
        plataforma::QUADRO_NOVO.replace(false) || mudou
    }

    /// Os avisos do compositor para a subsuperfície (quadro mostrado, buffer solto) saem
    /// logo, sem esperar a batida: o motor só desenha o próximo quadro depois deles.
    fn events_dispatched(&mut self) -> bool {
        if let Some(g) = &self.gpu {
            g.despachar();
        }
        false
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
        assert_eq!(endereco("data:text/html,<p>a b</p>"), "data:text/html,<p>a b</p>");
    }
}
