//! Cómo se ve la ventana, a gusto de cada quien: colores, letra, densidad,
//! globos y fondo. También el archivo con que se lleva a otro equipo.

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
    Tapiz { Puntos "puntos" "Puntos", Rayas "rayas" "Rayas", Liso "liso" "Liso", Foto "foto" "Foto…" }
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
pub const MUESTRAS: [(&str, Colores); 6] = [
    ("Tinta", de(0x0E0E10, 0x151518, 0xF4F2EC, 0xF4F2EC)),
    ("Papel", de(0xF6F4EE, 0xFFFEFA, 0x121214, 0x121214)),
    ("Noche", de(0x000000, 0x000000, 0xF2F2F2, 0xF2F2F2)),
    ("Periódico", de(0xE9DFC8, 0xF3EBD8, 0x2A2118, 0x3B2C1D)),
    ("Cianotipo", de(0x0C2340, 0x123057, 0xEAF2FA, 0xEAF2FA)),
    ("Riso", de(0xFFF4EE, 0xFFFBF8, 0x3A0D14, 0xC4203A)),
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
}
impl Default for Aspecto {
    fn default() -> Self {
        Self::de(&Value::Null)
    }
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
        })
    }
    pub fn paleta(&self, m: Modo) -> Paleta {
        match (m, self.propio) {
            (Modo::Propio, Some(x)) => x.paleta(),
            (m, _) => m.paleta(),
        }
    }
    pub fn estilo(&self) -> Estilo {
        Estilo { k: self.tam / LETRA.2, densidad: self.densidad, globo: self.globo, foto: self.tapiz == Tapiz::Foto }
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
        return Err("el archivo es demasiado grande".into());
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

/// Un aspecto en un archivo. No lleva la letra, que suele tener dueño, ni
/// nada de la cuenta.
pub struct Paquete {
    pub modo: Modo,
    pub aspecto: Aspecto,
    pub atajos: Value,
    /// La foto del fondo, ya revisada.
    pub foto: Option<Vec<u8>>,
}
const TOPE_PAQUETE: u64 = 16 * 1024 * 1024;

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
        let foto = match v["foto"].as_str().filter(|_| aspecto.tapiz == Tapiz::Foto) {
            Some(t) => Some(crate::imagenes::para_fondo(&base64::engine::general_purpose::STANDARD.decode(t).map_err(|_| "la foto viene dañada")?)?),
            None => None,
        };
        if foto.is_none() && aspecto.tapiz == Tapiz::Foto {
            aspecto.tapiz = Tapiz::Puntos;
        }
        let mut modo = Modo::de(&v["modo"]);
        if modo == Modo::Propio && aspecto.propio.is_none() {
            modo = Modo::Tinta;
        }
        let atajos = if v["atajos"].is_object() { v["atajos"].clone() } else { json!({}) };
        Ok(Paquete { modo, aspecto, atajos, foto })
    }
}

/// Lo que la persona eligió en un diálogo, ya leído y comprobado.
pub enum Traido {
    Nada,
    Foto(Result<Vec<u8>, String>),
    Letra(Result<Letra, String>),
    Paquete(Result<Box<Paquete>, String>),
    Guardado(Result<PathBuf, String>),
}
pub fn lee_foto(r: &Path) -> Result<Vec<u8>, String> {
    crate::imagenes::para_fondo(&lee(r, 64 * 1024 * 1024)?)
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
        let a = Aspecto { propio: Some(MUESTRAS[4].1), letra: Some("Lora".into()), tam: 17.5, zoom: 120, densidad: Densidad::Compacta, globo: Globo::Recto, tapiz: Tapiz::Foto, nota: 60 };
        let p = Paquete { modo: Modo::Propio, aspecto: a.clone(), atajos: json!({"tema": ["Ctrl+T"]}), foto: Some(jpg(400)) };
        let q = Paquete::lee(p.escribe().as_bytes()).ok().expect("se entiende");
        assert_eq!((q.aspecto, q.modo, q.atajos), (a, Modo::Propio, p.atajos));
        let i = image::load_from_memory(&q.foto.unwrap()).unwrap();
        assert_eq!((i.width(), i.height()), (400, 200));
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
