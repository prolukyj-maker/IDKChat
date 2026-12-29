//! Motor de IDKChat: WhatsApp por debajo, órdenes y eventos por arriba.
//!
//! La ventana solo usa [`Motor`], [`Orden`] y [`Evento`]. Todo lo que conoce
//! a whatsapp-rust está en `conexion.rs` y `decodifica.rs`: si algún día se
//! cambia la librería por un fork propio, se toca ahí y nada más.

mod comprime;
mod conexion;
mod decodifica;
pub mod demo;
pub mod especial;
mod externo;
mod fotos;
pub mod historial;
pub mod modelo;
mod pega;
pub mod was;

pub use comprime::se_comprime;
pub use conexion::va_en_album;
pub use modelo::*;
pub use pega::{DURA_STICKER, Receta};

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc as cola;

/// Lo más que se envía de una vez.
pub const TOPE_ARCHIVO: u64 = 64 * 1024 * 1024;

/// Aviso para que la ventana se vuelva a dibujar.
pub type Despierta = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub(crate) struct Emisor {
    tx: Sender<Evento>,
    despierta: Arc<Mutex<Option<Despierta>>>,
}

impl Emisor {
    pub(crate) fn manda(&self, e: Evento) {
        if self.tx.send(e).is_ok()
            && let Some(f) = self.despierta.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        {
            f();
        }
    }
}

/// Nombre de archivo estable a partir de su contenido o de un JID.
pub fn huella(d: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(d).iter().take(16).map(|b| format!("{b:02x}")).collect()
}

pub struct Motor {
    carpeta: PathBuf,
    vistas: PathBuf,
    ordenes: cola::UnboundedSender<Orden>,
    eventos: Receiver<Evento>,
    despierta: Arc<Mutex<Option<Despierta>>>,
    hilo: Option<std::thread::JoinHandle<()>>,
    emisor: Emisor,
    taller: Mutex<comprime::Taller>,
}

impl Motor {
    /// Arranca con los datos en `carpeta` (se crea si no existe).
    /// `android`: como `Orden::ComoAndroid`, desde la primera conexión.
    pub fn iniciar(carpeta: PathBuf, android: bool) -> std::io::Result<Motor> {
        crear_privada(&carpeta)?;
        let c = carpeta.clone();
        let vistas = carpeta_vistas(&carpeta);
        Ok(Self::con(c, vistas, move |tx, rx| {
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("motor").enable_all().build().expect("no se pudo crear el entorno asíncrono");
            rt.block_on(conexion::corre(carpeta, android, tx, rx));
            rt.shutdown_timeout(Duration::from_secs(2));
        }))
    }

    /// Motor de mentira con chats inventados: para ver la ventana sin cuenta.
    pub fn demo() -> Motor {
        // Una por motor: cada uno borra la suya al terminar.
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("idkchat-demo-{}-{n}", std::process::id()));
        let _ = crear_privada(&dir);
        let d = dir.clone();
        let vistas = dir.join("vistas");
        let _ = crear_privada(&vistas);
        Self::con(dir, vistas, move |tx, rx| demo::corre(d, tx, rx))
    }

    fn con(carpeta: PathBuf, vistas: PathBuf, f: impl FnOnce(Emisor, cola::UnboundedReceiver<Orden>) + Send + 'static) -> Motor {
        let (ordenes, rx) = cola::unbounded_channel();
        let (tx, eventos) = channel();
        let despierta = Arc::new(Mutex::new(None));
        let emisor = Emisor { tx, despierta: despierta.clone() };
        let otro = emisor.clone();
        let hilo = std::thread::Builder::new().name("motor".into()).spawn(move || f(emisor, rx)).expect("no se pudo crear el hilo del motor");
        Motor { carpeta, vistas, ordenes, eventos, despierta, hilo: Some(hilo), emisor: otro, taller: Default::default() }
    }

    /// Dónde dejar capturas pegadas y grabaciones antes de enviarlas. Se
    /// borran junto con su mensaje.
    pub fn carpeta_envios(&self) -> PathBuf {
        let c = self.carpeta.join("medios").join("enviados");
        let _ = crear_privada(&c);
        c
    }
    /// Achica un archivo que no cabe. No pasa por WhatsApp ni necesita
    /// conexión; responde `Comprimiendo` y al final `Comprimido`.
    pub fn comprime(&self, ruta: PathBuf) {
        self.taller.lock().unwrap_or_else(|e| e.into_inner()).empieza(ruta, self.carpeta_envios(), self.emisor.clone());
    }
    pub fn deja_comprimir(&self, ruta: &std::path::Path) {
        self.taller.lock().unwrap_or_else(|e| e.into_inner()).deja(&comprime::Clave::Achicar(ruta.to_owned()));
    }
    /// Hace un sticker y lo envía al terminar; mientras tanto responde
    /// `HaciendoSticker` y al final `StickerHecho`.
    pub fn haz_sticker(&self, r: Receta) {
        pega::empieza(&mut self.taller.lock().unwrap_or_else(|e| e.into_inner()), r, self.carpeta.join("stickers"), self.emisor.clone(), self.ordenes.clone());
    }
    /// Ni se termina ni se envía.
    pub fn deja_sticker(&self, n: u64) {
        self.taller.lock().unwrap_or_else(|e| e.into_inner()).deja(&comprime::Clave::Sticker(n));
    }
    /// Deja una página donde el navegador la pueda leer. Se borra al salir.
    pub fn deja_vista(&self, nombre: &str, datos: &[u8]) -> std::io::Result<PathBuf> {
        let r = self.vistas.join(nombre);
        std::fs::write(&r, datos)?;
        Ok(r)
    }
    pub fn al_recibir(&self, f: Despierta) {
        *self.despierta.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }
    pub fn manda(&self, o: Orden) {
        let _ = self.ordenes.send(o);
    }
    pub fn siguiente(&self) -> Option<Evento> {
        self.eventos.try_recv().ok()
    }
    /// Espera un evento; para pruebas y programas sin ventana.
    pub fn espera(&self, t: Duration) -> Option<Evento> {
        self.eventos.recv_timeout(t).ok()
    }
}

impl Drop for Motor {
    fn drop(&mut self) {
        let _ = self.ordenes.send(Orden::Salir);
        if let Some(h) = self.hilo.take() {
            let _ = h.join();
        }
    }
}

/// Para lo que solo se mira y se borra: en memoria si el sistema lo ofrece.
pub(crate) fn carpeta_vistas(datos: &std::path::Path) -> PathBuf {
    let c = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_dir()).map(|d| d.join("idkchat-vistas")).filter(|d| crear_privada(d).is_ok()).unwrap_or_else(|| datos.join("vistas"));
    let _ = crear_privada(&c);
    c
}

/// Crea la carpeta con acceso solo para el usuario.
pub(crate) fn crear_privada(c: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(c)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(c, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub(crate) fn ahora() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Por ahora: personas, grupos y Meta AI. Canales y difusiones, más adelante.
pub(crate) fn chat_admitido(jid: &str) -> bool {
    jid == META || matches!(jid.split_once('@'), Some((u, "s.whatsapp.net" | "lid" | "g.us")) if !u.is_empty() && u != "0")
}
