//! Um PDF a partir da imagem da página inteira (o WPE não tem `PrintOperation`): a página
//! (o `snapshot` do documento todo) em fatias, uma por folha A4, na largura da folha. Cada
//! fatia é uma imagem RGB comprimida (`FlateDecode`). O texto não fica selecionável no PDF,
//! mas a impressão e o arquivo saem com a página como ela aparece.

/// A folha A4 em pontos do PDF (1/72 de polegada) e a margem.
const FOLHA: (f64, f64) = (595.0, 842.0);
const MARGEM: f64 = 24.0;

/// O PDF de uma imagem ARGB32 pré-multiplicada (B, G, R, A na memória, como o WebKit
/// entrega), `largura`×`altura` pixels com `linha` bytes por linha. A transparência vira
/// branco (o papel).
pub fn de_imagem(dados: &[u8], largura: usize, altura: usize, linha: usize) -> Vec<u8> {
    let largura = largura.max(1);
    let util = (FOLHA.0 - 2.0 * MARGEM, FOLHA.1 - 2.0 * MARGEM);
    // Pontos por pixel: a página ocupa a largura útil da folha.
    let escala = util.0 / largura as f64;
    let por_folha = ((util.1 / escala).floor() as usize).max(1);
    let folhas: Vec<(usize, usize)> = (0..altura.max(1)).step_by(por_folha).map(|y0| (y0, (y0 + por_folha).min(altura.max(1)))).collect();

    let mut pdf = Pdf::default();
    pdf.bytes.extend_from_slice(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n");
    // 1: o catálogo; 2: a árvore das páginas; depois, por folha: a página, o conteúdo e a
    // imagem.
    let paginas: Vec<usize> = (0..folhas.len()).map(|i| 3 + 3 * i).collect();
    pdf.objeto(1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let kids: Vec<String> = paginas.iter().map(|n| format!("{n} 0 R")).collect();
    pdf.objeto(2, format!("<< /Type /Pages /Count {} /Kids [{}] >>", folhas.len(), kids.join(" ")).into_bytes());
    for (i, &(y0, y1)) in folhas.iter().enumerate() {
        let (pagina, conteudo, imagem) = (paginas[i], paginas[i] + 1, paginas[i] + 2);
        let h = y1 - y0;
        let (lw, lh) = (util.0, h as f64 * escala);
        pdf.objeto(
            pagina,
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /XObject << /Im0 {imagem} 0 R >> >> /Contents {conteudo} 0 R >>", FOLHA.0, FOLHA.1).into_bytes(),
        );
        let desenho = format!("q {lw:.3} 0 0 {lh:.3} {MARGEM:.3} {:.3} cm /Im0 Do Q", FOLHA.1 - MARGEM - lh);
        pdf.fluxo(conteudo, String::new(), desenho.as_bytes());
        let rgb = fatia_rgb(dados, largura, y0, y1, linha);
        let comprimido = miniz_oxide::deflate::compress_to_vec_zlib(&rgb, 6);
        pdf.fluxo(imagem, format!("/Type /XObject /Subtype /Image /Width {largura} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode"), &comprimido);
    }
    pdf.fechar(1)
}

/// As linhas `y0..y1` da imagem em RGB sobre branco.
fn fatia_rgb(dados: &[u8], largura: usize, y0: usize, y1: usize, linha: usize) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(largura * (y1 - y0) * 3);
    for y in y0..y1 {
        let l = dados.get(y * linha..y * linha + largura * 4);
        for x in 0..largura {
            let px = l.map(|l| &l[x * 4..x * 4 + 4]).unwrap_or(&[255, 255, 255, 255]);
            // Pré-multiplicado: sobre o branco, cada canal ganha o que falta de alfa.
            let fundo = 255 - px[3];
            rgb.extend_from_slice(&[px[2].saturating_add(fundo), px[1].saturating_add(fundo), px[0].saturating_add(fundo)]);
        }
    }
    rgb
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
        assert_eq!(fatia_rgb(&dados, 2, 0, 1, 8), vec![255, 255, 255, 255, 0, 0]);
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
