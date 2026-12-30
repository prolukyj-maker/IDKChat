//! Respuestas rápidas, mensajes destacados, programados y notas de voz
//! pasadas a texto.

use super::extras::traduce;
use super::teclado::{Entrada, Haz, suelta_foco};
use super::*;
use crate::aspecto::Traido;
use crate::cuando;
use crate::dictado::{self, Dictado};
use idkchat_motor::{ConProgramado, Programado};

/// Escribir o corregir una respuesta rápida.
#[derive(Default)]
pub(super) struct Respuesta {
    /// Con qué nombre estaba guardada, si es una de antes.
    antes: Option<String>,
    clave: String,
    texto: String,
    nota: String,
    nueva: bool,
}

/// Escribir la descripción de un grupo.
pub(super) struct Descripcion {
    pub(super) chat: String,
    pub(super) texto: String,
    pub(super) nueva: bool,
}

impl Comodo {
    /// Hay un formulario encima.
    pub(super) fn abierto(&self) -> bool {
        self.respuesta.is_some() || self.descripcion.is_some()
    }
}

#[derive(Default)]
pub(super) struct Comodo {
    pub(super) descripcion: Option<Descripcion>,
    pub(super) respuesta: Option<Respuesta>,
    elegida: usize,
    pub(super) destacados: Vec<Mensaje>,
    pub(super) programados: Vec<Programado>,
    /// Los atrasados por los que ya se preguntó: siguen en la lista.
    dichos: HashSet<i64>,
    pub(super) dictado: Option<Dictado>,
}

/// La palabra que empieza con «/» donde está el cursor.
fn atajo_escrito(t: &str, cursor: usize) -> Option<(usize, String)> {
    let c: Vec<char> = t.chars().take(cursor).collect();
    let i = c.iter().rposition(|x| x.is_whitespace()).map_or(0, |i| i + 1);
    (c.get(i) == Some(&'/')).then(|| (i, c[i + 1..].iter().collect()))
}
/// Como se guarda: sin espacios, barras ni mayúsculas.
fn clave_limpia(t: &str) -> String {
    t.trim().trim_start_matches('/').to_lowercase().split_whitespace().collect::<Vec<_>>().join("-").chars().filter(|c| *c != '/' && !c.is_control()).take(24).collect()
}
fn en_una(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Ventana {
    /// Al bloquear: nada de esto se queda a la vista ni en marcha.
    pub(super) fn cierra_comodo(&mut self) {
        let c = &mut self.comodo;
        (c.respuesta, c.descripcion, c.dictado) = (None, None, None);
        c.destacados.clear();
        c.dichos.clear();
    }

    // ── Páginas de la paleta ─────────────────────────────────────────────
    pub(super) fn entradas_comodas(&self, c: &Comandos) -> Vec<Entrada> {
        let e = |titulo: &str, al_lado: &str, haz: Haz| Entrada { titulo: titulo.into(), al_lado: al_lado.into(), haz };
        let ya = ahora();
        match &c.pagina {
            Pagina::Respuestas => {
                let v = self.aj.respuestas.iter().map(|(k, t)| e(&format!("/{k}  {}", recorta_a(&en_una(t), 60)), "", Haz::Respuesta(Some(k.clone()))));
                std::iter::once(e("Nueva respuesta", "", Haz::Respuesta(None))).chain(v).collect()
            }
            Pagina::Destacados => self
                .comodo
                .destacados
                .iter()
                .map(|m| {
                    let n = Nombres(&self.nombres);
                    let t = if !m.texto.is_empty() { n.plano(&m.texto, &m.nombra) } else if m.transcrito.is_empty() { m.tipo.resumen().to_owned() } else { m.transcrito.clone() };
                    let quien = if m.mio { "Tú".to_owned() } else { n.de(&m.autor) };
                    let donde = if m.chat.ends_with("@g.us") { format!("{} · ", self.nombre_de(&m.chat)) } else { String::new() };
                    e(&format!("{quien}: {}", recorta_a(&en_una(&t), 90)), &format!("{donde}{}", burbuja::dia_largo(m.hora, ya)), Haz::IrA(m.chat.clone(), m.id.clone()))
                })
                .collect(),
            Pagina::Programados => self
                .comodo
                .programados
                .iter()
                .map(|p| {
                    let cuando = if p.tarde { "se pasó la hora".into() } else { cuando::dice(p.hora, ya) };
                    e(&recorta_a(&self.dice_programado(p), 60), &format!("{} · {cuando}", recorta_a(&self.nombre_de(&p.chat), 20)), Haz::Pagina(Pagina::Programado(p.n)))
                })
                .collect(),
            Pagina::Programado(n) => {
                if !self.comodo.programados.iter().any(|p| p.n == *n) {
                    return vec![];
                }
                vec![
                    e("Cambiar la hora", "", Haz::Pagina(Pagina::Programar(Some(*n)))),
                    e("Enviar ahora", "", Haz::Programado(*n, ConProgramado::EnviaYa)),
                    e("Volver a escribirlo", "se quita de la lista", Haz::Retoma(*n)),
                    e("Cancelar el envío", "", Haz::Programado(*n, ConProgramado::Cancela)),
                ]
            }
            Pagina::Programar(n) => {
                if c.buscar.trim().is_empty() {
                    cuando::sugeridas(ya).into_iter().map(|(t, h)| e(&t, "", Haz::Programar(*n, h))).collect()
                } else {
                    cuando::lee(&c.buscar, ya).map(|h| e(&cuando::dice(h, ya), "Enter para programarlo", Haz::Programar(*n, h))).into_iter().collect()
                }
            }
            Pagina::Dictado => {
                let nombre = |r: &std::path::Path| r.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let programa = match (&self.aj.whisper, dictado::programa(self.aj.whisper.as_deref())) {
                    (_, Some(r)) => nombre(&r),
                    (Some(_), None) => "ya no está ahí".into(),
                    (None, None) => "no está instalado".into(),
                };
                let modelo = self.aj.modelo.as_ref().map_or("falta elegirlo".into(), |r| if r.is_file() { nombre(r) } else { "ya no está ahí".into() });
                let mut v = vec![e("Programa: whisper-cli", &programa, Haz::Dictado(false)), e("Modelo", &modelo, Haz::Dictado(true))];
                if self.aj.whisper.is_some() || self.aj.modelo.is_some() {
                    v.push(e("Olvidar lo elegido", "", Haz::SinDictado));
                }
                v
            }
            _ => vec![],
        }
    }
    /// Qué decir cuando una de estas páginas no tiene nada.
    pub(super) fn vacia_comoda(p: &Pagina, buscando: bool) -> Option<&'static str> {
        Some(match p {
            Pagina::Programar(_) => "No se entiende. Prueba con «mañana 8:30» o «en 2 horas»",
            Pagina::Programado(_) => "Ese ya salió",
            Pagina::Destacados if !buscando => "Todavía no hay. Elige un mensaje y pulsa D",
            Pagina::Programados if !buscando => "No hay nada programado. Escribe un mensaje y pulsa Ctrl+Mayús+P",
            _ => return None,
        })
    }

    pub(super) fn haz_comodo(&mut self, ctx: &egui::Context, h: Haz) {
        match h {
            Haz::Respuesta(k) => {
                let texto = match &k {
                    Some(k) => self.aj.respuestas.iter().find(|x| x.0 == *k).map(|x| x.1.clone()).unwrap_or_default(),
                    // Lo que se está escribiendo suele ser lo que se quiere guardar.
                    None => self.texto.trim().to_owned(),
                };
                self.comodo.respuesta = Some(Respuesta { clave: k.clone().unwrap_or_default(), antes: k, texto, nota: String::new(), nueva: true });
            }
            Haz::IrA(chat, id) => {
                self.abre_chat(&chat);
                self.charla.ir_a = Some(id);
            }
            Haz::Programar(None, hora) => self.programa(hora),
            Haz::Programar(Some(n), hora) => {
                self.motor.manda(Orden::Programado { n, que: ConProgramado::Mueve(hora) });
                self.comodo.dichos.remove(&n);
                self.avisa(format!("Saldrá: {}", cuando::dice(hora, ahora())));
            }
            Haz::Programado(n, que) => {
                self.motor.manda(Orden::Programado { n, que });
                if que == ConProgramado::Cancela {
                    self.avisa("Cancelado: ya no se enviará");
                }
            }
            Haz::Retoma(n) => {
                let Some(p) = self.comodo.programados.iter().find(|p| p.n == n).cloned() else { return };
                self.motor.manda(Orden::Programado { n, que: ConProgramado::Cancela });
                self.abre_chat(&p.chat);
                // Lo que ya hubiera escrito ahí no se pierde.
                let mut t = self.dice_programado(&p);
                for j in &p.menciones {
                    self.menciones.push((format!("@{}", self.nombre_de(j)), j.clone()));
                }
                if !self.texto.trim().is_empty() {
                    t = format!("{}\n{t}", self.texto.trim_end());
                }
                let n = t.chars().count();
                self.texto = t;
                self.cursor(ctx, n);
            }
            Haz::Dictado(modelo) => self.trae(ctx, move |d| {
                let d = d.set_title(if modelo { "Modelo de whisper.cpp" } else { "Dónde está whisper-cli" });
                let d = if modelo { d.add_filter("Modelos", &["bin", "gguf"]) } else { d };
                d.pick_file().map_or(Traido::Nada, |r| if modelo { Traido::Modelo(r) } else { Traido::Programa(r) })
            }),
            Haz::SinDictado => {
                (self.aj.whisper, self.aj.modelo) = (None, None);
                self.guarda_ajustes();
                self.abre_pagina(Pagina::Dictado);
            }
            _ => {}
        }
    }

    // ── Respuestas rápidas ───────────────────────────────────────────────
    /// Sugerencias al escribir «/». `true` si se quedó con el Enter.
    pub(super) fn pinta_rapidas(&mut self, ui: &mut Ui, id: egui::Id, caja: Rect) -> bool {
        if self.aj.respuestas.is_empty() || !ui.memory(|m| m.has_focus(id)) {
            return false;
        }
        let cursor = self.donde_va(ui.ctx());
        let Some((ini, q)) = atajo_escrito(&self.texto, cursor) else { return false };
        let q = sin_tildes(&q);
        let mut v: Vec<(String, String)> = self.aj.respuestas.iter().filter(|x| sin_tildes(&x.0).starts_with(&q)).cloned().collect();
        // La que se escribió completa va primero: Enter debe dar esa.
        v.sort_by_key(|x| sin_tildes(&x.0) != q);
        v.truncate(6);
        if v.is_empty() {
            return false;
        }
        let paso = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown) as i32 - i.consume_key(Modifiers::NONE, Key::ArrowUp) as i32);
        self.comodo.elegida = (self.comodo.elegida.min(v.len() - 1) as i32 + paso).rem_euclid(v.len() as i32) as usize;
        let mut elige = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter) | i.consume_key(Modifiers::NONE, Key::Tab)).then_some(self.comodo.elegida);
        let pal = self.pal();
        let alto = v.len() as f32 * 46.0 + 8.0;
        let r = Rect::from_min_size(pos2(caja.left(), caja.top() - alto - 8.0), vec2(380.0f32.min(caja.width()), alto));
        let a = egui::Area::new(egui::Id::unique("rapidas")).order(egui::Order::Foreground).fixed_pos(r.min).show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(r.size(), Sense::hover());
            ui.painter().rect(r, 6, pal.panel, Stroke::new(1.5, pal.texto), StrokeKind::Inside);
            for (i, (k, t)) in v.iter().enumerate() {
                let f = Rect::from_min_size(r.min + vec2(4.0, 4.0 + i as f32 * 46.0), vec2(r.width() - 8.0, 46.0));
                let rf = ui.interact(f, ui.scope_id().with(k), Sense::click());
                if i == self.comodo.elegida || rf.hovered() {
                    ui.painter().rect_filled(f, 4, pal.linea);
                }
                let p = ui.painter().with_clip_rect(f.shrink2(vec2(10.0, 0.0)));
                p.text(f.left_top() + vec2(12.0, 6.0), Align2::LEFT_TOP, format!("/{k}"), tema::fuerte(13.5), pal.texto);
                p.text(f.left_top() + vec2(12.0, 25.0), Align2::LEFT_TOP, en_una(t), tema::normal(12.5), pal.tenue);
                if rf.clicked() {
                    elige = Some(i);
                }
            }
        });
        crate::suave::asoma(ui.ctx(), a.response.layer_id, vec2(0.0, 10.0));
        // Se cambia en el cuadro, donde se ve y se corrige; enviar es otro Enter.
        if let Some(i) = elige {
            self.inserta(ui.ctx(), ini, cursor, &v[i].1);
            self.comodo.elegida = 0;
            return true;
        }
        false
    }

    pub(super) fn pinta_descripcion(&mut self, ctx: &egui::Context) {
        let Some(mut x) = self.comodo.descripcion.take() else { return };
        let pal = self.pal();
        let (mut guarda, mut no) = (ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter)), false);
        let r = crate::suave::ventanita(ctx, egui::Id::unique("descripcion"), 22, |ui| {
            ui.set_width(420.0f32.min(ctx.content_rect().width() - 70.0));
            ui.label(egui::RichText::new("Descripción del grupo").font(tema::titulo(20.0)));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                let e = ui.add(egui::TextEdit::multiline(&mut x.texto).hint_text(egui::RichText::new("De qué se trata, reglas, enlaces…").color(pal.tenue)).char_limit(2048).desired_rows(6).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
                if std::mem::take(&mut x.nueva) {
                    e.request_focus();
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                guarda |= ui.button("Guardar").on_hover_text("Ctrl+Enter").clicked();
                no = ui.button("Cancelar").clicked();
            });
        });
        if guarda || no || r.should_close() {
            suelta_foco(ctx);
            self.enfocar = self.zona == Zona::Escribir && !self.charla.jid.is_empty();
            if guarda {
                self.haz_entrada(ctx, Haz::Grupo(x.chat, idkchat_motor::CambioGrupo::Descripcion(x.texto.trim().to_owned())));
            }
        } else {
            self.comodo.descripcion = Some(x);
        }
    }

    pub(super) fn pinta_respuesta(&mut self, ctx: &egui::Context) {
        let Some(mut x) = self.comodo.respuesta.take() else { return };
        let pal = self.pal();
        let (mut guarda, mut borra, mut no) = (false, false, false);
        let entra = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let r = crate::suave::ventanita(ctx, egui::Id::unique("respuesta"), 22, |ui| {
            ui.set_width(400.0f32.min(ctx.content_rect().width() - 70.0));
            ui.label(egui::RichText::new(if x.antes.is_some() { "Respuesta rápida" } else { "Nueva respuesta rápida" }).font(tema::titulo(20.0)));
            ui.label(egui::RichText::new("Escribe / y el atajo en un chat: se cambia por el texto, y lo ves antes de enviarlo.").color(pal.tenue));
            ui.add_space(6.0);
            let margen = egui::Margin::symmetric(10, 7);
            let e = ui.add(egui::TextEdit::singleline(&mut x.clave).hint_text(egui::RichText::new("Atajo, por ejemplo gracias").color(pal.tenue)).char_limit(26).desired_width(f32::INFINITY).margin(margen));
            if std::mem::take(&mut x.nueva) {
                e.request_focus();
            }
            // Enter en el atajo sigue al texto.
            let sigue = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                let e = ui.add(egui::TextEdit::multiline(&mut x.texto).hint_text(egui::RichText::new("El texto completo").color(pal.tenue)).char_limit(4000).desired_rows(4).desired_width(f32::INFINITY).margin(margen));
                if sigue {
                    e.request_focus();
                }
            });
            if !x.nota.is_empty() {
                ui.label(&x.nota);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                guarda = ui.button("Guardar").on_hover_text("Ctrl+Enter").clicked();
                no = ui.button("Cancelar").clicked();
                if x.antes.is_some() {
                    borra = ui.button("Borrar").clicked();
                }
            });
        });
        if guarda || entra {
            let (k, t) = (clave_limpia(&x.clave), x.texto.trim().to_owned());
            if k.is_empty() || t.is_empty() {
                x.nota = "Faltan el atajo o el texto".into();
            } else if x.antes.as_ref() != Some(&k) && self.aj.respuestas.iter().any(|r| r.0 == k) {
                x.nota = format!("Ya hay una que se llama /{k}");
            } else {
                match self.aj.respuestas.iter_mut().find(|r| Some(&r.0) == x.antes.as_ref()) {
                    Some(r) => *r = (k.clone(), t),
                    None => self.aj.respuestas.push((k.clone(), t)),
                }
                self.aj.respuestas.sort();
                self.guarda_ajustes();
                self.avisa(format!("Lista: escribe /{k} en un chat"));
                no = true;
            }
        }
        if borra {
            self.aj.respuestas.retain(|r| Some(&r.0) != x.antes.as_ref());
            self.guarda_ajustes();
            no = true;
        }
        if no || r.should_close() {
            suelta_foco(ctx);
            self.enfocar = self.zona == Zona::Escribir && !self.charla.jid.is_empty();
        } else {
            self.comodo.respuesta = Some(x);
        }
    }

    // ── Programar ────────────────────────────────────────────────────────
    /// Con los nombres en vez de los números de las menciones.
    fn dice_programado(&self, p: &Programado) -> String {
        let mut t = p.texto.clone();
        for j in &p.menciones {
            t = t.replace(&format!("@{}", j.split('@').next().unwrap_or_default()), &format!("@{}", self.nombre_de(j)));
        }
        t
    }
    pub(super) fn pide_programar(&mut self) {
        let no = if let Some(m) = self.no_se_escribe() {
            m
        } else if self.editando.is_some() {
            "Termina antes de corregir ese mensaje"
        } else if self.una_vez {
            "Lo de una sola vez no se puede programar"
        } else if !self.adjuntos.is_empty() {
            "Los archivos no se pueden programar, solo texto"
        } else if self.texto.trim().is_empty() {
            "Escribe antes el mensaje que quieres programar"
        } else {
            return self.abre_pagina(Pagina::Programar(None));
        };
        self.avisa(no);
        self.enfocar = true;
    }
    fn programa(&mut self, hora: i64) {
        let (texto, menciones) = traduce(self.texto.trim(), &self.menciones);
        let chat = self.charla.jid.clone();
        if texto.is_empty() || chat.is_empty() {
            return;
        }
        self.texto.clear();
        self.menciones.clear();
        self.ultimo_tecleo = None;
        self.enfocar = true;
        self.motor.manda(Orden::Escribiendo { chat: chat.clone(), si: false });
        self.motor.manda(Orden::Programar { chat, texto, cita: self.cita.take().map(|m| m.id), menciones, hora });
        self.avisa(format!("Saldrá: {} IDKChat tiene que estar abierto, aunque sea sin ventana.", cuando::dice(hora, ahora())));
    }
    /// El atrasado por el que falta preguntar. De a una cosa: si hay otra
    /// encima, espera, y las teclas siguen siendo de esa.
    pub(super) fn atrasado(&self) -> Option<&Programado> {
        if self.privacidad.is_some() || self.comandos.is_some() || self.teclado.is_some() || self.gusto.is_some() || self.pregunta.is_some() || self.confirma_desvincular || self.reenvio.is_some() || self.visor.is_some() || self.mirando.is_some() || self.grabacion.is_some() || self.llave.formulario.is_some() || self.comodo.abierto() {
            return None;
        }
        self.comodo.programados.iter().find(|p| p.tarde && !self.comodo.dichos.contains(&p.n))
    }
    pub(super) fn pinta_atrasado(&mut self, ctx: &egui::Context) {
        let Some(p) = self.atrasado().cloned() else { return };
        let pal = self.pal();
        let (mut si, mut no, mut luego) = (false, false, false);
        let r = crate::suave::ventanita(ctx, egui::Id::unique("atrasado"), 22, |ui| {
            ui.set_width(380.0f32.min(ctx.content_rect().width() - 70.0));
            ui.label(egui::RichText::new("Este mensaje no salió a tiempo").font(tema::titulo(20.0)));
            ui.add_space(4.0);
            ui.label(format!("Para {}. Debía salir: {}", self.nombre_de(&p.chat), cuando::dice(p.hora, ahora())));
            ui.label(egui::RichText::new(format!("«{}»", recorta_a(&self.dice_programado(&p), 300))).color(pal.tenue));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let a = ui.button("Enviar ahora");
                let b = ui.button("No enviarlo");
                let c = ui.button("Decidir después");
                // Un Enter de más no debe mandar ni borrar nada.
                if ui.memory(|m| m.focused().is_none_or(|f| ![a.id, b.id, c.id].contains(&f))) {
                    c.request_focus();
                }
                (si, no, luego) = (a.clicked(), b.clicked(), c.clicked());
            });
        });
        if si || no {
            self.motor.manda(Orden::Programado { n: p.n, que: if si { ConProgramado::EnviaYa } else { ConProgramado::Cancela } });
        } else if luego || r.should_close() {
            self.avisa("Quedó en «Mensajes programados»");
        } else {
            return;
        }
        self.comodo.dichos.insert(p.n);
        suelta_foco(ctx);
        self.enfocar = self.zona == Zona::Escribir && !self.charla.jid.is_empty();
    }

    // ── Notas de voz a texto ─────────────────────────────────────────────
    pub(super) fn transcribe(&mut self, ctx: &egui::Context, m: &Mensaje) {
        if let Some(d) = &self.comodo.dictado {
            let esta = d.chat == m.chat && d.id == m.id;
            if esta {
                self.comodo.dictado = None;
            }
            return self.avisa(if esta { "Transcripción cancelada" } else { "Espera a que termine la otra nota" });
        }
        let Some(voz) = m.archivo.clone() else { return self.avisa("Descarga antes la nota") };
        let programa = dictado::programa(self.aj.whisper.as_deref());
        let modelo = self.aj.modelo.clone().filter(|r| r.is_file());
        let (Some(programa), Some(modelo)) = (programa, modelo) else {
            self.avisa("Elige antes el programa y el modelo");
            return self.abre_pagina(Pagina::Dictado);
        };
        let c = ctx.clone();
        self.comodo.dictado = Some(Dictado::nuevo(m.chat.clone(), m.id.clone(), voz, programa, modelo, move || c.request_repaint()));
        self.avisa("Transcribiendo en tu equipo… Pídelo otra vez para cancelar");
    }
    pub(super) fn mira_dictado(&mut self) {
        let Some(r) = self.comodo.dictado.as_ref().and_then(|d| d.rx.try_recv().ok()) else { return };
        let Some(d) = self.comodo.dictado.take() else { return };
        match r {
            Ok(t) if t.is_empty() => self.avisa("No se entendió nada en esa nota"),
            Ok(texto) => self.motor.manda(Orden::Transcrito { chat: d.chat.clone(), id: d.id.clone(), texto }),
            Err(e) => self.avisa(e),
        }
    }
    /// Lo elegido en el diálogo, o por qué no sirve.
    pub(super) fn recibe_dictado(&mut self, r: PathBuf, modelo: bool) {
        if modelo && !dictado::es_modelo(&r) {
            self.avisa("Ese archivo no es un modelo de whisper.cpp");
        } else if modelo {
            self.aj.modelo = Some(r);
        } else {
            self.aj.whisper = Some(r);
        }
        self.guarda_ajustes();
        self.abre_pagina(Pagina::Dictado);
    }
}

fn recorta_a(t: &str, n: usize) -> String {
    if t.chars().count() > n { t.chars().take(n - 1).chain(['…']).collect() } else { t.to_owned() }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_barra_solo_al_empezar_una_palabra() {
        assert_eq!(atajo_escrito("/gra", 4), Some((0, "gra".into())));
        assert_eq!(atajo_escrito("hola /", 6), Some((5, String::new())));
        assert_eq!(atajo_escrito("año /gr y ya", 7), Some((4, "gr".into())));
        for (t, n) in [("y/o", 3), ("https://a.b", 11), ("/gracias ", 9), ("", 0)] {
            assert_eq!(atajo_escrito(t, n), None, "{t}");
        }
        assert_eq!(clave_limpia(" /Muchas Gracias "), "muchas-gracias");
        assert_eq!(clave_limpia("///"), "");
    }
}
