//! Imágenes en pantalla: se decodifican en otro hilo, se guardan a la medida
//! en que se ven y se sueltan cuando dejan de usarse.

use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions, Vec2, vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// Memoria de vídeo que pueden ocupar en total.
const TOPE: usize = 72 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Fuente {
    Archivo(PathBuf),
    /// Una miniatura que viene en el mensaje; la clave es el mensaje.
    Dentro(String),
}

struct Pedido {
    fuente: Fuente,
    lado: u32,
    datos: Option<Vec<u8>>,
}
struct Lista {
    fuente: Fuente,
    lado: u32,
    cuadros: Result<Vec<(ColorImage, u32)>, String>,
}

pub struct Imagen {
    /// Textura y milisegundo en que termina cada cuadro.
    cuadros: Vec<(TextureHandle, u32)>,
    pub tam: Vec2,
    bytes: usize,
    usada: u64,
}

impl Imagen {
    /// El cuadro que toca ahora; si es animada, pide volver a dibujar justo
    /// cuando cambie.
    pub fn cuadro(&self, ctx: &egui::Context) -> egui::TextureId {
        let total = self.cuadros.last().map(|c| c.1).unwrap_or(0);
        if self.cuadros.len() < 2 || total == 0 {
            return self.cuadros[0].0.id();
        }
        let t = (ctx.input(|i| i.time) * 1000.0) as u64 % u64::from(total);
        let i = self.cuadros.partition_point(|c| u64::from(c.1) <= t).min(self.cuadros.len() - 1);
        // En segundo plano se queda quieta: nadie la está mirando.
        if ctx.input(|i| i.focused) {
            ctx.request_repaint_after(Duration::from_millis((u64::from(self.cuadros[i].1) - t).max(8)));
        }
        self.cuadros[i].0.id()
    }
}

enum Estado {
    Cargando,
    Lista(Imagen),
    Mala,
}

pub struct Imagenes {
    pub ctx: egui::Context,
    pide: Sender<Pedido>,
    listas: Receiver<Lista>,
    todas: HashMap<(Fuente, u32), Estado>,
    vuelta: u64,
}

impl Imagenes {
    pub fn nuevas(ctx: egui::Context) -> Self {
        let (pide, rx) = channel::<Pedido>();
        let (tx, listas) = channel();
        let ctx2 = ctx.clone();
        std::thread::Builder::new()
            .name("imagenes".into())
            .spawn(move || {
                while let Ok(p) = rx.recv() {
                    let datos = match (&p.fuente, p.datos) {
                        (_, Some(d)) => Ok(d),
                        (Fuente::Archivo(r), _) => std::fs::read(r).map_err(|e| e.to_string()),
                        _ => Err("sin datos".into()),
                    };
                    let cuadros = datos.and_then(|d| decodifica(&d, p.lado));
                    if tx.send(Lista { fuente: p.fuente, lado: p.lado, cuadros }).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            })
            .expect("hilo de imágenes");
        Imagenes { ctx: ctx2, pide, listas, todas: HashMap::new(), vuelta: 0 }
    }

    /// Una vez por cuadro: sube lo decodificado y libera lo que sobra.
    pub fn atiende(&mut self, ctx: &egui::Context) {
        self.vuelta += 1;
        while let Ok(l) = self.listas.try_recv() {
            let e = match l.cuadros {
                Ok(v) if !v.is_empty() => {
                    let tam = vec2(v[0].0.width() as f32, v[0].0.height() as f32);
                    let bytes = v.iter().map(|c| c.0.width() * c.0.height() * 4).sum();
                    let cuadros = v.into_iter().map(|(i, t)| (ctx.load_texture("img", i, TextureOptions::LINEAR), t)).collect();
                    Estado::Lista(Imagen { cuadros, tam, bytes, usada: self.vuelta })
                }
                _ => Estado::Mala,
            };
            self.todas.insert((l.fuente, l.lado), e);
        }
        let mut total: usize = self.todas.values().map(|e| if let Estado::Lista(i) = e { i.bytes } else { 0 }).sum();
        if total > TOPE {
            let mut v: Vec<_> = self.todas.iter().filter_map(|(k, e)| if let Estado::Lista(i) = e { Some((i.usada, i.bytes, k.clone())) } else { None }).collect();
            v.sort_by_key(|x| x.0);
            for (usada, bytes, k) in v {
                // Lo que se acaba de ver no se toca, aunque se pase un poco.
                if total <= TOPE || usada + 2 >= self.vuelta {
                    break;
                }
                self.todas.remove(&k);
                total -= bytes;
            }
        }
    }

    /// `lado`: tamaño máximo en píxeles reales. Se redondea para no guardar
    /// copias casi iguales de la misma imagen.
    pub fn pide(&mut self, fuente: Fuente, lado: f32, datos: impl FnOnce() -> Option<Vec<u8>>) -> Option<&Imagen> {
        let lado = [96u32, 160, 320, 640, 1024, 2048].into_iter().find(|l| *l as f32 >= lado).unwrap_or(2048);
        let k = (fuente, lado);
        if !self.todas.contains_key(&k) {
            let _ = self.pide.send(Pedido { fuente: k.0.clone(), lado, datos: datos() });
            self.todas.insert(k.clone(), Estado::Cargando);
        }
        match self.todas.get_mut(&k) {
            Some(Estado::Lista(i)) => {
                i.usada = self.vuelta;
                Some(i)
            }
            _ => None,
        }
    }
    pub fn archivo(&mut self, r: &std::path::Path, lado: f32) -> Option<&Imagen> {
        self.pide(Fuente::Archivo(r.to_owned()), lado, || None)
    }
    /// Ya hay alguna versión de ese archivo lista para dibujar.
    #[cfg(test)]
    pub fn lista(&self, r: &std::path::Path) -> bool {
        self.todas.iter().any(|(k, e)| k.0 == Fuente::Archivo(r.to_owned()) && k.1 >= 1024 && matches!(e, Estado::Lista(_)))
    }
    pub fn olvida(&mut self, r: &std::path::Path) {
        self.todas.retain(|k, _| k.0 != Fuente::Archivo(r.to_owned()));
    }
}

/// Una foto lista para ir de fondo: derecha, sin datos de más (dónde se tomó,
/// con qué cámara) y del tamaño que hace falta.
pub fn para_fondo(d: &[u8]) -> Result<Vec<u8>, String> {
    let (i, _) = decodifica(d, 1920)?.into_iter().next().ok_or("la imagen está vacía")?;
    let [a, b] = i.resolution();
    // Lo transparente queda sobre negro: un JPEG no lo guarda.
    let px: Vec<u8> = i.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
    let mut v = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, 86).encode(&px, a as u32, b as u32, image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    Ok(v)
}

/// Los colores de una imagen, en pequeño.
pub fn puntos(d: &[u8]) -> Result<Vec<Color32>, String> {
    let (i, _) = decodifica(d, 128)?.into_iter().next().ok_or("la imagen está vacía")?;
    Ok(i.pixels().to_vec())
}

fn a_medida(i: image::RgbaImage, lado: u32) -> ColorImage {
    let (a, b) = i.dimensions();
    let i = if a.max(b) > lado {
        let k = lado as f32 / a.max(b) as f32;
        image::imageops::resize(&i, ((a as f32 * k) as u32).max(1), ((b as f32 * k) as u32).max(1), image::imageops::FilterType::Triangle)
    } else {
        i
    };
    ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
}

/// La imagen a tamaño completo, para copiarla. De un sticker que se mueve, el
/// primer cuadro.
pub fn entera(d: &[u8]) -> Result<image::RgbaImage, String> {
    if d.len() > 12 && &d[..4] == b"RIFF" && &d[8..12] == b"WEBP" {
        let dec = webp_animation::Decoder::new(d).map_err(|e| format!("{e:?}"))?;
        let (a, b) = dec.dimensions();
        if u64::from(a) * u64::from(b) > 4096 * 4096 {
            return Err("sticker demasiado grande".into());
        }
        let c = dec.into_iter().next().ok_or("la imagen está vacía")?;
        return image::RgbaImage::from_raw(a, b, c.data().to_vec()).ok_or_else(|| "cuadro dañado".into());
    }
    let (i, _) = decodifica(d, 16384)?.into_iter().next().ok_or("la imagen está vacía")?;
    let px = i.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
    image::RgbaImage::from_raw(i.width() as u32, i.height() as u32, px).ok_or_else(|| "imagen dañada".into())
}

fn decodifica(d: &[u8], lado: u32) -> Result<Vec<(ColorImage, u32)>, String> {
    if d.len() > 12 && &d[..4] == b"RIFF" && &d[8..12] == b"WEBP" {
        let dec = webp_animation::Decoder::new(d).map_err(|e| format!("{e:?}"))?;
        let (a, b) = dec.dimensions();
        if u64::from(a) * u64::from(b) > 4096 * 4096 {
            return Err("sticker demasiado grande".into());
        }
        let mut v = vec![];
        for c in dec {
            let fin = c.timestamp().max(0) as u32;
            let i = image::RgbaImage::from_raw(a, b, c.data().to_vec()).ok_or("cuadro dañado")?;
            v.push((a_medida(i, lado), fin));
            if v.len() >= 300 {
                break;
            }
        }
        return Ok(v);
    }
    let mut r = image::ImageReader::new(std::io::Cursor::new(d)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut lim = image::Limits::default();
    lim.max_alloc = Some(320 * 1024 * 1024);
    r.limits(lim);
    let mut dec = r.into_decoder().map_err(|e| e.to_string())?;
    let giro = image::ImageDecoder::orientation(&mut dec).unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut i = image::DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?;
    i.apply_orientation(giro);
    // Reducir antes de pasar a RGBA evita duplicar una foto enorme.
    if i.width().max(i.height()) > lado {
        i = i.thumbnail(lado, lado);
    }
    Ok(vec![(a_medida(i.into_rgba8(), lado), 0)])
}
