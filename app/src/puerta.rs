//! La pantalla que pide la contraseña y la ventanita que la pone o la cambia.
//! Mientras está la primera no se dibuja nada más.

use crate::cerrojo::{Cerrojo, Fallo, MINIMO, Momento, Vale};
use crate::tema::{self, Paleta};
use eframe::egui::{self, Key, Ui, vec2};
use std::time::Duration;
use zeroize::Zeroize;

/// Lo que se está escribiendo. Se borra de la memoria al terminar.
// Con `Drop` no se puede escribir `..Default::default()`.
#[derive(Default)]
pub struct Puerta {
    clave: String,
    nota: String,
    enfocar: bool,
}
impl Drop for Puerta {
    fn drop(&mut self) {
        self.clave.zeroize();
    }
}

#[derive(PartialEq)]
pub enum Paso {
    Nada,
    Abrio,
    Olvide,
}

fn campo(ui: &mut Ui, id: &str, pista: &str, t: &mut String, pal: Paleta) -> egui::Response {
    ui.add(egui::TextEdit::singleline(t).id(egui::Id::unique(("clave", id))).password(true).hint_text(egui::RichText::new(pista).color(pal.tenue)).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 8)))
}
/// Borra lo escrito, también de lo que egui recuerda para deshacer.
fn borra(ctx: &egui::Context, id: &str, t: &mut String) {
    t.zeroize();
    egui::text_edit::TextEditState::default().store(ctx, egui::Id::unique(("clave", id)));
}

impl Puerta {
    pub fn nueva() -> Puerta {
        let mut p = Puerta::default();
        p.enfocar = true;
        p
    }
    /// `olvido`: si aquí se puede decir que se olvidó.
    pub fn pinta(&mut self, ui: &mut Ui, pal: Paleta, c: &mut Cerrojo, olvido: bool) -> Paso {
        let (ctx, t) = (ui.ctx().clone(), Momento::ya());
        let espera = c.espera(t);
        let mut paso = Paso::Nada;
        ui.label(egui::RichText::new("IDKChat está bloqueado").font(tema::titulo(if olvido { 30.0 } else { 21.0 })));
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Sigue recibiendo mensajes. Escribe tu contraseña para verlos.").color(pal.tenue));
        ui.add_space(14.0);
        let e = ui.add_enabled_ui(espera.is_none(), |ui| campo(ui, "puerta", "Contraseña", &mut self.clave, pal)).inner;
        // Antes de devolverle el foco, que Enter le quita.
        let enter = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if espera.is_none() && (std::mem::take(&mut self.enfocar) || ctx.memory(|m| m.focused().is_none())) {
            e.request_focus();
        }
        if e.changed() {
            self.nota.clear();
        }
        ui.add_space(6.0);
        let nota = match espera {
            Some(s) => {
                ctx.request_repaint_after(Duration::from_secs(1));
                Fallo::Espera(s).to_string()
            }
            None => self.nota.clone(),
        };
        ui.label(egui::RichText::new(if nota.is_empty() { " " } else { &nota }).color(pal.texto));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let b = egui::Button::new(egui::RichText::new("Abrir").color(pal.sobre_realce)).fill(pal.realce).min_size(vec2(96.0, 32.0));
            let listo = espera.is_none() && !self.clave.is_empty();
            if (ui.add_enabled(listo, b).clicked() || enter) && listo {
                match c.prueba(&self.clave, t) {
                    Ok(()) => paso = Paso::Abrio,
                    Err(e) => self.nota = e.to_string(),
                }
                borra(&ctx, "puerta", &mut self.clave);
                self.enfocar = true;
            }
            if olvido && ui.add(egui::Button::new(egui::RichText::new("La olvidé").color(pal.tenue)).frame(false)).clicked() {
                paso = Paso::Olvide;
            }
        });
        paso
    }
}

/// Poner, cambiar o quitar la contraseña.
#[derive(Default)]
pub struct Formulario {
    actual: String,
    nueva: String,
    otra: String,
    vale: Vale,
    nota: String,
    enfocar: bool,
}
impl Drop for Formulario {
    fn drop(&mut self) {
        self.actual.zeroize();
        self.nueva.zeroize();
        self.otra.zeroize();
    }
}
impl Formulario {
    pub fn nuevo(c: &Cerrojo) -> Formulario {
        let mut f = Formulario::default();
        (f.vale, f.enfocar) = (if c.puesto() { c.vale() } else { Vale::Minutos(5) }, true);
        f
    }
    /// `Some(Some(_))`: se hizo, y qué decir. `Some(None)`: se cerró sin más.
    pub fn pinta(&mut self, ctx: &egui::Context, pal: Paleta, c: &mut Cerrojo) -> Option<Option<&'static str>> {
        let hay = c.puesto();
        let mut sale = None;
        let r = crate::suave::ventanita(ctx, egui::Id::unique("contraseña"), 22, |ui| {
            let alto = ctx.content_rect().height() - 90.0;
            ui.set_width(360.0f32.min(ctx.content_rect().width() - 60.0));
            egui::ScrollArea::vertical().max_height(alto).min_scrolled_height(alto).show(ui, |ui| {
                ui.label(egui::RichText::new(if hay { "Tu contraseña" } else { "Poner una contraseña" }).font(tema::titulo(22.0)));
                ui.add_space(4.0);
                ui.label("Protege esta ventana de quien use tu equipo. No cifra los archivos: quien pueda entrar a tu carpeta personal puede leer tu historial.");
                ui.add_space(10.0);
                let mut primero = None;
                if hay {
                    primero = Some(campo(ui, "actual", "Contraseña actual", &mut self.actual, pal));
                    ui.add_space(6.0);
                }
                let n = campo(ui, "nueva", if hay { "Nueva, si quieres cambiarla" } else { "Contraseña" }, &mut self.nueva, pal);
                ui.add_space(6.0);
                let o = campo(ui, "otra", "Otra vez", &mut self.otra, pal);
                let enter = ui.input(|i| i.key_pressed(Key::Enter)) && [Some(&n), Some(&o), primero.as_ref()].into_iter().flatten().any(|r| r.lost_focus());
                if std::mem::take(&mut self.enfocar) {
                    primero.unwrap_or(n).request_focus();
                }
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Cuándo se pide").font(tema::fuerte(14.0)));
                for (v, t) in Vale::TODOS {
                    ui.radio_value(&mut self.vale, v, t);
                }
                ui.label(egui::RichText::new("Al suspender el equipo se pide siempre. Ctrl+Mayús+L bloquea ya.").color(pal.tenue).size(12.5));
                ui.add_space(6.0);
                ui.label(egui::RichText::new(if self.nota.is_empty() { " " } else { &self.nota }).font(tema::fuerte(13.0)));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(if hay { "Guardar" } else { "Poner contraseña" }).clicked() || enter {
                        match self.guarda(hay, c) {
                            Ok(t) => sale = Some(Some(t)),
                            Err(e) => self.nota = e,
                        }
                    }
                    if hay && ui.button("Quitarla").clicked() {
                        match c.quita(&self.actual, Momento::ya()) {
                            Ok(()) => sale = Some(Some("Ya no hay contraseña")),
                            Err(e) => self.nota = e.to_string(),
                        }
                    }
                    if ui.button("Cancelar").clicked() {
                        sale = Some(None);
                    }
                });
            });
        });
        // Se cierra sin dejar rastro: puede verse lo escrito.
        crate::suave::deja(ctx, r.response.layer_id, false);
        if sale.is_none() && r.should_close() {
            sale = Some(None);
        }
        if sale.is_some() {
            for (id, t) in [("actual", &mut self.actual), ("nueva", &mut self.nueva), ("otra", &mut self.otra)] {
                borra(ctx, id, t);
            }
        }
        sale
    }

    fn guarda(&self, hay: bool, c: &mut Cerrojo) -> Result<&'static str, String> {
        if self.nueva != self.otra {
            return Err("Las dos no son iguales".into());
        }
        if self.nueva.chars().count() < MINIMO && !(hay && self.nueva.is_empty()) {
            return Err(format!("Que tenga al menos {MINIMO} letras o números"));
        }
        let t = Momento::ya();
        if hay { c.cambia(&self.actual, &self.nueva, self.vale, t).map(|()| "Guardado") } else { c.pon(&self.nueva, self.vale, t).map(|()| "Contraseña puesta. Ctrl+Mayús+L bloquea ya") }.map_err(|e| e.to_string())
    }
}
