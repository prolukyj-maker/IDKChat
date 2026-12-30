//! La ventana: vincular, chats a la izquierda y conversación a la derecha.

use crate::ajustes::Ajustes;
use crate::bandeja::Bandeja;
use crate::burbuja::{self, Accion, Contexto, Fila, Nombres, Oyendo, Pieza, Sitio};
use crate::cerrojo::{Cerrojo, Momento};
use crate::fondo::{Memoria, Recado};
use crate::imagenes::Imagenes;
use crate::notifica::Avisador;
use crate::paneles::{Selector, aspa};
use crate::responde::Recibido;
use crate::portapapeles::{Pegado, Portapapeles};
use crate::sonido::{Audio, Grabacion, Video};
use crate::tema::{self, Modo, Paleta};
use eframe::egui::{self, Align2, Color32, Key, Modifiers, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use idkchat_motor::especial::Extra;
use idkchat_motor::historial::sin_tildes;
use idkchat_motor::{Chat, Conexion, Evento, Mensaje, Motor, Orden, Tipo};
use std::collections::{HashMap, HashSet};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod ambiente;
mod extras;
#[cfg(test)]
mod pruebas_clave;
#[cfg(test)]
mod pruebas_teclado;
mod chats;
mod comodo;
mod comunidad;
mod estados;
mod galeria;
mod gusto;
mod hechura;
mod llave;
mod novedades;
mod privacidad;
mod punto;
mod solicitudes;
mod teclado;
mod tutorial;
#[cfg(test)]
pub(crate) use pruebas_teclado::captura_de;
use gusto::{Bloque, Gusto, Seccion};
use extras::{EnChat, Panel, Reenvio, Visor};
use teclado::{Comandos, Pagina, Pregunta, Teclado, Zona, a_la_vista, botones, marco, mueve};

const ANCHO_LISTA: f32 = 336.0;
const CABECERA: f32 = 62.0;
/// Distingue sus filas de las de la lista.
const DE_COMUNIDAD: &str = "comunidad";
/// Por debajo de este ancho se ve la lista o la conversación, no ambas.
const ANGOSTA: f32 = 720.0;
/// Mensajes que se conservan cargados al volver al final.
const QUIEN: &str = "quien es";
/// Lo que se puede hacer con alguien de un grupo: devuelve cuál se eligió.
fn menu_persona(ui: &mut Ui, n: &str) -> Option<usize> {
    let mut v = None;
    ui.set_min_width(180.0);
    ui.label(egui::RichText::new(n).font(tema::fuerte(13.0)));
    ui.separator();
    for (k, t) in ["Ver la foto", "Escribirle", "Nombrar aquí"].into_iter().enumerate() {
        if ui.add(egui::Button::selectable(false, t).min_size(vec2(180.0, 28.0))).clicked() {
            v = Some(k);
            ui.close();
        }
    }
    v
}

const CARGADOS: usize = 240;

#[derive(Clone, Copy, PartialEq)]
enum Filtro {
    Todos,
    SinLeer,
    Grupos,
    Archivados,
    /// No son chats: en su lugar va quién puso estados.
    Estados,
}

#[derive(Default)]
struct Charla {
    jid: String,
    filas: Vec<Fila>,
    hay_mas: bool,
    cargando: bool,
    /// Se abrió en un mensaje viejo: falta lo que sigue después.
    hay_despues: bool,
    /// Ya se pidió al teléfono y no llegó nada más viejo.
    al_fondo: bool,
    /// Bajar al último mensaje en el próximo cuadro.
    bajar: bool,
    /// Compensa el alto de los mensajes viejos que se agregan arriba.
    ancla: Option<String>,
    /// Quedarse donde está aunque crezca por abajo.
    quieto: bool,
    ir_a: Option<String>,
    resaltado: Option<(String, Instant)>,
    abajo: bool,
    /// El mensaje elegido con el teclado.
    elegido: Option<String>,
    /// Hay que traerlo a la vista.
    mira: bool,
    /// El primero de los que acaban de llegar abajo.
    llega: Option<String>,
    /// Cuánto empuja lo que llega, y desde cuándo.
    empuja: Option<(f64, f32)>,
}

/// Cómo se llama al guardarlo: su nombre o, si no trae, su fecha.
fn nombre_de(m: &Mensaje, r: &std::path::Path) -> String {
    m.medio.as_ref().map(|x| x.nombre.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("idkchat-{}.{}", burbuja::local(m.hora).format("%Y%m%d-%H%M%S"), r.extension().and_then(|e| e.to_str()).unwrap_or("bin")))
}

impl Charla {
    /// Junta los álbumes y recalcula rachas y separadores de día. Hace falta
    /// cada vez que las filas cambian.
    fn ordena(&mut self) {
        burbuja::une_albumes(&mut self.filas);
        let grupo = self.jid.ends_with("@g.us");
        let mut antes: Option<(i64, String, bool)> = None;
        for f in self.filas.iter_mut().filter(|f| f.bajo.is_none()) {
            let dia = burbuja::local(f.m.hora).date_naive();
            let nuevo_dia = antes.as_ref().is_none_or(|a| burbuja::local(a.0).date_naive() != dia);
            let primero = nuevo_dia || antes.as_ref().is_none_or(|a| a.1 != f.m.autor || a.2 != f.m.mio || f.m.hora - a.0 > 600);
            f.pon_sitio(Sitio { primero, autor: grupo && primero && !f.m.mio, grupo: grupo && !f.m.mio, dia: nuevo_dia });
            antes = Some((f.m.hora, f.m.autor.clone(), f.m.mio));
        }
    }
    /// En qué fila está ese mensaje. Un álbum entero es su primera foto.
    fn fila(&self, id: &str) -> Option<usize> {
        self.filas.iter().position(|f| f.m.id == id).or_else(|| self.filas.iter().position(|f| !f.m.album.is_empty() && f.m.album == id))
    }
    /// Y en cuál se ve: las fotos de un álbum, en la que lo encabeza.
    fn se_ve(&self, id: &str) -> Option<usize> {
        self.fila(id).map(|i| self.filas[i].bajo.unwrap_or(i))
    }
    /// Las filas en el orden en que se ven, con las de un álbum en el suyo.
    fn a_la_vista(&self) -> Vec<usize> {
        let mut v = Vec::with_capacity(self.filas.len());
        for (i, f) in self.filas.iter().enumerate().filter(|(_, f)| f.bajo.is_none()) {
            if f.album.is_empty() { v.push(i) } else { v.extend_from_slice(&f.album) }
        }
        v
    }
}

struct Yo {
    nombre: String,
}

pub struct Ventana {
    motor: Rc<Motor>,
    aj: Ajustes,
    buzon: crate::fondo::Buzon,
    recados: std::sync::mpsc::Receiver<Recado>,
    bandeja: Bandeja,
    /// Aquí queda todo al cerrar la ventana, para la siguiente.
    casa: Rc<RefCell<Option<Memoria>>>,
    salir: bool,
    trama: egui::TextureHandle,
    idk: egui::TextureHandle,
    imagenes: Imagenes,
    conexion: Conexion,
    codigo: Option<(String, Instant)>,
    numero: String,
    yo: Option<Yo>,
    sincronizando: Option<u32>,
    chats: Vec<Chat>,
    nombres: HashMap<String, String>,
    fotos: HashMap<String, PathBuf>,
    fotos_pedidas: HashSet<String>,
    /// Las fotos de tarjetas que ya se pidieron: (chat, mensaje, tarjeta).
    hojas_pedidas: HashSet<(String, String, usize)>,
    escribiendo: HashMap<String, (String, Instant)>,
    filtro: Filtro,
    buscar: String,
    charla: Charla,
    borradores: HashMap<String, String>,
    texto: String,
    cita: Option<Mensaje>,
    adjuntos: Vec<PathBuf>,
    /// Los que se están comprimiendo y cuánto llevan.
    comprimiendo: HashMap<PathBuf, u32>,
    /// Los comprimidos sin enviar: si se quitan, se borran.
    comprimidos: HashSet<PathBuf>,
    /// El mensaje propio que se está corrigiendo.
    editando: Option<String>,
    /// Personas nombradas con @ en lo que se escribe: (como se ve, JID).
    menciones: Vec<(String, String)>,
    /// La mención que se tocó: dónde, quién es y cómo se llama.
    quien: Option<(egui::Pos2, String, String)>,
    mencion_elegida: usize,
    miembros: HashMap<String, Vec<(String, String)>>,
    portapapeles: Portapapeles,
    #[cfg(target_os = "linux")]
    arrastre: Option<crate::arrastre::Arrastre>,
    /// Hay algo encima de la ventana que se puede soltar.
    encima: bool,
    /// Al empezar el cuadro había un menú abierto.
    habia_menu: bool,
    panel: Option<Panel>,
    selector: Selector,
    /// Un sticker que se está armando, los que se están haciendo y cuántos van.
    hechura: Option<hechura::Hechura>,
    haciendo: Vec<hechura::Haciendo>,
    stickers_hechos: u64,
    /// Lo que se elija del equipo es para el sticker.
    para_hechura: bool,
    solicitudes: Option<solicitudes::Solicitudes>,
    /// El comando con punto elegido con las flechas.
    punto_i: Option<usize>,
    /// Un enlace que espera a que haya conexión.
    enlace: Option<crate::enlaces::Vinculo>,
    /// El texto que pedía escribir un enlace, y si ya se sabe en qué chat.
    para_escribir: Option<(String, bool)>,
    caras: punto::Caras,
    /// A quién avisar con lo que se va a enviar, y si ya dijo que sí.
    van_todos: Vec<String>,
    privacidad: Option<privacidad::Panel>,
    /// Lo próximo que se envíe se abre una sola vez. Se apaga al salir.
    una_vez: bool,
    seguro: bool,
    /// Cuánto se ven los mensajes, de 0 a 1.
    velo: f32,
    audio: Option<Audio>,
    gifs: HashMap<String, Video>,
    grabacion: Option<Grabacion>,
    avisador: Avisador,
    cerrojo: Cerrojo,
    llave: llave::Llave,
    sin_leer: u32,
    contactos: Vec<(String, String)>,
    /// Mensajes encontrados desde la lista de chats.
    hallados: Vec<Mensaje>,
    buscado: (String, Option<Instant>),
    en_chat: Option<EnChat>,
    /// Los grupos de la comunidad, a la derecha.
    comunidad: Option<comunidad::Lateral>,
    /// Todos los grupos de cada comunidad que se ha mirado, también donde no estoy.
    subgrupos: HashMap<String, Vec<idkchat_motor::Subgrupo>>,
    reenvio: Option<Reenvio>,
    foto_grande: Option<String>,
    enfocar: bool,
    ultimo_tecleo: Option<Instant>,
    bajando: HashSet<(String, String)>,
    fallos: HashMap<(String, String), String>,
    /// Al terminar de bajar, abrirlo: la persona lo tocó.
    abrir_luego: HashSet<(String, String)>,
    visor: Option<Visor>,
    estados: Vec<Mensaje>,
    estado_elegido: Option<String>,
    mirando: Option<estados::Mirando>,
    avisos: Vec<(String, Instant)>,
    foco: bool,
    confirma_desvincular: bool,
    pregunta: Option<Pregunta>,
    zona: Zona,
    comandos: Option<Comandos>,
    /// El panel de personalizar.
    gusto: Option<Gusto>,
    /// Elegir un fondo de una carpeta o de internet.
    galeria: Option<galeria::Galeria>,
    comodo: comodo::Comodo,
    trayendo: Option<std::sync::mpsc::Receiver<crate::aspecto::Traido>>,
    /// El icono de la app que se enseña al personalizar, y de cuál es.
    icono: Option<(String, egui::TextureHandle)>,
    /// El otro dibujo de fondo, solo si se usa.
    rayas: Option<egui::TextureHandle>,
    /// Los GIF y videos de adorno que se están viendo.
    adornos: HashMap<PathBuf, ambiente::Adorno>,
    sonando: ambiente::Sonando,
    /// Por qué paso va el recorrido de bienvenida, y en cuál ya se puso el foco.
    tutorial: Option<usize>,
    tutorial_foco: Option<usize>,
    /// Falta enseñarlo por primera vez.
    ensena: bool,
    partes: tutorial::Partes,
    novedades: novedades::Novedades,
    /// Al salir, volver a abrir la versión recién instalada.
    reabrir: bool,
    /// El chat al que se le cambia la imagen de la lista.
    fila_de: String,
    teclado: Option<Teclado>,
    /// El chat elegido con el teclado, que no siempre es el abierto.
    chat_elegido: Option<String>,
    lista_mira: bool,
    /// Cuál de los resultados de buscar está elegido.
    hallado: usize,
    enfocar_buscar: bool,
    id_buscar: Option<egui::Id>,
    /// Qué tenía el foco al terminar el cuadro anterior.
    foco_antes: Option<egui::Id>,
    /// No caben la lista y la conversación a la vez.
    angosta: bool,
    elegir: Option<std::sync::mpsc::Receiver<Vec<PathBuf>>>,
    /// Lo que se está eligiendo es la foto de este grupo, no un adjunto.
    foto_para: Option<String>,
    grupos: HashMap<String, idkchat_motor::Grupo>,
    qr: Option<(String, egui::TextureHandle)>,
    /// Desde cuándo se espera el primer QR.
    sin_qr: Instant,
}

/// Abre un archivo o enlace con lo que tenga el sistema.
fn abre_fuera(que: &std::ffi::OsStr) {
    let (prog, extra): (&str, &[&str]) = if cfg!(windows) { ("explorer", &[]) } else if cfg!(target_os = "macos") { ("open", &[]) } else { ("xdg-open", &[]) };
    let r = crate::grafica::limpia(&mut std::process::Command::new(prog)).args(extra).arg(que).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    if let Ok(mut h) = r {
        // Alguien tiene que recoger el proceso cuando termine.
        std::thread::spawn(move || h.wait());
    }
}

/// En las pruebas no se abre el navegador de nadie.
fn abre_pagina_web(que: &std::ffi::OsStr) {
    if !cfg!(test) {
        abre_fuera(que);
    }
}

/// Un recibido no debe ejecutarse con un clic.
fn peligroso(r: &std::path::Path) -> bool {
    let e = r.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(e.as_str(), "exe" | "bat" | "cmd" | "com" | "msi" | "ps1" | "vbs" | "js" | "jar" | "scr" | "lnk" | "sh" | "desktop" | "appimage" | "run" | "py" | "bin")
}

fn carpeta_descargas() -> PathBuf {
    carpeta_del_sistema("XDG_DOWNLOAD_DIR=", &["Descargas", "Downloads"])
}
/// Donde se buscan y se guardan los fondos si no se eligió otra.
fn carpeta_fondos() -> PathBuf {
    let d = carpeta_del_sistema("XDG_PICTURES_DIR=", &["Imágenes", "Pictures"]);
    ["Wallpapers", "Fondos"].iter().map(|n| d.join(n)).find(|d| d.is_dir()).unwrap_or_else(|| d.join("Fondos"))
}
fn carpeta_del_sistema(clave: &str, nombres: &[&str]) -> PathBuf {
    let casa = PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default());
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| casa.join(".config")).join("user-dirs.dirs");
    if let Ok(t) = std::fs::read_to_string(config)
        && let Some(l) = t.lines().find_map(|l| l.trim().strip_prefix(clave))
    {
        let r = PathBuf::from(l.trim_matches('"').replace("$HOME", &casa.to_string_lossy()));
        if r.is_dir() {
            return r;
        }
    }
    nombres.iter().map(|d| casa.join(d)).find(|d| d.is_dir()).unwrap_or(casa)
}

/// Nombre sin rutas ni caracteres raros, y sin pisar uno que ya exista.
pub fn destino_libre(dir: &std::path::Path, nombre: &str) -> PathBuf {
    let n: String = nombre.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect();
    let n = n.trim_start_matches('.').trim();
    let n = if n.is_empty() { "archivo" } else { n };
    let (base, ext) = match n.rsplit_once('.') {
        Some((b, e)) if !b.is_empty() && e.len() <= 8 => (b.to_owned(), format!(".{e}")),
        _ => (n.to_owned(), String::new()),
    };
    (0..).map(|i| dir.join(if i == 0 { format!("{base}{ext}") } else { format!("{base} ({i}){ext}") })).find(|r| !r.exists()).expect("siempre hay uno libre")
}

impl Ventana {
    /// `casa`: dónde dejar las cosas al cerrarse.
    pub fn nueva(cc: &eframe::CreationContext, m: Memoria, casa: Rc<RefCell<Option<Memoria>>>) -> Self {
        let ctx = &cc.egui_ctx;
        tema::pon_fuentes(ctx, m.aj.letra());
        tema::aplica(ctx, m.aj.paleta());
        ctx.set_zoom_factor(m.aj.aspecto.escala());
        // El tamaño se cambia con nuestros atajos, que además lo recuerdan.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let c = ctx.clone();
        m.despierta(Arc::new(move || c.request_repaint()));
        let i = image::load_from_memory(include_bytes!("../recursos/idk.png")).expect("recurso propio").into_rgba8();
        let i = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw());
        let envios = m.motor.carpeta_envios();
        let mut selector = Selector::nuevo(m.aj.emojis.clone());
        selector.pon_stickers(m.stickers);
        let (abierto, enlace) = (m.abierto, m.enlace);
        let ensena = m.aj.archivo.is_some() && !m.aj.tutorial;
        let mut v = Ventana {
            portapapeles: Portapapeles::nuevo(envios.clone()),
            #[cfg(target_os = "linux")]
            arrastre: crate::arrastre::Arrastre::nuevo(cc, envios),
            encima: false,
            habia_menu: false,
            panel: None,
            selector,
            hechura: None,
            haciendo: vec![],
            stickers_hechos: 0,
            para_hechura: false,
            solicitudes: None,
            punto_i: None,
            enlace: None,
            para_escribir: None,
            caras: Default::default(),
            van_todos: vec![],
            privacidad: None,
            una_vez: false,
            seguro: false,
            velo: 1.0,
            audio: None,
            gifs: HashMap::new(),
            grabacion: None,
            avisador: m.avisador,
            cerrojo: m.cerrojo,
            llave: Default::default(),
            sin_leer: 0,
            contactos: m.contactos,
            hallados: vec![],
            buscado: Default::default(),
            en_chat: None,
            comunidad: None,
            subgrupos: HashMap::new(),
            reenvio: None,
            foto_grande: None,
            editando: None,
            menciones: vec![],
            quien: None,
            mencion_elegida: 0,
            miembros: HashMap::new(),
            motor: m.motor,
            aj: m.aj,
            buzon: m.buzon,
            recados: m.recados,
            bandeja: m.bandeja,
            casa,
            salir: false,
            trama: tema::trama(ctx),
            idk: ctx.load_texture("idk", i, egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR }),
            imagenes: Imagenes::nuevas(ctx.clone()),
            conexion: m.conexion,
            codigo: None,
            numero: String::new(),
            yo: m.yo.map(|nombre| Yo { nombre }),
            sincronizando: m.sincronizando,
            chats: m.chats,
            nombres: m.nombres,
            fotos: m.fotos,
            fotos_pedidas: HashSet::new(),
            hojas_pedidas: HashSet::new(),
            escribiendo: HashMap::new(),
            filtro: Filtro::Todos,
            buscar: String::new(),
            charla: Charla::default(),
            borradores: m.borradores,
            texto: String::new(),
            cita: None,
            adjuntos: vec![],
            comprimiendo: HashMap::new(),
            comprimidos: HashSet::new(),
            enfocar: false,
            ultimo_tecleo: None,
            bajando: HashSet::new(),
            fallos: HashMap::new(),
            abrir_luego: HashSet::new(),
            estados: vec![],
            estado_elegido: None,
            mirando: None,
            visor: None,
            avisos: vec![],
            foco: true,
            confirma_desvincular: false,
            pregunta: None,
            zona: Zona::Lista,
            comandos: None,
            gusto: None,
            galeria: None,
            comodo: Default::default(),
            trayendo: None,
            icono: None,
            rayas: None,
            adornos: HashMap::new(),
            sonando: Default::default(),
            fila_de: String::new(),
            tutorial: None,
            tutorial_foco: None,
            // La demostración no guarda nada: ahí se pide desde el menú.
            ensena,
            partes: Default::default(),
            novedades: Default::default(),
            reabrir: false,
            teclado: None,
            chat_elegido: None,
            lista_mira: false,
            hallado: 0,
            enfocar_buscar: false,
            id_buscar: None,
            foco_antes: None,
            angosta: false,
            elegir: None,
            foto_para: None,
            grupos: HashMap::new(),
            qr: None,
            sin_qr: Instant::now(),
        };
        v.foco = !v.cerrada();
        v.motor.manda(Orden::Foco(v.foco));
        v.motor.manda(Orden::Estados);
        v.motor.manda(Orden::Programados);
        if !abierto.is_empty() {
            v.recibe(ctx, Recado::Chat(abierto));
        }
        if let Some(u) = enlace {
            v.recibe(ctx, Recado::Enlace(u));
        }
        v
    }

    fn pal(&self) -> Paleta {
        self.aj.paleta()
    }
    fn avisa(&mut self, t: impl Into<String>) {
        self.avisos.push((t.into(), Instant::now()));
    }
    fn guarda_ajustes(&mut self) {
        self.aj.emojis.clone_from(&self.selector.recientes);
        self.aj.guarda();
    }

    // ── Lo que llega del motor ───────────────────────────────────────────
    fn escucha(&mut self, ctx: &egui::Context) {
        while let Ok(r) = self.portapapeles.copiadas.try_recv() {
            match r {
                Ok(()) => self.avisa("Imagen copiada"),
                Err(e) => self.avisa(format!("No se pudo copiar la imagen: {e}")),
            }
        }
        while let Some(e) = self.motor.siguiente() {
            match e {
                Evento::Conexion(c) => {
                    if !matches!(c, Conexion::SinVincular { .. }) {
                        self.codigo = None;
                    } else if !matches!(self.conexion, Conexion::SinVincular { .. }) {
                        self.olvida_cuenta(ctx);
                    }
                    if matches!(c, Conexion::SinVincular { .. }) {
                        self.cerrojo.sin_cuenta();
                    }
                    self.conexion = c;
                    // Al reconectar se vuelven a intentar las que fallaron.
                    if self.conexion == Conexion::Conectado {
                        self.fotos_pedidas.clear();
                        self.hojas_pedidas.clear();
                        self.fallos.clear();
                    }
                }
                Evento::Codigo(c) => self.codigo = Some((c, Instant::now())),
                Evento::Yo { jid, nombre } => {
                    if self.cerrojo.de_cuenta(&jid) {
                        self.avisa("La contraseña se quitó. Puedes poner otra cuando quieras");
                    }
                    if !nombre.is_empty() {
                        self.nombres.insert(jid, nombre.clone());
                    }
                    self.yo = Some(Yo { nombre });
                    self.motor.manda(Orden::Stickers);
                }
                Evento::Chats(c) => {
                    self.chats = c;
                    self.avisador.leidos(&self.chats);
                    self.cuenta_sin_leer(ctx);
                }
                // Lo que se está viendo no necesita aviso.
                Evento::Nuevo { chat, .. } if self.foco && self.charla.jid == chat => {}
                e @ Evento::Nuevo { .. } => self.avisador.llega(&self.aj, e, &self.nombres, &self.fotos),
                Evento::Contactos(v) => self.contactos = v,
                Evento::Estados(v) => self.estados = v,
                Evento::Stickers(v) => self.selector.pon_stickers(v),
                Evento::Miembros { chat, quienes } => {
                    // Sirven también para las menciones. A quien el grupo no
                    // le conoce ni el teléfono no se le pone nombre.
                    self.aprende(quienes.iter().filter(|(j, n)| !j.ends_with("@lid") || *n != idkchat_motor::nombre_de_jid(j)).cloned().collect());
                    self.miembros.insert(chat, quienes);
                }
                Evento::Administra { chat, quien, si } => {
                    if let Some(p) = self.grupos.get_mut(&chat).and_then(|g| g.gente.iter_mut().find(|p| p.jid == quien)) {
                        p.admin = si;
                    }
                }
                Evento::Grupo(g) => {
                    self.mira_solicitudes(&g.chat);
                    self.grupos.insert(g.chat.clone(), *g);
                }
                // Bloqueada no se copia ni se abre nada.
                Evento::Enlace { .. } | Evento::Invitacion(_) | Evento::Html { .. } if self.cerrada() => {}
                Evento::Enlace { enlace } => {
                    ctx.copy_text(enlace);
                    self.avisa("Enlace copiado: quien lo tenga puede entrar al grupo");
                }
                Evento::Invitacion(i) => self.pregunta_entrar(*i),
                Evento::Comunidad { jid, grupos } => self.llega_comunidad(jid, grupos),
                Evento::ComunidadCambio => self.refresca_comunidad(),
                Evento::Vaciado { chat, hasta, eliminado } => self.vaciado(&chat, hasta, eliminado),
                Evento::ChatListo { jid } => {
                    self.buscar.clear();
                    if let Some(t) = &mut self.para_escribir {
                        t.1 = true;
                    }
                    self.abre_chat(&jid);
                }
                Evento::FotoGrande { jid, archivo } => {
                    if !self.cerrada() && self.foto_grande.take_if(|j| *j == jid).is_some() {
                        self.imagenes.olvida(&archivo);
                        self.visor = Some(Visor::foto(archivo));
                        self.caras.abre = None;
                    }
                }
                Evento::Privacidad(x) => {
                    if let Some(p) = &mut self.privacidad {
                        *p = privacidad::Panel { sabe: Some(x), guarda: false };
                    }
                }
                Evento::Destacados(v) => self.comodo.destacados = v,
                Evento::Programados(v) => self.comodo.programados = v,
                // Con la ventana delante, se pregunta ahí mismo.
                Evento::Atrasado(p) if !self.foco || self.cerrada() => {
                    let n = self.nombre_de(&p.chat);
                    self.avisador.atrasado(&self.aj, &n);
                }
                Evento::Resultados { texto, chat: None, mensajes } if texto == self.buscado.0 => self.hallados = mensajes,
                Evento::Resultados { texto, chat: Some(c), mensajes } if c == self.charla.jid => self.halla_en_chat(texto, mensajes),
                Evento::PaginaEn { chat, id, mensajes, hay_antes, hay_despues } if chat == self.charla.jid => {
                    let c = &mut self.charla;
                    c.filas = mensajes.into_iter().map(Fila::nueva).collect();
                    (c.hay_mas, c.hay_despues, c.cargando, c.bajar, c.al_fondo) = (hay_antes, hay_despues, false, false, false);
                    c.ir_a = Some(id);
                    self.ordena();
                }
                Evento::Despues { chat, mensajes, hay_mas } if chat == self.charla.jid => {
                    let c = &mut self.charla;
                    let hay: HashSet<String> = c.filas.iter().map(|f| f.m.id.clone()).collect();
                    c.filas.extend(mensajes.into_iter().filter(|m| !hay.contains(&m.id)).map(Fila::nueva));
                    (c.hay_despues, c.cargando, c.quieto) = (hay_mas, false, true);
                    self.ordena();
                }
                Evento::Nombres(v) => self.aprende(v),
                Evento::Pagina { chat, mensajes, anteriores, hay_mas } if chat == self.charla.jid => self.pagina(mensajes, anteriores, hay_mas),
                Evento::Mensaje(m) if m.chat == self.charla.jid => self.mensaje(*m),
                Evento::Quitado { chat, id } if chat == self.charla.jid => {
                    self.charla.filas.retain(|f| f.m.id != id);
                    self.ordena();
                }
                Evento::Html { id, html, .. } => {
                    let n: String = id.chars().filter(char::is_ascii_alphanumeric).take(60).collect();
                    match self.motor.deja_vista(&format!("pagina-{n}.html"), crate::rich::envuelve(&html).as_bytes()) {
                        Ok(r) => {
                            abre_pagina_web(r.as_os_str());
                            self.avisa("La página se abre en tu navegador");
                        }
                        Err(e) => self.avisa(format!("No se pudo abrir la página: {e}")),
                    }
                }
                Evento::UnaVez { archivo, .. } if self.cerrada() => {
                    let _ = std::fs::remove_file(archivo);
                }
                Evento::UnaVez { tipo, archivo, .. } => self.ve_una_vez(archivo, tipo),
                Evento::TextoUnaVez { chat, id, texto } => {
                    if !self.cerrada() {
                        self.lee_una_vez(&chat, &id, &texto);
                    }
                }
                Evento::Medios { chat, mensajes } => self.llegan_medios(&chat, mensajes),
                Evento::HaciendoSticker { n, por } => {
                    if let Some(h) = self.haciendo.iter_mut().find(|h| h.n == n) {
                        h.por = por;
                    }
                }
                Evento::StickerHecho { n, res } => self.sticker_hecho(n, res),
                Evento::Descargado { chat, id, archivo } => {
                    self.baja_hechura(&chat, &id, Ok(&archivo));
                    let k = (chat, id);
                    self.bajando.remove(&k);
                    self.fallos.remove(&k);
                    if k.0 == idkchat_motor::ESTADOS {
                        if let Some(m) = self.estados.iter_mut().find(|m| m.id == k.1) {
                            m.archivo = Some(archivo);
                        }
                        continue;
                    }
                    let luego = self.abrir_luego.remove(&k);
                    let (tipo, suena) = self.charla.filas.iter().find(|f| f.m.id == k.1).map(|f| (f.m.tipo, f.m.suena())).unzip();
                    let suena = suena == Some(true) || matches!(tipo, Some(Tipo::Voz | Tipo::Audio));
                    if luego && !suena {
                        self.abre_archivo(archivo.clone(), tipo);
                    }
                    if k.0 == self.charla.jid
                        && let Some(f) = self.charla.filas.iter_mut().find(|f| f.m.id == k.1)
                    {
                        f.m.archivo = Some(archivo);
                        if luego && suena {
                            let m = f.m.clone();
                            if m.que_suena().is_some() {
                                self.oye(&m);
                            } else {
                                self.avisa("No se pudo descargar el sonido de ese sticker");
                            }
                        }
                    }
                }
                Evento::DescargaFallida { chat, id, motivo } => {
                    self.baja_hechura(&chat, &id, Err(&motivo));
                    let k = (chat, id);
                    self.bajando.remove(&k);
                    // El sticker se ve igual: que no sonó hay que decirlo.
                    if self.abrir_luego.remove(&k) && self.charla.filas.iter().any(|f| f.m.id == k.1 && f.m.suena()) {
                        self.avisa(format!("No se pudo descargar el sonido: {motivo}"));
                    }
                    self.fallos.insert(k, motivo);
                }
                Evento::Foto { jid, archivo } => {
                    self.imagenes.olvida(&archivo);
                    self.fotos.insert(jid, archivo);
                }
                Evento::Escribiendo { chat, autor, si } => {
                    if si {
                        self.escribiendo.insert(chat, (autor, Instant::now()));
                    } else {
                        self.escribiendo.remove(&chat);
                    }
                }
                Evento::Sincronizando(p) => self.sincronizando = p,
                Evento::HistorialListo => {
                    if let Some(f) = self.charla.filas.first() {
                        self.charla.cargando = true;
                        self.motor.manda(Orden::Anteriores { chat: self.charla.jid.clone(), antes_de: (f.m.hora, f.m.id.clone()) });
                    }
                }
                Evento::Comprimiendo { ruta, por } => {
                    if let Some(p) = self.comprimiendo.get_mut(&ruta) {
                        *p = por;
                    }
                }
                Evento::Comprimido { ruta, res } => self.comprimido(&ruta, res),
                Evento::Aviso(t) => {
                    self.caras.abre = None;
                    self.avisa(t);
                }
                _ => {}
            }
        }
        self.cuida_comprimidos();
        // «Escribiendo…» no siempre avisa cuando termina.
        self.escribiendo.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(20));
        if let Some(rx) = &self.elegir {
            match rx.try_recv() {
                Ok(r) => {
                    self.elegir = None;
                    match (self.foto_para.take(), r) {
                        (None, mut r) if std::mem::take(&mut self.para_hechura) => {
                            if let Some(f) = r.pop() {
                                self.usa_archivo(f);
                            }
                        }
                        (None, r) => self.adjunta(r),
                        (Some(chat), mut r) => {
                            if let Some(f) = r.pop() {
                                self.motor.manda(Orden::CambiaGrupo { chat, cambio: idkchat_motor::CambioGrupo::Foto(f) });
                            }
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.elegir = None,
                Err(_) => ctx.request_repaint_after(Duration::from_millis(150)),
            }
        }
        self.mira_traido(ctx);
        self.mira_dictado();
        while let Ok(r) = self.recados.try_recv() {
            self.recibe(ctx, r);
        }
        self.mira_cerrojo(ctx);
        self.mira_enlace();
        if let Some(d) = self.avisador.al_dia(&self.aj, &self.fotos) {
            ctx.request_repaint_after(d);
        }
        self.bandeja.pon(&self.chats, &self.aj);
    }

    /// Algo que se pidió desde fuera de la ventana.
    fn recibe(&mut self, ctx: &egui::Context, r: Recado) {
        // Mostrarla otra vez cuenta como abrirla, aunque ya estuviera.
        if matches!(r, Recado::Abrir | Recado::Chat(_) | Recado::Enlace(_) | Recado::Responde(_)) && !self.foco {
            self.cerrojo.otra_vez();
        }
        let cerrada = self.mira_cerrojo(ctx);
        match r {
            Recado::Motor => {}
            Recado::CambiaAvisos => {
                self.aj.avisar = !self.aj.avisar;
                self.guarda_ajustes();
            }
            Recado::Calla => self.aj.calla(),
            Recado::Duerme => self.cerrojo.cierra(),
            Recado::EquipoBloqueado => self.cerrojo.equipo_bloqueado(),
            Recado::Salir => self.sal(ctx),
            Recado::Leido(chat) if !cerrada => self.motor.manda(Orden::Leido { chat }),
            // Con la ventana abierta, el mejor sitio para responder es el chat.
            r => {
                match r {
                    r @ (Recado::Chat(_) | Recado::Enlace(_) | Recado::Responde(_) | Recado::Leido(_)) if cerrada => {
                        // Espera a la contraseña.
                        if !self.llave.luego.contains(&r) {
                            self.llave.luego.push(r);
                        }
                    }
                    Recado::Chat(j) | Recado::Responde(Recibido { chat: j, .. }) => {
                        self.visor = None;
                        self.cierra_estado();
                        self.abre_chat(&j);
                    }
                    Recado::Enlace(u) => {
                        self.visor = None;
                        self.cierra_estado();
                        self.sigue_enlace(&u);
                    }
                    _ => {}
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
    }

    /// Cierra el programa del todo.
    fn sal(&mut self, ctx: &egui::Context) {
        self.salir = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn pagina(&mut self, v: Vec<Mensaje>, anteriores: bool, hay_mas: bool) {
        let c = &mut self.charla;
        c.cargando = false;
        c.hay_mas = hay_mas;
        if anteriores {
            let hay: HashSet<&str> = c.filas.iter().map(|f| f.m.id.as_str()).collect();
            let mut nuevas: Vec<Fila> = v.into_iter().filter(|m| !hay.contains(m.id.as_str())).map(Fila::nueva).collect();
            if nuevas.is_empty() {
                c.al_fondo = !hay_mas;
                return;
            }
            c.al_fondo = false;
            c.ancla = c.filas.first().map(|f| f.m.id.clone());
            nuevas.append(&mut c.filas);
            c.filas = nuevas;
        } else {
            c.filas = v.into_iter().map(Fila::nueva).collect();
            c.bajar = true;
            c.hay_despues = false;
        }
        self.ordena();
    }

    fn mensaje(&mut self, m: Mensaje) {
        let c = &mut self.charla;
        match c.filas.iter().position(|f| f.m.id == m.id) {
            Some(i) => {
                c.filas[i].m = m;
                c.filas[i].cambia();
            }
            None => {
                // Más viejo que todo lo cargado: aparecerá al subir.
                if c.hay_mas && c.filas.first().is_some_and(|f| (m.hora, &m.id) < (f.m.hora, &f.m.id)) {
                    return;
                }
                // Se está viendo algo viejo: meterlo aquí dejaría un hueco.
                if c.hay_despues {
                    if m.mio {
                        self.al_final();
                    }
                    return;
                }
                let i = c.filas.partition_point(|f| (f.m.hora, &f.m.id) < (m.hora, &m.id));
                c.bajar |= m.mio || c.abajo;
                if self.foco && c.bajar && i == c.filas.len() && i > 0 && c.llega.is_none() {
                    c.llega = Some(m.id.clone());
                }
                c.filas.insert(i, Fila::nueva(m));
            }
        }
        self.ordena();
    }

    fn ordena(&mut self) {
        self.charla.ordena();
    }

    fn abre_chat(&mut self, jid: &str) {
        self.avisador.visto(jid);
        self.comunidad = None;
        let trae = self.para_escribir.take().filter(|t| t.1).map(|t| t.0);
        if self.charla.jid == jid {
            self.enfocar = true;
            self.escribe_de_enlace(trae);
            return;
        }
        self.cierra_chat();
        self.zona = Zona::Escribir;
        self.charla = Charla { jid: jid.to_owned(), cargando: true, bajar: true, ..Default::default() };
        self.texto = self.borradores.remove(jid).unwrap_or_default();
        self.escribe_de_enlace(trae);
        self.enfocar = true;
        self.motor.manda(Orden::Abrir { chat: jid.to_owned() });
        if jid.ends_with("@g.us") && !self.miembros.contains_key(jid) {
            self.motor.manda(Orden::Miembros { chat: jid.to_owned() });
        }
    }
    /// Solo se deja escrito: mandarlo es cosa de quien lo lee.
    fn escribe_de_enlace(&mut self, t: Option<String>) {
        let Some(t) = t else { return };
        if self.editando.take().is_some() {
            self.texto.clear();
        }
        if !self.texto.trim().is_empty() {
            self.texto.push('\n');
        }
        self.texto.push_str(&t);
    }

    /// Uno que se tocó en la ventana: los de WhatsApp no pasan por el navegador.
    fn abre_enlace(&mut self, u: &str) {
        if crate::enlaces::lee(u).is_some() || u.get(..9).is_some_and(|x| x.eq_ignore_ascii_case("whatsapp:")) {
            self.cierra_estado();
            self.sigue_enlace(u);
        } else {
            abre_fuera(std::ffi::OsStr::new(u));
        }
    }
    fn sigue_enlace(&mut self, u: &str) {
        let Some(v) = crate::enlaces::lee(u) else { return self.avisa("IDKChat todavía no abre ese tipo de enlace de WhatsApp") };
        match self.conexion {
            Conexion::Conectado => {}
            Conexion::SinVincular { .. } => self.avisa("Vincula tu cuenta y se abre ese enlace"),
            _ => self.avisa("El enlace se abre en cuanto haya conexión"),
        }
        self.enlace = Some(v);
        self.mira_enlace();
    }
    fn mira_enlace(&mut self) {
        use crate::enlaces::Vinculo;
        if self.enlace.is_none() || self.conexion != Conexion::Conectado || self.cerrada() {
            return;
        }
        match self.enlace.take() {
            Some(Vinculo::Grupo(codigo)) => {
                self.avisa("Buscando ese grupo…");
                self.motor.manda(Orden::Invitacion { codigo });
            }
            Some(Vinculo::Chat { numero, texto }) => {
                self.para_escribir = (!texto.is_empty()).then_some((texto, false));
                self.motor.manda(Orden::NuevoChat { numero });
            }
            Some(Vinculo::Texto(t)) => {
                self.para_escribir = Some((t, true));
                self.avisa("Elige a quién mandárselo: el texto queda escrito en su chat");
            }
            None => {}
        }
    }
    /// Entrar se ve en el grupo, así que nunca pasa con solo tocar un enlace.
    fn pregunta_entrar(&mut self, i: idkchat_motor::Invitacion) {
        let corta = |t: &str, n: usize| {
            let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
            if t.chars().count() > n { t.chars().take(n).collect::<String>() + "…" } else { t }
        };
        let nombre = Some(corta(&i.nombre, 60)).filter(|n| !n.is_empty()).unwrap_or_else(|| "este grupo".into());
        let mut texto = match i.cuantos {
            0 => String::new(),
            1 => "Una persona.\n\n".into(),
            n => format!("{n} participantes.\n\n"),
        };
        let d = corta(&i.descripcion, 180);
        if !d.is_empty() {
            texto += &format!("{d}\n\n");
        }
        texto += if i.aprobar { "Alguien que administra tiene que aceptarte. Verá tu número." } else { "Quienes están en el grupo verán que entraste y tu número." };
        self.pregunta = Some(Pregunta {
            titulo: format!("¿Entrar a «{nombre}»?"),
            texto,
            boton: if i.aprobar { "Pedir entrar" } else { "Entrar" },
            orden: Some(Orden::EntraConEnlace { codigo: i.codigo, nombre: i.nombre }),
        });
    }
    fn deja_borrador(&mut self) {
        let t = std::mem::take(&mut self.texto);
        if self.editando.take().is_some() {
            return;
        }
        if !self.charla.jid.is_empty() && !t.trim().is_empty() {
            self.borradores.insert(self.charla.jid.clone(), t);
        }
    }
    fn cierra_chat(&mut self) {
        self.deja_borrador();
        self.charla = Charla::default();
        self.cita = None;
        self.adjuntos.clear();
        self.menciones.clear();
        self.gifs.clear();
        self.panel = None;
        self.en_chat = None;
        self.comunidad = None;
        self.hechura = None;
        self.seguro = false;
        self.una_vez = false;
        self.van_todos.clear();
        if let Some(g) = self.grabacion.take() {
            g.descarta();
        }
    }

    fn abre_archivo(&mut self, r: PathBuf, tipo: Option<Tipo>) {
        if matches!(tipo, Some(Tipo::Imagen | Tipo::Video | Tipo::Gif)) {
            self.ve(r, tipo);
        } else if peligroso(&r) {
            self.avisa("Ese archivo puede ejecutar programas. Guárdalo en Descargas y ábrelo tú si confías en quien lo envió.");
        } else {
            abre_fuera(r.as_os_str());
        }
    }

    // ── Piezas ───────────────────────────────────────────────────────────
    fn avatar(&mut self, ui: &Ui, c: egui::Pos2, radio: f32, jid: &str, nombre: &str, invertido: bool) {
        if !self.fotos.contains_key(jid) && self.fotos_pedidas.insert(jid.to_owned()) {
            self.motor.manda(Orden::Foto { jid: jid.to_owned() });
        }
        self.avatar_que_haya(ui, c, radio, jid, nombre, invertido);
    }
    /// Lo mismo sin pedir la foto si falta.
    fn avatar_que_haya(&mut self, ui: &Ui, c: egui::Pos2, radio: f32, jid: &str, nombre: &str, invertido: bool) {
        let pal = self.pal();
        let p = ui.painter();
        let (fondo, tinta) = if invertido { (pal.sobre_realce, pal.realce) } else { (pal.panel, pal.texto) };
        let r = Rect::from_center_size(c, egui::Vec2::splat(radio * 2.0));
        let foto = self.fotos.get(jid).cloned().and_then(|a| self.imagenes.archivo(&a, radio * 2.0 * ui.ctx().pixels_per_point()).map(|i| (i.cuadro(ui.ctx()), i.tam)));
        match foto {
            Some((t, tam)) => burbuja::pinta_foto(p, r, t, tam, radio as u8, false),
            None => {
                p.circle_filled(c, radio, fondo);
                let letra = nombre.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
                p.text(c, Align2::CENTER_CENTER, letra, tema::titulo(radio * 0.95), tinta);
            }
        }
        p.circle_stroke(c, radio, Stroke::new(1.5, tinta));
    }

    fn lista(&mut self, ui: &mut Ui, r: Rect) {
        let pal = self.pal();
        ui.painter().rect_filled(r, 0, pal.panel);
        ui.painter().vline(r.right() - 0.5, r.y_range(), Stroke::new(1.0, pal.linea));
        let mut u = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(14.0, 0.0))));
        let ui = &mut u;
        ui.spacing_mut().item_spacing.y = 0.0;

        // Título y menú.
        let (cab, _) = ui.allocate_exact_size(vec2(ui.available_width(), CABECERA), Sense::hover());
        ui.painter().text(cab.left_center() + vec2(4.0, 1.0), Align2::LEFT_CENTER, "idkchat", tema::titulo(25.0), pal.texto);
        let b = Rect::from_center_size(cab.right_center() - vec2(16.0, 0.0), vec2(32.0, 32.0));
        let rb = ui.interact(b, ui.scope_id().with("menu"), Sense::click()).on_hover_text("Menú").on_hover_cursor(egui::CursorIcon::PointingHand);
        if rb.hovered() {
            ui.painter().rect_filled(b, 4, pal.linea);
        }
        self.partes.menu = Some(b.expand(3.0));
        self.boton_estados(ui, b.center() - vec2(38.0, 0.0));
        for k in -1..=1 {
            ui.painter().hline(b.center().x - 8.0..=b.center().x + 8.0, b.center().y + k as f32 * 5.5, Stroke::new(1.8, pal.texto));
        }
        egui::Popup::menu(&rb).align(egui::RectAlign::BOTTOM_END).show(|ui| {
            ui.set_min_width(236.0);
            if let Some(y) = &self.yo {
                ui.label(egui::RichText::new(if y.nombre.is_empty() { "Tu cuenta" } else { &y.nombre }).font(tema::fuerte(13.0)));
                ui.separator();
            }
            use crate::atajos::Cosa;
            use egui::containers::menu::SubMenuButton;
            let b = |t: &str| egui::Button::selectable(false, t.to_owned()).min_size(vec2(232.0, 28.0));
            let grupo = |ui: &mut Ui, t: &str, dentro: &mut dyn FnMut(&mut Ui)| {
                SubMenuButton::from_button(b(t).right_text(SubMenuButton::arrow_atom(None))).ui(ui, dentro);
            };
            let mut que = None;
            let mut pon = |ui: &mut Ui, t: &str, c: Cosa| {
                if ui.add(b(t)).clicked() {
                    que = Some(c);
                    ui.close();
                }
            };
            // Lo que cambia algo dice cómo está; lo demás abre su ventana.
            let si_no = |t: &str, si: bool| format!("{t}: {}", if si { "sí" } else { "no" });
            if let Some(v) = self.version_nueva() {
                pon(ui, &format!("Actualizar a la {v}"), Cosa::Actualizar);
            }
            pon(ui, "Estados", Cosa::VerEstados);
            pon(ui, "Crear un grupo", Cosa::NuevoGrupo);
            grupo(ui, "Mensajes", &mut |ui| {
                pon(ui, "Destacados", Cosa::Destacados);
                pon(ui, "Programados", Cosa::Programados);
                pon(ui, "Respuestas rápidas", Cosa::Respuestas);
            });
            ui.separator();
            pon(ui, "Personalizar", Cosa::Aspecto);
            pon(ui, &format!("Pasar a {}", self.aj.siguiente_modo().nombre()), Cosa::Tema);
            if self.aj.musica.ruta.is_some() {
                pon(ui, &si_no("Música de fondo", self.aj.musica.si), Cosa::Musica);
            }
            grupo(ui, "Notificaciones", &mut |ui| {
                pon(ui, &si_no("Avisarme", self.aj.avisar), Cosa::Avisar);
                if self.aj.avisar {
                    pon(ui, &self.aj.callado().map_or("Callar una hora".into(), |h| format!("Callado hasta las {h}")), Cosa::Callar);
                }
                pon(ui, "Pausa, horario y contenido", Cosa::Avisos);
            });
            pon(ui, "Privacidad", Cosa::Privacidad);
            grupo(ui, "Seguridad y arranque", &mut |ui| {
                pon(ui, if self.cerrojo.puesto() { "Cambiar la contraseña" } else { "Poner contraseña" }, Cosa::Clave);
                if let Some(si) = crate::instancia::inicia_solo() {
                    pon(ui, &si_no("Iniciar con el sistema", si), Cosa::InicioSolo);
                }
                if let Some(si) = crate::enlaces::abre_aqui() {
                    pon(ui, &si_no("Abrir aquí los enlaces de WhatsApp", si), Cosa::Enlaces);
                }
                if crate::fondo::SE_PUEDE {
                    pon(ui, &si_no("Seguir al cerrar la ventana", self.aj.segundo_plano), Cosa::SegundoPlano);
                }
                pon(ui, &si_no("Abrir lo de una sola vista", self.aj.una_vez), Cosa::UnaVez);
            });
            grupo(ui, "Ayuda", &mut |ui| {
                pon(ui, "Ayuda y atajos", Cosa::Ayuda);
                pon(ui, "Tutorial", Cosa::Tutorial);
                if self.version_nueva().is_none() {
                    pon(ui, "Buscar actualizaciones", Cosa::Actualizar);
                }
            });
            ui.separator();
            if self.cerrojo.puesto() {
                pon(ui, "Bloquear ahora", Cosa::Bloquear);
            }
            pon(ui, "Cerrar sesión", Cosa::Desvincular);
            pon(ui, "Salir", Cosa::Salir);
            if let Some(c) = que {
                self.pide(ui.ctx(), c);
            }
        });

        // Buscar.
        let (caja, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        self.partes.buscar = Some(caja.expand(3.0));
        let id = ui.scope_id().with("buscar");
        let con_foco = ui.memory(|m| m.has_focus(id));
        ui.painter().rect(caja, 4, pal.fondo, Stroke::new(if con_foco { 1.5 } else { 1.0 }, if con_foco { pal.texto } else { pal.linea }), StrokeKind::Inside);
        let lupa = caja.left_center() + vec2(17.0, -1.0);
        ui.painter().circle_stroke(lupa, 5.0, Stroke::new(1.6, pal.tenue));
        ui.painter().line_segment([lupa + vec2(3.7, 3.7), lupa + vec2(7.5, 7.5)], Stroke::new(1.8, pal.tenue));
        let dentro = Rect::from_min_max(caja.min + vec2(32.0, 8.0), caja.max - vec2(10.0, 6.0));
        ui.scope_builder(UiBuilder::new().max_rect(dentro), |ui| ui.add(egui::TextEdit::singleline(&mut self.buscar).id(id).frame(egui::Frame::NONE).hint_text(egui::RichText::new("Buscar o escribir un número").color(pal.tenue)).desired_width(dentro.width())));
        ui.advance_cursor_after_rect(caja);
        self.id_buscar = Some(id);
        if std::mem::take(&mut self.enfocar_buscar) {
            ui.memory_mut(|m| m.request_focus(id));
        }

        // Filtros.
        ui.add_space(14.0);
        let hay_archivados = self.chats.iter().any(|c| c.archivado);
        let (barra, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let mut x = barra.left() + 2.0;
        for (f, t) in [(Filtro::Todos, "Todos"), (Filtro::SinLeer, "Sin leer"), (Filtro::Grupos, "Grupos"), (Filtro::Archivados, "Archivados")] {
            if f == Filtro::Archivados && !hay_archivados && self.filtro != f {
                continue;
            }
            let si = self.filtro == f;
            let g = ui.fonts_mut(|fu| fu.layout_no_wrap(t.into(), if si { tema::fuerte(13.0) } else { tema::normal(13.0) }, Color32::PLACEHOLDER));
            let caja = Rect::from_min_size(pos2(x, barra.top()), g.size() + vec2(0.0, 9.0));
            let rf = ui.interact(caja.expand2(vec2(6.0, 0.0)), ui.scope_id().with(t), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().galley(caja.min + vec2(0.0, 1.0), g.clone(), if si || rf.hovered() { pal.texto } else { pal.tenue });
            if si {
                // La raya se corre de uno a otro.
                let va = |que: &str, a: f32| ui.ctx().animate_value_with_time(egui::Id::unique(("raya del filtro", que)), a, 0.14);
                let (a, w) = (va("x", caja.left()), va("w", caja.width()));
                ui.painter().hline(a..=a + w, caja.bottom() - 1.0, Stroke::new(2.0, pal.texto));
            }
            if rf.clicked() {
                self.filtro = f;
            }
            x += g.size().x + 18.0;
        }
        ui.add_space(6.0);

        // Estado de la conexión, solo cuando hay algo que decir.
        let estado = match (&self.conexion, self.sincronizando) {
            (Conexion::Conectando | Conexion::Iniciando, _) => Some("Conectando con WhatsApp…".to_owned()),
            (Conexion::Desconectado(m), _) => Some(m.clone()),
            (_, Some(p)) => Some(format!("Trayendo tus conversaciones… {p} %")),
            _ => None,
        };
        if let Some(t) = estado {
            let g = ui.fonts_mut(|f| f.layout(t, tema::normal(12.5), pal.tenue, ui.available_width() - 20.0));
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 16.0), Sense::hover());
            ui.painter().rect_stroke(r, 4, Stroke::new(1.0, pal.linea), StrokeKind::Inside);
            ui.painter().galley(r.min + vec2(10.0, 8.0), g, pal.tenue);
            ui.add_space(6.0);
        }
        self.franja_novedad(ui);

        if !self.buscar.trim().is_empty() {
            self.resultados(ui);
            return;
        }
        let filtro = self.filtro;
        let ver = self.visibles();
        // Con las teclas en la lista: moverse, abrir, o escribir para buscar.
        let activa = self.zona == Zona::Lista && !self.tapado() && ui.memory(|m| m.focused().is_none());
        let mut abre = None;
        if activa && !ver.is_empty() {
            let i = self.chat_elegido.as_ref().and_then(|j| ver.iter().position(|i| self.chats[*i].jid == *j));
            if let Some(n) = mueve(ui.ctx(), i.unwrap_or(0), ver.len(), true) {
                self.chat_elegido = Some(self.chats[ver[if i.is_none() { 0 } else { n }]].jid.clone());
                self.lista_mira = true;
            }
            if let Some(i) = i
                && ui.input_mut(|e| e.consume_key(Modifiers::NONE, Key::Enter) | e.consume_key(Modifiers::NONE, Key::ArrowRight))
            {
                abre = Some(self.chats[ver[i]].jid.clone());
            }
        }
        if activa {
            let t: String = ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None }).collect());
            if !t.trim().is_empty() {
                self.buscar.push_str(&t);
                let mut e = egui::text_edit::TextEditState::default();
                e.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(self.buscar.chars().count()))));
                e.store(ui.ctx(), id);
                self.enfocar_buscar = true;
                ui.ctx().request_repaint();
            }
        }
        if filtro == Filtro::Estados {
            self.lista_estados(ui, activa);
            return;
        }
        if ver.is_empty() {
            let t = if self.sincronizando.is_some() {
                "Tus chats aparecerán aquí"
            } else {
                match filtro {
                    Filtro::SinLeer => "Todo leído",
                    Filtro::Grupos => "No hay grupos",
                    Filtro::Archivados => "No hay archivados",
                    Filtro::Todos | Filtro::Estados => "Todavía no hay chats",
                }
            };
            ui.add_space(36.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new(t).color(pal.tenue)));
            return;
        }
        let mut area = egui::ScrollArea::vertical().auto_shrink(false);
        let desplazada = egui::Id::unique("desplazamiento de la lista");
        let alto = ui.available_height();
        // En los grupos, cada comunidad lleva encima su nombre: (antes de cuál,
        // cómo se llama).
        let titulos = if filtro == Filtro::Grupos { self.titulos(&ver) } else { vec![] };
        const TITULO: f32 = 38.0;
        let paso = self.aj.aspecto.alto_chat();
        let arriba = |i: usize| i as f32 * paso + titulos.partition_point(|t| t.0 <= i) as f32 * TITULO;
        if std::mem::take(&mut self.lista_mira)
            && let Some(i) = self.chat_elegido.as_ref().and_then(|j| ver.iter().position(|i| self.chats[*i].jid == *j))
        {
            let y = arriba(i);
            // Con el primero de una comunidad se ve también cómo se llama.
            let desde = if titulos.iter().any(|t| t.0 == i) { y - TITULO } else { y };
            area = area.vertical_scroll_offset(a_la_vista(ui.data(|d| d.get_temp(desplazada)).unwrap_or(0.0), alto, desde, y + paso));
        }
        let s = area.show_viewport(ui, |ui, vista| {
            let origen = ui.max_rect().min;
            let ancho = ui.available_width();
            ui.set_height(ver.len() as f32 * paso + titulos.len() as f32 * TITULO);
            let mut i = ((vista.min.y - titulos.len() as f32 * TITULO) / paso).max(0.0) as usize;
            while i < ver.len() && arriba(i) - TITULO < vista.max.y {
                let y = arriba(i);
                if let Ok(k) = titulos.binary_search_by_key(&i, |t| t.0) {
                    let r = Rect::from_min_size(origen + vec2(0.0, y - TITULO), vec2(ancho, TITULO));
                    let mut j = egui::text::LayoutJob::simple_singleline(titulos[k].1.clone(), tema::fuerte(12.5), pal.tenue);
                    j.wrap = egui::text::TextWrapping::truncate_at_width(ancho - 8.0);
                    let g = ui.fonts_mut(|f| f.layout_job(j));
                    ui.painter().galley(r.left_bottom() + vec2(2.0, -7.0 - g.size().y), g, pal.tenue);
                }
                if y + paso >= vista.min.y {
                    let c = self.chats[ver[i]].clone();
                    let marcado = self.zona == Zona::Lista && self.chat_elegido.as_ref() == Some(&c.jid);
                    let r = Rect::from_min_size(origen + vec2(0.0, y), vec2(ancho, paso));
                    if ui.scope_builder(UiBuilder::new().max_rect(r), |ui| self.un_chat(ui, &c, "", marcado)).inner {
                        abre = Some(c.jid);
                    }
                }
                i += 1;
            }
        });
        ui.data_mut(|d| d.insert_temp(desplazada, s.state.clamped_offset().y));
        if let Some(j) = abre {
            self.abre_chat(&j);
        }
    }

    /// Dónde empieza cada comunidad entre los grupos a la vista.
    fn titulos(&self, ver: &[usize]) -> Vec<(usize, String)> {
        let de = |i: usize| self.chats[ver[i]].comunidad.as_ref();
        (0..ver.len())
            .filter_map(|i| {
                let c = de(i)?;
                (i == 0 || de(i - 1).is_none_or(|a| a.jid != c.jid)).then(|| (i, if c.nombre.is_empty() { "Comunidad".into() } else { c.nombre.clone() }))
            })
            .collect()
    }

    /// Los chats de la lista con el filtro puesto, por su posición.
    fn visibles(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.chats.len())
            .filter(|i| {
                let c = &self.chats[*i];
                match self.filtro {
                    Filtro::Todos => !c.archivado,
                    Filtro::SinLeer => (c.sin_leer > 0 || c.marcado) && !c.archivado,
                    Filtro::Grupos => c.grupo && !c.archivado,
                    Filtro::Archivados => c.archivado,
                    Filtro::Estados => false,
                }
            })
            .collect();
        if self.filtro == Filtro::Grupos {
            // Primero los sueltos; luego cada comunidad, la más activa antes y
            // con sus avisos a la cabeza. Dentro, el orden de siempre.
            let mut orden: Vec<&str> = vec![];
            for c in v.iter().filter_map(|i| self.chats[*i].comunidad.as_ref()) {
                if !orden.contains(&c.jid.as_str()) {
                    orden.push(&c.jid);
                }
            }
            v.sort_by_key(|i| self.chats[*i].comunidad.as_ref().map(|c| (orden.iter().position(|j| *j == c.jid), !c.avisos)));
        }
        v
    }

    fn un_chat(&mut self, ui: &mut Ui, c: &Chat, sal: &str, marcado: bool) -> bool {
        let pal = self.pal();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), self.aj.aspecto.alto_chat()), Sense::hover());
        if !ui.is_rect_visible(r) {
            return false;
        }
        let resp = ui.interact(r, ui.scope_id().with((sal, &c.jid)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let elegido = (sal.is_empty() || sal == DE_COMUNIDAD) && self.charla.jid == c.jid;
        let caja = r.shrink2(vec2(0.0, 2.0));
        // Lo que sobra o falta de alto se reparte arriba y abajo.
        let aire = (caja.height() - 64.0) / 2.0;
        let (tinta, mut tenue) = if elegido { (pal.sobre_realce, pal.sobre_tenue) } else { (pal.texto, pal.tenue) };
        let franja = crate::aspecto::DelChat::lee(c.fondo.as_deref()).franja.and_then(|f| Some((self.franja(ui.ctx(), &f, caja.width())?, f.nota)));
        if let Some(((t, tam), nota)) = franja {
            let base = if elegido { pal.realce } else { pal.panel };
            // Debajo de lo transparente.
            ui.painter().rect_filled(caja, 4, base);
            burbuja::pinta_foto(ui.painter(), caja, t, tam, 4, false);
            // El velo es del color que tendría la fila: así se sabe cuál está
            // abierta. Con el ratón encima se tapa más, para leer mejor.
            let nota = if resp.hovered() { nota / 2 } else { nota };
            ui.painter().rect_filled(caja, 4, base.gamma_multiply(1.0 - f32::from(nota) / 100.0));
            // El gris no se leería sobre cualquier cosa.
            tenue = tinta;
        } else if elegido {
            ui.painter().rect_filled(caja, 4, pal.realce);
        } else {
            let k = ui.ctx().animate_bool_with_time(resp.id.with("encima"), resp.hovered(), 0.09);
            if k > 0.0 {
                ui.painter().rect_filled(caja, 4, pal.linea.gamma_multiply(0.55 * k));
            }
        }
        if marcado {
            // Por dentro y con aire, para que se note también sobre el abierto.
            marco(ui.painter(), caja.shrink(if elegido { 4.0 } else { 1.5 }), tinta);
        }
        self.avatar(ui, pos2(caja.left() + 33.0, caja.center().y), 22.0f32.min(caja.height() / 2.0 - 5.0), &c.jid, &c.nombre, elegido);
        let p = ui.painter();
        let (izq, der) = (caja.left() + 68.0, caja.right() - 11.0);
        let hora = ui.fonts_mut(|f| f.layout_no_wrap(if c.hora > 0 { burbuja::cuando(c.hora, ahora()) } else { String::new() }, tema::normal(11.5), Color32::PLACEHOLDER));
        let resalta = (c.sin_leer > 0 || c.marcado) && !c.silenciado;
        p.galley(pos2(der - hora.size().x, caja.top() + 13.0 + aire), hora.clone(), if resalta { tinta } else { tenue });
        let corta = |t: &str, f, ancho: f32| {
            let mut j = egui::text::LayoutJob::simple_singleline(t.to_owned(), f, Color32::PLACEHOLDER);
            j.wrap = egui::text::TextWrapping::truncate_at_width(ancho.max(20.0));
            ui.fonts_mut(|x| x.layout_job(j))
        };
        let n = corta(&c.nombre, tema::fuerte(14.5), der - hora.size().x - 12.0 - izq);
        p.galley(pos2(izq, caja.top() + 11.0 + aire), n, tinta);

        // Segunda línea: escribiendo, borrador o el último mensaje.
        let y = caja.top() + 35.0 + aire;
        let mut fin = der;
        if c.sin_leer == 0 && c.marcado {
            p.circle(pos2(der - 10.0, y + 9.0), 6.0, if c.silenciado { Color32::TRANSPARENT } else { tinta }, Stroke::new(1.2, tinta));
            fin = der - 24.0;
        }
        if c.sin_leer > 0 {
            let t = if c.sin_leer > 99 { "99+".into() } else { c.sin_leer.to_string() };
            let g = ui.fonts_mut(|f| f.layout_no_wrap(t, tema::fuerte(11.0), Color32::PLACEHOLDER));
            let w = (g.size().x + 12.0).max(20.0);
            let caja = Rect::from_min_size(pos2(der - w, y - 1.0), vec2(w, 20.0));
            let (fondo, letra) = if c.silenciado { (Color32::TRANSPARENT, tinta) } else { (tinta, if elegido { pal.realce } else { pal.panel }) };
            p.rect(caja, 10, fondo, Stroke::new(1.2, tinta), StrokeKind::Inside);
            p.galley(caja.center() - g.size() / 2.0, g, letra);
            fin = caja.left() - 8.0;
        }
        if c.fijado {
            let k = pos2(fin - 6.0, y + 9.0);
            let s = Stroke::new(1.5, tenue);
            p.line_segment([k + vec2(-4.0, -5.0), k + vec2(4.0, -5.0)], s);
            p.line_segment([k + vec2(-5.0, 1.0), k + vec2(5.0, 1.0)], s);
            p.line_segment([k + vec2(-2.5, -5.0), k + vec2(-2.5, 1.0)], s);
            p.line_segment([k + vec2(2.5, -5.0), k + vec2(2.5, 1.0)], s);
            p.line_segment([k + vec2(0.0, 1.0), k + vec2(0.0, 6.0)], s);
            fin -= 18.0;
        }
        if c.silenciado {
            // Un parlante tachado.
            let k = pos2(fin - 7.0, y + 9.0);
            let s = Stroke::new(1.5, tenue);
            p.add(Shape::closed_line([(-5.0, -2.0), (-2.5, -2.0), (1.0, -5.0), (1.0, 5.0), (-2.5, 2.0), (-5.0, 2.0)].map(|(x, y)| k + vec2(x, y)).to_vec(), s));
            p.line_segment([k + vec2(-6.0, 6.0), k + vec2(5.0, -6.0)], s);
            fin -= 19.0;
        }
        let mut x = izq;
        let borrador = self.borradores.get(&c.jid).filter(|_| !elegido);
        let (t, fuerte) = if let Some((quien, _)) = self.escribiendo.get(&c.jid) {
            (if c.grupo { format!("{quien} está escribiendo…") } else { "Escribiendo…".into() }, true)
        } else if let Some(b) = borrador {
            (format!("Borrador: {}", b.split_whitespace().collect::<Vec<_>>().join(" ")), true)
        } else {
            if c.ultimo_mio && !c.resumen.is_empty() {
                // Sobre una imagen las dos tintas son la misma: que lo no leído
                // se siga distinguiendo.
                burbuja::pinta_entrega(p, pos2(x, y + 9.0), c.ultima_entrega, if tenue == tinta { tinta.gamma_multiply(0.7) } else { tenue }, tinta);
                x += 20.0;
            }
            (Nombres(&self.nombres).aviso(&c.de, &c.resumen, &c.nombra).replace('\n', " "), resalta)
        };
        let g = corta(&t, if fuerte { tema::fuerte(13.0) } else { tema::normal(13.0) }, fin - x);
        p.galley(pos2(x, y), g, if fuerte { tinta } else { tenue });
        let abre = resp.clicked();
        resp.context_menu(|ui| self.menu_chat(ui, &c.jid));
        abre
    }

    fn conversacion(&mut self, ui: &mut Ui, r: Rect, angosta: bool) {
        let pal = self.pal();
        let nombre = self.chats.iter().find(|c| c.jid == self.charla.jid).map(|c| c.nombre.clone()).or_else(|| self.nombres.get(&self.charla.jid).cloned()).unwrap_or_default();

        // Cabecera.
        let cab = Rect::from_min_size(r.min, vec2(r.width(), CABECERA));
        ui.painter().rect_filled(cab, 0, pal.panel);
        ui.painter().hline(cab.x_range(), cab.bottom() - 0.5, Stroke::new(1.0, pal.linea));
        let mut x = cab.left() + 18.0;
        if angosta {
            let b = Rect::from_center_size(pos2(x + 8.0, cab.center().y), vec2(36.0, 36.0));
            let rb = ui.interact(b, ui.scope_id().with("volver"), Sense::click()).on_hover_text("Volver a los chats");
            let c = b.center();
            ui.painter().add(Shape::line(vec![c + vec2(4.0, -7.0), c + vec2(-4.0, 0.0), c + vec2(4.0, 7.0)], Stroke::new(2.0, pal.texto)));
            if rb.clicked() {
                self.cierra_chat();
                return;
            }
            x += 32.0;
        }
        let jid = self.charla.jid.clone();
        self.avatar(ui, pos2(x + 19.0, cab.center().y), 19.0, &jid, &nombre, false);
        let rf = ui.interact(Rect::from_center_size(pos2(x + 19.0, cab.center().y), vec2(38.0, 38.0)), ui.scope_id().with("foto"), Sense::click());
        if self.fotos.contains_key(&jid) && rf.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Ver la foto").clicked() {
            self.pide_foto_grande(jid.clone());
        }
        let sub = match self.escribiendo.get(&jid) {
            Some((q, _)) if jid.ends_with("@g.us") => format!("{q} está escribiendo…"),
            Some(_) => "Escribiendo…".into(),
            None if jid == idkchat_motor::META => "Lo que escribas aquí lo lee Meta".into(),
            None if self.miembros.contains_key(&jid) => self.miembros[&jid].iter().map(|m| m.1.as_str()).collect::<Vec<_>>().join(", "),
            None => jid.strip_suffix("@s.whatsapp.net").map(|n| format!("+{n}")).filter(|n| *n != nombre).unwrap_or_default(),
        };
        let tx = x + 50.0;
        let lupa = pos2(cab.right() - 32.0, cab.center().y);
        let rl = ui.interact(Rect::from_center_size(lupa, vec2(36.0, 36.0)), ui.scope_id().with("lupa"), Sense::click()).on_hover_text("Buscar aquí (Ctrl+F)").on_hover_cursor(egui::CursorIcon::PointingHand);
        let sl = Stroke::new(1.8, if rl.hovered() || self.en_chat.is_some() { pal.texto } else { pal.tenue });
        ui.painter().circle_stroke(lupa - vec2(1.5, 1.5), 5.5, sl);
        ui.painter().line_segment([lupa + vec2(2.6, 2.6), lupa + vec2(7.0, 7.0)], sl);
        if rl.clicked() {
            self.en_chat = if self.en_chat.is_some() { None } else { Some(EnChat::nueva()) };
        }
        // Lo que se le puede hacer al chat.
        let mas = lupa - vec2(38.0, 0.0);
        let rm = ui.interact(Rect::from_center_size(mas, vec2(36.0, 36.0)), ui.scope_id().with("opciones"), Sense::click()).on_hover_text("Opciones del chat").on_hover_cursor(egui::CursorIcon::PointingHand);
        for k in -1..=1 {
            ui.painter().circle_filled(mas + vec2(0.0, k as f32 * 6.0), 2.0, if rm.hovered() { pal.texto } else { pal.tenue });
        }
        egui::Popup::menu(&rm).align(egui::RectAlign::BOTTOM_END).show(|ui| self.menu_chat(ui, &jid));
        let mas = self.boton_comunidad(ui, mas - vec2(38.0, 0.0));
        let p = ui.painter().with_clip_rect(cab.with_max_x(mas.x - 24.0));
        if jid.ends_with("@g.us") {
            let ri = ui.interact(cab.with_min_x(tx).with_max_x(mas.x - 24.0), ui.scope_id().with("info"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Información del grupo");
            if ri.clicked() {
                self.abre_pagina(teclado::Pagina::Grupo(jid.clone()));
            }
        }
        p.text(pos2(tx, cab.center().y - if sub.is_empty() { 0.0 } else { 9.0 }), Align2::LEFT_CENTER, &nombre, tema::titulo(17.0), pal.texto);
        p.text(pos2(tx, cab.center().y + 12.0), Align2::LEFT_CENTER, sub, tema::normal(12.0), pal.tenue);

        // Abajo, el cuadro para escribir: crece con el texto.
        let alto = self.alto_redactor(ui, r.width());
        let abajo = Rect::from_min_max(pos2(r.left(), r.bottom() - alto), r.max);
        let barra = Rect::from_min_max(pos2(r.left(), abajo.top() - self.alto_haciendo(ui.ctx())), pos2(r.right(), abajo.top()));
        let techo = if self.en_chat.is_some() { self.barra_buscar(ui, Rect::from_min_size(cab.left_bottom(), vec2(r.width(), 48.0))) } else { cab.bottom() };
        let medio = Rect::from_min_max(pos2(r.left(), techo), pos2(r.right(), barra.top()));
        self.pinta_fondo(ui, medio);
        // Para hacer un sticker, primero se van los mensajes y luego baja lo
        // que hay para elegir; al volver, al revés.
        let k = self.va_hechura(ui.ctx());
        if k < 0.5 {
            self.velo = 1.0 - k * 2.0;
            self.mensajes(ui, medio);
        } else {
            self.gifs.clear();
        }
        if k >= 0.5 {
            self.pinta_hechura(ui, medio, k * 2.0 - 1.0);
        }
        self.pinta_haciendo(ui, barra);
        self.redactor(ui, abajo);
        self.pinta_panel(ui.ctx(), abajo);
    }

    fn mensajes(&mut self, ui: &mut Ui, r: Rect) {
        let pal = self.pal();
        let t0 = ahora();
        let mut c = std::mem::take(&mut self.charla);
        let nombres = Nombres(&self.nombres);
        let estilo = self.aj.aspecto.estilo(self.fondo_ya().tapiz == crate::aspecto::Tapiz::Foto);
        let ancho = r.width() - 6.0;
        let mut u = ui.new_child(UiBuilder::new().max_rect(r).id_salt(("charla", &c.jid)));
        u.set_clip_rect(r);
        if self.velo < 1.0 {
            u.multiply_opacity(self.velo);
            u.visuals_mut().disabled_alpha = 1.0;
            u.disable();
        }

        // Altos de todos: ya están medidos salvo los nuevos.
        const ARRIBA: f32 = 54.0;
        let mut y = ARRIBA;
        let mut tope = Vec::with_capacity(c.filas.len() + 1);
        for f in &mut c.filas {
            tope.push(y);
            y += f.alto(&u, ancho, t0, &nombres, &estilo);
        }
        tope.push(y);
        let total = y + 16.0;
        // Pocos mensajes: se apoyan abajo, junto al cuadro de texto.
        let hueco = (r.height() - total).max(0.0);
        // Al abrir un chat, sus mensajes aparecen; no saltan.
        if !c.filas.is_empty() {
            u.multiply_opacity(crate::suave::va(ui.ctx(), egui::Id::unique(("se abre", &c.jid))));
        }
        // Lo que llega abajo empuja a lo demás en vez de saltar.
        let ya = ui.input(|i| i.time);
        let falta = |e: Option<(f64, f32)>| e.map_or(0.0, |(desde, alto)| alto * (1.0 - crate::suave::frena(((ya - desde) / 0.2) as f32)));
        if let Some(i) = c.llega.take().and_then(|id| c.filas.iter().position(|f| f.m.id == id)) {
            c.empuja = Some((ya, (falta(c.empuja) + y - tope[i]).min(260.0)));
        }
        let empuja = falta(c.empuja);
        if empuja > 0.3 {
            ui.ctx().request_repaint();
        } else {
            c.empuja = None;
        }

        let mut area = egui::ScrollArea::vertical().id_salt("mensajes").auto_shrink(false).animated(false);
        let mut fijo = None;
        if c.bajar {
            fijo = Some(f32::MAX / 4.0);
            c.bajar = false;
        } else if let Some(id) = c.ancla.take() {
            if let Some(i) = c.se_ve(&id) {
                fijo = Some(self.ultimo_desplazamiento(&u) + tope[i] - ARRIBA);
            }
        } else if c.quieto {
            fijo = Some(self.ultimo_desplazamiento(&u));
        }
        c.quieto = false;
        let con_teclas = self.zona == Zona::Mensajes;
        if std::mem::take(&mut c.mira)
            && fijo.is_none()
            && let Some(i) = c.elegido.as_ref().and_then(|e| c.se_ve(e))
        {
            // Con el primero se enseña lo de más arriba, que carga más viejos.
            let a = if i == 0 { 0.0 } else { tope[i] + hueco - 8.0 };
            fijo = Some(a_la_vista(self.ultimo_desplazamiento(&u), r.height(), a, tope[i + 1] + hueco + 12.0));
        }
        if let Some(id) = c.ir_a.take() {
            match c.fila(&id) {
                Some(i) => {
                    let id = c.filas[i].m.id.clone();
                    let i = c.filas[i].bajo.unwrap_or(i);
                    fijo = Some((tope[i] - r.height() * 0.35).max(0.0));
                    if con_teclas {
                        c.elegido = Some(id.clone());
                    }
                    c.resaltado = Some((id, Instant::now()));
                }
                None if c.cargando => c.ir_a = Some(id),
                None => {
                    c.cargando = true;
                    self.motor.manda(Orden::AbrirEn { chat: c.jid.clone(), id });
                }
            }
        }
        // Pegada al final, salvo que se le pida ir a otra parte: si no, el
        // propio egui la devuelve abajo en ese mismo cuadro.
        area = area.stick_to_bottom(!c.hay_despues && fijo.is_none_or(|f| f > total) && !con_teclas);
        if let Some(f) = fijo {
            // egui todavía cree que la lista mide lo de antes: tomaría esto por
            // un tirón más allá del borde y pasaría dos segundos frenándolo.
            u.spacing_mut().scroll.kinetic.rubber_band = false;
            area = area.vertical_scroll_offset(f.min((total - r.height()).max(0.0)));
        }
        if c.resaltado.as_ref().is_some_and(|x| x.1.elapsed() > Duration::from_millis(1400)) {
            c.resaltado = None;
        } else if c.resaltado.is_some() {
            u.ctx().request_repaint_after(Duration::from_millis(200));
        }

        let mut accion: Option<(usize, Accion)> = None;
        let mut caras: Vec<(egui::Pos2, String, usize)> = vec![];
        let mut cara = None;
        let mut bajar_solas = vec![];
        let foco = self.foco && self.visor.is_none() && self.mirando.is_none();
        let sal = area.show_viewport(&mut u, |ui, vista| {
            ui.set_height(total + hueco);
            ui.set_width(ancho);
            let origen = ui.max_rect().min + vec2(0.0, hueco + empuja);
            let vista = vista.translate(vec2(0.0, -empuja));
            // Arriba del todo: cargar más, o pedirle al teléfono.
            let arriba = Rect::from_min_size(origen, vec2(ancho, ARRIBA));
            if !c.filas.is_empty() && !c.hay_mas && vista.min.y < ARRIBA {
                if c.al_fondo {
                    ui.painter().text(arriba.center(), Align2::CENTER_CENTER, "Aquí empieza lo que hay guardado", tema::normal(12.0), pal.tenue);
                } else {
                    let g = ui.fonts_mut(|f| f.layout_no_wrap("Pedir mensajes anteriores al teléfono".into(), tema::normal(12.5), Color32::PLACEHOLDER));
                    let caja = Rect::from_center_size(arriba.center(), g.size() + vec2(24.0, 12.0));
                    let rb = ui.interact(caja, ui.scope_id().with("mas"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.painter().rect(caja, 4, if rb.hovered() { pal.linea } else { pal.fondo }, Stroke::new(1.0, pal.tenue), StrokeKind::Inside);
                    ui.painter().galley(caja.center() - g.size() / 2.0, g, pal.texto);
                    if rb.clicked() {
                        c.al_fondo = true;
                        self.motor.manda(Orden::PedirAlTelefono { chat: c.jid.clone() });
                    }
                }
            }
            let con_red = self.conexion == Conexion::Conectado;
            let de = tope.partition_point(|t| *t + hueco < vista.min.y).saturating_sub(1);
            for i in de..c.filas.len() {
                if tope[i] + hueco > vista.max.y {
                    break;
                }
                let f = &c.filas[i];
                if f.bajo.is_some() {
                    continue;
                }
                let caja = Rect::from_min_size(origen + vec2(0.0, tope[i]), vec2(ancho, tope[i + 1] - tope[i]));
                let k = (f.m.chat.clone(), f.m.id.clone());
                // Fotos y stickers se bajan solos al verse; lo demás, al tocarlo.
                for m in f.album.iter().map(|j| &c.filas[*j].m).chain(f.album.is_empty().then_some(&f.m)) {
                    if self.se_baja_solo(m) {
                        bajar_solas.push((m.chat.clone(), m.id.clone()));
                    }
                }
                // La tarjeta a la vista y la que sigue, una vez cada una. Las
                // imágenes de un Rich están todas a la vista.
                if con_red {
                    let (desde, cuantas) = if matches!(f.m.extra, Extra::Rico(_)) { (0, 8) } else { (f.hoja, 2) };
                    for (n, _) in f.m.extra.hojas().into_iter().enumerate().skip(desde).take(cuantas).filter(|h| !h.1.clave.is_empty() && h.1.archivo.is_none()) {
                        if self.hojas_pedidas.insert((k.0.clone(), k.1.clone(), n)) {
                            self.motor.manda(Orden::FotoHoja { chat: k.0.clone(), id: k.1.clone(), hoja: n });
                        }
                    }
                }
                let clave = format!("{}|{}", k.0, k.1);
                let gif = match &f.m.archivo {
                    Some(a) if f.m.tipo == Tipo::Gif && (foco || self.gifs.contains_key(&clave)) => {
                        let hay = self.gifs.len();
                        let ctx = ui.ctx().clone();
                        let v = self.gifs.entry(clave.clone());
                        // Pocos a la vez: cada uno es un proceso.
                        match v {
                            std::collections::hash_map::Entry::Vacant(_) if hay >= 4 => None,
                            v => v.or_insert_with(|| Video::nuevo(&ctx, a.clone(), 0.0, (340.0 * ctx.pixels_per_point()) as u32, true)).cuadro(),
                        }
                    }
                    _ => None,
                };
                let resaltado = |id: &str| c.resaltado.as_ref().is_some_and(|x| x.0 == id);
                let elegido = |id: &str| con_teclas && c.elegido.as_deref() == Some(id);
                let piezas: Vec<Pieza> = f
                    .album
                    .iter()
                    .map(|j| {
                        let m = &c.filas[*j].m;
                        let k = (m.chat.clone(), m.id.clone());
                        Pieza { i: *j, m, bajando: self.bajando.contains(&k), fallo: self.fallos.get(&k).map(String::as_str), marcada: elegido(&m.id) || resaltado(&m.id) }
                    })
                    .collect();
                let mut cx = Contexto {
                    toca: None,
                    menu: self.habia_menu,
                    gif,
                    audio: self.audio.as_ref().filter(|a| a.clave == clave).map(|a| Oyendo { parte: if a.dura > 0.0 { (a.posicion() / a.dura) as f32 } else { 0.0 }, segundos: a.posicion(), sonando: a.sonando(), vel: a.vel }),
                    pal,
                    estilo,
                    trama: &self.trama,
                    imagenes: &mut self.imagenes,
                    bajando: self.bajando.contains(&k),
                    fallo: self.fallos.get(&k).map(String::as_str),
                    elegido: piezas.is_empty() && elegido(&f.m.id),
                    resaltado: resaltado(&f.m.id) || piezas.iter().any(|p| resaltado(&p.m.id)),
                    piezas,
                };
                if let Some(a) = f.pinta(ui, caja, &mut cx) {
                    accion = Some((cx.toca.unwrap_or(i), a));
                }
                if f.sitio.grupo && f.sitio.primero {
                    let y = caja.top() + if f.sitio.dia { 44.0 } else { 0.0 } + estilo.separa(true) + burbuja::RADIO_FOTO;
                    caras.push((pos2(caja.left() + burbuja::MARGEN + 2.0, y), f.m.autor.clone(), i));
                }
            }
            for (donde, autor, i) in caras.drain(..) {
                let n = Nombres(&self.nombres).de(&autor);
                self.avatar(ui, donde, burbuja::RADIO_FOTO, &autor, &n, false);
                let rc = ui.interact(Rect::from_center_size(donde, vec2(32.0, 32.0)), ui.scope_id().with(("cara", i, &autor)), Sense::click()).on_hover_text(&n).on_hover_cursor(egui::CursorIcon::PointingHand);
                egui::Popup::menu(&rc).show(|ui| {
                    if let Some(k) = menu_persona(ui, &n) {
                        cara = Some((k, autor.clone(), n.clone()));
                    }
                });
            }
            // El mismo menú, para quien se nombra en un mensaje.
            if let Some((p, j, n)) = &self.quien {
                let id = egui::Id::unique(QUIEN);
                let abierto = egui::Popup::new(id, ui.ctx().clone(), *p, ui.layer_id()).kind(egui::PopupKind::Menu).open_memory(None).show(|ui| {
                    if let Some(k) = menu_persona(ui, n) {
                        cara = Some((k, j.clone(), n.clone()));
                    }
                });
                if abierto.is_none() {
                    self.quien = None;
                }
            }
        });
        let off = sal.state.clamped_offset().y;
        u.data_mut(|d| d.insert_temp(egui::Id::unique("desplazamiento"), off));
        c.abajo = off + r.height() >= total + hueco - 60.0;
        if off < 700.0 && c.hay_mas && !c.cargando && !c.filas.is_empty() {
            c.cargando = true;
            let f = &c.filas[0].m;
            self.motor.manda(Orden::Anteriores { chat: c.jid.clone(), antes_de: (f.hora, f.id.clone()) });
        }
        if c.hay_despues && !c.cargando && off + r.height() > total + hueco - 700.0 && let Some(f) = c.filas.last() {
            c.cargando = true;
            self.motor.manda(Orden::Siguientes { chat: c.jid.clone(), despues_de: (f.m.hora, f.m.id.clone()) });
        }
        // De vuelta abajo, se suelta lo viejo para no crecer sin fin.
        if c.abajo && c.filas.len() > CARGADOS * 2 {
            let n = c.filas.len() - CARGADOS;
            c.filas.drain(..n);
            c.ordena();
            c.hay_mas = true;
            c.bajar = true;
        }
        if c.filas.is_empty() && !c.cargando {
            u.painter().text(r.center(), Align2::CENTER_CENTER, "Todavía no hay mensajes aquí", tema::normal(14.0), pal.tenue);
        }
        if !c.abajo || c.hay_despues {
            let k = pos2(r.right() - 34.0, r.bottom() - 30.0);
            let rb = u.interact(Rect::from_center_size(k, vec2(38.0, 38.0)), u.scope_id().with("bajar"), Sense::click()).on_hover_text("Ir al final").on_hover_cursor(egui::CursorIcon::PointingHand);
            u.painter().circle(k, 18.0, if rb.hovered() { pal.linea } else { pal.panel }, Stroke::new(1.5, pal.texto));
            u.painter().add(Shape::line(vec![k + vec2(-6.0, -3.0), k + vec2(0.0, 4.0), k + vec2(6.0, -3.0)], Stroke::new(2.0, pal.texto)));
            if rb.clicked() {
                if c.hay_despues {
                    c.cargando = true;
                    self.motor.manda(Orden::Abrir { chat: c.jid.clone() });
                } else {
                    c.bajar = true;
                }
            }
        }
        // Leído solo si de verdad se está viendo.
        if c.abajo && !c.hay_despues && self.foco && self.chats.iter().any(|x| x.jid == c.jid && (x.sin_leer > 0 || x.marcado)) {
            self.motor.manda(Orden::Leido { chat: c.jid.clone() });
            if let Some(x) = self.chats.iter_mut().find(|x| x.jid == c.jid) {
                (x.sin_leer, x.marcado) = (0, false);
            }
            self.cuenta_sin_leer(ui.ctx());
        }
        self.charla = c;
        self.gifs.retain(|_, v| foco && v.visto.elapsed() < Duration::from_millis(400));
        match cara {
            Some((0, j, _)) => self.pide_foto_grande(j),
            Some((1, j, _)) => self.motor.manda(Orden::ChatDe { jid: j }),
            Some((_, j, n)) => self.nombra(ui.ctx(), &j, &n),
            None => {}
        }
        for (chat, id) in bajar_solas {
            self.bajando.insert((chat.clone(), id.clone()));
            self.motor.manda(Orden::Descargar { chat, id });
        }
        if let Some((i, a)) = accion {
            self.haz(ui.ctx(), i, a);
        }
    }

    /// Nombres nuevos: lo que está a la vista se vuelve a escribir.
    fn aprende(&mut self, v: Vec<(String, String)>) {
        let mut cambio = false;
        for (j, n) in v {
            if self.nombres.get(&j) != Some(&n) {
                self.nombres.insert(j, n);
                cambio = true;
            }
        }
        if cambio {
            self.charla.filas.iter_mut().for_each(Fila::cambia);
        }
    }

    fn ultimo_desplazamiento(&self, ui: &Ui) -> f32 {
        ui.data(|d| d.get_temp::<f32>(egui::Id::unique("desplazamiento"))).unwrap_or(0.0)
    }

    fn haz(&mut self, ctx: &egui::Context, i: usize, a: Accion) {
        let Some(f) = self.charla.filas.get(i) else { return };
        let m = f.m.clone();
        let (chat, id) = (m.chat.clone(), m.id.clone());
        match a {
            Accion::Ver | Accion::Abrir => {
                if let Some(r) = m.archivo {
                    if a == Accion::Ver {
                        self.ve(r, Some(m.tipo));
                    } else if matches!(m.tipo, Tipo::Imagen | Tipo::Video | Tipo::Gif | Tipo::Audio | Tipo::Voz) {
                        abre_fuera(r.as_os_str());
                    } else {
                        self.abre_archivo(r, Some(m.tipo));
                    }
                }
            }
            Accion::Descargar => {
                self.fallos.remove(&(chat.clone(), id.clone()));
                if self.bajando.insert((chat.clone(), id.clone())) {
                    if m.tipo != Tipo::Imagen && m.tipo != Tipo::Sticker {
                        self.abrir_luego.insert((chat.clone(), id.clone()));
                    }
                    self.motor.manda(Orden::Descargar { chat, id });
                }
            }
            Accion::Pulsar(hoja, boton) => self.motor.manda(Orden::Pulsar { chat, id, hoja, boton, fila: None }),
            Accion::Lista(hoja, boton) => self.abre_pagina(Pagina::Lista { id, hoja, boton }),
            Accion::Votar(o) => {
                if let Extra::Encuesta(e) = &m.extra {
                    let opciones = e.al_tocar(o);
                    if e.vale(&opciones) {
                        self.motor.manda(Orden::Votar { chat, id, opciones });
                    } else {
                        self.avisa(format!("Solo se pueden elegir {}. Quita una primero.", e.hasta));
                    }
                }
            }
            Accion::Html => self.motor.manda(Orden::Html { chat, id }),
            Accion::AbrirUnaVez => {
                self.pregunta = Some(Pregunta { titulo: "¿Abrirlo ahora?".into(), texto: "Solo se puede ver una vez. A quien lo mandó le aparecerá que lo abriste, y no se guarda.".into(), boton: "Abrir", orden: Some(Orden::AbrirUnaVez { chat, id }) });
            }
            Accion::Quien(num) => {
                if let (Some(n), Some(p)) = (m.nombra.iter().find(|n| n.num == num), ctx.pointer_latest_pos()) {
                    self.quien = Some((p, n.jid.clone(), Nombres(&self.nombres).llama(n)));
                    egui::Popup::open_id(ctx, egui::Id::unique(QUIEN));
                }
            }
            Accion::Escribirle(numero) => self.motor.manda(Orden::NuevoChat { numero }),
            Accion::Hoja(h) => {
                let f = &mut self.charla.filas[i];
                f.hoja = h;
                f.cambia();
            }
            Accion::VerHoja(h) => {
                if let Some((r, video, s)) = m.extra.hojas().get(h).and_then(|h| Some((h.archivo.clone()?, h.video, h.segundos))) {
                    if video { self.ve_video(r, s) } else { self.ve(r, Some(Tipo::Imagen)) }
                }
            }
            Accion::Entrar(boton) => {
                let Extra::Botones(b) = &m.extra else { return };
                let n = b.hojas.first().map(|h| h.titulo.as_str()).filter(|t| !t.is_empty()).unwrap_or("este grupo");
                self.pregunta = Some(Pregunta { titulo: format!("¿Entrar a «{n}»?"), texto: "Quienes están en el grupo verán que entraste y tu número.".into(), boton: "Entrar", orden: Some(Orden::Entrar { chat, id, boton }) });
            }
            Accion::Enlace(u) => self.abre_enlace(&u),
            Accion::Oir => self.oye(&m),
            Accion::Destacar(si) => {
                self.motor.manda(Orden::Destacar { chat, id, si });
                self.avisa(if si { "Destacado: está en «Mensajes destacados»" } else { "Ya no está destacado" });
            }
            Accion::Transcribir => self.transcribe(ctx, &m),
            Accion::Saltar(p) => {
                let r = self.audio.as_mut().map(|a| a.salta(a.dura * f64::from(p)));
                self.avisa_error(r);
            }
            Accion::Velocidad => {
                self.aj.vel = match self.aj.vel {
                    v if v < 1.2 => 1.5,
                    v if v < 1.8 => 2.0,
                    _ => 1.0,
                };
                self.guarda_ajustes();
                let v = self.aj.vel;
                let r = self.audio.as_mut().map(|a| a.velocidad(v));
                self.avisa_error(r);
            }
            Accion::MasReacciones => {
                self.selector.abre(crate::paneles::Pestana::Emojis);
                self.panel = Some(Panel::reaccion(id));
            }
            Accion::Editar => self.edita(&m),
            Accion::Reenviar => self.reenvio = Some(Reenvio::de(m, vec![])),
            Accion::ReenviarAlbum => {
                let ids = self.del_album(i).into_iter().map(|m| m.id).collect();
                self.reenvio = Some(Reenvio::de(m, ids));
            }
            Accion::GuardarAlbum => {
                let v = self.del_album(i);
                let hay: Vec<_> = v.iter().filter_map(|m| Some((m.archivo.as_ref()?, m))).collect();
                let bien = hay.iter().filter(|(r, m)| std::fs::copy(r, destino_libre(&carpeta_descargas(), &nombre_de(m, r))).is_ok()).count();
                self.avisa(match v.len() {
                    n if bien == n => format!("Guardado en Descargas: {n} archivos"),
                    n => format!("Guardado en Descargas: {bien} de {n}. Lo demás todavía no está descargado o no se pudo copiar"),
                });
            }
            Accion::EliminarAlbum => {
                let v: Vec<Orden> = self.del_album(i).into_iter().map(|m| Orden::EliminarParaTodos { chat: m.chat, id: m.id }).collect();
                self.pregunta = Some(Pregunta { titulo: "¿Eliminar todo el álbum?".into(), texto: format!("Se eliminan {} para todos en el chat. No se puede deshacer.", v.len()), boton: "Eliminar", orden: Some(Orden::Varias(v)) });
            }
            Accion::GuardarSticker => self.motor.manda(Orden::GuardarSticker { chat, id }),
            Accion::CopiarImagen(r) => self.portapapeles.copia_archivo(r, ctx),
            Accion::IrA(id) => self.charla.ir_a = Some(id),
            Accion::Responder if self.no_se_escribe().is_some() => {
                let m = self.no_se_escribe().unwrap_or_default();
                self.avisa(m);
            }
            Accion::Responder => {
                if self.editando.take().is_some() {
                    self.texto.clear();
                }
                self.cita = Some(m);
                self.enfocar = true;
            }
            Accion::Copiar(t) if t == m.texto => ctx.copy_text(Nombres(&self.nombres).copia(&t, &m.nombra)),
            Accion::Copiar(t) => ctx.copy_text(t),
            Accion::Reaccionar(emoji) => self.motor.manda(Orden::Reaccionar { chat, id, emoji }),
            // Lo que nunca salió se descarta sin más.
            Accion::Eliminar if m.entrega == idkchat_motor::Entrega::Fallo => self.motor.manda(Orden::EliminarParaTodos { chat, id }),
            Accion::Eliminar => {
                self.pregunta = Some(Pregunta { titulo: "¿Eliminar este mensaje?".into(), texto: "Se elimina para todos en el chat. No se puede deshacer.".into(), boton: "Eliminar", orden: Some(Orden::EliminarParaTodos { chat, id }) });
            }
            Accion::Reintentar => self.motor.manda(Orden::Reintentar { chat, id }),
            Accion::GuardarComo => {
                if let Some(r) = m.archivo {
                    let nombre = nombre_de(&f.m, &r);
                    self.a_descargas(&r, &nombre);
                }
            }
        }
    }

    /// Los mensajes del álbum de esa fila, en orden.
    fn del_album(&self, i: usize) -> Vec<Mensaje> {
        let f = &self.charla.filas;
        let cabeza = &f[f[i].bajo.unwrap_or(i)];
        if cabeza.album.is_empty() { vec![f[i].m.clone()] } else { cabeza.album.iter().map(|j| f[*j].m.clone()).collect() }
    }

    fn a_descargas(&mut self, r: &std::path::Path, nombre: &str) {
        let d = destino_libre(&carpeta_descargas(), nombre);
        match std::fs::copy(r, &d) {
            Ok(_) => self.avisa(format!("Guardado en Descargas: {}", d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
            Err(e) => self.avisa(format!("No se pudo guardar: {e}")),
        }
    }

    // ── Escribir ─────────────────────────────────────────────────────────
    /// Por qué no se puede escribir en el chat abierto, si no se puede.
    fn no_se_escribe(&self) -> Option<&'static str> {
        let j = &self.charla.jid;
        if self.chats.iter().any(|c| c.jid == *j && c.fuera) {
            return Some("Ya no eres parte de este grupo");
        }
        self.grupos.get(j).filter(|g| g.solo_admins && !g.soy_admin).map(|_| "Solo quienes administran pueden escribir aquí")
    }

    fn alto_redactor(&self, ui: &Ui, ancho: f32) -> f32 {
        if self.no_se_escribe().is_some() && self.editando.is_none() {
            return 56.0;
        }
        let g = ui.fonts_mut(|f| f.layout(if self.texto.is_empty() { "x".into() } else { self.texto.clone() }, tema::normal(self.aj.aspecto.tam), Color32::WHITE, (ancho - 236.0).max(80.0)));
        let texto = g.size().y.min(150.0);
        texto + 40.0 + if self.cita.is_some() { 54.0 } else { 0.0 } + if self.editando.is_some() { 40.0 } else { 0.0 } + if self.adjuntos.is_empty() { 0.0 } else { 88.0 }
    }

    fn redactor(&mut self, ui: &mut Ui, r: Rect) {
        let pal = self.pal();
        ui.painter().rect_filled(r, 0, pal.panel);
        ui.painter().hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, pal.linea));
        if let Some(t) = self.no_se_escribe().filter(|_| self.editando.is_none()) {
            ui.painter().with_clip_rect(r).text(r.center(), Align2::CENTER_CENTER, t, tema::normal(14.0), pal.tenue);
            (self.enfocar, self.cita) = (false, None);
            // Sin cuadro donde escribir, ↑ lleva a los mensajes.
            if self.zona == Zona::Escribir && !self.tapado() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                self.a_zona(ui.ctx(), Zona::Mensajes);
            }
            return;
        }
        let mut y = r.top();
        if let Some(m) = self.cita.clone() {
            let b = Rect::from_min_size(pos2(r.left() + 20.0, y + 10.0), vec2(r.width() - 40.0, 42.0));
            ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(3.0, b.height())), 1, pal.texto);
            let quien = if m.mio { "Tú".to_owned() } else { Nombres(&self.nombres).de(&m.autor) };
            let p = ui.painter().with_clip_rect(Rect::from_min_max(b.min, b.max - vec2(40.0, 0.0)));
            p.text(b.min + vec2(13.0, 3.0), Align2::LEFT_TOP, format!("Respondes a {quien}"), tema::fuerte(12.5), pal.texto);
            let t = if m.texto.is_empty() { m.tipo.resumen().to_owned() } else { Nombres(&self.nombres).plano(&m.texto, &m.nombra).replace('\n', " ") };
            p.text(b.min + vec2(13.0, 21.0), Align2::LEFT_TOP, t, tema::normal(12.5), pal.tenue);
            if aspa(ui, b.right_center() - vec2(14.0, 0.0), "sin cita", pal) {
                self.cita = None;
            }
            y += 54.0;
        }
        if self.editando.is_some() {
            let b = Rect::from_min_size(pos2(r.left() + 20.0, y + 10.0), vec2(r.width() - 40.0, 28.0));
            ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(3.0, b.height())), 1, pal.texto);
            ui.painter().text(b.left_center() + vec2(13.0, 0.0), Align2::LEFT_CENTER, "Corrigiendo tu mensaje", tema::fuerte(12.5), pal.texto);
            if aspa(ui, b.right_center() - vec2(14.0, 0.0), "sin edición", pal) {
                self.editando = None;
                self.texto.clear();
            }
            y += 40.0;
        }
        if !self.adjuntos.is_empty() {
            self.pinta_adjuntos(ui, Rect::from_min_size(pos2(r.left() + 20.0, y + 10.0), vec2(r.width() - 40.0, 78.0)));
            y += 88.0;
        }
        if self.grabacion.is_some() {
            self.pinta_grabacion(ui, Rect::from_min_max(pos2(r.left(), y), r.max));
            return;
        }

        // Adjuntar.
        let base = pos2(r.left() + 34.0, r.bottom() - 30.0);
        let rb = ui.interact(Rect::from_center_size(base, vec2(38.0, 38.0)), ui.scope_id().with("adjuntar"), Sense::click()).on_hover_text("Adjuntar archivos. También puedes arrastrarlos o pegarlos.").on_hover_cursor(egui::CursorIcon::PointingHand);
        let s = Stroke::new(2.0, if rb.hovered() { pal.texto } else { pal.tenue });
        ui.painter().line_segment([base - vec2(8.0, 0.0), base + vec2(8.0, 0.0)], s);
        ui.painter().line_segment([base - vec2(0.0, 8.0), base + vec2(0.0, 8.0)], s);
        if rb.clicked() {
            self.elige_archivos(ui.ctx());
        }

        // Emojis y stickers.
        let c = base + vec2(38.0, 0.0);
        let rb = ui.interact(Rect::from_center_size(c, vec2(36.0, 38.0)), ui.scope_id().with("emojis"), Sense::click()).on_hover_text("Emojis y stickers (Ctrl+E)").on_hover_cursor(egui::CursorIcon::PointingHand);
        let color = if rb.hovered() || self.panel.is_some() { pal.texto } else { pal.tenue };
        ui.painter().circle_stroke(c, 9.5, Stroke::new(1.8, color));
        ui.painter().circle_filled(c + vec2(-3.4, -2.6), 1.4, color);
        ui.painter().circle_filled(c + vec2(3.4, -2.6), 1.4, color);
        ui.painter().add(Shape::line((0..=8).map(|i| c + vec2(0.0, 0.6) + egui::Vec2::angled((20.0 + i as f32 * 17.5f32).to_radians()) * 5.0).collect(), Stroke::new(1.7, color)));
        if rb.clicked() {
            if self.panel.take().is_none() {
                let p = self.selector.pestana;
                self.selector.abre(p);
                self.panel = Some(Panel::escribir());
            } else {
                self.enfocar = true;
            }
        }

        // Texto.
        let caja = Rect::from_min_max(pos2(r.left() + 98.0, y + 11.0), pos2(r.right() - 102.0, r.bottom() - 11.0));
        let id = egui::Id::unique("redactor");
        let con_foco = ui.memory(|m| m.has_focus(id));
        ui.painter().rect(caja, 6, pal.fondo, Stroke::new(if con_foco { 1.5 } else { 1.0 }, if con_foco { pal.texto } else { pal.linea }), StrokeKind::Inside);
        // Enter envía; con Mayús, salto de línea. Se mira cómo estaba Mayús en
        // esa pulsación: al escribir rápido ya se soltó cuando toca dibujar.
        let nombrando = self.pinta_menciones(ui, id, caja) || self.pinta_rapidas(ui, id, caja) || self.pinta_puntos(ui, id, caja);
        // ↑ con el cuadro vacío corrige lo último que se escribió.
        if con_foco && self.texto.is_empty() && self.adjuntos.is_empty() && self.editando.is_none() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
            let t0 = ahora();
            if let Some(m) = self.charla.filas.iter().rev().map(|f| &f.m).find(|m| m.mio && m.tipo == Tipo::Texto).filter(|m| t0 - m.hora < 14 * 60 && m.entrega > idkchat_motor::Entrega::Pendiente).cloned() {
                self.edita(&m);
            }
        }
        // Retroceso sin texto quita el último adjunto.
        if con_foco && self.texto.is_empty() && !self.adjuntos.is_empty() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace)) {
            self.adjuntos.pop();
        }
        // Escribir sin haber tocado el cuadro también cuenta.
        if self.zona == Zona::Escribir && !self.tapado() && ui.memory(|m| m.focused().is_none()) && !egui::Popup::is_any_open(ui.ctx()) {
            let t: String = ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Text(t) | egui::Event::Paste(t) = e { Some(t.as_str()) } else { None }).collect());
            if !t.is_empty() {
                self.texto.push_str(&t);
                self.cursor(ui.ctx(), self.texto.chars().count());
            }
        }
        let enviar = con_foco
            && !nombrando
            && ui.input_mut(|i| {
                let k = i.events.iter().position(|e| matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if modifiers.is_none()));
                k.map(|k| i.events.remove(k)).is_some()
            });
        let dentro = caja.shrink2(vec2(13.0, 9.0));
        let mut u = ui.new_child(UiBuilder::new().max_rect(dentro));
        u.set_clip_rect(caja.shrink(2.0));
        let ancho = dentro.width();
        let tam = self.aj.aspecto.tam;
        let cambio = egui::ScrollArea::vertical()
            .id_salt("texto")
            .auto_shrink(false)
            .show(&mut u, |ui| {
                let e = egui::TextEdit::multiline(&mut self.texto).id(id).font(tema::normal(tam)).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).desired_rows(1).desired_width(ancho).return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter)).hint_text(egui::RichText::new(if self.una_vez { "Escribe algo para una sola vez" } else { "Escribe un mensaje" }).color(pal.tenue));
                let r = ui.add(e);
                if std::mem::take(&mut self.enfocar) {
                    r.request_focus();
                }
                r.changed()
            })
            .inner;
        if cambio && self.editando.is_none() {
            let toca = self.ultimo_tecleo.is_none_or(|t| t.elapsed() > Duration::from_secs(8));
            if self.texto.trim().is_empty() {
                if self.ultimo_tecleo.take().is_some() {
                    self.motor.manda(Orden::Escribiendo { chat: self.charla.jid.clone(), si: false });
                }
            } else if toca {
                self.ultimo_tecleo = Some(Instant::now());
                self.motor.manda(Orden::Escribiendo { chat: self.charla.jid.clone(), si: true });
            }
        }

        if self.editando.is_none() {
            self.boton_una_vez(ui, pos2(r.right() - 76.0, r.bottom() - 30.0));
        }

        // Enviar, o grabar si no hay nada escrito.
        let puede = !self.texto.trim().is_empty() || !self.adjuntos.is_empty();
        let k = pos2(r.right() - 34.0, r.bottom() - 30.0);
        let rb = ui.interact(Rect::from_center_size(k, vec2(38.0, 38.0)), ui.scope_id().with("enviar"), Sense::click()).on_hover_text(if puede { "Enviar. Con clic derecho, programar" } else { "Grabar una nota de voz" }).on_hover_cursor(egui::CursorIcon::PointingHand);
        let (f, t) = if puede { (pal.realce, pal.sobre_realce) } else { (if rb.hovered() { pal.linea } else { Color32::TRANSPARENT }, pal.texto) };
        ui.painter().circle(k, 18.0, f, Stroke::new(1.5, if puede { pal.realce } else { pal.linea }));
        if puede {
            ui.painter().add(Shape::convex_polygon(vec![k + vec2(-5.5, -7.5), k + vec2(9.0, 0.0), k + vec2(-5.5, 7.5)], t, Stroke::NONE));
        } else {
            let s = Stroke::new(1.7, t);
            ui.painter().rect_filled(Rect::from_center_size(k - vec2(0.0, 3.0), vec2(6.4, 11.0)), 3, t);
            ui.painter().add(Shape::line((0..=8).map(|i| k - vec2(0.0, 2.0) + egui::Vec2::angled((i as f32 * 22.5f32).to_radians()) * 6.0).collect(), s));
            ui.painter().line_segment([k + vec2(0.0, 4.0), k + vec2(0.0, 8.0)], s);
        }
        if puede && (enviar || rb.clicked()) {
            self.envia();
        } else if rb.clicked() {
            self.graba(ui.ctx());
        }
        if puede {
            let prog = self.aj.atajos.visto(crate::atajos::Cosa::Programar);
            let mut programar = false;
            egui::Popup::context_menu(&rb).show(|ui| programar = ui.add(egui::Button::new("Programar").shortcut_text(prog)).clicked());
            if programar {
                self.pide_programar();
            }
        }
    }

    /// El ① de WhatsApp: encendido, lo que se envíe se abre una sola vez.
    fn boton_una_vez(&mut self, ui: &Ui, c: egui::Pos2) {
        let pal = self.pal();
        let si = self.una_vez;
        let dice = if si { "Sale para una sola vez. Toca para enviar normal." } else { "Enviar para una sola vez: fotos, videos, voz o texto. El texto es nuevo en WhatsApp: en un teléfono que aún no lo tenga puede quedar como un mensaje normal." };
        let rb = ui.interact(Rect::from_center_size(c, vec2(36.0, 38.0)), ui.scope_id().with("una vez"), Sense::click()).on_hover_text(dice).on_hover_cursor(egui::CursorIcon::PointingHand);
        rb.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, si, "Una sola vez"));
        let color = if si { pal.sobre_realce } else if rb.hovered() { pal.texto } else { pal.tenue };
        ui.painter().circle(c, 11.0, if si { pal.realce } else { Color32::TRANSPARENT }, Stroke::new(1.8, if si { pal.realce } else { color }));
        ui.painter().text(c, Align2::CENTER_CENTER, "1", tema::fuerte(13.5), color);
        if rb.clicked() {
            self.una_vez = !si;
            self.enfocar = true;
        }
    }

    // ── Pantallas completas ──────────────────────────────────────────────
    /// El fondo con IDK a un lado, si cabe. Aquí es siempre él: bloqueada no
    /// se enseña nada de la persona, tampoco la imagen que eligió. Devuelve lo que queda libre.
    fn con_idk(&self, ui: &Ui, r: Rect) -> Rect {
        let pal = self.pal();
        let p = ui.painter().clone();
        p.rect_filled(r, 0, pal.fondo);
        let ancha = r.width() > 860.0;
        let izq = if ancha { Rect::from_min_max(r.min, pos2(r.left() + r.width() * 0.42, r.bottom())) } else { Rect::NOTHING };
        if ancha {
            let p = p.with_clip_rect(izq);
            p.rect_filled(izq, 0, pal.panel);
            rayos(&p, izq, pos2(izq.center().x, izq.bottom() - izq.height() * 0.34), pal);
            let h = izq.height() * 0.72;
            let tam = vec2(h * 560.0 / 678.0, h);
            p.image(self.idk.id(), Rect::from_min_size(pos2(izq.center().x - tam.x * 0.45, izq.bottom() - h), tam), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            ui.painter().vline(izq.right(), r.y_range(), Stroke::new(2.0, pal.texto));
        }
        if ancha { Rect::from_min_max(pos2(izq.right(), r.top()), r.max) } else { r }
    }

    fn vincular(&mut self, ui: &mut Ui, r: Rect) {
        let pal = self.pal();
        let der = self.con_idk(ui, r);
        let ancho = (der.width() - 48.0).min(380.0);
        let alto = 560.0f32.min(der.height() - 20.0);
        let caja = Rect::from_center_size(der.center(), vec2(ancho, alto));
        let mut u = ui.new_child(UiBuilder::new().max_rect(caja));
        egui::ScrollArea::vertical().auto_shrink(false).show(&mut u, |ui| {
            ui.label(egui::RichText::new("Vincula tu WhatsApp").font(tema::titulo(30.0)));
            ui.add_space(4.0);
            ui.label(egui::RichText::new("En el teléfono: Dispositivos vinculados, Vincular un dispositivo, y escanea.").color(pal.tenue));
            if self.cerrojo.olvidada() {
                ui.add_space(6.0);
                ui.label("Usa el mismo número de antes: vuelve tu historial y se quita la contraseña que olvidaste.");
            }
            ui.add_space(16.0);
            let qr = match &self.conexion {
                Conexion::SinVincular { qr } => qr.clone(),
                _ => None,
            };
            let lado = 232.0;
            let (rq, _) = ui.allocate_exact_size(vec2(lado, lado), Sense::hover());
            match qr {
                Some(q) => {
                    self.sin_qr = Instant::now();
                    if self.qr.as_ref().is_none_or(|x| x.0 != q)
                        && let Some(i) = dibuja_qr(&q)
                    {
                        self.qr = Some((q.clone(), ui.ctx().load_texture("qr", i, egui::TextureOptions::NEAREST)));
                    }
                    ui.painter().rect_filled(rq, 4, Color32::WHITE);
                    if let Some((_, t)) = &self.qr {
                        ui.painter().image(t.id(), rq.shrink(12.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    ui.painter().rect_stroke(rq, 4, Stroke::new(1.5, pal.texto), StrokeKind::Outside);
                }
                None => {
                    ui.painter().rect_stroke(rq, 4, Stroke::new(1.0, pal.linea), StrokeKind::Inside);
                    let t = if self.sin_qr.elapsed() > Duration::from_secs(12) { "WhatsApp no responde.\nRevisa tu internet: sigo intentando." } else { "Pidiendo el código…" };
                    let g = ui.painter().layout(t.into(), tema::normal(13.0), pal.tenue, lado - 24.0);
                    ui.painter().galley(rq.center() - g.size() / 2.0, g, pal.tenue);
                    ui.ctx().request_repaint_after(Duration::from_secs(2));
                }
            }
            ui.add_space(20.0);
            ui.label(egui::RichText::new("O con tu número").font(tema::fuerte(15.0)));
            ui.add_space(4.0);
            match self.codigo.clone().filter(|c| c.1.elapsed() < Duration::from_secs(180)) {
                Some((c, t)) => {
                    let visto = if c.chars().count() == 8 { format!("{}-{}", &c[..4], &c[4..]) } else { c.clone() };
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(visto).font(tema::titulo(34.0)));
                        if ui.button("Copiar").clicked() {
                            ui.ctx().copy_text(c);
                        }
                    });
                    ui.label(egui::RichText::new("Toca la notificación de WhatsApp en tu teléfono y escribe este código.").color(pal.tenue));
                    let queda = 180u64.saturating_sub(t.elapsed().as_secs());
                    ui.label(egui::RichText::new(format!("Vence en {}:{:02}", queda / 60, queda % 60)).color(pal.tenue));
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                }
                None => {
                    ui.horizontal(|ui| {
                        let e = ui.add(egui::TextEdit::singleline(&mut self.numero).hint_text(egui::RichText::new("57 300 123 4567").color(pal.tenue)).desired_width(190.0).margin(egui::Margin::symmetric(10, 8)));
                        let enter = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        let listo = self.numero.chars().filter(char::is_ascii_digit).count() >= 8;
                        if (ui.add_enabled(listo, egui::Button::new("Pedir código")).clicked() || enter) && listo {
                            self.motor.manda(Orden::PedirCodigo(self.numero.clone()));
                        }
                    });
                    ui.label(egui::RichText::new("Con el código del país.").color(pal.tenue).size(12.5));
                }
            }
        });
    }

    fn pinta_avisos(&mut self, ui: &Ui, r: Rect) {
        self.avisos.retain(|a| a.1.elapsed() < Duration::from_secs(6));
        let pal = self.pal();
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("avisos")));
        let mut y = r.top() + 14.0;
        let mut luego = 1.0f32;
        for (t, desde) in &self.avisos {
            // Entran desde el borde y se van desvaneciéndose.
            let hace = desde.elapsed().as_secs_f32();
            let entra = crate::suave::frena(hace / 0.2);
            let queda = ((6.0 - hace) / 0.25).clamp(0.0, 1.0);
            luego = luego.min(if entra < 1.0 || queda < 1.0 { 0.0 } else { (5.75 - hace).max(0.0) });
            let mut p = p.clone();
            p.set_opacity(entra * queda);
            let g = ui.fonts_mut(|f| f.layout(t.clone(), tema::normal(13.5), Color32::PLACEHOLDER, 320.0));
            let caja = Rect::from_min_size(pos2(r.right() - g.size().x - 46.0 + 44.0 * (1.0 - entra), y), g.size() + vec2(28.0, 20.0));
            p.rect_filled(caja.translate(vec2(4.0, 4.0)), 4, Color32::from_black_alpha(120));
            p.rect(caja, 4, pal.realce, Stroke::new(1.5, pal.fondo), StrokeKind::Outside);
            p.galley(caja.min + vec2(14.0, 10.0), g, pal.sobre_realce);
            y = caja.bottom() + 10.0;
        }
        if !self.avisos.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_secs_f32(luego));
        }
    }

    fn pregunta_desvincular(&mut self, ctx: &egui::Context) {
        if !self.confirma_desvincular {
            return;
        }
        let r = crate::suave::ventanita(ctx, egui::Id::unique("desvincular"), 22, |ui| {
            ui.set_width(330.0);
            ui.label(egui::RichText::new("¿Cerrar sesión en este equipo?").font(tema::titulo(20.0)));
            ui.add_space(4.0);
            ui.label("Se desvincula de tu WhatsApp, y para usar IDKChat aquí tendrás que vincularlo otra vez. Tu historial guardado se conserva.");
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let (si, no) = botones(ui, "Cerrar sesión");
                if si {
                    self.motor.manda(Orden::Desvincular);
                }
                if si || no {
                    self.confirma_desvincular = false;
                }
            });
        });
        if r.should_close() {
            self.confirma_desvincular = false;
        }
    }
}

fn ahora() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Líneas de impacto de manga alrededor de un punto.
fn rayos(p: &egui::Painter, r: Rect, c: egui::Pos2, pal: Paleta) {
    let largo = r.size().length();
    for i in 0..56 {
        // Irregulares pero siempre iguales: nada de azar al redibujar.
        let k = ((i * 7919 + 13) % 97) as f32 / 97.0;
        let a = i as f32 / 56.0 * std::f32::consts::TAU + k * 0.06;
        let d = egui::Vec2::angled(a);
        let n = d.rot90() * (1.5 + k * 7.0);
        let desde = r.height() * (0.40 + k * 0.14);
        p.add(Shape::convex_polygon(vec![c + d * desde, c + d * largo + n, c + d * largo - n], pal.trama.gamma_multiply(1.7), Stroke::NONE));
    }
}

fn dibuja_qr(t: &str) -> Option<egui::ColorImage> {
    let q = qrcode::QrCode::with_error_correction_level(t.as_bytes(), qrcode::EcLevel::L).ok()?;
    let n = q.width();
    let px = q.to_colors().into_iter().map(|c| if c == qrcode::Color::Dark { Color32::BLACK } else { Color32::WHITE }).collect();
    Some(egui::ColorImage::new([n, n], px))
}

impl eframe::App for Ventana {
    fn raw_input_hook(&mut self, ctx: &egui::Context, r: &mut egui::RawInput) {
        match self.portapapeles.entra(ctx, r).filter(|_| !self.cerrojo.cerrado(Momento::ya())) {
            Some(Pegado::Archivos(v)) => self.adjunta(v),
            Some(Pegado::Imagen(i)) => self.adjunta(vec![i]),
            _ => {}
        }
    }
    fn output_hook(&mut self, _: &egui::Context, o: &mut egui::FullOutput) {
        if self.cerrada() {
            // Nada que estuviera a medio copiar sale con la ventana bloqueada.
            o.platform_output.commands.retain(|c| !matches!(c, egui::OutputCommand::CopyText(_) | egui::OutputCommand::CopyImage(_)));
        }
        self.portapapeles.sale(&mut o.platform_output);
    }
    /// Lo que usa la conexión de la ventana se cierra antes que ella.
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        #[cfg(target_os = "linux")]
        drop(self.arrastre.take());
        if let Some(g) = self.grabacion.take() {
            g.descarta();
        }
        self.adjuntos.clear();
        self.cuida_comprimidos();
        self.guarda_ajustes();
        self.motor.manda(Orden::Foco(false));
        self.cerrojo.otra_vez();
        let abierto = self.charla.jid.clone();
        self.deja_borrador();
        // El archivo que sonaba o se veía termina con la ventana.
        (self.audio, self.visor, self.mirando) = (None, None, None);
        self.gifs.clear();
        self.adornos.clear();
        self.sonando = Default::default();
        let mut m = Memoria {
            motor: self.motor.clone(),
            aj: std::mem::take(&mut self.aj),
            buzon: self.buzon.clone(),
            recados: std::mem::replace(&mut self.recados, std::sync::mpsc::channel().1),
            cerrojo: std::mem::take(&mut self.cerrojo),
            avisador: std::mem::replace(&mut self.avisador, Avisador::nuevo(self.buzon.clone())),
            bandeja: std::mem::replace(&mut self.bandeja, Bandeja::ninguna()),
            conexion: self.conexion.clone(),
            yo: self.yo.take().map(|y| y.nombre),
            sincronizando: self.sincronizando,
            chats: std::mem::take(&mut self.chats),
            nombres: std::mem::take(&mut self.nombres),
            fotos: std::mem::take(&mut self.fotos),
            contactos: std::mem::take(&mut self.contactos),
            stickers: std::mem::take(&mut self.selector.stickers),
            borradores: std::mem::take(&mut self.borradores),
            abierto,
            enlace: None,
            salir: self.salir,
            reabrir: self.reabrir,
        };
        // Nadie va a dibujar ya: que nada intente despertar a esta ventana.
        m.despierta(Arc::new(|| {}));
        if m.sigue() && !m.aj.explicado {
            m.aj.explicado = true;
            m.aj.guarda();
            m.avisador.notifica.dice("IDKChat sigue abierto", "Te avisará de lo que llegue. Vuelve a abrirlo desde la bandeja o el menú; para cerrarlo del todo, elige Salir.");
        }
        *self.casa.borrow_mut() = Some(m);
    }
    /// También corre con la ventana en otro escritorio o minimizada, cuando no
    /// se dibuja: si no, nadie avisaría de lo que llega.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        // Lo que se escucha depende de si se está viendo. Sin dibujar, solo
        // esto dice la verdad sobre el foco.
        let cerrada = self.mira_cerrojo(ctx);
        let foco = !cerrada && ctx.input(|i| i.viewport().focused.unwrap_or(i.focused) && !i.viewport().occluded.unwrap_or(false) && !i.viewport().minimized.unwrap_or(false));
        if foco != self.foco {
            self.foco = foco;
            self.motor.manda(Orden::Foco(foco));
            if !foco {
                // Buen momento: nadie espera nada de la ventana.
                self.imagenes.suelta();
                crate::libera();
            }
        }
        self.escucha(ctx);
        self.cuida_musica(ctx);
        self.cuida_novedades(ctx);
    }
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Antes de dibujar: el propio Esc cierra el menú en este cuadro.
        self.habia_menu = egui::Popup::is_any_open(&ctx);
        let antes = self.foco_antes;
        let habia_menu = self.habia_menu || self.tapado() || self.en_chat.is_some();
        self.imagenes.atiende(&ctx);
        self.cuida_adornos();
        self.sigue_audio(&ctx);
        let r = ui.max_rect();
        let sin_cuenta = matches!(self.conexion, Conexion::SinVincular { .. });
        if !sin_cuenta && self.cerrada() {
            // Nada de los chats se dibuja, ni debajo ni encima.
            self.ignora_soltado();
            self.pinta_cerrada(ui, r);
            self.pinta_foco(&ctx);
            return;
        }
        let usa = |e: &egui::Event| matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::PointerButton { .. } | egui::Event::PointerMoved(_) | egui::Event::MouseWheel { .. });
        if ctx.input(|i| i.events.iter().any(usa)) || self.audio.as_ref().is_some_and(|a| a.sonando()) || self.visor.as_ref().is_some_and(|v| v.sonando()) || self.mirando.as_ref().is_some_and(|v| v.sonando()) || self.grabacion.is_some() {
            self.cerrojo.usa(Momento::ya());
        }
        if sin_cuenta || (self.yo.is_none() && self.chats.is_empty()) {
            crate::suave::olvida(&ctx);
            self.vincular(ui, r);
            self.pinta_foco(&ctx);
            self.pinta_avisos(ui, r);
            return;
        }
        self.recibe_soltado(&ctx);
        self.angosta = r.width() < ANGOSTA;
        self.teclas(&ctx);
        self.quiza_tutorial();
        self.partes = Default::default();
        let abierto = !self.charla.jid.is_empty();
        let con_estado = self.mirando.is_some();
        let con_visor = self.visor.is_some() || con_estado;
        ui.add_enabled_ui(true, |ui| {
            if self.angosta {
                if self.ve_bienvenida() { self.vacio(ui, r) } else if abierto { self.conversacion(ui, r, true) } else { self.lista(ui, r) }
            } else {
                let w = ANCHO_LISTA.min(r.width() * 0.4);
                let l = Rect::from_min_size(r.min, vec2(w, r.height()));
                self.lista(ui, l);
                let d = Rect::from_min_max(pos2(r.left() + w, r.top()), r.max);
                (self.partes.lista, self.partes.chat) = (Some(l), Some(d));
                if abierto && !self.ve_bienvenida() { self.conversacion(ui, d, false) } else { self.vacio(ui, d) }
            }
        });
        self.pinta_comunidad(&ctx, self.partes.chat.unwrap_or(r));
        if con_visor {
            let queda = !con_estado && self.visor.as_ref().is_some_and(Visor::puede_quedar);
            let capa = egui::Area::new(egui::Id::unique("capa visor")).order(egui::Order::Foreground).fixed_pos(r.min).show(&ctx, |ui| {
                ui.allocate_rect(r, Sense::click());
                if con_estado { self.pinta_estado(ui, r) } else { self.visor(ui, r) }
            });
            crate::suave::asoma(&ctx, capa.response.layer_id, egui::Vec2::ZERO);
            crate::suave::deja(&ctx, capa.response.layer_id, queda);
        }
        if self.encima || ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("soltar")));
            p.rect_filled(r, 0, self.pal().fondo.gamma_multiply(0.9));
            p.rect_stroke(r.shrink(24.0), 6, Stroke::new(2.5, self.pal().texto), StrokeKind::Inside);
            p.text(r.center(), Align2::CENTER_CENTER, if abierto { "Suéltalo aquí" } else { "Abre un chat primero" }, tema::titulo(34.0), self.pal().texto);
        }
        self.pregunta_desvincular(&ctx);
        self.pregunta_reenvio(&ctx);
        self.pinta_solicitudes(&ctx);
        self.pinta_privacidad(&ctx);
        self.pinta_pregunta(&ctx);
        self.pinta_formulario(&ctx);
        self.pinta_respuesta(&ctx);
        self.pinta_descripcion(&ctx);
        self.pinta_atrasado(&ctx);
        self.pinta_comandos(&ctx);
        self.pinta_teclado(&ctx);
        self.pinta_gusto(&ctx);
        self.pinta_galeria(&ctx);
        self.pinta_novedades(&ctx);
        self.pinta_tutorial(&ctx, r);
        // Lo que se acaba de tocar pudo callarla o ponerla.
        self.cuida_musica(&ctx);
        crate::suave::termina(&ctx);
        self.pinta_foco(&ctx);
        self.pinta_avisos(ui, r);
        // Esc deshace lo último: cita, adjunto y luego cierra el chat.
        if ctx.input(|i| i.key_pressed(Key::Escape)) && !con_visor && !habia_menu {
            let otro = antes.is_some_and(|f| f != egui::Id::unique("redactor") && Some(f) != self.id_buscar);
            if !self.buscar.is_empty() {
                self.buscar.clear();
                self.a_zona(&ctx, Zona::Lista);
            } else if self.filtro == Filtro::Estados && self.zona == Zona::Lista {
                self.filtro = Filtro::Todos;
            } else if abierto && (otro || self.zona != Zona::Escribir) {
                // Primero se vuelve a escribir; cerrar el chat es otro Esc.
                self.a_zona(&ctx, Zona::Escribir);
            } else if self.editando.take().is_some() {
                self.texto.clear();
            } else if self.cita.take().is_none() {
                if self.adjuntos.is_empty() {
                    self.chat_elegido = Some(self.charla.jid.clone()).filter(|j| !j.is_empty()).or(self.chat_elegido.take());
                    self.cierra_chat();
                    self.a_zona(&ctx, Zona::Lista);
                } else {
                    self.adjuntos.clear();
                }
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn nombres_de_archivo_seguros() {
        let d = tempfile::tempdir().unwrap();
        let n = |t: &str| destino_libre(d.path(), t).file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(n("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(n(""), "archivo");
        std::fs::write(d.path().join("a.pdf"), "x").unwrap();
        assert_eq!(n("a.pdf"), "a (1).pdf");
        assert!(peligroso(std::path::Path::new("factura.pdf.EXE")) && !peligroso(std::path::Path::new("foto.jpg")));
    }

    #[test]
    fn el_qr_se_dibuja() {
        assert!(dibuja_qr("2@algo,largo").unwrap().width() >= 21);
    }
}
