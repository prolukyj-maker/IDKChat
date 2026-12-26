//! Lo que se le hace a un chat entero o a un grupo. El menú con el ratón y la
//! paleta con el teclado salen de las mismas listas.

use super::teclado::{Entrada, Haz, Pagina};
use super::*;
use idkchat_motor::especial::{Hace, Seccion};
use crate::ajustes::{dice_horario, lee_horario};
use crate::atajos::Cosa;
use idkchat_motor::{Cambio, CambioGrupo, Interes, Silencio};

/// WhatsApp no deja fijar más.
const FIJADOS: usize = 3;

/// Pausas que se ofrecen, en minutos.
const PAUSAS: [u32; 7] = [0, 1, 2, 5, 15, 30, 60];

fn dice_pausa(s: u32) -> String {
    match s {
        0 => "sin pausa".into(),
        60 => "1 minuto".into(),
        3600 => "1 hora".into(),
        s if s % 60 != 0 => format!("{s} segundos"),
        s => format!("{} minutos", s / 60),
    }
}
fn ahora_si(si: bool) -> String {
    if si { "ahora".into() } else { String::new() }
}
fn dice_interes(i: Interes) -> &'static str {
    match i {
        Interes::Todo => "Todo",
        Interes::Menciones => "Solo menciones y respuestas",
        Interes::Nada => "Nada",
    }
}

fn dice_temporal(s: u32) -> String {
    match s {
        0 => "no".into(),
        s if s < 86400 => format!("{} h", (s / 3600).max(1)),
        86400 => "24 horas".into(),
        s => format!("{} días", s / 86400),
    }
}
fn cuantas(n: usize) -> String {
    if n == 1 { "1 persona".into() } else { format!("{n} personas") }
}

fn e(titulo: impl Into<String>, haz: Haz) -> Entrada {
    Entrada { titulo: titulo.into(), al_lado: String::new(), haz }
}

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
        let t = ahora();
        let cambio = |t: &str, x: Cambio| e(t, Haz::Cambio(jid.to_owned(), x));
        let mut v = vec![];
        if c.grupo && !c.fuera {
            v.push(e("Información del grupo", Haz::Pagina(Pagina::Grupo(jid.to_owned()))));
        }
        v.push(if c.sin_leer > 0 || c.marcado { cambio("Marcar como leído", Cambio::NoLeido(false)) } else { cambio("Marcar como no leído", Cambio::NoLeido(true)) });
        if !c.archivado {
            v.push(if c.fijado { cambio("Dejar de fijar", Cambio::Fijado(false)) } else { cambio("Fijar arriba", Cambio::Fijado(true)) });
        }
        if c.silenciado {
            v.push(cambio("Quitar el silencio", Cambio::Silencio(Silencio::No)));
        } else {
            v.push(cambio("Silenciar 8 horas", Cambio::Silencio(Silencio::Hasta(t + 8 * 3600))));
            v.push(cambio("Silenciar una semana", Cambio::Silencio(Silencio::Hasta(t + 7 * 86400))));
            v.push(cambio("Silenciar siempre", Cambio::Silencio(Silencio::Siempre)));
        }
        // Callado del todo ya no hay de qué elegir.
        if !c.silenciado {
            v.push(Entrada { al_lado: dice_interes(c.interes).into(), ..e("De qué avisa…", Haz::Pagina(Pagina::Interes(jid.to_owned()))) });
        }
        v.push(if c.archivado { cambio("Sacar del archivo", Cambio::Archivado(false)) } else { cambio("Archivar", Cambio::Archivado(true)) });
        let chat = jid.to_owned();
        v.push(e(
            "Vaciar el chat…",
            Haz::Pregunta(Pregunta {
                titulo: "¿Vaciar el chat?".into(),
                texto: format!("Se borran los mensajes de «{}» aquí, en tu teléfono y en tus otros dispositivos. La otra parte conserva los suyos. No se puede deshacer.", c.nombre),
                boton: "Vaciar",
                orden: Orden::Chat { chat: chat.clone(), cambio: Cambio::Vaciar { hasta: t } },
            }),
        ));
        if c.grupo && !c.fuera {
            v.push(self.salir_del_grupo(jid, &c.nombre));
        } else {
            v.push(e(
                "Eliminar el chat…",
                Haz::Pregunta(Pregunta {
                    titulo: "¿Eliminar el chat?".into(),
                    texto: format!("«{}» y sus mensajes desaparecen de aquí, de tu teléfono y de tus otros dispositivos. No se puede deshacer.", c.nombre),
                    boton: "Eliminar",
                    orden: Orden::Chat { chat, cambio: Cambio::Eliminar { hasta: t } },
                }),
            ));
        }
        v
    }

    fn salir_del_grupo(&self, jid: &str, nombre: &str) -> Entrada {
        e(
            "Salir del grupo…",
            Haz::Pregunta(Pregunta {
                titulo: "¿Salir del grupo?".into(),
                texto: format!("Los demás verán que saliste de «{nombre}». Para volver, alguien tendrá que agregarte."),
                boton: "Salir del grupo",
                orden: Orden::CambiaGrupo { chat: jid.to_owned(), cambio: CambioGrupo::Salir },
            }),
        )
    }

    pub(super) fn menu_chat(&mut self, ui: &mut Ui, jid: &str) {
        ui.set_min_width(206.0);
        for x in self.entradas_chat(jid) {
            if ui.add(egui::Button::selectable(false, &x.titulo).min_size(vec2(202.0, 28.0))).clicked() {
                self.haz_entrada(ui.ctx(), x.haz);
                ui.close();
            }
        }
    }

    pub(super) fn cambia_chat(&mut self, chat: String, cambio: Cambio) {
        if cambio == Cambio::Fijado(true) && self.chats.iter().filter(|c| c.fijado).count() >= FIJADOS {
            self.avisa(format!("WhatsApp solo deja fijar {FIJADOS} chats"));
            return;
        }
        // Con el chat a la vista se volvería a leer en el acto.
        if cambio == Cambio::NoLeido(true) && self.charla.jid == chat {
            self.cierra_chat();
            self.zona = Zona::Lista;
            self.chat_elegido = Some(chat.clone());
        }
        self.motor.manda(Orden::Chat { chat, cambio });
    }

    // ── Páginas de la paleta ─────────────────────────────────────────────
    pub(super) fn abre_pagina(&mut self, p: Pagina) {
        self.va_a_pagina(Comandos::en(p));
    }

    pub(super) fn va_a_pagina(&mut self, mut c: Comandos) {
        (c.i, c.buscar) = (0, String::new());
        match &c.pagina {
            Pagina::Grupo(chat) | Pagina::Esperan(chat) => self.motor.manda(Orden::Grupo { chat: chat.clone() }),
            Pagina::Renombrar(chat) => c.buscar = self.nombre_de(chat),
            Pagina::Destacados => self.motor.manda(Orden::Destacados),
            _ => {}
        }
        self.comandos = Some(c);
    }

    pub(super) fn pista(&self, p: &Pagina) -> String {
        match p {
            Pagina::Todo => "Un comando o un chat".into(),
            Pagina::Mensaje => "Qué hacer con el mensaje".into(),
            Pagina::Chat(j) => format!("Qué hacer con {}", self.nombre_de(j)),
            Pagina::Grupo(_) => "Buscar en el grupo".into(),
            Pagina::Persona(g, q) => format!("Qué hacer con {}", self.persona(g, q).map(|p| p.nombre.clone()).unwrap_or_default()),
            Pagina::Agregar(_) => "A quién agregar".into(),
            Pagina::Renombrar(_) => "Nombre del grupo".into(),
            Pagina::AjustesGrupo(j) => format!("Quién puede qué en {}", self.nombre_de(j)),
            Pagina::TemporalGrupo(_) => "Cuánto duran los mensajes nuevos".into(),
            Pagina::Esperan(_) => "Quieren entrar al grupo".into(),
            Pagina::Espera(g, q) => format!("Qué hacer con {}", self.quien_espera(g, q)),
            Pagina::NuevoGrupo(v) if v.is_empty() => "Grupo nuevo: con quiénes".into(),
            Pagina::NuevoGrupo(_) => "Con quién más".into(),
            Pagina::NombrarGrupo(_) => "Cómo se llama el grupo".into(),
            Pagina::Interes(j) => format!("De qué avisa {}", self.nombre_de(j)),
            Pagina::Respuestas => "Respuestas rápidas".into(),
            Pagina::Destacados => "Buscar en los destacados".into(),
            Pagina::Programados => "Mensajes programados".into(),
            Pagina::Programado(_) => "Qué hacer con ese mensaje".into(),
            Pagina::Programar(_) => "Cuándo: «mañana 8:30», «en 2 horas», «lunes 9»".into(),
            Pagina::Dictado => "Notas de voz a texto".into(),
            Pagina::Avisos => "Notificaciones".into(),
            Pagina::Pausa => "Cuánto calla un grupo después de avisar".into(),
            Pagina::Horario => "Escribe el horario, por ejemplo «22:30 a 7»".into(),
            Pagina::Lista { id, hoja, boton } => self.lista_de(id, *hoja, *boton).map(|x| format!("{}: elige una", x.0)).unwrap_or_default(),
        }
    }

    /// El nombre y los renglones de una lista de un mensaje.
    fn lista_de(&self, id: &str, hoja: usize, boton: usize) -> Option<(&str, &[Seccion])> {
        let Extra::Botones(b) = &self.charla.filas.iter().find(|f| f.m.id == id)?.m.extra else { return None };
        let x = b.hojas.get(hoja)?.botones.get(boton)?;
        if let Hace::Lista(s) = &x.hace { Some((&x.texto, s)) } else { None }
    }

    fn persona(&self, grupo: &str, q: &str) -> Option<&idkchat_motor::Persona> {
        self.grupos.get(grupo)?.gente.iter().find(|p| p.jid == q)
    }

    fn quien_espera(&self, grupo: &str, q: &str) -> String {
        self.grupos.get(grupo).and_then(|g| g.esperan.iter().find(|x| x.0 == q)).map(|x| x.1.clone()).unwrap_or_default()
    }

    /// Lo que va encima de la lista.
    pub(super) fn cabeza(&mut self, ui: &mut Ui, p: &Pagina) {
        let Pagina::Grupo(chat) = p else { return };
        let pal = self.pal();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
        let nombre = self.nombre_de(chat);
        self.avatar(ui, pos2(r.left() + 32.0, r.center().y), 28.0, chat, &nombre, false);
        let g = self.grupos.get(chat);
        let sub = match g {
            None => "Consultando…".into(),
            Some(g) => {
                let de = self.chats.iter().find(|c| c.jid == *chat).and_then(|c| c.comunidad.as_ref()).filter(|c| !c.nombre.is_empty());
                format!("{}{}{}", cuantas(g.gente.len()), if g.soy_admin { ", y lo administras" } else { "" }, de.map(|c| format!(" · {}", c.nombre)).unwrap_or_default())
            }
        };
        let q = ui.painter().with_clip_rect(r);
        q.text(pos2(r.left() + 74.0, r.center().y - 10.0), Align2::LEFT_CENTER, nombre, tema::titulo(19.0), pal.texto);
        q.text(pos2(r.left() + 74.0, r.center().y + 14.0), Align2::LEFT_CENTER, sub, tema::normal(13.0), pal.tenue);
        if let Some(d) = g.map(|g| g.descripcion.trim()).filter(|d| !d.is_empty()) {
            let mut j = egui::text::LayoutJob::simple(d.to_owned(), tema::normal(13.5), pal.texto, ui.available_width());
            j.wrap.max_rows = 3;
            ui.label(j);
        }
        ui.add_space(6.0);
    }

    /// `None`: no es una de estas páginas.
    pub(super) fn entradas_pagina(&self, c: &Comandos) -> Option<Vec<Entrada>> {
        Some(match &c.pagina {
            Pagina::Todo | Pagina::Mensaje => return None,
            Pagina::Respuestas | Pagina::Destacados | Pagina::Programados | Pagina::Programado(_) | Pagina::Programar(_) | Pagina::Dictado => self.entradas_comodas(c),
            Pagina::Chat(j) => {
                let mut v = self.entradas_chat(j);
                if *j == self.charla.jid {
                    let al_lado = if self.chats.iter().any(|c| c.jid == *j && c.fondo.is_some()) { "propio" } else { "como los demás" };
                    v.insert(v.len().saturating_sub(2), Entrada { titulo: "Fondo de este chat…".into(), al_lado: al_lado.into(), haz: Haz::Cosa(crate::atajos::Cosa::FondoChat) });
                }
                v
            }
            Pagina::Grupo(chat) => self.entradas_grupo(chat),
            Pagina::Interes(chat) => {
                let ya = self.chats.iter().find(|c| c.jid == *chat).map(|c| c.interes);
                [Interes::Todo, Interes::Menciones, Interes::Nada]
                    .map(|i| Entrada { titulo: dice_interes(i).into(), al_lado: ahora_si(ya == Some(i)), haz: Haz::Orden(Orden::Interes { chat: chat.clone(), interes: i }) })
                    .into()
            }
            Pagina::Avisos => {
                let x = |titulo: &str, al_lado: String, haz: Haz| Entrada { titulo: titulo.into(), al_lado, haz };
                let mut v = vec![x("Notificaciones", if self.aj.avisar { "sí" } else { "no" }.into(), Haz::Cosa(Cosa::Avisar))];
                if self.aj.avisar {
                    v.extend([
                        x("Callar una hora", self.aj.callado().map_or("no".into(), |h| format!("hasta las {h}")), Haz::Cosa(Cosa::Callar)),
                        x("Lo que enseñan", self.aj.muestra.dicho().into(), Haz::Cosa(Cosa::Muestra)),
                        x("Pausa entre avisos de un grupo", dice_pausa(self.aj.pausa), Haz::Pagina(Pagina::Pausa)),
                        x("No molestar por horario", self.aj.horario.map_or("no".into(), dice_horario), Haz::Pagina(Pagina::Horario)),
                    ]);
                }
                v
            }
            Pagina::Pausa => PAUSAS.map(|m| Entrada { titulo: if m == 0 { "Sin pausa: avisa de cada mensaje".into() } else { dice_pausa(m * 60) }, al_lado: ahora_si(self.aj.pausa == m * 60), haz: Haz::Pausa(m * 60) }).into(),
            Pagina::Horario => {
                let q = c.buscar.trim();
                let h = |h: (u16, u16)| Entrada { titulo: format!("No molestar {}", dice_horario(h)), al_lado: ahora_si(self.aj.horario == Some(h)), haz: Haz::Horario(Some(h)) };
                if !q.is_empty() {
                    return Some(lee_horario(q).map(h).into_iter().collect());
                }
                let mut v = vec![Entrada { titulo: "Sin horario".into(), al_lado: ahora_si(self.aj.horario.is_none()), haz: Haz::Horario(None) }];
                let listos = [(22 * 60, 7 * 60), (23 * 60, 8 * 60), (0, 8 * 60)];
                v.extend(self.aj.horario.filter(|x| !listos.contains(x)).into_iter().chain(listos).map(h));
                v
            }
            Pagina::Persona(chat, q) => self.entradas_persona(chat, q),
            Pagina::AjustesGrupo(chat) => {
                let Some(g) = self.grupos.get(chat) else { return Some(vec![]) };
                let x = |titulo: &str, al_lado: &str, c: CambioGrupo| Entrada { titulo: titulo.into(), al_lado: al_lado.into(), haz: Haz::Grupo(chat.clone(), c) };
                let quien = |solo: bool| if solo { "solo quienes administran" } else { "todos" };
                vec![
                    x("Quién escribe", quien(g.solo_admins), CambioGrupo::SoloAdmins(!g.solo_admins)),
                    x("Quién cambia el nombre, la foto y la descripción", quien(g.cerrado), CambioGrupo::Cerrado(!g.cerrado)),
                    x("Quién agrega gente", quien(!g.todos_agregan), CambioGrupo::TodosAgregan(!g.todos_agregan)),
                    x("Aprobar a quien entra con el enlace", if g.aprobar { "sí" } else { "no" }, CambioGrupo::Aprobar(!g.aprobar)),
                    Entrada { titulo: "Mensajes temporales".into(), al_lado: dice_temporal(g.temporal), haz: Haz::Pagina(Pagina::TemporalGrupo(chat.clone())) },
                ]
            }
            Pagina::TemporalGrupo(chat) => {
                let ya = self.grupos.get(chat).map(|g| g.temporal);
                [(0, "No desaparecen"), (86400, "24 horas"), (7 * 86400, "7 días"), (90 * 86400, "90 días")]
                    .map(|(s, t)| Entrada { titulo: t.into(), al_lado: ahora_si(ya == Some(s)), haz: Haz::Grupo(chat.clone(), CambioGrupo::Temporal(s)) })
                    .into()
            }
            Pagina::Esperan(chat) => {
                let Some(g) = self.grupos.get(chat) else { return Some(vec![]) };
                g.esperan.iter().map(|(j, n)| e(n.clone(), Haz::Pagina(Pagina::Espera(chat.clone(), j.clone())))).collect()
            }
            Pagina::Espera(chat, q) => vec![
                e("Dejar que entre", Haz::Grupo(chat.clone(), CambioGrupo::Entra(q.clone(), true))),
                e("No dejar que entre", Haz::Grupo(chat.clone(), CambioGrupo::Entra(q.clone(), false))),
                e("Ver su foto", Haz::VerFoto(q.clone())),
            ],
            Pagina::NuevoGrupo(van) => {
                let con = |j: &String| {
                    let mut v = van.clone();
                    match v.iter().position(|x| x == j) {
                        Some(i) => drop(v.remove(i)),
                        None => v.push(j.clone()),
                    }
                    Haz::Cambia(Pagina::NuevoGrupo(v))
                };
                let mut v = vec![];
                if !van.is_empty() {
                    v.push(Entrada { titulo: "Seguir: ponerle nombre".into(), al_lado: cuantas(van.len()), haz: Haz::Pagina(Pagina::NombrarGrupo(van.clone())) });
                }
                v.extend(van.iter().map(|j| Entrada { titulo: self.nombre_de(j), al_lado: "va en el grupo".into(), haz: con(j) }));
                v.extend(self.contactos.iter().filter(|x| !van.contains(&x.0)).map(|(j, n)| e(n.clone(), con(j))));
                v
            }
            Pagina::NombrarGrupo(van) => {
                let n = c.buscar.trim();
                if n.is_empty() {
                    return Some(vec![]);
                }
                vec![Entrada { al_lado: cuantas(van.len()), ..e(format!("Crear «{n}»"), Haz::Orden(Orden::CreaGrupo { nombre: n.to_owned(), gente: van.clone() })) }]
            }
            Pagina::Agregar(chat) => {
                let Some(g) = self.grupos.get(chat) else { return Some(vec![]) };
                let hay: HashSet<&str> = self.miembros.get(chat).into_iter().flatten().map(|m| m.0.as_str()).chain(g.gente.iter().map(|p| p.jid.as_str())).collect();
                let nombres: HashSet<&str> = g.gente.iter().map(|p| p.nombre.as_str()).collect();
                // Un grupo puede nombrar a la gente por @lid: ahí solo el
                // nombre dice que ya está. Si no, WhatsApp responde lo mismo.
                self.contactos
                    .iter()
                    .filter(|x| !hay.contains(x.0.as_str()))
                    .map(|(j, n)| Entrada { titulo: n.clone(), al_lado: if nombres.contains(n.as_str()) { "Parece que ya está".into() } else { String::new() }, haz: Haz::Grupo(chat.clone(), CambioGrupo::Agregar(vec![j.clone()])) })
                    .collect()
            }
            Pagina::Lista { id, hoja, boton } => {
                let s = self.lista_de(id, *hoja, *boton).map(|x| x.1).unwrap_or_default();
                let varias = s.len() > 1;
                s.iter()
                    .enumerate()
                    .flat_map(|(i, s)| s.filas.iter().enumerate().map(move |(j, f)| (i, j, &s.titulo, f)))
                    .map(|(i, j, seccion, f)| Entrada {
                        titulo: if varias && !seccion.is_empty() { format!("{seccion}: {}", f.titulo) } else { f.titulo.clone() },
                        al_lado: f.nota.clone(),
                        haz: Haz::Orden(Orden::Pulsar { chat: self.charla.jid.clone(), id: id.clone(), hoja: *hoja, boton: *boton, fila: Some((i, j)) }),
                    })
                    .collect()
            }
            Pagina::Renombrar(chat) => {
                let n = c.buscar.trim();
                if n.is_empty() || n == self.nombre_de(chat) {
                    return Some(vec![]);
                }
                vec![e(format!("Llamarlo «{n}»"), Haz::Grupo(chat.clone(), CambioGrupo::Nombre(n.to_owned())))]
            }
        })
    }

    fn entradas_grupo(&self, chat: &str) -> Vec<Entrada> {
        let Some(g) = self.grupos.get(chat) else { return vec![] };
        let c = || chat.to_owned();
        let mut v = vec![];
        if !g.esperan.is_empty() {
            v.push(Entrada { titulo: "Quieren entrar…".into(), al_lado: cuantas(g.esperan.len()), haz: Haz::Pagina(Pagina::Esperan(c())) });
        }
        if g.puedo_agregar {
            v.push(e("Agregar a alguien", Haz::Pagina(Pagina::Agregar(c()))));
        }
        if g.puedo_editar {
            v.push(e("Cambiar el nombre", Haz::Pagina(Pagina::Renombrar(c()))));
            v.push(e("Cambiar la foto", Haz::FotoGrupo(c())));
            v.push(e(if g.descripcion.trim().is_empty() { "Escribir una descripción…" } else { "Cambiar la descripción…" }, Haz::Describir(c())));
        }
        if self.fotos.contains_key(chat) {
            v.push(e("Ver la foto", Haz::VerFoto(c())));
        }
        if g.soy_admin {
            v.push(e("Quién puede qué…", Haz::Pagina(Pagina::AjustesGrupo(c()))));
            v.push(e("Copiar el enlace para entrar", Haz::Grupo(c(), CambioGrupo::Enlace { nuevo: false })));
            v.push(e(
                "Anular el enlace y hacer otro…",
                Haz::Pregunta(Pregunta {
                    titulo: "¿Anular el enlace?".into(),
                    texto: "El que ya compartiste deja de servir y se copia uno nuevo.".into(),
                    boton: "Anular y hacer otro",
                    orden: Orden::CambiaGrupo { chat: c(), cambio: CambioGrupo::Enlace { nuevo: true } },
                }),
            ));
        }
        v.push(self.salir_del_grupo(chat, &g.nombre));
        v.extend(g.gente.iter().map(|p| Entrada {
            titulo: p.nombre.clone(),
            al_lado: if p.creador { "Creó el grupo" } else if p.admin { "Administra" } else { "" }.into(),
            haz: if p.yo { Haz::Nada } else { Haz::Pagina(Pagina::Persona(c(), p.jid.clone())) },
        }));
        v
    }

    fn entradas_persona(&self, chat: &str, q: &str) -> Vec<Entrada> {
        let (Some(g), Some(p)) = (self.grupos.get(chat), self.persona(chat, q)) else { return vec![] };
        let mut v = vec![e("Escribirle", Haz::ChatDe(q.to_owned())), e("Ver su foto", Haz::VerFoto(q.to_owned()))];
        // A quien creó el grupo no se le puede quitar.
        if g.soy_admin && !p.creador {
            v.push(e(if p.admin { "Que deje de administrar" } else { "Que también administre" }, Haz::Grupo(chat.to_owned(), CambioGrupo::Admin(q.to_owned(), !p.admin))));
            v.push(e(
                "Sacar del grupo…",
                Haz::Pregunta(Pregunta {
                    titulo: "¿Sacar del grupo?".into(),
                    texto: format!("Los demás verán que sacaste a {} de «{}».", p.nombre, g.nombre),
                    boton: "Sacar",
                    orden: Orden::CambiaGrupo { chat: chat.to_owned(), cambio: CambioGrupo::Sacar(q.to_owned()) },
                }),
            ));
        }
        v
    }

    pub(super) fn vaciado(&mut self, chat: &str, hasta: i64, eliminado: bool) {
        self.hallados.retain(|m| m.chat != chat || m.hora > hasta);
        if self.charla.jid != chat {
            return;
        }
        if eliminado {
            self.cierra_chat();
            self.zona = Zona::Lista;
            return;
        }
        self.charla.filas.retain(|f| f.m.hora > hasta);
        (self.charla.hay_mas, self.cita, self.editando) = (false, None, None);
        self.ordena();
    }
}
