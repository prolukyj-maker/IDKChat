//! Cómo se ve la ventana, a gusto de cada quien: colores, letra, densidad,
//! globos y fondo. También el archivo con que se lleva a otro equipo.

use crate::sonido::{LADO_ADORNO, LADO_FIGURA, SEGUNDOS, Uso};
use crate::imagenes::Clase;
use crate::tema::{Modo, Paleta};
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, Vec2, vec2};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Opciones con su clave guardada y su nombre. La primera es la de fábrica.
macro_rules! elige {
    ($(#[$m:meta])* $n:ident { $p:ident $pc:literal $pn:literal, $($v:ident $clave:literal $nombre:literal),* }) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
        pub enum $n { #[default] $p, $($v),* }
        impl $n {
            pub const TODOS: &'static [$n] = &[$n::$p, $($n::$v),*];
            pub fn clave(self) -> &'static str { match self { $n::$p => $pc, $($n::$v => $clave),* } }
            pub fn nombre(self) -> &'static str { match self { $n::$p => $pn, $($n::$v => $nombre),* } }
            fn de(v: &Value) -> Self { Self::TODOS.iter().copied().find(|x| v.as_str() == Some(x.clave())).unwrap_or_default() }
        }
    };
}

elige! {
    /// Cuánto aire hay entre las cosas.
    Densidad { Normal "normal" "Normal", Compacta "compacta" "Compacta", Amplia "amplia" "Amplia" }
}
elige! {
    Globo { Manga "manga" "Manga", Redondo "redondo" "Redondos", Recto "recto" "Rectos" }
}
elige! {
    /// Lo que hay detrás de los mensajes.
    Tapiz { Puntos "puntos" "Puntos", Rayas "rayas" "Rayas", Liso "liso" "Liso", Foto "foto" "Foto o GIF" }
}
elige! {
    /// Quién saluda cuando no hay un chat abierto.
    Personaje { Idk "idk" "IDK", Nadie "nadie" "Nadie", Propio "propio" "Tu imagen" }
}

/// Un tema propio son cuatro colores; los demás salen de estos.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Colores {
    pub fondo: Color32,
    pub panel: Color32,
    pub texto: Color32,
    pub realce: Color32,
}

const fn c(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}
const fn de(fondo: u32, panel: u32, texto: u32, realce: u32) -> Colores {
    Colores { fondo: c(fondo), panel: c(panel), texto: c(texto), realce: c(realce) }
}

/// Para no empezar de cero: siempre una tinta sobre un papel.
pub const MUESTRAS: [(&str, Colores); 10] = [
    ("Tinta", de(0x0E0E10, 0x151518, 0xF4F2EC, 0xF4F2EC)),
    ("Papel", de(0xF6F4EE, 0xFFFEFA, 0x121214, 0x121214)),
    ("Noche", de(0x000000, 0x000000, 0xF2F2F2, 0xF2F2F2)),
    ("Periódico", de(0xE9DFC8, 0xF3EBD8, 0x2A2118, 0x3B2C1D)),
    ("Cianotipo", de(0x0C2340, 0x123057, 0xEAF2FA, 0xEAF2FA)),
    ("Riso", de(0xFFF4EE, 0xFFFBF8, 0x3A0D14, 0xC4203A)),
    ("Pizarra", de(0x16241E, 0x1D2E27, 0xECF2E8, 0xF2E6B8)),
    ("Brasa", de(0x16100E, 0x201815, 0xF6EBE2, 0xE8784A)),
    ("Lluvia", de(0xE4E9EE, 0xF4F7F9, 0x1B2530, 0x2F4A66)),
    ("Sakura", de(0xFBEFF2, 0xFFF9FA, 0x3B1F2B, 0x8C2F54)),
];

fn luz(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}
/// De 1 (igual) a 21 (negro sobre blanco).
pub fn contraste(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luz(a), luz(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
fn mezcla(a: Color32, b: Color32, k: f32) -> Color32 {
    let f = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * k).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
/// Lo mínimo para leer sin esfuerzo, según WCAG.
const LEGIBLE: f32 = 4.5;

fn peor(t: Color32, sobre: &[Color32]) -> f32 {
    sobre.iter().map(|s| contraste(t, *s)).fold(f32::MAX, f32::min)
}
/// `t`, llevado hacia el blanco o el negro solo lo que haga falta.
fn que_se_lea(t: Color32, sobre: &[Color32]) -> Color32 {
    if peor(t, sobre) >= LEGIBLE {
        return t;
    }
    let punta = if peor(Color32::WHITE, sobre) > peor(Color32::BLACK, sobre) { Color32::WHITE } else { Color32::BLACK };
    (1..=20).map(|k| mezcla(t, punta, k as f32 / 20.0)).find(|x| peor(*x, sobre) >= LEGIBLE).unwrap_or(punta)
}

impl Colores {
    pub fn de_paleta(p: &Paleta) -> Self {
        Colores { fondo: p.fondo, panel: p.panel, texto: p.texto, realce: p.realce }
    }
    /// Los mismos, corregidos para que nada quede ilegible.
    pub fn arreglados(self) -> Colores {
        let mut x = self;
        x.texto = que_se_lea(x.texto, &[x.fondo, x.panel]);
        if peor(x.texto, &[x.fondo, x.panel]) < LEGIBLE {
            // Un fondo claro y un panel oscuro no admiten una sola letra.
            x.panel = x.fondo;
            x.texto = que_se_lea(self.texto, &[x.fondo]);
        }
        x
    }
    pub fn paleta(self) -> Paleta {
        let x = self.arreglados();
        let base = [x.fondo, x.panel];
        let sobre = [x.fondo, x.texto, x.panel].into_iter().find(|s| contraste(*s, x.realce) >= 7.0).unwrap_or(if contraste(Color32::WHITE, x.realce) > contraste(Color32::BLACK, x.realce) { Color32::WHITE } else { Color32::BLACK });
        let oscuro = luz(x.fondo) < 0.18;
        let t = x.texto;
        let tenue = que_se_lea(mezcla(x.panel, t, 0.62), &base);
        Paleta {
            fondo: x.fondo,
            panel: x.panel,
            linea: mezcla(x.panel, t, 0.18),
            texto: t,
            // Con fondos casi opuestos no cabe un gris: va como la letra.
            tenue: if peor(tenue, &base) < LEGIBLE { t } else { tenue },
            realce: x.realce,
            sobre_realce: sobre,
            sobre_tenue: que_se_lea(mezcla(x.realce, sobre, 0.68), &[x.realce]),
            realce_tenue: mezcla(x.panel, t, 0.35),
            trama: Color32::from_rgba_unmultiplied(t.r(), t.g(), t.b(), if oscuro { 9 } else { 14 }),
            oscuro,
            // Un globo del color del fondo necesita borde para verse.
            borde_propio: contraste(x.realce, x.fondo) < 1.4,
        }
    }
    fn guarda(self) -> Value {
        json!([self.fondo, self.panel, self.texto, self.realce].map(hex))
    }
    fn lee(v: &Value) -> Option<Self> {
        let v: Vec<Color32> = v.as_array()?.iter().map(|x| de_hex(x.as_str()?)).collect::<Option<_>>()?;
        let [fondo, panel, texto, realce] = v[..] else { return None };
        Some(Colores { fondo, panel, texto, realce })
    }
}

// ── Temas con nombre ─────────────────────────────────────────────────────

/// Los temas que guardó la persona, y con cuál está.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Temas {
    pub lista: Vec<(String, Colores)>,
    pub actual: Option<String>,
}
const TOPE_TEMAS: usize = 60;

fn limpio(t: &str) -> Option<String> {
    let t: String = t.trim().chars().filter(|c| !c.is_control()).take(24).collect();
    (!t.is_empty()).then_some(t)
}

impl Temas {
    /// `propio`: los colores en uso. Antes solo cabía uno, sin nombre: ese se
    /// guarda para que elegir otro no lo borre.
    pub fn de(v: &Value, propio: Option<Colores>) -> Self {
        let mut t = Temas::default();
        match v["lista"].as_array() {
            Some(l) => {
                for x in l {
                    if let (Some(n), Some(c)) = (x["nombre"].as_str(), Colores::lee(&x["colores"])) {
                        let _ = t.pon(n, c);
                    }
                }
                t.actual = v["actual"].as_str().filter(|n| t.busca(n).is_some()).map(str::to_owned);
            }
            None => {
                if let Some(c) = propio.filter(|c| !MUESTRAS.iter().any(|m| m.1 == *c)) {
                    let _ = t.pon("Mi tema", c);
                }
            }
        }
        t
    }
    pub fn guarda(&self) -> Value {
        json!({ "actual": self.actual, "lista": self.lista.iter().map(|(n, c)| json!({ "nombre": n, "colores": c.guarda() })).collect::<Vec<_>>() })
    }
    pub fn busca(&self, nombre: &str) -> Option<Colores> {
        self.lista.iter().find(|x| x.0 == nombre).map(|x| x.1)
    }
    /// Lo guarda y queda como el actual; con un nombre que ya está, lo cambia.
    pub fn pon(&mut self, nombre: &str, c: Colores) -> Result<(), &'static str> {
        let n = limpio(nombre).ok_or("ponle un nombre")?;
        let caben = self.lista.len() < TOPE_TEMAS;
        match self.lista.iter_mut().find(|x| x.0 == n) {
            Some(x) => x.1 = c,
            None if !caben => return Err("ya no caben más temas: borra alguno"),
            None => self.lista.push((n.clone(), c)),
        }
        self.actual = Some(n);
        Ok(())
    }
    /// Uno nuevo: no pisa a otro que se llame igual.
    pub fn crea(&mut self, nombre: &str, c: Colores) -> Result<(), &'static str> {
        if limpio(nombre).is_some_and(|n| self.busca(&n).is_some()) {
            return Err("ya hay otro con ese nombre");
        }
        self.pon(nombre, c)
    }
    /// Un nombre sin usar que recuerda de cuál salió: «Brasa 2», «Mío 3».
    pub fn libre(&self, de: Option<&str>) -> String {
        let usado = |n: &str| self.busca(n).is_some() || ["Tinta", "Papel"].contains(&n) || MUESTRAS.iter().any(|m| m.0 == n);
        let raiz: String = de.unwrap_or_default().trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ').chars().take(20).collect();
        let raiz = if raiz.is_empty() { "Mi tema".into() } else { raiz };
        if usado(&raiz) { (2..).map(|k| format!("{raiz} {k}")).find(|n| !usado(n)).unwrap_or_default() } else { raiz }
    }
    /// Le cambia el nombre al actual.
    pub fn llama(&mut self, nombre: &str) -> Result<(), &'static str> {
        let n = limpio(nombre).ok_or("ponle un nombre")?;
        if self.actual.as_ref() != Some(&n) && self.busca(&n).is_some() {
            return Err("ya hay otro con ese nombre");
        }
        let x = self.lista.iter_mut().find(|x| Some(&x.0) == self.actual.as_ref()).ok_or("elige antes uno de los tuyos")?;
        x.0.clone_from(&n);
        self.actual = Some(n);
        Ok(())
    }
    /// Borra el actual de la lista; los colores en uso no cambian.
    pub fn borra(&mut self) {
        if let Some(n) = self.actual.take() {
            self.lista.retain(|x| x.0 != n);
        }
    }
}

// ── Colores de una imagen ────────────────────────────────────────────────

/// El mismo tono con esa luz (0 negro, 1 blanco).
fn con_luz(x: Color32, meta: f32) -> Color32 {
    let sube = luz(x) < meta;
    let punta = if sube { Color32::WHITE } else { Color32::BLACK };
    let (mut a, mut b) = (0.0, 1.0);
    for _ in 0..12 {
        let k = (a + b) / 2.0;
        if (luz(mezcla(x, punta, k)) < meta) == sube { a = k } else { b = k }
    }
    mezcla(x, punta, b)
}
/// (tono en grados, viveza de 0 a 1).
fn tono(x: Color32) -> (f32, f32) {
    let v = [x.r(), x.g(), x.b()].map(f32::from);
    let (max, min) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
    let d = max - min;
    if d < 1.0 {
        return (0.0, 0.0);
    }
    let h = if max == v[0] { (v[1] - v[2]) / d } else if max == v[1] { (v[2] - v[0]) / d + 2.0 } else { (v[0] - v[1]) / d + 4.0 };
    ((h * 60.0).rem_euclid(360.0), d / max.max(60.0))
}

/// Temas hechos con los colores de una imagen: uno oscuro y uno claro por
/// cada color que destaque, hasta dos.
pub fn de_imagen(d: &[u8]) -> Result<Vec<Colores>, String> {
    Ok(de_puntos(&crate::imagenes::puntos(d)?))
}
fn de_puntos(p: &[Color32]) -> Vec<Colores> {
    // Se juntan los parecidos: 16 pasos por color.
    let mut cajas = std::collections::BTreeMap::<u16, [u32; 4]>::new();
    for x in p.iter().filter(|x| x.a() > 127) {
        let k = u16::from(x.r() >> 4) << 8 | u16::from(x.g() >> 4) << 4 | u16::from(x.b() >> 4);
        let e = cajas.entry(k).or_default();
        for (e, v) in e.iter_mut().zip([1, x.r().into(), x.g().into(), x.b().into()]) {
            *e += v;
        }
    }
    let total: u32 = cajas.values().map(|e| e[0]).sum();
    let v: Vec<(f32, Color32)> = cajas.values().map(|e| (e[0] as f32 / total as f32, Color32::from_rgb((e[1] / e[0]) as u8, (e[2] / e[0]) as u8, (e[3] / e[0]) as u8))).collect();
    let mejor = |f: &dyn Fn(f32, Color32) -> f32| v.iter().map(|x| (f(x.0, x.1), x.1)).filter(|x| x.0 > 0.0).max_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1);
    let Some(base) = mejor(&|n, x| n * (0.3 + tono(x).1)) else { return vec![] };
    // El del fondo va apagado: detrás de los mensajes no debe gritar.
    let gris = con_luz(Color32::GRAY, luz(base));
    let base = mezcla(base, gris, 0.55);
    let vivo = |n: f32, x: Color32| if n > 0.002 && tono(x).1 > 0.3 { n.sqrt() * tono(x).1 * (0.2 + luz(x).sqrt()) } else { 0.0 };
    let uno = mejor(&vivo);
    let otro = uno.and_then(|u| {
        mejor(&|n, x| {
            let d = (tono(x).0 - tono(u).0).abs();
            if d.min(360.0 - d) > 45.0 { vivo(n, x) } else { 0.0 }
        })
    });
    let hace = |r: Option<Color32>| {
        let oscuro = Colores { fondo: con_luz(base, 0.008), panel: con_luz(base, 0.016), texto: con_luz(base, 0.88), realce: r.map_or(con_luz(base, 0.88), |r| con_luz(r, luz(r).clamp(0.3, 0.7))) };
        let claro = Colores { fondo: con_luz(base, 0.86), panel: con_luz(base, 0.95), texto: con_luz(base, 0.012), realce: r.map_or(con_luz(base, 0.012), |r| con_luz(r, luz(r).clamp(0.03, 0.14))) };
        [oscuro.arreglados(), claro.arreglados()]
    };
    let mut t = hace(uno).to_vec();
    if otro.is_some() {
        t.extend(hace(otro));
    }
    t
}

pub fn hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}
/// «#1a2B3c», con o sin la almohadilla.
pub fn de_hex(t: &str) -> Option<Color32> {
    let t = t.trim();
    let t = t.strip_prefix('#').unwrap_or(t);
    (t.len() == 6 && t.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(t, 16).ok().map(c)).flatten()
}

/// Tamaño de la letra de los mensajes.
pub const LETRA: (f32, f32, f32) = (11.0, 22.0, 14.5);
/// Tamaño de toda la ventana, en porcentaje.
pub const ZOOM: (u16, u16, u16) = (80, 160, 100);
/// Cuánto se nota la foto del fondo.
pub const NOTA: (u8, u8, u8) = (10, 100, 35);
/// Tamaño del personaje, en porcentaje del de IDK.
pub const FIGURA: (u8, u8, u8) = (40, 150, 100);
/// Lo que dice la bienvenida si no se cambia.
pub const SALUDO: [&str; 2] = ["Elige un chat", "IDK no te va a decir cuál."];
/// Lo más largo que puede ser.
pub const TOPE_SALUDO: usize = 60;
/// Lo más que puede pesar un fondo o un personaje.
const TOPE_FOTO: u64 = 64 * 1024 * 1024;

#[derive(Clone, PartialEq, Debug)]
pub struct Aspecto {
    pub propio: Option<Colores>,
    /// Nombre de la letra elegida; sin ella, Inter.
    pub letra: Option<String>,
    pub tam: f32,
    pub zoom: u16,
    pub densidad: Densidad,
    pub globo: Globo,
    pub tapiz: Tapiz,
    pub nota: u8,
    /// Archivo de la foto del fondo, dentro de la carpeta de datos. También
    /// puede ser un GIF o un video.
    pub foto: String,
    pub personaje: Personaje,
    /// Su archivo, si es propio. Vacío, no hay.
    pub figura: String,
    pub figura_tam: u8,
    /// Título y frase de la bienvenida; vacíos, los de fábrica.
    pub saludo: [String; 2],
    /// Si se ven; sin ellos queda solo el fondo, y quien esté puesto.
    pub con_saludo: bool,
    /// El icono de la app, si no es IDK. No viaja al exportar.
    pub icono: String,
}
impl Default for Aspecto {
    fn default() -> Self {
        Self::de(&Value::Null)
    }
}

/// El fondo de un chat. Cada uno puede tener el suyo.
#[derive(Clone, PartialEq, Debug)]
pub struct Fondo {
    pub tapiz: Tapiz,
    pub foto: String,
    pub nota: u8,
}
impl Fondo {
    /// Como se guarda junto al chat: «foto|fondo-1a2b.jpg|35».
    pub fn escribe(&self) -> String {
        format!("{}|{}|{}", self.tapiz.clave(), self.foto, self.nota)
    }
    pub fn lee(t: &str) -> Option<Fondo> {
        let mut p = t.split('|');
        let tapiz = p.next()?;
        let tapiz = Tapiz::TODOS.iter().copied().find(|x| x.clave() == tapiz)?;
        let foto = p.next().filter(|f| es_foto(f)).unwrap_or_default().to_owned();
        let nota = p.next().and_then(|n| n.parse().ok()).unwrap_or(NOTA.2).clamp(NOTA.0, NOTA.1);
        Some(Fondo { tapiz: if tapiz == Tapiz::Foto && foto.is_empty() { Tapiz::Puntos } else { tapiz }, foto, nota })
    }
}
/// La imagen que va detrás de un chat en la lista.
#[derive(Clone, PartialEq, Debug)]
pub struct Franja {
    pub foto: String,
    pub nota: u8,
    /// Qué parte se ve, que la fila es muy baja: 0 arriba, 100 abajo.
    pub alto: u8,
}
/// Cuánto se nota. Encima va el texto, sin globo que lo separe: menos que un
/// fondo.
pub const NOTA_FRANJA: (u8, u8, u8) = (10, 60, 40);

/// Lo propio de un chat. Se guarda en un solo texto, el de su fondo; la imagen
/// de la lista va después: «foto|fondo-1a2b.jpg|35|fondo-3c4d.gif|40|50».
#[derive(Clone, PartialEq, Debug, Default)]
pub struct DelChat {
    pub fondo: Option<Fondo>,
    pub franja: Option<Franja>,
}
impl DelChat {
    pub fn lee(t: Option<&str>) -> DelChat {
        let Some(t) = t else { return Self::default() };
        let mut p = t.split('|').skip(3);
        let num = |x: Option<&str>, (a, b, de): (u8, u8, u8)| x.and_then(|n| n.parse().ok()).unwrap_or(de).clamp(a, b);
        let franja = p.next().filter(|f| es_foto(f)).map(|f| Franja { foto: f.to_owned(), nota: num(p.next(), NOTA_FRANJA), alto: num(p.next(), (0, 100, 50)) });
        DelChat { fondo: Fondo::lee(t), franja }
    }
    /// `None`: nada propio.
    pub fn escribe(&self) -> Option<String> {
        let fondo = self.fondo.as_ref().map(Fondo::escribe);
        match &self.franja {
            Some(f) => Some(format!("{}|{}|{}|{}", fondo.unwrap_or("||".into()), f.foto, f.nota, f.alto)),
            None => fondo,
        }
    }
    pub fn fotos(&self) -> impl Iterator<Item = &String> {
        self.fondo.iter().map(|f| &f.foto).chain(self.franja.iter().map(|f| &f.foto)).filter(|f| !f.is_empty())
    }
}

/// Solo nombres que ponemos nosotros: nada de rutas.
fn es_foto(t: &str) -> bool {
    t == FOTO || t.strip_prefix("fondo-").and_then(|t| t.split_once('.')).is_some_and(|(t, e)| ["jpg", "png", "gif", "mp4", "webm"].contains(&e) && t.len() == 16 && t.bytes().all(|b| b.is_ascii_hexdigit()))
}
/// Se mueve: lo dibuja FFmpeg, cuadro por cuadro.
pub fn se_mueve(foto: &str) -> bool {
    [".gif", ".mp4", ".webm"].iter().any(|e| foto.ends_with(e))
}
/// Guarda una foto, un GIF o un video y devuelve su nombre. Cada uno tiene el
/// suyo: puede haber varios, y deshacer necesita el anterior.
pub fn guarda_foto(dir: &Path, d: &[u8]) -> Result<String, String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    d.hash(&mut h);
    let ext = match crate::imagenes::clase(d) {
        Clase::Gif => "gif",
        Clase::Video(e) => e,
        _ if d.starts_with(b"\x89PNG") => "png",
        _ => "jpg",
    };
    let n = format!("fondo-{:016x}.{ext}", h.finish());
    pon(&dir.join(&n), d).map_err(|e| e.to_string())?;
    Ok(n)
}

/// Lo que un mensaje necesita saber para medirse y pintarse.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Estilo {
    /// Por cuánto se multiplica la letra.
    pub k: f32,
    pub densidad: Densidad,
    pub globo: Globo,
    /// Hay una foto detrás: lo que va suelto necesita su propio fondo.
    pub foto: bool,
}
impl Estilo {
    pub fn relleno(&self) -> Vec2 {
        match self.densidad {
            Densidad::Compacta => vec2(10.0, 5.0),
            Densidad::Normal => vec2(12.0, 8.0),
            Densidad::Amplia => vec2(15.0, 11.0),
        }
    }
    /// Lo que separa un mensaje del de arriba.
    pub fn separa(&self, primero: bool) -> f32 {
        match (self.densidad, primero) {
            (Densidad::Compacta, true) => 6.0,
            (Densidad::Compacta, false) => 2.0,
            (Densidad::Normal, true) => 10.0,
            (Densidad::Normal, false) => 3.0,
            (Densidad::Amplia, true) => 16.0,
            (Densidad::Amplia, false) => 6.0,
        }
    }
    pub fn esquina(&self) -> u8 {
        match self.globo {
            Globo::Manga => 9,
            Globo::Redondo => 16,
            Globo::Recto => 0,
        }
    }
}

impl Aspecto {
    /// Lo guardado. Lo que falte, no se entienda o se pase, de fábrica o al borde.
    pub fn de(v: &Value) -> Self {
        let num = |v: &Value, (a, b, x): (f32, f32, f32)| v.as_f64().map(|v| v as f32).filter(|v| v.is_finite()).unwrap_or(x).clamp(a, b);
        Aspecto {
            propio: Colores::lee(&v["colores"]),
            letra: v["letra"].as_str().map(|t| t.chars().filter(|c| !c.is_control()).take(60).collect::<String>()).filter(|t| !t.trim().is_empty()),
            tam: (num(&v["tam"], LETRA) * 2.0).round() / 2.0,
            zoom: num(&v["zoom"], (f32::from(ZOOM.0), f32::from(ZOOM.1), f32::from(ZOOM.2))) as u16,
            densidad: Densidad::de(&v["densidad"]),
            globo: Globo::de(&v["globos"]),
            tapiz: Tapiz::de(&v["fondo"]),
            nota: num(&v["fondo_nota"], (f32::from(NOTA.0), f32::from(NOTA.1), f32::from(NOTA.2))) as u8,
            foto: v["fondo_foto"].as_str().filter(|t| es_foto(t)).unwrap_or(FOTO).to_owned(),
            personaje: Personaje::de(&v["personaje"]),
            figura: v["figura"].as_str().filter(|t| es_foto(t)).unwrap_or_default().to_owned(),
            figura_tam: num(&v["figura_tam"], (f32::from(FIGURA.0), f32::from(FIGURA.1), f32::from(FIGURA.2))) as u8,
            saludo: [0, 1].map(|i| v["saludo"][i].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(TOPE_SALUDO).collect()),
            con_saludo: v["con_saludo"].as_bool().unwrap_or(true),
            icono: v["icono"].as_str().filter(|t| es_foto(t)).unwrap_or_default().to_owned(),
        }
    }
    pub fn guarda(&self) -> Value {
        json!({
            "colores": self.propio.map(Colores::guarda),
            "letra": self.letra,
            "tam": self.tam,
            "zoom": self.zoom,
            "densidad": self.densidad.clave(),
            "globos": self.globo.clave(),
            "fondo": self.tapiz.clave(),
            "fondo_nota": self.nota,
            "fondo_foto": self.foto,
            "personaje": self.personaje.clave(),
            "figura": self.figura,
            "figura_tam": self.figura_tam,
            "saludo": self.saludo,
            "con_saludo": self.con_saludo,
            "icono": self.icono,
        })
    }
    pub fn paleta(&self, m: Modo) -> Paleta {
        match (m, self.propio) {
            (Modo::Propio, Some(x)) => x.paleta(),
            (m, _) => m.paleta(),
        }
    }
    pub fn fondo(&self) -> Fondo {
        Fondo { tapiz: self.tapiz, foto: self.foto.clone(), nota: self.nota }
    }
    pub fn pon_fondo(&mut self, f: Fondo) {
        (self.tapiz, self.foto, self.nota) = (f.tapiz, f.foto, f.nota);
    }
    /// El título y la frase de la bienvenida.
    pub fn dice(&self) -> [&str; 2] {
        [0, 1].map(|i| if self.saludo[i].trim().is_empty() { SALUDO[i] } else { self.saludo[i].trim() })
    }
    /// `foto`: si el chat abierto tiene una detrás.
    pub fn estilo(&self, foto: bool) -> Estilo {
        Estilo { k: self.tam / LETRA.2, densidad: self.densidad, globo: self.globo, foto }
    }
    pub fn alto_chat(&self) -> f32 {
        match self.densidad {
            Densidad::Compacta => 56.0,
            Densidad::Normal => 68.0,
            Densidad::Amplia => 80.0,
        }
    }
    pub fn escala(&self) -> f32 {
        f32::from(self.zoom) / 100.0
    }
}

// ── Letra propia ─────────────────────────────────────────────────────────

/// Un archivo de letra ya comprobado, con su negrita si la tiene.
#[derive(Clone)]
pub struct Letra {
    pub nombre: String,
    pub normal: Vec<u8>,
    pub fuerte: Option<Vec<u8>>,
}
const TOPE_LETRA: u64 = 40 * 1024 * 1024;
const NORMAL: &str = "letra.ttf";
const FUERTE: &str = "letra-fuerte.ttf";
/// La única que cabía antes de que cada chat pudiera tener la suya.
pub const FOTO: &str = "fondo.jpg";

impl Letra {
    /// Lee la que eligió la persona y busca su negrita al lado.
    pub fn abre(r: &Path) -> Result<Letra, String> {
        let normal = lee(r, TOPE_LETRA)?;
        sirve(&normal)?;
        let base = r.file_stem().and_then(|n| n.to_str()).unwrap_or("Letra").to_owned();
        let ext = r.extension().and_then(|e| e.to_str()).unwrap_or("ttf");
        let raiz = base.strip_suffix("-Regular").unwrap_or(&base);
        let fuerte = ["-SemiBold", "-DemiBold", "-Bold"].iter().find_map(|s| lee(&r.with_file_name(format!("{raiz}{s}.{ext}")), TOPE_LETRA).ok()).filter(|d| sirve(d).is_ok());
        let nombre = raiz.split('[').next().unwrap_or(raiz).trim().to_owned();
        Ok(Letra { nombre: if nombre.is_empty() { "Letra".into() } else { nombre }, normal, fuerte })
    }
    /// La copia guardada. Si se dañó, la ventana abre con la de siempre.
    pub fn guardada(dir: &Path, nombre: &str) -> Option<Letra> {
        let normal = lee(&dir.join(NORMAL), TOPE_LETRA).ok()?;
        sirve(&normal).ok()?;
        let fuerte = lee(&dir.join(FUERTE), TOPE_LETRA).ok().filter(|d| sirve(d).is_ok());
        Some(Letra { nombre: nombre.to_owned(), normal, fuerte })
    }
    pub fn guarda(&self, dir: &Path) -> std::io::Result<()> {
        pon(&dir.join(NORMAL), &self.normal)?;
        match &self.fuerte {
            Some(f) => pon(&dir.join(FUERTE), f),
            None => quita(&dir.join(FUERTE)),
        }
    }
}

pub fn quita_letra(dir: &Path) {
    let _ = quita(&dir.join(NORMAL));
    let _ = quita(&dir.join(FUERTE));
}
fn quita(r: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(r) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
/// Se escribe aparte y se cambia de golpe.
pub fn pon(r: &Path, d: &[u8]) -> std::io::Result<()> {
    let nuevo = r.with_extension("nuevo");
    std::fs::write(&nuevo, d)?;
    std::fs::rename(&nuevo, r)
}
fn lee(r: &Path, tope: u64) -> Result<Vec<u8>, String> {
    let m = std::fs::metadata(r).map_err(|e| e.to_string())?;
    if !m.is_file() || m.len() > tope {
        return Err(format!("el archivo pasa de {} MB", tope / 1024 / 1024));
    }
    std::fs::read(r).map_err(|e| e.to_string())
}

/// egui se cierra de golpe con una letra dañada: antes se prueba aparte, con
/// el mismo código que la va a usar.
fn sirve(d: &[u8]) -> Result<(), String> {
    let d = d.to_vec();
    let r = std::panic::catch_unwind(move || {
        let ctx = egui::Context::default();
        let mut f = FontDefinitions::empty();
        f.font_data.insert("x".into(), Arc::new(FontData::from_owned(d)));
        for k in [FontFamily::Proportional, FontFamily::Monospace] {
            f.families.insert(k, vec!["x".into()]);
        }
        ctx.set_fonts(f);
        let mut si = false;
        let _ = ctx.run_ui(Default::default(), |ui| {
            si = ui.fonts_mut(|f| {
                f.layout_no_wrap("Ñandú 123".into(), egui::FontId::proportional(14.5), Color32::WHITE);
                f.has_glyphs(&egui::FontId::proportional(14.5), "abcxyzABCXYZ0123áéíóúñ¿")
            });
        });
        si
    });
    match r {
        Ok(true) => Ok(()),
        Ok(false) => Err("a esa letra le faltan caracteres del español".into()),
        Err(_) => Err("ese archivo no es una letra que se pueda usar".into()),
    }
}

// ── Llevarlo a otro equipo ───────────────────────────────────────────────

/// Un aspecto en un archivo. No lleva la letra ni la música, que suelen tener
/// dueño, ni nada de la cuenta.
pub struct Paquete {
    pub modo: Modo,
    pub aspecto: Aspecto,
    pub atajos: Value,
    /// La foto del fondo, ya revisada.
    pub foto: Option<Vec<u8>>,
    /// El personaje propio, igual.
    pub figura: Option<Vec<u8>>,
}
/// Lo que pese más que esto no viaja: el archivo se haría enorme.
pub const TOPE_VIAJE: u64 = 24 * 1024 * 1024;
const TOPE_PAQUETE: u64 = 72 * 1024 * 1024;

impl Paquete {
    pub fn escribe(&self) -> String {
        use base64::Engine;
        serde_json::to_string_pretty(&json!({
            "idkchat": "aspecto",
            "version": 1,
            "modo": self.modo.clave(),
            "aspecto": self.aspecto.guarda(),
            "atajos": self.atajos,
            "foto": self.foto.as_ref().map(|f| base64::engine::general_purpose::STANDARD.encode(f)),
            "figura": self.figura.as_ref().map(|f| base64::engine::general_purpose::STANDARD.encode(f)),
        }))
        .unwrap_or_default()
    }
    pub fn abre(r: &Path) -> Result<Paquete, String> {
        Self::lee(&lee(r, TOPE_PAQUETE)?)
    }
    pub fn lee(d: &[u8]) -> Result<Paquete, String> {
        use base64::Engine;
        let v: Value = serde_json::from_slice(d).map_err(|_| "no es un aspecto de IDKChat")?;
        if v["idkchat"].as_str() != Some("aspecto") {
            return Err("no es un aspecto de IDKChat".into());
        }
        if v["version"].as_u64().is_none_or(|n| n > 1) {
            return Err("lo hizo una versión más nueva de IDKChat".into());
        }
        let mut aspecto = Aspecto::de(&v["aspecto"]);
        aspecto.foto = FOTO.into();
        aspecto.figura.clear();
        aspecto.icono.clear();
        let abre = |v: &Value| v.as_str().map(|t| base64::engine::general_purpose::STANDARD.decode(t).map_err(|_| "la foto viene dañada".to_owned())).transpose();
        let foto = if aspecto.tapiz == Tapiz::Foto { abre(&v["foto"])?.map(|d| revisa(d, false)).transpose()? } else { None };
        let figura = if aspecto.personaje == Personaje::Propio { abre(&v["figura"])?.map(|d| revisa(d, true)).transpose()? } else { None };
        if figura.is_none() && aspecto.personaje == Personaje::Propio {
            aspecto.personaje = Personaje::Idk;
        }
        if foto.is_none() && aspecto.tapiz == Tapiz::Foto {
            aspecto.tapiz = Tapiz::Puntos;
        }
        let mut modo = Modo::de(&v["modo"]);
        if modo == Modo::Propio && aspecto.propio.is_none() {
            modo = Modo::Tinta;
        }
        let atajos = if v["atajos"].is_object() { v["atajos"].clone() } else { json!({}) };
        Ok(Paquete { modo, aspecto, atajos, foto, figura })
    }
}

/// Lo que la persona eligió en un diálogo, ya leído y comprobado.
pub enum Traido {
    Nada,
    Foto(Result<Vec<u8>, String>),
    /// Lo que va en el lugar de IDK.
    Figura(Result<Vec<u8>, String>),
    /// Lo que va detrás de ese chat en la lista.
    Franja(String, Result<Vec<u8>, String>),
    /// El fondo de la conversación con ese chat.
    FondoDe(String, Result<Vec<u8>, String>),
    /// El icono de la app.
    Icono(Result<Vec<u8>, String>),
    Cancion(PathBuf),
    /// Donde están los fondos.
    Carpeta(PathBuf),
    Letra(Result<Letra, String>),
    /// Temas sacados de una imagen.
    Colores(Result<Vec<Colores>, String>),
    Paquete(Result<Box<Paquete>, String>),
    Guardado(Result<PathBuf, String>),
    /// Para las notas de voz: el programa y el modelo.
    Programa(PathBuf),
    Modelo(PathBuf),
}
pub fn lee_icono(r: &Path) -> Result<Vec<u8>, String> {
    let d = lee(r, TOPE_FOTO)?;
    if matches!(crate::imagenes::clase(&d), Clase::Video(_)) {
        return Err("tiene que ser una imagen".into());
    }
    crate::imagenes::para_icono(&d)
}
pub fn lee_colores(r: &Path) -> Result<Vec<Colores>, String> {
    let d = lee(r, TOPE_FOTO)?;
    if matches!(crate::imagenes::clase(&d), Clase::Video(_)) {
        return Ok(de_puntos(&crate::sonido::primer_cuadro(r, 128)?.pixels()));
    }
    de_imagen(&d)
}
/// Una foto, un GIF o un video, listo para guardarse: a la medida en que se ve
/// y, si se mueve, de diez segundos como mucho.
pub fn lee_foto(r: &Path, figura: bool) -> Result<Vec<u8>, String> {
    let d = lee(r, TOPE_FOTO)?;
    let (uso, lado) = if figura { (Uso::Figura, LADO_FIGURA) } else { (Uso::Fondo, LADO_ADORNO) };
    let largo = |d: &[u8]| crate::imagenes::mide_gif(d).is_none_or(|(t, l)| t > SEGUNDOS * 1000 || l > lado);
    match crate::imagenes::clase(&d) {
        Clase::Video(_) => crate::sonido::chico(r, uso, false),
        // De fondo pasa a video, que pesa menos; el personaje puede tener
        // partes transparentes.
        Clase::Gif if largo(&d) => crate::sonido::chico(r, uso, figura),
        _ => revisa(d, figura),
    }
}
/// Una imagen para detrás de un chat en la lista, guardada a la medida en que
/// se ve ahí: así no se guardan megas de lo que ocupa un renglón.
pub fn lee_franja(r: &Path) -> Result<Vec<u8>, String> {
    let d = lee(r, TOPE_FOTO)?;
    match crate::imagenes::clase(&d) {
        Clase::Quieta => crate::imagenes::para_franja(&d),
        Clase::WebpAnimado => crate::imagenes::webp_a_gif(&d, crate::imagenes::LADO_FRANJA),
        c => {
            let chico = crate::sonido::chico(r, Uso::Franja, c == Clase::Gif);
            match chico {
                Ok(x) if x.len() < d.len() => Ok(x),
                // Ya era chico, o este FFmpeg no sabe hacerlo: va como está.
                _ => revisa(d, false),
            }
        }
    }
}
/// Las fotos se rehacen a su medida. Lo que se mueve va tal cual, si se puede
/// ver aquí.
fn revisa(d: Vec<u8>, figura: bool) -> Result<Vec<u8>, String> {
    let d = match crate::imagenes::clase(&d) {
        Clase::Quieta if figura => return crate::imagenes::para_figura(&d),
        Clase::Quieta => return crate::imagenes::para_fondo(&d),
        Clase::WebpAnimado => crate::imagenes::webp_a_gif(&d, if figura { LADO_FIGURA } else { LADO_ADORNO })?,
        Clase::Gif | Clase::Video(_) => d,
    };
    if !crate::sonido::hay("ffmpeg") {
        return Err("para lo que se mueve hace falta ffmpeg".into());
    }
    Ok(d)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_tema_propio_siempre_se_lee() {
        // Cualquier mezcla, hasta las imposibles: letra igual al fondo, fondo
        // claro con panel oscuro, realce igual a todo.
        let v = [0x000000, 0xFFFFFF, 0x808080, 0x777777, 0xFF0000, 0x00FF00, 0x2040C0, 0xFFF000];
        for f in v {
            for p in v {
                for t in v {
                    for r in v {
                        let q = de(f, p, t, r).paleta();
                        let x = |a, b| assert!(contraste(a, b) >= LEGIBLE, "{f:06x} {p:06x} {t:06x} {r:06x}: {}", contraste(a, b));
                        x(q.texto, q.fondo);
                        x(q.texto, q.panel);
                        x(q.tenue, q.fondo);
                        x(q.tenue, q.panel);
                        x(q.sobre_realce, q.realce);
                        x(q.sobre_tenue, q.realce);
                        assert!(q.borde_propio || contraste(q.realce, q.fondo) >= 1.4);
                    }
                }
            }
        }
        for (n, m) in MUESTRAS {
            assert_eq!(m.arreglados(), m, "{n} ya venía bien");
        }
    }

    #[test]
    fn los_colores_de_cualquier_imagen_se_leen() {
        let lisa = |c: u32| vec![super::c(c); 500];
        // Un cielo con un sol, un arcoíris, ruido, grises y de un solo color.
        let cielo: Vec<Color32> = (0..1000).map(|i| if i % 20 == 0 { c(0xF08020) } else { c(0x3070B0 + i % 8) }).collect();
        let arco: Vec<Color32> = (0..4096u32).map(|i| c(i * 4099 & 0xFFFFFF)).collect();
        for (n, p) in [("cielo", cielo.clone()), ("arco", arco), ("negro", lisa(0)), ("blanco", lisa(0xFFFFFF)), ("gris", lisa(0x808080)), ("azul", lisa(0x0000FF)), ("amarillo", lisa(0xFFFF00))] {
            let v = de_puntos(&p);
            assert!(v.len() == 2 || v.len() == 4, "{n}");
            for (k, x) in v.iter().enumerate() {
                assert!(contraste(x.texto, x.fondo) >= 7.0 && contraste(x.texto, x.panel) >= 7.0, "{n} {x:?}");
                assert!(contraste(x.realce, x.fondo) >= 2.5, "el resalte se distingue: {n} {x:?}");
                assert!(contraste(x.paleta().sobre_realce, x.realce) >= LEGIBLE, "{n} {x:?}");
                assert_eq!(x.paleta().oscuro, k % 2 == 0, "{n}: uno oscuro y uno claro");
            }
        }
        // El sol manda en el resalte y el cielo en el fondo.
        let v = de_puntos(&cielo);
        let t: Vec<f32> = v.iter().map(|x| tono(x.realce).0).collect();
        assert_eq!(v.len(), 4);
        assert!(t.iter().any(|t| (10.0..50.0).contains(t)) && t.iter().any(|t| (190.0..230.0).contains(t)), "{t:?}");
        assert!((180.0..240.0).contains(&tono(v[0].fondo).0));
        assert!(de_puntos(&[]).is_empty() && de_puntos(&[Color32::TRANSPARENT; 9]).is_empty());
        assert_eq!(de_imagen(&jpg(300)).unwrap().len() % 2, 0);
        assert!(de_imagen(b"nada").is_err());
    }

    #[test]
    fn temas_con_nombre() {
        let (a, b) = (MUESTRAS[3].1, MUESTRAS[4].1);
        let mut t = Temas::default();
        assert!(t.pon("  ", a).is_err() && t.llama("x").is_err());
        t.pon(" Uno ", a).unwrap();
        t.pon("Dos", b).unwrap();
        assert_eq!((t.lista.len(), t.actual.as_deref()), (2, Some("Dos")));
        assert!(t.llama("Uno").is_err(), "no pisa a otro");
        t.llama("Tres").unwrap();
        t.pon("Uno", b).unwrap();
        assert_eq!((t.lista.len(), t.busca("Uno"), t.busca("Dos")), (2, Some(b), None));
        assert_eq!(Temas::de(&t.guarda(), None), t);
        t.borra();
        assert_eq!((t.lista.len(), t.actual.as_deref()), (1, None));
        // El tema sin nombre de antes no se pierde; uno de los listos no se copia.
        let mio = Colores { realce: Color32::RED, ..a };
        assert_eq!(Temas::de(&Value::Null, Some(mio)).busca("Mi tema"), Some(mio));
        assert_eq!(Temas::de(&Value::Null, Some(a)), Temas::default());
    }

    #[test]
    fn el_fondo_de_un_chat_se_escribe_y_se_lee() {
        let d = tempfile::tempdir().unwrap();
        let foto = guarda_foto(d.path(), b"una").unwrap();
        assert_ne!(foto, guarda_foto(d.path(), b"otra").unwrap());
        assert!(d.path().join(&foto).exists());
        let f = Fondo { tapiz: Tapiz::Foto, foto, nota: 60 };
        assert_eq!(Fondo::lee(&f.escribe()), Some(f));
        assert_eq!(Fondo::lee("rayas||35").map(|f| f.tapiz), Some(Tapiz::Rayas));
        // Nada de salirse de la carpeta.
        assert_eq!(Fondo::lee("foto|../../otra.jpg|35").map(|f| (f.tapiz, f.foto)), Some((Tapiz::Puntos, String::new())));
        assert_eq!(Fondo::lee("no sé"), None);
        // La imagen de la lista va en el mismo texto, con fondo propio o sin él.
        let foto = guarda_foto(d.path(), b"una").unwrap();
        let f = Franja { foto, nota: 55, alto: 20 };
        for fondo in [None, Some(Fondo { tapiz: Tapiz::Rayas, foto: String::new(), nota: 35 })] {
            let x = DelChat { fondo: fondo.clone(), franja: Some(f.clone()) };
            let t = x.escribe().unwrap();
            assert_eq!(DelChat::lee(Some(&t)), x);
            assert_eq!(Fondo::lee(&t), fondo, "una versión de antes lee su parte");
        }
        assert_eq!(DelChat::lee(Some("rayas||35")).escribe().as_deref(), Some("rayas||35"));
        assert_eq!((DelChat::default().escribe(), DelChat::lee(None)), (None, DelChat::default()));
        assert_eq!(DelChat::lee(Some("|||../../x.gif|40|50")).franja, None);
        assert_eq!(DelChat::lee(Some(&format!("|||{}|200|x", f.foto))).franja.map(|f| (f.nota, f.alto)), Some((60, 50)));
    }

    #[test]
    fn colores_escritos() {
        assert_eq!(de_hex(" #1a2B3c "), Some(c(0x1A2B3C)));
        assert_eq!(de_hex("1a2B3c").map(hex).as_deref(), Some("#1A2B3C"));
        assert!(["", "#12", "#12345g", "#1234567", "+12345", "áéí"].iter().all(|t| de_hex(t).is_none()));
    }

    fn jpg(lado: u32) -> Vec<u8> {
        let mut d = std::io::Cursor::new(vec![]);
        image::RgbImage::from_fn(lado, lado / 2, |x, y| image::Rgb([x as u8, y as u8, 90])).write_to(&mut d, image::ImageFormat::Png).unwrap();
        d.into_inner()
    }

    #[test]
    fn exportar_e_importar_da_lo_mismo() {
        let a = Aspecto { propio: Some(MUESTRAS[4].1), letra: Some("Lora".into()), tam: 17.5, zoom: 120, densidad: Densidad::Compacta, globo: Globo::Recto, tapiz: Tapiz::Foto, nota: 60, saludo: ["Hola".into(), String::new()], con_saludo: false, ..Default::default() };
        let p = Paquete { modo: Modo::Propio, aspecto: a.clone(), atajos: json!({"tema": ["Ctrl+T"]}), foto: Some(jpg(400)), figura: None };
        let q = Paquete::lee(p.escribe().as_bytes()).ok().expect("se entiende");
        assert_eq!((q.aspecto, q.modo, q.atajos), (a, Modo::Propio, p.atajos));
        let i = image::load_from_memory(&q.foto.unwrap()).unwrap();
        assert_eq!((i.width(), i.height()), (400, 200));
    }

    #[test]
    fn un_gif_viaja_y_se_guarda_como_es() {
        if !crate::sonido::hay("ffmpeg") {
            return;
        }
        let g = crate::imagenes::pruebas::gif(3);
        let a = Aspecto { tapiz: Tapiz::Foto, personaje: Personaje::Propio, figura_tam: 120, ..Default::default() };
        let q = Paquete::lee(Paquete { modo: Modo::Tinta, aspecto: a, atajos: json!({}), foto: Some(g.clone()), figura: Some(g.clone()) }.escribe().as_bytes()).ok().unwrap();
        assert!(q.foto == Some(g.clone()) && q.figura == Some(g.clone()));
        assert_eq!((q.aspecto.personaje, q.aspecto.figura_tam), (Personaje::Propio, 120));
        let d = tempfile::tempdir().unwrap();
        let n = guarda_foto(d.path(), &g).unwrap();
        assert!(n.ends_with(".gif") && se_mueve(&n) && es_foto(&n) && !se_mueve(FOTO));
        assert!(!es_foto("fondo-0123456789abcdef.exe") && !es_foto("fondo-0123456789abcdef.gif/../x"));
        // Sin su archivo, vuelve IDK.
        let q = Paquete::lee(r#"{"idkchat":"aspecto","version":1,"aspecto":{"personaje":"propio","figura":"../../x.gif","saludo":["a\nb",7]}}"#.as_bytes()).ok().unwrap();
        assert_eq!((q.aspecto.personaje, q.aspecto.figura.as_str(), q.aspecto.dice()), (Personaje::Idk, "", ["ab", SALUDO[1]]));
        assert!(q.aspecto.con_saludo, "lo guardado antes de esta opción lo sigue enseñando");
    }

    #[test]
    fn un_archivo_raro_no_se_importa() {
        let no = |t: &str| Paquete::lee(t.as_bytes()).err().unwrap_or_default();
        assert!(no("hola").contains("no es un aspecto"));
        assert!(no("{}").contains("no es un aspecto"));
        assert!(no(r#"{"idkchat":"aspecto","version":9}"#).contains("más nueva"));
        assert!(!no(r#"{"idkchat":"aspecto","version":1,"aspecto":{"fondo":"foto"},"foto":"bm8gZXMgdW5hIGZvdG8="}"#).is_empty());
        // Valores fuera de lugar: se quedan al borde o de fábrica.
        let p = Paquete::lee(r##"{"idkchat":"aspecto","version":1,"modo":"propio","aspecto":{"tam":900,"zoom":-4,"densidad":7,"fondo":"foto","colores":["#fff"]}}"##.as_bytes()).ok().unwrap();
        assert_eq!((p.modo, p.aspecto.tam, p.aspecto.zoom, p.aspecto.tapiz), (Modo::Tinta, LETRA.1, ZOOM.0, Tapiz::Puntos));
        assert_eq!(p.aspecto.densidad, Densidad::Normal);
    }

    #[test]
    fn una_letra_danada_no_cierra_el_programa() {
        let r = Path::new(env!("CARGO_MANIFEST_DIR")).join("recursos/Inter-Regular.ttf");
        let l = Letra::abre(&r).ok().expect("Inter sirve");
        assert_eq!(l.nombre, "Inter");
        assert!(l.fuerte.is_some(), "encuentra Inter-SemiBold al lado");
        let d = tempfile::tempdir().unwrap();
        l.guarda(d.path()).unwrap();
        assert!(Letra::guardada(d.path(), "Inter").is_some_and(|x| x.fuerte.is_some()));
        // Cortada, vacía o de otra cosa.
        for malo in [&l.normal[..900], &[][..], &b"no soy una letra"[..]] {
            std::fs::write(d.path().join(NORMAL), malo).unwrap();
            assert!(Letra::guardada(d.path(), "Inter").is_none());
        }
        // Una sin letras normales, como la de símbolos.
        assert!(Letra::abre(&r.with_file_name("NotoSimbolos2.ttf")).is_err());
        quita_letra(d.path());
        assert!(!d.path().join(NORMAL).exists() && !d.path().join(FUERTE).exists());
    }

    #[test]
    fn la_foto_del_fondo_se_achica() {
        let i = image::load_from_memory(&para(jpg(3000))).unwrap();
        assert_eq!((i.width(), i.height()), (1920, 960));
        assert!(crate::imagenes::para_fondo(b"nada").is_err());
    }
    fn para(d: Vec<u8>) -> Vec<u8> {
        crate::imagenes::para_fondo(&d).unwrap()
    }
}
