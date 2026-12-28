//! Los stickers premium de WhatsApp: un `.was` es un ZIP con animaciones de
//! dibujos (Lottie) firmadas por WhatsApp. Por eso se guardan y se reenvían tal
//! cual: cambiarles algo rompería la firma, y no se pueden hacer propios.

use std::io::Read;

pub const MIME: &str = "application/was";
/// La animación que se ve en el chat. La otra que suele traer es la que
/// WhatsApp pone encima de toda la conversación.
pub const ANIMACION: &str = "animation/animation.json";
const FICHA: &str = "animation/animation.json.overridden_metadata";
/// Lo más que puede ocupar una animación ya descomprimida.
const TOPE: u32 = 8 * 1024 * 1024;

pub fn es(d: &[u8]) -> bool {
    busca(d, ANIMACION).is_some()
}

/// Un archivo de dentro, descomprimido.
pub fn saca(d: &[u8], nombre: &str) -> Option<Vec<u8>> {
    let (metodo, datos, tam) = busca(d, nombre)?;
    if tam > TOPE {
        return None;
    }
    match metodo {
        0 => Some(datos.to_vec()),
        8 => {
            let mut v = vec![];
            // El tamaño lo dice el archivo, que puede mentir: el tope manda.
            flate2::read::DeflateDecoder::new(datos).take(u64::from(TOPE) + 1).read_to_end(&mut v).ok()?;
            (v.len() <= TOPE as usize).then_some(v)
        }
        _ => None,
    }
}

/// Cómo viene guardado, sus bytes y cuánto ocupa abierto. Sale del índice, que
/// está al final del ZIP.
fn busca<'a>(d: &'a [u8], nombre: &str) -> Option<(u16, &'a [u8], u32)> {
    let u16 = |i: usize| Some(u16::from_le_bytes(d.get(i..i.checked_add(2)?)?.try_into().ok()?));
    let u32 = |i: usize| Some(u32::from_le_bytes(d.get(i..i.checked_add(4)?)?.try_into().ok()?));
    if !d.starts_with(b"PK\x03\x04") {
        return None;
    }
    let fin = d.len().saturating_sub(22);
    let e = (fin.saturating_sub(65_535)..=fin).rev().find(|i| d[*i..].starts_with(b"PK\x05\x06"))?;
    let mut i = u32(e + 16)? as usize;
    for _ in 0..u16(e + 10)?.min(64) {
        if !d.get(i..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let largo = usize::from(u16(i + 28)?);
        if d.get(i + 46..i + 46 + largo)? == nombre.as_bytes() {
            let l = u32(i + 42)? as usize;
            let desde = l.checked_add(30)?.checked_add(usize::from(u16(l.checked_add(26)?)?) + usize::from(u16(l.checked_add(28)?)?))?;
            return Some((u16(i + 10)?, d.get(desde..desde.checked_add(u32(i + 20)? as usize)?)?, u32(i + 24)?));
        }
        i += 46 + largo + usize::from(u16(i + 30)?) + usize::from(u16(i + 32)?);
    }
    None
}

/// Lo que dice de sí mismo, para enviarlo como lo envía WhatsApp.
#[derive(Default, PartialEq, Debug)]
pub struct Ficha {
    pub ancho: u32,
    pub alto: u32,
    pub premium: Option<i32>,
    pub emojis: Option<String>,
    /// Lo que se ve, para quien no puede verlo.
    pub dice: Option<String>,
}
pub fn ficha(d: &[u8]) -> Option<Ficha> {
    let a: serde_json::Value = serde_json::from_slice(&saca(d, ANIMACION)?).ok()?;
    let f: serde_json::Value = saca(d, FICHA).and_then(|f| serde_json::from_slice(&f).ok()).unwrap_or_default();
    let lado = |k: &str| a[k].as_f64().filter(|n| (1.0..=8192.0).contains(n)).map_or(512, |n| n as u32);
    let emojis: Vec<&str> = f["emojis"].as_array().map(|v| v.iter().filter_map(|e| e.as_str()).collect()).unwrap_or_default();
    Some(Ficha {
        ancho: lado("w"),
        alto: lado("h"),
        premium: f["premium"].as_i64().and_then(|n| n.try_into().ok()),
        emojis: (!emojis.is_empty()).then(|| emojis.join(" ")),
        dice: f["accessibility-text"].as_str().map(str::to_owned),
    })
}

/// Uno inventado, sin firmar: sirve para la demostración y las pruebas.
pub fn arma(partes: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let (mut v, mut indice) = (vec![], vec![]);
    for (nombre, d) in partes {
        let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
        let _ = z.write_all(d);
        let z = z.finish().unwrap_or_default();
        let mut crc = flate2::Crc::new();
        crc.update(d);
        let mut comun = vec![20, 0, 0, 0, 8, 0, 0, 0, 0, 0];
        for n in [crc.sum(), z.len() as u32, d.len() as u32, nombre.len() as u32] {
            comun.extend(n.to_le_bytes());
        }
        let desde = v.len() as u32;
        v.extend(b"PK\x03\x04");
        v.extend(&comun);
        v.extend(nombre.as_bytes());
        v.extend(z);
        indice.extend(b"PK\x01\x02\x14\0");
        indice.extend(&comun);
        indice.extend([0; 10]);
        indice.extend(desde.to_le_bytes());
        indice.extend(nombre.as_bytes());
    }
    let (desde, n) = (v.len() as u32, partes.len() as u16);
    v.extend(&indice);
    v.extend(b"PK\x05\x06\0\0\0\0");
    v.extend([n.to_le_bytes(), n.to_le_bytes()].concat());
    v.extend((indice.len() as u32).to_le_bytes());
    v.extend(desde.to_le_bytes());
    v.extend([0; 2]);
    v
}
/// El de la demostración: una bola que salta.
pub fn de_muestra() -> Vec<u8> {
    let ficha = r#"{"sticker-pack-id":"demo","accessibility-text":"Una bola que salta","emojis":["🏀","👍"],"premium":1}"#;
    arma(&[(ANIMACION, include_bytes!("../recursos/bola.json")), (FICHA, ficha.as_bytes())])
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_lee_lo_de_dentro() {
        let d = de_muestra();
        assert!(es(&d));
        assert_eq!(ficha(&d), Some(Ficha { ancho: 512, alto: 512, premium: Some(1), emojis: Some("🏀 👍".into()), dice: Some("Una bola que salta".into()) }));
        assert!(saca(&d, "animation/otra.json").is_none());
        let grande = arma(&[(ANIMACION, &vec![b' '; TOPE as usize + 1])]);
        assert!(saca(&grande, ANIMACION).is_none(), "lo que se infla demasiado no se abre");
    }

    #[test]
    fn uno_danado_no_cierra_el_programa() {
        let d = de_muestra();
        assert!(!es(b"") && !es(b"PK\x03\x04") && !es(&arma(&[("otro.txt", b"hola")])));
        for n in 0..d.len() {
            let _ = ficha(&d[..n]);
            let mut x = d.clone();
            x[n] ^= 0xff;
            let _ = ficha(&x);
        }
    }
}
