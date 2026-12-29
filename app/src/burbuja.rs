//! Un mensaje en pantalla. Primero se mide (una sola vez por ancho) y luego
//! se pinta solo si está a la vista: por eso una conversación enorme cuesta
//! lo mismo que una corta.

use crate::aspecto::Estilo;
use crate::especial::{self, Partes};
use crate::formato;
use crate::imagenes::{Fuente, Imagenes};
use crate::tema::{self, Paleta};
use chrono::{DateTime, Datelike, Local, TimeZone};
use eframe::egui::{self, Color32, CornerRadius, Galley, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, text::LayoutJob, vec2};
use idkchat_motor::{ANONIMO, Nombrado, Entrega, Mensaje, Tipo};
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

pub const MARGEN: f32 = 26.0;
const COLA: f32 = 9.0;
/// Lo que se corren los mensajes ajenos en un grupo para dejar ver la foto.
const SANGRIA: f32 = 36.0;
pub const RADIO_FOTO: f32 = 16.0;

/// Cómo se junta con sus vecinos.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Sitio {
    /// Primero de una racha del mismo autor: lleva la punta del globo.
    pub primero: bool,
    /// En grupos, el nombre de quien escribe.
    pub autor: bool,
    /// Mensaje ajeno en un grupo: deja sitio para la foto.
    pub grupo: bool,
    /// Empieza un día nuevo.
    pub dia: bool,
}

pub struct Fila {
    pub m: Mensaje,
    pub sitio: Sitio,
    /// La tarjeta a la vista de un carrusel.
    pub hoja: usize,
    /// Si encabeza un álbum: en qué filas están sus fotos, en su orden.
    pub album: Vec<usize>,
    /// La fila que encabeza el álbum donde ya se ve esta, que no ocupa nada.
    pub bajo: Option<usize>,
    /// Lo que dice el álbum entero: textos, reacciones y si ya llegó.
    junto: Option<Box<Mensaje>>,
    medida: Option<Medida>,
}

/// Una foto de un álbum, para pintarla.
pub struct Pieza<'a> {
    /// En qué fila está.
    pub i: usize,
    pub m: &'a Mensaje,
    pub bajando: bool,
    pub fallo: Option<&'a str>,
    /// Elegida con el teclado, o a la que se acaba de saltar.
    pub marcada: bool,
}
/// De un álbum se ven hasta cuatro; la última dice cuántas faltan.
const A_LA_VISTA: usize = 4;
const ENTRE_FOTOS: f32 = 3.0;

/// Dónde va cada foto de un álbum, y lo que ocupan todas.
fn casillas(n: usize, ancho: f32) -> (Vec<Rect>, Vec2) {
    let l = (ancho - ENTRE_FOTOS) / 2.0;
    let p = l + ENTRE_FOTOS;
    let caja = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, y), vec2(w, h));
    match n {
        0..=2 => (vec![caja(0.0, 0.0, l, l * 1.25), caja(p, 0.0, l, l * 1.25)], vec2(ancho, l * 1.25)),
        3 => (vec![caja(0.0, 0.0, l, ancho), caja(p, 0.0, l, l), caja(p, p, l, l)], vec2(ancho, ancho)),
        _ => (vec![caja(0.0, 0.0, l, l), caja(p, 0.0, l, l), caja(0.0, p, l, l), caja(p, p, l, l)], vec2(ancho, ancho)),
    }
}

/// Un solo mensaje con lo que dicen todos los de un álbum.
fn junta<'a>(v: impl Iterator<Item = &'a Mensaje>) -> Option<Mensaje> {
    let mut v = v;
    let mut j = Mensaje { mini: vec![], archivo: None, ..v.next()?.clone() };
    for m in v {
        if !m.texto.is_empty() {
            j.texto = if j.texto.is_empty() { m.texto.clone() } else { format!("{}\n{}", j.texto, m.texto) };
        }
        for n in &m.nombra {
            if !j.nombra.contains(n) {
                j.nombra.push(n.clone());
            }
        }
        for (e, n) in &m.reacciones {
            match j.reacciones.iter_mut().find(|x| x.0 == *e) {
                Some(x) => x.1 += n,
                None => j.reacciones.push((e.clone(), *n)),
            }
        }
        // «No se envió» manda; si no, lo que le falte a la más atrasada.
        j.entrega = j.entrega.min(m.entrega);
        j.cita = j.cita.or_else(|| m.cita.clone());
        (j.editado, j.destacado) = (j.editado || m.editado, j.destacado || m.destacado);
    }
    j.reacciones.sort_by(|a, b| b.1.cmp(&a.1));
    Some(j)
}

/// Reúne en la primera las fotos que llegaron en un mismo álbum. No tienen que
/// venir seguidas: en un grupo alguien puede escribir en medio.
pub fn une_albumes(filas: &mut [Fila]) {
    let mut v: Vec<Vec<usize>> = vec![];
    let mut donde: HashMap<(&str, &str), usize> = HashMap::new();
    for (i, f) in filas.iter().enumerate().filter(|(_, f)| !f.m.album.is_empty() && matches!(f.m.tipo, Tipo::Imagen | Tipo::Video)) {
        // Con el autor: nadie mete fotos en el álbum de otro.
        let k = *donde.entry((&f.m.album, &f.m.autor)).or_insert_with(|| {
            v.push(vec![]);
            v.len() - 1
        });
        v[k].push(i);
    }
    let mut es: HashMap<usize, (Vec<usize>, Option<usize>, Option<Box<Mensaje>>)> = HashMap::new();
    for mut a in v.into_iter().filter(|a| a.len() > 1) {
        let primera = a[0];
        a.sort_by_key(|i| (filas[*i].m.lugar, *i));
        for i in &a[..] {
            if *i != primera {
                es.insert(*i, (vec![], Some(primera), None));
            }
        }
        let junto = junta(a.iter().map(|i| &filas[*i].m)).map(Box::new);
        es.insert(primera, (a, None, junto));
    }
    for (i, f) in filas.iter_mut().enumerate() {
        let (album, bajo, junto) = es.remove(&i).unwrap_or_default();
        if (&album, bajo, &junto) != (&f.album, f.bajo, &f.junto) {
            (f.album, f.bajo, f.junto, f.medida) = (album, bajo, junto, None);
        }
    }
}

struct Medida {
    ancho_dado: f32,
    alto: f32,
    /// Tamaño del globo, sin separador de día ni reacciones.
    globo: Vec2,
    dia: Option<Arc<Galley>>,
    autor: Option<Arc<Galley>>,
    cita: Option<Citado>,
    medio: Option<Vec2>,
    detalle: Option<(Arc<Galley>, Arc<Galley>)>,
    texto: Option<Arc<Galley>>,
    enlaces: Vec<(Range<usize>, String)>,
    menciones: Vec<(Range<usize>, String)>,
    hora: Arc<Galley>,
    /// La hora cabe al lado del último renglón.
    hora_al_lado: bool,
    reacciones: Option<Arc<Galley>>,
    partes: Partes,
}

/// Lo citado: quién, qué y su foto al final.
struct Citado {
    quien: Arc<Galley>,
    que: Arc<Galley>,
    foto: bool,
    tam: Vec2,
}
/// Lado de la foto de una cita.
const FOTO_CITA: f32 = 46.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Accion {
    Ver,
    Abrir,
    Descargar,
    Enlace(String),
    IrA(String),
    Responder,
    Copiar(String),
    Reaccionar(String),
    Eliminar,
    Reintentar,
    GuardarComo,
    /// La imagen de ese archivo, al portapapeles.
    CopiarImagen(PathBuf),
    Editar,
    Reenviar,
    ReenviarAlbum,
    GuardarAlbum,
    EliminarAlbum,
    GuardarSticker,
    /// Abrir todos los emojis para reaccionar.
    MasReacciones,
    /// Tocar o pausar un audio.
    Oir,
    /// Mover el audio a esa parte, de 0 a 1.
    Saltar(f32),
    Velocidad,
    /// Un botón del mensaje: (hoja, botón).
    Pulsar(usize, usize),
    /// Ver los renglones de una lista.
    Lista(usize, usize),
    Votar(usize),
    /// Abrir la página que trae, aislada.
    Html,
    AbrirUnaVez,
    /// A un número con WhatsApp.
    Escribirle(String),
    /// Tocaron una mención: el número que lleva.
    Quien(String),
    Destacar(bool),
    Transcribir,
    /// Pasar a esa tarjeta de un carrusel.
    Hoja(usize),
    /// La foto de esa tarjeta, en grande.
    VerHoja(usize),
    /// Entrar al grupo al que invita ese botón.
    Entrar(usize),
}

/// Nombres conocidos, por JID.
pub struct Nombres<'a>(pub &'a HashMap<String, String>);
impl Nombres<'_> {
    pub fn de(&self, jid: &str) -> String {
        self.0.get(jid).cloned().unwrap_or_else(|| idkchat_motor::nombre_de_jid(jid))
    }
    /// Cómo se nombra a alguien: su nombre o, si no, su teléfono. Un `@lid`
    /// no se enseña nunca.
    pub fn llama(&self, n: &Nombrado) -> String {
        if n.yo {
            return "Tú".into();
        }
        self.0.get(&n.jid).cloned().unwrap_or_else(|| if n.jid.ends_with("@lid") { ANONIMO.into() } else { idkchat_motor::nombre_de_jid(&n.jid) })
    }
    /// A quién se nombra con `@573…`. `None`: es un número cualquiera.
    pub fn mencion(&self, num: &str, nombra: &[Nombrado]) -> Option<String> {
        nombra.iter().find(|n| n.num == num).map(|n| self.llama(n))
    }
    /// En una línea y sin marcas de formato.
    pub fn plano(&self, t: &str, nombra: &[Nombrado]) -> String {
        formato::plano(t, &|n| self.mencion(n, nombra))
    }
    /// Con los nombres puestos y las marcas intactas.
    pub fn copia(&self, t: &str, nombra: &[Nombrado]) -> String {
        formato::con_nombres(t, &|n| self.mencion(n, nombra))
    }
    /// Lo que dice un aviso; en un grupo empieza por quién escribe.
    pub fn aviso(&self, autor: &str, t: &str, nombra: &[Nombrado]) -> String {
        let t = self.plano(t, nombra);
        if autor.is_empty() { t } else { format!("{autor}: {t}") }
    }
}

/// Cómo va el audio que se está oyendo.
#[derive(Clone, Copy)]
pub struct Oyendo {
    pub parte: f32,
    pub segundos: f64,
    pub sonando: bool,
    pub vel: f32,
}

pub struct Contexto<'a> {
    pub pal: Paleta,
    pub estilo: Estilo,
    pub trama: &'a egui::TextureHandle,
    pub imagenes: &'a mut Imagenes,
    pub bajando: bool,
    pub fallo: Option<&'a str>,
    pub resaltado: bool,
    /// Elegido con el teclado.
    pub elegido: bool,
    /// Había un menú abierto: el clic que lo cierra no hace nada más.
    pub menu: bool,
    /// Las fotos, si es un álbum.
    pub piezas: Vec<Pieza<'a>>,
    /// De qué fila es lo que se pidió, si no es de la que se pinta.
    pub toca: Option<usize>,
    pub audio: Option<Oyendo>,
    /// El cuadro actual de un GIF que se está reproduciendo.
    pub gif: Option<(egui::TextureId, Vec2)>,
}

pub fn local(hora: i64) -> DateTime<Local> {
    Local.timestamp_opt(hora, 0).single().unwrap_or_default()
}
pub fn hora_corta(hora: i64) -> String {
    let t = local(hora);
    use chrono::Timelike;
    let (tarde, h) = t.hour12();
    format!("{h}:{:02} {}", t.minute(), if tarde { "p. m." } else { "a. m." })
}
pub const DIAS: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
pub const MESES: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];

pub fn dia_largo(hora: i64, ahora: i64) -> String {
    let (d, h) = (local(hora).date_naive(), local(ahora).date_naive());
    match (h - d).num_days() {
        0 => "Hoy".into(),
        1 => "Ayer".into(),
        2..=6 => {
            let n = DIAS[d.weekday().num_days_from_monday() as usize];
            n[..1].to_uppercase() + &n[1..]
        }
        _ => {
            let mes = MESES[d.month0() as usize];
            if d.year() == h.year() { format!("{} de {mes}", d.day()) } else { format!("{} de {mes} de {}", d.day(), d.year()) }
        }
    }
}
/// Para la lista de chats: la hora si es hoy, si no el día.
pub fn cuando(hora: i64, ahora: i64) -> String {
    let (d, h) = (local(hora).date_naive(), local(ahora).date_naive());
    match (h - d).num_days() {
        0 => hora_corta(hora),
        1 => "Ayer".into(),
        2..=6 => DIAS[d.weekday().num_days_from_monday() as usize].into(),
        _ => format!("{}/{}/{:02}", d.day(), d.month(), d.year() % 100),
    }
}
/// «14 de marzo, 3:00 p. m.», con el año si no es este.
pub fn dia_y_hora(hora: i64) -> String {
    let t = local(hora);
    let de = if t.year() == Local::now().year() { String::new() } else { format!(" de {}", t.year()) };
    format!("{} de {}{de}, {}", t.day(), MESES[t.month0() as usize], hora_corta(hora))
}
pub fn peso(b: u64) -> String {
    match b {
        0 => String::new(),
        1..=999 => format!("{b} B"),
        1_000..=999_999 => format!("{} KB", b / 1000),
        _ => format!("{:.1} MB", b as f64 / 1e6),
    }
}
pub fn duracion(s: u32) -> String {
    format!("{}:{:02}", s / 60, s % 60)
}

fn recorte(job: &mut LayoutJob, filas: usize) {
    job.wrap.max_rows = filas;
    job.wrap.break_anywhere = false;
}
fn una_linea(ui: &Ui, t: &str, f: egui::FontId, ancho: f32, filas: usize) -> Arc<Galley> {
    let mut j = LayoutJob::simple(t.to_owned(), f, Color32::PLACEHOLDER, ancho);
    recorte(&mut j, filas);
    ui.fonts_mut(|x| x.layout_job(j))
}

/// Un texto con sus negritas, su código y sus enlaces subrayados.
pub fn con_formato(x: &formato::Texto, k: f32, ancho: f32) -> LayoutJob {
    let mut j = LayoutJob { wrap: egui::text::TextWrapping { max_width: ancho, ..Default::default() }, ..Default::default() };
    let base = egui::TextFormat { font_id: tema::normal(14.5 * k), color: Color32::PLACEHOLDER, line_height: Some(20.0 * k), ..Default::default() };
    let mut i = 0;
    for (t, e) in &x.tramos {
        let mut f = base.clone();
        if e & formato::CODIGO != 0 {
            f.font_id = egui::FontId::monospace(13.0 * k);
        } else if e & formato::NEGRITA != 0 {
            f.font_id = tema::fuerte(14.5 * k);
        }
        f.italics = e & (formato::CURSIVA | formato::CITA) != 0;
        if e & formato::TACHADO != 0 {
            f.strikethrough = Stroke::new(1.2, Color32::PLACEHOLDER);
        }
        // Cada tramo se parte donde empieza y termina un enlace.
        let car: Vec<char> = t.chars().collect();
        let mut k = 0;
        while k < car.len() {
            let aqui = x.enlaces.iter().find(|(r, _)| r.contains(&(i + k)));
            let fin = match aqui {
                Some((r, _)) => r.end - i,
                None => x.enlaces.iter().map(|(r, _)| r.start).find(|s| *s > i + k).map(|s| s - i).unwrap_or(car.len()),
            }
            .min(car.len());
            let mut g = f.clone();
            if aqui.is_some() {
                g.underline = Stroke::new(1.0, Color32::PLACEHOLDER);
            }
            j.append(&car[k..fin].iter().collect::<String>(), 0.0, g);
            k = fin;
        }
        i += car.len();
    }
    j
}

/// Lo que ocupan esas letras, un rectángulo por renglón.
pub fn renglones(g: &Galley, r: &Range<usize>) -> Vec<Rect> {
    let mut v = vec![];
    let mut i = 0;
    for f in &g.rows {
        let n = f.glyphs.len();
        let (a, b) = (r.start.max(i), r.end.min(i + n));
        if a < b {
            let (p, q) = (&f.glyphs[a - i], &f.glyphs[b - i - 1]);
            v.push(Rect::from_min_max(pos2(f.pos.x + p.pos.x, f.pos.y), pos2(f.pos.x + q.max_x(), f.pos.y + f.size.y)));
        }
        i += n + usize::from(f.ends_with_newline);
    }
    v
}

/// Cuando un mensaje son solo unos pocos emojis, se muestran grandes. Una
/// familia o una bandera son varias letras, pero un solo emoji.
fn solo_emojis(t: &str) -> bool {
    use unicode_segmentation::UnicodeSegmentation;
    let suyo = |c: char| matches!(c as u32, 0x200d | 0xfe0f | 0x20e3 | 0x2190..=0x2bff | 0x1f000..=0x1faff | 0xe0020..=0xe007f);
    t.chars().all(|c| c.is_whitespace() || suyo(c)) && (1..=3).contains(&t.graphemes(true).filter(|g| !g.trim().is_empty()).count())
}

impl Fila {
    pub fn nueva(m: Mensaje) -> Fila {
        Fila { m, sitio: Sitio::default(), hoja: 0, album: vec![], bajo: None, junto: None, medida: None }
    }
    /// Lo que dice la burbuja: su mensaje, o el álbum entero.
    fn visto(&self) -> &Mensaje {
        self.junto.as_deref().unwrap_or(&self.m)
    }
    pub fn cambia(&mut self) {
        self.medida = None;
    }
    pub fn pon_sitio(&mut self, s: Sitio) {
        if self.sitio != s {
            self.sitio = s;
            self.medida = None;
        }
    }

    /// Alto total que ocupa en la conversación.
    pub fn alto(&mut self, ui: &Ui, ancho: f32, ahora: i64, nombres: &Nombres, e: &Estilo) -> f32 {
        if self.bajo.is_some() {
            return 0.0;
        }
        if self.medida.as_ref().is_none_or(|x| (x.ancho_dado - ancho).abs() > 0.5) {
            self.medida = Some(self.mide(ui, ancho, ahora, nombres, e));
        }
        self.medida.as_ref().map(|x| x.alto).unwrap_or(0.0)
    }

    fn mide(&self, ui: &Ui, ancho: f32, ahora: i64, nombres: &Nombres, est: &Estilo) -> Medida {
        let m = self.visto();
        let (k, relleno) = (est.k, est.relleno());
        let max = ((ancho - 2.0 * MARGEN - if self.sitio.grupo { SANGRIA } else { 0.0 }) * 0.72).clamp(160.0, 520.0);
        let util = max - 2.0 * relleno.x;
        // Un sticker va suelto, salvo que responda a algo: ahí lleva globo.
        let sticker = m.tipo == Tipo::Sticker;
        let suelto = sticker && m.cita.is_none();

        let etiqueta = format!("{}{}{}", if m.destacado { "★ " } else { "" }, if m.editado { "editado · " } else { "" }, hora_corta(m.hora));
        let hora = ui.fonts_mut(|f| f.layout_no_wrap(etiqueta, tema::normal(10.5), Color32::PLACEHOLDER));
        // Espacio para las marcas de entrega.
        let ancho_hora = hora.size().x + if m.mio && m.tipo != Tipo::Eliminado { 21.0 } else { 0.0 };

        let dia = self.sitio.dia.then(|| ui.fonts_mut(|f| f.layout_no_wrap(dia_largo(m.hora, ahora), tema::fuerte(11.5), Color32::PLACEHOLDER)));
        let autor = self.sitio.autor.then(|| una_linea(ui, &nombres.de(&m.autor), tema::fuerte(12.5 * k), util, 1));

        let mut medio = None;
        let mut detalle = None;
        let datos = m.medio.clone().unwrap_or_default();
        match m.tipo {
            _ if !self.album.is_empty() => medio = Some(casillas(self.album.len(), util.min(320.0)).1),
            Tipo::Imagen | Tipo::Video | Tipo::Gif => {
                let (a, b) = if datos.ancho > 0 && datos.alto > 0 { (datos.ancho as f32, datos.alto as f32) } else { (4.0, 3.0) };
                // Ni tiras delgadísimas ni fotos que tapen la conversación.
                let aspecto = (a / b).clamp(0.45, 2.4);
                let w = (320.0f32).min(util).min(340.0 * aspecto).max(140.0);
                medio = Some(vec2(w, (w / aspecto).min(340.0)));
            }
            Tipo::Sticker => medio = Some(vec2(148.0, 148.0)),
            Tipo::Documento | Tipo::Audio | Tipo::Voz => {
                let (t, d) = match m.tipo {
                    Tipo::Documento => {
                        let ext = std::path::Path::new(&datos.nombre).extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
                        let n = if datos.nombre.is_empty() { "Documento".to_owned() } else { datos.nombre.clone() };
                        (n, [ext, peso(datos.bytes)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "))
                    }
                    t => (t.resumen().to_owned(), duracion(datos.segundos)),
                };
                detalle = Some((una_linea(ui, &t, tema::fuerte(13.5), util - 46.0, 1), una_linea(ui, &d, tema::normal(11.5), util - 46.0, 1)));
                medio = Some(if m.tipo == Tipo::Documento { vec2(210f32.min(util), 40.0) } else { vec2(252f32.min(util), 42.0) });
            }
            _ => {}
        }

        let cuerpo = match m.tipo {
            _ if m.extra != Default::default() && especial::cuerpo(m).is_some() => especial::cuerpo(m).unwrap_or_default(),
            Tipo::Eliminado => if m.mio { "Eliminaste este mensaje".to_owned() } else { "Se eliminó este mensaje".to_owned() },
            Tipo::UnaVez => "Mensaje de una sola vista. Ábrelo en tu teléfono.".to_owned(),
            Tipo::Desconocido => "Mensaje no compatible todavía".to_owned(),
            Tipo::Contacto => format!("Contacto: {}", m.texto),
            Tipo::Interactivo if m.texto.is_empty() => m.tipo.resumen().to_owned(),
            Tipo::Voz | Tipo::Audio if m.texto.is_empty() => m.transcrito.clone(),
            _ => m.texto.clone(),
        };
        let aviso = matches!(m.tipo, Tipo::Eliminado | Tipo::UnaVez | Tipo::Desconocido) || (matches!(m.tipo, Tipo::Voz | Tipo::Audio) && m.texto.is_empty());
        let (mut enl, mut menciones) = (vec![], vec![]);
        let ancho_texto = medio.filter(|_| detalle.is_none() && !sticker).map(|x| x.x).unwrap_or(util);
        let texto = (!cuerpo.is_empty()).then(|| {
            let grande = m.tipo == Tipo::Texto && m.cita.is_none() && solo_emojis(&cuerpo);
            let fuente = tema::normal(k * if grande { 34.0 } else if aviso { 13.0 } else { 14.5 });
            let mut j = LayoutJob { wrap: egui::text::TextWrapping { max_width: ancho_texto, ..Default::default() }, ..Default::default() };
            let base = egui::TextFormat { font_id: fuente.clone(), color: Color32::PLACEHOLDER, line_height: (!grande).then_some(20.0 * k), italics: aviso, ..Default::default() };
            if aviso || grande {
                j.append(&cuerpo, 0.0, base);
            } else {
                let x = formato::lee(&cuerpo, &|n| nombres.mencion(n, &m.nombra));
                j = con_formato(&x, k, ancho_texto);
                (enl, menciones) = (x.enlaces, x.menciones);
            }
            ui.fonts_mut(|f| f.layout_job(j))
        });

        let partes = especial::mide(ui, m, util, texto.as_ref().map(|t| t.size().x).unwrap_or(0.0), self.hoja, k, &|j| nombres.de(j), &|n| nombres.mencion(n, &m.nombra));
        let cita = m.cita.as_ref().map(|c| {
            let foto = !c.mini.is_empty() || c.archivo.is_some();
            // Junto a un sticker, una cita muy ancha se ve enorme.
            let cabe = if sticker { util.min(290.0) } else { util } - 22.0 - if foto { FOTO_CITA + 8.0 } else { 0.0 };
            let quien = una_linea(ui, &nombres.de(&c.autor), tema::fuerte(12.0 * k), cabe, 1);
            let que = una_linea(ui, &if c.texto.is_empty() { "Mensaje".to_owned() } else { nombres.plano(&c.texto, &c.nombra) }, tema::normal(12.5 * k), cabe, 3);
            let w = quien.size().x.max(que.size().x) + 22.0;
            let alto = quien.size().y + que.size().y + 10.0;
            let tam = if foto { vec2(w + FOTO_CITA + 8.0, alto.max(FOTO_CITA)) } else { vec2(w, alto) };
            Citado { quien, que, foto, tam }
        });

        // Ancho del contenido.
        let mut w: f32 = 0.0;
        let mut h: f32 = 0.0;
        if let Some(a) = &autor {
            w = w.max(a.size().x);
            h += a.size().y + 3.0;
        }
        if let Some(c) = &cita {
            w = w.max(c.tam.x);
            h += c.tam.y + 6.0;
        }
        if let Some(x) = medio {
            w = w.max(match &detalle {
                Some((a, b)) => x.x.max(46.0 + a.size().x.max(b.size().x)),
                None => x.x,
            });
            h += x.y;
        }
        for c in [&partes.arriba, &partes.abajo].into_iter().flatten() {
            w = w.max(c.tam.x);
        }
        if let Some(a) = &partes.arriba {
            h += a.tam.y + 7.0;
        }
        let mut hora_al_lado = false;
        match &texto {
            Some(t) => {
                if medio.is_some() {
                    h += 7.0;
                }
                w = w.max(t.size().x);
                let ultima = t.rows.last().map(|r| r.rect().width()).unwrap_or(0.0);
                h += t.size().y;
                if let Some(a) = &partes.abajo {
                    h += a.tam.y + 7.0 + 18.0;
                } else if ultima + 12.0 + ancho_hora <= w.max((ultima + 12.0 + ancho_hora).min(util)) {
                    w = w.max(ultima + 12.0 + ancho_hora);
                    hora_al_lado = true;
                } else {
                    h += 14.0;
                }
            }
            // Una foto sin texto lleva la hora encima.
            None if medio.is_some() && detalle.is_none() && (suelto || !sticker) => hora_al_lado = true,
            None => h += 15.0 + partes.abajo.as_ref().map(|a| a.tam.y + 3.0).unwrap_or(0.0),
        }
        w = w.max(ancho_hora);
        let globo = if suelto { vec2(148.0, h) } else { vec2(w, h) + relleno * 2.0 };

        let reacciones = (!m.reacciones.is_empty()).then(|| {
            let t = m.reacciones.iter().map(|(e, n)| if *n > 1 { format!("{e} {n}") } else { e.clone() }).collect::<Vec<_>>().join("  ");
            ui.fonts_mut(|f| f.layout_no_wrap(t, tema::normal(13.0), Color32::PLACEHOLDER))
        });
        let alto = globo.y + est.separa(self.sitio.primero) + if dia.is_some() { 44.0 } else { 0.0 } + if reacciones.is_some() { 19.0 } else { 0.0 };
        Medida { ancho_dado: ancho, alto, globo, dia, autor, cita, medio, detalle, texto, enlaces: enl, menciones, hora, hora_al_lado, reacciones, partes }
    }

    /// Pinta la fila dentro de `r` y devuelve lo que la persona pidió.
    pub fn pinta(&self, ui: &mut Ui, r: Rect, cx: &mut Contexto) -> Option<Accion> {
        let x = self.medida.as_ref()?;
        let m = self.visto();
        let piezas = std::mem::take(&mut cx.piezas);
        // Lo que se le hace a un álbum fuera de sus fotos va a la que lleva el
        // texto, o a la primera; un reintento, a una que no salió.
        let de_quien = |falla: bool| {
            let p = if falla { piezas.iter().find(|p| p.m.entrega == Entrega::Fallo) } else { piezas.iter().find(|p| !p.m.texto.is_empty()) };
            p.or(piezas.first())
        };
        let suyo = de_quien(false).map_or(m, |p| p.m);
        cx.toca = de_quien(false).map(|p| p.i);
        let pal = cx.pal;
        let p = ui.painter().clone();
        let id = ui.scope_id().with((&m.chat, &m.id));
        let mut y = r.top();
        let mut acc = None;
        let mut del_menu = None;

        if let Some(d) = &x.dia {
            let c = pos2(r.center().x, y + 24.0);
            let caja = Rect::from_center_size(c, d.size() + vec2(24.0, 10.0));
            let linea = Stroke::new(1.0, pal.linea);
            p.hline(r.left() + MARGEN..=caja.left() - 10.0, c.y, linea);
            p.hline(caja.right() + 10.0..=r.right() - MARGEN, c.y, linea);
            if cx.estilo.foto {
                p.rect_filled(caja, 9, pal.fondo);
            }
            p.galley(caja.center() - d.size() / 2.0, d.clone(), pal.tenue);
            y += 44.0;
        }
        y += cx.estilo.separa(self.sitio.primero);
        let relleno = cx.estilo.relleno();

        let g = if m.mio { Rect::from_min_size(pos2(r.right() - MARGEN - x.globo.x, y), x.globo) } else { Rect::from_min_size(pos2(r.left() + MARGEN + if self.sitio.grupo { SANGRIA } else { 0.0 }, y), x.globo) };
        let resp = ui.interact(g, id, Sense::click());
        if cx.resaltado {
            p.rect_filled(Rect::from_x_y_ranges(r.x_range(), g.y_range().expand(4.0)), 0, pal.trama.gamma_multiply(3.0));
        }

        if cx.elegido {
            let punta = if self.sitio.primero && (m.tipo != Tipo::Sticker || m.cita.is_some()) { COLA } else { 0.0 };
            let r = if m.mio { g.with_max_x(g.right() + punta) } else { g.with_min_x(g.left() - punta) };
            p.rect_stroke(r.expand(4.0), cx.estilo.esquina(), Stroke::new(2.5, pal.texto), StrokeKind::Middle);
        }
        let sticker = m.tipo == Tipo::Sticker;
        let suelto = sticker && m.cita.is_none();
        let (fondo, tinta, suave) = if suelto {
            (Color32::TRANSPARENT, pal.texto, pal.tenue)
        } else if m.mio {
            (pal.realce, pal.sobre_realce, pal.sobre_tenue)
        } else {
            (pal.panel, pal.texto, pal.tenue)
        };
        if !suelto {
            globo(&p, g, m.mio, self.sitio.primero, cx.estilo.esquina(), fondo, if m.mio && !pal.borde_propio { Stroke::NONE } else { Stroke::new(1.5, pal.texto) });
            // Me nombran a mí: una banda al margen, que se ve de reojo.
            if !m.mio && m.nombra.iter().any(|n| n.yo) {
                p.rect_filled(Rect::from_min_max(pos2(g.right() + 6.0, g.top()), pos2(g.right() + 10.0, g.bottom())), 2, pal.texto);
            }
        }

        let dentro = if suelto { g } else { g.shrink2(relleno) };
        let mut c = dentro.min;
        if let Some(a) = &x.autor {
            p.galley(c, a.clone(), tinta);
            c.y += a.size().y + 3.0;
        }
        if let (Some(k), Some(cita)) = (&x.cita, &m.cita) {
            let alto = k.tam.y;
            let caja = Rect::from_min_size(c, vec2(dentro.width(), alto));
            let rc = ui.interact(caja, id.with("cita"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            p.rect_filled(caja, 3, tinta.gamma_multiply(if rc.hovered() { 0.14 } else { 0.08 }));
            p.rect_filled(Rect::from_min_size(caja.min, vec2(3.0, alto)), 1, tinta);
            p.galley(caja.min + vec2(11.0, 4.0), k.quien.clone(), tinta);
            p.galley(caja.min + vec2(11.0, 5.0 + k.quien.size().y), k.que.clone(), suave);
            if k.foto {
                let r = caja.with_min_x(caja.right() - FOTO_CITA);
                let i = match &cita.archivo {
                    Some(a) => cx.imagenes.archivo(a, 160.0),
                    None => cx.imagenes.pide(Fuente::Dentro(format!("{}|{}|cita", m.chat, m.id)), 160.0, || Some(cita.mini.clone())),
                };
                if let Some((t, tam)) = i.map(|i| (i.cuadro(ui.ctx()), i.tam)) {
                    pinta_foto(&p, r, t, tam, 3, cita.archivo.is_some());
                }
            }
            if rc.clicked() {
                acc = Some(Accion::IrA(cita.id.clone()));
            }
            c.y += alto + 6.0;
        }
        // En un globo más ancho, el sticker va al centro.
        let corre = if sticker { (dentro.width() - 148.0) / 2.0 } else { 0.0 };
        if let Some(t) = x.medio {
            let caja = Rect::from_min_size(c + vec2(corre, 0.0), vec2(if x.detalle.is_some() { dentro.width() } else { t.x }, t.y));
            if piezas.is_empty() {
                let rm = ui.interact(caja, id.with("medio"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                if matches!(m.tipo, Tipo::Voz | Tipo::Audio) {
                    self.pinta_audio(ui, &p, caja, cx, tinta, suave, id, &rm, &mut acc);
                } else {
                    pinta_medio(ui, &p, caja, m, &x.detalle, cx, tinta, suave);
                    if m.suena() {
                        let suena = cx.audio.is_some_and(|a| a.sonando);
                        rm.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if suena { "Callar el sticker" } else { "Oír el sticker" }));
                    }
                    if rm.clicked() {
                        acc = Some(al_tocar(m));
                    }
                }
                menu(&rm, m, &mut del_menu);
            } else {
                pinta_album(ui, &p, caja, &piezas, cx, (tinta, suave), id, &mut acc, &mut del_menu);
            }
            c.y += t.y;
        }
        if let Some(a) = &x.partes.arriba {
            let t = a.pinta(ui, &p, c, m, cx, tinta, suave, id.with("arriba"), &mut |r| menu(r, m, &mut del_menu));
            acc = acc.or(t);
            c.y += a.tam.y + 7.0;
        }
        if let Some(t) = &x.texto {
            if x.medio.is_some() {
                c.y += 7.0;
            }
            let color = if matches!(m.tipo, Tipo::Eliminado | Tipo::UnaVez | Tipo::Desconocido) { suave } else { tinta };
            let sobre = resp.hover_pos().filter(|r| Rect::from_min_size(c, t.size()).contains(*r)).map(|r| r - c);
            for (r, num) in &x.menciones {
                let yo = m.nombra.iter().any(|n| n.yo && n.num == *num);
                let cajas = renglones(t, r);
                let encima = !yo && sobre.is_some_and(|s| cajas.iter().any(|k| k.contains(s.to_pos2())));
                if yo || encima {
                    for k in &cajas {
                        p.rect_filled(k.translate(c.to_vec2()).expand2(vec2(2.0, 0.0)), 3, tinta.gamma_multiply(if yo { 0.18 } else { 0.1 }));
                    }
                }
                if encima {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        acc = Some(Accion::Quien(num.clone()));
                    }
                }
            }
            p.galley(c, t.clone(), color);
            if !x.enlaces.is_empty()
                && let Some(raton) = sobre
            {
                let i = t.cursor_from_pos(raton).index;
                if let Some((_, u)) = x.enlaces.iter().find(|(r, _)| r.contains(&usize::from(i))) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        acc = Some(Accion::Enlace(u.clone()));
                    }
                }
            }
            c.y += t.size().y + 7.0;
        }
        if let Some(a) = &x.partes.abajo {
            let t = a.pinta(ui, &p, c, m, cx, tinta, suave, id.with("abajo"), &mut |r| menu(r, m, &mut del_menu));
            acc = acc.or(t);
        }

        // Hora y marcas de entrega.
        let marcas = m.mio && m.tipo != Tipo::Eliminado;
        let ancho = x.hora.size().x + if marcas { 21.0 } else { 0.0 };
        let sobre_foto = x.hora_al_lado && x.texto.is_none();
        let fin = if sobre_foto { g.max - vec2(if sticker { 2.0 } else { relleno.x + 8.0 }, if sticker { 0.0 } else { relleno.y + 7.0 }) } else { dentro.max };
        let ph = fin - vec2(ancho, x.hora.size().y);
        let color = if sobre_foto {
            let caja = Rect::from_min_max(ph, fin).expand2(vec2(7.0, 3.0));
            p.rect_filled(caja, 9, if sticker { pal.fondo } else { Color32::from_black_alpha(170) });
            if sticker { pal.tenue } else { Color32::WHITE }
        } else {
            suave
        };
        p.galley(ph, x.hora.clone(), color);
        if marcas {
            pinta_entrega(&p, pos2(fin.x - 16.0, ph.y + x.hora.size().y / 2.0), m.entrega, color, if suelto { pal.texto } else if sobre_foto { Color32::WHITE } else { tinta });
        }
        if m.entrega == Entrega::Fallo && m.mio {
            let c = pos2(g.left() - 18.0, g.center().y);
            let rr = ui.interact(Rect::from_center_size(c, vec2(26.0, 26.0)), id.with("fallo"), Sense::click()).on_hover_text("No se envió. Toca para reintentar.");
            p.circle(c, 10.0, pal.fondo, Stroke::new(1.5, pal.texto));
            p.text(c, egui::Align2::CENTER_CENTER, "!", tema::fuerte(14.0), pal.texto);
            if rr.clicked() {
                acc = Some(Accion::Reintentar);
                cx.toca = de_quien(true).map(|p| p.i);
            }
        }

        if let Some(t) = &x.reacciones {
            let tam = t.size() + vec2(16.0, 6.0);
            let min = if m.mio { pos2(g.right() - tam.x - 8.0, g.bottom() - 6.0) } else { pos2(g.left() + 8.0, g.bottom() - 6.0) };
            let caja = Rect::from_min_size(min, tam);
            p.rect(caja, 12, pal.fondo, Stroke::new(1.5, pal.texto), StrokeKind::Inside);
            p.galley(caja.min + vec2(8.0, 3.0), t.clone(), pal.texto);
        }

        let habia = del_menu.is_some();
        menu(&resp, suyo, &mut del_menu);
        if !habia && del_menu.is_some() {
            cx.toca = de_quien(false).map(|p| p.i);
        }
        if resp.double_clicked() && acc.is_none() && m.tipo != Tipo::Eliminado {
            acc = Some(Accion::Responder);
        }
        del_menu.or(acc.filter(|_| !cx.menu))
    }

    #[allow(clippy::too_many_arguments)]
    fn pinta_audio(&self, ui: &Ui, p: &Painter, r: Rect, cx: &Contexto, tinta: Color32, suave: Color32, id: egui::Id, toque: &Response, acc: &mut Option<Accion>) {
        let m = &self.m;
        let d = m.medio.clone().unwrap_or_default();
        let c = pos2(r.left() + 18.0, r.center().y);
        let dentro = if m.mio { cx.pal.realce } else { cx.pal.panel };
        p.circle(c, 17.0, tinta, Stroke::NONE);
        let suena = cx.audio.is_some_and(|a| a.sonando);
        if cx.bajando {
            espera(p, ui, c, 9.0, dentro);
        } else if suena {
            for k in [-1.0, 1.0] {
                p.rect_filled(Rect::from_center_size(c + vec2(k * 3.6, 0.0), vec2(3.6, 13.0)), 1, dentro);
            }
        } else if m.archivo.is_none() {
            flecha(p, c, dentro);
        } else {
            triangulo(p, c + vec2(0.5, 0.0), 7.0, dentro);
        }

        let barra = Rect::from_min_max(pos2(r.left() + 46.0, r.top() + 1.0), pos2(r.right() - 2.0, r.top() + 25.0));
        let parte = cx.audio.map(|a| a.parte).unwrap_or(0.0);
        if d.onda.is_empty() {
            let y = barra.center().y;
            let x = barra.left() + barra.width() * parte;
            p.hline(barra.x_range(), y, Stroke::new(2.0, tinta.gamma_multiply(0.3)));
            p.hline(barra.left()..=x, y, Stroke::new(3.0, tinta));
            p.circle_filled(pos2(x, y), 5.0, tinta);
        } else {
            let n = (barra.width() / 4.0) as usize;
            for i in 0..n {
                let v = f32::from(d.onda[i * d.onda.len() / n]) / 100.0;
                let x = barra.left() + (i as f32 + 0.5) * barra.width() / n as f32;
                let h = 3.0 + v * (barra.height() - 3.0);
                let ya = (i as f32 + 0.5) / n as f32 <= parte;
                p.rect_filled(Rect::from_center_size(pos2(x, barra.center().y), vec2(2.4, h)), 1, if ya { tinta } else { tinta.gamma_multiply(0.38) });
            }
        }
        let t = match (cx.fallo, cx.audio) {
            (Some(f), _) => f.to_owned(),
            (_, Some(a)) => format!("{} / {}", duracion(a.segundos as u32), duracion(d.segundos)),
            _ => duracion(d.segundos),
        };
        p.text(pos2(barra.left(), r.top() + 28.0), egui::Align2::LEFT_TOP, t, tema::normal(11.5), suave);
        let mut sobre_vel = false;
        if let Some(a) = cx.audio {
            let caja = Rect::from_min_size(pos2(r.right() - 36.0, r.top() + 26.0), vec2(34.0, 17.0));
            let rv = ui.interact(caja, id.with("vel"), Sense::click()).on_hover_text("Velocidad").on_hover_cursor(egui::CursorIcon::PointingHand);
            p.rect(caja, 8, if rv.hovered() { tinta.gamma_multiply(0.15) } else { Color32::TRANSPARENT }, Stroke::new(1.0, suave), StrokeKind::Inside);
            p.text(caja.center(), egui::Align2::CENTER_CENTER, format!("{}×", a.vel), tema::fuerte(11.0), tinta);
            if rv.clicked() {
                *acc = Some(Accion::Velocidad);
            }
            sobre_vel = rv.hovered();
        }
        if toque.clicked() && !sobre_vel {
            let donde = toque.interact_pointer_pos().unwrap_or(c);
            *acc = Some(if m.archivo.is_none() {
                Accion::Descargar
            } else if cx.audio.is_some() && donde.x > barra.left() - 4.0 && donde.y < barra.bottom() + 2.0 {
                Accion::Saltar(((donde.x - barra.left()) / barra.width()).clamp(0.0, 1.0))
            } else {
                Accion::Oir
            });
        }
    }

}

/// Las fotos de un álbum: cada una se abre, se reacciona y se cita por su
/// cuenta. Lo que se le pida queda dicho en `cx.toca`.
#[allow(clippy::too_many_arguments)]
fn pinta_album<'a>(ui: &Ui, p: &Painter, r: Rect, piezas: &[Pieza<'a>], cx: &mut Contexto<'a>, tintas: (Color32, Color32), id: egui::Id, acc: &mut Option<Accion>, del_menu: &mut Option<Accion>) {
    let n = piezas.len();
    for (k, caja) in casillas(n, r.width()).0.into_iter().enumerate() {
        let caja = caja.translate(r.min.to_vec2());
        // En la última se ve también la elegida de las que no caben.
        let oculta = if k + 1 == A_LA_VISTA { (A_LA_VISTA..n).find(|j| piezas[*j].marcada) } else { None };
        let j = oculta.unwrap_or(k);
        let x = &piezas[j];
        let rm = ui.interact(caja, id.with(("foto", k)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        rm.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {} de {n}", x.m.tipo.resumen(), j + 1)));
        (cx.bajando, cx.fallo) = (x.bajando, x.fallo.filter(|_| x.m.archivo.is_none()));
        pinta_medio(ui, p, caja, x.m, &None, cx, tintas.0, tintas.1);
        let faltan = n.saturating_sub(A_LA_VISTA);
        if k + 1 == A_LA_VISTA && faltan > 0 {
            if oculta.is_none() {
                p.rect_filled(caja, 3, Color32::from_black_alpha(150));
            }
            let (t, f) = if oculta.is_some() { (format!("{} de {n}", j + 1), 13.0) } else { (format!("+{faltan}"), 28.0) };
            let g = p.layout_no_wrap(t, tema::fuerte(f), Color32::WHITE);
            let c = if oculta.is_some() { caja.center_top() + vec2(0.0, 18.0) } else { caja.center() };
            let debajo = Rect::from_center_size(c, g.size());
            if oculta.is_some() {
                p.rect_filled(debajo.expand2(vec2(8.0, 3.0)), 9, Color32::from_black_alpha(190));
            }
            p.galley(debajo.min, g, Color32::WHITE);
        }
        if x.marcada {
            p.rect_stroke(caja, 3, Stroke::new(5.0, Color32::BLACK), StrokeKind::Inside);
            p.rect_stroke(caja.shrink(1.0), 3, Stroke::new(2.5, Color32::WHITE), StrokeKind::Inside);
        }
        if rm.clicked() {
            *acc = Some(al_tocar(x.m));
            cx.toca = Some(x.i);
        }
        let habia = del_menu.is_some();
        menu(&rm, x.m, del_menu);
        if !habia && del_menu.is_some() {
            cx.toca = Some(x.i);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pinta_medio(ui: &Ui, p: &Painter, r: Rect, m: &Mensaje, detalle: &Option<(Arc<Galley>, Arc<Galley>)>, cx: &mut Contexto, tinta: Color32, suave: Color32) {
    if !ui.is_rect_visible(r) {
        return;
    }
    let escala = ui.ctx().pixels_per_point();
    if let Some((a, b)) = detalle {
        let c = pos2(r.left() + 18.0, r.center().y);
        p.circle(c, 17.0, tinta, Stroke::NONE);
        let dentro = if m.mio { cx.pal.realce } else { cx.pal.panel };
        if cx.bajando {
            espera(p, ui, c, 9.0, dentro);
        } else if m.archivo.is_none() {
            flecha(p, c, dentro);
        } else {
            let h = Rect::from_center_size(c, vec2(12.0, 15.0));
            p.rect_stroke(h, 1, Stroke::new(1.6, dentro), StrokeKind::Middle);
            for k in 0..3 {
                p.hline(h.left() + 3.0..=h.right() - 3.0, h.top() + 4.0 + k as f32 * 3.5, Stroke::new(1.2, dentro));
            }
        }
        p.galley(pos2(r.left() + 46.0, r.top() + 2.0), a.clone(), tinta);
        let pos = pos2(r.left() + 46.0, r.top() + 22.0);
        match cx.fallo {
            Some(f) => {
                p.text(pos, egui::Align2::LEFT_TOP, f, tema::normal(11.5), suave);
            }
            None => {
                p.galley(pos, b.clone(), suave);
            }
        }
        return;
    }
    let redondo = if m.tipo == Tipo::Sticker { 0 } else { 3 };
    let lado = r.width().max(r.height()) * escala;
    let foto = matches!(m.tipo, Tipo::Imagen | Tipo::Sticker).then_some(()).and(m.archivo.as_ref()).and_then(|a| cx.imagenes.archivo(a, lado)).map(|i| (i.cuadro(ui.ctx()), i.tam));
    if let Some((t, tam)) = foto {
        pinta_foto(p, r, t, tam, redondo, m.tipo == Tipo::Sticker);
        if m.suena() {
            let c = r.right_top() + vec2(-15.0, 15.0);
            let suena = cx.audio.is_some_and(|a| a.sonando);
            let (fondo, tinta) = if suena { (cx.pal.realce, cx.pal.sobre_realce) } else { (cx.pal.fondo, cx.pal.texto) };
            p.circle(c, 13.0, fondo, Stroke::new(1.5, cx.pal.texto));
            if cx.bajando {
                espera(p, ui, c, 7.0, tinta);
            } else {
                altavoz(p, c, 1.0, tinta, suena);
            }
        }
        return;
    }
    if let Some((t, tam)) = cx.gif {
        pinta_foto(p, r, t, tam, redondo, false);
        return;
    }
    if m.tipo == Tipo::Sticker {
        if m.archivo.as_ref().map_or(cx.fallo.is_some(), |a| cx.imagenes.mala(a)) {
            p.rect_stroke(r.shrink(20.0), 6, Stroke::new(1.0, cx.pal.linea), StrokeKind::Inside);
            p.text(r.center(), egui::Align2::CENTER_CENTER, "Sticker", tema::normal(12.0), cx.pal.tenue);
        }
        return;
    }
    // Todavía sin la foto: la miniatura, o la trama si no hay.
    p.rect_filled(r, redondo, Color32::from_gray(38));
    let mini = (!m.mini.is_empty()).then(|| cx.imagenes.pide(Fuente::Dentro(format!("{}|{}", m.chat, m.id)), 96.0, || Some(m.mini.clone()))).flatten().map(|i| (i.cuadro(ui.ctx()), i.tam));
    match mini {
        Some((t, tam)) => pinta_foto(p, r, t, tam, redondo, false),
        None => tema::pinta_trama(p, cx.trama, r, 14.0, Color32::from_white_alpha(40)),
    }
    let c = r.center();
    p.circle(c, 23.0, Color32::from_black_alpha(190), Stroke::new(1.5, Color32::WHITE));
    if cx.bajando {
        espera(p, ui, c, 11.0, Color32::WHITE);
    } else if m.archivo.is_some() {
        triangulo(p, c, 9.0, Color32::WHITE);
    } else {
        flecha(p, c, Color32::WHITE);
    }
    let d = m.medio.clone().unwrap_or_default();
    let nota = cx.fallo.map(str::to_owned).unwrap_or_else(|| {
        let t = if m.tipo == Tipo::Gif { "GIF".to_owned() } else if d.segundos > 0 { duracion(d.segundos) } else { String::new() };
        [t, if m.archivo.is_none() { peso(d.bytes) } else { String::new() }].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ")
    });
    if !nota.is_empty() {
        let g = ui.fonts_mut(|f| f.layout(nota, tema::normal(11.0), Color32::WHITE, r.width() - 24.0));
        let caja = Rect::from_min_size(r.min + vec2(7.0, 7.0), g.size() + vec2(12.0, 6.0));
        p.rect_filled(caja, 9, Color32::from_black_alpha(170));
        p.galley(caja.min + vec2(6.0, 3.0), g, Color32::WHITE);
    }
}

/// Un altavoz; con ondas, si está sonando.
pub fn altavoz(p: &Painter, c: egui::Pos2, k: f32, color: Color32, suena: bool) {
    let c = c - vec2(if suena { 2.5 } else { 0.0 } * k, 0.0);
    p.rect_filled(Rect::from_min_max(c + vec2(-5.0, -2.5) * k, c + vec2(-1.0, 2.5) * k), 0, color);
    p.add(egui::Shape::convex_polygon(vec![c + vec2(-2.5, -2.5) * k, c + vec2(3.0, -6.0) * k, c + vec2(3.0, 6.0) * k, c + vec2(-2.5, 2.5) * k], color, Stroke::NONE));
    if suena {
        for r in [3.5, 6.5] {
            let arco = (-4..=4).map(|i| c + vec2(3.0, 0.0) * k + egui::Vec2::angled(i as f32 * 0.22) * r * k).collect();
            p.add(egui::Shape::line(arco, Stroke::new(1.5 * k, color)));
        }
    }
}

/// Las reacciones que están a un toque.
pub const RAPIDAS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🔥"];

/// Lo que se puede hacer con un mensaje ahora mismo, en orden.
pub fn opciones(m: &Mensaje) -> Vec<(String, Accion)> {
    let mut v = especial::opciones(m);
    let mut op = |si: bool, t: &str, a: Accion| {
        if si {
            v.push((t.to_owned(), a));
        }
    };
    let archivo = m.tipo.tiene_archivo();
    op(m.tipo != Tipo::Eliminado, "Responder", Accion::Responder);
    op(!m.texto.is_empty(), "Copiar texto", Accion::Copiar(m.texto.clone()));
    let listo = matches!(m.entrega, Entrega::Enviado | Entrega::Entregado | Entrega::Leido);
    let hace = chrono::Utc::now().timestamp() - m.hora;
    op(m.mio && m.tipo == Tipo::Texto && listo && hace < 14 * 60, "Editar", Accion::Editar);
    op((archivo || !m.texto.is_empty()) && m.caduca == 0 && !matches!(m.tipo, Tipo::Eliminado | Tipo::UnaVez) && (listo || !m.mio), "Reenviar", Accion::Reenviar);
    let de_album = !m.album.is_empty();
    op(de_album && m.caduca == 0 && (listo || !m.mio), "Reenviar el álbum", Accion::ReenviarAlbum);
    op(m.suena() && m.archivo.is_some(), "Oír o callar", Accion::Oir);
    op(m.tipo == Tipo::Sticker && m.archivo.is_some(), "Guardar sticker", Accion::GuardarSticker);
    if let Some(a) = m.archivo.as_ref().filter(|_| matches!(m.tipo, Tipo::Imagen | Tipo::Sticker)) {
        op(true, "Copiar imagen", Accion::CopiarImagen(a.clone()));
    }
    for (_, u) in formato::enlaces(&m.texto).into_iter().take(3) {
        op(true, "Copiar enlace", Accion::Copiar(u));
    }
    op(archivo && m.archivo.is_some(), "Abrir con otra app", Accion::Abrir);
    op(archivo && m.archivo.is_some(), "Guardar en Descargas", Accion::GuardarComo);
    op(de_album && m.archivo.is_some(), "Guardar todo el álbum", Accion::GuardarAlbum);
    op(archivo && m.archivo.is_none(), "Descargar", Accion::Descargar);
    op(m.tipo != Tipo::Eliminado, if m.destacado { "Quitar de destacados" } else { "Destacar" }, Accion::Destacar(!m.destacado));
    op(matches!(m.tipo, Tipo::Voz | Tipo::Audio) && m.archivo.is_some(), if m.transcrito.is_empty() { "Pasar a texto" } else { "Pasar a texto otra vez" }, Accion::Transcribir);
    op(!m.transcrito.is_empty(), "Copiar la transcripción", Accion::Copiar(m.transcrito.clone()));
    op(!m.mi_reaccion.is_empty(), "Quitar mi reacción", Accion::Reaccionar(String::new()));
    op(m.mio && m.entrega == Entrega::Fallo, "Reintentar envío", Accion::Reintentar);
    op(m.mio && m.tipo != Tipo::Eliminado && m.entrega != Entrega::Pendiente, if m.entrega == Entrega::Fallo { "Descartar" } else { "Eliminar para todos" }, Accion::Eliminar);
    op(de_album && m.mio && listo, "Eliminar todo el álbum", Accion::EliminarAlbum);
    v.extend(especial::opciones_adjuntas(m));
    v
}

/// Lo que pasa al tocar un mensaje con archivo.
pub fn al_tocar(m: &Mensaje) -> Accion {
    let listo = m.archivo.is_some();
    match m.tipo {
        Tipo::Imagen | Tipo::Video | Tipo::Gif if listo => Accion::Ver,
        _ if listo && m.suena() => Accion::Oir,
        _ if listo => Accion::Abrir,
        _ => Accion::Descargar,
    }
}

/// Opciones al hacer clic derecho.
fn menu(r: &Response, m: &Mensaje, acc: &mut Option<Accion>) {
    r.context_menu(|ui| {
        ui.set_min_width(224.0);
        if m.tipo != Tipo::Eliminado {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for e in RAPIDAS {
                    let b = egui::Button::new(egui::RichText::new(e).size(19.0)).frame(false).min_size(vec2(32.0, 32.0));
                    if ui.add(b).clicked() {
                        *acc = Some(Accion::Reaccionar(e.to_owned()));
                        ui.close();
                    }
                }
                if ui.add(egui::Button::new(egui::RichText::new("+").size(19.0)).frame(false).min_size(vec2(32.0, 32.0))).on_hover_text("Más emojis").clicked() {
                    *acc = Some(Accion::MasReacciones);
                    ui.close();
                }
            });
            ui.separator();
        }
        for (t, a) in opciones(m) {
            if ui.add(egui::Button::selectable(false, t).min_size(vec2(224.0, 28.0))).clicked() {
                *acc = Some(a);
                ui.close();
            }
        }
    });
}

/// El globo, con su punta si abre la racha.
fn globo(p: &Painter, r: Rect, mio: bool, punta: bool, n: u8, fondo: Color32, borde: Stroke) {
    let esquina = CornerRadius { nw: if punta && !mio { 0 } else { n }, ne: if punta && mio { 0 } else { n }, sw: n, se: n };
    if !punta {
        p.rect(r, esquina, fondo, borde, StrokeKind::Middle);
        return;
    }
    // Rectángulo y punta en un solo trazo, para que el borde no se corte.
    let mut v: Vec<Pos2> = vec![];
    let rad = n as f32;
    let arco = |v: &mut Vec<Pos2>, c: Pos2, a: f32| {
        // Sin redondeo, la esquina es un solo punto.
        for i in 0..=if n == 0 { 0 } else { 6 } {
            let t = (a + i as f32 * 15.0).to_radians();
            v.push(c + vec2(t.cos(), t.sin()) * rad);
        }
    };
    if mio {
        v.push(r.right_top() + vec2(COLA, 0.0));
        v.push(r.right_top() + vec2(0.0, COLA + 2.0));
        arco(&mut v, r.right_bottom() - vec2(rad, rad), 0.0);
        arco(&mut v, r.left_bottom() + vec2(rad, -rad), 90.0);
        arco(&mut v, r.left_top() + vec2(rad, rad), 180.0);
    } else {
        v.push(r.left_top() - vec2(COLA, 0.0));
        arco(&mut v, r.right_top() + vec2(-rad, rad), 270.0);
        arco(&mut v, r.right_bottom() - vec2(rad, rad), 0.0);
        arco(&mut v, r.left_bottom() + vec2(rad, -rad), 90.0);
        v.push(r.left_top() + vec2(0.0, COLA + 2.0));
    }
    // El relleno va por partes: la forma con punta no es convexa.
    p.rect_filled(r, esquina, fondo);
    let t = if mio { [r.right_top() - vec2(1.0, 0.0), r.right_top() + vec2(COLA, 0.0), r.right_top() + vec2(-1.0, COLA + 2.0)] } else { [r.left_top() + vec2(1.0, 0.0), r.left_top() - vec2(COLA, 0.0), r.left_top() + vec2(1.0, COLA + 2.0)] };
    p.add(Shape::convex_polygon(t.to_vec(), fondo, Stroke::NONE));
    if borde != Stroke::NONE {
        p.add(Shape::closed_line(v, borde));
    }
}

/// Dibuja la foto llenando `r` (recorta lo que sobra) o entera si `cabe`.
pub fn pinta_foto(p: &Painter, r: Rect, t: egui::TextureId, tam: Vec2, redondo: u8, cabe: bool) {
    let (a, b) = (r.width() / tam.x.max(1.0), r.height() / tam.y.max(1.0));
    let (r, uv) = if cabe {
        (Rect::from_center_size(r.center(), tam * a.min(b)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)))
    } else {
        let k = a.max(b);
        let v = vec2(r.width() / (tam.x * k), r.height() / (tam.y * k));
        (r, Rect::from_center_size(pos2(0.5, 0.5), v))
    };
    p.add(egui::epaint::RectShape::filled(r, CornerRadius::same(redondo), Color32::WHITE).with_texture(t, uv));
}

/// Sobre el cuadro de un video: que se toca para verlo y cuánto dura.
pub fn pinta_tocar(p: &Painter, r: Rect, segundos: u32) {
    p.circle_filled(r.center(), 24.0, Color32::from_black_alpha(165));
    triangulo(p, r.center() + vec2(1.0, 0.0), 10.0, Color32::WHITE);
    if segundos > 0 {
        pinta_nota(p, r, duracion(segundos));
    }
}
/// Una etiqueta en la esquina de lo que se mueve.
pub fn pinta_nota(p: &Painter, r: Rect, t: String) {
    let g = p.layout_no_wrap(t, tema::fuerte(11.0), Color32::WHITE);
    let c = Rect::from_min_size(r.left_bottom() + vec2(6.0, -23.0), g.size() + vec2(10.0, 4.0));
    p.rect_filled(c, 4, Color32::from_black_alpha(175));
    p.galley(c.min + vec2(5.0, 2.0), g, Color32::WHITE);
}

fn triangulo(p: &Painter, c: Pos2, t: f32, color: Color32) {
    p.add(Shape::convex_polygon(vec![c + vec2(-t * 0.6, -t), c + vec2(t, 0.0), c + vec2(-t * 0.6, t)], color, Stroke::NONE));
}
fn flecha(p: &Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(2.0, color);
    p.line_segment([c - vec2(0.0, 7.0), c + vec2(0.0, 5.0)], s);
    p.line_segment([c + vec2(-5.0, 0.0), c + vec2(0.0, 5.0)], s);
    p.line_segment([c + vec2(5.0, 0.0), c + vec2(0.0, 5.0)], s);
    p.line_segment([c + vec2(-6.0, 9.0), c + vec2(6.0, 9.0)], s);
}
fn espera(p: &Painter, ui: &Ui, c: Pos2, rad: f32, color: Color32) {
    let t = ui.input(|i| i.time) as f32 * 5.0;
    let v = (0..=18).map(|i| c + Vec2::angled(t + i as f32 * 0.24) * rad).collect();
    p.add(Shape::line(v, Stroke::new(2.0, color)));
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
}

/// Reloj, una marca, dos marcas; las dos gruesas y a tinta plena si se leyó.
pub fn pinta_entrega(p: &Painter, c: Pos2, e: Entrega, suave: Color32, tinta: Color32) {
    let s = if e == Entrega::Leido { Stroke::new(2.0, tinta) } else { Stroke::new(1.3, suave) };
    let marca = |dx: f32| {
        p.line_segment([c + vec2(dx, 0.5), c + vec2(dx + 3.0, 3.5)], s);
        p.line_segment([c + vec2(dx + 3.0, 3.5), c + vec2(dx + 9.0, -4.0)], s);
    };
    match e {
        Entrega::Pendiente | Entrega::Fallo => {
            let c = c + vec2(9.0, 0.0);
            p.circle_stroke(c, 5.0, Stroke::new(1.2, suave));
            p.line_segment([c, c - vec2(0.0, 3.0)], Stroke::new(1.2, suave));
            p.line_segment([c, c + vec2(2.0, 0.0)], Stroke::new(1.2, suave));
        }
        Entrega::Enviado => marca(5.0),
        Entrega::Entregado | Entrega::Leido => {
            marca(1.0);
            marca(6.0);
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn emojis_solos_en_grande() {
        assert!(solo_emojis("🔥") && solo_emojis("❤️ 😂") && solo_emojis("👨‍👩‍👧‍👦👋🏽🇨🇴"));
        assert!(!solo_emojis("🔥 ya") && !solo_emojis("123") && !solo_emojis("🔥🔥🔥🔥") && !solo_emojis("  "));
    }

    #[test]
    fn dias_y_pesos() {
        let hoy = Local.with_ymd_and_hms(2026, 12, 26, 15, 0, 0).unwrap().timestamp();
        assert_eq!(dia_largo(hoy, hoy), "Hoy");
        assert_eq!(dia_largo(hoy - 86400, hoy), "Ayer");
        assert_eq!(dia_largo(hoy - 3 * 86400, hoy), "Miércoles");
        assert_eq!(dia_largo(hoy - 40 * 86400, hoy), "16 de noviembre");
        assert_eq!(hora_corta(hoy), "3:00 p. m.");
        assert_eq!((peso(482_133), peso(2_500_000), peso(0)), ("482 KB".into(), "2.5 MB".into(), String::new()));
    }
}
