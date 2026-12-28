//! Los demás grupos de una comunidad, en un panel que sale desde la derecha.
//! Las filas son las mismas de la lista de chats: comparten las imágenes ya
//! cargadas, y solo existen mientras el panel está abierto.

use super::teclado::suelta_foco;
use super::*;

/// Lo que tarda en salir.
const TARDA: f32 = 0.16;

pub(super) struct Lateral {
    /// La comunidad, no el grupo.
    jid: String,
    elegido: usize,
    /// Se marca al moverse con las flechas: el abierto ya se distingue.
    marca: bool,
    /// Hay que traerlo a la vista.
    mira: bool,
    /// Desde cuándo se abre, o se cierra.
    desde: Instant,
    cierra: bool,
}

impl Ventana {
    /// La comunidad de un chat: su JID y cómo se llama.
    pub(super) fn comunidad_de(&self, jid: &str) -> Option<(String, String)> {
        let c = self.chats.iter().find(|c| c.jid == jid)?.comunidad.as_ref()?;
        Some((c.jid.clone(), if c.nombre.is_empty() { "Comunidad".into() } else { c.nombre.clone() }))
    }

    /// Sus grupos, por su posición: primero los avisos y luego como en la lista.
    pub(super) fn grupos_de(&self, comunidad: &str) -> Vec<usize> {
        let suyo = |i: &usize| self.chats[*i].comunidad.as_ref().filter(|c| c.jid == comunidad);
        let mut v: Vec<usize> = (0..self.chats.len()).filter(|i| suyo(i).is_some()).collect();
        v.sort_by_key(|i| !suyo(i).is_some_and(|c| c.avisos));
        v
    }

    /// Abre el panel, o lo cierra si ya estaba.
    pub(super) fn alterna_comunidad(&mut self, ctx: &egui::Context, chat: &str) {
        if self.comunidad.as_ref().is_some_and(|l| !l.cierra) {
            return self.guarda_comunidad(ctx);
        }
        let Some((jid, _)) = self.comunidad_de(chat) else { return self.avisa("Este chat no es de una comunidad") };
        let elegido = self.grupos_de(&jid).iter().position(|i| self.chats[*i].jid == chat).unwrap_or(0);
        suelta_foco(ctx);
        self.comunidad = Some(Lateral { jid, elegido, marca: false, mira: true, desde: Instant::now(), cierra: false });
        ctx.request_repaint();
    }

    /// Empieza a esconderse.
    fn guarda_comunidad(&mut self, ctx: &egui::Context) {
        if let Some(l) = self.comunidad.as_mut().filter(|l| !l.cierra) {
            (l.cierra, l.desde) = (true, Instant::now());
            self.enfocar = self.zona == Zona::Escribir;
            ctx.request_repaint();
        }
    }

    /// El botón de la cabecera. Dice hasta dónde llega lo que va a su izquierda.
    pub(super) fn boton_comunidad(&mut self, ui: &Ui, c: egui::Pos2) -> egui::Pos2 {
        let chat = self.charla.jid.clone();
        let Some((_, nombre)) = self.comunidad_de(&chat) else { return c + vec2(38.0, 0.0) };
        let pal = self.pal();
        let caja = Rect::from_center_size(c, vec2(36.0, 36.0));
        let rb = ui.interact(caja, ui.scope_id().with("comunidad"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        rb.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Grupos de la comunidad"));
        let color = if rb.hovered() || self.comunidad.is_some() { pal.texto } else { pal.tenue };
        // Tres personas: la de adelante tapa un poco a las otras.
        let s = Stroke::new(1.6, color);
        let hombros = |c: egui::Pos2, w: f32, h: f32| Shape::line((0..=10).map(|i| std::f32::consts::PI * (1.0 + i as f32 / 10.0)).map(|a| c + vec2(a.cos() * w, a.sin() * h)).collect(), s);
        for k in [-1.0, 1.0] {
            ui.painter().circle_stroke(c + vec2(k * 7.5, -3.5), 2.2, s);
            ui.painter().add(hombros(c + vec2(k * 7.5, 6.0), 4.0, 5.0));
        }
        ui.painter().add(Shape::convex_polygon((0..=10).map(|i| std::f32::consts::PI * (1.0 + i as f32 / 10.0)).map(|a| c + vec2(a.cos() * 7.5, 8.5 + a.sin() * 8.5)).collect(), pal.panel, Stroke::NONE));
        ui.painter().circle(c + vec2(0.0, -4.5), 3.2, pal.panel, s);
        ui.painter().add(hombros(c + vec2(0.0, 7.5), 5.5, 6.5));
        if rb.on_hover_text(format!("Grupos de «{nombre}»")).clicked() {
            self.alterna_comunidad(ui.ctx(), &chat);
        }
        c
    }

    /// `r`: donde va la conversación.
    pub(super) fn pinta_comunidad(&mut self, ctx: &egui::Context, r: Rect) {
        let Some(mut l) = self.comunidad.take() else { return };
        let va = (l.desde.elapsed().as_secs_f32() / TARDA).min(1.0);
        let grupos = self.grupos_de(&l.jid);
        if (l.cierra && va >= 1.0) || grupos.is_empty() {
            return;
        }
        if va < 1.0 {
            ctx.request_repaint();
        }
        // Sale rápido y frena al llegar.
        let fuera = if l.cierra { va * va } else { 1.0 - crate::suave::frena(va) };
        let pal = self.pal();
        let nombre = self.comunidad_de(&self.chats[grupos[0]].jid).map(|c| c.1).unwrap_or_default();
        let (mut cierra, mut abre) = (false, None);

        // Las teclas son suyas si no hay otra cosa encima.
        if !l.cierra && !self.tapado() {
            if let Some(n) = mueve(ctx, l.elegido.min(grupos.len() - 1), grupos.len(), true) {
                (l.elegido, l.marca, l.mira) = (n, true, true);
            }
            cierra |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                abre = grupos.get(l.elegido).map(|i| self.chats[*i].jid.clone());
            }
        }
        l.elegido = l.elegido.min(grupos.len() - 1);

        egui::Area::new(egui::Id::unique("comunidad")).order(egui::Order::Middle).fixed_pos(r.min).constrain(false).show(ctx, |ui| {
            // Lo de atrás se apaga; tocarlo cierra.
            let fondo = ui.allocate_rect(r, Sense::click());
            ui.set_clip_rect(r);
            ui.painter().rect_filled(r, 0, Color32::from_black_alpha((120.0 * (1.0 - fuera)) as u8));
            // Del ancho de la lista: así sus imágenes sirven tal cual.
            let ancho = ANCHO_LISTA.min(r.width());
            let caja = Rect::from_min_size(pos2(r.right() - ancho * (1.0 - fuera), r.top()), vec2(ancho, r.height()));
            ui.interact(caja, ui.scope_id().with("panel"), Sense::click());
            cierra |= fondo.clicked();
            ui.painter().rect_filled(caja, 0, pal.panel);
            ui.painter().vline(caja.left() + 0.5, caja.y_range(), Stroke::new(1.5, pal.texto));

            let cab = Rect::from_min_size(caja.min, vec2(ancho, CABECERA));
            ui.painter().hline(cab.x_range(), cab.bottom() - 0.5, Stroke::new(1.0, pal.linea));
            self.avatar(ui, pos2(cab.left() + 37.0, cab.center().y), 19.0, &l.jid, &nombre, false);
            let mut j = egui::text::LayoutJob::simple_singleline(nombre.clone(), tema::titulo(17.0), pal.texto);
            j.wrap = egui::text::TextWrapping::truncate_at_width(ancho - 68.0 - 52.0);
            let g = ui.fonts_mut(|f| f.layout_job(j));
            ui.painter().galley(pos2(cab.left() + 68.0, cab.center().y - 9.0 - g.size().y / 2.0), g, pal.texto);
            let n = if grupos.len() == 1 { "Comunidad · 1 grupo".into() } else { format!("Comunidad · {} grupos", grupos.len()) };
            ui.painter().text(pos2(cab.left() + 68.0, cab.center().y + 12.0), Align2::LEFT_CENTER, n, tema::normal(12.0), pal.tenue);
            cierra |= crate::paneles::aspa(ui, pos2(cab.right() - 30.0, cab.center().y), "cierra comunidad", pal);

            let dentro = Rect::from_min_max(pos2(caja.left() + 14.0, cab.bottom() + 8.0), caja.max - vec2(14.0, 8.0));
            let paso = self.aj.aspecto.alto_chat();
            ui.scope_builder(UiBuilder::new().max_rect(dentro), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let id = egui::Id::unique("desplazamiento de la comunidad");
                let mut area = egui::ScrollArea::vertical().id_salt(&l.jid).auto_shrink(false);
                if std::mem::take(&mut l.mira) {
                    let y = l.elegido as f32 * paso;
                    area = area.vertical_scroll_offset(a_la_vista(ui.data(|d| d.get_temp(id)).unwrap_or(0.0), dentro.height(), y, y + paso));
                }
                let s = area.show_rows(ui, paso, grupos.len(), |ui, rango| {
                    for i in rango {
                        let c = self.chats[grupos[i]].clone();
                        if self.un_chat(ui, &c, DE_COMUNIDAD, l.marca && i == l.elegido) {
                            abre = Some(c.jid);
                        }
                    }
                });
                ui.data_mut(|d| d.insert_temp(id, s.state.clamped_offset().y));
            });
        });
        self.comunidad = Some(l);
        if let Some(j) = abre {
            self.comunidad = None;
            self.abre_chat(&j);
        } else if cierra {
            self.guarda_comunidad(ctx);
        }
    }
}
