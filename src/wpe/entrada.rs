//! A entrada da janela do glove-ui vira eventos do WPE para a página.
//!
//! O glove-ui entrega a entrada já resumida por quadro (posição, botões apertados e
//! soltos, rolagem acumulada, teclas especiais e o texto digitado): isso basta para
//! navegar, clicar, rolar e escrever. Ainda faltam no glove-ui (docs/PORTE-WPE.md, 4):
//! tecla solta de verdade e código de hardware (aqui cada tecla é apertada e solta no mesmo
//! quadro, só com o keysym), toque, botão direito solto e a origem da rolagem (roda ou
//! touchpad).

use std::time::Instant;

use glove_ui::{Rect, Ui, ui::Key};
use wpe_platform::{Event, EventType, InputSource, Modifiers, View, ViewExt};

/// O que já foi mandado para a página (para mandar só o que mudou).
pub struct Entrada {
    inicio: Instant,
    dentro: bool,
    pos: (f32, f32),
    meio: bool,
}

impl Default for Entrada {
    fn default() -> Self {
        Entrada { inicio: Instant::now(), dentro: false, pos: (-1.0, -1.0), meio: false }
    }
}

/// Os botões do mouse no Linux (`linux/input-event-codes.h`), como o WPE espera.
const BTN_ESQUERDO: u32 = 0x110;
const BTN_DIREITO: u32 = 0x111;
const BTN_MEIO: u32 = 0x112;

/// O sentido da rolagem: no glove-ui (a soma dos `wl_pointer.axis`), positivo é para
/// baixo; no WPE, positivo rola para cima (a plataforma Wayland do próprio WPE inverte o
/// eixo do mesmo jeito, `WPEWaylandSeat.cpp`).
const SINAL_ROLAGEM: f64 = -1.0;

/// O ponto do mouse na página: coordenadas da janela (pontos) menos a origem da área. A
/// `WPEView` está em pontos (a escala da tela vai pelo `WPEToplevel`), como os eventos
/// da plataforma Wayland do WPE, que usam as coordenadas da superfície.
fn na_pagina(mouse: (f32, f32), area: Rect) -> (f64, f64) {
    ((mouse.0 - area.x) as f64, (mouse.1 - area.y) as f64)
}

/// A rolagem do quadro (pontos, positivo para baixo) como o WPE quer.
fn rolagem(rx: f32, ry: f32) -> (f64, f64) {
    (rx as f64 * SINAL_ROLAGEM, ry as f64 * SINAL_ROLAGEM)
}

impl Entrada {
    fn agora(&self) -> u32 {
        self.inicio.elapsed().as_millis() as u32
    }

    /// Manda para a página `view` (na área `area` da janela, em pontos) o que aconteceu
    /// neste quadro. `teclado`: o teclado está na página (e não num campo do glove-ui);
    /// `usadas`: as teclas que a Jangada já usou (os atalhos dela não chegam à página).
    pub fn encaminhar(&mut self, ui: &Ui, view: &View, area: Rect, teclado: bool, usadas: &[String]) {
        let t = self.agora();
        let (mx, my) = ui.pointer();
        let dentro = ui.pointer_inside() && area.contains((mx, my));
        let (x, y) = na_pagina((mx, my), area);
        let nenhum = Modifiers::empty();
        let fonte = InputSource::Mouse;

        if dentro != self.dentro {
            let tipo = if dentro { EventType::PointerEnter } else { EventType::PointerLeave };
            view.event(&Event::pointer_move_new(tipo, view, fonte, t, nenhum, x, y, 0.0, 0.0));
            self.dentro = dentro;
        }
        if dentro && (mx, my) != self.pos {
            let (dx, dy) = if self.pos.0 < 0.0 { (0.0, 0.0) } else { ((mx - self.pos.0) as f64, (my - self.pos.1) as f64) };
            view.event(&Event::pointer_move_new(EventType::PointerMove, view, fonte, t, nenhum, x, y, dx, dy));
        }
        self.pos = (mx, my);

        if dentro {
            let botao = |tipo: EventType, b: u32, n: u32| Event::pointer_button_new(tipo, view, fonte, t, nenhum, b, x, y, n);
            if ui.mouse_pressed() {
                view.focus_in();
                view.event(&botao(EventType::PointerDown, BTN_ESQUERDO, ui.click_count().max(1) as u32));
            }
            if ui.mouse_released() {
                view.event(&botao(EventType::PointerUp, BTN_ESQUERDO, 0));
            }
            // O glove-ui só conta o botão direito apertado: ele é solto no mesmo quadro.
            if ui.right_clicked(area) {
                view.event(&botao(EventType::PointerDown, BTN_DIREITO, 1));
                view.event(&botao(EventType::PointerUp, BTN_DIREITO, 0));
            }
            match ui.middle_button(area) {
                Some(true) if !self.meio => {
                    view.event(&botao(EventType::PointerDown, BTN_MEIO, 1));
                    self.meio = true;
                }
                Some(false) if self.meio => {
                    view.event(&botao(EventType::PointerUp, BTN_MEIO, 0));
                    self.meio = false;
                }
                _ => {}
            }
            let (rx, ry) = (ui.scroll_x_in(area), ui.scroll_in(area));
            if rx != 0.0 || ry != 0.0 {
                let (dx, dy) = rolagem(rx, ry);
                view.event(&Event::scroll_new(view, fonte, t, nenhum, dx, dy, true, false, x, y));
            }
        }

        if teclado {
            for k in ui.keys() {
                if usadas.contains(&k.combo) {
                    continue;
                }
                if let Some((sym, mods)) = tecla(&k.key, &k.combo) {
                    self.tecla(view, t, sym, mods);
                }
            }
            for c in ui.typed().chars() {
                self.tecla(view, t, keysym_do_caractere(c), Modifiers::empty());
            }
        }
    }

    fn tecla(&self, view: &View, t: u32, sym: u32, mods: Modifiers) {
        let k = InputSource::Keyboard;
        view.event(&Event::keyboard_new(EventType::KeyboardKeyDown, view, k, t, mods, 0, sym));
        view.event(&Event::keyboard_new(EventType::KeyboardKeyUp, view, k, t, mods, 0, sym));
    }
}

/// Os modificadores de um atalho do glove-ui ("Ctrl+Shift+T").
fn modificadores(combo: &str) -> Modifiers {
    let mut m = Modifiers::empty();
    for parte in combo.split('+') {
        match parte {
            "Ctrl" => m |= Modifiers::KEYBOARD_CONTROL,
            "Shift" => m |= Modifiers::KEYBOARD_SHIFT,
            "Alt" => m |= Modifiers::KEYBOARD_ALT,
            "Super" | "Logo" => m |= Modifiers::KEYBOARD_META,
            _ => {}
        }
    }
    m
}

/// A tecla especial do glove-ui como keysym do X (o que o WPE usa sem keymap). As letras
/// e números só passam com Ctrl, Alt ou Super (Ctrl+C, Ctrl+A na página): sozinhos eles
/// chegam como texto digitado.
fn tecla(key: &Key, combo: &str) -> Option<(u32, Modifiers)> {
    let mods = modificadores(combo);
    let sym = match key {
        Key::Backspace => 0xff08,
        Key::Tab => 0xff09,
        Key::Enter => 0xff0d,
        Key::Escape => 0xff1b,
        Key::Home => 0xff50,
        Key::Left => 0xff51,
        Key::Up => 0xff52,
        Key::Right => 0xff53,
        Key::Down => 0xff54,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
        Key::End => 0xff57,
        Key::Delete => 0xffff,
        Key::Other => {
            let atalho = mods.intersects(Modifiers::KEYBOARD_CONTROL | Modifiers::KEYBOARD_ALT | Modifiers::KEYBOARD_META);
            let nome = combo.rsplit('+').next().unwrap_or("");
            let mut cs = nome.chars();
            match (cs.next(), cs.next()) {
                (Some(c), None) if atalho => keysym_do_caractere(c.to_ascii_lowercase()),
                _ => return None,
            }
        }
    };
    Some((sym, mods))
}

/// O keysym de um caractere: o Latin-1 é o próprio código; o resto, 0x01000000 + Unicode.
fn keysym_do_caractere(c: char) -> u32 {
    let u = c as u32;
    if (0x20..=0x7e).contains(&u) || (0xa0..=0xff).contains(&u) { u } else { 0x0100_0000 + u }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ponto_em_pontos_sem_escala() {
        // A área da página começa embaixo da barra (40 pt); o mouse em (100, 140) da janela
        // é (100, 100) da página, em qualquer escala da tela.
        let area = Rect::new(0.0, 40.0, 1100.0, 720.0);
        assert_eq!(na_pagina((100.0, 140.0), area), (100.0, 100.0));
    }

    #[test]
    fn rolagem_para_baixo_vira_negativa() {
        assert_eq!(rolagem(0.0, 15.0), (-0.0, -15.0));
        assert_eq!(rolagem(-10.0, 0.0), (10.0, -0.0));
    }

    #[test]
    fn keysyms() {
        assert_eq!(keysym_do_caractere('a'), 0x61);
        assert_eq!(keysym_do_caractere('ç'), 0xe7);
        assert_eq!(keysym_do_caractere('€'), 0x0100_20ac);
    }

    #[test]
    fn teclas_especiais_e_atalhos() {
        assert_eq!(tecla(&Key::Enter, "Enter").map(|t| t.0), Some(0xff0d));
        let (s, m) = tecla(&Key::Other, "Ctrl+C").unwrap();
        assert_eq!(s, 0x63);
        assert!(m.contains(Modifiers::KEYBOARD_CONTROL));
        // Uma letra sozinha vem como texto, não como tecla.
        assert!(tecla(&Key::Other, "A").is_none());
        assert!(tecla(&Key::Other, "Shift+A").is_none());
    }
}
