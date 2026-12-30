//! Hacer un sticker sin salir del chat: los mensajes se apartan, baja lo que
//! hay para elegir, y mientras se hace hay una barra sobre el cuadro de texto.

use super::*;
use crate::burbuja::duracion;
use crate::imagenes::Fuente;
use crate::sonido::hay;
use idkchat_motor::{DURA_STICKER, Receta};

/// Lo que tardan los mensajes en irse y lo demás en llegar.
const CAMBIA: f32 = 0.34;
const CAJA: f32 = 128.0;
const HUECO: f32 = 10.0;
const FILA: f32 = 58.0;
/// Cuántas descargas pide a la vez: si son pocas, al bajar rápido por la lista
/// llega primero lo que se está viendo.
const A_LA_VEZ: usize = 6;
/// Lo que ocupa la barra.
const BARRA: f32 = 36.0;

pub(super) const VISUAL: [&str; 12] = ["jpg", "jpeg", "png", "webp", "bmp", "gif", "mp4", "mov", "mkv", "webm", "m4v", "3gp"];
pub(super) const VIDEO: [&str; 6] = ["mp4", "mov", "mkv", "webm", "m4v", "3gp"];
pub(super) const SONIDO: [&str; 7] = ["mp3", "m4a", "ogg", "opus", "wav", "flac", "aac"];

fn es(r: &std::path::Path, v: &[&str]) -> bool {
    r.extension().and_then(|e| e.to_str()).is_some_and(|e| v.contains(&e.to_ascii_lowercase().as_str()))
}
fn es_dibujo(t: Tipo) -> bool {
    matches!(t, Tipo::Imagen | Tipo::Video | Tipo::Gif | Tipo::Sticker)
}

/// Lo que se está eligiendo.
pub(super) struct Hechura {
    pub(super) chat: String,
    cita: Option<String>,
    con_sonido: bool,
    /// El archivo, y si es un video que puede traer su propio sonido.
    pub(super) imagen: Option<(PathBuf, bool)>,
    /// La imagen se eligió aquí: Esc vuelve a ella.
    vuelve: bool,
    sonido: Option<PathBuf>,
    /// Lo que hay en el chat; nada mientras llega.
    pub(super) medios: Option<Vec<Arc<Mensaje>>>,
    pub(super) i: usize,
    mira: bool,
    /// Desde cuándo se ve lo que hay para elegir.
    desde: Option<f64>,
    /// Lo elegido que todavía se está descargando.
    espera: Option<String>,
    /// Ya se eligió o se canceló: vuelven los mensajes.
    pub(super) cierra: bool,
}

/// Un sticker haciéndose.
pub(super) struct Haciendo {
    pub(super) n: u64,
    chat: String,
    con_sonido: bool,
    pub(super) por: u32,
    /// Terminó: la barra se llena antes de irse.
    fin: Option<Instant>,
    /// Lo que se dibujó para hacerlo.
    _dibujo: Option<Dibujo>,
}
/// Un archivo que solo hace falta mientras se hace el sticker.
struct Dibujo(PathBuf);
impl Drop for Dibujo {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[derive(Clone)]
enum Opcion {
    Propio,
    De(Arc<Mensaje>),
}

impl Ventana {
    /// Con lo que se responde o se adjuntó no hay nada que preguntar. `false`
    /// si no se pudo empezar.
    pub(super) fn empieza_hechura(&mut self, con_sonido: bool) -> bool {
        if !hay("ffmpeg") {
            self.avisa("Para hacer stickers instala ffmpeg");
            return false;
        }
        let chat = self.charla.jid.clone();
        let mut h = Hechura { chat: chat.clone(), cita: None, con_sonido, imagen: None, vuelve: false, sonido: None, medios: None, i: 0, mira: false, desde: None, espera: None, cierra: false };
        if let Some(i) = self.adjuntos.iter().position(|r| es(r, &VISUAL)) {
            let r = self.adjuntos.remove(i);
            h.imagen = Some((r.clone(), es(&r, &VIDEO)));
            // Varias fotos, varios stickers.
            if !con_sonido {
                while let Some(i) = self.adjuntos.iter().position(|r| es(r, &VISUAL)) {
                    let r = self.adjuntos.remove(i);
                    self.cocina(chat.clone(), None, r, None, None);
                }
            }
        }
        if con_sonido && let Some(i) = self.adjuntos.iter().position(|r| es(r, &SONIDO)) {
            h.sonido = Some(self.adjuntos.remove(i));
        }
        let mut baja = None;
        if let Some(m) = self.cita.take() {
            let sirve = (es_dibujo(m.tipo) && h.imagen.is_none()) || (con_sonido && matches!(m.tipo, Tipo::Voz | Tipo::Audio) && h.sonido.is_none());
            if m.caduca > 0 && sirve {
                self.avisa("Lo temporal no se puede sacar de su mensaje");
                self.cita = Some(m);
                return false;
            }
            if sirve { baja = Some(m) } else { h.cita = Some(m.id) }
        }
        self.panel = None;
        self.enfocar = false;
        teclado::suelta_foco(&self.imagenes.ctx);
        self.motor.manda(Orden::Medios { chat });
        self.hechura = Some(h);
        match baja {
            Some(m) => self.usa_medio(&m),
            None => self.sigue_hechura(),
        }
        true
    }

    /// Ya con todo, a hacerlo; si falta algo, se pregunta.
    fn sigue_hechura(&mut self) {
        let Some(h) = &mut self.hechura else { return };
        (h.i, h.desde, h.mira, h.espera) = (0, None, true, None);
        let Some((imagen, _)) = h.imagen.clone().filter(|_| !h.con_sonido || h.sonido.is_some()) else { return };
        let (chat, cita, sonido) = (h.chat.clone(), h.cita.take(), h.sonido.take());
        self.deja_hechura();
        self.cocina(chat, cita, imagen, sonido, None);
    }
    /// Algo que se acaba de dibujar, para el chat abierto.
    pub(super) fn cocina_dibujo(&mut self, i: image::RgbaImage) -> image::ImageResult<()> {
        let a = destino_libre(&self.motor.carpeta_envios(), "dibujo.png");
        let suyo = Dibujo(a.clone());
        i.save(&a)?;
        let cita = self.cita.take().map(|m| m.id);
        self.cocina(self.charla.jid.clone(), cita, a, None, Some(suyo));
        Ok(())
    }
    fn cocina(&mut self, chat: String, cita: Option<String>, imagen: PathBuf, sonido: Option<PathBuf>, dibujo: Option<Dibujo>) {
        self.stickers_hechos += 1;
        let n = self.stickers_hechos;
        self.haciendo.push(Haciendo { n, chat: chat.clone(), con_sonido: sonido.is_some(), por: 0, fin: None, _dibujo: dibujo });
        self.motor.haz_sticker(Receta { n, chat, cita, imagen, sonido });
    }
    /// Vuelven los mensajes.
    pub(super) fn deja_hechura(&mut self) {
        if let Some(h) = self.hechura.as_mut().filter(|h| !h.cierra) {
            h.cierra = true;
            self.audio = None;
            self.enfocar = true;
        }
    }

    pub(super) fn usa_archivo(&mut self, r: PathBuf) {
        let Some(h) = self.hechura.as_mut().filter(|h| !h.cierra) else { return };
        if h.imagen.is_none() {
            if !es(&r, &VISUAL) {
                return self.avisa("Eso no es una imagen ni un video");
            }
            let v = es(&r, &VIDEO);
            (h.imagen, h.vuelve) = (Some((r, v)), true);
        } else {
            if !es(&r, &SONIDO) && !es(&r, &VIDEO) {
                return self.avisa("Eso no tiene sonido");
            }
            h.sonido = Some(r);
        }
        self.audio = None;
        self.sigue_hechura();
    }
    fn usa_medio(&mut self, m: &Mensaje) {
        let Some(h) = self.hechura.as_mut().filter(|h| !h.cierra) else { return };
        let Some(r) = m.archivo.clone().filter(|a| a.is_file()) else {
            h.espera = Some(m.id.clone());
            self.motor.manda(Orden::Descargar { chat: m.chat.clone(), id: m.id.clone() });
            return;
        };
        if es_dibujo(m.tipo) {
            h.vuelve = h.medios.is_some();
            h.imagen = Some((r, m.tipo == Tipo::Video));
        } else {
            h.sonido = Some(r);
        }
        self.audio = None;
        self.sigue_hechura();
    }

    pub(super) fn llegan_medios(&mut self, chat: &str, mut v: Vec<Mensaje>) {
        // Lo que se borró del equipo se vuelve a bajar.
        for m in &mut v {
            m.archivo = m.archivo.take().filter(|a| a.is_file());
        }
        if let Some(h) = self.hechura.as_mut().filter(|h| h.chat == chat) {
            h.medios = Some(v.into_iter().map(Arc::new).collect());
        }
    }
    /// Se descargó algo: puede ser lo que se eligió.
    pub(super) fn baja_hechura(&mut self, chat: &str, id: &str, r: Result<&PathBuf, &str>) {
        let Some(h) = self.hechura.as_mut().filter(|h| h.chat == chat) else { return };
        let era = h.espera.take_if(|e| e == id).is_some();
        let a = match r {
            Ok(a) => a,
            Err(e) if era => {
                let e = format!("No se pudo descargar: {e}");
                return self.avisa(e);
            }
            Err(_) => return,
        };
        let m = h.medios.iter_mut().flatten().find(|m| m.id == id);
        let m = m.map(|m| {
            if m.archivo.is_none() {
                self.imagenes.olvida(a);
            }
            let m = Arc::make_mut(m);
            m.archivo = Some(a.clone());
            m.clone()
        });
        let m = m.or_else(|| self.charla.filas.iter().find(|f| f.m.id == id).map(|f| Mensaje { archivo: Some(a.clone()), ..f.m.clone() }));
        if let Some(m) = m.filter(|_| era) {
            self.usa_medio(&m);
        }
    }
    /// Fotos, stickers y GIF se bajan al verse, si no pesan mucho; lo demás, al
    /// tocarlo.
    pub(super) fn se_baja_solo(&self, m: &Mensaje) -> bool {
        let k = (m.chat.clone(), m.id.clone());
        let pesa = m.medio.as_ref().map_or(0, |x| x.bytes);
        matches!(m.tipo, Tipo::Imagen | Tipo::Sticker | Tipo::Gif | Tipo::Voz) && m.archivo.is_none() && pesa < 16_000_000 && !self.bajando.contains(&k) && !self.fallos.contains_key(&k)
    }
    /// Como en el chat, lo que se ve se baja solo. Los videos no: pesan, y ya
    /// traen su miniatura.
    fn trae_visual(&mut self, m: &Mensaje) {
        if self.bajando.len() < A_LA_VEZ && self.se_baja_solo(m) {
            let (chat, id) = (m.chat.clone(), m.id.clone());
            self.bajando.insert((chat.clone(), id.clone()));
            self.motor.manda(Orden::Descargar { chat, id });
        }
    }
    pub(super) fn sticker_hecho(&mut self, n: u64, r: Result<(), String>) {
        let Some(i) = self.haciendo.iter().position(|h| h.n == n) else { return };
        match r {
            Ok(()) => (self.haciendo[i].por, self.haciendo[i].fin) = (100, Some(Instant::now())),
            Err(e) => {
                self.haciendo.remove(i);
                self.avisa(e);
            }
        }
    }

    /// De 0 (los mensajes) a 1 (lo que hay para elegir).
    pub(super) fn va_hechura(&mut self, ctx: &egui::Context) -> f32 {
        let si = self.hechura.as_ref().is_some_and(|h| !h.cierra);
        let k = ctx.animate_bool_with_time(egui::Id::unique("los mensajes se apartan"), si, CAMBIA);
        if k <= 0.0 && !si {
            self.hechura = None;
        }
        k
    }

    fn opciones_hechura(h: &Hechura) -> Vec<Opcion> {
        let de = |f: &dyn Fn(&Mensaje) -> bool| h.medios.iter().flatten().filter(|m| f(m)).map(|m| Opcion::De(m.clone())).collect::<Vec<_>>();
        match &h.imagen {
            // Sin sonido, un sticker que ya lo es no tiene nada que hacerle.
            None => de(&|m| es_dibujo(m.tipo) && (h.con_sonido || m.tipo != Tipo::Sticker)),
            Some((_, video)) => {
                let mut v = if *video { vec![Opcion::Propio] } else { vec![] };
                v.extend(de(&|m| matches!(m.tipo, Tipo::Voz | Tipo::Audio)));
                v
            }
        }
    }

    pub(super) fn pinta_hechura(&mut self, ui: &mut Ui, r: Rect, k: f32) {
        let Some(mut h) = self.hechura.take() else { return };
        let ctx = ui.ctx().clone();
        let pal = self.pal();
        let v = Self::opciones_hechura(&h);
        let imagenes = h.imagen.is_none();
        let ya = ctx.input(|i| i.time);
        if h.desde.is_none() && h.medios.is_some() {
            h.desde = Some(ya);
        }
        let hace = h.desde.map_or(0.0, |d| (ya - d) as f32);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r).id_salt("hechura"));
        u.set_clip_rect(r);
        u.multiply_opacity(k);
        if h.cierra {
            u.visuals_mut().disabled_alpha = 1.0;
            u.disable();
        }
        let ui = &mut u;
        // Un velo del color del fondo: se lee igual sobre cualquier imagen.
        ui.painter().rect_filled(r, 0, pal.fondo.gamma_multiply(0.9));
        let (mut elige, mut suena, mut busca, mut atras) = (None, None, false, false);

        // Título: qué se pregunta.
        let mut x = r.left() + 24.0;
        if let Some((ruta, video)) = h.imagen.clone() {
            let c = Rect::from_min_size(pos2(x, r.top() + 16.0), vec2(46.0, 46.0));
            ui.painter().rect(c, 6, pal.panel, Stroke::new(1.0, pal.linea), StrokeKind::Inside);
            match if video { None } else { self.imagenes.archivo(&ruta, 96.0) } {
                Some(i) => egui::Image::new((i.cuadro(&ctx), i.tam)).corner_radius(6).uv(cubre(i.tam)).paint_at(ui, c.shrink(1.0)),
                None => triangulo(ui.painter(), c.center(), 8.0, pal.texto),
            }
            x += 60.0;
        }
        let titulo = match (imagenes, h.con_sonido) {
            (true, true) => "¿Qué video, GIF o imagen le pongo?",
            (true, false) => "¿De qué hago el sticker?",
            _ => "¿Y con qué sonido?",
        };
        ui.painter().text(pos2(x, r.top() + 18.0), Align2::LEFT_TOP, titulo, tema::titulo(20.0), pal.texto);
        ui.painter().text(pos2(x, r.top() + 46.0), Align2::LEFT_TOP, format!("Se usan los primeros {DURA_STICKER} segundos. {}", if imagenes { "Esc cancela" } else { "Espacio lo prueba, Esc vuelve" }), tema::normal(12.5), pal.tenue);
        let k_aspa = pos2(r.right() - 30.0, r.top() + 34.0);
        let cancela = aspa(ui, k_aspa, "cancelar sticker", pal);
        let b = Rect::from_min_size(pos2(r.right() - 168.0, r.top() + 19.0), vec2(116.0, 30.0));
        let rb = ui.interact(b, ui.scope_id().with("equipo"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        rb.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "De tu equipo"));
        ui.painter().rect(b, 5, if rb.hovered() { pal.linea } else { pal.panel }, Stroke::new(1.0, pal.tenue), StrokeKind::Inside);
        ui.painter().text(b.center(), Align2::CENTER_CENTER, "De tu equipo", tema::normal(13.0), pal.texto);
        busca |= rb.clicked();

        let dentro = Rect::from_min_max(pos2(r.left() + 24.0, r.top() + 78.0), pos2(r.right() - 14.0, r.bottom()));
        let columnas = if imagenes { (((dentro.width() - 10.0 + HUECO) / (CAJA + HUECO)) as usize).max(1) } else { 1 };
        // Teclas, si nada más las quiere.
        if !h.cierra && self.pregunta.is_none() && h.espera.is_none() {
            let n = v.len();
            let mut i = h.i.min(n.saturating_sub(1));
            ctx.input_mut(|e| {
                let mut va = |t: Key, f: &dyn Fn(usize) -> usize| {
                    while e.consume_key(Modifiers::NONE, t) {
                        i = f(i).min(n.saturating_sub(1));
                    }
                };
                va(Key::ArrowDown, &|x| if x + columnas < n { x + columnas } else { x });
                va(Key::ArrowUp, &|x| x.checked_sub(columnas).unwrap_or(x));
                va(Key::ArrowRight, &|x| x + 1);
                va(Key::ArrowLeft, &|x| x.saturating_sub(1));
                va(Key::Home, &|_| 0);
                va(Key::End, &|_| n);
                if e.consume_key(Modifiers::NONE, Key::Enter) && n > 0 && hace > 0.0 {
                    elige = Some(i);
                }
                if !imagenes && e.consume_key(Modifiers::NONE, Key::Space) && n > 0 {
                    suena = Some(i);
                }
                atras = e.key_pressed(Key::Escape);
            });
            if i != h.i {
                (h.i, h.mira) = (i, true);
            }
        }

        let alto_fila = if imagenes { CAJA + HUECO } else { FILA };
        let filas = v.len().div_ceil(columnas);
        let mut area = egui::ScrollArea::vertical().id_salt(("para elegir", imagenes)).auto_shrink(false);
        let id_off = egui::Id::unique(("hechura", imagenes));
        if std::mem::take(&mut h.mira) {
            let off = ctx.data(|d| d.get_temp::<f32>(id_off)).unwrap_or(0.0);
            let y = (h.i / columnas) as f32 * alto_fila;
            area = area.vertical_scroll_offset(a_la_vista(off, dentro.height(), y, y + alto_fila + 8.0));
        }
        let mut c = ui.new_child(UiBuilder::new().max_rect(dentro));
        c.set_clip_rect(dentro.expand2(vec2(6.0, 0.0)));
        let sal = area.show_viewport(&mut c, |ui, vista| {
            ui.set_height(filas as f32 * alto_fila + 16.0);
            ui.set_width(dentro.width() - 10.0);
            let o = ui.max_rect().min + vec2(0.0, 4.0);
            let de = (vista.min.y / alto_fila).max(0.0) as usize * columnas;
            let hasta = (((vista.max.y / alto_fila).ceil() as usize + 1) * columnas).min(v.len());
            for (n, x) in v.iter().enumerate().take(hasta).skip(de) {
                // Van bajando uno tras otro.
                let t = crate::suave::frena((hace - (n - de).min(14) as f32 * 0.022) / 0.26);
                if t < 1.0 {
                    ctx.request_repaint();
                }
                let baja = vec2(0.0, -54.0 * (1.0 - t));
                let caja = if imagenes {
                    Rect::from_min_size(o + vec2((n % columnas) as f32 * (CAJA + HUECO), (n / columnas) as f32 * alto_fila), vec2(CAJA, CAJA))
                } else {
                    Rect::from_min_size(o + vec2(0.0, n as f32 * FILA), vec2((dentro.width() - 10.0).min(620.0), FILA - 8.0))
                };
                let sal = if let Opcion::De(m) = x { m.id.as_str() } else { "el propio" };
                let rx = ui.interact(caja, ui.scope_id().with(sal), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                rx.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, self.dice_opcion(x)));
                let caja = caja.translate(baja);
                let mut p = ui.painter().clone();
                p.multiply_opacity(t);
                let espera = h.espera.as_deref() == Some(sal);
                match x {
                    Opcion::De(m) if imagenes => {
                        if !h.cierra {
                            self.trae_visual(m);
                        }
                        self.pinta_visual(&p, caja, m, espera, n == h.i || rx.hovered());
                    }
                    x => {
                        let boton = Rect::from_center_size(caja.left_center() + vec2(28.0, 0.0), vec2(34.0, 34.0));
                        let con_boton = matches!(x, Opcion::De(m) if m.archivo.is_some());
                        let rb = con_boton.then(|| ui.interact(boton, ui.scope_id().with((sal, "oye")), Sense::click()).on_hover_text("Oírlo").on_hover_cursor(egui::CursorIcon::PointingHand));
                        self.pinta_oido(&p, caja, x, rx.hovered(), espera);
                        if rb.is_some_and(|b| b.clicked()) {
                            suena = Some(n);
                        }
                    }
                }
                if n == h.i && t > 0.6 {
                    marco(&p, caja, pal.texto);
                } else if rx.hovered() {
                    p.rect_stroke(caja, 6, Stroke::new(1.5, pal.tenue), StrokeKind::Middle);
                }
                if rx.clicked() && h.espera.is_none() && suena.is_none() {
                    elige = Some(n);
                }
            }
        });
        ctx.data_mut(|d| d.insert_temp(id_off, sal.state.clamped_offset().y));
        if v.is_empty() && h.medios.is_some() {
            let t = if imagenes { "En este chat no hay videos ni imágenes" } else { "En este chat no hay audios" };
            ui.painter().text(dentro.center() - vec2(0.0, 12.0), Align2::CENTER_CENTER, t, tema::fuerte(14.5), pal.texto);
            ui.painter().text(dentro.center() + vec2(0.0, 12.0), Align2::CENTER_CENTER, "Elige uno de tu equipo, o suéltalo aquí", tema::normal(13.0), pal.tenue);
        }
        // Volver a escribir es dejarlo.
        let escribe = ctx.memory(|m| m.has_focus(egui::Id::unique("redactor")));
        let cerrada = h.cierra;
        if let Some(i) = elige.filter(|_| !cerrada) {
            h.i = i;
        }
        let regresa = atras && !imagenes && h.vuelve;
        if regresa {
            (h.imagen, h.i, h.desde, h.mira) = (None, 0, None, true);
        }
        let propio = h.imagen.as_ref().map(|i| i.0.clone());
        self.hechura = Some(h);
        if cerrada {
            return;
        }
        if regresa {
            self.audio = None;
        } else if cancela || atras || escribe {
            self.deja_hechura();
        } else if let Some(i) = suena {
            if let Opcion::De(m) = &v[i] {
                self.oye(&m.clone());
            }
        } else if let Some(i) = elige {
            match &v[i] {
                Opcion::Propio => {
                    if let Some(r) = propio {
                        self.usa_archivo(r);
                    }
                }
                Opcion::De(m) => self.usa_medio(m),
            }
        } else if busca {
            self.elige_para_hechura(&ctx, imagenes);
        }
    }

    fn dice_opcion(&self, x: &Opcion) -> String {
        match x {
            Opcion::Propio => "El sonido del propio video".into(),
            Opcion::De(m) => {
                let q = if m.mio { "Tú".to_owned() } else { Nombres(&self.nombres).de(&m.autor) };
                let n = m.medio.as_ref().map(|x| x.nombre.clone()).filter(|n| !n.is_empty() && m.tipo == Tipo::Audio);
                format!("{} · {q}", n.unwrap_or_else(|| m.tipo.resumen().to_owned()))
            }
        }
    }

    /// `vivo`: el elegido o el que está bajo el cursor. Los demás stickers se
    /// quedan quietos, que todos juntos gastan mucho.
    fn pinta_visual(&mut self, p: &egui::Painter, r: Rect, m: &Mensaje, espera: bool, vivo: bool) {
        let pal = self.pal();
        let ctx = p.ctx().clone();
        p.rect(r, 6, pal.panel, Stroke::new(1.0, pal.linea), StrokeKind::Inside);
        let entero = m.tipo == Tipo::Sticker;
        let clave = Fuente::Dentro(format!("{}|{}", m.chat, m.id));
        let lado = CAJA * ctx.pixels_per_point();
        let pone = |i: &crate::imagenes::Imagen| (i.cuadro(&ctx), i.tam);
        // Lo mejor que ya haya: moviéndose, quieto o la miniatura del mensaje.
        let mut i = m.archivo.as_ref().filter(|_| vivo && entero).and_then(|a| self.imagenes.archivo(a, lado)).map(pone);
        if i.is_none() {
            i = m.archivo.as_ref().and_then(|a| self.imagenes.pide(Fuente::Quieta(a.clone()), lado, || None)).map(pone);
        }
        if i.is_none() && !m.mini.is_empty() {
            i = self.imagenes.pide(clave, 96.0, || Some(m.mini.clone())).map(pone);
        }
        match i {
            Some((tex, tam)) if entero => {
                let t = tam * ((CAJA - 16.0) / tam.x.max(tam.y).max(1.0));
                p.image(tex, Rect::from_center_size(r.center(), t), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            Some((tex, tam)) => {
                let mut f = egui::epaint::RectShape::filled(r.shrink(1.0), 6, Color32::WHITE);
                f.brush = Some(Arc::new(egui::epaint::Brush { fill_texture_id: tex, uv: cubre(tam) }));
                p.add(f);
            }
            None => {
                tema::pinta_trama(&p.with_clip_rect(r.shrink(6.0).intersect(p.clip_rect())), &self.trama, r.shrink(6.0), 14.0, pal.linea);
                // Que se sepa si viene en camino o si no va a llegar.
                let t = if self.fallos.contains_key(&(m.chat.clone(), m.id.clone())) {
                    "No se pudo\nbajar"
                } else if m.archivo.as_ref().is_some_and(|a| self.imagenes.mala(a)) {
                    "No se puede\nver"
                } else if m.tipo == Tipo::Video {
                    ""
                } else {
                    "Cargando…"
                };
                if !t.is_empty() && !espera {
                    let g = p.layout(t.into(), tema::normal(12.0), pal.tenue, CAJA);
                    let c = Rect::from_center_size(r.center(), g.size());
                    p.rect_filled(c.expand2(vec2(8.0, 4.0)), 4, pal.panel);
                    p.galley(c.min, g, pal.tenue);
                }
            }
        }
        // Lo que se mueve lo dice, y cuánto dura.
        let s = m.medio.as_ref().map_or(0, |x| x.segundos);
        let t = match m.tipo {
            Tipo::Video => Some(if s > 0 { duracion(s) } else { "Video".into() }),
            Tipo::Gif => Some("GIF".into()),
            _ => None,
        };
        if m.tipo == Tipo::Video && !espera {
            p.circle_filled(r.center(), 17.0, Color32::from_black_alpha(165));
            triangulo(p, r.center() + vec2(1.0, 0.0), 7.0, Color32::WHITE);
        }
        if let Some(t) = t {
            burbuja::pinta_nota(p, r, t);
        }
        if espera {
            p.rect_filled(r.shrink(1.0), 6, Color32::from_black_alpha(150));
            gira(p, r.center(), 13.0, Color32::WHITE);
        }
    }

    fn pinta_oido(&mut self, p: &egui::Painter, r: Rect, x: &Opcion, encima: bool, espera: bool) {
        let pal = self.pal();
        p.rect(r, 6, if encima { pal.linea } else { pal.panel }, Stroke::new(1.0, pal.linea), StrokeKind::Inside);
        let c = r.left_center() + vec2(28.0, 0.0);
        p.circle_filled(c, 16.0, pal.realce);
        let Opcion::De(m) = x else {
            burbuja::altavoz(p, c, 1.0, pal.sobre_realce, true);
            p.text(pos2(r.left() + 58.0, r.center().y), Align2::LEFT_CENTER, "El sonido del propio video", tema::fuerte(14.0), pal.texto);
            return;
        };
        let clave = format!("{}|{}", m.chat, m.id);
        let oye = self.audio.as_ref().filter(|a| a.clave == clave).map(|a| (a.sonando(), if a.dura > 0.0 { (a.posicion() / a.dura) as f32 } else { 0.0 }));
        if espera {
            gira(p, c, 8.0, pal.sobre_realce);
        } else if oye.is_some_and(|o| o.0) {
            for k in [-1.0, 1.0] {
                p.rect_filled(Rect::from_center_size(c + vec2(k * 3.6, 0.0), vec2(3.6, 13.0)), 1, pal.sobre_realce);
            }
        } else if m.archivo.is_some() {
            triangulo(p, c + vec2(0.5, 0.0), 6.5, pal.sobre_realce);
        } else {
            p.line_segment([c - vec2(0.0, 6.0), c + vec2(0.0, 5.0)], Stroke::new(2.0, pal.sobre_realce));
            p.add(Shape::line(vec![c + vec2(-5.0, 1.0), c + vec2(0.0, 6.0), c + vec2(5.0, 1.0)], Stroke::new(2.0, pal.sobre_realce)));
        }
        let d = m.medio.clone().unwrap_or_default();
        p.text(pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, duracion(d.segundos), tema::fuerte(13.0), pal.texto);
        // La onda, con lo que se va a usar más marcado que lo demás.
        let derecha = r.right() - 62.0;
        let onda = Rect::from_min_max(pos2((derecha - 190.0).max(r.left() + 200.0), r.top() + 11.0), pos2(derecha, r.bottom() - 11.0));
        if !d.onda.is_empty() && onda.width() > 60.0 {
            let n = (onda.width() / 4.0) as usize;
            let entra = DURA_STICKER as f32 / d.segundos.max(1) as f32;
            for i in 0..n {
                let (f, h) = ((i as f32 + 0.5) / n as f32, 3.0 + f32::from(d.onda[i * d.onda.len() / n]) / 100.0 * (onda.height() - 3.0));
                let suena = oye.is_some_and(|o| f <= o.1);
                p.rect_filled(Rect::from_center_size(pos2(onda.left() + f * onda.width(), onda.center().y), vec2(2.4, h)), 1, if suena { pal.texto } else if f <= entra { pal.tenue } else { pal.linea });
            }
        }
        let t = p.with_clip_rect(r.with_max_x(if onda.width() > 60.0 && !d.onda.is_empty() { onda.left() - 10.0 } else { derecha }).intersect(p.clip_rect()));
        let q = if m.mio { "Tú".to_owned() } else { Nombres(&self.nombres).de(&m.autor) };
        let nombre = if m.tipo == Tipo::Audio && !d.nombre.is_empty() { d.nombre } else { "Nota de voz".into() };
        t.text(pos2(r.left() + 58.0, r.center().y - 9.0), Align2::LEFT_CENTER, nombre, tema::fuerte(13.5), pal.texto);
        t.text(pos2(r.left() + 58.0, r.center().y + 9.0), Align2::LEFT_CENTER, format!("{q} · {}", crate::cuando::dice(m.hora, ahora())), tema::normal(12.0), pal.tenue);
    }

    // ── La barra ─────────────────────────────────────────────────────────
    /// Lo que ocupa sobre el cuadro de texto, ya a medio crecer o encogerse.
    pub(super) fn alto_haciendo(&mut self, ctx: &egui::Context) -> f32 {
        // Llena un momento, para que se vea llegar, y se va.
        self.haciendo.retain(|h| h.fin.is_none_or(|f| f.elapsed() < Duration::from_millis(320)));
        let hay = self.haciendo.iter().any(|h| h.chat == self.charla.jid);
        if self.haciendo.iter().any(|h| h.fin.is_some()) {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        BARRA * ctx.animate_bool_with_time(egui::Id::unique(("se hace", &self.charla.jid)), hay, 0.16)
    }
    pub(super) fn pinta_haciendo(&mut self, ui: &mut Ui, r: Rect) {
        if r.height() < 1.0 {
            return;
        }
        let pal = self.pal();
        let p = ui.painter().with_clip_rect(r);
        p.rect_filled(r, 0, pal.panel);
        p.hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, pal.linea));
        let v: Vec<&Haciendo> = self.haciendo.iter().filter(|h| h.chat == self.charla.jid).collect();
        let Some(u) = v.last() else { return };
        let por = v.iter().map(|h| h.por).sum::<u32>() as f32 / v.len() as f32 / 100.0;
        let listo = v.iter().all(|h| h.fin.is_some());
        let k = ui.ctx().animate_value_with_time(egui::Id::unique(("cuánto lleva", u.n)), por, 0.25);
        let t = match (listo, v.len(), u.con_sonido) {
            (true, ..) => "Listo, ahí va".to_owned(),
            (_, 1, true) => "Haciendo tu sticker con sonido".to_owned(),
            (_, 1, false) => "Haciendo tu sticker".to_owned(),
            (_, n, _) => format!("Haciendo {n} stickers"),
        };
        let y = r.top() + 13.0;
        p.text(pos2(r.left() + 24.0, y), Align2::LEFT_CENTER, t, tema::fuerte(12.0), pal.texto);
        p.text(pos2(r.right() - 48.0, y), Align2::RIGHT_CENTER, format!("{:.0} %", k * 100.0), tema::normal(12.0), pal.tenue);
        let b = Rect::from_min_max(pos2(r.left() + 24.0, r.top() + 25.0), pos2(r.right() - 48.0, r.top() + 29.0));
        p.rect_filled(b, 2, pal.linea);
        p.rect_filled(b.with_max_x(b.left() + b.width() * k), 2, pal.texto);
        if !listo && r.height() > BARRA - 1.0 && aspa(ui, pos2(r.right() - 26.0, r.center().y), "dejar sticker", pal) {
            let quien = self.charla.jid.clone();
            for h in self.haciendo.iter().filter(|h| h.chat == quien) {
                self.motor.deja_sticker(h.n);
            }
            self.haciendo.retain(|h| h.chat != quien);
        }
    }
}

/// El trozo de una imagen que llena un cuadrado sin estirarse.
fn cubre(tam: egui::Vec2) -> Rect {
    let l = tam.x.min(tam.y).max(1.0);
    Rect::from_center_size(pos2(0.5, 0.5), vec2(l / tam.x.max(1.0), l / tam.y.max(1.0)))
}
fn triangulo(p: &egui::Painter, c: egui::Pos2, t: f32, color: Color32) {
    p.add(Shape::convex_polygon(vec![c + vec2(-t * 0.7, -t), c + vec2(t, 0.0), c + vec2(-t * 0.7, t)], color, Stroke::NONE));
}
fn gira(p: &egui::Painter, c: egui::Pos2, rad: f32, color: Color32) {
    let t = p.ctx().input(|i| i.time) as f32 * 5.0;
    p.add(Shape::line((0..=14).map(|i| c + egui::Vec2::angled(t + i as f32 * 0.3) * rad).collect(), Stroke::new(2.5, color)));
    p.ctx().request_repaint_after(Duration::from_millis(33));
}
