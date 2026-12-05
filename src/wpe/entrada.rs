//! A entrada da janela do glove-ui vira eventos do WPE para a página.
//!
//! O glove-ui entrega a entrada por quadro: a posição, os botões apertados e soltos, a
//! rolagem acumulada (e de onde veio, e o fim do gesto do touchpad), os modificadores e as
//! teclas cruas (apertar, repetir e soltar, com o keycode e o keysym; `Ui::raw_keys`). Os
//! eventos vão como na plataforma Wayland do próprio WPE (`WPEWaylandSeat.cpp`):
//! coordenadas em pontos, os modificadores do teclado e os botões segurados em todo
//! evento do mouse, e o botão que desceu fora do evento de soltar. Faltam o toque (o
//! glove-ui não trata `wl_touch`) e o IME (o Glove não tem `zwp_text_input_v3`).

use std::time::Instant;

use glib::prelude::*;
use glib::WeakRef;
use glove_ui::ui::{Key, RawKey, RawKeyState};
use glove_ui::{Rect, Ui};
use wpe_platform::{Event, EventType, InputSource, Modifiers, View, ViewExt};

use crate::motor::glib;

/// O que já foi mandado para a página (para mandar só o que mudou).
pub struct Entrada {
    /// As teclas apertadas que a Jangada usou como atalho: a tecla solta também não vai.
    engolidas: Vec<u32>,
    /// As teclas que desceram na página e ainda não subiram: (keycode, keysym mandado). A
    /// tecla solta vai com o mesmo keysym; e, se o teclado sair da página (outro campo,
    /// outra aba, outra janela), todas sobem nela.
    apertadas: Vec<(u32, u32)>,
    /// A página que recebeu as teclas apertadas.
    pagina_das_teclas: Option<WeakRef<View>>,
    inicio: Instant,
    dentro: bool,
    pos: (f32, f32),
    /// Os botões segurados na página (`POINTER_BUTTON1/2/3`): vão nos eventos seguintes, e
    /// o mouse continua com a página até soltá-los (como a captura implícita do Wayland).
    botoes: Modifiers,
    /// Um gesto de rolagem do touchpad está em andamento na página.
    rolando: bool,
    /// A página que recebe o mouse e a área dela (a aba ou a janelinha de extensão): o
    /// estado acima (`dentro`, `botoes`, `rolando`) é dela.
    mouse: Option<(WeakRef<View>, Rect)>,
}

impl Default for Entrada {
    fn default() -> Self {
        Entrada { engolidas: Vec::new(), apertadas: Vec::new(), pagina_das_teclas: None, inicio: Instant::now(), dentro: false, pos: (-1.0, -1.0), botoes: Modifiers::empty(), rolando: false, mouse: None }
    }
}

/// Os botões do mouse como o WPE os numera (`WPEEvent.h`: `WPE_BUTTON_PRIMARY`,
/// `_MIDDLE`, `_SECONDARY`), e não os códigos do kernel (`BTN_LEFT` = 0x110…): com o código
/// do kernel o WebKit não reconhece o botão esquerdo, e o soltar não vira `click`.
const BTN_ESQUERDO: u32 = wpe_platform::ffi::WPE_BUTTON_PRIMARY as u32;
const BTN_MEIO: u32 = wpe_platform::ffi::WPE_BUTTON_MIDDLE as u32;
const BTN_DIREITO: u32 = wpe_platform::ffi::WPE_BUTTON_SECONDARY as u32;

/// O modificador de um botão segurado (o esquerdo é o 1, o do meio o 2 e o direito o 3,
/// como no WPE e no GDK).
fn modificador_do_botao(b: u32) -> Modifiers {
    match b {
        BTN_ESQUERDO => Modifiers::POINTER_BUTTON1,
        BTN_MEIO => Modifiers::POINTER_BUTTON2,
        BTN_DIREITO => Modifiers::POINTER_BUTTON3,
        _ => Modifiers::empty(),
    }
}

/// O sentido da rolagem: no glove-ui (a soma dos `wl_pointer.axis`), positivo é para
/// baixo; no WPE, positivo rola para cima (a plataforma Wayland do próprio WPE inverte o
/// eixo do mesmo jeito, `WPEWaylandSeat.cpp`).
const SINAL_ROLAGEM: f64 = -1.0;

/// O lado do puxador de redimensionar do glove-ui, no canto de baixo à direita da janela
/// (`Ui::resize_grip`: 15 pontos).
const PUXADOR: f32 = 15.0;

/// O mouse está no puxador de redimensionar (`janela`: o tamanho da janela, em pontos)? Ele
/// fica por cima da página, e o clique nele é do glove-ui (redimensiona), não da página. Em
/// tela cheia não há puxador.
fn no_puxador(mouse: (f32, f32), janela: (f32, f32), cheia: bool) -> bool {
    !cheia && mouse.0 >= janela.0 - PUXADOR && mouse.1 >= janela.1 - PUXADOR
}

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

/// A rolagem do quadro como evento do WPE: (dx, dy, deltas precisos). `touchpad`: veio do
/// touchpad; `degraus`: os cliques da roda (`Ui::wheel_steps_in`, positivo para baixo e para
/// a direita); `pixels`: a soma dos `wl_pointer.axis`.
///
/// A roda vai em degraus, sem deltas precisos, como na plataforma Wayland do próprio WPE
/// (`WPEWaylandSeat.cpp`): o WebKit transforma cada degrau numa linha e a anima (a rolagem
/// suave). Antes, a roda ia em pixels, como deltas precisos; o WebKit os aplicava de uma vez,
/// e a página andava aos saltos: em metade dos quadros da rolagem ela ficava parada, no outro
/// meio pulava 38 pt. O touchpad continua em pixels (o dedo já é contínuo), e a roda de um
/// compositor que não diz os degraus também.
fn evento_de_rolagem(touchpad: bool, degraus: (f32, f32), pixels: (f32, f32)) -> Option<(f64, f64, bool)> {
    if !touchpad && degraus != (0.0, 0.0) {
        let (dx, dy) = rolagem(degraus.0, degraus.1);
        return Some((dx, dy, false));
    }
    (pixels != (0.0, 0.0)).then(|| {
        let (dx, dy) = rolagem(pixels.0, pixels.1);
        (dx, dy, true)
    })
}

/// Os modificadores do teclado agora (Ctrl, Shift, Alt, Super).
fn do_teclado(ui: &Ui) -> Modifiers {
    let m = ui.mods();
    let mut mods = Modifiers::empty();
    for (on, f) in [(m.ctrl, Modifiers::KEYBOARD_CONTROL), (m.shift, Modifiers::KEYBOARD_SHIFT), (m.alt, Modifiers::KEYBOARD_ALT), (m.logo, Modifiers::KEYBOARD_META)] {
        if on {
            mods |= f;
        }
    }
    mods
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
        let teclas = do_teclado(ui);
        // O teclado saiu da página (outro campo, outra aba, a janela perdeu o foco): as
        // teclas que ficaram apertadas nela sobem, senão a página as acha seguradas.
        let outra = self.pagina_das_teclas.as_ref().and_then(|w| w.upgrade()).is_some_and(|v| &v != view);
        if !teclado || !ui.window_active() || outra {
            self.soltar_teclas(t, teclas);
        }

        // O mouse vai para a página que a janela escolheu (a aba, ou a janelinha com o mouse
        // em cima), menos com um botão segurado noutra: ela fica com ele até soltá-lo.
        let teclado_view = view;
        let (mouse_view, area) = self.alvo_do_mouse(view, area, t, teclas);
        let view = &mouse_view;
        let (mx, my) = ui.pointer();
        let dentro = ui.pointer_inside() && area.contains((mx, my)) && !no_puxador((mx, my), (ui.c.w, ui.c.h), ui.is_fullscreen());
        // Com um botão segurado, o mouse continua com a página mesmo fora da área (arrastar
        // para selecionar, uma barra de rolagem, um mapa).
        let segurando = !self.botoes.is_empty();
        let (x, y) = na_pagina((mx, my), area);
        let fonte = InputSource::Mouse;
        let rolagem_fonte = if ui.scroll_from_touchpad() { InputSource::Touchpad } else { InputSource::Mouse };

        if dentro != self.dentro && !segurando {
            let tipo = if dentro { EventType::PointerEnter } else { EventType::PointerLeave };
            view.event(&Event::pointer_move_new(tipo, view, fonte, t, teclas | self.botoes, x, y, 0.0, 0.0));
            self.dentro = dentro;
        }
        if (dentro || segurando) && (mx, my) != self.pos {
            let (dx, dy) = if self.pos.0 < 0.0 { (0.0, 0.0) } else { ((mx - self.pos.0) as f64, (my - self.pos.1) as f64) };
            view.event(&Event::pointer_move_new(EventType::PointerMove, view, fonte, t, teclas | self.botoes, x, y, dx, dy));
        }
        self.pos = (mx, my);

        // O botão que desce já vai nos modificadores do evento; o que sobe, não (como o
        // `WPEWaylandSeat`).
        // A contagem de cliques (duplo, triplo) é a da própria `WPEView`
        // (`wpe_view_compute_press_count`, como a plataforma Wayland do WPE): o WebKit guarda
        // nela o clique em andamento, e sem ela o soltar fica sem clique e a página nunca
        // recebe o evento `click` (os botões do player do YouTube, qualquer `onclick`).
        let descer = |e: &mut Self, b: u32| {
            e.botoes |= modificador_do_botao(b);
            let n = view.compute_press_count(x, y, b, t);
            if b == BTN_DIREITO && crate::plataforma::depurar() {
                eprintln!("jangada: menu de contexto: botão direito na página em ({x:.0}, {y:.0})");
            }
            view.event(&Event::pointer_button_new(EventType::PointerDown, view, fonte, t, teclas | e.botoes, b, x, y, n));
        };
        if dentro && ui.mouse_pressed() {
            view.focus_in();
            descer(self, BTN_ESQUERDO);
        }
        if dentro && ui.right_clicked(area) {
            descer(self, BTN_DIREITO);
        }
        if dentro && ui.middle_button(area) == Some(true) && !self.botoes.contains(Modifiers::POINTER_BUTTON2) {
            descer(self, BTN_MEIO);
        }
        // Soltar vai para a página que recebeu o botão, onde quer que o mouse esteja.
        let soltos = [
            (BTN_ESQUERDO, ui.mouse_released()),
            (BTN_DIREITO, ui.right_released()),
            (BTN_MEIO, ui.middle_released()),
        ];
        for (b, solto) in soltos {
            let m = modificador_do_botao(b);
            if solto && self.botoes.contains(m) {
                self.botoes.remove(m);
                view.event(&Event::pointer_button_new(EventType::PointerUp, view, fonte, t, teclas | self.botoes, b, x, y, 0));
            }
        }

        if dentro {
            let pixels = (ui.scroll_x_in(area), ui.scroll_in(area));
            if let Some((dx, dy, precisos)) = evento_de_rolagem(rolagem_fonte == InputSource::Touchpad, ui.wheel_steps_in(area), pixels) {
                view.event(&Event::scroll_new(view, rolagem_fonte, t, teclas | self.botoes, dx, dy, precisos, false, x, y));
                self.rolando = rolagem_fonte == InputSource::Touchpad;
            }
        }
        // O fim do gesto do touchpad (os dedos saíram): a inércia e o `scroll-snap` da
        // página esperam por ele.
        if self.rolando && ui.scroll_stopped() {
            view.event(&Event::scroll_new(view, InputSource::Touchpad, t, teclas | self.botoes, 0.0, 0.0, true, true, x, y));
            self.rolando = false;
        }

        // As teclas como o teclado as mandou (o backend Wayland do glove-ui): apertar,
        // repetir e soltar, com o código do teclado. Vão para a página que a janela escolheu,
        // mesmo com o mouse preso noutra.
        let view = teclado_view;
        if teclado && !ui.raw_keys().is_empty() {
            self.pagina_das_teclas = Some(view.downgrade());
            for k in ui.raw_keys() {
                if let Some((tipo, sym)) = self.crua(k, usadas, teclas) {
                    view.event(&Event::keyboard_new(tipo, view, InputSource::Keyboard, t, teclas, k.keycode + 8, sym));
                }
            }
            return;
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

    /// A página que recebe o mouse neste quadro e a área dela. `view` e `area`: a que a
    /// janela escolheu. Antes, o mouse passava de uma página para a outra (da aba para a
    /// janelinha de extensão) sem a primeira saber: ela não recebia o `PointerLeave` (o
    /// `:hover` dela ficava preso) e, com o botão apertado nela e solto na janelinha, nem o
    /// soltar (a seleção seguia o mouse). Agora a página com um botão segurado fica com o
    /// mouse até soltá-lo (a captura implícita do Wayland), e a que o mouse deixa recebe o
    /// `PointerLeave` e o fim da rolagem do touchpad.
    fn alvo_do_mouse(&mut self, view: &View, area: Rect, t: u32, teclas: Modifiers) -> (View, Rect) {
        let antes = self.mouse.as_ref().map(|(w, a)| (w.upgrade(), *a));
        match antes {
            Some((Some(velha), a)) if &velha != view => {
                if !self.botoes.is_empty() {
                    return (velha, a);
                }
                let (x, y) = na_pagina(self.pos, a);
                if self.rolando {
                    velha.event(&Event::scroll_new(&velha, InputSource::Touchpad, t, teclas, 0.0, 0.0, true, true, x, y));
                    self.rolando = false;
                }
                if self.dentro {
                    velha.event(&Event::pointer_move_new(EventType::PointerLeave, &velha, InputSource::Mouse, t, teclas, x, y, 0.0, 0.0));
                    self.dentro = false;
                }
            }
            // A página do mouse fechou (com um botão segurado nela, ou rolando).
            Some((None, _)) => {
                self.botoes = Modifiers::empty();
                self.dentro = false;
                self.rolando = false;
            }
            _ => {}
        }
        self.mouse = Some((view.downgrade(), area));
        (view.clone(), area)
    }

    /// O menu de contexto abriu (o do Glove, que fica com o mouse): o botão direito é solto
    /// lá, e a página nunca recebe o soltar. Ele sai dos botões segurados, senão os eventos
    /// seguintes chegariam com o direito apertado (`buttons` 2 na página).
    pub fn esquecer_direito(&mut self) {
        self.botoes.remove(modificador_do_botao(BTN_DIREITO));
    }

    /// As teclas que ficaram apertadas sobem na página que as recebeu.
    fn soltar_teclas(&mut self, t: u32, mods: Modifiers) {
        let teclas = std::mem::take(&mut self.apertadas);
        let Some(view) = self.pagina_das_teclas.take().and_then(|w| w.upgrade()) else { return };
        for (codigo, sym) in teclas {
            view.event(&Event::keyboard_new(EventType::KeyboardKeyUp, &view, InputSource::Keyboard, t, mods, codigo + 8, sym));
        }
    }

    /// O evento de uma tecla crua: (o tipo, o keysym), ou `None` se ela não vai para a
    /// página (um atalho da Jangada, ou a tecla solta dele). O keycode do WPE é o do XKB
    /// (o do Wayland + 8, como na plataforma Wayland do WPE). A tecla solta leva o keysym
    /// com que ela desceu (com tecla morta, o do caractere composto).
    fn crua(&mut self, k: &RawKey, usadas: &[String], mods: Modifiers) -> Option<(EventType, u32)> {
        match k.state {
            RawKeyState::Pressed | RawKeyState::Repeated => {
                if !k.combo.is_empty() && usadas.contains(&k.combo) {
                    if !self.engolidas.contains(&k.keycode) {
                        self.engolidas.push(k.keycode);
                    }
                    return None;
                }
                let sym = keysym_da_tecla(k, mods);
                if !self.apertadas.iter().any(|(c, _)| *c == k.keycode) {
                    self.apertadas.push((k.keycode, sym));
                }
                Some((EventType::KeyboardKeyDown, sym))
            }
            RawKeyState::Released => {
                if let Some(i) = self.engolidas.iter().position(|c| *c == k.keycode) {
                    self.engolidas.remove(i);
                    return None;
                }
                let sym = match self.apertadas.iter().position(|(c, _)| *c == k.keycode) {
                    Some(i) => self.apertadas.remove(i).1,
                    None => k.keysym,
                };
                Some((EventType::KeyboardKeyUp, sym))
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

/// O keysym que vai para a página: o da tecla ou, quando ela compõe texto diferente (uma
/// tecla morta antes: "´" + "a" = "á"), o do caractere composto. Com Ctrl, Alt ou Super,
/// o da tecla (os atalhos da página: Ctrl+A, Ctrl+Z).
fn keysym_da_tecla(k: &RawKey, mods: Modifiers) -> u32 {
    if mods.intersects(Modifiers::KEYBOARD_CONTROL | Modifiers::KEYBOARD_ALT | Modifiers::KEYBOARD_META) {
        return k.keysym;
    }
    let mut cs = k.text.as_deref().unwrap_or("").chars();
    match (cs.next(), cs.next()) {
        (Some(c), None) if !c.is_control() && keysym_do_caractere(c) != k.keysym => keysym_do_caractere(c),
        _ => k.keysym,
    }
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
    fn o_canto_do_puxador_nao_e_da_pagina() {
        let janela = (1100.0, 760.0);
        // O puxador: os 15 pontos do canto de baixo à direita.
        assert!(no_puxador((1099.0, 759.0), janela, false));
        assert!(no_puxador((1085.0, 745.0), janela, false));
        // Fora dele, a página.
        assert!(!no_puxador((1084.0, 759.0), janela, false));
        assert!(!no_puxador((1099.0, 744.0), janela, false));
        assert!(!no_puxador((500.0, 400.0), janela, false));
        // Em tela cheia não há puxador: o canto é da página (o vídeo).
        assert!(!no_puxador((1099.0, 759.0), janela, true));
    }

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
    fn a_roda_vai_em_degraus_e_o_touchpad_em_pixels() {
        // Um clique da roda para baixo (15 pt de `axis`): um degrau, sem deltas precisos (o
        // motor anima a linha).
        assert_eq!(evento_de_rolagem(false, (0.0, 1.0), (0.0, 15.0)), Some((-0.0, -1.0, false)));
        // Dois cliques no mesmo quadro, e meio degrau de uma roda de alta resolução.
        assert_eq!(evento_de_rolagem(false, (0.0, -2.0), (0.0, -30.0)), Some((-0.0, 2.0, false)));
        assert_eq!(evento_de_rolagem(false, (0.5, 0.0), (7.5, 0.0)), Some((-0.5, -0.0, false)));
        // O touchpad: pixels, com deltas precisos (os degraus nem vêm).
        assert_eq!(evento_de_rolagem(true, (0.0, 0.0), (0.0, 6.0)), Some((-0.0, -6.0, true)));
        // Uma roda sem degraus (um compositor velho): os pixels, como antes.
        assert_eq!(evento_de_rolagem(false, (0.0, 0.0), (0.0, 15.0)), Some((-0.0, -15.0, true)));
        // Nada rolou.
        assert_eq!(evento_de_rolagem(false, (0.0, 0.0), (0.0, 0.0)), None);
    }

    #[test]
    fn tecla_morta_vira_o_caractere_composto() {
        let tecla = |sym: u32, texto: Option<&str>| RawKey { state: RawKeyState::Pressed, keycode: 30, keysym: sym, text: texto.map(String::from), combo: String::new() };
        // "a" depois de "´": o texto é "á", e vai o keysym dele.
        assert_eq!(keysym_da_tecla(&tecla(0x61, Some("á")), Modifiers::empty()), 0xe1);
        // Uma tecla comum: o keysym dela.
        assert_eq!(keysym_da_tecla(&tecla(0x61, Some("a")), Modifiers::empty()), 0x61);
        // Com Ctrl, o da tecla (Ctrl+A na página).
        assert_eq!(keysym_da_tecla(&tecla(0x61, Some("\u{1}")), Modifiers::KEYBOARD_CONTROL), 0x61);
        // Seta (sem texto).
        assert_eq!(keysym_da_tecla(&tecla(0xff51, None), Modifiers::empty()), 0xff51);
    }

    #[test]
    fn atalho_da_jangada_engole_a_tecla_solta() {
        let mut e = Entrada::default();
        let usadas = vec!["Ctrl+T".to_string()];
        let aperta = RawKey { state: RawKeyState::Pressed, keycode: 20, keysym: 0x74, text: None, combo: "Ctrl+T".into() };
        let solta = RawKey { state: RawKeyState::Released, keycode: 20, keysym: 0x74, text: None, combo: String::new() };
        assert!(e.crua(&aperta, &usadas, Modifiers::KEYBOARD_CONTROL).is_none());
        assert!(e.crua(&solta, &usadas, Modifiers::empty()).is_none());
        // A próxima vez que a mesma tecla for solta (sem atalho), vai.
        assert!(e.crua(&solta, &usadas, Modifiers::empty()).is_some());
    }

    #[test]
    fn tecla_solta_com_o_keysym_da_descida() {
        // "´" + "a": desce como "á" (0xe1); o teclado solta o "a" (0x61), e a página recebe
        // a subida do "á".
        let mut e = Entrada::default();
        let desce = RawKey { state: RawKeyState::Pressed, keycode: 30, keysym: 0x61, text: Some("á".into()), combo: "A".into() };
        let sobe = RawKey { state: RawKeyState::Released, keycode: 30, keysym: 0x61, text: None, combo: String::new() };
        assert_eq!(e.crua(&desce, &[], Modifiers::empty()), Some((EventType::KeyboardKeyDown, 0xe1)));
        assert_eq!(e.apertadas, vec![(30, 0xe1)]);
        assert_eq!(e.crua(&sobe, &[], Modifiers::empty()), Some((EventType::KeyboardKeyUp, 0xe1)));
        assert!(e.apertadas.is_empty());
        // Repetir não anota de novo.
        e.crua(&desce, &[], Modifiers::empty());
        e.crua(&RawKey { state: RawKeyState::Repeated, ..desce.clone() }, &[], Modifiers::empty());
        assert_eq!(e.apertadas.len(), 1);
    }

    #[test]
    fn botoes_como_no_wpe() {
        assert_eq!(modificador_do_botao(BTN_ESQUERDO), Modifiers::POINTER_BUTTON1);
        assert_eq!(modificador_do_botao(BTN_MEIO), Modifiers::POINTER_BUTTON2);
        assert_eq!(modificador_do_botao(BTN_DIREITO), Modifiers::POINTER_BUTTON3);
        assert!(modificador_do_botao(4).is_empty());
        // A numeração do WPE, não a do kernel (0x110 era o esquerdo do kernel, e o WebKit
        // não fazia `click` com ele).
        assert_eq!((BTN_ESQUERDO, BTN_MEIO, BTN_DIREITO), (1, 2, 3));
    }

    #[test]
    fn o_menu_de_contexto_solta_o_direito() {
        // O Glove fica com o soltar do botão direito quando o menu abre: a Jangada o esquece.
        let mut e = Entrada::default();
        e.botoes = modificador_do_botao(BTN_DIREITO) | modificador_do_botao(BTN_ESQUERDO);
        e.esquecer_direito();
        assert_eq!(e.botoes, Modifiers::POINTER_BUTTON1);
    }

    /// Uma página de teste que anota os eventos que recebe.
    fn pagina_que_anota(display: &crate::plataforma::GloveDisplay) -> (View, std::rc::Rc<std::cell::RefCell<Vec<EventType>>>) {
        let v: crate::plataforma::GloveView = glib::Object::builder().property("display", display).build();
        let v: View = v.upcast();
        let anotados = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let a = anotados.clone();
        v.connect_event(move |_, e| {
            a.borrow_mut().push(e.event_type());
            true
        });
        (v, anotados)
    }

    #[test]
    fn o_mouse_passa_da_aba_para_a_janelinha() {
        let d = crate::plataforma::GloveDisplay::new();
        let (aba, da_aba) = pagina_que_anota(&d);
        let (janelinha, da_janelinha) = pagina_que_anota(&d);
        let r_aba = Rect::new(0.0, 40.0, 1100.0, 700.0);
        let r_jan = Rect::new(700.0, 60.0, 360.0, 240.0);
        let mut e = Entrada::default();
        // O mouse na aba.
        assert_eq!(e.alvo_do_mouse(&aba, r_aba, 1, Modifiers::empty()), (aba.clone(), r_aba));
        e.dentro = true;
        e.pos = (720.0, 80.0);
        // Ele vai para a janelinha: a aba recebe a saída (o `:hover` dela não fica preso).
        assert_eq!(e.alvo_do_mouse(&janelinha, r_jan, 2, Modifiers::empty()).0, janelinha);
        assert_eq!(*da_aba.borrow(), vec![EventType::PointerLeave]);
        assert!(!e.dentro);
        assert!(da_janelinha.borrow().is_empty());
        // O botão apertado na janelinha e o mouse de volta na aba: a janelinha fica com o
        // mouse (e com o soltar) até ele subir.
        e.dentro = true;
        e.botoes = Modifiers::POINTER_BUTTON1;
        assert_eq!(e.alvo_do_mouse(&aba, r_aba, 3, Modifiers::empty()), (janelinha.clone(), r_jan));
        assert_eq!(da_aba.borrow().len(), 1);
        assert!(da_janelinha.borrow().is_empty());
        // Solto o botão, a aba volta a receber o mouse, e a janelinha, a saída.
        e.botoes = Modifiers::empty();
        assert_eq!(e.alvo_do_mouse(&aba, r_aba, 4, Modifiers::empty()).0, aba);
        assert_eq!(*da_janelinha.borrow(), vec![EventType::PointerLeave]);
        // A página com o botão segurado fechou: o botão é esquecido.
        e.botoes = Modifiers::POINTER_BUTTON1;
        e.dentro = true;
        drop(aba);
        assert_eq!(e.alvo_do_mouse(&janelinha, r_jan, 5, Modifiers::empty()).0, janelinha);
        assert!(e.botoes.is_empty() && !e.dentro);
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
