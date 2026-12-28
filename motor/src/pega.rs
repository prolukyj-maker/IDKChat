//! Hacer un sticker con una foto o un video, y ponerle sonido. Todo con
//! FFmpeg en este equipo. Al terminar se envía solo, aunque ya no haya ventana.

use crate::comprime::{Clave, Corte, Taller, corre, programa};
use crate::externo::SEGURO;
use crate::{Emisor, Evento, Orden, sonido_de};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tokio::sync::mpsc::UnboundedSender;

/// WhatsApp no anima más de diez segundos.
pub const DURA_STICKER: u32 = 10;
const TOPE_MS: u32 = DURA_STICKER * 1000;
/// Lo que puede pesar uno quieto, uno que se mueve y su sonido.
const QUIETO: u64 = 100 * 1024;
const MOVIDO: u64 = 1_000_000;
const SONIDO: u64 = 128 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Receta {
    /// Lo elige quien lo pide: así sabe de cuál se habla.
    pub n: u64,
    pub chat: String,
    pub cita: Option<String>,
    pub imagen: PathBuf,
    /// De dónde sale el sonido; puede ser el mismo video.
    pub sonido: Option<PathBuf>,
}

pub(crate) fn empieza(t: &mut Taller, r: Receta, dir: PathBuf, tx: Emisor, ordenes: UnboundedSender<Orden>) {
    let clave = Clave::Sticker(r.n);
    t.pon(clave, move |corte| {
        let res = hace(&r, &dir, corte, &|por| tx.manda(Evento::HaciendoSticker { n: r.n, por }));
        // Si se canceló justo al final, no se envía.
        if corte.lock().unwrap_or_else(|e| e.into_inner()).ya {
            return;
        }
        let res = res.map(|ruta| {
            let _ = ordenes.send(Orden::Sticker { chat: r.chat.clone(), ruta, cita: r.cita.clone() });
        });
        tx.manda(Evento::StickerHecho { n: r.n, res });
    });
}

/// Una carpeta de trabajo que se borra sola.
struct Mesa(PathBuf);
impl Drop for Mesa {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn hace(r: &Receta, dir: &Path, corte: &Mutex<Corte>, avance: &dyn Fn(u32)) -> Result<PathBuf, String> {
    let mal = |e: std::io::Error| format!("No se pudo hacer el sticker: {e}");
    let mesa = Mesa(dir.join(format!("haciendo-{}-{}", std::process::id(), r.n)));
    crate::crear_privada(dir).map_err(mal)?;
    crate::crear_privada(&mesa.0).map_err(mal)?;
    let (dibujo, oido) = (mesa.0.join("s.webp"), mesa.0.join("s.ogg"));
    // Si no hay sonido, se sabe antes de lo lento.
    let suena = r.sonido.as_deref().map(mira).transpose()?;
    if suena.as_ref().is_some_and(|f| !f.sonido) {
        return Err("Eso no tiene sonido: elige otro audio".into());
    }
    let dura_sonido = suena.as_ref().map(|f| f.ms.unwrap_or(TOPE_MS).clamp(100, TOPE_MS));
    let propio = r.sonido.as_ref() == Some(&r.imagen);
    avance(4);
    let traia = std::fs::read(&r.imagen).ok().filter(|d| crate::conexion::ficha_webp(d).is_some_and(|f| (f.0, f.1) == (512, 512) || f.2));
    let mut datos = if let Some(d) = traia {
        d // Ya es un sticker: no se vuelve a comprimir.
    } else {
        // La imagen se repite hasta que acabe un sonido más largo que ella.
        let v = mira(&r.imagen)?;
        let suyo = v.ms.unwrap_or(TOPE_MS).clamp(100, TOPE_MS);
        let total = if propio { suyo } else { suyo.max(dura_sonido.unwrap_or(0)) };
        dibuja(&r.imagen, &v, total, total > suyo, suena.is_some(), &dibujo, corte, avance)?;
        let d = std::fs::read(&dibujo).map_err(mal)?;
        // Un video en el que no se mueve nada sale quieto.
        if v.movido && suena.is_some() && dura_webp(&d).is_none() { anima(&d, total).ok_or("No se pudo animar el sticker")? } else { d }
    };
    if let (Some(s), Some(f), Some(ms)) = (&r.sonido, &suena, dura_sonido) {
        // El mensaje solo lleva sonido si la imagen es una animación, y las dos
        // cosas duran lo mismo.
        if !propio || dura_webp(&datos).is_none_or(|d| d > TOPE_MS) {
            datos = anima(&datos, dura_webp(&datos).unwrap_or(0).max(ms).min(TOPE_MS)).ok_or("Ese sticker no se puede animar")?;
        }
        avance(94);
        let ms = dura_webp(&datos).ok_or("Ese sticker no se puede animar")?;
        graba(s, if propio { f.desfase } else { 0.0 }, ms, &oido, corte)?;
    }
    let datos = firma(&datos).ok_or("Ese sticker está dañado")?;
    if suena.is_some() && datos.len() as u64 > MOVIDO {
        return Err("No cabe en un sticker: prueba con algo más corto".into());
    }
    avance(99);
    let suena = if suena.is_some() { std::fs::read(&oido).map_err(mal)? } else { vec![] };
    let fin = dir.join(format!("{}.webp", crate::huella(&[&datos[..], &suena[..]].concat())));
    if !suena.is_empty() {
        std::fs::write(sonido_de(&fin), suena).map_err(mal)?;
    }
    std::fs::write(&fin, datos).map_err(mal)?;
    Ok(fin)
}

struct Ficha {
    ms: Option<u32>,
    sonido: bool,
    movido: bool,
    /// Cuadros por segundo.
    fps: f64,
    /// Cuánto después que la imagen empieza el sonido, en segundos.
    desfase: f64,
}

fn mira(ruta: &Path) -> Result<Ficha, String> {
    let s = programa("ffprobe")
        .args(["-v", "error", SEGURO[0], SEGURO[1], "-show_entries", "stream=codec_type,codec_name,start_time,avg_frame_rate:stream_disposition=attached_pic:format=duration", "-of", "json", "-i"])
        .arg(ruta)
        .output()
        .map_err(|_| "Para hacer stickers instala ffmpeg".to_owned())?;
    let v: serde_json::Value = serde_json::from_slice(&s.stdout).ok().filter(|_| s.status.success()).ok_or("Ese archivo no se puede leer")?;
    let pistas = v["streams"].as_array().cloned().unwrap_or_default();
    let quieta = |c: &str| matches!(c, "mjpeg" | "png" | "webp" | "bmp" | "tiff");
    let num = |x: &serde_json::Value| x.as_str().and_then(|t| t.parse::<f64>().ok()).filter(|n| n.is_finite());
    let imagen = pistas.iter().find(|p| p["codec_type"] == "video" && p["disposition"]["attached_pic"] != 1);
    let sonido = pistas.iter().find(|p| p["codec_type"] == "audio");
    let fps = imagen.and_then(|p| p["avg_frame_rate"].as_str()?.split_once('/')).and_then(|(a, b)| Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?));
    Ok(Ficha {
        ms: num(&v["format"]["duration"]).filter(|s| *s > 0.0).map(|s| (s * 1000.0).min(1e9) as u32),
        sonido: sonido.is_some(),
        movido: imagen.is_some_and(|p| !quieta(p["codec_name"].as_str().unwrap_or(""))),
        fps: fps.filter(|f| (1.0..=240.0).contains(f)).unwrap_or(24.0).min(30.0),
        desfase: sonido.zip(imagen).and_then(|(s, i)| Some(num(&s["start_time"])? - num(&i["start_time"])?)).unwrap_or(0.0),
    })
}

/// Prueba de la mejor calidad a la peor hasta que quepa. Un clip largo no
/// empieza por calidades que nunca caben.
#[allow(clippy::too_many_arguments)]
fn dibuja(de: &Path, f: &Ficha, ms: u32, repite: bool, suena: bool, a: &Path, corte: &Mutex<Corte>, avance: &dyn Fn(u32)) -> Result<(), String> {
    let marco = "scale=512:512:force_original_aspect_ratio=decrease:flags=lanczos,format=rgba,pad=512:512:(ow-iw)/2:(oh-ih)/2:color=black@0,setsar=1";
    let pasos: &[(u32, u32)] = match ms {
        _ if !f.movido => &[(0, 95), (0, 82), (0, 62), (0, 42), (0, 22), (0, 8)],
        7501.. => &[(12, 73), (12, 60), (10, 52), (10, 32), (8, 18), (8, 8), (6, 8)],
        6001.. => &[(16, 72), (16, 58), (12, 65), (12, 46), (10, 32), (8, 18), (8, 8)],
        3501.. => &[(16, 83), (16, 72), (12, 78), (12, 60), (12, 42), (10, 25), (8, 8)],
        2001.. => &[(20, 85), (16, 83), (12, 78), (12, 60), (12, 42), (10, 25), (8, 8)],
        _ => &[(24, 95), (24, 85), (20, 85), (16, 83), (12, 72), (12, 48), (10, 30), (8, 8)],
    };
    // Una foto con sonido va dos veces, y todo lleva además su firma.
    let tope = if f.movido { MOVIDO - 1024 } else if suena { MOVIDO / 2 - 1024 } else { QUIETO - 512 };
    let t = format!("{}", f64::from(ms) / 1000.0);
    for (i, (fps, calidad)) in pasos.iter().enumerate() {
        let filtro = if f.movido { format!("setpts=PTS-STARTPTS,fps={:.3},{marco},format=yuva420p", f64::from(*fps).min(f.fps).max(2000.0 / f64::from(ms))) } else { marco.to_owned() };
        let calidad = calidad.to_string();
        let suyos: &[&str] = if f.movido { &["-t", &t, "-c:v", "libwebp_anim", "-lossless", "0", "-compression_level", "3", "-loop", "0"] } else { &["-frames:v", "1", "-c:v", "libwebp", "-compression_level", "6"] };
        let args: Vec<String> = ["-map", "0:v:0", "-an", "-sn", "-dn", "-map_metadata", "-1", "-vf", &filtro].iter().chain(suyos).chain(&["-quality", &calidad, "-f", "webp"]).map(|s| (*s).to_owned()).collect();
        // Cada intento ocupa la mitad de lo que falta: la barra nunca vuelve atrás.
        let (desde, queda) = (93.0 - 88.0 / f32::from(1u16 << i), 88.0 / f32::from(2u16 << i));
        corre(if repite && f.movido { &["-stream_loop", "-1"] } else { &[] }, de, &args, a, ms.div_ceil(1000), corte, &|p| avance((desde + queda * p as f32 / 100.0) as u32))?;
        if std::fs::metadata(a).is_ok_and(|m| (1..=tope).contains(&m.len())) {
            return Ok(());
        }
    }
    Err("No cabe en un sticker: prueba con algo más corto".into())
}

/// Opus mono a 48 kHz, justo lo que dura la animación: si falta sonido, sigue
/// en silencio.
fn graba(de: &Path, desfase: f64, ms: u32, a: &Path, corte: &Mutex<Corte>) -> Result<(), String> {
    let junto = if desfase > 0.001 {
        format!(",adelay={}:all=1", (desfase * 1000.0).round().min(f64::from(TOPE_MS)))
    } else if desfase < -0.001 {
        format!(",atrim=start={},asetpts=PTS-STARTPTS", (-desfase).min(3600.0))
    } else {
        String::new()
    };
    let filtro = format!("asetpts=PTS-STARTPTS,aformat=channel_layouts=mono{junto},aresample=48000:async=1:first_pts=0,apad");
    let t = format!("{}", f64::from(ms) / 1000.0);
    for (i, k) in ["96k", "80k", "64k", "48k"].iter().enumerate() {
        let args: Vec<String> = ["-map", "0:a:0", "-vn", "-map_metadata", "-1", "-af", &filtro, "-t", &t, "-c:a", "libopus", "-b:a", k, "-vbr", if i == 0 { "on" } else { "constrained" }, "-compression_level", "10", "-application", "audio", "-ac", "1", "-ar", "48000", "-f", "ogg"].iter().map(|s| (*s).to_owned()).collect();
        corre(&[], de, &args, a, ms.div_ceil(1000), corte, &|_| {})?;
        if std::fs::metadata(a).is_ok_and(|m| (1..=SONIDO).contains(&m.len())) {
            return Ok(());
        }
    }
    Err("Ese sonido no cabe en un sticker".into())
}

// ── El WebP por dentro ───────────────────────────────────────────────────
type Trozo = ([u8; 4], Vec<u8>);

fn trozos(d: &[u8]) -> Option<Vec<Trozo>> {
    if d.len() < 20 || &d[..4] != b"RIFF" || &d[8..12] != b"WEBP" {
        return None;
    }
    let (mut v, mut i) = (vec![], 12);
    while i + 8 <= d.len() {
        let n = u32::from_le_bytes(d[i + 4..i + 8].try_into().ok()?) as usize;
        v.push((d[i..i + 4].try_into().ok()?, d.get(i + 8..i + 8 + n)?.to_vec()));
        i += 8 + n + (n & 1);
    }
    Some(v)
}
fn pon_trozo(a: &mut Vec<u8>, t: &[u8; 4], d: &[u8]) {
    a.extend(t);
    a.extend((d.len() as u32).to_le_bytes());
    a.extend(d);
    if d.len() % 2 == 1 {
        a.push(0);
    }
}
fn une(v: &[Trozo]) -> Vec<u8> {
    let mut a = b"RIFF\0\0\0\0WEBP".to_vec();
    v.iter().for_each(|(t, d)| pon_trozo(&mut a, t, d));
    let n = (a.len() as u32 - 8).to_le_bytes();
    a[4..8].copy_from_slice(&n);
    a
}
fn u24(d: &[u8]) -> u32 {
    u32::from_le_bytes([d[0], d[1], d[2], 0])
}
fn pon24(d: &mut [u8], n: u32) {
    d[..3].copy_from_slice(&n.to_le_bytes()[..3]);
}
/// La cabecera larga: medidas y si trae transparencia.
fn cabecera(v: &[Trozo], ancho: u32, alto: u32) -> Vec<u8> {
    let mut x = vec![0; 10];
    if v.iter().any(|(t, d)| t == b"ALPH" || (t == b"VP8L" && d.get(4).is_some_and(|b| b & 0x10 != 0))) {
        x[0] = 0x10;
    }
    pon24(&mut x[4..], ancho - 1);
    pon24(&mut x[7..], alto - 1);
    x
}

/// Lo que dura una animación. `None` si está quieto.
pub(crate) fn dura_webp(d: &[u8]) -> Option<u32> {
    let n = trozos(d)?.iter().filter(|(t, d)| t == b"ANMF" && d.len() >= 16).map(|(_, d)| u24(&d[12..])).sum();
    (n > 0).then_some(n)
}

/// El mismo dibujo, animado durante `ms`: lo quieto son dos cuadros iguales, y
/// lo corto se repite mientras quepa.
pub(crate) fn anima(d: &[u8], ms: u32) -> Option<Vec<u8>> {
    let (ancho, alto, movido) = crate::conexion::ficha_webp(d).filter(|f| f.0 > 0 && f.1 > 0)?;
    let v = trozos(d)?;
    if !movido {
        let dentro: Vec<&Trozo> = v.iter().filter(|(t, _)| matches!(t, b"VP8 " | b"VP8L" | b"ALPH")).collect();
        if dentro.is_empty() {
            return None;
        }
        let mut x = v.iter().find(|(t, _)| t == b"VP8X").map_or_else(|| cabecera(&v, ancho, alto), |x| x.1.clone());
        x[0] = x[0] & 0x10 | 2;
        let cuadro = |ms: u32| {
            let mut c = vec![0; 16];
            pon24(&mut c[6..], ancho - 1);
            pon24(&mut c[9..], alto - 1);
            pon24(&mut c[12..], ms);
            c[15] = 2;
            dentro.iter().for_each(|(t, d)| pon_trozo(&mut c, t, d));
            (*b"ANMF", c)
        };
        return Some(une(&[(*b"VP8X", x), (*b"ANIM", vec![0; 6]), cuadro(ms / 2), cuadro(ms.div_ceil(2))]));
    }
    let cuadros: Vec<Vec<u8>> = v.iter().filter(|(t, d)| t == b"ANMF" && d.len() >= 16).map(|x| x.1.clone()).collect();
    let (total, pesa) = (cuadros.iter().map(|c| u24(&c[12..])).sum::<u32>(), cuadros.iter().map(|c| c.len() as u64 + 9).sum::<u64>());
    if total == 0 {
        return None;
    }
    // Repetir sale bien si el primer cuadro tapa todo lo que pintan los demás.
    // El sitio va de dos en dos puntos, y las medidas, menos uno.
    let sitio = |c: &[u8]| (u24(c) * 2, u24(&c[3..]) * 2, u24(c) * 2 + u24(&c[6..]) + 1, u24(&c[3..]) * 2 + u24(&c[9..]) + 1);
    let p = sitio(&cuadros[0]);
    let tapa = cuadros.iter().map(|c| sitio(c)).all(|c| c.0 >= p.0 && c.1 >= p.1 && c.2 <= p.2 && c.3 <= p.3);
    let veces = if tapa { ((MOVIDO - 1024) / pesa).max(1) as u32 } else { 1 };
    let ms = ms.min(total.saturating_mul(veces));
    let (mut van, mut hechos) = (0, vec![]);
    for (i, c) in cuadros.iter().cycle().enumerate() {
        if van >= ms {
            break;
        }
        let mut c = c.clone();
        let suyo = u24(&c[12..]).min(ms - van);
        pon24(&mut c[12..], suyo);
        if i > 0 && i % cuadros.len() == 0 {
            c[15] |= 2;
        }
        van += suyo;
        hechos.push((*b"ANMF", c));
    }
    let i = v.iter().position(|(t, _)| t == b"ANMF")?;
    let mut fin: Vec<Trozo> = v[..i].to_vec();
    fin.extend(hechos);
    fin.extend(v[i..].iter().filter(|(t, _)| t != b"ANMF").cloned());
    Some(une(&fin))
}

/// Los datos de paquete que WhatsApp espera en un sticker. Si ya los trae, se
/// respeta de quién es.
pub(crate) fn firma(d: &[u8]) -> Option<Vec<u8>> {
    let mut v = trozos(d)?;
    if v.iter().any(|(t, _)| t == b"EXIF") {
        return Some(d.to_vec());
    }
    let (ancho, alto, _) = crate::conexion::ficha_webp(d).filter(|f| f.0 > 0 && f.1 > 0)?;
    if v.first()?.0 != *b"VP8X" {
        let x = cabecera(&v, ancho, alto);
        v.insert(0, (*b"VP8X", x));
    }
    *v[0].1.first_mut()? |= 8;
    let datos = br#"{"sticker-pack-id":"idkchat-stickers","sticker-pack-name":"IDKChat","sticker-pack-publisher":"idkchat","emojis":[]}"#;
    let mut x = vec![0x49, 0x49, 0x2a, 0, 8, 0, 0, 0, 1, 0, 0x41, 0x57, 7, 0];
    x.extend((datos.len() as u32).to_le_bytes());
    x.extend([0x16, 0, 0, 0]);
    x.extend(datos);
    let i = v.iter().position(|(t, _)| t == b"XMP ").unwrap_or(v.len());
    v.insert(i, (*b"EXIF", x));
    Some(une(&v))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn haz(a: &Path, args: &[&str]) -> bool {
        programa("ffmpeg").args(["-v", "quiet", "-nostdin", "-y"]).args(args).arg(a).status().is_ok_and(|s| s.success())
    }

    #[test]
    fn un_video_y_un_audio_hacen_un_sticker() {
        let d = tempfile::tempdir().unwrap();
        let (v, m, f, s) = (d.path().join("v.mp4"), d.path().join("mudo.mp4"), d.path().join("f.png"), d.path().join("s.mp3"));
        if !haz(&v, &["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=11", "-f", "lavfi", "-i", "sine=d=11", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"]) {
            return; // Sin ffmpeg no hay nada que probar.
        }
        assert!(haz(&m, &["-i", v.to_str().unwrap(), "-an", "-t", "1"]) && haz(&f, &["-f", "lavfi", "-i", "testsrc2=s=900x500", "-frames:v", "1"]) && haz(&s, &["-f", "lavfi", "-i", "sine=d=3"]));
        let dir = d.path().join("stickers");
        let hace = |n, imagen: &Path, sonido: Option<&Path>| {
            let visto = Mutex::new(0);
            hace(&Receta { n, imagen: imagen.into(), sonido: sonido.map(Into::into), ..Default::default() }, &dir, &Default::default(), &|p| {
                let mut v = visto.lock().unwrap();
                assert!(p >= *v && p < 100, "la barra no vuelve atrás: {p} tras {v}");
                *v = p;
            })
        };
        // El video con su propio sonido: se recorta a lo que cabe.
        let a = hace(1, &v, Some(&v)).unwrap();
        let datos = std::fs::read(&a).unwrap();
        assert_eq!(crate::conexion::ficha_webp(&datos), Some((512, 512, true)));
        assert!(datos.len() as u64 <= MOVIDO);
        // Cada cuadro redondea a milisegundos; de diez segundos no pasa.
        assert!((TOPE_MS - 50..=TOPE_MS).contains(&dura_webp(&datos).unwrap()));
        assert_eq!(crate::modelo::dura_ogg(&std::fs::read(sonido_de(&a)).unwrap()), Some(DURA_STICKER));
        let tiene = |d: &[u8], t: &[u8; 4]| trozos(d).unwrap().iter().filter(|x| x.0 == *t).count();
        assert_eq!((tiene(&datos, b"EXIF"), datos[20] & 8), (1, 8));
        let o = std::fs::read(sonido_de(&a)).unwrap();
        let i = o.windows(8).position(|x| x == b"OpusHead").unwrap();
        assert!(o[i + 9] == 1 && o.len() as u64 <= SONIDO, "mono, y cabe");
        // Una foto, sin sonido y con él: son dos distintos.
        let b = hace(2, &f, None).unwrap();
        assert_eq!(crate::conexion::ficha_webp(&std::fs::read(&b).unwrap()), Some((512, 512, false)));
        assert!(!sonido_de(&b).exists() && std::fs::metadata(&b).unwrap().len() <= QUIETO);
        let c = hace(3, &f, Some(&s)).unwrap();
        assert!(b != c && sonido_de(&c).is_file());
        // Con sonido, la foto también es una animación, y dura lo que él.
        let foto = std::fs::read(&c).unwrap();
        assert!(tiene(&foto, b"ANMF") == 2 && (2900..=3200).contains(&dura_webp(&foto).unwrap()));
        // Un clip más corto que el sonido se repite.
        let r = std::fs::read(hace(7, &m, Some(&s)).unwrap()).unwrap();
        assert!((2900..=3200).contains(&dura_webp(&r).unwrap()), "{:?}", dura_webp(&r));
        // Uno que ya es sticker no se vuelve a comprimir.
        let e = hace(4, &a, Some(&s)).unwrap();
        assert!(e != a && std::fs::read(&e).unwrap() == datos);
        // Y si es más corto que el sonido, se repite sin perder nada.
        let corto = anima(&datos, 1000).unwrap();
        assert_eq!((dura_webp(&corto), tiene(&corto, b"EXIF")), (Some(1000), 1));
        let largo = anima(&corto, 2500).unwrap();
        assert_eq!(dura_webp(&largo), Some(2500));
        assert_eq!(trozos(&largo).unwrap().len(), tiene(&corto, b"ANMF") * 5 / 2 + 3);
        // Lo que no se puede se dice, y no queda nada a medias.
        assert!(hace(5, &v, Some(&m)).unwrap_err().contains("no tiene sonido"));
        assert!(hace(6, &s, None).is_err());
        assert!(!std::fs::read_dir(&dir).unwrap().flatten().any(|x| x.path().is_dir()));
    }
}
