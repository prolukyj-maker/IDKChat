//! Avisar de una versión nueva y ponerla, solo si la persona quiere.

use super::*;
use crate::actualiza::{self, Version};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

#[derive(Default, Debug, PartialEq)]
pub(super) enum Que {
    /// Ofrecer la que haya, o decir que esta es la última.
    #[default]
    Nada,
    Buscando,
    Fallo(String),
    Poniendo(Version),
    /// Ya está instalada: falta volver a abrir.
    Lista(Version),
}
pub(super) enum Llega {
    Mirada(Result<Version, String>),
    Puesta(Version, Result<(), String>),
}

#[derive(Default)]
pub(super) struct Novedades {
    pub(super) abierta: bool,
    pub(super) que: Que,
    pub(super) llega: Option<Receiver<Llega>>,
    /// En cuál estado ya se le puso el foco a su botón.
    foco: bool,
}

impl Ventana {
    /// La que se encontró, si es más nueva que esta.
    pub(super) fn version_nueva(&self) -> Option<Version> {
        self.aj.nuevas.hay.filter(|v| *v > Version::propia())
    }

    fn en_otro_hilo(&mut self, ctx: &egui::Context, f: impl FnOnce() -> Llega + Send + 'static) {
        let (tx, rx) = channel();
        self.novedades.llega = Some(rx);
        let c = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            c.request_repaint();
        });
    }

    /// Mira de vez en cuando. No despierta a nadie: aprovecha que ya se está
    /// atendiendo otra cosa.
    pub(super) fn cuida_novedades(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.novedades.llega {
            match rx.try_recv() {
                Ok(l) => {
                    self.novedades.llega = None;
                    self.recibe_novedad(ctx, l);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => (self.novedades.llega, self.novedades.que) = (None, Que::Nada),
            }
            return;
        }
        // La demostración no guarda nada, y las pruebas no salen a internet.
        let toca = self.aj.nuevas.si && self.aj.archivo.is_some() && self.conexion == Conexion::Conectado && (ahora() - self.aj.nuevas.mirado).abs() >= actualiza::CADA;
        if toca && !cfg!(test) {
            self.aj.nuevas.mirado = ahora();
            self.guarda_ajustes();
            self.en_otro_hilo(ctx, || Llega::Mirada(actualiza::mira()));
        }
    }

    pub(super) fn recibe_novedad(&mut self, ctx: &egui::Context, l: Llega) {
        let a_mano = self.novedades.que == Que::Buscando;
        self.novedades.foco = false;
        match l {
            Llega::Mirada(Ok(v)) => {
                (self.aj.nuevas.hay, self.aj.nuevas.mirado) = (Some(v), ahora());
                self.guarda_ajustes();
                self.novedades.que = Que::Nada;
            }
            // Si nadie lo pidió, se intenta más tarde sin molestar.
            Llega::Mirada(Err(e)) => {
                self.aj.nuevas.mirado = ahora() - actualiza::CADA + actualiza::OTRA_VEZ;
                self.novedades.que = if a_mano { Que::Fallo(e) } else { Que::Nada };
            }
            Llega::Puesta(_, Err(e)) => {
                self.novedades.que = Que::Fallo(e);
                self.novedades.abierta = true;
            }
            Llega::Puesta(v, Ok(())) => {
                self.novedades.que = Que::Lista(v);
                // Quien cerró el recuadro está en otra cosa: se le deja elegir cuándo.
                if self.novedades.abierta {
                    self.reabre(ctx);
                }
            }
        }
    }
    fn reabre(&mut self, ctx: &egui::Context) {
        self.reabrir = true;
        self.sal(ctx);
    }

    /// Desde el menú, la paleta o la franja de la lista.
    pub(super) fn ve_novedades(&mut self, ctx: &egui::Context) {
        (self.novedades.abierta, self.novedades.foco) = (true, false);
        if matches!(self.novedades.que, Que::Fallo(_)) {
            self.novedades.que = Que::Nada;
        }
        if self.novedades.que == Que::Nada && self.version_nueva().is_none() {
            self.novedades.que = Que::Buscando;
            // Si ya se estaba mirando sola, sirve esa respuesta.
            if self.novedades.llega.is_none() && !cfg!(test) {
                self.en_otro_hilo(ctx, || Llega::Mirada(actualiza::mira()));
            }
        }
    }

    /// Un renglón encima de los chats.
    pub(super) fn franja_novedad(&mut self, ui: &mut Ui) {
        let t = match &self.novedades.que {
            Que::Lista(v) => format!("IDKChat {v} está lista"),
            Que::Poniendo(v) => format!("Instalando IDKChat {v}…"),
            _ => match self.version_nueva().filter(|v| self.aj.nuevas.si && self.aj.nuevas.omite != Some(*v)) {
                Some(v) => format!("Salió IDKChat {v}"),
                None => return,
            },
        };
        let pal = self.pal();
        let (r, e) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
        e.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &t));
        let p = ui.painter();
        p.rect_filled(r, 4, if e.hovered() { pal.linea } else { Color32::TRANSPARENT });
        p.rect_stroke(r, 4, Stroke::new(1.5, pal.texto), StrokeKind::Inside);
        p.text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, &t, tema::fuerte(13.0), pal.texto);
        p.text(r.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, if matches!(self.novedades.que, Que::Lista(_)) { "Abrirla" } else { "Ver" }, tema::normal(13.0), pal.tenue);
        if e.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            if matches!(self.novedades.que, Que::Lista(_)) { self.reabre(ui.ctx()) } else { self.ve_novedades(ui.ctx()) }
        }
        ui.add_space(6.0);
    }

    pub(super) fn pinta_novedades(&mut self, ctx: &egui::Context) {
        if !self.novedades.abierta {
            return;
        }
        let pal = self.pal();
        let hay = self.version_nueva();
        let (titulo, texto) = match (&self.novedades.que, hay) {
            (Que::Buscando, _) => ("Buscando…".into(), "Le pregunto a GitHub si salió otra versión.".to_owned()),
            (Que::Poniendo(v), _) => (format!("Instalando la {v}…"), if cfg!(windows) {
                "Son unos 55 MB. Al terminar, IDKChat se cierra y se abre solo.".into()
            } else {
                "Son unos 25 MB. Al terminar, IDKChat se cierra y se abre solo. Si quieres seguir chateando, cierra este recuadro: arriba de tus chats saldrá cuando esté lista.".into()
            }),
            (Que::Lista(v), _) => (format!("IDKChat {v} está lista"), "Falta volver a abrir.".into()),
            (Que::Fallo(e), _) => ("No se pudo".into(), e.clone()),
            (Que::Nada, Some(v)) => (
                format!("Salió IDKChat {v}"),
                format!("Tienes la {}. {}", Version::propia(), if actualiza::se_puede() { "La bajo, compruebo que llegó bien, la instalo y vuelvo a abrir. Tus chats y tus ajustes se quedan como están." } else { "Esta copia no la puso el instalador, así que no la toco: baja la nueva desde su página." }),
            ),
            (Que::Nada, None) => ("Estás al día".into(), format!("La {} es la última versión.", Version::propia())),
        };
        let mut cierra = false;
        let r = crate::suave::ventanita(ctx, egui::Id::unique("novedades"), 22, |ui| {
            ui.set_width(350.0);
            ui.label(egui::RichText::new(titulo).font(tema::titulo(22.0)));
            ui.add_space(4.0);
            ui.label(texto);
            if let (Que::Nada, Some(v)) = (&self.novedades.que, hay)
                && actualiza::se_puede()
                && ui.link("Ver qué cambió").clicked()
            {
                abre_fuera(std::ffi::OsStr::new(&v.pagina()));
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let primero = match (&self.novedades.que, hay) {
                    (Que::Nada, Some(v)) if actualiza::se_puede() => {
                        let b = ui.button("Actualizar");
                        if b.clicked() {
                            (self.novedades.que, self.novedades.foco) = (Que::Poniendo(v), false);
                            // Las pruebas no instalan nada.
                            if !cfg!(test) {
                                self.en_otro_hilo(ui.ctx(), move || Llega::Puesta(v, actualiza::instala(v)));
                            }
                        }
                        b
                    }
                    (Que::Nada, Some(v)) => {
                        let b = ui.button("Abrir la página");
                        if b.clicked() {
                            abre_fuera(std::ffi::OsStr::new(&v.pagina()));
                            cierra = true;
                        }
                        b
                    }
                    (Que::Lista(_), _) => {
                        let b = ui.button("Volver a abrir");
                        if b.clicked() {
                            self.reabre(ui.ctx());
                        }
                        b
                    }
                    (Que::Fallo(_), _) => {
                        let b = ui.button("Probar otra vez");
                        if b.clicked() {
                            self.ve_novedades(ui.ctx());
                        }
                        b
                    }
                    _ => {
                        let b = ui.button("Cerrar");
                        cierra |= b.clicked();
                        b
                    }
                };
                // El clic que abrió el recuadro se lo quita: se insiste hasta que
                // lo tenga una vez.
                if !self.novedades.foco {
                    self.novedades.foco = primero.has_focus();
                    primero.request_focus();
                }
                if matches!(self.novedades.que, Que::Fallo(_) | Que::Lista(_)) || (self.novedades.que == Que::Nada && hay.is_some()) {
                    cierra |= ui.button("Ahora no").clicked();
                }
                if let (Que::Nada, Some(v)) = (&self.novedades.que, hay)
                    && self.aj.nuevas.omite != Some(v)
                    && ui.button("Omitir esta").on_hover_text("No la vuelve a ofrecer; la siguiente sí").clicked()
                {
                    self.aj.nuevas.omite = Some(v);
                    self.guarda_ajustes();
                    cierra = true;
                }
            });
            ui.add_space(10.0);
            if ui.checkbox(&mut self.aj.nuevas.si, egui::RichText::new("Avisarme cuando salga una versión").color(pal.tenue)).changed() {
                self.guarda_ajustes();
            }
        });
        if cierra || r.should_close() {
            self.novedades.abierta = false;
        }
    }
}
