//! Los demás grupos de una comunidad, en un panel que sale desde la derecha.
//! Las filas son las mismas de la lista de chats: comparten las imágenes ya
//! cargadas, y solo existen mientras el panel está abierto.

use super::teclado::suelta_foco;
use super::*;
use idkchat_motor::Subgrupo;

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
    trae: Trae,
    /// Desde cuándo se abre, o se cierra.
    desde: Instant,
    cierra: bool,
}

/// Los grupos donde no estoy hay que pedírselos a WhatsApp.
#[derive(Clone, Copy, PartialEq)]
enum Trae {
    Espera,
    Ya,
    Fallo,
}

/// Lo que enseña cada renglón.
enum Fila {
    /// Un chat mío, por su posición.
    Chat(usize),
    Otro(Subgrupo),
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

    /// Los demás de la comunidad: donde no estoy, o donde estoy pero no hay chat.
    pub(super) fn otros_de(&self, comunidad: &str) -> Vec<Subgrupo> {
        let mio = |j: &str| self.chats.iter().any(|c| c.jid == j && c.comunidad.is_some());
        self.subgrupos.get(comunidad).into_iter().flatten().filter(|g| !mio(&g.jid)).cloned().collect()
    }
    pub(super) fn llega_comunidad(&mut self, jid: String, grupos: Option<Vec<Subgrupo>>) {
        if let Some(l) = self.comunidad.as_mut().filter(|l| l.jid == jid) {
            l.trae = if grupos.is_some() { Trae::Ya } else { Trae::Fallo };
        }
        if let Some(g) = grupos {
            self.subgrupos.insert(jid, g);
        }
    }
    /// Entré o salí de un grupo, o le pusieron otro: si se está mirando, se
    /// vuelve a preguntar.
    pub(super) fn refresca_comunidad(&mut self) {
        if let Some(l) = &self.comunidad {
            self.motor.manda(Orden::Comunidad { jid: l.jid.clone() });
        }
    }

    /// Abre el panel, o lo cierra si ya estaba.
    pub(super) fn alterna_comunidad(&mut self, ctx: &egui::Context, chat: &str) {
        if self.comunidad.as_ref().is_some_and(|l| !l.cierra) {
            return self.guarda_comunidad(ctx);
        }
        let Some((jid, _)) = self.comunidad_de(chat) else { return self.avisa("Este chat no es de una comunidad") };
        let elegido = self.grupos_de(&jid).iter().position(|i| self.chats[*i].jid == chat).unwrap_or(0);
        suelta_foco(ctx);
        self.comunidad = Some(Lateral { jid, elegido, marca: false, mira: true, trae: Trae::Espera, desde: Instant::now(), cierra: false });
        self.refresca_comunidad();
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
        let mios = grupos.len();
        let mut filas: Vec<Fila> = grupos.into_iter().map(Fila::Chat).collect();
        filas.extend(self.otros_de(&l.jid).into_iter().map(Fila::Otro));
        // Un renglón que separa los míos de los demás, o dice por qué no están.
        let titulo = match l.trae {
            _ if filas.len() > mios => Some("Otros grupos de la comunidad"),
            Trae::Espera => Some("Buscando los demás grupos…"),
            Trae::Fallo => Some("No se pudieron ver los demás grupos"),
            Trae::Ya => None,
        };
        let renglon = |i: usize| i + usize::from(titulo.is_some() && i >= mios);

        // Las teclas son suyas si no hay otra cosa encima.
        if !l.cierra && !self.tapado() {
            if let Some(n) = mueve(ctx, l.elegido.min(filas.len() - 1), filas.len(), true) {
                (l.elegido, l.marca, l.mira) = (n, true, true);
            }
            cierra |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                abre = Some(l.elegido);
            }
        }
        l.elegido = l.elegido.min(filas.len() - 1);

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
            let n = match filas.len() {
                1 => "Comunidad · 1 grupo".into(),
                n if n == mios => format!("Comunidad · {n} grupos"),
                n => format!("Comunidad · {n} grupos, estás en {}", n - filas.iter().filter(|f| matches!(f, Fila::Otro(g) if !g.estoy)).count()),
            };
            ui.painter().text(pos2(cab.left() + 68.0, cab.center().y + 12.0), Align2::LEFT_CENTER, n, tema::normal(12.0), pal.tenue);
            cierra |= crate::paneles::aspa(ui, pos2(cab.right() - 30.0, cab.center().y), "cierra comunidad", pal);

            let dentro = Rect::from_min_max(pos2(caja.left() + 14.0, cab.bottom() + 8.0), caja.max - vec2(14.0, 8.0));
            let paso = self.aj.aspecto.alto_chat();
            ui.scope_builder(UiBuilder::new().max_rect(dentro), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let id = egui::Id::unique("desplazamiento de la comunidad");
                let mut area = egui::ScrollArea::vertical().id_salt(&l.jid).auto_shrink(false);
                if std::mem::take(&mut l.mira) {
                    let y = renglon(l.elegido) as f32 * paso;
                    area = area.vertical_scroll_offset(a_la_vista(ui.data(|d| d.get_temp(id)).unwrap_or(0.0), dentro.height(), y, y + paso));
                }
                let s = area.show_rows(ui, paso, filas.len() + usize::from(titulo.is_some()), |ui, rango| {
                    for k in rango {
                        if let Some(t) = titulo.filter(|_| k == mios) {
                            let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), paso), Sense::hover());
                            ui.painter().hline(f.x_range(), f.top() + 8.0, Stroke::new(1.0, pal.linea));
                            ui.painter().text(pos2(f.left() + 11.0, f.bottom() - 16.0), Align2::LEFT_CENTER, t, tema::fuerte(12.5), pal.tenue);
                            continue;
                        }
                        let i = k - usize::from(titulo.is_some() && k > mios);
                        let marcado = l.marca && i == l.elegido;
                        let toca = match &filas[i] {
                            Fila::Chat(c) => {
                                let c = self.chats[*c].clone();
                                self.un_chat(ui, &c, DE_COMUNIDAD, marcado)
                            }
                            Fila::Otro(g) => self.un_subgrupo(ui, g, marcado),
                        };
                        if toca {
                            abre = Some(i);
                        }
                    }
                });
                ui.data_mut(|d| d.insert_temp(id, s.state.clamped_offset().y));
            });
        });
        let comunidad = l.jid.clone();
        self.comunidad = Some(l);
        match abre.and_then(|i| filas.into_iter().nth(i)) {
            Some(Fila::Chat(i)) => {
                let j = self.chats[i].jid.clone();
                self.abre_chat(&j);
            }
            Some(Fila::Otro(g)) if g.estoy => self.abre_chat(&g.jid),
            // El panel se queda: si dice que no, sigue mirando.
            Some(Fila::Otro(g)) => {
                let nombre = if g.nombre.trim().is_empty() { "este grupo" } else { g.nombre.trim() };
                self.pregunta = Some(teclado::Pregunta {
                    titulo: format!("¿Entrar a «{nombre}»?"),
                    texto: "Quienes están en el grupo verán que entraste y tu número. Si pide permiso, alguien que administra tiene que aceptarte.".into(),
                    boton: "Entrar",
                    orden: Some(Orden::EntraEnComunidad { comunidad, nombre: nombre.to_owned(), grupo: g.jid }),
                });
            }
            None if cierra => self.guarda_comunidad(ctx),
            None => {}
        }
    }

    /// Uno que no está entre mis chats. `true` si se tocó.
    fn un_subgrupo(&mut self, ui: &mut Ui, g: &Subgrupo, marcado: bool) -> bool {
        let pal = self.pal();
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), self.aj.aspecto.alto_chat()), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let (que, cuantos) = (if g.estoy { "Abrir" } else { "Entrar" }, g.cuantos.unwrap_or(0));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{que}: {}", g.nombre)));
        let caja = r.shrink2(vec2(0.0, 2.0));
        if resp.hovered() {
            ui.painter().rect_filled(caja, 4, pal.linea.gamma_multiply(0.55));
        }
        if marcado {
            marco(ui.painter(), caja.shrink(1.5), pal.texto);
        }
        let y = caja.center().y;
        self.avatar(ui, pos2(caja.left() + 33.0, y), 22.0f32.min(caja.height() / 2.0 - 5.0), &g.jid, &g.nombre, false);
        let b = Rect::from_center_size(pos2(caja.right() - 42.0, y), vec2(62.0, 28.0));
        ui.painter().rect_stroke(b, 5, Stroke::new(1.5, pal.texto), StrokeKind::Inside);
        ui.painter().text(b.center(), Align2::CENTER_CENTER, que, tema::fuerte(12.5), pal.texto);
        let (izq, ancho) = (caja.left() + 68.0, b.left() - caja.left() - 78.0);
        let mut j = egui::text::LayoutJob::simple_singleline(g.nombre.clone(), tema::fuerte(14.5), pal.texto);
        j.wrap = egui::text::TextWrapping::truncate_at_width(ancho);
        let n = ui.fonts_mut(|f| f.layout_job(j));
        let sube = if cuantos > 0 { 10.0 } else { 0.0 };
        ui.painter().galley(pos2(izq, y - sube - n.size().y / 2.0), n, pal.texto);
        if cuantos > 0 {
            let t = if cuantos == 1 { "1 participante".into() } else { format!("{cuantos} participantes") };
            ui.painter().text(pos2(izq, y + 11.0), Align2::LEFT_CENTER, t, tema::normal(12.5), pal.tenue);
        }
        resp.clicked()
    }
}
