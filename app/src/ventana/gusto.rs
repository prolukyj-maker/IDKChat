//! «Personalizar»: un panel a la derecha, para ver los cambios en el chat
//! mientras se hacen.

use super::*;
use super::galeria::Para;
use super::teclado::{coincide, suelta_foco};
use crate::aspecto::{self, Aspecto, Colores, DelChat, Densidad, FIGURA, FOTO, Fondo, Franja, Globo, LETRA, Letra, MUESTRAS, NOTA, NOTA_FRANJA, Paquete, Personaje, SALUDO, TOPE_SALUDO, TOPE_VIAJE, Tapiz, Temas, Traido, ZOOM};
use crate::atajos::{Atajos, Cosa};
use std::sync::mpsc::TryRecvError;

/// Las partes del panel.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum Seccion {
    #[default]
    Tema,
    Fondos,
    Mensajes,
    Bienvenida,
    Musica,
    Mas,
}
const SECCIONES: [(Seccion, &str); 6] = [(Seccion::Tema, "Tema"), (Seccion::Fondos, "Fondos"), (Seccion::Mensajes, "Mensajes"), (Seccion::Bienvenida, "Bienvenida"), (Seccion::Musica, "Música"), (Seccion::Mas, "Más")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Bloque {
    Temas,
    Colores,
    Tuyo,
    Imagen,
    Fondo,
    Franja,
    Tamano,
    Letra,
    Densidad,
    Globos,
    Personaje,
    Saludo,
    Musica,
    Icono,
    Mas,
    Fabrica,
}
/// Lo que casi nadie necesita viene plegado, con su título a la vista.
const PLEGADOS: [Bloque; 3] = [Bloque::Colores, Bloque::Tuyo, Bloque::Imagen];
/// Dónde va cada cosa, su título y con qué otras palabras se la busca.
const BLOQUES: [(Bloque, Seccion, &str, &str); 16] = [
    (Bloque::Temas, Seccion::Tema, "Elige un tema", "nuevo crear guardar temas listos tus temas colores tinta papel oscuro claro noche modo muestras periodico cianotipo riso pizarra brasa lluvia sakura"),
    (Bloque::Colores, Seccion::Tema, "Cambiar los colores", "editar guardar nombre colores a mano fondo panel letra resalte hexadecimal propio"),
    (Bloque::Tuyo, Seccion::Tema, "Cambiarle el nombre o borrarlo", "renombrar nombre propio borrar quitar mi tema tus temas"),
    (Bloque::Imagen, Seccion::Tema, "Sacar los colores de una imagen", "fondo de pantalla escritorio foto wallpaper"),
    (Bloque::Fondo, Seccion::Fondos, "Detrás de los mensajes", "fondo del chat foto imagen gif video animado puntos rayas liso trama solo este galeria carpeta internet bajar descargar wallpaper"),
    (Bloque::Franja, Seccion::Fondos, "Detrás de un chat en la lista", "imagen foto gif video fila franja banner lista chats"),
    (Bloque::Tamano, Seccion::Mensajes, "Tamaño", "grande pequeño zoom letra mensajes ventana agrandar"),
    (Bloque::Letra, Seccion::Mensajes, "Tipo de letra", "fuente tipografia inter"),
    (Bloque::Densidad, Seccion::Mensajes, "Espacio entre mensajes", "densidad aire compacta normal amplia"),
    (Bloque::Globos, Seccion::Mensajes, "Forma de los globos", "esquinas manga redondos rectos mensajes"),
    (Bloque::Personaje, Seccion::Bienvenida, "Quién te recibe", "personaje idk gif imagen figura dibujo muñeco tamaño bienvenida"),
    (Bloque::Saludo, Seccion::Bienvenida, "Lo que dice", "texto frase titulo bienvenida elige un chat saludo quitar esconder ocultar sin"),
    (Bloque::Musica, Seccion::Musica, "Música de fondo", "cancion audio sonido volumen mp3 ambiente"),
    (Bloque::Icono, Seccion::Mas, "Icono de la app", "logo imagen foto idk bandeja reloj menu avisos cambiar programa"),
    (Bloque::Mas, Seccion::Mas, "Llevarlo a otro equipo", "atajos exportar importar archivo copia"),
    (Bloque::Fabrica, Seccion::Mas, "Otros", "atajos teclado como venia fabrica restaurar empezar de nuevo"),
];

/// Un tema que se puede poner.
#[derive(Clone, PartialEq, Debug)]
struct Tema {
    modo: Modo,
    colores: Colores,
    nombre: String,
    /// Es uno de los guardados por la persona.
    mio: bool,
}
impl Tema {
    fn paleta(&self) -> Paleta {
        if self.modo == Modo::Propio { self.colores.paleta() } else { self.modo.paleta() }
    }
}

/// Todo lo que el panel cambia: con esto se deshace.
#[derive(Clone, PartialEq)]
struct Estado {
    modo: Modo,
    aspecto: Aspecto,
    temas: Temas,
    atajos: serde_json::Value,
    /// Lo propio del chat abierto y del que se le cambia la imagen, que puede
    /// ser otro.
    chats: Vec<(String, Option<String>)>,
}
impl Estado {
    fn fotos(&self) -> impl Iterator<Item = String> {
        [&self.aspecto.foto, &self.aspecto.figura, &self.aspecto.icono].into_iter().cloned().filter(|f| !f.is_empty()).chain(self.chats.iter().flat_map(|c| DelChat::lee(c.1.as_deref()).fotos().cloned().collect::<Vec<_>>()))
    }
}
const PASOS: usize = 100;

#[derive(Default)]
pub(super) struct Gusto {
    pub(super) seccion: Seccion,
    buscar: String,
    /// Los cuatro colores como se están escribiendo.
    hex: [String; 4],
    /// El nombre para guardar un tema.
    nombre: String,
    /// El nombre nuevo del que está en uso.
    otro_nombre: String,
    /// Se va a guardar aparte, sin tocar el tema del que salió.
    como_otro: bool,
    /// Falta poner el foco en el nombre.
    a_nombrar: bool,
    /// Lo de guardar está a la vista. Al salir le quita sitio a los colores: hay
    /// que traerlos de vuelta.
    guardando: bool,
    asoma: bool,
    /// El tema del que se partió al mover un color.
    base: Option<Tema>,
    nota: String,
    /// Un bloque plegado que hay que abrir en el siguiente cuadro.
    pub(super) abre: Option<Bloque>,
    /// Los temas que salieron de una imagen.
    pub(super) sacados: Vec<Colores>,
    /// El fondo que se elige es solo para el chat abierto.
    pub(super) solo_chat: bool,
    /// Un aspecto importado que espera el visto bueno.
    pub(super) trae: Option<Box<Paquete>>,
    /// Preguntando si se vuelve a lo de fábrica.
    pub(super) de_fabrica: bool,
    /// Recién abierto: falta poner el foco dentro.
    nuevo: bool,
    /// Se está escribiendo un nombre o una búsqueda: Ctrl+Z es del cuadro.
    escribe: bool,
    pasos: Vec<Estado>,
    rehacer: Vec<Estado>,
    /// Letras que se quitaron, por si se deshace: en el disco solo cabe una.
    letras: Vec<Letra>,
    /// Fotos por las que se pasó. Al cerrar se borran las que nadie usa.
    fotos: Vec<String>,
    /// Arrastrando un color, o escribiendo el saludo: todo es un solo paso.
    arrastra: bool,
    /// El cursor está en el saludo, que se va viendo mientras se escribe.
    teclea: bool,
}

/// Una opción de varias, que se ve elegida como los chats.
pub(super) fn opcion(ui: &mut Ui, pal: Paleta, si: bool, t: &str) -> egui::Response {
    let b = egui::Button::new(egui::RichText::new(t).color(if si { pal.sobre_realce } else { pal.texto })).fill(if si { pal.realce } else { Color32::TRANSPARENT });
    a_mano(ui.add(b))
}
pub(super) fn boton(ui: &mut Ui, t: &str) -> egui::Response {
    a_mano(ui.button(t))
}
/// Al llegar con Tab, que se vea.
fn a_mano(r: egui::Response) -> egui::Response {
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
    r
}
/// − 14,5 +. Devuelve cuánto hay que moverlo.
fn pasos(ui: &mut Ui, que: &str, visto: &str) -> i32 {
    let mut d = 0;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.label(que);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if a_mano(ui.add(egui::Button::new("+").min_size(vec2(34.0, 0.0)))).on_hover_text(format!("{que}: más")).clicked() {
                d = 1;
            }
            ui.allocate_ui_with_layout(vec2(58.0, 24.0), egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| ui.label(visto));
            if a_mano(ui.add(egui::Button::new("-").min_size(vec2(34.0, 0.0)))).on_hover_text(format!("{que}: menos")).clicked() {
                d = -1;
            }
        });
    });
    d
}
/// La muestra de un tema: un chat en miniatura con sus colores.
fn tarjeta(ui: &mut Ui, pal: Paleta, nombre: &str, q: Paleta, puesto: bool) -> egui::Response {
    let w = ((ui.max_rect().width() - 16.0) / 3.0).floor().max(70.0);
    let (r, e) = ui.allocate_exact_size(vec2(w, 78.0), Sense::click());
    e.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, nombre));
    if ui.is_rect_visible(r) {
        let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(r.expand(3.0)));
        p.rect_filled(r, 6, q.fondo);
        let globo = |x: f32, y: f32, w: f32, c: Color32, l: Color32| {
            let g = Rect::from_min_size(r.min + vec2(x, y), vec2(w, 15.0));
            p.rect_filled(g, 4, c);
            p.line_segment([g.left_center() + vec2(6.0, 0.0), g.right_center() - vec2(8.0, 0.0)], Stroke::new(2.0, l));
        };
        globo(7.0, 8.0, w * 0.55, q.panel, q.tenue);
        globo(w * 0.42, 28.0, w * 0.58 - 7.0, q.realce, q.sobre_realce);
        p.with_clip_rect(r.shrink2(vec2(5.0, 0.0))).text(pos2(r.left() + 7.0, r.bottom() - 15.0), Align2::LEFT_CENTER, nombre, if puesto { tema::fuerte(12.0) } else { tema::normal(12.0) }, q.texto);
        p.rect_stroke(r, 6, Stroke::new(if puesto { 3.0 } else { 1.0 }, if puesto { pal.texto } else { pal.tenue }), StrokeKind::Inside);
    }
    a_mano(e)
}

/// El sitio vacío al final de las muestras.
fn tarjeta_nueva(ui: &mut Ui, pal: Paleta) -> egui::Response {
    let w = ((ui.max_rect().width() - 16.0) / 3.0).floor().max(70.0);
    let (r, e) = ui.allocate_exact_size(vec2(w, 78.0), Sense::click());
    e.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Nuevo"));
    if ui.is_rect_visible(r) {
        let c = if e.hovered() || e.has_focus() { pal.texto } else { pal.tenue };
        let p = ui.painter();
        let borde = r.shrink(1.0);
        p.extend(egui::Shape::dashed_line(&[borde.left_top(), borde.right_top(), borde.right_bottom(), borde.left_bottom(), borde.left_top()], Stroke::new(1.0, c), 5.0, 4.0));
        p.text(r.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, "+", tema::normal(26.0), c);
        p.text(pos2(r.center().x, r.bottom() - 15.0), Align2::CENTER_CENTER, "Nuevo", tema::normal(12.0), c);
    }
    a_mano(e)
}

impl Ventana {
    /// Aplica colores y tamaños, y vuelve a medir los mensajes.
    pub(super) fn viste(&mut self, ctx: &egui::Context) {
        tema::aplica(ctx, self.pal());
        ctx.set_zoom_factor(self.aj.aspecto.escala());
        if crate::icono::usa(self.aj.carpeta.as_deref(), &self.aj.aspecto.icono) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(std::sync::Arc::new(crate::icono::para_ventana()))));
            self.bandeja.pon(&self.chats, &self.aj);
        }
        self.charla.filas.iter_mut().for_each(Fila::cambia);
        // Lo que se estaba leyendo sigue a la vista.
        if self.charla.abajo {
            self.charla.bajar = true;
        } else if let Some(id) = self.charla.elegido.clone() {
            self.charla.mira = self.charla.filas.iter().any(|f| f.m.id == id);
        }
        ctx.request_repaint();
    }
    pub(super) fn cambia_modo(&mut self, ctx: &egui::Context, m: Modo) {
        let antes = self.estado();
        if m == Modo::Propio && self.aj.aspecto.propio.is_none() {
            // Se empieza con lo que ya se estaba viendo.
            self.aj.aspecto.propio = Some(Colores::de_paleta(&self.pal()));
        }
        self.aj.modo = m;
        self.pon_hex();
        self.asienta(ctx, antes);
        self.viste(ctx);
    }
    fn pon_hex(&mut self) {
        // Tinta y papel también se enseñan: de ahí se parte para hacer uno.
        let c = self.aj.aspecto.propio.filter(|_| self.aj.modo == Modo::Propio).unwrap_or_else(|| Colores::de_paleta(&self.pal()));
        if let Some(g) = &mut self.gusto {
            g.hex = [c.fondo, c.panel, c.texto, c.realce].map(aspecto::hex);
        }
    }
    pub(super) fn agranda(&mut self, ctx: &egui::Context, d: i32) {
        let antes = self.estado();
        let z = if d == 0 { ZOOM.2 } else { (i32::from(self.aj.aspecto.zoom) + d * 10).clamp(i32::from(ZOOM.0), i32::from(ZOOM.1)) as u16 };
        self.aj.aspecto.zoom = z;
        self.asienta(ctx, antes);
        if self.gusto.is_none() {
            self.avisos.retain(|a| !a.0.starts_with("Tamaño: "));
            self.avisa(format!("Tamaño: {z} %"));
        }
    }

    pub(super) fn abre_gusto(&mut self) {
        self.abre_gusto_en(Seccion::default(), false);
    }
    pub(super) fn abre_gusto_en(&mut self, seccion: Seccion, solo_chat: bool) {
        match &mut self.gusto {
            Some(g) => (g.seccion, g.solo_chat, g.nuevo, g.buscar) = (seccion, solo_chat, true, String::new()),
            None => self.gusto = Some(Gusto { seccion, solo_chat, nuevo: true, ..Default::default() }),
        }
        self.fila_de.clone_from(&self.charla.jid);
        self.pon_hex();
    }
    /// El panel, para ajustar la imagen de ese chat aunque no esté abierto.
    pub(super) fn abre_franja(&mut self, jid: String) {
        self.abre_gusto_en(Seccion::Fondos, false);
        self.fila_de = jid;
    }
    pub(super) fn cierra_gusto(&mut self) {
        self.galeria = None;
        let Some(g) = self.gusto.take() else { return };
        if g.arrastra {
            self.guarda_ajustes();
        }
        self.limpia_fotos(g.fotos);
    }

    // ── Deshacer ─────────────────────────────────────────────────────────
    fn estado(&self) -> Estado {
        let mut chats = vec![self.charla.jid.clone(), self.fila_de.clone()];
        chats.dedup();
        let chats = chats.into_iter().filter_map(|j| Some((self.chats.iter().find(|c| c.jid == j)?.fondo.clone(), j))).map(|(f, j)| (j, f)).collect();
        Estado { modo: self.aj.modo, aspecto: self.aj.aspecto.clone(), temas: self.aj.temas.clone(), atajos: self.aj.atajos.guarda(), chats }
    }
    /// Si algo cambió desde `antes`: se ve, se guarda y se puede deshacer.
    fn asienta(&mut self, ctx: &egui::Context, antes: Estado) {
        let ya = self.estado();
        if ya == antes {
            return;
        }
        let abajo = ctx.input(|i| i.pointer.any_down()) || self.gusto.as_ref().is_some_and(|g| g.teclea);
        let mut guarda = true;
        if let Some(g) = &mut self.gusto {
            for f in antes.fotos().chain(ya.fotos()) {
                if !g.fotos.contains(&f) {
                    g.fotos.push(f);
                }
            }
            // Mientras se arrastra no se escribe el disco en cada cuadro.
            guarda = !(abajo && g.arrastra);
            if guarda {
                g.pasos.push(antes);
                if g.pasos.len() > PASOS {
                    g.pasos.remove(0);
                }
                g.rehacer.clear();
            }
            g.arrastra = abajo;
        }
        self.viste(ctx);
        if guarda {
            self.guarda_ajustes();
        }
    }
    pub(super) fn deshace(&mut self, ctx: &egui::Context, rehace: bool) {
        let ya = self.estado();
        let Some(g) = &mut self.gusto else { return };
        let (de, a) = if rehace { (&mut g.rehacer, &mut g.pasos) } else { (&mut g.pasos, &mut g.rehacer) };
        let Some(e) = de.pop() else { return };
        a.push(ya);
        g.nota.clear();
        let letra = e.aspecto.letra.clone();
        if letra != self.aj.aspecto.letra {
            let l = letra.and_then(|n| self.gusto.as_ref()?.letras.iter().find(|l| l.nombre == n).cloned());
            match l {
                Some(l) => {
                    let r = self.pon_letra_ya(ctx, l);
                    self.avisa_error(Some(r));
                }
                None => self.quita_letra(ctx),
            }
        }
        let letra = self.aj.aspecto.letra.clone();
        self.aj.aspecto = Aspecto { letra, ..e.aspecto };
        (self.aj.modo, self.aj.temas, self.aj.atajos) = (e.modo, e.temas, Atajos::de(&e.atajos));
        for (jid, x) in e.chats {
            self.pon_del_chat(&jid, x);
        }
        self.pon_hex();
        self.viste(ctx);
        self.guarda_ajustes();
    }
    /// Borra las que ya no usa ni la ventana ni ningún chat.
    fn limpia_fotos(&self, v: Vec<String>) {
        // Sin los chats a la vista no se sabe cuáles se usan.
        let Some(dir) = self.aj.carpeta.as_ref().filter(|_| !self.chats.is_empty()) else { return };
        for f in v {
            let suya = |c: &Chat| DelChat::lee(c.fondo.as_deref()).fotos().any(|x| *x == f);
            if self.aj.aspecto.foto != f && self.aj.aspecto.figura != f && self.aj.aspecto.icono != f && !self.chats.iter().any(suya) {
                let _ = std::fs::remove_file(dir.join(f));
            }
        }
    }

    // ── El fondo de cada chat ────────────────────────────────────────────
    fn fondo_propio(&self) -> Option<&str> {
        self.chats.iter().find(|c| c.jid == self.charla.jid)?.fondo.as_deref()
    }
    pub(super) fn fondo_ya(&self) -> Fondo {
        self.fondo_propio().and_then(Fondo::lee).unwrap_or_else(|| self.aj.aspecto.fondo())
    }
    fn del_chat(&self, jid: &str) -> DelChat {
        DelChat::lee(self.chats.iter().find(|c| c.jid == jid).and_then(|c| c.fondo.as_deref()))
    }
    fn pon_del_chat(&mut self, jid: &str, fondo: Option<String>) {
        if let Some(c) = self.chats.iter_mut().find(|c| c.jid == jid && c.fondo != fondo) {
            c.fondo.clone_from(&fondo);
            self.motor.manda(Orden::Fondo { chat: jid.to_owned(), fondo });
        }
    }
    fn pon_franja(&mut self, jid: &str, franja: Option<Franja>) {
        let x = DelChat { franja, ..self.del_chat(jid) };
        self.pon_del_chat(jid, x.escribe());
    }
    /// `None`: que ese chat vuelva a ser como los demás.
    fn pon_fondo(&mut self, solo_chat: bool, f: Option<Fondo>) {
        match (solo_chat, f) {
            (true, fondo) => {
                let jid = self.charla.jid.clone();
                let x = DelChat { fondo, ..self.del_chat(&jid) };
                self.pon_del_chat(&jid, x.escribe());
            }
            (false, Some(f)) => self.aj.aspecto.pon_fondo(f),
            _ => {}
        }
    }

    /// Elegir una imagen para ese chat, sin pasar por el panel.
    pub(super) fn elige_para(&mut self, ctx: &egui::Context, para: Para) {
        if let Para::Franja(j) | Para::FondoDe(j) = &para {
            self.fila_de.clone_from(j);
        }
        self.abre_galeria(ctx, para);
    }
    /// Si ese chat ya tiene una puesta.
    pub(super) fn tiene_puesta(&self, para: &Para) -> bool {
        match para {
            Para::Franja(j) => self.del_chat(j).franja.is_some(),
            Para::FondoDe(j) => self.del_chat(j).fondo.is_some(),
            Para::Fondo | Para::Figura => false,
        }
    }
    pub(super) fn quita_puesta(&mut self, ctx: &egui::Context, para: &Para) {
        let antes = self.estado();
        match para {
            Para::Franja(j) => self.pon_franja(j, None),
            Para::FondoDe(j) => {
                let x = DelChat { fondo: None, ..self.del_chat(j) };
                self.pon_del_chat(j, x.escribe());
            }
            Para::Fondo | Para::Figura => return,
        }
        self.limpia_fotos(antes.fotos().collect());
        self.asienta(ctx, antes);
    }
    /// Cuánto se nota, qué parte se ve, puntos o rayas: eso sí va en el panel.
    pub(super) fn ajusta_puesta(&mut self, para: Para) {
        match para {
            Para::Franja(j) => self.abre_franja(j),
            Para::FondoDe(j) => {
                // Se ajusta viéndolo.
                if self.charla.jid != j {
                    self.abre_chat(&j);
                }
                self.abre_gusto_en(Seccion::Fondos, true);
            }
            Para::Fondo | Para::Figura => {}
        }
    }

    // ── Temas ────────────────────────────────────────────────────────────
    /// El que se está viendo, si tiene nombre: propio o de fábrica.
    fn tema_ya(&self) -> Option<Tema> {
        let modo = self.aj.modo;
        if modo != Modo::Propio {
            let nombre = if modo == Modo::Tinta { "Tinta" } else { "Papel" };
            return Some(Tema { modo, colores: Colores::de_paleta(&modo.paleta()), nombre: nombre.into(), mio: false });
        }
        let colores = self.aj.aspecto.propio?;
        match &self.aj.temas.actual {
            Some(n) => (self.aj.temas.busca(n) == Some(colores)).then(|| Tema { modo, colores, nombre: n.clone(), mio: true }),
            None => MUESTRAS.iter().find(|m| m.1 == colores).map(|m| Tema { modo, colores, nombre: m.0.into(), mio: false }),
        }
    }
    /// Los colores que se ven no están guardados en ningún tema.
    fn sin_guardar(&self) -> bool {
        self.aj.modo == Modo::Propio && self.aj.aspecto.propio.is_some() && self.tema_ya().is_none()
    }
    /// Se pone al tocarlo, como todo lo demás. «Deshacer» vuelve al de antes.
    fn pon_tema(&mut self, ctx: &egui::Context, t: Tema) {
        let antes = self.estado();
        let perdia = self.sin_guardar() && !(t.mio && self.aj.temas.actual.as_ref() == Some(&t.nombre));
        if let Some(g) = &mut self.gusto {
            (g.base, g.como_otro) = (None, false);
            g.nombre.clear();
            if perdia {
                g.nota = "Había colores sin guardar. «Deshacer» los trae de vuelta.".into();
            }
        }
        self.aj.modo = t.modo;
        if t.modo == Modo::Propio {
            self.aj.aspecto.propio = Some(t.colores);
            self.aj.temas.actual = t.mio.then_some(t.nombre);
        }
        self.asienta(ctx, antes);
        self.pon_hex();
    }

    // ── Archivos ─────────────────────────────────────────────────────────
    /// Algo lento en otro hilo; la ventana recoge lo que salga.
    pub(super) fn aparte(&mut self, ctx: &egui::Context, f: impl FnOnce() -> Traido + Send + 'static) {
        if self.trayendo.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
        self.trayendo = Some(rx);
    }
    /// Un diálogo del sistema, que lee y comprueba lo elegido.
    pub(super) fn trae(&mut self, ctx: &egui::Context, f: impl FnOnce(rfd::FileDialog) -> Traido + Send + 'static) {
        // Las pruebas no abren diálogos en el escritorio de nadie.
        if !cfg!(test) {
            self.aparte(ctx, || f(rfd::FileDialog::new()));
        }
    }
    fn pide_colores(&mut self, ctx: &egui::Context) {
        self.trae(ctx, |d| d.set_title("Imagen para sacar los colores").add_filter("Imágenes", &["jpg", "jpeg", "png", "webp"]).pick_file().map_or(Traido::Nada, |r| Traido::Colores(aspecto::lee_colores(&r))));
    }
    pub(super) fn colores_de_pantalla(&mut self, ctx: &egui::Context) {
        if !cfg!(test) {
            self.aparte(ctx, || Traido::Colores(crate::escritorio::imagen().and_then(|r| aspecto::lee_colores(&r))));
        }
    }
    fn pide_cancion(&mut self, ctx: &egui::Context) {
        self.trae(ctx, |d| d.set_title("Canción de fondo").add_filter("Música", &["mp3", "ogg", "opus", "m4a", "aac", "flac", "wav", "wma", "mp4", "webm"]).pick_file().map_or(Traido::Nada, Traido::Cancion));
    }
    fn pide_icono(&mut self, ctx: &egui::Context) {
        self.trae(ctx, |d| d.set_title("Icono de la app").add_filter("Imágenes", &["png", "jpg", "jpeg", "webp", "gif"]).pick_file().map_or(Traido::Nada, |r| Traido::Icono(aspecto::lee_icono(&r))));
    }
    fn pide_letra(&mut self, ctx: &egui::Context) {
        self.trae(ctx, |mut d| {
            let sistema = std::path::Path::new("/usr/share/fonts");
            if sistema.is_dir() {
                d = d.set_directory(sistema);
            }
            d.set_title("Elegir una letra").add_filter("Letras", &["ttf", "otf", "ttc"]).pick_file().map_or(Traido::Nada, |r| Traido::Letra(Letra::abre(&r)))
        });
    }
    pub(super) fn importa(&mut self, ctx: &egui::Context) {
        self.trae(ctx, |d| d.set_title("Importar un aspecto").add_filter("Aspecto de IDKChat", &["json"]).pick_file().map_or(Traido::Nada, |r| Traido::Paquete(Paquete::abre(&r).map(Box::new))));
    }
    pub(super) fn exporta(&mut self, ctx: &egui::Context) {
        let p = self.paquete();
        if (p.aspecto.tapiz == Tapiz::Foto && p.foto.is_none()) || (p.aspecto.personaje == Personaje::Propio && p.figura.is_none()) {
            self.avisa(format!("Lo que pesa más de {} MB no va en el archivo", TOPE_VIAJE / 1024 / 1024));
        }
        let t = p.escribe();
        self.trae(ctx, move |d| {
            d.set_title("Exportar tu aspecto").set_file_name("aspecto-idkchat.json").add_filter("Aspecto de IDKChat", &["json"]).save_file().map_or(Traido::Nada, |r| Traido::Guardado(std::fs::write(&r, t).map(|()| r).map_err(|e| e.to_string())))
        });
    }
    pub(super) fn paquete(&self) -> Paquete {
        let aspecto = Aspecto { foto: FOTO.into(), figura: String::new(), icono: String::new(), ..self.aj.aspecto.clone() };
        let lee = |si: bool, f: &str| {
            let r = self.foto_fondo(f).filter(|_| si)?;
            std::fs::metadata(&r).ok().filter(|m| m.is_file() && m.len() <= TOPE_VIAJE)?;
            std::fs::read(r).ok()
        };
        let foto = lee(aspecto.tapiz == Tapiz::Foto, &self.aj.aspecto.foto);
        let figura = lee(aspecto.personaje == Personaje::Propio, &self.aj.aspecto.figura);
        Paquete { modo: self.aj.modo, aspecto, atajos: self.aj.atajos.guarda(), foto, figura }
    }
    /// Se está cambiando la bienvenida: se enseña aunque haya un chat abierto.
    pub(super) fn ve_bienvenida(&self) -> bool {
        self.gusto.as_ref().is_some_and(|g| g.seccion == Seccion::Bienvenida && g.buscar.is_empty())
    }
    pub(super) fn foto_fondo(&self, nombre: &str) -> Option<PathBuf> {
        Some(self.aj.carpeta.as_ref()?.join(nombre))
    }

    pub(super) fn mira_traido(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.trayendo else { return };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(150)),
            Err(TryRecvError::Disconnected) => self.trayendo = None,
            Ok(t) => {
                self.trayendo = None;
                self.recibe_traido(ctx, t);
            }
        }
    }
    pub(super) fn recibe_traido(&mut self, ctx: &egui::Context, t: Traido) {
        let t = match t {
            Traido::Programa(r) => return self.recibe_dictado(r, false),
            Traido::Modelo(r) => return self.recibe_dictado(r, true),
            Traido::Cancion(r) => return self.pon_cancion(r),
            Traido::Carpeta(r) => return self.pon_carpeta(ctx, r),
            // No se eligió nada.
            Traido::Nada => return self.galeria_puso(Some("")),
            t => t,
        };
        if matches!(t, Traido::Colores(Ok(_))) && self.gusto.is_none() {
            self.abre_gusto_en(Seccion::Tema, false);
        }
        if self.gusto.is_none()
            && let Traido::Franja(j, _) | Traido::FondoDe(j, _) = &t
        {
            self.fila_de.clone_from(j);
        }
        let antes = self.estado();
        let r = match t {
            Traido::Nada | Traido::Programa(_) | Traido::Modelo(_) | Traido::Cancion(_) | Traido::Carpeta(_) => return,
            Traido::Foto(r) => r.and_then(|d| self.pon_foto(&d)).map(|foto| {
                let solo = self.gusto.as_ref().is_some_and(|g| g.solo_chat);
                let nota = if solo { self.fondo_ya().nota } else { self.aj.aspecto.nota };
                self.pon_fondo(solo, Some(Fondo { tapiz: Tapiz::Foto, foto, nota }));
                String::new()
            }),
            Traido::Figura(r) => r.and_then(|d| self.pon_foto(&d)).map(|figura| {
                (self.aj.aspecto.personaje, self.aj.aspecto.figura) = (Personaje::Propio, figura);
                String::new()
            }),
            Traido::Icono(r) => r.and_then(|d| self.pon_foto(&d)).map(|icono| {
                self.aj.aspecto.icono = icono;
                String::new()
            }),
            Traido::Franja(jid, r) => r.and_then(|d| self.pon_foto(&d)).map(|foto| {
                let ya = self.del_chat(&jid).franja;
                self.pon_franja(&jid, Some(Franja { foto, nota: ya.map_or(NOTA_FRANJA.2, |f| f.nota), alto: 50 }));
                String::new()
            }),
            Traido::FondoDe(jid, r) => r.and_then(|d| self.pon_foto(&d)).map(|foto| {
                let ya = self.del_chat(&jid);
                let nota = ya.fondo.as_ref().map_or(self.aj.aspecto.nota, |f| f.nota);
                self.pon_del_chat(&jid, DelChat { fondo: Some(Fondo { tapiz: Tapiz::Foto, foto, nota }), ..ya }.escribe());
                String::new()
            }),
            Traido::Letra(r) => r.and_then(|l| self.pon_letra(ctx, l)).map(|()| String::new()),
            Traido::Colores(r) => r.and_then(|v| {
                let uno = *v.first().ok_or("esa imagen no tiene colores")?;
                if let Some(g) = &mut self.gusto {
                    (g.sacados, g.seccion, g.abre) = (v, Seccion::Tema, Some(Bloque::Imagen));
                    g.buscar.clear();
                }
                self.pon_tema(ctx, sacado(0, uno));
                Ok("Listo. Abajo hay más con los mismos colores.".into())
            }),
            Traido::Paquete(r) => r.map(|p| {
                if self.gusto.is_none() {
                    self.abre_gusto();
                }
                if let Some(g) = &mut self.gusto {
                    g.trae = Some(p);
                }
                String::new()
            }),
            Traido::Guardado(r) => r.map(|r| format!("Guardado: {}", r.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
        };
        if self.gusto.is_none() {
            // Llegó con el panel ya cerrado: la foto de antes sobra.
            self.asienta(ctx, antes.clone());
            self.limpia_fotos(antes.fotos().collect());
        } else {
            self.asienta(ctx, antes);
        }
        let mal = r.is_err();
        let t = r.unwrap_or_else(|e| format!("No se pudo: {e}"));
        if self.galeria.is_some() {
            self.galeria_puso(mal.then_some(&t));
            if self.galeria.is_none() {
                self.tras_galeria(ctx);
            }
        }
        match &mut self.gusto {
            Some(g) => g.nota = t,
            None if !t.is_empty() => self.avisa(t),
            None => {}
        }
    }
    fn pon_foto(&mut self, d: &[u8]) -> Result<String, String> {
        aspecto::guarda_foto(self.aj.carpeta.as_ref().ok_or("no hay dónde guardarla")?, d)
    }
    /// Aparta la letra en uso antes de pisar su archivo.
    fn aparta_letra(&mut self) {
        let Some(n) = &self.aj.aspecto.letra else { return };
        if self.gusto.as_ref().is_some_and(|g| !g.letras.iter().any(|l| l.nombre == *n))
            && let Some(l) = self.aj.letra()
            && let Some(g) = &mut self.gusto
        {
            g.letras.push(l);
        }
    }
    fn pon_letra(&mut self, ctx: &egui::Context, l: Letra) -> Result<(), String> {
        self.aparta_letra();
        if let Some(g) = &mut self.gusto {
            g.letras.retain(|x| x.nombre != l.nombre);
        }
        self.pon_letra_ya(ctx, l)
    }
    fn pon_letra_ya(&mut self, ctx: &egui::Context, l: Letra) -> Result<(), String> {
        self.aparta_letra();
        l.guarda(self.aj.carpeta.as_ref().ok_or("no hay dónde guardarla")?).map_err(|e| e.to_string())?;
        self.aj.aspecto.letra = Some(l.nombre.clone());
        tema::pon_fuentes(ctx, Some(l));
        Ok(())
    }
    fn quita_letra(&mut self, ctx: &egui::Context) {
        self.aparta_letra();
        if self.aj.aspecto.letra.take().is_some() {
            if let Some(c) = &self.aj.carpeta {
                aspecto::quita_letra(c);
            }
            tema::pon_fuentes(ctx, None);
        }
    }
    /// Pone un aspecto importado. La letra no viaja: si hacía falta otra, se
    /// dice cuál.
    pub(super) fn usa_paquete(&mut self, ctx: &egui::Context, p: Paquete) {
        if let Some(g) = &mut self.gusto {
            g.base = None;
        }
        let antes = self.estado();
        let mut nota = "Listo, ya lo estás usando".to_owned();
        let mut a = p.aspecto;
        match p.foto.as_ref().map(|f| self.pon_foto(f)) {
            Some(Ok(n)) => a.foto = n,
            Some(Err(e)) => {
                a.tapiz = Tapiz::Puntos;
                nota = format!("No se pudo poner la foto: {e}");
            }
            // La que había sigue a mano, aunque no se use.
            None => a.foto.clone_from(&self.aj.aspecto.foto),
        }
        match p.figura.as_ref().map(|f| self.pon_foto(f)) {
            Some(Ok(n)) => a.figura = n,
            Some(Err(e)) => {
                a.personaje = Personaje::Idk;
                nota = format!("No se pudo poner el personaje: {e}");
            }
            None => a.figura.clone_from(&self.aj.aspecto.figura),
        }
        if a.letra != self.aj.aspecto.letra {
            if let Some(l) = a.letra.take() {
                nota = format!("Usaba la letra «{l}», que no viene en el archivo. Si la tienes, elígela en «Otra…».");
            }
            self.quita_letra(ctx);
        }
        a.icono.clone_from(&self.aj.aspecto.icono);
        self.aj.aspecto = a;
        self.aj.modo = p.modo;
        self.aj.atajos = Atajos::de(&p.atajos);
        self.aj.temas.actual = None;
        self.pon_hex();
        self.asienta(ctx, antes);
        if let Some(g) = &mut self.gusto {
            g.nota = nota;
        }
    }
    fn como_venia(&mut self, ctx: &egui::Context) {
        let antes = self.estado();
        self.quita_letra(ctx);
        self.aj.aspecto = Aspecto::default();
        self.aj.temas.actual = None;
        if let Some(g) = &mut self.gusto {
            g.base = None;
        }
        if self.aj.modo == Modo::Propio {
            self.aj.modo = Modo::Tinta;
        }
        self.asienta(ctx, antes);
    }

    // ── El fondo de la conversación ──────────────────────────────────────
    pub(super) fn pinta_fondo(&mut self, ui: &Ui, r: Rect) {
        let fondo = self.fondo_ya();
        self.pinta_tapiz(ui, r, &fondo);
    }

    // ── El panel ─────────────────────────────────────────────────────────
    pub(super) fn pinta_gusto(&mut self, ctx: &egui::Context) {
        let Some(mut g) = self.gusto.take() else { return };
        let abajo = ctx.input(|i| i.pointer.any_down()) || std::mem::take(&mut g.teclea);
        if g.arrastra && !abajo {
            g.arrastra = false;
            self.guarda_ajustes();
        }
        let pal = self.pal();
        let antes = self.estado();
        let pantalla = ctx.content_rect();
        let mut cierra = false;
        let mut pide = None;
        if !g.escribe && self.galeria.is_none() && g.trae.is_none() && !g.de_fabrica {
            // Con Mayús primero: sin ella también vale con Mayús puesta.
            ctx.input_mut(|i| {
                if i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || i.consume_key(Modifiers::COMMAND, Key::Y) {
                    pide = Some(Pide::Rehacer);
                } else if i.consume_key(Modifiers::COMMAND, Key::Z) {
                    pide = Some(Pide::Deshacer);
                }
            });
        }
        g.escribe = false;
        let area = egui::Modal::default_area(egui::Id::unique("gusto")).anchor(Align2::RIGHT_TOP, vec2(-12.0, 12.0));
        // Sin oscurecer lo de atrás: ahí es donde se ve el resultado.
        let m = egui::Modal::new(egui::Id::unique("gusto")).area(area).backdrop_color(Color32::TRANSPARENT);
        let r = crate::suave::muestra(ctx, egui::Id::unique("gusto"), m, 18, vec2(36.0, 0.0), 1.0, |ui| {
            let w = 376.0f32.min(pantalla.width() - 64.0);
            ui.set_width(w);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Personalizar").font(tema::titulo(if w < 330.0 { 17.0 } else { 22.0 })));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (t, si, p) in [("Rehacer", !g.rehacer.is_empty(), Pide::Rehacer), ("Deshacer", !g.pasos.is_empty(), Pide::Deshacer)] {
                        if ui.add_enabled(si, egui::Button::new(t).small()).clicked() {
                            pide = Some(p);
                        }
                    }
                });
            });
            if let Some(p) = g.trae.take() {
                ui.label("¿Usar el aspecto de ese archivo?");
                let n = p.atajos.as_object().map(|o| o.len()).unwrap_or(0);
                let trae = match n {
                    0 => "Cambia colores, letra, tamaños, fondo y personaje, y deja los atajos de fábrica.".to_owned(),
                    1 => "Cambia colores, letra, tamaños, fondo y personaje, y trae 1 atajo propio.".into(),
                    n => format!("Cambia colores, letra, tamaños, fondo y personaje, y trae {n} atajos propios."),
                };
                ui.label(egui::RichText::new(format!("{trae} Tus temas guardados se quedan. Se puede deshacer mientras no cierres este panel.")).color(pal.tenue));
                ui.add_space(8.0);
                match botones(ui, "Usarlo") {
                    (true, _) => pide = Some(Pide::Paquete(p)),
                    (_, true) => {}
                    _ => g.trae = Some(p),
                }
                return;
            }
            if g.de_fabrica {
                ui.label("¿Dejar todo como venía?");
                ui.label(egui::RichText::new("Se quitan tus colores, tu letra, tu fondo, tu personaje y tu icono. Se quedan los temas que guardaste, el fondo y la imagen de cada chat, la música y los atajos. Se puede deshacer mientras no cierres este panel.").color(pal.tenue));
                ui.add_space(8.0);
                match botones(ui, "Dejar como venía") {
                    (true, _) => {
                        pide = Some(Pide::ComoVenia);
                        g.de_fabrica = false;
                    }
                    (_, true) => g.de_fabrica = false,
                    _ => {}
                }
                return;
            }
            let e = ui.add(egui::TextEdit::singleline(&mut g.buscar).hint_text(egui::RichText::new("Buscar un ajuste").color(pal.tenue)).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 6)));
            if std::mem::take(&mut g.nuevo) {
                e.request_focus();
            }
            g.escribe |= e.has_focus() && !g.buscar.is_empty();
            let q = sin_tildes(g.buscar.trim());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                ui.spacing_mut().button_padding.x = 4.5;
                for (s, t) in SECCIONES {
                    if opcion(ui, pal, q.is_empty() && g.seccion == s, t).clicked() {
                        g.seccion = s;
                        g.buscar.clear();
                    }
                }
            });
            // Con el mínimo igual al máximo toma su alto de una vez: si no, crece
            // de a poco y lo que se toca se corre.
            // Lo de guardar va abajo y fijo: sale al mover un color, y arriba
            // correría lo que se está tocando.
            let guardar = self.sin_guardar() && (g.seccion == Seccion::Tema || !q.is_empty());
            if std::mem::replace(&mut g.guardando, guardar) != guardar {
                g.asoma = guardar;
            }
            let alto = (pantalla.height() - 296.0 - if g.nota.is_empty() { 0.0 } else { 44.0 } - if guardar { 84.0 } else { 0.0 }).max(if guardar { 70.0 } else { 120.0 });
            // Una por sección: al cambiar se empieza desde arriba.
            egui::ScrollArea::vertical().id_salt((g.seccion as u8, q.is_empty())).max_height(alto).min_scrolled_height(alto).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(w - 12.0);
                let mut hubo = false;
                for (b, s, t, palabras) in BLOQUES {
                    if b == Bloque::Tuyo && (self.aj.modo != Modo::Propio || self.aj.temas.actual.is_none()) {
                        continue;
                    }
                    if if q.is_empty() { s == g.seccion } else { coincide(&format!("{t} {palabras}"), &q) } {
                        hubo = true;
                        if q.is_empty() && PLEGADOS.contains(&b) {
                            ui.add_space(4.0);
                            let abre = g.abre.take_if(|a| *a == b).map(|_| true);
                            let c = egui::CollapsingHeader::new(egui::RichText::new(t).font(tema::fuerte(13.0))).id_salt(t).open(abre).show_unindented(ui, |ui| self.pinta_bloque(ui, &mut g, b, pal, &mut pide));
                            a_mano(c.header_response);
                            continue;
                        }
                        ui.add_space(10.0);
                        ui.label(egui::RichText::new(t).font(tema::fuerte(13.5)));
                        self.pinta_bloque(ui, &mut g, b, pal, &mut pide);
                    }
                }
                if !hubo {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| ui.label(egui::RichText::new("Nada con ese nombre").color(pal.tenue)));
                }
            });
            ui.add_space(4.0);
            if guardar {
                self.pinta_guardar(ui, &mut g, pal, &mut pide);
            }
            if !g.nota.is_empty() {
                ui.label(egui::RichText::new(&g.nota).color(pal.tenue));
            }
            cierra = ui.button("Listo").clicked();
        });
        // Una sola vez: preguntarlo se queda con el Esc.
        let sale = r.should_close();
        if sale && (g.trae.take().is_some() || std::mem::take(&mut g.de_fabrica)) {
            // Esc aquí es «Cancelar», no cerrar el panel.
        } else {
            cierra |= sale;
        }
        if pide.is_some() {
            g.nota.clear();
        }
        self.gusto = Some(g);
        // Lo que se movió directamente en el panel.
        self.asienta(ctx, antes);
        if let Some(p) = pide {
            self.haz_gusto(ctx, p);
        }
        if cierra {
            self.cierra_gusto();
            suelta_foco(ctx);
            self.enfocar = self.zona == Zona::Escribir && !self.charla.jid.is_empty();
        }
    }

    fn haz_gusto(&mut self, ctx: &egui::Context, p: Pide) {
        let antes = self.estado();
        match p {
            Pide::Deshacer => return self.deshace(ctx, false),
            Pide::Rehacer => return self.deshace(ctx, true),
            Pide::Tema(t) => return self.pon_tema(ctx, t),
            Pide::Paquete(p) => return self.usa_paquete(ctx, *p),
            Pide::ComoVenia => return self.como_venia(ctx),
            Pide::Zoom(d) => return self.agranda(ctx, d),
            Pide::Letra => return self.pide_letra(ctx),
            Pide::Galeria(p) => return self.abre_galeria(ctx, p),
            Pide::Cancion => return self.pide_cancion(ctx),
            Pide::Icono => return self.pide_icono(ctx),
            Pide::DeImagen => return self.pide_colores(ctx),
            Pide::DePantalla => return self.colores_de_pantalla(ctx),
            Pide::DeFoto => {
                if let Some(r) = self.foto_fondo(&self.fondo_ya().foto) {
                    self.aparte(ctx, move || Traido::Colores(aspecto::lee_colores(&r)));
                }
                return;
            }
            Pide::Exportar => return self.exporta(ctx),
            Pide::Importar => return self.importa(ctx),
            Pide::Atajos => {
                suelta_foco(ctx);
                return self.pide(ctx, Cosa::Ayuda);
            }
            Pide::Fabrica => {
                if let Some(g) = &mut self.gusto {
                    g.de_fabrica = true;
                }
                return;
            }
            Pide::Inter => self.quita_letra(ctx),
            Pide::Fondo(f) => {
                let solo = self.gusto.as_ref().is_some_and(|g| g.solo_chat);
                self.pon_fondo(solo, f);
            }
            Pide::Colores(c) => {
                if let (Some(t), Some(g)) = (self.tema_ya(), &mut self.gusto) {
                    g.base = Some(t);
                }
                if self.aj.modo != Modo::Propio {
                    self.aj.temas.actual = None;
                }
                (self.aj.modo, self.aj.aspecto.propio) = (Modo::Propio, Some(c));
                self.viste(ctx);
            }
            Pide::Guarda(n, nuevo) => {
                let c = self.aj.aspecto.propio.filter(|_| self.aj.modo == Modo::Propio).unwrap_or_else(|| Colores::de_paleta(&self.aj.paleta()));
                let r = if nuevo { self.aj.temas.crea(&n, c) } else { self.aj.temas.pon(&n, c) };
                if r.is_ok() {
                    (self.aj.modo, self.aj.aspecto.propio) = (Modo::Propio, Some(c));
                    if let Some(g) = &mut self.gusto {
                        g.como_otro = false;
                    }
                }
                self.dice_tema(r.map(|()| "Guardado en tus temas:"));
                self.viste(ctx);
            }
            Pide::Nuevo => {
                let c = Colores::de_paleta(&self.pal());
                let r = self.aj.temas.crea(&self.aj.temas.libre(None), c);
                if r.is_ok() {
                    (self.aj.modo, self.aj.aspecto.propio) = (Modo::Propio, Some(c));
                    if let Some(g) = &mut self.gusto {
                        (g.abre, g.asoma) = (Some(Bloque::Colores), true);
                    }
                }
                self.dice_tema(r.map(|()| "Abajo le cambias los colores a"));
                self.viste(ctx);
            }
            Pide::Llama(n) => {
                let r = self.aj.temas.llama(&n);
                self.dice_tema(r.map(|()| "Ahora se llama"));
            }
            Pide::Borra => {
                let n = self.aj.temas.actual.clone().unwrap_or_default();
                self.aj.temas.borra();
                if let Some(g) = &mut self.gusto {
                    g.nota = format!("«{n}» ya no está en tus temas. Los colores siguen puestos.");
                }
            }
        }
        self.pon_hex_si(antes.aspecto.propio);
        self.asienta(ctx, antes);
    }
    /// Los cuadros se reescriben solo si el color no salió de ellos.
    fn pon_hex_si(&mut self, antes: Option<Colores>) {
        if antes != self.aj.aspecto.propio
            && let (Some(g), Some(c)) = (&self.gusto, self.aj.aspecto.propio)
            && [c.fondo, c.panel, c.texto, c.realce].iter().zip(&g.hex).any(|(c, h)| aspecto::de_hex(h) != Some(*c))
        {
            self.pon_hex();
        }
    }
    fn dice_tema(&mut self, r: Result<&str, &str>) {
        let n = self.aj.temas.actual.clone().unwrap_or_default();
        if let Some(g) = &mut self.gusto {
            g.nota = match r {
                Ok(t) => {
                    g.nombre.clear();
                    g.otro_nombre.clear();
                    format!("{t} «{n}».")
                }
                Err(e) => format!("No se pudo: {e}"),
            };
        }
    }

    /// Las muestras de unos temas; tocar una la pone.
    fn tarjetas(&self, ui: &mut Ui, pal: Paleta, v: Vec<Tema>, nuevo: bool, pide: &mut Option<Pide>) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for p in v {
                let puesto = match p.modo {
                    m if m != Modo::Propio => self.aj.modo == m,
                    _ => self.aj.modo == Modo::Propio && if p.mio { self.aj.temas.actual.as_ref() == Some(&p.nombre) } else { self.aj.temas.actual.is_none() && self.aj.aspecto.propio == Some(p.colores) },
                };
                if tarjeta(ui, pal, &p.nombre, p.paleta(), puesto).clicked() && !puesto {
                    *pide = Some(Pide::Tema(p));
                }
            }
            if nuevo && tarjeta_nueva(ui, pal).on_hover_text("Uno tuyo, con los colores que ves ahora").clicked() {
                *pide = Some(Pide::Nuevo);
            }
        });
    }

    /// Los colores cambiaron: guardarlos en su tema, en otro, o dejarlos ir.
    fn pinta_guardar(&mut self, ui: &mut Ui, g: &mut Gusto, pal: Paleta, pide: &mut Option<Pide>) {
        let suyo = self.aj.temas.actual.clone();
        let lleno = |t: &str| egui::Button::new(egui::RichText::new(t).color(pal.sobre_realce)).fill(pal.realce);
        ui.separator();
        // A dónde se vuelve si no gustó.
        let vuelve = match &suyo {
            Some(n) => self.aj.temas.busca(n).map(|c| Tema { modo: Modo::Propio, colores: c, nombre: n.clone(), mio: true }),
            None => g.base.clone(),
        };
        match &suyo {
            Some(n) if !g.como_otro => {
                ui.label(egui::RichText::new(format!("Cambiaste «{n}»")).font(tema::fuerte(13.5)));
                ui.horizontal_wrapped(|ui| {
                    if a_mano(ui.add(lleno("Guardar"))).on_hover_text(format!("«{n}» queda con estos colores")).clicked() {
                        *pide = Some(Pide::Guarda(n.clone(), false));
                    }
                    if boton(ui, "Guardar como otro…").on_hover_text(format!("«{n}» se queda como estaba")).clicked() {
                        (g.como_otro, g.a_nombrar) = (true, true);
                    }
                    if boton(ui, "Descartar").on_hover_text(format!("Volver a «{n}» como estaba")).clicked() {
                        *pide = vuelve.map(Pide::Tema);
                    }
                });
            }
            _ => {
                ui.label(egui::RichText::new(if suyo.is_some() { "Guardar como otro tema" } else { "Guardar como tema tuyo" }).font(tema::fuerte(13.5)));
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // De derecha a izquierda, para que el nombre use lo que quede.
                        if suyo.is_some() {
                            if boton(ui, "Cancelar").clicked() {
                                g.como_otro = false;
                            }
                        } else if let Some(t) = vuelve {
                            if boton(ui, "Descartar").on_hover_text(format!("Volver a «{}»", t.nombre)).clicked() {
                                *pide = Some(Pide::Tema(t));
                            }
                        }
                        let guarda = a_mano(ui.add(lleno("Guardar"))).clicked();
                        let sugiere = self.aj.temas.libre(suyo.as_deref().or(g.base.as_ref().map(|t| t.nombre.as_str())));
                        let e = a_mano(ui.add(egui::TextEdit::singleline(&mut g.nombre).hint_text(egui::RichText::new(&sugiere).color(pal.tenue)).char_limit(24).desired_width(ui.available_width()).margin(egui::Margin::symmetric(8, 5))));
                        if std::mem::take(&mut g.a_nombrar) {
                            e.request_focus();
                        }
                        g.escribe |= e.has_focus() && !g.nombre.is_empty();
                        if guarda || e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            // En blanco vale el nombre que se sugiere.
                            *pide = Some(Pide::Guarda(if g.nombre.trim().is_empty() { sugiere } else { g.nombre.clone() }, true));
                        }
                    });
                });
            }
        }
    }

    fn pinta_bloque(&mut self, ui: &mut Ui, g: &mut Gusto, b: Bloque, pal: Paleta, pide: &mut Option<Pide>) {
        let suave = |t: &str| egui::RichText::new(t).color(pal.tenue);
        match b {
            Bloque::Temas => {
                let de_modo = [(Modo::Tinta, "Tinta"), (Modo::Papel, "Papel")].map(|(modo, n)| Tema { modo, colores: Colores::de_paleta(&modo.paleta()), nombre: n.into(), mio: false });
                let mut v: Vec<Tema> = de_modo.into_iter().chain(MUESTRAS[2..].iter().map(|(n, c)| Tema { modo: Modo::Propio, colores: *c, nombre: (*n).into(), mio: false })).collect();
                // El que se está cambiando enseña los colores de ahora: sigue siendo el mismo.
                let vivo = self.aj.aspecto.propio.filter(|_| self.aj.modo == Modo::Propio);
                v.extend(self.aj.temas.lista.iter().map(|(n, c)| Tema { modo: Modo::Propio, colores: vivo.filter(|_| self.aj.temas.actual.as_ref() == Some(n)).unwrap_or(*c), nombre: n.clone(), mio: true }));
                self.tarjetas(ui, pal, v, true, pide);
                ui.label(suave("Tócalo y queda puesto. Si no te gusta, «Deshacer»."));
            }
            Bloque::Tuyo => {
                let Some(n) = self.aj.temas.actual.clone() else { return };
                ui.horizontal(|ui| {
                    let e = a_mano(ui.add(egui::TextEdit::singleline(&mut g.otro_nombre).hint_text(suave(&n)).char_limit(24).desired_width(ui.available_width() - 128.0).margin(egui::Margin::symmetric(8, 5))));
                    g.escribe |= e.has_focus() && !g.otro_nombre.is_empty();
                    let hay = !g.otro_nombre.trim().is_empty();
                    let enter = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if a_mano(ui.add_enabled(hay, egui::Button::new("Renombrar"))).on_disabled_hover_text("Escribe antes el nombre nuevo").clicked() || enter && hay {
                        *pide = Some(Pide::Llama(g.otro_nombre.clone()));
                    }
                });
                if boton(ui, &format!("Borrar «{n}»")).clicked() {
                    *pide = Some(Pide::Borra);
                }
            }
            Bloque::Colores => self.pinta_colores(ui, g, pal, pide),
            Bloque::Imagen => {
                ui.horizontal_wrapped(|ui| {
                    if boton(ui, "Del fondo de pantalla").clicked() {
                        *pide = Some(Pide::DePantalla);
                    }
                    if boton(ui, "De una imagen…").clicked() {
                        *pide = Some(Pide::DeImagen);
                    }
                    if self.fondo_ya().tapiz == Tapiz::Foto && boton(ui, "De la foto de este fondo").clicked() {
                        *pide = Some(Pide::DeFoto);
                    }
                });
                if g.sacados.is_empty() {
                    ui.label(suave("La letra siempre queda legible, sea cual sea la imagen."));
                } else {
                    self.tarjetas(ui, pal, g.sacados.iter().enumerate().map(|(i, c)| sacado(i, *c)).collect(), false, pide);
                    ui.label(suave("Para no perder uno, tócalo y guárdalo aquí abajo."));
                }
            }
            Bloque::Letra => {
                let letra = &self.aj.aspecto.letra;
                ui.horizontal_wrapped(|ui| {
                    if opcion(ui, pal, letra.is_none(), "Inter").clicked() {
                        *pide = Some(Pide::Inter);
                    }
                    if let Some(l) = letra {
                        opcion(ui, pal, true, l);
                    }
                    if opcion(ui, pal, false, "Otra…").on_hover_text("Un archivo de letra: ttf u otf").clicked() {
                        *pide = Some(Pide::Letra);
                    }
                });
            }
            Bloque::Tamano => {
                let a = &mut self.aj.aspecto;
                let d = pasos(ui, "Mensajes", &format!("{:.1}", a.tam).replace('.', ",").replace(",0", ""));
                a.tam = (a.tam + d as f32 * 0.5).clamp(LETRA.0, LETRA.1);
                match pasos(ui, "Toda la ventana", &format!("{} %", a.zoom)) {
                    0 => {}
                    d => *pide = Some(Pide::Zoom(d)),
                }
            }
            Bloque::Densidad => {
                ui.horizontal_wrapped(|ui| {
                    // De menos a más aire.
                    for d in [Densidad::Compacta, Densidad::Normal, Densidad::Amplia] {
                        if opcion(ui, pal, self.aj.aspecto.densidad == d, d.nombre()).clicked() {
                            self.aj.aspecto.densidad = d;
                        }
                    }
                });
            }
            Bloque::Globos => {
                ui.horizontal_wrapped(|ui| {
                    for x in Globo::TODOS {
                        if opcion(ui, pal, self.aj.aspecto.globo == *x, x.nombre()).clicked() {
                            self.aj.aspecto.globo = *x;
                        }
                    }
                });
            }
            Bloque::Fondo => {
                let abierto = self.chats.iter().find(|c| c.jid == self.charla.jid).map(|c| c.nombre.clone());
                g.solo_chat &= abierto.is_some();
                if let Some(n) = abierto {
                    ui.horizontal_wrapped(|ui| {
                        if opcion(ui, pal, !g.solo_chat, "Todos los chats").clicked() {
                            g.solo_chat = false;
                        }
                        let n: String = if n.chars().count() > 18 { n.chars().take(17).chain(['…']).collect() } else { n };
                        if opcion(ui, pal, g.solo_chat, &format!("Solo {n}")).clicked() {
                            g.solo_chat = true;
                        }
                    });
                    ui.add_space(4.0);
                }
                let propio = self.fondo_propio().and_then(Fondo::lee);
                if !g.solo_chat && propio.is_some() {
                    ui.label(suave("El chat abierto tiene su propio fondo: ahí este cambio no se nota."));
                }
                let de_todos = self.aj.aspecto.fondo();
                let ya = if g.solo_chat { propio.clone() } else { Some(de_todos.clone()) };
                let f = ya.clone().unwrap_or(de_todos);
                let hay_foto = !f.foto.is_empty() && self.foto_fondo(&f.foto).is_some_and(|r| r.is_file());
                ui.horizontal_wrapped(|ui| {
                    if g.solo_chat && opcion(ui, pal, ya.is_none(), "Como los demás").clicked() {
                        *pide = Some(Pide::Fondo(None));
                    }
                    for x in Tapiz::TODOS {
                        // Sin ninguna elegida todavía, se elige con el botón de abajo.
                        if *x == Tapiz::Foto && !hay_foto {
                            continue;
                        }
                        let si = ya.as_ref().is_some_and(|y| y.tapiz == *x);
                        if opcion(ui, pal, si, x.nombre()).clicked() {
                            *pide = Some(if *x == Tapiz::Foto && si { Pide::Galeria(Para::Fondo) } else { Pide::Fondo(Some(Fondo { tapiz: *x, ..f.clone() })) });
                        }
                    }
                });
                if ya.as_ref().is_some_and(|y| y.tapiz == Tapiz::Foto) {
                    let d = pasos(ui, "Se nota", &format!("{} %", f.nota));
                    let nota = (i32::from(f.nota) + d * 5).clamp(i32::from(NOTA.0), i32::from(NOTA.1)) as u8;
                    if nota != f.nota {
                        *pide = Some(Pide::Fondo(Some(Fondo { nota, ..f })));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if boton(ui, "Elegir otro…").on_hover_text("De tu carpeta o de internet").clicked() {
                            *pide = Some(Pide::Galeria(Para::Fondo));
                        }
                        if boton(ui, "Sacar sus colores").clicked() {
                            *pide = Some(Pide::DeFoto);
                        }
                    });
                } else if boton(ui, "Elegir una imagen…").on_hover_text("De tu carpeta o de internet").clicked() {
                    *pide = Some(Pide::Galeria(Para::Fondo));
                }
            }
            Bloque::Franja => {
                let jid = self.fila_de.clone();
                let Some(nombre) = self.chats.iter().find(|c| c.jid == jid).map(|c| c.nombre.clone()) else {
                    ui.label(suave("Dale clic derecho a un chat de la lista y elige «Imagen en la lista…», o abre uno y vuelve aquí."));
                    return;
                };
                ui.add(egui::Label::new(egui::RichText::new(&nombre).font(tema::fuerte(14.5))).truncate());
                let Some(f) = self.del_chat(&jid).franja else {
                    if boton(ui, "Elegir una para este chat…").on_hover_text("De tu carpeta o de internet").clicked() {
                        *pide = Some(Pide::Galeria(Para::Franja(jid)));
                    }
                    ui.label(suave("Va detrás de este chat en la lista. Solo la ves tú. Para otro, clic derecho en él."));
                    return;
                };
                let mover = |x: u8, d: i32, (a, b): (u8, u8)| (i32::from(x) + d).clamp(i32::from(a), i32::from(b)) as u8;
                let nota = mover(f.nota, pasos(ui, "Se nota", &format!("{} %", f.nota)) * 5, (NOTA_FRANJA.0, NOTA_FRANJA.1));
                let visto = match f.alto {
                    0 => "arriba".into(),
                    50 => "centro".into(),
                    100 => "abajo".into(),
                    x => format!("{x} %"),
                };
                let alto = mover(f.alto, pasos(ui, "Parte que se ve", &visto) * 10, (0, 100));
                ui.horizontal_wrapped(|ui| {
                    if boton(ui, "Elegir otra…").clicked() {
                        *pide = Some(Pide::Galeria(Para::Franja(jid.clone())));
                    }
                    if boton(ui, "Quitar").clicked() {
                        self.pon_franja(&jid, None);
                    } else if (nota, alto) != (f.nota, f.alto) {
                        self.pon_franja(&jid, Some(Franja { nota, alto, ..f.clone() }));
                    }
                });
                ui.label(suave("Solo la ves tú. De un GIF o un video se ven los primeros 10 segundos. Para otro chat, clic derecho en él."));
            }
            Bloque::Personaje => {
                let a = &self.aj.aspecto;
                let (ya, hay) = (a.personaje, !a.figura.is_empty() && self.foto_fondo(&a.figura).is_some_and(|r| r.is_file()));
                ui.horizontal_wrapped(|ui| {
                    for x in Personaje::TODOS {
                        let nombre = if *x == Personaje::Propio && hay { "El tuyo" } else { x.nombre() };
                        if opcion(ui, pal, ya == *x, nombre).clicked() {
                            if *x == Personaje::Propio && (ya == *x || !hay) {
                                *pide = Some(Pide::Galeria(Para::Figura));
                            } else {
                                self.aj.aspecto.personaje = *x;
                            }
                        }
                    }
                });
                if ya != Personaje::Nadie {
                    let a = &mut self.aj.aspecto;
                    let d = pasos(ui, "Tamaño", &format!("{} %", a.figura_tam));
                    a.figura_tam = (i32::from(a.figura_tam) + d * 10).clamp(i32::from(FIGURA.0), i32::from(FIGURA.1)) as u8;
                }
                if ya == Personaje::Propio && boton(ui, "Elegir otro…").clicked() {
                    *pide = Some(Pide::Galeria(Para::Figura));
                }
                ui.label(suave("Una imagen, un GIF o un video corto. Sale cuando no hay un chat abierto; al vincular y con la ventana bloqueada sigue IDK."));
            }
            Bloque::Saludo => {
                let ya = self.aj.aspecto.con_saludo;
                ui.horizontal_wrapped(|ui| {
                    for (t, si) in [("Con texto", true), ("Sin texto", false)] {
                        if opcion(ui, pal, ya == si, t).clicked() {
                            self.aj.aspecto.con_saludo = si;
                        }
                    }
                });
                if !ya {
                    ui.label(suave("No dice nada. Lo que hayas escrito se guarda."));
                    return;
                }
                for (i, t) in SALUDO.into_iter().enumerate() {
                    let e = a_mano(ui.add(egui::TextEdit::singleline(&mut self.aj.aspecto.saludo[i]).hint_text(suave(t)).char_limit(TOPE_SALUDO).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 5))));
                    g.teclea |= e.has_focus();
                    g.escribe |= e.has_focus();
                }
                ui.label(suave("En blanco, dice lo de siempre."));
            }
            Bloque::Musica => self.pinta_musica(ui, pal, pide),
            Bloque::Icono => {
                let ya = self.aj.aspecto.icono.clone();
                if self.icono.as_ref().is_none_or(|i| i.0 != ya) {
                    let i = crate::icono::muestra(self.aj.carpeta.as_deref(), &ya);
                    self.icono = Some((ya.clone(), ui.ctx().load_texture("icono", i, egui::TextureOptions::LINEAR)));
                }
                ui.horizontal(|ui| {
                    if let Some((_, t)) = &self.icono {
                        ui.add(egui::Image::new((t.id(), vec2(64.0, 64.0))).alt_text(if ya.is_empty() { "El icono es IDK" } else { "El icono es el tuyo" }));
                    }
                    ui.vertical(|ui| {
                        if boton(ui, if ya.is_empty() { "Elegir una imagen…" } else { "Elegir otra…" }).clicked() {
                            *pide = Some(Pide::Icono);
                        }
                        if !ya.is_empty() && boton(ui, "Volver a IDK").clicked() {
                            self.aj.aspecto.icono.clear();
                        }
                    });
                });
                ui.label(suave(if cfg!(windows) {
                    "Sale en la ventana, junto al reloj y en los avisos. El acceso directo de Windows sigue con IDK."
                } else {
                    "Sale junto al reloj, en los avisos y en el menú. El menú puede tardar en enterarse, hasta que vuelvas a iniciar sesión."
                }));
            }
            Bloque::Mas => {
                ui.horizontal_wrapped(|ui| {
                    for (t, p) in [("Exportar…", Pide::Exportar), ("Importar…", Pide::Importar)] {
                        if boton(ui, t).clicked() {
                            *pide = Some(p);
                        }
                    }
                });
                ui.label(suave("Un archivo con lo que usas ahora y tus atajos. Lo propio de cada chat, la letra, la música y el icono no van."));
            }
            Bloque::Fabrica => {
                ui.horizontal_wrapped(|ui| {
                    for (t, p) in [("Atajos del teclado…", Pide::Atajos), ("Dejar todo como venía…", Pide::Fabrica)] {
                        if boton(ui, t).clicked() {
                            *pide = Some(p);
                        }
                    }
                });
            }
        }
    }

    fn pinta_musica(&mut self, ui: &mut Ui, pal: Paleta, pide: &mut Option<Pide>) {
        let suave = |t: &str| egui::RichText::new(t).color(pal.tenue);
        let Some(ruta) = self.aj.musica.ruta.clone() else {
            if boton(ui, "Elegir una canción…").clicked() {
                *pide = Some(Pide::Cancion);
            }
            ui.label(suave("Se repite mientras la ventana está abierta. Se calla sola con las notas de voz, los videos y al grabar."));
            return;
        };
        let nombre = ruta.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        ui.add(egui::Label::new(egui::RichText::new(&nombre).font(tema::fuerte(14.5))).truncate()).on_hover_text(&nombre);
        let m = &mut self.aj.musica;
        let mut guarda = false;
        ui.horizontal_wrapped(|ui| {
            if boton(ui, if m.si { "Pausar" } else { "Poner" }).clicked() {
                (m.si, guarda) = (!m.si, true);
            }
            if boton(ui, "Cambiar…").clicked() {
                *pide = Some(Pide::Cancion);
            }
            if boton(ui, "Quitar").clicked() {
                (m.ruta, m.si, guarda) = (None, false, true);
            }
        });
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label("Volumen");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_sized(vec2(46.0, 24.0), egui::Label::new(format!("{} %", m.volumen)));
                // El riel va del color del panel: sin esto no se ve lo que falta.
                ui.visuals_mut().widgets.inactive.bg_fill = pal.linea;
                ui.spacing_mut().slider_width = ui.available_width() - 12.0;
                let e = a_mano(ui.add(egui::Slider::new(&mut m.volumen, 0..=100).show_value(false).trailing_fill(true)));
                // Mientras se arrastra se oye, pero no se escribe el disco.
                guarda |= e.drag_stopped() || (e.changed() && !e.dragged());
            });
        });
        ui.horizontal_wrapped(|ui| {
            for (t, si) in [("Suena siempre", false), ("Solo con la ventana delante", true)] {
                if opcion(ui, pal, m.delante == si, t).clicked() && m.delante != si {
                    (m.delante, guarda) = (si, true);
                }
            }
        });
        ui.label(suave("Se calla sola con las notas de voz, los videos, al grabar y con la ventana bloqueada."));
        if guarda {
            self.guarda_ajustes();
        }
    }

    fn pinta_colores(&mut self, ui: &mut Ui, g: &mut Gusto, pal: Paleta, pide: &mut Option<Pide>) {
        let arriba = ui.cursor().min;
        // Tinta y Papel no se tocan: al mover un color nace uno propio.
        let mut c = self.aj.aspecto.propio.filter(|_| self.aj.modo == Modo::Propio).unwrap_or_else(|| Colores::de_paleta(&pal));
        let mut cambio = false;
        for (k, (t, que)) in [("Fondo", "Detrás de los mensajes"), ("Panel", "La lista de chats y los globos que recibes"), ("Letra", "Textos y bordes"), ("Resalte", "Tus globos, el chat abierto y los contadores")].into_iter().enumerate() {
            let x = [&mut c.fondo, &mut c.panel, &mut c.texto, &mut c.realce].into_iter().nth(k).expect("son cuatro");
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(t).on_hover_text(que);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let e = a_mano(ui.add(egui::TextEdit::singleline(&mut g.hex[k]).desired_width(88.0).char_limit(9).margin(egui::Margin::symmetric(8, 4))));
                    if e.changed()
                        && let Some(n) = aspecto::de_hex(&g.hex[k])
                    {
                        (*x, cambio) = (n, true);
                    }
                    // A medio escribir no cambia nada; al salir se ve el que quedó.
                    if e.lost_focus() {
                        g.hex[k] = aspecto::hex(*x);
                    }
                    let mut rgb = [x.r(), x.g(), x.b()];
                    let b = ui.color_edit_button_srgb(&mut rgb).on_hover_text(que);
                    // Con borde, o el del panel no se vería.
                    ui.painter().rect_stroke(b.rect, 4, Stroke::new(1.0, pal.tenue), StrokeKind::Outside);
                    if b.changed() {
                        (*x, cambio) = (Color32::from_rgb(rgb[0], rgb[1], rgb[2]), true);
                        g.hex[k] = aspecto::hex(*x);
                    }
                });
            });
        }
        if cambio {
            *pide = Some(Pide::Colores(c));
        }
        if std::mem::take(&mut g.asoma) {
            ui.scroll_to_rect(Rect::from_min_max(arriba, ui.min_rect().max), None);
        }
        if c.arreglados() != c {
            ui.label(egui::RichText::new("Con esos colores no se leía bien: se ajustó la letra o el panel.").color(pal.tenue));
        }
    }
}

/// Uno de los que salieron de una imagen.
fn sacado(i: usize, colores: Colores) -> Tema {
    let nombre = ["Oscuro", "Claro", "Oscuro 2", "Claro 2"][i % 4];
    Tema { modo: Modo::Propio, colores, nombre: nombre.into(), mio: false }
}

enum Pide {
    Deshacer,
    Rehacer,
    Tema(Tema),
    Paquete(Box<Paquete>),
    ComoVenia,
    Fabrica,
    Inter,
    Letra,
    Zoom(i32),
    Colores(Colores),
    /// Guardar lo que se ve con ese nombre; `true`, sin pisar a otro.
    Guarda(String, bool),
    /// Un tema propio con lo que se ve, listo para cambiarlo.
    Nuevo,
    Llama(String),
    Borra,
    DeImagen,
    DePantalla,
    /// De la foto que hay de fondo.
    DeFoto,
    Fondo(Option<Fondo>),
    /// Elegir una imagen para eso.
    Galeria(Para),
    Cancion,
    Icono,
    Atajos,
    Exportar,
    Importar,
}
