//! Imágenes en pantalla: se decodifican en otro hilo, se guardan a la medida
//! en que se ven y se sueltan cuando dejan de usarse.

use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions, Vec2, vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// Memoria de vídeo que pueden ocupar en total.
const TOPE: usize = 48 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Fuente {
    Archivo(PathBuf),
    /// El primer cuadro de un archivo, que también puede ser un video.
    Quieta(PathBuf),
    /// Una miniatura que viene en el mensaje; la clave es el mensaje.
    Dentro(String),
    /// Lo que va detrás de un chat en la lista: recortado a lo largo, con esa
    /// parte a la vista.
    Franja(PathBuf, u8),
}

struct Pedido {
    fuente: Fuente,
    lado: u32,
    datos: Option<Vec<u8>>,
}
struct Lista {
    fuente: Fuente,
    lado: u32,
    cuadros: Result<Cuadros, String>,
}
enum Cuadros {
    Sueltos(Vec<(ColorImage, u32)>),
    Cinta(Cinta),
}

pub struct Imagen {
    /// Textura y milisegundo en que termina cada cuadro.
    cuadros: Vec<(TextureHandle, u32)>,
    /// Lo que se mueve en la lista tiene una sola textura; con cuál va puesta.
    cinta: Option<(Cinta, std::cell::Cell<usize>)>,
    pub tam: Vec2,
    bytes: usize,
    usada: u64,
}

impl Imagen {
    /// El cuadro que toca ahora; si es animada, pide volver a dibujar justo
    /// cuando cambie.
    pub fn cuadro(&self, ctx: &egui::Context) -> egui::TextureId {
        let (n, total) = match &self.cinta {
            Some((c, _)) => (c.len(), c.cada * c.len() as u32),
            None => (self.cuadros.len(), self.cuadros.last().map_or(0, |c| c.1)),
        };
        if n < 2 || total == 0 {
            return self.cuadros[0].0.id();
        }
        let t = (ctx.input(|i| i.time) * 1000.0) as u64 % u64::from(total);
        let (i, fin) = match &self.cinta {
            Some((c, _)) => (t as usize / c.cada as usize, (t / u64::from(c.cada) + 1) * u64::from(c.cada)),
            None => {
                let i = self.cuadros.partition_point(|c| u64::from(c.1) <= t).min(n - 1);
                (i, u64::from(self.cuadros[i].1))
            }
        };
        // En segundo plano se queda quieta: nadie la está mirando.
        if ctx.input(|i| i.focused) {
            ctx.request_repaint_after(Duration::from_millis((fin - t).max(8)));
        }
        let Some((c, puesto)) = &self.cinta else { return self.cuadros[i].0.id() };
        let mut tex = self.cuadros[0].0.clone();
        if puesto.replace(i) != i {
            tex.set(c.cuadro(i), TextureOptions::LINEAR);
        }
        tex.id()
    }
}

/// Cuadros chicos con 256 colores entre todos: un byte por punto. En pantalla
/// solo está el que toca.
pub struct Cinta {
    tam: [usize; 2],
    colores: Vec<Color32>,
    puntos: Vec<u8>,
    /// Lo que dura cada uno, en milisegundos.
    cada: u32,
}
impl Cinta {
    /// `puntos` son cuadros enteros, seguidos; `colores`, siempre 256.
    pub fn nueva(tam: [usize; 2], colores: Vec<Color32>, puntos: Vec<u8>, cada: u32) -> Cinta {
        Cinta { tam, colores, puntos, cada }
    }
    pub fn de_gif(r: impl std::io::Read, cada: u32, tope: usize) -> Option<Cinta> {
        let mut o = gif::DecodeOptions::new();
        o.set_color_output(gif::ColorOutput::Indexed);
        let mut g = o.read_info(r).ok()?;
        let (a, b) = (usize::from(g.width()), usize::from(g.height()));
        let mut c = Cinta { tam: [a, b], colores: vec![], puntos: vec![], cada };
        while c.len() < tope && let Ok(Some(f)) = g.read_next_frame() {
            // Siempre viene entero; si no, no es lo que se le pidió a FFmpeg.
            if f.buffer.len() != a * b || a * b == 0 {
                break;
            }
            c.puntos.extend_from_slice(&f.buffer);
            if c.colores.is_empty() {
                let (nada, propia) = (f.transparent, f.palette.clone());
                let p = propia.as_deref().or(g.global_palette())?;
                c.colores = p.chunks_exact(3).map(|p| Color32::from_rgb(p[0], p[1], p[2])).collect();
                c.colores.resize(256, Color32::BLACK);
                if let Some(n) = nada {
                    c.colores[usize::from(n)] = Color32::TRANSPARENT;
                }
            }
        }
        c.puntos.shrink_to_fit();
        (!c.puntos.is_empty()).then_some(c)
    }
    pub fn len(&self) -> usize {
        self.puntos.len() / (self.tam[0] * self.tam[1])
    }
    pub fn cuadro(&self, i: usize) -> ColorImage {
        let n = self.tam[0] * self.tam[1];
        ColorImage::new(self.tam, self.puntos[i * n..(i + 1) * n].iter().map(|p| self.colores[usize::from(*p)]).collect())
    }
}

/// Lo que dura un GIF, en milisegundos, y su lado más largo.
pub fn mide_gif(d: &[u8]) -> Option<(u32, u32)> {
    let mut o = gif::DecodeOptions::new();
    o.skip_frame_decoding(true);
    let mut g = o.read_info(d).ok()?;
    let mut t = 0u32;
    while let Ok(Some(f)) = g.next_frame_info() {
        // Los que no dicen cuánto se ven a una décima, como en todas partes.
        t = t.saturating_add(if f.delay < 2 { 100 } else { u32::from(f.delay) * 10 });
    }
    Some((t, u32::from(g.width().max(g.height()))))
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
        // Dibujar un sticker premium o sacar el cuadro de un video toma más: va
        // aparte para no atrasar las fotos.
        let (lentas, rx2) = channel::<(Fuente, u32, Vec<u8>)>();
        let (tx2, ctx3) = (tx.clone(), ctx.clone());
        std::thread::Builder::new()
            .name("lentas".into())
            .spawn(move || {
                while let Ok((fuente, lado, d)) = rx2.recv() {
                    let cuadros = match &fuente {
                        Fuente::Quieta(r) => miniatura(r, lado).map(|i| Cuadros::Sueltos(vec![(i, 0)])),
                        _ => crate::premium::cinta(&d, lado).inspect_err(|e| log::info!("sticker premium: {e}")).map(Cuadros::Cinta),
                    };
                    if tx2.send(Lista { fuente, lado, cuadros }).is_err() {
                        return;
                    }
                    ctx3.request_repaint();
                }
            })
            .expect("hilo de imágenes lentas");
        std::thread::Builder::new()
            .name("imagenes".into())
            .spawn(move || {
                while let Ok(p) = rx.recv() {
                    if let Fuente::Franja(r, alto) = &p.fuente {
                        let cuadros = franja(r, *alto, p.lado);
                        if tx.send(Lista { fuente: p.fuente, lado: p.lado, cuadros }).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                        continue;
                    }
                    if matches!(p.fuente, Fuente::Quieta(_)) {
                        let _ = lentas.send((p.fuente, p.lado, vec![]));
                        continue;
                    }
                    let datos = match (&p.fuente, p.datos) {
                        (_, Some(d)) => Ok(d),
                        (Fuente::Archivo(r), _) => std::fs::read(r).map_err(|e| e.to_string()),
                        _ => Err("sin datos".into()),
                    };
                    let datos = match datos {
                        Ok(d) if idkchat_motor::was::es(&d) => {
                            let _ = lentas.send((p.fuente, p.lado, d));
                            continue;
                        }
                        d => d,
                    };
                    let cuadros = datos.and_then(|d| decodifica(&d, p.lado)).map(Cuadros::Sueltos);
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
                Ok(Cuadros::Cinta(c)) => {
                    let i = c.cuadro(0);
                    let (tam, bytes) = (vec2(i.width() as f32, i.height() as f32), c.puntos.len() + i.pixels().len() * 4);
                    Estado::Lista(Imagen { cuadros: vec![(ctx.load_texture("img", i, TextureOptions::LINEAR), 0)], cinta: Some((c, Default::default())), tam, bytes, usada: self.vuelta })
                }
                Ok(Cuadros::Sueltos(v)) if !v.is_empty() => {
                    let tam = vec2(v[0].0.width() as f32, v[0].0.height() as f32);
                    let bytes = v.iter().map(|c| c.0.width() * c.0.height() * 4).sum();
                    let cuadros = v.into_iter().map(|(i, t)| (ctx.load_texture("img", i, TextureOptions::LINEAR), t)).collect();
                    Estado::Lista(Imagen { cuadros, cinta: None, tam, bytes, usada: self.vuelta })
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
    /// Ese archivo ya se intentó leer y no se puede.
    pub fn mala(&self, r: &std::path::Path) -> bool {
        self.todas.iter().any(|(k, e)| matches!(e, Estado::Mala) && matches!(&k.0, Fuente::Archivo(a) | Fuente::Quieta(a) if a == r))
    }
    /// Ya hay alguna versión de ese archivo lista para dibujar.
    #[cfg(test)]
    pub fn lista(&self, r: &std::path::Path) -> bool {
        self.todas.iter().any(|(k, e)| k.0 == Fuente::Archivo(r.to_owned()) && k.1 >= 1024 && matches!(e, Estado::Lista(_)))
    }
    /// Ya está listo su primer cuadro.
    #[cfg(test)]
    pub fn quieta(&self, r: &std::path::Path) -> bool {
        self.todas.iter().any(|(k, e)| k.0 == Fuente::Quieta(r.to_owned()) && matches!(e, Estado::Lista(_)))
    }
    /// Los cuadros de un archivo que va en cinta; 0 si no está listo.
    #[cfg(test)]
    pub fn cuantos(&self, r: &std::path::Path) -> usize {
        self.todas.iter().find_map(|(k, e)| if let (Fuente::Archivo(a), Estado::Lista(i)) = (&k.0, e) { (a == r).then(|| i.cinta.as_ref().map_or(0, |c| c.0.len())) } else { None }).unwrap_or(0)
    }
    /// Cuántos cuadros tiene cada imagen de la lista ya cargada.
    #[cfg(test)]
    pub fn franjas(&self) -> Vec<usize> {
        self.todas.iter().filter_map(|(k, e)| if let (Fuente::Franja(..), Estado::Lista(i)) = (&k.0, e) { Some(i.cinta.as_ref().map_or(1, |c| c.0.len())) } else { None }).collect()
    }
    pub fn olvida(&mut self, r: &std::path::Path) {
        self.todas.retain(|k, _| !matches!(&k.0, Fuente::Archivo(a) | Fuente::Quieta(a) if a == r));
    }
}

/// Una foto lista para ir de fondo: derecha, sin datos de más (dónde se tomó,
/// con qué cámara) y del tamaño que hace falta.
pub fn para_fondo(d: &[u8]) -> Result<Vec<u8>, String> {
    let (i, _) = decodifica(d, 1920)?.into_iter().next().ok_or("la imagen está vacía")?;
    let [a, b] = i.resolution();
    // Lo transparente queda sobre negro: un JPEG no lo guarda.
    en_jpeg(&i.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect::<Vec<_>>(), a as u32, b as u32)
}
fn en_jpeg(px: &[u8], a: u32, b: u32) -> Result<Vec<u8>, String> {
    let mut v = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, 86).encode(px, a, b, image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    Ok(v)
}

/// Una foto para detrás de un chat en la lista: ahí se ve a lo ancho y chica.
/// Se guarda entera de alto, para poder elegir qué parte se ve.
pub fn para_franja(d: &[u8]) -> Result<Vec<u8>, String> {
    // Dos veces lo que ocupa, por las pantallas de más puntos.
    const ANCHO: u32 = 640;
    let i = image::DynamicImage::from(entera(d)?);
    let (a, b) = (i.width(), i.height());
    let i = if a > ANCHO { i.thumbnail_exact(ANCHO, (u64::from(b) * u64::from(ANCHO) / u64::from(a)).max(1) as u32) } else { i }.into_rgba8();
    let px: Vec<u8> = i.pixels().flat_map(|p| [0, 1, 2].map(|k| (u16::from(p.0[k]) * u16::from(p.0[3]) / 255) as u8)).collect();
    en_jpeg(&px, i.width(), i.height())
}

/// Una imagen quieta para poner en el lugar de IDK. En PNG, que guarda lo
/// transparente.
pub fn para_figura(d: &[u8]) -> Result<Vec<u8>, String> {
    let mut i = image::DynamicImage::from(entera(d)?);
    if i.width().max(i.height()) > 1024 {
        i = i.thumbnail(1024, 1024);
    }
    let mut v = std::io::Cursor::new(vec![]);
    i.write_to(&mut v, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(v.into_inner())
}

/// Una imagen para el icono de la app. Una foto se recorta al centro, con las
/// esquinas redondas del de IDK; un dibujo con partes transparentes va entero.
pub fn para_icono(d: &[u8]) -> Result<Vec<u8>, String> {
    use image::imageops::{FilterType::Lanczos3, overlay};
    const L: u32 = crate::icono::LADO;
    let i = image::DynamicImage::from(entera(d)?);
    let calada = i.as_rgba8().is_some_and(|i| i.pixels().any(|p| p.0[3] < 250));
    let mut i = if calada {
        let chica = i.resize(L, L, Lanczos3).into_rgba8();
        let mut todo = image::RgbaImage::new(L, L);
        overlay(&mut todo, &chica, i64::from((L - chica.width()) / 2), i64::from((L - chica.height()) / 2));
        todo
    } else {
        i.resize_to_fill(L, L, Lanczos3).into_rgba8()
    };
    if !calada {
        let (medio, radio) = (L as f32 / 2.0, L as f32 * 0.2);
        for (x, y, p) in i.enumerate_pixels_mut() {
            let fuera = |v: u32| ((v as f32 + 0.5 - medio).abs() - (medio - radio)).max(0.0);
            let borde = radio - fuera(x).hypot(fuera(y)) + 0.5;
            p.0[3] = (f32::from(p.0[3]) * borde.clamp(0.0, 1.0)) as u8;
        }
    }
    let mut v = std::io::Cursor::new(vec![]);
    i.write_to(&mut v, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(v.into_inner())
}

/// Qué es un archivo, por cómo empieza: su nombre puede decir otra cosa.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Clase {
    Quieta,
    Gif,
    WebpAnimado,
    /// La extensión con que se guarda.
    Video(&'static str),
}
pub fn clase(d: &[u8]) -> Clase {
    if d.starts_with(b"GIF8") {
        // Con un solo cuadro es una foto como cualquiera.
        use image::AnimationDecoder;
        let n = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(d)).map_or(0, |g| g.into_frames().take(2).filter(Result::is_ok).count());
        return if n > 1 { Clase::Gif } else { Clase::Quieta };
    }
    if d.len() > 21 && d.starts_with(b"RIFF") && &d[8..16] == b"WEBPVP8X" && d[20] & 2 != 0 {
        return Clase::WebpAnimado;
    }
    if d.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Clase::Video("webm");
    }
    // Las fotos HEIC y AVIF y la música M4A empiezan igual que un MP4.
    if d.len() > 12 && &d[4..8] == b"ftyp" && ![&b"avif"[..], b"avis", b"heic", b"heix", b"mif1", b"msf1", b"M4A ", b"M4B "].contains(&&d[8..12]) {
        return Clase::Video("mp4");
    }
    Clase::Quieta
}

/// FFmpeg no siempre abre los WebP que se mueven; un GIF, sí. De a un cuadro,
/// que todos juntos no caben en memoria.
pub fn webp_a_gif(d: &[u8], lado: u32) -> Result<Vec<u8>, String> {
    let dec = webp_animation::Decoder::new(d).map_err(|e| format!("{e:?}"))?;
    let (a, b) = dec.dimensions();
    if u64::from(a) * u64::from(b) > 4096 * 4096 {
        return Err("es demasiado grande".into());
    }
    let mut v = vec![];
    let mut g = image::codecs::gif::GifEncoder::new_with_speed(&mut v, 10);
    g.set_repeat(image::codecs::gif::Repeat::Infinite).map_err(|e| e.to_string())?;
    let mut antes = 0;
    for c in dec.into_iter().take(600) {
        let fin = c.timestamp().max(0) as u32;
        let i = image::RgbaImage::from_raw(a, b, c.data().to_vec()).ok_or("cuadro dañado")?;
        let i = if a.max(b) > lado { image::DynamicImage::from(i).thumbnail(lado, lado).into_rgba8() } else { i };
        let dura = image::Delay::from_numer_denom_ms(fin.saturating_sub(antes).max(20), 1);
        antes = fin;
        g.encode_frame(image::Frame::from_parts(i, 0, 0, dura)).map_err(|e| e.to_string())?;
        if fin >= crate::sonido::SEGUNDOS * 1000 {
            break;
        }
    }
    drop(g);
    Ok(v)
}

/// Los colores de una imagen, en pequeño.
pub fn puntos(d: &[u8]) -> Result<Vec<Color32>, String> {
    let (i, _) = decodifica(d, 128)?.into_iter().next().ok_or("la imagen está vacía")?;
    Ok(i.pixels().to_vec())
}

/// Alto de una franja por cada punto de ancho: un poco más que la fila más alta.
pub const FRANJA: f64 = 0.28;
/// Las que se mueven quedan enteras en memoria, así que van pequeñas y cortas.
/// A cambio, ninguna deja un proceso andando.
pub const LADO_FRANJA: u32 = 256;

fn franja(r: &std::path::Path, alto: u8, lado: u32) -> Result<Cuadros, String> {
    if crate::aspecto::se_mueve(&r.to_string_lossy()) && crate::sonido::hay("ffmpeg") {
        return crate::sonido::bucle(r, lado.min(LADO_FRANJA), FRANJA, f64::from(alto) / 100.0).map(Cuadros::Cinta);
    }
    let i = entera(&std::fs::read(r).map_err(|e| e.to_string())?)?;
    let (a, b) = (f64::from(i.width()), f64::from(i.height()));
    let (w, h) = (a.min(b / FRANJA).max(1.0), b.min(a * FRANJA).max(1.0));
    let c = image::imageops::crop_imm(&i, ((a - w) / 2.0) as u32, ((b - h) * f64::from(alto) / 100.0) as u32, w as u32, h as u32).to_image();
    Ok(Cuadros::Sueltos(vec![(a_medida(c, lado), 0)]))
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
    if idkchat_motor::was::es(d) {
        return crate::premium::quieto(d, 1024);
    }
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

/// El primer cuadro de una imagen, a ese tamaño como mucho.
pub fn primera(d: &[u8], lado: u32) -> Result<ColorImage, String> {
    // De un WebP que se mueve no hace falta leer lo demás.
    if clase(d) == Clase::WebpAnimado || idkchat_motor::was::es(d) {
        return Ok(a_medida(entera(d)?, lado));
    }
    decodifica(d, lado)?.into_iter().next().map(|c| c.0).ok_or_else(|| "la imagen está vacía".into())
}
/// Lo mismo para un archivo, que también puede ser un video.
pub fn miniatura(r: &std::path::Path, lado: u32) -> Result<ColorImage, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(r).map_err(|e| e.to_string())?;
    let mut d = vec![];
    f.by_ref().take(64).read_to_end(&mut d).map_err(|e| e.to_string())?;
    if matches!(clase(&d), Clase::Video(_)) {
        return crate::sonido::primer_cuadro(r, lado);
    }
    f.take(64 * 1024 * 1024).read_to_end(&mut d).map_err(|e| e.to_string())?;
    primera(&d, lado)
}

fn no_es(e: impl std::fmt::Display) -> String {
    log::info!("imagen: {e}");
    "no es una imagen que se pueda leer, o está dañada".into()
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
    let mut r = image::ImageReader::new(std::io::Cursor::new(d)).with_guessed_format().map_err(no_es)?;
    let mut lim = image::Limits::default();
    lim.max_alloc = Some(320 * 1024 * 1024);
    r.limits(lim);
    let mut dec = r.into_decoder().map_err(no_es)?;
    let giro = image::ImageDecoder::orientation(&mut dec).unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut i = image::DynamicImage::from_decoder(dec).map_err(no_es)?;
    i.apply_orientation(giro);
    // Reducir antes de pasar a RGBA evita duplicar una foto enorme.
    if i.width().max(i.height()) > lado {
        i = i.thumbnail(lado, lado);
    }
    Ok(vec![(a_medida(i.into_rgba8(), lado), 0)])
}

#[cfg(test)]
pub mod pruebas {
    use super::*;

    /// Un cuadrado que cruza, con lo demás transparente.
    pub fn gif(cuadros: u32) -> Vec<u8> {
        let mut v = vec![];
        let mut g = image::codecs::gif::GifEncoder::new_with_speed(&mut v, 10);
        g.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
        for k in 0..cuadros {
            let i = image::RgbaImage::from_fn(240, 200, |x, y| if (x / 40 + k) % 6 < 3 && y > 40 { image::Rgba([230, 60 + (y / 2) as u8, 90, 255]) } else { image::Rgba([0, 0, 0, 0]) });
            g.encode_frame(image::Frame::from_parts(i, 0, 0, image::Delay::from_numer_denom_ms(100, 1))).unwrap();
        }
        drop(g);
        v
    }

    #[test]
    fn cada_archivo_por_lo_que_es() {
        assert_eq!((clase(&gif(3)), clase(&gif(1))), (Clase::Gif, Clase::Quieta));
        assert_eq!(clase(b"\0\0\0\x20ftypisom0000"), Clase::Video("mp4"));
        assert_eq!(clase(b"\0\0\0\x20ftypheic0000"), Clase::Quieta, "una foto de iPhone no es un video");
        assert_eq!(clase(&[0x1A, 0x45, 0xDF, 0xA3, 0]), Clase::Video("webm"));
        for d in [&b""[..], b"GIF89a", b"RIFF1234WEBPVP8X", b"#EXTM3U\nhttp://x/a.ts"] {
            assert_eq!(clase(d), Clase::Quieta);
            assert!(para_fondo(d).is_err() && para_figura(d).is_err());
        }
    }

    #[test]
    fn un_webp_que_se_mueve_pasa_a_gif() {
        let mut e = webp_animation::Encoder::new((64, 48)).unwrap();
        for k in 0..4u8 {
            e.add_frame(&[k * 60, 200, 30, 255].repeat(64 * 48), i32::from(k) * 100).unwrap();
        }
        let d = e.finalize(400).unwrap();
        assert_eq!(clase(&d), Clase::WebpAnimado);
        let g = webp_a_gif(&d, 32).unwrap();
        assert_eq!(clase(&g), Clase::Gif);
        let i = image::load_from_memory(&g).unwrap();
        assert_eq!((i.width(), i.height()), (32, 24));
    }

    #[test]
    fn la_figura_guarda_lo_transparente() {
        let i = image::load_from_memory(&para_figura(&gif(1)).unwrap()).unwrap().into_rgba8();
        assert_eq!((i.get_pixel(5, 5)[3], i.get_pixel(5, 100)[3]), (0, 255));
    }
}
