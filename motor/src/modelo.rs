//! Lo que comparten el motor y la ventana. Aquí no hay ningún tipo de
//! whatsapp-rust: la ventana no sabe qué librería hay debajo.

use crate::especial::Extra;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Tipo {
    #[default]
    Texto,
    Imagen,
    Video,
    Gif,
    Audio,
    Voz,
    Sticker,
    Documento,
    Contacto,
    Ubicacion,
    Encuesta,
    /// Botones, listas, carruseles, cobros, pedidos, invitaciones y HTML Rich.
    Interactivo,
    UnaVez,
    Eliminado,
    Desconocido,
}

impl Tipo {
    pub const TODOS: [Tipo; 15] = [
        Tipo::Texto,
        Tipo::Imagen,
        Tipo::Video,
        Tipo::Gif,
        Tipo::Audio,
        Tipo::Voz,
        Tipo::Sticker,
        Tipo::Documento,
        Tipo::Contacto,
        Tipo::Ubicacion,
        Tipo::Encuesta,
        Tipo::Interactivo,
        Tipo::UnaVez,
        Tipo::Eliminado,
        Tipo::Desconocido,
    ];
    /// Clave que se guarda en la base: no cambiar las existentes.
    pub fn clave(self) -> &'static str {
        match self {
            Tipo::Texto => "texto",
            Tipo::Imagen => "imagen",
            Tipo::Video => "video",
            Tipo::Gif => "gif",
            Tipo::Audio => "audio",
            Tipo::Voz => "voz",
            Tipo::Sticker => "sticker",
            Tipo::Documento => "documento",
            Tipo::Contacto => "contacto",
            Tipo::Ubicacion => "ubicacion",
            Tipo::Encuesta => "encuesta",
            Tipo::Interactivo => "interactivo",
            Tipo::UnaVez => "una_vez",
            Tipo::Eliminado => "eliminado",
            Tipo::Desconocido => "desconocido",
        }
    }
    pub fn de_clave(c: &str) -> Tipo {
        Tipo::TODOS.into_iter().find(|t| t.clave() == c).unwrap_or(Tipo::Desconocido)
    }
    pub fn tiene_archivo(self) -> bool {
        matches!(
            self,
            Tipo::Imagen | Tipo::Video | Tipo::Gif | Tipo::Audio | Tipo::Voz | Tipo::Sticker | Tipo::Documento
        )
    }
    /// Cómo se nombra en la lista de chats cuando el mensaje no trae texto.
    pub fn resumen(self) -> &'static str {
        match self {
            Tipo::Texto => "",
            Tipo::Imagen => "Foto",
            Tipo::Video => "Video",
            Tipo::Gif => "GIF",
            Tipo::Audio => "Audio",
            Tipo::Voz => "Nota de voz",
            Tipo::Sticker => "Sticker",
            Tipo::Documento => "Documento",
            Tipo::Contacto => "Contacto",
            Tipo::Ubicacion => "Ubicación",
            Tipo::Encuesta => "Encuesta",
            Tipo::Interactivo => "Mensaje interactivo",
            Tipo::UnaVez => "Mensaje de una sola vista",
            Tipo::Eliminado => "Mensaje eliminado",
            Tipo::Desconocido => "Mensaje no compatible todavía",
        }
    }
}

/// Estado de un mensaje propio. El orden importa: solo avanza.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Entrega {
    Fallo = 0,
    #[default]
    Pendiente = 1,
    Enviado = 2,
    Entregado = 3,
    Leido = 4,
}

impl Entrega {
    pub fn de(n: i64) -> Entrega {
        match n {
            0 => Entrega::Fallo,
            1 => Entrega::Pendiente,
            2 => Entrega::Enviado,
            3 => Entrega::Entregado,
            _ => Entrega::Leido,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Medio {
    pub mime: String,
    pub nombre: String,
    pub ancho: u32,
    pub alto: u32,
    pub segundos: u32,
    pub bytes: u64,
    pub animado: bool,
    /// Forma de una nota de voz: 64 alturas de 0 a 100.
    pub onda: Vec<u8>,
}

/// El sonido de un sticker, en un archivo a su lado.
pub fn sonido_de(sticker: &std::path::Path) -> PathBuf {
    sticker.with_extension("ogg")
}
/// Lo que dura un Ogg de Opus: el último bloque dice por qué muestra va.
pub(crate) fn dura_ogg(d: &[u8]) -> Option<u32> {
    let i = d.windows(4).rposition(|x| x == b"OggS")?;
    let n = i64::from_le_bytes(d.get(i + 6..i + 14)?.try_into().ok()?);
    Some((n.max(0) as f64 / 48_000.0).round().clamp(1.0, 3600.0) as u32)
}

/// Cómo se le dice a quien no se conoce: nunca con su `@lid`, que parece un
/// teléfono y no lo es.
pub const ANONIMO: &str = "Participante";

/// El «chat» donde viven los estados. No sale en la lista.
pub const ESTADOS: &str = "status@broadcast";
/// Lo que dura un estado, en segundos.
pub const DURA_ESTADO: i64 = 86400;

/// Meta AI. No es una persona: WhatsApp la trata aparte.
pub const META: &str = "867051314767696@bot";
/// El teléfono con el que se conocía antes. Escribirle ahí no sirve.
pub(crate) const META_TEL: &str = "13135550002@s.whatsapp.net";

/// Alguien nombrado con @ en un texto.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nombrado {
    /// Los dígitos que van tras la @, tal como están en el texto.
    pub num: String,
    /// Quién es. Con teléfono si se conoce; si no, su `@lid`.
    pub jid: String,
    pub yo: bool,
}
impl Nombrado {
    /// Su JID con la misma identidad que lleva el texto: es lo que WhatsApp
    /// espera al mandarlo otra vez.
    pub fn escrito(&self) -> String {
        if self.jid.split(['@', ':']).next() == Some(self.num.as_str()) { self.jid.clone() } else { format!("{}@lid", self.num) }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cita {
    pub id: String,
    pub autor: String,
    pub texto: String,
    /// A quién nombra, como lo dijo WhatsApp. `None`: se guardó sin ese dato.
    pub dichos: Option<Vec<String>>,
    /// Lo mismo, ya sabiendo quién es quién.
    pub nombra: Vec<Nombrado>,
    /// Miniatura de lo citado, si tiene foto.
    pub mini: Vec<u8>,
    /// Lo citado, si es un sticker que está aquí. Se llena al leer.
    pub archivo: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mensaje {
    pub chat: String,
    pub id: String,
    /// JID de quien escribe, tal como llegó (los grupos usan @lid).
    pub autor: String,
    pub mio: bool,
    /// Segundos Unix.
    pub hora: i64,
    pub tipo: Tipo,
    pub texto: String,
    pub medio: Option<Medio>,
    pub cita: Option<Cita>,
    pub editado: bool,
    pub entrega: Entrega,
    /// Segundos Unix en que desaparece; 0 = nunca.
    pub caduca: i64,
    /// Miniatura JPEG que viene dentro del mensaje.
    pub mini: Vec<u8>,
    /// Archivo ya descargado.
    pub archivo: Option<PathBuf>,
    /// Emoji y cuántas personas lo pusieron.
    pub reacciones: Vec<(String, u32)>,
    /// El que puse yo; vacío si ninguno.
    pub mi_reaccion: String,
    pub extra: Extra,
    /// Las menciones del texto. Un número con @ que no esté aquí no lo es.
    pub nombra: Vec<Nombrado>,
    /// Nombra a todo el grupo.
    pub a_todos: bool,
    pub destacado: bool,
    /// Lo que dice una nota de voz, si se transcribió.
    pub transcrito: String,
    /// El álbum al que pertenece, si llegó en uno, y qué puesto tiene ahí.
    pub album: String,
    pub lugar: u32,
}

impl Mensaje {
    /// Un sticker con sonido.
    pub fn suena(&self) -> bool {
        self.tipo == Tipo::Sticker && self.medio.as_ref().is_some_and(|m| m.segundos > 0)
    }
    /// Lo que se oye: el propio archivo, o el que va al lado de un sticker.
    pub fn que_suena(&self) -> Option<PathBuf> {
        let a = self.archivo.as_ref()?;
        match self.tipo {
            Tipo::Voz | Tipo::Audio => Some(a.clone()),
            _ if self.suena() => Some(sonido_de(a)).filter(|s| s.is_file()),
            _ => None,
        }
    }
}

/// Un mensaje que saldrá más tarde.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Programado {
    pub n: i64,
    pub chat: String,
    pub texto: String,
    pub menciones: Vec<String>,
    pub cita: Option<String>,
    /// Segundos Unix.
    pub hora: i64,
    /// Se le pasó la hora: ya no sale sin preguntar.
    pub tarde: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ConProgramado {
    EnviaYa,
    Mueve(i64),
    Cancela,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chat {
    pub jid: String,
    pub nombre: String,
    pub grupo: bool,
    pub hora: i64,
    /// En un grupo, quién escribió lo último, si no fui yo.
    pub de: String,
    pub resumen: String,
    pub nombra: Vec<Nombrado>,
    pub ultimo_mio: bool,
    pub ultima_entrega: Entrega,
    pub sin_leer: u32,
    pub fijado: bool,
    pub silenciado: bool,
    pub archivado: bool,
    /// Señalado como no leído, sin mensajes nuevos.
    pub marcado: bool,
    /// Un grupo del que ya no soy parte.
    pub fuera: bool,
    pub interes: Interes,
    /// Su propio fondo, como lo escribió la ventana: aquí no se interpreta.
    pub fondo: Option<String>,
    pub comunidad: Option<Comunidad>,
}

/// Lo que se sabe de un grupo antes de entrar por su enlace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Invitacion {
    pub codigo: String,
    pub nombre: String,
    pub descripcion: String,
    pub cuantos: usize,
    /// Alguien que administra tiene que aceptar.
    pub aprobar: bool,
}

/// La comunidad a la que pertenece un grupo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comunidad {
    pub jid: String,
    pub nombre: String,
    /// Este es su grupo de avisos.
    pub avisos: bool,
}

/// Un grupo de una comunidad, esté yo o no.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Subgrupo {
    pub jid: String,
    pub nombre: String,
    pub cuantos: Option<u32>,
    pub estoy: bool,
}

/// Qué es un grupo dentro de su comunidad.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Puesto {
    /// La comunidad misma: no es un chat.
    Padre,
    Avisos { de: String },
    Grupo { de: String },
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Conexion {
    #[default]
    Iniciando,
    /// Falta vincular: contenido del QR vigente.
    SinVincular {
        qr: Option<String>,
    },
    Conectando,
    Conectado,
    /// Con el motivo, para mostrarlo tal cual.
    Desconectado(String),
}

/// A quién le enseña WhatsApp mi última vez.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ve {
    Todos,
    Contactos,
    /// Mis contactos menos algunos, que se eligen en el teléfono.
    Salvo,
    Nadie,
}

/// Es de la cuenta: vale también en el teléfono.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Privacidad {
    pub ultima: Ve,
    /// «En línea» lo ven todos; si no, los mismos que mi última vez.
    pub en_linea: bool,
    /// Se avisa cuando leo.
    pub lectura: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CambioPrivacidad {
    Ultima(Ve),
    EnLinea(bool),
    Lectura(bool),
}

/// De qué avisa un chat. Es de este equipo: WhatsApp no se entera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Interes {
    #[default]
    Todo,
    /// Solo lo que es para mí: que me nombren, que nombren a todos o que me
    /// respondan.
    Menciones,
    Nada,
}

/// Por qué un mensaje es para mí, si lo es.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Por {
    #[default]
    Nada,
    Mencion,
    Todos,
    Respuesta,
}

/// Hasta cuándo no avisa un chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Silencio {
    #[default]
    No,
    Siempre,
    /// Segundos Unix en que vuelve a avisar.
    Hasta(i64),
}
impl Silencio {
    /// Como lo da WhatsApp: negativo es para siempre, y según de dónde venga
    /// está en segundos o en milisegundos.
    pub fn de_whatsapp(fin: i64) -> Self {
        match fin {
            0 => Silencio::No,
            f if f < 0 => Silencio::Siempre,
            f if f > 100_000_000_000 => Silencio::Hasta(f / 1000),
            f => Silencio::Hasta(f),
        }
    }
    /// En la base: 0 no, 1 siempre, y si no, la hora en que termina.
    pub(crate) fn numero(self) -> i64 {
        match self {
            Silencio::No => 0,
            Silencio::Siempre => 1,
            Silencio::Hasta(f) => f.max(2),
        }
    }
}

/// Algo que se le hace a un chat entero.
#[derive(Clone, Debug, PartialEq)]
pub enum Cambio {
    Silencio(Silencio),
    Fijado(bool),
    Archivado(bool),
    /// Señalarlo para después, o quitarle la señal y lo que tenga sin leer.
    NoLeido(bool),
    /// Borra los mensajes hasta esa hora y deja el chat. Es en todos los
    /// dispositivos de la cuenta, no en los de la otra persona.
    Vaciar { hasta: i64 },
    /// Además quita el chat de la lista.
    Eliminar { hasta: i64 },
}

/// Quien está en un grupo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Persona {
    /// Como la llama el grupo: sirve para pedir cambios sobre ella.
    pub jid: String,
    pub nombre: String,
    pub admin: bool,
    pub creador: bool,
    pub yo: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grupo {
    pub chat: String,
    pub nombre: String,
    pub descripcion: String,
    pub soy_admin: bool,
    /// Cambiar el nombre y la foto.
    pub puedo_editar: bool,
    pub puedo_agregar: bool,
    /// Solo escribe quien administra.
    pub solo_admins: bool,
    /// Solo quien administra cambia el nombre, la foto y la descripción.
    pub cerrado: bool,
    pub todos_agregan: bool,
    /// Quien entra con el enlace espera a que alguien lo acepte.
    pub aprobar: bool,
    /// Segundos que duran los mensajes nuevos; 0 = para siempre.
    pub temporal: u32,
    /// Quienes esperan entrar: (JID, nombre). Solo lo sabe quien administra.
    pub esperan: Vec<(String, String)>,
    /// Primero quienes administran, y luego por nombre.
    pub gente: Vec<Persona>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CambioGrupo {
    Nombre(String),
    Foto(PathBuf),
    Agregar(Vec<String>),
    Sacar(String),
    Admin(String, bool),
    /// `nuevo`: el que había deja de servir.
    Enlace { nuevo: bool },
    Salir,
    /// Vacía la quita.
    Descripcion(String),
    SoloAdmins(bool),
    Cerrado(bool),
    TodosAgregan(bool),
    Aprobar(bool),
    Temporal(u32),
    /// Dejar entrar a esas personas, o no.
    Entra(Vec<String>, bool),
}

/// Lo que la ventana le pide al motor.
#[derive(Clone, Debug)]
pub enum Orden {
    /// Número con código de país, solo dígitos.
    PedirCodigo(String),
    Chats,
    Abrir { chat: String },
    Anteriores { chat: String, antes_de: (i64, String) },
    /// Pide al teléfono mensajes más viejos que los guardados.
    PedirAlTelefono { chat: String },
    /// `menciones`: JID de las personas nombradas con @ en el texto.
    Texto { chat: String, texto: String, cita: Option<String>, menciones: Vec<String> },
    /// Un texto que solo se puede abrir una vez. Aquí no queda lo que decía.
    TextoUnaVez { chat: String, texto: String, cita: Option<String>, menciones: Vec<String> },
    /// Una foto o un video así. Con `voz` (segundos y onda), una grabación.
    ArchivoUnaVez { chat: String, ruta: PathBuf, texto: String, cita: Option<String>, menciones: Vec<String>, voz: Option<(u32, Vec<u8>)> },
    Archivo { chat: String, ruta: PathBuf, texto: String, cita: Option<String>, menciones: Vec<String> },
    /// Varias fotos o videos juntos; el texto va con el primero. Cuáles sirven
    /// lo dice `va_en_album`.
    Album { chat: String, rutas: Vec<PathBuf>, texto: String, cita: Option<String>, menciones: Vec<String> },
    /// Una grabación en Ogg/Opus.
    Voz { chat: String, ruta: PathBuf, segundos: u32, onda: Vec<u8>, cita: Option<String> },
    Sticker { chat: String, ruta: PathBuf, cita: Option<String> },
    Editar { chat: String, id: String, texto: String, menciones: Vec<String> },
    Reenviar { chat: String, id: String, a: Vec<String> },
    /// Todas esas fotos y videos, juntos.
    ReenviarAlbum { chat: String, ids: Vec<String>, a: Vec<String> },
    /// Una detrás de otra.
    Varias(Vec<Orden>),
    /// Lo mismo, avisándole a toda esa gente sin que el texto la nombre.
    ATodos { que: Box<Orden>, gente: Vec<String> },
    /// Lo que sirve para un sticker; responde `Evento::Medios`.
    Medios { chat: String },
    Reintentar { chat: String, id: String },
    Reaccionar { chat: String, id: String, emoji: String },
    EliminarParaTodos { chat: String, id: String },
    Descargar { chat: String, id: String },
    Foto { jid: String },
    /// La foto de perfil completa, para verla en grande.
    FotoGrande { jid: String },
    /// Abre el chat cargando desde un poco antes de ese mensaje.
    AbrirEn { chat: String, id: String },
    Siguientes { chat: String, despues_de: (i64, String) },
    Buscar { texto: String, chat: Option<String> },
    Miembros { chat: String },
    /// Comprueba un número y abre su chat.
    NuevoChat { numero: String },
    Stickers,
    GuardarSticker { chat: String, id: String },
    QuitarSticker { ruta: PathBuf },
    /// El chat abierto se está viendo con la ventana en primer plano.
    Leido { chat: String },
    Escribiendo { chat: String, si: bool },
    /// Se hace en WhatsApp y, si sale bien, también aquí.
    Chat { chat: String, cambio: Cambio },
    /// De qué avisa ese chat en este equipo.
    Interes { chat: String, interes: Interes },
    /// Destacar es de este equipo: WhatsApp no se entera.
    Destacar { chat: String, id: String, si: bool },
    /// Responde `Evento::Destacados`.
    Destacados,
    /// Guarda lo que dice una nota de voz.
    Transcrito { chat: String, id: String, texto: String },
    Programar { chat: String, texto: String, cita: Option<String>, menciones: Vec<String>, hora: i64 },
    Programado { n: i64, que: ConProgramado },
    /// Responde `Evento::Programados`.
    Programados,
    /// El fondo de un solo chat; sin nada, el de todos.
    Fondo { chat: String, fondo: Option<String> },
    /// Pide lo que se sabe de un grupo; responde `Evento::Grupo`.
    Grupo { chat: String },
    CambiaGrupo { chat: String, cambio: CambioGrupo },
    /// Responde `ChatListo` con el grupo recién hecho.
    CreaGrupo { nombre: String, gente: Vec<String> },
    /// El chat de una persona que puede venir como @lid; responde `ChatListo`.
    ChatDe { jid: String },
    /// Tocar un botón de un mensaje. En una lista, además, (sección, renglón).
    Pulsar { chat: String, id: String, hoja: usize, boton: usize, fila: Option<(usize, usize)> },
    /// La foto completa de una hoja; responde con el mensaje, ya con ella.
    FotoHoja { chat: String, id: String, hoja: usize },
    /// Aceptar la invitación a un grupo; responde `ChatListo`.
    Entrar { chat: String, id: String, boton: usize },
    /// Qué grupo es el de un enlace, sin entrar. Responde `Invitacion`, o
    /// `ChatListo` si ya soy parte.
    Invitacion { codigo: String },
    /// Entrar con ese enlace; responde `ChatListo`.
    EntraConEnlace { codigo: String, nombre: String },
    /// Todos los grupos de una comunidad, también donde no estoy. Responde
    /// `Comunidad`.
    Comunidad { jid: String },
    /// Entrar a uno de ellos; responde `ChatListo`.
    EntraEnComunidad { comunidad: String, grupo: String, nombre: String },
    /// Mi voto completo: reemplaza al anterior, y vacío lo quita.
    Votar { chat: String, id: String, opciones: Vec<usize> },
    /// La página de un mensaje Rich; responde `Evento::Html`.
    Html { chat: String, id: String },
    /// Abre algo de una sola vista y le avisa a quien lo mandó.
    AbrirUnaVez { chat: String, id: String },
    /// Entrar como Android, para que WhatsApp entregue lo de una sola vista.
    /// Se conecta otra vez.
    ComoAndroid(bool),
    /// Responde `Evento::Privacidad`.
    Privacidad,
    /// Igual, con lo que quedó.
    PonPrivacidad(CambioPrivacidad),
    /// Responde `Evento::Estados`.
    Estados,
    /// Se vio: aquí y, según la privacidad de la cuenta, para quien lo puso.
    EstadoVisto { id: String },
    /// La ventana ganó o perdió el foco.
    Foco(bool),
    Desvincular,
    Salir,
}

/// Lo que el motor le cuenta a la ventana.
#[derive(Clone, Debug)]
pub enum Evento {
    Conexion(Conexion),
    /// Código de ocho letras para escribir en el teléfono.
    Codigo(String),
    Yo { jid: String, nombre: String },
    Chats(Vec<Chat>),
    /// Página de mensajes, del más viejo al más nuevo.
    Pagina { chat: String, mensajes: Vec<Mensaje>, anteriores: bool, hay_mas: bool },
    /// Mensaje nuevo o versión nueva de uno que ya estaba.
    Mensaje(Box<Mensaje>),
    /// Acaba de llegar algo que vale la pena avisar.
    /// `autor`: el nombre de quien escribe, solo en los grupos; `quien`: su JID.
    Nuevo { chat: String, titulo: String, autor: String, quien: String, texto: String, nombra: Vec<Nombrado>, por: Por, interes: Interes },
    /// Una página más nueva que lo cargado.
    Despues { chat: String, mensajes: Vec<Mensaje>, hay_mas: bool },
    /// Respuesta a `AbrirEn`: `hay_despues` si no llega hasta el final.
    PaginaEn { chat: String, id: String, mensajes: Vec<Mensaje>, hay_antes: bool, hay_despues: bool },
    /// Respuesta a `Buscar`, del más nuevo al más viejo.
    Resultados { texto: String, chat: Option<String>, mensajes: Vec<Mensaje> },
    /// Del más nuevo al más viejo.
    Destacados(Vec<Mensaje>),
    /// Los estados vigentes, del más viejo al más nuevo. Visto: `Leido`.
    Estados(Vec<Mensaje>),
    /// Todos los que faltan por salir, por orden de hora.
    Programados(Vec<Programado>),
    /// A ese se le acaba de pasar la hora.
    Atrasado(Programado),
    Miembros { chat: String, quienes: Vec<(String, String)> },
    /// Personas guardadas en el teléfono: (JID, nombre).
    Contactos(Vec<(String, String)>),
    ChatListo { jid: String },
    Grupo(Box<Grupo>),
    /// WhatsApp aceptó que alguien administre o deje de hacerlo.
    Administra { chat: String, quien: String, si: bool },
    /// El enlace para entrar a un grupo.
    Enlace { enlace: String },
    Invitacion(Box<Invitacion>),
    /// Sin grupos si WhatsApp no los dijo.
    Comunidad { jid: String, grupos: Option<Vec<Subgrupo>> },
    /// Alguna cambió: entré o salí de un grupo, o le pusieron otro.
    ComunidadCambio,
    /// Se borraron los mensajes hasta esa hora.
    Vaciado { chat: String, hasta: i64, eliminado: bool },
    Stickers(Vec<PathBuf>),
    /// Fotos, videos, stickers y audios de ese chat, del más nuevo al más viejo.
    Medios { chat: String, mensajes: Vec<Mensaje> },
    HaciendoSticker { n: u64, por: u32 },
    /// Terminó; si salió bien, ya va en camino.
    StickerHecho { n: u64, res: Result<(), String> },
    /// `jid`: el mismo con que se pidió.
    FotoGrande { jid: String, archivo: PathBuf },
    Quitado { chat: String, id: String },
    /// Cómo se llama cada quien. Solo trae a quien se conoce, aunque sea por
    /// su teléfono: de los demás no se dice nada.
    Nombres(Vec<(String, String)>),
    Descargado { chat: String, id: String, archivo: PathBuf },
    DescargaFallida { chat: String, id: String, motivo: String },
    Foto { jid: String, archivo: PathBuf },
    Escribiendo { chat: String, autor: String, si: bool },
    Html { chat: String, id: String, html: String },
    /// Listo para verse una vez. Quien lo recibe borra el archivo.
    UnaVez { chat: String, id: String, tipo: Tipo, archivo: PathBuf },
    /// Lo mismo con un texto, que nunca pasa por el disco.
    TextoUnaVez { chat: String, id: String, texto: String },
    /// Avance de la sincronización inicial, de 0 a 100.
    Sincronizando(Option<u32>),
    /// Llegaron mensajes viejos que se le pidieron al teléfono.
    HistorialListo,
    /// Cuánto va, de 0 a 99, de lo que se pidió con `Motor::comprime`.
    Comprimiendo { ruta: PathBuf, por: u32 },
    /// Terminó: el archivo más liviano, o por qué no se pudo.
    Comprimido { ruta: PathBuf, res: Result<PathBuf, String> },
    /// `None`: no se pudo saber.
    Privacidad(Option<Privacidad>),
    Aviso(String),
}

/// Nombre para mostrar cuando no se conoce otro: el teléfono con formato.
pub fn nombre_de_jid(jid: &str) -> String {
    let (usuario, servidor) = jid.split_once('@').unwrap_or((jid, ""));
    let usuario = usuario.split(':').next().unwrap_or(usuario);
    match servidor {
        "s.whatsapp.net" if usuario.len() > 6 => format!("+{usuario}"),
        "g.us" => "Grupo".into(),
        "bot" if jid == META => "Meta AI".into(),
        "lid" => "Contacto sin número".into(),
        _ => usuario.into(),
    }
}
