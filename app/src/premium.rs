//! Los stickers premium por dentro son dibujos con instrucciones (Lottie), no
//! fotos: aquí se pasan a cuadros. Como los manda cualquiera, lo que pide
//! demasiado trabajo no se dibuja.

use crate::imagenes::Cinta;
use eframe::egui::Color32;
use idkchat_motor::was;
use rasterlottie::{Animation, PreparedAnimation, RenderConfig, Renderer, Rgba8};
use serde_json::Value;
use std::collections::HashMap;

/// Milisegundos de cada cuadro, si es corto; los largos van más despacio.
const CADA: u32 = 33;
const CUADROS: u32 = 180;
/// Lo que puede ocupar uno, ya dibujado: un byte por punto.
const PESO: u32 = 20 * 1024 * 1024;
/// Las piezas que puede tener un cuadro, contando las que se repiten.
const PIEZAS: i64 = 20_000;
/// Lo que se le espera a uno entero.
const PACIENCIA: std::time::Duration = std::time::Duration::from_secs(12);

struct Dibujo {
    lista: PreparedAnimation,
    lado: f32,
    desde: f32,
    /// En segundos.
    dura: f32,
    por_segundo: f32,
}

/// Todos los cuadros, a ese tamaño como mucho.
pub fn cinta(d: &[u8], lado: u32) -> Result<Cinta, String> {
    con_cuidado(|| {
        let x = abre(d)?;
        let ms = (x.dura * 1000.0) as u32;
        let n = (ms / CADA).clamp(1, CUADROS);
        let cada = (ms / n).max(1);
        let lado = lado.min(f64::from(PESO / n).sqrt() as u32);
        let ya = std::time::Instant::now();
        let mut cuadros = vec![];
        for i in 0..n {
            if ya.elapsed() > PACIENCIA {
                return Err("tarda demasiado en dibujarse".into());
            }
            cuadros.push(x.cuadro(i as f32 * cada as f32 / 1000.0, lado)?);
        }
        let tam = [cuadros[0].width() as usize, cuadros[0].height() as usize];
        let (colores, puntos) = con_256(&cuadros);
        Ok(Cinta::nueva(tam, colores, puntos, cada))
    })
}

/// Solo el primer cuadro, para copiarlo o verlo quieto.
pub fn quieto(d: &[u8], lado: u32) -> Result<image::RgbaImage, String> {
    con_cuidado(|| {
        let x = abre(d)?;
        let mut i = x.cuadro(0.0, lado.min(x.lado as u32))?;
        for p in i.pixels_mut() {
            p.0 = Color32::from_rgba_premultiplied(p.0[0], p.0[1], p.0[2], p.0[3]).to_srgba_unmultiplied();
        }
        Ok(i)
    })
}

/// Uno mal hecho no se lleva el hilo por delante.
fn con_cuidado<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err("sticker dañado".into()))
}

fn abre(d: &[u8]) -> Result<Dibujo, String> {
    let mut v: Value = serde_json::from_slice(&was::saca(d, was::ANIMACION).ok_or("no trae animación")?).map_err(|e| e.to_string())?;
    let num = |k: &str| v[k].as_f64().filter(|n| n.is_finite()).map(|n| n as f32).ok_or_else(|| format!("le falta «{k}»"));
    let (ancho, alto, desde, hasta, por_segundo) = (num("w")?, num("h")?, num("ip")?, num("op")?, num("fr")?);
    let lados = 1.0..=8192.0;
    if !lados.contains(&ancho) || !lados.contains(&alto) || !(1.0..=240.0).contains(&por_segundo) || hasta <= desde || (hasta - desde) / por_segundo > 60.0 {
        return Err("medidas fuera de lo normal".into());
    }
    let mut queda = PIEZAS;
    if !cabe(&v["layers"], &v["assets"], 1, 0, &mut queda) {
        return Err("tiene demasiadas piezas".into());
    }
    aclara(&mut v);
    let a = Animation::from_json_str(&v.to_string()).map_err(|e| e.to_string())?;
    let lista = Renderer::default().prepare(&a).map_err(|e| e.to_string())?;
    Ok(Dibujo { lista, lado: ancho.max(alto), desde, dura: (hasta - desde) / por_segundo, por_segundo })
}

impl Dibujo {
    /// Con el color ya multiplicado por lo transparente.
    fn cuadro(&self, segundo: f32, lado: u32) -> Result<image::RgbaImage, String> {
        let c = RenderConfig::new(Rgba8::new(0, 0, 0, 0), lado.max(1) as f32 / self.lado);
        let r = self.lista.render_frame(self.desde + segundo * self.por_segundo, c).map_err(|e| e.to_string())?;
        image::RgbaImage::from_raw(r.width, r.height, r.pixels).ok_or_else(|| "cuadro dañado".into())
    }
}

/// WhatsApp los hace con After Effects, que deja cosas que quien dibuja no
/// entiende y que no hacen falta: las fórmulas ya vienen calculadas.
fn aclara(v: &mut Value) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(aclara),
        Value::Object(o) => {
            if o.get("x").is_some_and(Value::is_string) {
                o.remove("x");
            }
            // Los controles de esas fórmulas.
            o.remove("ef");
            if o.get("s") == Some(&Value::Bool(true)) {
                o.insert("s".into(), 1.into());
            }
            o.values_mut().for_each(aclara);
        }
        _ => {}
    }
}

/// Si lo que hay que dibujar es razonable: ni capas que se contienen a sí
/// mismas, ni piezas repetidas millones de veces.
fn cabe(capas: &Value, partes: &Value, veces: i64, hondo: u32, queda: &mut i64) -> bool {
    capas.as_array().is_none_or(|v| {
        v.iter().all(|c| {
            *queda -= veces;
            let dentro = c["refId"].as_str().and_then(|r| partes.as_array()?.iter().find(|p| p["id"].as_str() == Some(r)));
            *queda >= 0 && figuras(&c["shapes"], veces, queda) && dentro.is_none_or(|p| hondo < 8 && cabe(&p["layers"], partes, veces, hondo + 1, queda))
        })
    })
}
fn figuras(v: &Value, veces: i64, queda: &mut i64) -> bool {
    fn mayor(v: &Value) -> f64 {
        match v {
            Value::Number(n) => n.as_f64().unwrap_or(0.0),
            Value::Array(a) => a.iter().map(mayor).fold(0.0, f64::max),
            Value::Object(o) => o.values().map(mayor).fold(0.0, f64::max),
            _ => 0.0,
        }
    }
    let Some(v) = v.as_array() else { return true };
    // En las animadas cuenta también el tiempo: peca de prudente.
    let veces = v.iter().filter(|f| f["ty"] == "rp").map(|f| mayor(&f["c"]["k"]).ceil().max(1.0) as i64).fold(veces, i64::saturating_mul);
    v.iter().all(|f| {
        *queda = queda.saturating_sub(veces);
        *queda >= 0 && figuras(&f["it"], veces, queda)
    })
}

/// Los colores que más se ven quedan exactos; los demás, al más parecido. El
/// último es el transparente.
fn con_256(cuadros: &[image::RgbaImage]) -> (Vec<Color32>, Vec<u8>) {
    const NADA: u8 = 255;
    const EXACTOS: usize = 96;
    let mut cuantos: HashMap<[u8; 4], u32> = HashMap::new();
    for p in cuadros.iter().step_by(cuadros.len().div_ceil(8)).flat_map(|c| c.pixels()).filter(|p| p.0[3] > 0) {
        *cuantos.entry(p.0).or_default() += 1;
    }
    let mut v: Vec<_> = cuantos.into_iter().collect();
    v.sort_unstable_by_key(|(c, n)| (std::cmp::Reverse(*n), *c));
    let mut colores: Vec<[u8; 4]> = v.iter().take(EXACTOS).map(|c| c.0).collect();
    let resto: Vec<u8> = v.iter().skip(EXACTOS).flat_map(|c| c.0).collect();
    // Con pocos puntos no puede aprender; entonces caben todos.
    let quedan = usize::from(NADA) - EXACTOS;
    let parecido = (resto.len() / 4 > quedan).then(|| color_quant::NeuQuant::new(3, quedan, &resto));
    match &parecido {
        Some(q) => colores.extend(q.color_map_rgba().as_chunks::<4>().0),
        None => colores.extend(resto.as_chunks::<4>().0),
    }
    let mut cual: HashMap<[u8; 4], u8> = colores.iter().enumerate().rev().map(|(i, c)| (*c, i as u8)).collect();
    let mut puntos = Vec::with_capacity(cuadros.iter().map(|c| c.as_raw().len() / 4).sum());
    for p in cuadros.iter().flat_map(|c| c.pixels()) {
        puntos.push(if p.0[3] == 0 {
            NADA
        } else {
            *cual.entry(p.0).or_insert_with(|| match &parecido {
                Some(q) => (EXACTOS + q.index_of(&p.0)) as u8,
                None => (0..colores.len()).min_by_key(|i| (0..4).map(|k| (i32::from(colores[*i][k]) - i32::from(p.0[k])).pow(2)).sum::<i32>()).unwrap_or(0) as u8,
            })
        });
    }
    let mut paleta: Vec<Color32> = colores.iter().map(|c| Color32::from_rgba_premultiplied(c[0].min(c[3]), c[1].min(c[3]), c[2].min(c[3]), c[3])).collect();
    paleta.resize(256, Color32::TRANSPARENT);
    (paleta, puntos)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn con(j: &str) -> Vec<u8> {
        was::arma(&[(was::ANIMACION, j.as_bytes())])
    }

    #[test]
    fn se_dibuja_y_se_mueve() {
        let d = was::de_muestra();
        let c = cinta(&d, 160).unwrap();
        assert_eq!(c.len(), 30, "un segundo, a treinta por segundo");
        let (a, b) = (c.cuadro(0), c.cuadro(15));
        assert_eq!(a.resolution(), [160, 160]);
        assert_eq!(a.pixels()[0], Color32::TRANSPARENT, "sin fondo");
        let naranja = Color32::from_rgb(0xff, 0x7a, 0x1a);
        assert!(a.pixels().contains(&naranja), "los colores principales quedan exactos");
        let arriba = |i: &eframe::egui::ColorImage| i.pixels().iter().position(|p| *p == naranja).unwrap() / 160;
        assert!(arriba(&a) > arriba(&b) + 40, "sube y baja");
        assert_eq!(quieto(&d, 4096).unwrap().dimensions(), (512, 512));
    }

    #[test]
    fn lo_que_no_se_puede_no_se_dibuja() {
        let base = |capas: &str, partes: &str| con(&format!(r#"{{"v":"5","fr":30,"ip":0,"op":30,"w":64,"h":64,"layers":{capas},"assets":{partes}}}"#));
        let capa = |mas: &str| format!(r#"[{{"ty":0,"ind":1,"ip":0,"op":30,"st":0,"ks":{{}},"w":64,"h":64{mas}}}]"#);
        let dentro = capa(r#","refId":"a""#);
        assert!(cinta(&base(&dentro, &format!(r#"[{{"id":"a","layers":{dentro}}}]"#)), 64).err().unwrap().contains("piezas"), "se contiene a sí misma");
        let rep = r#","shapes":[{"ty":"gr","it":[{"ty":"rc"},{"ty":"rp","c":{"a":0,"k":1e12}}]}]"#;
        assert!(cinta(&base(&capa(rep), "[]"), 64).err().unwrap().contains("piezas"));
        assert!(cinta(&con(r#"{"fr":60,"ip":0,"op":1e9,"w":9,"h":9,"layers":[]}"#), 64).is_err());
        assert!(cinta(&con(r#"{"fr":60,"ip":0,"op":60,"w":1e9,"h":9,"layers":[]}"#), 64).is_err());
        assert!(cinta(&con("{"), 64).is_err() && cinta(b"PK\x03\x04", 64).is_err());
    }
}
