//! Único lugar que conversa con whatsapp-rust.
//!
//! Un solo bucle atiende las órdenes de la ventana, los eventos de WhatsApp y
//! el resultado de las tareas largas. Como todo pasa por él, la base nunca se
//! escribe desde dos sitios a la vez y los mensajes conservan su orden.

use crate::decodifica::{Decodificado, contesta, contesta_lista, decodifica, foto_de, recorta};
use crate::especial::{Extra, Hace, UnaVez};
use crate::fotos::Cola;
use crate::historial::{FUERA, Historial, Marca, NO_LEIDO, Nuevo, Origen};
use crate::modelo::*;
use std::cell::RefCell;
use crate::{Emisor, ahora, chat_admitido, externo};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Semaphore, mpsc, watch};
use whatsapp_rust::download::{DownloadLimits, Downloadable, MediaType};
use whatsapp_rust::pair_code::PairCodeOptions;
use whatsapp_rust::prelude::*;
use whatsapp_rust::types::events::LazyHistorySync;
use whatsapp_rust::wacore;
use whatsapp_rust::wacore_binary::JidExt as _;
use whatsapp_rust::{ContactError, IqError, PresencePolicy, ProfilePictureRequest, ProfilePictureTarget, ProfilePictureType, UploadOptions};

/// Tope de los archivos que se bajan o se envían.
const TOPE_ARCHIVO: u64 = 64 * 1024 * 1024;
const PAGINA: usize = 60;
/// Una foto de perfil se vuelve a consultar pasado este tiempo.
const FOTO_VIGENTE: i64 = 3 * 24 * 3600;
/// Que alguien no tenga foto, o no la deje ver, se confirma antes.
const SIN_FOTO_VIGENTE: i64 = 24 * 3600;
/// Cuántas se buscan por detrás al conectar.
const FOTOS_DE_FONDO: usize = 300;

/// Resultado de una tarea que corrió fuera del bucle.
enum Interno {
    Lote(Box<Lote>),
    Enviado { chat: String, id: String, res: Result<Option<Vec<u8>>, String> },
    Descargado { chat: String, id: String, res: Result<PathBuf, String> },
    /// La foto completa de una tarjeta, por su clave.
    Hoja { clave: String, res: Result<PathBuf, String> },
    Foto { jid: String, grande: bool, res: Result<Option<PathBuf>, SinFoto> },
    Grupo(Box<GrupoCrudo>),
    /// Ya se hizo algo en un grupo: hay que volver a mirarlo.
    GrupoCreado { chat: String, nombre: String, faltan: usize },
    GrupoCambiado { chat: String, foto: bool, nota: Option<String> },
    /// Salí de ese grupo.
    Fuera(String),
    Enlace(String),
    ChatNuevo { jid: String, lid: Option<String> },
    /// Un mensaje propio que WhatsApp confirmó borrado.
    Borrado { chat: String, id: String },
    Editado { chat: String, id: String, texto: String, menciones: Vec<String> },
    /// Lo que la librería sabía de unas identidades: (lid, teléfono).
    Parejas { pares: Vec<(String, String)>, chats: Vec<String> },
    /// Mis grupos: (JID, nombre, su lugar en una comunidad).
    Asuntos(Vec<(String, Option<String>, Option<Puesto>)>),
    Aviso(String),
    ReaccionFallida { chat: String, id: String },
    /// WhatsApp aceptó mi voto.
    Votado { chat: String, id: String, opciones: Vec<usize> },
    UnaVez { chat: String, id: String, res: Result<PathBuf, String> },
    /// WhatsApp aceptó lo que se le hizo a un chat.
    Cambiado { chat: String, cambio: Cambio },
}

/// Un grupo como lo cuenta WhatsApp, sin nombres ni saber quién soy yo.
#[derive(Default)]
struct GrupoCrudo {
    chat: String,
    nombre: Option<String>,
    descripcion: String,
    /// Solo quien administra cambia el nombre y la foto.
    cerrado: bool,
    todos_agregan: bool,
    solo_admins: bool,
    aprobar: bool,
    temporal: u32,
    esperan: Vec<String>,
    /// (identidad, su otra identidad, administra, lo creó)
    gente: Vec<(String, Option<String>, bool, bool)>,
}

/// Un trozo del historial que manda el teléfono, ya decodificado.
#[derive(Default)]
struct Lote {
    alias: Vec<(String, String)>,
    nombres: Vec<(String, String, Origen)>,
    chats: Vec<ChatViejo>,
    mensajes: Vec<Nuevo>,
    reacciones: Vec<(String, String, String, String)>,
    /// (chat, encuesta, quién, huellas de lo elegido, hora)
    votos: Vec<(String, String, String, Vec<Vec<u8>>, i64)>,
    avance: Option<u32>,
    a_pedido: bool,
}
struct ChatViejo {
    jid: String,
    hora: i64,
    sin_leer: u32,
    fijado: bool,
    archivado: bool,
    silencio: Silencio,
    marcado: bool,
    temporal: u32,
}

struct Reenvia(mpsc::UnboundedSender<Arc<Event>>);
impl EventHandler for Reenvia {
    fn handle_event(&self, e: Arc<Event>) {
        let _ = self.0.send(e);
    }
}

/// Un mensaje esperando su turno para salir.
struct Envio {
    chat: String,
    id: String,
    destino: Jid,
    que: Que,
    cita: Option<Box<wa::ContextInfo>>,
    temporal: u32,
}
enum Que {
    Listo(Box<wa::Message>),
    Subir { ruta: PathBuf, texto: String, como: Como },
}
#[derive(Clone)]
enum Como {
    /// Según la extensión.
    Archivo,
    Voz { segundos: u32, onda: Vec<u8> },
    Sticker,
}

enum Fin {
    Salir,
    /// Se desvinculó: hay que empezar con una sesión limpia.
    SesionCerrada,
    /// Se acabaron los QR: basta con volver a conectar.
    Reconectar,
}

pub(crate) async fn corre(carpeta: PathBuf, tx: Emisor, mut ordenes: mpsc::UnboundedReceiver<Orden>) {
    loop {
        let fin = match sesion(&carpeta, &tx, &mut ordenes).await {
            Ok(f) => f,
            Err(e) => {
                log::error!("sesión: {e}");
                tx.manda(Evento::Conexion(Conexion::Desconectado(e)));
                // Espera antes de insistir, pero atiende la salida.
                let hasta = tokio::time::Instant::now() + Duration::from_secs(10);
                loop {
                    match tokio::time::timeout_at(hasta, ordenes.recv()).await {
                        Ok(Some(Orden::Salir)) | Ok(None) => return,
                        Ok(Some(_)) => {}
                        Err(_) => break,
                    }
                }
                continue;
            }
        };
        match fin {
            Fin::Salir => return,
            Fin::Reconectar => {}
            Fin::SesionCerrada => {
                for s in ["", "-wal", "-shm"] {
                    let _ = std::fs::remove_file(carpeta.join(format!("sesion.db{s}")));
                }
                tx.manda(Evento::Chats(vec![]));
            }
        }
    }
}

async fn sesion(carpeta: &Path, tx: &Emisor, ordenes: &mut mpsc::UnboundedReceiver<Orden>) -> Result<Fin, String> {
    tx.manda(Evento::Conexion(Conexion::Iniciando));
    let ruta = carpeta.join("sesion.db");
    let almacen = SqliteStore::open(&ruta.to_string_lossy()).await.map_err(|e| format!("No se pudo abrir la sesión: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o600));
    }
    let (wtx, mut wrx) = mpsc::unbounded_channel();
    let bot = Bot::builder()
        .with_backend(almacen)
        // La ventana decide cuándo aparecer en línea. En automático, el
        // teléfono dejaría de notificar mientras la app esté abierta.
        .with_presence_policy(PresencePolicy::Manual)
        .with_device_props(
            wacore::store::DevicePropsOverride::new().with_os("IDKChat").with_platform_type(wa::device_props::PlatformType::DESKTOP),
        )
        .with_event_handler(Reenvia(wtx))
        .build()
        .await
        .map_err(|e| format!("No se pudo iniciar WhatsApp: {e}"))?;
    let cli = bot.client();
    let mango = bot.spawn();

    let (itx, mut irx) = mpsc::unbounded_channel();
    let (conectado, mira) = watch::channel(false);
    let (etx, erx) = mpsc::unbounded_channel();
    let envios = tokio::spawn(manda_en_orden(cli.clone(), erx, mira, itx.clone()));

    let mut n = Nucleo {
        tx: tx.clone(),
        itx,
        etx,
        cli,
        conectado,
        vistas: limpia_vistas(&crate::carpeta_vistas(carpeta)),
        carpeta: carpeta.to_owned(),
        h: None,
        yo: String::new(),
        abierto: String::new(),
        foco: true,
        codigo_hasta: None,
        chats_sucios: false,
        estados_sucios: false,
        contactos_sucios: false,
        bajadas: Arc::new(Semaphore::new(3)),
        fotos: Arc::new(Semaphore::new(3)),
        en_curso: HashSet::new(),
        hojas: Default::default(),
        hojas_sucias: true,
        por_leer: VecDeque::new(),
        sin_nombre: Default::default(),
        preguntados: Default::default(),
        turno: Arc::new(Semaphore::new(1)),
        proximo: None,
        cola: Cola::nueva(tokio::time::Instant::now()),
    };
    n.reconoce()?;
    tx.manda(Evento::Conexion(if n.h.is_some() { Conexion::Conectando } else { Conexion::SinVincular { qr: None } }));
    n.manda_chats();
    if let Err(e) = n.programados(true) {
        log::error!("programados: {e}");
    }

    let mut tic = tokio::time::interval(Duration::from_millis(80));
    tic.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut limpieza = tokio::time::interval(Duration::from_secs(20));
    let fin = loop {
        let r = tokio::select! {
            o = ordenes.recv() => match o {
                None | Some(Orden::Salir) => break Fin::Salir,
                Some(Orden::Desvincular) => {
                    let r = n.cli.logout().await;
                    log::info!("desvinculado: {:?}", r.deregistration);
                    break Fin::SesionCerrada;
                }
                Some(o) => n.orden(o),
            },
            Some(e) = wrx.recv() => match n.evento(&e).await {
                Ok(Some(f)) => break f,
                Ok(None) => Ok(()),
                Err(e) => Err(e),
            },
            Some(i) = irx.recv() => n.interno(i),
            _ = tic.tick(), if n.chats_sucios || n.estados_sucios => {
                if n.chats_sucios {
                    n.manda_chats();
                }
                if n.estados_sucios { n.manda_estados() } else { Ok(()) }
            }
            _ = limpieza.tick() => n.limpia(),
            // Duerme hasta el siguiente programado, sin mirar el reloj antes.
            _ = tokio::time::sleep(Duration::from_secs(n.proximo.map_or(0, |p| (p - ahora()).max(0)) as u64)), if n.proximo.is_some() => n.programados(false),
            _ = tokio::time::sleep_until(n.cola.proxima().unwrap_or_else(tokio::time::Instant::now)), if n.cola.proxima().is_some() && *n.conectado.borrow() => n.foto_de_fondo(),
        };
        if let Err(e) = r {
            log::error!("base de datos: {e}");
            tx.manda(Evento::Aviso(format!("No se pudo guardar: {e}")));
        }
    };
    envios.abort();
    limpia_vistas(&n.vistas);
    let _ = tokio::time::timeout(Duration::from_secs(4), mango.shutdown()).await;
    Ok(fin)
}

/// Envía de a uno para que lleguen en el orden en que se escribieron, y
/// espera la conexión si se cayó. Los archivos van aparte: subir un video no
/// debe frenar los textos.
async fn manda_en_orden(cli: Arc<Client>, mut cola: mpsc::UnboundedReceiver<Envio>, mut conectado: watch::Receiver<bool>, itx: mpsc::UnboundedSender<Interno>) {
    while let Some(e) = cola.recv().await {
        if conectado.wait_for(|c| *c).await.is_err() {
            return;
        }
        if matches!(e.que, Que::Subir { .. }) {
            let (cli, itx) = (cli.clone(), itx.clone());
            tokio::spawn(async move { envia(&cli, e, &itx).await });
        } else {
            envia(&cli, e, &itx).await;
        }
    }
}

async fn envia(cli: &Arc<Client>, e: Envio, itx: &mpsc::UnboundedSender<Interno>) {
    let (chat, id) = (e.chat.clone(), e.id.clone());
    let tope = if matches!(e.que, Que::Subir { .. }) { 600 } else { 60 };
    let res = match tokio::time::timeout(Duration::from_secs(tope), envia_uno(cli, e)).await {
        Ok(r) => r,
        Err(_) => Err("WhatsApp tardó demasiado en responder".into()),
    };
    let _ = itx.send(Interno::Enviado { chat, id, res });
}

async fn envia_uno(cli: &Arc<Client>, e: Envio) -> Result<Option<Vec<u8>>, String> {
    let (mut m, crudo) = match e.que {
        Que::Listo(m) => (*m, None),
        Que::Subir { ruta, texto, como } => {
            let m = sube(cli, &ruta, &texto, como).await?;
            let crudo = m.encode_to_vec();
            (m, Some(crudo))
        }
    };
    if let Some(x) = e.cita {
        let junto = junta(m.context_info(), *x);
        m.set_context_info(junto);
    }
    let mut op = SendOptions::default().with_message_id(MessageId::new(&e.id).map_err(|e| e.to_string())?);
    if e.temporal > 0 {
        op = op.with_ephemeral_expiration(e.temporal);
    }
    cli.send(SendRequest::new(&e.destino, m).with_options(op)).await.map_err(|e| e.to_string())?;
    Ok(crudo)
}

/// Lo que ya decía el mensaje (si es reenviado, a quién nombra) más la cita.
fn junta(tenia: Option<&wa::ContextInfo>, x: wa::ContextInfo) -> wa::ContextInfo {
    let mut j = tenia.cloned().unwrap_or_default();
    if x.stanza_id.is_some() {
        (j.stanza_id, j.participant, j.quoted_message) = (x.stanza_id, x.participant, x.quoted_message);
    }
    for m in x.mentioned_jid {
        if !j.mentioned_jid.contains(&m) {
            j.mentioned_jid.push(m);
        }
    }
    j
}

fn mime_de(ruta: &Path) -> &'static str {
    let ext = ruta.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "mp4" => "video/mp4",
        "ogg" | "opus" => "audio/ogg; codecs=opus",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "txt" | "md" | "log" => "text/plain",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "apk" => "application/vnd.android.package-archive",
        _ => "application/octet-stream",
    }
}

/// Cómo se verá un archivo antes de subirlo.
fn tipo_de(ruta: &Path) -> Tipo {
    match mime_de(ruta) {
        "image/jpeg" | "image/png" => Tipo::Imagen,
        "image/gif" => Tipo::Gif,
        "video/mp4" => Tipo::Video,
        m if m.starts_with("audio/") => Tipo::Audio,
        _ => Tipo::Documento,
    }
}

/// Medidas y miniatura JPEG de una imagen.
fn miniatura(datos: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut lector = image::ImageReader::new(std::io::Cursor::new(datos)).with_guessed_format().ok()?;
    let mut lim = image::Limits::default();
    lim.max_alloc = Some(256 * 1024 * 1024);
    lector.limits(lim);
    let i = lector.decode().ok()?;
    let mut v = vec![];
    let mini = i.thumbnail(96, 96).to_rgb8();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, 60).encode_image(&mini).ok()?;
    Some((i.width(), i.height(), v))
}

/// Las capturas de pantalla vienen en PNG y pesan mucho: se mandan en JPEG de
/// buena calidad si así ocupan menos. Las que tienen transparencia, no.
fn aligera(datos: Vec<u8>) -> (Vec<u8>, bool) {
    if !datos.starts_with(b"\x89PNG") || datos.len() < 200_000 {
        return (datos, false);
    }
    let Ok(i) = image::load_from_memory(&datos) else { return (datos, false) };
    if i.color().has_alpha() && i.to_rgba8().pixels().any(|p| p.0[3] < 250) {
        return (datos, false);
    }
    let mut v = vec![];
    match image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, 92).encode_image(&i.to_rgb8()) {
        Ok(()) if v.len() < datos.len() => (v, true),
        _ => (datos, false),
    }
}

/// Un archivo de paso: se borra solo, también si el envío falla o se corta.
struct DePaso(PathBuf);

impl DePaso {
    fn mp4() -> Self {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!("idkchat-video-{}-{n}.mp4", std::process::id())))
    }
}

impl Drop for DePaso {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

async fn sube(cli: &Arc<Client>, ruta: &Path, texto: &str, como: Como) -> Result<wa::Message, String> {
    let leer = |e: std::io::Error| format!("No se pudo leer el archivo: {e}");
    let mut tipo = match como {
        Como::Archivo => tipo_de(ruta),
        Como::Voz { .. } => Tipo::Voz,
        Como::Sticker => Tipo::Sticker,
    };
    let mut mime = mime_de(ruta).to_owned();
    let nombre = ruta.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut ruta = ruta.to_owned();
    let paso = DePaso::mp4();
    if tipo == Tipo::Gif {
        if externo::gif_a_video(&ruta, &paso.0).await {
            (ruta, mime) = (paso.0.clone(), "video/mp4".into());
        } else {
            tipo = Tipo::Documento;
        }
    }
    // Si no se puede convertir, va como está: en algunos equipos sí se verá.
    if tipo == Tipo::Video && externo::video_dudoso(&ruta).await && externo::video_compatible(&ruta, &paso.0).await {
        ruta = paso.0.clone();
    }
    if tokio::fs::metadata(&ruta).await.map_err(leer)?.len() > TOPE_ARCHIVO {
        return Err("El archivo pasa de 64 MB".into());
    }
    let ficha = match tipo {
        Tipo::Video | Tipo::Gif | Tipo::Audio => externo::ficha(&ruta).await.unwrap_or_default(),
        _ => Default::default(),
    };
    let mini_video = if matches!(tipo, Tipo::Video | Tipo::Gif) { externo::miniatura_de_video(&ruta).await } else { None };
    let mut datos = tokio::fs::read(&ruta).await.map_err(leer)?;
    drop(paso);
    let mut mini = None;
    if tipo == Tipo::Imagen {
        let ligera;
        (datos, mini, ligera) = tokio::task::spawn_blocking(move || {
            let (d, l) = aligera(datos);
            let m = miniatura(&d);
            (d, m, l)
        })
        .await
        .map_err(|e| e.to_string())?;
        if ligera {
            mime = "image/jpeg".into();
        }
    }
    let sticker = (tipo == Tipo::Sticker).then(|| ficha_webp(&datos)).flatten();
    if tipo == Tipo::Sticker && sticker.is_none() {
        return Err("Ese archivo no es un sticker WebP".into());
    }
    let clase = match tipo {
        Tipo::Imagen => MediaType::Image,
        Tipo::Video => MediaType::Video,
        Tipo::Gif => MediaType::Gif,
        Tipo::Audio => MediaType::Audio,
        Tipo::Voz => MediaType::Ptt,
        Tipo::Sticker => MediaType::Sticker,
        _ => MediaType::Document,
    };
    let s = cli.upload(datos, clase, UploadOptions::default()).await.map_err(|e| format!("No se pudo subir: {e}"))?;
    let desc = (!texto.is_empty()).then(|| texto.to_owned());
    macro_rules! comun {
        ($x:ident) => {
            $x.url = Some(s.url.clone());
            $x.direct_path = Some(s.direct_path.clone());
            $x.media_key = Some(s.media_key.to_vec());
            $x.file_enc_sha256 = Some(s.file_enc_sha256.to_vec());
            $x.file_sha256 = Some(s.file_sha256.to_vec());
            $x.file_length = Some(s.file_length);
            $x.media_key_timestamp = Some(s.media_key_timestamp);
            $x.mimetype = Some(mime.clone());
        };
    }
    let mayor_que_cero = |n: u32| (n > 0).then_some(n);
    let mut m = wa::Message::default();
    match tipo {
        Tipo::Imagen => {
            let mut x = wa::message::ImageMessage::default();
            comun!(x);
            x.caption = desc;
            if let Some((a, b, j)) = mini {
                (x.width, x.height, x.jpeg_thumbnail) = (Some(a), Some(b), Some(j));
            }
            m.image_message = MessageField::some(x);
        }
        Tipo::Video | Tipo::Gif => {
            let mut x = wa::message::VideoMessage::default();
            comun!(x);
            x.caption = desc;
            x.streaming_sidecar = s.streaming_sidecar.clone();
            (x.width, x.height, x.seconds) = (mayor_que_cero(ficha.ancho), mayor_que_cero(ficha.alto), mayor_que_cero(ficha.segundos));
            x.jpeg_thumbnail = mini_video;
            x.gif_playback = (tipo == Tipo::Gif).then_some(true);
            m.video_message = MessageField::some(x);
        }
        Tipo::Audio | Tipo::Voz => {
            let mut x = wa::message::AudioMessage::default();
            comun!(x);
            x.streaming_sidecar = s.streaming_sidecar.clone();
            x.seconds = mayor_que_cero(ficha.segundos);
            if let Como::Voz { segundos, onda } = como {
                x.mimetype = Some("audio/ogg; codecs=opus".into());
                (x.ptt, x.seconds, x.waveform) = (Some(true), Some(segundos.max(1)), Some(onda));
            }
            m.audio_message = MessageField::some(x);
        }
        Tipo::Sticker => {
            let mut x = wa::message::StickerMessage::default();
            comun!(x);
            let (a, b, animado) = sticker.unwrap_or((512, 512, false));
            (x.width, x.height, x.is_animated) = (Some(a), Some(b), Some(animado));
            m.sticker_message = MessageField::some(x);
        }
        _ => {
            let mut x = wa::message::DocumentMessage::default();
            comun!(x);
            x.caption = desc;
            x.title = Some(nombre.clone());
            x.file_name = Some(nombre);
            m.document_message = MessageField::some(x);
        }
    }
    Ok(m)
}

/// Medidas de un WebP y si es animado, leyendo su cabecera.
fn ficha_webp(d: &[u8]) -> Option<(u32, u32, bool)> {
    if d.len() < 30 || &d[..4] != b"RIFF" || &d[8..12] != b"WEBP" {
        return None;
    }
    let u24 = |i: usize| u32::from(d[i]) | u32::from(d[i + 1]) << 8 | u32::from(d[i + 2]) << 16;
    match &d[12..16] {
        b"VP8X" => Some((u24(24) + 1, u24(27) + 1, d[20] & 2 != 0)),
        b"VP8 " => Some((u24(26) & 0x3fff, (u24(27) >> 8) & 0x3fff, false)),
        b"VP8L" => {
            let v = u32::from_le_bytes([d[21], d[22], d[23], d[24]]);
            Some(((v & 0x3fff) + 1, ((v >> 14) & 0x3fff) + 1, false))
        }
        _ => None,
    }
}

fn extension(mime: &str, nombre: &str) -> String {
    if let Some(e) = Path::new(nombre).extension().and_then(|e| e.to_str()).filter(|e| e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric())) {
        return e.to_ascii_lowercase();
    }
    match mime.split(';').next().unwrap_or("").trim() {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "video/mp4" => "mp4",
        "audio/ogg" => "ogg",
        "audio/mpeg" => "mp3",
        "audio/mp4" | "audio/aac" => "m4a",
        "application/pdf" => "pdf",
        _ => "bin",
    }
    .to_owned()
}

fn huella(t: &str) -> String {
    crate::huella(t.as_bytes())
}

async fn descarga(cli: Arc<Client>, crudo: Vec<u8>, destino: PathBuf) -> Result<PathBuf, String> {
    let m = protobuf_codec::message_decode(&crudo[..]).map_err(|_| "El mensaje guardado está dañado")?;
    let b = m.get_base_message();
    let d: &dyn Downloadable = if let Some(x) = b.image_message.as_option() {
        x
    } else if let Some(x) = b.video_message.as_option() {
        x
    } else if let Some(x) = b.audio_message.as_option() {
        x
    } else if let Some(x) = b.sticker_message.as_option() {
        x
    } else if let Some(x) = b.document_message.as_option() {
        x
    } else {
        return Err("Este mensaje no tiene archivo".into());
    };
    let datos = cli.download(d, DownloadLimits::new(TOPE_ARCHIVO + 1024, TOPE_ARCHIVO)).await.map_err(|e| {
        let e = e.to_string();
        if e.contains("404") || e.contains("410") || e.contains("403") { "El archivo ya no está en WhatsApp".into() } else { format!("No se pudo descargar: {e}") }
    })?;
    guarda_archivo(&destino, &datos).await?;
    Ok(destino)
}

/// Escribe completo o no escribe: un corte no deja un archivo a medias.
async fn guarda_archivo(destino: &Path, datos: &[u8]) -> Result<(), String> {
    let e = |e: std::io::Error| format!("No se pudo guardar el archivo: {e}");
    if let Some(p) = destino.parent() {
        crate::crear_privada(p).map_err(e)?;
    }
    let tmp = destino.with_extension("parte");
    tokio::fs::write(&tmp, datos).await.map_err(e)?;
    tokio::fs::rename(&tmp, destino).await.map_err(e)
}

/// Por qué no llegó una foto. `freno`: WhatsApp pidió esperar estos segundos.
struct SinFoto {
    motivo: String,
    freno: Option<u64>,
}
impl From<String> for SinFoto {
    fn from(motivo: String) -> Self {
        SinFoto { motivo, freno: None }
    }
}

/// No se sabe si tiene, ya pasó un tiempo o el archivo desapareció.
fn le_falta_foto(h: &Historial, jid: &str) -> Db<bool> {
    Ok(h.foto(jid)?.is_none_or(|(hora, a)| match a {
        Some(a) => hora < ahora() - FOTO_VIGENTE || !a.is_file(),
        None => hora < ahora() - SIN_FOTO_VIGENTE,
    }))
}

/// Prueba cada dirección conocida de la persona: unas fotos solo aparecen
/// preguntando por el teléfono y otras por su @lid. Hay quien solo la deja ver
/// a sus contactos o a quien comparte un grupo: por eso se dice cuál.
async fn trae_foto(cli: Arc<Client>, jids: Vec<Jid>, grupo: Option<Jid>, destino: PathBuf, grande: bool) -> Result<Option<PathBuf>, SinFoto> {
    let tams = if grande { [ProfilePictureType::Full, ProfilePictureType::Preview] } else { [ProfilePictureType::Preview, ProfilePictureType::Full] };
    let mut pasos = vec![];
    if let Some(g) = &grupo {
        // En los grupos la persona suele estar con su @lid.
        pasos.extend(jids.iter().rev().filter(|j| !j.is_group()).map(|j| (j, Some(g), tams[0])));
    }
    pasos.extend(jids.iter().flat_map(|j| tams.map(|t| (j, None, t))));
    let mut fallo = None;
    let mut url = None;
    for (jid, g, tam) in pasos {
        let objetivo = if jid.is_group() { ProfilePictureTarget::Group(jid) } else { ProfilePictureTarget::Contact(jid) };
        match cli.pictures().lookup(ProfilePictureRequest::new(objetivo, tam).common_gid(g).timeout(Some(Duration::from_secs(15)))).await {
            Ok(r) => {
                if let Some(p) = r.found() {
                    url = Some(p.url.clone());
                    break;
                }
            }
            Err(ContactError::Iq(IqError::ServerError { code: 429, backoff, .. })) => {
                return Err(SinFoto { motivo: "WhatsApp pidió ir más despacio".into(), freno: Some(backoff.map_or(300, u64::from)) });
            }
            // Preguntar con el grupo es un extra: si no lo acepta, sigue lo normal.
            Err(e) if g.is_some() => log::debug!("foto con grupo: {e}"),
            Err(e) => fallo = Some(e.to_string()),
        }
    }
    let Some(url) = url else { return fallo.map_or(Ok(None), |e| Err(e.into())) };
    let datos = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let agente: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into();
        agente.get(&url).call().map_err(|e| e.to_string())?.body_mut().with_config().limit(4 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    if image::guess_format(&datos).is_err() {
        return Err("lo que llegó no es una imagen".to_owned().into());
    }
    guarda_archivo(&destino, &datos).await?;
    Ok(Some(destino))
}

/// Decodifica un trozo de historial fuera del bucle. `yo`: mi JID.
fn lee_historial(x: &LazyHistorySync, yo: &str, itx: &mpsc::UnboundedSender<Interno>) {
    let a_pedido = x.peer_data_request_session_id().is_some();
    let mut s = x.stream();
    let mut l = Lote { a_pedido, ..Default::default() };
    let mut c = wa::Conversation::default();
    loop {
        match s.next_conversation_into(&mut c) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                log::warn!("historial: trozo dañado: {e}");
                break;
            }
        }
        if !chat_admitido(&c.id) {
            continue;
        }
        if let Some(pn) = c.pn_jid.clone().filter(|_| c.id.ends_with("@lid")) {
            l.alias.push((c.id.clone(), pn));
        } else if let Some(lid) = c.lid_jid.clone() {
            l.alias.push((lid, c.id.clone()));
        }
        if let Some(n) = c.name.clone().or_else(|| c.display_name.clone()) {
            let origen = if c.id.ends_with("@g.us") { Origen::Guardado } else { Origen::Historial };
            l.nombres.push((c.id.clone(), n, origen));
        }
        let mut hora = c.conversation_timestamp.or(c.last_msg_timestamp).unwrap_or(0) as i64;
        for m in &c.messages {
            let Some(w) = m.message.as_option() else { continue };
            hora = hora.max(w.message_timestamp.unwrap_or(0) as i64);
            un_viejo(&mut l, &c.id, w, yo);
        }
        l.chats.push(ChatViejo {
            jid: c.id.clone(),
            hora,
            sin_leer: c.unread_count.unwrap_or(0),
            fijado: c.pinned.unwrap_or(0) > 0,
            archivado: c.archived == Some(true),
            marcado: c.marked_as_unread == Some(true),
            silencio: Silencio::de_whatsapp(c.mute_end_time.unwrap_or(0) as i64),
            temporal: c.ephemeral_expiration.unwrap_or(0),
        });
        // Trozos pequeños: la ventana sigue respondiendo mientras se guardan.
        if l.mensajes.len() >= 400 {
            let _ = itx.send(Interno::Lote(Box::new(std::mem::replace(&mut l, Lote { a_pedido, ..Default::default() }))));
        }
    }
    match s.remainder() {
        Ok(r) => {
            for w in &r.status_v3_messages {
                un_viejo(&mut l, ESTADOS, w, yo);
            }
            for p in &r.pushnames {
                if let (Some(j), Some(n)) = (&p.id, &p.pushname)
                    && n != "-"
                {
                    l.nombres.push((j.clone(), n.clone(), Origen::Perfil));
                }
            }
            for p in &r.phone_number_to_lid_mappings {
                if let (Some(pn), Some(lid)) = (&p.pn_jid, &p.lid_jid) {
                    l.alias.push((lid.clone(), pn.clone()));
                }
            }
        }
        Err(e) => log::warn!("historial: final dañado: {e}"),
    }
    l.avance = Some(x.progress().unwrap_or(100));
    let _ = itx.send(Interno::Lote(Box::new(l)));
}

fn un_viejo(l: &mut Lote, chat: &str, w: &wa::WebMessageInfo, yo: &str) {
    let (Some(k), Some(m)) = (w.key.as_option(), w.message.as_option()) else { return };
    let Some(id) = k.id.clone().filter(|i| !i.is_empty()) else { return };
    let mio = k.from_me == Some(true);
    let autor = if mio { yo.to_owned() } else { w.participant.clone().or_else(|| k.participant.clone()).unwrap_or_else(|| chat.to_owned()) };
    let hora = w.message_timestamp.unwrap_or(0) as i64;
    if hora <= 0 {
        return;
    }
    if let Some(n) = w.push_name.clone().filter(|_| !mio) {
        l.nombres.push((autor.clone(), n, Origen::Perfil));
    }
    let Decodificado::Contenido(mut c) = decodifica(m) else { return };
    if c.expira > 0 && hora + i64::from(c.expira) <= ahora() {
        return;
    }
    c.expira = c.expira.max(w.ephemeral_duration.unwrap_or(0));
    if chat == ESTADOS {
        // Sin saber de quién es no se puede enseñar.
        if hora + DURA_ESTADO <= ahora() || autor == ESTADOS {
            return;
        }
        c.expira = DURA_ESTADO as u32;
    }
    match &c.extra {
        // Lo del historial ya se pudo abrir en el teléfono: aquí no se abre.
        Extra::UnaVez { .. } => c.reserva.clear(),
        Extra::Encuesta(_) if c.reserva.is_empty() => c.reserva = w.message_secret.clone().filter(|s| s.len() == 32).unwrap_or_default(),
        _ => {}
    }
    for v in &w.poll_updates {
        let (Some(k), Some(x)) = (v.poll_update_message_key.as_option(), v.vote.as_option()) else { continue };
        let quien = if k.from_me == Some(true) { yo.to_owned() } else { k.participant.clone().unwrap_or_else(|| chat.to_owned()) };
        l.votos.push((chat.to_owned(), id.clone(), quien, x.selected_options.clone(), v.sender_timestamp_ms.unwrap_or(0)));
    }
    use wa::web_message_info::Status;
    let entrega = match w.status {
        Some(Status::ERROR) => Entrega::Fallo,
        Some(Status::DELIVERY_ACK) => Entrega::Entregado,
        Some(Status::READ | Status::PLAYED) => Entrega::Leido,
        _ => Entrega::Enviado,
    };
    for r in &w.reactions {
        let (Some(k), Some(e)) = (r.key.as_option(), r.text.clone().filter(|t| !t.is_empty())) else { continue };
        let quien = if k.from_me == Some(true) { yo.to_owned() } else { k.participant.clone().unwrap_or_else(|| chat.to_owned()) };
        l.reacciones.push((chat.to_owned(), id.clone(), quien, e));
    }
    l.mensajes.push(Nuevo { chat: chat.to_owned(), id, autor, mio, hora, entrega, contenido: *c });
}

struct Nucleo {
    tx: Emisor,
    itx: mpsc::UnboundedSender<Interno>,
    etx: mpsc::UnboundedSender<Envio>,
    cli: Arc<Client>,
    conectado: watch::Sender<bool>,
    carpeta: PathBuf,
    /// Donde vive, mientras se ve, lo de una sola vista.
    vistas: PathBuf,
    h: Option<Historial>,
    /// Mi JID, sin dispositivo.
    yo: String,
    abierto: String,
    foco: bool,
    /// Mientras un código siga vigente, que se acaben los QR no reinicia.
    codigo_hasta: Option<tokio::time::Instant>,
    chats_sucios: bool,
    estados_sucios: bool,
    contactos_sucios: bool,
    bajadas: Arc<Semaphore>,
    fotos: Arc<Semaphore>,
    en_curso: HashSet<String>,
    /// Las fotos de tarjetas que se están bajando, y qué mensajes las esperan.
    hojas: HashMap<String, Vec<(String, String)>>,
    /// Se borró algo: quizá sobra alguna de esas fotos.
    hojas_sucias: bool,
    por_leer: VecDeque<String>,
    /// Identidades que están a la vista y de las que no se sabe nada, con el
    /// chat donde salieron.
    sin_nombre: RefCell<HashMap<String, String>>,
    /// Personas y grupos por los que ya se preguntó: una vez basta.
    preguntados: RefCell<HashSet<String>>,
    /// Las consultas por nombres van de a una y con pausa.
    turno: Arc<Semaphore>,
    /// Cuándo volver a mirar los mensajes programados.
    proximo: Option<i64>,
    /// Las fotos de perfil que faltan.
    cola: Cola,
}

/// Lo que se espera antes de preguntarle a WhatsApp por la gente de un grupo.
const PAUSA_NOMBRES: Duration = Duration::from_secs(3);

type Db<T = ()> = rusqlite::Result<T>;

impl Nucleo {
    /// Si ya hay cuenta, abre su historial. Cada cuenta tiene el suyo.
    fn reconoce(&mut self) -> Result<(), String> {
        if self.h.is_some() {
            return Ok(());
        }
        let Some(pn) = self.cli.pn() else { return Ok(()) };
        self.yo = pn.to_non_ad_string();
        let ruta = self.carpeta.join(format!("historial-{}.db", huella(&self.yo)));
        let e = |e: rusqlite::Error| format!("No se pudo abrir el historial: {e}");
        let mut h = Historial::abrir(&ruta).map_err(e)?;
        h.yo = self.yo.clone();
        // Cada cuenta las suyas: al limpiar no se tocan las de otra.
        h.hojas = self.carpeta.join("medios").join(format!("tarjetas-{}", huella(&self.yo)));
        h.pendientes_a_fallo().map_err(e)?;
        if let Some(lid) = self.cli.lid() {
            h.une(&lid.to_non_ad_string(), &self.yo).map_err(e)?;
        }
        self.importa(&mut h);
        self.h = Some(h);
        let _ = self.manda_contactos();
        self.tx.manda(Evento::Yo { jid: self.yo.clone(), nombre: self.cli.push_name() });
        Ok(())
    }

    /// Trae, una sola vez, lo que guardó el IDKChat de Electron.
    fn importa(&self, h: &mut Historial) {
        if h.ajuste("importado").ok().flatten().is_some() {
            return;
        }
        let vieja = std::env::var_os("IDKCHAT_DATA_DIR").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|c| PathBuf::from(c).join(".local/share/idkchat"))).unwrap_or_default().join(format!("history-{}.db", huella(&self.yo)));
        if !vieja.is_file() {
            return;
        }
        match h.importa(&vieja) {
            Ok(n) => {
                let _ = h.pon_ajuste("importado", &n.to_string());
                if let Err(e) = h.importa_stickers(&vieja, &self.carpeta.join("stickers")) {
                    log::warn!("stickers anteriores: {e}");
                }
                if n > 0 {
                    self.tx.manda(Evento::Aviso(format!("Se trajeron {n} mensajes de tu IDKChat anterior")));
                }
            }
            Err(e) => self.tx.manda(Evento::Aviso(format!("No se pudo leer el historial anterior: {e}"))),
        }
    }

    fn manda_estados(&mut self) -> Db {
        self.estados_sucios = false;
        let Some(h) = &self.h else { return Ok(()) };
        let v = h.estados(ahora())?;
        self.manda_nombres(&v)?;
        self.tx.manda(Evento::Estados(v));
        Ok(())
    }

    /// Un estado que llega, o que su autor borra.
    fn recibe_estado(&mut self, m: &InboundMessage) -> Db {
        let Some(h) = &self.h else { return Ok(()) };
        let s = &m.info.source;
        let autor = if s.is_from_me { self.yo.clone() } else { s.sender.to_non_ad_string() };
        if !s.is_from_me {
            if let Some(a) = &s.sender_alt {
                let a = a.to_non_ad_string();
                self.chats_sucios |= h.une(&autor, &a)? | h.une(&a, &autor)?;
            }
            h.nombra(&autor, &m.info.push_name, Origen::Perfil)?;
        }
        match decodifica(&m.message) {
            Decodificado::Contenido(mut c) => {
                let hora = m.info.timestamp.as_secs();
                if hora + DURA_ESTADO <= ahora() {
                    return Ok(());
                }
                c.expira = DURA_ESTADO as u32;
                h.guarda(&Nuevo { chat: ESTADOS.into(), id: m.info.id.to_string(), autor, mio: s.is_from_me, hora, entrega: Entrega::Enviado, contenido: *c })?;
            }
            Decodificado::Elimina { id } => {
                // Cada quien borra solo los suyos.
                let suyo = match h.mensaje(ESTADOS, &id)? {
                    Some(x) => h.canonico(&x.autor)? == h.canonico(&autor)?,
                    None => false,
                };
                if !suyo {
                    return Ok(());
                }
                borra_medio(&self.carpeta, h.elimina(ESTADOS, &id)?);
                self.hojas_sucias = true;
            }
            _ => return Ok(()),
        }
        self.estados_sucios = true;
        Ok(())
    }

    fn estado_visto(&mut self, id: String) -> Db {
        let Some(h) = &self.h else { return Ok(()) };
        let Some(autor) = h.ve_estado(&id)? else { return Ok(()) };
        self.estados_sucios = true;
        if !*self.conectado.borrow() {
            return Ok(());
        }
        let (Ok(j), Ok(autor)) = (ESTADOS.parse::<Jid>(), autor.parse::<Jid>()) else { return Ok(()) };
        let cli = self.cli.clone();
        tokio::spawn(async move {
            if let Err(e) = cli.mark_as_read(&j, Some(&autor), &[&id]).await {
                log::warn!("estado visto: {e}");
            }
        });
        Ok(())
    }

    fn manda_chats(&mut self) {
        self.chats_sucios = false;
        if let Some(h) = &self.h {
            match h.chats() {
                Ok(c) => {
                    // Los resúmenes también nombran gente.
                    let v = c.iter().flat_map(|c| c.nombra.iter().map(|n| (n.jid.clone(), c.jid.clone()))).collect();
                    if let Err(e) = self.dice_nombres(v) {
                        log::error!("nombres: {e}");
                    }
                    self.tx.manda(Evento::Chats(c));
                }
                Err(e) => log::error!("chats: {e}"),
            }
        }
    }

    fn manda_mensaje(&mut self, chat: &str, id: &str) -> Db {
        self.chats_sucios = true;
        if let Some(m) = self.h.as_ref().map(|h| h.mensaje(chat, id)).transpose()?.flatten() {
            self.tx.manda(Evento::Mensaje(Box::new(m)));
        }
        Ok(())
    }

    // ── Órdenes de la ventana ────────────────────────────────────────────
    fn orden(&mut self, o: Orden) -> Db {
        if let Orden::PedirCodigo(numero) = &o {
            self.pide_codigo(numero);
            return Ok(());
        }
        if let Orden::Foco(si) = o {
            self.foco = si;
            if *self.conectado.borrow() {
                self.presencia(si);
            }
            return Ok(());
        }
        let Some(h) = &self.h else { return Ok(()) };
        match o {
            Orden::Chats => self.chats_sucios = true,
            Orden::Estados => self.estados_sucios = true,
            Orden::EstadoVisto { id } => self.estado_visto(id)?,
            Orden::Abrir { chat } => {
                let v = h.pagina(&chat, None, PAGINA)?;
                self.manda_nombres(&v)?;
                self.tx.manda(Evento::Pagina { chat: chat.clone(), hay_mas: v.len() == PAGINA, mensajes: v, anteriores: false });
                self.abierto = chat.clone();
                self.busca_fotos(&chat)?;
            }
            Orden::Anteriores { chat, antes_de } => {
                let v = h.pagina(&chat, Some((antes_de.0, &antes_de.1)), PAGINA)?;
                self.manda_nombres(&v)?;
                self.tx.manda(Evento::Pagina { chat, hay_mas: v.len() == PAGINA, mensajes: v, anteriores: true });
            }
            Orden::AbrirEn { chat, id } => match h.alrededor(&chat, &id)? {
                Some((v, hay_antes, hay_despues)) => {
                    self.manda_nombres(&v)?;
                    self.tx.manda(Evento::PaginaEn { chat: chat.clone(), id, mensajes: v, hay_antes, hay_despues });
                    self.abierto = chat;
                }
                None => self.tx.manda(Evento::Aviso("Ese mensaje no está guardado aquí".into())),
            },
            Orden::Siguientes { chat, despues_de } => {
                let v = h.siguientes(&chat, (despues_de.0, &despues_de.1), PAGINA)?;
                self.manda_nombres(&v)?;
                self.tx.manda(Evento::Despues { chat, hay_mas: v.len() == PAGINA, mensajes: v });
            }
            Orden::Buscar { texto, chat } => {
                let v = h.busca(&texto, chat.as_deref())?;
                self.manda_nombres(&v)?;
                self.tx.manda(Evento::Resultados { texto, chat, mensajes: v });
            }
            Orden::Miembros { chat } => self.pide_grupo(chat, false)?,
            Orden::Grupo { chat } => self.pide_grupo(chat, true)?,
            Orden::CambiaGrupo { chat, cambio } => self.cambia_grupo(chat, cambio)?,
            Orden::CreaGrupo { nombre, gente } => self.crea_grupo(nombre, gente),
            Orden::ChatDe { jid } => self.tx.manda(Evento::ChatListo { jid: h.canonico(&jid)? }),
            Orden::NuevoChat { numero } => self.chat_nuevo(&numero),
            Orden::Stickers => self.tx.manda(Evento::Stickers(h.stickers()?)),
            Orden::QuitarSticker { ruta } => {
                h.quita_sticker(&ruta)?;
                if ruta.starts_with(self.carpeta.join("stickers")) {
                    let _ = std::fs::remove_file(&ruta);
                }
                self.tx.manda(Evento::Stickers(h.stickers()?));
            }
            Orden::GuardarSticker { chat, id } => {
                if let Some(a) = h.mensaje(&chat, &id)?.filter(|m| m.tipo == Tipo::Sticker).and_then(|m| m.archivo) {
                    let dir = self.carpeta.join("stickers");
                    let copia = std::fs::read(&a).and_then(|d| {
                        crate::crear_privada(&dir)?;
                        let r = dir.join(format!("{}.webp", crate::huella(&d)));
                        std::fs::write(&r, d).map(|_| r)
                    });
                    match copia {
                        Ok(r) => {
                            h.usa_sticker(&r, ahora())?;
                            self.tx.manda(Evento::Stickers(h.stickers()?));
                            self.tx.manda(Evento::Aviso("Sticker guardado".into()));
                        }
                        Err(e) => self.tx.manda(Evento::Aviso(format!("No se pudo guardar el sticker: {e}"))),
                    }
                }
            }
            Orden::PedirAlTelefono { chat } => self.pide_historial(&chat)?,
            Orden::Texto { chat, texto, cita, menciones } => {
                let texto = texto.trim().to_owned();
                if texto.is_empty() {
                    return Ok(());
                }
                let c = crate::decodifica::Contenido { tipo: Tipo::Texto, texto: texto.clone(), nombra: Some(menciones.clone()), ..Default::default() };
                self.nuevo_envio(chat, c, None, Que::Listo(Box::new(con_menciones(texto, menciones))), cita)?;
            }
            Orden::Archivo { chat, ruta, texto, cita, menciones } => {
                let peso = std::fs::metadata(&ruta).map(|m| m.len()).unwrap_or(0);
                if peso == 0 || peso > TOPE_ARCHIVO {
                    self.tx.manda(Evento::Aviso(if peso == 0 { "Ese archivo está vacío o no se puede leer".into() } else { "El archivo pasa de 64 MB".into() }));
                    return Ok(());
                }
                let medidas = image::image_dimensions(&ruta).unwrap_or((0, 0));
                let c = crate::decodifica::Contenido {
                    tipo: tipo_de(&ruta),
                    texto: texto.trim().to_owned(),
                    medio: Some(Medio {
                        mime: mime_de(&ruta).into(),
                        nombre: ruta.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        ancho: medidas.0,
                        alto: medidas.1,
                        bytes: peso,
                        ..Default::default()
                    }),
                    nombra: Some(menciones),
                    ..Default::default()
                };
                self.nuevo_envio(chat, c, Some(ruta.clone()), Que::Subir { ruta, texto: texto.trim().to_owned(), como: Como::Archivo }, cita)?;
            }
            Orden::Voz { chat, ruta, segundos, onda, cita } => {
                let medio = Medio { mime: "audio/ogg; codecs=opus".into(), segundos, onda: onda.clone(), bytes: std::fs::metadata(&ruta).map(|m| m.len()).unwrap_or(0), ..Default::default() };
                let c = crate::decodifica::Contenido { tipo: Tipo::Voz, medio: Some(medio), ..Default::default() };
                self.nuevo_envio(chat, c, Some(ruta.clone()), Que::Subir { ruta, texto: String::new(), como: Como::Voz { segundos, onda } }, cita)?;
            }
            Orden::Sticker { chat, ruta, cita } => {
                h.usa_sticker(&ruta, ahora())?;
                let animado = std::fs::read(&ruta).ok().and_then(|d| ficha_webp(&d)).is_some_and(|f| f.2);
                let c = crate::decodifica::Contenido { tipo: Tipo::Sticker, medio: Some(Medio { mime: "image/webp".into(), animado, ..Default::default() }), ..Default::default() };
                self.nuevo_envio(chat, c, Some(ruta.clone()), Que::Subir { ruta, texto: String::new(), como: Como::Sticker }, cita)?;
            }
            Orden::Editar { chat, id, texto, menciones } => self.edita(chat, id, texto, menciones)?,
            Orden::Reenviar { chat, id, a } => self.reenvia(&chat, &id, a)?,
            Orden::Reintentar { chat, id } => self.reintenta(&chat, &id)?,
            Orden::Reaccionar { chat, id, emoji } => self.reacciona(chat, id, emoji)?,
            Orden::EliminarParaTodos { chat, id } => self.elimina(chat, id)?,
            Orden::Descargar { chat, id } => self.baja(chat, id)?,
            Orden::Foto { jid } => self.pide_foto(jid, false)?,
            Orden::FotoGrande { jid } => self.pide_foto(jid, true)?,
            Orden::Leido { chat } => self.leido(chat)?,
            Orden::Chat { chat, cambio } => self.cambia(chat, cambio)?,
            Orden::Destacar { chat, id, si } => {
                if h.destaca(&chat, &id, si)? {
                    self.manda_mensaje(&chat, &id)?;
                }
            }
            Orden::Destacados => {
                let v = h.destacados()?;
                self.manda_nombres(&v)?;
                self.tx.manda(Evento::Destacados(v));
            }
            Orden::Transcrito { chat, id, texto } => {
                if h.pon_transcrito(&chat, &id, &texto)? {
                    self.manda_mensaje(&chat, &id)?;
                }
            }
            Orden::Programar { chat, texto, cita, menciones, hora } => {
                h.programa(&Programado { chat, texto, cita, menciones, hora, ..Default::default() })?;
                self.programados(true)?;
            }
            Orden::Programado { n, que } => {
                match que {
                    ConProgramado::Cancela => drop(h.saca_programado(n)?),
                    ConProgramado::Mueve(hora) => drop(h.mueve_programado(n, hora)?),
                    ConProgramado::EnviaYa => {
                        if let Some(p) = h.programados()?.into_iter().find(|p| p.n == n) {
                            self.sale(p)?;
                        }
                    }
                }
                self.programados(true)?;
            }
            Orden::Programados => self.programados(true)?,
            Orden::Fondo { chat, fondo } => self.chats_sucios |= h.pon_fondo(&chat, fondo.as_deref())?,
            Orden::Interes { chat, interes } => self.chats_sucios |= h.pon_interes(&chat, interes)?,
            Orden::FotoHoja { chat, id, hoja } => self.baja_hoja(chat, id, hoja)?,
            Orden::Entrar { chat, id, boton } => self.entra(chat, id, boton)?,
            Orden::Pulsar { chat, id, hoja, boton, fila } => self.pulsa(chat, id, hoja, boton, fila)?,
            Orden::Votar { chat, id, opciones } => self.vota(chat, id, opciones)?,
            Orden::Html { chat, id } => {
                if let Some(html) = h.reserva(&chat, &id)?.and_then(|b| String::from_utf8(b).ok())
                    && matches!(h.mensaje(&chat, &id)?.map(|m| m.extra), Some(Extra::Html))
                {
                    self.tx.manda(Evento::Html { chat, id, html });
                }
            }
            Orden::AbrirUnaVez { chat, id } => self.abre_una_vez(chat, id)?,
            Orden::Escribiendo { chat, si } => {
                if let (true, Some(j)) = (*self.conectado.borrow(), self.destino(&chat)?) {
                    let cli = self.cli.clone();
                    tokio::spawn(async move {
                        let c = cli.chatstate();
                        let _ = if si { c.send_composing(&j).await } else { c.send_paused(&j).await };
                    });
                }
            }
            Orden::PedirCodigo(_) | Orden::Foco(_) | Orden::Desvincular | Orden::Salir => {}
        }
        Ok(())
    }

    fn pide_codigo(&mut self, numero: &str) {
        let numero: String = numero.chars().filter(char::is_ascii_digit).collect();
        if !(8..=15).contains(&numero.len()) {
            self.tx.manda(Evento::Aviso("Escribe el número con el código de país, por ejemplo 57 300 123 4567".into()));
            return;
        }
        self.codigo_hasta = Some(tokio::time::Instant::now() + Duration::from_secs(180));
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            // El código llega por el evento PairingCode.
            if let Err(e) = cli.pair_with_code(PairCodeOptions { phone_number: numero, ..Default::default() }).await {
                let _ = itx.send(Interno::Aviso(format!("No se pudo pedir el código: {e}")));
            }
        });
    }

    fn presencia(&self, si: bool) {
        let cli = self.cli.clone();
        tokio::spawn(async move {
            let p = cli.presence();
            let _ = if si { p.set_available().await } else { p.set_unavailable().await };
        });
    }

    /// La dirección real de un chat, para enviar.
    fn destino(&self, chat: &str) -> Db<Option<Jid>> {
        let Some(h) = &self.h else { return Ok(None) };
        Ok(h.envio(chat)?.parse().ok())
    }

    fn cita(&self, chat: &str, id: Option<String>) -> Db<Option<(Cita, wa::ContextInfo)>> {
        let (Some(id), Some(h)) = (id, &self.h) else { return Ok(None) };
        let Some(m) = h.mensaje(chat, &id)?.filter(|m| m.tipo != Tipo::Eliminado) else { return Ok(None) };
        // La cita lleva solo un texto de referencia: nunca las claves de un
        // archivo ni el contenido de algo temporal.
        let previa = match (m.caduca > 0, m.texto.is_empty()) {
            (true, _) => "Mensaje temporal".to_owned(),
            (_, true) => m.tipo.resumen().to_owned(),
            _ => recorta(&m.texto, 1000),
        };
        let nombra: Vec<String> = if m.caduca > 0 { vec![] } else { m.nombra.iter().map(Nombrado::escrito).collect() };
        let mut x = wa::ContextInfo::default();
        x.stanza_id = Some(id.clone());
        x.participant = Some(m.autor.clone());
        x.quoted_message = MessageField::some(con_menciones(previa.clone(), nombra.clone()));
        Ok(Some((Cita { id, autor: m.autor, texto: recorta(&previa, 280), dichos: Some(nombra), ..Default::default() }, x)))
    }

    fn nuevo_envio(&mut self, chat: String, mut c: crate::decodifica::Contenido, archivo: Option<PathBuf>, que: Que, cita: Option<String>) -> Db {
        let Some(destino) = self.destino(&chat)? else { return Ok(()) };
        let cita = self.cita(&chat, cita)?;
        let id = self.cli.generate_message_id().as_str().to_owned();
        let h = self.h.as_ref().expect("solo se llama con historial");
        let temporal = h.temporal(&chat)?;
        c.expira = temporal;
        c.cita = cita.as_ref().map(|c| c.0.clone());
        // Lo que nombra el texto va en el mismo sitio que la cita.
        let nombra = c.nombra.clone().unwrap_or_default();
        h.guarda(&Nuevo { chat: chat.clone(), id: id.clone(), autor: self.yo.clone(), mio: true, hora: ahora(), entrega: Entrega::Pendiente, contenido: c })?;
        if let Some(a) = &archivo {
            h.pon_archivo(&chat, &id, a)?;
        }
        self.manda_mensaje(&chat, &id)?;
        let _ = self.etx.send(Envio { chat, id, destino, que, cita: con_quien(cita.map(|c| c.1), nombra), temporal });
        Ok(())
    }

    fn reintenta(&mut self, chat: &str, id: &str) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(m) = h.mensaje(chat, id)? else { return Ok(()) };
        let que = if let Some(x) = h.crudo(chat, id)?.and_then(|c| protobuf_codec::message_decode(&c[..]).ok()) {
            Que::Listo(Box::new(x))
        } else if m.tipo == Tipo::Texto {
            Que::Listo(Box::new(wa::Message::text(m.texto.clone())))
        } else if let Some(ruta) = m.archivo.clone() {
            let como = match m.tipo {
                Tipo::Voz => {
                    let x = m.medio.clone().unwrap_or_default();
                    Como::Voz { segundos: x.segundos, onda: x.onda }
                }
                Tipo::Sticker => Como::Sticker,
                _ => Como::Archivo,
            };
            Que::Subir { ruta, texto: m.texto.clone(), como }
        } else {
            return Ok(());
        };
        if !h.a_pendiente(chat, id)? {
            return Ok(());
        }
        let temporal = h.temporal(chat)?;
        let nombra = m.nombra.iter().map(Nombrado::escrito).collect();
        let cita = con_quien(self.cita(chat, m.cita.map(|c| c.id))?.map(|c| c.1), nombra);
        if let Some(destino) = self.destino(chat)? {
            // El mismo identificador: si el primero sí había llegado, WhatsApp
            // lo reconoce y no sale repetido.
            let _ = self.etx.send(Envio { chat: chat.into(), id: id.into(), destino, que, cita, temporal });
        }
        self.manda_mensaje(chat, id)
    }

    fn reacciona(&mut self, chat: String, id: String, emoji: String) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(m) = h.mensaje(&chat, &id)? else { return Ok(()) };
        let (Some(j), Ok(autor)) = (self.destino(&chat)?, m.autor.parse::<Jid>()) else { return Ok(()) };
        if !*self.conectado.borrow() {
            self.tx.manda(Evento::Aviso("Sin conexión: la reacción no se envió".into()));
            return Ok(());
        }
        h.reacciona(&chat, &id, &self.yo, &emoji)?;
        let (cli, itx, c, i) = (self.cli.clone(), self.itx.clone(), chat.clone(), id.clone());
        tokio::spawn(async move {
            let r = async {
                let r = MessageRef::new(&j, MessageId::new(&i).map_err(|e| e.to_string())?, (!m.mio).then_some(&autor), m.mio).map_err(|e| e.to_string())?;
                cli.send_reaction(&r, &emoji).await.map_err(|e| e.to_string())
            }
            .await;
            if let Err(e) = r {
                log::warn!("reacción: {e}");
                let _ = itx.send(Interno::ReaccionFallida { chat: c, id: i });
            }
        });
        self.manda_mensaje(&chat, &id)
    }

    /// Contesta a un botón. Qué dice y qué manda sale del mensaje guardado,
    /// no de la ventana.
    fn pulsa(&mut self, chat: String, id: String, hoja: usize, boton: usize, fila: Option<(usize, usize)>) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(Extra::Botones(b)) = h.mensaje(&chat, &id)?.filter(|m| !m.mio).map(|m| m.extra) else { return Ok(()) };
        let Some(x) = b.hojas.get(hoja).and_then(|j| j.botones.get(boton)) else { return Ok(()) };
        let (texto, m) = match (&x.hace, fila) {
            (Hace::Responde(que), None) => (x.texto.clone(), contesta(b.clase, que, &x.texto, boton, (b.hojas.len() > 1).then_some(hoja))),
            (Hace::Lista(s), Some((i, j))) => {
                let Some(f) = s.get(i).and_then(|s| s.filas.get(j)) else { return Ok(()) };
                (f.titulo.clone(), contesta_lista(b.clase, f))
            }
            _ => return Ok(()),
        };
        // El protobuf se guarda para reintentar con el mismo botón.
        let c = crate::decodifica::Contenido { texto, crudo: m.encode_to_vec(), ..Default::default() };
        self.nuevo_envio(chat, c, None, Que::Listo(Box::new(m)), Some(id))
    }

    fn vota(&mut self, chat: String, id: String, opciones: Vec<usize>) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(m) = h.mensaje(&chat, &id)? else { return Ok(()) };
        let Extra::Encuesta(e) = &m.extra else { return Ok(()) };
        let mal = if !e.vale(&opciones) {
            Some("Esta encuesta no admite tantas opciones")
        } else if e.cierra > 0 && e.cierra <= ahora() {
            Some("La encuesta ya se cerró")
        } else if !*self.conectado.borrow() {
            Some("Sin conexión: el voto no se envió")
        } else {
            None
        };
        if let Some(t) = mal {
            self.tx.manda(Evento::Aviso(t.into()));
            return Ok(());
        }
        let (Some(secreto), Some(j), Ok(creador)) = (h.reserva(&chat, &id)?, self.destino(&chat)?, m.autor.parse::<Jid>()) else {
            self.tx.manda(Evento::Aviso("Esta encuesta llegó sin lo necesario para votar. Vota en el teléfono.".into()));
            return Ok(());
        };
        let nombres: Vec<String> = opciones.iter().map(|o| e.opciones[*o].clone()).collect();
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            let r = tokio::time::timeout(Duration::from_secs(60), cli.polls().vote_raw(j, &id, &creador, &secreto, &nombres)).await;
            let _ = itx.send(match r {
                Ok(Ok(_)) => Interno::Votado { chat, id, opciones },
                Ok(Err(e)) => Interno::Aviso(format!("El voto no se envió: {e}")),
                Err(_) => Interno::Aviso("El voto no se envió: WhatsApp tardó demasiado".into()),
            });
        });
        Ok(())
    }

    /// Lo baja a una carpeta que se vacía sola, le avisa a quien lo mandó y
    /// solo entonces lo enseña.
    fn abre_una_vez(&mut self, chat: String, id: String) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(m) = h.mensaje(&chat, &id)? else { return Ok(()) };
        let Extra::UnaVez { que, estado: UnaVez::Aqui } = m.extra else { return Ok(()) };
        let (Some(crudo), Some(j)) = (h.por_abrir(&chat, &id), self.destino(&chat)?) else { return Ok(()) };
        if !*self.conectado.borrow() {
            self.tx.manda(Evento::Aviso("Sin conexión: todavía no se puede abrir".into()));
            return Ok(());
        }
        if !self.en_curso.insert(format!("{chat}|{id}")) {
            return Ok(());
        }
        let ext = match que {
            Tipo::Video | Tipo::Gif => "mp4",
            Tipo::Voz | Tipo::Audio => "ogg",
            _ => "jpg",
        };
        let destino = self.vistas.join(format!("{}.{ext}", huella(&format!("{chat}|{id}"))));
        let autor: Option<Jid> = m.autor.parse().ok().filter(|_| j.is_group());
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            let baja = async {
                let r = descarga(cli.clone(), crudo, destino.clone()).await?;
                cli.mark_as_played(&j, autor.as_ref(), &[&id]).await.map_err(|e| format!("No se pudo avisar a quien lo mandó: {e}"))?;
                Ok(r)
            };
            let res = tokio::time::timeout(Duration::from_secs(300), baja).await.unwrap_or_else(|_| Err("La descarga tardó demasiado".into()));
            if res.is_err() {
                let _ = std::fs::remove_file(&destino);
            }
            let _ = itx.send(Interno::UnaVez { chat, id, res });
        });
        Ok(())
    }

    fn elimina(&mut self, chat: String, id: String) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(m) = h.mensaje(&chat, &id)?.filter(|m| m.mio) else { return Ok(()) };
        if m.entrega <= Entrega::Pendiente {
            // Nunca salió: basta con quitarlo de aquí.
            if m.entrega == Entrega::Fallo {
                h.quita(&chat, &id)?;
                self.chats_sucios = true;
                self.tx.manda(Evento::Quitado { chat, id });
            }
            return Ok(());
        }
        let Some(j) = self.destino(&chat)? else { return Ok(()) };
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            let r = async {
                let r = MessageRef::new(&j, MessageId::new(&id).map_err(|e| e.to_string())?, None, true).map_err(|e| e.to_string())?;
                cli.revoke_message(&r).await.map_err(|e| e.to_string())
            }
            .await;
            let _ = match r {
                Ok(_) => itx.send(Interno::Borrado { chat, id }),
                Err(e) => itx.send(Interno::Aviso(format!("No se pudo eliminar: {e}"))),
            };
        });
        Ok(())
    }

    fn baja(&mut self, chat: String, id: String) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(m) = h.mensaje(&chat, &id)? else { return Ok(()) };
        if let Some(a) = m.archivo.filter(|a| a.is_file()) {
            self.tx.manda(Evento::Descargado { chat, id, archivo: a });
            return Ok(());
        }
        let fallo = |t: &str| Evento::DescargaFallida { chat: chat.clone(), id: id.clone(), motivo: t.into() };
        let Some(crudo) = h.crudo(&chat, &id)? else {
            self.tx.manda(fallo("No se guardó cómo descargarlo"));
            return Ok(());
        };
        if !*self.conectado.borrow() {
            self.tx.manda(fallo("Sin conexión"));
            return Ok(());
        }
        if !self.en_curso.insert(format!("{chat}|{id}")) {
            return Ok(());
        }
        let medio = m.medio.unwrap_or_default();
        let destino = self.carpeta.join("medios").join(huella(&chat)).join(format!("{}.{}", huella(&id), extension(&medio.mime, &medio.nombre)));
        let (cli, itx, turno) = (self.cli.clone(), self.itx.clone(), self.bajadas.clone());
        tokio::spawn(async move {
            let _t = turno.acquire().await;
            let res = tokio::time::timeout(Duration::from_secs(300), descarga(cli, crudo, destino)).await.unwrap_or_else(|_| Err("La descarga tardó demasiado".into()));
            let _ = itx.send(Interno::Descargado { chat, id, res });
        });
        Ok(())
    }

    /// La foto completa de una tarjeta. Si no se puede, queda la miniatura.
    fn baja_hoja(&mut self, chat: String, id: String, hoja: usize) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(m) = h.mensaje(&chat, &id)? else { return Ok(()) };
        let Extra::Botones(b) = &m.extra else { return Ok(()) };
        let Some(j) = b.hojas.get(hoja).filter(|j| !j.clave.is_empty()) else { return Ok(()) };
        if j.archivo.is_some() {
            self.tx.manda(Evento::Mensaje(Box::new(m)));
            return Ok(());
        }
        let Some(crudo) = h.reserva(&chat, &id)?.and_then(|r| foto_de(&r, hoja)) else { return Ok(()) };
        if !*self.conectado.borrow() {
            return Ok(());
        }
        let (clave, destino) = (j.clave.clone(), h.foto_hoja(&j.clave));
        let esperan = self.hojas.entry(clave.clone()).or_default();
        esperan.push((chat, id));
        if esperan.len() > 1 {
            return Ok(());
        }
        let (cli, itx, turno) = (self.cli.clone(), self.itx.clone(), self.bajadas.clone());
        tokio::spawn(async move {
            let _t = turno.acquire().await;
            let res = tokio::time::timeout(Duration::from_secs(120), descarga(cli, crudo, destino)).await.unwrap_or_else(|_| Err("tardó demasiado".into()));
            let _ = itx.send(Interno::Hoja { clave, res });
        });
        Ok(())
    }

    /// Entra a un grupo con la invitación que trae ese mensaje.
    fn entra(&mut self, chat: String, id: String, boton: usize) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(m) = h.mensaje(&chat, &id)?.filter(|m| !m.mio) else { return Ok(()) };
        let Extra::Botones(b) = &m.extra else { return Ok(()) };
        let Some((j, x)) = b.hojas.first().and_then(|j| Some((j, j.botones.get(boton)?))) else { return Ok(()) };
        let Hace::Entrar { grupo, codigo, vence } = x.hace.clone() else { return Ok(()) };
        let (Ok(g), Ok(de)) = (grupo.parse::<Jid>(), m.autor.parse::<Jid>()) else { return Ok(()) };
        if vence > 0 && vence <= ahora() {
            self.tx.manda(Evento::Aviso("Esa invitación ya venció".into()));
            return Ok(());
        }
        if !*self.conectado.borrow() {
            self.tx.manda(Evento::Aviso("Sin conexión con WhatsApp: no se entró al grupo".into()));
            return Ok(());
        }
        let nombre = j.titulo.clone();
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            use whatsapp_rust::JoinGroupResult as R;
            let _ = itx.send(match cli.groups().join_with_invite_v4(g, &codigo, vence, de).await {
                Ok(R::Joined(j)) => Interno::GrupoCreado { chat: j.to_non_ad_string(), nombre, faltan: 0 },
                Ok(R::PendingApproval(_)) => Interno::Aviso("Pediste entrar. Falta que alguien que administra el grupo te acepte.".into()),
                Err(e) => Interno::Aviso(format!("No se pudo entrar al grupo: {e}")),
            });
        });
        Ok(())
    }

    /// La foto guardada sale de inmediato, aunque sea vieja o no haya red; si
    /// ya pasó un tiempo, se vuelve a consultar por detrás.
    fn pide_foto(&mut self, jid: String, grande: bool) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let jid = h.canonico(&jid)?;
        if grande {
            let a = self.carpeta.join("fotos").join(format!("{}-grande.jpg", huella(&jid)));
            let fresca = a.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() < 24 * 3600);
            if fresca {
                self.tx.manda(Evento::FotoGrande { jid, archivo: a });
                return Ok(());
            }
        } else {
            if let Some(a) = h.foto(&jid)?.and_then(|f| f.1).filter(|a| a.is_file()) {
                self.dice_foto(&jid, a)?;
            }
            if !le_falta_foto(h, &jid)? {
                return Ok(());
            }
            // Queda para cuando se pueda, sin que haya que pedirla otra vez.
            if !*self.conectado.borrow() || self.cola.frenada(tokio::time::Instant::now()) {
                self.cola.pon(&jid, tokio::time::Instant::now());
                return Ok(());
            }
        }
        let clave = format!("foto|{grande}|{jid}");
        if !*self.conectado.borrow() || !self.en_curso.insert(clave) {
            return Ok(());
        }
        let grupo = self.cola.grupo.get(&jid).and_then(|g| g.parse::<Jid>().ok());
        let mut jids: Vec<Jid> = vec![];
        for j in [Some(jid.clone()), h.lid_de(&jid)?, Some(h.envio(&jid)?)].into_iter().flatten() {
            if let Ok(j) = j.parse::<Jid>()
                && !jids.contains(&j)
            {
                jids.push(j);
            }
        }
        let destino = self.carpeta.join("fotos").join(format!("{}{}.jpg", huella(&jid), if grande { "-grande" } else { "" }));
        let (cli, itx, turno) = (self.cli.clone(), self.itx.clone(), self.fotos.clone());
        tokio::spawn(async move {
            // De a pocas y con pausa: pedir cientos de golpe molesta a WhatsApp.
            let _t = turno.acquire().await;
            let res = tokio::time::timeout(Duration::from_secs(60), trae_foto(cli, jids, grupo, destino, grande)).await.unwrap_or_else(|_| Err("tardó demasiado".to_owned().into()));
            let _ = itx.send(Interno::Foto { jid, grande, res });
            tokio::time::sleep(Duration::from_millis(200)).await;
        });
        Ok(())
    }

    /// Con sus dos identidades: en un grupo la misma persona puede salir con
    /// el @lid en un mensaje y con el teléfono en otro.
    fn dice_foto(&self, jid: &str, archivo: PathBuf) -> Db {
        if let Some(l) = self.h.as_ref().map(|h| h.lid_de(jid)).transpose()?.flatten() {
            self.tx.manda(Evento::Foto { jid: l, archivo: archivo.clone() });
        }
        self.tx.manda(Evento::Foto { jid: jid.to_owned(), archivo });
        Ok(())
    }
    /// Pone en la cola a quien le falte la foto. `grupo`: donde está.
    fn encola_fotos(&mut self, v: Vec<String>, grupo: Option<&str>) -> Db {
        let Some(h) = &self.h else { return Ok(()) };
        for j in v {
            let j = h.canonico(&j)?;
            if j == self.yo {
                continue;
            }
            if let Some(g) = grupo {
                self.cola.grupo.insert(j.clone(), g.to_owned());
            }
            if le_falta_foto(h, &j)? && !self.en_curso.contains(&format!("foto|false|{j}")) {
                self.cola.pon(&j, tokio::time::Instant::now());
            }
        }
        Ok(())
    }
    /// Las de quienes escriben en un grupo.
    fn busca_fotos(&mut self, chat: &str) -> Db {
        let Some(h) = self.h.as_ref().filter(|_| chat.ends_with("@g.us")) else { return Ok(()) };
        let v = h.autores(chat)?;
        self.encola_fotos(v, Some(chat))
    }
    /// Al conectar: los chats recientes y la gente de sus grupos.
    fn repasa_fotos(&mut self) -> Db {
        let Some(h) = &self.h else { return Ok(()) };
        self.cola.de_nuevo(tokio::time::Instant::now());
        h.revisa_sin_foto()?;
        let v: Vec<String> = h.chats()?.into_iter().filter(|c| !c.archivado).take(60).map(|c| c.jid).collect();
        self.encola_fotos(v.clone(), None)?;
        for g in v.iter().filter(|c| c.ends_with("@g.us")) {
            if self.cola.cuantas() >= FOTOS_DE_FONDO {
                break;
            }
            self.busca_fotos(g)?;
        }
        Ok(())
    }
    fn foto_de_fondo(&mut self) -> Db {
        match self.cola.toma(tokio::time::Instant::now()) {
            Some(j) => self.pide_foto(j, false),
            None => Ok(()),
        }
    }

    /// `avisa`: alguien está esperando verlo, así que un fallo se cuenta.
    fn pide_grupo(&mut self, chat: String, avisa: bool) -> Db {
        if !chat.ends_with("@g.us") {
            return Ok(());
        }
        if !*self.conectado.borrow() {
            if avisa {
                self.tx.manda(Evento::Aviso("Sin conexión con WhatsApp".into()));
            }
            return Ok(());
        }
        let Ok(j) = chat.parse::<Jid>() else { return Ok(()) };
        self.preguntados.borrow_mut().insert(chat.clone());
        let (cli, itx, yo) = (self.cli.clone(), self.itx.clone(), self.yo.clone());
        tokio::spawn(async move {
            match cli.groups().fetch_metadata(&j).await {
                Ok(m) => {
                    let mut g = GrupoCrudo::de(chat, m);
                    // Quién espera entrar solo se lo dicen a quien administra.
                    let soy_admin = g.gente.iter().any(|p| p.2 && (p.0 == yo || p.1.as_ref() == Some(&yo)));
                    if g.aprobar && soy_admin {
                        match cli.groups().get_membership_requests(&j).await {
                            Ok(v) => g.esperan = v.iter().map(|r| r.jid.to_non_ad_string()).collect(),
                            Err(e) => log::warn!("quién espera entrar: {e}"),
                        }
                    }
                    let _ = itx.send(Interno::Grupo(Box::new(g)));
                }
                Err(e) => {
                    log::warn!("grupo: {e}");
                    if avisa {
                        let _ = itx.send(Interno::Aviso("No se pudo consultar el grupo. Quizá ya no estás en él.".into()));
                    }
                }
            }
        });
        Ok(())
    }

    fn crea_grupo(&self, nombre: String, gente: Vec<String>) {
        if !*self.conectado.borrow() {
            self.tx.manda(Evento::Aviso("Sin conexión con WhatsApp: no se creó el grupo".into()));
            return;
        }
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            use whatsapp_rust::{GroupCreateOptions, GroupParticipantOptions, GroupSubject};
            let nombre = nombre.trim().to_owned();
            if GroupSubject::new(&nombre).is_err() {
                let _ = itx.send(Interno::Aviso("Ese nombre es demasiado largo".into()));
                return;
            }
            let quienes: Vec<Jid> = gente.iter().filter_map(|j| j.parse().ok()).collect();
            let n = quienes.len();
            let o = quienes.into_iter().fold(GroupCreateOptions::new(&nombre), |o, j| o.with_participant(GroupParticipantOptions::new(j)));
            let _ = itx.send(match cli.groups().create_group(o).await {
                // En la lista voy yo también.
                Ok(r) => Interno::GrupoCreado { chat: r.metadata.id.to_non_ad_string(), nombre, faltan: (n + 1).saturating_sub(r.metadata.participants.len()) },
                Err(e) => Interno::Aviso(format!("WhatsApp no creó el grupo: {e}")),
            });
        });
    }

    fn cambia_grupo(&mut self, chat: String, cambio: CambioGrupo) -> Db {
        let Ok(j) = chat.parse::<Jid>() else { return Ok(()) };
        if !j.is_group() {
            return Ok(());
        }
        if !*self.conectado.borrow() {
            self.tx.manda(Evento::Aviso("Sin conexión con WhatsApp: no se cambió nada".into()));
            return Ok(());
        }
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            let _ = itx.send(match administra(&cli, &j, &chat, cambio).await {
                Ok(i) => i,
                Err(e) => Interno::Aviso(format!("WhatsApp no aceptó el cambio: {e}")),
            });
        });
        Ok(())
    }

    fn chat_nuevo(&mut self, numero: &str) {
        let numero: String = numero.chars().filter(char::is_ascii_digit).collect();
        if !(8..=15).contains(&numero.len()) {
            self.tx.manda(Evento::Aviso("Escribe el número con el código de país".into()));
            return;
        }
        if !*self.conectado.borrow() {
            self.tx.manda(Evento::Aviso("Sin conexión con WhatsApp".into()));
            return;
        }
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            let r = match format!("{numero}@s.whatsapp.net").parse::<Jid>() {
                Ok(j) => cli.contacts().is_on_whatsapp(&[j]).await.map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            let _ = itx.send(match r.map(|v| v.into_iter().find(|x| x.is_registered)) {
                // WhatsApp corrige algunos números (como el 9 de Argentina).
                Ok(Some(x)) => Interno::ChatNuevo { jid: x.jid.to_non_ad_string(), lid: x.lid.map(|l| l.to_non_ad_string()) },
                Ok(None) => Interno::Aviso(format!("El +{numero} no tiene WhatsApp")),
                Err(e) => Interno::Aviso(format!("No se pudo comprobar el número: {e}")),
            });
        });
    }

    fn edita(&mut self, chat: String, id: String, texto: String, menciones: Vec<String>) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let texto = texto.trim().to_owned();
        let Some(m) = h.mensaje(&chat, &id)?.filter(|m| m.mio && m.tipo == Tipo::Texto && m.texto != texto && !texto.is_empty()) else { return Ok(()) };
        if ahora() - m.hora > 15 * 60 {
            self.tx.manda(Evento::Aviso("Ya pasaron los 15 minutos para editar".into()));
            return Ok(());
        }
        let Some(j) = self.destino(&chat)? else { return Ok(()) };
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            let r = async {
                let r = MessageRef::new(&j, MessageId::new(&id).map_err(|e| e.to_string())?, None, true).map_err(|e| e.to_string())?;
                cli.edit_message(EditRequest::new(r, con_menciones(texto.clone(), menciones.clone()))).await.map_err(|e| e.to_string())
            }
            .await;
            let _ = itx.send(match r {
                Ok(_) => Interno::Editado { chat, id, texto, menciones },
                Err(e) => Interno::Aviso(format!("No se pudo editar: {e}")),
            });
        });
        Ok(())
    }

    fn reenvia(&mut self, chat: &str, id: &str, a: Vec<String>) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(m) = h.mensaje(chat, id)? else { return Ok(()) };
        // Lo temporal no se saca de su chat.
        let base = match h.crudo(chat, id)?.and_then(|c| protobuf_codec::message_decode(&c[..]).ok()) {
            _ if m.caduca > 0 || matches!(m.tipo, Tipo::UnaVez | Tipo::Eliminado) => None,
            // Contestarle a un botón no tiene sentido en otro chat: va el texto.
            Some(x) if m.tipo != Tipo::Texto => Some(x),
            _ if !m.texto.is_empty() && !m.tipo.tiene_archivo() => Some(wa::Message::text(m.texto.clone())),
            _ => None,
        };
        let Some(base) = base else {
            self.tx.manda(Evento::Aviso("Ese mensaje no se puede reenviar".into()));
            return Ok(());
        };
        let base = base.prepare_for_forward();
        // Lo que se manda como texto, texto es.
        let tipo = if base.text_content().is_some() { Tipo::Texto } else { m.tipo };
        let extra = if tipo == Tipo::Texto { Extra::Nada } else { m.extra.clone() };
        for d in a.into_iter().take(10) {
            let c = crate::decodifica::Contenido { tipo, texto: m.texto.clone(), medio: m.medio.clone(), mini: m.mini.clone(), crudo: h_crudo(&base, tipo), extra: extra.clone(), nombra: Some(m.nombra.iter().map(Nombrado::escrito).collect()), ..Default::default() };
            self.nuevo_envio(d, c, m.archivo.clone(), Que::Listo(Box::new(base.clone())), None)?;
        }
        Ok(())
    }

    fn manda_contactos(&self) -> Db {
        if let Some(h) = &self.h {
            self.tx.manda(Evento::Contactos(h.contactos()?));
        }
        Ok(())
    }

    fn leido(&mut self, chat: String) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let v = h.por_leer(&chat)?;
        // Una señal puesta a mano se quita también en el teléfono.
        if h.marcado(&chat, NO_LEIDO)?
            && *self.conectado.borrow()
            && let Some(j) = self.destino(&chat)?
        {
            let (cli, rango) = (self.cli.clone(), h.mas_nuevo(&chat)?.and_then(|u| hasta_aqui(&j, &u)));
            tokio::spawn(async move {
                if let Err(e) = cli.chat_actions().mark_chat_as_read(&j, true, rango).await {
                    log::warn!("quitar la señal de no leído: {e}");
                }
            });
        }
        if v.is_empty() {
            if h.pon_sin_leer(&chat, 0)? {
                self.chats_sucios = true;
            }
            return Ok(());
        }
        if !*self.conectado.borrow() {
            // Se confirma al volver la conexión.
            if !self.por_leer.contains(&chat) {
                self.por_leer.push_back(chat);
            }
            return Ok(());
        }
        let Some(j) = self.destino(&chat)? else { return Ok(()) };
        h.pon_sin_leer(&chat, 0)?;
        self.chats_sucios = true;
        let mut por_autor: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (id, autor) in v {
            por_autor.entry(if j.is_group() { autor } else { String::new() }).or_default().push(id);
        }
        let cli = self.cli.clone();
        tokio::spawn(async move {
            for (autor, ids) in por_autor {
                let autor: Option<Jid> = autor.parse().ok().filter(|_| !autor.is_empty());
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                if let Err(e) = cli.mark_as_read(&j, autor.as_ref(), &ids).await {
                    log::warn!("confirmación de lectura: {e}");
                }
            }
        });
        Ok(())
    }

    /// Primero en WhatsApp: si no se pudo, aquí no debe parecer que sí.
    fn cambia(&mut self, chat: String, cambio: Cambio) -> Db {
        let Some(j) = self.destino(&chat)? else { return Ok(()) };
        if !*self.conectado.borrow() {
            self.tx.manda(Evento::Aviso("Sin conexión con WhatsApp: no se cambió nada".into()));
            return Ok(());
        }
        if cambio == Cambio::NoLeido(false) {
            return self.leido(chat);
        }
        let h = self.h.as_ref().expect("solo se llama con historial");
        // Hasta dónde vale el cambio: lo que aquí todavía no se vio no se toca.
        let ult = h.mas_nuevo(&chat)?;
        let rango = ult.as_ref().and_then(|u| hasta_aqui(&j, u));
        let fijado = h.chats()?.iter().any(|c| c.jid == chat && c.fijado);
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            let a = cli.chat_actions();
            let r = match &cambio {
                Cambio::Silencio(Silencio::No) => a.unmute_chat(&j).await,
                Cambio::Silencio(Silencio::Siempre) => a.mute_chat(&j).await,
                Cambio::Silencio(Silencio::Hasta(f)) => a.mute_chat_until(&j, f * 1000).await,
                Cambio::Fijado(true) => a.pin_chat(&j).await,
                Cambio::Fijado(false) => a.unpin_chat(&j).await,
                Cambio::Archivado(true) => {
                    if fijado {
                        let _ = a.unpin_chat(&j).await;
                    }
                    a.archive_chat(&j, rango).await
                }
                Cambio::Archivado(false) => a.unarchive_chat(&j, rango).await,
                Cambio::NoLeido(si) => a.mark_chat_as_read(&j, !si, rango).await,
                // Lo destacado y lo descargado en el teléfono no se toca.
                Cambio::Vaciar { .. } => a.clear_chat_with_options(&j, Default::default(), rango).await,
                Cambio::Eliminar { .. } => a.delete_chat(&j, false, rango).await,
            };
            let _ = itx.send(match r {
                Ok(()) => Interno::Cambiado { chat, cambio },
                Err(e) => Interno::Aviso(format!("WhatsApp no aceptó el cambio: {e}")),
            });
        });
        Ok(())
    }

    fn pide_historial(&mut self, chat: &str) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let mas_viejo = h.mas_viejo(chat)?;
        let (Some((id, mio, hora)), Some(j)) = (mas_viejo, self.destino(chat)?) else { return Ok(()) };
        if !*self.conectado.borrow() {
            self.tx.manda(Evento::Aviso("Sin conexión con WhatsApp".into()));
            return Ok(());
        }
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            if let Err(e) = cli.fetch_message_history(&j, &id, mio, hora * 1000, 50).await {
                let _ = itx.send(Interno::Aviso(format!("El teléfono no respondió: {e}")));
            }
        });
        Ok(())
    }

    /// Cómo se llama toda la gente de esos mensajes: quien escribe, a quien
    /// se cita y a quien se nombra.
    fn manda_nombres(&self, v: &[Mensaje]) -> Db {
        let mut q = vec![];
        for m in v {
            let cita = m.cita.as_ref();
            let quienes = [Some(&m.autor), cita.map(|c| &c.autor)].into_iter().flatten().filter(|j| !j.is_empty());
            let quienes = quienes.chain(m.nombra.iter().chain(cita.iter().flat_map(|c| &c.nombra)).map(|n| &n.jid));
            q.extend(quienes.map(|j| (j.clone(), m.chat.clone())));
            // Y a quien se menciona en un recibo.
            if let Extra::Botones(b) = &m.extra {
                q.extend(b.hojas.iter().flat_map(|h| &h.datos).filter(|d| !d.jid.is_empty()).map(|d| (d.jid.clone(), m.chat.clone())));
            }
        }
        self.dice_nombres(q)
    }

    /// `v`: (quién, en qué chat salió). De quien no se sabe nada no se dice
    /// nada: se averigua, y la ventana se entera después.
    fn dice_nombres(&self, v: Vec<(String, String)>) -> Db {
        let Some(h) = &self.h else { return Ok(()) };
        let mut vistos = HashSet::new();
        let (mut nombres, mut faltan) = (vec![], vec![]);
        for (j, chat) in v {
            if !vistos.insert(j.clone()) {
                continue;
            }
            if h.canonico(&j)? == self.yo {
                nombres.push((j, "Tú".into()));
            } else if let Some(n) = h.visible(&j)? {
                nombres.push((j, n));
            } else {
                faltan.push((j, chat));
            }
        }
        if !nombres.is_empty() {
            self.tx.manda(Evento::Nombres(nombres));
        }
        self.averigua(faltan);
        Ok(())
    }

    /// El nombre de alguien cambió: se dice con todas sus identidades, que en
    /// la ventana puede estar con cualquiera.
    fn dice_nombre(&self, jid: &str) -> Db {
        let Some(h) = &self.h else { return Ok(()) };
        let c = h.canonico(jid)?;
        let Some(n) = h.visible(&c)?.filter(|_| c != self.yo) else { return Ok(()) };
        let mut v = vec![(c.clone(), n.clone())];
        v.extend(h.lid_de(&c)?.map(|l| (l, n)));
        self.tx.manda(Evento::Nombres(v));
        Ok(())
    }

    /// Pregunta quiénes son: primero a lo que la librería tiene guardado y,
    /// si no alcanza, a los datos del grupo. Una sola vez por cada quien.
    fn averigua(&self, v: Vec<(String, String)>) {
        let mut pregunta = vec![];
        let mut grupos = vec![];
        for (j, chat) in v {
            if !j.ends_with("@lid") {
                continue;
            }
            self.sin_nombre.borrow_mut().insert(j.clone(), chat.clone());
            if self.preguntados.borrow_mut().insert(j.clone()) {
                pregunta.push((j, chat));
            } else {
                grupos.push(chat);
            }
        }
        // Por la persona ya se preguntó, pero a su grupo quizá todavía no.
        self.pregunta_grupos(grupos);
        if pregunta.is_empty() {
            return;
        }
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            let (mut pares, mut chats) = (vec![], vec![]);
            for (lid, chat) in pregunta {
                let Ok(j) = lid.parse::<Jid>() else { continue };
                match cli.get_lid_pn_entry(&j).await {
                    Ok(Some(e)) => pares.push((lid, format!("{}@s.whatsapp.net", e.phone_number))),
                    _ if !chats.contains(&chat) => chats.push(chat),
                    _ => {}
                }
            }
            let _ = itx.send(Interno::Parejas { pares, chats });
        });
    }

    fn pregunta_grupos(&self, chats: Vec<String>) {
        if !*self.conectado.borrow() {
            return;
        }
        for chat in chats {
            let Some(j) = chat.parse::<Jid>().ok().filter(Jid::is_group) else { continue };
            if !self.preguntados.borrow_mut().insert(chat.clone()) {
                continue;
            }
            let (cli, itx, turno) = (self.cli.clone(), self.itx.clone(), self.turno.clone());
            tokio::spawn(async move {
                let Ok(_mio) = turno.acquire().await else { return };
                tokio::time::sleep(PAUSA_NOMBRES).await;
                match cli.groups().fetch_metadata(&j).await {
                    Ok(m) => {
                        let _ = itx.send(Interno::Grupo(Box::new(GrupoCrudo::de(chat, m))));
                    }
                    Err(e) => log::warn!("gente del grupo: {e}"),
                }
            });
        }
    }

    /// Cuenta lo que ya se supo de quienes faltaban. `true` si había algo.
    fn resuelve(&self) -> Db<bool> {
        let Some(h) = &self.h else { return Ok(false) };
        let mut v = vec![];
        for j in self.sin_nombre.borrow().keys() {
            if h.canonico(j)? == self.yo {
                v.push((j.clone(), "Tú".to_owned()));
            } else if let Some(n) = h.visible(j)? {
                v.push((j.clone(), n));
            }
        }
        if v.is_empty() {
            return Ok(false);
        }
        for (j, _) in &v {
            self.sin_nombre.borrow_mut().remove(j);
        }
        self.tx.manda(Evento::Nombres(v));
        Ok(true)
    }

    /// Envía los programados a los que les llegó la hora. `dilo`: mandar la
    /// lista aunque no cambie.
    fn programados(&mut self, dilo: bool) -> Db {
        let Some(h) = &self.h else {
            self.proximo = None;
            return Ok(());
        };
        let (salen, tarde, proximo) = h.les_toca(ahora(), *self.conectado.borrow())?;
        self.proximo = proximo;
        let cambia = dilo || !salen.is_empty() || !tarde.is_empty();
        for p in salen {
            self.sale(p)?;
        }
        if cambia && let Some(h) = &self.h {
            self.tx.manda(Evento::Programados(h.programados()?));
        }
        for p in tarde {
            self.tx.manda(Evento::Atrasado(p));
        }
        Ok(())
    }
    fn sale(&mut self, p: Programado) -> Db {
        if self.h.as_ref().is_some_and(|h| h.saca_programado(p.n).unwrap_or(false)) {
            self.orden(Orden::Texto { chat: p.chat, texto: p.texto, cita: p.cita, menciones: p.menciones })?;
        }
        Ok(())
    }

    fn limpia(&mut self) -> Db {
        // Tras una suspensión, la espera se quedó corta: aquí se nota.
        if self.proximo.is_some_and(|p| p <= ahora()) {
            self.programados(false)?;
        }
        if std::mem::take(&mut self.contactos_sucios) {
            self.manda_contactos()?;
        }
        let Some(h) = &self.h else { return Ok(()) };
        self.chats_sucios |= h.silencios_cumplidos()?;
        let vencidos = h.vencidos(ahora())?;
        // Con una a medio bajar se espera a la próxima vuelta.
        if (self.hojas_sucias || !vencidos.is_empty()) && self.hojas.is_empty() {
            self.hojas_sucias = false;
            h.suelta_hojas()?;
        } else {
            self.hojas_sucias |= !vencidos.is_empty();
        }
        for (chat, id, archivo) in vencidos {
            borra_medio(&self.carpeta, archivo.map(PathBuf::from));
            if chat == ESTADOS {
                self.estados_sucios = true;
                continue;
            }
            self.chats_sucios = true;
            self.tx.manda(Evento::Quitado { chat, id });
        }
        Ok(())
    }

    // ── Eventos de WhatsApp ──────────────────────────────────────────────
    async fn evento(&mut self, e: &Event) -> Result<Option<Fin>, rusqlite::Error> {
        match e {
            Event::PairingQrCode(q) => self.tx.manda(Evento::Conexion(Conexion::SinVincular { qr: Some(q.code.clone()) })),
            Event::PairingCode(c) => self.tx.manda(Evento::Codigo(c.code.clone())),
            Event::PairingCodeError(_) => self.codigo_hasta = None,
            Event::PairingQrCodesExhausted(_) => {
                if self.codigo_hasta.is_none_or(|t| t <= tokio::time::Instant::now()) {
                    return Ok(Some(Fin::Reconectar));
                }
            }
            Event::PairSuccess(_) => {
                self.abre();
                self.tx.manda(Evento::Conexion(Conexion::Conectando));
                self.tx.manda(Evento::Sincronizando(Some(0)));
            }
            Event::PairError(_) => self.tx.manda(Evento::Aviso("El teléfono rechazó la vinculación. Prueba otra vez.".into())),
            Event::Connected(_) => {
                self.abre();
                self.conectado.send_replace(true);
                self.tx.manda(Evento::Conexion(Conexion::Conectado));
                self.presencia(self.foco);
                self.pide_asuntos();
                // Lo que quedó por averiguar mientras no había red.
                let v = self.sin_nombre.borrow().clone();
                self.averigua(v.into_iter().collect());
                for c in std::mem::take(&mut self.por_leer) {
                    self.leido(c)?;
                }
                self.programados(true)?;
                self.repasa_fotos()?;
                self.chats_sucios = true;
            }
            Event::Disconnected(_) => {
                self.conectado.send_replace(false);
                if self.h.is_some() {
                    self.tx.manda(Evento::Conexion(Conexion::Conectando));
                }
            }
            Event::StreamReplaced(_) => {
                self.conectado.send_replace(false);
                self.tx.manda(Evento::Conexion(Conexion::Desconectado("Otra ventana está usando esta misma sesión".into())));
            }
            Event::TemporaryBan(b) => {
                self.conectado.send_replace(false);
                self.tx.manda(Evento::Conexion(Conexion::Desconectado(format!("WhatsApp bloqueó la cuenta por un tiempo ({} h)", b.expire.as_secs().div_ceil(3600)))));
            }
            Event::ClientOutdated(_) => self.tx.manda(Evento::Conexion(Conexion::Desconectado("WhatsApp pide una versión más nueva: hay que actualizar whatsapp-rust".into()))),
            Event::LoggedOut(_) => {
                self.tx.manda(Evento::Aviso("La sesión se cerró desde el teléfono".into()));
                return Ok(Some(Fin::SesionCerrada));
            }
            Event::Messages(b) => {
                for m in b {
                    self.recibe(m).await?;
                }
            }
            Event::UndecryptableMessage(u) if u.unavailable_type == whatsapp_rust::types::events::UnavailableType::ViewOnce => self.recibe_vacio(&u.info).await?,
            Event::Receipt(r) => self.confirmacion(r)?,
            Event::HistorySync(x) => {
                let (x, yo, itx) = ((**x).clone(), self.yo.clone(), self.itx.clone());
                tokio::task::spawn_blocking(move || lee_historial(&x, &yo, &itx));
            }
            Event::ContactUpdate(c) => {
                let a = &c.action;
                let j = c.jid.to_non_ad_string();
                if let Some(h) = &self.h {
                    if let (Some(l), Some(p)) = (&a.lid_jid, a.pn_jid.as_deref().or(j.ends_with("@s.whatsapp.net").then_some(j.as_str()))) {
                        self.chats_sucios |= h.une(l, p)?;
                    }
                    if let Some(n) = a.full_name.as_deref().or(a.first_name.as_deref())
                        && h.nombra(&j, n, Origen::Guardado)?
                    {
                        self.chats_sucios = true;
                        self.contactos_sucios = true;
                        self.dice_nombre(&j)?;
                    }
                    self.resuelve()?;
                }
            }
            Event::GroupUpdate(g) => {
                self.pide_grupo(g.group_jid.to_non_ad_string(), false)?;
            }
            Event::PinUpdate(p) => self.marca(&p.jid, Marca::Fijado, p.action.pinned == Some(true))?,
            Event::ArchiveUpdate(p) => self.marca(&p.jid, Marca::Archivado, p.action.archived == Some(true))?,
            Event::MuteUpdate(p) => {
                let j = p.jid.to_non_ad_string();
                if let Some(h) = self.h.as_ref().filter(|_| chat_admitido(&j)) {
                    let s = if p.action.muted == Some(true) { Silencio::de_whatsapp(p.action.mute_end_timestamp.unwrap_or(-1)) } else { Silencio::No };
                    self.chats_sucios |= h.silencia(&h.canonico(&j)?, s)?;
                }
            }
            Event::MarkChatAsReadUpdate(p) => {
                if let Some(h) = &self.h
                    && !p.from_full_sync
                {
                    let c = h.canonico(&p.jid.to_non_ad_string())?;
                    self.chats_sucios |= if p.action.read == Some(true) { h.pon_sin_leer(&c, 0)? } else { h.pon_marca(&c, NO_LEIDO, true)? };
                }
            }
            Event::ClearChatUpdate(p) => {
                let hasta = p.action.message_range.as_option().and_then(|r| r.last_message_timestamp).unwrap_or(p.timestamp.as_secs());
                self.borrado_fuera(&p.jid, Cambio::Vaciar { hasta })?;
            }
            Event::DeleteChatUpdate(p) => {
                let hasta = p.action.message_range.as_option().and_then(|r| r.last_message_timestamp).unwrap_or(p.timestamp.as_secs());
                self.borrado_fuera(&p.jid, Cambio::Eliminar { hasta })?;
            }
            Event::PictureUpdate(p) => {
                if let Some(h) = &self.h {
                    let j = h.canonico(&p.jid.to_non_ad_string())?;
                    // Se conserva la anterior hasta tener la nueva.
                    let vieja = h.foto(&j)?.and_then(|f| f.1);
                    h.pon_foto(&j, 0, vieja.as_deref())?;
                    self.pide_foto(j, false)?;
                }
            }
            Event::ChatPresence(p) => {
                if let Some(h) = &self.h {
                    use wacore::types::presence::ChatActivity;
                    self.tx.manda(Evento::Escribiendo {
                        chat: h.canonico(&p.source.chat.to_non_ad_string())?,
                        autor: h.nombre(&p.source.sender.to_non_ad_string())?,
                        si: !matches!(p.state, ChatActivity::Idle),
                    });
                }
            }
            Event::SelfPushNameUpdated(_) => self.tx.manda(Evento::Yo { jid: self.yo.clone(), nombre: self.cli.push_name() }),
            _ => {}
        }
        Ok(None)
    }

    fn abre(&mut self) {
        if let Err(e) = self.reconoce() {
            self.tx.manda(Evento::Aviso(e));
        }
    }

    fn marca(&mut self, j: &Jid, campo: Marca, si: bool) -> Db {
        let j = j.to_non_ad_string();
        if let Some(h) = self.h.as_ref().filter(|_| chat_admitido(&j)) {
            self.chats_sucios |= h.marca(&h.canonico(&j)?, campo, si)?;
        }
        Ok(())
    }

    /// Se vació o se eliminó desde el teléfono.
    fn borrado_fuera(&mut self, j: &Jid, c: Cambio) -> Db {
        let j = j.to_non_ad_string();
        match self.h.as_ref().filter(|_| chat_admitido(&j)) {
            Some(h) => {
                let chat = h.canonico(&j)?;
                self.aplica(chat, c)
            }
            None => Ok(()),
        }
    }

    /// WhatsApp ya lo hizo: aquí también, y que la ventana se entere.
    fn aplica(&mut self, chat: String, c: Cambio) -> Db {
        let Some(h) = &self.h else { return Ok(()) };
        for a in h.aplica(&chat, &c)? {
            borra_medio(&self.carpeta, Some(a));
        }
        self.chats_sucios = true;
        self.hojas_sucias = true;
        if let Cambio::Vaciar { hasta } | Cambio::Eliminar { hasta } = c {
            self.tx.manda(Evento::Vaciado { chat, hasta, eliminado: matches!(c, Cambio::Eliminar { .. }) });
        }
        Ok(())
    }

    fn pide_asuntos(&self) {
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            match cli.groups().list_participating().await {
                Ok(v) => {
                    let v = v.into_iter().map(|g| (g.id.to_non_ad_string(), g.subject, puesto(&g.hierarchy))).collect();
                    let _ = itx.send(Interno::Asuntos(v));
                }
                Err(e) => log::warn!("lista de grupos: {e}"),
            }
        });
    }

    /// Algo de una sola vista que WhatsApp solo entrega al teléfono: se
    /// anota que llegó, para que no parezca que no pasó nada.
    async fn recibe_vacio(&mut self, i: &Arc<MessageInfo>) -> Db {
        let mut m = wa::Message::default();
        let mut x = wa::message::ImageMessage::default();
        x.view_once = Some(true);
        m.image_message = MessageField::some(x);
        self.recibe(&InboundMessage::builder().message(Arc::new(m)).info(i.clone()).build()).await
    }

    async fn recibe(&mut self, m: &InboundMessage) -> Db {
        let Some(h) = &self.h else { return Ok(()) };
        let s = &m.info.source;
        let (chat, autor) = (s.chat.to_non_ad_string(), s.sender.to_non_ad_string());
        if chat == ESTADOS {
            return self.recibe_estado(m);
        }
        if !chat_admitido(&chat) || m.info.is_status_stanza {
            return Ok(());
        }
        // ¿Quién es quién? El mismo contacto puede venir como @lid o teléfono.
        if s.is_from_me {
            if let Some(a) = &s.recipient_alt {
                h.une(&chat, &a.to_non_ad_string())?;
            }
        } else if let Some(a) = &s.sender_alt {
            let a = a.to_non_ad_string();
            h.une(&autor, &a)?;
            h.une(&a, &autor)?;
        }
        if !s.is_group && chat.ends_with("@lid") && h.canonico(&chat)? == chat
            && let Ok(Some(e)) = self.cli.get_lid_pn_entry(&s.chat).await
        {
            h.une(&chat, &format!("{}@s.whatsapp.net", e.phone_number))?;
        }
        let envio = chat;
        let chat = h.canonico(&envio)?;
        let quien = if s.is_from_me { self.yo.clone() } else { h.canonico(&autor)? };
        if !s.is_from_me && h.nombra(&autor, &m.info.push_name, Origen::Perfil)? {
            self.dice_nombre(&autor)?;
        }
        self.chats_sucios |= self.resuelve()?;
        let Some(h) = &self.h else { return Ok(()) };
        let hora = m.info.timestamp.as_secs();
        match decodifica(&m.message) {
            Decodificado::Contenido(mut c) => {
                c.expira = c.expira.max(m.ephemeral_expiration.unwrap_or(0));
                let temporal = c.expira;
                let id = m.info.id.to_string();
                let nuevo = h.guarda(&Nuevo {
                    chat: chat.clone(),
                    id: id.clone(),
                    autor: if s.is_from_me { self.yo.clone() } else { autor },
                    mio: s.is_from_me,
                    hora,
                    entrega: Entrega::Enviado,
                    contenido: *c,
                })?;
                h.pon_envio(&chat, &envio)?;
                h.pon_temporal(&chat, temporal)?;
                if s.is_from_me {
                    // Si respondí desde el teléfono, ya lo leí.
                    h.pon_sin_leer(&chat, 0)?;
                } else if nuevo {
                    h.suma_sin_leer(&chat)?;
                }
                // Los nombres van antes que el aviso: ahí también se nombra.
                let v: Vec<Mensaje> = h.mensaje(&chat, &id)?.into_iter().collect();
                self.manda_nombres(&v)?;
                if nuevo && !s.is_from_me && !m.info.is_offline && !h.silenciado(&chat)? {
                    self.avisa_nuevo(&chat, &id)?;
                }
                self.manda_mensaje(&chat, &id)?;
            }
            Decodificado::Elimina { id } => {
                // En un chat de a dos cada quien borra lo suyo. En grupos
                // también pueden los administradores: lo valida WhatsApp.
                let ajeno = h.mensaje(&chat, &id)?.is_some_and(|x| !s.is_group && x.mio != s.is_from_me);
                if !ajeno {
                    let a = h.elimina(&chat, &id)?;
                    borra_medio(&self.carpeta, a);
                    self.hojas_sucias = true;
                    self.manda_mensaje(&chat, &id)?;
                }
            }
            Decodificado::Edita { id, texto, nombra } => {
                if let Some(x) = h.mensaje(&chat, &id)?
                    && h.canonico(&x.autor)? == quien
                    && h.edita(&chat, &id, &texto, &nombra)?
                {
                    let v: Vec<Mensaje> = h.mensaje(&chat, &id)?.into_iter().collect();
                    self.manda_nombres(&v)?;
                    self.manda_mensaje(&chat, &id)?;
                }
            }
            Decodificado::Reacciona { id, emoji } => {
                h.reacciona(&chat, &id, &quien, &emoji)?;
                self.manda_mensaje(&chat, &id)?;
            }
            Decodificado::Vota { id, carga, iv, hora } => {
                let Some(e) = h.mensaje(&chat, &id)? else { return Ok(()) };
                let (Some(secreto), Ok(creador)) = (h.reserva(&chat, &id)?, e.autor.parse::<Jid>()) else { return Ok(()) };
                let voto = whatsapp_rust::PollVoteCiphertext { enc_payload: &carga, enc_iv: &iv };
                match self.cli.polls().decrypt_vote_raw(voto, &secreto, &id, &creador, &s.sender.to_non_ad()).await {
                    Ok(v) => {
                        if h.vota(&chat, &id, &quien, &v, hora)? {
                            self.manda_mensaje(&chat, &id)?;
                        }
                    }
                    Err(e) => log::warn!("voto que no se pudo leer: {e}"),
                }
            }
            Decodificado::Cobro { id, estado, solo_autor } => {
                let Some(x) = h.mensaje(&chat, &id)? else { return Ok(()) };
                let Extra::Botones(mut b) = x.extra else { return Ok(()) };
                let Some(j) = b.hojas.first_mut().filter(|j| j.rotulo == "Solicitud de pago") else { return Ok(()) };
                // La cancela quien la hizo; la rechaza a quien se le pide.
                let mut puede = h.canonico(&x.autor)? == quien;
                if !solo_autor {
                    puede |= !s.is_group;
                    for d in j.datos.iter().filter(|d| !d.jid.is_empty()) {
                        puede |= h.canonico(&d.jid)? == quien;
                    }
                }
                if puede {
                    j.estado = estado.into();
                    j.botones.retain(|b| b.hace != Hace::Telefono);
                    h.cambia_extra(&chat, &id, &Extra::Botones(b))?;
                    self.manda_mensaje(&chat, &id)?;
                }
            }
            Decodificado::Opcion { id, texto } => {
                let Some(Extra::Encuesta(mut e)) = h.mensaje(&chat, &id)?.map(|m| m.extra) else { return Ok(()) };
                let abierta = e.abierta && (e.cierra == 0 || e.cierra > hora);
                if abierta && e.opciones.len() < 64 && !e.opciones.contains(&texto) {
                    e.opciones.push(recorta(&texto, 300));
                    h.cambia_extra(&chat, &id, &Extra::Encuesta(e))?;
                    self.manda_mensaje(&chat, &id)?;
                }
            }
            Decodificado::Temporal { segundos } => h.pon_temporal(&chat, segundos)?,
            Decodificado::Nada => {}
        }
        Ok(())
    }

    fn avisa_nuevo(&self, chat: &str, id: &str) -> Db {
        let Some(h) = &self.h else { return Ok(()) };
        let Some(m) = h.mensaje(chat, id)? else { return Ok(()) };
        let texto = if m.texto.is_empty() { m.tipo.resumen().to_owned() } else { recorta(&m.texto, 220) };
        let autor = if chat.ends_with("@g.us") { h.visible(&m.autor)?.unwrap_or_else(|| ANONIMO.into()) } else { String::new() };
        self.tx.manda(Evento::Nuevo { chat: chat.to_owned(), titulo: h.nombre(chat)?, autor, quien: h.canonico(&m.autor)?, texto, por: h.por(&m)?, interes: h.interes(chat)?, nombra: m.nombra });
        Ok(())
    }

    fn confirmacion(&mut self, r: &whatsapp_rust::types::events::Receipt) -> Db {
        use wacore::types::presence::ReceiptType as T;
        let Some(h) = &self.h else { return Ok(()) };
        let chat = h.canonico(&r.source.chat.to_non_ad_string())?;
        if chat == ESTADOS {
            // Visto en otro de mis dispositivos.
            if matches!(r.r#type, T::ReadSelf | T::PlayedSelf) {
                for id in &r.message_ids {
                    self.estados_sucios |= h.ve_estado(id.as_ref())?.is_some();
                }
            }
            return Ok(());
        }
        match &r.r#type {
            T::ReadSelf | T::PlayedSelf => {
                self.chats_sucios |= h.pon_sin_leer(&chat, 0)?;
                // Abierto en otro de mis dispositivos: aquí ya no.
                let mut vistos = vec![];
                for id in r.message_ids.iter().filter(|_| r.r#type == T::PlayedSelf) {
                    if h.abierto(&chat, id.as_ref())? {
                        vistos.push(id.to_string());
                    }
                }
                for id in vistos {
                    self.manda_mensaje(&chat, &id)?;
                }
            }
            // En grupos cada persona confirma por su lado: decir «leído» por
            // una sola engañaría. Se quedan en «enviado» por ahora.
            t if !r.source.is_group && !r.source.is_from_me => {
                let e = match t {
                    T::Delivered | T::Inactive => Entrega::Entregado,
                    T::Read | T::Played => Entrega::Leido,
                    _ => return Ok(()),
                };
                let mut cambiaron = vec![];
                for id in &r.message_ids {
                    if h.entrega(&chat, id.as_ref(), e)? {
                        cambiaron.push(id.to_string());
                    }
                }
                for id in cambiaron {
                    self.manda_mensaje(&chat, &id)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    // ── Lo que terminó fuera del bucle ───────────────────────────────────
    fn interno(&mut self, i: Interno) -> Db {
        match i {
            Interno::Aviso(t) => self.tx.manda(Evento::Aviso(t)),
            Interno::Lote(l) => self.lote(*l)?,
            Interno::Enviado { chat, id, res } => {
                let Some(h) = &self.h else { return Ok(()) };
                match res {
                    Ok(crudo) => {
                        h.entrega(&chat, &id, Entrega::Enviado)?;
                        if let Some(c) = crudo {
                            h.pon_crudo(&chat, &id, &c)?;
                            if let Ok(m) = protobuf_codec::message_decode(&c[..])
                                && let Decodificado::Contenido(x) = decodifica(&m)
                                && let Some(medio) = &x.medio
                            {
                                h.completa(&chat, &id, medio, &x.mini)?;
                            }
                        }
                    }
                    Err(e) => {
                        log::warn!("envío: {e}");
                        h.fallo(&chat, &id)?;
                        self.tx.manda(Evento::Aviso(format!("No se envió: {e}")));
                    }
                }
                self.manda_mensaje(&chat, &id)?;
            }
            Interno::Descargado { chat, id, res } => {
                self.en_curso.remove(&format!("{chat}|{id}"));
                let Some(h) = &self.h else { return Ok(()) };
                match res {
                    // Pudo borrarse mientras bajaba: entonces no se conserva.
                    Ok(archivo) if h.mensaje(&chat, &id)?.is_some_and(|m| m.tipo.tiene_archivo()) => {
                        h.pon_archivo(&chat, &id, &archivo)?;
                        self.tx.manda(Evento::Descargado { chat, id, archivo });
                    }
                    Ok(archivo) => borra_medio(&self.carpeta, Some(archivo)),
                    Err(motivo) => self.tx.manda(Evento::DescargaFallida { chat, id, motivo }),
                }
            }
            Interno::Hoja { clave, res } => {
                let esperan = self.hojas.remove(&clave).unwrap_or_default();
                let Some(h) = &self.h else { return Ok(()) };
                if let Err(e) = res {
                    log::warn!("foto de una tarjeta: {e}");
                    return Ok(());
                }
                let mut hay = false;
                for (chat, id) in esperan {
                    if let Some(m) = h.mensaje(&chat, &id)?.filter(|m| m.extra != Extra::Nada) {
                        hay = true;
                        self.tx.manda(Evento::Mensaje(Box::new(m)));
                    }
                }
                // Lo eliminaron mientras bajaba.
                self.hojas_sucias |= !hay;
            }
            Interno::Votado { chat, id, opciones } => {
                if let Some(h) = &self.h {
                    h.pon_voto(&chat, &id, &self.yo, &opciones, ahora() * 1000)?;
                    self.manda_mensaje(&chat, &id)?;
                }
            }
            Interno::UnaVez { chat, id, res } => {
                self.en_curso.remove(&format!("{chat}|{id}"));
                let Some(h) = &self.h else { return Ok(()) };
                match res {
                    Ok(archivo) => {
                        let que = match h.mensaje(&chat, &id)?.map(|m| m.extra) {
                            Some(Extra::UnaVez { que, .. }) => que,
                            // Lo eliminaron mientras bajaba.
                            _ => {
                                let _ = std::fs::remove_file(archivo);
                                return Ok(());
                            }
                        };
                        h.abierto(&chat, &id)?;
                        self.manda_mensaje(&chat, &id)?;
                        self.tx.manda(Evento::UnaVez { chat, id, tipo: que, archivo });
                    }
                    Err(e) => self.tx.manda(Evento::Aviso(e)),
                }
            }
            Interno::Grupo(g) => {
                let Some(h) = &self.h else { return Ok(()) };
                let GrupoCrudo { chat, nombre, descripcion, cerrado, todos_agregan, solo_admins, aprobar, temporal, esperan, gente } = *g;
                if let Some(n) = &nombre {
                    self.chats_sucios |= h.nombra(&chat, n, Origen::Guardado)?;
                }
                let mut v = vec![];
                for (jid, otro, admin, creador) in gente {
                    if let Some(o) = &otro {
                        h.une(&jid, o)?;
                        h.une(o, &jid)?;
                    }
                    let yo = h.canonico(&jid)? == self.yo;
                    v.push(Persona { nombre: if yo { "Tú".into() } else { h.nombre(&jid)? }, jid, admin, creador, yo });
                }
                v.sort_by_key(|p| (!p.admin, crate::historial::sin_tildes(&p.nombre)));
                let soy = v.iter().find(|p| p.yo);
                self.chats_sucios |= h.pon_marca(&chat, FUERA, soy.is_none() && !v.is_empty())?;
                h.pon_temporal(&chat, temporal)?;
                let soy_admin = soy.is_some_and(|p| p.admin);
                let mut m: Vec<_> = v.iter().filter(|p| !p.yo).map(|p| (p.jid.clone(), p.nombre.clone())).collect();
                m.sort_by_key(|x| crate::historial::sin_tildes(&x.1));
                // La gente del grupo abierto, sin pasarse en los enormes.
                let caras: Vec<String> = if chat == self.abierto { m.iter().take(150).map(|p| p.0.clone()).collect() } else { vec![] };
                for (j, _) in &m {
                    self.cola.grupo.insert(h.canonico(j)?, chat.clone());
                }
                self.tx.manda(Evento::Miembros { chat: chat.clone(), quienes: m });
                self.encola_fotos(caras, Some(&chat))?;
                self.chats_sucios |= self.resuelve()?;
                let Some(h) = &self.h else { return Ok(()) };
                self.tx.manda(Evento::Grupo(Box::new(Grupo {
                    nombre: h.nombre(&chat)?,
                    chat,
                    descripcion,
                    soy_admin,
                    puedo_editar: soy_admin || (soy.is_some() && !cerrado),
                    puedo_agregar: soy_admin || (soy.is_some() && todos_agregan),
                    solo_admins,
                    cerrado,
                    todos_agregan,
                    aprobar,
                    temporal,
                    esperan: esperan.into_iter().map(|j| h.nombre(&j).map(|n| (j, n))).collect::<rusqlite::Result<_>>()?,
                    gente: v,
                })));
            }
            Interno::GrupoCambiado { chat, foto, nota } => {
                if let Some(n) = nota {
                    self.tx.manda(Evento::Aviso(n));
                }
                if let Some(h) = self.h.as_ref().filter(|_| foto) {
                    let vieja = h.foto(&chat)?.and_then(|f| f.1);
                    h.pon_foto(&chat, 0, vieja.as_deref())?;
                    let _ = std::fs::remove_file(self.carpeta.join("fotos").join(format!("{}-grande.jpg", huella(&chat))));
                    self.pide_foto(chat.clone(), false)?;
                }
                self.pide_grupo(chat, false)?;
            }
            Interno::GrupoCreado { chat, nombre, faltan } => {
                let Some(h) = &self.h else { return Ok(()) };
                h.nombra(&chat, &nombre, Origen::Guardado)?;
                h.pon_marca(&chat, FUERA, false)?;
                h.toca(&chat, ahora())?;
                self.chats_sucios = true;
                if faltan > 0 {
                    let quienes = if faltan == 1 { "A una persona no se la pudo".to_owned() } else { format!("A {faltan} personas no se las pudo") };
                    self.tx.manda(Evento::Aviso(format!("{quienes} agregar. Puedes mandarle el enlace del grupo.")));
                }
                self.tx.manda(Evento::ChatListo { jid: chat });
            }
            Interno::Fuera(chat) => {
                if let Some(h) = &self.h {
                    h.pon_marca(&chat, FUERA, true)?;
                    self.chats_sucios = true;
                    self.tx.manda(Evento::Aviso("Saliste del grupo. Sus mensajes siguen aquí hasta que elimines el chat.".into()));
                }
            }
            Interno::Parejas { pares, chats } => {
                if let Some(h) = &self.h {
                    for (lid, pn) in &pares {
                        self.chats_sucios |= h.une(lid, pn)?;
                    }
                    // Quizá era de alguien que puso un estado.
                    self.estados_sucios |= !pares.is_empty();
                }
                self.chats_sucios |= self.resuelve()?;
                self.pregunta_grupos(chats);
            }
            Interno::Enlace(enlace) => self.tx.manda(Evento::Enlace { enlace }),
            Interno::ChatNuevo { jid, lid } => {
                let Some(h) = &self.h else { return Ok(()) };
                if let Some(l) = lid {
                    h.une(&l, &jid)?;
                }
                self.tx.manda(Evento::ChatListo { jid });
            }
            Interno::Borrado { chat, id } => {
                let Some(h) = &self.h else { return Ok(()) };
                let a = h.elimina(&chat, &id)?;
                borra_medio(&self.carpeta, a);
                self.hojas_sucias = true;
                self.manda_mensaje(&chat, &id)?;
            }
            Interno::Editado { chat, id, texto, menciones } => {
                let Some(h) = &self.h else { return Ok(()) };
                h.edita(&chat, &id, &texto, &menciones)?;
                self.manda_mensaje(&chat, &id)?;
            }
            Interno::Foto { jid, grande, res } => {
                self.en_curso.remove(&format!("foto|{grande}|{jid}"));
                let con_red = *self.conectado.borrow();
                let Some(h) = &self.h else { return Ok(()) };
                if let Err(SinFoto { freno: Some(s), .. }) = &res {
                    self.cola.frena(*s, tokio::time::Instant::now());
                }
                match res {
                    Ok(Some(archivo)) if grande => self.tx.manda(Evento::FotoGrande { jid, archivo }),
                    Ok(None) if grande => self.tx.manda(Evento::Aviso("No tiene foto o no deja verla".into())),
                    Err(e) if grande => self.tx.manda(Evento::Aviso(format!("No se pudo traer la foto: {}", e.motivo))),
                    Ok(a) => {
                        h.pon_foto(&jid, ahora(), a.as_deref())?;
                        self.cola.lista(&jid);
                        if let Some(archivo) = a {
                            self.dice_foto(&jid, archivo)?;
                        }
                    }
                    Err(e) => {
                        log::debug!("foto de perfil: {}", e.motivo);
                        // Si fue la conexión o WhatsApp pidió calma, no es culpa de esta.
                        if con_red && e.freno.is_none() { self.cola.falla(&jid, tokio::time::Instant::now()) } else { self.cola.pon(&jid, tokio::time::Instant::now()) }
                    }
                }
            }
            Interno::Asuntos(v) => {
                let Some(h) = &self.h else { return Ok(()) };
                let mut lugares = vec![];
                for (j, n, l) in v {
                    if let Some(n) = n {
                        self.chats_sucios |= h.nombra(&j, &n, Origen::Guardado)?;
                    }
                    lugares.extend(l.map(|l| (j, l)));
                }
                self.chats_sucios |= h.pon_comunidades(&lugares)?;
            }
            Interno::Cambiado { chat, cambio } => {
                self.aplica(chat, cambio)?;
            }
            Interno::ReaccionFallida { chat, id } => {
                if let Some(h) = &self.h {
                    h.reacciona(&chat, &id, &self.yo, "")?;
                    self.manda_mensaje(&chat, &id)?;
                    self.tx.manda(Evento::Aviso("La reacción no se envió".into()));
                }
            }
        }
        Ok(())
    }

    fn lote(&mut self, l: Lote) -> Db {
        let Some(h) = &mut self.h else { return Ok(()) };
        let (avance, a_pedido) = (l.avance, l.a_pedido);
        let mut hay_estados = false;
        h.lote(|h| {
            for (lid, pn) in &l.alias {
                h.une(lid, pn)?;
            }
            for (j, n, o) in &l.nombres {
                h.nombra(j, n, *o)?;
            }
            for c in &l.chats {
                let j = h.canonico(&c.jid)?;
                h.toca(&j, c.hora)?;
                if j != c.jid {
                    h.pon_envio(&j, &c.jid)?;
                }
                if !a_pedido {
                    h.pon_sin_leer(&j, c.sin_leer)?;
                    h.pon_temporal(&j, c.temporal)?;
                    h.marca(&j, Marca::Fijado, c.fijado)?;
                    h.marca(&j, Marca::Archivado, c.archivado)?;
                    h.silencia(&j, c.silencio)?;
                    if c.marcado {
                        h.pon_marca(&j, NO_LEIDO, true)?;
                    }
                }
            }
            hay_estados = l.mensajes.iter().any(|m| m.chat == ESTADOS);
            for mut m in l.mensajes {
                m.chat = h.canonico(&m.chat)?;
                h.guarda(&m)?;
            }
            for (c, id, quien, v, hora) in &l.votos {
                h.vota(&h.canonico(c)?, id, &h.canonico(quien)?, v, *hora)?;
            }
            for (c, id, quien, e) in &l.reacciones {
                h.reacciona(&h.canonico(c)?, id, &h.canonico(quien)?, e)?;
            }
            Ok(())
        })?;
        self.chats_sucios = true;
        self.estados_sucios |= hay_estados;
        self.resuelve()?;
        self.manda_contactos()?;
        if a_pedido {
            self.tx.manda(Evento::HistorialListo);
        } else if let Some(p) = avance {
            self.tx.manda(Evento::Sincronizando((p < 100).then_some(p)));
        }
        Ok(())
    }
}

fn puesto(h: &whatsapp_rust::GroupHierarchy) -> Option<Puesto> {
    use whatsapp_rust::{GroupHierarchy as H, SubgroupKind};
    match h {
        H::Community => Some(Puesto::Padre),
        H::Subgroup { parent, kind: SubgroupKind::Announcement } => Some(Puesto::Avisos { de: parent.to_non_ad_string() }),
        H::Subgroup { parent, .. } => Some(Puesto::Grupo { de: parent.to_non_ad_string() }),
        _ => None,
    }
}

impl GrupoCrudo {
    fn de(chat: String, m: whatsapp_rust::GroupMetadata) -> Self {
        GrupoCrudo {
            chat,
            nombre: m.subject,
            descripcion: m.description.unwrap_or_default(),
            cerrado: m.is_locked,
            todos_agregan: m.member_add_mode == Some(whatsapp_rust::MemberAddMode::AllMemberAdd),
            solo_admins: m.is_announcement,
            aprobar: m.membership_approval,
            temporal: m.ephemeral.and_then(|e| e.expiration).unwrap_or(0),
            esperan: vec![],
            gente: m
                .participants
                .into_iter()
                .map(|p| {
                    use whatsapp_rust::ParticipantType as T;
                    (p.jid.to_non_ad_string(), p.phone_number.or(p.lid).map(|x| x.to_non_ad_string()), p.participant_type.is_admin(), p.participant_type == T::SuperAdmin)
                })
                .collect(),
        }
    }
}

/// Lo que hace quien administra un grupo.
async fn administra(cli: &Arc<Client>, j: &Jid, chat: &str, c: CambioGrupo) -> Result<Interno, String> {
    let g = cli.groups();
    let e = |e: whatsapp_rust::GroupError| e.to_string();
    let quien = |q: &str| q.parse::<Jid>().map_err(|e| e.to_string());
    let (mut nota, mut foto) = (None, false);
    let r = match c {
        CambioGrupo::Nombre(n) => {
            g.set_subject(j, whatsapp_rust::GroupSubject::new(n.trim()).map_err(|_| "ese nombre es demasiado largo".to_owned())?).await.map_err(e)?;
            vec![]
        }
        CambioGrupo::Foto(ruta) => {
            let d = tokio::task::spawn_blocking(move || foto_cuadrada(&ruta)).await.map_err(|e| e.to_string())??;
            g.set_profile_picture(j, d).await.map_err(e)?;
            foto = true;
            vec![]
        }
        CambioGrupo::Agregar(v) => g.add_participants(j, &v.iter().map(|q| quien(q)).collect::<Result<Vec<_>, _>>()?).await.map_err(e)?,
        CambioGrupo::Sacar(q) => g.remove_participants(j, &[quien(&q)?]).await.map_err(e)?,
        CambioGrupo::Admin(q, true) => g.promote_participants(j, &[quien(&q)?]).await.map_err(e)?,
        CambioGrupo::Admin(q, false) => g.demote_participants(j, &[quien(&q)?]).await.map_err(e)?,
        CambioGrupo::Enlace { nuevo } => return g.get_invite_link(j, nuevo).await.map(Interno::Enlace).map_err(e),
        CambioGrupo::Descripcion(t) => {
            let t = t.trim();
            let d = if t.is_empty() { None } else { Some(whatsapp_rust::GroupDescription::new(t).map_err(|_| "esa descripción es demasiado larga".to_owned())?) };
            g.set_description(j, d, whatsapp_rust::PreviousDescription::Resolve).await.map_err(e)?;
            vec![]
        }
        CambioGrupo::SoloAdmins(si) => g.set_announce(j, si).await.map(|_| vec![]).map_err(e)?,
        CambioGrupo::Cerrado(si) => g.set_locked(j, si).await.map(|_| vec![]).map_err(e)?,
        CambioGrupo::TodosAgregan(si) => {
            use whatsapp_rust::MemberAddMode as Q;
            g.set_member_add_mode(j, if si { Q::AllMemberAdd } else { Q::AdminAdd }).await.map(|_| vec![]).map_err(e)?
        }
        CambioGrupo::Aprobar(si) => {
            use whatsapp_rust::MembershipApprovalMode as Q;
            g.set_membership_approval(j, if si { Q::On } else { Q::Off }).await.map(|_| vec![]).map_err(e)?
        }
        CambioGrupo::Temporal(s) => g.set_ephemeral(j, s).await.map(|_| vec![]).map_err(e)?,
        CambioGrupo::Entra(q, true) => g.approve_membership_requests(j, &[quien(&q)?]).await.map_err(e)?,
        CambioGrupo::Entra(q, false) => g.reject_membership_requests(j, &[quien(&q)?]).await.map_err(e)?,
        CambioGrupo::Salir => {
            g.leave(j).await.map_err(e)?;
            return Ok(Interno::Fuera(chat.to_owned()));
        }
    };
    if let Some(f) = r.iter().find(|p| !p.is_ok()) {
        nota = Some(no_se_pudo(f.error.as_deref().unwrap_or("")));
    }
    Ok(Interno::GrupoCambiado { chat: chat.to_owned(), foto, nota })
}

/// Por qué no se pudo con una persona, según el código de WhatsApp.
fn no_se_pudo(codigo: &str) -> String {
    match codigo {
        "401" => "Esa persona te tiene bloqueado".into(),
        "403" => "Esa persona no deja que la agreguen: mándale el enlace del grupo".into(),
        "404" => "Esa persona ya no está en el grupo o no tiene WhatsApp".into(),
        "408" => "Salió hace poco: solo puede volver con el enlace".into(),
        "409" => "Ya está en el grupo".into(),
        c => format!("WhatsApp no aceptó el cambio (código {c})"),
    }
}

/// Una imagen cualquiera, como la quiere WhatsApp para la foto de un grupo.
fn foto_cuadrada(ruta: &Path) -> Result<Vec<u8>, String> {
    use image::ImageDecoder;
    let mal = |e: image::ImageError| format!("no se pudo leer la imagen ({e})");
    let mut d = image::ImageReader::open(ruta).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string())?.into_decoder().map_err(mal)?;
    let giro = d.orientation().map_err(mal)?;
    let mut i = image::DynamicImage::from_decoder(d).map_err(mal)?;
    i.apply_orientation(giro);
    let l = i.width().min(i.height());
    if l == 0 {
        return Err("la imagen está vacía".into());
    }
    let i = i.crop_imm((i.width() - l) / 2, (i.height() - l) / 2, l, l);
    let i = if l > 640 { i.resize_exact(640, 640, image::imageops::FilterType::Triangle) } else { i };
    let mut v = std::io::Cursor::new(vec![]);
    i.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, 88)).map_err(mal)?;
    Ok(v.into_inner())
}

/// Un cambio sobre un chat vale hasta su último mensaje de aquí: el teléfono
/// conserva lo que llegó después.
fn hasta_aqui(j: &Jid, (id, mio, hora, autor): &(String, bool, i64, String)) -> Option<whatsapp_rust::SyncActionMessageRange> {
    let autor: Option<Jid> = autor.parse().ok().filter(|_| j.is_group() && !mio);
    let r = MessageRef::new(j, MessageId::new(id).ok()?, autor.as_ref(), *mio).ok()?;
    Some(whatsapp_rust::message_range(*hora, None, [(r, *hora)]))
}

/// Vacía la carpeta de lo que se ve una vez, por si algo quedó de antes.
fn limpia_vistas(v: &Path) -> PathBuf {
    for f in std::fs::read_dir(v).into_iter().flatten().flatten() {
        if f.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(f.path());
        }
    }
    v.to_owned()
}

/// Lo descargable de un mensaje reenviado, para poder bajarlo de nuevo.
fn h_crudo(m: &wa::Message, t: Tipo) -> Vec<u8> {
    if t.tiene_archivo() || matches!(t, Tipo::Contacto | Tipo::Ubicacion) { m.encode_to_vec() } else { vec![] }
}

/// La cita y a quién nombra el texto, juntos.
fn con_quien(cita: Option<wa::ContextInfo>, nombra: Vec<String>) -> Option<Box<wa::ContextInfo>> {
    if cita.is_none() && nombra.is_empty() {
        return None;
    }
    let mut x = cita.unwrap_or_default();
    x.mentioned_jid = nombra;
    Some(Box::new(x))
}

fn con_menciones(texto: String, menciones: Vec<String>) -> wa::Message {
    if menciones.is_empty() {
        return wa::Message::text(texto);
    }
    let mut x = wa::ContextInfo::default();
    x.mentioned_jid = menciones;
    wa::Message::text_with_context(texto, x)
}

/// Solo borra lo que descargó la app. Un archivo enviado desde tus carpetas
/// es tuyo y no se toca.
fn borra_medio(carpeta: &Path, a: Option<PathBuf>) {
    if let Some(a) = a.filter(|a| a.starts_with(carpeta.join("medios"))) {
        let _ = std::fs::remove_file(a);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const YO: &str = "573009@s.whatsapp.net";
    const ANA: &str = "573001@s.whatsapp.net";
    const ANA_LID: &str = "999@lid";
    const GRUPO: &str = "120363@g.us";

    /// Un núcleo completo, con cliente real pero sin conectar.
    async fn nucleo(dir: &Path) -> (Nucleo, std::sync::mpsc::Receiver<Evento>, mpsc::UnboundedReceiver<Interno>, mpsc::UnboundedReceiver<Envio>) {
        let almacen = SqliteStore::open(&dir.join("s.db").to_string_lossy()).await.unwrap();
        let bot = Bot::builder().with_backend(almacen).build().await.unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let (itx, irx) = mpsc::unbounded_channel();
        let (etx, erx) = mpsc::unbounded_channel();
        let mut h = Historial::en_memoria().unwrap();
        h.yo = YO.into();
        let n = Nucleo {
            tx: Emisor { tx, despierta: Default::default() },
            itx,
            etx,
            cli: bot.client(),
            conectado: watch::channel(true).0,
            carpeta: dir.to_owned(),
            vistas: dir.join("vistas"),
            h: Some(h),
            yo: YO.into(),
            abierto: String::new(),
            foco: true,
            codigo_hasta: None,
            chats_sucios: false,
            estados_sucios: false,
            contactos_sucios: false,
            bajadas: Arc::new(Semaphore::new(1)),
            fotos: Arc::new(Semaphore::new(1)),
            en_curso: HashSet::new(),
            hojas: Default::default(),
            hojas_sucias: false,
            por_leer: VecDeque::new(),
            sin_nombre: Default::default(),
            preguntados: Default::default(),
            turno: Arc::new(Semaphore::new(1)),
            proximo: None,
            cola: Cola::nueva(tokio::time::Instant::now()),
        };
        (n, rx, irx, erx)
    }

    fn llega(chat: &str, de: &str, alt: Option<&str>, mio: bool, id: &str, m: wa::Message) -> InboundMessage {
        let mut i = MessageInfo { id: id.into(), ..Default::default() };
        i.source.chat = chat.parse().unwrap();
        i.source.sender = de.parse().unwrap();
        i.source.is_from_me = mio;
        i.source.is_group = chat.ends_with("@g.us");
        i.source.sender_alt = alt.map(|a| a.parse().unwrap());
        i.push_name = "ana ✨".into();
        i.timestamp = whatsapp_rust::Timestamp::from_secs(ahora()).unwrap();
        InboundMessage::builder().message(Arc::new(m)).info(Arc::new(i)).build()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn un_contacto_que_llega_por_lid_queda_en_un_solo_chat() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, _rx, _i, _e) = nucleo(d.path()).await;
        // Primero por teléfono, luego por su otra identidad.
        n.recibe(&llega(ANA, "573001:4@s.whatsapp.net", None, false, "A", wa::Message::text("uno"))).await.unwrap();
        n.recibe(&llega(ANA_LID, "999:4@lid", Some(ANA), false, "B", wa::Message::text("dos"))).await.unwrap();
        let h = n.h.as_ref().unwrap();
        let c = h.chats().unwrap();
        assert_eq!((c.len(), c[0].jid.as_str(), c[0].nombre.as_str(), c[0].sin_leer), (1, ANA, "ana ✨", 2));
        assert_eq!(h.pagina(ANA, None, 9).unwrap().len(), 2);
        assert_eq!(h.envio(ANA).unwrap(), ANA_LID, "se le responde por donde escribió");
        // Contestar desde el teléfono lo da por leído.
        n.recibe(&llega(ANA_LID, YO, None, true, "C", wa::Message::text("voy"))).await.unwrap();
        assert_eq!(n.h.as_ref().unwrap().chats().unwrap()[0].sin_leer, 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn nadie_edita_ni_borra_lo_de_otro() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, _rx, _i, _e) = nucleo(d.path()).await;
        n.recibe(&llega(GRUPO, ANA, None, false, "A", wa::Message::text("original"))).await.unwrap();
        let cambio = |t: wa::message::protocol_message::Type, id: &str| {
            let mut k = wa::MessageKey::default();
            k.id = Some(id.into());
            let mut p = wa::message::ProtocolMessage::default();
            p.key = MessageField::some(k);
            p.r#type = Some(t);
            p.edited_message = MessageField::some(wa::Message::text("cambiado"));
            let mut m = wa::Message::default();
            m.protocol_message = MessageField::some(p);
            m
        };
        use wa::message::protocol_message::Type as T;
        n.recibe(&llega(GRUPO, "573002@s.whatsapp.net", None, false, "X", cambio(T::MESSAGE_EDIT, "A"))).await.unwrap();
        assert_eq!(n.h.as_ref().unwrap().mensaje(GRUPO, "A").unwrap().unwrap().texto, "original");
        n.recibe(&llega(GRUPO, ANA, None, false, "Y", cambio(T::MESSAGE_EDIT, "A"))).await.unwrap();
        let m = n.h.as_ref().unwrap().mensaje(GRUPO, "A").unwrap().unwrap();
        assert!(m.texto == "cambiado" && m.editado);
        // En un chat de a dos, el otro no puede borrar lo mío.
        n.recibe(&llega(ANA, YO, None, true, "M", wa::Message::text("mío"))).await.unwrap();
        n.recibe(&llega(ANA, ANA, None, false, "Z", cambio(T::REVOKE, "M"))).await.unwrap();
        assert_eq!(n.h.as_ref().unwrap().mensaje(ANA, "M").unwrap().unwrap().texto, "mío");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn los_estados_y_canales_no_se_cuelan_en_los_chats() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, _rx, _i, _e) = nucleo(d.path()).await;
        for c in ["status@broadcast", "12@newsletter"] {
            n.recibe(&llega(c, ANA, None, false, "A", wa::Message::text("x"))).await.unwrap();
        }
        assert!(n.h.as_ref().unwrap().chats().unwrap().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn los_estados_llegan_se_ven_y_se_borran() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, _e) = nucleo(d.path()).await;
        n.conectado.send_replace(false);
        n.recibe(&llega(ESTADOS, ANA_LID, Some(ANA), false, "A", wa::Message::text("en la playa"))).await.unwrap();
        n.recibe(&llega(ESTADOS, YO, None, true, "B", wa::Message::text("el mío"))).await.unwrap();
        assert!(n.estados_sucios && !n.chats_sucios);
        n.manda_estados().unwrap();
        let ultimos = |rx: &std::sync::mpsc::Receiver<Evento>| rx.try_iter().filter_map(|e| if let Evento::Estados(v) = e { Some(v) } else { None }).last().unwrap();
        let v = ultimos(&rx);
        assert_eq!(v.iter().map(|m| (m.autor.as_str(), m.mio)).collect::<Vec<_>>(), [(ANA, false), (YO, true)]);
        assert_eq!(v[0].caduca - v[0].hora, DURA_ESTADO);
        n.orden(Orden::EstadoVisto { id: "A".into() }).unwrap();
        n.manda_estados().unwrap();
        assert_eq!(ultimos(&rx)[0].entrega, Entrega::Leido);
        // Solo quien lo puso lo borra.
        let borra = |id: &str| {
            let mut k = wa::MessageKey::default();
            k.id = Some(id.into());
            let mut p = wa::message::ProtocolMessage::default();
            p.key = MessageField::some(k);
            p.r#type = Some(wa::message::protocol_message::Type::REVOKE);
            let mut m = wa::Message::default();
            m.protocol_message = MessageField::some(p);
            m
        };
        n.recibe(&llega(ESTADOS, "573002@s.whatsapp.net", None, false, "X", borra("A"))).await.unwrap();
        assert_eq!(n.h.as_ref().unwrap().estados(ahora()).unwrap().len(), 2);
        n.recibe(&llega(ESTADOS, ANA, None, false, "Y", borra("A"))).await.unwrap();
        assert_eq!(n.h.as_ref().unwrap().estados(ahora()).unwrap().len(), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn sincroniza_el_historial_del_telefono() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, mut irx, _e) = nucleo(d.path()).await;
        let mut hs = wa::HistorySync::default();
        let mut conv = |id: &str, otro: Option<&str>, nombre: Option<&str>, sin_leer: u32, cuantos: i64| {
            let mut c = wa::Conversation::default();
            c.id = id.into();
            c.pn_jid = otro.map(Into::into);
            c.name = nombre.map(Into::into);
            c.unread_count = Some(sin_leer);
            c.conversation_timestamp = Some((ahora() - 5) as u64);
            for i in 0..cuantos {
                let mut k = wa::MessageKey::default();
                k.id = Some(format!("{id}{i}"));
                k.from_me = Some(i % 2 == 0);
                k.remote_jid = Some(id.into());
                let mut w = wa::WebMessageInfo::default();
                w.key = MessageField::some(k);
                w.participant = (id.ends_with("@g.us") && i % 2 == 1).then(|| ANA_LID.into());
                w.push_name = (i % 2 == 1).then(|| "ana ✨".into());
                w.message = MessageField::some(wa::Message::text(format!("m{i}")));
                w.message_timestamp = Some((ahora() - 5000 + i) as u64);
                w.status = Some(wa::web_message_info::Status::READ);
                let mut x = wa::HistorySyncMsg::default();
                x.message = MessageField::some(w);
                c.messages.push(x);
            }
            hs.conversations.push(c);
        };
        conv(ANA_LID, Some(ANA), Some("Ana García"), 2, 1000);
        conv(GRUPO, None, Some("Los de siempre"), 0, 30);
        conv("status@broadcast", None, None, 0, 3);
        // Los estados vienen aparte: uno vigente, uno vencido y uno sin autor.
        for (id, hace, de) in [("E1", 60, Some(ANA_LID)), ("E2", DURA_ESTADO + 60, Some(ANA_LID)), ("E3", 60, None)] {
            let mut k = wa::MessageKey::default();
            k.id = Some(id.into());
            k.remote_jid = Some(ESTADOS.into());
            k.participant = de.map(Into::into);
            let mut w = wa::WebMessageInfo::default();
            w.key = MessageField::some(k);
            w.message = MessageField::some(wa::Message::text("estado"));
            w.message_timestamp = Some((ahora() - hace) as u64);
            hs.status_v3_messages.push(w);
        }
        hs.progress = Some(40);
        let crudo = hs.encode_to_vec();
        let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
        std::io::Write::write_all(&mut z, &crudo).unwrap();
        let x = LazyHistorySync::new(z.finish().unwrap().into(), crudo.len(), 0, Some(0), Some(40));
        lee_historial(&x, YO, &n.itx);
        let mut lotes = 0;
        while let Ok(i) = irx.try_recv() {
            n.interno(i).unwrap();
            lotes += 1;
        }
        assert!(lotes >= 2, "se guarda por partes");
        let h = n.h.as_ref().unwrap();
        let c = h.chats().unwrap();
        assert_eq!(c.len(), 2);
        let ana = c.iter().find(|c| c.jid == ANA).unwrap();
        assert_eq!((ana.nombre.as_str(), ana.sin_leer), ("Ana García", 2));
        assert_eq!(h.pagina(ANA, None, 5000).unwrap().len(), 1000);
        assert_eq!(h.estados(ahora()).unwrap().iter().map(|m| (m.id.as_str(), m.autor.as_str())).collect::<Vec<_>>(), [("E1", ANA)]);
        assert_eq!(h.mensaje(ANA, &format!("{ANA_LID}0")).unwrap().unwrap().entrega, Entrega::Leido);
        let g = c.iter().find(|c| c.grupo).unwrap();
        assert_eq!((g.de.as_str(), g.resumen.as_str()), ("Ana", "m29"));
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Sincronizando(Some(40)))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn enviar_queda_pendiente_y_se_puede_reintentar() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, _rx, _i, mut erx) = nucleo(d.path()).await;
        n.recibe(&llega(ANA_LID, ANA_LID, Some(ANA), false, "A", { let mut m = wa::Message::text("hola"); m.set_ephemeral_expiration(86400); m })).await.unwrap();
        n.orden(Orden::Texto { chat: ANA.into(), texto: "  qué más  ".into(), cita: Some("A".into()), menciones: vec![] }).unwrap();
        let e = erx.try_recv().unwrap();
        assert_eq!((e.destino.to_string().as_str(), e.temporal), (ANA_LID, 86400), "respeta los mensajes temporales del chat");
        let x = e.cita.unwrap();
        assert_eq!(x.stanza_id.as_deref(), Some("A"));
        assert_eq!(x.quoted_message.as_option().unwrap().text_content(), Some("Mensaje temporal"), "no copia lo temporal en la cita");
        let h = n.h.as_ref().unwrap();
        let m = h.mensaje(ANA, &e.id).unwrap().unwrap();
        assert_eq!((m.texto.as_str(), m.entrega), ("qué más", Entrega::Pendiente));
        n.interno(Interno::Enviado { chat: ANA.into(), id: e.id.clone(), res: Err("sin red".into()) }).unwrap();
        assert_eq!(n.h.as_ref().unwrap().mensaje(ANA, &e.id).unwrap().unwrap().entrega, Entrega::Fallo);
        n.orden(Orden::Reintentar { chat: ANA.into(), id: e.id.clone() }).unwrap();
        assert_eq!(erx.try_recv().unwrap().id, e.id, "con el mismo identificador, para no duplicar");
        n.interno(Interno::Enviado { chat: ANA.into(), id: e.id.clone(), res: Ok(None) }).unwrap();
        assert_eq!(n.h.as_ref().unwrap().mensaje(ANA, &e.id).unwrap().unwrap().entrega, Entrega::Enviado);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn reenvia_y_menciona() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, mut erx) = nucleo(d.path()).await;
        n.recibe(&llega(GRUPO, ANA, None, false, "A", wa::Message::text("mira @573009"))).await.unwrap();
        n.recibe(&llega(GRUPO, ANA, None, false, "B", { let mut m = wa::Message::text("secreto"); m.set_ephemeral_expiration(60); m })).await.unwrap();
        n.orden(Orden::Reenviar { chat: GRUPO.into(), id: "A".into(), a: vec![ANA.into(), GRUPO.into()] }).unwrap();
        for quien in [ANA, GRUPO] {
            let e = erx.try_recv().unwrap();
            assert_eq!((e.chat.as_str(), e.id == "A"), (quien, false));
            let Que::Listo(m) = e.que else { panic!("no se vuelve a subir") };
            assert_eq!(m.text_content(), Some("mira @573009"));
            assert_eq!(m.extended_text_message.as_option().and_then(|x| x.context_info.as_option()).and_then(|c| c.is_forwarded), Some(true));
        }
        n.orden(Orden::Reenviar { chat: GRUPO.into(), id: "B".into(), a: vec![ANA.into()] }).unwrap();
        assert!(erx.try_recv().is_err() && rx.try_iter().any(|e| matches!(e, Evento::Aviso(_))), "lo temporal no se reenvía");
        n.orden(Orden::Texto { chat: GRUPO.into(), texto: "@573001 ven".into(), cita: None, menciones: vec![ANA.into()] }).unwrap();
        let Que::Listo(m) = erx.try_recv().unwrap().que else { panic!() };
        assert_eq!(m.extended_text_message.as_option().unwrap().context_info.as_option().unwrap().mentioned_jid, [ANA]);
    }

    fn nombra(t: &str, a: &[&str]) -> wa::Message {
        con_menciones(t.into(), a.iter().map(|x| x.to_string()).collect())
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn los_programados_salen_una_vez_y_a_tiempo() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, mut erx) = nucleo(d.path()).await;
        let pon = |n: &mut Nucleo, t: &str, en: i64| n.orden(Orden::Programar { chat: ANA.into(), texto: t.into(), cita: None, menciones: vec![], hora: ahora() + en }).unwrap();
        pon(&mut n, "luego", 3600);
        assert!(erx.try_recv().is_err() && n.proximo.is_some_and(|p| p > ahora() + 3500));
        // Se cae la conexión justo a la hora: espera y sale al volver.
        n.conectado.send_replace(false);
        pon(&mut n, "ya", 0);
        n.limpia().unwrap();
        assert!(erx.try_recv().is_err());
        n.conectado.send_replace(true);
        n.programados(true).unwrap();
        assert!(matches!(erx.try_recv().unwrap().que, Que::Listo(m) if m.text_content() == Some("ya")));
        n.programados(true).unwrap();
        assert!(erx.try_recv().is_err(), "una sola vez");
        // Con más de diez minutos de atraso no sale solo.
        rx.try_iter().for_each(drop);
        pon(&mut n, "tarde", -700);
        assert!(erx.try_recv().is_err());
        let v: Vec<Evento> = rx.try_iter().collect();
        let p = v.iter().find_map(|e| if let Evento::Atrasado(p) = e { Some(p.clone()) } else { None }).unwrap();
        assert!(v.iter().any(|e| matches!(e, Evento::Programados(v) if v.len() == 2 && v[0].tarde && !v[1].tarde)));
        n.orden(Orden::Programado { n: p.n, que: ConProgramado::EnviaYa }).unwrap();
        n.orden(Orden::Programado { n: p.n, que: ConProgramado::EnviaYa }).unwrap();
        assert!(matches!(erx.try_recv().unwrap().que, Que::Listo(m) if m.text_content() == Some("tarde")));
        assert!(erx.try_recv().is_err());
        // Cancelar el último deja de esperar.
        let u = n.h.as_ref().unwrap().programados().unwrap()[0].n;
        n.orden(Orden::Programado { n: u, que: ConProgramado::Cancela }).unwrap();
        assert!(n.proximo.is_none() && matches!(rx.try_iter().last(), Some(Evento::Programados(v)) if v.is_empty()));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn las_menciones_llegan_con_nombre_aunque_sea_tarde() {
        const LUIS: &str = "48748013084890@lid";
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, mut irx, _e) = nucleo(d.path()).await;
        let dichos = |rx: &std::sync::mpsc::Receiver<Evento>| rx.try_iter().filter_map(|e| if let Evento::Nombres(v) = e { Some(v) } else { None }).flatten().collect::<Vec<_>>();
        n.recibe(&llega(GRUPO, "48748013080001@lid", Some(ANA), false, "A", nombra("@48748013080001 @5730020 @48748013084890", &["48748013080001@lid", "5730020@s.whatsapp.net", LUIS]))).await.unwrap();
        let v = dichos(&rx);
        assert!(v.contains(&(ANA.into(), "ana ✨".into())) && v.contains(&("5730020@s.whatsapp.net".into(), "+5730020".into())), "con nombre y con teléfono: {v:?}");
        assert!(!v.iter().any(|x| x.0 == LUIS || x.1.contains("48748013084890")), "de quien no se sabe no se inventa nada");
        // Se pregunta una sola vez, aunque salga en muchos mensajes.
        let Some(Interno::Parejas { pares, chats }) = irx.recv().await else { panic!("debía preguntar") };
        assert_eq!((pares.len(), chats), (0, vec![GRUPO.to_owned()]));
        n.recibe(&llega(GRUPO, ANA, None, false, "B", nombra("@48748013084890 otra vez", &[LUIS]))).await.unwrap();
        assert!(tokio::time::timeout(Duration::from_millis(200), irx.recv()).await.is_err() && n.sin_nombre.borrow().len() == 1);
        dichos(&rx);
        // Los datos del grupo traen su teléfono.
        let gente = vec![(LUIS.to_owned(), Some("57300700@s.whatsapp.net".to_owned()), false, false)];
        n.interno(Interno::Grupo(Box::new(GrupoCrudo { chat: GRUPO.into(), gente, ..Default::default() }))).unwrap();
        assert!(dichos(&rx).contains(&(LUIS.into(), "+57300700".into())) && n.sin_nombre.borrow().is_empty() && n.chats_sucios);
        // Y cuando escribe se sabe su nombre, con cualquiera de sus identidades.
        n.recibe(&llega(GRUPO, LUIS, None, false, "C", wa::Message::text("aquí estoy"))).await.unwrap();
        let v = dichos(&rx);
        for j in [LUIS, "57300700@s.whatsapp.net"] {
            assert!(v.contains(&(j.into(), "ana ✨".into())), "{j}: {v:?}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn aprovecha_lo_que_la_libreria_ya_sabe() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, mut irx, _e) = nucleo(d.path()).await;
        n.cli.add_lid_pn_mapping("48748013084890", "57300700", wacore::types::lid_pn::LearningSource::Usync).await.unwrap();
        n.recibe(&llega(GRUPO, ANA, None, false, "A", nombra("@48748013084890", &["48748013084890@lid"]))).await.unwrap();
        let i = irx.recv().await.unwrap();
        assert!(matches!(&i, Interno::Parejas { pares, chats } if pares.len() == 1 && chats.is_empty()), "sin molestar a WhatsApp");
        n.interno(i).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Nombres(v) if v.contains(&("48748013084890@lid".into(), "+57300700".into())))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn responder_no_pierde_a_quien_se_nombra() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, _rx, _i, mut erx) = nucleo(d.path()).await;
        n.recibe(&llega(GRUPO, ANA, None, false, "A", nombra("mira @48748013084890", &["48748013084890@lid"]))).await.unwrap();
        n.orden(Orden::Texto { chat: GRUPO.into(), texto: "@573001000 ven".into(), cita: Some("A".into()), menciones: vec!["573001000@s.whatsapp.net".into()] }).unwrap();
        let e = erx.try_recv().unwrap();
        let Que::Listo(m) = e.que else { panic!() };
        let x = junta(m.context_info(), *e.cita.unwrap());
        assert_eq!((x.stanza_id.as_deref(), &x.mentioned_jid[..]), (Some("A"), &["573001000@s.whatsapp.net".to_owned()][..]));
        assert_eq!(x.quoted_message.as_option().unwrap().context_info().unwrap().mentioned_jid, ["48748013084890@lid"]);
        // Reenviado sigue siendo una mención, y sigue diciendo «reenviado».
        n.orden(Orden::Reenviar { chat: GRUPO.into(), id: "A".into(), a: vec![ANA.into()] }).unwrap();
        let e = erx.try_recv().unwrap();
        let Que::Listo(m) = e.que else { panic!() };
        let x = junta(m.context_info(), *e.cita.unwrap());
        assert_eq!((x.is_forwarded, &x.mentioned_jid[..]), (Some(true), &["48748013084890@lid".to_owned()][..]));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn contestar_a_un_boton() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, _rx, _i, mut e) = nucleo(d.path()).await;
        use wa::message::buttons_message::{Button, button::ButtonText};
        let mut x = wa::message::ButtonsMessage::default();
        x.content_text = Some("¿Vienes?".into());
        let mut b = Button::default();
        let mut t = ButtonText::default();
        t.display_text = Some("Sí, voy".into());
        (b.button_id, b.button_text) = (Some("si".into()), MessageField::some(t));
        x.buttons.push(b);
        let mut m = wa::Message::default();
        m.buttons_message = MessageField::some(x);
        n.recibe(&llega(ANA, ANA, None, false, "B", m)).await.unwrap();
        // Uno que no existe no manda nada.
        n.orden(Orden::Pulsar { chat: ANA.into(), id: "B".into(), hoja: 0, boton: 5, fila: None }).unwrap();
        n.orden(Orden::Pulsar { chat: ANA.into(), id: "B".into(), hoja: 0, boton: 0, fila: Some((0, 0)) }).unwrap();
        assert!(e.try_recv().is_err());
        n.orden(Orden::Pulsar { chat: ANA.into(), id: "B".into(), hoja: 0, boton: 0, fila: None }).unwrap();
        let v = e.try_recv().unwrap();
        let si = |v: &Envio| matches!(&v.que, Que::Listo(m) if m.buttons_response_message.as_option().unwrap().selected_button_id.as_deref() == Some("si"));
        assert!(si(&v) && v.cita.as_ref().unwrap().stanza_id.as_deref() == Some("B"));
        // Si falla, se reintenta como respuesta y no como un texto suelto.
        n.interno(Interno::Enviado { chat: ANA.into(), id: v.id.clone(), res: Err("sin red".into()) }).unwrap();
        n.orden(Orden::Reintentar { chat: ANA.into(), id: v.id.clone() }).unwrap();
        assert!(si(&e.try_recv().unwrap()));
        n.interno(Interno::Enviado { chat: ANA.into(), id: v.id.clone(), res: Ok(None) }).unwrap();
        // Reenviarla lleva solo lo que dice.
        n.orden(Orden::Reenviar { chat: ANA.into(), id: v.id, a: vec![GRUPO.into()] }).unwrap();
        assert!(matches!(e.try_recv().unwrap().que, Que::Listo(m) if m.text_content() == Some("Sí, voy")));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn los_votos_se_descifran_y_se_reemplazan() {
        use wacore::poll::{compute_option_hash, encrypt_poll_vote_with_secret};
        let d = tempfile::tempdir().unwrap();
        let (mut n, _rx, _i, _e) = nucleo(d.path()).await;
        let secreto = [9u8; 32];
        let mut p = wa::message::PollCreationMessage::default();
        p.name = Some("¿Cuándo?".into());
        for t in ["Sábado", "Domingo"] {
            let mut o = wa::message::poll_creation_message::Option::default();
            o.option_name = Some(t.into());
            p.options.push(o);
        }
        let mut x = wa::MessageContextInfo::default();
        x.message_secret = Some(secreto.to_vec());
        let mut m = wa::Message::default();
        m.poll_creation_message = MessageField::some(p);
        m.message_context_info = MessageField::some(x);
        n.recibe(&llega(GRUPO, ANA, None, false, "P", m)).await.unwrap();
        const LEO: &str = "573002@s.whatsapp.net";
        let voto = |que: &[&str], hora: i64| {
            let huellas: Vec<Vec<u8>> = que.iter().map(|q| compute_option_hash(q).to_vec()).collect();
            let (carga, iv) = encrypt_poll_vote_with_secret(&huellas, &secreto, "P", ANA, LEO).unwrap();
            let mut v = wa::message::PollEncValue::default();
            (v.enc_payload, v.enc_iv) = (Some(carga), Some(iv.to_vec()));
            let mut k = wa::MessageKey::default();
            k.id = Some("P".into());
            let mut u = wa::message::PollUpdateMessage::default();
            (u.poll_creation_message_key, u.vote, u.sender_timestamp_ms) = (MessageField::some(k), MessageField::some(v), Some(hora));
            let mut m = wa::Message::default();
            m.poll_update_message = MessageField::some(u);
            m
        };
        let cuenta = |n: &Nucleo| match n.h.as_ref().unwrap().mensaje(GRUPO, "P").unwrap().unwrap().extra {
            Extra::Encuesta(e) => (e.cuenta(0), e.cuenta(1), e.mios.clone(), e.votable),
            _ => panic!("no es una encuesta"),
        };
        n.recibe(&llega(GRUPO, LEO, None, false, "V1", voto(&["Sábado", "Domingo"], 10))).await.unwrap();
        assert_eq!(cuenta(&n), (1, 1, vec![], true));
        n.recibe(&llega(GRUPO, LEO, None, false, "V2", voto(&["Domingo"], 20))).await.unwrap();
        n.recibe(&llega(GRUPO, LEO, None, false, "V0", voto(&["Sábado"], 5))).await.unwrap();
        assert_eq!(cuenta(&n), (0, 1, vec![], true), "un voto viejo que llega tarde no cuenta");
        // El de otra persona, firmado como si fuera de LEO, no se descifra.
        n.recibe(&llega(GRUPO, "573003@s.whatsapp.net", None, false, "V3", voto(&["Sábado"], 30))).await.unwrap();
        assert_eq!(cuenta(&n).0, 0);
        n.interno(Interno::Votado { chat: GRUPO.into(), id: "P".into(), opciones: vec![0] }).unwrap();
        assert_eq!(cuenta(&n), (1, 1, vec![0], true));
        assert_eq!(n.h.as_ref().unwrap().chats().unwrap()[0].sin_leer, 1, "un voto no es un mensaje sin leer");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn una_sola_vista_se_abre_una_vez_y_no_se_guarda() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, _e) = nucleo(d.path()).await;
        let foto = || {
            let mut i = wa::message::ImageMessage::default();
            i.view_once = Some(true);
            i.media_key = Some(vec![7; 32]);
            let mut m = wa::Message::default();
            m.image_message = MessageField::some(i);
            m
        };
        let estado = |n: &Nucleo, id: &str| match n.h.as_ref().unwrap().mensaje(ANA, id).unwrap().unwrap().extra {
            Extra::UnaVez { que, estado } => (que, estado),
            _ => panic!("no es de una sola vista"),
        };
        n.recibe(&llega(ANA, ANA, None, false, "A", foto())).await.unwrap();
        assert_eq!(estado(&n, "A"), (Tipo::Imagen, UnaVez::Aqui));
        assert_eq!((n.h.as_ref().unwrap().crudo(ANA, "A").unwrap(), n.h.as_ref().unwrap().reserva(ANA, "A").unwrap()), (None, None), "nada en la base");
        let f = n.vistas.join("x.jpg");
        std::fs::create_dir_all(&n.vistas).unwrap();
        std::fs::write(&f, "x").unwrap();
        n.interno(Interno::UnaVez { chat: ANA.into(), id: "A".into(), res: Ok(f.clone()) }).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::UnaVez { tipo: Tipo::Imagen, .. })));
        assert_eq!(estado(&n, "A").1, UnaVez::Abierta);
        // Lo que quede de una vez anterior se borra al empezar y al salir.
        limpia_vistas(&n.vistas);
        assert!(!f.exists());
        // Que llegue repetida no la vuelve a abrir.
        n.recibe(&llega(ANA, ANA, None, false, "A", foto())).await.unwrap();
        assert_eq!(estado(&n, "A").1, UnaVez::Abierta);
        // La que mandé yo, y la que solo va al teléfono, no se abren aquí.
        n.recibe(&llega(ANA, YO, None, true, "M", foto())).await.unwrap();
        let i = llega(ANA, ANA, None, false, "T", foto()).info.clone();
        n.recibe_vacio(&i).await.unwrap();
        assert_eq!((estado(&n, "M").1, estado(&n, "T").1), (UnaVez::Telefono, UnaVez::Telefono));
        // Eliminarla también suelta lo que había en memoria.
        n.recibe(&llega(ANA, ANA, None, false, "B", foto())).await.unwrap();
        let h = n.h.as_ref().unwrap();
        h.elimina(ANA, "B").unwrap();
        assert!(h.por_abrir(ANA, "B").is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn avisa_solo_lo_que_toca() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, _e) = nucleo(d.path()).await;
        let avisos = |rx: &std::sync::mpsc::Receiver<Evento>| rx.try_iter().filter_map(|e| if let Evento::Nuevo { titulo, texto, .. } = e { Some((titulo, texto)) } else { None }).collect::<Vec<_>>();
        n.recibe(&llega(ANA, ANA, None, false, "A", wa::Message::text("hola"))).await.unwrap();
        n.recibe(&llega(ANA, ANA, None, false, "A", wa::Message::text("hola"))).await.unwrap();
        assert_eq!(avisos(&rx), [("ana ✨".to_owned(), "hola".to_owned())], "uno solo aunque llegue repetido");
        n.recibe(&llega(ANA, YO, None, true, "B", wa::Message::text("mío"))).await.unwrap();
        n.interno(Interno::Cambiado { chat: ANA.into(), cambio: Cambio::Silencio(Silencio::Siempre) }).unwrap();
        n.recibe(&llega(ANA, ANA, None, false, "C", wa::Message::text("chss"))).await.unwrap();
        assert!(avisos(&rx).is_empty(), "ni lo propio ni lo silenciado");
        // Un silencio cumplido vuelve a avisar aunque nadie lo quite.
        n.interno(Interno::Cambiado { chat: ANA.into(), cambio: Cambio::Silencio(Silencio::Hasta(ahora() - 1)) }).unwrap();
        n.recibe(&llega(ANA, ANA, None, false, "D", wa::Message::text("ya"))).await.unwrap();
        assert_eq!(avisos(&rx).len(), 1);
        n.chats_sucios = false;
        n.limpia().unwrap();
        assert!(n.chats_sucios, "la lista se entera");
        // Sin conexión no se finge que se cambió.
        n.conectado.send_replace(false);
        n.orden(Orden::Chat { chat: ANA.into(), cambio: Cambio::Silencio(Silencio::Siempre) }).unwrap();
        assert!(!n.h.as_ref().unwrap().silenciado(ANA).unwrap() && rx.try_iter().any(|e| matches!(e, Evento::Aviso(_))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn un_grupo_con_quien_administra() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, _e) = nucleo(d.path()).await;
        n.recibe(&llega(GRUPO, ANA, None, false, "A", wa::Message::text("hola"))).await.unwrap();
        let g = |yo: Option<bool>, cerrado| {
            let mut gente = vec![("888@lid".to_owned(), Some("573002@s.whatsapp.net".to_owned()), false, false), (ANA_LID.to_owned(), Some(ANA.to_owned()), true, true)];
            gente.extend(yo.map(|a| ("777@lid".to_owned(), Some(YO.to_owned()), a, false)));
            Interno::Grupo(Box::new(GrupoCrudo { chat: GRUPO.into(), nombre: Some("Paseo".into()), cerrado, gente, ..Default::default() }))
        };
        let sale = |rx: &std::sync::mpsc::Receiver<Evento>| rx.try_iter().filter_map(|e| if let Evento::Grupo(g) = e { Some(*g) } else { None }).last().unwrap();
        n.interno(g(Some(false), true)).unwrap();
        let x = sale(&rx);
        assert_eq!((x.nombre.as_str(), x.gente[0].nombre.as_str(), x.gente[0].creador), ("Paseo", "ana ✨", true), "quien administra va primero");
        assert!(x.gente.iter().any(|p| p.yo && p.nombre == "Tú") && !x.soy_admin && !x.puedo_editar && !x.puedo_agregar);
        n.interno(g(Some(true), true)).unwrap();
        let x = sale(&rx);
        assert!(x.soy_admin && x.puedo_editar && x.puedo_agregar);
        let fuera = |n: &Nucleo| n.h.as_ref().unwrap().chats().unwrap()[0].fuera;
        assert!(!fuera(&n));
        n.interno(g(None, false)).unwrap();
        assert!(fuera(&n) && !sale(&rx).puedo_editar, "me sacaron");
        n.interno(g(Some(false), false)).unwrap();
        assert!(!fuera(&n) && sale(&rx).puedo_editar);
        n.interno(Interno::Fuera(GRUPO.into())).unwrap();
        assert!(fuera(&n));
        n.orden(Orden::ChatDe { jid: ANA_LID.into() }).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::ChatListo { jid } if jid == ANA)));
        // Sin conexión no se cambia nada.
        n.conectado.send_replace(false);
        n.orden(Orden::CambiaGrupo { chat: GRUPO.into(), cambio: CambioGrupo::Salir }).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Aviso(_))));
        assert!(no_se_pudo("403").contains("enlace"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn lo_que_se_borra_en_el_telefono_se_borra_aqui() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, _e) = nucleo(d.path()).await;
        n.h.as_ref().unwrap().une(ANA_LID, ANA).unwrap();
        n.recibe(&llega(ANA, ANA, None, false, "A", wa::Message::text("hola"))).await.unwrap();
        // Lo que bajó la app se va; un archivo tuyo, no.
        let (suyo, mio) = (d.path().join("medios/x.jpg"), d.path().join("mio.jpg"));
        std::fs::create_dir_all(d.path().join("medios")).unwrap();
        for (id, a) in [("S", &suyo), ("M", &mio)] {
            std::fs::write(a, "x").unwrap();
            n.recibe(&llega(ANA, ANA, None, false, id, wa::Message::text("con archivo"))).await.unwrap();
            n.h.as_ref().unwrap().pon_archivo(ANA, id, a).unwrap();
        }
        n.borrado_fuera(&ANA_LID.parse().unwrap(), Cambio::Eliminar { hasta: ahora() - 100 }).unwrap();
        assert!(n.h.as_ref().unwrap().existe(ANA, "A").unwrap(), "lo posterior se conserva");
        n.borrado_fuera(&ANA_LID.parse().unwrap(), Cambio::Eliminar { hasta: ahora() }).unwrap();
        assert!(n.h.as_ref().unwrap().chats().unwrap().is_empty());
        assert!(!suyo.exists() && mio.exists());
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Vaciado { chat, eliminado: true, .. } if chat == ANA)));
        // Hasta dónde llega un borrado pedido desde aquí.
        let r = hasta_aqui(&GRUPO.parse().unwrap(), &("Z".into(), false, 50, ANA.into())).unwrap();
        assert_eq!((r.last_message_timestamp, r.messages.len()), (Some(50), 1));
    }

    #[test]
    fn la_foto_de_un_grupo_sale_cuadrada() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().join("ancha.png");
        image::RgbaImage::from_pixel(1600, 900, image::Rgba([9, 9, 9, 128])).save(&r).unwrap();
        let v = foto_cuadrada(&r).unwrap();
        assert_eq!(image::guess_format(&v).unwrap(), image::ImageFormat::Jpeg);
        let i = image::load_from_memory(&v).unwrap();
        assert_eq!((i.width(), i.height()), (640, 640));
        std::fs::write(&r, "no es una imagen").unwrap();
        assert!(foto_cuadrada(&r).is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn la_foto_guardada_sale_aunque_no_haya_red() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, _e) = nucleo(d.path()).await;
        n.conectado.send_replace(false);
        let f = d.path().join("ana.jpg");
        std::fs::write(&f, "x").unwrap();
        let h = n.h.as_ref().unwrap();
        h.une(ANA_LID, ANA).unwrap();
        h.pon_foto(ANA, ahora() - 90 * 86400, Some(&f)).unwrap();
        n.orden(Orden::Foto { jid: ANA_LID.into() }).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Foto { jid, archivo } if jid == ANA && archivo == f)));
        assert!(n.en_curso.is_empty(), "sin red no se consulta");
        n.conectado.send_replace(true);
        n.orden(Orden::Foto { jid: ANA.into() }).unwrap();
        assert_eq!(n.en_curso.len(), 1, "vieja: se muestra y se vuelve a pedir");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn las_fotos_de_un_grupo_llegan_con_las_dos_identidades_y_se_reintentan() {
        const LUIS: &str = "888@lid";
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, _e) = nucleo(d.path()).await;
        let f = d.path().join("ana.jpg");
        std::fs::write(&f, "x").unwrap();
        n.conectado.send_replace(false);
        for (id, de) in [("1", ANA_LID), ("2", LUIS), ("3", ANA_LID)] {
            let mut m = wa::Message::default();
            m.conversation = Some("hola".into());
            n.recibe(&llega(GRUPO, de, None, false, id, m)).await.unwrap();
        }
        n.h.as_ref().unwrap().une(ANA_LID, ANA).unwrap();
        // Sin red no se pierde el pedido: queda en la cola.
        n.orden(Orden::Abrir { chat: GRUPO.into() }).unwrap();
        n.orden(Orden::Foto { jid: ANA_LID.into() }).unwrap();
        assert!(n.cola.cuantas() == 2 && n.en_curso.is_empty());
        assert_eq!(n.cola.grupo.get(ANA).map(String::as_str), Some(GRUPO));
        // La ventana la busca con la identidad del mensaje; el chat, con la otra.
        rx.try_iter().for_each(drop);
        n.interno(Interno::Foto { jid: ANA.into(), grande: false, res: Ok(Some(f.clone())) }).unwrap();
        let mut v: Vec<String> = rx.try_iter().filter_map(|e| if let Evento::Foto { jid, archivo } = e { (archivo == f).then_some(jid) } else { None }).collect();
        v.sort();
        assert_eq!(v, [ANA, ANA_LID]);
        assert_eq!(n.cola.cuantas(), 1);
        n.conectado.send_replace(true);
        // Una que falla vuelve sola a la cola; con freno tampoco se pierde.
        n.foto_de_fondo().unwrap();
        assert!(n.en_curso.contains(&format!("foto|false|{LUIS}")) && n.cola.proxima().is_none());
        n.interno(Interno::Foto { jid: LUIS.into(), grande: false, res: Err("se cortó".to_owned().into()) }).unwrap();
        assert!(n.en_curso.is_empty() && n.cola.cuantas() == 1);
        n.interno(Interno::Foto { jid: LUIS.into(), grande: false, res: Err(SinFoto { motivo: String::new(), freno: Some(90) }) }).unwrap();
        n.orden(Orden::Foto { jid: LUIS.into() }).unwrap();
        assert!(n.en_curso.is_empty() && n.cola.frenada(tokio::time::Instant::now()) && n.cola.cuantas() == 1);
        // «No tiene» se recuerda un día; lo anotado por versiones de antes se repasa una vez.
        n.interno(Interno::Foto { jid: LUIS.into(), grande: false, res: Ok(None) }).unwrap();
        let h = n.h.as_ref().unwrap();
        assert!(!le_falta_foto(h, LUIS).unwrap() && n.cola.proxima().is_none());
        n.repasa_fotos().unwrap();
        assert!(n.cola.cuantas() > 0 && le_falta_foto(n.h.as_ref().unwrap(), LUIS).unwrap());
        // Si borraron el archivo, hace falta otra vez.
        std::fs::remove_file(&f).unwrap();
        assert!(le_falta_foto(n.h.as_ref().unwrap(), ANA).unwrap());
    }

    #[test]
    fn las_capturas_se_aligeran() {
        // Ruido suave: en PNG pesa mucho y en JPEG poco.
        let i = image::RgbImage::from_fn(600, 500, |x, y| image::Rgb([(x * 7 % 251) as u8 / 2 + (y % 13) as u8, (y * 3 % 256) as u8, ((x * y) % 97) as u8]));
        let mut v = vec![];
        image::DynamicImage::ImageRgb8(i.clone()).write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png).unwrap();
        let n = v.len();
        let (d, l) = aligera(v);
        assert!((l && d.len() < n && d.starts_with(&[0xff, 0xd8])) || (!l && d.len() == n));
        let mut t = image::DynamicImage::ImageRgb8(i).into_rgba8();
        t.put_pixel(3, 3, image::Rgba([1, 2, 3, 0]));
        let mut v = vec![];
        image::DynamicImage::ImageRgba8(t).write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png).unwrap();
        assert!(!aligera(v).1, "la transparencia se conserva");
    }

    #[test]
    fn solo_borra_lo_que_descargo_la_app() {
        let d = tempfile::tempdir().unwrap();
        let ajeno = d.path().join("mi foto.jpg");
        std::fs::write(&ajeno, "x").unwrap();
        borra_medio(d.path(), Some(ajeno.clone()));
        assert!(ajeno.exists());
    }

    #[test]
    fn medidas_de_un_webp() {
        let d = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/recursos/demo.webp")).unwrap();
        assert_eq!(ficha_webp(&d), Some((256, 256, true)));
        assert_eq!(ficha_webp(b"RIFFxxxxNOPE"), None);
    }

    #[test]
    fn extensiones() {
        assert_eq!(extension("image/jpeg", ""), "jpg");
        assert_eq!(extension("application/x", "Tarea.DOCX"), "docx");
        assert_eq!(extension("audio/ogg; codecs=opus", ""), "ogg");
        assert_eq!(extension("", "../../x.a/b"), "bin");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn una_solicitud_de_pago_se_cancela_o_se_rechaza() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _irx, _erx) = nucleo(d.path()).await;
        let pide = |a: &str| {
            let mut x = wa::message::RequestPaymentMessage::default();
            let mut p = wa::Money::default();
            (p.value, p.offset, p.currency_code) = (Some(800), Some(1), Some("IDK".into()));
            x.amount = MessageField::some(p);
            x.request_from = Some(a.into());
            let mut m = wa::Message::default();
            m.request_payment_message = MessageField::some(x);
            m
        };
        let llave = |id: &str| {
            let mut k = wa::MessageKey::default();
            k.id = Some(id.into());
            MessageField::some(k)
        };
        let cancela = |id: &str| {
            let mut x = wa::message::CancelPaymentRequestMessage::default();
            x.key = llave(id);
            let mut m = wa::Message::default();
            m.cancel_payment_request_message = MessageField::some(x);
            m
        };
        let rechaza = |id: &str| {
            let mut x = wa::message::DeclinePaymentRequestMessage::default();
            x.key = llave(id);
            let mut m = wa::Message::default();
            m.decline_payment_request_message = MessageField::some(x);
            m
        };
        let estado = |n: &Nucleo, id: &str| match n.h.as_ref().unwrap().mensaje(GRUPO, id).unwrap().unwrap().extra {
            Extra::Botones(b) => (b.hojas[0].estado.clone(), b.hojas[0].botones.len()),
            _ => panic!("se perdió"),
        };
        const LUIS: &str = "573002@s.whatsapp.net";
        for id in ["A", "B"] {
            n.recibe(&llega(GRUPO, ANA, None, false, id, pide(YO))).await.unwrap();
        }
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Nombres(v) if v.contains(&(YO.into(), "Tú".into())))), "se dice a quién se le pide");
        // Quien no tiene que ver no la toca.
        n.recibe(&llega(GRUPO, LUIS, None, false, "x1", cancela("A"))).await.unwrap();
        n.recibe(&llega(GRUPO, LUIS, None, false, "x2", rechaza("A"))).await.unwrap();
        assert_eq!(estado(&n, "A"), (String::new(), 1));
        n.recibe(&llega(GRUPO, ANA, None, false, "x3", cancela("A"))).await.unwrap();
        assert_eq!(estado(&n, "A"), ("Cancelada".into(), 0));
        n.recibe(&llega(GRUPO, YO, None, true, "x4", rechaza("B"))).await.unwrap();
        assert_eq!(estado(&n, "B"), ("Rechazada".into(), 0));

        // Una encuesta que deja agregar opciones, y con respuesta correcta.
        use wa::message::{PollAddOptionMessage, PollCreationMessage, poll_creation_message::Option as Opcion};
        let op = |t: &str| {
            let mut o = Opcion::default();
            o.option_name = Some(t.into());
            o
        };
        let agrega = |id: &str, t: &str| {
            let mut x = PollAddOptionMessage::default();
            x.poll_creation_message_key = llave(id);
            x.add_option = MessageField::some(op(t));
            let mut m = wa::Message::default();
            m.poll_add_option_message = MessageField::some(x);
            m
        };
        for (id, abierta) in [("P", true), ("Q", false)] {
            let mut p = PollCreationMessage::default();
            p.name = Some("¿?".into());
            p.options = vec![op("a"), op("b")];
            p.correct_answer = MessageField::some(op("b"));
            p.allow_add_option = Some(abierta);
            let mut m = wa::Message::default();
            m.poll_creation_message = MessageField::some(p);
            n.recibe(&llega(GRUPO, ANA, None, false, id, m)).await.unwrap();
            for (k, t) in ["c", "c", "a"].into_iter().enumerate() {
                n.recibe(&llega(GRUPO, LUIS, None, false, &format!("{id}{k}"), agrega(id, t))).await.unwrap();
            }
            let Extra::Encuesta(e) = n.h.as_ref().unwrap().mensaje(GRUPO, id).unwrap().unwrap().extra else { panic!("se perdió") };
            assert_eq!((e.opciones.len(), e.correcta), (if abierta { 3 } else { 2 }, Some(1)));
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn la_foto_de_una_tarjeta_se_baja_una_vez_y_se_va_con_el_mensaje() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _irx, _erx) = nucleo(d.path()).await;
        n.h.as_mut().unwrap().hojas = d.path().join("medios/tarjetas");
        let mut i = wa::message::ImageMessage::default();
        (i.file_sha256, i.media_key, i.direct_path) = (Some(vec![9; 32]), Some(vec![7; 32]), Some("/v/x".into()));
        let mut p = wa::message::product_message::ProductSnapshot::default();
        (p.title, p.product_image) = (Some("Camiseta".into()), MessageField::some(i));
        let mut x = wa::message::ProductMessage::default();
        x.product = MessageField::some(p);
        let mut m = wa::Message::default();
        m.product_message = MessageField::some(x);
        for id in ["A", "B"] {
            n.recibe(&llega(ANA, ANA, None, false, id, m.clone())).await.unwrap();
            n.orden(Orden::FotoHoja { chat: ANA.into(), id: id.into(), hoja: 0 }).unwrap();
        }
        let clave = "09".repeat(32);
        assert_eq!((n.hojas.len(), n.hojas[&clave].len()), (1, 2), "la misma imagen, una sola descarga");
        let a = n.h.as_ref().unwrap().foto_hoja(&clave);
        std::fs::create_dir_all(a.parent().unwrap()).unwrap();
        std::fs::write(&a, b"foto").unwrap();
        while rx.try_recv().is_ok() {}
        n.interno(Interno::Hoja { clave: clave.clone(), res: Ok(a.clone()) }).unwrap();
        let con = rx.try_iter().filter(|e| matches!(e, Evento::Mensaje(m) if matches!(&m.extra, Extra::Botones(b) if b.hojas[0].archivo.as_ref() == Some(&a)))).count();
        assert_eq!(con, 2, "los dos mensajes la reciben");
        // Mientras alguno la use, se queda.
        n.interno(Interno::Borrado { chat: ANA.into(), id: "A".into() }).unwrap();
        n.limpia().unwrap();
        assert!(a.is_file());
        n.interno(Interno::Borrado { chat: ANA.into(), id: "B".into() }).unwrap();
        n.limpia().unwrap();
        assert!(!a.exists());
        // Una invitación vencida ni se intenta, y un botón que no es, tampoco.
        while rx.try_recv().is_ok() {}
        let mut x = wa::message::GroupInviteMessage::default();
        (x.group_jid, x.invite_code, x.invite_expiration) = (Some(GRUPO.into()), Some("K".into()), Some(1_600_000_000));
        let mut m = wa::Message::default();
        m.group_invite_message = MessageField::some(x);
        n.recibe(&llega(ANA, ANA, None, false, "G", m)).await.unwrap();
        n.orden(Orden::Entrar { chat: ANA.into(), id: "G".into(), boton: 0 }).unwrap();
        n.orden(Orden::Entrar { chat: ANA.into(), id: "G".into(), boton: 4 }).unwrap();
        assert_eq!(rx.try_iter().filter(|e| matches!(e, Evento::Aviso(t) if t.contains("venció"))).count(), 1);
    }
}
