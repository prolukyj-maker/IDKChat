//! Lo que se le hace a un chat entero. El menú con el ratón y la paleta con el
//! teclado salen de la misma lista.

use super::teclado::{Entrada, Haz};
use super::*;
use idkchat_motor::{Cambio, Silencio};

impl Ventana {
    /// El chat sobre el que caería una orden del teclado.
    pub(super) fn chat_en_mano(&self) -> Option<String> {
        let j = if self.zona == Zona::Lista { self.chat_elegido.clone() } else { None };
        j.or_else(|| (!self.charla.jid.is_empty()).then(|| self.charla.jid.clone()))
    }

    pub(super) fn nombre_de(&self, jid: &str) -> String {
        self.chats.iter().find(|c| c.jid == jid).map(|c| c.nombre.clone()).unwrap_or_else(|| Nombres(&self.nombres).de(jid))
    }

    /// Todo lo que se puede hacer con ese chat ahora mismo.
    pub(super) fn entradas_chat(&self, jid: &str) -> Vec<Entrada> {
        let Some(c) = self.chats.iter().find(|c| c.jid == jid) else { return vec![] };
        let mut v = vec![];
        let mut pon = |t: &str, cambio: Cambio| v.push(Entrada { titulo: t.into(), al_lado: String::new(), haz: Haz::Cambio(jid.to_owned(), cambio) });
        if c.silenciado {
            pon("Quitar el silencio", Cambio::Silencio(Silencio::No));
        } else {
            let t = ahora();
            pon("Silenciar 8 horas", Cambio::Silencio(Silencio::Hasta(t + 8 * 3600)));
            pon("Silenciar una semana", Cambio::Silencio(Silencio::Hasta(t + 7 * 86400)));
            pon("Silenciar siempre", Cambio::Silencio(Silencio::Siempre));
        }
        v
    }

    pub(super) fn menu_chat(&mut self, ui: &mut Ui, jid: &str) {
        ui.set_min_width(200.0);
        for e in self.entradas_chat(jid) {
            if ui.add(egui::Button::selectable(false, &e.titulo).min_size(vec2(196.0, 28.0))).clicked() {
                self.haz_entrada(ui.ctx(), e.haz);
                ui.close();
            }
        }
    }
}
