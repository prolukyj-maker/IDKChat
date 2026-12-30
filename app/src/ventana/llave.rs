//! La ventana cuando está bloqueada: qué se calla, qué se guarda para después
//! y cómo se vuelve.

use super::*;
use crate::cerrojo::Momento;
use crate::puerta::{Formulario, Paso, Puerta};

#[derive(Default)]
pub(super) struct Llave {
    puerta: Puerta,
    pub(super) formulario: Option<Formulario>,
    /// Se está preguntando si desvincular para volver a entrar.
    olvido: bool,
    /// Lo que se pidió desde fuera y espera la contraseña.
    pub(super) luego: Vec<Recado>,
}

impl Ventana {
    pub(super) fn cerrada(&self) -> bool {
        self.cerrojo.cerrado(Momento::ya())
    }
    /// Si se acaba de cerrar, apaga todo lo que enseñaba algo.
    pub(super) fn mira_cerrojo(&mut self, ctx: &egui::Context) -> bool {
        let t = Momento::ya();
        if self.cerrojo.mira(t) {
            self.al_cerrar(ctx);
        }
        let si = self.cerrojo.cerrado(t);
        self.avisador.oculto = si;
        if let Some(d) = self.cerrojo.falta(t) {
            ctx.request_repaint_after(d);
        }
        si
    }
    /// Lo escrito, los adjuntos y la cita se quedan donde estaban: solo se
    /// deja de dibujar.
    pub(super) fn al_cerrar(&mut self, ctx: &egui::Context) {
        if let Some(a) = &mut self.audio {
            a.pausa();
        }
        self.visor = None;
        self.cierra_estado();
        if let Some(g) = self.grabacion.take() {
            g.descarta();
        }
        self.gifs.clear();
        self.avisos.clear();
        self.abrir_luego.clear();
        self.cierra_gusto();
        self.cierra_comodo();
        (self.foto_grande, self.comandos, self.teclado, self.pregunta, self.reenvio, self.panel, self.quien) = Default::default();
        (self.hechura, self.solicitudes, self.privacidad) = Default::default();
        self.confirma_desvincular = false;
        self.llave = Llave { puerta: Puerta::nueva(), ..Default::default() };
        egui::Popup::close_all(ctx);
        crate::suave::olvida(ctx);
        teclado::suelta_foco(ctx);
        self.avisador.oculta();
        self.pon_titulo(ctx);
        ctx.request_repaint();
    }
    fn al_abrir(&mut self, ctx: &egui::Context) {
        self.llave.puerta = Puerta::default();
        crate::suave::olvida(ctx);
        teclado::suelta_foco(ctx);
        self.enfocar = self.zona == Zona::Escribir;
        self.pon_titulo(ctx);
        // Se está viendo desde ya: lo que esperaba no debe volver a pedirla.
        self.foco = true;
        self.motor.manda(Orden::Foco(true));
        self.avisador.oculto = false;
        for r in std::mem::take(&mut self.llave.luego) {
            self.recibe(ctx, r);
        }
        ctx.request_repaint();
    }

    pub(super) fn pinta_cerrada(&mut self, ui: &mut Ui, r: Rect) {
        let pal = self.pal();
        let ctx = ui.ctx().clone();
        let der = self.con_idk(ui, r);
        let caja = Rect::from_center_size(der.center(), vec2((der.width() - 48.0).min(380.0), 260.0f32.min(der.height() - 20.0)));
        let mut u = ui.new_child(UiBuilder::new().max_rect(caja));
        let paso = self.llave.puerta.pinta(&mut u, pal, &mut self.cerrojo, true);
        match paso {
            Paso::Abrio => return self.al_abrir(&ctx),
            Paso::Olvide => self.llave.olvido = true,
            Paso::Nada => {}
        }
        if !self.llave.olvido {
            return;
        }
        let (mut si, mut no) = (false, false);
        let m = crate::suave::ventanita(&ctx, egui::Id::unique("olvido"), 22, |ui| {
            ui.set_width(380.0f32.min(ctx.content_rect().width() - 60.0));
            ui.label(egui::RichText::new("¿Olvidaste la contraseña?").font(tema::titulo(20.0)));
            ui.add_space(4.0);
            ui.label("Puedes entrar demostrando que el teléfono es tuyo:");
            ui.add_space(4.0);
            for t in [
                "1. Este equipo se desvincula de WhatsApp.",
                "2. Lo vinculas otra vez desde tu teléfono.",
                "3. Si es el mismo número, vuelve tu historial y la contraseña se quita. Con otro número, no se verá nada de lo de ahora.",
            ] {
                ui.label(t);
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Necesitas internet y el teléfono a mano. No se borra ningún mensaje.").color(pal.tenue));
            ui.add_space(12.0);
            (si, no) = botones(ui, "Desvincular y volver a vincular");
        });
        if si {
            self.llave.olvido = false;
            match self.cerrojo.olvida() {
                Ok(()) => self.motor.manda(Orden::Desvincular),
                Err(e) => self.avisa(e.to_string()),
            }
        } else if no || m.should_close() {
            self.llave.olvido = false;
            teclado::suelta_foco(&ctx);
        }
    }

    pub(super) fn bloquea(&mut self) {
        if self.cerrojo.puesto() {
            self.cerrojo.cierra();
        } else {
            self.llave.formulario = Some(Formulario::nuevo(&self.cerrojo));
            self.avisa("Primero pon una contraseña");
        }
    }

    pub(super) fn pinta_formulario(&mut self, ctx: &egui::Context) {
        let Some(mut f) = self.llave.formulario.take() else { return };
        let pal = self.pal();
        match f.pinta(ctx, pal, &mut self.cerrojo) {
            None => self.llave.formulario = Some(f),
            Some(t) => {
                if let Some(t) = t {
                    self.avisa(t);
                }
                teclado::suelta_foco(ctx);
                self.enfocar = self.zona == Zona::Escribir && !self.charla.jid.is_empty();
            }
        }
    }

    /// Se fue la cuenta: lo que había en pantalla era suyo, y la siguiente
    /// puede ser de otra persona.
    pub(super) fn olvida_cuenta(&mut self, ctx: &egui::Context) {
        self.charla = Charla::default();
        self.al_cerrar(ctx);
        self.chats.clear();
        self.nombres.clear();
        self.fotos.clear();
        self.fotos_pedidas.clear();
        self.hojas_pedidas.clear();
        self.subgrupos.clear();
        self.contactos.clear();
        self.borradores.clear();
        self.escribiendo.clear();
        self.miembros.clear();
        self.grupos.clear();
        self.estados.clear();
        self.estado_elegido = None;
        self.hallados.clear();
        self.comodo.programados.clear();
        self.buscar.clear();
        self.buscado = Default::default();
        self.texto.clear();
        self.adjuntos.clear();
        self.comunidad = None;
        // Lo que se estaba haciendo era para un chat de la otra cuenta.
        for h in self.haciendo.drain(..) {
            self.motor.deja_sticker(h.n);
        }
        self.menciones.clear();
        self.selector.pon_stickers(vec![]);
        (self.yo, self.cita, self.editando, self.en_chat, self.chat_elegido, self.audio, self.codigo, self.sincronizando) = Default::default();
        self.avisador.vacia();
    }
}
