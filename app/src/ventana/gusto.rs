//! «Personalizar»: un panel a la derecha, para ver los cambios en el chat
//! mientras se hacen.

use super::*;
use super::teclado::suelta_foco;
use crate::aspecto::{self, Aspecto, Colores, Densidad, FOTO, Globo, LETRA, Letra, MUESTRAS, NOTA, Paquete, Tapiz, Traido, ZOOM};
use crate::atajos::{Atajos, Cosa};
use std::sync::mpsc::TryRecvError;

#[derive(Default)]
pub(super) struct Gusto {
    /// Los cuatro colores como se están escribiendo.
    hex: [String; 4],
    nota: String,
    /// Un aspecto importado que espera el visto bueno.
    pub(super) trae: Option<Box<Paquete>>,
    /// Preguntando si se vuelve a lo de fábrica.
    pub(super) de_fabrica: bool,
    /// Recién abierto: falta poner el foco dentro.
    nuevo: bool,
}

/// Una opción de varias, que se ve elegida como los chats.
fn opcion(ui: &mut Ui, pal: Paleta, si: bool, t: &str) -> egui::Response {
    let b = egui::Button::new(egui::RichText::new(t).color(if si { pal.sobre_realce } else { pal.texto })).fill(if si { pal.realce } else { Color32::TRANSPARENT });
    ui.add(b)
}
/// − 14,5 +. Devuelve cuánto hay que moverlo.
fn pasos(ui: &mut Ui, que: &str, visto: &str) -> i32 {
    let mut d = 0;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.label(que);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new("+").min_size(vec2(34.0, 0.0))).on_hover_text(format!("{que}: más")).clicked() {
                d = 1;
            }
            ui.allocate_ui_with_layout(vec2(58.0, 24.0), egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| ui.label(visto));
            if ui.add(egui::Button::new("-").min_size(vec2(34.0, 0.0))).on_hover_text(format!("{que}: menos")).clicked() {
                d = -1;
            }
        });
    });
    d
}

impl Ventana {
    /// Aplica colores y tamaños, y vuelve a medir los mensajes.
    pub(super) fn viste(&mut self, ctx: &egui::Context) {
        tema::aplica(ctx, self.pal());
        ctx.set_zoom_factor(self.aj.aspecto.escala());
        self.charla.filas.iter_mut().for_each(Fila::cambia);
        // Lo que se estaba leyendo sigue a la vista.
        if self.charla.abajo {
            self.charla.bajar = true;
        } else if let Some(id) = self.charla.elegido.clone() {
            self.charla.mira = self.charla.filas.iter().any(|f| f.m.id == id);
        }
        ctx.request_repaint();
    }
    pub(super) fn cambia_modo(&mut self, ctx: &egui::Context, m: Modo) {
        if m == Modo::Propio && self.aj.aspecto.propio.is_none() {
            // Se empieza con lo que ya se estaba viendo.
            self.aj.aspecto.propio = Some(Colores::de_paleta(&self.pal()));
        }
        self.aj.modo = m;
        self.pon_hex();
        self.viste(ctx);
        self.guarda_ajustes();
    }
    fn pon_hex(&mut self) {
        if let (Some(g), Some(c)) = (&mut self.gusto, self.aj.aspecto.propio) {
            g.hex = [c.fondo, c.panel, c.texto, c.realce].map(aspecto::hex);
        }
    }
    pub(super) fn agranda(&mut self, ctx: &egui::Context, d: i32) {
        let z = if d == 0 { ZOOM.2 } else { (i32::from(self.aj.aspecto.zoom) + d * 10).clamp(i32::from(ZOOM.0), i32::from(ZOOM.1)) as u16 };
        self.aj.aspecto.zoom = z;
        self.viste(ctx);
        self.guarda_ajustes();
        if self.gusto.is_none() {
            self.avisos.retain(|a| !a.0.starts_with("Tamaño: "));
            self.avisa(format!("Tamaño: {z} %"));
        }
    }

    pub(super) fn abre_gusto(&mut self) {
        self.gusto = Some(Gusto { nuevo: true, ..Default::default() });
        self.pon_hex();
    }

    // ── Archivos ─────────────────────────────────────────────────────────
    /// Un diálogo del sistema en otro hilo, que lee y comprueba lo elegido.
    fn trae(&mut self, ctx: &egui::Context, f: impl FnOnce(rfd::FileDialog) -> Traido + Send + 'static) {
        // Las pruebas no abren diálogos en el escritorio de nadie.
        if self.trayendo.is_some() || cfg!(test) {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f(rfd::FileDialog::new()));
            ctx.request_repaint();
        });
        self.trayendo = Some(rx);
    }
    fn pide_foto(&mut self, ctx: &egui::Context) {
        self.trae(ctx, |d| d.set_title("Foto para el fondo").add_filter("Imágenes", &["jpg", "jpeg", "png", "webp"]).pick_file().map_or(Traido::Nada, |r| Traido::Foto(aspecto::lee_foto(&r))));
    }
    fn pide_letra(&mut self, ctx: &egui::Context) {
        self.trae(ctx, |mut d| {
            let sistema = std::path::Path::new("/usr/share/fonts");
            if sistema.is_dir() {
                d = d.set_directory(sistema);
            }
            d.set_title("Elegir una letra").add_filter("Letras", &["ttf", "otf", "ttc"]).pick_file().map_or(Traido::Nada, |r| Traido::Letra(Letra::abre(&r)))
        });
    }
    pub(super) fn importa(&mut self, ctx: &egui::Context) {
        self.trae(ctx, |d| d.set_title("Importar un aspecto").add_filter("Aspecto de IDKChat", &["json"]).pick_file().map_or(Traido::Nada, |r| Traido::Paquete(Paquete::abre(&r).map(Box::new))));
    }
    pub(super) fn exporta(&mut self, ctx: &egui::Context) {
        let t = self.paquete().escribe();
        self.trae(ctx, move |d| {
            d.set_title("Exportar tu aspecto").set_file_name("aspecto-idkchat.json").add_filter("Aspecto de IDKChat", &["json"]).save_file().map_or(Traido::Nada, |r| Traido::Guardado(std::fs::write(&r, t).map(|()| r).map_err(|e| e.to_string())))
        });
    }
    pub(super) fn paquete(&self) -> Paquete {
        let aspecto = self.aj.aspecto.clone();
        let foto = (aspecto.tapiz == Tapiz::Foto).then(|| std::fs::read(self.foto_fondo()?).ok()).flatten();
        Paquete { modo: self.aj.modo, aspecto, atajos: self.aj.atajos.guarda(), foto }
    }
    fn foto_fondo(&self) -> Option<PathBuf> {
        Some(self.aj.carpeta.as_ref()?.join(FOTO))
    }

    pub(super) fn mira_traido(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.trayendo else { return };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(150)),
            Err(TryRecvError::Disconnected) => self.trayendo = None,
            Ok(t) => {
                self.trayendo = None;
                self.recibe_traido(ctx, t);
            }
        }
    }
    pub(super) fn recibe_traido(&mut self, ctx: &egui::Context, t: Traido) {
        let r = match t {
            Traido::Nada => return,
            Traido::Foto(r) => r.and_then(|d| self.pon_foto(&d)).map(|()| {
                self.aj.aspecto.tapiz = Tapiz::Foto;
                String::new()
            }),
            Traido::Letra(r) => r.and_then(|l| self.pon_letra(ctx, l)).map(|()| String::new()),
            Traido::Paquete(r) => r.map(|p| {
                if self.gusto.is_none() {
                    self.abre_gusto();
                }
                if let Some(g) = &mut self.gusto {
                    g.trae = Some(p);
                }
                String::new()
            }),
            Traido::Guardado(r) => r.map(|r| format!("Guardado: {}", r.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
        };
        self.viste(ctx);
        self.guarda_ajustes();
        let t = r.unwrap_or_else(|e| format!("No se pudo: {e}"));
        match &mut self.gusto {
            Some(g) => g.nota = t,
            None if !t.is_empty() => self.avisa(t),
            None => {}
        }
    }
    fn pon_foto(&mut self, d: &[u8]) -> Result<(), String> {
        let r = self.foto_fondo().ok_or("no hay dónde guardarla")?;
        aspecto::pon(&r, d).map_err(|e| e.to_string())?;
        self.imagenes.olvida(&r);
        Ok(())
    }
    fn pon_letra(&mut self, ctx: &egui::Context, l: Letra) -> Result<(), String> {
        l.guarda(self.aj.carpeta.as_ref().ok_or("no hay dónde guardarla")?).map_err(|e| e.to_string())?;
        self.aj.aspecto.letra = Some(l.nombre.clone());
        tema::pon_fuentes(ctx, Some(l));
        Ok(())
    }
    fn quita_letra(&mut self, ctx: &egui::Context) {
        if self.aj.aspecto.letra.take().is_some() {
            if let Some(c) = &self.aj.carpeta {
                aspecto::quita_letra(c);
            }
            tema::pon_fuentes(ctx, None);
        }
    }
    /// Pone un aspecto importado. La letra no viaja: si hacía falta otra, se
    /// dice cuál.
    pub(super) fn usa_paquete(&mut self, ctx: &egui::Context, p: Paquete) {
        let mut nota = "Listo, ya lo estás usando".to_owned();
        let mut a = p.aspecto;
        if let Some(f) = &p.foto
            && let Err(e) = self.pon_foto(f)
        {
            a.tapiz = Tapiz::Puntos;
            nota = format!("No se pudo poner la foto: {e}");
        }
        if a.letra != self.aj.aspecto.letra {
            if let Some(l) = a.letra.take() {
                nota = format!("Usaba la letra «{l}», que no viene en el archivo. Si la tienes, elígela en «Otra…».");
            }
            self.quita_letra(ctx);
        }
        self.aj.aspecto = a;
        self.aj.modo = p.modo;
        self.aj.atajos = Atajos::de(&p.atajos);
        self.pon_hex();
        self.viste(ctx);
        self.guarda_ajustes();
        if let Some(g) = &mut self.gusto {
            g.nota = nota;
        }
    }
    fn como_venia(&mut self, ctx: &egui::Context) {
        self.quita_letra(ctx);
        if let Some(r) = self.foto_fondo() {
            self.imagenes.olvida(&r);
            let _ = std::fs::remove_file(r);
        }
        self.aj.aspecto = Aspecto::default();
        if self.aj.modo == Modo::Propio {
            self.aj.modo = Modo::Tinta;
        }
        self.viste(ctx);
        self.guarda_ajustes();
    }

    // ── El fondo de la conversación ──────────────────────────────────────
    pub(super) fn pinta_fondo(&mut self, ui: &Ui, r: Rect) {
        let pal = self.pal();
        let p = ui.painter().with_clip_rect(r);
        p.rect_filled(r, 0, pal.fondo);
        match self.aj.aspecto.tapiz {
            Tapiz::Puntos => tema::pinta_trama(&p, &self.trama, r, 16.0, pal.trama),
            Tapiz::Rayas => {
                let t = self.rayas.get_or_insert_with(|| tema::rayas(ui.ctx()));
                tema::pinta_trama(&p, t, r, 20.0, pal.trama);
            }
            Tapiz::Liso => {}
            Tapiz::Foto => {
                let lado = r.width().max(r.height()) * ui.ctx().pixels_per_point();
                if let Some(f) = self.foto_fondo()
                    && let Some(i) = self.imagenes.archivo(&f, lado)
                {
                    burbuja::pinta_foto(&p, r, i.cuadro(ui.ctx()), i.tam, 0, false);
                    // Un velo del color del fondo, para que los mensajes manden.
                    p.rect_filled(r, 0, pal.fondo.gamma_multiply(1.0 - f32::from(self.aj.aspecto.nota) / 100.0));
                }
            }
        }
    }

    // ── El panel ─────────────────────────────────────────────────────────
    pub(super) fn pinta_gusto(&mut self, ctx: &egui::Context) {
        let Some(mut g) = self.gusto.take() else { return };
        let pal = self.pal();
        let antes = (self.aj.modo, self.aj.aspecto.clone());
        let pantalla = ctx.content_rect();
        let mut cierra = false;
        let mut modo = None;
        let mut pide = None;
        let mut usa = None;
        let area = egui::Modal::default_area(egui::Id::unique("gusto")).anchor(Align2::RIGHT_TOP, vec2(-12.0, 12.0));
        // Sin oscurecer lo de atrás: ahí es donde se ve el resultado.
        let r = egui::Modal::new(egui::Id::unique("gusto")).area(area).backdrop_color(Color32::TRANSPARENT).frame(egui::Frame::popup(&ctx.global_style()).inner_margin(18)).show(ctx, |ui| {
            let w = 316.0f32.min(pantalla.width() - 64.0);
            ui.set_width(w);
            ui.label(egui::RichText::new("Personalizar").font(tema::titulo(22.0)));
            if let Some(p) = g.trae.take() {
                ui.label("¿Usar el aspecto de ese archivo?");
                let n = p.atajos.as_object().map(|o| o.len()).unwrap_or(0);
                let trae = match n {
                    0 => "Cambia colores, letra, tamaños y fondo, y deja los atajos de fábrica.".to_owned(),
                    1 => "Cambia colores, letra, tamaños y fondo, y trae 1 atajo propio.".into(),
                    n => format!("Cambia colores, letra, tamaños y fondo, y trae {n} atajos propios."),
                };
                ui.label(egui::RichText::new(format!("{trae} Lo que tienes ahora se pierde, salvo que lo exportes antes.")).color(pal.tenue));
                ui.add_space(8.0);
                match botones(ui, "Usarlo") {
                    (true, _) => usa = Some(p),
                    (_, true) => {}
                    _ => g.trae = Some(p),
                }
                return;
            }
            if g.de_fabrica {
                ui.label("¿Dejar todo como venía?");
                ui.label(egui::RichText::new("Se borran tu tema, tu letra y tu foto de fondo. Los atajos se quedan.").color(pal.tenue));
                ui.add_space(8.0);
                match botones(ui, "Dejar como venía") {
                    (true, _) => {
                        self.como_venia(ctx);
                        g.de_fabrica = false;
                    }
                    (_, true) => g.de_fabrica = false,
                    _ => {}
                }
                return;
            }
            let titulo = |ui: &mut Ui, t: &str| {
                ui.add_space(8.0);
                ui.label(egui::RichText::new(t).font(tema::fuerte(12.5)).color(pal.tenue));
            };
            // Con el mínimo igual al máximo toma su alto de una vez: si no, crece
            // de a poco y lo que se toca se corre.
            let alto = (pantalla.height() - if g.nota.is_empty() { 150.0 } else { 190.0 }).max(120.0);
            egui::ScrollArea::vertical().max_height(alto).min_scrolled_height(alto).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(w - 12.0);
                titulo(ui, "Colores");
                ui.horizontal_wrapped(|ui| {
                    for (m, t) in [(Modo::Tinta, "Tinta"), (Modo::Papel, "Papel"), (Modo::Propio, "Mi tema")] {
                        let si = self.aj.modo == m;
                        let r = opcion(ui, pal, si, t);
                        if si && std::mem::take(&mut g.nuevo) {
                            r.request_focus();
                        }
                        if r.clicked() {
                            modo = Some(m);
                        }
                    }
                });
                if self.aj.modo == Modo::Propio {
                    self.pinta_colores(ui, &mut g, pal);
                }

                titulo(ui, "Letra");
                let a = &mut self.aj.aspecto;
                ui.horizontal_wrapped(|ui| {
                    if opcion(ui, pal, a.letra.is_none(), "Inter").clicked() {
                        pide = Some(Pide::Inter);
                    }
                    if let Some(l) = &a.letra {
                        opcion(ui, pal, true, l);
                    }
                    if opcion(ui, pal, false, "Otra…").on_hover_text("Un archivo de letra: ttf u otf").clicked() {
                        pide = Some(Pide::Letra);
                    }
                });
                let d = pasos(ui, "Mensajes", &format!("{:.1}", a.tam).replace('.', ",").replace(",0", ""));
                a.tam = (a.tam + d as f32 * 0.5).clamp(LETRA.0, LETRA.1);
                match pasos(ui, "Toda la ventana", &format!("{} %", a.zoom)) {
                    0 => {}
                    d => pide = Some(Pide::Zoom(d)),
                }

                titulo(ui, "Densidad");
                ui.horizontal_wrapped(|ui| {
                    // De menos a más aire.
                    for d in [Densidad::Compacta, Densidad::Normal, Densidad::Amplia] {
                        if opcion(ui, pal, a.densidad == d, d.nombre()).clicked() {
                            a.densidad = d;
                        }
                    }
                });
                titulo(ui, "Globos");
                ui.horizontal_wrapped(|ui| {
                    for x in Globo::TODOS {
                        if opcion(ui, pal, a.globo == *x, x.nombre()).clicked() {
                            a.globo = *x;
                        }
                    }
                });
                titulo(ui, "Fondo del chat");
                ui.horizontal_wrapped(|ui| {
                    for x in Tapiz::TODOS {
                        if opcion(ui, pal, a.tapiz == *x, x.nombre()).clicked() {
                            if *x == Tapiz::Foto {
                                pide = Some(Pide::Foto);
                            } else {
                                a.tapiz = *x;
                            }
                        }
                    }
                });
                if a.tapiz == Tapiz::Foto {
                    let d = pasos(ui, "Se nota", &format!("{} %", a.nota));
                    a.nota = (i32::from(a.nota) + d * 5).clamp(i32::from(NOTA.0), i32::from(NOTA.1)) as u8;
                }
                titulo(ui, "Y además");
                ui.horizontal_wrapped(|ui| {
                    for (t, p) in [("Atajos…", Pide::Atajos), ("Exportar…", Pide::Exportar), ("Importar…", Pide::Importar), ("Como venía…", Pide::Fabrica)] {
                        if ui.button(t).clicked() {
                            pide = Some(p);
                        }
                    }
                });
            });
            ui.add_space(4.0);
            if !g.nota.is_empty() {
                ui.label(egui::RichText::new(&g.nota).color(pal.tenue));
            }
            cierra = ui.button("Cerrar").clicked();
        });
        let sale = r.should_close();
        if sale && (g.trae.take().is_some() || std::mem::take(&mut g.de_fabrica)) {
            // Esc aquí es «Cancelar», no cerrar el panel.
        } else {
            cierra |= sale;
        }
        self.gusto = Some(g);
        if let Some(m) = modo {
            self.cambia_modo(ctx, m);
        }
        if let Some(p) = usa {
            self.usa_paquete(ctx, *p);
        }
        match pide {
            None => {}
            Some(Pide::Inter) => self.quita_letra(ctx),
            Some(Pide::Letra) => self.pide_letra(ctx),
            Some(Pide::Foto) => self.pide_foto(ctx),
            Some(Pide::Zoom(d)) => self.agranda(ctx, d),
            Some(Pide::Exportar) => self.exporta(ctx),
            Some(Pide::Importar) => self.importa(ctx),
            Some(Pide::Atajos) => {
                suelta_foco(ctx);
                self.pide(ctx, Cosa::Ayuda);
                return;
            }
            Some(Pide::Fabrica) => {
                if let Some(g) = &mut self.gusto {
                    g.de_fabrica = true;
                }
            }
        }
        if antes != (self.aj.modo, self.aj.aspecto.clone()) {
            if let Some(g) = self.gusto.as_mut().filter(|_| pide.is_some() || modo.is_some()) {
                g.nota.clear();
            }
            self.viste(ctx);
            self.guarda_ajustes();
        }
        if cierra {
            self.gusto = None;
            suelta_foco(ctx);
            self.enfocar = self.zona == Zona::Escribir && !self.charla.jid.is_empty();
        }
    }

    fn pinta_colores(&mut self, ui: &mut Ui, g: &mut Gusto, pal: Paleta) {
        let Some(mut c) = self.aj.aspecto.propio else { return };
        let mut cambio = false;
        ui.label(egui::RichText::new("Empezar desde:").color(pal.tenue));
        ui.horizontal_wrapped(|ui| {
            for (n, m) in MUESTRAS {
                // Cada una se ve con sus propios colores.
                let b = egui::Button::new(egui::RichText::new(n).color(m.texto)).fill(m.panel).stroke(Stroke::new(if c == m { 2.5 } else { 1.0 }, if c == m { pal.texto } else { pal.tenue }));
                if ui.add(b).clicked() {
                    (c, cambio) = (m, true);
                }
            }
        });
        if cambio {
            g.hex = [c.fondo, c.panel, c.texto, c.realce].map(aspecto::hex);
        }
        for (k, (t, que)) in [("Fondo", "Detrás de los mensajes"), ("Panel", "La lista de chats y los globos que recibes"), ("Letra", "Textos y bordes"), ("Resalte", "Tus globos, el chat abierto y los contadores")].into_iter().enumerate() {
            let x = [&mut c.fondo, &mut c.panel, &mut c.texto, &mut c.realce].into_iter().nth(k).expect("son cuatro");
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(t).on_hover_text(que);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let e = ui.add(egui::TextEdit::singleline(&mut g.hex[k]).desired_width(88.0).char_limit(9).margin(egui::Margin::symmetric(8, 4)));
                    if e.changed()
                        && let Some(n) = aspecto::de_hex(&g.hex[k])
                    {
                        (*x, cambio) = (n, true);
                    }
                    // A medio escribir no cambia nada; al salir se ve el que quedó.
                    if e.lost_focus() {
                        g.hex[k] = aspecto::hex(*x);
                    }
                    let mut rgb = [x.r(), x.g(), x.b()];
                    let b = ui.color_edit_button_srgb(&mut rgb).on_hover_text(que);
                    // Con borde, o el del panel no se vería.
                    ui.painter().rect_stroke(b.rect, 4, Stroke::new(1.0, pal.tenue), StrokeKind::Outside);
                    if b.changed() {
                        (*x, cambio) = (Color32::from_rgb(rgb[0], rgb[1], rgb[2]), true);
                        g.hex[k] = aspecto::hex(*x);
                    }
                });
            });
        }
        if cambio {
            self.aj.aspecto.propio = Some(c);
        }
        if c.arreglados() != c {
            ui.label(egui::RichText::new("Con esos colores no se leía bien: se ajustó la letra o el panel.").color(pal.tenue));
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pide {
    Inter,
    Letra,
    Foto,
    Zoom(i32),
    Atajos,
    Exportar,
    Importar,
    Fabrica,
}
