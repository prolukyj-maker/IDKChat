//! Quiénes quieren entrar a un grupo, para dejarlos o no sin salir de ahí.

use super::*;
use idkchat_motor::CambioGrupo;

/// Lo que tarda en irse un renglón.
const SE_VA: f32 = 0.2;
const FILA: f32 = 58.0;

pub(super) struct Solicitudes {
    pub(super) chat: String,
    /// Lo que se ve: quien ya no espera sigue aquí mientras termina de irse.
    filas: Vec<(String, String)>,
    /// Lo ya decidido, y desde cuándo: (persona, si entra, cuándo).
    van: Vec<(String, bool, Instant)>,
    /// Ya se tocó «Rechazar a todos» una vez.
    seguro: bool,
}

impl Ventana {
    pub(super) fn abre_solicitudes(&mut self, chat: String) {
        self.motor.manda(Orden::Grupo { chat: chat.clone() });
        self.solicitudes = Some(Solicitudes { chat, filas: vec![], van: vec![], seguro: false });
        teclado::suelta_foco(&self.imagenes.ctx);
    }
    /// Llegó cómo quedó el grupo: quien siga esperando vuelve a la lista.
    pub(super) fn mira_solicitudes(&mut self, chat: &str) {
        if let Some(s) = self.solicitudes.as_mut().filter(|s| s.chat == chat) {
            s.van.retain(|x| x.2.elapsed().as_secs_f32() < SE_VA);
        }
    }

    pub(super) fn pinta_solicitudes(&mut self, ctx: &egui::Context) {
        let Some(mut s) = self.solicitudes.take() else { return };
        let pal = self.pal();
        let nombre = self.nombre_de(&s.chat);
        let g = self.grupos.get(&s.chat);
        let sabe = g.is_some();
        let aprobar = g.is_some_and(|g| g.aprobar);
        let esperan: Vec<(String, String)> = g.map(|g| g.esperan.clone()).unwrap_or_default();
        let quedan: Vec<String> = esperan.iter().filter(|x| !s.van.iter().any(|v| v.0 == x.0)).map(|x| x.0.clone()).collect();
        let yendose = |j: &str| s.van.iter().any(|v| v.0 == j && v.2.elapsed().as_secs_f32() < SE_VA);
        s.filas.retain(|f| yendose(&f.0) || esperan.iter().any(|x| x.0 == f.0));
        let nuevas: Vec<_> = esperan.iter().filter(|x| !s.filas.iter().any(|f| f.0 == x.0)).cloned().collect();
        s.filas.extend(nuevas);
        let mut decide: Option<(Vec<String>, bool)> = None;
        let mut cierra = false;
        let r = crate::suave::ventanita(ctx, egui::Id::unique("solicitudes"), 20, |ui| {
            ui.set_width(430.0f32.min(ctx.content_rect().width() - 60.0));
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Quieren entrar").font(tema::titulo(21.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (k, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                    cierra = aspa(ui, k.center(), "cerrar solicitudes", pal);
                });
            });
            let n = quedan.len();
            ui.label(egui::RichText::new(match n {
                0 => format!("a «{nombre}»"),
                1 => format!("Una persona espera entrar a «{nombre}»"),
                n => format!("{n} personas esperan entrar a «{nombre}»"),
            }).color(pal.tenue));
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 260.0).clamp(120.0, 406.0)).auto_shrink([false, true]).show(ui, |ui| {
                for (jid, quien) in &s.filas {
                    let va = s.van.iter().find(|v| v.0 == *jid);
                    let t = va.map_or(0.0, |v| crate::suave::frena(v.2.elapsed().as_secs_f32() / SE_VA));
                    if va.is_some() && t < 1.0 {
                        ctx.request_repaint();
                    }
                    if t >= 1.0 {
                        continue;
                    }
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let (hueco, _) = ui.allocate_exact_size(vec2(ui.available_width(), FILA * (1.0 - t)), Sense::hover());
                    // Quien entra se va hacia el chat; quien no, hacia fuera.
                    let corre = va.map_or(0.0, |v| if v.1 { 70.0 } else { -70.0 }) * t;
                    let f = Rect::from_min_size(hueco.min + vec2(corre, 0.0), vec2(hueco.width(), FILA));
                    let mut u = ui.new_child(UiBuilder::new().max_rect(f).id_salt(("espera", jid)));
                    u.set_clip_rect(ui.clip_rect().intersect(hueco.expand2(vec2(80.0, 0.0))));
                    u.set_opacity(1.0 - t);
                    self.avatar(&u, f.left_center() + vec2(22.0, 0.0), 19.0, jid, quien, false);
                    let num = jid.strip_suffix("@s.whatsapp.net").map(|n| format!("+{n}")).filter(|n| n != quien);
                    let p = u.painter().with_clip_rect(f.with_max_x(f.right() - 190.0).intersect(u.clip_rect()));
                    p.text(f.left_center() + vec2(52.0, if num.is_some() { -9.0 } else { 0.0 }), Align2::LEFT_CENTER, quien, tema::fuerte(14.0), pal.texto);
                    if let Some(num) = num {
                        p.text(f.left_center() + vec2(52.0, 10.0), Align2::LEFT_CENTER, num, tema::normal(12.0), pal.tenue);
                    }
                    let boton = |x: f32, texto: &str, fuerte: bool| {
                        let b = Rect::from_center_size(pos2(f.right() - x, f.center().y), vec2(82.0, 30.0));
                        let mut rb = u.interact(b, u.scope_id().with(texto), if va.is_none() { Sense::click() } else { Sense::hover() });
                        if va.is_none() {
                            rb = rb.on_hover_cursor(egui::CursorIcon::PointingHand);
                        }
                        rb.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{texto} a {quien}")));
                        let (de, sobre) = if fuerte { (pal.realce, pal.sobre_realce) } else { (if rb.hovered() { pal.linea } else { Color32::TRANSPARENT }, pal.texto) };
                        u.painter().rect(b, 5, de, Stroke::new(1.5, if fuerte { pal.realce } else { pal.linea }), StrokeKind::Inside);
                        u.painter().text(b.center(), Align2::CENTER_CENTER, texto, tema::fuerte(12.5), sobre);
                        rb.clicked()
                    };
                    if boton(45.0, "Aceptar", true) {
                        decide = Some((vec![jid.clone()], true));
                    }
                    if boton(135.0, "Rechazar", false) {
                        decide = Some((vec![jid.clone()], false));
                    }
                }
                if n == 0 && !s.filas.iter().any(|f| yendose(&f.0)) {
                    let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
                    ui.painter().text(f.center(), Align2::CENTER_CENTER, if sabe && !aprobar { "Aquí se entra sin pedir permiso" } else { "Nadie está esperando" }, tema::normal(14.0), pal.tenue);
                }
            });
            if n > 1 {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(format!("Aceptar a los {n}")).clicked() {
                        decide = Some((quedan.clone(), true));
                    }
                    // Dos toques: uno de más no debe dejar a nadie por fuera.
                    if ui.button(if s.seguro { format!("Sí, rechazar a los {n}") } else { "Rechazar a todos".to_owned() }).clicked() {
                        if s.seguro {
                            decide = Some((quedan.clone(), false));
                        }
                        s.seguro = !s.seguro;
                    }
                });
            }
        });
        if let Some((v, si)) = decide {
            s.van.extend(v.iter().map(|j| (j.clone(), si, Instant::now())));
            self.motor.manda(Orden::CambiaGrupo { chat: s.chat.clone(), cambio: CambioGrupo::Entra(v, si) });
            ctx.request_repaint();
        }
        if cierra || r.should_close() {
            teclado::suelta_foco(ctx);
            self.enfocar = self.zona == Zona::Escribir && !self.charla.jid.is_empty();
        } else {
            self.solicitudes = Some(s);
        }
    }
}
