//! Comandos con punto, como los de un bot, pero los hace la ventana: al chat
//! solo llega el resultado. Con dos puntos seguidos (`..todos`) sale tal cual,
//! para cuando sí hay un bot al que pedírselo.

use super::*;
use idkchat_motor::{CambioGrupo, Persona};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Punto {
    Todos,
    Sticker,
    StickerSuena,
    Brat,
    Pfp,
    Del,
    Solicitudes,
    Kick,
    Promote,
    Demote,
    Open,
    Close,
    Foto,
    Link,
}

struct Ficha {
    cual: Punto,
    /// El primero es el que se enseña.
    nombres: &'static [&'static str],
    dice: &'static str,
    /// Lleva algo después: se completa en vez de hacerse.
    sigue: bool,
    grupo: bool,
    admin: bool,
}
const fn f(cual: Punto, nombres: &'static [&'static str], dice: &'static str, sigue: bool, grupo: bool, admin: bool) -> Ficha {
    Ficha { cual, nombres, dice, sigue, grupo, admin }
}
const FICHAS: [Ficha; 14] = [
    f(Punto::Todos, &["todos", "tagall"], "Avisar a todos con tu texto o con lo que respondes", true, true, false),
    f(Punto::Sticker, &["s", "sticker"], "Hacer un sticker", false, false, false),
    f(Punto::StickerSuena, &["sa", "s2", "stickeraudio"], "Hacer un sticker con sonido", false, false, false),
    f(Punto::Brat, &["brat"], "Hacer un sticker con tu texto o con lo que respondes", true, false, false),
    f(Punto::Pfp, &["pfp"], "Ver en grande la foto de alguien, sin enviar nada", true, false, false),
    f(Punto::Del, &["del"], "Eliminar para todos el mensaje que respondes", false, false, false),
    f(Punto::Solicitudes, &["solicitudes", "aceptar", "rechazar"], "Ver quién quiere entrar", false, true, true),
    f(Punto::Kick, &["kick"], "Sacar del grupo a quien respondes o nombras", true, true, true),
    f(Punto::Promote, &["promote"], "Que esa persona administre", true, true, true),
    f(Punto::Demote, &["demote"], "Que deje de administrar", true, true, true),
    f(Punto::Open, &["open"], "Que todos puedan escribir", false, true, true),
    f(Punto::Close, &["close"], "Que solo escriba quien administra", false, true, true),
    f(Punto::Foto, &["gpfp"], "Cambiar la foto del grupo", false, true, false),
    f(Punto::Link, &["link"], "Copiar el enlace del grupo", false, true, true),
];
/// La lista de `.pfp`: por dónde va.
#[derive(Default)]
pub(super) struct Caras {
    /// Lo que se busca; al cambiar se vuelve arriba.
    q: String,
    pub(super) i: usize,
    corre: f32,
    /// Desde cuándo está quieta: mientras se mueve no se piden miniaturas.
    quieta: Option<Instant>,
    /// La que se está trayendo en grande.
    pub(super) abre: Option<(String, Instant)>,
}
/// Lo que se espera quieta antes de pedir las que se ven.
const QUIETA: Duration = Duration::from_millis(180);

/// Lo que va tras `.pfp`, si es lo que se está escribiendo.
fn tras_pfp(t: &str) -> Option<String> {
    let r = t.strip_prefix('.')?;
    let (n, resto) = r.split_once(char::is_whitespace).unwrap_or((r, ""));
    (n.eq_ignore_ascii_case("pfp") && !resto.contains('@')).then(|| sin_tildes(resto.trim()))
}

/// Desde cuánta gente se pregunta antes de avisarles.
const MUCHOS: usize = 50;

/// El comando y lo que lleva detrás. `@todos` vale en cualquier parte: al
/// comienzo se quita, y en medio de una frase se queda.
pub(super) fn lee(t: &str) -> Option<(Punto, String)> {
    let t = t.trim();
    if let Some(r) = t.strip_prefix('.') {
        let (n, resto) = r.split_once(char::is_whitespace).unwrap_or((r, ""));
        let n = n.to_lowercase();
        if let Some(x) = FICHAS.iter().find(|x| x.nombres.contains(&n.as_str())) {
            return Some((x.cual, resto.trim().to_owned()));
        }
    }
    let es = |p: &str| p.trim_end_matches([',', '.', ':', '!', '?']).eq_ignore_ascii_case("@todos");
    if t.split_whitespace().next().is_some_and(es) {
        return Some((Punto::Todos, t.split_once(char::is_whitespace).map_or("", |x| x.1).trim().to_owned()));
    }
    t.split_whitespace().any(es).then(|| (Punto::Todos, t.to_owned()))
}

/// Lo que va del punto al cursor, mientras se escribe el nombre.
fn a_medias(t: &str, cursor: usize) -> Option<String> {
    let c: String = t.chars().take(cursor).collect();
    c.strip_prefix('.').filter(|r| !r.starts_with('.') && !r.contains(char::is_whitespace)).map(str::to_lowercase)
}

impl Ventana {
    pub(super) fn con_puntos(&self, chat: &str) -> bool {
        !self.aj.sin_puntos.iter().any(|j| j == chat)
    }
    pub(super) fn alterna_puntos(&mut self, chat: String) {
        if self.con_puntos(&chat) {
            self.aj.sin_puntos.push(chat);
            self.avisa("Aquí los comandos con punto se envían al chat");
        } else {
            self.aj.sin_puntos.retain(|j| *j != chat);
            self.avisa("Aquí los comandos con punto los hace IDKChat");
        }
        self.guarda_ajustes();
    }
    fn administro(&self) -> bool {
        self.grupos.get(&self.charla.jid).is_some_and(|g| g.soy_admin)
    }

    /// Si lo escrito es un comando, lo hace. `true`: ya no hay nada que enviar.
    pub(super) fn hace_punto(&mut self) -> bool {
        let chat = self.charla.jid.clone();
        if self.editando.is_some() || chat.is_empty() || !self.con_puntos(&chat) {
            return false;
        }
        let t = self.texto.trim().to_owned();
        if let Some(r) = t.strip_prefix('.').filter(|r| r.starts_with('.') && lee(r).is_some()) {
            self.texto = r.to_owned();
            return false;
        }
        let Some((que, resto)) = lee(&t) else { return false };
        let x = FICHAS.iter().find(|x| x.cual == que).expect("todos tienen ficha");
        let grupo = chat.ends_with("@g.us");
        if x.grupo && !grupo {
            // Un «@todos» entre dos es solo una palabra.
            if t.starts_with('.') {
                self.avisa("Ese comando es para los grupos");
            }
            return t.starts_with('.');
        }
        if x.admin && !self.administro() {
            self.avisa(if self.grupos.contains_key(&chat) { "Eso solo lo puede hacer quien administra el grupo" } else { "Todavía no se sabe quién administra este grupo. Prueba en un momento" });
            return true;
        }
        let cambia = |v: &Self, c: CambioGrupo| v.motor.manda(Orden::CambiaGrupo { chat: chat.clone(), cambio: c });
        match que {
            Punto::Todos => return self.a_todos(resto),
            Punto::Sticker | Punto::StickerSuena => {
                if !self.empieza_hechura(que == Punto::StickerSuena) {
                    return true;
                }
            }
            Punto::Brat => {
                if let Err(e) = self.brat(&resto) {
                    self.avisa(e);
                    return true;
                }
            }
            Punto::Pfp => {
                // Sin nombrar ni responder a nadie, la de este chat.
                let j = super::extras::traduce(&resto, &self.menciones).1.into_iter().next().or_else(|| self.cita.as_ref().map(|m| m.autor.clone()));
                if j.is_none() && !resto.is_empty() {
                    self.avisa(if grupo { "Nadie se llama así en este grupo" } else { "Escribe solo .pfp para ver la foto de este chat" });
                    return true;
                }
                if j.is_none() && grupo && !self.miembros.contains_key(&chat) {
                    self.motor.manda(Orden::Miembros { chat });
                    self.avisa("Todavía no se sabe quién está en el grupo. Prueba en un momento");
                    return true;
                }
                self.pide_foto_grande(j.unwrap_or(chat));
                self.cita = None;
            }
            Punto::Del => {
                let Some(m) = self.cita.clone() else {
                    self.avisa("Responde al mensaje que quieres eliminar y escribe .del");
                    return true;
                };
                if m.tipo == Tipo::Eliminado || !(m.mio || (grupo && self.administro())) {
                    self.avisa(if grupo { "Solo puedes eliminar lo tuyo, o lo de los demás si administras" } else { "Solo puedes eliminar lo que enviaste tú" });
                    return true;
                }
                self.motor.manda(Orden::EliminarParaTodos { chat, id: m.id });
                self.cita = None;
            }
            Punto::Solicitudes => self.abre_solicitudes(chat),
            Punto::Kick | Punto::Promote | Punto::Demote => {
                let p = match self.de_quien(&resto) {
                    Ok(p) => p,
                    Err(e) => {
                        self.avisa(e);
                        return true;
                    }
                };
                if p.yo || p.creador {
                    self.avisa(if p.yo { "Eso eres tú" } else { "A quien creó el grupo no se le puede cambiar" });
                    return true;
                }
                match que {
                    Punto::Kick => {
                        let g = self.nombre_de(&chat);
                        self.pregunta = Some(Pregunta {
                            titulo: "¿Sacar del grupo?".into(),
                            texto: format!("Los demás verán que sacaste a {} de «{g}».", p.nombre),
                            boton: "Sacar",
                            orden: Some(Orden::CambiaGrupo { chat, cambio: CambioGrupo::Sacar(p.jid) }),
                        });
                    }
                    // Se pide aunque aquí parezca que ya está así: lo que se
                    // sabe del grupo puede ir un paso atrás de WhatsApp.
                    _ => {
                        let si = que == Punto::Promote;
                        cambia(self, CambioGrupo::Admin(p.jid, si));
                        self.avisa(format!("Pidiendo que {} {}", p.nombre, if si { "administre" } else { "deje de administrar" }));
                    }
                }
                self.cita = None;
            }
            Punto::Open | Punto::Close => {
                cambia(self, CambioGrupo::SoloAdmins(que == Punto::Close));
                self.avisa(if que == Punto::Open { "Abriendo el grupo para todos" } else { "Cerrando el grupo: solo escribirá quien administra" });
            }
            Punto::Foto => {
                if !self.grupos.get(&chat).is_some_and(|g| g.puedo_editar) {
                    self.avisa("Aquí la foto solo la cambia quien administra");
                    return true;
                }
                let es = |r: &PathBuf| r.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "png"].contains(&e.to_ascii_lowercase().as_str()));
                let suya = self.cita.as_ref().filter(|m| m.tipo == Tipo::Imagen).and_then(|m| m.archivo.clone());
                match self.adjuntos.iter().position(es) {
                    Some(i) => {
                        let r = self.adjuntos.remove(i);
                        cambia(self, CambioGrupo::Foto(r));
                    }
                    None => match suya {
                        Some(r) => {
                            cambia(self, CambioGrupo::Foto(r));
                            self.cita = None;
                        }
                        None => self.elige_foto(&self.imagenes.ctx.clone(), chat),
                    },
                }
            }
            Punto::Link => cambia(self, CambioGrupo::Enlace { nuevo: false }),
        }
        self.texto.clear();
        self.menciones.clear();
        self.ultimo_tecleo = None;
        true
    }

    /// Un sticker con lo que se escribió o, si no, con lo que se responde.
    fn brat(&mut self, resto: &str) -> Result<(), String> {
        let texto = match &self.cita {
            _ if !resto.is_empty() => resto.to_owned(),
            Some(m) if m.caduca > 0 => return Err("Lo temporal no se puede sacar de su mensaje".into()),
            Some(m) if !m.texto.is_empty() => crate::formato::plano(&m.texto, &|n| Nombres(&self.nombres).mencion(n, &m.nombra)),
            Some(_) => return Err("Ese mensaje no tiene texto".into()),
            None => return Err("Escribe qué va a decir: .brat hola. O responde a un mensaje y escribe .brat".into()),
        };
        if !crate::sonido::hay("ffmpeg") {
            return Err("Para hacer stickers instala ffmpeg".into());
        }
        let letras = self.imagenes.ctx.fonts(|f| f.definitions().clone());
        let i = crate::brat::dibuja(&texto, letras).ok_or("Ese texto no cabe en un sticker")?;
        self.cocina_dibujo(i).map_err(|e| format!("No se pudo hacer el sticker: {e}"))
    }

    /// Deja listo lo que se va a enviar avisándole a todo el grupo.
    fn a_todos(&mut self, resto: String) -> bool {
        let chat = self.charla.jid.clone();
        let gente: Vec<String> = self.miembros.get(&chat).into_iter().flatten().map(|m| m.0.clone()).collect();
        if gente.is_empty() {
            self.motor.manda(Orden::Miembros { chat });
            self.avisa("Todavía no se sabe quién está en el grupo. Prueba en un momento");
            return true;
        }
        let solo_cita = resto.is_empty() && self.adjuntos.is_empty();
        if solo_cita {
            let Some(m) = &self.cita else {
                self.avisa("Escribe qué decirles: .todos hola. O responde a un mensaje y escribe .todos");
                return true;
            };
            if !burbuja::opciones(m).iter().any(|o| o.1 == Accion::Reenviar) {
                self.avisa("Ese mensaje no se puede repetir");
                return true;
            }
        }
        if gente.len() >= MUCHOS && !std::mem::take(&mut self.seguro) {
            // Lo escrito se queda donde está hasta que diga que sí.
            self.pregunta = Some(Pregunta { titulo: "¿Avisar a todos?".into(), texto: format!("Les llegará un aviso a {} personas, aunque tengan el grupo en silencio.", gente.len()), boton: "Enviar", orden: None });
            return true;
        }
        if let Some(m) = self.cita.take_if(|_| solo_cita) {
            self.motor.manda(Orden::ATodos { que: Box::new(Orden::Reenviar { chat: chat.clone(), id: m.id, a: vec![chat] }), gente });
            self.texto.clear();
            self.al_final();
            return true;
        }
        (self.texto, self.van_todos) = (resto, gente);
        false
    }

    /// A quién se nombra o se responde.
    fn de_quien(&self, resto: &str) -> Result<Persona, &'static str> {
        let g = self.grupos.get(&self.charla.jid).ok_or("Todavía no se sabe quién está en el grupo")?;
        let q = super::extras::traduce(resto, &self.menciones).1.into_iter().next().or_else(|| self.cita.as_ref().map(|m| m.autor.clone())).ok_or("Responde a esa persona, o nómbrala con @")?;
        g.gente.iter().find(|p| p.jid == q).cloned().ok_or("Esa persona ya no está en el grupo")
    }

    /// La gente del grupo con su foto, para verla en grande. Al cerrar el visor
    /// sigue aquí. `true` si se quedó con las teclas.
    fn pinta_caras(&mut self, ui: &mut Ui, id: egui::Id, caja: Rect, q: String) -> bool {
        const ALTO: f32 = 48.0;
        const TITULO: f32 = 30.0;
        const CABEN: usize = 7;
        let chat = self.charla.jid.clone();
        let Some(todos) = self.miembros.get(&chat) else { return false };
        let cuantos = todos.len();
        let mut v: Vec<(String, String)> = todos.iter().filter(|(j, n)| sin_tildes(n).contains(&q) || j.starts_with(q.trim_start_matches('+'))).cloned().collect();
        if "el grupo".contains(&q) {
            v.insert(0, (chat, "El grupo".into()));
        }
        if v.is_empty() {
            return false;
        }
        if self.caras.q != q {
            (self.caras.q, self.caras.i, self.caras.corre, self.caras.quieta) = (q, 0, 0.0, None);
        }
        // El Esc que cierra el visor también le quita el foco al cuadro.
        let suelto = ui.memory(|m| m.focused().is_none()) && self.zona == Zona::Escribir;
        self.enfocar |= suelto;
        let con_foco = suelto || ui.memory(|m| m.has_focus(id));
        let tecla = |k| con_foco && ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if tecla(Key::Escape) {
            self.texto.clear();
            self.caras = Default::default();
            return true;
        }
        let paso = i32::from(tecla(Key::ArrowDown)) - i32::from(tecla(Key::ArrowUp));
        self.caras.i = (self.caras.i.min(v.len() - 1) as i32 + paso).rem_euclid(v.len() as i32) as usize;
        let mut elige = (tecla(Key::Enter) | tecla(Key::Tab)).then_some(self.caras.i);
        let visto = v.len().min(CABEN) as f32 * ALTO;
        if paso != 0 {
            let y = self.caras.i as f32 * ALTO;
            self.caras.corre = self.caras.corre.clamp(y + ALTO - visto, y);
        }
        self.caras.abre.take_if(|a| a.1.elapsed() > Duration::from_secs(20));
        let pide = self.caras.quieta.is_some_and(|t| t.elapsed() >= QUIETA);
        let pal = self.pal();
        let alto = visto + TITULO + 8.0;
        let r = Rect::from_min_size(pos2(caja.left(), caja.top() - alto - 8.0), vec2(380.0f32.min(caja.width()), alto));
        let a = egui::Area::new(egui::Id::unique("caras")).order(egui::Order::Foreground).fixed_pos(r.min).show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(r.size(), Sense::hover());
            ui.painter().rect(r, 6, pal.panel, Stroke::new(1.5, pal.texto), StrokeKind::Inside);
            ui.painter().text(r.min + vec2(16.0, 4.0 + TITULO / 2.0), Align2::LEFT_CENTER, format!("Fotos de {cuantos} participantes. Escribe para buscar"), tema::normal(12.0), pal.tenue);
            let mut u = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(r.min + vec2(4.0, 4.0 + TITULO), r.max - vec2(4.0, 4.0))));
            u.spacing_mut().item_spacing.y = 0.0;
            let mut s = egui::ScrollArea::vertical().id_salt("caras").auto_shrink(false);
            if paso != 0 || self.caras.quieta.is_none() {
                s = s.vertical_scroll_offset(self.caras.corre);
            }
            s.show_rows(&mut u, ALTO, v.len(), |ui, van| {
                for k in van {
                    let (j, n) = &v[k];
                    let (f, rf) = ui.allocate_exact_size(vec2(ui.available_width(), ALTO), Sense::click());
                    let rf = rf.on_hover_cursor(egui::CursorIcon::PointingHand);
                    rf.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Ver la foto de {n}")));
                    if self.caras.i == k || rf.hovered() {
                        ui.painter().rect_filled(f, 4, pal.linea);
                    }
                    let c = f.left_center() + vec2(30.0, 0.0);
                    if pide { self.avatar(ui, c, 19.0, j, n, false) } else { self.avatar_que_haya(ui, c, 19.0, j, n, false) }
                    let abre = self.caras.abre.as_ref().is_some_and(|a| a.0 == *j);
                    let p = ui.painter().with_clip_rect(f.with_max_x(f.right() - if abre { 84.0 } else { 14.0 }).intersect(ui.clip_rect()));
                    p.text(f.left_center() + vec2(62.0, 0.0), Align2::LEFT_CENTER, n, tema::normal(14.0), pal.texto);
                    if abre {
                        ui.painter().text(f.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, "Abriendo…", tema::normal(12.0), pal.tenue);
                    }
                    if rf.clicked() {
                        elige = Some(k);
                    }
                }
            })
            .state
            .clamped_offset()
            .y
        });
        crate::suave::asoma(ui.ctx(), a.response.layer_id, vec2(0.0, 10.0));
        if (a.inner - self.caras.corre).abs() > 0.5 || self.caras.quieta.is_none() || paso != 0 {
            (self.caras.corre, self.caras.quieta) = (a.inner, Some(Instant::now()));
        }
        if !pide {
            ui.ctx().request_repaint_after(QUIETA);
        }
        if let Some(k) = elige {
            let j = v.swap_remove(k).0;
            (self.caras.i, self.caras.abre) = (k, Some((j.clone(), Instant::now())));
            self.pide_foto_grande(j);
            self.enfocar = true;
            return true;
        }
        false
    }

    /// La lista al escribir un punto. `true` si se quedó con el Enter.
    pub(super) fn pinta_puntos(&mut self, ui: &mut Ui, id: egui::Id, caja: Rect) -> bool {
        const ALTO: f32 = 40.0;
        const CABEN: usize = 7;
        let chat = self.charla.jid.clone();
        if chat.ends_with("@g.us") && self.cita.is_none() && self.editando.is_none() && self.con_puntos(&chat) && !self.tapado() && let Some(q) = tras_pfp(&self.texto) {
            return self.pinta_caras(ui, id, caja, q);
        }
        let q = a_medias(&self.texto, self.donde_va(ui.ctx())).filter(|_| self.editando.is_none() && self.con_puntos(&chat) && ui.memory(|m| m.has_focus(id)));
        let Some(q) = q else {
            self.punto_i = None;
            return false;
        };
        let (grupo, admin) = (chat.ends_with("@g.us"), self.administro());
        let mut v: Vec<(&Ficha, &str)> = FICHAS.iter().filter(|x| (grupo || !x.grupo) && (admin || !x.admin)).filter_map(|x| x.nombres.iter().find(|n| n.starts_with(&q)).map(|n| (x, *n))).collect();
        v.sort_by_key(|x| x.1 != q);
        if v.is_empty() {
            return false;
        }
        let paso = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown) as i32 - i.consume_key(Modifiers::NONE, Key::ArrowUp) as i32);
        if paso != 0 {
            self.punto_i = Some(self.punto_i.map_or(if paso > 0 { 0 } else { v.len() - 1 }, |i| (i as i32 + paso).rem_euclid(v.len() as i32) as usize));
        }
        // Un punto solo también se puede enviar: hasta elegir, Enter es enviar.
        let marcado = self.punto_i.map(|i| i.min(v.len() - 1)).or((!q.is_empty()).then_some(0));
        let mut elige = marcado.filter(|_| ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter) | i.consume_key(Modifiers::NONE, Key::Tab)));
        let pal = self.pal();
        let desde = marcado.map_or(0, |i| i.saturating_sub(CABEN - 1));
        let n = v.len().min(CABEN);
        let alto = n as f32 * ALTO + 8.0;
        let r = Rect::from_min_size(pos2(caja.left(), caja.top() - alto - 8.0), vec2(440.0f32.min(caja.width()), alto));
        let a = egui::Area::new(egui::Id::unique("puntos")).order(egui::Order::Foreground).fixed_pos(r.min).show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(r.size(), Sense::hover());
            ui.painter().rect(r, 6, pal.panel, Stroke::new(1.5, pal.texto), StrokeKind::Inside);
            for (k, (x, n)) in v.iter().enumerate().skip(desde).take(n) {
                let f = Rect::from_min_size(r.min + vec2(4.0, 4.0 + (k - desde) as f32 * ALTO), vec2(r.width() - 8.0, ALTO));
                let rf = ui.interact(f, ui.scope_id().with(x.nombres[0]), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                rf.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!(".{n}")));
                if marcado == Some(k) || rf.hovered() {
                    ui.painter().rect_filled(f, 4, pal.linea);
                }
                let p = ui.painter().with_clip_rect(f.shrink2(vec2(10.0, 0.0)));
                p.text(f.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, format!(".{n}"), tema::fuerte(13.5), pal.texto);
                p.text(f.left_center() + vec2(112.0, 0.0), Align2::LEFT_CENTER, x.dice, tema::normal(12.5), pal.tenue);
                if rf.clicked() {
                    elige = Some(k);
                }
            }
        });
        crate::suave::asoma(ui.ctx(), a.response.layer_id, vec2(0.0, 10.0));
        let Some((x, n)) = elige.map(|i| (v[i].0, v[i].1)) else { return false };
        self.punto_i = None;
        // Completo ya, o sin nada más que escribir: se hace.
        if !x.sigue || n == q || self.cita.is_some() || (x.cual == Punto::Pfp && !grupo) {
            self.texto = format!(".{n}");
            self.envia();
        } else {
            self.texto = format!(".{n} ");
            self.cursor(ui.ctx(), self.texto.chars().count());
        }
        true
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn que_es_un_comando_y_que_no() {
        assert_eq!(lee(".todos  hola a todos "), Some((Punto::Todos, "hola a todos".into())));
        assert_eq!(lee("@todos hola"), Some((Punto::Todos, "hola".into())));
        assert_eq!(lee("vengan ya, @Todos!"), Some((Punto::Todos, "vengan ya, @Todos!".into())), "en medio se queda");
        assert_eq!(lee(".SA"), Some((Punto::StickerSuena, String::new())));
        assert_eq!(lee(".brat Hola  tú"), Some((Punto::Brat, "Hola  tú".into())));
        assert_eq!(lee(".s\nx"), Some((Punto::Sticker, "x".into())));
        for t in [".", "...", ".hola", "hola .todos", "@todoslosdias", "a@todos.com", ".play algo", ""] {
            assert_eq!(lee(t), None, "{t}");
        }
        assert_eq!((tras_pfp(".pfp"), tras_pfp(".PFP  José ")), (Some(String::new()), Some("jose".into())));
        assert_eq!((tras_pfp(".pfpx"), tras_pfp(".pfp @Mora"), tras_pfp("..pfp"), tras_pfp("pfp")), (None, None, None, None));
        assert_eq!(a_medias(".so", 3), Some("so".into()));
        assert_eq!((a_medias("..s", 3), a_medias(".s a", 4), a_medias("hola", 4)), (None, None, None));
        // Ningún nombre lleva a dos comandos.
        let v: Vec<_> = FICHAS.iter().flat_map(|x| x.nombres).collect();
        assert_eq!(v.iter().collect::<HashSet<_>>().len(), v.len());
    }
}
