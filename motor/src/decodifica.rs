//! De protobuf de WhatsApp a nuestro modelo. No usa la red ni la base.

use crate::modelo::{Cita, Medio, Tipo};
use whatsapp_rust::prelude::*;

/// Lo que significa un mensaje recibido.
#[derive(Debug, PartialEq)]
pub enum Decodificado {
    Contenido(Box<Contenido>),
    /// El autor borró otro mensaje.
    Elimina { id: String },
    /// El autor cambió el texto de otro mensaje.
    Edita { id: String, texto: String },
    /// Emoji vacío = quitó su reacción.
    Reacciona { id: String, emoji: String },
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
                if texto.is_empty() { Decodificado::Nada } else { Decodificado::Edita { id, texto } }
            }
            _ => Decodificado::Nada,
        };
    }

    let mut c = contenido(b);
    if c.tipo == Tipo::Desconocido && !hay_algo(b) {
        return Decodificado::Nada;
    }
    c.expira = m.get_ephemeral_expiration().unwrap_or(0);
    if m.is_view_once() || b.is_view_once() {
        // Solo el aviso: ni archivo ni miniatura, como en el teléfono.
        c = Contenido { tipo: Tipo::UnaVez, expira: c.expira, ..Default::default() };
    }
    c.cita = m.context_info().and_then(cita);
    Decodificado::Contenido(Box::new(c))
}

fn cita(x: &wa::ContextInfo) -> Option<Cita> {
    let id = x.stanza_id.clone().filter(|i| !i.is_empty())?;
    let texto = match x.quoted_message.as_option().map(decodifica) {
        Some(Decodificado::Contenido(c)) if !c.texto.is_empty() => c.texto,
        Some(Decodificado::Contenido(c)) => c.tipo.resumen().to_owned(),
        _ => String::new(),
    };
    Some(Cita { id, autor: x.participant.clone().unwrap_or_default(), texto: recorta(&texto, 280) })
}

/// Corta por caracteres, nunca a mitad de uno.
pub fn recorta(t: &str, max: usize) -> String {
    match t.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", t[..i].trim_end()),
        None => t.to_owned(),
    }
}

/// ¿Trae algo que una persona esperaría ver? Las claves de grupo y avisos
/// internos llegan como mensajes sin nada reconocible.
fn hay_algo(b: &wa::Message) -> bool {
    b.rich_response_message.is_set()
        || b.event_message.is_set()
        || b.group_invite_message.is_set()
        || b.request_payment_message.is_set()
        || b.send_payment_message.is_set()
        || b.order_message.is_set()
        || b.product_message.is_set()
        || b.album_message.is_set()
        || b.sticker_pack_message.is_set()
        || b.placeholder_message.is_set()
        || b.call_log_messsage.is_set()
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
    } else if let Some(x) = b.contact_message.as_option() {
        c.tipo = Tipo::Contacto;
        c.texto = limpio(x.display_name.as_deref());
    } else if let Some(x) = b.contacts_array_message.as_option() {
        c.tipo = Tipo::Contacto;
        c.texto = x.contacts.iter().map(|k| limpio(k.display_name.as_deref())).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ");
    } else if let Some(x) = b.location_message.as_option() {
        c.tipo = Tipo::Ubicacion;
        let nombre = primero([x.name.as_deref(), x.address.as_deref()]);
        let punto = format!("{:.6}, {:.6}", x.degrees_latitude.unwrap_or(0.0), x.degrees_longitude.unwrap_or(0.0));
        c.texto = if nombre.is_empty() { punto } else { format!("{nombre}\n{punto}") };
    } else if b.live_location_message.is_set() {
        c.tipo = Tipo::Ubicacion;
        c.texto = "Ubicación en tiempo real".into();
    } else if let Some(p) = [
        &b.poll_creation_message,
        &b.poll_creation_message_v2,
        &b.poll_creation_message_v3,
        &b.poll_creation_message_v5,
        &b.poll_creation_message_v6,
    ]
    .into_iter()
    .find_map(|p| p.as_option())
    {
        c.tipo = Tipo::Encuesta;
        c.texto = limpio(p.name.as_deref());
        for o in &p.options {
            c.texto.push_str("\n○ ");
            c.texto.push_str(&limpio(o.option_name.as_deref()));
        }
    } else if let Some(x) = b.buttons_message.as_option() {
        c.tipo = Tipo::Interactivo;
        c.texto = primero([x.content_text.as_deref(), x.footer_text.as_deref()]);
    } else if let Some(x) = b.list_message.as_option() {
        c.tipo = Tipo::Interactivo;
        c.texto = primero([x.description.as_deref(), x.title.as_deref()]);
    } else if let Some(x) = b.interactive_message.as_option() {
        c.tipo = Tipo::Interactivo;
        c.texto = primero([
            x.body.as_option().and_then(|t| t.text.as_deref()),
            x.header.as_option().and_then(|t| t.title.as_deref()),
            x.footer.as_option().and_then(|t| t.text.as_deref()),
        ]);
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
    } else if b.rich_response_message.is_set() {
        c.tipo = Tipo::Interactivo;
        c.texto = "Mensaje HTML Rich".into();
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
        assert_eq!(decodifica(&m), Decodificado::Edita { id: "C".into(), texto: "corregido".into() });
    }

    #[test]
    fn las_senales_internas_no_se_muestran() {
        assert_eq!(decodifica(&wa::Message::default()), Decodificado::Nada);
    }

    #[test]
    fn recorta_sin_partir_caracteres() {
        assert_eq!(recorta("ñandú corre", 5), "ñandú…");
        assert_eq!(recorta("corto", 9), "corto");
    }

    fn waproto_decodifica(b: &[u8]) -> wa::Message {
        protobuf_codec::message_decode(b).unwrap()
    }
}
