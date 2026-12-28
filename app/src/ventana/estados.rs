//! Los estados: quién puso alguno, en la lista, y verlos a pantalla completa.
//! Nada pasa solo al siguiente: así no hay reloj andando mientras se mira.

use super::*;
use idkchat_motor::{ESTADOS, Entrega};
use std::cmp::Reverse;

/// Lo que puso una persona, del más viejo al más nuevo.
#[derive(Debug, PartialEq)]
pub(super) struct De {
    pub(super) jid: String,
    pub(super) ids: Vec<String>,
    pub(super) nuevos: usize,
    hora: i64,
    pub(super) mio: bool,
}

/// Lo que se está viendo. La fila se fija al abrir: verlos los cambia de
/// sitio en la lista, y eso no debe mover lo que sigue.
pub(super) struct Mirando {
    fila: Vec<(String, Vec<String>)>,
    p: usize,
    i: usize,
    video: Option<Video>,
    /// Ya se puso a andar el video o el audio de este.
    listo: bool,
}
impl Mirando {
    pub(super) fn id(&self) -> &str {
        &self.fila[self.p].1[self.i]
    }
    pub(super) fn sonando(&self) -> bool {
        self.video.as_ref().is_some_and(|v| v.sonando())
    }
    pub(super) fn se_oye(&self) -> bool {
        self.video.as_ref().is_some_and(|v| v.se_oye())
    }
}

fn es_nuevo(m: &Mensaje) -> bool {
    !m.mio && m.entrega < Entrega::Leido
}

/// Un aro partido en tantos trozos como estados; los vistos, apagados.
fn aro(p: &egui::Painter, c: egui::Pos2, radio: f32, n: usize, vistos: usize, pal: &Paleta) {
    let n = n.clamp(1, 24);
    let paso = 360.0 / n as f32;
    let hueco = if n == 1 { 0.0 } else { (paso * 0.25).min(12.0) };
    for k in 0..n {
        let (a, b) = (k as f32 * paso - 90.0 + hueco / 2.0, (k + 1) as f32 * paso - 90.0 - hueco / 2.0);
        let pasos = ((b - a) / 8.0).ceil().max(1.0) as usize;
        let v = (0..=pasos).map(|i| c + egui::Vec2::angled((a + (b - a) * i as f32 / pasos as f32).to_radians()) * radio).collect();
        p.add(Shape::line(v, if k < vistos { Stroke::new(1.2, pal.tenue) } else { Stroke::new(2.4, pal.texto) }));
    }
}

fn hace(hora: i64) -> String {
    match (ahora() - hora).max(0) {
        s if s < 60 => "ahora mismo".into(),
        s if s < 3600 => format!("hace {} min", s / 60),
        s => format!("hace {} h", s / 3600),
    }
}

impl Ventana {
    /// Primero quienes tienen algo nuevo, luego lo ya visto y al final lo mío.
    pub(super) fn gente_estados(&self) -> Vec<De> {
        let mut v: Vec<De> = vec![];
        for m in &self.estados {
            let i = v.iter().position(|d| if m.mio { d.mio } else { !d.mio && d.jid == m.autor }).unwrap_or_else(|| {
                v.push(De { jid: m.autor.clone(), ids: vec![], nuevos: 0, hora: 0, mio: m.mio });
                v.len() - 1
            });
            v[i].ids.push(m.id.clone());
            v[i].nuevos += usize::from(es_nuevo(m));
            v[i].hora = m.hora;
        }
        v.sort_by_key(|d| (d.mio, d.nuevos == 0, Reverse(d.hora)));
        v
    }

    fn quien_estado(&self, d: &De) -> String {
        if d.mio { "Tú".into() } else { self.nombre_de(&d.jid) }
    }

    /// El botón de la cabecera, con un punto si hay algo sin ver.
    pub(super) fn boton_estados(&mut self, ui: &mut Ui, c: egui::Pos2) {
        let pal = self.pal();
        let b = Rect::from_center_size(c, vec2(32.0, 32.0));
        let r = ui.interact(b, ui.scope_id().with("estados"), Sense::click()).on_hover_text("Estados").on_hover_cursor(egui::CursorIcon::PointingHand);
        let dentro = self.filtro == Filtro::Estados;
        if r.hovered() || dentro {
            ui.painter().rect_filled(b, 4, pal.linea);
        }
        aro(ui.painter(), c, 9.0, 3, 0, &pal);
        if self.estados.iter().any(es_nuevo) {
            ui.painter().circle_filled(c, 4.0, pal.texto);
        }
        if r.clicked() {
            self.filtro = if dentro { Filtro::Todos } else { Filtro::Estados };
            self.zona = Zona::Lista;
        }
    }

    /// Lo que va en la lista en lugar de los chats. `activa`: las teclas son
    /// para ella.
    pub(super) fn lista_estados(&mut self, ui: &mut Ui, activa: bool) {
        let pal = self.pal();
        let v = self.gente_estados();
        if v.is_empty() {
            ui.add_space(36.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("Nadie ha puesto estados").color(pal.tenue));
                ui.label(egui::RichText::new("Aquí salen los de las últimas 24 horas").color(pal.tenue).size(12.5));
            });
            return;
        }
        let mut abre = None;
        let mut mira = false;
        let i = self.estado_elegido.as_ref().and_then(|j| v.iter().position(|d| d.jid == *j)).unwrap_or(0);
        let mut elegido = i;
        if activa {
            if let Some(n) = mueve(ui.ctx(), i, v.len(), true) {
                (elegido, mira) = (n, true);
            }
            if ui.input_mut(|e| e.consume_key(Modifiers::NONE, Key::Enter) | e.consume_key(Modifiers::NONE, Key::ArrowRight)) {
                abre = Some(elegido);
            }
        }
        self.estado_elegido = Some(v[elegido].jid.clone());
        let titulo = |d: &De| if d.mio { "Tuyos" } else if d.nuevos > 0 { "Nuevos" } else { "Vistos" };
        let paso = self.aj.aspecto.alto_chat();
        egui::ScrollArea::vertical().id_salt("estados").auto_shrink(false).show(ui, |ui| {
            for (k, d) in v.iter().enumerate() {
                if k == 0 || titulo(&v[k - 1]) != titulo(d) {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
                    ui.painter().text(r.left_bottom() + vec2(2.0, -7.0), Align2::LEFT_BOTTOM, titulo(d), tema::fuerte(12.5), pal.tenue);
                }
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), paso), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                if k == elegido && mira {
                    ui.scroll_to_rect(if k == 0 { r.with_min_y(r.top() - 40.0) } else { r }, None);
                }
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let caja = r.shrink2(vec2(0.0, 2.0));
                if resp.hovered() {
                    ui.painter().rect_filled(caja, 4, pal.linea.gamma_multiply(0.55));
                }
                if k == elegido && activa {
                    marco(ui.painter(), caja.shrink(1.5), pal.texto);
                }
                let c = pos2(caja.left() + 33.0, caja.center().y);
                let radio = 22.0f32.min(caja.height() / 2.0 - 5.0);
                let nombre = self.quien_estado(d);
                self.avatar(ui, c, radio - 4.0, &d.jid, &nombre, false);
                aro(ui.painter(), c, radio, d.ids.len(), if d.mio { d.ids.len() } else { d.ids.len() - d.nuevos }, &pal);
                let cuantos = match (d.nuevos, d.ids.len()) {
                    (0, 1) => String::new(),
                    (0, n) => format!(" · {n} estados"),
                    (1, _) => " · 1 nuevo".into(),
                    (n, _) => format!(" · {n} nuevos"),
                };
                let p = ui.painter().with_clip_rect(caja);
                p.text(pos2(caja.left() + 68.0, c.y - 10.0), Align2::LEFT_CENTER, nombre, tema::fuerte(14.5), pal.texto);
                p.text(pos2(caja.left() + 68.0, c.y + 11.0), Align2::LEFT_CENTER, format!("{}{cuantos}", hace(d.hora)), tema::normal(13.0), pal.tenue);
                if resp.clicked() {
                    abre = Some(k);
                }
            }
        });
        if let Some(k) = abre {
            self.estado_elegido = Some(v[k].jid.clone());
            self.mira_estados(v, k);
        }
    }

    /// Empieza por el primero sin ver de esa persona y sigue con las demás.
    fn mira_estados(&mut self, v: Vec<De>, k: usize) {
        let mio = v[k].mio;
        let fila: Vec<(String, Vec<String>)> = v.into_iter().skip(k).filter(|d| d.mio == mio).map(|d| (d.jid, d.ids)).collect();
        if let Some(a) = &mut self.audio {
            a.pausa();
        }
        let i = self.sin_ver(&fila[0].1);
        self.mirando = Some(Mirando { fila, p: 0, i, video: None, listo: false });
        self.entra_estado();
    }
    fn sin_ver(&self, ids: &[String]) -> usize {
        ids.iter().position(|i| self.estados.iter().any(|m| m.id == *i && es_nuevo(m))).unwrap_or(0)
    }
    fn un_estado(&self, id: &str) -> Option<&Mensaje> {
        self.estados.iter().find(|m| m.id == id)
    }

    fn entra_estado(&mut self) {
        let Some(x) = &mut self.mirando else { return };
        (x.video, x.listo) = (None, false);
        let id = x.id().to_owned();
        if self.audio.as_ref().is_some_and(|a| a.clave == "estado") {
            self.audio = None;
        }
        let Some(m) = self.estados.iter_mut().find(|m| m.id == id) else { return };
        if es_nuevo(m) {
            m.entrega = Entrega::Leido;
            self.motor.manda(Orden::EstadoVisto { id: id.clone() });
        }
        if m.tipo.tiene_archivo() && m.archivo.is_none() {
            self.baja_estado(id);
        }
    }
    fn baja_estado(&mut self, id: String) {
        let k = (ESTADOS.to_owned(), id.clone());
        self.fallos.remove(&k);
        if self.bajando.insert(k) {
            self.motor.manda(Orden::Descargar { chat: ESTADOS.into(), id });
        }
    }

    /// Al siguiente o al anterior, pasando de una persona a otra. Después del
    /// último se cierra.
    fn pasa_estado(&mut self, adelante: bool) {
        let Some(mut x) = self.mirando.take() else { return };
        if adelante {
            if x.i + 1 < x.fila[x.p].1.len() {
                x.i += 1;
            } else if x.p + 1 < x.fila.len() {
                x.p += 1;
                x.i = self.sin_ver(&x.fila[x.p].1);
            } else {
                return self.cierra_estado();
            }
        } else if x.i > 0 {
            x.i -= 1;
        } else if x.p > 0 {
            x.p -= 1;
            x.i = x.fila[x.p].1.len() - 1;
        }
        self.estado_elegido = Some(x.fila[x.p].0.clone());
        self.mirando = Some(x);
        self.entra_estado();
    }
    pub(super) fn cierra_estado(&mut self) {
        self.mirando = None;
        if self.audio.as_ref().is_some_and(|a| a.clave == "estado") {
            self.audio = None;
        }
    }

    pub(super) fn pide_estado(&mut self, c: crate::atajos::Cosa) {
        use crate::atajos::Cosa;
        let Some(x) = &mut self.mirando else { return };
        let salto = match c {
            Cosa::VisorAtras => -5.0,
            Cosa::VisorAdelante => 5.0,
            _ => 0.0,
        };
        match (c, &mut x.video, &mut self.audio) {
            (Cosa::VisorPausa, Some(v), _) => if v.sonando() { v.pausa() } else { v.sigue() },
            (Cosa::VisorPausa, None, Some(a)) => {
                let _ = a.alterna();
            }
            (Cosa::VisorAtras | Cosa::VisorAdelante, Some(v), _) if !v.bucle && v.dura > 0.0 => v.salta((v.posicion() + salto).clamp(0.0, v.dura)),
            (Cosa::VisorEscribir, ..) => self.escribe_al_del_estado(),
            (Cosa::VisorFuera, ..) => self.abre_enlace_estado(),
            _ => {}
        }
    }
    fn escribe_al_del_estado(&mut self) {
        let Some(x) = &self.mirando else { return };
        if self.un_estado(x.id()).is_some_and(|m| m.mio) {
            return;
        }
        let jid = x.fila[x.p].0.clone();
        self.cierra_estado();
        self.filtro = Filtro::Todos;
        self.motor.manda(Orden::ChatDe { jid });
    }
    fn abre_enlace_estado(&mut self) {
        let u = self.mirando.as_ref().and_then(|x| self.un_estado(x.id())).and_then(|m| crate::formato::enlaces(&m.texto).into_iter().next());
        if let Some(u) = u {
            abre_fuera(std::ffi::OsStr::new(&u.1));
        }
    }

    pub(super) fn pinta_estado(&mut self, ui: &mut Ui, r: Rect) {
        let Some(mut x) = self.mirando.take() else { return };
        let (blanco, gris) = (Color32::WHITE, Color32::from_gray(170));
        let fondo = ui.interact(r, ui.scope_id().with("estado"), Sense::click());
        ui.painter().rect_filled(r, 0, Color32::BLACK);
        let id = x.id().to_owned();
        let m = self.un_estado(&id).cloned();
        let (jid, ids) = x.fila[x.p].clone();

        // Arriba: cuántos hay, de quién y desde cuándo.
        let hueco = 5.0;
        let ancho = (r.width() - 60.0 + hueco) / ids.len() as f32;
        for k in 0..ids.len() {
            let a = r.left() + 30.0 + ancho * k as f32;
            ui.painter().hline(a..=(a + ancho - hueco).max(a + 1.0), r.top() + 14.0, Stroke::new(3.0, if k <= x.i { blanco } else { Color32::from_gray(80) }));
        }
        let mio = m.as_ref().is_some_and(|m| m.mio);
        let nombre = if mio { "Tú".to_owned() } else { self.nombre_de(&jid) };
        let c = pos2(r.left() + 52.0, r.top() + 48.0);
        self.avatar(ui, c, 20.0, &jid, &nombre, false);
        let p = ui.painter().with_clip_rect(r.with_max_x(r.right() - 250.0));
        p.text(c + vec2(32.0, -9.0), Align2::LEFT_CENTER, &nombre, tema::fuerte(15.0), blanco);
        if let Some(m) = &m {
            p.text(c + vec2(32.0, 11.0), Align2::LEFT_CENTER, hace(m.hora), tema::normal(13.0), gris);
        }
        let boton = |derecha: f32, y: f32, t: &str| {
            let g = ui.fonts_mut(|f| f.layout_no_wrap(t.to_owned(), tema::normal(13.5), blanco));
            let b = Rect::from_min_size(pos2(derecha - g.size().x - 28.0, y), vec2(g.size().x + 28.0, 32.0));
            let rb = ui.interact(b, ui.scope_id().with(("estado", t)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().rect(b, 4, if rb.hovered() { Color32::from_gray(60) } else { Color32::BLACK }, Stroke::new(1.5, blanco), StrokeKind::Inside);
            ui.painter().galley(b.center() - g.size() / 2.0, g, blanco);
            (rb.clicked(), b.left())
        };
        let (cerrar, x0) = boton(r.right() - 30.0, r.top() + 32.0, "Cerrar");
        let escribir = !mio && m.is_some() && boton(x0 - 8.0, r.top() + 32.0, "Escribirle").0;

        // Abajo, el texto que acompaña a la foto o al video.
        let mut zona = Rect::from_min_max(r.min + vec2(30.0, 84.0), r.max - vec2(30.0, 24.0));
        let mut reintenta = false;
        let mut enlace = false;
        match &m {
            None => {
                ui.painter().text(zona.center(), Align2::CENTER_CENTER, "Este estado ya no está", tema::titulo(22.0), blanco);
            }
            Some(m) => {
                let plano = Nombres(&self.nombres).plano(&m.texto, &m.nombra);
                let con_archivo = m.tipo.tiene_archivo();
                if !crate::formato::enlaces(&m.texto).is_empty() {
                    enlace = boton(zona.right(), zona.bottom() - 32.0, "Abrir el enlace").0;
                    zona.max.y -= 44.0;
                }
                let ancho = zona.width().min(760.0);
                let letra = |t: String, f: egui::FontId, filas: usize| {
                    let mut j = egui::text::LayoutJob::simple(t, f, blanco, ancho);
                    j.halign = egui::Align::Center;
                    j.wrap.max_rows = filas;
                    ui.fonts_mut(|f| f.layout_job(j))
                };
                if con_archivo && !plano.trim().is_empty() {
                    let g = letra(plano.clone(), tema::normal(15.5), 6);
                    zona.max.y -= g.size().y + 14.0;
                    ui.painter().galley(pos2(zona.center().x, zona.bottom() + 10.0), g, blanco);
                }
                if !con_archivo {
                    let t = if plano.trim().is_empty() { m.tipo.resumen().to_owned() } else { plano };
                    // Lo corto se dice en grande, y lo largo tiene que caber.
                    let mut tam = 38.0;
                    let mut g = letra(t.clone(), tema::titulo(tam), usize::MAX);
                    while g.size().y > zona.height() && tam > 13.0 {
                        tam -= 3.0;
                        g = letra(t.clone(), tema::titulo(tam), usize::MAX);
                    }
                    ui.painter().with_clip_rect(zona).galley(pos2(zona.center().x, zona.center().y - g.size().y / 2.0), g, blanco);
                } else if let Some(a) = &m.archivo {
                    match m.tipo {
                        Tipo::Video | Tipo::Gif => {
                            if !std::mem::replace(&mut x.listo, true) {
                                x.video = Some(Video::nuevo(&self.imagenes.ctx, a.clone(), m.medio.as_ref().map_or(0.0, |m| f64::from(m.segundos)), 1280, m.tipo == Tipo::Gif));
                            }
                            if let Some(v) = &mut x.video {
                                super::extras::controles(ui, Rect::from_min_max(pos2(zona.left(), zona.bottom() - 40.0), zona.max), v);
                                zona.max.y -= 50.0;
                                if let Some((t, tam)) = v.cuadro() {
                                    burbuja::pinta_foto(ui.painter(), cabe(zona, tam, f32::MAX), t, tam, 0, false);
                                } else if let Some(e) = &v.error {
                                    ui.painter().text(zona.center(), Align2::CENTER_CENTER, e, tema::normal(15.0), blanco);
                                }
                            }
                        }
                        Tipo::Imagen | Tipo::Sticker => {
                            if let Some((t, tam)) = self.imagenes.archivo(a, zona.width().max(zona.height()) * ui.ctx().pixels_per_point()).map(|i| (i.cuadro(ui.ctx()), i.tam)) {
                                burbuja::pinta_foto(ui.painter(), cabe(zona, tam, 2.0), t, tam, 0, false);
                            }
                        }
                        Tipo::Voz | Tipo::Audio => {
                            if !std::mem::replace(&mut x.listo, true) {
                                match Audio::nuevo("estado".into(), a.clone(), m.medio.as_ref().map_or(0.0, |m| f64::from(m.segundos)), 1.0) {
                                    Ok(a) => self.audio = Some(a),
                                    Err(e) => self.avisa(e),
                                }
                            }
                            let t = if self.audio.as_ref().is_some_and(|a| a.sonando()) { "Nota de voz: suena ahora" } else { "Nota de voz" };
                            ui.painter().text(zona.center(), Align2::CENTER_CENTER, t, tema::titulo(24.0), blanco);
                        }
                        _ => {
                            ui.painter().text(zona.center(), Align2::CENTER_CENTER, m.tipo.resumen(), tema::titulo(24.0), blanco);
                        }
                    }
                } else if let Some(e) = self.fallos.get(&(ESTADOS.to_owned(), id.clone())) {
                    ui.painter().text(zona.center() - vec2(0.0, 12.0), Align2::CENTER_CENTER, format!("No se pudo traer: {e}"), tema::normal(15.5), blanco);
                    ui.painter().text(zona.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, "Enter para intentarlo otra vez", tema::normal(13.5), gris);
                    reintenta = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
                } else {
                    ui.painter().text(zona.center(), Align2::CENTER_CENTER, format!("Trayendo: {}…", m.tipo.resumen().to_lowercase()), tema::normal(15.5), gris);
                }
            }
        }

        let toca = fondo.clicked().then(|| fondo.interact_pointer_pos()).flatten();
        let (sigue, vuelve, esc) = ui.input_mut(|i| {
            (i.consume_key(Modifiers::NONE, Key::ArrowRight), i.consume_key(Modifiers::NONE, Key::ArrowLeft), i.consume_key(Modifiers::NONE, Key::Escape))
        });
        self.mirando = Some(x);
        if cerrar || esc {
            self.cierra_estado();
        } else if escribir {
            self.escribe_al_del_estado();
        } else if enlace {
            self.abre_enlace_estado();
        } else if reintenta {
            self.baja_estado(id);
        } else if vuelve || toca.is_some_and(|p| p.x < r.left() + r.width() / 3.0) {
            self.pasa_estado(false);
        } else if sigue || toca.is_some() {
            self.pasa_estado(true);
        }
    }
}

/// Centrada y entera, sin agrandarla más de `tope` veces.
fn cabe(zona: Rect, tam: egui::Vec2, tope: f32) -> Rect {
    let k = (zona.width() / tam.x).min(zona.height() / tam.y).min(tope);
    Rect::from_center_size(zona.center(), tam * k)
}
