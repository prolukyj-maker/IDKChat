//! Único lugar que conversa con whatsapp-rust.
//!
//! Un solo bucle atiende las órdenes de la ventana, los eventos de WhatsApp y
//! el resultado de las tareas largas. Como todo pasa por él, la base nunca se
//! escribe desde dos sitios a la vez y los mensajes conservan su orden.

use crate::TOPE_ARCHIVO;
use crate::decodifica::{Asistente, Decodificado, contesta, contesta_lista, decodifica, foto_de, recorta};
use crate::especial::{Extra, Hace, UnaVez};
use crate::fotos::Cola;
use crate::historial::{CON_META_AI, FUERA, Historial, Marca, NO_LEIDO, Nuevo, Origen};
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
use whatsapp_rust::wacore::iq::privacy::{PrivacyCategory, PrivacySettingsResponse, PrivacyValue};
use whatsapp_rust::wacore_binary::{JidExt as _, Node};
use whatsapp_rust::NodeBuilder;
use whatsapp_rust::{ContactError, IqError, PresencePolicy, ProfilePictureRequest, ProfilePictureTarget, ProfilePictureType, UploadOptions};

/// Tope de los archivos que se bajan o se envían.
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
    /// `res`: los segundos que dura, si era un video.
    Hoja { clave: String, res: Result<u32, String> },
    Foto { jid: String, grande: bool, res: Result<Option<PathBuf>, SinFoto> },
    Grupo(Box<GrupoCrudo>),
    /// Ya se hizo algo en un grupo: hay que volver a mirarlo.
    GrupoCreado { chat: String, nombre: String, faltan: usize },
    GrupoCambiado { chat: String, foto: bool, nota: Option<String>, admin: Option<(String, bool)> },
    SinGrupo { chat: String, avisa: bool },
    /// Salí de ese grupo.
    Fuera(String),
    Enlace(String),
    Invitacion { chat: String, inv: Box<Invitacion> },
    /// Los grupos de una comunidad; los que WhatsApp esconde, aparte.
    Subgrupos { jid: String, v: Option<Vec<(Subgrupo, bool)>> },
    ChatNuevo { jid: String, lid: Option<String> },
    /// Un mensaje propio que WhatsApp confirmó borrado.
    Borrado { chat: String, id: String },
    Editado { chat: String, id: String, texto: String, menciones: Vec<String> },
    /// Lo que la librería sabía de unas identidades: (lid, teléfono).
    Parejas { pares: Vec<(String, String)>, chats: Vec<String> },
    /// Mis grupos: (JID, nombre, su lugar en una comunidad).
    Asuntos(Vec<(String, Option<String>, Option<Puesto>)>),
    Aviso(String),
    /// Con qué identidad atiende Meta AI a esta cuenta.
    Asistente(String),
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
    /// Lo pidió `pide_grupo`.
    pedido: bool,
}

/// Un trozo del historial que manda el teléfono, ya decodificado.
#[derive(Default)]
struct Lote {
    alias: Vec<(String, String)>,
    nombres: Vec<(String, String, Origen)>,
    chats: Vec<ChatViejo>,
    mensajes: Vec<Nuevo>,
    reacciones: Vec<(String, String, String, String)>,
    /// (chat, álbum, a qué responde)
    albumes: Vec<(String, String, Cita)>,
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
#[derive(Clone)]
enum Que {
    Listo(Box<wa::Message>),
    Subir { ruta: PathBuf, texto: String, como: Como },
    /// Lo mismo, para abrirse una sola vez.
    SubirUnaVez { ruta: PathBuf, texto: String, como: Como },
    /// Varias fotos y videos: el `id` del envío es el del mensaje que los une,
    /// y la cita es de todo el álbum.
    Album(Vec<Pieza>),
}
/// Una foto o un video de un álbum que va a salir.
#[derive(Clone)]
struct Pieza {
    id: String,
    que: Que,
    /// A quién nombra su texto.
    nombra: Option<Box<wa::ContextInfo>>,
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

pub(crate) async fn corre(carpeta: PathBuf, mut android: bool, tx: Emisor, mut ordenes: mpsc::UnboundedReceiver<Orden>) {
    loop {
        let fin = match sesion(&carpeta, &mut android, &tx, &mut ordenes).await {
            Ok(f) => f,
            Err(e) => {
                log::error!("sesión: {e}");
                tx.manda(Evento::Conexion(Conexion::Desconectado(e)));
                // Espera antes de insistir, pero atiende la salida.
                let hasta = tokio::time::Instant::now() + Duration::from_secs(10);
                loop {
                    match tokio::time::timeout_at(hasta, ordenes.recv()).await {
                        Ok(Some(Orden::Salir)) | Ok(None) => return,
                        Ok(Some(Orden::ComoAndroid(si))) => android = si,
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
                let _ = std::fs::remove_file(carpeta.join(NEGOCIO));
                tx.manda(Evento::Chats(vec![]));
            }
        }
    }
}

/// Está si la cuenta vinculada es de WhatsApp Business. Se va con la sesión.
const NEGOCIO: &str = "sesion.db-negocio";

/// WhatsApp no entrega lo de una sola vista a los clientes web: a un Android
/// sí. Se vincula siempre como web, y ya vinculado se entra como diga la
/// persona. La librería no lo guarda: se le dice en cada arranque.
async fn elige_perfil(cli: &Client, carpeta: &Path, android: bool) {
    use whatsapp_rust::ClientProfile;
    cli.set_client_profile(match android && cli.pn().is_some() {
        false => ClientProfile::web(),
        true if carpeta.join(NEGOCIO).exists() => ClientProfile::smb_android("13"),
        true => ClientProfile::android("13"),
    })
    .await;
}

async fn sesion(carpeta: &Path, android: &mut bool, tx: &Emisor, ordenes: &mut mpsc::UnboundedReceiver<Orden>) -> Result<Fin, String> {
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
    elige_perfil(&cli, carpeta, *android).await;
    let mango = bot.spawn();

    let (itx, mut irx) = mpsc::unbounded_channel();
    let (conectado, mira) = watch::channel(false);
    let (etx, erx) = mpsc::unbounded_channel();
    let envios = tokio::spawn(manda_en_orden(cli.clone(), erx, mira, itx.clone()));

    let mut n = Nucleo {
        android: *android,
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
        por_salir: HashMap::new(),
        foto_pedida: String::new(),
        hojas: Default::default(),
        hojas_sucias: true,
        por_leer: VecDeque::new(),
        sin_nombre: Default::default(),
        preguntados: Default::default(),
        pidiendo: HashMap::new(),
        recien: HashSet::new(),
        a_todos: vec![],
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
                Some(Orden::ComoAndroid(si)) => {
                    *android = si;
                    n.como_android(si).await;
                    Ok(())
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
        if matches!(e.que, Que::Subir { .. } | Que::SubirUnaVez { .. } | Que::Album(_)) {
            let (cli, itx) = (cli.clone(), itx.clone());
            tokio::spawn(async move { envia(&cli, e, &itx).await });
        } else {
            envia(&cli, e, &itx).await;
        }
    }
}

async fn envia(cli: &Arc<Client>, mut e: Envio, itx: &mpsc::UnboundedSender<Interno>) {
    if let Que::Album(v) = &mut e.que {
        let v = std::mem::take(v);
        return envia_album(cli, e, v, itx).await;
    }
    let (chat, id) = (e.chat.clone(), e.id.clone());
    let tope = if matches!(e.que, Que::Subir { .. } | Que::SubirUnaVez { .. }) { 600 } else { 60 };
    let res = match tokio::time::timeout(Duration::from_secs(tope), envia_uno(cli, e)).await {
        Ok(r) => r,
        Err(_) => Err("WhatsApp tardó demasiado en responder".into()),
    };
    let _ = itx.send(Interno::Enviado { chat, id, res });
}

async fn envia_uno(cli: &Arc<Client>, e: Envio) -> Result<Option<Vec<u8>>, String> {
    let (m, crudo) = prepara(cli, e.que).await?;
    despacha(cli, &e.destino, &e.id, m, e.cita, e.temporal).await?;
    Ok(crudo)
}

/// El mensaje listo para salir y, si hubo que subir algo, lo que se guarda.
async fn prepara(cli: &Arc<Client>, que: Que) -> Result<(wa::Message, Option<Vec<u8>>), String> {
    match que {
        Que::Listo(m) => Ok((*m, None)),
        Que::Subir { ruta, texto, como } => {
            let m = sube(cli, &ruta, &texto, como).await?;
            let crudo = m.encode_to_vec();
            Ok((m, Some(crudo)))
        }
        Que::SubirUnaVez { ruta, texto, como } => {
            let mut m = sube(cli, &ruta, &texto, como).await?;
            // Sin la marca lo podrían ver siempre: mejor que no salga.
            if !marca_una_vez(&mut m) {
                return Err("eso no se puede mandar para ver una sola vez".into());
            }
            Ok((m, None))
        }
        Que::Album(_) => Err("un álbum no va dentro de otro".into()),
    }
}

async fn despacha(cli: &Arc<Client>, destino: &Jid, id: &str, mut m: wa::Message, cita: Option<Box<wa::ContextInfo>>, temporal: u32) -> Result<(), String> {
    if let Some(x) = cita {
        let junto = junta(m.context_info(), *x);
        m.set_context_info(junto);
    }
    let mut op = SendOptions::default().with_message_id(MessageId::new(id).map_err(|e| e.to_string())?);
    if temporal > 0 {
        op = op.with_ephemeral_expiration(temporal);
    }
    // A Meta AI no se le escribe como a los demás.
    let en_grupo = destino.is_group() && crate::decodifica::llama_a_meta(&m);
    if (en_grupo || destino.server == Server::Bot) && m.is_view_once() {
        return Err("Meta AI no recibe mensajes de una sola vista".into());
    }
    let mut destino = destino.clone();
    if en_grupo || destino.server == Server::Bot {
        // De integrante es siempre la misma, sea cual sea la de esta cuenta.
        let integrante = en_grupo && meta_es_integrante(cli, &destino).await;
        let quien = if integrante { Asistente::default() } else { asistente(cli, false).await };
        quien.dirige(&mut m);
        let secreto = wacore::reporting_token::generate_message_secret();
        if !en_grupo {
            destino = quien.jid.parse().map_err(|_| "WhatsApp dio una dirección rara para Meta AI")?;
        }
        guarda_secreto(cli, &destino, id, secreto).await?;
        if en_grupo {
            // Lo de temporal se pone antes: puede ir envuelto, y son dos copias.
            if temporal > 0 {
                m.set_ephemeral_expiration(temporal);
                op.ephemeral_expiration = None;
            }
            let (todos, copia) = para_todos_y_meta(cli, m, &quien, integrante, &secreto).await?;
            m = todos;
            op = op.with_extra_stanza_nodes(copia);
        } else {
            if temporal > 0 {
                m.set_ephemeral_expiration(temporal);
            }
            return a_meta(cli, &destino, id, &crate::decodifica::para_meta(m, &quien, &secreto)).await;
        }
    }
    let m = crate::decodifica::envuelve_premium(crate::decodifica::prepara_sonido(m), temporal);
    // Va envuelto: la librería no sabría dónde poner lo de temporal.
    if m.lottie_sticker_message.is_set() {
        op.ephemeral_expiration = None;
    }
    cli.send(SendRequest::new(&destino, m).with_options(op)).await.map_err(|e| e.to_string()).map(|_| ())
}

/// En qué grupos es integrante Meta AI, y cuándo se supo. Sin hora: lo dijo un
/// mensaje de otro día y conviene preguntarlo otra vez.
static CON_META: std::sync::Mutex<BTreeMap<String, (Option<std::time::Instant>, bool)>> = std::sync::Mutex::new(BTreeMap::new());
fn sabe_de_meta(grupo: String, reciente: bool, si: bool) {
    CON_META.lock().unwrap_or_else(|e| e.into_inner()).insert(grupo, (reciente.then(std::time::Instant::now), si));
}

/// Si Meta AI es integrante de un grupo. La lista de siempre no la trae: hay que
/// hacer otra consulta, y WhatsApp no se la contesta a todas las cuentas. Si no,
/// vale lo que dijeron los mensajes de los demás.
async fn meta_es_integrante(cli: &Arc<Client>, grupo: &Jid) -> bool {
    let g = grupo.to_non_ad_string();
    let antes = CON_META.lock().unwrap_or_else(|e| e.into_inner()).get(&g).copied();
    if let Some((Some(t), si)) = antes
        && t.elapsed() < Duration::from_secs(600)
    {
        return si;
    }
    // La de WhatsApp Web de diciembre de 2026: la que trae la librería es otra.
    let consulta = whatsapp_rust::MexDoc { name: "WAWebMexFetchGroupInfoIncludBotsJobQuery", id: "28851008657931674" };
    let v = serde_json::json!({ "id": g, "query_context": "INTERACTIVE", "include_username": false, "include_membership_form": false, "include_group_keys": false });
    let r = tokio::time::timeout(Duration::from_secs(10), cli.mex().execute(whatsapp_rust::features::MexRequest::new_raw(consulta, &[], v))).await;
    let r = match r {
        Err(_) => Err("WhatsApp tardó demasiado".to_owned()),
        Ok(Err(e)) => Err(con_causas(&e)),
        Ok(Ok(r)) => r.data.as_ref().and_then(crate::decodifica::bots_del_grupo).ok_or_else(|| "la respuesta no trae integrantes".to_owned()),
    };
    let si = match r {
        Ok(bots) => {
            log::info!(target: "meta_ai", "bots que son integrantes del grupo: {bots:?}");
            bots.iter().any(|b| b == META)
        }
        Err(e) => {
            let si = antes.is_some_and(|(_, si)| si);
            log::warn!(target: "meta_ai", "no se supo qué bots hay en el grupo ({e}); por los mensajes, Meta {}", if si { "está" } else { "no parece estar" });
            si
        }
    };
    sabe_de_meta(g, true, si);
    si
}
/// Un error y lo que lo causó, que es donde suele venir el código.
fn con_causas(e: &dyn std::error::Error) -> String {
    let mut t = e.to_string();
    let mut e = e.source();
    while let Some(x) = e {
        t.push_str(&format!(": {x}"));
        e = x.source();
    }
    t
}

/// Al nombrarla en un grupo, Meta AI recibe solo ese mensaje, cifrado aparte:
/// lo demás del grupo no se le manda, aunque sea integrante.
async fn para_todos_y_meta(cli: &Arc<Client>, m: wa::Message, quien: &Asistente, integrante: bool, secreto: &[u8]) -> Result<(wa::Message, Vec<Node>), String> {
    let mal = |e: &dyn std::fmt::Display| format!("No se pudo llamar a Meta AI: {e}");
    let mut clave = [0u8; 32];
    wacore::crypto::hkdf_sha256_into(secreto, None, b"Bot Message", &mut clave).map_err(|e| mal(&e))?;
    let (todos, suya) = if integrante { crate::decodifica::para_meta_integrante(m, secreto, &clave) } else { crate::decodifica::para_meta_en_grupo(m, quien, secreto, &clave) };
    log::info!(target: "meta_ai", "mando al grupo: {}", crate::decodifica::forma(&todos));
    log::info!(target: "meta_ai", "mando a Meta: {}", crate::decodifica::forma(&suya));
    let meta: Jid = quien.jid.parse().map_err(|_| mal(&"dirección rara"))?;
    let s = cli.signal();
    s.assert_sessions(std::slice::from_ref(&meta)).await.map_err(|e| mal(&e))?;
    let (tipo, datos) = s.encrypt_message(&meta, &wacore::messages::MessageUtils::encode_and_pad(&suya)).await.map_err(|e| mal(&e))?;
    log::info!(target: "meta_ai", "su copia va como {}; persona de siempre: {}", tipo.as_wire_str(), *quien == Asistente::default());
    let enc = NodeBuilder::new("enc").attr("v", "2").attr("type", tipo.as_wire_str()).bytes(datos).build();
    let para = NodeBuilder::new("to").attr("jid", meta).children([enc]).build();
    let mut nodos = vec![NodeBuilder::new("bot").children([para]).build()];
    // El primer cifrado solo se abre con la credencial de este dispositivo. La
    // librería la pone para la gente del grupo, pero no sabe de esta copia.
    if tipo == wacore::message_processing::EncType::PreKeyMessage {
        let yo = cli.persistence_manager().get_device_snapshot();
        let cuenta = yo.account.as_ref().ok_or_else(|| mal(&"falta la credencial de este dispositivo"))?;
        nodos.push(NodeBuilder::new("device-identity").bytes(cuenta.encode_to_vec()).build());
    }
    Ok((todos, nodos))
}

/// El mensaje al chat de Meta AI, armado a mano: la librería les manda las
/// copias a mis otros dispositivos con mi teléfono, y WhatsApp devuelve (400) lo
/// que mezcla teléfonos con identidades nuevas, como la de Meta AI.
async fn a_meta(cli: &Arc<Client>, meta: &Jid, id: &str, m: &wa::Message) -> Result<(), String> {
    let mal = |e: &dyn std::fmt::Display| format!("No se pudo escribir a Meta AI: {e}");
    let yo = cli.persistence_manager().get_device_snapshot();
    let lid = yo.lid.as_ref().ok_or_else(|| mal(&"WhatsApp todavía no dio tu identidad nueva"))?;
    let s = cli.signal();
    let mios = mis_otros(lid, &s.get_user_devices(std::slice::from_ref(&lid.to_non_ad())).await.map_err(|e| mal(&e))?);
    let mut quienes = mios.clone();
    quienes.push(meta.clone());
    s.assert_sessions(&quienes).await.map_err(|e| mal(&e))?;
    use wacore::messages::MessageUtils as U;
    let mut copias = vec![(meta.clone(), s.encrypt_message(meta, &U::encode_and_pad(m)).await.map_err(|e| mal(&e))?)];
    let mia = U::encode_own_device_plaintext(m, None, meta);
    for j in mios {
        // Si falla uno de mis dispositivos, que al menos le llegue a ella.
        match s.encrypt_message(&j, &mia).await {
            Ok(c) => copias.push((j, c)),
            Err(e) => log::warn!("copia para otro dispositivo: {e}"),
        }
    }
    let credencial = yo.account.as_ref().map(|c| c.encode_to_vec());
    let sobre = sobre(meta, id, m, copias, credencial).ok_or_else(|| mal(&"falta la credencial de este dispositivo"))?;
    cli.send_node(sobre).await.map_err(|e| mal(&e))
}
/// Mis dispositivos menos este, todos con la identidad nueva.
fn mis_otros(yo: &Jid, todos: &[Jid]) -> Vec<Jid> {
    let mut v: Vec<u16> = todos.iter().filter(|j| !j.is_hosted()).map(|j| j.device).filter(|d| *d != yo.device).collect();
    v.sort_unstable();
    v.dedup();
    v.into_iter().map(|d| yo.with_device(d)).collect()
}
/// `None` si hace falta la credencial y no está: sin ella no lo podrían abrir.
fn sobre(para: &Jid, id: &str, m: &wa::Message, copias: Vec<(Jid, (wacore::message_processing::EncType, Vec<u8>))>, credencial: Option<Vec<u8>>) -> Option<Node> {
    use wacore::message_processing::EncType;
    let primero = copias.iter().any(|(_, (t, _))| *t == EncType::PreKeyMessage);
    let clase = wacore::send::media_type_from_message(m);
    let copias: Vec<Node> = copias.into_iter().map(|(j, (tipo, datos))| {
        let mut e = NodeBuilder::new("enc").attr("v", "2").attr("type", tipo.as_wire_str());
        if let Some(c) = clase {
            e = e.attr("mediatype", c);
        }
        NodeBuilder::new("to").attr("jid", j).children([e.bytes(datos).build()]).build()
    }).collect();
    let mut dentro = vec![NodeBuilder::new("participants").children(copias).build()];
    if primero {
        dentro.push(NodeBuilder::new("device-identity").bytes(credencial?).build());
    }
    Some(NodeBuilder::new("message").attr("to", para).attr("id", id).attr("type", wacore::send::stanza_type_from_message(m)).children(dentro).build())
}

/// Otro asistente, con un cifrado propio que la librería no deja usar aquí.
const MUSE: &str = "1807055946647697";

/// A qué Meta AI escribirle: WhatsApp da una a cada cuenta. Se pregunta al
/// conectar y, si no contestó, al escribirle.
async fn asistente(cli: &Arc<Client>, otra_vez: bool) -> Asistente {
    static SABIDO: tokio::sync::Mutex<Option<(Jid, Asistente)>> = tokio::sync::Mutex::const_new(None);
    let Some(yo) = cli.pn() else { return Asistente::default() };
    let mut sabido = SABIDO.lock().await;
    if let Some((_, a)) = sabido.as_ref().filter(|(de, _)| !otra_vez && *de == yo) {
        return a.clone();
    }
    match tokio::time::timeout(Duration::from_secs(15), cli.bots().list()).await {
        Ok(Ok(l)) => {
            let a = l.default_bot.filter(|d| d.jid.server == Server::Bot && d.jid.user != MUSE).map(|d| Asistente { jid: d.jid.to_non_ad_string(), persona: d.persona_id }).unwrap_or_default();
            *sabido = Some((yo, a.clone()));
            a
        }
        r => {
            log::warn!("lista de asistentes: {:?}", r.map(|r| r.err()));
            sabido.as_ref().filter(|(de, _)| *de == yo).map(|(_, a)| a.clone()).unwrap_or_default()
        }
    }
}

/// Con esto se abre después la respuesta. La librería lo guarda sola, pero no
/// cuando el mensaje va envuelto, como en los grupos.
async fn guarda_secreto(cli: &Arc<Client>, chat: &Jid, id: &str, secreto: [u8; 32]) -> Result<(), String> {
    let yo = cli.lid().or_else(|| cli.pn()).ok_or("todavía no hay cuenta")?;
    let e = wacore::store::traits::MsgSecretEntry::new(chat, &yo, id, secreto, ahora() + 30 * 86400, ahora());
    cli.persistence_manager().backend().put_msg_secrets(vec![e]).await.map(|_| ()).map_err(|e| e.to_string())
}

/// Como lo hace idkbot: primero se sube todo, para no anunciar cuatro fotos y
/// mandar tres; después sale el mensaje que las une y, en orden, cada una.
async fn envia_album(cli: &Arc<Client>, e: Envio, piezas: Vec<Pieza>, itx: &mpsc::UnboundedSender<Interno>) {
    let tarde = || "WhatsApp tardó demasiado en responder".to_owned();
    let avisa = |id: String, res| drop(itx.send(Interno::Enviado { chat: e.chat.clone(), id, res }));
    let mut listas = vec![];
    for p in piezas {
        match tokio::time::timeout(Duration::from_secs(600), prepara(cli, p.que)).await.unwrap_or_else(|_| Err(tarde())) {
            Ok((m, crudo)) => listas.push((p.id, m, crudo, p.nombra)),
            Err(x) => avisa(p.id, Err(x)),
        }
    }
    let minuto = Duration::from_secs(60);
    let (fotos, videos) = listas.iter().fold((0, 0), |(f, v), x| (f + u32::from(x.1.image_message.is_set()), v + u32::from(x.1.video_message.is_set())));
    let mut cita = e.cita;
    // Si solo quedó una, va suelta.
    let une = fotos + videos > 1;
    if une {
        let r = tokio::time::timeout(minuto, despacha(cli, &e.destino, &e.id, une_album(fotos, videos), cita.take(), e.temporal)).await;
        if let Err(x) = r.unwrap_or_else(|_| Err(tarde())) {
            for (id, ..) in listas {
                avisa(id, Err(x.clone()));
            }
            return;
        }
    }
    for (id, mut m, crudo, nombra) in listas {
        if une && (m.image_message.is_set() || m.video_message.is_set()) {
            asocia(&mut m, &e.destino, &e.id);
        }
        let contexto = match (cita.take(), nombra) {
            (Some(mut c), Some(n)) => {
                c.mentioned_jid = n.mentioned_jid;
                Some(c)
            }
            (c, n) => c.or(n),
        };
        let r = tokio::time::timeout(minuto, despacha(cli, &e.destino, &id, m, contexto, e.temporal)).await;
        avisa(id, r.unwrap_or_else(|_| Err(tarde())).map(|_| crudo));
    }
}

/// El mensaje que une un álbum: dice cuántas fotos y videos esperar.
fn une_album(fotos: u32, videos: u32) -> wa::Message {
    let mut a = wa::message::AlbumMessage::default();
    a.expected_image_count = (fotos > 0).then_some(fotos);
    a.expected_video_count = (videos > 0).then_some(videos);
    let mut m = wa::Message::default();
    m.album_message = MessageField::some(a);
    m
}
/// La parte de un álbum que lo dice.
fn asocia(m: &mut wa::Message, chat: &Jid, padre: &str) {
    let mut k = wa::MessageKey::default();
    (k.remote_jid, k.from_me, k.id) = (Some(chat.to_string()), Some(true), Some(padre.to_owned()));
    let mut a = wa::MessageAssociation::default();
    a.association_type = Some(wa::message_association::AssociationType::MEDIA_ALBUM);
    a.parent_message_key = MessageField::some(k);
    m.message_context_info.get_or_insert_default().message_association = MessageField::some(a);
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

/// Las fotos y los videos se pueden mandar juntos; lo demás va suelto.
pub fn va_en_album(ruta: &Path) -> bool {
    matches!(tipo_de(ruta), Tipo::Imagen | Tipo::Video)
}

/// Cómo se guarda un archivo que va a salir.
fn de_archivo(ruta: &Path, bytes: u64, texto: &str, menciones: Vec<String>) -> crate::decodifica::Contenido {
    let (ancho, alto) = image::image_dimensions(ruta).unwrap_or((0, 0));
    crate::decodifica::Contenido {
        tipo: tipo_de(ruta),
        texto: texto.trim().to_owned(),
        medio: Some(Medio { mime: mime_de(ruta).into(), nombre: ruta.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), ancho, alto, bytes, ..Default::default() }),
        nombra: Some(menciones),
        ..Default::default()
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
    let mini_video = if matches!(tipo, Tipo::Video | Tipo::Gif) { externo::miniatura_de_video(&ruta, 96).await } else { None };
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
    let con_sonido = if tipo == Tipo::Sticker { tokio::fs::read(sonido_de(&ruta)).await.ok() } else { None };
    let datos = match &con_sonido {
        // Los hechos antes podían ir quietos: sin animación no suenan.
        Some(o) if crate::pega::dura_webp(&datos).is_none() => {
            let ms = dura_ogg(o).unwrap_or(1).clamp(1, crate::DURA_STICKER) * 1000;
            crate::pega::anima(&datos, ms).and_then(|d| crate::pega::firma(&d)).unwrap_or(datos)
        }
        _ => datos,
    };
    let dura_dibujo = con_sonido.as_ref().and_then(|_| crate::pega::dura_webp(&datos)).map(|ms| ms.div_ceil(1000));
    let sticker = (tipo == Tipo::Sticker).then(|| ficha_webp(&datos)).flatten();
    let premium = if tipo == Tipo::Sticker && sticker.is_none() { Some(crate::was::ficha(&datos).ok_or("Ese archivo no es un sticker")?) } else { None };
    if premium.is_some() {
        mime = crate::was::MIME.into();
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
            x.sticker_sent_ts = Some(ahora() * 1000);
            if let Some(f) = premium {
                (x.width, x.height, x.is_animated, x.is_lottie) = (Some(f.ancho), Some(f.alto), Some(true), Some(true));
                (x.premium, x.emojis, x.accessibility_label) = (f.premium, f.emojis, f.dice);
                (x.is_avatar, x.is_ai_sticker) = (Some(false), Some(false));
            }
            if let Some(d) = con_sonido {
                let segundos = dura_dibujo.or_else(|| dura_ogg(&d));
                let s = cli.upload(d, MediaType::Audio, UploadOptions::default()).await.map_err(|e| format!("No se pudo subir el sonido: {e}"))?;
                let mut a = wa::message::AudioMessage::default();
                a.url = Some(s.url.clone());
                a.direct_path = Some(s.direct_path.clone());
                a.media_key = Some(s.media_key.to_vec());
                a.file_enc_sha256 = Some(s.file_enc_sha256.to_vec());
                a.file_sha256 = Some(s.file_sha256.to_vec());
                a.file_length = Some(s.file_length);
                a.media_key_timestamp = Some(s.media_key_timestamp);
                (a.mimetype, a.seconds) = (Some("audio/ogg; codecs=opus".into()), segundos);
                x.audio = Some(wa::message::sticker_message::Audio::AudioMessage(Box::new(a)));
            }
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
pub(crate) fn ficha_webp(d: &[u8]) -> Option<(u32, u32, bool)> {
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
        crate::was::MIME => "was",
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
    // Sin llave, y si es un video.
    let suelta = |u: &Option<String>, llave: bool| u.clone().filter(|u| !llave && crate::decodifica::va_cifrada(u));
    let suelta = match (b.image_message.as_option(), b.video_message.as_option()) {
        (Some(x), _) => suelta(&x.url, x.media_key.is_some()).map(|u| (u, false)),
        (_, Some(x)) => suelta(&x.url, x.media_key.is_some()).map(|u| (u, true)),
        _ => None,
    };
    let datos = match suelta {
        Some((u, video)) => trae_tal_cual(u, video).await?,
        None => trae(&cli, d, TOPE_ARCHIVO).await?,
    };
    guarda_archivo(&destino, &datos).await?;
    // Si el sonido no baja, el sticker se ve igual: al tocarlo se vuelve a pedir.
    if let Some(a) = b.sticker_message.as_option().and_then(crate::decodifica::sonido) {
        let r = match trae(&cli, a, TOPE_SONIDO).await {
            Ok(d) => guarda_archivo(&sonido_de(&destino), &d).await,
            Err(e) => Err(e),
        };
        if let Err(e) = r {
            log::warn!("sonido de un sticker: {e}");
        }
    }
    Ok(destino)
}

/// Lo más que se baja del sonido de un sticker: se baja sin tocarlo.
const TOPE_SONIDO: u64 = 16 * 1024 * 1024;

/// Una imagen o un video que vino sin llave. Si baja otra cosa, el registro dice
/// qué parece, sin su dirección.
async fn trae_tal_cual(url: String, video: bool) -> Result<Vec<u8>, String> {
    let que = if video { "video" } else { "imagen" };
    let r = tokio::task::spawn_blocking(move || -> Result<(String, Vec<u8>), ureq::Error> {
        let agente: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).https_only(true).build().into();
        let mut r = agente.get(&url).call()?;
        let tipo = r.headers().get("content-type").and_then(|t| t.to_str().ok()).unwrap_or("").to_owned();
        Ok((tipo, r.body_mut().with_config().limit(if video { 64 } else { 16 } * 1024 * 1024).read_to_vec()?))
    });
    let (tipo, d) = r.await.map_err(|e| e.to_string())?.map_err(|e| {
        let e = if let ureq::Error::StatusCode(n) = e { format!("WhatsApp contestó {n}") } else { "no hubo conexión o tardó demasiado".to_owned() };
        log::warn!(target: "meta_ai", "{que} sin llave: {e}");
        e
    })?;
    let bien = if video { es_video(&d) } else { image::guess_format(&d).is_ok() };
    log::info!(target: "meta_ai", "{que} sin llave: {} bytes (sobran {} de 16), tipo {tipo:?}, {}", d.len(), d.len() % 16, if bien { "se ve" } else { "no es lo que dice: vendrá cifrado" });
    if bien { Ok(d) } else { Err(format!("lo que llegó no es {}", if video { "un video" } else { "una imagen" })) }
}
/// MP4 o WebM.
fn es_video(d: &[u8]) -> bool {
    d.get(4..8) == Some(b"ftyp") || d.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
}

/// El video de una hoja. El mensaje lo enseña al verlo en su sitio, así que se
/// pone al final, cuando ya está su primer cuadro. Dice cuántos segundos dura.
async fn descarga_video(cli: Arc<Client>, crudo: Vec<u8>, destino: PathBuf) -> Result<u32, String> {
    let r = descarga(cli, crudo, destino.with_extension("nuevo")).await?;
    let dura = externo::ficha(&r).await.map_or(0, |f| f.segundos);
    if let Some(c) = externo::miniatura_de_video(&r, 960).await {
        guarda_archivo(&destino.with_extension("jpg"), &c).await?;
    }
    tokio::fs::rename(&r, &destino).await.map_err(|e| format!("No se pudo guardar el archivo: {e}"))?;
    Ok(dura)
}

async fn trae(cli: &Client, d: &dyn Downloadable, tope: u64) -> Result<Vec<u8>, String> {
    cli.download(d, DownloadLimits::new(tope + 1024, tope)).await.map_err(|e| {
        let e = e.to_string();
        if e.contains("404") || e.contains("410") || e.contains("403") { "El archivo ya no está en WhatsApp".into() } else { format!("No se pudo descargar: {e}") }
    })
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
    let mut c = match decodifica(m) {
        Decodificado::Contenido(c) => c,
        Decodificado::Album { cita: Some(c), .. } => return l.albumes.push((chat.to_owned(), id, c)),
        _ => return,
    };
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
    /// Entrar como Android, para recibir lo de una sola vista.
    android: bool,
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
    /// Lo de una sola vista que no ha salido, por si hay que repetir el envío.
    /// Solo en memoria.
    por_salir: HashMap<String, Que>,
    /// La última que se pidió en grande, con el JID que usó la ventana.
    foto_pedida: String,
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
    /// Grupos por los que se preguntó y no llega respuesta. `Some`: hay que
    /// preguntar otra vez, y si un fallo se cuenta.
    pidiendo: HashMap<String, Option<bool>>,
    /// Grupos a los que acabo de entrar, quizá desde el teléfono.
    recien: HashSet<String>,
    /// A quién avisar además con lo que se está enviando.
    a_todos: Vec<String>,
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
        // Lo que se guardó cuando Meta AI se tomaba por un teléfono.
        h.muda(META_TEL, META).map_err(e)?;
        // Una sola vez: los que llegaron cuando todavía se guardaban mudos.
        if h.ajuste("stickers_con_sonido").ok().flatten().is_none() {
            match h.marca_sonidos(dura_crudo) {
                Ok(n) => drop(h.pon_ajuste("stickers_con_sonido", &n.to_string())),
                Err(e) => log::warn!("stickers con sonido: {e}"),
            }
        }
        for g in h.marcados(CON_META_AI).map_err(|e| e.to_string())? {
            sabe_de_meta(g, false, true);
        }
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

    /// Lo mismo, con los nombres de quienes salgan en lo nuevo.
    fn manda_cambiado(&mut self, chat: &str, id: &str) -> Db {
        self.chats_sucios = true;
        if let Some(m) = self.h.as_ref().map(|h| h.mensaje(chat, id)).transpose()?.flatten() {
            self.manda_nombres(std::slice::from_ref(&m))?;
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
            Orden::AbrirEn { chat, id } => match h.visto_en(&chat, &id).and_then(|id| Ok(h.alrededor(&chat, &id)?.map(|v| (id, v))))? {
                Some((id, (v, hay_antes, hay_despues))) => {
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
                    let _ = (std::fs::remove_file(&ruta), std::fs::remove_file(sonido_de(&ruta)));
                }
                self.tx.manda(Evento::Stickers(h.stickers()?));
            }
            Orden::GuardarSticker { chat, id } => {
                if let Some(a) = h.mensaje(&chat, &id)?.filter(|m| m.tipo == Tipo::Sticker).and_then(|m| m.archivo.clone().map(|a| (a, m.suena()))) {
                    let (a, suena) = a;
                    match guarda_sticker(&a, &self.carpeta.join("stickers")) {
                        Ok(r) => {
                            h.usa_sticker(&r, ahora())?;
                            self.tx.manda(Evento::Stickers(h.stickers()?));
                            let mudo = suena && !sonido_de(&r).is_file();
                            self.tx.manda(Evento::Aviso(if mudo { "Sticker guardado sin sonido: todavía no se ha descargado" } else { "Sticker guardado" }.into()));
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
            Orden::TextoUnaVez { chat, texto, cita, menciones } => {
                let texto = texto.trim().to_owned();
                if texto.is_empty() {
                    return Ok(());
                }
                let extra = Extra::UnaVez { que: Tipo::Texto, estado: UnaVez::Telefono };
                let c = crate::decodifica::Contenido { tipo: Tipo::UnaVez, extra, nombra: Some(menciones.clone()), ..Default::default() };
                let que = Que::Listo(Box::new(de_una_vez(texto, menciones)));
                if let Some(id) = self.nuevo_envio(chat.clone(), c, None, que.clone(), cita)? {
                    self.por_salir.insert(format!("{chat}|{id}"), que);
                }
            }
            Orden::ArchivoUnaVez { chat, ruta, texto, cita, menciones, voz } => {
                if self.cabe(&ruta).is_none() {
                    return Ok(());
                }
                let tipo = if voz.is_some() { Tipo::Voz } else { tipo_de(&ruta) };
                if !matches!(tipo, Tipo::Imagen | Tipo::Video | Tipo::Voz) {
                    self.tx.manda(Evento::Aviso("Para ver una sola vez solo van fotos, videos y notas de voz".into()));
                    return Ok(());
                }
                // Lo pegado o grabado aquí se aparta, para borrarlo al salir. Lo
                // que ya es de otro mensaje, o de tus carpetas, no se toca.
                let ruta = if ruta.starts_with(self.carpeta.join("medios")) && !h.es_de_un_mensaje(&ruta)? { aparta(&ruta, &self.vistas).unwrap_or(ruta) } else { ruta };
                let extra = Extra::UnaVez { que: tipo, estado: UnaVez::Telefono };
                let c = crate::decodifica::Contenido { tipo: Tipo::UnaVez, extra, nombra: Some(menciones), ..Default::default() };
                let como = voz.map_or(Como::Archivo, |(segundos, onda)| Como::Voz { segundos, onda });
                let que = Que::SubirUnaVez { ruta, texto: texto.trim().to_owned(), como };
                if let Some(id) = self.nuevo_envio(chat.clone(), c, None, que.clone(), cita)? {
                    self.por_salir.insert(format!("{chat}|{id}"), que);
                }
            }
            Orden::Archivo { chat, ruta, texto, cita, menciones } => {
                let Some(peso) = self.cabe(&ruta) else { return Ok(()) };
                let c = de_archivo(&ruta, peso, &texto, menciones);
                self.nuevo_envio(chat, c, Some(ruta.clone()), Que::Subir { ruta, texto: texto.trim().to_owned(), como: Como::Archivo }, cita)?;
            }
            Orden::Album { chat, rutas, texto, cita, menciones } => self.nuevo_album(chat, rutas, texto, cita, menciones)?,
            Orden::Voz { chat, ruta, segundos, onda, cita } => {
                let medio = Medio { mime: "audio/ogg; codecs=opus".into(), segundos, onda: onda.clone(), bytes: std::fs::metadata(&ruta).map(|m| m.len()).unwrap_or(0), ..Default::default() };
                let c = crate::decodifica::Contenido { tipo: Tipo::Voz, medio: Some(medio), ..Default::default() };
                self.nuevo_envio(chat, c, Some(ruta.clone()), Que::Subir { ruta, texto: String::new(), como: Como::Voz { segundos, onda } }, cita)?;
            }
            Orden::Sticker { chat, ruta, cita } => {
                h.usa_sticker(&ruta, ahora())?;
                let d = std::fs::read(&ruta).unwrap_or_default();
                let premium = crate::was::es(&d);
                let animado = premium || ficha_webp(&d).is_some_and(|f| f.2);
                let mime = if premium { crate::was::MIME } else { "image/webp" };
                let segundos = std::fs::read(sonido_de(&ruta)).map_or(0, |d| dura_ogg(&d).unwrap_or(1));
                let c = crate::decodifica::Contenido { tipo: Tipo::Sticker, medio: Some(Medio { mime: mime.into(), animado, segundos, ..Default::default() }), ..Default::default() };
                self.nuevo_envio(chat, c, Some(ruta.clone()), Que::Subir { ruta, texto: String::new(), como: Como::Sticker }, cita)?;
            }
            Orden::Editar { chat, id, texto, menciones } => self.edita(chat, id, texto, menciones)?,
            Orden::Reenviar { chat, id, a } => self.reenvia(&chat, &id, a)?,
            Orden::ReenviarAlbum { chat, ids, a } => self.reenvia_album(&chat, ids, a)?,
            Orden::Varias(v) => {
                for o in v {
                    self.orden(o)?;
                }
            }
            Orden::ATodos { que, gente } => {
                self.a_todos = gente;
                let r = self.orden(*que);
                self.a_todos.clear();
                r?;
            }
            Orden::Medios { chat } => {
                let mensajes = h.medios(&chat)?;
                self.manda_nombres(&mensajes)?;
                self.tx.manda(Evento::Medios { chat, mensajes });
            }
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
            Orden::Comunidad { jid } => self.pide_subgrupos(jid),
            Orden::EntraEnComunidad { comunidad, grupo, nombre } => self.entra_en_comunidad(&comunidad, &grupo, nombre),
            Orden::Invitacion { codigo } => self.con_enlace(codigo, None),
            Orden::EntraConEnlace { codigo, nombre } => self.con_enlace(codigo, Some(nombre)),
            Orden::Pulsar { chat, id, hoja, boton, fila } => self.pulsa(chat, id, hoja, boton, fila)?,
            Orden::Votar { chat, id, opciones } => self.vota(chat, id, opciones)?,
            Orden::Html { chat, id } => {
                if let Some(html) = h.reserva(&chat, &id)?.and_then(|b| String::from_utf8(b).ok())
                    && matches!(h.mensaje(&chat, &id)?.map(|m| m.extra), Some(Extra::Html | Extra::Rico(_)))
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
            Orden::Privacidad => self.privacidad(None),
            Orden::PonPrivacidad(c) => self.privacidad(Some(c)),
            Orden::PedirCodigo(_) | Orden::Foco(_) | Orden::ComoAndroid(_) | Orden::Desvincular | Orden::Salir => {}
        }
        Ok(())
    }

    /// Vale desde la siguiente conexión, así que se conecta otra vez. Lo que se
    /// escriba mientras tanto espera su turno.
    async fn como_android(&mut self, si: bool) {
        if std::mem::replace(&mut self.android, si) == si {
            return;
        }
        elige_perfil(&self.cli, &self.carpeta, si).await;
        if self.cli.pn().is_none() {
            return;
        }
        if self.conectado.send_replace(false) {
            self.tx.manda(Evento::Conexion(Conexion::Conectando));
        }
        let cli = self.cli.clone();
        tokio::spawn(async move { cli.reconnect_immediately().await });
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

    /// Hace el cambio, si hay, y cuenta cómo quedó según WhatsApp.
    fn privacidad(&self, cambio: Option<CambioPrivacidad>) {
        let (cli, tx) = (self.cli.clone(), self.tx.clone());
        tokio::spawn(async move {
            let espera = Duration::from_secs(30);
            if let Some((que, valor)) = cambio.map(de_privacidad) {
                let r = tokio::time::timeout(espera, cli.set_privacy_setting(que, valor)).await;
                if let Some(e) = match r {
                    Ok(Ok(_)) => None,
                    Ok(Err(e)) => Some(e.to_string()),
                    Err(_) => Some("WhatsApp tardó demasiado".into()),
                } {
                    tx.manda(Evento::Aviso(format!("No se cambió la privacidad: {e}")));
                }
            }
            let r = tokio::time::timeout(espera, cli.fetch_privacy_settings()).await;
            tx.manda(Evento::Privacidad(r.ok().and_then(Result::ok).as_ref().and_then(lee_privacidad)));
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
        let j = h.envio(chat)?;
        if chat == META && !j.ends_with("@bot") {
            return Ok(META.parse().ok());
        }
        Ok(j.parse().ok())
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

    /// Devuelve el identificador con el que sale.
    /// Lo que pesa un archivo que se puede enviar; si no se puede, dice por qué.
    fn cabe(&self, ruta: &Path) -> Option<u64> {
        let peso = std::fs::metadata(ruta).map(|m| m.len()).unwrap_or(0);
        if peso == 0 || peso > TOPE_ARCHIVO {
            self.tx.manda(Evento::Aviso(if peso == 0 { "Ese archivo está vacío o no se puede leer".into() } else { "El archivo pasa de 64 MB".into() }));
            return None;
        }
        Some(peso)
    }
    /// Algo de una sola vista que ya salió, o que ya no va a salir.
    fn olvida_una_vez(&mut self, chat: &str, id: &str) {
        if let Some(Que::SubirUnaVez { ruta, .. }) = self.por_salir.remove(&format!("{chat}|{id}"))
            && ruta.starts_with(&self.vistas)
        {
            let _ = std::fs::remove_file(ruta);
        }
    }
    fn nuevo_envio(&mut self, chat: String, mut c: crate::decodifica::Contenido, archivo: Option<PathBuf>, que: Que, cita: Option<String>) -> Db<Option<String>> {
        let Some(destino) = self.destino(&chat)? else { return Ok(None) };
        let cita = self.cita(&chat, cita)?;
        let id = self.cli.generate_message_id().as_str().to_owned();
        let h = self.h.as_ref().expect("solo se llama con historial");
        let temporal = h.temporal(&chat)?;
        c.expira = temporal;
        c.cita = cita.as_ref().map(|c| c.0.clone());
        self.nombra_a_todos(&mut c);
        // Lo que nombra el texto va en el mismo sitio que la cita.
        let nombra = c.nombra.clone().unwrap_or_default();
        h.guarda(&Nuevo { chat: chat.clone(), id: id.clone(), autor: self.yo.clone(), mio: true, hora: ahora(), entrega: Entrega::Pendiente, contenido: c })?;
        if let Some(a) = &archivo {
            h.pon_archivo(&chat, &id, a)?;
        }
        self.manda_mensaje(&chat, &id)?;
        let _ = self.etx.send(Envio { chat, id: id.clone(), destino, que, cita: con_quien(cita.map(|c| c.1), nombra), temporal });
        Ok(Some(id))
    }

    /// A todos: quien no salga en el texto recibe el aviso igual.
    fn nombra_a_todos(&self, c: &mut crate::decodifica::Contenido) {
        if !self.a_todos.is_empty() {
            let v = c.nombra.get_or_insert_default();
            v.extend(self.a_todos.iter().filter(|j| !v.contains(j)).cloned().collect::<Vec<_>>());
            c.a_todos = true;
        }
    }

    /// Varias fotos y videos juntos. El texto, y a quién nombra, va con la
    /// primera; la cita, con el mensaje que las une.
    fn nuevo_album(&mut self, chat: String, rutas: Vec<PathBuf>, texto: String, cita: Option<String>, menciones: Vec<String>) -> Db {
        let pesa = |r: &PathBuf| std::fs::metadata(r).map(|m| m.len()).unwrap_or(0);
        let (mut van, no): (Vec<_>, Vec<_>) = rutas.into_iter().map(|r| (pesa(&r), r)).partition(|(p, _)| (1..=TOPE_ARCHIVO).contains(p));
        if !no.is_empty() {
            self.tx.manda(Evento::Aviso(format!("{} no se pudieron enviar: están vacíos o pasan de 64 MB", no.len())));
        }
        if van.len() < 2 {
            return match van.pop() {
                Some((_, ruta)) => self.orden(Orden::Archivo { chat, ruta, texto, cita, menciones }),
                None => Ok(()),
            };
        }
        let (mut texto, mut menciones) = (texto.trim().to_owned(), menciones);
        let v = van
            .into_iter()
            .map(|(peso, ruta)| {
                let texto = std::mem::take(&mut texto);
                let c = de_archivo(&ruta, peso, &texto, std::mem::take(&mut menciones));
                (c, Some(ruta.clone()), Que::Subir { ruta, texto, como: Como::Archivo })
            })
            .collect();
        self.manda_album(chat, v, cita)
    }

    fn manda_album(&mut self, chat: String, v: Vec<(crate::decodifica::Contenido, Option<PathBuf>, Que)>, cita: Option<String>) -> Db {
        let Some(destino) = self.destino(&chat)? else { return Ok(()) };
        let cita = self.cita(&chat, cita)?;
        let padre = self.cli.generate_message_id().as_str().to_owned();
        let h = self.h.as_ref().expect("solo se llama con historial");
        let temporal = h.temporal(&chat)?;
        if let Some((c, _)) = &cita {
            h.pon_padre(&chat, &padre, c)?;
        }
        let hora = ahora();
        let mut piezas = vec![];
        for (i, (mut c, archivo, que)) in v.into_iter().enumerate() {
            (c.expira, c.album, c.lugar) = (temporal, padre.clone(), Some(i as u32));
            // Un aviso basta.
            if i == 0 {
                self.nombra_a_todos(&mut c);
            }
            let nombra = con_quien(None, c.nombra.clone().unwrap_or_default());
            let id = self.cli.generate_message_id().as_str().to_owned();
            h.guarda(&Nuevo { chat: chat.clone(), id: id.clone(), autor: self.yo.clone(), mio: true, hora, entrega: Entrega::Pendiente, contenido: c })?;
            if let Some(a) = &archivo {
                h.pon_archivo(&chat, &id, a)?;
            }
            piezas.push(Pieza { id, que, nombra });
        }
        for p in &piezas {
            self.manda_mensaje(&chat, &p.id)?;
        }
        let _ = self.etx.send(Envio { chat, id: padre, destino, que: Que::Album(piezas), cita: cita.map(|c| Box::new(c.1)), temporal });
        Ok(())
    }

    /// De un álbum se reintenta de una vez todo lo que no salió: junto si son
    /// varias, y suelta si es una sola.
    fn reintenta(&mut self, chat: &str, id: &str) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(m) = h.mensaje(chat, id)? else { return Ok(()) };
        if m.album.is_empty() {
            return self.reintenta_uno(chat, id);
        }
        let v = h.fallidos_de(chat, &m.album)?;
        if v.len() < 2 {
            h.muda_de_album(chat, id, None)?;
            return self.reintenta_uno(chat, id);
        }
        let Some(destino) = self.destino(chat)? else { return Ok(()) };
        let padre = self.cli.generate_message_id().as_str().to_owned();
        let temporal = h.temporal(chat)?;
        let cita = self.cita(chat, m.cita.map(|c| c.id))?.map(|c| Box::new(c.1));
        let mut piezas = vec![];
        for (i, id) in v.into_iter().enumerate() {
            let Some(m) = h.mensaje(chat, &id)? else { continue };
            let Some(que) = self.otra_vez(&m)? else { continue };
            h.muda_de_album(chat, &id, Some((&padre, i as u32)))?;
            h.a_pendiente(chat, &id)?;
            let nombra = con_quien(None, self.nombrados(&m)?);
            piezas.push(Pieza { id, que, nombra });
        }
        for p in &piezas {
            self.manda_mensaje(chat, &p.id)?;
        }
        let _ = self.etx.send(Envio { chat: chat.into(), id: padre, destino, que: Que::Album(piezas), cita, temporal });
        Ok(())
    }
    fn nombrados(&self, m: &Mensaje) -> Db<Vec<String>> {
        let h = self.h.as_ref().expect("solo se llama con historial");
        Ok(if m.a_todos { h.nombrados_en(&m.chat, &m.id)? } else { m.nombra.iter().map(Nombrado::escrito).collect() })
    }
    /// Lo que hay que hacer para mandar de nuevo ese mensaje.
    fn otra_vez(&self, m: &Mensaje) -> Db<Option<Que>> {
        let h = self.h.as_ref().expect("solo se llama con historial");
        Ok(if let Some(x) = h.crudo(&m.chat, &m.id)?.and_then(|c| protobuf_codec::message_decode(&c[..]).ok()) {
            Some(Que::Listo(Box::new(x)))
        } else if let Some(x) = self.por_salir.get(&format!("{}|{}", m.chat, m.id)) {
            Some(x.clone())
        } else if m.tipo == Tipo::Texto {
            Some(Que::Listo(Box::new(wa::Message::text(m.texto.clone()))))
        } else if let Some(ruta) = m.archivo.clone() {
            let como = match m.tipo {
                Tipo::Voz => {
                    let x = m.medio.clone().unwrap_or_default();
                    Como::Voz { segundos: x.segundos, onda: x.onda }
                }
                Tipo::Sticker => Como::Sticker,
                _ => Como::Archivo,
            };
            Some(Que::Subir { ruta, texto: m.texto.clone(), como })
        } else {
            None
        })
    }
    fn reintenta_uno(&mut self, chat: &str, id: &str) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(m) = h.mensaje(chat, id)? else { return Ok(()) };
        let Some(que) = self.otra_vez(&m)? else {
            if m.tipo == Tipo::UnaVez {
                self.tx.manda(Evento::Aviso("Lo de una sola vista no se guarda: hay que mandarlo de nuevo".into()));
            }
            return Ok(());
        };
        if !h.a_pendiente(chat, id)? {
            return Ok(());
        }
        let temporal = h.temporal(chat)?;
        let nombra = self.nombrados(&m)?;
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
        self.nuevo_envio(chat, c, None, Que::Listo(Box::new(m)), Some(id)).map(|_| ())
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
                // Un texto ya llegó entero: solo falta avisar.
                let r = if que == Tipo::Texto { PathBuf::new() } else { descarga(cli.clone(), crudo, destino.clone()).await? };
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
        // Lo de otra persona solo lo puede quitar quien administra el grupo.
        let Some(m) = h.mensaje(&chat, &id)?.filter(|m| m.mio || chat.ends_with("@g.us")) else { return Ok(()) };
        if m.mio && m.entrega <= Entrega::Pendiente {
            // Nunca salió: basta con quitarlo de aquí.
            if m.entrega == Entrega::Fallo {
                h.quita(&chat, &id)?;
                self.olvida_una_vez(&chat, &id);
                self.chats_sucios = true;
                self.tx.manda(Evento::Quitado { chat, id });
            }
            return Ok(());
        }
        let Some(j) = self.destino(&chat)? else { return Ok(()) };
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            let r = async {
                let autor = if m.mio { None } else { Some(m.autor.parse::<Jid>().map_err(|e| e.to_string())?) };
                let r = MessageRef::new(&j, MessageId::new(&id).map_err(|e| e.to_string())?, autor.as_ref(), m.mio).map_err(|e| e.to_string())?;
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
        let mudo = m.suena() && m.que_suena().is_none();
        if let Some(a) = m.archivo.filter(|a| a.is_file() && !mudo) {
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
        let v = m.extra.hojas();
        let Some(j) = v.get(hoja).filter(|j| !j.clave.is_empty()) else { return Ok(()) };
        if j.archivo.is_some() {
            self.tx.manda(Evento::Mensaje(Box::new(m)));
            return Ok(());
        }
        let Some(crudo) = h.reserva(&chat, &id)?.and_then(|r| foto_de(&r, hoja)) else { return Ok(()) };
        if !*self.conectado.borrow() {
            return Ok(());
        }
        let (clave, destino, video) = (j.clave.clone(), h.archivo_hoja(j), j.video);
        let esperan = self.hojas.entry(clave.clone()).or_default();
        esperan.push((chat, id));
        if esperan.len() > 1 {
            return Ok(());
        }
        let (cli, itx, turno) = (self.cli.clone(), self.itx.clone(), self.bajadas.clone());
        tokio::spawn(async move {
            let _t = turno.acquire().await;
            let baja = async { if video { descarga_video(cli, crudo, destino).await } else { descarga(cli, crudo, destino).await.map(|_| 0) } };
            let res = tokio::time::timeout(Duration::from_secs(120), baja).await.unwrap_or_else(|_| Err("tardó demasiado".into()));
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
            let _ = itx.send(entro(cli.groups().join_with_invite_v4(g, &codigo, vence, de).await, nombre));
        });
        Ok(())
    }

    /// Un enlace de grupo: qué grupo es o, con su nombre, entrar.
    fn con_enlace(&self, codigo: String, entra: Option<String>) {
        if !*self.conectado.borrow() {
            self.tx.manda(Evento::Aviso("Sin conexión con WhatsApp: no se pudo abrir el enlace".into()));
            return;
        }
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            let _ = itx.send(match entra {
                Some(nombre) => entro(cli.groups().join_with_invite_code(&codigo).await, nombre),
                None => match cli.groups().get_invite_info(&codigo).await {
                    Ok(g) => Interno::Invitacion {
                        chat: g.id.to_non_ad_string(),
                        inv: Box::new(Invitacion {
                            nombre: g.subject.unwrap_or_default(),
                            descripcion: g.description.unwrap_or_default(),
                            cuantos: g.participant_count.map_or(g.participants.len(), |n| n as usize),
                            aprobar: g.membership_approval || g.parent_membership_approval_required,
                            codigo,
                        }),
                    },
                    Err(e) => Interno::Aviso(format!("No se pudo abrir la invitación. Puede que el enlace ya no sirva: {e}")),
                },
            });
        });
    }

    /// La foto guardada sale de inmediato, aunque sea vieja o no haya red; si
    /// ya pasó un tiempo, se vuelve a consultar por detrás.
    fn pide_foto(&mut self, jid: String, grande: bool) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let jid = {
            let suyo = h.canonico(&jid)?;
            if grande {
                self.foto_pedida = jid;
            }
            suyo
        };
        if grande {
            let a = self.carpeta.join("fotos").join(format!("{}-grande.jpg", huella(&jid)));
            let fresca = a.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() < 24 * 3600);
            if fresca {
                return self.dice_foto_grande(jid, a);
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
        if grande && !*self.conectado.borrow() {
            return self.sin_foto_grande(jid, "Sin conexión: todavía no se puede traer la foto".into());
        }
        let clave = format!("foto|{grande}|{jid}");
        if !*self.conectado.borrow() || !self.en_curso.insert(clave) {
            return Ok(());
        }
        // El que está abierto también sirve: hay fotos que solo se dejan ver a
        // quien comparte un grupo.
        let abierto = Some(&self.abierto).filter(|a| a.ends_with("@g.us") && **a != jid);
        let grupo = self.cola.grupo.get(&jid).or(abierto).and_then(|g| g.parse::<Jid>().ok());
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

    /// Con el JID con que la pidió la ventana: en un grupo suele ser el @lid.
    fn dice_foto_grande(&self, jid: String, archivo: PathBuf) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let jid = if h.canonico(&self.foto_pedida)? == jid { self.foto_pedida.clone() } else { jid };
        self.tx.manda(Evento::FotoGrande { jid, archivo });
        Ok(())
    }
    /// Si no hay cómo traerla, se ve la chica, que quizá ya está. Y si no, se dice.
    fn sin_foto_grande(&self, jid: String, motivo: String) -> Db {
        let h = self.h.as_ref().expect("solo se llama con historial");
        match h.foto(&jid)?.and_then(|f| f.1).filter(|a| a.is_file()) {
            Some(a) => self.dice_foto_grande(jid, a),
            None => {
                self.tx.manda(Evento::Aviso(motivo));
                Ok(())
            }
        }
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
        // Si ya hay una pregunta en camino, puede traer lo de antes de un
        // cambio: se vuelve a preguntar cuando llegue.
        if let Some(otra) = self.pidiendo.get_mut(&chat) {
            *otra = Some(avisa || *otra == Some(true));
            return Ok(());
        }
        self.pidiendo.insert(chat.clone(), None);
        self.preguntados.borrow_mut().insert(chat.clone());
        let (cli, itx, yo) = (self.cli.clone(), self.itx.clone(), self.yo.clone());
        tokio::spawn(async move {
            match cli.groups().fetch_metadata(&j).await {
                Ok(m) => {
                    let mut g = GrupoCrudo { pedido: true, ..GrupoCrudo::de(chat, m) };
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
                    let _ = itx.send(Interno::SinGrupo { chat, avisa });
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
        if META_TEL.split('@').next() == Some(&numero) {
            self.tx.manda(Evento::ChatListo { jid: META.into() });
            return;
        }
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

    /// Lo que sale al reenviar ese mensaje, si se puede.
    fn para_reenviar(&self, chat: &str, id: &str) -> Db<Option<(crate::decodifica::Contenido, Option<PathBuf>, wa::Message)>> {
        let h = self.h.as_ref().expect("solo se llama con historial");
        let Some(m) = h.mensaje(chat, id)? else { return Ok(None) };
        // Lo temporal no se saca de su chat.
        let base = match h.crudo(chat, id)?.and_then(|c| protobuf_codec::message_decode(&c[..]).ok()) {
            _ if m.caduca > 0 || matches!(m.tipo, Tipo::UnaVez | Tipo::Eliminado) => None,
            // Contestarle a un botón no tiene sentido en otro chat: va el texto.
            Some(x) if m.tipo != Tipo::Texto => Some(x),
            _ if !m.texto.is_empty() && !m.tipo.tiene_archivo() => Some(wa::Message::text(m.texto.clone())),
            _ => None,
        };
        let Some(base) = base else { return Ok(None) };
        let base = base.prepare_for_forward();
        // Lo que se manda como texto, texto es.
        let tipo = if base.text_content().is_some() { Tipo::Texto } else { m.tipo };
        let extra = if tipo == Tipo::Texto { Extra::Nada } else { m.extra };
        let c = crate::decodifica::Contenido { tipo, crudo: h_crudo(&base, tipo), texto: m.texto, medio: m.medio, mini: m.mini, extra, nombra: Some(m.nombra.iter().map(Nombrado::escrito).collect()), ..Default::default() };
        Ok(Some((c, m.archivo, base)))
    }

    fn reenvia(&mut self, chat: &str, id: &str, a: Vec<String>) -> Db {
        for d in a.into_iter().take(10) {
            let Some((c, archivo, base)) = self.para_reenviar(chat, id)? else {
                self.tx.manda(Evento::Aviso("Ese mensaje no se puede reenviar".into()));
                return Ok(());
            };
            self.nuevo_envio(d, c, archivo, Que::Listo(Box::new(base)), None)?;
        }
        Ok(())
    }

    /// Un álbum se reenvía como álbum.
    fn reenvia_album(&mut self, chat: &str, ids: Vec<String>, a: Vec<String>) -> Db {
        for d in a.into_iter().take(10) {
            let mut v = vec![];
            for id in &ids {
                v.extend(self.para_reenviar(chat, id)?.map(|(c, archivo, base)| (c, archivo, Que::Listo(Box::new(base)))));
            }
            if v.len() < ids.len() {
                self.tx.manda(Evento::Aviso(if v.is_empty() { "Ese álbum no se puede reenviar".into() } else { format!("{} no se pudieron reenviar", ids.len() - v.len()) }));
            }
            match v.len() {
                0 => return Ok(()),
                1 => {
                    let (c, archivo, que) = v.remove(0);
                    self.nuevo_envio(d, c, archivo, que, None)?;
                }
                _ => self.manda_album(d, v, None)?,
            }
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
            Event::PairSuccess(p) => {
                // Antes que nada: enseguida se conecta otra vez, ya vinculado.
                if !p.business_name.is_empty() || p.platform.eq_ignore_ascii_case("smba") {
                    let _ = std::fs::write(self.carpeta.join(NEGOCIO), "");
                } else {
                    let _ = std::fs::remove_file(self.carpeta.join(NEGOCIO));
                }
                elige_perfil(&self.cli, &self.carpeta, self.android).await;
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
                let (cli, itx) = (self.cli.clone(), self.itx.clone());
                tokio::spawn(async move { itx.send(Interno::Asistente(asistente(&cli, true).await.jid)) });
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
                    self.anota_meta(m);
                    self.aprende_de_meta(m)?;
                    self.recibe(m).await?;
                }
            }
            Event::UndecryptableMessage(u) if u.unavailable_type == whatsapp_rust::types::events::UnavailableType::ViewOnce => self.recibe_vacio(&u.info).await?,
            Event::UndecryptableMessage(u) if !u.info.is_offline && u.info.source.sender.server == Server::Bot => {
                log::info!(target: "meta_ai", "no se abrió: grupo {}, falta {} ({:?}, {:?})", u.info.source.is_group, u.is_unavailable, u.unavailable_type, u.decrypt_fail_mode);
                self.tx.manda(Evento::Aviso("Meta AI contestó, pero no se pudo abrir su respuesta. Mírala en el teléfono.".into()));
            }
            Event::ServerAck(a) if a.class.as_deref() == Some("message") => {
                log::info!(target: "meta_ai", "WhatsApp recibió un mensaje; error {:?}", a.error);
                if let (Some(codigo), Some(de)) = (&a.error, &a.from) {
                    self.rechazado(&de.to_non_ad_string(), &a.id, codigo)?;
                }
            }
            Event::Receipt(r) => {
                if r.source.sender.server == Server::Bot {
                    log::info!(target: "meta_ai", "Meta confirmó: {:?}", r.r#type);
                }
                self.confirmacion(r)?;
            }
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
                use wacore::stanza::groups::GroupNotificationAction as A;
                let (quienes, si) = match &*g.action {
                    A::Add { participants, .. } => (&participants[..], true),
                    A::Remove { participants, .. } => (&participants[..], false),
                    _ => (&[][..], false),
                };
                if quienes.iter().any(|p| p.jid.to_non_ad_string() == META) {
                    self.pon_meta(&g.group_jid, si)?;
                }
                // Lo que cambia una comunidad: que entre o salga yo, o que le
                // pongan o quiten un grupo.
                let yo = match &self.h {
                    Some(h) => quienes.iter().map(|p| h.canonico(&p.jid.to_non_ad_string())).collect::<Result<Vec<_>, _>>()?.contains(&self.yo),
                    None => false,
                };
                if (yo && si) || matches!(&*g.action, A::Create { .. }) {
                    self.recien.insert(g.group_jid.to_non_ad_string());
                }
                let otro = matches!(&*g.action, A::Create { .. } | A::Delete { .. } | A::Link { .. } | A::Unlink { .. });
                if yo || otro {
                    self.pide_asuntos();
                }
                if otro {
                    self.tx.manda(Evento::ComunidadCambio);
                }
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

    fn pide_subgrupos(&self, jid: String) {
        let Some(j) = jid.parse::<Jid>().ok().filter(|_| *self.conectado.borrow()) else {
            self.tx.manda(Evento::Comunidad { jid, grupos: None });
            return;
        };
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            let v = match tokio::time::timeout(Duration::from_secs(30), cli.community().get_subgroups(&j)).await {
                Ok(Ok(v)) => Some(v.into_iter().map(|g| (Subgrupo { jid: g.id.to_non_ad_string(), nombre: g.subject, cuantos: g.participant_count, estoy: false }, g.is_hidden_group)).collect()),
                Ok(Err(e)) => {
                    log::warn!("grupos de una comunidad: {e}");
                    None
                }
                Err(_) => None,
            };
            let _ = itx.send(Interno::Subgrupos { jid, v });
        });
    }
    /// A un grupo de una comunidad mía no le hace falta invitación.
    fn entra_en_comunidad(&self, comunidad: &str, grupo: &str, nombre: String) {
        let (Ok(c), Ok(g)) = (comunidad.parse::<Jid>(), grupo.parse::<Jid>()) else { return };
        if !*self.conectado.borrow() {
            self.tx.manda(Evento::Aviso("Sin conexión con WhatsApp: no se entró al grupo".into()));
            return;
        }
        let (cli, itx) = (self.cli.clone(), self.itx.clone());
        tokio::spawn(async move {
            use whatsapp_rust::{CommunityError as E, JoinGroupResult as R};
            let r = match cli.community().join_subgroup(c, g).await {
                Ok(m) => Ok(R::Joined(m.id)),
                Err(E::MembershipApprovalRequired(j)) => Ok(R::PendingApproval(j)),
                Err(e) => Err(e),
            };
            let _ = itx.send(entro(r, nombre));
        });
    }

    /// Qué grupos tengo y de qué comunidad es cada uno.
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
        if !chat_admitido(&h.canonico(&chat)?) || m.info.is_status_stanza {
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
        let mut id = m.info.id.to_string();
        let mut suyo = None;
        if quien == META {
            use wacore::types::message::BotEditType as E;
            let cambia = m.info.bot_info.as_ref().filter(|b| matches!(b.edit_type, Some(E::Inner | E::Last))).and_then(|b| b.edit_target_id.as_ref()).map(|i| i.to_string());
            if let Some((cual, c)) = crate::decodifica::de_meta(&m.message, &id, cambia.as_deref()) {
                if h.mensaje(&chat, &cual)?.is_some() {
                    if c.tipo.tiene_archivo() {
                        // Pasó de texto a una imagen: es otro mensaje.
                        h.quita(&chat, &cual)?;
                    } else {
                        // Lo va escribiendo: que no se note que se editó.
                        if h.rehace(&chat, &cual, &c, false)? {
                            self.manda_cambiado(&chat, &cual)?;
                        }
                        return Ok(());
                    }
                }
                // Si el primer trozo se perdió, este hace de primero.
                (id, suyo) = (cual, Some(c));
            }
        }
        match suyo.map_or_else(|| decodifica(&m.message), Decodificado::Contenido) {
            Decodificado::Contenido(mut c) => {
                c.expira = c.expira.max(m.ephemeral_expiration.unwrap_or(0));
                let temporal = c.expira;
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
                    self.manda_cambiado(&chat, &id)?;
                }
            }
            Decodificado::Rehace { id, contenido } => {
                if let Some(x) = h.mensaje(&chat, &id)?
                    && h.canonico(&x.autor)? == quien
                    && h.rehace(&chat, &id, &contenido, true)?
                {
                    self.manda_cambiado(&chat, &id)?;
                }
            }
            Decodificado::Album { cita, .. } => {
                if let Some(c) = cita {
                    let id = m.info.id.to_string();
                    h.pon_padre(&chat, &id, &c)?;
                    // Las fotos pudieron llegar antes.
                    self.manda_mensaje(&chat, &h.visto_en(&chat, &id)?)?;
                }
            }
            Decodificado::Reacciona { id, emoji } => {
                let id = h.visto_en(&chat, &id)?;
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

    /// WhatsApp recibió el mensaje y no lo quiso: que no parezca enviado.
    fn rechazado(&mut self, de: &str, id: &str, codigo: &str) -> Db {
        let Some(h) = &self.h else { return Ok(()) };
        let chat = h.canonico(de)?;
        if h.rechazado(&chat, id)? {
            self.tx.manda(Evento::Aviso(format!("WhatsApp rechazó el mensaje (código {codigo})")));
            self.manda_mensaje(&chat, id)?;
        }
        Ok(())
    }

    /// Los mensajes de un grupo donde está Meta AI lo dicen, aunque no sean para
    /// ella. Los de un bot no cuentan.
    fn aprende_de_meta(&mut self, m: &InboundMessage) -> Db {
        let s = &m.info.source;
        if s.is_group && s.sender.server != Server::Bot && crate::decodifica::dice_que_esta_meta(&m.message) {
            self.pon_meta(&s.chat, true)?;
        }
        Ok(())
    }
    fn pon_meta(&mut self, grupo: &Jid, si: bool) -> Db {
        let g = grupo.to_non_ad_string();
        if let Some(h) = &self.h
            && h.pon_marca(&g, CON_META_AI, si)?
        {
            log::info!(target: "meta_ai", "Meta {} en el grupo, según WhatsApp", if si { "está" } else { "ya no está" });
        }
        sabe_de_meta(g, true, si);
        Ok(())
    }

    /// Con `RUST_LOG=meta_ai=info`, cómo vienen armados los mensajes para Meta AI
    /// y los suyos. Nada de lo que dicen.
    fn anota_meta(&self, m: &InboundMessage) {
        if !log::log_enabled!(target: "meta_ai", log::Level::Info) {
            return;
        }
        let s = &m.info.source;
        let suyo = s.sender.server == Server::Bot;
        let b = m.message.get_base_message();
        let nombra = b.context_info().is_some_and(|x| x.participant.iter().chain(&x.mentioned_jid).any(|j| j.ends_with("@bot")));
        if !suyo && !nombra {
            return;
        }
        let de = if suyo { "Meta" } else if s.is_from_me { "mi otro dispositivo" } else { "otra persona" };
        log::info!(target: "meta_ai", "llega de {de}, grupo {}, edición {:?}: {}", s.is_group, m.info.bot_info.as_ref().map(|b| &b.edit_type), crate::decodifica::forma(&m.message));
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
                        // El rechazo puede llegar antes que esto.
                        // El rechazo pudo llegar antes: entonces ya no está pendiente.
                        h.salio(&chat, &id)?;
                        if let Some(c) = crudo {
                            h.pon_crudo(&chat, &id, &c)?;
                            if let Ok(m) = protobuf_codec::message_decode(&c[..])
                                && let Decodificado::Contenido(x) = decodifica(&m)
                                && let Some(medio) = &x.medio
                            {
                                h.completa(&chat, &id, medio, &x.mini)?;
                            }
                        }
                        self.olvida_una_vez(&chat, &id);
                    }
                    Err(e) => {
                        log::warn!("envío: {e}");
                        h.fallo(&chat, &id)?;
                        self.tx.manda(Evento::Aviso(format!("No se envió: {e}")));
                    }
                }
                self.manda_mensaje(&chat, &id)?;
            }
            Interno::Asistente(jid) => {
                if let Some(h) = &self.h {
                    self.chats_sucios |= h.asistente(&jid)?;
                }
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
                let segundos = match res {
                    Ok(s) => s,
                    Err(e) => {
                        log::warn!("foto de una tarjeta: {e}");
                        return Ok(());
                    }
                };
                let mut hay = false;
                for (chat, id) in esperan {
                    if let Some(mut m) = h.mensaje(&chat, &id)?.filter(|m| m.extra != Extra::Nada) {
                        hay = true;
                        if segundos > 0 {
                            m.extra.hojas_mut().into_iter().filter(|h| h.clave == clave).for_each(|h| h.segundos = segundos);
                            h.cambia_extra(&chat, &id, &m.extra)?;
                        }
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
                        let crudo = h.por_abrir(&chat, &id);
                        h.abierto(&chat, &id)?;
                        self.manda_mensaje(&chat, &id)?;
                        if que == Tipo::Texto {
                            let m = crudo.and_then(|c| protobuf_codec::message_decode(&c[..]).ok());
                            if let Some(texto) = m.as_ref().and_then(|m| m.text_content()) {
                                self.tx.manda(Evento::TextoUnaVez { chat, id, texto: texto.to_owned() });
                            }
                            return Ok(());
                        }
                        self.tx.manda(Evento::UnaVez { chat, id, tipo: que, archivo });
                    }
                    Err(e) => self.tx.manda(Evento::Aviso(e)),
                }
            }
            Interno::SinGrupo { chat, avisa } => match self.pidiendo.remove(&chat).flatten() {
                Some(otra) => self.pide_grupo(chat, avisa || otra)?,
                None if avisa => self.tx.manda(Evento::Aviso("No se pudo consultar el grupo. Quizá ya no estás en él.".into())),
                None => {}
            },
            Interno::Grupo(g) => {
                if g.pedido {
                    // Mientras venía cambió algo: esto ya es viejo.
                    if let Some(avisa) = self.pidiendo.remove(&g.chat).flatten()
                        && *self.conectado.borrow()
                    {
                        return self.pide_grupo(g.chat, avisa);
                    }
                } else if self.pidiendo.contains_key(&g.chat) {
                    return Ok(());
                }
                let Some(h) = &self.h else { return Ok(()) };
                let GrupoCrudo { chat, nombre, descripcion, cerrado, todos_agregan, solo_admins, aprobar, temporal, esperan, gente, .. } = *g;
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
            Interno::GrupoCambiado { chat, foto, nota, admin } => {
                if let Some((quien, si)) = admin {
                    self.tx.manda(Evento::Administra { chat: chat.clone(), quien, si });
                }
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
                self.pide_asuntos();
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
                    self.pide_asuntos();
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
            Interno::Invitacion { chat, inv } => {
                let Some(h) = &self.h else { return Ok(()) };
                let estoy = h.chats()?.iter().any(|c| c.jid == chat && !c.fuera);
                self.tx.manda(if estoy { Evento::ChatListo { jid: chat } } else { Evento::Invitacion(inv) });
            }
            Interno::Subgrupos { jid, v } => {
                let Some(h) = &self.h else { return Ok(()) };
                let mios: Vec<String> = h.chats()?.into_iter().filter(|c| c.grupo && !c.fuera).map(|c| c.jid).collect();
                let mut faltaba = false;
                let mut grupos = vec![];
                for (mut g, escondido) in v.iter().flatten().cloned() {
                    let sabido = h.comunidad(&g.jid)?.is_some();
                    g.estoy = sabido || mios.contains(&g.jid);
                    faltaba |= g.estoy && !sabido;
                    if g.estoy || !escondido {
                        grupos.push(g);
                    }
                }
                if faltaba {
                    self.pide_asuntos();
                }
                self.tx.manda(Evento::Comunidad { jid, grupos: v.map(|_| grupos) });
            }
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
                    Ok(Some(archivo)) if grande => self.dice_foto_grande(jid, archivo)?,
                    Ok(None) if grande => self.sin_foto_grande(jid, "No tiene foto o no deja verla".into())?,
                    Err(e) if grande => self.sin_foto_grande(jid, format!("No se pudo traer la foto: {}", e.motivo))?,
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
                    // Uno al que se acaba de entrar sale en la lista aunque nadie
                    // haya escrito. La comunidad misma no es un chat.
                    if self.recien.remove(&j) && l != Some(Puesto::Padre) {
                        h.toca(&j, ahora())?;
                        self.chats_sucios = true;
                    }
                    lugares.extend(l.map(|l| (j, l)));
                }
                if h.pon_comunidades(&lugares)? {
                    self.chats_sucios = true;
                    self.tx.manda(Evento::ComunidadCambio);
                }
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
            for (c, id, cita) in &l.albumes {
                h.pon_padre(&h.canonico(c)?, id, cita)?;
            }
            // Vienen del más nuevo al más viejo, y las fotos de un álbum pueden
            // ser del mismo segundo: al derecho quedan en su orden.
            for mut m in l.mensajes.into_iter().rev() {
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
            pedido: false,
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

/// Cómo salió entrar a un grupo.
fn entro<E: std::fmt::Display>(r: Result<whatsapp_rust::JoinGroupResult, E>, nombre: String) -> Interno {
    use whatsapp_rust::JoinGroupResult as R;
    match r {
        Ok(R::Joined(j)) => Interno::GrupoCreado { chat: j.to_non_ad_string(), nombre, faltan: 0 },
        Ok(R::PendingApproval(_)) => Interno::Aviso("Pediste entrar. Falta que alguien que administra el grupo te acepte.".into()),
        Err(e) => Interno::Aviso(format!("No se pudo entrar al grupo: {e}")),
    }
}

/// Lo que hace quien administra un grupo.
async fn administra(cli: &Arc<Client>, j: &Jid, chat: &str, c: CambioGrupo) -> Result<Interno, String> {
    let g = cli.groups();
    let e = |e: whatsapp_rust::GroupError| e.to_string();
    let quien = |q: &str| q.parse::<Jid>().map_err(|e| e.to_string());
    let (mut nota, mut foto) = (None, false);
    let mut admin = if let CambioGrupo::Admin(q, si) = &c { Some((q.clone(), *si)) } else { None };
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
        CambioGrupo::Entra(v, true) => g.approve_membership_requests(j, &v.iter().map(|q| quien(q)).collect::<Result<Vec<_>, _>>()?).await.map_err(e)?,
        CambioGrupo::Entra(v, false) => g.reject_membership_requests(j, &v.iter().map(|q| quien(q)).collect::<Result<Vec<_>, _>>()?).await.map_err(e)?,
        CambioGrupo::Salir => {
            g.leave(j).await.map_err(e)?;
            return Ok(Interno::Fuera(chat.to_owned()));
        }
    };
    if let Some(f) = r.iter().find(|p| !p.is_ok()) {
        nota = Some(no_se_pudo(f.error.as_deref().unwrap_or("")));
        admin = None;
    }
    Ok(Interno::GrupoCambiado { chat: chat.to_owned(), foto, nota, admin })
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

fn de_privacidad(c: CambioPrivacidad) -> (PrivacyCategory, PrivacyValue) {
    match c {
        CambioPrivacidad::Ultima(v) => (
            PrivacyCategory::Last,
            match v {
                Ve::Todos => PrivacyValue::All,
                Ve::Contactos => PrivacyValue::Contacts,
                Ve::Salvo => PrivacyValue::ContactBlacklist,
                Ve::Nadie => PrivacyValue::None,
            },
        ),
        CambioPrivacidad::EnLinea(si) => (PrivacyCategory::Online, if si { PrivacyValue::All } else { PrivacyValue::MatchLastSeen }),
        CambioPrivacidad::Lectura(si) => (PrivacyCategory::ReadReceipts, if si { PrivacyValue::All } else { PrivacyValue::None }),
    }
}

/// Nada si falta algo o no se entiende: mejor no decir que decir mal.
fn lee_privacidad(r: &PrivacySettingsResponse) -> Option<Privacidad> {
    let cual = |v: &[CambioPrivacidad]| {
        v.iter().copied().find(|c| {
            let (que, valor) = de_privacidad(*c);
            r.get_value(&que) == Some(&valor)
        })
    };
    let ultima = cual(&[Ve::Todos, Ve::Contactos, Ve::Salvo, Ve::Nadie].map(CambioPrivacidad::Ultima))?;
    let en_linea = cual(&[true, false].map(CambioPrivacidad::EnLinea))?;
    let lectura = cual(&[true, false].map(CambioPrivacidad::Lectura))?;
    let (CambioPrivacidad::Ultima(ultima), CambioPrivacidad::EnLinea(en_linea), CambioPrivacidad::Lectura(lectura)) = (ultima, en_linea, lectura) else { return None };
    Some(Privacidad { ultima, en_linea, lectura })
}

/// Mueve un archivo a donde vive lo que no se guarda.
fn aparta(ruta: &Path, vistas: &Path) -> std::io::Result<PathBuf> {
    crate::crear_privada(vistas)?;
    // Un nombre que no se repita: el anterior puede estar subiéndose.
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let r = vistas.join(format!("{n}-{}", ruta.file_name().unwrap_or_default().to_string_lossy()));
    // Esa carpeta suele estar en otro disco, y entre discos no se renombra.
    std::fs::copy(ruta, &r)?;
    std::fs::remove_file(ruta)?;
    Ok(r)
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

/// La marca va en el mismo texto, como hace WhatsApp ahora con las fotos: un
/// teléfono que todavía no la conozca lo enseña como un mensaje normal.
fn de_una_vez(texto: String, menciones: Vec<String>) -> wa::Message {
    let mut x = wa::ContextInfo::default();
    x.mentioned_jid = menciones;
    let mut m = wa::Message::text_with_context(texto, x);
    if let Some(t) = m.extended_text_message.as_option_mut() {
        t.view_once = Some(true);
    }
    m
}

/// Lo mismo para una foto, un video o una nota de voz ya subidos. Sin
/// miniatura: enseñaría lo que es antes de abrirlo.
fn marca_una_vez(m: &mut wa::Message) -> bool {
    if let Some(x) = m.image_message.as_option_mut() {
        (x.view_once, x.jpeg_thumbnail) = (Some(true), None);
    } else if let Some(x) = m.video_message.as_option_mut() {
        (x.view_once, x.jpeg_thumbnail) = (Some(true), None);
    } else if let Some(x) = m.audio_message.as_option_mut() {
        x.view_once = Some(true);
    }
    m.is_view_once()
}

/// Lo que dura el sonido de un sticker guardado; 0 si no trae.
fn dura_crudo(c: &[u8]) -> u32 {
    match protobuf_codec::message_decode(c).map(|m| decodifica(&m)) {
        Ok(Decodificado::Contenido(c)) if c.tipo == Tipo::Sticker => c.medio.map_or(0, |m| m.segundos),
        _ => 0,
    }
}

/// Copia un sticker a la colección, con su sonido si lo tiene. Dos con el mismo
/// dibujo y distinto sonido son dos.
fn guarda_sticker(a: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    let d = std::fs::read(a)?;
    let sonido = std::fs::read(sonido_de(a)).ok();
    crate::crear_privada(dir)?;
    let ext = if crate::was::es(&d) { "was" } else { "webp" };
    let r = dir.join(format!("{}.{ext}", crate::huella(&[&d[..], sonido.as_deref().unwrap_or_default()].concat())));
    if let Some(s) = sonido {
        std::fs::write(sonido_de(&r), s)?;
    }
    std::fs::write(&r, d).map(|_| r)
}

/// Solo borra lo que descargó la app. Un archivo enviado desde tus carpetas
/// es tuyo y no se toca.
fn borra_medio(carpeta: &Path, a: Option<PathBuf>) {
    if let Some(a) = a.filter(|a| a.starts_with(carpeta.join("medios"))) {
        let _ = std::fs::remove_file(sonido_de(&a));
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

    #[tokio::test]
    async fn se_sabe_en_que_grupos_esta_meta_ai() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, ..) = nucleo(d.path()).await;
        let (g, otro): (Jid, Jid) = ("120363777@g.us".parse().unwrap(), "120363778@g.us".parse().unwrap());
        n.pon_meta(&g, true).unwrap();
        assert_eq!(n.h.as_ref().unwrap().marcados(CON_META_AI).unwrap(), ["120363777@g.us"], "se recuerda al volver a abrir");
        assert!(meta_es_integrante(&n.cli, &g).await && !meta_es_integrante(&n.cli, &otro).await);
        // De otro día se pregunta; si WhatsApp no contesta, vale lo que se sabía.
        sabe_de_meta(g.to_string(), false, true);
        assert!(meta_es_integrante(&n.cli, &g).await);
        n.pon_meta(&g, false).unwrap();
        assert!(!meta_es_integrante(&n.cli, &g).await && n.h.as_ref().unwrap().marcados(CON_META_AI).unwrap().is_empty());
    }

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
            android: false,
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
            por_salir: HashMap::new(),
            foto_pedida: String::new(),
            hojas: Default::default(),
            hojas_sucias: false,
            por_leer: VecDeque::new(),
            sin_nombre: Default::default(),
            preguntados: Default::default(),
            pidiendo: HashMap::new(),
            recien: HashSet::new(),
        a_todos: vec![],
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
    async fn meta_ai_contesta_por_trozos() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, _rx, _i, mut erx) = nucleo(d.path()).await;
        let cambia = |id: &str, t: &str| {
            let mut p = wa::message::ProtocolMessage::default();
            let mut k = wa::MessageKey::default();
            k.id = Some(id.into());
            (p.key, p.r#type) = (MessageField::some(k), Some(wa::message::protocol_message::Type::MESSAGE_EDIT));
            p.edited_message = MessageField::some(wa::Message::text(t));
            let mut m = wa::Message::default();
            m.protocol_message = MessageField::some(p);
            m
        };
        // En su chat y en un grupo, donde no está pero contesta.
        for (chat, id) in [(META, "A"), (GRUPO, "B")] {
            n.recibe(&llega(chat, META, None, false, id, wa::Message::text("La cap"))).await.unwrap();
            n.recibe(&llega(chat, META, None, false, "x", cambia(id, "La capital es"))).await.unwrap();
            n.recibe(&llega(chat, META, None, false, "y", cambia(id, "La capital es Bogotá"))).await.unwrap();
            // Y si el primer trozo no llegó, basta con el último.
            n.recibe(&llega(chat, META, None, false, "z", cambia(&format!("{id}2"), "Otra"))).await.unwrap();
            let v = n.h.as_ref().unwrap().pagina(chat, None, 9).unwrap();
            assert_eq!(v.iter().map(|m| (m.texto.as_str(), m.autor.as_str(), m.editado)).collect::<Vec<_>>(), [("La capital es Bogotá", META, false), ("Otra", META, false)]);
        }
        let h = n.h.as_ref().unwrap();
        assert_eq!((h.nombre(META).unwrap(), h.nombre(META_TEL).unwrap()), ("Meta AI".into(), "Meta AI".into()));
        n.orden(Orden::Texto { chat: META.into(), texto: "hola".into(), cita: None, menciones: vec![] }).unwrap();
        assert_eq!(erx.try_recv().unwrap().destino.to_string(), META);
        // Si WhatsApp asigna otra, es la misma conversación.
        assert!(!chat_admitido("42@bot"));
        n.interno(Interno::Asistente("42@bot".into())).unwrap();
        n.recibe(&llega("42@bot", "42@bot", None, false, "N", wa::Message::text("soy la nueva"))).await.unwrap();
        let v = n.h.as_ref().unwrap().pagina(META, None, 9).unwrap();
        assert!(v.iter().any(|m| m.texto == "soy la nueva"));
        assert_eq!(n.h.as_ref().unwrap().nombre("42@bot").unwrap(), "Meta AI");
        assert_eq!(n.destino(META).unwrap().unwrap().to_string(), "42@bot");
    }

    #[test]
    fn el_sobre_para_meta_no_mezcla_identidades() {
        use wacore::message_processing::EncType;
        let yo: Jid = "999:3@lid".parse().unwrap();
        // La lista puede venir con el teléfono, y trae también este dispositivo.
        let todos: Vec<Jid> = ["573009@s.whatsapp.net", "573009:3@s.whatsapp.net", "573009:7@s.whatsapp.net", "999:7@lid"].iter().map(|j| j.parse().unwrap()).collect();
        let mios = mis_otros(&yo, &todos);
        assert_eq!(mios.iter().map(|j| j.to_string()).collect::<Vec<_>>(), ["999@lid", "999:7@lid"]);
        let meta: Jid = META.parse().unwrap();
        let copias = |t: EncType| std::iter::once(meta.clone()).chain(mios.clone()).map(|j| (j, (t, vec![1]))).collect::<Vec<_>>();
        let m = wa::Message::text("hola");
        let n = sobre(&meta, "A", &m, copias(EncType::PreKeyMessage), Some(vec![2])).unwrap();
        let quien = |n: &Node| n.attrs.get("jid").unwrap().to_string();
        assert_eq!((n.attrs.get("to").unwrap().to_string(), n.attrs.get("type").unwrap().to_string()), (META.to_owned(), "text".to_owned()));
        let van = n.get_optional_child("participants").unwrap().children().unwrap();
        assert_eq!(van.iter().map(quien).collect::<Vec<_>>(), [META, "999@lid", "999:7@lid"]);
        assert!(n.get_optional_child("device-identity").is_some());
        assert!(sobre(&meta, "A", &m, copias(EncType::PreKeyMessage), None).is_none(), "sin credencial no se manda");
        assert!(sobre(&meta, "A", &m, copias(EncType::Message), None).unwrap().get_optional_child("device-identity").is_none());
    }

    /// La librería de crates.io se niega; la de `terceros/`, no.
    #[tokio::test(flavor = "multi_thread")]
    async fn la_credencial_para_meta_viaja_en_el_grupo_y_una_vez() {
        let d = tempfile::tempdir().unwrap();
        let (n, ..) = nucleo(d.path()).await;
        let nodo = |t: &'static str| NodeBuilder::new(t).bytes(vec![1]).build();
        let op = SendOptions::default().with_extra_stanza_nodes(vec![nodo("bot"), nodo("device-identity")]);
        let grupo: Jid = GRUPO.parse().unwrap();
        let e = n.cli.send(SendRequest::new(&grupo, wa::Message::text("hola")).with_options(op)).await.unwrap_err().to_string();
        assert!(!e.contains("reserved"), "aquí solo falla por no haber cuenta: {e}");
        let m = NodeBuilder::new("message").children([nodo("device-identity"), nodo("enc"), nodo("bot"), nodo("device-identity")]).build();
        let m = whatsapp_rust::send::una_sola_credencial(m);
        assert_eq!(m.children().unwrap().iter().map(|n| n.tag.to_string()).collect::<Vec<_>>(), ["device-identity", "enc", "bot"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn lo_que_whatsapp_rechaza_no_parece_enviado() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, _rx, _i, mut erx) = nucleo(d.path()).await;
        for antes in [true, false] {
            n.orden(Orden::Texto { chat: ANA.into(), texto: "hola".into(), cita: None, menciones: vec![] }).unwrap();
            let id = erx.try_recv().unwrap().id;
            // El rechazo llega antes o después de que la librería diga «listo».
            if antes {
                n.rechazado(ANA, &id, "479").unwrap();
            }
            n.interno(Interno::Enviado { chat: ANA.into(), id: id.clone(), res: Ok(None) }).unwrap();
            if !antes {
                n.rechazado(ANA, &id, "479").unwrap();
            }
            let entrega = |n: &Nucleo| n.h.as_ref().unwrap().mensaje(ANA, &id).unwrap().unwrap().entrega;
            assert_eq!(entrega(&n), Entrega::Fallo);
            // Mandarlo otra vez sí cuenta.
            n.reintenta_uno(ANA, &id).unwrap();
            assert_eq!((entrega(&n), erx.try_recv().unwrap().id), (Entrega::Pendiente, id.clone()));
            n.interno(Interno::Enviado { chat: ANA.into(), id: id.clone(), res: Ok(None) }).unwrap();
            assert_eq!(entrega(&n), Entrega::Enviado);
        }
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

    #[tokio::test(flavor = "multi_thread")]
    async fn avisa_a_todos_sin_nombrarlos() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, mut erx) = nucleo(d.path()).await;
        n.recibe(&llega(GRUPO, ANA, None, false, "A", wa::Message::text("mira"))).await.unwrap();
        let gente = vec![ANA.to_owned(), "77@lid".to_owned()];
        let a_todos = |o: Orden| Orden::ATodos { que: Box::new(o), gente: gente.clone() };
        let dice = |t: &str| Orden::Texto { chat: GRUPO.into(), texto: t.into(), cita: None, menciones: vec![ANA.into()] };
        n.orden(a_todos(dice("@573001 vengan"))).unwrap();
        let e = erx.try_recv().unwrap();
        assert_eq!(e.cita.as_ref().unwrap().mentioned_jid, gente, "cada quien una vez");
        let Que::Listo(m) = e.que else { panic!() };
        assert_eq!(m.text_content(), Some("@573001 vengan"));
        assert!(n.h.as_ref().unwrap().mensaje(GRUPO, &e.id).unwrap().unwrap().a_todos);
        // Si falla y se reintenta, el aviso no se pierde.
        n.interno(Interno::Enviado { chat: GRUPO.into(), id: e.id.clone(), res: Err("sin red".into()) }).unwrap();
        n.orden(Orden::Reintentar { chat: GRUPO.into(), id: e.id.clone() }).unwrap();
        assert_eq!(erx.try_recv().unwrap().cita.unwrap().mentioned_jid, gente);
        // Repetir un mensaje, y que el siguiente ya no avise a nadie de más.
        n.orden(a_todos(Orden::Reenviar { chat: GRUPO.into(), id: "A".into(), a: vec![GRUPO.into()] })).unwrap();
        assert_eq!(erx.try_recv().unwrap().cita.unwrap().mentioned_jid, gente);
        n.orden(Orden::Texto { chat: GRUPO.into(), texto: "ya".into(), cita: None, menciones: vec![] }).unwrap();
        assert!(erx.try_recv().unwrap().cita.is_none());
        drop(rx);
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
    async fn entra_como_android_solo_si_se_pide_y_ya_vinculado() {
        use wa::client_payload::user_agent::Platform;
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, ..) = nucleo(d.path()).await;
        let dice = |n: &Nucleo| {
            let p = n.cli.persistence_manager().get_device_snapshot().get_client_payload();
            (p.user_agent.platform, p.web_info.is_set())
        };
        let web = (Some(Platform::WEB), true);
        n.como_android(true).await;
        assert_eq!(dice(&n), web, "se vincula como web");
        assert!(*n.conectado.borrow(), "sin vincular no corta nada");
        n.como_android(false).await;
        n.cli.persistence_manager().process_command(wacore::store::commands::DeviceCommand::SetId(Some(YO.parse().unwrap()))).await;
        elige_perfil(&n.cli, d.path(), false).await;
        assert_eq!(dice(&n), web, "de fábrica sigue siendo web");
        n.como_android(true).await;
        assert_eq!(dice(&n), (Some(Platform::ANDROID), false));
        assert!(!*n.conectado.borrow(), "se conecta otra vez");
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Conexion(Conexion::Conectando))));
        // Una cuenta Business entra como tal, también al volver a abrir.
        let vincula = |negocio: &str| {
            let p = whatsapp_rust::types::events::PairSuccess::builder().id(YO.parse().unwrap()).lid(ANA_LID.parse().unwrap()).business_name(negocio.into()).platform("android".into()).build();
            Event::PairSuccess(p)
        };
        for (negocio, que) in [("Pan de Ana", Platform::SMB_ANDROID), ("", Platform::ANDROID)] {
            n.evento(&vincula(negocio)).await.unwrap();
            assert_eq!(dice(&n), (Some(que), false));
            elige_perfil(&n.cli, d.path(), true).await;
            assert_eq!(dice(&n), (Some(que), false));
        }
        n.como_android(false).await;
        assert_eq!(dice(&n), web, "al apagarlo vuelve a ser web");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn un_texto_de_una_sola_vista_sale_y_no_queda() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, mut erx) = nucleo(d.path()).await;
        n.recibe(&llega(ANA, ANA, None, false, "A", wa::Message::text("hola"))).await.unwrap();
        n.orden(Orden::TextoUnaVez { chat: ANA.into(), texto: " la clave es 123 ".into(), cita: Some("A".into()), menciones: vec![] }).unwrap();
        let e = erx.try_recv().unwrap();
        let sale = |que| {
            let Que::Listo(m) = que else { panic!() };
            assert!(m.is_view_once());
            assert_eq!(m.text_content(), Some("la clave es 123"));
        };
        assert!(e.cita.is_some());
        sale(e.que);
        let h = |n: &Nucleo| n.h.as_ref().unwrap().mensaje(ANA, &e.id).unwrap().unwrap();
        assert_eq!((h(&n).tipo, h(&n).texto.as_str()), (Tipo::UnaVez, ""));
        assert_eq!((n.h.as_ref().unwrap().crudo(ANA, &e.id).unwrap(), n.h.as_ref().unwrap().reserva(ANA, &e.id).unwrap()), (None, None), "nada en la base");
        // Lo mío no se abre.
        n.orden(Orden::AbrirUnaVez { chat: ANA.into(), id: e.id.clone() }).unwrap();
        assert!(n.en_curso.is_empty());
        // Si falla se puede repetir; cuando sale, se olvida.
        n.interno(Interno::Enviado { chat: ANA.into(), id: e.id.clone(), res: Err("sin red".into()) }).unwrap();
        n.orden(Orden::Reintentar { chat: ANA.into(), id: e.id.clone() }).unwrap();
        sale(erx.try_recv().unwrap().que);
        n.interno(Interno::Enviado { chat: ANA.into(), id: e.id.clone(), res: Ok(None) }).unwrap();
        assert!(n.por_salir.is_empty());
        // Sin el texto no se manda otra cosa en su lugar: se dice.
        n.h.as_ref().unwrap().fallo(ANA, &e.id).unwrap();
        rx.try_iter().count();
        n.orden(Orden::Reintentar { chat: ANA.into(), id: e.id.clone() }).unwrap();
        assert!(erx.try_recv().is_err());
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Aviso(_))));
        // Y el que llega se lee una vez.
        n.recibe(&llega(ANA, ANA, None, false, "B", de_una_vez("no le digas".into(), vec![]))).await.unwrap();
        let que = |n: &Nucleo| n.h.as_ref().unwrap().mensaje(ANA, "B").unwrap().unwrap();
        assert_eq!((que(&n).texto.as_str(), que(&n).extra), ("", Extra::UnaVez { que: Tipo::Texto, estado: UnaVez::Aqui }));
        n.interno(Interno::UnaVez { chat: ANA.into(), id: "B".into(), res: Ok(PathBuf::new()) }).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::TextoUnaVez { texto, .. } if texto == "no le digas")));
        assert_eq!(que(&n).extra, Extra::UnaVez { que: Tipo::Texto, estado: UnaVez::Abierta });
        assert!(n.h.as_ref().unwrap().por_abrir(ANA, "B").is_none());
    }

    #[test]
    fn la_privacidad_se_lee_como_se_cambia() {
        use whatsapp_rust::wacore::iq::privacy::PrivacySetting;
        let con = |v: &[CambioPrivacidad]| PrivacySettingsResponse { settings: v.iter().map(|c| de_privacidad(*c)).map(|(category, value)| PrivacySetting { category, value }).collect() };
        for ultima in [Ve::Todos, Ve::Contactos, Ve::Salvo, Ve::Nadie] {
            for (en_linea, lectura) in [(true, false), (false, true)] {
                let v = [CambioPrivacidad::Ultima(ultima), CambioPrivacidad::EnLinea(en_linea), CambioPrivacidad::Lectura(lectura)];
                assert!(v.iter().all(|c| { let (q, x) = de_privacidad(*c); q.is_valid_value(&x) }));
                assert_eq!(lee_privacidad(&con(&v)), Some(Privacidad { ultima, en_linea, lectura }));
                assert_eq!(lee_privacidad(&con(&v[..2])), None);
            }
        }
    }

    #[test]
    fn la_marca_de_una_sola_vista_va_sin_miniatura() {
        let mut m = wa::Message::default();
        let mut x = wa::message::ImageMessage::default();
        x.jpeg_thumbnail = Some(vec![1]);
        m.image_message = MessageField::some(x);
        assert!(marca_una_vez(&mut m) && m.image_message.as_option().unwrap().jpeg_thumbnail.is_none());
        let mut m = wa::Message::default();
        m.audio_message = MessageField::some(Default::default());
        assert!(marca_una_vez(&mut m));
        // Lo que acabó siendo un documento no sale sin la marca.
        let mut m = wa::Message::default();
        m.document_message = MessageField::some(Default::default());
        assert!(!marca_una_vez(&mut m));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn una_foto_y_una_voz_de_una_sola_vista_no_dejan_copia() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, mut erx) = nucleo(d.path()).await;
        let envios = d.path().join("medios/enviados");
        std::fs::create_dir_all(&envios).unwrap();
        let pon = |r: PathBuf| std::fs::write(&r, b"algo").map(|_| r).unwrap();
        let manda = |ruta: PathBuf, voz| Orden::ArchivoUnaVez { chat: ANA.into(), ruta, texto: "mira".into(), cita: None, menciones: vec![], voz };
        // Grabada aquí: se aparta, se puede repetir y se borra al salir.
        let voz = pon(envios.join("voz.ogg"));
        n.orden(manda(voz.clone(), Some((3, vec![5])))).unwrap();
        let e = erx.try_recv().unwrap();
        let Que::SubirUnaVez { ruta, como: Como::Voz { segundos: 3, .. }, .. } = &e.que else { panic!() };
        assert!(!voz.exists() && ruta.exists() && ruta.starts_with(&n.vistas));
        let m = n.h.as_ref().unwrap().mensaje(ANA, &e.id).unwrap().unwrap();
        assert_eq!((m.tipo, m.texto.as_str(), m.archivo, m.extra), (Tipo::UnaVez, "", None, Extra::UnaVez { que: Tipo::Voz, estado: UnaVez::Telefono }));
        n.interno(Interno::Enviado { chat: ANA.into(), id: e.id.clone(), res: Err("sin red".into()) }).unwrap();
        assert!(ruta.exists());
        n.orden(Orden::Reintentar { chat: ANA.into(), id: e.id.clone() }).unwrap();
        assert!(matches!(erx.try_recv().unwrap().que, Que::SubirUnaVez { .. }));
        n.interno(Interno::Enviado { chat: ANA.into(), id: e.id.clone(), res: Ok(None) }).unwrap();
        assert!(!ruta.exists() && n.por_salir.is_empty());
        // La de tus carpetas, y la que ya es de otro mensaje, no se tocan.
        let mia = pon(d.path().join("mia.jpg"));
        let otra = pon(envios.join("otra.jpg"));
        n.orden(Orden::Archivo { chat: ANA.into(), ruta: otra.clone(), texto: String::new(), cita: None, menciones: vec![] }).unwrap();
        erx.try_recv().unwrap();
        for r in [&mia, &otra] {
            n.orden(manda(r.clone(), None)).unwrap();
            let e = erx.try_recv().unwrap();
            n.interno(Interno::Enviado { chat: ANA.into(), id: e.id, res: Ok(None) }).unwrap();
            assert!(r.exists());
        }
        // Un documento no se manda, ni así ni de la forma normal.
        rx.try_iter().count();
        n.orden(manda(pon(d.path().join("a.pdf")), None)).unwrap();
        assert!(erx.try_recv().is_err() && rx.try_iter().any(|e| matches!(e, Evento::Aviso(_))));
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
    async fn lo_que_venia_en_camino_no_deshace_un_cambio() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, _e) = nucleo(d.path()).await;
        n.recibe(&llega(GRUPO, ANA, None, false, "A", wa::Message::text("hola"))).await.unwrap();
        let llega_grupo = |pedido, admin| Interno::Grupo(Box::new(GrupoCrudo { chat: GRUPO.into(), pedido, gente: vec![(ANA.to_owned(), None, admin, false)], ..Default::default() }));
        let grupos = || rx.try_iter().filter_map(|e| if let Evento::Grupo(g) = e { Some(g.gente[0].admin) } else { None }).collect::<Vec<_>>();
        n.pide_grupo(GRUPO.into(), false).unwrap();
        // Se le quita el cargo mientras la respuesta de antes viene en camino.
        n.interno(Interno::GrupoCambiado { chat: GRUPO.into(), foto: false, nota: None, admin: Some((ANA.into(), false)) }).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Administra { quien, si: false, .. } if quien == ANA)), "se sabe enseguida");
        n.interno(llega_grupo(true, true)).unwrap();
        assert!(grupos().is_empty(), "lo viejo no se cuenta");
        assert_eq!(n.pidiendo.get(GRUPO), Some(&None), "y se vuelve a preguntar");
        n.interno(llega_grupo(false, true)).unwrap();
        assert!(grupos().is_empty(), "ni lo que se preguntó por otro lado");
        n.interno(llega_grupo(true, false)).unwrap();
        assert_eq!(grupos(), [false]);
        assert!(n.pidiendo.is_empty());
        // Un fallo tampoco deja el grupo sin poder preguntarse.
        n.pide_grupo(GRUPO.into(), true).unwrap();
        n.interno(Interno::SinGrupo { chat: GRUPO.into(), avisa: true }).unwrap();
        assert!(n.pidiendo.is_empty() && rx.try_iter().any(|e| matches!(e, Evento::Aviso(_))));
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
    async fn la_foto_en_grande_llega_con_la_identidad_que_se_pidio() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, _e) = nucleo(d.path()).await;
        n.h.as_ref().unwrap().une(ANA_LID, ANA).unwrap();
        let (chica, f) = (d.path().join("chica.jpg"), d.path().join("ana.jpg"));
        std::fs::write(&f, "x").unwrap();
        std::fs::write(&chica, "x").unwrap();
        let ve = || rx.try_iter().filter_map(|e| if let Evento::FotoGrande { jid, archivo } = e { Some((jid, archivo)) } else { None }).collect::<Vec<_>>();
        for pide in [ANA_LID, ANA] {
            n.orden(Orden::FotoGrande { jid: pide.into() }).unwrap();
            assert!(n.en_curso.contains(&format!("foto|true|{ANA}")));
            n.interno(Interno::Foto { jid: ANA.into(), grande: true, res: Ok(Some(f.clone())) }).unwrap();
            assert_eq!(ve(), [(pide.to_owned(), f.clone())]);
        }
        // Sin la grande vale la chica; sin ninguna, se dice.
        n.orden(Orden::FotoGrande { jid: ANA_LID.into() }).unwrap();
        n.interno(Interno::Foto { jid: ANA.into(), grande: true, res: Ok(None) }).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Aviso(_))));
        n.h.as_ref().unwrap().pon_foto(ANA, ahora(), Some(&chica)).unwrap();
        n.interno(Interno::Foto { jid: ANA.into(), grande: true, res: Ok(None) }).unwrap();
        assert_eq!(ve(), [(ANA_LID.to_owned(), chica.clone())]);
        n.conectado.send_replace(false);
        n.orden(Orden::FotoGrande { jid: ANA_LID.into() }).unwrap();
        assert_eq!(ve(), [(ANA_LID.to_owned(), chica)]);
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
    fn los_stickers_de_antes_recuperan_su_sonido() {
        let h = Historial::en_memoria().unwrap();
        for (id, con) in [("CON", true), ("SIN", false)] {
            let mut s = wa::message::StickerMessage::default();
            if con {
                let mut a = wa::message::AudioMessage::default();
                a.seconds = Some(4);
                s.audio = Some(wa::message::sticker_message::Audio::AudioMessage(Box::new(a)));
            }
            let mut m = wa::Message::default();
            m.sticker_message = MessageField::some(s);
            let c = crate::decodifica::Contenido { tipo: Tipo::Sticker, medio: Some(Medio { ancho: 256, ..Default::default() }), crudo: m.encode_to_vec(), ..Default::default() };
            h.guarda(&Nuevo { chat: "1@s.whatsapp.net".into(), id: id.into(), autor: "1@s.whatsapp.net".into(), mio: false, hora: 9, entrega: Entrega::Entregado, contenido: c }).unwrap();
        }
        assert_eq!(h.marca_sonidos(dura_crudo).unwrap(), 1);
        let de = |id: &str| h.mensaje("1@s.whatsapp.net", id).unwrap().unwrap();
        assert!(de("CON").suena() && !de("SIN").suena());
        let m = de("CON").medio.unwrap();
        assert_eq!((m.segundos, m.ancho), (4, 256));
    }

    #[test]
    fn el_sonido_de_un_sticker_va_con_el() {
        let d = tempfile::tempdir().unwrap();
        let (medios, dir) = (d.path().join("medios"), d.path().join("stickers"));
        std::fs::create_dir(&medios).unwrap();
        let a = medios.join("a.webp");
        std::fs::write(&a, "dibujo").unwrap();
        let mudo = guarda_sticker(&a, &dir).unwrap();
        assert!(!sonido_de(&mudo).exists());
        std::fs::write(sonido_de(&a), "sonido").unwrap();
        let con = guarda_sticker(&a, &dir).unwrap();
        assert_ne!(mudo, con);
        assert_eq!(std::fs::read(sonido_de(&con)).unwrap(), b"sonido");
        // Uno premium se guarda tal cual: va firmado.
        let p = medios.join("p.was");
        std::fs::write(&p, crate::was::de_muestra()).unwrap();
        let g = guarda_sticker(&p, &dir).unwrap();
        assert_eq!((g.extension().unwrap().to_str(), std::fs::read(&g).unwrap()), (Some("was"), crate::was::de_muestra()));
        // Al borrarse el mensaje se van los dos; los guardados se quedan.
        borra_medio(d.path(), Some(a.clone()));
        assert!(!a.exists() && !sonido_de(&a).exists() && con.exists() && sonido_de(&con).exists());
        // Lo que dura sale del último bloque.
        let mut o = b"OggS\0\0".to_vec();
        o.extend([0; 40]);
        o.extend(b"OggS\0\x04");
        o.extend((48_000i64 * 7).to_le_bytes());
        assert_eq!((dura_ogg(&o), dura_ogg(b"nada")), (Some(7), None));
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
        let a = n.h.as_ref().unwrap().archivo_hoja(&crate::especial::Hoja { clave: clave.clone(), ..Default::default() });
        std::fs::create_dir_all(a.parent().unwrap()).unwrap();
        std::fs::write(&a, b"foto").unwrap();
        while rx.try_recv().is_ok() {}
        n.interno(Interno::Hoja { clave: clave.clone(), res: Ok(7) }).unwrap();
        let con = rx.try_iter().filter(|e| matches!(e, Evento::Mensaje(m) if matches!(&m.extra, Extra::Botones(b) if b.hojas[0].archivo.as_ref() == Some(&a) && b.hojas[0].segundos == 7))).count();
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

    #[tokio::test(flavor = "multi_thread")]
    async fn una_comunidad_dice_tambien_donde_no_estoy() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, _e) = nucleo(d.path()).await;
        let (padre, nuevo, ajeno, oculto) = ("20@g.us", "21@g.us", "22@g.us", "23@g.us");
        let asuntos = |mios: &[&str]| {
            let suyo = |j: &&str| ((*j).to_owned(), Some(format!("grupo {j}")), Some(Puesto::Grupo { de: padre.into() }));
            Interno::Asuntos([(padre.to_owned(), Some("El barrio".into()), Some(Puesto::Padre))].into_iter().chain(mios.iter().map(suyo)).collect())
        };
        let cambio = |rx: &std::sync::mpsc::Receiver<Evento>| rx.try_iter().any(|e| matches!(e, Evento::ComunidadCambio));
        let lista = |n: &mut Nucleo, rx: &std::sync::mpsc::Receiver<Evento>| {
            let g = |j: &str| Subgrupo { jid: j.into(), nombre: j.into(), cuantos: Some(4), estoy: false };
            n.interno(Interno::Subgrupos { jid: padre.into(), v: Some(vec![(g(GRUPO), false), (g(nuevo), false), (g(ajeno), false), (g(oculto), true)]) }).unwrap();
            rx.try_iter().find_map(|e| if let Evento::Comunidad { grupos, .. } = e { Some(grupos.unwrap().into_iter().map(|g| (g.jid, g.estoy)).collect::<Vec<_>>()) } else { None }).unwrap()
        };
        n.interno(asuntos(&[GRUPO])).unwrap();
        assert!(cambio(&rx));
        n.interno(asuntos(&[GRUPO])).unwrap();
        assert!(!cambio(&rx), "sin cambios no se vuelve a preguntar");
        let si = |j: &str, si: bool| (j.to_owned(), si);
        assert_eq!(lista(&mut n, &rx), [si(GRUPO, true), si(nuevo, false), si(ajeno, false)], "el escondido no se enseña");
        // Entré a otro, aquí o desde el teléfono: sale en la lista de una vez.
        n.recien.extend([padre.to_owned(), nuevo.to_owned()]);
        n.interno(asuntos(&[GRUPO, nuevo])).unwrap();
        assert!(cambio(&rx));
        let v = n.h.as_ref().unwrap().chats().unwrap();
        assert!(v.iter().any(|c| c.jid == nuevo && c.comunidad.as_ref().is_some_and(|k| k.jid == padre)) && v.iter().all(|c| c.jid != padre));
        assert_eq!(lista(&mut n, &rx), [si(GRUPO, true), si(nuevo, true), si(ajeno, false)]);
        // Salí: deja de ser de los míos.
        n.interno(Interno::Fuera(nuevo.into())).unwrap();
        n.interno(asuntos(&[GRUPO])).unwrap();
        assert!(cambio(&rx));
        assert_eq!(lista(&mut n, &rx)[1], si(nuevo, false));
        // Si WhatsApp no contesta se dice, no se da por vacía.
        n.conectado.send_replace(false);
        n.orden(Orden::Comunidad { jid: padre.into() }).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Comunidad { grupos: None, .. })));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn un_enlace_pregunta_o_abre_el_grupo() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, _e) = nucleo(d.path()).await;
        let inv = || Interno::Invitacion { chat: GRUPO.into(), inv: Box::new(Invitacion { codigo: "K".into(), cuantos: 3, ..Default::default() }) };
        n.interno(inv()).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Invitacion(i) if i.cuantos == 3)), "no estoy: se pregunta");
        // Entrar lo deja en la lista y lo abre.
        use whatsapp_rust::JoinGroupResult as R;
        n.interno(entro::<String>(Ok(R::Joined(GRUPO.parse().unwrap())), "Vecinos".into())).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::ChatListo { jid } if jid == GRUPO)));
        n.interno(inv()).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::ChatListo { jid } if jid == GRUPO)), "ya estoy: se abre");
        // De uno del que salí, otra vez se pregunta.
        n.interno(Interno::Fuera(GRUPO.into())).unwrap();
        n.interno(inv()).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Invitacion(_))));
        assert!(matches!(entro::<String>(Ok(R::PendingApproval(GRUPO.parse().unwrap())), String::new()), Interno::Aviso(t) if t.contains("te acepte")));
        // Sin conexión lo dice, no se queda callado.
        n.conectado.send_replace(false);
        n.orden(Orden::Invitacion { codigo: "K".into() }).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Aviso(t) if t.contains("Sin conexión"))));
    }

    fn foto(texto: &str) -> wa::Message {
        let mut x = wa::message::ImageMessage::default();
        (x.mimetype, x.media_key, x.direct_path) = (Some("image/jpeg".into()), Some(vec![7; 32]), Some("/v/f".into()));
        x.caption = (!texto.is_empty()).then(|| texto.into());
        let mut m = wa::Message::default();
        m.image_message = MessageField::some(x);
        m
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn un_album_llega_entero_y_en_orden() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, _e) = nucleo(d.path()).await;
        let chat: Jid = GRUPO.parse().unwrap();
        n.recibe(&llega(GRUPO, ANA, None, false, "A", wa::Message::text("¿y las fotos?"))).await.unwrap();
        // El que las une no se ve, pero dice a qué responden todas.
        let mut padre = une_album(2, 1);
        let mut x = wa::ContextInfo::default();
        (x.stanza_id, x.participant) = (Some("A".into()), Some(ANA.into()));
        x.quoted_message = MessageField::some(wa::Message::text("¿y las fotos?"));
        padre.set_context_info(x);
        n.recibe(&llega(GRUPO, ANA, None, false, "P", padre.clone())).await.unwrap();
        // Todas en el mismo segundo y con identificadores al revés. Unos las
        // mandan envueltas y otros no.
        let clave = || {
            let mut k = wa::MessageKey::default();
            k.id = Some("P".into());
            k
        };
        n.recibe(&llega(GRUPO, ANA, None, false, "Z", wacore::proto_helpers::wrap_as_album_child(foto("aquí van"), clave()))).await.unwrap();
        let mut suelta = foto("");
        asocia(&mut suelta, &chat, "P");
        n.recibe(&llega(GRUPO, ANA, None, false, "Y", suelta)).await.unwrap();
        let mut video = wa::Message::default();
        video.video_message = MessageField::some(Default::default());
        asocia(&mut video, &chat, "P");
        let mut f = wa::message::FutureProofMessage::default();
        f.message = MessageField::some(video);
        let mut temporal = wa::Message::default();
        temporal.ephemeral_message = MessageField::some(f);
        n.recibe(&llega(GRUPO, ANA, None, false, "B", temporal)).await.unwrap();
        let h = n.h.as_ref().unwrap();
        let mut v: Vec<Mensaje> = h.pagina(GRUPO, None, 9).unwrap().into_iter().filter(|m| m.album == "P").collect();
        v.sort_by_key(|m| m.lugar);
        assert_eq!(v.iter().map(|m| (m.id.as_str(), m.tipo)).collect::<Vec<_>>(), [("Z", Tipo::Imagen), ("Y", Tipo::Imagen), ("B", Tipo::Video)]);
        assert_eq!(h.pagina(GRUPO, None, 9).unwrap().len(), 4, "el que las une no aparece");
        assert_eq!(v[0].cita.as_ref().map(|c| c.id.as_str()), Some("A"));
        // Una versión en alta calidad se asocia igual y no es un álbum.
        let mut hd = foto("");
        asocia(&mut hd, &chat, "Z");
        hd.message_context_info.as_option_mut().unwrap().message_association.as_option_mut().unwrap().association_type = Some(wa::message_association::AssociationType::HD_IMAGE_DUAL_UPLOAD);
        assert!(matches!(decodifica(&hd), Decodificado::Contenido(c) if c.album.is_empty()));
        // Reaccionar al álbum entero, o ir a él, es hacerlo con la primera.
        let mut r = wa::message::ReactionMessage::default();
        (r.key, r.text) = (MessageField::some(clave()), Some("🔥".into()));
        let mut m = wa::Message::default();
        m.reaction_message = MessageField::some(r);
        n.recibe(&llega(GRUPO, ANA, None, false, "R", m)).await.unwrap();
        assert_eq!(n.h.as_ref().unwrap().mensaje(GRUPO, "Z").unwrap().unwrap().reacciones, [("🔥".to_owned(), 1)]);
        while rx.try_recv().is_ok() {}
        n.orden(Orden::AbrirEn { chat: GRUPO.into(), id: "P".into() }).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::PaginaEn { id, .. } if id == "Z")));
        // Quien lo cita dice qué traía.
        let mut x = wa::ContextInfo::default();
        (x.stanza_id, x.quoted_message) = (Some("P".into()), MessageField::some(padre));
        n.recibe(&llega(GRUPO, ANA, None, false, "Q", wa::Message::text_with_context("lindas", x))).await.unwrap();
        let h = n.h.as_ref().unwrap();
        assert_eq!(h.mensaje(GRUPO, "Q").unwrap().unwrap().cita.unwrap().texto, "Álbum: 2 fotos y 1 video");
        // Al irse la última no queda nada del álbum.
        for id in ["Z", "Y"] {
            h.elimina(GRUPO, id).unwrap();
        }
        let b = h.mensaje(GRUPO, "B").unwrap().unwrap();
        assert_eq!((b.album.as_str(), b.cita.is_some()), ("P", true));
        h.quita(GRUPO, "B").unwrap();
        h.quita(GRUPO, "A").unwrap();
        assert_eq!(h.visto_en(GRUPO, "P").unwrap(), "P");
        h.guarda(&Nuevo { chat: GRUPO.into(), id: "N".into(), autor: ANA.into(), mio: false, hora: 5, entrega: Entrega::Enviado, contenido: crate::decodifica::Contenido { tipo: Tipo::Imagen, album: "P".into(), ..Default::default() } }).unwrap();
        assert!(h.mensaje(GRUPO, "N").unwrap().unwrap().cita.is_none(), "la cita también se fue");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn un_album_sale_junto_y_se_reintenta_junto() {
        let d = tempfile::tempdir().unwrap();
        let (mut n, rx, _i, mut erx) = nucleo(d.path()).await;
        n.recibe(&llega(GRUPO, ANA, None, false, "A", wa::Message::text("manda las fotos"))).await.unwrap();
        let rutas: Vec<PathBuf> = (0..3).map(|i| d.path().join(format!("{i}.png"))).collect();
        for r in &rutas {
            image::RgbImage::new(4, 3).save(r).unwrap();
        }
        let vacio = d.path().join("vacio.png");
        std::fs::write(&vacio, b"").unwrap();
        assert!(va_en_album(&rutas[0]) && !va_en_album(Path::new("a.pdf")) && !va_en_album(Path::new("a.gif")));
        let van = rutas.iter().cloned().chain([vacio]).collect();
        let o = Orden::Album { chat: GRUPO.into(), rutas: van, texto: " @573001 ahí van ".into(), cita: Some("A".into()), menciones: vec![ANA.into()] };
        n.orden(Orden::ATodos { que: Box::new(o), gente: vec!["77@lid".into()] }).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Evento::Aviso(t) if t.starts_with("1 no se"))), "lo vacío se dice");
        let e = erx.try_recv().unwrap();
        assert!(erx.try_recv().is_err(), "es un solo envío");
        assert_eq!(e.cita.as_ref().and_then(|c| c.stanza_id.as_deref()), Some("A"));
        let Que::Album(v) = e.que else { panic!("va junto") };
        assert_eq!(v.iter().map(|p| p.nombra.as_ref().map_or(0, |x| x.mentioned_jid.len())).collect::<Vec<_>>(), [2, 0, 0], "avisa solo la primera");
        for (p, r) in v.iter().zip(&rutas) {
            assert!(matches!(&p.que, Que::Subir { ruta, .. } if ruta == r));
        }
        let ids: Vec<String> = v.into_iter().map(|p| p.id).collect();
        let lee = |n: &Nucleo, i: usize| n.h.as_ref().unwrap().mensaje(GRUPO, &ids[i]).unwrap().unwrap();
        for i in 0..3 {
            let m = lee(&n, i);
            assert_eq!((m.album.as_str(), m.lugar, m.entrega), (e.id.as_str(), i as u32, Entrega::Pendiente));
        }
        assert_eq!(lee(&n, 0).texto, "@573001 ahí van");
        // Fallan dos: vuelven a salir juntas, en otro álbum.
        n.interno(Interno::Enviado { chat: GRUPO.into(), id: ids[1].clone(), res: Ok(None) }).unwrap();
        for i in [0, 2] {
            n.interno(Interno::Enviado { chat: GRUPO.into(), id: ids[i].clone(), res: Err("sin red".into()) }).unwrap();
        }
        n.orden(Orden::Reintentar { chat: GRUPO.into(), id: ids[2].clone() }).unwrap();
        let otra = erx.try_recv().unwrap();
        assert_eq!(otra.cita.as_ref().and_then(|c| c.stanza_id.as_deref()), Some("A"));
        let Que::Album(v) = otra.que else { panic!("va junto") };
        assert_eq!(v.iter().map(|p| &p.id).collect::<Vec<_>>(), [&ids[0], &ids[2]]);
        assert_eq!(v[0].nombra.as_ref().unwrap().mentioned_jid.len(), 2, "el aviso no se pierde");
        assert_eq!((lee(&n, 0).album, lee(&n, 1).album), (otra.id.clone(), e.id.clone()));
        // Falla una: sale suelta, y sigue diciendo a qué responde.
        n.interno(Interno::Enviado { chat: GRUPO.into(), id: ids[2].clone(), res: Ok(None) }).unwrap();
        n.interno(Interno::Enviado { chat: GRUPO.into(), id: ids[0].clone(), res: Err("sin red".into()) }).unwrap();
        n.orden(Orden::Reintentar { chat: GRUPO.into(), id: ids[0].clone() }).unwrap();
        let sola = erx.try_recv().unwrap();
        assert!(sola.id == ids[0] && matches!(sola.que, Que::Subir { .. }));
        assert_eq!(sola.cita.as_ref().and_then(|c| c.stanza_id.as_deref()), Some("A"));
        assert!(lee(&n, 0).album.is_empty() && lee(&n, 0).cita.is_some());
        // Reenviado sigue siendo un álbum; con una sola, no hace falta.
        for (i, id) in ["F", "G"].into_iter().enumerate() {
            let mut m = foto(["dos", ""][i]);
            asocia(&mut m, &GRUPO.parse().unwrap(), "P");
            n.recibe(&llega(GRUPO, ANA, None, false, id, m)).await.unwrap();
        }
        n.orden(Orden::ReenviarAlbum { chat: GRUPO.into(), ids: vec!["F".into(), "G".into()], a: vec![ANA.into()] }).unwrap();
        let f = erx.try_recv().unwrap();
        let Que::Album(v) = f.que else { panic!("va junto") };
        assert!(f.chat == ANA && v.len() == 2 && v.iter().all(|p| matches!(&p.que, Que::Listo(m) if m.image_message.is_set())));
        // Lo que sale por la red: cuántas esperar y de qué álbum es cada una.
        let mut m = foto("x");
        asocia(&mut m, &GRUPO.parse().unwrap(), "P");
        let k = m.message_context_info.as_option().unwrap().message_association.as_option().unwrap().parent_message_key.as_option().unwrap();
        assert_eq!((k.remote_jid.as_deref(), k.from_me, k.id.as_deref()), (Some(GRUPO), Some(true), Some("P")));
        let a = une_album(3, 0);
        let a = a.album_message.as_option().unwrap();
        assert_eq!((a.expected_image_count, a.expected_video_count), (Some(3), None));
    }
}
