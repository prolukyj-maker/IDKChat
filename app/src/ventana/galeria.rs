//! La galería: elegir un fondo de una carpeta o buscarlo en internet.

use super::gusto::{boton, opcion};
use super::teclado::suelta_foco;
use super::*;
use crate::aspecto::{self, Traido};
use crate::nebula::{self, Busqueda, Hallado, Medida, Sitio, Suelto, VISTAS};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

/// Dónde va lo que se elija.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Para {
    /// Detrás de los mensajes, de todos los chats o del abierto.
    Fondo,
    /// Detrás de los mensajes de ese chat.
    FondoDe(String),
    /// Detrás de ese chat en la lista.
    Franja(String),
    /// En el lugar de IDK.
    Figura,
}

// ── Miniaturas ───────────────────────────────────────────────────────────
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Mini {
    Archivo(PathBuf),
    Red(Sitio, String),
}
#[derive(Default)]
struct Cola {
    /// Lo que está a la vista y todavía no se ha leído. El último va primero.
    faltan: Vec<Mini>,
    en_curso: HashSet<Mini>,
    fin: bool,
}
struct Hecha {
    /// `None`: no se puede ver.
    tex: Option<egui::TextureHandle>,
    usada: u64,
}
/// Solo se lee lo que se está viendo, aparte de las fotos del chat, y al cerrar
/// la galería no queda nada en memoria.
struct Miniaturas {
    cola: Arc<(Mutex<Cola>, Condvar)>,
    llegan: Receiver<(Mini, Option<egui::ColorImage>)>,
    todas: HashMap<Mini, Hecha>,
    faltan: Vec<Mini>,
    vuelta: u64,
}
const LADO: u32 = 320;
const CABEN: usize = 160;
impl Miniaturas {
    fn nuevas(ctx: &egui::Context) -> Self {
        let cola = Arc::new((Mutex::new(Cola::default()), Condvar::new()));
        let (tx, llegan) = channel();
        // Una de 4K ocupa decenas de megas mientras se achica: de a dos.
        for _ in 0..2 {
            let (cola, tx, ctx) = (cola.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                'lee: loop {
                    let m = {
                        let mut c = cola.0.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if c.fin {
                                break 'lee;
                            }
                            if let Some(m) = c.faltan.pop() {
                                c.en_curso.insert(m.clone());
                                break m;
                            }
                            c = cola.1.wait(c).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    let i = match &m {
                        Mini::Archivo(r) => crate::imagenes::miniatura(r, LADO),
                        Mini::Red(s, u) => nebula::miniatura(*s, u, LADO),
                    };
                    if tx.send((m, i.ok())).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                // El último en irse apaga la luz: las imágenes grandes dejan mucho hueco.
                drop(tx);
                if Arc::into_inner(cola).is_some() {
                    crate::libera();
                }
            });
        }
        Miniaturas { cola, llegan, todas: HashMap::new(), faltan: vec![], vuelta: 0 }
    }
    /// Antes de dibujar: recoge las que ya están y suelta las que sobran.
    fn atiende(&mut self, ctx: &egui::Context) {
        self.vuelta += 1;
        while let Ok((m, i)) = self.llegan.try_recv() {
            self.cola.0.lock().unwrap_or_else(|e| e.into_inner()).en_curso.remove(&m);
            let tex = i.map(|i| ctx.load_texture("mini", i, egui::TextureOptions::LINEAR));
            self.todas.insert(m, Hecha { tex, usada: self.vuelta });
        }
        if self.todas.len() > CABEN {
            let mut v: Vec<_> = self.todas.iter().filter(|(_, h)| h.usada + 2 < self.vuelta).map(|(m, h)| (h.usada, m.clone())).collect();
            v.sort_by_key(|x| x.0);
            for (_, m) in v.into_iter().take(self.todas.len() - CABEN) {
                self.todas.remove(&m);
            }
        }
    }
    fn dame(&mut self, m: Mini) -> Option<&Hecha> {
        let vuelta = self.vuelta;
        if !self.todas.contains_key(&m) {
            self.faltan.push(m);
            return None;
        }
        self.todas.get_mut(&m).map(|h| {
            h.usada = vuelta;
            &*h
        })
    }
    /// Después de dibujar: lo que ya no se ve deja de hacer falta.
    fn encarga(&mut self) {
        let mut c = self.cola.0.lock().unwrap_or_else(|e| e.into_inner());
        c.faltan.clear();
        while let Some(m) = self.faltan.pop() {
            if !c.en_curso.contains(&m) {
                c.faltan.push(m);
            }
        }
        if !c.faltan.is_empty() {
            self.cola.1.notify_all();
        }
    }
}
impl Drop for Miniaturas {
    fn drop(&mut self) {
        self.cola.0.lock().unwrap_or_else(|e| e.into_inner()).fin = true;
        self.cola.1.notify_all();
    }
}

// ── La ventana ───────────────────────────────────────────────────────────
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Cuales {
    #[default]
    Todos,
    Fotos,
    SeMueven,
}
#[derive(Clone, PartialEq, Debug)]
enum Elegido {
    Suelto(PathBuf),
    Hallado(String),
}
pub(super) enum Llega {
    Lista(PathBuf, Result<Vec<Suelto>, String>),
    /// Con el número de búsqueda, por si ya se pidió otra.
    Hallados(u32, Result<(Vec<Hallado>, bool), String>),
    /// Y si era para ponerlo.
    Bajado(Hallado, bool, Result<PathBuf, String>),
}
pub(super) struct Galeria {
    para: Para,
    pub(super) internet: bool,
    minis: Miniaturas,
    pub(super) dir: PathBuf,
    /// `None`: leyéndose.
    lista: Option<Result<Vec<Suelto>, String>>,
    filtro: String,
    cuales: Cuales,
    busca: Busqueda,
    hallados: Vec<Hallado>,
    hay_mas: bool,
    pub(super) buscando: bool,
    /// Ya se buscó algo: lo primero se busca solo.
    buscado: bool,
    pub(super) turno: u32,
    error: String,
    /// Cambiando la clave de Pixabay.
    pide_llave: bool,
    elegido: Option<Elegido>,
    nota: String,
    bajando: Option<Arc<AtomicU8>>,
    poniendo: bool,
    nueva: bool,
    tx: Sender<Llega>,
    rx: Receiver<Llega>,
}

enum Hace {
    Pestana(bool),
    Carpeta,
    AbreCarpeta,
    Archivo,
    Busca,
    Mas,
    Usa,
    Guarda,
    Pagina,
    /// Dejar ese chat sin imagen propia.
    Quita,
    /// Seguir en el panel.
    Ajusta,
}

struct Ficha<'a> {
    mini: Mini,
    nombre: &'a str,
    se_mueve: bool,
    guardado: bool,
    elegido: bool,
}
enum Toque {
    Ficha(usize),
    Mas,
}

/// Los cuadros que caben, y solo se dibujan los que se ven.
fn rejilla<'a>(ui: &mut Ui, pal: Paleta, minis: &mut Miniaturas, n: usize, mas: Option<&str>, ficha: impl Fn(usize) -> Ficha<'a>) -> Option<Toque> {
    const HUECO: f32 = 10.0;
    let ancho = ui.available_width() - 14.0;
    let caben = ((ancho + HUECO) / (180.0 + HUECO)).floor().max(2.0) as usize;
    let w = ((ancho - HUECO * (caben - 1) as f32) / caben as f32).floor();
    let tam = vec2(w, (w * 0.6).floor());
    let filas = n.div_ceil(caben);
    let mut toque = None;
    ui.spacing_mut().item_spacing = egui::Vec2::splat(HUECO);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, tam.y, filas + usize::from(mas.is_some()), |ui, v| {
        for f in v {
            if f == filas {
                if let Some(t) = mas {
                    ui.allocate_ui_with_layout(vec2(ancho, tam.y), egui::Layout::top_down(egui::Align::Center), |ui| {
                        ui.add_space(12.0);
                        if boton(ui, t).clicked() {
                            toque = Some(Toque::Mas);
                        }
                    });
                }
                continue;
            }
            ui.horizontal(|ui| {
                for i in f * caben..((f + 1) * caben).min(n) {
                    let x = ficha(i);
                    let (r, e) = ui.allocate_exact_size(tam, Sense::click());
                    e.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, x.elegido, x.nombre));
                    let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(r.expand(3.0)));
                    p.rect_filled(r, 5, pal.linea);
                    let centro = |t: &str| p.text(r.center(), Align2::CENTER_CENTER, t, tema::normal(12.5), pal.tenue);
                    match minis.dame(x.mini) {
                        Some(Hecha { tex: Some(t), .. }) => {
                            // Llena el cuadro, sin deformarse.
                            let s = t.resolution_vec2();
                            let k = (r.width() / s.x).max(r.height() / s.y);
                            let u = vec2(r.width() / (s.x * k), r.height() / (s.y * k));
                            let uv = Rect::from_center_size(pos2(0.5, 0.5), u);
                            p.add(egui::epaint::RectShape::filled(r, 5, Color32::WHITE).with_texture(t.id(), uv));
                        }
                        Some(_) => drop(centro("No se puede ver")),
                        None => drop(centro("…")),
                    }
                    let esquina = |a: Align2, t: &str| {
                        let g = ui.fonts_mut(|f| f.layout_no_wrap(t.into(), tema::fuerte(11.0), pal.texto));
                        let c = a.align_size_within_rect(g.size() + vec2(12.0, 6.0), r.shrink(6.0));
                        p.rect(c, 3, pal.fondo, Stroke::new(1.0, pal.texto), StrokeKind::Inside);
                        p.galley(c.min + vec2(6.0, 3.0), g, pal.texto);
                    };
                    if x.se_mueve {
                        esquina(Align2::LEFT_BOTTOM, "Animado");
                    }
                    if x.guardado {
                        esquina(Align2::RIGHT_TOP, "Lo tienes");
                    }
                    if x.elegido {
                        p.rect_stroke(r, 5, Stroke::new(4.0, pal.texto), StrokeKind::Inside);
                        p.rect_stroke(r.shrink(4.0), 2, Stroke::new(2.0, pal.fondo), StrokeKind::Inside);
                    } else if e.hovered() {
                        p.rect_stroke(r, 5, Stroke::new(2.0, pal.texto), StrokeKind::Inside);
                    }
                    if e.gained_focus() {
                        e.scroll_to_me(None);
                    }
                    if e.on_hover_text(x.nombre).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        toque = Some(Toque::Ficha(i));
                    }
                }
            });
        }
    });
    toque
}

fn campo<'a>(pal: Paleta, t: &'a mut String, pista: &str, w: f32) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(t).hint_text(egui::RichText::new(pista).color(pal.tenue)).desired_width(w).margin(egui::Margin::symmetric(10, 6)).char_limit(200)
}
fn pesa(b: u64) -> String {
    if b < 1 << 20 { format!("{} KB", (b >> 10).max(1)) } else { format!("{:.1} MB", b as f64 / f64::from(1 << 20)).replace('.', ",") }
}
/// Con «~» en vez de la carpeta personal, que es más corto.
fn corta(r: &std::path::Path) -> String {
    let casa = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).filter(|c| c.parent().is_some());
    match casa.and_then(|c| r.strip_prefix(c).ok().map(|x| std::path::Path::new("~").join(x))) {
        Some(x) => x.display().to_string(),
        None => r.display().to_string(),
    }
}

impl Ventana {
    pub(super) fn abre_galeria(&mut self, ctx: &egui::Context, para: Para, internet: bool) {
        let (tx, rx) = channel();
        // Las pruebas no miran las fotos de nadie.
        let dir = self.aj.fondos.carpeta.clone().unwrap_or_else(|| if cfg!(test) { "/no/existe".into() } else { carpeta_fondos() });
        self.galeria = Some(Galeria {
            para,
            internet: false,
            minis: Miniaturas::nuevas(ctx),
            dir,
            lista: None,
            filtro: String::new(),
            cuales: Cuales::Todos,
            busca: Busqueda { sitio: self.aj.fondos.sitio, llave: self.aj.fondos.llave.clone(), ..Default::default() },
            hallados: vec![],
            hay_mas: false,
            buscando: false,
            buscado: false,
            turno: 0,
            error: String::new(),
            pide_llave: false,
            elegido: None,
            nota: String::new(),
            bajando: None,
            poniendo: false,
            nueva: true,
            tx,
            rx,
        });
        self.lee_carpeta(ctx);
        if internet {
            self.haz_galeria(ctx, Hace::Pestana(true));
        }
    }
    fn lee_carpeta(&mut self, ctx: &egui::Context) {
        let Some(g) = &self.galeria else { return };
        let (tx, ctx, dir) = (g.tx.clone(), ctx.clone(), g.dir.clone());
        std::thread::spawn(move || {
            let l = nebula::lista(&dir);
            let _ = tx.send(Llega::Lista(dir, l));
            ctx.request_repaint();
        });
    }
    /// La que se eligió en el diálogo del sistema.
    pub(super) fn pon_carpeta(&mut self, ctx: &egui::Context, dir: PathBuf) {
        self.aj.fondos.carpeta = Some(dir.clone());
        self.guarda_ajustes();
        if let Some(g) = &mut self.galeria {
            (g.dir, g.lista, g.elegido) = (dir, None, None);
            g.nota.clear();
            self.lee_carpeta(ctx);
        }
    }

    fn busca_fondos(&mut self, ctx: &egui::Context, mas: bool) {
        let Some(g) = &mut self.galeria else { return };
        if g.busca.sitio == Sitio::Pixabay && g.busca.llave.trim().is_empty() {
            g.pide_llave = true;
            return;
        }
        g.busca.pagina = if mas { g.busca.pagina + 1 } else { 1 };
        if !mas {
            (g.hallados, g.elegido, g.hay_mas) = (vec![], None, false);
        }
        g.turno += 1;
        (g.buscando, g.buscado, g.pide_llave) = (true, true, false);
        g.error.clear();
        g.nota.clear();
        // Las pruebas no salen a internet.
        if !cfg!(test) {
            let (tx, ctx, b, turno) = (g.tx.clone(), ctx.clone(), g.busca.clone(), g.turno);
            std::thread::spawn(move || {
                let _ = tx.send(Llega::Hallados(turno, nebula::busca(&b)));
                ctx.request_repaint();
            });
        }
        let (sitio, llave) = (g.busca.sitio, g.busca.llave.trim().to_owned());
        if self.aj.fondos.sitio != sitio || self.aj.fondos.llave != llave {
            (self.aj.fondos.sitio, self.aj.fondos.llave) = (sitio, llave);
            self.guarda_ajustes();
        }
    }

    pub(super) fn recibe_fondos(&mut self, ctx: &egui::Context, l: Llega) {
        let Some(g) = &mut self.galeria else { return };
        match l {
            Llega::Lista(dir, l) if dir == g.dir => g.lista = Some(l),
            Llega::Lista(..) => {}
            Llega::Hallados(turno, r) if turno == g.turno => {
                g.buscando = false;
                match r {
                    Ok((v, mas)) => {
                        // Entre una página y otra alguno se puede repetir.
                        for h in v {
                            if !g.hallados.iter().any(|x| x.id == h.id) {
                                g.hallados.push(h);
                            }
                        }
                        g.hay_mas = mas;
                    }
                    Err(e) => {
                        g.pide_llave = e.contains("esa clave");
                        g.busca.pagina = g.busca.pagina.saturating_sub(1);
                        g.error = e;
                    }
                }
            }
            Llega::Hallados(..) => {}
            Llega::Bajado(h, usa, r) => {
                g.bajando = None;
                match r {
                    Ok(r) => {
                        g.nota = format!("Guardado en {}", corta(&g.dir));
                        self.lee_carpeta(ctx);
                        if usa {
                            self.pon_archivo(ctx, r);
                        }
                    }
                    Err(e) => g.nota = format!("No se pudo bajar «{}»: {e}", h.titulo),
                }
            }
        }
    }

    /// Lo deja puesto donde se pidió. Al terminar se cierra la galería.
    fn pon_archivo(&mut self, ctx: &egui::Context, r: PathBuf) {
        let Some(g) = &mut self.galeria else { return };
        if self.trayendo.is_some() {
            return;
        }
        let para = g.para.clone();
        g.poniendo = true;
        g.nota = "Poniéndolo…".into();
        self.aparte(ctx, move || como(para, &r));
    }
    /// Lo que se eligió ya está puesto, o se sabe por qué no.
    pub(super) fn galeria_puso(&mut self, error: Option<&str>) {
        let Some(g) = self.galeria.as_mut().filter(|g| g.poniendo) else { return };
        match error {
            None => self.galeria = None,
            Some(e) => {
                g.poniendo = false;
                g.nota = e.into();
            }
        }
    }

    fn haz_galeria(&mut self, ctx: &egui::Context, h: Hace) {
        let Some(g) = &mut self.galeria else { return };
        match h {
            Hace::Pestana(i) => {
                (g.internet, g.elegido, g.nueva) = (i, None, true);
                g.nota.clear();
                if !i {
                    self.lee_carpeta(ctx);
                } else if !g.buscado {
                    self.busca_fondos(ctx, false);
                }
            }
            Hace::Carpeta => {
                let dir = g.dir.clone();
                self.trae(ctx, move |mut d| {
                    if dir.is_dir() {
                        d = d.set_directory(dir);
                    }
                    d.set_title("Carpeta de los fondos").pick_folder().map_or(Traido::Nada, Traido::Carpeta)
                });
            }
            Hace::AbreCarpeta => {
                if g.dir.is_dir() {
                    abre_pagina_web(g.dir.as_os_str());
                } else {
                    g.nota = "Esa carpeta todavía no existe. Se crea al guardar el primero.".into();
                }
            }
            Hace::Archivo => {
                let para = g.para.clone();
                g.poniendo = true;
                self.trae(ctx, move |d| d.set_title("Elegir una foto, un GIF o un video").add_filter("Imágenes, GIF y videos", &VISTAS).pick_file().map_or(Traido::Nada, |r| como(para, &r)));
            }
            Hace::Busca => self.busca_fondos(ctx, false),
            Hace::Mas => self.busca_fondos(ctx, true),
            Hace::Usa | Hace::Guarda => {
                let usa = matches!(h, Hace::Usa);
                match g.elegido.clone() {
                    Some(Elegido::Suelto(r)) => self.pon_archivo(ctx, r),
                    Some(Elegido::Hallado(id)) => {
                        let Some(h) = g.hallados.iter().find(|h| h.id == id).cloned().filter(|_| g.bajando.is_none()) else { return };
                        let va = Arc::new(AtomicU8::new(0));
                        g.bajando = Some(va.clone());
                        g.nota.clear();
                        if !cfg!(test) {
                            // Si se cierra la galería sigue bajando: queda en la carpeta.
                            let (tx, ctx, dir) = (g.tx.clone(), ctx.clone(), g.dir.clone());
                            std::thread::spawn(move || {
                                let r = nebula::baja(&h, &dir, &va, || ctx.request_repaint());
                                let _ = tx.send(Llega::Bajado(h, usa, r));
                                ctx.request_repaint();
                            });
                        }
                    }
                    None => {}
                }
            }
            Hace::Quita => {
                let para = g.para.clone();
                self.quita_puesta(ctx, &para);
                self.galeria = None;
                self.tras_galeria(ctx);
            }
            Hace::Ajusta => {
                let para = g.para.clone();
                self.galeria = None;
                self.ajusta_puesta(para);
            }
            Hace::Pagina => {
                if let Some(Elegido::Hallado(id)) = &g.elegido
                    && let Some(h) = g.hallados.iter().find(|h| h.id == *id)
                {
                    abre_pagina_web(h.pagina.as_ref());
                }
            }
        }
    }

    pub(super) fn pinta_galeria(&mut self, ctx: &egui::Context) {
        while let Some(l) = self.galeria.as_ref().and_then(|g| g.rx.try_recv().ok()) {
            self.recibe_fondos(ctx, l);
        }
        let ocupada = self.trayendo.is_some();
        let pal = self.pal();
        let titulo = match self.galeria.as_ref().map(|g| &g.para) {
            None => return,
            Some(Para::Figura) => "Personaje de la bienvenida".to_owned(),
            Some(Para::Franja(j)) => format!("Imagen en la lista: {}", self.chats.iter().find(|c| c.jid == *j).map_or("este chat", |c| c.nombre.as_str())),
            Some(Para::FondoDe(j)) => format!("Fondo de {}", self.nombre_de(j)),
            Some(Para::Fondo) if self.gusto.as_ref().is_some_and(|g| g.solo_chat) => "Fondo de este chat".into(),
            Some(Para::Fondo) => "Fondo de los chats".into(),
        };
        // Desde el menú de un chat, lo que ya tiene puesto se quita o se ajusta
        // aquí. Desde el panel, eso ya está en el panel.
        let suelta = self.galeria.as_ref().map(|g| g.para.clone()).filter(|p| self.gusto.is_none() && matches!(p, Para::Franja(_) | Para::FondoDe(_)));
        let puesta = suelta.as_ref().is_some_and(|p| self.tiene_puesta(p));
        let Some(g) = &mut self.galeria else { return };
        g.minis.atiende(ctx);
        let suave = |t: &str| egui::RichText::new(t).color(pal.tenue);
        let mut hace = None;
        let mut cierra = false;
        let pantalla = ctx.content_rect();
        let tam = vec2(900.0f32.min(pantalla.width() - 72.0), 680.0f32.min(pantalla.height() - 72.0));
        let r = crate::suave::ventanita(ctx, egui::Id::unique("galeria"), 20, |ui| {
            ui.set_width(tam.x);
            ui.set_height(tam.y);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cierra = ui.button("Cerrar").clicked();
                    if puesta && ui.add_enabled(!ocupada, egui::Button::new("Quitar la imagen")).clicked() {
                        hace = Some(Hace::Quita);
                    }
                    if puesta && boton(ui, "Ajustar").on_hover_text("Su opacidad y cómo se ve").clicked() {
                        hace = Some(Hace::Ajusta);
                    } else if matches!(suelta, Some(Para::FondoDe(_))) && !puesta && boton(ui, "Puntos o rayas").on_hover_text("Sin imagen").clicked() {
                        hace = Some(Hace::Ajusta);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(egui::RichText::new(&titulo).font(tema::titulo(22.0))).truncate()));
                });
            });
            ui.horizontal(|ui| {
                for (i, t) in [(false, "En tu equipo"), (true, "En internet")] {
                    if opcion(ui, pal, g.internet == i, t).clicked() && g.internet != i {
                        hace = Some(Hace::Pestana(i));
                    }
                }
            });
            // La carpeta vale para las dos: de ahí se sacan y ahí se guardan.
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!ocupada, egui::Button::new("Cambiar carpeta")).clicked() {
                        hace = Some(Hace::Carpeta);
                    }
                    if boton(ui, "Abrir carpeta").on_hover_text("En el explorador de archivos").clicked() {
                        hace = Some(Hace::AbreCarpeta);
                    }
                    let t = format!("{} {}", if g.internet { "Se guardan en" } else { "Carpeta:" }, corta(&g.dir));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(suave(&t)).truncate()).on_hover_text(g.dir.display().to_string()));
                });
            });
            ui.separator();
            if g.internet {
                ui.horizontal_wrapped(|ui| {
                    for s in Sitio::TODOS {
                        if opcion(ui, pal, g.busca.sitio == s, s.que_hay()).on_hover_text(format!("De {}", s.nombre())).clicked() && g.busca.sitio != s {
                            g.busca.sitio = s;
                            (g.hallados, g.elegido, g.hay_mas, g.buscando) = (vec![], None, false, false);
                            g.turno += 1;
                            hace = Some(Hace::Busca);
                        }
                    }
                    ui.separator();
                    for m in Medida::TODAS {
                        if opcion(ui, pal, g.busca.medida == m, m.nombre()).clicked() && g.busca.medida != m {
                            g.busca.medida = m;
                            hace = Some(Hace::Busca);
                        }
                    }
                    if g.busca.sitio == Sitio::Pixabay && !g.pide_llave && boton(ui, "Cambiar la clave").clicked() {
                        g.pide_llave = true;
                    }
                });
                if !(g.busca.sitio == Sitio::Pixabay && g.pide_llave) {
                    ui.horizontal(|ui| {
                        let pista = match g.busca.sitio {
                            Sitio::Wallhaven => "En inglés sale más: forest, city night, minimal…",
                            Sitio::Anime => "Una serie o personaje: naruto, one piece, gojo…",
                            Sitio::MotionBgs => "Una serie o personaje: naruto, demon slayer, gojo…",
                            Sitio::Safebooru => "Etiquetas en inglés: scenery, city, uzumaki_naruto…",
                            Sitio::Konachan => "Etiquetas en inglés: scenic, landscape, night…",
                            Sitio::Pixabay => "mar, lluvia, espacio…",
                        };
                        let e = ui.add(campo(pal, &mut g.busca.que, pista, ui.available_width() - 80.0));
                        if g.nueva {
                            // Recién abierta puede perderlo: se insiste hasta el cuadro en que ya lo tiene.
                            g.nueva = !e.has_focus();
                            e.request_focus();
                        }
                        let enter = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        if ui.button("Buscar").clicked() || enter {
                            hace = Some(Hace::Busca);
                        }
                    });
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    let e = ui.add(campo(pal, &mut g.filtro, "Buscar por nombre", 220.0f32.min(ui.available_width())));
                    if g.nueva {
                        // Recién abierta puede perderlo: se insiste hasta el cuadro en que ya lo tiene.
                        g.nueva = !e.has_focus();
                        e.request_focus();
                    }
                    for (c, t) in [(Cuales::Todos, "Todos"), (Cuales::Fotos, "Fotos"), (Cuales::SeMueven, "GIF y videos")] {
                        if opcion(ui, pal, g.cuales == c, t).clicked() {
                            g.cuales = c;
                        }
                    }
                    if ui.add_enabled(!ocupada, egui::Button::new("Abrir otro archivo")).on_hover_text("De cualquier otra carpeta").clicked() {
                        hace = Some(Hace::Archivo);
                    }
                });
            }
            ui.add_space(4.0);

            let pie = 62.0;
            let caja = vec2(ui.available_width(), (ui.available_height() - pie).max(60.0));
            let mut toque = None;
            let mut ids: Vec<usize> = vec![];
            ui.allocate_ui_with_layout(caja, egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_min_size(caja);
                let dice = |ui: &mut Ui, t: &str| {
                    ui.add_space(caja.y * 0.3);
                    ui.vertical_centered(|ui| ui.label(suave(t)));
                };
                if g.internet {
                    if g.busca.sitio == Sitio::Pixabay && g.pide_llave {
                        ui.add_space(12.0);
                        ui.label("Los videos vienen de Pixabay, que pide una clave. Es gratis: entras a su página con tu cuenta, la copias y la pegas aquí una sola vez.");
                        ui.label(suave("Se guarda solo en este equipo, en tus ajustes."));
                        ui.add_space(6.0);
                        let e = ui.add(campo(pal, &mut g.busca.llave, "Tu clave de Pixabay", 360.0f32.min(ui.available_width())).password(true));
                        if g.nueva {
                            // Recién abierta puede perderlo: se insiste hasta el cuadro en que ya lo tiene.
                            g.nueva = !e.has_focus();
                            e.request_focus();
                        }
                        let enter = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        ui.horizontal(|ui| {
                            let si = !g.busca.llave.trim().is_empty();
                            if ui.add_enabled(si, egui::Button::new("Usar esta clave")).clicked() || (enter && si) {
                                hace = Some(Hace::Busca);
                            }
                            if ui.button("Pedir una").clicked() {
                                abre_pagina_web("https://pixabay.com/api/docs/#api_key".as_ref());
                            }
                        });
                        if !g.error.is_empty() {
                            ui.label(&g.error);
                        }
                        return;
                    }
                    if g.hallados.is_empty() {
                        let t = if g.buscando {
                            format!("Buscando en {}…", g.busca.sitio.nombre())
                        } else if !g.error.is_empty() {
                            format!("No salió: {}.", g.error)
                        } else if g.hay_mas {
                            "Nada que enseñar en esta página.".into()
                        } else {
                            "No hay nada con ese nombre. Prueba en inglés o con menos palabras.".into()
                        };
                        dice(ui, &t);
                        if g.hay_mas && !g.buscando {
                            ui.vertical_centered(|ui| {
                                if boton(ui, "Ver más").clicked() {
                                    hace = Some(Hace::Mas);
                                }
                            });
                        }
                        return;
                    }
                    let (hallados, elegido, lista) = (&g.hallados, &g.elegido, g.lista.as_ref().and_then(|l| l.as_ref().ok()));
                    let mas = if g.buscando {
                        Some("Buscando…")
                    } else if !g.error.is_empty() {
                        Some("No salió. Probar otra vez")
                    } else {
                        g.hay_mas.then_some("Ver más")
                    };
                    toque = rejilla(ui, pal, &mut g.minis, hallados.len(), mas, |i| {
                        let h = &hallados[i];
                        Ficha { mini: Mini::Red(h.sitio, h.mini.clone()), nombre: &h.titulo, se_mueve: h.se_mueve, guardado: lista.is_some_and(|l| nebula::ya_esta(l, &h.id).is_some()), elegido: matches!(elegido, Some(Elegido::Hallado(x)) if *x == h.id) }
                    });
                } else {
                    let v = match &g.lista {
                        None => return dice(ui, "Mirando la carpeta…"),
                        Some(Err(e)) => return dice(ui, &format!("No salió: {e}.")),
                        Some(Ok(v)) => v,
                    };
                    let q = idkchat_motor::historial::sin_tildes(g.filtro.trim());
                    ids = (0..v.len()).filter(|i| (g.cuales == Cuales::Todos || v[*i].se_mueve == (g.cuales == Cuales::SeMueven)) && (q.is_empty() || idkchat_motor::historial::sin_tildes(&v[*i].nombre).contains(&q))).collect();
                    if ids.is_empty() {
                        return dice(ui, if v.is_empty() { "Aquí no hay fotos, GIF ni videos. Elige otra carpeta, o busca en internet: lo que bajes quedará aquí." } else { "Nada con ese nombre." });
                    }
                    let elegido = &g.elegido;
                    toque = rejilla(ui, pal, &mut g.minis, ids.len(), None, |i| {
                        let s = &v[ids[i]];
                        Ficha { mini: Mini::Archivo(s.ruta.clone()), nombre: &s.nombre, se_mueve: s.se_mueve, guardado: false, elegido: matches!(elegido, Some(Elegido::Suelto(r)) if *r == s.ruta) }
                    });
                }
            });
            match toque {
                Some(Toque::Mas) if !g.buscando => hace = Some(Hace::Mas),
                Some(Toque::Ficha(i)) => {
                    let e = match &g.lista {
                        _ if g.internet => g.hallados.get(i).map(|h| Elegido::Hallado(h.id.clone())),
                        Some(Ok(v)) => ids.get(i).and_then(|i| v.get(*i)).map(|s| Elegido::Suelto(s.ruta.clone())),
                        _ => None,
                    };
                    // Tocarlo otra vez es ponerlo. Si se vino a eso desde el menú
                    // de un chat, con una basta: cambiarla cuesta lo mismo.
                    let ya = suelta.is_some() && !g.internet;
                    if (e == g.elegido || ya) && e.is_some() && !ocupada && g.bajando.is_none() {
                        hace = Some(Hace::Usa);
                    } else if e != g.elegido {
                        g.nota.clear();
                    }
                    g.elegido = e;
                }
                _ => {}
            }

            ui.separator();
            let de = match &g.elegido {
                Some(Elegido::Suelto(r)) => g.lista.as_ref().and_then(|l| l.as_ref().ok()).and_then(|l| l.iter().find(|s| s.ruta == *r)).map(|s| (s.nombre.clone(), format!("{} · {}", s.ruta.extension().unwrap_or_default().to_string_lossy().to_uppercase(), pesa(s.peso)), false)),
                Some(Elegido::Hallado(id)) => g.hallados.iter().find(|h| h.id == *id).map(|h| {
                    let autor = if h.autor.is_empty() { String::new() } else { format!(" · de {}", h.autor) };
                    let ya = g.lista.as_ref().and_then(|l| l.as_ref().ok()).is_some_and(|l| nebula::ya_esta(l, &h.id).is_some());
                    (h.titulo.clone(), format!("{} × {}{autor} · {}", h.medida.0, h.medida.1, h.sitio.nombre()), ya)
                }),
                None => None,
            };
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let libre = de.is_some() && !ocupada && g.bajando.is_none() && !g.poniendo;
                    if ui.add_enabled(libre, egui::Button::new(egui::RichText::new("Usar").color(if libre { pal.sobre_realce } else { pal.tenue })).fill(if libre { pal.realce } else { Color32::TRANSPARENT })).clicked() {
                        hace = Some(Hace::Usa);
                    }
                    if g.internet {
                        let ya = de.as_ref().is_some_and(|d| d.2);
                        if ui.add_enabled(libre && !ya, egui::Button::new("Solo descargar")).clicked() {
                            hace = Some(Hace::Guarda);
                        }
                        if ui.add_enabled(de.is_some(), egui::Button::new("Ver su página")).on_hover_text("Su autor y su licencia").clicked() {
                            hace = Some(Hace::Pagina);
                        }
                    }
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let baja = g.bajando.as_ref().map(|v| format!("Bajando… {} %", v.load(Ordering::Relaxed)));
                        let nota = baja.or_else(|| Some(g.nota.clone()).filter(|n| !n.is_empty()));
                        match (&de, nota) {
                            (Some((t, x, _)), n) => {
                                ui.add(egui::Label::new(egui::RichText::new(t).font(tema::fuerte(13.5))).truncate());
                                ui.add(egui::Label::new(suave(n.as_deref().unwrap_or(x))).truncate());
                            }
                            (None, Some(n)) => drop(ui.add(egui::Label::new(suave(&n)))),
                            (None, None) if g.internet => drop(ui.add(egui::Label::new(suave("Toca uno y luego «Usar».")))),
                            (None, None) if suelta.is_some() => drop(ui.add(egui::Label::new(suave("Toca una y queda puesta.")))),
                            (None, None) => drop(ui.add(egui::Label::new(suave("Toca uno y luego «Usar».")))),
                        }
                    });
                });
            });
        });
        g.minis.encarga();
        cierra |= r.should_close();
        if let Some(h) = hace {
            self.haz_galeria(ctx, h);
        }
        if cierra {
            self.galeria = None;
            self.tras_galeria(ctx);
        }
    }
    /// Al cerrarse, el teclado vuelve a donde estaba.
    pub(super) fn tras_galeria(&mut self, ctx: &egui::Context) {
        suelta_foco(ctx);
        if self.gusto.is_none() {
            self.enfocar = self.zona == Zona::Escribir && !self.charla.jid.is_empty();
        }
    }
}

/// Lee ese archivo para lo que se va a usar.
fn como(para: Para, r: &std::path::Path) -> Traido {
    match para {
        Para::Fondo => Traido::Foto(aspecto::lee_foto(r, false)),
        Para::Franja(j) => Traido::Franja(j, aspecto::lee_franja(r)),
        Para::FondoDe(j) => Traido::FondoDe(j, aspecto::lee_foto(r, false)),
        Para::Figura => Traido::Figura(aspecto::lee_foto(r, true)),
    }
}
