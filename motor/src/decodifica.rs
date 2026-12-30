//! De protobuf de WhatsApp a nuestro modelo. No usa la red ni la base.

mod especial;
mod ficha;

pub use especial::{contesta, contesta_lista};
pub use ficha::foto_de;
pub(crate) use especial::va_cifrada;

use crate::especial::{Extra, UnaVez};
use crate::modelo::{Cita, META, Medio, Tipo};
use whatsapp_rust::prelude::*;

/// Lo que significa un mensaje recibido.
#[derive(Debug, PartialEq)]
pub enum Decodificado {
    Contenido(Box<Contenido>),
    /// El autor borró otro mensaje.
    Elimina { id: String },
    /// El autor cambió el texto de otro mensaje.
    Edita { id: String, texto: String, nombra: Vec<String> },
    /// Lo mismo con un mensaje Rich: cambia entero.
    Rehace { id: String, contenido: Box<Contenido> },
    /// Emoji vacío = quitó su reacción.
    Reacciona { id: String, emoji: String },
    /// Un voto cifrado en una encuesta; `hora` en milisegundos.
    Vota { id: String, carga: Vec<u8>, iv: Vec<u8>, hora: i64 },
    /// Una solicitud de pago cambió: cómo queda y si solo vale de su autor.
    Cobro { id: String, estado: &'static str, solo_autor: bool },
    /// Una opción más en una encuesta que lo permite.
    Opcion { id: String, texto: String },
    /// El mensaje que une las fotos de un álbum, que llegan aparte. Solo
    /// importa a qué responde; `texto` es para cuando lo citan.
    Album { texto: String, cita: Option<Cita> },
    /// Alguien cambió cuánto duran los mensajes del chat (0 = para siempre).
    Temporal { segundos: u32 },
    /// Señal interna, sin nada que mostrar.
    Nada,
}

#[derive(Debug, Default, PartialEq)]
pub struct Contenido {
    pub tipo: Tipo,
    pub texto: String,
    pub medio: Option<Medio>,
    pub cita: Option<Cita>,
    pub mini: Vec<u8>,
    /// Lo necesario para descargar o reenviar el archivo.
    pub crudo: Vec<u8>,
    /// Segundos que dura el mensaje si es temporal.
    pub expira: u32,
    pub extra: Extra,
    /// Lo que acompaña a `extra` y la ventana no recibe con el mensaje: el
    /// secreto de una encuesta, una página HTML, o lo necesario para bajar
    /// algo de una sola vista, que nunca llega a la base.
    pub reserva: Vec<u8>,
    /// Los JID que el mensaje dice nombrar. `None`: no se sabe.
    pub nombra: Option<Vec<String>>,
    /// Nombra a todo el grupo.
    pub a_todos: bool,
    /// El mensaje que une el álbum del que es parte.
    pub album: String,
    /// Qué puesto tiene en él, si lo dice.
    pub lugar: Option<u32>,
}

/// De qué álbum es parte. Lo dice por fuera de lo que lo envuelve, y una
/// versión en alta calidad o una foto con movimiento se asocian igual, pero no
/// son un álbum.
fn de_album(m: &wa::Message) -> Option<(String, Option<u32>)> {
    use wa::message_association::AssociationType as T;
    let suya = m.message_context_info.as_option().and_then(|x| x.message_association.as_option());
    if let Some(a) = suya.filter(|a| a.association_type == Some(T::MEDIA_ALBUM)) {
        let id = a.parent_message_key.as_option().and_then(|k| k.id.clone()).filter(|i| !i.is_empty())?;
        return Some((id, a.message_index.and_then(|n| u32::try_from(n).ok())));
    }
    let dentro = [&m.ephemeral_message, &m.associated_child_message].into_iter().find_map(|x| x.as_option()?.message.as_option());
    de_album(dentro.or_else(|| m.device_sent_message.as_option()?.message.as_option())?)
}

/// «Álbum: 3 fotos y 1 video».
fn dice_album(a: &wa::message::AlbumMessage) -> String {
    let n = |n: Option<u32>, uno: &str| match n.unwrap_or(0) {
        0 => None,
        1 => Some(format!("1 {uno}")),
        n => Some(format!("{n} {uno}s")),
    };
    let v: Vec<String> = [n(a.expected_image_count, "foto"), n(a.expected_video_count, "video")].into_iter().flatten().collect();
    if v.is_empty() { "Álbum".into() } else { format!("Álbum: {}", v.join(" y ")) }
}

fn limpio(t: Option<&str>) -> String {
    t.unwrap_or("").trim().to_owned()
}
fn primero<const N: usize>(ts: [Option<&str>; N]) -> String {
    ts.into_iter().map(limpio).find(|t| !t.is_empty()).unwrap_or_default()
}

pub fn decodifica(m: &wa::Message) -> Decodificado {
    let b = m.get_base_message();

    if let Some(r) = b.reaction_message.as_option() {
        return match r.key.as_option().and_then(|k| k.id.clone()) {
            Some(id) => Decodificado::Reacciona { id, emoji: r.text.clone().unwrap_or_default() },
            None => Decodificado::Nada,
        };
    }
    if let Some(p) = b.protocol_message.as_option() {
        use wa::message::protocol_message::Type;
        let id = p.key.as_option().and_then(|k| k.id.clone());
        return match (p.r#type, id) {
            (Some(Type::EPHEMERAL_SETTING), _) => Decodificado::Temporal { segundos: p.ephemeral_expiration.unwrap_or(0) },
            (Some(Type::REVOKE), Some(id)) => Decodificado::Elimina { id },
            (_, Some(id)) if p.edited_message.is_set() => {
                let nuevo = p.edited_message.as_option().expect("comprobado arriba");
                // Las llaves de las fotos de un bot pueden venir por fuera.
                let mut suyo;
                let nuevo = match m.message_context_info.as_option().map(|x| &x.bot_metadata) {
                    Some(d) if especial::trae_llaves(m) && !especial::trae_llaves(nuevo) && !especial::trae_llaves(nuevo.get_base_message()) => {
                        suyo = nuevo.clone();
                        suyo.message_context_info.get_or_insert_default().bot_metadata = d.clone();
                        &suyo
                    }
                    _ => nuevo,
                };
                if nuevo.get_base_message().rich_response_message.is_set()
                    && let Decodificado::Contenido(contenido) = decodifica(nuevo)
                {
                    return Decodificado::Rehace { id, contenido };
                }
                let texto = primero([nuevo.text_content(), nuevo.get_caption()]);
                if texto.is_empty() { Decodificado::Nada } else { Decodificado::Edita { id, texto, nombra: nuevo.context_info().map(|x| x.mentioned_jid.clone()).unwrap_or_default() } }
            }
            _ => Decodificado::Nada,
        };
    }

    if let Some(a) = b.album_message.as_option() {
        return Decodificado::Album { texto: dice_album(a), cita: a.context_info.as_option().and_then(cita) };
    }
    if let Some(p) = b.poll_update_message.as_option() {
        let id = p.poll_creation_message_key.as_option().and_then(|k| k.id.clone());
        let v = p.vote.as_option().and_then(|v| Some((v.enc_payload.clone()?, v.enc_iv.clone()?)));
        return match (id, v) {
            (Some(id), Some((carga, iv))) => Decodificado::Vota { id, carga, iv, hora: p.sender_timestamp_ms.unwrap_or(0) },
            _ => Decodificado::Nada,
        };
    }

    let llave = |k: &MessageField<wa::MessageKey>| k.as_option().and_then(|k| k.id.clone());
    if let Some(p) = b.cancel_payment_request_message.as_option() {
        return llave(&p.key).map(|id| Decodificado::Cobro { id, estado: "Cancelada", solo_autor: true }).unwrap_or(Decodificado::Nada);
    }
    if let Some(p) = b.decline_payment_request_message.as_option() {
        return llave(&p.key).map(|id| Decodificado::Cobro { id, estado: "Rechazada", solo_autor: false }).unwrap_or(Decodificado::Nada);
    }
    if let Some(p) = b.poll_add_option_message.as_option() {
        let texto = p.add_option.as_option().and_then(|o| o.option_name.clone()).filter(|t| !t.trim().is_empty());
        return match (llave(&p.poll_creation_message_key), texto) {
            (Some(id), Some(texto)) => Decodificado::Opcion { id, texto },
            _ => Decodificado::Nada,
        };
    }

    let mut c = especial::contenido(b, m).or_else(|| ficha::contenido(b)).unwrap_or_else(|| contenido(b));
    ficha::adjunta(&mut c, b);
    if c.tipo == Tipo::Desconocido && !hay_algo(b) {
        return Decodificado::Nada;
    }
    c.expira = m.get_ephemeral_expiration().unwrap_or(0);
    // Los bots envuelven así sus botones, que se ven las veces que sea.
    if c.tipo != Tipo::Interactivo && (m.is_view_once() || b.is_view_once()) {
        // Solo el aviso: ni texto ni miniatura, como en el teléfono. Lo que
        // permite abrirlo va en `reserva`, que se queda en memoria.
        let extra = Extra::UnaVez { que: c.tipo, estado: UnaVez::Telefono };
        // Sin la clave no hay nada que bajar: solo se sabe que llegó.
        let clave = [
            b.image_message.as_option().and_then(|x| x.media_key.as_ref()),
            b.video_message.as_option().and_then(|x| x.media_key.as_ref()),
            b.audio_message.as_option().and_then(|x| x.media_key.as_ref()),
        ];
        let reserva = if clave.iter().any(Option::is_some) {
            c.crudo
        } else if c.tipo == Tipo::Texto && !c.texto.is_empty() {
            b.encode_to_vec()
        } else {
            vec![]
        };
        c = Contenido { tipo: Tipo::UnaVez, expira: c.expira, extra, reserva, ..Default::default() };
    }
    let x = m.context_info();
    c.cita = x.and_then(cita).or(c.cita);
    c.nombra = Some(x.map(|x| x.mentioned_jid.clone()).unwrap_or_default());
    c.a_todos = x.is_some_and(|x| x.non_jid_mentions.unwrap_or(0) > 0);
    if matches!(c.tipo, Tipo::Imagen | Tipo::Video)
        && let Some((padre, lugar)) = de_album(m)
    {
        (c.album, c.lugar) = (padre, lugar);
    }
    Decodificado::Contenido(Box::new(c))
}

fn cita(x: &wa::ContextInfo) -> Option<Cita> {
    let id = x.stanza_id.clone().filter(|i| !i.is_empty())?;
    let mut mini = vec![];
    let (texto, dichos) = match x.quoted_message.as_option().map(decodifica).map(|d| {
        if let Decodificado::Contenido(c) = &d {
            mini = achica(match &c.extra {
                Extra::Botones(b) if c.mini.is_empty() => b.hojas.first().map(|h| &h.foto[..]).unwrap_or_default(),
                _ => &c.mini,
            });
        }
        d
    }) {
        // Muchos teléfonos citan solo el texto, sin decir a quién nombra: con
        // una lista vacía no se puede afirmar que no nombre a nadie.
        Some(Decodificado::Contenido(c)) if !c.texto.is_empty() => (c.texto, c.nombra.filter(|n| !n.is_empty())),
        Some(Decodificado::Contenido(c)) => (c.tipo.resumen().to_owned(), None),
        Some(Decodificado::Album { texto, .. }) => (texto, None),
        _ => (String::new(), None),
    };
    Some(Cita { id, autor: x.participant.clone().unwrap_or_default(), texto: recorta(&texto, 280), dichos, mini, ..Default::default() })
}

/// La miniatura de una cita: se ve muy pequeña y va en cada respuesta, así que
/// se guarda en lo mínimo.
fn achica(d: &[u8]) -> Vec<u8> {
    const LADO: u32 = 128;
    if d.is_empty() || d.len() > 64 * 1024 {
        return vec![];
    }
    let abre = || image::ImageReader::new(std::io::Cursor::new(d)).with_guessed_format().ok();
    // Primero las medidas: abrir una enorme gastaría mucha memoria.
    let Some((a, b)) = abre().and_then(|r| r.into_dimensions().ok()).filter(|(a, b)| *a <= 4096 && *b <= 4096) else { return vec![] };
    if d.len() <= 6 * 1024 {
        return d.to_vec();
    }
    let Some(i) = abre().and_then(|r| r.decode().ok()) else { return vec![] };
    let i = if a.max(b) > LADO { i.thumbnail(LADO, LADO) } else { i }.into_rgb8();
    let mut v = vec![];
    if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, 78).encode_image(&i).is_err() {
        return vec![];
    }
    v
}

/// Corta por caracteres, nunca a mitad de uno ni de una mención: media
/// identidad ya no se podría cambiar por el nombre.
pub fn recorta(t: &str, max: usize) -> String {
    let Some((i, sigue)) = t.char_indices().nth(max) else { return t.to_owned() };
    let mut a = &t[..i];
    let sin = a.trim_end_matches(|c: char| c.is_ascii_digit());
    if sigue.is_ascii_digit() && sin.ends_with('@') {
        a = &sin[..sin.len() - 1];
    }
    format!("{}…", a.trim_end())
}

/// Teléfonos o identidades nombradas con @ en un texto.
pub fn nombrados(t: &str) -> impl Iterator<Item = &str> {
    t.split('@').skip(1).filter_map(|p| {
        let n = p.find(|c: char| !c.is_ascii_digit()).unwrap_or(p.len());
        (n >= 7).then(|| &p[..n])
    })
}

/// ¿Trae algo que una persona esperaría ver? Las claves de grupo y avisos
/// internos llegan como mensajes sin nada reconocible.
fn hay_algo(b: &wa::Message) -> bool {
    b.rich_response_message.is_set()
        || b.placeholder_message.is_set()
}

/// Copia solo el campo del archivo, sin citas ni miniatura.
macro_rules! crudo {
    ($campo:ident, $origen:expr) => {{
        let mut x = $origen.clone();
        x.context_info = Default::default();
        let mut m = wa::Message::default();
        m.$campo = MessageField::some(x);
        m
    }};
}

/// El sonido que trae un sticker.
pub fn sonido(s: &wa::message::StickerMessage) -> Option<&wa::message::AudioMessage> {
    match &s.audio {
        Some(wa::message::sticker_message::Audio::AudioMessage(a)) => Some(a),
        _ => None,
    }
}

/// Un sticker con sonido va como cualquier otro, con el audio adentro. Así
/// suena en Android y en iPhone: sin envolverlo, diciendo que no es una nota de
/// voz y sin la fecha de la clave de la imagen. Se hace justo antes de enviar,
/// y vale también para los que se reenvían.
pub fn prepara_sonido(mut m: wa::Message) -> wa::Message {
    if let Some(s) = m.sticker_message.as_option_mut()
        && let Some(wa::message::sticker_message::Audio::AudioMessage(a)) = &mut s.audio
    {
        a.ptt = Some(false);
        s.media_key_timestamp = None;
    }
    m
}

/// Un sticker premium va dentro de otro mensaje, con la clave del archivo
/// también en el contexto, como lo manda WhatsApp. Es lo último antes de enviar:
/// ya envuelto, no se le puede añadir nada.
pub fn envuelve_premium(mut m: wa::Message, temporal: u32) -> wa::Message {
    let Some(s) = m.sticker_message.as_option_mut().filter(|s| s.is_lottie == Some(true)) else { return m };
    let clave = s.media_key.clone();
    let x = s.context_info.get_or_insert_default();
    if temporal > 0 {
        x.expiration = Some(temporal);
    }
    let mut d = wa::MediaDomainInfo::default();
    (d.media_key_domain, d.e2_ee_media_key) = (Some(wa::MediaKeyDomain::MEDIA_KEY_DOMAIN_E2EE), clave);
    x.media_domain_info = MessageField::some(d);
    let mut dentro = wa::Message::default();
    dentro.sticker_message = std::mem::take(&mut m.sticker_message);
    let mut f = wa::message::FutureProofMessage::default();
    f.message = MessageField::some(dentro);
    m.lottie_sticker_message = MessageField::some(f);
    m
}

/// Lo que dice Meta AI, y en qué mensaje va. Contesta por trozos: manda uno y
/// lo va cambiando entero hasta terminar.
pub fn de_meta(m: &wa::Message, id: &str, cambia: Option<&str>) -> Option<(String, Box<Contenido>)> {
    let p = m.get_base_message().protocol_message.as_option();
    let (id, m) = match p.and_then(|p| Some((p.key.as_option()?.id.clone()?, p.edited_message.as_option()?))) {
        Some(x) => x,
        None => (cambia.unwrap_or(id).to_owned(), m),
    };
    match decodifica(m) {
        Decodificado::Contenido(c) => Some((id, c)),
        _ => None,
    }
}

/// Qué piezas trae un mensaje, por sus números en el protocolo: ni textos, ni
/// teléfonos, ni claves. Para comparar lo que se le manda a Meta AI con lo que
/// le manda el teléfono (`RUST_LOG=meta_ai=info`).
pub fn forma(m: &wa::Message) -> String {
    let mut t = piezas(&m.encode_to_vec(), "");
    // Meta AI va editando su respuesta: lo que importa está dentro.
    let b = m.get_base_message();
    let b = b.protocol_message.as_option().and_then(|p| p.edited_message.as_option()).map_or(b, |e| e.get_base_message());
    let c = b.extended_text_message.as_option().and_then(|t| t.context_info.as_option());
    // De un bot, cuál: su dirección es la misma para todo el mundo.
    let sitio = |j: &str| if j.ends_with("@bot") { j.to_owned() } else { j.rsplit('@').next().unwrap_or("").to_owned() };
    if let Some(x) = b.rich_response_message.as_option() {
        for d in [&x.unified_response, &x.original_recipient_metadata].into_iter().filter_map(|d| d.as_option()?.data.as_deref()) {
            let mut v = std::collections::BTreeSet::new();
            if let Ok(j) = serde_json::from_slice(d) {
                nombres(&j, "", 0, &mut v);
            }
            t.push_str(&format!("\n  JSON: {}", v.into_iter().take(150).collect::<Vec<_>>().join(" ")));
        }
    }
    if let Some(c) = c {
        t.push_str(&format!(" nombra={:?} cita_a={:?}", c.mentioned_jid.iter().map(|j| sitio(j)).collect::<Vec<_>>(), c.participant.as_deref().map(sitio)));
    }
    t
}
/// Cómo se llaman los datos de un JSON y cuánto miden, sin lo que valen.
fn nombres(j: &serde_json::Value, ruta: &str, hondo: usize, v: &mut std::collections::BTreeSet<String>) {
    use serde_json::Value as V;
    match j {
        _ if hondo > 18 => {}
        V::Object(o) => o.iter().for_each(|(k, x)| nombres(x, &format!("{ruta}.{}", recorta(k, 40)), hondo + 1, v)),
        V::Array(a) => a.iter().for_each(|x| nombres(x, &format!("{ruta}[]"), hondo + 1, v)),
        V::String(s) => drop(v.insert(format!("{ruta}:{}", s.len()))),
        _ => drop(v.insert(ruta.to_owned())),
    }
}
/// Solo se entra en lo que se sabe que es otra parte del mensaje.
fn piezas(mut b: &[u8], ruta: &str) -> String {
    fn numero(b: &mut &[u8]) -> Option<u64> {
        let mut n = 0u64;
        for i in 0..10 {
            let (x, r) = b.split_first()?;
            *b = r;
            n |= u64::from(x & 127) << (7 * i);
            if x & 128 == 0 {
                return Some(n);
            }
        }
        None
    }
    let mut v = vec![];
    while !b.is_empty() {
        let Some(k) = numero(&mut b) else { break };
        let (campo, largo) = (k >> 3, match k & 7 {
            0 => {
                numero(&mut b);
                0
            }
            1 => 8,
            5 => 4,
            2 => numero(&mut b).unwrap_or(0) as usize,
            _ => break,
        });
        let Some((dentro, resto)) = b.split_at_checked(largo) else { break };
        b = resto;
        let aqui = if ruta.is_empty() { campo.to_string() } else { format!("{ruta}.{campo}") };
        // Los envoltorios llevan un mensaje entero en su campo 1 (o el 2, si
        // viene de otro de mis dispositivos).
        let mensaje = match aqui.rsplit_once('.') {
            Some((padre, h)) => (h == "1" && ["40", "62", "67", "100", "104", "137"].contains(&padre)) || (padre == "31" && h == "2") || (padre == "12" && h == "14"),
            None => false,
        };
        let abre = mensaje || ["6", "6.17", "12", "31", "35", "35.7", "35.7.28", "35.7.28.2", "35.7.28.2.2", "35.7.28.2.3", "35.7.35", "97", "97.2", "97.3", "97.5", "40", "62", "67", "100", "104", "137"].contains(&aqui.as_str());
        v.push(match (mensaje, abre) {
            (true, _) => format!("{campo}[{}]", piezas(dentro, "")),
            (_, true) => format!("{campo}({})", piezas(dentro, &aqui)),
            // De lo que hace falta para una foto, cuánto mide.
            _ if aqui.starts_with("35.7.28") => format!("{campo}:{largo}"),
            _ => campo.to_string(),
        });
    }
    v.join(" ")
}

/// La Meta AI que atiende a esta cuenta. Aquí dentro siempre se llama `META`;
/// por fuera, WhatsApp dice a cuál escribirle.
#[derive(Clone, Debug, PartialEq)]
pub struct Asistente {
    pub jid: String,
    pub persona: String,
}
impl Default for Asistente {
    /// La de siempre, por si WhatsApp no contesta.
    fn default() -> Self {
        Asistente { jid: META.into(), persona: "867051314767696$760019659443059".into() }
    }
}
impl Asistente {
    /// Lo que lleva un mensaje para que Meta AI lo entienda.
    fn datos(&self) -> wa::BotMetadata {
        let mut d = wa::BotMetadata::default();
        d.persona_id = Some(self.persona.clone());
        if self.jid != META {
            d.capability_metadata = MessageField::some(Default::default());
        }
        d
    }
    /// Cambia el nombre de dentro por el de fuera en lo que nombra o cita.
    pub fn dirige(&self, m: &mut wa::Message) {
        let Some(t) = m.extended_text_message.as_option_mut().filter(|_| self.jid != META) else { return };
        let arroba = |j: &str| format!("@{}", j.split('@').next().unwrap_or_default());
        if let Some(x) = &mut t.text {
            *x = x.replace(&arroba(META), &arroba(&self.jid));
        }
        if let Some(x) = t.context_info.as_option_mut() {
            for j in x.mentioned_jid.iter_mut().chain(&mut x.participant).filter(|j| *j == META) {
                *j = self.jid.clone();
            }
        }
    }
}
/// En su chat: el secreto es con lo que después se lee su respuesta.
pub fn para_meta(mut m: wa::Message, quien: &Asistente, secreto: &[u8]) -> wa::Message {
    let x = m.message_context_info.get_or_insert_default();
    x.message_secret = Some(secreto.to_vec());
    x.bot_metadata = MessageField::some(quien.datos());
    m
}
/// Si un texto le habla a Meta AI en un grupo: la nombra o le responde.
pub fn llama_a_meta(m: &wa::Message) -> bool {
    m.extended_text_message.as_option().and_then(|t| t.context_info.as_option()).is_some_and(|x| x.participant.as_deref() == Some(META) || x.mentioned_jid.iter().any(|j| j == META))
}
/// Los bots de un grupo, según la consulta que sí los trae. `None` si la
/// respuesta no es la que se espera.
pub fn bots_del_grupo(v: &serde_json::Value) -> Option<Vec<String>> {
    let l = v["xwa2_group_query_by_id"]["participants"]["edges"].as_array()?;
    let jid = |e: &serde_json::Value| ["participant", "node"].iter().find_map(|k| e[*k]["jid"].as_str().or(e[*k]["id"].as_str())).map(String::from);
    Some(l.iter().filter_map(jid).filter(|j| j.ends_with("@bot")).collect())
}
/// Si un mensaje de un grupo dice que Meta AI es integrante.
pub fn dice_que_esta_meta(m: &wa::Message) -> bool {
    [m, m.get_base_message()].into_iter().any(|m| {
        let g = m.message_context_info.as_option().and_then(|x| x.bot_metadata.as_option()?.bot_group_metadata.as_option());
        g.is_some_and(|g| g.participants_metadata.iter().any(|p| p.bot_fbid.as_deref().is_some_and(|b| META.strip_suffix("@bot") == Some(b))))
    })
}
/// En un grupo donde Meta AI es integrante no se la invoca: va un mensaje como
/// cualquiera que dice que ella está, y su copia, que lleva la clave en vez del
/// secreto y su nombre en vez del número.
pub fn para_meta_integrante(mut m: wa::Message, secreto: &[u8], clave: &[u8]) -> (wa::Message, wa::Message) {
    let numero = META.trim_end_matches("@bot");
    let mut ella = wa::BotGroupParticipantMetadata::default();
    ella.bot_fbid = Some(numero.into());
    let mut g = wa::BotGroupMetadata::default();
    g.participants_metadata = vec![ella];
    let x = m.message_context_info.get_or_insert_default();
    x.bot_metadata.get_or_insert_default().bot_group_metadata = MessageField::some(g);
    let mut suya = m.clone();
    m.message_context_info.get_or_insert_default().message_secret = Some(secreto.to_vec());
    suya.message_context_info.get_or_insert_default().bot_message_secret = Some(clave.to_vec());
    if let Some(t) = suya.extended_text_message.as_option_mut() {
        if let Some(x) = &mut t.text {
            *x = x.replace(&format!("@{numero}"), "@Meta AI");
        }
        // De lo que se cita, como WhatsApp: ni de quién era ni otra cosa que texto.
        if let Some(c) = t.context_info.as_option_mut().filter(|c| c.quoted_message.is_set()) {
            let texto = c.quoted_message.as_option().is_some_and(|q| q.text_content().is_some());
            if !texto {
                c.quoted_message = Default::default();
            }
            if !texto || c.participant.as_ref().is_some_and(|p| !p.ends_with("@bot")) {
                (c.participant, c.remote_jid, c.stanza_id) = (None, None, None);
            }
        }
    }
    (m, suya)
}
/// En un grupo donde no está: lo que ve el grupo y la copia que solo abre Meta
/// AI. Ella no recibe el secreto, sino la clave que sale de él.
pub fn para_meta_en_grupo(m: wa::Message, quien: &Asistente, secreto: &[u8], clave: &[u8]) -> (wa::Message, wa::Message) {
    let mut dentro = wa::Message::default();
    dentro.extended_text_message = m.extended_text_message;
    dentro.message_context_info.get_or_insert_default().bot_metadata = MessageField::some(quien.datos());
    let mut f = wa::message::FutureProofMessage::default();
    f.message = MessageField::some(dentro);
    let mut suya = wa::Message::default();
    suya.bot_invoke_message = MessageField::some(f);
    let todos = para_meta(suya.clone(), quien, secreto);
    let x = suya.message_context_info.get_or_insert_default();
    x.bot_metadata = MessageField::some(quien.datos());
    x.bot_message_secret = Some(clave.to_vec());
    (todos, suya)
}

fn contenido(b: &wa::Message) -> Contenido {
    if let Some(t) = b.text_content() {
        return Contenido { tipo: Tipo::Texto, texto: t.trim_end().to_owned(), ..Default::default() };
    }
    let mut c = Contenido::default();
    if let Some(i) = b.image_message.as_option() {
        c.tipo = Tipo::Imagen;
        c.texto = limpio(i.caption.as_deref());
        c.mini = i.jpeg_thumbnail.clone().unwrap_or_default();
        c.medio = Some(Medio {
            mime: limpio(i.mimetype.as_deref()),
            ancho: i.width.unwrap_or(0),
            alto: i.height.unwrap_or(0),
            bytes: i.file_length.unwrap_or(0),
            ..Default::default()
        });
        let mut m = crudo!(image_message, i);
        if let Some(x) = m.image_message.as_option_mut() {
            x.jpeg_thumbnail = None;
        }
        c.crudo = m.encode_to_vec();
    } else if let Some(v) = b.video_message.as_option().or(b.ptv_message.as_option()) {
        c.tipo = if v.gif_playback == Some(true) { Tipo::Gif } else { Tipo::Video };
        c.texto = limpio(v.caption.as_deref());
        c.mini = v.jpeg_thumbnail.clone().unwrap_or_default();
        c.medio = Some(Medio {
            mime: limpio(v.mimetype.as_deref()),
            ancho: v.width.unwrap_or(0),
            alto: v.height.unwrap_or(0),
            segundos: v.seconds.unwrap_or(0),
            bytes: v.file_length.unwrap_or(0),
            ..Default::default()
        });
        let mut m = crudo!(video_message, v);
        if let Some(x) = m.video_message.as_option_mut() {
            x.jpeg_thumbnail = None;
        }
        c.crudo = m.encode_to_vec();
    } else if let Some(a) = b.audio_message.as_option() {
        c.tipo = if a.ptt == Some(true) { Tipo::Voz } else { Tipo::Audio };
        c.medio = Some(Medio {
            mime: limpio(a.mimetype.as_deref()),
            segundos: a.seconds.unwrap_or(0),
            bytes: a.file_length.unwrap_or(0),
            onda: a.waveform.clone().unwrap_or_default().into_iter().take(128).collect(),
            ..Default::default()
        });
        c.crudo = crudo!(audio_message, a).encode_to_vec();
    } else if let Some(s) = b.sticker_message.as_option() {
        c.tipo = Tipo::Sticker;
        c.medio = Some(Medio {
            mime: limpio(s.mimetype.as_deref()),
            ancho: s.width.unwrap_or(0),
            alto: s.height.unwrap_or(0),
            bytes: s.file_length.unwrap_or(0),
            animado: s.is_animated == Some(true),
            // Con sonido: lo que dura. Hay quien lo manda sin decirlo.
            segundos: sonido(s).map_or(0, |a| a.seconds.unwrap_or(0).max(1)),
            ..Default::default()
        });
        c.crudo = crudo!(sticker_message, s).encode_to_vec();
    } else if let Some(d) = b.document_message.as_option() {
        c.tipo = Tipo::Documento;
        c.texto = limpio(d.caption.as_deref());
        c.mini = d.jpeg_thumbnail.clone().unwrap_or_default();
        c.medio = Some(Medio {
            mime: limpio(d.mimetype.as_deref()),
            nombre: primero([d.file_name.as_deref(), d.title.as_deref()]),
            bytes: d.file_length.unwrap_or(0),
            ..Default::default()
        });
        if c.texto == c.medio.as_ref().map(|m| m.nombre.as_str()).unwrap_or("") {
            c.texto.clear();
        }
        let mut m = crudo!(document_message, d);
        if let Some(x) = m.document_message.as_option_mut() {
            x.jpeg_thumbnail = None;
        }
        c.crudo = m.encode_to_vec();
    } else if let Some(x) = b.buttons_response_message.as_option() {
        c.tipo = Tipo::Texto;
        c.texto = primero([
            match &x.response {
                Some(wa::message::buttons_response_message::Response::SelectedDisplayText(t)) => Some(t.as_str()),
                _ => None,
            },
            x.selected_button_id.as_deref(),
        ]);
    } else if let Some(x) = b.list_response_message.as_option() {
        c.tipo = Tipo::Texto;
        c.texto = primero([x.title.as_deref(), x.description.as_deref()]);
    } else if let Some(x) = b.template_button_reply_message.as_option() {
        c.tipo = Tipo::Texto;
        c.texto = primero([x.selected_display_text.as_deref(), x.selected_id.as_deref()]);
    } else {
        c.tipo = Tipo::Desconocido;
    }
    c
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn texto(t: &str) -> wa::Message {
        wa::Message::text(t)
    }
    fn como(m: &wa::Message) -> Contenido {
        match decodifica(m) {
            Decodificado::Contenido(c) => *c,
            otro => panic!("se esperaba contenido y llegó {otro:?}"),
        }
    }

    #[test]
    fn texto_simple_y_con_cita() {
        assert_eq!(como(&texto("hola")).texto, "hola");
        let mut x = wa::ContextInfo::default();
        x.stanza_id = Some("ABC".into());
        x.participant = Some("1@s.whatsapp.net".into());
        x.quoted_message = MessageField::some(texto("lo de antes"));
        let c = como(&wa::Message::text_with_context("respuesta", x));
        let q = c.cita.unwrap();
        assert_eq!((q.id.as_str(), q.autor.as_str(), q.texto.as_str()), ("ABC", "1@s.whatsapp.net", "lo de antes"));
    }

    #[test]
    fn un_sticker_premium_va_y_vuelve() {
        let mut s = wa::message::StickerMessage::default();
        (s.mimetype, s.width, s.height, s.media_key) = (Some(crate::was::MIME.into()), Some(512), Some(512), Some(vec![9; 32]));
        (s.is_animated, s.is_lottie, s.premium, s.emojis) = (Some(true), Some(true), Some(1), Some("👍".into()));
        let mut m = wa::Message::default();
        m.sticker_message = MessageField::some(s);
        let mut x = wa::ContextInfo::default();
        x.stanza_id = Some("ABC".into());
        m.set_context_info(x);
        let m = envuelve_premium(m, 86_400);
        assert!(!m.sticker_message.is_set());
        let s = m.get_base_message().sticker_message.as_option().unwrap();
        let x = s.context_info.as_option().unwrap();
        assert_eq!((x.stanza_id.as_deref(), x.expiration), (Some("ABC"), Some(86_400)), "lleva la cita y lo de temporal");
        assert_eq!(x.media_domain_info.as_option().unwrap().e2_ee_media_key, Some(vec![9; 32]));
        // Al llegar se ve como cualquier sticker, y lo guardado basta para
        // reenviarlo igual.
        let c = como(&protobuf_codec::message_decode(&m.encode_to_vec()[..]).unwrap());
        let medio = c.medio.unwrap();
        assert_eq!((c.tipo, medio.mime.as_str(), medio.animado), (Tipo::Sticker, crate::was::MIME, true));
        let g = envuelve_premium(protobuf_codec::message_decode(&c.crudo[..]).unwrap(), 0);
        let s = g.get_base_message().sticker_message.as_option().unwrap();
        assert_eq!((s.is_lottie, s.premium, s.emojis.as_deref()), (Some(true), Some(1), Some("👍")));
        assert!(s.context_info.as_option().unwrap().stanza_id.is_none(), "sin la cita de antes");
        // Los demás salen sin envolver.
        let mut n = wa::Message::default();
        n.sticker_message = MessageField::some(Default::default());
        assert!(!envuelve_premium(n, 5).lottie_sticker_message.is_set());
    }

    #[test]
    fn un_sticker_con_sonido_va_y_vuelve() {
        let mut a = wa::message::AudioMessage::default();
        (a.mimetype, a.seconds, a.media_key, a.direct_path) = (Some("audio/ogg; codecs=opus".into()), Some(10), Some(vec![7; 32]), Some("/v/a".into()));
        let mut s = wa::message::StickerMessage::default();
        (s.mimetype, s.width, s.height, s.is_animated, s.media_key) = (Some("image/webp".into()), Some(256), Some(256), Some(true), Some(vec![9; 32]));
        s.audio = Some(wa::message::sticker_message::Audio::AudioMessage(Box::new(a)));
        let mut m = wa::Message::default();
        m.sticker_message = MessageField::some(s);
        m.sticker_message.as_option_mut().unwrap().media_key_timestamp = Some(5);
        let m = prepara_sonido(m);
        assert!(!m.audio_sticker_message.is_set());
        let x = m.sticker_message.as_option().unwrap();
        assert_eq!((x.media_key_timestamp, sonido(x).unwrap().ptt), (None, Some(false)));
        // Otros lo mandan envuelto; lo guardado basta para bajar las dos partes.
        let mut f = wa::message::FutureProofMessage::default();
        f.message = MessageField::some(m.clone());
        let mut fuera = wa::Message::default();
        fuera.audio_sticker_message = MessageField::some(f);
        assert_eq!(como(&m).crudo, como(&fuera).crudo);
        let c = como(&protobuf_codec::message_decode(&fuera.encode_to_vec()[..]).unwrap());
        let x = c.medio.as_ref().unwrap();
        assert_eq!((c.tipo, x.segundos, x.animado, x.ancho), (Tipo::Sticker, 10, true, 256));
        let g: wa::Message = protobuf_codec::message_decode(&c.crudo[..]).unwrap();
        let s = g.sticker_message.as_option().unwrap();
        assert_eq!(sonido(s).unwrap().direct_path.as_deref(), Some("/v/a"));
        assert_eq!(prepara_sonido(g.clone()).encode_to_vec(), m.encode_to_vec());
        // Uno mudo va como siempre.
        let mut mudo = g;
        mudo.sticker_message.as_option_mut().unwrap().audio = None;
        assert_eq!(prepara_sonido(mudo.clone()).encode_to_vec(), mudo.encode_to_vec());
        assert_eq!(como(&mudo).medio.unwrap().segundos, 0);
    }

    #[test]
    fn imagen_guarda_lo_necesario_para_descargar() {
        let mut i = wa::message::ImageMessage::default();
        i.caption = Some("una foto".into());
        i.media_key = Some(vec![7; 32]);
        i.direct_path = Some("/v/x".into());
        i.jpeg_thumbnail = Some(vec![1, 2, 3]);
        i.width = Some(640);
        i.height = Some(480);
        let mut m = wa::Message::default();
        m.image_message = MessageField::some(i);
        let c = como(&m);
        assert_eq!((c.tipo, c.texto.as_str(), c.mini.len()), (Tipo::Imagen, "una foto", 3));
        let vuelta = waproto_decodifica(&c.crudo);
        let i = vuelta.image_message.as_option().unwrap();
        assert_eq!(i.media_key.as_deref(), Some(&[7u8; 32][..]));
        assert!(i.jpeg_thumbnail.is_none(), "la miniatura se guarda aparte");
    }

    #[test]
    fn una_sola_vista_no_deja_rastro_del_archivo() {
        let mut i = wa::message::ImageMessage::default();
        i.view_once = Some(true);
        i.media_key = Some(vec![7; 32]);
        i.jpeg_thumbnail = Some(vec![1, 2, 3]);
        i.caption = Some("secreto".into());
        let mut m = wa::Message::default();
        m.image_message = MessageField::some(i);
        let c = como(&m);
        assert_eq!(c.tipo, Tipo::UnaVez);
        assert!(c.crudo.is_empty() && c.mini.is_empty() && c.texto.is_empty());
        assert_eq!(c.extra, Extra::UnaVez { que: Tipo::Imagen, estado: UnaVez::Telefono });
        assert!(!c.reserva.is_empty(), "lo que permite abrirla va aparte");
    }

    #[test]
    fn un_texto_de_una_sola_vista_no_se_lee_sin_abrirlo() {
        let mut m = wa::Message::text_with_context("secreto", Default::default());
        m.extended_text_message.as_option_mut().unwrap().view_once = Some(true);
        let c = como(&m);
        assert_eq!((c.tipo, c.texto.as_str()), (Tipo::UnaVez, ""));
        assert_eq!(c.extra, Extra::UnaVez { que: Tipo::Texto, estado: UnaVez::Telefono });
        assert!(c.crudo.is_empty());
        let vuelta = protobuf_codec::message_decode(&c.reserva[..]).unwrap();
        assert_eq!(vuelta.text_content(), Some("secreto"));
    }

    #[test]
    fn reacciones_borrados_y_ediciones() {
        let clave = |id: &str| {
            let mut k = wa::MessageKey::default();
            k.id = Some(id.into());
            MessageField::some(k)
        };
        let mut r = wa::message::ReactionMessage::default();
        r.key = clave("A");
        r.text = Some("🔥".into());
        let mut m = wa::Message::default();
        m.reaction_message = MessageField::some(r);
        assert_eq!(decodifica(&m), Decodificado::Reacciona { id: "A".into(), emoji: "🔥".into() });

        use wa::message::protocol_message::Type;
        let mut p = wa::message::ProtocolMessage::default();
        p.key = clave("B");
        p.r#type = Some(Type::REVOKE);
        let mut m = wa::Message::default();
        m.protocol_message = MessageField::some(p);
        assert_eq!(decodifica(&m), Decodificado::Elimina { id: "B".into() });

        let mut p = wa::message::ProtocolMessage::default();
        p.key = clave("C");
        p.r#type = Some(Type::MESSAGE_EDIT);
        p.edited_message = MessageField::some(texto("corregido"));
        let mut m = wa::Message::default();
        m.protocol_message = MessageField::some(p);
        assert_eq!(decodifica(&m), Decodificado::Edita { id: "C".into(), texto: "corregido".into(), nombra: vec![] });
    }

    #[test]
    fn las_senales_internas_no_se_muestran() {
        assert_eq!(decodifica(&wa::Message::default()), Decodificado::Nada);
    }

    #[test]
    fn recorta_sin_partir_caracteres() {
        assert_eq!(recorta("ñandú corre", 5), "ñandú…");
        assert_eq!(recorta("corto", 9), "corto");
        assert_eq!(recorta("hola @48748013084890 ven", 12), "hola…", "ni a mitad de una mención");
        assert_eq!(recorta("hola @48748013084890 ven", 20), "hola @48748013084890…");
    }

    #[test]
    fn reconoce_a_quien_se_nombra() {
        assert_eq!(nombrados("hola @573001112233, y @12 o a@b.com @999888777").collect::<Vec<_>>(), ["573001112233", "999888777"]);
        let mut x = wa::ContextInfo::default();
        x.mentioned_jid = vec!["999888777@lid".into()];
        x.non_jid_mentions = Some(1);
        let c = como(&wa::Message::text_with_context("@999888777 ven", x));
        assert_eq!((c.nombra, c.a_todos), (Some(vec!["999888777@lid".to_owned()]), true));
        assert_eq!(como(&texto("@999888777")).nombra, Some(vec![]), "se sabe que no nombra a nadie");
    }

    fn waproto_decodifica(b: &[u8]) -> wa::Message {
        protobuf_codec::message_decode(b).unwrap()
    }

    #[test]
    fn a_meta_ai_integrante_se_le_habla_como_a_uno_mas() {
        let mut x = wa::ContextInfo::default();
        x.mentioned_jid = vec![META.into()];
        let con = |x: &wa::ContextInfo| para_meta_integrante(wa::Message::text_with_context("@867051314767696 hola", x.clone()), &[7; 32], &[9; 32]);
        let (todos, suya) = con(&x);
        // La misma forma que manda el teléfono.
        assert_eq!(forma(&todos), r#"6(1 17(15)) 35(3 7(35(1))) nombra=["867051314767696@bot"] cita_a=None"#);
        assert_eq!(forma(&suya), r#"6(1 17(15)) 35(6 7(35(1))) nombra=["867051314767696@bot"] cita_a=None"#);
        assert_eq!((todos.text_content(), suya.text_content()), (Some("@867051314767696 hola"), Some("@Meta AI hola")));
        // Con uno así, de cualquiera, se sabe que está; con una invitación, no.
        assert!(dice_que_esta_meta(&todos) && !dice_que_esta_meta(&wa::Message::text("hola")));
        assert!(!dice_que_esta_meta(&para_meta_en_grupo(todos.clone(), &Asistente::default(), &[7; 32], &[9; 32]).0));
        // Al editar, se ve cómo es lo de dentro.
        let mut p = wa::message::ProtocolMessage::default();
        p.edited_message = MessageField::some(todos.clone());
        let mut e = wa::Message::default();
        e.protocol_message = MessageField::some(p);
        assert!(forma(&e).starts_with("12(14[6(1 17(15)) 35("), "{}", forma(&e));
        let de = |m: &wa::Message| m.message_context_info.as_option().unwrap().clone();
        assert_eq!((de(&todos).message_secret, de(&suya).bot_message_secret), (Some(vec![7; 32]), Some(vec![9; 32])));
        let g = de(&todos).bot_metadata.as_option().unwrap().bot_group_metadata.as_option().unwrap().clone();
        assert_eq!(g.participants_metadata[0].bot_fbid.as_deref(), Some("867051314767696"));
        // Al citar a alguien, ella lee el texto pero no de quién es.
        let cita = |suya: &wa::Message| suya.extended_text_message.as_option().unwrap().context_info.as_option().unwrap().clone();
        (x.participant, x.stanza_id, x.quoted_message) = (Some("1@lid".into()), Some("A".into()), MessageField::some(wa::Message::text("la cita")));
        let (todos, suya) = con(&x);
        assert_eq!((cita(&todos).participant.as_deref(), cita(&todos).stanza_id.as_deref()), (Some("1@lid"), Some("A")));
        assert_eq!((cita(&suya).participant, cita(&suya).stanza_id, cita(&suya).quoted_message.is_set()), (None, None, true));
        // Una foto citada no se le manda.
        let mut foto = wa::Message::default();
        foto.image_message = MessageField::some(Default::default());
        x.quoted_message = MessageField::some(foto);
        assert!(cita(&con(&x).0).quoted_message.is_set() && !cita(&con(&x).1).quoted_message.is_set());
        // A ella misma sí se le dice qué se le responde.
        (x.participant, x.quoted_message) = (Some(META.into()), MessageField::some(wa::Message::text("antes")));
        assert_eq!(cita(&con(&x).1).stanza_id.as_deref(), Some("A"));
    }

    #[test]
    fn los_bots_de_un_grupo() {
        let v = serde_json::json!({"xwa2_group_query_by_id":{"participants":{"edges":[
            {"participant":{"id":"1@lid","pn":"2@s.whatsapp.net"},"role":"MEMBER"},
            {"participant":{"jid":"867051314767696@bot"}},
            {"node":{"jid":"5@bot"}}, {"participant":null}
        ]}}});
        assert_eq!(bots_del_grupo(&v), Some(vec![META.to_owned(), "5@bot".to_owned()]));
        assert_eq!(bots_del_grupo(&serde_json::json!({"xwa2_group_query_by_id":null})), None);
    }

    #[test]
    fn a_meta_ai_se_le_habla_aparte() {
        let mut x = wa::ContextInfo::default();
        x.mentioned_jid = vec![META.into()];
        let m = wa::Message::text_with_context("@867051314767696 hola", x);
        assert!(llama_a_meta(&m) && !llama_a_meta(&wa::Message::text("hola")));
        let mut r = wa::ContextInfo::default();
        r.participant = Some(META.into());
        assert!(llama_a_meta(&wa::Message::text_with_context("¿y mañana?", r)), "también al responderle");
        let una = Asistente::default();
        let (todos, suya) = para_meta_en_grupo(m.clone(), &una, &[7; 32], &[9; 32]);
        assert_eq!(forma(&todos), r#"35(3 7(2)) 67(1[6(1 17(15)) 35(7(2))]) nombra=["867051314767696@bot"] cita_a=None"#);
        assert_eq!(forma(&suya), r#"35(6 7(2)) 67(1[6(1 17(15)) 35(7(2))]) nombra=["867051314767696@bot"] cita_a=None"#);
        let de = |m: &wa::Message| m.message_context_info.as_option().unwrap().clone();
        assert_eq!((de(&todos).message_secret, de(&todos).bot_message_secret), (Some(vec![7; 32]), None));
        assert_eq!((de(&suya).message_secret, de(&suya).bot_message_secret), (None, Some(vec![9; 32])), "el secreto no se le da");
        for m in [&todos, &suya] {
            assert!(de(m).bot_metadata.is_set() && llama_a_meta(m.get_base_message()));
            let Decodificado::Contenido(c) = decodifica(m) else { panic!("se lee como cualquier texto") };
            assert_eq!((c.tipo, c.texto.as_str(), c.nombra), (Tipo::Texto, "@867051314767696 hola", Some(vec![META.to_owned()])));
        }
        let sola = para_meta(wa::Message::text("hola"), &una, &[7; 32]);
        assert_eq!((de(&sola).message_secret, sola.text_content()), (Some(vec![7; 32]), Some("hola")));
        // Si WhatsApp dice que es otra, todo va dirigido a esa.
        let otra = Asistente { jid: "42@bot".into(), persona: "42$1".into() };
        let mut m = m;
        otra.dirige(&mut m);
        let t = m.extended_text_message.as_option().unwrap();
        assert_eq!((t.text.as_deref(), t.context_info.as_option().unwrap().mentioned_jid.as_slice()), (Some("@42 hola"), &["42@bot".to_owned()][..]));
        let (todos, suya) = para_meta_en_grupo(m, &otra, &[7; 32], &[9; 32]);
        for m in [&todos, &suya] {
            assert_eq!(de(m).bot_metadata.as_option().unwrap().persona_id.as_deref(), Some("42$1"));
        }
    }
}
