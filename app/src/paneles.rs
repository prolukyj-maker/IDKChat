//! Emojis, stickers y elegir chats: lo que se abre encima de la conversación.

use crate::imagenes::Imagenes;
use crate::tema::{self, Paleta};
use eframe::egui::{self, Align2, Color32, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use idkchat_motor::historial::sin_tildes;
use std::path::PathBuf;
use std::sync::OnceLock;

pub struct Emoji {
    pub grupo: u8,
    pub e: &'static str,
    pub claves: &'static str,
}

pub fn emojis() -> &'static [Emoji] {
    static V: OnceLock<Vec<Emoji>> = OnceLock::new();
    V.get_or_init(|| {
        include_str!("../recursos/emojis.tsv")
            .lines()
            .filter_map(|l| {
                let mut p = l.split('\t');
                Some(Emoji { grupo: p.next()?.parse().ok()?, e: p.next()?, claves: p.next()? })
            })
            .collect()
    })
}

/// Cada palabra buscada tiene que empezar alguna de las claves.
pub fn busca_emoji(q: &str) -> Vec<&'static Emoji> {
    let q = sin_tildes(q);
    let mut v: Vec<(usize, &Emoji)> = emojis()
        .iter()
        .filter_map(|e| {
            let p = q.split_whitespace().map(|w| e.claves.split(' ').position(|c| c.starts_with(w))).collect::<Option<Vec<_>>>()?;
            // Primero los que lo llevan en el nombre, no en las etiquetas.
            Some((p.into_iter().sum(), e))
        })
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pestana {
    Emojis,
    Stickers,
}

pub enum Elegido {
    Emoji(String),
    Sticker(PathBuf),
    QuitarSticker(PathBuf),
}

pub struct Selector {
    pub pestana: Pestana,
    pub buscar: String,
    /// Los usados hace poco, el último primero.
    pub recientes: Vec<String>,
    pub stickers: Vec<PathBuf>,
    /// Los que traen sonido.
    suenan: std::collections::HashSet<PathBuf>,
    enfocar: bool,
    /// El elegido con las flechas; `None` mientras se escribe.
    cursor: Option<usize>,
    desplazada: f32,
    /// Cuántos hay en cada fila dibujada la última vez.
    largos: Vec<usize>,
    /// Emojis que la fuente de este equipo sabe dibujar.
    puede: std::collections::HashSet<&'static str>,
}

const GRUPOS: [(u8, &str, &str); 9] = [
    (255, "🕘", "Recientes"),
    (0, "😀", "Caras y personas"),
    (3, "🐻", "Animales y naturaleza"),
    (4, "🍔", "Comida"),
    (5, "🚗", "Viajes"),
    (6, "⚽", "Actividades"),
    (7, "💡", "Objetos"),
    (8, "❤️", "Símbolos"),
    (9, "🏁", "Banderas"),
];

impl Selector {
    pub fn nuevo(recientes: Vec<String>) -> Self {
        Selector { pestana: Pestana::Emojis, buscar: String::new(), recientes, stickers: vec![], suenan: Default::default(), enfocar: false, cursor: None, desplazada: 0.0, largos: vec![], puede: Default::default() }
    }
    pub fn abre(&mut self, p: Pestana) {
        self.pestana = p;
        self.buscar.clear();
        self.enfocar = true;
        self.cursor = None;
    }
    /// Flechas sobre una cuadrícula cuyas filas tienen esos largos.
    fn flechas(&mut self, ui: &Ui, filas: &[usize]) -> bool {
        let total: usize = filas.iter().sum();
        if total == 0 {
            self.cursor = None;
            return false;
        }
        let paso = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        let antes = self.cursor.map(|c| c.min(total - 1));
        let Some(c) = antes else {
            self.cursor = paso(egui::Key::ArrowDown).then_some(0);
            return self.cursor.is_some();
        };
        // En qué fila y columna está.
        let (mut f, mut ini) = (0, 0);
        while c >= ini + filas[f] {
            ini += filas[f];
            f += 1;
        }
        let col = c - ini;
        let llenas = |mut r: Box<dyn Iterator<Item = usize>>| r.find(|x| filas[*x] > 0);
        let en = |g: usize| filas[..g].iter().sum::<usize>() + col.min(filas[g] - 1);
        self.cursor = if paso(egui::Key::ArrowRight) {
            Some((c + 1).min(total - 1))
        } else if paso(egui::Key::ArrowLeft) {
            Some(c.saturating_sub(1))
        } else if paso(egui::Key::ArrowDown) {
            Some(llenas(Box::new(f + 1..filas.len())).map(en).unwrap_or(c))
        } else if paso(egui::Key::ArrowUp) {
            // Más arriba está el cuadro de buscar.
            llenas(Box::new((0..f).rev())).map(en)
        } else {
            Some(c)
        };
        self.cursor != Some(c)
    }
    pub fn usa(&mut self, e: &str) {
        self.recientes.retain(|x| x != e);
        self.recientes.insert(0, e.to_owned());
        self.recientes.truncate(32);
    }

    /// `solo_emojis`: para elegir una reacción.
    pub fn muestra(&mut self, ui: &mut Ui, pal: Paleta, imagenes: &mut Imagenes, solo_emojis: bool) -> Option<Elegido> {
        ui.set_min_size(vec2(348.0, 340.0));
        ui.set_max_size(vec2(348.0, 340.0));
        let mut sale = None;
        if !solo_emojis {
            ui.horizontal(|ui| {
                for (p, t) in [(Pestana::Emojis, "Emojis"), (Pestana::Stickers, "Stickers")] {
                    let si = self.pestana == p;
                    let b = egui::Button::new(egui::RichText::new(t).font(if si { tema::fuerte(13.5) } else { tema::normal(13.5) }).color(if si { pal.sobre_realce } else { pal.texto })).fill(if si { pal.realce } else { Color32::TRANSPARENT });
                    if ui.add(b).clicked() {
                        self.pestana = p;
                        self.enfocar = true;
                        self.cursor = None;
                    }
                }
            });
        }
        if self.pestana == Pestana::Stickers && !solo_emojis {
            return self.pinta_stickers(ui, pal, imagenes);
        }
        // Con uno elegido, ← → y Enter son para la cuadrícula.
        let elige = self.cursor.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let largos = std::mem::take(&mut self.largos);
        let movio = self.flechas(ui, &largos);
        let r = ui.add(egui::TextEdit::singleline(&mut self.buscar).hint_text(egui::RichText::new("Buscar emoji").color(pal.tenue)).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
        if std::mem::take(&mut self.enfocar) {
            r.request_focus();
        }
        if r.changed() {
            self.cursor = None;
        }
        if self.puede.is_empty() {
            let f = tema::normal(23.0);
            self.puede = ui.fonts_mut(|x| emojis().iter().map(|e| e.e).filter(|e| e.chars().all(|c| matches!(c as u32, 0x200d | 0xfe0f | 0x20e3 | 0xe0020..=0xe007f) || x.has_glyph(&f, c))).collect());
        }
        const COL: usize = 9;
        const LADO: f32 = 37.0;
        // Filas ya cortadas: solo se dibujan las que se ven.
        enum Fila<'a> {
            Titulo(&'static str),
            Emojis(Vec<&'a str>),
        }
        let mut filas = vec![];
        let mut inicio = vec![];
        let pon = |filas: &mut Vec<Fila>, v: Vec<&'static str>| filas.extend(v.chunks(COL).map(|c| Fila::Emojis(c.to_vec())));
        if self.buscar.trim().is_empty() {
            for (g, _, t) in GRUPOS {
                inicio.push(filas.len());
                if g == 255 {
                    if !self.recientes.is_empty() {
                        filas.push(Fila::Titulo(t));
                        filas.extend(self.recientes.chunks(COL).map(|c| Fila::Emojis(c.iter().map(String::as_str).collect())));
                    }
                } else {
                    filas.push(Fila::Titulo(t));
                    pon(&mut filas, emojis().iter().filter(|e| e.grupo == g && self.puede.contains(e.e)).map(|e| e.e).collect());
                }
            }
        } else {
            pon(&mut filas, busca_emoji(self.buscar.trim()).into_iter().filter(|e| self.puede.contains(e.e)).take(180).map(|e| e.e).collect());
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if enter && let Some(Fila::Emojis(v)) = filas.first() {
            sale = Some(v[0].to_owned());
        }
        self.largos = filas.iter().map(|f| if let Fila::Emojis(v) = f { v.len() } else { 0 }).collect();
        let mut ir = None;
        // Dónde está el elegido: fila y columna.
        let aqui = self.cursor.and_then(|c| {
            let mut ini = 0;
            self.largos.iter().enumerate().find_map(|(f, n)| {
                let r = (c < ini + n).then(|| (f, c - ini));
                ini += n;
                r
            })
        });
        if let Some((f, i)) = aqui.filter(|_| elige)
            && let Fila::Emojis(v) = &filas[f]
        {
            sale = Some(v[i].to_owned());
        }
        if !inicio.is_empty() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (i, (_, e, t)) in GRUPOS.iter().enumerate() {
                    if ui.add(egui::Button::new(egui::RichText::new(*e).size(15.0)).frame(false).min_size(vec2(LADO, 26.0))).on_hover_text(*t).clicked() {
                        ir = Some(inicio[i] as f32 * LADO);
                    }
                }
            });
        }
        let mut a = egui::ScrollArea::vertical().id_salt("emojis").auto_shrink(false);
        if let Some((f, _)) = aqui.filter(|_| movio) {
            let (y, alto) = (f as f32 * LADO, ui.available_height());
            ir = Some(if y < self.desplazada + LADO { (y - LADO).max(0.0) } else { self.desplazada.max(y + LADO - alto) });
        }
        if let Some(y) = ir {
            a = a.vertical_scroll_offset(y);
        }
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if filas.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("Ningún emoji se llama así").color(pal.tenue)));
        }
        let s = a.show_rows(ui, LADO, filas.len(), |ui, rango| {
            for (n, f) in filas[rango.clone()].iter().enumerate().map(|(n, f)| (n + rango.start, f)) {
                let (r, _) = ui.allocate_exact_size(vec2(COL as f32 * LADO, LADO), Sense::hover());
                match f {
                    Fila::Titulo(t) => {
                        ui.painter().text(r.left_bottom() + vec2(4.0, -8.0), Align2::LEFT_BOTTOM, t, tema::fuerte(12.5), pal.tenue);
                    }
                    Fila::Emojis(v) => {
                        for (i, e) in v.iter().enumerate() {
                            let c = Rect::from_min_size(r.min + vec2(i as f32 * LADO, 0.0), Vec2::splat(LADO));
                            let rb = ui.interact(c, ui.scope_id().with((r.top() as i32, i, *e)), Sense::click());
                            if rb.hovered() {
                                ui.painter().rect_filled(c, 5, pal.linea);
                            }
                            if aqui == Some((n, i)) {
                                ui.painter().rect_stroke(c.shrink(1.5), 5, Stroke::new(2.5, pal.texto), egui::StrokeKind::Inside);
                            }
                            ui.painter().text(c.center(), Align2::CENTER_CENTER, e, tema::normal(23.0), pal.texto);
                            if rb.clicked() {
                                sale = Some((*e).to_owned());
                            }
                        }
                    }
                }
            }
        });
        self.desplazada = s.state.clamped_offset().y;
        sale.map(|e| {
            self.usa(&e);
            Elegido::Emoji(e)
        })
    }

    pub fn pon_stickers(&mut self, v: Vec<PathBuf>) {
        self.suenan = v.iter().filter(|s| idkchat_motor::sonido_de(s).is_file()).cloned().collect();
        self.stickers = v;
    }

    fn pinta_stickers(&mut self, ui: &mut Ui, pal: Paleta, imagenes: &mut Imagenes) -> Option<Elegido> {
        if self.stickers.is_empty() {
            ui.add_space(90.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("No tienes stickers guardados").font(tema::fuerte(15.0)));
                ui.label(egui::RichText::new("Haz clic derecho en uno y elige «Guardar sticker».").color(pal.tenue));
            });
            return None;
        }
        let mut sale = None;
        const COL: usize = 4;
        const LADO: f32 = 83.0;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let escala = ui.ctx().pixels_per_point();
        let n = self.stickers.len();
        let filas: Vec<usize> = (0..n.div_ceil(COL)).map(|f| COL.min(n - f * COL)).collect();
        if self.cursor.is_none() {
            self.cursor = Some(0);
        }
        // Aquí no hay cuadro de buscar: siempre hay uno elegido.
        let movio = self.flechas(ui, &filas);
        let cursor = self.cursor.unwrap_or(0);
        self.cursor = Some(cursor);
        let (elige, quita) = ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::Enter), i.consume_key(egui::Modifiers::NONE, egui::Key::Delete)));
        if let Some(s) = self.stickers.get(cursor) {
            if elige {
                sale = Some(Elegido::Sticker(s.clone()));
            } else if quita {
                sale = Some(Elegido::QuitarSticker(s.clone()));
            }
        }
        let mut a = egui::ScrollArea::vertical().id_salt("stickers").auto_shrink(false);
        if movio {
            let (y, alto) = ((cursor / COL) as f32 * LADO, ui.available_height());
            a = a.vertical_scroll_offset(if y < self.desplazada { y } else { self.desplazada.max(y + LADO - alto) });
        }
        let s = a.show_rows(ui, LADO, self.stickers.len().div_ceil(COL), |ui, rango| {
            for f in rango {
                let (r, _) = ui.allocate_exact_size(vec2(COL as f32 * LADO, LADO), Sense::hover());
                for (i, s) in self.stickers.iter().skip(f * COL).take(COL).enumerate() {
                    let c = Rect::from_min_size(r.min + vec2(i as f32 * LADO, 0.0), Vec2::splat(LADO));
                    let rb = ui.interact(c, ui.scope_id().with(s), Sense::click());
                    if rb.hovered() {
                        ui.painter().rect_filled(c.shrink(1.0), 5, pal.linea);
                    }
                    if let Some(img) = imagenes.archivo(s, LADO * escala) {
                        crate::burbuja::pinta_foto(ui.painter(), c.shrink(6.0), img.cuadro(ui.ctx()), img.tam, 0, true);
                    }
                    if self.suenan.contains(s) {
                        let c = c.right_top() + vec2(-14.0, 14.0);
                        ui.painter().circle(c, 9.0, pal.fondo, Stroke::new(1.0, pal.texto));
                        crate::burbuja::altavoz(ui.painter(), c, 0.7, pal.texto, false);
                    }
                    if f * COL + i == cursor {
                        ui.painter().rect_stroke(c.shrink(2.0), 5, Stroke::new(2.5, pal.texto), egui::StrokeKind::Inside);
                    }
                    if rb.clicked() {
                        sale = Some(Elegido::Sticker(s.clone()));
                    }
                    rb.context_menu(|ui| {
                        if ui.add(egui::Button::selectable(false, "Quitar de mis stickers")).clicked() {
                            sale = Some(Elegido::QuitarSticker(s.clone()));
                            ui.close();
                        }
                    });
                }
            }
        });
        self.desplazada = s.state.clamped_offset().y;
        sale
    }
}

/// Casilla cuadrada, llena si está elegida.
pub fn casilla(ui: &Ui, c: egui::Pos2, si: bool, pal: Paleta) {
    let r = Rect::from_center_size(c, Vec2::splat(18.0));
    ui.painter().rect(r, 3, if si { pal.realce } else { Color32::TRANSPARENT }, Stroke::new(1.5, if si { pal.realce } else { pal.tenue }), egui::StrokeKind::Inside);
    if si {
        ui.painter().add(egui::Shape::line(vec![c + vec2(-4.5, 0.0), c + vec2(-1.0, 3.5), c + vec2(4.5, -3.5)], Stroke::new(2.0, pal.sobre_realce)));
    }
}

/// Aspa de cerrar o quitar.
pub fn aspa(ui: &Ui, c: egui::Pos2, sal: impl std::hash::Hash + std::fmt::Debug, pal: Paleta) -> bool {
    let rb = ui.interact(Rect::from_center_size(c, vec2(28.0, 28.0)), ui.scope_id().with(sal), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let s = Stroke::new(1.8, if rb.hovered() { pal.texto } else { pal.tenue });
    ui.painter().line_segment([pos2(c.x - 5.0, c.y - 5.0), pos2(c.x + 5.0, c.y + 5.0)], s);
    ui.painter().line_segment([pos2(c.x - 5.0, c.y + 5.0), pos2(c.x + 5.0, c.y - 5.0)], s);
    rb.clicked()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn busca_en_espanol() {
        assert!(emojis().len() > 1500);
        let hay = |q: &str, e: &str| busca_emoji(q).iter().take(12).any(|x| x.e == e);
        assert!(hay("corazón rojo", "❤️") && hay("fuego", "🔥") && hay("colombia", "🇨🇴"));
        assert!(busca_emoji("zzzz").is_empty());
    }
}
