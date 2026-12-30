//! Usar todo sin ratón: las zonas, el mensaje y el chat elegidos, la paleta
//! de comandos y la ayuda, donde también se cambian los atajos.

use super::*;
use crate::atajos::{Combo, Cosa, FIJAS, Grupo};

/// Dónde están las teclas cuando no se escribe en un cuadro.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum Zona {
    Lista,
    Mensajes,
    #[default]
    Escribir,
}

/// Qué enseña la paleta. Todo lo que se hace con un chat o un grupo pasa por
/// aquí, así que sirve igual con ratón y con teclas.
#[derive(Clone, Debug, PartialEq, Default)]
pub(super) enum Pagina {
    #[default]
    Todo,
    /// Solo lo que se puede hacer con el mensaje elegido.
    Mensaje,
    Chat(String),
    Grupo(String),
    /// (grupo, persona)
    Persona(String, String),
    Agregar(String),
    Renombrar(String),
    /// Quién puede qué en ese grupo.
    AjustesGrupo(String),
    TemporalGrupo(String),
    /// Con quiénes, y luego cómo se llama.
    NuevoGrupo(Vec<String>),
    NombrarGrupo(Vec<String>),
    /// De qué avisa ese chat.
    Interes(String),
    /// Cómo son las notificaciones, y dos de sus ajustes.
    Avisos,
    Pausa,
    Horario,
    Respuestas,
    Destacados,
    Programados,
    Programado(i64),
    /// Elegir la hora de lo escrito o, con número, cambiársela a uno.
    Programar(Option<i64>),
    Dictado,
    /// Los renglones de una lista de ese mensaje.
    Lista { id: String, hoja: usize, boton: usize },
}

/// Lo que hace un renglón de la paleta.
#[derive(Clone, Debug)]
pub(super) enum Haz {
    Cosa(Cosa),
    Chat(String),
    /// Algo sobre un chat entero.
    Cambio(String, idkchat_motor::Cambio),
    Grupo(String, idkchat_motor::CambioGrupo),
    /// Elegir la foto nueva de un grupo.
    FotoGrupo(String),
    /// Quiénes quieren entrar a ese grupo.
    Solicitudes(String),
    /// Quién hace ahí los comandos con punto.
    Puntos(String),
    /// Una imagen para un chat: en la lista o detrás de sus mensajes.
    Elige(galeria::Para),
    /// Escribir su descripción.
    Describir(String),
    /// Otra página en el lugar de esta: Esc no pasa por aquí.
    Cambia(Pagina),
    /// Abrir el chat de alguien, venga como venga su identidad.
    ChatDe(String),
    Pagina(Pagina),
    Pregunta(Pregunta),
    /// Segundos que calla un grupo después de avisar.
    Pausa(u32),
    Horario(Option<(u16, u16)>),
    Orden(Orden),
    /// Escribir una respuesta rápida nueva o corregir esa.
    Respuesta(Option<String>),
    /// Ir a ese mensaje: (chat, identificador).
    IrA(String, String),
    Programar(Option<i64>, i64),
    Programado(i64, idkchat_motor::ConProgramado),
    /// Quitarlo de la lista y volver a escribirlo.
    Retoma(i64),
    /// Elegir el modelo, o si no el programa.
    Dictado(bool),
    SinDictado,
    Nada,
    /// Sobre el mensaje con ese identificador.
    Mensaje(String, Accion),
    VerFoto(String),
    Nombrar(String, String),
}

pub(super) struct Entrada {
    pub(super) titulo: String,
    pub(super) al_lado: String,
    pub(super) haz: Haz,
}

#[derive(Default)]
pub(super) struct Comandos {
    pub(super) buscar: String,
    pub(super) i: usize,
    pub(super) pagina: Pagina,
    /// Por dónde se llegó: Esc vuelve ahí.
    pub(super) atras: Vec<Pagina>,
    mira: bool,
}

#[derive(Default)]
pub(super) struct Teclado {
    pub(super) buscar: String,
    pub(super) i: usize,
    /// Esperando las teclas nuevas para esto.
    pub(super) espera: Option<Cosa>,
    nota: String,
    mira: bool,
}

/// Una pregunta antes de algo que no se deshace.
#[derive(Clone, Debug)]
pub(super) struct Pregunta {
    pub(super) titulo: String,
    pub(super) texto: String,
    pub(super) boton: &'static str,
    /// Sin orden: enviar lo que está escrito.
    pub(super) orden: Option<Orden>,
}

/// Ctrl+C no llega como tecla: el sistema lo entrega ya como «copiar».
fn pide_copia(ctx: &egui::Context) -> bool {
    ctx.input_mut(|i| {
        let hay = i.events.len();
        i.events.retain(|e| !matches!(e, egui::Event::Copy));
        i.events.len() < hay
    })
}

const RAPIDAS: [Key; 6] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6];
const FILA: f32 = 36.0;

/// ↑ ↓ Inicio Fin RePág AvPág sobre una lista de `n`. `fin`: si Inicio y Fin
/// también cuentan (en un cuadro de texto mueven el cursor).
pub(super) fn mueve(ctx: &egui::Context, i: usize, n: usize, fin: bool) -> Option<usize> {
    if n == 0 {
        return None;
    }
    let ult = n - 1;
    ctx.input_mut(|e| {
        let mut j = None;
        let mut va = |k: Key, f: &dyn Fn(usize) -> usize| {
            while e.consume_key(Modifiers::NONE, k) {
                j = Some(f(j.unwrap_or(i.min(ult))));
            }
        };
        va(Key::ArrowDown, &|x| (x + 1).min(ult));
        va(Key::ArrowUp, &|x| x.saturating_sub(1));
        va(Key::PageDown, &|x| (x + 8).min(ult));
        va(Key::PageUp, &|x| x.saturating_sub(8));
        if fin {
            va(Key::Home, &|_| 0);
            va(Key::End, &|_| ult);
        }
        j
    })
}

/// Cuánto hay que desplazar para que `[a, b]` quede a la vista.
pub(super) fn a_la_vista(off: f32, alto: f32, a: f32, b: f32) -> f32 {
    if a < off || b - a > alto {
        a
    } else if b > off + alto {
        b - alto
    } else {
        off
    }
}

/// El marco de lo elegido: grueso y separado, para que se vea sobre todo.
pub(super) fn marco(p: &egui::Painter, r: Rect, c: Color32) {
    p.rect_stroke(r, 6, Stroke::new(2.5, c), StrokeKind::Middle);
}

pub(super) fn coincide(t: &str, q: &str) -> bool {
    let t = sin_tildes(t);
    q.split_whitespace().all(|w| t.contains(w))
}

impl Comandos {
    pub(super) fn en(pagina: Pagina) -> Self {
        Comandos { pagina, ..Default::default() }
    }
}

impl Ventana {
    /// Hay algo encima que se queda con las teclas.
    pub(super) fn tapado(&self) -> bool {
        self.habia_menu || self.privacidad.is_some() || self.comandos.is_some() || self.teclado.is_some() || self.gusto.is_some() || self.galeria.is_some() || self.novedades.abierta || self.tutorial.is_some() || self.llave.formulario.is_some() || self.pregunta.is_some() || self.confirma_desvincular || self.reenvio.is_some() || self.visor.is_some() || self.mirando.is_some() || self.panel.is_some() || self.comunidad.is_some() || self.solicitudes.is_some() || self.hechura.is_some() || self.grabacion.is_some() || self.comodo.abierto() || self.atrasado().is_some()
    }

    pub(super) fn a_zona(&mut self, ctx: &egui::Context, z: Zona) {
        let z = if self.charla.jid.is_empty() { Zona::Lista } else { z };
        if z == Zona::Lista && self.angosta {
            // Solo cabe una de las dos: para ver la lista se sale del chat.
            let j = self.charla.jid.clone();
            self.cierra_chat();
            self.chat_elegido = Some(j).filter(|j| !j.is_empty()).or(self.chat_elegido.take());
        }
        self.zona = z;
        self.enfocar = z == Zona::Escribir;
        if z != Zona::Escribir {
            suelta_foco(ctx);
        }
        match z {
            Zona::Lista => {
                if !self.charla.jid.is_empty() {
                    self.chat_elegido = Some(self.charla.jid.clone());
                }
                self.lista_mira = true;
            }
            Zona::Mensajes => {
                let c = &mut self.charla;
                if c.elegido.as_ref().is_none_or(|e| !c.filas.iter().any(|f| f.m.id == *e)) {
                    c.elegido = c.a_la_vista().last().map(|i| c.filas[*i].m.id.clone());
                }
                c.mira = true;
            }
            Zona::Escribir => {}
        }
        ctx.request_repaint();
    }

    /// Antes de dibujar: atajos y movimiento por las zonas.
    pub(super) fn teclas(&mut self, ctx: &egui::Context) {
        let foco = ctx.memory(|m| m.focused());
        let redactor = egui::Id::unique("redactor");
        if foco == Some(redactor) {
            self.zona = Zona::Escribir;
        }
        if self.teclado.as_ref().is_some_and(|t| t.espera.is_some()) {
            return;
        }
        if self.mirando.is_some() {
            if let Some(c) = self.aj.atajos.pulsado(ctx, &[Grupo::Visor]) {
                self.pide_estado(c);
            }
            return;
        }
        if self.visor.is_some() {
            if let Some(c) = self.aj.atajos.pulsado(ctx, &[Grupo::Visor]).or_else(|| pide_copia(ctx).then_some(Cosa::VisorCopiar)) {
                self.pide_visor(c);
            }
            return;
        }
        // Con una ventanita encima, los atajos de siempre esperan. La paleta y
        // la ayuda sí se cierran con la misma tecla que las abre.
        if self.privacidad.is_some() || self.tutorial.is_some() || self.galeria.is_some() || self.novedades.abierta || self.solicitudes.is_some() || self.hechura.is_some() || self.pregunta.is_some() || self.llave.formulario.is_some() || self.confirma_desvincular || self.reenvio.is_some() || self.grabacion.is_some() || self.habia_menu || self.comodo.abierto() || self.atrasado().is_some() {
            return;
        }
        if let Some(c) = self.aj.atajos.pulsado(ctx, &Grupo::SIEMPRE) {
            self.pide(ctx, c);
            return;
        }
        if self.tapado() || foco.is_some() {
            return;
        }
        if self.zona == Zona::Mensajes && !self.charla.jid.is_empty() {
            self.teclas_mensajes(ctx);
        }
    }

    fn teclas_mensajes(&mut self, ctx: &egui::Context) {
        // En el orden en que se ven: las fotos de un álbum, una por una.
        let orden = self.charla.a_la_vista();
        let n = orden.len();
        let Some(i) = self.elegido() else {
            if n > 0 {
                self.a_zona(ctx, Zona::Mensajes);
            }
            return;
        };
        let k = orden.iter().position(|j| *j == i).unwrap_or(0);
        // Más abajo del último está el cuadro para escribir.
        if k + 1 == n && !self.charla.hay_despues && ctx.input_mut(|e| e.consume_key(Modifiers::NONE, Key::ArrowDown)) {
            self.a_zona(ctx, Zona::Escribir);
            return;
        }
        if let Some(j) = mueve(ctx, k, n, true) {
            self.charla.elegido = Some(self.charla.filas[orden[j]].m.id.clone());
            self.charla.mira = true;
            return;
        }
        let m = self.charla.filas[i].m.clone();
        if m.tipo != Tipo::Eliminado
            && let Some(k) = RAPIDAS.iter().position(|k| ctx.input_mut(|e| e.consume_key(Modifiers::NONE, *k)))
        {
            // La misma otra vez la quita, como en el teléfono.
            let e = burbuja::RAPIDAS[k];
            self.haz(ctx, i, Accion::Reaccionar(if m.mi_reaccion == e { String::new() } else { e.to_owned() }));
            return;
        }
        if let Some(c) = self.aj.atajos.pulsado(ctx, &[Grupo::Mensaje]).or_else(|| pide_copia(ctx).then_some(Cosa::Copiar)) {
            self.pide(ctx, c);
        }
    }

    /// En qué fila está el mensaje elegido.
    pub(super) fn elegido(&self) -> Option<usize> {
        let e = self.charla.elegido.as_ref()?;
        self.charla.filas.iter().position(|f| f.m.id == *e)
    }

    /// La acción de un atajo sobre ese mensaje, si ahora mismo se puede.
    fn accion_de(&self, m: &Mensaje, c: Cosa) -> Option<Accion> {
        let hay: Vec<Accion> = burbuja::opciones(m).into_iter().map(|o| o.1).collect();
        let si = |a: Accion| hay.contains(&a).then_some(a);
        match c {
            Cosa::Abrir => match m.tipo {
                Tipo::Voz | Tipo::Audio if m.archivo.is_some() => Some(Accion::Oir),
                t if t.tiene_archivo() => Some(burbuja::al_tocar(m)),
                // Si hay una sola cosa obvia, esa; si no, se enseñan todas.
                t if t != Tipo::Texto && m.extra != Extra::Nada => match &m.extra {
                    Extra::Lugar(l) => si(Accion::Enlace(l.enlace())),
                    Extra::Html => si(Accion::Html),
                    Extra::Rico(r) if r.pagina.is_some() => si(Accion::Html),
                    Extra::Rico(_) if m.extra.hojas().len() == 1 => si(Accion::VerHoja(0)),
                    Extra::Rico(_) => {
                        let mut e = crate::formato::enlaces(&m.texto);
                        if e.len() == 1 { e.pop().map(|e| Accion::Enlace(e.1)) } else { None }
                    }
                    Extra::UnaVez { .. } => si(Accion::AbrirUnaVez),
                    _ => None,
                },
                _ => {
                    let mut e = crate::formato::enlaces(&m.texto);
                    if e.len() == 1 { e.pop().map(|e| Accion::Enlace(e.1)) } else { None }
                }
            },
            Cosa::Responder => si(Accion::Responder),
            Cosa::Reaccionar => (m.tipo != Tipo::Eliminado).then_some(Accion::MasReacciones),
            Cosa::Editar => si(Accion::Editar),
            Cosa::Destacar => si(Accion::Destacar(!m.destacado)),
            Cosa::Transcribir => si(Accion::Transcribir),
            Cosa::Reenviar => si(Accion::Reenviar),
            // De una foto se copia la foto; su texto está en el menú.
            Cosa::Copiar => {
                let foto = hay.iter().find(|a| matches!(a, Accion::CopiarImagen(_)) && m.tipo.tiene_archivo());
                foto.or_else(|| hay.iter().find(|a| matches!(a, Accion::Copiar(_)))).cloned()
            }
            Cosa::Guardar => si(Accion::GuardarComo),
            Cosa::AbrirFuera => si(Accion::Abrir),
            Cosa::IrCita => m.cita.as_ref().map(|c| Accion::IrA(c.id.clone())),
            Cosa::Eliminar => si(Accion::Eliminar),
            Cosa::Velocidad => matches!(m.tipo, Tipo::Voz | Tipo::Audio).then_some(Accion::Velocidad),
            _ => None,
        }
    }

    /// Hace lo que pidió un atajo o la paleta.
    pub(super) fn pide(&mut self, ctx: &egui::Context, c: Cosa) {
        let abierto = !self.charla.jid.is_empty();
        if c != Cosa::Comandos {
            self.comandos = None;
        }
        if c != Cosa::Ayuda {
            self.teclado = None;
        }
        if c != Cosa::Comunidad {
            self.comunidad = None;
        }
        // Estos se ven mejor con el panel abierto.
        if !matches!(c, Cosa::Aspecto | Cosa::Tema | Cosa::Agrandar | Cosa::Achicar | Cosa::TamNormal | Cosa::Exportar | Cosa::Importar | Cosa::Temas | Cosa::DePantalla | Cosa::FondoChat | Cosa::Personaje | Cosa::Icono | Cosa::Musica) {
            self.cierra_gusto();
        }
        if c.grupo() == Grupo::Mensaje {
            let Some(i) = self.elegido() else { return };
            let m = self.charla.filas[i].m.clone();
            match (c, self.accion_de(&m, c)) {
                (Cosa::Atrasar | Cosa::Adelantar, _) if matches!(&m.extra, Extra::Botones(b) if b.hojas.len() > 1) => {
                    let Extra::Botones(b) = &m.extra else { return };
                    let h = self.charla.filas[i].hoja;
                    self.haz(ctx, i, Accion::Hoja(if c == Cosa::Atrasar { h.saturating_sub(1) } else { (h + 1).min(b.hojas.len() - 1) }));
                }
                (Cosa::Atrasar | Cosa::Adelantar, _) => {
                    let clave = format!("{}|{}", m.chat, m.id);
                    let d = if c == Cosa::Atrasar { -5.0 } else { 5.0 };
                    let r = self.audio.as_mut().filter(|a| a.clave == clave).map(|a| a.salta((a.posicion() + d).clamp(0.0, a.dura)));
                    self.avisa_error(r);
                }
                (_, Some(a)) => self.haz(ctx, i, a),
                (Cosa::Acciones | Cosa::Abrir, None) => self.comandos = Some(Comandos::en(Pagina::Mensaje)),
                (_, None) => self.avisa(format!("Con este mensaje no se puede: {}", c.nombre().to_lowercase())),
            }
            return;
        }
        if c.grupo() == Grupo::Escribir
            && let Some(m) = self.no_se_escribe()
        {
            return self.avisa(m);
        }
        // Lo que se abre encima se cierra al pedir otra cosa.
        if !matches!(c, Cosa::Emojis | Cosa::Stickers) {
            self.panel = None;
        }
        match c {
            Cosa::Comandos => self.comandos = if self.comandos.is_some() { None } else { Some(Comandos::default()) },
            Cosa::Ayuda => {
                self.comandos = None;
                self.teclado = if self.teclado.is_some() { None } else { Some(Teclado::default()) };
            }
            Cosa::Actualizar => self.ve_novedades(ctx),
            Cosa::Tutorial => (self.tutorial, self.tutorial_foco) = (Some(0), None),
            Cosa::Zona | Cosa::ZonaAtras => {
                let z = match (self.zona, c == Cosa::Zona) {
                    (Zona::Lista, true) | (Zona::Escribir, false) => Zona::Mensajes,
                    (Zona::Mensajes, true) | (Zona::Lista, false) => Zona::Escribir,
                    _ => Zona::Lista,
                };
                self.a_zona(ctx, z);
            }
            Cosa::IrLista => self.a_zona(ctx, Zona::Lista),
            Cosa::IrMensajes => self.a_zona(ctx, Zona::Mensajes),
            Cosa::IrEscribir => self.a_zona(ctx, Zona::Escribir),
            Cosa::Tema => {
                let m = self.aj.siguiente_modo();
                self.cambia_modo(ctx, m);
            }
            Cosa::Temas => self.abre_gusto(),
            Cosa::Personaje => self.abre_gusto_en(Seccion::Bienvenida, false),
            Cosa::Icono => self.abre_gusto_en(Seccion::Mas, false),
            Cosa::Galeria => {
                self.abre_gusto_en(Seccion::Fondos, false);
                self.abre_galeria(ctx, galeria::Para::Fondo, false);
            }
            Cosa::Musica => self.alterna_musica(),
            Cosa::DePantalla => {
                self.abre_gusto_en(Seccion::Tema, false);
                if let Some(g) = &mut self.gusto {
                    g.abre = Some(Bloque::Imagen);
                }
                self.colores_de_pantalla(ctx);
            }
            Cosa::Aspecto if self.gusto.is_some() => {
                self.cierra_gusto();
                suelta_foco(ctx);
                self.enfocar = self.zona == Zona::Escribir && abierto;
            }
            Cosa::Aspecto => self.abre_gusto(),
            Cosa::Agrandar => self.agranda(ctx, 1),
            Cosa::Achicar => self.agranda(ctx, -1),
            Cosa::TamNormal => self.agranda(ctx, 0),
            Cosa::Exportar => self.exporta(ctx),
            Cosa::Importar => self.importa(ctx),
            Cosa::Avisar => {
                self.aj.avisar = !self.aj.avisar;
                self.guarda_ajustes();
                self.avisa(if self.aj.avisar { "Notificaciones activadas" } else { "Notificaciones apagadas" });
            }
            Cosa::SegundoPlano => {
                self.aj.segundo_plano = !self.aj.segundo_plano;
                self.guarda_ajustes();
                self.avisa(if self.aj.segundo_plano { "Al cerrar la ventana seguirá recibiendo mensajes" } else { "Al cerrar la ventana se cerrará del todo" });
            }
            Cosa::UnaVez => {
                self.aj.una_vez = !self.aj.una_vez;
                self.guarda_ajustes();
                self.motor.manda(Orden::ComoAndroid(self.aj.una_vez));
                self.avisa(if self.aj.una_vez { "Lo de una sola vista que llegue desde ahora se abre aquí" } else { "Lo de una sola vista se verá solo en tu teléfono" });
            }
            Cosa::InicioSolo => {
                let si = !crate::instancia::inicia_solo().unwrap_or(false);
                match crate::instancia::pon_inicio(si) {
                    Ok(()) => self.avisa(if si { "Se abrirá solo, sin ventana, al iniciar sesión" } else { "Ya no se abrirá solo" }),
                    Err(e) => self.avisa(format!("No se pudo cambiar: {e}")),
                }
            }
            Cosa::Enlaces => {
                let si = !crate::enlaces::abre_aqui().unwrap_or(false);
                match crate::enlaces::pon(Some(si)) {
                    // Windows no deja que una app se elija sola si ya había otra.
                    Ok(()) if si && crate::enlaces::abre_aqui() == Some(false) => {
                        self.avisa("Elige IDKChat para los enlaces de WhatsApp en la ventana que se abrió");
                        abre_pagina_web("ms-settings:defaultapps?registeredAppUser=IDKChat".as_ref());
                    }
                    Ok(()) => self.avisa(if si { "Los enlaces de WhatsApp se abren en IDKChat" } else { "Los enlaces de WhatsApp ya no se abren aquí" }),
                    Err(e) => self.avisa(format!("No se pudo cambiar: {e}")),
                }
            }
            Cosa::CerrarVentana => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Cosa::Salir => self.sal(ctx),
            Cosa::Desvincular => self.confirma_desvincular = true,
            Cosa::BuscarChats => {
                if self.angosta {
                    self.cierra_chat();
                }
                self.enfocar = false;
                self.zona = Zona::Lista;
                self.enfocar_buscar = true;
            }
            Cosa::SiguienteChat | Cosa::AnteriorChat => {
                let v = self.visibles();
                if v.is_empty() {
                    return;
                }
                let d = if c == Cosa::SiguienteChat { 1 } else { -1 };
                let i = v.iter().position(|i| self.chats[*i].jid == self.charla.jid).map(|p| p as i32 + d).unwrap_or(0).clamp(0, v.len() as i32 - 1);
                let j = self.chats[v[i as usize]].jid.clone();
                self.abre_chat(&j);
                self.chat_elegido = Some(j);
                self.lista_mira = true;
            }
            Cosa::SinLeer => {
                let n = self.chats.len();
                let de = self.chats.iter().position(|x| x.jid == self.charla.jid).map(|i| i + 1).unwrap_or(0);
                match (0..n).map(|k| &self.chats[(de + k) % n]).find(|x| (x.sin_leer > 0 || x.marcado) && !x.archivado && x.jid != self.charla.jid).map(|x| x.jid.clone()) {
                    Some(j) => {
                        self.abre_chat(&j);
                        self.chat_elegido = Some(j);
                        self.lista_mira = true;
                    }
                    None => self.avisa("No hay más chats sin leer"),
                }
            }
            Cosa::VerTodos | Cosa::VerSinLeer | Cosa::VerGrupos | Cosa::VerArchivados | Cosa::VerEstados => {
                self.filtro = match c {
                    Cosa::VerSinLeer => Filtro::SinLeer,
                    Cosa::VerGrupos => Filtro::Grupos,
                    Cosa::VerArchivados => Filtro::Archivados,
                    Cosa::VerEstados => Filtro::Estados,
                    _ => Filtro::Todos,
                };
                self.buscar.clear();
                self.a_zona(ctx, Zona::Lista);
            }
            Cosa::Muestra => {
                self.aj.muestra = self.aj.muestra.siguiente();
                self.guarda_ajustes();
                self.avisa(format!("Las notificaciones enseñan {}", self.aj.muestra.dicho()));
            }
            Cosa::Bloquear => self.bloquea(),
            Cosa::Clave => self.llave.formulario = Some(crate::puerta::Formulario::nuevo(&self.cerrojo)),
            Cosa::Avisos => self.abre_pagina(Pagina::Avisos),
            Cosa::Privacidad => self.abre_privacidad(),
            Cosa::NuevoGrupo => self.abre_pagina(Pagina::NuevoGrupo(vec![])),
            Cosa::Respuestas => self.abre_pagina(Pagina::Respuestas),
            Cosa::Destacados => self.abre_pagina(Pagina::Destacados),
            Cosa::Programados => self.abre_pagina(Pagina::Programados),
            Cosa::Dictado => self.abre_pagina(Pagina::Dictado),
            Cosa::Callar => {
                if !self.aj.avisar {
                    return self.avisa("Las notificaciones ya están apagadas");
                }
                self.aj.calla();
                self.avisa(self.aj.callado().map_or("Las notificaciones vuelven a avisar".into(), |h| format!("Callado hasta las {h}. Al terminar verás un solo resumen")));
            }
            Cosa::OpcionesChat => match self.chat_en_mano() {
                Some(j) => self.comandos = Some(Comandos::en(Pagina::Chat(j))),
                None => self.avisa("Elige un chat primero"),
            },
            Cosa::InfoGrupo => match self.chat_en_mano().filter(|j| j.ends_with("@g.us")) {
                Some(j) => self.abre_pagina(Pagina::Grupo(j)),
                None => self.avisa("Elige un grupo primero"),
            },
            Cosa::Comunidad => match self.chat_en_mano() {
                Some(j) => self.alterna_comunidad(ctx, &j),
                None => self.avisa("Elige un grupo primero"),
            },
            _ if !abierto => self.avisa("Abre un chat primero"),
            Cosa::FondoChat => self.elige_para(ctx, galeria::Para::FondoDe(self.charla.jid.clone())),
            Cosa::BuscarAqui => self.en_chat = Some(EnChat::nueva()),
            Cosa::AlFinal => {
                self.charla.elegido = self.charla.a_la_vista().last().map(|i| self.charla.filas[*i].m.id.clone());
                self.al_final();
            }
            Cosa::FotoChat => {
                let j = self.charla.jid.clone();
                if self.fotos.contains_key(&j) { self.pide_foto_grande(j) } else { self.avisa("Este chat no tiene foto") }
            }
            Cosa::PedirViejos => {
                self.charla.al_fondo = true;
                self.motor.manda(Orden::PedirAlTelefono { chat: self.charla.jid.clone() });
            }
            Cosa::CerrarChat => {
                let j = self.charla.jid.clone();
                self.cierra_chat();
                self.chat_elegido = Some(j);
                self.a_zona(ctx, Zona::Lista);
            }
            Cosa::Adjuntar => self.elige_archivos(ctx),
            Cosa::Comprimir => self.comprime_todo(),
            Cosa::Emojis | Cosa::Stickers => {
                use crate::paneles::Pestana;
                let p = if c == Cosa::Emojis { Pestana::Emojis } else { Pestana::Stickers };
                if self.panel.is_some() && self.selector.pestana == p {
                    self.panel = None;
                    self.enfocar = true;
                } else {
                    self.selector.abre(p);
                    self.panel = Some(Panel::escribir());
                }
            }
            Cosa::Programar => self.pide_programar(),
            Cosa::EnviarUnaVez => self.envia_una_vez(),
            Cosa::Grabar => self.graba(ctx),
            _ => {}
        }
    }

    fn pide_visor(&mut self, c: Cosa) {
        let Some(v) = &mut self.visor else { return };
        match c {
            Cosa::VisorCopiar => v.pide.copiar = true,
            Cosa::VisorGuardar => v.pide.guardar = true,
            Cosa::VisorFuera => v.pide.abrir = true,
            Cosa::VisorPausa => v.pausa(),
            Cosa::VisorAtras => v.salta(-5.0),
            Cosa::VisorAdelante => v.salta(5.0),
            Cosa::VisorAcercar => v.acerca(1.3),
            Cosa::VisorAlejar => v.acerca(1.0 / 1.3),
            _ => {}
        }
    }

    // ── Paleta de comandos ───────────────────────────────────────────────
    /// Lo que se puede hacer con el mensaje elegido.
    fn entradas_mensaje(&self) -> Vec<Entrada> {
        let Some(m) = self.elegido().map(|i| &self.charla.filas[i].m) else { return vec![] };
        let mut v: Vec<Entrada> = vec![];
        let de_atajo: Vec<(Cosa, Accion)> = Cosa::TODAS.iter().filter(|c| c.grupo() == Grupo::Mensaje).filter_map(|c| Some((*c, self.accion_de(m, *c)?))).collect();
        let mut pon = |titulo: String, a: Accion| {
            let al_lado = de_atajo.iter().find(|x| x.1 == a).map(|x| self.aj.atajos.visto(x.0)).unwrap_or_default();
            v.push(Entrada { titulo, al_lado, haz: Haz::Mensaje(m.id.clone(), a) });
        };
        if let Some((_, a)) = de_atajo.iter().find(|x| x.0 == Cosa::Abrir) {
            let t = match a {
                Accion::Ver => "Ver en grande",
                Accion::Oir if m.suena() => "Oír o callar",
                Accion::Oir => "Oír o pausar",
                Accion::Descargar => "Descargar",
                Accion::Enlace(_) if matches!(m.extra, Extra::Lugar(_)) => "Ver en el mapa",
                Accion::Enlace(_) => "Abrir el enlace",
                Accion::Html => "Abrir la página, aislada",
                Accion::AbrirUnaVez => "Abrir, solo una vez",
                _ => "Abrir",
            };
            pon(t.into(), a.clone());
        }
        for (t, a) in burbuja::opciones(m) {
            if de_atajo.iter().any(|x| x.0 == Cosa::Abrir && x.1 == a) {
                continue;
            }
            let reacciona = a == Accion::Responder;
            pon(t, a);
            if reacciona {
                pon("Reaccionar".into(), Accion::MasReacciones);
            }
        }
        for (_, u) in crate::formato::enlaces(&m.texto) {
            if !de_atajo.iter().any(|x| x.1 == Accion::Enlace(u.clone())) {
                pon(format!("Abrir {u}"), Accion::Enlace(u));
            }
        }
        if let Some(c) = &m.cita {
            pon("Ir al mensaje citado".into(), Accion::IrA(c.id.clone()));
        }
        if matches!(m.tipo, Tipo::Voz | Tipo::Audio) {
            pon("Cambiar la velocidad del audio".into(), Accion::Velocidad);
        }
        if !m.mio && self.charla.jid.ends_with("@g.us") {
            let n = Nombres(&self.nombres).de(&m.autor);
            let mut p = |titulo: String, haz: Haz| v.push(Entrada { titulo, al_lado: String::new(), haz });
            p(format!("Nombrar a {n}"), Haz::Nombrar(m.autor.clone(), n.clone()));
            p(format!("Escribirle a {n}"), Haz::ChatDe(m.autor.clone()));
            p(format!("Ver la foto de {n}"), Haz::VerFoto(m.autor.clone()));
        }
        // Lo mismo con cada quien que nombra, que con el ratón es tocarlo.
        for q in m.nombra.iter().filter(|q| !q.yo && q.jid != m.autor) {
            let n = Nombres(&self.nombres).llama(q);
            let mut p = |titulo: String, haz: Haz| v.push(Entrada { titulo, al_lado: String::new(), haz });
            p(format!("Escribirle a {n}"), Haz::ChatDe(q.jid.clone()));
            p(format!("Ver la foto de {n}"), Haz::VerFoto(q.jid.clone()));
            p(format!("Nombrar a {n}"), Haz::Nombrar(q.jid.clone(), n));
        }
        v
    }

    pub(super) fn entradas(&self, p: &Comandos) -> Vec<Entrada> {
        let q = sin_tildes(p.buscar.trim());
        if let Some(mut v) = self.entradas_pagina(p) {
            if !matches!(p.pagina, Pagina::Renombrar(_) | Pagina::NombrarGrupo(_) | Pagina::Horario | Pagina::Programar(_)) {
                v.retain(|e| coincide(&e.titulo, &q));
            }
            return v;
        }
        let mensaje = p.pagina == Pagina::Mensaje;
        let mut v = if mensaje || (self.zona == Zona::Mensajes && self.charla.elegido.is_some()) { self.entradas_mensaje() } else { vec![] };
        if !mensaje {
            let abierto = !self.charla.jid.is_empty();
            for c in Cosa::TODAS {
                let chat = matches!(c, Cosa::BuscarAqui | Cosa::AlFinal | Cosa::FotoChat | Cosa::PedirViejos | Cosa::FondoChat | Cosa::CerrarChat) || c.grupo() == Grupo::Escribir;
                if !c.grupo().eq(&Grupo::Mensaje) && c.grupo() != Grupo::Visor && *c != Cosa::Comandos && (abierto || !chat) {
                    let sino = |si: bool| Some(if si { "sí" } else { "no" });
                    let si = match c {
                        Cosa::Avisar => sino(self.aj.avisar),
                        Cosa::Musica => self.aj.musica.ruta.is_some().then_some(if self.aj.musica.si { "sí" } else { "no" }),
                        Cosa::Muestra => Some(self.aj.muestra.dicho()),
                        Cosa::Clave => sino(self.cerrojo.puesto()),
                        Cosa::Callar => sino(self.aj.callado().is_some()),
                        Cosa::SegundoPlano if !crate::fondo::SE_PUEDE => continue,
                        Cosa::SegundoPlano => sino(self.aj.segundo_plano),
                        Cosa::UnaVez => sino(self.aj.una_vez),
                        Cosa::Enlaces => match crate::enlaces::abre_aqui() {
                            None => continue,
                            Some(x) => sino(x),
                        },
                        Cosa::InicioSolo => match crate::instancia::inicia_solo() {
                            None => continue,
                            Some(x) => sino(x),
                        },
                        _ => None,
                    };
                    let teclas = self.aj.atajos.visto(*c);
                    let al_lado = match si {
                        Some(si) if teclas.is_empty() => si.into(),
                        Some(si) => format!("{si}   {teclas}"),
                        None => teclas,
                    };
                    v.push(Entrada { titulo: c.nombre().into(), al_lado, haz: Haz::Cosa(*c) });
                }
            }
        }
        if let Some(j) = self.chat_en_mano().filter(|_| !mensaje) {
            v.extend(self.entradas_chat(&j));
        }
        v.retain(|e| coincide(&e.titulo, &q));
        // Lo que empieza por lo escrito va primero.
        v.sort_by_key(|e| !sin_tildes(&e.titulo).starts_with(&q));
        if !mensaje && !q.is_empty() {
            let chats = self.chats.iter().map(|c| (c.jid.clone(), c.nombre.clone(), if c.grupo { "Grupo" } else { "Chat" }));
            let gente = self.contactos.iter().filter(|x| !self.chats.iter().any(|c| c.jid == x.0)).map(|x| (x.0.clone(), x.1.clone(), "Contacto"));
            let c: Vec<Entrada> = chats.chain(gente).filter(|x| coincide(&x.1, &q)).take(20).map(|(j, titulo, t)| Entrada { titulo, al_lado: t.into(), haz: Haz::Chat(j) }).collect();
            // Un nombre que empieza igual suele ser lo que se busca.
            let antes = c.first().is_some_and(|e| sin_tildes(&e.titulo).starts_with(&q)) && !v.first().is_some_and(|e| sin_tildes(&e.titulo).starts_with(&q));
            if antes {
                v.splice(0..0, c);
            } else {
                v.extend(c);
            }
        }
        v
    }

    pub(super) fn pinta_comandos(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.comandos.take() else { return };
        let pal = self.pal();
        let v = self.entradas(&p);
        let pista = self.pista(&p.pagina);
        if let Some(i) = mueve(ctx, p.i, v.len(), false) {
            p.i = i;
            p.mira = true;
        }
        p.i = p.i.min(v.len().saturating_sub(1));
        let mut hace = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)).then_some(p.i);
        let r = crate::suave::ventanita(ctx, egui::Id::unique("comandos"), 14, |ui| {
            ui.set_width(480.0f32.min(ctx.content_rect().width() - 60.0));
            self.cabeza(ui, &p.pagina);
            let e = ui.add(egui::TextEdit::singleline(&mut p.buscar).hint_text(egui::RichText::new(pista).color(pal.tenue)).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 8)));
            e.request_focus();
            if e.changed() {
                (p.i, p.mira) = (0, true);
            }
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            if v.is_empty() {
                ui.add_space(20.0);
                let t = match &p.pagina {
                    q if Self::vacia_comoda(q, !p.buscar.trim().is_empty()).is_some() => Self::vacia_comoda(q, !p.buscar.trim().is_empty()).unwrap_or_default(),
                    Pagina::Renombrar(_) => "Escribe el nombre nuevo",
                    Pagina::NombrarGrupo(_) => "Escribe cómo se va a llamar",
                    Pagina::Horario => "No se entiende. Prueba con «22:30 a 7»",
                    _ => "Nada con ese nombre",
                };
                ui.vertical_centered(|ui| ui.label(egui::RichText::new(t).color(pal.tenue)));
                ui.add_space(20.0);
            }
            let alto = (FILA * 10.0).min(ctx.content_rect().height() - if matches!(p.pagina, Pagina::Grupo(_)) { 270.0 } else { 160.0 }).min(FILA * v.len() as f32);
            renglones(ui, "comandos", alto, v.len(), p.i, std::mem::take(&mut p.mira), |ui, i, r| {
                let e = &v[i];
                let (fondo, tinta, tenue) = if i == p.i { (pal.realce, pal.sobre_realce, pal.sobre_realce) } else { (Color32::TRANSPARENT, pal.texto, pal.tenue) };
                ui.painter().rect_filled(r, 4, fondo);
                let a = ui.painter().text(r.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, &e.al_lado, tema::normal(12.0), tenue);
                ui.painter().with_clip_rect(r.with_max_x(a.left() - 8.0)).text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, &e.titulo, tema::normal(14.0), tinta);
                if ui.interact(r, ui.scope_id().with(("comando", i)), Sense::click()).clicked() {
                    hace = Some(i);
                }
            });
        });
        // Una sola vez: preguntarlo se queda con el Esc.
        let cierra = r.should_close();
        if let Some(e) = hace.and_then(|i| v.into_iter().nth(i)) {
            match e.haz {
                Haz::Pagina(a) => {
                    p.atras.push(std::mem::replace(&mut p.pagina, a));
                    self.va_a_pagina(p);
                }
                Haz::Cambia(a) => {
                    p.pagina = a;
                    self.va_a_pagina(p);
                }
                Haz::Nada => self.comandos = Some(p),
                h => {
                    suelta_foco(ctx);
                    // Los ajustes de los avisos se cambian sin salir de ahí.
                    let sigue = p.pagina == Pagina::Avisos && matches!(h, Haz::Cosa(_));
                    self.haz_entrada(ctx, h);
                    if sigue {
                        self.comandos = Some(p);
                    }
                }
            }
        } else if cierra && !r.backdrop_response.clicked() && !p.atras.is_empty() {
            p.pagina = p.atras.pop().expect("se acaba de mirar");
            self.va_a_pagina(p);
        } else if cierra {
            suelta_foco(ctx);
            self.enfocar = self.zona == Zona::Escribir;
        } else {
            self.comandos = Some(p);
        }
    }

    pub(super) fn haz_entrada(&mut self, ctx: &egui::Context, h: Haz) {
        match h {
            Haz::Cosa(c) => {
                if self.zona == Zona::Escribir {
                    self.enfocar = true;
                }
                self.pide(ctx, c);
            }
            Haz::Chat(j) => {
                self.abre_chat(&j);
                self.chat_elegido = Some(j);
                self.lista_mira = true;
            }
            Haz::Mensaje(id, a) => {
                if let Some(i) = self.charla.filas.iter().position(|f| f.m.id == id) {
                    self.haz(ctx, i, a);
                }
            }
            Haz::Elige(p) => self.elige_para(ctx, p),
            Haz::VerFoto(j) => self.pide_foto_grande(j),
            Haz::Nombrar(j, n) => self.nombra(ctx, &j, &n),
            Haz::Cambio(chat, cambio) => {
                self.enfocar = self.zona == Zona::Escribir;
                self.cambia_chat(chat, cambio);
            }
            Haz::Grupo(chat, cambio) => {
                use idkchat_motor::CambioGrupo as G;
                // De vuelta a donde se verá lo que cambió.
                let donde = match cambio {
                    G::SoloAdmins(_) | G::Cerrado(_) | G::TodosAgregan(_) | G::Aprobar(_) | G::Temporal(_) => Pagina::AjustesGrupo(chat.clone()),
                    _ => Pagina::Grupo(chat.clone()),
                };
                let mut c = Comandos::en(donde);
                if !matches!(c.pagina, Pagina::Grupo(_)) {
                    c.atras.push(Pagina::Grupo(chat.clone()));
                }
                self.comandos = Some(c);
                self.motor.manda(Orden::CambiaGrupo { chat, cambio });
            }
            Haz::Describir(chat) => {
                let texto = self.grupos.get(&chat).map(|g| g.descripcion.clone()).unwrap_or_default();
                self.comodo.descripcion = Some(super::comodo::Descripcion { chat, texto, nueva: true });
            }
            Haz::Cambia(p) => self.abre_pagina(p),
            Haz::FotoGrupo(chat) => self.elige_foto(ctx, chat),
            Haz::Solicitudes(chat) => self.abre_solicitudes(chat),
            Haz::Puntos(chat) => self.alterna_puntos(chat),
            Haz::ChatDe(jid) => self.motor.manda(Orden::ChatDe { jid }),
            Haz::Pagina(p) => self.abre_pagina(p),
            Haz::Pregunta(p) => self.pregunta = Some(p),
            Haz::Pausa(s) => {
                self.aj.pausa = s;
                self.guarda_ajustes();
                self.abre_pagina(Pagina::Avisos);
            }
            Haz::Horario(h) => {
                self.aj.horario = h;
                self.guarda_ajustes();
                self.abre_pagina(Pagina::Avisos);
            }
            Haz::Orden(o) => {
                self.enfocar = self.zona == Zona::Escribir;
                self.motor.manda(o);
            }
            Haz::Nada => {}
            h => self.haz_comodo(ctx, h),
        }
    }

    // ── Ayuda y atajos ───────────────────────────────────────────────────
    pub(super) fn pinta_teclado(&mut self, ctx: &egui::Context) {
        let Some(mut t) = self.teclado.take() else { return };
        let pal = self.pal();
        // Las teclas nuevas se leen antes de que nadie más las use.
        let mut cierra = false;
        if let Some(c) = t.espera {
            let k = ctx.input_mut(|i| {
                let n = i.events.iter().position(|e| matches!(e, egui::Event::Key { key, pressed: true, .. } if !solo_acompana(*key)))?;
                let egui::Event::Key { key, modifiers, .. } = i.events.remove(n) else { return None };
                i.events.retain(|e| !matches!(e, egui::Event::Text(_)));
                Some(Combo::de(modifiers, key))
            });
            match k {
                Some(k) if k.tecla == Key::Escape => {
                    t.espera = None;
                    t.nota = "Se quedó como estaba".into();
                }
                Some(k) => {
                    match self.aj.atajos.pon(c, k) {
                        Ok(otra) => {
                            t.espera = None;
                            t.nota = match otra {
                                Some(o) => format!("{} ahora es «{}». «{}» se quedó sin teclas.", k.visto(), c.nombre(), o.nombre()),
                                None => format!("{} ahora es «{}»", k.visto(), c.nombre()),
                            };
                            self.guarda_ajustes();
                        }
                        Err(e) => t.nota = format!("{}: {e}", k.visto()),
                    }
                }
                None if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)))) => t.nota = "Esas teclas son para copiar y pegar".into(),
                None => {}
            }
        }
        enum Renglon {
            Titulo(&'static str),
            Cosa(Cosa),
            Fija(&'static str, &'static str),
        }
        let q = sin_tildes(t.buscar.trim());
        let mut v = vec![];
        for g in Grupo::TODOS {
            let c: Vec<_> = Cosa::TODAS.iter().filter(|c| c.grupo() == g && coincide(&format!("{} {}", c.nombre(), self.aj.atajos.visto(**c)), &q)).map(|c| Renglon::Cosa(*c)).collect();
            if !c.is_empty() {
                v.push(Renglon::Titulo(g.nombre()));
                v.extend(c);
            }
        }
        let f: Vec<_> = FIJAS.iter().filter(|f| coincide(&format!("{} {}", f.0, f.1), &q)).map(|f| Renglon::Fija(f.0, f.1)).collect();
        if !f.is_empty() {
            v.push(Renglon::Titulo("Siempre iguales"));
            v.extend(f);
        }
        let mut mira = std::mem::take(&mut t.mira);
        if t.espera.is_none()
            && let Some(i) = mueve(ctx, t.i, v.len(), false)
        {
            // Los títulos no se eligen: se pasa de largo.
            let baja = i >= t.i;
            t.i = i;
            if matches!(v[t.i], Renglon::Titulo(_)) {
                t.i = if baja || t.i == 0 { (t.i + 1).min(v.len() - 1) } else { t.i - 1 };
            }
            mira = true;
        }
        t.i = t.i.min(v.len().saturating_sub(1));
        if matches!(v.get(t.i), Some(Renglon::Titulo(_))) {
            t.i += 1;
        }
        let actual = match v.get(t.i) {
            Some(Renglon::Cosa(c)) => Some(*c),
            _ => None,
        };
        if t.espera.is_none() && actual.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            t.espera = actual;
            t.nota.clear();
        }
        let borra = t.espera.is_none() && ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Delete));
        if let Some(c) = actual.filter(|_| borra) {
            self.aj.atajos.quita(c);
            self.guarda_ajustes();
            t.nota = format!("«{}» se quedó sin teclas", c.nombre());
        }
        let espera = t.espera;
        let r = crate::suave::ventanita(ctx, egui::Id::unique("teclado"), 20, |ui| {
            let pantalla = ctx.content_rect();
            ui.set_width(600.0f32.min(pantalla.width() - 60.0));
            ui.label(egui::RichText::new("Todo con el teclado").font(tema::titulo(22.0)));
            ui.label(egui::RichText::new("Enter cambia las teclas de lo elegido, Mayús+Supr las quita.").color(pal.tenue));
            ui.add_space(4.0);
            let e = ui.add_enabled(espera.is_none(), egui::TextEdit::singleline(&mut t.buscar).hint_text(egui::RichText::new("Buscar").color(pal.tenue)).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
            if espera.is_none() && ctx.memory(|m| m.focused().is_none()) {
                e.request_focus();
            }
            if e.changed() {
                (t.i, mira) = (0, true);
            }
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let alto = (pantalla.height() - 250.0).clamp(120.0, 440.0);
                renglones(ui, "atajos", alto, v.len(), t.i, mira, |ui, i, r| {
                    let (c, nombre, teclas) = match &v[i] {
                        Renglon::Titulo(n) => {
                            ui.painter().text(r.left_bottom() + vec2(4.0, -6.0), Align2::LEFT_BOTTOM, n, tema::fuerte(12.5), pal.tenue);
                            return;
                        }
                        Renglon::Cosa(c) if espera == Some(*c) => (Some(*c), c.nombre(), "Pulsa las teclas nuevas…".to_owned()),
                        Renglon::Cosa(c) => (Some(*c), c.nombre(), self.aj.atajos.visto(*c)),
                        Renglon::Fija(k, n) => (None, *n, (*k).to_owned()),
                    };
                    let (fondo, tinta) = if i == t.i { (pal.realce, pal.sobre_realce) } else { (Color32::TRANSPARENT, pal.texto) };
                    ui.painter().rect_filled(r, 4, fondo);
                    ui.painter().text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, nombre, tema::normal(14.0), tinta);
                    let suyo = c.is_some_and(|c| self.aj.atajos.cambiado(c));
                    ui.painter().text(r.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, if teclas.is_empty() { "sin teclas" } else { &teclas }, if suyo || espera.is_some() && espera == c { tema::fuerte(13.0) } else { tema::normal(13.0) }, tinta);
                    if c.is_some() && ui.interact(r, ui.scope_id().with(("atajo", i)), Sense::click()).clicked() {
                        (t.i, t.espera) = (i, c);
                        t.nota.clear();
                    }
                });
            });
            ui.add_space(6.0);
            ui.label(egui::RichText::new(if t.nota.is_empty() { " " } else { &t.nota }).color(pal.tenue));
            ui.horizontal(|ui| {
                if ui.button("Dejar los de fábrica").clicked() {
                    self.aj.atajos.restaura();
                    self.guarda_ajustes();
                    t.nota = "Atajos como venían".into();
                }
                cierra |= ui.button("Cerrar").clicked();
            });
        });
        // Esc mientras se esperan teclas solo cancela eso.
        if cierra || (espera.is_none() && t.espera.is_none() && r.should_close()) {
            suelta_foco(ctx);
            self.enfocar = self.zona == Zona::Escribir;
            return;
        }
        if t.espera.is_some() {
            suelta_foco(ctx);
        }
        self.teclado = Some(t);
    }

    // ── Preguntar antes ──────────────────────────────────────────────────
    pub(super) fn pinta_pregunta(&mut self, ctx: &egui::Context) {
        let Some(p) = self.pregunta.take() else { return };
        let (mut si, mut no) = (false, false);
        let r = crate::suave::ventanita(ctx, egui::Id::unique("pregunta"), 22, |ui| {
            ui.set_width(330.0);
            ui.label(egui::RichText::new(&p.titulo).font(tema::titulo(20.0)));
            ui.add_space(4.0);
            ui.label(&p.texto);
            ui.add_space(12.0);
            (si, no) = botones(ui, p.boton);
        });
        if si {
            match p.orden {
                Some(o) => self.motor.manda(o),
                None => {
                    self.seguro = true;
                    self.envia();
                    self.seguro = false;
                }
            }
        } else if !no && !r.should_close() {
            self.pregunta = Some(p);
            return;
        }
        suelta_foco(ctx);
        // Con el panel de la comunidad abierto, las teclas siguen siendo suyas.
        self.enfocar = self.zona == Zona::Escribir && !self.charla.jid.is_empty() && self.comunidad.is_none();
    }

    // ── Foco siempre visible ─────────────────────────────────────────────
    /// Rodea el botón que tiene el foco. Los cuadros de texto y las zonas ya
    /// muestran el suyo.
    pub(super) fn pinta_foco(&mut self, ctx: &egui::Context) {
        let foco = ctx.memory(|m| m.focused());
        self.foco_antes = foco;
        let Some(id) = foco.filter(|f| *f != egui::Id::unique("redactor") && Some(*f) != self.id_buscar) else { return };
        let Some(r) = ctx.read_response(id) else { return };
        let c = if self.visor.is_some() || self.mirando.is_some() { Color32::WHITE } else { self.pal().texto };
        marco(&ctx.layer_painter(r.layer_id).with_clip_rect(ctx.content_rect()), r.rect.expand(3.0), c);
    }
}

/// El par de siempre, con el foco puesto en «Cancelar» para que un Enter de
/// más no haga nada. Devuelve (aceptar, cancelar).
pub(super) fn botones(ui: &mut Ui, aceptar: &str) -> (bool, bool) {
    ui.horizontal(|ui| {
        let a = ui.button(aceptar);
        let c = ui.button("Cancelar");
        if ui.memory(|m| m.focused().is_none_or(|f| f != a.id && f != c.id)) {
            c.request_focus();
        }
        (a.clicked(), c.clicked())
    })
    .inner
}

pub(super) fn suelta_foco(ctx: &egui::Context) {
    ctx.memory_mut(|m| {
        if let Some(f) = m.focused() {
            m.surrender_focus(f);
        }
    });
}

/// Teclas que solo acompañan a otra.
fn solo_acompana(k: Key) -> bool {
    matches!(k, Key::ShiftLeft | Key::ShiftRight | Key::ControlLeft | Key::ControlRight | Key::AltLeft | Key::AltRight | Key::SuperLeft | Key::SuperRight | Key::CapsLock | Key::NumLock | Key::ScrollLock | Key::Fn)
}

/// Una lista de renglones iguales que sigue al elegido.
fn renglones(ui: &mut Ui, sal: &str, alto: f32, n: usize, elegido: usize, mira: bool, mut pinta: impl FnMut(&mut Ui, usize, Rect)) {
    let id = egui::Id::unique(("renglones", sal));
    let mut a = egui::ScrollArea::vertical().id_salt(sal).max_height(alto).min_scrolled_height(alto).auto_shrink([false, true]);
    if mira {
        let off = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        let y = elegido as f32 * FILA;
        // Con el primero se enseña también el título que lleva encima.
        a = a.vertical_scroll_offset(if elegido <= 1 { 0.0 } else { a_la_vista(off, alto, y, y + FILA) });
    }
    let s = a.show_rows(ui, FILA, n, |ui, rango| {
        for i in rango {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), FILA), Sense::hover());
            pinta(ui, i, r);
        }
    });
    ui.data_mut(|d| d.insert_temp(id, s.state.clamped_offset().y));
}
