//! Lo que rodea a la conversación: adjuntar, oír, grabar, buscar, nombrar,
//! corregir, reenviar y ver en grande.

use super::*;
use crate::paneles::{Elegido, casilla};
use crate::portapapeles::nombre_nuevo;

pub(super) struct Panel {
    /// El mensaje al que se reacciona; `None` si es para escribir.
    reacciona: Option<String>,
}
impl Panel {
    pub(super) fn escribir() -> Self {
        Panel { reacciona: None }
    }
    pub(super) fn reaccion(id: String) -> Self {
        Panel { reacciona: Some(id) }
    }
}

/// Buscar dentro del chat abierto.
pub(super) struct EnChat {
    texto: String,
    pedido: String,
    cuando: Option<Instant>,
    hallados: Vec<String>,
    i: usize,
    enfocar: bool,
}
impl EnChat {
    pub(super) fn nueva() -> Self {
        EnChat { texto: String::new(), pedido: String::new(), cuando: None, hallados: vec![], i: 0, enfocar: true }
    }
}

pub(super) struct Reenvio {
    m: Mensaje,
    /// Las fotos, si es un álbum entero.
    ids: Vec<String>,
    a: Vec<String>,
    buscar: String,
    /// El renglón elegido con el teclado.
    i: usize,
    mira: bool,
    id: Option<egui::Id>,
}
impl Reenvio {
    pub(super) fn de(m: Mensaje, ids: Vec<String>) -> Self {
        Reenvio { m, ids, a: vec![], buscar: String::new(), i: 0, mira: false, id: None }
    }
}

pub(super) struct Visor {
    pub(super) ruta: PathBuf,
    video: Option<Video>,
    zoom: f32,
    corre: egui::Vec2,
    pub(super) pide: Pedido,
    /// Es de una sola vista: no se guarda, y al cerrar se borra.
    pub(super) una_vez: bool,
    /// Un texto en vez de un archivo.
    pub(super) texto: Option<String>,
}
impl Visor {
    /// Al cerrarla puede desvanecerse: de un video ya no hay cuadro, y lo de una
    /// sola vista no debe quedar ni un momento.
    pub(super) fn puede_quedar(&self) -> bool {
        !self.una_vez && self.video.is_none()
    }
    pub(super) fn sonando(&self) -> bool {
        self.video.as_ref().is_some_and(|v| v.sonando())
    }
    pub(super) fn se_oye(&self) -> bool {
        self.video.as_ref().is_some_and(|v| v.se_oye())
    }
}
impl Drop for Visor {
    fn drop(&mut self) {
        if self.una_vez {
            self.video = None;
            if self.texto.is_none() {
                let _ = std::fs::remove_file(&self.ruta);
            }
        }
    }
}
/// Lo que se pidió con el teclado y se atiende al dibujar.
#[derive(Default)]
pub(super) struct Pedido {
    pub(super) copiar: bool,
    pub(super) guardar: bool,
    pub(super) abrir: bool,
}
impl Visor {
    pub(super) fn foto(ruta: PathBuf) -> Self {
        Visor { ruta, video: None, zoom: 1.0, corre: egui::Vec2::ZERO, pide: Pedido::default(), una_vez: false, texto: None }
    }
    pub(super) fn pausa(&mut self) {
        if let Some(x) = &mut self.video {
            if x.sonando() { x.pausa() } else { x.sigue() }
        }
    }
    pub(super) fn salta(&mut self, s: f64) {
        if let Some(x) = self.video.as_mut().filter(|x| !x.bucle && x.dura > 0.0) {
            x.salta((x.posicion() + s).clamp(0.0, x.dura));
        }
    }
    pub(super) fn acerca(&mut self, k: f32) {
        if self.video.is_none() {
            let z = (self.zoom * k).clamp(1.0, 8.0);
            self.corre *= z / self.zoom;
            self.zoom = z;
        }
    }
}

const REDACTOR: &str = "redactor";
const ESPERA: Duration = Duration::from_millis(220);

/// Lo de carpetas temporales desaparece al reiniciar.
fn pesa_mucho(r: &std::path::Path) -> bool {
    std::fs::metadata(r).is_ok_and(|m| m.len() > idkchat_motor::TOPE_ARCHIVO)
}

fn temporal(r: &std::path::Path) -> bool {
    r.starts_with(std::env::temp_dir()) || std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|d| r.starts_with(d))
}

/// Un pedazo del mensaje alrededor de lo buscado.
fn recorte(t: &str, q: &str) -> String {
    let t = t.replace('\n', " ");
    let c: Vec<char> = t.chars().collect();
    // Quitar tildes no cambia el número de letras en lo que nos importa; si
    // lo cambiara, solo se mueve un poco el recorte.
    let i = sin_tildes(&t).find(&sin_tildes(q)).map(|b| sin_tildes(&t)[..b].chars().count()).unwrap_or(0);
    if i < 24 {
        return t;
    }
    // Desde el comienzo de una palabra.
    let a = (i.saturating_sub(16)..i.min(c.len())).find(|k| c[*k].is_whitespace()).map(|k| k + 1).unwrap_or(i.min(c.len()));
    format!("…{}", c[a..].iter().collect::<String>())
}

/// La palabra con @ donde está el cursor: (dónde empieza, lo escrito).
fn a_quien(t: &str, cursor: usize) -> Option<(usize, String)> {
    let c: Vec<char> = t.chars().take(cursor).collect();
    let i = c.iter().rposition(|x| *x == '@')?;
    let antes = i.checked_sub(1).map(|j| c[j]);
    let palabra: String = c[i + 1..].iter().collect();
    (antes.is_none_or(|x| x.is_whitespace() || x == '(') && !palabra.contains(char::is_whitespace)).then_some((i, palabra))
}

/// Cambia lo que se ve (@Mora) por lo que espera WhatsApp (@573…).
pub(super) fn traduce(t: &str, menciones: &[(String, String)]) -> (String, Vec<String>) {
    let mut t = t.to_owned();
    let mut v = vec![];
    // Los más largos primero: «@Ana María» antes que «@Ana».
    let mut m: Vec<_> = menciones.iter().collect();
    m.sort_by_key(|x| std::cmp::Reverse(x.0.len()));
    for (visto, jid) in m {
        if t.contains(visto.as_str()) && !v.contains(jid) {
            t = t.replace(visto.as_str(), &format!("@{}", jid.split(['@', ':']).next().unwrap_or("")));
            v.push(jid.clone());
        }
    }
    (t, v)
}

impl Ventana {
    // ── Adjuntar y enviar ────────────────────────────────────────────────
    /// Abre el diálogo del sistema para elegir archivos.
    pub(super) fn elige_archivos(&mut self, ctx: &egui::Context) {
        self.elige(ctx, None);
    }
    /// La foto nueva de un grupo.
    pub(super) fn elige_foto(&mut self, ctx: &egui::Context, grupo: String) {
        self.elige(ctx, Some(grupo));
    }
    fn elige(&mut self, ctx: &egui::Context, grupo: Option<String>) {
        if self.elegir.is_some() {
            return;
        }
        let foto = grupo.is_some();
        self.para_hechura = false;
        self.foto_para = grupo;
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let d = rfd::FileDialog::new();
            let _ = tx.send(if foto {
                d.set_title("Foto del grupo").add_filter("Imágenes", &["jpg", "jpeg", "png"]).pick_file().into_iter().collect()
            } else {
                d.set_title("Elegir archivos").pick_files().unwrap_or_default()
            });
            ctx.request_repaint();
        });
        self.elegir = Some(rx);
    }

    /// De este equipo, para un sticker.
    pub(super) fn elige_para_hechura(&mut self, ctx: &egui::Context, imagen: bool) {
        if self.elegir.is_some() {
            return;
        }
        (self.para_hechura, self.foto_para) = (true, None);
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let d = rfd::FileDialog::new();
            let d = if imagen { d.set_title("Para el sticker").add_filter("Imágenes y videos", &super::hechura::VISUAL) } else { d.set_title("El sonido del sticker").add_filter("Audios y videos", &[&super::hechura::SONIDO[..], &super::hechura::VIDEO].concat()) };
            let _ = tx.send(d.pick_file().into_iter().collect());
            ctx.request_repaint();
        });
        self.elegir = Some(rx);
    }

    pub(super) fn adjunta(&mut self, v: Vec<PathBuf>) {
        let v: Vec<_> = v.into_iter().filter(|r| r.is_file()).collect();
        if v.is_empty() {
            return;
        }
        if self.hechura.as_ref().is_some_and(|h| !h.cierra) {
            return self.usa_archivo(v[0].clone());
        }
        if self.charla.jid.is_empty() {
            self.avisa("Abre un chat para adjuntarlo");
            return;
        }
        if let Some(m) = self.no_se_escribe() {
            return self.avisa(m);
        }
        if self.editando.take().is_some() {
            self.texto.clear();
        }
        for r in v {
            if self.adjuntos.len() >= 30 {
                self.avisa("Hasta 30 archivos por vez");
                break;
            }
            if !self.adjuntos.contains(&r) {
                self.adjuntos.push(r);
            }
        }
        self.enfocar = true;
    }

    pub(super) fn recibe_soltado(&mut self, ctx: &egui::Context) {
        let v: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        self.adjunta(v);
        #[cfg(target_os = "linux")]
        while let Some(s) = self.arrastre.as_ref().and_then(|a| a.siguiente()) {
            use crate::arrastre::Suceso;
            match s {
                Suceso::Encima(si) => self.encima = si,
                Suceso::Archivos(v) => self.adjunta(v),
                Suceso::Texto(t) if !self.charla.jid.is_empty() => {
                    self.texto.push_str(&t);
                    self.cursor(ctx, self.texto.chars().count());
                }
                Suceso::Texto(_) => {}
            }
        }
    }

    /// Por qué no salen todavía los adjuntos, si alguno pesa demasiado.
    fn no_caben(&self) -> Option<String> {
        let r = self.adjuntos.iter().find(|r| pesa_mucho(r))?;
        Some(if !self.comprimiendo.is_empty() {
            "Espera a que termine de comprimir".to_owned()
        } else if idkchat_motor::se_comprime(r) {
            "Comprime o quita lo que pasa de 64 MB".to_owned()
        } else {
            format!("«{}» pasa de 64 MB y no se puede comprimir", r.file_name().unwrap_or_default().to_string_lossy())
        })
    }

    /// Lo escrito, los adjuntos o lo que se está grabando, para que solo se
    /// pueda abrir una vez.
    pub(super) fn envia_una_vez(&mut self) {
        let meta = idkchat_motor::META;
        let (texto, menciones) = traduce(self.texto.trim(), &self.menciones);
        let no = if let Some(m) = self.no_se_escribe() {
            m
        } else if self.editando.is_some() {
            "Termina antes de corregir ese mensaje"
        } else if self.adjuntos.iter().any(|r| !idkchat_motor::va_en_album(r)) {
            "Para ver una sola vez solo van fotos, videos, notas de voz y texto"
        } else if let Some(m) = self.no_caben() {
            return self.avisa(m);
        } else if texto.is_empty() && self.adjuntos.is_empty() && self.grabacion.is_none() {
            "Escribe antes el mensaje"
        } else if self.charla.jid == meta || menciones.iter().any(|j| j == meta) || self.cita.as_ref().is_some_and(|m| m.autor == meta) {
            "Meta AI no recibe mensajes de una sola vista"
        } else if self.grabacion.is_some() {
            return self.manda_voz(true);
        } else {
            let chat = self.charla.jid.clone();
            let gente = std::mem::take(&mut self.van_todos);
            self.texto.clear();
            self.menciones.clear();
            self.ultimo_tecleo = None;
            self.enfocar = true;
            self.una_vez = false;
            self.comprimidos.clear();
            let v = std::mem::take(&mut self.adjuntos);
            let cita = self.cita.take().map(|m| m.id);
            // Cada foto se abre por su lado; el texto y la cita van con la primera.
            let mut primera = Some((texto, cita, menciones, gente));
            if v.is_empty() {
                let (texto, cita, menciones, gente) = primera.expect("recién puesta");
                let o = Orden::TextoUnaVez { chat, texto, cita, menciones };
                return self.motor.manda(if gente.is_empty() { o } else { Orden::ATodos { que: Box::new(o), gente } });
            }
            for r in v {
                let (texto, cita, menciones, gente) = primera.take().unwrap_or_default();
                let o = Orden::ArchivoUnaVez { chat: chat.clone(), ruta: self.a_salvo(r), texto, cita, menciones, voz: None };
                self.motor.manda(if gente.is_empty() { o } else { Orden::ATodos { que: Box::new(o), gente } });
            }
            return self.al_final();
        };
        self.avisa(no);
        self.enfocar = true;
    }

    pub(super) fn envia(&mut self) {
        if self.hace_punto() {
            return;
        }
        let mut gente = std::mem::take(&mut self.van_todos);
        if self.una_vez && self.editando.is_none() {
            return self.envia_una_vez();
        }
        // Solo con el primero: un aviso basta.
        let mut con_aviso = move |o: Orden| if gente.is_empty() { o } else { Orden::ATodos { que: Box::new(o), gente: std::mem::take(&mut gente) } };
        let chat = self.charla.jid.clone();
        let (texto, menciones) = traduce(self.texto.trim(), &self.menciones);
        if chat.is_empty() || (texto.is_empty() && self.adjuntos.is_empty()) {
            return;
        }
        // Antes de tocar nada: lo escrito y los adjuntos se quedan.
        if self.editando.is_none()
            && let Some(m) = self.no_caben()
        {
            return self.avisa(m);
        }
        self.comprimidos.clear();
        self.texto.clear();
        self.menciones.clear();
        self.ultimo_tecleo = None;
        self.enfocar = true;
        if let Some(id) = self.editando.take() {
            self.motor.manda(Orden::Editar { chat, id, texto, menciones });
            return;
        }
        let mut cita = self.cita.take().map(|m| m.id);
        if self.adjuntos.is_empty() {
            self.motor.manda(con_aviso(Orden::Texto { chat, texto, cita, menciones }));
        } else {
            // Dos o más fotos o videos van juntos, donde estaba el primero; lo
            // demás, suelto. El texto y la cita van con lo primero que salga.
            let mut texto = texto;
            let v = std::mem::take(&mut self.adjuntos);
            let mut juntas: Vec<PathBuf> = v.iter().filter(|r| idkchat_motor::va_en_album(r)).cloned().collect();
            let hay = juntas.len() > 1;
            for r in v {
                let en_album = hay && idkchat_motor::va_en_album(&r);
                if en_album && juntas.is_empty() {
                    continue;
                }
                let menciones = if texto.is_empty() { vec![] } else { menciones.clone() };
                let (chat, texto, cita) = (chat.clone(), std::mem::take(&mut texto), cita.take());
                self.motor.manda(con_aviso(if en_album {
                    Orden::Album { chat, rutas: std::mem::take(&mut juntas).into_iter().map(|r| self.a_salvo(r)).collect(), texto, cita, menciones }
                } else {
                    Orden::Archivo { chat, ruta: self.a_salvo(r), texto, cita, menciones }
                }));
            }
        }
        self.al_final();
    }

    /// Una copia de lo que está en una carpeta temporal: puede irse antes de salir.
    fn a_salvo(&self, r: PathBuf) -> PathBuf {
        let envios = self.motor.carpeta_envios();
        if !temporal(&r) || r.starts_with(&envios) {
            return r;
        }
        let d = destino_libre(&envios, &r.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        if std::fs::copy(&r, &d).is_ok() { d } else { r }
    }

    pub(super) fn comprime_todo(&mut self) {
        let v: Vec<PathBuf> = self.adjuntos.iter().filter(|r| pesa_mucho(r) && idkchat_motor::se_comprime(r)).cloned().collect();
        if v.is_empty() {
            self.avisa(if self.adjuntos.iter().any(|r| pesa_mucho(r)) { "Solo se comprimen videos, audios e imágenes" } else { "Ningún adjunto pasa de 64 MB" });
        }
        for r in v {
            self.comprime(r);
        }
    }
    fn comprime(&mut self, r: PathBuf) {
        if !self.comprimiendo.contains_key(&r) {
            self.motor.comprime(r.clone());
            self.comprimiendo.insert(r, 0);
        }
        self.enfocar = true;
    }
    /// El liviano toma el lugar del pesado, que no se toca.
    pub(super) fn comprimido(&mut self, ruta: &std::path::Path, res: Result<PathBuf, String>) {
        let esperado = self.comprimiendo.remove(ruta).is_some();
        match (res, self.adjuntos.iter_mut().find(|r| *r == ruta)) {
            (Ok(a), Some(r)) if esperado => {
                r.clone_from(&a);
                self.comprimidos.insert(a);
            }
            (Ok(a), _) => {
                let _ = std::fs::remove_file(a);
            }
            (Err(e), Some(_)) => self.avisa(e),
            _ => {}
        }
    }
    /// Lo que se quitó, por donde sea que se quitara, deja de comprimirse y
    /// no se queda ocupando disco.
    pub(super) fn cuida_comprimidos(&mut self) {
        let (adjuntos, motor) = (&self.adjuntos, &self.motor);
        self.comprimiendo.retain(|r, _| adjuntos.contains(r) || {
            motor.deja_comprimir(r);
            false
        });
        self.comprimidos.retain(|r| adjuntos.contains(r) || {
            let _ = std::fs::remove_file(r);
            false
        });
    }

    /// Al último mensaje, aunque se esté viendo algo viejo.
    pub(super) fn al_final(&mut self) {
        if self.charla.hay_despues {
            self.charla.cargando = true;
            self.motor.manda(Orden::Abrir { chat: self.charla.jid.clone() });
        } else {
            self.charla.bajar = true;
        }
    }

    pub(super) fn pinta_adjuntos(&mut self, ui: &mut Ui, r: Rect) {
        let pal = self.pal();
        let (mut quita, mut achica) = (None, None);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r).id_salt("adjuntos"));
        egui::ScrollArea::horizontal().auto_shrink(false).show(&mut u, |ui| {
            ui.horizontal(|ui| {
                for (i, a) in self.adjuntos.iter().enumerate() {
                    let ext = a.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                    let img = matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif").then(|| self.imagenes.archivo(a, 160.0).map(|i| (i.cuadro(ui.ctx()), i.tam))).flatten();
                    let solo = self.adjuntos.len() == 1;
                    let ancho = if solo { r.width().min(420.0) } else { 72.0 };
                    let (caja, resp) = ui.allocate_exact_size(vec2(ancho, 68.0), Sense::hover());
                    let mini = Rect::from_min_size(caja.min + vec2(0.0, 2.0), vec2(66.0, 64.0));
                    match img {
                        Some((t, tam)) => burbuja::pinta_foto(ui.painter(), mini, t, tam, 4, false),
                        None => {
                            ui.painter().text(mini.center(), Align2::CENTER_CENTER, if ext.is_empty() { "?".into() } else { ext.to_uppercase().chars().take(5).collect::<String>() }, tema::fuerte(13.0), pal.texto);
                        }
                    }
                    ui.painter().rect_stroke(mini, 4, Stroke::new(1.5, pal.texto), StrokeKind::Inside);
                    let n = a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if solo {
                        let p = ui.painter().with_clip_rect(caja);
                        p.text(caja.min + vec2(80.0, 16.0), Align2::LEFT_TOP, &n, tema::fuerte(13.5), pal.texto);
                        p.text(caja.min + vec2(80.0, 36.0), Align2::LEFT_TOP, burbuja::peso(std::fs::metadata(a).map(|m| m.len()).unwrap_or(0)), tema::normal(12.0), pal.tenue);
                    } else {
                        resp.on_hover_text(n);
                    }
                    if pesa_mucho(a) {
                        // Solo, a la derecha y con sitio; entre varios, al pie.
                        let b = if solo { Rect::from_min_size(caja.min + vec2(160.0, 32.0), vec2((caja.width() - 160.0).clamp(66.0, 190.0), 26.0)) } else { Rect::from_min_max(pos2(mini.left(), mini.bottom() - 20.0), mini.max) };
                        let va = self.comprimiendo.get(a);
                        let puede = va.is_none() && idkchat_motor::se_comprime(a);
                        let ancho = b.width() > 150.0;
                        let t = match va {
                            Some(p) if ancho => format!("Comprimiendo… {p} %"),
                            Some(p) => format!("{p} %"),
                            None if !puede => if ancho { "Pasa de 64 MB" } else { "+64 MB" }.to_owned(),
                            None => if ancho { "Comprimir a 64 MB" } else { "Comprimir" }.to_owned(),
                        };
                        let k = ui.interact(b, ui.scope_id().with(("comprime", i)), if puede { Sense::click() } else { Sense::hover() });
                        k.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, puede, &t));
                        let k = k.on_hover_text(if puede { "Pesa demasiado para enviarlo. El original no se toca" } else if va.is_some() { "Quítalo para cancelar" } else { "Solo se comprimen videos, audios e imágenes" });
                        let (f, l) = if puede { (pal.realce, pal.sobre_realce) } else { (pal.fondo, pal.texto) };
                        ui.painter().rect(b, 4, f, Stroke::new(1.5, pal.texto), StrokeKind::Inside);
                        if let Some(p) = va {
                            let lleno = Rect::from_min_max(pos2(b.left() + 2.0, b.bottom() - 4.0), pos2(b.left() + 2.0 + (b.width() - 4.0) * *p as f32 / 100.0, b.bottom() - 2.0));
                            ui.painter().rect_filled(lleno, 0, pal.texto);
                        }
                        ui.painter().text(b.center(), Align2::CENTER_CENTER, &t, tema::fuerte(if ancho { 12.5 } else { 11.0 }), l);
                        if puede && k.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            achica = Some(a.clone());
                        }
                    }
                    let c = mini.right_top() + vec2(-9.0, 9.0);
                    ui.painter().circle(c, 9.0, pal.fondo, Stroke::new(1.5, pal.texto));
                    if aspa(ui, c, ("quita", i), pal) {
                        quita = Some(i);
                    }
                }
            });
        });
        if let Some(i) = quita {
            self.adjuntos.remove(i);
        }
        if let Some(r) = achica {
            self.comprime(r);
        }
    }

    // ── Escribir ─────────────────────────────────────────────────────────
    /// Pone el foco en el cuadro con el cursor en esa letra.
    pub(super) fn cursor(&mut self, ctx: &egui::Context, i: usize) {
        let id = egui::Id::unique(REDACTOR);
        let mut e = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        e.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(i))));
        e.store(ctx, id);
        self.enfocar = true;
        ctx.request_repaint();
    }
    pub(super) fn donde_va(&self, ctx: &egui::Context) -> usize {
        let n = self.texto.chars().count();
        egui::text_edit::TextEditState::load(ctx, egui::Id::unique(REDACTOR)).and_then(|e| e.cursor.char_range()).map(|r| usize::from(r.primary.index)).unwrap_or(n).min(n)
    }
    /// Cambia las letras de `a` a `b` por `t` y deja el cursor después.
    pub(super) fn inserta(&mut self, ctx: &egui::Context, a: usize, b: usize, t: &str) {
        let c: Vec<char> = self.texto.chars().collect();
        self.texto = c[..a].iter().copied().chain(t.chars()).chain(c[b..].iter().copied()).collect();
        self.cursor(ctx, a + t.chars().count());
    }

    pub(super) fn nombra(&mut self, ctx: &egui::Context, jid: &str, nombre: &str) {
        let visto = format!("@{nombre}");
        let i = self.donde_va(ctx);
        let pega = i > 0 && !self.texto.chars().nth(i - 1).is_some_and(char::is_whitespace);
        self.inserta(ctx, i, i, &format!("{}{visto} ", if pega { " " } else { "" }));
        self.menciones.push((visto, jid.to_owned()));
    }

    /// Sugerencias al escribir @ en un grupo. `true` si se quedó con el Enter.
    pub(super) fn pinta_menciones(&mut self, ui: &mut Ui, id: egui::Id, caja: Rect) -> bool {
        if !ui.memory(|m| m.has_focus(id)) {
            return false;
        }
        let Some(todos) = self.miembros.get(&self.charla.jid) else { return false };
        let cursor = self.donde_va(ui.ctx());
        let Some((ini, q)) = a_quien(&self.texto, cursor) else { return false };
        let q = sin_tildes(&q);
        let mut v: Vec<(String, String)> = todos.iter().filter(|(j, n)| sin_tildes(n).split_whitespace().any(|p| p.trim_start_matches('+').starts_with(&q)) || (!q.is_empty() && j.starts_with(&q))).take(6).cloned().collect();
        // A todos de una vez, si es un comienzo de «todos».
        if self.con_puntos(&self.charla.jid) && self.editando.is_none() && "todos".starts_with(&q) {
            v.truncate(5);
            v.insert(if q.is_empty() { v.len() } else { 0 }, (String::new(), "todos".into()));
        }
        // Meta AI no está en el grupo, pero se la puede llamar con un texto.
        if self.editando.is_none() && self.adjuntos.is_empty() && ["meta ai", "ai"].iter().any(|n| n.starts_with(&q)) {
            v.insert(if q.is_empty() { v.len() } else { 0 }, (idkchat_motor::META.into(), "Meta AI".into()));
        }
        if v.is_empty() {
            return false;
        }
        let paso = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown) as i32 - i.consume_key(Modifiers::NONE, Key::ArrowUp) as i32);
        self.mencion_elegida = (self.mencion_elegida.min(v.len() - 1) as i32 + paso).rem_euclid(v.len() as i32) as usize;
        let mut elige = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter) | i.consume_key(Modifiers::NONE, Key::Tab)).then_some(self.mencion_elegida);
        let pal = self.pal();
        let alto = v.len() as f32 * 42.0 + 8.0;
        let r = Rect::from_min_size(pos2(caja.left(), caja.top() - alto - 8.0), vec2(280.0f32.min(caja.width()), alto));
        let a = egui::Area::new(egui::Id::unique("menciones")).order(egui::Order::Foreground).fixed_pos(r.min).show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(r.size(), Sense::hover());
            ui.painter().rect(r, 6, pal.panel, Stroke::new(1.5, pal.texto), StrokeKind::Inside);
            for (i, (j, n)) in v.iter().enumerate() {
                let f = Rect::from_min_size(r.min + vec2(4.0, 4.0 + i as f32 * 42.0), vec2(r.width() - 8.0, 42.0));
                let rf = ui.interact(f, ui.scope_id().with(j), Sense::click());
                if i == self.mencion_elegida || rf.hovered() {
                    ui.painter().rect_filled(f, 4, pal.linea);
                }
                let todos = j.is_empty();
                if todos {
                    ui.painter().circle_filled(f.left_center() + vec2(23.0, 0.0), 14.0, pal.realce);
                    ui.painter().text(f.left_center() + vec2(23.0, 0.0), Align2::CENTER_CENTER, "@", tema::fuerte(14.0), pal.sobre_realce);
                } else {
                    self.avatar(ui, f.left_center() + vec2(23.0, 0.0), 14.0, j, n, false);
                }
                ui.painter().with_clip_rect(f).text(f.left_center() + vec2(47.0, 0.0), Align2::LEFT_CENTER, if todos { "todos: avisa a todo el grupo" } else { n }, tema::normal(14.0), pal.texto);
                if rf.clicked() {
                    elige = Some(i);
                }
            }
        });
        crate::suave::asoma(ui.ctx(), a.response.layer_id, vec2(0.0, 10.0));
        if let Some(i) = elige {
            let (j, n) = v[i].clone();
            let visto = format!("@{n}");
            self.inserta(ui.ctx(), ini, cursor, &format!("{visto} "));
            if !j.is_empty() {
                self.menciones.push((visto, j));
            }
            self.mencion_elegida = 0;
            return true;
        }
        false
    }

    pub(super) fn edita(&mut self, m: &Mensaje) {
        // Las menciones vuelven a verse con nombre mientras se corrige.
        let mut t = m.texto.clone();
        self.menciones.clear();
        for n in &m.nombra {
            let visto = format!("@{}", if n.yo { "Tú".to_owned() } else { Nombres(&self.nombres).llama(n) });
            t = t.replace(&format!("@{}", n.num), &visto);
            self.menciones.push((visto, n.escrito()));
        }
        (self.cita, self.editando) = (None, Some(m.id.clone()));
        self.adjuntos.clear();
        self.texto = t;
        self.enfocar = true;
    }

    // ── Emojis y stickers ────────────────────────────────────────────────
    pub(super) fn pinta_panel(&mut self, ctx: &egui::Context, abajo: Rect) {
        let Some(mut p) = self.panel.take() else { return };
        let pal = self.pal();
        let mut sigue = true;
        // El clic que lo cierra no debe tocar nada de lo que hay debajo.
        let pantalla = ctx.content_rect();
        let fuera = egui::Area::new(egui::Id::unique("fuera del panel")).order(egui::Order::Middle).fixed_pos(pantalla.min).show(ctx, |ui| ui.allocate_rect(pantalla.with_max_y(abajo.top()), Sense::click()).clicked()).inner;
        let r = egui::Area::new(egui::Id::unique("panel")).order(egui::Order::Foreground).pivot(Align2::LEFT_BOTTOM).fixed_pos(pos2(abajo.left() + 14.0, abajo.top() - 8.0)).constrain(true).show(ctx, |ui| {
            egui::Frame::NONE.fill(pal.panel).stroke(Stroke::new(1.5, pal.texto)).corner_radius(6).inner_margin(10).show(ui, |ui| self.selector.muestra(ui, pal, &mut self.imagenes, p.reacciona.is_some())).inner
        });
        crate::suave::asoma(ctx, r.response.layer_id, vec2(0.0, 14.0));
        crate::suave::deja(ctx, r.response.layer_id, true);
        match r.inner {
            Some(Elegido::Emoji(e)) => {
                self.guarda_ajustes();
                match p.reacciona.take() {
                    Some(id) => {
                        self.motor.manda(Orden::Reaccionar { chat: self.charla.jid.clone(), id, emoji: e });
                        sigue = false;
                    }
                    None => {
                        let i = self.donde_va(ctx);
                        self.inserta(ctx, i, i, &e);
                        self.enfocar = false;
                    }
                }
            }
            Some(Elegido::Sticker(ruta)) => {
                let cita = self.cita.take().map(|m| m.id);
                self.motor.manda(Orden::Sticker { chat: self.charla.jid.clone(), ruta, cita });
                self.al_final();
                sigue = false;
            }
            Some(Elegido::QuitarSticker(ruta)) => self.motor.manda(Orden::QuitarSticker { ruta }),
            None => {}
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            sigue = false;
            self.enfocar = true;
        }
        if fuera && !egui::Popup::is_any_open(ctx) {
            sigue = false;
            self.enfocar = true;
        }
        if sigue {
            self.panel = Some(p);
        }
    }

    // ── Oír y grabar ─────────────────────────────────────────────────────
    pub(super) fn avisa_error(&mut self, r: Option<Result<(), String>>) {
        if let Some(Err(e)) = r {
            self.avisa(e);
        }
    }
    pub(super) fn oye(&mut self, m: &Mensaje) {
        let clave = format!("{}|{}", m.chat, m.id);
        if m.suena() && self.audio.as_ref().is_some_and(|a| a.clave == clave) {
            // Un sticker se calla, no se pausa: la próxima vez va de nuevo.
            self.audio = None;
            return;
        }
        if let Some(a) = self.audio.as_mut().filter(|a| a.clave == clave) {
            let r = a.alterna();
            self.avisa_error(Some(r));
            return;
        }
        self.audio = None;
        let Some(ruta) = m.que_suena() else {
            // El sticker llegó y su sonido no: se vuelve a pedir.
            let k = (m.chat.clone(), m.id.clone());
            if m.suena() && self.bajando.insert(k.clone()) {
                self.fallos.remove(&k);
                self.motor.manda(Orden::Descargar { chat: k.0.clone(), id: k.1.clone() });
                self.abrir_luego.insert(k);
            }
            return;
        };
        // Las canciones a su velocidad; la que se elige es para voces.
        let vel = if m.tipo == Tipo::Voz { self.aj.vel } else { 1.0 };
        match Audio::nuevo(clave, ruta, m.medio.as_ref().map(|x| f64::from(x.segundos)).unwrap_or(0.0), vel) {
            Ok(a) => self.audio = Some(a),
            Err(e) => self.avisa(e),
        }
    }
    pub(super) fn sigue_audio(&mut self, ctx: &egui::Context) {
        let Some(a) = &mut self.audio else { return };
        if a.termino() {
            let clave = std::mem::take(&mut a.clave);
            self.audio = None;
            // Varias notas seguidas de la misma persona se oyen de corrido.
            let i = self.charla.filas.iter().position(|f| format!("{}|{}", f.m.chat, f.m.id) == clave);
            if let Some(m) = i.filter(|i| self.charla.filas[*i].m.tipo == Tipo::Voz).and_then(|i| self.charla.filas.get(i + 1).filter(|s| s.m.tipo == Tipo::Voz && s.m.autor == self.charla.filas[i].m.autor && s.m.archivo.is_some())).map(|f| f.m.clone()) {
                self.oye(&m);
            }
            ctx.request_repaint();
        } else if a.sonando() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    pub(super) fn graba(&mut self, ctx: &egui::Context) {
        if let Some(a) = &mut self.audio {
            a.pausa();
        }
        match Grabacion::nueva(nombre_nuevo(&self.motor.carpeta_envios(), "ogg"), ctx.clone()) {
            Ok(g) => self.grabacion = Some(g),
            Err(e) => self.avisa(e),
        }
    }
    pub(super) fn pinta_grabacion(&mut self, ui: &mut Ui, r: Rect) {
        let pal = self.pal();
        let Some(g) = &self.grabacion else { return };
        let y = r.bottom() - 30.0;
        let s = g.segundos();
        // Un punto que late, y lo que está entrando por el micrófono.
        let late = (ui.input(|i| i.time) * 3.0).sin().abs() as f32;
        ui.painter().circle_filled(pos2(r.left() + 74.0, y), 5.0, pal.texto.gamma_multiply(0.35 + 0.65 * late));
        ui.painter().text(pos2(r.left() + 90.0, y), Align2::LEFT_CENTER, burbuja::duracion(s), tema::fuerte(14.5), pal.texto);
        let zona = Rect::from_min_max(pos2(r.left() + 140.0, y - 15.0), pos2(r.right() - 102.0, y + 15.0));
        let n = (zona.width() / 5.0).max(1.0) as usize;
        let v = g.niveles(n);
        for (i, x) in v.iter().rev().enumerate() {
            let c = pos2(zona.right() - i as f32 * 5.0 - 2.0, y);
            ui.painter().rect_filled(Rect::from_center_size(c, vec2(3.0, 3.0 + f32::from(*x) / 100.0 * 27.0)), 1, pal.texto);
        }
        if g.desde_que_empezo() > Duration::from_secs(3) && v.iter().all(|x| *x == 0) {
            ui.painter().text(zona.center(), Align2::CENTER_CENTER, "No se oye nada: revisa el micrófono", tema::normal(12.5), pal.tenue);
        }
        self.boton_una_vez(ui, pos2(r.right() - 76.0, y));
        let descarta = aspa(ui, pos2(r.left() + 34.0, y), "sin grabar", pal) || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let k = pos2(r.right() - 34.0, y);
        let rb = ui.interact(Rect::from_center_size(k, vec2(38.0, 38.0)), ui.scope_id().with("manda voz"), Sense::click()).on_hover_text("Enviar la nota de voz").on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().circle_filled(k, 18.0, pal.realce);
        ui.painter().add(Shape::convex_polygon(vec![k + vec2(-5.5, -7.5), k + vec2(9.0, 0.0), k + vec2(-5.5, 7.5)], pal.sobre_realce, Stroke::NONE));
        // Mientras se graba los demás atajos esperan.
        let una_vez = self.aj.atajos.pulsado(ui.ctx(), &[crate::atajos::Grupo::Escribir]) == Some(crate::atajos::Cosa::EnviarUnaVez);
        let manda = rb.clicked() || (ui.memory(|m| m.focused().is_none_or(|f| f == egui::Id::unique(REDACTOR))) && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)));
        if una_vez || (manda && !descarta && self.una_vez) {
            self.envia_una_vez();
        } else if manda && !descarta {
            self.manda_voz(false);
        } else if descarta && let Some(g) = self.grabacion.take() {
            self.enfocar = true;
            g.descarta();
        }
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }

    fn manda_voz(&mut self, una_vez: bool) {
        let Some(g) = self.grabacion.take() else { return };
        self.enfocar = true;
        let Some((ruta, segundos, onda)) = g.termina() else { return self.avisa("No se grabó nada. Revisa el micrófono.") };
        let (chat, cita) = (self.charla.jid.clone(), self.cita.take().map(|m| m.id));
        self.una_vez = false;
        self.motor.manda(if una_vez {
            Orden::ArchivoUnaVez { chat, ruta, texto: String::new(), cita, menciones: vec![], voz: Some((segundos, onda)) }
        } else {
            Orden::Voz { chat, ruta, segundos, onda, cita }
        });
        self.al_final();
    }

    // ── Buscar ───────────────────────────────────────────────────────────
    /// Chats, contactos y mensajes que coinciden con lo buscado.
    pub(super) fn resultados(&mut self, ui: &mut Ui) {
        let pal = self.pal();
        let crudo = self.buscar.trim().to_owned();
        let q = sin_tildes(&crudo);
        let digitos: String = crudo.chars().filter(char::is_ascii_digit).collect();
        let es_numero = digitos.len() >= 8 && crudo.chars().all(|c| c.is_ascii_digit() || " +-()".contains(c));
        // Los mensajes se buscan al dejar de escribir.
        if self.buscado.0 != crudo {
            self.buscado = (crudo.clone(), Some(Instant::now()));
            self.hallados.clear();
            self.hallado = 0;
        }
        if let Some(t) = self.buscado.1 {
            if t.elapsed() >= ESPERA {
                self.buscado.1 = None;
                if q.chars().count() >= 2 {
                    self.motor.manda(Orden::Buscar { texto: crudo.clone(), chat: None });
                }
            } else {
                ui.ctx().request_repaint_after(ESPERA);
            }
        }
        let coincide = |n: &str, j: &str| sin_tildes(n).contains(&q) || (digitos.len() >= 3 && es_num_en(j, &digitos));
        let chats: Vec<Chat> = self.chats.iter().filter(|c| coincide(&c.nombre, &c.jid)).take(40).cloned().collect();
        let mut gente: Vec<(String, String)> = self.contactos.iter().filter(|(j, n)| coincide(n, j) && !self.chats.iter().any(|c| c.jid == *j)).take(25).cloned().collect();
        // Meta AI no es un contacto, pero se busca como si lo fuera.
        if coincide("Meta AI", "") && !self.chats.iter().any(|c| c.jid == idkchat_motor::META) {
            gente.insert(0, (idkchat_motor::META.into(), "Meta AI".into()));
        }
        let mensajes = self.hallados.clone();
        let mut abre: Option<(String, Option<String>)> = None;
        // El renglón elegido: cuenta de corrido chats, contactos y mensajes.
        let n = chats.len() + gente.len() + mensajes.len();
        let con_foco = self.foco_antes.is_some() && self.foco_antes == self.id_buscar && !self.tapado();
        let mut mira = false;
        if con_foco && let Some(i) = mueve(ui.ctx(), self.hallado, n, false) {
            (self.hallado, mira) = (i, true);
        }
        self.hallado = self.hallado.min(n.saturating_sub(1));
        let elegido = self.hallado;
        let entra = con_foco && ui.input(|i| i.key_pressed(Key::Enter));
        let alto_chat = self.aj.aspecto.alto_chat();
        let mut k = 0;
        let mut marca = |ui: &Ui| {
            let si = k == elegido && con_foco;
            if k == elegido && mira {
                let r = Rect::from_min_size(ui.cursor().min, vec2(1.0, alto_chat));
                ui.scroll_to_rect(if k == 0 { r.with_min_y(r.top() - 40.0) } else { r }, None);
            }
            k += 1;
            si
        };
        let titulo = |ui: &mut Ui, t: &str| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            ui.painter().text(r.left_bottom() + vec2(2.0, -7.0), Align2::LEFT_BOTTOM, t, tema::fuerte(12.5), pal.tenue);
        };
        egui::ScrollArea::vertical().id_salt("resultados").auto_shrink(false).show(ui, |ui| {
            if es_numero {
                ui.add_space(6.0);
                let b = egui::Button::new(egui::RichText::new(format!("Escribirle al +{digitos}")).font(tema::fuerte(14.0))).min_size(vec2(ui.available_width(), 40.0));
                if ui.add(b).clicked() || (entra && n == 0) {
                    self.motor.manda(Orden::NuevoChat { numero: digitos.clone() });
                }
            }
            if !chats.is_empty() {
                titulo(ui, "Chats");
                for c in &chats {
                    let si = marca(ui);
                    if self.un_chat(ui, c, "c", si) || (si && entra) {
                        abre = Some((c.jid.clone(), None));
                    }
                }
            }
            if !gente.is_empty() {
                titulo(ui, "Contactos");
                for (j, n) in &gente {
                    let c = Chat { jid: j.clone(), nombre: n.clone(), resumen: if j == idkchat_motor::META { "La inteligencia artificial de WhatsApp".into() } else { idkchat_motor::nombre_de_jid(j) }, hora: 0, ..Default::default() };
                    let si = marca(ui);
                    if self.un_chat(ui, &c, "p", si) || (si && entra) {
                        abre = Some((j.clone(), None));
                    }
                }
            }
            if !mensajes.is_empty() {
                titulo(ui, "Mensajes");
                for m in &mensajes {
                    let nombre = self.chats.iter().find(|c| c.jid == m.chat).map(|c| c.nombre.clone()).unwrap_or_else(|| Nombres(&self.nombres).de(&m.chat));
                    // Si lo buscado es alguien a quien nombran, se enseña ahí.
                    let q = m.nombra.iter().find(|n| !sin_tildes(&m.texto).contains(&q) && sin_tildes(&Nombres(&self.nombres).llama(n)).contains(q.trim_start_matches('@'))).map(|n| format!("@{}", n.num));
                    let c = Chat { jid: m.chat.clone(), nombre, resumen: recorte(&m.texto, q.as_ref().unwrap_or(&crudo)), nombra: m.nombra.clone(), hora: m.hora, ultimo_mio: m.mio, ultima_entrega: m.entrega, ..Default::default() };
                    let si = marca(ui);
                    if self.un_chat(ui, &c, &m.id, si) || (si && entra) {
                        abre = Some((m.chat.clone(), Some(m.id.clone())));
                    }
                }
            }
            if chats.is_empty() && gente.is_empty() && mensajes.is_empty() && !es_numero && self.buscado.1.is_none() {
                ui.add_space(36.0);
                ui.vertical_centered(|ui| ui.label(egui::RichText::new("Nada con ese nombre ni ese texto").color(pal.tenue)));
            }
        });
        match abre {
            Some((j, Some(id))) => {
                self.abre_chat(&j);
                self.charla.ir_a = Some(id);
            }
            Some((j, None)) => {
                self.buscar.clear();
                self.abre_chat(&j);
            }
            None => {}
        }
    }

    pub(super) fn barra_buscar(&mut self, ui: &mut Ui, r: Rect) -> f32 {
        let pal = self.pal();
        let Some(b) = &mut self.en_chat else { return r.top() };
        ui.painter().rect_filled(r, 0, pal.panel);
        ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, pal.linea));
        let id = egui::Id::unique("buscar en chat");
        let mut u = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(r.min + vec2(18.0, 9.0), r.max - vec2(196.0, 7.0))));
        let e = u.add(egui::TextEdit::singleline(&mut b.texto).id(id).hint_text(egui::RichText::new("Buscar en este chat").color(pal.tenue)).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 6)));
        if std::mem::take(&mut b.enfocar) {
            e.request_focus();
        }
        if e.changed() {
            b.cuando = Some(Instant::now());
        }
        let enter = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if let Some(t) = b.cuando {
            if t.elapsed() >= ESPERA || enter {
                b.cuando = None;
                b.pedido = b.texto.trim().to_owned();
                b.hallados.clear();
                if b.pedido.chars().count() >= 2 {
                    self.motor.manda(Orden::Buscar { texto: b.pedido.clone(), chat: Some(self.charla.jid.clone()) });
                }
            } else {
                ui.ctx().request_repaint_after(ESPERA);
            }
        }
        let n = b.hallados.len();
        let t = match (n, b.pedido.chars().count() >= 2 && b.cuando.is_none()) {
            (0, true) => "Nada".to_owned(),
            (0, false) => String::new(),
            _ => format!("{} de {n}", b.i + 1),
        };
        ui.painter().text(pos2(r.right() - 184.0, r.center().y), Align2::LEFT_CENTER, t, tema::normal(12.5), pal.tenue);
        let mut paso = 0i32;
        for (k, x, ayuda) in [(1, 102.0, "Anterior (Enter)"), (-1, 70.0, "Siguiente (Mayús+Enter)")] {
            let c = pos2(r.right() - x, r.center().y);
            let rb = ui.interact(Rect::from_center_size(c, vec2(30.0, 30.0)), ui.scope_id().with(ayuda), Sense::click()).on_hover_text(ayuda);
            let d = k as f32;
            ui.painter().add(Shape::line(vec![c + vec2(-6.0, 3.0 * d), c + vec2(0.0, -4.0 * d), c + vec2(6.0, 3.0 * d)], Stroke::new(2.0, if n > 1 { pal.texto } else { pal.linea })));
            if rb.clicked() {
                paso = k;
            }
        }
        if enter {
            paso = if ui.input(|i| i.modifiers.shift) { -1 } else { 1 };
            b.enfocar = true;
        }
        if paso != 0 && n > 0 {
            b.i = (b.i as i32 + paso).rem_euclid(n as i32) as usize;
            self.charla.ir_a = Some(b.hallados[b.i].clone());
        }
        if aspa(ui, pos2(r.right() - 32.0, r.center().y), "sin buscar", pal) || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.en_chat = None;
            self.enfocar = true;
        }
        r.bottom()
    }
    pub(super) fn halla_en_chat(&mut self, texto: String, v: Vec<Mensaje>) {
        if let Some(b) = self.en_chat.as_mut().filter(|b| b.pedido == texto) {
            b.hallados = v.into_iter().map(|m| m.id).collect();
            b.i = 0;
            if let Some(id) = b.hallados.first() {
                self.charla.ir_a = Some(id.clone());
            }
        }
    }

    // ── Reenviar ─────────────────────────────────────────────────────────
    pub(super) fn pregunta_reenvio(&mut self, ctx: &egui::Context) {
        let Some(mut f) = self.reenvio.take() else { return };
        let pal = self.pal();
        let mut listo = false;
        let r = crate::suave::ventanita(ctx, egui::Id::unique("reenviar"), 20, |ui| {
            ui.set_width(360.0);
            ui.label(egui::RichText::new("Reenviar a").font(tema::titulo(20.0)));
            // Antes que el cuadro, que con Enter soltaría el foco.
            let manda = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
            let toca = ui.memory(|m| m.focused()) == f.id && f.id.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            let e = ui.add(egui::TextEdit::singleline(&mut f.buscar).hint_text(egui::RichText::new("Buscar").color(pal.tenue)).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
            if ui.memory(|m| m.focused().is_none()) {
                e.request_focus();
            }
            if e.changed() {
                (f.i, f.mira) = (0, true);
            }
            let con_foco = e.has_focus();
            f.id = Some(e.id);
            let q = sin_tildes(f.buscar.trim());
            let mut v: Vec<(String, String)> = self.chats.iter().map(|c| (c.jid.clone(), c.nombre.clone())).collect();
            v.extend(self.contactos.iter().filter(|x| !self.chats.iter().any(|c| c.jid == x.0)).cloned());
            v.retain(|x| q.is_empty() || sin_tildes(&x.1).contains(&q));
            ui.spacing_mut().item_spacing.y = 0.0;
            if con_foco && let Some(i) = mueve(ui.ctx(), f.i, v.len(), false) {
                (f.i, f.mira) = (i, true);
            }
            f.i = f.i.min(v.len().saturating_sub(1));
            let mut area = egui::ScrollArea::vertical().max_height(330.0).auto_shrink([false, false]);
            let desplazada = egui::Id::unique("desplazamiento al reenviar");
            if std::mem::take(&mut f.mira) {
                let y = f.i as f32 * 48.0;
                area = area.vertical_scroll_offset(a_la_vista(ui.data(|d| d.get_temp(desplazada)).unwrap_or(0.0), 330.0, y, y + 48.0));
            }
            let s = area.show_rows(ui, 48.0, v.len(), |ui, rango| {
                for (k, (j, n)) in v[rango.clone()].iter().enumerate().map(|(k, x)| (k + rango.start, x)) {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                    let i = f.a.iter().position(|x| x == j);
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 4, pal.linea.gamma_multiply(0.6));
                    }
                    self.avatar(ui, r.left_center() + vec2(24.0, 0.0), 17.0, j, n, false);
                    ui.painter().with_clip_rect(r.with_max_x(r.right() - 40.0)).text(r.left_center() + vec2(52.0, 0.0), Align2::LEFT_CENTER, n, tema::normal(14.0), pal.texto);
                    casilla(ui, r.right_center() - vec2(22.0, 0.0), i.is_some(), pal);
                    if k == f.i && con_foco {
                        marco(ui.painter(), r.shrink(1.5), pal.texto);
                    }
                    if resp.clicked() || (toca && k == f.i) {
                        match i {
                            Some(i) => {
                                f.a.remove(i);
                            }
                            None if f.a.len() < 5 => f.a.push(j.clone()),
                            None => self.avisa("Hasta 5 chats por vez, como en WhatsApp"),
                        }
                    }
                }
            });
            ui.data_mut(|d| d.insert_temp(desplazada, s.state.clamped_offset().y));
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Enter marca, Ctrl+Enter reenvía").color(pal.tenue).size(12.5));
            ui.horizontal(|ui| {
                let t = if f.a.len() > 1 { format!("Reenviar a {}", f.a.len()) } else { "Reenviar".into() };
                if ui.add_enabled(!f.a.is_empty(), egui::Button::new(t)).clicked() || (manda && !f.a.is_empty()) {
                    let (chat, a) = (f.m.chat.clone(), f.a.clone());
                    self.motor.manda(if f.ids.len() > 1 { Orden::ReenviarAlbum { chat, ids: f.ids.clone(), a } } else { Orden::Reenviar { chat, id: f.m.id.clone(), a } });
                    listo = true;
                }
                listo |= ui.button("Cancelar").clicked();
            });
        });
        if !listo && !r.should_close() {
            self.reenvio = Some(f);
        }
    }

    // ── Ver en grande ────────────────────────────────────────────────────
    pub(super) fn pide_foto_grande(&mut self, jid: String) {
        self.foto_grande = Some(jid.clone());
        self.motor.manda(Orden::FotoGrande { jid });
    }
    pub(super) fn ve(&mut self, ruta: PathBuf, tipo: Option<Tipo>) {
        if let Some(a) = &mut self.audio {
            a.pausa();
        }
        self.visor = Some(Visor::foto(ruta.clone()));
        if matches!(tipo, Some(Tipo::Video | Tipo::Gif)) {
            let dura = self.charla.filas.iter().find(|f| f.m.archivo.as_ref() == Some(&ruta)).and_then(|f| f.m.medio.as_ref()).map(|m| f64::from(m.segundos)).unwrap_or(0.0);
            self.visor.as_mut().expect("recién puesto").video = Some(Video::nuevo(&self.imagenes.ctx, ruta, dura, 1280, tipo == Some(Tipo::Gif)));
        }
    }

    /// Un video que no es un mensaje de video: lo que dura se dice aparte.
    pub(super) fn ve_video(&mut self, ruta: PathBuf, segundos: u32) {
        self.ve(ruta, Some(Tipo::Video));
        if let Some(v) = self.visor.as_mut().and_then(|v| v.video.as_mut()) {
            v.dura = f64::from(segundos);
        }
    }

    pub(super) fn ve_una_vez(&mut self, ruta: PathBuf, tipo: Tipo) {
        self.ve(ruta.clone(), Some(tipo));
        self.visor.as_mut().expect("recién puesto").una_vez = true;
        if matches!(tipo, Tipo::Voz | Tipo::Audio) {
            self.audio = None;
            match Audio::nuevo("una vez".into(), ruta, 0.0, 1.0) {
                Ok(a) => self.audio = Some(a),
                Err(e) => self.avisa(e),
            }
        }
    }

    pub(super) fn lee_una_vez(&mut self, chat: &str, id: &str, texto: &str) {
        let nombra = self.charla.filas.iter().find(|f| f.m.chat == chat && f.m.id == id).map(|f| f.m.nombra.clone()).unwrap_or_default();
        let texto = crate::formato::plano(texto, &|n| Nombres(&self.nombres).mencion(n, &nombra));
        self.ve(PathBuf::new(), None);
        let v = self.visor.as_mut().expect("recién puesto");
        (v.una_vez, v.texto) = (true, Some(texto));
    }

    pub(super) fn visor(&mut self, ui: &mut Ui, r: Rect) {
        let Some(mut v) = self.visor.take() else { return };
        let fondo = ui.interact(r, ui.scope_id().with("visor"), Sense::click_and_drag());
        ui.painter().rect_filled(r, 0, Color32::from_black_alpha(238));
        let zona = Rect::from_min_max(r.min + vec2(30.0, 58.0), r.max - vec2(30.0, if v.video.is_some() { 66.0 } else { 24.0 }));
        let voz = v.una_vez && v.ruta.extension().is_some_and(|e| e == "ogg");
        if voz {
            let t = if self.audio.is_some() { "Suena una sola vez" } else { "Ya terminó" };
            ui.painter().text(zona.center(), Align2::CENTER_CENTER, t, tema::titulo(22.0), Color32::WHITE);
        }
        let foto = match &mut v.video {
            Some(x) => x.cuadro(),
            None if voz || v.texto.is_some() => None,
            None => self.imagenes.archivo(&v.ruta, zona.width().max(zona.height()) * ui.ctx().pixels_per_point() * v.zoom.min(3.0)).map(|i| (i.cuadro(ui.ctx()), i.tam)),
        };
        let mut caja = Rect::NOTHING;
        if let Some(t) = v.texto.clone() {
            let g = ui.painter().layout(t, tema::normal(20.0), Color32::WHITE, zona.width().min(620.0));
            // Si no cabe, se corre con la rueda, las flechas o arrastrando.
            let sobra = (g.size().y - zona.height()).max(0.0);
            let flechas = ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp) as f32 - i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown) as f32);
            v.corre.y = (v.corre.y + ui.input(|i| i.smooth_scroll_delta().y) + fondo.drag_delta().y + flechas * 60.0).clamp(-sobra, 0.0);
            let y = if sobra > 0.0 { zona.top() } else { zona.center().y - g.size().y / 2.0 };
            caja = Rect::from_min_size(pos2(zona.center().x - g.size().x / 2.0, y + v.corre.y), g.size());
            ui.painter().with_clip_rect(zona).galley(caja.min, g, Color32::WHITE);
        } else if let Some((t, tam)) = foto {
            let k = (zona.width() / tam.x).min(zona.height() / tam.y);
            let k = if v.video.is_some() { k } else { k.min(2.0) };
            // Rueda para acercar hacia el cursor; arrastrar para moverla.
            let giro = ui.input(|i| i.smooth_scroll_delta().y + (i.zoom_delta() - 1.0) * 400.0);
            if giro != 0.0 && v.video.is_none() {
                let z = (v.zoom * (giro / 300.0).exp()).clamp(1.0, 8.0);
                let c = ui.input(|i| i.pointer.hover_pos()).unwrap_or(zona.center()) - zona.center();
                v.corre = c - (c - v.corre) * (z / v.zoom);
                v.zoom = z;
            }
            v.corre += fondo.drag_delta();
            for (k, d) in [(Key::ArrowLeft, vec2(80.0, 0.0)), (Key::ArrowRight, vec2(-80.0, 0.0)), (Key::ArrowUp, vec2(0.0, 80.0)), (Key::ArrowDown, vec2(0.0, -80.0))] {
                if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, k)) {
                    v.corre += d;
                }
            }
            let lim = ((tam * k * v.zoom - zona.size()) / 2.0).max(egui::Vec2::ZERO);
            v.corre = v.corre.clamp(-lim, lim);
            // Se acerca al abrirse.
            let entra = 0.94 + 0.06 * crate::suave::va(ui.ctx(), egui::Id::unique("foto en grande"));
            caja = Rect::from_center_size(zona.center() + v.corre, tam * k * v.zoom * entra);
            burbuja::pinta_foto(ui.painter(), caja, t, tam, 0, false);
        } else if let Some(e) = v.video.as_ref().and_then(|x| x.error.clone()) {
            ui.painter().text(zona.center(), Align2::CENTER_CENTER, format!("{e}.\nPuedes usar «Abrir» para verlo en otra app."), tema::normal(15.0), Color32::WHITE);
        }
        let boton = |i: f32, t: &str| {
            let b = Rect::from_min_size(pos2(r.right() - 24.0 - (i + 1.0) * 104.0, r.top() + 14.0), vec2(96.0, 32.0));
            let rb = ui.interact(b, ui.scope_id().with(("visor", t)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().rect(b, 4, if rb.hovered() { Color32::from_gray(60) } else { Color32::BLACK }, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
            ui.painter().text(b.center(), Align2::CENTER_CENTER, t, tema::normal(13.5), Color32::WHITE);
            rb.clicked()
        };
        let cerrar = boton(0.0, "Cerrar");
        let (mut copiar, mut guardar, mut abrir) = (false, false, false);
        let es_foto = v.video.is_none() && !v.una_vez;
        let mut del_menu = false;
        let mut pide = std::mem::take(&mut v.pide);
        if v.una_vez {
            // Ni guardar ni sacarlo a otra app.
            pide = Pedido::default();
            ui.painter().text(r.min + vec2(30.0, 30.0), Align2::LEFT_CENTER, "De una sola vista: al cerrar, desaparece", tema::normal(13.5), Color32::WHITE);
        } else {
            (guardar, abrir) = (boton(1.0, "Guardar"), boton(2.0, "Abrir"));
            copiar = es_foto && boton(3.0, "Copiar");
            egui::Popup::context_menu(&fondo).show(|ui| {
                copiar |= es_foto && ui.button("Copiar imagen").clicked();
                guardar |= ui.button("Guardar en Descargas").clicked();
                abrir |= ui.button("Abrir con otra app").clicked();
                del_menu = ui.button("Cerrar").clicked();
            });
        }
        if es_foto {
            // Con su fondo, que se lea aunque la foto llegue hasta ahí.
            let g = ui.painter().layout_no_wrap("Ctrl+C copia la imagen · clic derecho para más".into(), tema::normal(12.5), Color32::from_gray(205));
            let k = Rect::from_min_size(pos2(r.left() + 16.0, r.bottom() - g.size().y - 20.0), g.size() + vec2(16.0, 8.0));
            ui.painter().rect_filled(k, 4, Color32::from_black_alpha(190));
            ui.painter().galley(k.min + vec2(8.0, 4.0), g, Color32::WHITE);
            if copiar || pide.copiar {
                self.portapapeles.copia_archivo(v.ruta.clone(), ui.ctx());
            }
        }
        if guardar || pide.guardar {
            let n = format!("idkchat-{}.{}", chrono::Local::now().format("%Y%m%d-%H%M%S"), v.ruta.extension().and_then(|e| e.to_str()).unwrap_or("jpg"));
            self.a_descargas(&v.ruta, &n);
        }
        if let Some(x) = &mut v.video {
            controles(ui, Rect::from_min_max(pos2(r.left() + 30.0, r.bottom() - 54.0), pos2(r.right() - 30.0, r.bottom() - 14.0)), x);
            if fondo.clicked() && caja.contains(fondo.interact_pointer_pos().unwrap_or_default()) {
                if x.sonando() { x.pausa() } else { x.sigue() }
            }
        }
        if abrir || pide.abrir {
            if let Some(x) = &mut v.video {
                x.pausa();
            }
            abre_fuera(v.ruta.as_os_str());
        }
        // El clic o el Esc que cierran el menú no cierran también la foto.
        let fuera = fondo.clicked() && !self.habia_menu && !caja.contains(fondo.interact_pointer_pos().unwrap_or_default());
        if cerrar || del_menu || fuera || !self.habia_menu && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if voz {
                self.audio = None;
            }
            return;
        }
        // ← y → recorren las fotos y videos del chat.
        let paso = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight) as i32 - i.consume_key(Modifiers::NONE, Key::ArrowLeft) as i32);
        if paso != 0 && !v.una_vez {
            let todas: Vec<(PathBuf, Tipo)> = self.charla.a_la_vista().into_iter().map(|i| &self.charla.filas[i]).filter(|f| matches!(f.m.tipo, Tipo::Imagen | Tipo::Video | Tipo::Gif)).filter_map(|f| f.m.archivo.clone().map(|a| (a, f.m.tipo))).collect();
            if let Some((a, t)) = todas.iter().position(|x| x.0 == v.ruta).and_then(|i| todas.get((i as i32 + paso).max(0) as usize)).filter(|x| x.0 != v.ruta) {
                drop(v);
                self.ve(a.clone(), Some(*t));
                return;
            }
        }
        self.visor = Some(v);
    }

    pub(super) fn cuenta_sin_leer(&mut self, ctx: &egui::Context) {
        let n = crate::bandeja::sin_leer(&self.chats);
        if n != self.sin_leer {
            self.sin_leer = n;
            self.pon_titulo(ctx);
        }
    }
    /// Bloqueada no dice ni cuántos hay.
    pub(super) fn pon_titulo(&self, ctx: &egui::Context) {
        let n = if self.cerrada() { 0 } else { self.sin_leer };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(if n > 0 { format!("({n}) IDKChat") } else { "IDKChat".into() }));
    }
    /// Lo que se suelte sobre la ventana bloqueada no llega a ningún chat.
    pub(super) fn ignora_soltado(&mut self) {
        self.encima = false;
        #[cfg(target_os = "linux")]
        while self.arrastre.as_ref().and_then(|a| a.siguiente()).is_some() {}
    }
}

fn es_num_en(jid: &str, digitos: &str) -> bool {
    jid.ends_with("@s.whatsapp.net") && jid.contains(digitos)
}

pub(super) fn controles(ui: &Ui, r: Rect, v: &mut Video) {
    let blanco = Color32::WHITE;
    let c = r.left_center() + vec2(18.0, 0.0);
    let rb = ui.interact(Rect::from_center_size(c, vec2(38.0, 38.0)), ui.scope_id().with("tocar"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if v.sonando() {
        for k in [-1.0, 1.0] {
            ui.painter().rect_filled(Rect::from_center_size(c + vec2(k * 4.5, 0.0), vec2(4.5, 18.0)), 1, blanco);
        }
    } else {
        ui.painter().add(Shape::convex_polygon(vec![c + vec2(-6.0, -10.0), c + vec2(11.0, 0.0), c + vec2(-6.0, 10.0)], blanco, Stroke::NONE));
    }
    if rb.clicked() {
        if v.sonando() { v.pausa() } else { v.sigue() }
    }
    if v.bucle || v.dura <= 0.0 {
        return;
    }
    let b = Rect::from_min_max(pos2(r.left() + 48.0, r.top()), pos2(r.right() - 100.0, r.bottom()));
    let rb = ui.interact(b, ui.scope_id().with("tiempo"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let y = b.center().y;
    let x = b.left() + b.width() * (v.posicion() / v.dura).clamp(0.0, 1.0) as f32;
    ui.painter().hline(b.x_range(), y, Stroke::new(3.0, Color32::from_gray(90)));
    ui.painter().hline(b.left()..=x, y, Stroke::new(4.0, blanco));
    ui.painter().circle_filled(pos2(x, y), 7.0, blanco);
    ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, format!("{} / {}", burbuja::duracion(v.posicion() as u32), burbuja::duracion(v.dura as u32)), tema::normal(13.0), blanco);
    if rb.clicked()
        && let Some(p) = rb.interact_pointer_pos()
    {
        v.salta(f64::from((p.x - b.left()) / b.width()) * v.dura);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn a_quien_se_nombra() {
        assert_eq!(a_quien("hola @mo", 8), Some((5, "mo".into())));
        assert_eq!(a_quien("@", 1), Some((0, String::new())));
        assert_eq!(a_quien("a@b", 3), None);
        assert_eq!(a_quien("@mora ya", 8), None);
        assert_eq!(a_quien("ñ @mora ya", 5), Some((2, "mo".into())));
    }

    #[test]
    fn las_menciones_viajan_como_numero() {
        let m = [("@Ana".to_owned(), "571@s.whatsapp.net".to_owned()), ("@Ana María".to_owned(), "99@lid".to_owned()), ("@Borrado".to_owned(), "5@lid".to_owned())];
        assert_eq!(traduce("@Ana María y @Ana", &m), ("@99 y @571".into(), vec!["99@lid".into(), "571@s.whatsapp.net".into()]));
    }

    #[test]
    fn recorta_alrededor() {
        assert_eq!(recorte("hola", "x"), "hola");
        let t = format!("{}Canción\nfinal", "relleno ".repeat(10));
        assert!(recorte(&t, "cancion").starts_with('…') && recorte(&t, "cancion").ends_with("Canción final"));
    }
}
