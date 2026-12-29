//! Imágenes en pantalla: se decodifican en otro hilo, se guardan a la medida
//! en que se ven y se sueltan cuando dejan de usarse.

use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions, Vec2, vec2};
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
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
    Quieta(ColorImage),
    Cinta(Cinta),
}

pub struct Imagen {
    tex: TextureHandle,
    /// Lo que se mueve tiene también una sola textura; con cuál cuadro va puesta.
    cinta: Option<(Cinta, std::cell::Cell<usize>)>,
    pub tam: Vec2,
    bytes: usize,
    usada: u64,
}

impl Imagen {
    /// El cuadro que toca ahora; si es animada, pide volver a dibujar justo
    /// cuando cambie.
    pub fn cuadro(&self, ctx: &egui::Context) -> egui::TextureId {
        let Some((c, puesto)) = self.cinta.as_ref().filter(|(c, _)| c.len() > 1) else { return self.tex.id() };
        let t = (ctx.input(|i| i.time) * 1000.0) as u64 % u64::from(c.fines[c.len() - 1].max(1));
        let i = c.fines.partition_point(|f| u64::from(*f) <= t).min(c.len() - 1);
        // En segundo plano se queda quieta: nadie la está mirando.
        if ctx.input(|i| i.focused) {
            ctx.request_repaint_after(Duration::from_millis((u64::from(c.fines[i]) - t).max(8)));
        }
        if puesto.replace(i) != i {
            self.tex.clone().set(c.cuadro(i), TextureOptions::LINEAR);
        }
        self.tex.id()
    }
}

/// Lo que se mueve, con 256 colores por tramo: un byte por punto. En pantalla
/// solo está el cuadro que toca.
#[derive(Default)]
pub struct Cinta {
    tam: [usize; 2],
    /// 256 por cada tramo.
    colores: Vec<Color32>,
    puntos: Vec<u8>,
    /// El milisegundo en que termina cada uno.
    fines: Vec<u32>,
    /// De cuántos cuadros es cada tramo; 0 si son los mismos colores para todos.
    tramo: usize,
    /// A color completo, hasta que se junta un tramo.
    junta: Vec<ColorImage>,
}
impl Cinta {
    /// Lo que puede ocupar una, y los cuadros que puede tener.
    const PESO: usize = 32 * 1024 * 1024;
    const CUADROS: usize = 300;
    const TRAMO: usize = 8;

    /// Agrega un cuadro que termina en ese milisegundo. `false`: ya no cabe otro.
    pub fn pon(&mut self, i: ColorImage, fin: u32) -> bool {
        self.tam = i.resolution();
        self.fines.push(fin);
        self.junta.push(i);
        if self.junta.len() == Self::TRAMO {
            self.cierra_tramo();
        }
        (self.fines.len() + Self::TRAMO) * self.tam[0] * self.tam[1] <= Self::PESO && self.fines.len() < Self::CUADROS
    }
    fn cierra_tramo(&mut self) {
        self.tramo = Self::TRAMO;
        let mut p = crate::colores::Colores::de(&self.junta);
        self.puntos.reserve_exact(self.junta.len() * self.tam[0] * self.tam[1]);
        for i in self.junta.drain(..) {
            self.puntos.extend(i.pixels().iter().map(|c| p.cual(*c)));
        }
        self.colores.extend(p.termina());
    }
    pub fn lista(mut self) -> Option<Cinta> {
        if !self.junta.is_empty() {
            self.cierra_tramo();
        }
        self.junta = vec![];
        self.puntos.shrink_to_fit();
        (!self.puntos.is_empty()).then_some(self)
    }
    fn de_webp(d: &[u8], lado: u32) -> Result<Cinta, String> {
        let dec = abre_webp(d)?;
        let (a, b) = dec.dimensions();
        let mut v = Cinta::default();
        for c in dec {
            let i = image::RgbaImage::from_raw(a, b, c.data().to_vec()).ok_or("cuadro dañado")?;
            if !v.pon(a_medida(i, lado), c.timestamp().max(0) as u32) {
                break;
            }
        }
        v.lista().ok_or_else(|| "la imagen está vacía".into())
    }
    pub fn de_gif(r: impl std::io::Read, cada: u32, tope: usize) -> Option<Cinta> {
        let mut o = gif::DecodeOptions::new();
        o.set_color_output(gif::ColorOutput::Indexed);
        let mut g = o.read_info(r).ok()?;
        let (a, b) = (usize::from(g.width()), usize::from(g.height()));
        let mut c = Cinta { tam: [a, b], ..Default::default() };
        while c.len() < tope && let Ok(Some(f)) = g.read_next_frame() {
            // Siempre viene entero; si no, no es lo que se le pidió a FFmpeg.
            if f.buffer.len() != a * b || a * b == 0 {
                break;
            }
            c.puntos.extend_from_slice(&f.buffer);
            c.fines.push(c.fines.len() as u32 * cada + cada);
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
        self.fines.len()
    }
    pub fn cuadro(&self, i: usize) -> ColorImage {
        let n = self.tam[0] * self.tam[1];
        let colores = &self.colores[i.checked_div(self.tramo).unwrap_or(0) * 256..][..256];
        ColorImage::new(self.tam, self.puntos[i * n..(i + 1) * n].iter().map(|p| colores[usize::from(*p)]).collect())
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

/// Lo que sigue por hacer. Si tras una tanda no llega nada más, devuelve una
/// vez la memoria que quedó suelta y espera sin gastar.
fn espera<T>(rx: &Receiver<T>) -> Option<T> {
    match rx.recv_timeout(Duration::from_secs(2)) {
        Ok(x) => Some(x),
        Err(RecvTimeoutError::Timeout) => {
            crate::libera();
            rx.recv().ok()
        }
        Err(RecvTimeoutError::Disconnected) => None,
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
        // Lo que se mueve y sacar el cuadro de un video toma más: va aparte para
        // no atrasar las fotos.
        let (lentas, rx2) = channel::<(Fuente, u32, Option<Vec<u8>>)>();
        let (tx2, ctx3) = (tx.clone(), ctx.clone());
        std::thread::Builder::new()
            .name("lentas".into())
            .spawn(move || {
                while let Some((fuente, lado, d)) = espera(&rx2) {
                    let cuadros = match (&fuente, d) {
                        (Fuente::Quieta(r), _) => miniatura(r, lado).map(Cuadros::Quieta),
                        (_, Some(d)) if idkchat_motor::was::es(&d) => crate::premium::cinta(&d, lado).inspect_err(|e| log::info!("sticker premium: {e}")).map(Cuadros::Cinta),
                        (_, d) => Cinta::de_webp(&d.unwrap_or_default(), lado).map(Cuadros::Cinta),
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
                while let Some(p) = espera(&rx) {
                    if let Fuente::Franja(r, alto) = &p.fuente {
                        let cuadros = franja(r, *alto, p.lado);
                        if tx.send(Lista { fuente: p.fuente, lado: p.lado, cuadros }).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                        continue;
                    }
                    if let Fuente::Quieta(r) = &p.fuente
                        && cuesta(r)
                    {
                        let _ = lentas.send((p.fuente, p.lado, None));
                        continue;
                    }
                    let datos = match (&p.fuente, p.datos) {
                        (_, Some(d)) => Ok(d),
                        (Fuente::Archivo(r) | Fuente::Quieta(r), _) => std::fs::read(r).map_err(|e| e.to_string()),
                        _ => Err("sin datos".into()),
                    };
                    let datos = match datos {
                        Ok(d) if !matches!(p.fuente, Fuente::Quieta(_)) && (idkchat_motor::was::es(&d) || clase(&d) == Clase::WebpAnimado) => {
                            let _ = lentas.send((p.fuente, p.lado, Some(d)));
                            continue;
                        }
                        d => d,
                    };
                    let cuadros = datos.and_then(|d| primera(&d, p.lado)).map(Cuadros::Quieta);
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
                Ok(c) => {
                    let (i, cinta) = match c {
                        Cuadros::Quieta(i) => (i, None),
                        Cuadros::Cinta(c) => (c.cuadro(0), Some((c, Default::default()))),
                    };
                    let bytes = i.pixels().len() * 4 + cinta.as_ref().map_or(0, |(c, _): &(Cinta, _)| c.puntos.len() + c.colores.len() * 4);
                    Estado::Lista(Imagen { tam: vec2(i.width() as f32, i.height() as f32), tex: ctx.load_texture("img", i, TextureOptions::LINEAR), cinta, bytes, usada: self.vuelta })
                }
                Err(_) => Estado::Mala,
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

    /// Olvida lo que no está a la vista: si hace falta, se vuelve a leer.
    pub fn suelta(&mut self) {
        let ya = self.vuelta;
        self.todas.retain(|_, e| !matches!(e, Estado::Lista(i) if i.usada + 2 < ya));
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
    let i = primera(d, 1920)?;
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
    primera(d, 128).map(|i| i.pixels().to_vec())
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
    Ok(Cuadros::Quieta(a_medida(c, lado)))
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

fn es_webp(d: &[u8]) -> bool {
    d.len() > 12 && d.starts_with(b"RIFF") && &d[8..12] == b"WEBP"
}
fn abre_webp(d: &[u8]) -> Result<webp_animation::Decoder<'_>, String> {
    let dec = webp_animation::Decoder::new(d).map_err(|e| format!("{e:?}"))?;
    let (a, b) = dec.dimensions();
    if u64::from(a) * u64::from(b) > 4096 * 4096 { Err("sticker demasiado grande".into()) } else { Ok(dec) }
}

/// La imagen a tamaño completo, para copiarla. De un sticker que se mueve, el
/// primer cuadro.
pub fn entera(d: &[u8]) -> Result<image::RgbaImage, String> {
    if idkchat_motor::was::es(d) {
        return crate::premium::quieto(d, 1024);
    }
    if es_webp(d) {
        let dec = abre_webp(d)?;
        let (a, b) = dec.dimensions();
        let c = dec.into_iter().next().ok_or("la imagen está vacía")?;
        return image::RgbaImage::from_raw(a, b, c.data().to_vec()).ok_or_else(|| "cuadro dañado".into());
    }
    let i = decodifica(d, 16384)?;
    let px = i.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
    image::RgbaImage::from_raw(i.width() as u32, i.height() as u32, px).ok_or_else(|| "imagen dañada".into())
}

/// El primer cuadro de una imagen, a ese tamaño como mucho.
pub fn primera(d: &[u8], lado: u32) -> Result<ColorImage, String> {
    if es_webp(d) || idkchat_motor::was::es(d) { entera(d).map(|i| a_medida(i, lado)) } else { decodifica(d, lado) }
}
/// Lo mismo para un archivo, que también puede ser un video.
pub fn miniatura(r: &std::path::Path, lado: u32) -> Result<ColorImage, String> {
    if matches!(empieza(r).map(|d| clase(&d)), Ok(Clase::Video(_))) {
        return crate::sonido::primer_cuadro(r, lado);
    }
    let mut d = vec![];
    std::fs::File::open(r).and_then(|f| f.take(64 * 1024 * 1024).read_to_end(&mut d)).map_err(|e| e.to_string())?;
    primera(&d, lado)
}
/// Lo primero de un archivo: basta para saber qué es.
fn empieza(r: &std::path::Path) -> std::io::Result<Vec<u8>> {
    let mut d = vec![];
    std::fs::File::open(r)?.take(64).read_to_end(&mut d)?;
    Ok(d)
}
/// Sacarle el primer cuadro toma más que leer una foto.
fn cuesta(r: &std::path::Path) -> bool {
    empieza(r).is_ok_and(|d| matches!(clase(&d), Clase::Video(_)) || d.starts_with(b"PK\x03\x04"))
}

fn no_es(e: impl std::fmt::Display) -> String {
    log::info!("imagen: {e}");
    "no es una imagen que se pueda leer, o está dañada".into()
}
fn decodifica(d: &[u8], lado: u32) -> Result<ColorImage, String> {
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
    Ok(a_medida(i.into_rgba8(), lado))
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

    /// Cuánto se parece el peor cuadro al original, en decibelios.
    fn parecido(d: &[u8], c: &Cinta, lado: u32) -> f64 {
        let dec = abre_webp(d).unwrap();
        let (a, b) = dec.dimensions();
        let de = |(i, x): (usize, webp_animation::Frame)| {
            let x = a_medida(image::RgbaImage::from_raw(a, b, x.data().to_vec()).unwrap(), lado);
            let v: Vec<f64> = x.pixels().iter().zip(c.cuadro(i).pixels()).flat_map(|(a, b)| a.to_array().into_iter().zip(b.to_array())).map(|(a, b)| f64::from(a.abs_diff(b)).powi(2)).collect();
            10.0 * (65025.0 * v.len() as f64 / v.iter().sum::<f64>().max(1.0)).log10()
        };
        dec.into_iter().enumerate().map(de).fold(f64::MAX, f64::min)
    }

    #[test]
    fn lo_que_se_mueve_ocupa_un_byte_por_punto() {
        let mut e = webp_animation::Encoder::new((64, 64)).unwrap();
        // Más de un tramo, y cada cuadro con su duración.
        let fin = |k: i32| k * 40 + k * k;
        for k in 0..11 {
            let i: Vec<u8> = (0..64 * 64u32).flat_map(|p| if p % 64 < 8 { [0; 4] } else { [k as u8 * 20, (p / 64) as u8 * 4, 90, 255] }).collect();
            e.add_frame(&i, fin(k)).unwrap();
        }
        let d = e.finalize(fin(11)).unwrap();
        let c = Cinta::de_webp(&d, 64).unwrap();
        assert_eq!((c.len(), c.puntos.len(), c.colores.len()), (11, 11 * 64 * 64, 2 * 256));
        assert!(c.junta.is_empty() && c.fines.is_sorted());
        let p = parecido(&d, &c, 64);
        assert!(p > 26.0, "un cuadro pierde sus colores: {p}");
        // Quieto, solo el primero.
        assert_eq!(primera(&d, 32).unwrap().resolution(), [32, 32]);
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
