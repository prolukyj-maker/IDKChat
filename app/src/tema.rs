//! Tinta y papel: solo blanco, negro y tramas. Quien quiera otros colores los
//! pone en `aspecto.rs`.

use crate::aspecto::Letra;
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Rect, Stroke, TextureHandle, TextureOptions, pos2, vec2};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Modo {
    #[default]
    Tinta,
    Papel,
    /// Los colores que eligió la persona.
    Propio,
}

/// Colores por su función, para que los dos modos compartan el dibujo.
#[derive(PartialEq, Clone, Copy)]
pub struct Paleta {
    pub fondo: Color32,
    pub panel: Color32,
    pub linea: Color32,
    pub texto: Color32,
    pub tenue: Color32,
    /// Lo que resalta: globos propios, chat elegido, contadores.
    pub realce: Color32,
    pub sobre_realce: Color32,
    /// Lo secundario encima de lo que resalta.
    pub sobre_tenue: Color32,
    pub realce_tenue: Color32,
    pub trama: Color32,
    pub oscuro: bool,
    /// Los globos propios se confunden con el fondo: van con borde.
    pub borde_propio: bool,
}

impl Modo {
    pub fn clave(self) -> &'static str {
        match self {
            Modo::Tinta => "tinta",
            Modo::Papel => "papel",
            Modo::Propio => "propio",
        }
    }
    pub fn de(v: &serde_json::Value) -> Self {
        [Modo::Papel, Modo::Propio].into_iter().find(|m| v.as_str() == Some(m.clave())).unwrap_or_default()
    }
    pub fn nombre(self) -> &'static str {
        match self {
            Modo::Tinta => "tinta",
            Modo::Papel => "papel",
            Modo::Propio => "mi tema",
        }
    }
    /// Los de fábrica. El propio vive en `Aspecto`; sin él, tinta.
    pub fn paleta(self) -> Paleta {
        let c = Color32::from_rgb;
        match self {
            Modo::Tinta | Modo::Propio => Paleta {
                fondo: c(14, 14, 16),
                panel: c(21, 21, 24),
                linea: c(52, 52, 57),
                texto: c(244, 242, 236),
                tenue: c(152, 150, 144),
                realce: c(244, 242, 236),
                sobre_realce: c(14, 14, 16),
                sobre_tenue: c(92, 90, 84),
                realce_tenue: c(98, 96, 90),
                trama: Color32::from_white_alpha(8),
                oscuro: true,
                borde_propio: false,
            },
            Modo::Papel => Paleta {
                fondo: c(246, 244, 238),
                panel: c(255, 254, 250),
                linea: c(204, 201, 192),
                texto: c(18, 18, 20),
                tenue: c(104, 102, 96),
                realce: c(18, 18, 20),
                sobre_realce: c(250, 248, 243),
                sobre_tenue: c(186, 184, 176),
                realce_tenue: c(168, 166, 158),
                trama: Color32::from_black_alpha(13),
                oscuro: false,
                borde_propio: false,
            },
        }
    }
}

pub const TITULO: &str = "titulo";
pub const FUERTE: &str = "fuerte";
pub fn titulo(t: f32) -> FontId {
    FontId::new(t, FontFamily::Name(TITULO.into()))
}
pub fn fuerte(t: f32) -> FontId {
    FontId::new(t, FontFamily::Name(FUERTE.into()))
}
pub fn normal(t: f32) -> FontId {
    FontId::new(t, FontFamily::Proportional)
}

/// Fuentes del sistema para lo que las nuestras no traen, en orden. De cada
/// una se usa el primer nombre que aparezca.
const DEL_SISTEMA: [(&str, &[&str]); 14] = [
    ("emoji", &["NotoColorEmoji.ttf", "NotoColorEmoji-Regular.ttf", "NotoColorEmojiLegacy.ttf", "seguiemj.ttf"]),
    ("cjk", &["NotoSansCJK-Regular.ttc", "NotoSansCJK.ttc", "SourceHanSans-Regular.ttc", "msgothic.ttc"]),
    ("dejavu", &["DejaVuSans.ttf", "seguisym.ttf"]),
    ("arabe", &["NotoSansArabic-Regular.ttf"]),
    ("hebreo", &["NotoSansHebrew-Regular.ttf"]),
    ("devanagari", &["NotoSansDevanagari-Regular.ttf"]),
    ("tailandes", &["NotoSansThai-Regular.ttf"]),
    // Escrituras que la gente usa de adorno en nombres y estados.
    ("tibetano", &["NotoSerifTibetan-Regular.ttf"]),
    ("javanes", &["NotoSansJavanese-Regular.ttf"]),
    ("aborigen", &["NotoSansCanadianAboriginal-Regular.ttf"]),
    ("cingales", &["NotoSansSinhala-Regular.ttf"]),
    ("etiope", &["NotoSansEthiopic-Regular.ttf"]),
    ("yi", &["NotoSansYi-Regular.ttf"]),
    ("bamum", &["NotoSansBamum-Regular.ttf"]),
];

/// Para probar ventanas. Una letra que nadie sabe dibujar detiene la prueba,
/// salvo en Windows, que no trae las escrituras raras de la demostración.
#[cfg(test)]
pub fn banco<S>() -> egui_kittest::HarnessBuilder<S> {
    let b = egui_kittest::Harness::builder();
    if cfg!(windows) { b.allow_missing_glyphs() } else { b }
}

fn busca_fuentes() -> std::collections::HashMap<String, std::path::PathBuf> {
    use std::path::PathBuf;
    let casa = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut pend = vec![PathBuf::from("/usr/share/fonts"), "/usr/local/share/fonts".into(), casa.join(".local/share/fonts"), casa.join(".fonts"), "C:\\Windows\\Fonts".into()];
    let mut v = std::collections::HashMap::new();
    let mut vistas = 0;
    while let Some(d) = pend.pop() {
        vistas += 1;
        if vistas > 3000 {
            break;
        }
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                pend.push(e.path());
            } else if let Some(n) = e.file_name().to_str().filter(|n| DEL_SISTEMA.iter().any(|x| x.1.contains(n))) {
                v.entry(n.to_owned()).or_insert_with(|| e.path());
            }
        }
    }
    v
}

/// Se abren proyectadas en memoria: solo se cargan las páginas que se usan.
/// Una vez por programa, aunque la ventana se cierre y se vuelva a abrir.
fn del_sistema() -> &'static [(&'static str, &'static [u8])] {
    static V: std::sync::OnceLock<Vec<(&'static str, &'static [u8])>> = std::sync::OnceLock::new();
    V.get_or_init(|| {
        let hay = busca_fuentes();
        DEL_SISTEMA
            .iter()
            .filter_map(|(n, nombres)| {
                let f = std::fs::File::open(nombres.iter().find_map(|r| hay.get(*r))?).ok()?;
                // SAFETY: las fuentes del sistema no se reescriben en uso; los
                // gestores de paquetes las reemplazan por un archivo nuevo.
                let m = unsafe { memmap2::Mmap::map(&f) }.ok()?;
                let datos: &'static [u8] = Box::leak(Box::new(m));
                Some((*n, datos))
            })
            .collect()
    })
}

/// `propia`: la letra que eligió la persona, ya comprobada. Los títulos siguen
/// con la suya, que es parte de cómo es IDKChat.
pub fn pon_fuentes(ctx: &egui::Context, propia: Option<Letra>) {
    let mut f = FontDefinitions::default();
    let mut pon = |n: &str, d: FontData| {
        f.font_data.insert(n.to_owned(), Arc::new(d));
    };
    pon("inter", FontData::from_static(include_bytes!("../recursos/Inter-Regular.ttf")));
    pon("inter600", FontData::from_static(include_bytes!("../recursos/Inter-SemiBold.ttf")));
    pon("shippori", FontData::from_static(include_bytes!("../recursos/Shippori-ExtraBold.ttf")));
    // Letras decoradas (𝓐 𝔸 🅰) y símbolos, para que se vean en cualquier equipo.
    pon("mate", FontData::from_static(include_bytes!("../recursos/NotoMath.ttf")));
    pon("simbolos", FontData::from_static(include_bytes!("../recursos/NotoSimbolos.ttf")));
    pon("simbolos2", FontData::from_static(include_bytes!("../recursos/NotoSimbolos2.ttf")));
    let (mut base_n, mut base_f) = ("inter", "inter600");
    if let Some(l) = propia {
        let normal = FontData::from_owned(l.normal);
        let fuerte = l.fuerte.map(FontData::from_owned).or_else(|| {
            // Una letra variable trae la negrita adentro.
            let a = normal.variation_axes().into_iter().find(|a| a.tag.to_string() == "wght")?;
            let peso = egui::FontTweak { coords: egui::epaint::text::VariationCoords::new([(b"wght", 650f32.clamp(a.range.min, a.range.max))]), ..Default::default() };
            Some(normal.clone().tweak(peso))
        });
        if let Some(f) = fuerte {
            pon("propia600", f);
            base_f = "propia600";
        }
        pon("propia", normal);
        base_n = "propia";
    }
    let extra: Vec<String> = del_sistema()
        .iter()
        .map(|(n, d)| {
            pon(n, FontData::from_static(d));
            n.to_string()
        })
        .collect();
    let base = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let cadena = |primera: &str| {
        let mut v = vec![primera.to_owned(), "inter".to_owned()];
        // Los emojis a color primero; los de una tinta, si no hay otros.
        v.extend(extra.iter().filter(|e| *e == "emoji").cloned());
        v.extend(["mate", "simbolos", "simbolos2"].map(str::to_owned));
        v.extend(base.iter().filter(|b| !b.starts_with("Ubuntu")).cloned());
        v.extend(extra.iter().filter(|e| *e != "emoji").cloned());
        v.dedup();
        v
    };
    f.families.insert(FontFamily::Proportional, cadena(base_n));
    f.families.insert(FontFamily::Name(FUERTE.into()), cadena(base_f));
    f.families.insert(FontFamily::Name(TITULO.into()), cadena("shippori"));
    let mono = f.families.get(&FontFamily::Monospace).and_then(|m| m.first().cloned());
    f.families.insert(FontFamily::Monospace, cadena(mono.as_deref().unwrap_or("inter")));
    ctx.set_fonts(f);
}

pub fn aplica(ctx: &egui::Context, p: Paleta) {
    let mut v = if p.oscuro { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.fondo;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1.5, p.texto);
    v.window_corner_radius = CornerRadius::same(6);
    v.menu_corner_radius = CornerRadius::same(6);
    v.window_shadow = egui::Shadow { offset: [4, 4], blur: 0, spread: 0, color: Color32::from_black_alpha(110) };
    v.popup_shadow = v.window_shadow;
    v.extreme_bg_color = p.panel;
    v.override_text_color = Some(p.texto);
    v.selection.bg_fill = p.realce_tenue;
    v.selection.stroke = Stroke::new(1.0, p.texto);
    v.hyperlink_color = p.texto;
    v.text_cursor.stroke = Stroke::new(2.0, p.texto);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(4);
        w.fg_stroke = Stroke::new(1.0, p.texto);
        w.bg_stroke = Stroke::new(1.0, p.linea);
        w.weak_bg_fill = p.panel;
        w.bg_fill = p.panel;
        w.expansion = 0.0;
    }
    v.widgets.hovered.weak_bg_fill = p.linea;
    v.widgets.hovered.bg_fill = p.linea;
    v.widgets.active.weak_bg_fill = p.linea;
    v.widgets.open.weak_bg_fill = p.linea;
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(12.0, 7.0);
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.scroll = egui::style::ScrollStyle::thin();
        s.animation_time = 0.12;
        s.interaction.selectable_labels = false;
        for (e, f) in [
            (egui::TextStyle::Body, normal(14.0)),
            (egui::TextStyle::Button, normal(14.0)),
            (egui::TextStyle::Small, normal(12.0)),
            (egui::TextStyle::Heading, titulo(24.0)),
        ] {
            s.text_styles.insert(e, f);
        }
    });
}

/// Rayas finas en diagonal, como las que se rayan a mano para una sombra.
pub fn rayas(ctx: &egui::Context) -> TextureHandle {
    const N: usize = 32;
    let mut i = egui::ColorImage::filled([N, N], Color32::TRANSPARENT);
    for y in 0..N {
        for x in 0..N {
            // Lejanía a la raya más próxima; se repite cada media baldosa.
            let d = ((x + y) % (N / 2)) as f32 + 0.5 - 4.0;
            i[(x, y)] = Color32::from_white_alpha(((2.6 - d.abs()).clamp(0.0, 1.0) * 255.0) as u8);
        }
    }
    ctx.load_texture("rayas", i, TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR })
}

/// Trama de puntos: una baldosa que se repite, dibujada una sola vez.
pub fn trama(ctx: &egui::Context) -> TextureHandle {
    const N: usize = 32;
    let mut i = egui::ColorImage::filled([N, N], Color32::TRANSPARENT);
    for y in 0..N {
        for x in 0..N {
            // Puntos en rejilla girada 45°, como las tramas de verdad.
            let cerca = [(0.0, 0.0), (N as f32, 0.0), (0.0, N as f32), (N as f32, N as f32), (N as f32 / 2.0, N as f32 / 2.0)]
                .iter()
                .map(|(a, b)| ((x as f32 + 0.5 - a).powi(2) + (y as f32 + 0.5 - b).powi(2)).sqrt())
                .fold(f32::MAX, f32::min);
            let a = ((7.2 - cerca).clamp(0.0, 1.0) * 255.0) as u8;
            i[(x, y)] = Color32::from_white_alpha(a);
        }
    }
    ctx.load_texture("trama", i, TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR })
}

/// Cubre `r` con la trama. `paso` es el tamaño de cada baldosa en pantalla.
pub fn pinta_trama(p: &egui::Painter, t: &TextureHandle, r: Rect, paso: f32, color: Color32) {
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(r.width() / paso, r.height() / paso));
    p.image(t.id(), r, uv, color);
}
