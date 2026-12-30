//! Quién ve mi última vez, si estoy en línea y si leí. Es de la cuenta: aquí
//! solo se enseña y se cambia lo que tiene WhatsApp.

use super::gusto::{boton, opcion};
use super::*;
use idkchat_motor::{CambioPrivacidad as Cambio, Privacidad, Ve};

#[derive(Default)]
pub(super) struct Panel {
    /// `None`: preguntando. `Some(None)`: WhatsApp no la dijo.
    pub(super) sabe: Option<Option<Privacidad>>,
    pub(super) guarda: bool,
}

impl Ventana {
    /// Pudo cambiar en el teléfono: se pregunta cada vez.
    pub(super) fn abre_privacidad(&mut self) {
        self.privacidad = Some(Panel::default());
        self.motor.manda(Orden::Privacidad);
    }

    pub(super) fn pinta_privacidad(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.privacidad.take() else { return };
        let pal = self.pal();
        let (mut cierra, mut otra) = (false, false);
        let mut cambio = None;
        let r = crate::suave::ventanita(ctx, egui::Id::unique("privacidad"), 22, |ui| {
            ui.set_width(400.0f32.min(ctx.content_rect().width() - 70.0));
            let suave = |t: &str| egui::RichText::new(t).color(pal.tenue).size(13.0);
            ui.label(egui::RichText::new("Privacidad").font(tema::titulo(21.0)));
            ui.label(suave("Es de tu cuenta: también cambia en tu teléfono."));
            ui.add_space(14.0);
            match p.sabe {
                None => drop(ui.label("Preguntándole a WhatsApp…")),
                Some(None) => {
                    ui.label("WhatsApp no respondió. Revisa tu conexión.");
                    otra = boton(ui, "Probar otra vez").clicked();
                }
                Some(Some(x)) => {
                    let mut pregunta = |ui: &mut Ui, t: &str, v: &[(&str, bool, Cambio)], nota: &str| {
                        ui.label(egui::RichText::new(t).font(tema::fuerte(15.0)));
                        ui.add_space(3.0);
                        ui.horizontal_wrapped(|ui| {
                            for (t, si, c) in v {
                                if opcion(ui, pal, *si, t).clicked() && !si && !p.guarda {
                                    cambio = Some(*c);
                                }
                            }
                        });
                        ui.label(suave(nota));
                        ui.add_space(14.0);
                    };
                    let mut v = vec![("Todos", x.ultima == Ve::Todos, Cambio::Ultima(Ve::Todos)), ("Mis contactos", x.ultima == Ve::Contactos, Cambio::Ultima(Ve::Contactos)), ("Nadie", x.ultima == Ve::Nadie, Cambio::Ultima(Ve::Nadie))];
                    if x.ultima == Ve::Salvo {
                        v.insert(2, ("Contactos, menos algunos", true, Cambio::Ultima(Ve::Salvo)));
                    }
                    pregunta(ui, "¿Quién ve tu última vez?", &v, "La hora en que entraste por última vez.");
                    let ven = match x.ultima {
                        _ if x.en_linea => "Ahora: todos te ven en línea.",
                        Ve::Todos => "Ahora: todos te ven en línea, porque todos ven tu última vez.",
                        Ve::Contactos => "Ahora: solo tus contactos te ven en línea.",
                        Ve::Salvo => "Ahora: tus contactos te ven en línea, menos algunos.",
                        Ve::Nadie => "Ahora: nadie te ve en línea.",
                    };
                    pregunta(ui, "¿Quién te ve en línea?", &[("Todos", x.en_linea, Cambio::EnLinea(true)), ("Los mismos de arriba", !x.en_linea, Cambio::EnLinea(false))], ven);
                    pregunta(ui, "¿Avisar cuando lees un mensaje?", &[("Sí", x.lectura, Cambio::Lectura(true)), ("No", !x.lectura, Cambio::Lectura(false))], "Con «No», tú tampoco ves si te leen. En los grupos siempre se avisa.");
                }
            }
            ui.horizontal(|ui| {
                cierra = boton(ui, "Cerrar").clicked();
                if p.guarda {
                    ui.label(suave("Guardando…"));
                }
            });
        });
        if let Some(c) = cambio {
            p.guarda = true;
            self.motor.manda(Orden::PonPrivacidad(c));
        }
        if otra {
            p.sabe = None;
            self.motor.manda(Orden::Privacidad);
        }
        if cierra || r.should_close() {
            self.enfocar = self.zona == Zona::Escribir;
        } else {
            self.privacidad = Some(p);
        }
    }
}
