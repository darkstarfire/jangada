//! Um PDF a partir de imagens da página (o WPE não tem `PrintOperation`): as linhas da
//! página, na largura da folha, viram folhas A4; cada folha é uma imagem RGB comprimida
//! (`FlateDecode`). O texto não fica selecionável no PDF, mas a impressão e o arquivo
//! saem com a página como ela aparece.
//!
//! O [`Montador`] recebe a página em faixas (a captura do documento inteiro numa só, ou
//! uma captura por tela numa página longa) e fecha cada folha assim que ela enche: na
//! memória fica só a folha em andamento e o PDF já comprimido, nunca a página inteira.

/// A folha A4 em pontos do PDF (1/72 de polegada) e a margem.
const FOLHA: (f64, f64) = (595.0, 842.0);
const MARGEM: f64 = 24.0;

/// O PDF de uma imagem ARGB32 pré-multiplicada (B, G, R, A na memória, como o WebKit
/// entrega), `largura`×`altura` pixels com `linha` bytes por linha. A transparência vira
/// branco (o papel).
pub fn de_imagem(dados: &[u8], largura: usize, altura: usize, linha: usize) -> Vec<u8> {
    let mut m = Montador::novo(largura);
    m.faixa(dados, largura, linha, 0, altura);
    m.terminar()
}

/// Monta o PDF folha a folha, a partir de faixas de linhas da página.
pub struct Montador {
    largura: usize,
    /// Pontos do PDF por pixel: a página ocupa a largura útil da folha.
    escala: f64,
    /// Linhas da página que cabem numa folha.
    por_folha: usize,
    /// As linhas (RGB) da folha em andamento.
    rgb: Vec<u8>,
    pdf: Pdf,
    /// Os números dos objetos das folhas prontas.
    folhas: Vec<usize>,
    /// O próximo número de objeto livre (1 e 2 ficam para o catálogo e a árvore).
    proximo: usize,
}

impl Montador {
    /// Uma página de `largura` pixels.
    pub fn novo(largura: usize) -> Montador {
        let largura = largura.max(1);
        let util = (FOLHA.0 - 2.0 * MARGEM, FOLHA.1 - 2.0 * MARGEM);
        let escala = util.0 / largura as f64;
        let por_folha = ((util.1 / escala).floor() as usize).max(1);
        let mut pdf = Pdf::default();
        pdf.bytes.extend_from_slice(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n");
        Montador { largura, escala, por_folha, rgb: Vec::with_capacity(largura * por_folha * 3), pdf, folhas: Vec::new(), proximo: 3 }
    }

    /// Acrescenta as linhas `y0..y1` de uma imagem ARGB32 pré-multiplicada de
    /// `largura_img` pixels e `linha` bytes por linha. Uma imagem mais estreita que a página
    /// é completada com branco; uma mais larga, cortada.
    pub fn faixa(&mut self, dados: &[u8], largura_img: usize, linha: usize, y0: usize, y1: usize) {
        for y in y0..y1 {
            let l = dados.get(y * linha..y * linha + largura_img.min(self.largura) * 4);
            for x in 0..self.largura {
                let px = l.and_then(|l| l.get(x * 4..x * 4 + 4)).unwrap_or(&[255, 255, 255, 255]);
                // Pré-multiplicado: sobre o branco, cada canal ganha o que falta de alfa.
                let fundo = 255 - px[3];
                self.rgb.extend_from_slice(&[px[2].saturating_add(fundo), px[1].saturating_add(fundo), px[0].saturating_add(fundo)]);
            }
            if self.rgb.len() >= self.largura * self.por_folha * 3 {
                self.folha();
            }
        }
    }

    /// Fecha a folha em andamento (se tiver alguma linha).
    fn folha(&mut self) {
        let h = self.rgb.len() / (self.largura * 3);
        if h == 0 {
            return;
        }
        let (pagina, conteudo, imagem) = (self.proximo, self.proximo + 1, self.proximo + 2);
        self.proximo += 3;
        let (lw, lh) = (FOLHA.0 - 2.0 * MARGEM, h as f64 * self.escala);
        self.pdf.objeto(
            pagina,
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /XObject << /Im0 {imagem} 0 R >> >> /Contents {conteudo} 0 R >>", FOLHA.0, FOLHA.1).into_bytes(),
        );
        let desenho = format!("q {lw:.3} 0 0 {lh:.3} {MARGEM:.3} {:.3} cm /Im0 Do Q", FOLHA.1 - MARGEM - lh);
        self.pdf.fluxo(conteudo, String::new(), desenho.as_bytes());
        let comprimido = miniz_oxide::deflate::compress_to_vec_zlib(&self.rgb, 6);
        self.pdf.fluxo(imagem, format!("/Type /XObject /Subtype /Image /Width {} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode", self.largura), &comprimido);
        self.folhas.push(pagina);
        self.rgb.clear();
    }

    /// Quantas folhas já estão prontas.
    #[cfg(test)]
    pub fn folhas(&self) -> usize {
        self.folhas.len()
    }

    /// O arquivo PDF (pelo menos uma folha, branca se nada chegou).
    pub fn terminar(mut self) -> Vec<u8> {
        self.folha();
        if self.folhas.is_empty() {
            self.rgb.resize(self.largura * 3, 255);
            self.folha();
        }
        self.pdf.objeto(1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
        let kids: Vec<String> = self.folhas.iter().map(|n| format!("{n} 0 R")).collect();
        self.pdf.objeto(2, format!("<< /Type /Pages /Count {} /Kids [{}] >>", self.folhas.len(), kids.join(" ")).into_bytes());
        self.pdf.fechar(1)
    }
}

/// O arquivo sendo montado: os bytes e onde começa cada objeto (para a tabela `xref`).
#[derive(Default)]
struct Pdf {
    bytes: Vec<u8>,
    posicoes: Vec<(usize, usize)>,
}

impl Pdf {
    fn objeto(&mut self, n: usize, corpo: Vec<u8>) {
        self.posicoes.push((n, self.bytes.len()));
        self.bytes.extend_from_slice(format!("{n} 0 obj\n").as_bytes());
        self.bytes.extend_from_slice(&corpo);
        self.bytes.extend_from_slice(b"\nendobj\n");
    }

    fn fluxo(&mut self, n: usize, dicionario: String, dados: &[u8]) {
        let mut corpo = format!("<< {dicionario} /Length {} >>\nstream\n", dados.len()).into_bytes();
        corpo.extend_from_slice(dados);
        corpo.extend_from_slice(b"\nendstream");
        self.objeto(n, corpo);
    }

    fn fechar(mut self, raiz: usize) -> Vec<u8> {
        self.posicoes.sort();
        let total = self.posicoes.len() + 1;
        let xref = self.bytes.len();
        let mut t = format!("xref\n0 {total}\n0000000000 65535 f \n");
        for (_, p) in &self.posicoes {
            t.push_str(&format!("{p:010} 00000 n \n"));
        }
        t.push_str(&format!("trailer\n<< /Size {total} /Root {raiz} 0 R >>\nstartxref\n{xref}\n%%EOF\n"));
        self.bytes.extend_from_slice(t.as_bytes());
        self.bytes
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn uma_pagina_curta_vira_uma_folha() {
        let (w, h) = (100, 50);
        let dados = vec![255u8; w * h * 4];
        let pdf = de_imagem(&dados, w, h, w * 4);
        let texto = String::from_utf8_lossy(&pdf);
        assert!(texto.starts_with("%PDF-1.4"));
        assert!(texto.contains("/Count 1 "));
        assert!(texto.trim_end().ends_with("%%EOF"));
    }

    #[test]
    fn uma_pagina_longa_vira_varias_folhas() {
        // 547 pt de largura útil para 547 px: 1 pt por pixel, 794 linhas por folha.
        let (w, h) = (547, 2000);
        let dados = vec![0u8; w * h * 4];
        let pdf = de_imagem(&dados, w, h, w * 4);
        assert!(String::from_utf8_lossy(&pdf).contains("/Count 3 "));
    }

    #[test]
    fn transparente_vira_branco() {
        // Um pixel transparente (pré-multiplicado: tudo zero) e um vermelho opaco.
        let dados = [0, 0, 0, 0, 0, 0, 255, 255];
        let mut m = Montador::novo(2);
        m.faixa(&dados, 2, 8, 0, 1);
        assert_eq!(m.rgb, vec![255, 255, 255, 255, 0, 0]);
    }

    #[test]
    fn faixas_dao_as_mesmas_folhas_que_a_imagem_inteira() {
        // A página em três faixas de tamanhos diferentes (como as capturas por tela) dá o
        // mesmo número de folhas que a imagem inteira, e cada folha fecha assim que enche.
        let (w, h) = (547, 2000);
        let dados = vec![0u8; w * h * 4];
        let mut m = Montador::novo(w);
        m.faixa(&dados, w, w * 4, 0, 700);
        assert_eq!(m.folhas(), 0);
        m.faixa(&dados, w, w * 4, 700, 1500);
        assert_eq!(m.folhas(), 1);
        m.faixa(&dados, w, w * 4, 1500, h);
        let pdf = m.terminar();
        assert!(String::from_utf8_lossy(&pdf).contains("/Count 3 "));
        assert_eq!(pdf, de_imagem(&dados, w, h, w * 4));
    }

    #[test]
    fn faixa_estreita_completa_com_branco() {
        let mut m = Montador::novo(3);
        m.faixa(&[0, 0, 0, 255], 1, 4, 0, 1);
        assert_eq!(m.rgb, vec![0, 0, 0, 255, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn sem_linhas_sai_uma_folha_branca() {
        assert!(String::from_utf8_lossy(&Montador::novo(10).terminar()).contains("/Count 1 "));
    }

    #[test]
    fn xref_aponta_para_os_objetos() {
        // Nos bytes (a imagem comprimida não é texto).
        let pdf = de_imagem(&[255; 16], 2, 2, 8);
        let achar = |agulha: &[u8], de: usize| pdf[de..].windows(agulha.len()).position(|w| w == agulha).map(|i| i + de);
        let sx = achar(b"startxref\n", 0).unwrap() + b"startxref\n".len();
        let fim = achar(b"\n", sx).unwrap();
        let xref: usize = std::str::from_utf8(&pdf[sx..fim]).unwrap().parse().unwrap();
        assert!(pdf[xref..].starts_with(b"xref"));
        // A primeira entrada em uso (depois de "xref", "0 N" e a livre) é o objeto 1.
        let tabela = std::str::from_utf8(&pdf[xref..sx]).unwrap();
        let pos: usize = tabela.lines().nth(3).unwrap()[..10].parse().unwrap();
        assert!(pdf[pos..].starts_with(b"1 0 obj"));
    }
}
