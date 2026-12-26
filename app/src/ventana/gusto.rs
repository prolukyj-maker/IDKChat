//! «Personalizar»: un panel a la derecha, para ver los cambios en el chat
//! mientras se hacen.

use super::*;
use super::teclado::{coincide, suelta_foco};
use crate::aspecto::{self, Aspecto, Colores, Densidad, FOTO, Fondo, Globo, LETRA, Letra, MUESTRAS, NOTA, Paquete, Tapiz, Temas, Traido, ZOOM};
use crate::atajos::{Atajos, Cosa};
use std::sync::mpsc::TryRecvError;

/// Las partes del panel.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum Seccion {
    #[default]
    Temas,
    Colores,
    Letra,
    Mensajes,
    Fondo,
    Mas,
}
const SECCIONES: [(Seccion, &str); 6] = [(Seccion::Temas, "Temas"), (Seccion::Colores, "Colores"), (Seccion::Letra, "Letra"), (Seccion::Mensajes, "Mensajes"), (Seccion::Fondo, "Fondo"), (Seccion::Mas, "Más")];

#[derive(Clone, Copy, PartialEq)]
enum Bloque {
    Listos,
    Mios,
    Colores,
    Imagen,
    Letra,
    Tamano,
    Densidad,
    Globos,
    Fondo,
    Mas,
}
/// Dónde va cada cosa, su título y con qué otras palabras se la busca.
const BLOQUES: [(Bloque, Seccion, &str, &str); 10] = [
    (Bloque::Listos, Seccion::Temas, "Temas listos", "tinta papel oscuro claro noche modo muestras periodico cianotipo riso pizarra brasa lluvia sakura"),
    (Bloque::Mios, Seccion::Temas, "Tus temas", "guardar nombre propio borrar mi tema"),
    (Bloque::Colores, Seccion::Colores, "Colores a mano", "fondo panel letra resalte hexadecimal propio"),
    (Bloque::Imagen, Seccion::Colores, "Sacar los colores de una imagen", "fondo de pantalla escritorio foto wallpaper"),
    (Bloque::Letra, Seccion::Letra, "Letra", "fuente tipografia inter"),
    (Bloque::Tamano, Seccion::Letra, "Tamaño", "grande pequeño zoom letra mensajes ventana agrandar"),
    (Bloque::Densidad, Seccion::Mensajes, "Densidad", "espacio aire compacta normal amplia mensajes"),
    (Bloque::Globos, Seccion::Mensajes, "Globos", "forma esquinas manga redondos rectos mensajes"),
    (Bloque::Fondo, Seccion::Fondo, "Fondo del chat", "foto imagen puntos rayas liso trama solo este"),
    (Bloque::Mas, Seccion::Mas, "Y además", "atajos exportar importar archivo como venia fabrica restaurar"),
];

/// Un tema puesto para verlo, sin aceptarlo ni guardarlo.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Prueba {
    pub(super) modo: Modo,
    pub(super) colores: Colores,
    pub(super) nombre: String,
    /// Es uno de los guardados por la persona.
    mio: bool,
}
impl Prueba {
    pub(super) fn paleta(&self) -> Paleta {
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
    /// El fondo propio del chat abierto.
    chat: Option<String>,
}
impl Estado {
    fn fotos(&self) -> impl Iterator<Item = String> {
        [Some(self.aspecto.foto.clone()), self.chat.as_deref().and_then(Fondo::lee).map(|f| f.foto)].into_iter().flatten().filter(|f| !f.is_empty())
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
    nota: String,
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
    /// Arrastrando un color: todo el gesto es un solo paso.
    arrastra: bool,
}

/// Una opción de varias, que se ve elegida como los chats.
fn opcion(ui: &mut Ui, pal: Paleta, si: bool, t: &str) -> egui::Response {
    let b = egui::Button::new(egui::RichText::new(t).color(if si { pal.sobre_realce } else { pal.texto })).fill(if si { pal.realce } else { Color32::TRANSPARENT });
    a_mano(ui.add(b))
}
fn boton(ui: &mut Ui, t: &str) -> egui::Response {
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

impl Ventana {
    /// Aplica colores y tamaños, y vuelve a medir los mensajes.
    pub(super) fn viste(&mut self, ctx: &egui::Context) {
        tema::aplica(ctx, self.pal());
        ctx.set_zoom_factor(self.aj.aspecto.escala());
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
        self.prueba = None;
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
        let c = self.prueba.as_ref().map(|p| p.colores).or(self.aj.aspecto.propio);
        if let (Some(g), Some(c)) = (&mut self.gusto, c) {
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
        self.pon_hex();
    }
    /// Cierra el panel. Lo que se estaba probando no se queda.
    pub(super) fn cierra_gusto(&mut self, ctx: &egui::Context) {
        if self.prueba.take().is_some() {
            self.viste(ctx);
        }
        let Some(g) = self.gusto.take() else { return };
        if g.arrastra {
            self.guarda_ajustes();
        }
        self.limpia_fotos(g.fotos);
    }

    // ── Deshacer ─────────────────────────────────────────────────────────
    fn estado(&self) -> Estado {
        Estado { modo: self.aj.modo, aspecto: self.aj.aspecto.clone(), temas: self.aj.temas.clone(), atajos: self.aj.atajos.guarda(), chat: self.fondo_propio().map(str::to_owned) }
    }
    /// Si algo cambió desde `antes`: se ve, se guarda y se puede deshacer.
    fn asienta(&mut self, ctx: &egui::Context, antes: Estado) {
        let ya = self.estado();
        if ya == antes {
            return;
        }
        let abajo = ctx.input(|i| i.pointer.any_down());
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
        // Lo que se está probando es lo primero que se quita.
        if self.prueba.take().is_some() {
            self.pon_hex();
            self.viste(ctx);
            if !rehace {
                return;
            }
        }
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
        if e.chat.as_deref() != self.fondo_propio() {
            self.pon_fondo_chat(e.chat);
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
            let suya = |c: &Chat| c.fondo.as_deref().and_then(Fondo::lee).is_some_and(|x| x.foto == f);
            if self.aj.aspecto.foto != f && !self.chats.iter().any(suya) {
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
    fn pon_fondo_chat(&mut self, fondo: Option<String>) {
        let chat = self.charla.jid.clone();
        if let Some(c) = self.chats.iter_mut().find(|c| c.jid == chat) {
            c.fondo.clone_from(&fondo);
            self.motor.manda(Orden::Fondo { chat, fondo });
        }
    }
    /// `None`: que ese chat vuelva a ser como los demás.
    fn pon_fondo(&mut self, solo_chat: bool, f: Option<Fondo>) {
        match (solo_chat, f) {
            (true, f) => self.pon_fondo_chat(f.map(|f| f.escribe())),
            (false, Some(f)) => self.aj.aspecto.pon_fondo(f),
            _ => {}
        }
    }

    // ── Temas ────────────────────────────────────────────────────────────
    /// Se queda con el que se estaba probando.
    fn acepta(&mut self, ctx: &egui::Context) {
        let Some(p) = self.prueba.take() else { return };
        let antes = self.estado();
        self.aj.modo = p.modo;
        if p.modo == Modo::Propio {
            self.aj.aspecto.propio = Some(p.colores);
            self.aj.temas.actual = p.mio.then(|| p.nombre.clone());
        }
        self.asienta(ctx, antes);
        self.pon_hex();
        self.viste(ctx);
        if let Some(g) = &mut self.gusto {
            g.nota = format!("Listo: «{}»", p.nombre);
        }
    }
    fn prueba(&mut self, ctx: &egui::Context, p: Prueba) {
        // Otra vez el mismo es «Usarlo».
        if self.prueba.as_ref() == Some(&p) {
            return self.acepta(ctx);
        }
        self.prueba = Some(p);
        self.pon_hex();
        self.viste(ctx);
        if let Some(g) = &mut self.gusto {
            g.nota.clear();
        }
    }

    // ── Archivos ─────────────────────────────────────────────────────────
    /// Algo lento en otro hilo; la ventana recoge lo que salga.
    fn aparte(&mut self, ctx: &egui::Context, f: impl FnOnce() -> Traido + Send + 'static) {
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
    fn pide_foto(&mut self, ctx: &egui::Context) {
        self.trae(ctx, |d| d.set_title("Foto para el fondo").add_filter("Imágenes", &["jpg", "jpeg", "png", "webp"]).pick_file().map_or(Traido::Nada, |r| Traido::Foto(aspecto::lee_foto(&r))));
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
        let t = self.paquete().escribe();
        self.trae(ctx, move |d| {
            d.set_title("Exportar tu aspecto").set_file_name("aspecto-idkchat.json").add_filter("Aspecto de IDKChat", &["json"]).save_file().map_or(Traido::Nada, |r| Traido::Guardado(std::fs::write(&r, t).map(|()| r).map_err(|e| e.to_string())))
        });
    }
    pub(super) fn paquete(&self) -> Paquete {
        let aspecto = Aspecto { foto: FOTO.into(), ..self.aj.aspecto.clone() };
        let foto = (aspecto.tapiz == Tapiz::Foto).then(|| std::fs::read(self.foto_fondo(&self.aj.aspecto.foto)?).ok()).flatten();
        Paquete { modo: self.aj.modo, aspecto, atajos: self.aj.atajos.guarda(), foto }
    }
    fn foto_fondo(&self, nombre: &str) -> Option<PathBuf> {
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
            t => t,
        };
        if matches!(t, Traido::Colores(Ok(_))) && self.gusto.is_none() {
            self.abre_gusto_en(Seccion::Colores, false);
        }
        let antes = self.estado();
        let r = match t {
            Traido::Nada | Traido::Programa(_) | Traido::Modelo(_) => return,
            Traido::Foto(r) => r.and_then(|d| self.pon_foto(&d)).map(|foto| {
                let solo = self.gusto.as_ref().is_some_and(|g| g.solo_chat);
                let nota = if solo { self.fondo_ya().nota } else { self.aj.aspecto.nota };
                self.pon_fondo(solo, Some(Fondo { tapiz: Tapiz::Foto, foto, nota }));
                String::new()
            }),
            Traido::Letra(r) => r.and_then(|l| self.pon_letra(ctx, l)).map(|()| String::new()),
            Traido::Colores(r) => r.and_then(|v| {
                let uno = *v.first().ok_or("esa imagen no tiene colores")?;
                if let Some(g) = &mut self.gusto {
                    (g.sacados, g.seccion) = (v, Seccion::Colores);
                    g.buscar.clear();
                }
                self.prueba(ctx, sacado(0, uno));
                Ok(String::new())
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
        let t = r.unwrap_or_else(|e| format!("No se pudo: {e}"));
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
        let antes = self.estado();
        self.prueba = None;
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
        if a.letra != self.aj.aspecto.letra {
            if let Some(l) = a.letra.take() {
                nota = format!("Usaba la letra «{l}», que no viene en el archivo. Si la tienes, elígela en «Otra…».");
            }
            self.quita_letra(ctx);
        }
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
        self.prueba = None;
        self.quita_letra(ctx);
        self.aj.aspecto = Aspecto::default();
        self.aj.temas.actual = None;
        if self.aj.modo == Modo::Propio {
            self.aj.modo = Modo::Tinta;
        }
        self.asienta(ctx, antes);
    }

    // ── El fondo de la conversación ──────────────────────────────────────
    pub(super) fn pinta_fondo(&mut self, ui: &Ui, r: Rect) {
        let pal = self.pal();
        let p = ui.painter().with_clip_rect(r);
        p.rect_filled(r, 0, pal.fondo);
        let fondo = self.fondo_ya();
        match fondo.tapiz {
            Tapiz::Puntos => tema::pinta_trama(&p, &self.trama, r, 16.0, pal.trama),
            Tapiz::Rayas => {
                let t = self.rayas.get_or_insert_with(|| tema::rayas(ui.ctx()));
                tema::pinta_trama(&p, t, r, 20.0, pal.trama);
            }
            Tapiz::Liso => {}
            Tapiz::Foto => {
                let lado = r.width().max(r.height()) * ui.ctx().pixels_per_point();
                if let Some(f) = self.foto_fondo(&fondo.foto)
                    && let Some(i) = self.imagenes.archivo(&f, lado)
                {
                    burbuja::pinta_foto(&p, r, i.cuadro(ui.ctx()), i.tam, 0, false);
                    // Un velo del color del fondo, para que los mensajes manden.
                    p.rect_filled(r, 0, pal.fondo.gamma_multiply(1.0 - f32::from(fondo.nota) / 100.0));
                }
            }
        }
    }

    // ── El panel ─────────────────────────────────────────────────────────
    pub(super) fn pinta_gusto(&mut self, ctx: &egui::Context) {
        let Some(mut g) = self.gusto.take() else { return };
        let abajo = ctx.input(|i| i.pointer.any_down());
        if g.arrastra && !abajo {
            g.arrastra = false;
            self.guarda_ajustes();
        }
        let pal = self.pal();
        let antes = self.estado();
        let pantalla = ctx.content_rect();
        let mut cierra = false;
        let mut pide = None;
        if !g.escribe && g.trae.is_none() && !g.de_fabrica {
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
        let r = egui::Modal::new(egui::Id::unique("gusto")).area(area).backdrop_color(Color32::TRANSPARENT).frame(egui::Frame::popup(&ctx.global_style()).inner_margin(18)).show(ctx, |ui| {
            let w = 350.0f32.min(pantalla.width() - 64.0);
            ui.set_width(w);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Personalizar").font(tema::titulo(if w < 330.0 { 17.0 } else { 22.0 })));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (t, si, p) in [("Rehacer", !g.rehacer.is_empty(), Pide::Rehacer), ("Deshacer", !g.pasos.is_empty() || self.prueba.is_some(), Pide::Deshacer)] {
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
                    0 => "Cambia colores, letra, tamaños y fondo, y deja los atajos de fábrica.".to_owned(),
                    1 => "Cambia colores, letra, tamaños y fondo, y trae 1 atajo propio.".into(),
                    n => format!("Cambia colores, letra, tamaños y fondo, y trae {n} atajos propios."),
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
                ui.label(egui::RichText::new("Se quitan tus colores, tu letra y tu foto de fondo. Se quedan los temas que guardaste, el fondo propio de cada chat y los atajos. Se puede deshacer mientras no cierres este panel.").color(pal.tenue));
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
            let alto = (pantalla.height() - 262.0 - if g.nota.is_empty() { 0.0 } else { 44.0 }).max(120.0);
            // Una por sección: al cambiar se empieza desde arriba.
            egui::ScrollArea::vertical().id_salt((g.seccion as u8, q.is_empty())).max_height(alto).min_scrolled_height(alto).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(w - 12.0);
                let mut hubo = false;
                for (b, s, t, palabras) in BLOQUES {
                    if if q.is_empty() { s == g.seccion } else { coincide(&format!("{t} {palabras}"), &q) } {
                        hubo = true;
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new(t).font(tema::fuerte(12.5)).color(pal.tenue));
                        self.pinta_bloque(ui, &mut g, b, pal, &mut pide);
                    }
                }
                if !hubo {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| ui.label(egui::RichText::new("Nada con ese nombre").color(pal.tenue)));
                }
            });
            ui.add_space(4.0);
            if !g.nota.is_empty() {
                ui.label(egui::RichText::new(&g.nota).color(pal.tenue));
            }
            ui.horizontal_wrapped(|ui| match &self.prueba {
                Some(p) => {
                    if ui.button("Usarlo").clicked() {
                        pide = Some(Pide::Acepta);
                    }
                    if ui.button("Volver").clicked() {
                        pide = Some(Pide::Suelta);
                    }
                    ui.label(egui::RichText::new(format!("Probando «{}»", p.nombre)).color(pal.tenue));
                }
                None => cierra = ui.button("Cerrar").clicked(),
            });
        });
        // Una sola vez: preguntarlo se queda con el Esc.
        let sale = r.should_close();
        if sale && (g.trae.take().is_some() || std::mem::take(&mut g.de_fabrica)) {
            // Esc aquí es «Cancelar», no cerrar el panel.
        } else if sale && self.prueba.is_some() {
            pide = Some(Pide::Suelta);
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
            self.cierra_gusto(ctx);
            suelta_foco(ctx);
            self.enfocar = self.zona == Zona::Escribir && !self.charla.jid.is_empty();
        }
    }

    fn haz_gusto(&mut self, ctx: &egui::Context, p: Pide) {
        let antes = self.estado();
        match p {
            Pide::Deshacer => return self.deshace(ctx, false),
            Pide::Rehacer => return self.deshace(ctx, true),
            Pide::Prueba(p) => return self.prueba(ctx, p),
            Pide::Acepta | Pide::Suelta => {
                if matches!(p, Pide::Acepta) {
                    self.acepta(ctx);
                } else {
                    self.prueba = None;
                    self.pon_hex();
                    self.viste(ctx);
                }
                // El botón que tenía el foco ya no está.
                if let Some(g) = self.gusto.as_mut().filter(|_| ctx.memory(|m| m.focused().is_none_or(|f| ctx.read_response(f).is_none()))) {
                    g.nuevo = true;
                }
                return;
            }
            Pide::Paquete(p) => return self.usa_paquete(ctx, *p),
            Pide::ComoVenia => return self.como_venia(ctx),
            Pide::Zoom(d) => return self.agranda(ctx, d),
            Pide::Letra => return self.pide_letra(ctx),
            Pide::Foto => return self.pide_foto(ctx),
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
            // Editar lo que se probaba es quedárselo.
            Pide::Colores(c) => {
                match self.prueba.take() {
                    Some(p) => self.aj.temas.actual = p.mio.then_some(p.nombre),
                    None if self.aj.modo != Modo::Propio => self.aj.temas.actual = None,
                    None => {}
                }
                (self.aj.modo, self.aj.aspecto.propio) = (Modo::Propio, Some(c));
                self.viste(ctx);
            }
            Pide::Guarda(n) => {
                let c = self.prueba.take().map_or_else(|| self.aj.aspecto.propio.filter(|_| self.aj.modo == Modo::Propio).unwrap_or_else(|| Colores::de_paleta(&self.aj.paleta())), |p| p.colores);
                let r = self.aj.temas.pon(&n, c);
                if r.is_ok() {
                    (self.aj.modo, self.aj.aspecto.propio) = (Modo::Propio, Some(c));
                }
                self.dice_tema(r.map(|()| "Guardado"));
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
                    format!("{t}: «{n}»")
                }
                Err(e) => format!("No se pudo: {e}"),
            };
        }
    }

    /// Las muestras de unos temas; tocar una la prueba.
    fn tarjetas(&self, ui: &mut Ui, pal: Paleta, v: Vec<Prueba>, pide: &mut Option<Pide>) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for p in v {
                let puesto = match &self.prueba {
                    Some(x) => *x == p,
                    None if p.modo != Modo::Propio => self.aj.modo == p.modo,
                    None => self.aj.modo == Modo::Propio && if p.mio { self.aj.temas.actual.as_ref() == Some(&p.nombre) } else { self.aj.temas.actual.is_none() && self.aj.aspecto.propio == Some(p.colores) },
                };
                if tarjeta(ui, pal, &p.nombre, p.paleta(), puesto).clicked() && !(puesto && self.prueba.is_none()) {
                    *pide = Some(Pide::Prueba(p));
                }
            }
        });
    }

    fn pinta_bloque(&mut self, ui: &mut Ui, g: &mut Gusto, b: Bloque, pal: Paleta, pide: &mut Option<Pide>) {
        let suave = |t: &str| egui::RichText::new(t).color(pal.tenue);
        match b {
            Bloque::Listos => {
                let de_modo = [(Modo::Tinta, "Tinta"), (Modo::Papel, "Papel")].map(|(modo, n)| Prueba { modo, colores: Colores::de_paleta(&modo.paleta()), nombre: n.into(), mio: false });
                let v = de_modo.into_iter().chain(MUESTRAS[2..].iter().map(|(n, c)| Prueba { modo: Modo::Propio, colores: *c, nombre: (*n).into(), mio: false })).collect();
                self.tarjetas(ui, pal, v, pide);
                ui.label(suave("Toca uno para verlo puesto. Se queda solo si le das «Usarlo»."));
            }
            Bloque::Mios => {
                let mut v: Vec<Prueba> = self.aj.temas.lista.iter().map(|(n, c)| Prueba { modo: Modo::Propio, colores: *c, nombre: n.clone(), mio: true }).collect();
                let actual = self.aj.temas.actual.clone();
                // Unos colores sin nombre también son un tema al que volver.
                if let Some(c) = self.aj.aspecto.propio.filter(|c| actual.is_none() && !MUESTRAS.iter().any(|m| m.1 == *c) && !g.sacados.contains(c)) {
                    v.push(Prueba { modo: Modo::Propio, colores: c, nombre: "Sin guardar".into(), mio: false });
                }
                if v.is_empty() {
                    ui.label(suave("Todavía no hay. Ponle nombre a lo que ves ahora y quedará aquí."));
                } else {
                    self.tarjetas(ui, pal, v, pide);
                }
                let en_uso = actual.filter(|_| self.aj.modo == Modo::Propio && self.prueba.is_none());
                if let Some(n) = en_uso.as_ref().filter(|n| self.aj.temas.busca(n) != self.aj.aspecto.propio) {
                    ui.label(suave(&format!("«{n}» tiene cambios sin guardar.")));
                }
                ui.horizontal(|ui| {
                    let pista = en_uso.clone().unwrap_or_else(|| "Nombre".into());
                    let e = a_mano(ui.add(egui::TextEdit::singleline(&mut g.nombre).hint_text(suave(&pista)).char_limit(24).desired_width(ui.available_width() - 104.0).margin(egui::Margin::symmetric(8, 5))));
                    g.escribe |= e.has_focus() && !g.nombre.is_empty();
                    let enter = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if boton(ui, "Guardar").on_hover_text("Los colores que ves ahora, con ese nombre").clicked() || enter {
                        // En blanco, guarda los cambios del que está en uso.
                        *pide = Some(Pide::Guarda(if g.nombre.trim().is_empty() { en_uso.clone().unwrap_or_default() } else { g.nombre.clone() }));
                    }
                });
                if let Some(n) = en_uso {
                    ui.horizontal_wrapped(|ui| {
                        if a_mano(ui.add_enabled(!g.nombre.trim().is_empty(), egui::Button::new("Cambiarle el nombre"))).on_disabled_hover_text("Escribe antes el nombre nuevo").clicked() {
                            *pide = Some(Pide::Llama(g.nombre.clone()));
                        }
                        if boton(ui, &format!("Borrar «{n}»")).clicked() {
                            *pide = Some(Pide::Borra);
                        }
                    });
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
                    self.tarjetas(ui, pal, g.sacados.iter().enumerate().map(|(i, c)| sacado(i, *c)).collect(), pide);
                    ui.label(suave("Si te gusta uno, úsalo y guárdalo con nombre en «Temas»."));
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
                        let si = ya.as_ref().is_some_and(|y| y.tapiz == *x);
                        if opcion(ui, pal, si, x.nombre()).clicked() {
                            *pide = Some(if *x == Tapiz::Foto && (si || !hay_foto) { Pide::Foto } else { Pide::Fondo(Some(Fondo { tapiz: *x, ..f.clone() })) });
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
                        if boton(ui, "Cambiar la foto…").clicked() {
                            *pide = Some(Pide::Foto);
                        }
                        if boton(ui, "Sacar sus colores").clicked() {
                            *pide = Some(Pide::DeFoto);
                        }
                    });
                }
            }
            Bloque::Mas => {
                ui.horizontal_wrapped(|ui| {
                    for (t, p) in [("Atajos…", Pide::Atajos), ("Exportar…", Pide::Exportar), ("Importar…", Pide::Importar), ("Como venía…", Pide::Fabrica)] {
                        if boton(ui, t).clicked() {
                            *pide = Some(p);
                        }
                    }
                });
                ui.label(suave("Exportar guarda lo que usas ahora y tus atajos, para llevarlo a otro equipo. Los fondos de cada chat no van."));
            }
        }
    }

    fn pinta_colores(&mut self, ui: &mut Ui, g: &mut Gusto, pal: Paleta, pide: &mut Option<Pide>) {
        let propio = match &self.prueba {
            Some(p) => Some(p.colores).filter(|_| p.modo == Modo::Propio),
            None => self.aj.aspecto.propio.filter(|_| self.aj.modo == Modo::Propio),
        };
        let Some(mut c) = propio else {
            ui.label(egui::RichText::new("Tinta y Papel no se cambian, pero puedes hacer tu tema a partir de lo que ves.").color(pal.tenue));
            if boton(ui, "Hacer mi tema").clicked() {
                *pide = Some(Pide::Colores(Colores::de_paleta(&pal)));
            }
            return;
        };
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
        if c.arreglados() != c {
            ui.label(egui::RichText::new("Con esos colores no se leía bien: se ajustó la letra o el panel.").color(pal.tenue));
        }
    }
}

/// Uno de los que salieron de una imagen.
fn sacado(i: usize, colores: Colores) -> Prueba {
    let nombre = ["Oscuro", "Claro", "Oscuro 2", "Claro 2"][i % 4];
    Prueba { modo: Modo::Propio, colores, nombre: nombre.into(), mio: false }
}

enum Pide {
    Deshacer,
    Rehacer,
    Prueba(Prueba),
    Acepta,
    Suelta,
    Paquete(Box<Paquete>),
    ComoVenia,
    Fabrica,
    Inter,
    Letra,
    Zoom(i32),
    Colores(Colores),
    /// Guardar lo que se ve con ese nombre.
    Guarda(String),
    Llama(String),
    Borra,
    DeImagen,
    DePantalla,
    /// De la foto que hay de fondo.
    DeFoto,
    Fondo(Option<Fondo>),
    Foto,
    Atajos,
    Exportar,
    Importar,
}
