//! La ventanita para responder un aviso sin abrir todo el programa.
//!
//! Los avisos de escritorio en Linux no traen dónde escribir (casi ningún
//! servidor lo ofrece), así que el botón «Responder» abre esto.

use crate::cerrojo::Momento;
use crate::fondo::{Memoria, Recado, Sigue};
use crate::puerta::{Paso, Puerta};
use crate::portapapeles::Portapapeles;
use crate::tema;
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, vec2};
use idkchat_motor::Orden;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

pub const TAM: [f32; 2] = [440.0, 250.0];

/// A quién y qué se le responde.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recibido {
    pub chat: String,
    pub titulo: String,
    pub texto: String,
    /// Cuántos mensajes resume, y cuántos de ellos eran para mí.
    pub cuantos: u32,
    pub tuyos: u32,
}

pub struct Responde {
    /// Solo falta cuando ya se devolvió a `casa`.
    m: Option<Memoria>,
    casa: Rc<RefCell<Option<Memoria>>>,
    de: Recibido,
    pub(crate) texto: String,
    portapapeles: Portapapeles,
    enfocar: bool,
    puerta: Puerta,
    /// Solo se pidió marcarlo como leído, pero hace falta la contraseña.
    solo_leer: bool,
    /// Sigue en la ventana grande: no hay que volver a pedir la contraseña.
    pasa: bool,
}

impl Responde {
    pub fn nueva(cc: &eframe::CreationContext, m: Memoria, casa: Rc<RefCell<Option<Memoria>>>, que: Sigue) -> Self {
        let (de, solo_leer) = match que {
            Sigue::Responde(r) => (r, false),
            Sigue::Leido(chat) => (Recibido { chat, ..Default::default() }, true),
            _ => unreachable!("solo se abre para esas dos"),
        };
        tema::pon_fuentes(&cc.egui_ctx, m.aj.letra());
        tema::aplica(&cc.egui_ctx, m.aj.paleta());
        cc.egui_ctx.set_zoom_factor(m.aj.aspecto.escala());
        let c = cc.egui_ctx.clone();
        m.despierta(Arc::new(move || c.request_repaint()));
        Responde { portapapeles: Portapapeles::nuevo(m.motor.carpeta_envios()), m: Some(m), casa, de, texto: String::new(), enfocar: true, puerta: Puerta::nueva(), solo_leer, pasa: false }
    }

    fn cierra(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl eframe::App for Responde {
    fn raw_input_hook(&mut self, ctx: &egui::Context, r: &mut egui::RawInput) {
        // Aquí solo se escribe: las imágenes y archivos se pegan en el chat.
        let _ = self.portapapeles.entra(ctx, r);
    }
    fn output_hook(&mut self, _: &egui::Context, o: &mut egui::FullOutput) {
        self.portapapeles.sale(&mut o.platform_output);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if let Some(mut m) = self.m.take() {
            if !self.pasa {
                m.cerrojo.otra_vez();
            }
            m.despierta(Arc::new(|| {}));
            *self.casa.borrow_mut() = Some(m);
        }
    }
    /// Corre aunque la ventanita no se esté viendo.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let Some(m) = &mut self.m else { return };
        if let Some(d) = m.escucha() {
            ctx.request_repaint_after(d);
        }
        // Si piden otra cosa mientras tanto, la atiende quien espera detrás.
        if let Ok(r) = m.recados.try_recv() {
            match r {
                Recado::Motor => {}
                Recado::CambiaAvisos => m.cambia_avisos(),
                Recado::Calla => m.aj.calla(),
                Recado::Duerme => m.cerrojo.cierra(),
                Recado::EquipoBloqueado => m.cerrojo.equipo_bloqueado(),
                Recado::Leido(chat) if !m.cerrojo.cerrado(Momento::ya()) => m.motor.manda(Orden::Leido { chat }),
                r => {
                    m.buzon.manda(r);
                    self.cierra(ctx);
                    return;
                }
            }
            ctx.request_repaint();
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let Some(m) = &mut self.m else { return };
        let pal = m.aj.paleta();
        ui.painter().rect_filled(ui.max_rect(), 0, pal.panel);
        let t = Momento::ya();
        if m.cerrojo.cerrado(t) {
            let mut cierra = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            let paso = egui::Frame::new().inner_margin(18).show(ui, |ui| self.puerta.pinta(ui, pal, &mut m.cerrojo, false)).inner;
            if paso == Paso::Abrio {
                self.enfocar = true;
                ctx.request_repaint();
                if self.solo_leer {
                    m.motor.manda(Orden::Leido { chat: self.de.chat.clone() });
                    cierra = true;
                }
            }
            if cierra {
                // Se bloqueó a media respuesta: queda en el cuadro del chat.
                if !self.texto.trim().is_empty() {
                    m.borradores.insert(self.de.chat.clone(), std::mem::take(&mut self.texto));
                }
                self.cierra(&ctx);
            }
            return;
        }
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::PointerButton { .. }))) {
            m.cerrojo.usa(t);
        }
        if let Some(d) = m.cerrojo.falta(t) {
            ctx.request_repaint_after(d);
        }
        if self.solo_leer {
            return;
        }
        let (mut envia, mut abre) = (false, false);
        let mut cancela = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        // Antes que el cuadro, para que no agregue un renglón. `consume_key` no
        // mira Mayús, que aquí sí cambia lo que hace.
        let baja = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if modifiers.shift)));
        if !baja && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) && ui.memory(|m| m.has_focus(egui::Id::unique("respuesta"))) {
            envia = true;
        }
        egui::Frame::new().inner_margin(18).show(ui, |ui| {
            ui.add(egui::Label::new(egui::RichText::new(&self.de.titulo).font(tema::titulo(18.0)).color(pal.texto)).truncate());
            let mut j = egui::text::LayoutJob::simple(self.de.texto.clone(), tema::normal(14.0), pal.tenue, ui.available_width());
            j.wrap.max_rows = 3;
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 60.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_min_height(60.0);
                ui.label(j);
            });
            let e = egui::TextEdit::multiline(&mut self.texto)
                .id(egui::Id::unique("respuesta"))
                .hint_text(egui::RichText::new("Tu respuesta").color(pal.tenue))
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(10, 8))
                .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter));
            let r = egui::ScrollArea::vertical().max_height(74.0).show(ui, |ui| ui.add(e)).inner;
            if std::mem::take(&mut self.enfocar) {
                r.request_focus();
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                abre = ui.button("Abrir el chat").clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    envia |= ui.add_enabled(!self.texto.trim().is_empty(), egui::Button::new(egui::RichText::new("Enviar").color(pal.sobre_realce)).fill(pal.realce)).clicked();
                    cancela |= ui.button("Cancelar").clicked();
                });
            });
        });
        let chat = self.de.chat.clone();
        if envia && !self.texto.trim().is_empty() {
            m.motor.manda(Orden::Leido { chat: chat.clone() });
            m.motor.manda(Orden::Texto { chat, texto: std::mem::take(&mut self.texto), cita: None, menciones: vec![] });
            self.cierra(&ctx);
        } else if abre {
            // Lo que llevaba escrito sigue en el cuadro del chat.
            if !self.texto.trim().is_empty() {
                m.borradores.insert(chat.clone(), std::mem::take(&mut self.texto));
            }
            m.buzon.manda(Recado::Chat(chat));
            self.pasa = true;
            self.cierra(&ctx);
        } else if cancela {
            self.cierra(&ctx);
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use eframe::App as _;
    use egui_kittest::Harness;
    use idkchat_motor::Motor;

    const MORA: &str = "573000000000@s.whatsapp.net";

    fn abre(modo: tema::Modo) -> (Harness<'static, Responde>, Rc<RefCell<Option<Memoria>>>) {
        let casa: Rc<RefCell<Option<Memoria>>> = Default::default();
        let c = casa.clone();
        let mut h = Harness::builder().with_size(TAM).build_eframe(move |cc| {
            let mut m = Memoria::nueva(Motor::demo(), Default::default());
            (m.aj.avisar, m.aj.modo) = (false, modo);
            Responde::nueva(cc, m, c, Sigue::Responde(Recibido { chat: MORA.into(), titulo: "Mora".into(), texto: "¿Vienes al mirador? Llevo la cámara, las luces y algo de comer, pero falta quien cargue el trípode hasta arriba".into(), cuantos: 1, tuyos: 0 }))
        });
        h.run_steps(4);
        (h, casa)
    }

    #[test]
    fn responde_con_enter() {
        let (mut h, _) = abre(tema::Modo::Tinta);
        h.event(egui::Event::Text("voy para allá".into()));
        h.run_steps(2);
        crate::ventana::captura_de(&mut h, "responder-tinta");
        h.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
        h.run_steps(2);
        assert_eq!(h.state().texto, "voy para allá\n", "Mayús+Enter baja de línea");
        h.key_press(Key::Enter);
        // La demostración tarda en arrancar si corren todas a la vez.
        for _ in 0..1500 {
            h.step();
            let m = h.state().m.as_ref().unwrap();
            // Con el equipo ocupado puede verse ya lo que contesta la demostración.
            if m.chats.iter().any(|c| c.jid == MORA && (c.ultimo_mio && c.resumen == "voy para allá" && c.sin_leer == 0 || c.resumen.starts_with("Esto es una demostración"))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("no se envió");
    }

    #[test]
    fn bloqueada_pide_la_clave_antes_de_responder_o_marcar() {
        use crate::cerrojo::Vale;
        for solo_leer in [false, true] {
            let casa: Rc<RefCell<Option<Memoria>>> = Default::default();
            let c = casa.clone();
            let mut h = Harness::builder().with_size(TAM).build_eframe(move |cc| {
                let mut m = Memoria::nueva(Motor::demo(), Default::default());
                m.cerrojo.pon("clave", Vale::Cada, Momento::ya()).unwrap();
                m.cerrojo.cierra();
                let r = Recibido { chat: MORA.into(), titulo: "Mora".into(), texto: "el secreto".into(), ..Default::default() };
                Responde::nueva(cc, m, c, if solo_leer { Sigue::Leido(MORA.into()) } else { Sigue::Responde(r) })
            });
            h.run_steps(4);
            let ve = |h: &Harness<'static, Responde>, q: &str| {
                fn hay(s: &egui::Shape, q: &str) -> bool {
                    match s {
                        egui::Shape::Vec(v) => v.iter().any(|s| hay(s, q)),
                        egui::Shape::Text(t) => t.galley.text().contains(q),
                        _ => false,
                    }
                }
                h.output().shapes.iter().any(|s| hay(&s.shape, q))
            };
            assert!(ve(&h, "bloqueado") && !ve(&h, "Mora") && !ve(&h, "secreto"));
            crate::ventana::captura_de(&mut h, "clave-responder");
            h.event(egui::Event::Text("clave".into()));
            h.run_steps(2);
            h.key_press(Key::Enter);
            h.run_steps(4);
            assert_eq!(ve(&h, "el secreto"), !solo_leer);
            h.state_mut().on_exit(None);
            let m = casa.borrow_mut().take().unwrap();
            assert!(m.cerrojo.cerrado(Momento::ya()), "cerrarla vuelve a bloquear");
        }
    }

    #[test]
    fn abrir_el_chat_conserva_lo_escrito() {
        let (mut h, casa) = abre(tema::Modo::Papel);
        crate::ventana::captura_de(&mut h, "responder-papel");
        h.event(egui::Event::Text("espera".into()));
        h.run_steps(2);
        use egui_kittest::kittest::Queryable;
        h.get_by_label("Abrir el chat").click();
        h.run_steps(3);
        h.state_mut().on_exit(None);
        let mut m = casa.borrow_mut().take().expect("devuelve todo");
        assert_eq!(m.borradores.get(MORA).map(String::as_str), Some("espera"));
        assert_eq!(m.espera(), Sigue::Ventana);
        assert_eq!(m.abierto, MORA);
    }
}
