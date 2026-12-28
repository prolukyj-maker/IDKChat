//! De protobuf de WhatsApp a nuestro modelo. No usa la red ni la base.

mod especial;
mod ficha;

pub use especial::{contesta, contesta_lista};
pub use ficha::foto_de;

use crate::especial::{Extra, UnaVez};
use crate::modelo::{Cita, Medio, Tipo};
use whatsapp_rust::prelude::*;

/// Lo que significa un mensaje recibido.
#[derive(Debug, PartialEq)]
pub enum Decodificado {
    Contenido(Box<Contenido>),
    /// El autor borró otro mensaje.
    Elimina { id: String },
    /// El autor cambió el texto de otro mensaje.
    Edita { id: String, texto: String, nombra: Vec<String> },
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
        let reserva = if clave.iter().any(Option::is_some) { c.crudo } else { vec![] };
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
}
