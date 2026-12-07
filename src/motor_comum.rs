//! A fronteira entre o núcleo da Jangada e o motor web. Nada aqui depende do WebKitGTK,
//! do WPE nem do GTK: é o que os dois motores entregam do mesmo jeito.
//!
//! - `motor.rs` (feature `motor-gtk`, o padrão): o WebKitGTK 6.0; reexporta os tipos daqui
//!   e implementa [`PaginaWeb`] para `webkit6::WebView`.
//! - `wpe/` (feature `motor-wpe`, binário `jangada-wpe`): o WPE WebKit com a plataforma da
//!   Jangada (a página entra na janela Wayland do glove-ui, sem GTK); implementa [`PaginaWeb`]
//!   para `wpe_webkit::WebView`.
//!
//! O núcleo (a janela, as abas) passa a falar com a página só pelo [`PaginaWeb`], aos poucos:
//! cada chamada direta a `p.view.*` trocada por uma daqui compila com os dois motores.
//! Veja `docs/PORTE-WPE.md`.

// Os dois binários usam partes diferentes do contrato enquanto o porte anda.
#![allow(dead_code)]

/// Como a Jangada se apresenta aos sites: o Safari no Linux, na versão de agora (o
/// motor é o mesmo: os sites que conferem a versão do navegador aceitam).
pub const AGENTE: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.1 Safari/605.1.15";

/// O tipo de um diálogo do JavaScript à espera da pessoa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dialogo {
    /// alert(): só OK.
    Alerta,
    /// confirm(): Cancelar ou OK.
    Confirma,
    /// prompt(): um texto (o que a página sugere vem aqui), Cancelar ou OK.
    Pergunta(String),
}

/// O que o botão direito pegou na página.
#[derive(Clone, Debug, Default)]
pub struct Contexto {
    pub x: i32,
    pub y: i32,
    pub link: String,
    pub selection: String,
    /// O motor diz que há texto escolhido, mesmo quando o script não o lê (um iframe de
    /// outro site): Copiar aparece e copia pelo motor.
    pub tem_selecao: bool,
    pub editable: bool,
    pub image: String,
}

/// O que a janela precisa mostrar de uma página (escrito pelos sinais do motor). O motor
/// GTK ainda guarda isto dentro da `Pagina` dele; o WPE já usa esta estrutura.
#[derive(Clone, Debug, Default)]
pub struct Estado {
    pub titulo: String,
    pub endereco: String,
    pub carregando: bool,
    pub progresso: f64,
    pub voltar: bool,
    pub avancar: bool,
    /// Um site não abriu: (endereço, motivo).
    pub erro: Option<(String, String)>,
    /// Sobe a cada mudança (a janela redesenha quando muda).
    pub versao: u64,
}

impl Estado {
    pub fn mudou(&mut self) {
        self.versao = self.versao.wrapping_add(1);
    }
}

/// O que o núcleo pede a uma página, igual nos dois motores. Os nomes são os da Jangada
/// (e não os do WebKit) para não se confundirem com os métodos da própria `WebView`.
pub trait PaginaWeb {
    fn carregar(&self, url: &str);
    fn recarregar(&self);
    /// Recarrega sem o cache (Ctrl+Shift+R).
    fn recarregar_tudo(&self);
    fn parar(&self);
    fn voltar(&self);
    fn avancar(&self);
    fn pode_voltar(&self) -> bool;
    fn pode_avancar(&self) -> bool;
    fn carregando(&self) -> bool;
    fn endereco(&self) -> String;
    fn titulo(&self) -> String;
    /// O fator de zoom da página (1.0 = 100%).
    fn zoom(&self) -> f64;
    fn definir_zoom(&self, fator: f64);
    /// Roda um script na página, no mundo isolado `mundo` (ou no da página), sem esperar
    /// a resposta.
    fn executar(&self, js: &str, mundo: Option<&str>);
    /// Mata o processo da página (fechar a aba que não divide o processo com outra).
    fn encerrar(&self);
}

/// A versão do motor (para a janela Sobre).
pub fn versao_texto(maior: u32, menor: u32, micro: u32) -> String {
    format!("{maior}.{menor}.{micro}")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn estado_muda() {
        let mut e = Estado::default();
        e.mudou();
        e.mudou();
        assert_eq!(e.versao, 2);
    }

    #[test]
    fn versao() {
        assert_eq!(versao_texto(2, 54, 3), "2.54.3");
    }
}
