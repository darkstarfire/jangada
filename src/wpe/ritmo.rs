//! O ritmo dos quadros: a tela que o motor vê ([`GloveScreen`], uma `WPEScreen`) e quem
//! avisa o vblank dela ([`GloveSyncObserver`], um `WPEScreenSyncObserver`).
//!
//! O WebKit desenha a página no ritmo do `DisplayLink` (o `requestAnimationFrame`, as
//! animações, a rolagem). No WPE ele pede à janela a tela dela (`wpe_toplevel_get_screen`)
//! e à tela o observador do vblank (`wpe_screen_get_sync_observer`); sem tela ou sem
//! observador, usa um temporizador fixo de 60 Hz (`DisplayVBlankMonitorTimer`), fora do
//! ritmo da tela. Os níveis, do melhor para o último:
//!
//! 1. **O vblank da placa (DRM)**: o que a `WPEScreen` do próprio WPE faz, achando a saída
//!    da placa pelo tamanho físico da tela. Só quando o compositor diz o tamanho físico (um
//!    Glove numa tela de verdade) e a placa deixa esperar o vblank sem ser a dona da tela
//!    (a NVIDIA com o X não deixa).
//! 2. **O ritmo do compositor**: uma thread avisa o motor na frequência que o compositor
//!    anuncia para a tela da janela (`wl_output`, `Ui::screen`), na fase dos quadros que
//!    ele mostra (o `frame` da subsuperfície da página, [`compositor_mostrou`]).
//! 3. **O temporizador do WebKit**, sem observador: com `JANGADA_WPE_RITMO=temporizador`
//!    ou sem frequência conhecida.
//!
//! `JANGADA_WPE_DEBUG=1` diz no terminal o nível escolhido e quando o observador liga e
//! desliga; `JANGADA_WPE_DEBUG=2`, também os tiques por segundo.

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use glib::prelude::*;
use glib::subclass::prelude::*;
use glib::translate::{from_glib_borrow, Borrowed, ToGlibPtr};
use wpe_platform::ffi;
use wpe_platform::ScreenExt;

use crate::motor::glib;

/// A frequência de quando o compositor ainda não disse a dele (mHz).
pub const HZ_PADRAO: i32 = 60_000;

/// O período dos tiques, em nanossegundos (da frequência da tela).
static PERIODO_NS: AtomicU64 = AtomicU64::new(periodo_ns(HZ_PADRAO));
/// Quando o compositor mostrou o último quadro (ns desde [`relogio`]); 0: nunca.
static FASE_NS: AtomicU64 = AtomicU64::new(0);
/// A diferença entre o relógio da Jangada e o do compositor (a menor vista, ns).
static DESLOCAMENTO_NS: AtomicI64 = AtomicI64::new(i64::MAX);

/// O relógio monotônico do ritmo (ns desde a primeira consulta).
fn relogio() -> u64 {
    static INICIO: OnceLock<Instant> = OnceLock::new();
    INICIO.get_or_init(Instant::now).elapsed().as_nanos() as u64 + 1
}

/// O período de uma frequência em mHz (60 000 mHz = 16,67 ms). Sem frequência, 60 Hz.
pub const fn periodo_ns(mhz: i32) -> u64 {
    let mhz = if mhz > 0 { mhz } else { HZ_PADRAO };
    1_000_000_000_000 / mhz as u64
}

/// O compositor mostrou um quadro da página (o `frame` dela, com a hora dele em ms): os
/// tiques seguintes ficam na fase dele.
pub fn compositor_mostrou(ms: u32) {
    let (fase, desl) = fase_do_quadro(relogio(), ms, DESLOCAMENTO_NS.load(Ordering::Relaxed));
    DESLOCAMENTO_NS.store(desl, Ordering::Relaxed);
    FASE_NS.store(fase, Ordering::Relaxed);
}

/// Quanto o deslocamento entre os relógios pode subir por quadro (a deriva entre eles).
const DERIVA_NS: i64 = 20_000;

/// Uma diferença maior que esta acima do deslocamento não é atraso do `frame`: o relógio
/// do compositor voltou (os milissegundos de 32 bits dão a volta em 49,7 dias de máquina
/// ligada, no wlroots), e o deslocamento recomeça.
const SALTO_NS: i64 = 1_000_000_000;

/// A hora de um quadro do compositor no relógio da Jangada. `recebido`: quando o `frame`
/// chegou (ns de [`relogio`]); `ms`: a hora que o compositor pôs nele (o relógio dele: o
/// monotônico no wlroots, o tempo desde que ele subiu no Glove); `desl`: o deslocamento
/// anterior. O `frame` chega com atraso variável (o laço da janela), mas a hora dele é a do
/// quadro: a menor diferença vista entre a chegada e ela é a diferença entre os relógios
/// (subindo devagar, para seguir a deriva). Devolve (a fase, o deslocamento novo).
///
/// Um salto de mais de [`SALTO_NS`] para cima recomeça o deslocamento: antes, com o relógio
/// do compositor dando a volta, o deslocamento velho (o menor) ficava para sempre, a fase
/// caía 49 dias atrás e os tiques perdiam a grade do compositor até a Jangada fechar.
pub fn fase_do_quadro(recebido: u64, ms: u32, desl: i64) -> (u64, i64) {
    let deles = ms as i64 * 1_000_000;
    let diferenca = recebido as i64 - deles;
    let desl = if desl == i64::MAX || diferenca.saturating_sub(desl) > SALTO_NS { diferenca } else { (desl + DERIVA_NS).min(diferenca) };
    ((deles + desl).clamp(1, recebido as i64) as u64, desl)
}

/// Quando dar o próximo tique (ns de [`relogio`]). Um período depois do anterior
/// (`ultimo`; 0 no primeiro, que é agora), puxado para a grade do compositor: `fase` é um
/// quadro que ele mostrou (os quadros dele caem em `fase + k × período`). A grade não
/// depende de quando a Jangada manda o quadro (o compositor só o mostra no ritmo dele),
/// então os tiques não puxam a própria fase. A correção é no máximo 1/8 do período por
/// tique: o quadro chega à Jangada com atraso variável (o laço da janela), e encaixar de uma
/// vez fazia o tique pular junto (152 tiques/s numa tela de 144 Hz). Atrasado mais de um
/// período, o tique é agora, sem rajada para tirar o atraso.
pub fn proximo_tique(agora: u64, periodo: u64, fase: Option<u64>, ultimo: u64) -> u64 {
    let p = periodo.max(1) as i64;
    let mut alvo = if ultimo > 0 { ultimo as i64 + p } else { agora as i64 };
    if alvo + p <= agora as i64 {
        alvo = agora as i64;
    }
    // Um quadro do compositor de até um segundo atrás.
    let Some(f) = fase.filter(|f| *f <= agora && agora - *f < 1_000_000_000) else { return alvo as u64 };
    // Quanto falta (ou sobra) até o ponto da grade mais perto: de −p/2 a p/2.
    let resto = (alvo - f as i64).rem_euclid(p);
    let ate_a_grade = if resto > p / 2 { p - resto } else { -resto };
    (alvo + ate_a_grade.clamp(-p / 8, p / 8)) as u64
}

/// O nível do ritmo (ver o começo do módulo).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nivel {
    /// O vblank da placa, pela `WPEScreen` do WPE.
    Placa,
    /// A thread no ritmo do compositor.
    Compositor,
    /// Sem observador: o temporizador de 60 Hz do WebKit.
    Temporizador,
}

/// Qual nível tentar. `pedido`: `JANGADA_WPE_RITMO` ("temporizador", "compositor" ou
/// nada); `mhz`: a frequência anunciada (0: desconhecida); `fisico`: o compositor disse o
/// tamanho físico da tela (sem ele o WPE não acha a saída da placa).
pub fn nivel(pedido: Option<&str>, mhz: i32, fisico: bool) -> Nivel {
    match pedido {
        Some("temporizador") => Nivel::Temporizador,
        Some("compositor") if mhz > 0 => Nivel::Compositor,
        Some("compositor") => Nivel::Temporizador,
        _ if fisico => Nivel::Placa,
        _ if mhz > 0 => Nivel::Compositor,
        _ => Nivel::Temporizador,
    }
}

/// O estado da thread de um observador.
#[derive(Default)]
struct Estado {
    /// O motor quer tiques (`start`); sem isso a thread espera.
    ativo: bool,
    /// O observador está sendo destruído: a thread sai.
    fim: bool,
}

#[derive(Default)]
struct Controle {
    estado: Mutex<Estado>,
    acordar: Condvar,
}

/// O observador para a thread (o C a chama de qualquer thread, como o do DRM do WPE).
struct Ponteiro(*mut ffi::WPEScreenSyncObserver);
// SAFETY: o objeto vive até o `dispose`, que espera a thread sair antes de soltá-lo.
unsafe impl Send for Ponteiro {}

mod imp {
    use super::*;
    use std::cell::{Cell, OnceCell};

    #[derive(Default)]
    pub struct GloveSyncObserver {
        pub(super) controle: Arc<Controle>,
        pub(super) thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GloveSyncObserver {
        const NAME: &'static str = "JangadaGloveSyncObserver";
        type Type = super::GloveSyncObserver;
        type ParentType = wpe_platform::ScreenSyncObserver;

        fn class_init(klass: &mut Self::Class) {
            // SAFETY: a classe desta subclasse começa pela `WPEScreenSyncObserverClass`; o
            // `sync` fica o da base (chama os callbacks que o motor pôs).
            unsafe {
                let k = &mut *(klass as *mut Self::Class as *mut ffi::WPEScreenSyncObserverClass);
                k.start = Some(ligar);
                k.stop = Some(desligar);
            }
        }
    }

    impl ObjectImpl for GloveSyncObserver {
        fn dispose(&self) {
            {
                let mut e = self.controle.estado.lock().unwrap_or_else(|e| e.into_inner());
                e.fim = true;
                e.ativo = false;
            }
            self.controle.acordar.notify_all();
            if let Some(t) = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = t.join();
            }
        }
    }

    /// A tela da janela, para o motor.
    #[derive(Default)]
    pub struct GloveScreen {
        /// O observador escolhido na primeira consulta (`None`: o temporizador do WebKit).
        pub(super) observador: OnceCell<Option<wpe_platform::ScreenSyncObserver>>,
        /// A frequência que o compositor anunciou (mHz; 0: ainda não disse).
        pub(super) mhz: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for GloveScreen {
        const NAME: &'static str = "JangadaGloveScreen";
        type Type = super::GloveScreen;
        type ParentType = wpe_platform::Screen;

        fn class_init(klass: &mut Self::Class) {
            // SAFETY: como no observador, com a `WPEScreenClass`.
            unsafe {
                let k = &mut *(klass as *mut Self::Class as *mut ffi::WPEScreenClass);
                k.get_sync_observer = Some(observador_da_tela);
            }
        }
    }

    impl ObjectImpl for GloveScreen {}

    /// `WPEScreenSyncObserverClass::start`: o motor quer tiques.
    unsafe extern "C" fn ligar(o: *mut ffi::WPEScreenSyncObserver) {
        // SAFETY: o motor só chama isto com o próprio observador.
        let obj: Borrowed<wpe_platform::ScreenSyncObserver> = unsafe { from_glib_borrow(o) };
        let Some(obs) = obj.downcast_ref::<super::GloveSyncObserver>() else { return };
        obs.imp().ligar(o);
    }

    /// `WPEScreenSyncObserverClass::stop`: o motor não quer mais tiques (a página parou de
    /// animar); a thread espera até o próximo `start`.
    unsafe extern "C" fn desligar(o: *mut ffi::WPEScreenSyncObserver) {
        // SAFETY: como em `ligar`.
        let obj: Borrowed<wpe_platform::ScreenSyncObserver> = unsafe { from_glib_borrow(o) };
        let Some(obs) = obj.downcast_ref::<super::GloveSyncObserver>() else { return };
        obs.imp().controle.estado.lock().unwrap_or_else(|e| e.into_inner()).ativo = false;
        if crate::plataforma::depurar() {
            eprintln!("jangada: ritmo: observador desligado (a página parou de animar)");
        }
    }

    impl GloveSyncObserver {
        fn ligar(&self, o: *mut ffi::WPEScreenSyncObserver) {
            {
                let mut e = self.controle.estado.lock().unwrap_or_else(|e| e.into_inner());
                if e.fim {
                    return;
                }
                e.ativo = true;
            }
            self.controle.acordar.notify_all();
            if crate::plataforma::depurar() {
                eprintln!("jangada: ritmo: observador ligado ({:.2} Hz, na fase do compositor)", 1e9 / PERIODO_NS.load(Ordering::Relaxed) as f64);
            }
            let mut t = self.thread.lock().unwrap_or_else(|e| e.into_inner());
            if t.is_none() {
                let controle = self.controle.clone();
                let p = Ponteiro(o);
                let contar = crate::plataforma::depurar_quadros();
                *t = std::thread::Builder::new().name("jangada-ritmo".into()).spawn(move || girar(controle, p, contar)).ok();
            }
        }
    }

    /// `WPEScreenClass::get_sync_observer` (transfer none: a tela fica com ele).
    unsafe extern "C" fn observador_da_tela(s: *mut ffi::WPEScreen) -> *mut ffi::WPEScreenSyncObserver {
        // SAFETY: o motor só chama isto com a própria tela.
        let obj: Borrowed<wpe_platform::Screen> = unsafe { from_glib_borrow(s) };
        let Some(tela) = obj.downcast_ref::<super::GloveScreen>() else { return std::ptr::null_mut() };
        let o = tela.imp().observador.get_or_init(|| tela.escolher());
        match o {
            Some(o) => o.to_glib_none().0,
            None => std::ptr::null_mut(),
        }
    }

    /// O observador da `WPEScreen` do WPE (o vblank da placa), ou nenhum.
    pub(super) fn da_placa(tela: &super::GloveScreen) -> Option<wpe_platform::ScreenSyncObserver> {
        // SAFETY: a classe-mãe é a `WPEScreenClass`; o `get_sync_observer` dela devolve o
        // observador que a tela guarda (transfer none).
        unsafe {
            let mae = GloveScreen::type_data().as_ref().parent_class() as *const ffi::WPEScreenClass;
            let f = (*mae).get_sync_observer?;
            let o = f(tela.upcast_ref::<wpe_platform::Screen>().to_glib_none().0);
            (!o.is_null()).then(|| glib::translate::from_glib_none(o))
        }
    }
}

/// A thread de um observador: um tique por período, na fase do compositor, enquanto o
/// motor quiser.
fn girar(controle: Arc<Controle>, o: Ponteiro, contar: bool) {
    let mut ultimo = 0u64;
    let (mut tiques, mut desde) = (0u32, Instant::now());
    loop {
        {
            let mut e = controle.estado.lock().unwrap_or_else(|e| e.into_inner());
            while !e.ativo && !e.fim {
                e = controle.acordar.wait(e).unwrap_or_else(|e| e.into_inner());
                ultimo = 0;
            }
            if e.fim {
                return;
            }
        }
        let periodo = PERIODO_NS.load(Ordering::Relaxed);
        let fase = Some(FASE_NS.load(Ordering::Relaxed)).filter(|f| *f > 0);
        let agora = relogio();
        let alvo = proximo_tique(agora, periodo, fase, ultimo);
        // Dorme até o tique, mas acorda logo se o motor desligar ou o observador sair.
        {
            let e = controle.estado.lock().unwrap_or_else(|e| e.into_inner());
            let espera = Duration::from_nanos(alvo.saturating_sub(relogio()));
            let (e, _) = controle.acordar.wait_timeout_while(e, espera, |e| e.ativo && !e.fim).unwrap_or_else(|e| e.into_inner());
            if e.fim {
                return;
            }
            if !e.ativo {
                continue;
            }
        }
        ultimo = alvo;
        // SAFETY: o objeto vive até o `dispose`, que espera esta thread; o `sync` da base
        // chama os callbacks do motor (feitos para rodar fora da thread principal).
        unsafe {
            let k = (*(o.0 as *mut glib::gobject_ffi::GTypeInstance)).g_class as *const ffi::WPEScreenSyncObserverClass;
            if let Some(sync) = (*k).sync {
                sync(o.0);
            }
        }
        if contar {
            tiques += 1;
            if desde.elapsed() >= Duration::from_secs(1) {
                eprintln!("jangada: ritmo: {tiques} tiques/s");
                (tiques, desde) = (0, Instant::now());
            }
        }
    }
}

// A crate não traz a subclasse destas duas classes do WPE: as vfuncs vão pelo `class_init`
// de cada uma (com a `ffi`), e o resto é o do `GObject`.
// SAFETY: as duas são `GObject`s deriváveis do WPE; as subclasses só mexem nas vfuncs
// delas no `class_init`, depois do da classe-mãe.
unsafe impl IsSubclassable<imp::GloveSyncObserver> for wpe_platform::ScreenSyncObserver {}
unsafe impl IsSubclassable<imp::GloveScreen> for wpe_platform::Screen {}

glib::wrapper! {
    /// Avisa o motor no ritmo do compositor (o nível 2).
    pub struct GloveSyncObserver(ObjectSubclass<imp::GloveSyncObserver>) @extends wpe_platform::ScreenSyncObserver;
}

glib::wrapper! {
    /// A tela da janela, como o compositor a anuncia.
    pub struct GloveScreen(ObjectSubclass<imp::GloveScreen>) @extends wpe_platform::Screen;
}

impl Default for GloveScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl GloveScreen {
    /// A tela de antes de o compositor dizer a dele: 60 Hz, escala 1.
    pub fn new() -> Self {
        let t: Self = glib::Object::builder().property("id", 1u32).build();
        t.set_refresh_rate(HZ_PADRAO);
        t.set_scale(1.0);
        t
    }

    /// O que o compositor anunciou para a tela da janela (`Ui::screen`). Devolve se mudou.
    pub fn atualizar(&self, info: &glove_ui::ScreenInfo) -> bool {
        let antes = (self.x(), self.y(), self.width(), self.height(), self.physical_width(), self.physical_height(), self.scale(), self.imp().mhz.get());
        let agora = (info.position.0, info.position.1, info.size.0, info.size.1, info.physical_mm.0, info.physical_mm.1, info.scale as f64, info.refresh_mhz);
        if antes == agora {
            return false;
        }
        self.set_position(info.position.0, info.position.1);
        self.set_size(info.size.0, info.size.1);
        self.set_physical_size(info.physical_mm.0, info.physical_mm.1);
        self.set_scale(info.scale as f64);
        self.imp().mhz.set(info.refresh_mhz);
        if info.refresh_mhz > 0 {
            self.set_refresh_rate(info.refresh_mhz);
        }
        PERIODO_NS.store(periodo_ns(info.refresh_mhz), Ordering::Relaxed);
        if crate::plataforma::depurar() {
            eprintln!(
                "jangada: tela do motor: {} ({}x{} pt, {}x{} mm, escala {}, {:.3} Hz)",
                info.name.as_deref().unwrap_or("?"),
                info.size.0,
                info.size.1,
                info.physical_mm.0,
                info.physical_mm.1,
                info.scale,
                info.refresh_mhz as f64 / 1000.0
            );
        }
        true
    }

    /// O observador desta tela, pelo nível (na primeira vez que o motor pede).
    fn escolher(&self) -> Option<wpe_platform::ScreenSyncObserver> {
        let pedido = std::env::var("JANGADA_WPE_RITMO").ok();
        // Antes de o compositor dizer a frequência dele, 60 Hz: a thread lê o período a cada
        // tique e passa para o dele quando ele disser (`atualizar`).
        let mhz = match self.imp().mhz.get() {
            0 => HZ_PADRAO,
            m => m,
        };
        let fisico = self.physical_width() > 0 && self.physical_height() > 0;
        let mut n = nivel(pedido.as_deref(), mhz, fisico);
        let mut o = None;
        if n == Nivel::Placa {
            o = imp::da_placa(self);
            if o.is_none() {
                if crate::plataforma::depurar() {
                    eprintln!("jangada: ritmo: o vblank da placa não está disponível (sem saída da placa com {}x{} mm, ou a placa não deixa esperá-lo)", self.physical_width(), self.physical_height());
                }
                n = Nivel::Compositor;
            }
        }
        if n == Nivel::Compositor {
            o = Some(GloveSyncObserver::new().upcast());
        }
        if crate::plataforma::depurar() {
            let qual = match n {
                Nivel::Placa => "o vblank da placa (DRM)".to_string(),
                Nivel::Compositor if self.imp().mhz.get() == 0 => "o do compositor (60 Hz até ele dizer a frequência da tela)".to_string(),
                Nivel::Compositor => format!("o do compositor ({:.3} Hz)", mhz as f64 / 1000.0),
                Nivel::Temporizador => "o temporizador de 60 Hz do WebKit (sem observador)".to_string(),
            };
            eprintln!("jangada: ritmo dos quadros: {qual}");
        }
        o
    }
}

impl Default for GloveSyncObserver {
    fn default() -> Self {
        Self::new()
    }
}

impl GloveSyncObserver {
    pub fn new() -> Self {
        glib::Object::new()
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use wpe_platform::ScreenSyncObserverExt;

    const P: u64 = 16_666_666;

    #[test]
    fn periodo_pela_frequencia() {
        assert_eq!(periodo_ns(60_000), P);
        assert_eq!(periodo_ns(144_000), 6_944_444);
        // Sem frequência (um compositor que não diz): 60 Hz.
        assert_eq!(periodo_ns(0), P);
        assert_eq!(periodo_ns(-5), P);
    }

    #[test]
    fn tiques_na_fase_do_compositor() {
        let f = 1_000_000;
        // Sem quadro do compositor: um período depois do último tique; o primeiro é agora.
        assert_eq!(proximo_tique(100 + P / 3, P, None, 100), 100 + P);
        assert_eq!(proximo_tique(500, P, None, 0), 500);
        // Perto da grade: encaixa nela.
        let ultimo = f + 3 * P + 1_000;
        assert_eq!(proximo_tique(ultimo + 10, P, Some(f), ultimo), f + 4 * P);
        // Longe dela: anda no máximo 1/8 de período por tique, para o lado mais perto.
        let ultimo = f + 3 * P + P / 3;
        assert_eq!(proximo_tique(ultimo + 10, P, Some(f), ultimo), ultimo + P - P / 8);
        let ultimo = f + 3 * P - P / 3;
        assert_eq!(proximo_tique(ultimo + 10, P, Some(f), ultimo), ultimo + P + P / 8);
        // Uma simulação: um compositor a 60 Hz cujo quadro chega à Jangada de 1 a 9 ms depois
        // da grade dele. Em 3 s, 180 tiques (mais o primeiro), cada um entre 7/8 e 9/8 de
        // período depois do anterior, e no fim colados na grade (a menos do atraso médio).
        let grade = 3_000_000;
        let (mut t, mut ultimo, mut n, mut fase) = (1u64, 0u64, 0u64, None);
        while t < 3_000_000_000 {
            let prox = proximo_tique(t, P, fase, ultimo);
            if ultimo > 0 {
                assert!((P * 7 / 8..=P * 9 / 8 + 1).contains(&(prox - ultimo)), "intervalo {}", prox - ultimo);
            }
            t = prox;
            ultimo = prox;
            n += 1;
            let atraso = 1_000_000 + (n % 9) * 1_000_000;
            fase = t.checked_sub(grade).map(|d| grade + d / P * P + atraso).filter(|f| *f <= t);
        }
        assert!((180..=182).contains(&n), "{n} tiques");
        let longe = ((ultimo - grade) % P).min(P - (ultimo - grade) % P);
        assert!(longe < 10_000_000, "a {longe} ns da grade");
        // Um quadro do compositor velho (mais de 1 s) não vale.
        assert_eq!(proximo_tique(5_000_000_000, P, Some(1), 4_990_000_000), 4_990_000_000 + P);
        // Muito atrasado (a thread dormiu): o tique é agora (puxado para a grade), e o
        // seguinte um período depois, sem rajada.
        let agora = f + 10 * P + 5;
        let t1 = proximo_tique(agora, P, Some(f), f + P);
        assert_eq!(t1, f + 10 * P);
        assert_eq!(proximo_tique(agora + 10, P, Some(f), t1), f + 11 * P);
    }

    #[test]
    fn fase_pela_hora_do_compositor() {
        // O compositor marca 1000 ms; o relógio da Jangada está 5 s à frente do dele, e o
        // `frame` chega de 0,2 a 6 ms depois: a fase é a hora dele, no relógio da Jangada.
        let base = 5_000_000_000i64;
        let mut desl = i64::MAX;
        let mut fase = 0;
        for (i, atraso) in [3_000_000, 200_000, 6_000_000, 1_000_000].into_iter().enumerate() {
            let ms = 1000 + i as u32 * 7;
            let recebido = (ms as i64 * 1_000_000 + base + atraso) as u64;
            (fase, desl) = fase_do_quadro(recebido, ms, desl);
        }
        // O menor atraso (0,2 ms) vira o deslocamento, mais a deriva dos quadros seguintes.
        assert_eq!(desl, base + 200_000 + 2 * DERIVA_NS);
        assert_eq!(fase as i64, (1000 + 3 * 7) * 1_000_000 + desl);
        // A fase nunca fica depois da chegada.
        let (f, _) = fase_do_quadro(1_000, 5, i64::MIN / 2);
        assert!(f <= 1_000);
    }

    #[test]
    fn o_relogio_do_compositor_da_a_volta() {
        // 49,7 dias de máquina ligada: os milissegundos do compositor (32 bits) voltam a 0.
        let antes_ms = u32::MAX - 20;
        let recebido = 10_000_000_000u64;
        let (_, desl) = fase_do_quadro(recebido, antes_ms, i64::MAX);
        // 30 ms depois, o compositor marca 9 ms: o deslocamento recomeça, e a fase fica na
        // hora do quadro (1 ms antes da chegada), não 49 dias atrás.
        let chegou = recebido + 30_000_000;
        let (fase, novo) = fase_do_quadro(chegou, 9, desl);
        assert_ne!(novo, desl);
        assert_eq!(fase, chegou);
        let (fase, _) = fase_do_quadro(chegou + 16_000_000, 24, novo);
        assert!(chegou + 16_000_000 - fase < 2_000_000, "fase a {} ns da chegada", chegou + 16_000_000 - fase);
        // Um `frame` atrasado (meio segundo, a janela ocupada) não recomeça nada.
        let (_, d) = fase_do_quadro(recebido + 500_000_000, antes_ms, desl);
        assert_eq!(d, desl + DERIVA_NS);
    }

    #[test]
    fn niveis_e_recuo() {
        assert_eq!(nivel(None, 60_000, true), Nivel::Placa);
        assert_eq!(nivel(None, 60_000, false), Nivel::Compositor);
        assert_eq!(nivel(None, 0, false), Nivel::Temporizador);
        assert_eq!(nivel(Some("temporizador"), 144_000, true), Nivel::Temporizador);
        assert_eq!(nivel(Some("compositor"), 144_000, true), Nivel::Compositor);
        assert_eq!(nivel(Some("compositor"), 0, true), Nivel::Temporizador);
    }

    #[test]
    fn observador_liga_avisa_desliga_e_sai() {
        let o = GloveSyncObserver::new();
        let n = Arc::new(AtomicUsize::new(0));
        let n2 = n.clone();
        // O primeiro callback liga a thread (`start`).
        let id = o.add_callback(move |_| {
            n2.fetch_add(1, Ordering::Relaxed);
        });
        std::thread::sleep(Duration::from_millis(200));
        let ligado = n.load(Ordering::Relaxed);
        // 200 ms a 60 Hz: uns 12 tiques.
        assert!((6..=20).contains(&ligado), "{ligado} tiques");
        // Sem callback (`stop`): para de avisar.
        o.remove_callback(id);
        std::thread::sleep(Duration::from_millis(40));
        let parado = n.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(n.load(Ordering::Relaxed), parado);
        // Soltar o observador espera a thread sair (o `dispose`).
        let thread_viva = o.imp().thread.lock().unwrap().is_some();
        assert!(thread_viva);
        drop(o);
    }

    #[test]
    fn tela_com_observador_do_compositor() {
        let t = GloveScreen::new();
        let info = glove_ui::ScreenInfo { id: 15, name: Some("glove-0".into()), position: (0, 0), size: (1280, 800), physical_mm: (0, 0), scale: 1, refresh_mhz: 59_999 };
        assert!(t.atualizar(&info));
        assert!(!t.atualizar(&info));
        assert_eq!((t.width(), t.height(), t.refresh_rate()), (1280, 800, 59_999));
        // Sem tamanho físico, o nível do compositor; o mesmo observador nas consultas seguintes.
        let a = t.sync_observer().expect("observador");
        assert!(a.is::<GloveSyncObserver>());
        assert_eq!(t.sync_observer().as_ref(), Some(&a));
    }
}
