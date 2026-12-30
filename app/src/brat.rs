//! El sticker de `.brat`: letra negra sobre blanco, tan grande como quepa y con
//! las palabras repartidas de lado a lado. Se dibuja aquí, sin nada de afuera.

use egui::epaint::text::{FontDefinitions, Fonts, TextOptions};
use egui::{Color32, FontFamily, FontId};
use image::{Rgba, RgbaImage};
use unicode_segmentation::UnicodeSegmentation;

const LADO: u32 = 512;
/// Se dibuja al doble y se reduce: los bordes quedan suaves.
const DOBLE: f32 = 2.0;
/// Aire hasta el borde.
const MARGEN: f32 = 18.0;
/// Lo que se angosta la letra, que de por sí es más ancha que la de «brat».
const ANGOSTA: f32 = 0.9;
/// En tamaños de letra: entre líneas, entre palabras, el hueco más grande que
/// no se ve raro, lo que sube una mayúscula y lo que baja una «g».
const LINEA: f32 = 0.96;
const ESPACIO: f32 = 0.22;
const HUECO: f32 = 0.8;
const SUBE: f32 = 0.73;
const BAJA: f32 = 0.22;
const ESQUINA: f32 = 28.0;
/// Hasta dónde se achica: con menos no se lee.
const MENOR: u32 = 14;
const MAYOR: u32 = 320;
const LETRAS: usize = 600;
/// Una palabra más larga que esto se parte.
const PALABRA: usize = 24;

/// `None`: no hay nada que dibujar, o no cabe.
pub fn dibuja(texto: &str, letras: FontDefinitions) -> Option<RgbaImage> {
    let recorte: String = texto.graphemes(true).take(LETRAS).collect();
    let palabras: Vec<String> = recorte.split_whitespace().flat_map(|p| p.graphemes(true).collect::<Vec<_>>().chunks(PALABRA).map(|c| c.concat()).collect::<Vec<_>>()).collect();
    if palabras.is_empty() {
        return None;
    }
    let mut letras = letras;
    // La de siempre, aunque la persona haya elegido otra para la ventana.
    let familia = FontFamily::Name("brat".into());
    let cadena = letras.families.get(&FontFamily::Proportional)?.iter().filter(|n| *n != "propia").cloned().collect();
    letras.families.insert(familia.clone(), cadena);
    // Aparte de las letras de la ventana: estas son enormes y se sueltan ya.
    let op = TextOptions { max_texture_side: 4096, color_transfer_function: egui::epaint::FontColorTransferFunction::Off, font_hinting: false, ..Default::default() };
    let mut fuentes = Fonts::new(op, letras);
    let mut f = fuentes.with_pixels_per_point(1.0);
    let id = |t: f32| FontId::new(t, familia.clone());
    // Lo que mide cada palabra con la letra en 1.
    let anchos: Vec<f32> = palabras.iter().map(|p| f.layout_no_wrap(p.clone(), id(64.0), Color32::WHITE).size().x / 64.0 * ANGOSTA).collect();
    let util = LADO as f32 - 2.0 * MARGEN;
    let (em, alto, lineas) = (MENOR..=MAYOR).rev().find_map(|em| {
        let em = em as f32;
        let l = parte(&anchos, util / em)?;
        let alto = em * (SUBE + BAJA + LINEA * (l.len() - 1) as f32);
        (alto <= util).then_some((em, alto, l))
    })?;

    let lado = (LADO as f32 * DOBLE) as u32;
    let mut lienzo = vec![[255.0f32; 3]; (lado * lado) as usize];
    let mut puestas = vec![];
    let arriba = MARGEN + (util - alto) / 2.0 + SUBE * em;
    for (i, l) in lineas.iter().enumerate() {
        let base = arriba + i as f32 * LINEA * em;
        let hueco = if l.len() > 1 { (util - anchos[l.clone()].iter().sum::<f32>() * em) / (l.len() - 1) as f32 } else { 0.0 };
        let mut x = MARGEN;
        for k in l.clone() {
            puestas.push((f.layout_no_wrap(palabras[k].clone(), id(em * DOBLE), Color32::WHITE), x * DOBLE, base * DOBLE));
            x += anchos[k] * em + hueco;
        }
    }
    let atlas = f.image();
    let mut algo = false;
    for (g, x, base) in &puestas {
        for l in g.rows.iter().flat_map(|r| &r.glyphs) {
            let u = &l.uv_rect;
            if u.is_nothing() || u.size.x <= 0.0 || u.size.y <= 0.0 {
                continue;
            }
            algo = true;
            let (x0, y0) = (x + (l.pos.x + u.offset.x) * ANGOSTA, base + u.offset.y);
            let (an, al) = (u.size.x * ANGOSTA, u.size.y);
            for py in y0.floor().max(0.0) as u32..((y0 + al).ceil().max(0.0) as u32).min(lado) {
                for px in x0.floor().max(0.0) as u32..((x0 + an).ceil().max(0.0) as u32).min(lado) {
                    let en = |p: u32, desde: f32, mide: f32, a: u16, b: u16| {
                        let t = (p as f32 + 0.5 - desde) / mide;
                        (0.0..1.0).contains(&t).then(|| usize::from(a) + (t * f32::from(b - a)) as usize)
                    };
                    let (Some(ax), Some(ay)) = (en(px, x0, an, u.min[0], u.max[0]), en(py, y0, al, u.min[1], u.max[1])) else { continue };
                    let c = atlas[(ax, ay)];
                    let queda = 1.0 - f32::from(c.a()) / 255.0;
                    let d = &mut lienzo[(py * lado + px) as usize];
                    // Un emoji trae su color; la letra va en negro.
                    let suyo = if l.is_color { [c.r(), c.g(), c.b()].map(f32::from) } else { [0.0; 3] };
                    for (d, s) in d.iter_mut().zip(suyo) {
                        *d = *d * queda + s;
                    }
                }
            }
        }
    }
    let n = DOBLE as u32;
    algo.then(|| {
        RgbaImage::from_fn(LADO, LADO, |x, y| {
            let mut s = [0.0; 3];
            for (dx, dy) in (0..n).flat_map(|a| (0..n).map(move |b| (a, b))) {
                let c = lienzo[((y * n + dy) * lado + x * n + dx) as usize];
                s.iter_mut().zip(c).for_each(|(s, c)| *s += c);
            }
            let [r, g, b] = s.map(|v| (v / (n * n) as f32).round().clamp(0.0, 255.0) as u8);
            Rgba([r, g, b, esquina(x, y)])
        })
    })
}

/// Cuánto se ve ese punto con las esquinas redondeadas.
fn esquina(x: u32, y: u32) -> u8 {
    let d = |v: u32| (ESQUINA - (v.min(LADO - 1 - v) as f32 + 0.5)).max(0.0);
    ((ESQUINA + 0.5 - d(x).hypot(d(y))).clamp(0.0, 1.0) * 255.0) as u8
}

/// En qué líneas van las palabras: las menos posibles, sin huecos enormes en
/// medio. `None` si alguna palabra no cabe. Todo en tamaños de letra.
fn parte(anchos: &[f32], util: f32) -> Option<Vec<std::ops::Range<usize>>> {
    if anchos.iter().any(|a| *a > util) {
        return None;
    }
    let n = anchos.len();
    // De atrás para adelante: lo que cuesta poner desde la palabra `i`.
    let (mut costo, mut corte) = (vec![usize::MAX; n + 1], vec![n; n]);
    costo[n] = 0;
    for i in (0..n).rev() {
        let mut suma = 0.0;
        for j in i..n {
            let huecos = (j - i) as f32;
            suma += anchos[j];
            if suma + huecos * ESPACIO > util {
                break;
            }
            if huecos > 1.0 && (util - suma) / huecos > HUECO {
                continue;
            }
            // Una palabra corta sola en su línea cuesta un poco más.
            let c = costo[j + 1] + n + 1 + usize::from(j == i && anchos[i] < 1.3);
            if c <= costo[i] {
                (costo[i], corte[i]) = (c, j + 1);
            }
        }
    }
    let (mut v, mut i) = (vec![], 0);
    while i < n {
        v.push(i..corte[i]);
        i = corte[i];
    }
    Some(v)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn letras() -> FontDefinitions {
        let ctx = egui::Context::default();
        crate::tema::pon_fuentes(&ctx, None);
        let _ = ctx.run_ui(Default::default(), |_| {});
        ctx.fonts(|f| f.definitions().clone())
    }

    #[test]
    fn las_palabras_se_reparten() {
        assert_eq!(parte(&[2.0, 1.0], 1.5), None);
        assert_eq!(parte(&[1.0, 1.0, 1.0], 2.4), Some(vec![0..2, 2..3]));
        assert_eq!(parte(&[1.0; 4], 5.0), Some(vec![0..4]));
    }

    #[test]
    fn el_texto_llena_el_sticker_y_cabe() {
        let f = letras();
        let larga = "una frase bastante más larga para ver cómo se achica la letra y se reparte en varias líneas ".repeat(6);
        for (n, t) in [("corto", "brat"), ("normal", "me gusta mucho el pan"), ("emoji", "te quiero 😀🔥 jaja"), ("largo", &larga), ("pegado", &"a".repeat(80))] {
            let i = dibuja(t, f.clone()).unwrap_or_else(|| panic!("{n}"));
            if let Some(d) = std::env::var_os("IDKCHAT_CAPTURAS") {
                i.save(std::path::Path::new(&d).join(format!("brat-{n}.png"))).unwrap();
            }
            assert_eq!((i.get_pixel(0, 0).0[3], i.get_pixel(256, 2).0), (0, [255; 4]), "{n}: esquinas redondas y borde limpio");
            // La tinta llega casi de lado a lado o casi de arriba abajo.
            let tinta: Vec<(u32, u32)> = i.enumerate_pixels().filter(|p| p.2.0[0] < 90).map(|p| (p.0, p.1)).collect();
            let mide = |v: &dyn Fn(&(u32, u32)) -> u32| tinta.iter().map(v).max().unwrap() - tinta.iter().map(v).min().unwrap();
            assert!(mide(&|p| p.0).max(mide(&|p| p.1)) > 400, "{n}: queda chico");
            assert!(tinta.iter().all(|p| (4..508).contains(&p.0) && (4..508).contains(&p.1)), "{n}: se sale");
        }
        assert!(dibuja("  \n ", f).is_none());
    }
}
