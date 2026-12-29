//! Lo que se lee como un recibo: cobros, pedidos, productos, eventos,
//! invitaciones y llamadas; y lo que acompaña a un texto, como la vista de un
//! enlace.
//!
//! Aquí nada mueve dinero ni comprueba un pago: solo se enseña lo que el
//! mensaje dice. Pagar es cosa del teléfono.

use super::especial::{corto, enlace, foto, largo, una_hoja};
use super::{Contenido, primero, recorta};
use crate::especial::*;
use crate::modelo::{Cita, Tipo};
use serde_json::Value;
use whatsapp_rust::prelude::*;

/// Cómo bajar la foto completa de cada hoja, para `reserva`.
#[derive(Default)]
pub(super) struct Fotos(Vec<(usize, wa::message::ImageMessage)>);
impl Fotos {
    pub(super) fn pon(&mut self, h: &mut Hoja, i: usize, x: &wa::message::ImageMessage) {
        h.foto = foto(x.jpeg_thumbnail.as_ref());
        (h.ancho, h.alto) = (x.width.unwrap_or(0), x.height.unwrap_or(0));
        // Sin la clave o sin la huella no hay cómo bajarla ni guardarla.
        let Some(s) = x.file_sha256.as_ref().filter(|s| s.len() == 32 && (x.media_key.is_some() || x.url.as_deref().is_some_and(super::especial::va_cifrada)) && x.file_length.unwrap_or(0) < 16_000_000) else {
            // Se queda la miniatura: valen sus medidas.
            (h.ancho, h.alto) = (0, 0);
            return;
        };
        h.clave = s.iter().map(|b| format!("{b:02x}")).collect();
        let mut x = x.clone();
        (x.jpeg_thumbnail, x.caption, x.context_info) = (None, None, Default::default());
        self.0.push((i, x));
    }
    /// Un mensaje con las fotos en el lugar de cada hoja.
    pub(super) fn reserva(self) -> Vec<u8> {
        use wa::message::{InteractiveMessage, interactive_message as im};
        let Some(n) = self.0.iter().map(|x| x.0 + 1).max() else { return vec![] };
        let mut k = im::CarouselMessage::default();
        k.cards = vec![InteractiveMessage::default(); n];
        for (i, x) in self.0 {
            let mut h = im::Header::default();
            h.media = Some(im::header::Media::ImageMessage(Box::new(x)));
            k.cards[i].header = MessageField::some(h);
        }
        let mut x = InteractiveMessage::default();
        x.interactive_message = Some(im::InteractiveMessage::CarouselMessage(Box::new(k)));
        let mut m = wa::Message::default();
        m.interactive_message = MessageField::some(x);
        m.encode_to_vec()
    }
}

/// De lo que guardó `Fotos`, el mensaje con el que se baja la de esa hoja.
pub fn foto_de(reserva: &[u8], hoja: usize) -> Option<Vec<u8>> {
    use wa::message::interactive_message::{InteractiveMessage as Que, header::Media};
    let m: wa::Message = protobuf_codec::message_decode(reserva).ok()?;
    let Some(Que::CarouselMessage(k)) = &m.interactive_message.as_option()?.interactive_message else { return None };
    let Some(Media::ImageMessage(x)) = &k.cards.get(hoja)?.header.as_option()?.media else { return None };
    let mut m = wa::Message::default();
    // Un video se guarda igual, pero se descifra de otra forma.
    if x.mimetype.as_deref().is_some_and(|t| t.starts_with("video")) {
        let mut v = wa::message::VideoMessage::default();
        (v.url, v.direct_path, v.media_key, v.mimetype) = (x.url.clone(), x.direct_path.clone(), x.media_key.clone(), x.mimetype.clone());
        (v.file_sha256, v.file_enc_sha256, v.media_key_timestamp) = (x.file_sha256.clone(), x.file_enc_sha256.clone(), x.media_key_timestamp);
        m.video_message = MessageField::some(v);
    } else {
        m.image_message = MessageField::some((**x).clone());
    }
    Some(m.encode_to_vec())
}

/// La proporción de la foto, si el mensaje no la dice.
pub(super) fn mide(h: &mut Hoja) {
    if (h.ancho == 0 || h.alto == 0)
        && !h.foto.is_empty()
        && let Ok(r) = image::ImageReader::new(std::io::Cursor::new(&h.foto)).with_guessed_format()
        && let Ok((a, b)) = r.into_dimensions()
    {
        (h.ancho, h.alto) = (a, b);
    }
}

pub(super) fn dato(que: &str, vale: impl Into<String>) -> Dato {
    Dato { que: que.into(), vale: vale.into(), ..Default::default() }
}
/// Segundos Unix: hay quien los manda en milisegundos.
pub(super) fn segundos(t: i64) -> i64 {
    match t {
        ..=0 => 0,
        100_000_000_000.. => t / 1000,
        t => t,
    }
}

/// «25.000,50 COP». `escala`: cuántas partes tiene una unidad.
fn dinero(valor: i64, escala: u32, moneda: &str) -> String {
    let e = i128::from(escala.max(1));
    let v = i128::from(valor).abs();
    let entero = (v / e).to_string();
    let mut t = String::new();
    for (i, c) in entero.chars().enumerate() {
        if i > 0 && (entero.len() - i) % 3 == 0 {
            t.push('.');
        }
        t.push(c);
    }
    let resto = v % e * 100 / e;
    if resto > 0 {
        t.push_str(&format!(",{resto:02}"));
    }
    if valor < 0 {
        t.insert(0, '-');
    }
    // XXX quiere decir «sin moneda»; XTS es para ensayos.
    let m: String = moneda.trim().chars().filter(|c| c.is_alphanumeric()).take(8).collect();
    if !m.is_empty() && m != "XXX" && m != "XTS" {
        t.push(' ');
        t.push_str(&m);
    }
    t
}
fn plata(m: &MessageField<wa::Money>) -> String {
    m.as_option().filter(|m| m.value.unwrap_or(0) != 0).map(|m| dinero(m.value.unwrap_or(0), m.offset.unwrap_or(1), m.currency_code.as_deref().unwrap_or(""))).unwrap_or_default()
}
fn por_mil(v: Option<i64>, moneda: Option<&str>) -> String {
    v.filter(|v| *v != 0).map(|v| dinero(v, 1000, moneda.unwrap_or(""))).unwrap_or_default()
}

/// Arma la lista de renglones, sin los vacíos.
#[derive(Default)]
struct Datos(Vec<Dato>);
impl Datos {
    fn t(mut self, que: &str, vale: impl Into<String>) -> Self {
        let vale = vale.into();
        if !vale.is_empty() {
            self.0.push(dato(que, vale));
        }
        self
    }
    fn quien(mut self, que: &str, jid: Option<&str>) -> Self {
        if let Some(j) = jid.filter(|j| j.contains('@') && j.len() < 80) {
            self.0.push(Dato { jid: j.into(), ..dato(que, "") });
        }
        self
    }
    fn hora(mut self, que: &str, t: Option<i64>) -> Self {
        let hora = segundos(t.unwrap_or(0));
        // Antes de WhatsApp no hay fechas: es un relleno.
        if hora > 1_200_000_000 {
            self.0.push(Dato { hora, ..dato(que, "") });
        }
        self
    }
}

/// El mensaje entero para buscar y para versiones de antes; a la vista va
/// repartido en la hoja.
pub(super) fn pon(c: &mut Contenido, mut h: Hoja, texto: String) {
    let cabeza = [&h.rotulo, &h.monto].into_iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join(": ");
    c.tipo = Tipo::Interactivo;
    c.texto = [&cabeza, &h.titulo, &texto].into_iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join("\n");
    h.texto = texto;
    mide(&mut h);
    c.extra = Extra::Botones(Botonera { clase: Clase::Nativo, hojas: vec![h] });
}
fn en_telefono(texto: &str) -> Boton {
    Boton { texto: texto.into(), hace: Hace::Telefono }
}
fn boton_web(h: &mut Hoja, texto: &str, u: Option<&str>) {
    if let Some(e @ Hace::Enlace(_)) = u.map(enlace) {
        h.botones.push(Boton { texto: recorta(texto, 200), hace: e });
    }
}

/// Lo que dice la nota de un cobro, y a quién nombra.
fn nota(c: &mut Contenido, m: &MessageField<wa::Message>) -> String {
    let Some(m) = m.as_option() else { return String::new() };
    if let Some(x) = m.context_info() {
        c.nombra = Some(x.mentioned_jid.clone());
        c.cita = super::cita(x);
    }
    largo(m.text_content().or(m.get_caption()))
}

pub(super) fn producto(h: &mut Hoja, p: &wa::message::product_message::ProductSnapshot, i: usize, fotos: &mut Fotos) {
    if let Some(x) = p.product_image.as_option() {
        fotos.pon(h, i, x);
    }
    let titulo = corto(p.title.as_deref());
    if h.titulo.is_empty() {
        h.titulo = titulo;
    } else if h.titulo != titulo && !titulo.is_empty() {
        h.datos.push(dato("Producto", titulo));
    }
    let (precio, rebaja) = (por_mil(p.price_amount1000, p.currency_code.as_deref()), por_mil(p.sale_price_amount1000, p.currency_code.as_deref()));
    if rebaja.is_empty() || rebaja == precio {
        h.monto = precio;
    } else {
        h.monto = rebaja;
        h.datos.extend(Datos::default().t("Antes", precio).0);
    }
    boton_web(h, "Ver el producto", p.url.as_deref());
}

pub(super) fn contenido(b: &wa::Message) -> Option<Contenido> {
    let mut c = Contenido::default();
    let mut fotos = Fotos::default();
    let d = Datos::default();
    let nueva = |r: &str| Hoja { rotulo: r.into(), ..Default::default() };
    let (h, texto) = if let Some(x) = b.request_payment_message.as_option() {
        let mut h = nueva("Solicitud de pago");
        h.monto = plata(&x.amount);
        if h.monto.is_empty() {
            h.monto = por_mil(x.amount1000.map(|v| v.min(i64::MAX as u64) as i64), x.currency_code_iso4217.as_deref());
        }
        let vence = segundos(x.expiry_timestamp.unwrap_or(0));
        // Los bots la usan de adorno, con una fecha imposible: el teléfono no
        // dice que venció, y aquí tampoco. Pero no hay nada que pagar.
        let adorno = (1..=1_200_000_000).contains(&vence);
        h.datos = d.quien("Se le pide a", x.request_from.as_deref()).hora("Vence", Some(vence)).0;
        if !h.monto.is_empty() && !adorno {
            h.botones.push(en_telefono("Pagar"));
        }
        let t = nota(&mut c, &x.note_message);
        (h, t)
    } else if let Some(x) = b.send_payment_message.as_option() {
        let t = nota(&mut c, &x.note_message);
        if c.cita.is_none()
            && let Some((k, id)) = x.request_message_key.as_option().and_then(|k| Some((k, k.id.clone()?)))
        {
            c.cita = Some(Cita { id, autor: k.participant.clone().unwrap_or_default(), texto: "Solicitud de pago".into(), ..Default::default() });
        }
        (Hoja { pie: "Compruébalo en tu teléfono o en tu banco".into(), ..nueva("Aviso de pago") }, t)
    } else if let Some(x) = b.payment_invite_message.as_option() {
        let h = Hoja { datos: d.hora("Vence", x.expiry_timestamp).0, botones: vec![en_telefono("Ver la invitación")], ..nueva("Invitación a pagos de WhatsApp") };
        (h, String::new())
    } else if let Some(x) = b.payment_reminder_message.as_option() {
        use wa::message::payment_reminder_message::{ReminderFrequency as F, ReminderStatus as S};
        let cada = match x.frequency {
            Some(F::WEEKLY) => "Semana",
            Some(F::BI_WEEKLY) => "Dos semanas",
            Some(F::MONTHLY) => "Mes",
            Some(F::QUARTERLY) => "Tres meses",
            _ => "",
        };
        let estado = match x.status {
            Some(S::ACTIVE) => "Activo",
            Some(S::CANCELLED_BY_CREATOR) => "Cancelado",
            Some(S::STOPPED_BY_RECEIVER) => "Detenido",
            Some(S::EXPIRED) => "Vencido",
            Some(S::PAID) => "Pagado",
            _ => "",
        };
        let datos = d.quien("Cobra", x.payee_jid.as_deref()).quien("Paga", x.payer_jid.as_deref()).t("Cada", cada).0;
        (Hoja { monto: plata(&x.amount), estado: estado.into(), datos, ..nueva("Recordatorio de pago") }, largo(x.description.as_deref()))
    } else if let Some(x) = b.payment_details_message.as_option() {
        use wa::message::payment_details_message::Status;
        let id = corto(x.transaction_id.as_deref());
        let datos = d.t("De", corto(x.payer_name.as_deref())).t("Para", corto(x.payee_name.as_deref())).hora("Fecha", x.transaction_timestamp_ms).t("Número", id.clone()).0;
        let mut h = Hoja { monto: plata(&x.amount), datos, pie: "Lo dice el mensaje: compruébalo en tu banco".into(), ..nueva("Comprobante de pago") };
        if x.status == Some(Status::SUCCESS) {
            h.estado = "Completado".into();
        }
        if !id.is_empty() {
            h.botones.push(Boton { texto: "Copiar el número".into(), hace: Hace::Copia(id) });
        }
        (h, String::new())
    } else if let Some(x) = b.split_payment_message.as_option() {
        use wa::message::split_payment_participant::SplitPaymentStatus as S;
        let mut d = d.quien("Lo pide", x.requester_jid.as_deref());
        let van = x.participants.iter().filter(|p| p.status == Some(S::PAID)).count();
        for p in x.participants.iter().take(40) {
            let pago = [plata(&p.amount), if p.status == Some(S::PAID) { "pagó" } else { "falta" }.to_owned()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
            // Aquí la persona va a la izquierda.
            d.0.push(Dato { vale: pago, jid: p.jid.clone().unwrap_or_default(), ..Default::default() });
        }
        (Hoja { monto: plata(&x.total_amount), estado: format!("{van} de {}", x.participants.len()), datos: d.0, ..nueva("Cuenta dividida") }, largo(x.description.as_deref()))
    } else if let Some(x) = b.invoice_message.as_option() {
        let mut h = Hoja { foto: foto(x.attachment_jpeg_thumbnail.as_ref()), ..nueva("Factura") };
        if x.attachment_direct_path.is_some() {
            h.botones.push(en_telefono("Abrir el adjunto"));
        }
        (h, largo(x.note.as_deref()))
    } else if let Some(x) = b.order_message.as_option() {
        use wa::message::order_message::OrderStatus as S;
        let estado = match x.status {
            Some(S::INQUIRY) => "Por confirmar",
            Some(S::ACCEPTED) => "Aceptado",
            Some(S::DECLINED) => "Rechazado",
            _ => "",
        };
        let n = x.item_count.unwrap_or(0);
        let datos = d.t("Artículos", if n > 0 { n.to_string() } else { String::new() }).quien("Vende", x.seller_jid.as_deref()).0;
        let h = Hoja { titulo: corto(x.order_title.as_deref()), monto: por_mil(x.total_amount1000, x.total_currency_code.as_deref()), estado: estado.into(), datos, foto: foto(x.thumbnail.as_ref()), ..nueva("Pedido") };
        (h, largo(x.message.as_deref()))
    } else if let Some(x) = b.product_message.as_option() {
        let mut h = nueva("Producto");
        let mut texto = largo(x.body.as_deref());
        if let Some(p) = x.product.as_option() {
            producto(&mut h, p, 0, &mut fotos);
            let des = largo(p.description.as_deref());
            texto = [texto, des].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
        } else if let Some(k) = x.catalog.as_option() {
            h.rotulo = "Catálogo".into();
            h.titulo = corto(k.title.as_deref());
            if let Some(i) = k.catalog_image.as_option() {
                fotos.pon(&mut h, 0, i);
            }
            texto = primero([Some(&texto), k.description.as_deref()]);
            h.botones.push(en_telefono("Ver el catálogo"));
        }
        h.pie = corto(x.footer.as_deref());
        (h, texto)
    } else if let Some(x) = b.event_message.as_option() {
        let l = x.location.as_option();
        let lugar = l.map(|l| [corto(l.name.as_deref()), corto(l.address.as_deref())].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        let aviso = x.reminder_offset_sec.filter(|s| x.has_reminder == Some(true) && *s >= 60).map(|s| if s % 3600 == 0 { format!("{} h antes", s / 3600) } else { format!("{} min antes", s / 60) }).unwrap_or_default();
        let mut h = nueva(if x.is_schedule_call == Some(true) { "Llamada programada" } else { "Evento" });
        h.titulo = corto(x.name.as_deref());
        h.datos = d.hora("Empieza", x.start_time).hora("Termina", x.end_time).t("Dónde", lugar).t("Recuerda", aviso).0;
        if x.is_canceled == Some(true) {
            h.estado = "Cancelado".into();
        }
        boton_web(&mut h, "Unirse", x.join_link.as_deref());
        h.pie = "Di si vas desde tu teléfono".into();
        (h, largo(x.description.as_deref()))
    } else if let Some(x) = b.event_invite_message.as_option() {
        use wa::message::event_invite_message::EventStatus as S;
        let mut h = Hoja { titulo: corto(x.event_title.as_deref()), foto: foto(x.jpeg_thumbnail.as_ref()), ..nueva("Invitación a un evento") };
        h.datos = d.hora("Empieza", x.start_time).hora("Termina", x.end_time).t("Dónde", corto(x.location_name.as_deref())).0;
        if x.is_canceled == Some(true) || matches!(x.status, Some(S::CANCELED | S::DELETED | S::SUSPENDED)) {
            h.estado = "Cancelado".into();
        }
        boton_web(&mut h, "Unirse", x.call_link.as_deref());
        h.pie = "Di si vas desde tu teléfono".into();
        (h, largo(x.caption.as_deref()))
    } else if let Some(x) = b.group_invite_message.as_option() {
        let mut h = Hoja { titulo: corto(x.group_name.as_deref()), foto: foto(x.jpeg_thumbnail.as_ref()), ..nueva("Invitación a un grupo") };
        let vence = segundos(x.invite_expiration.unwrap_or(0));
        h.datos = d.hora("Vence", Some(vence)).0;
        if let (Some(g), Some(k)) = (x.group_jid.clone().filter(|g| g.ends_with("@g.us")), x.invite_code.clone().filter(|k| !k.is_empty() && k.len() < 200)) {
            h.botones.push(Boton { texto: "Entrar al grupo".into(), hace: Hace::Entrar { grupo: g, codigo: k, vence } });
        }
        (h, largo(x.caption.as_deref()))
    } else if let Some(x) = b.newsletter_admin_invite_message.as_option() {
        let h = Hoja { titulo: corto(x.newsletter_name.as_deref()), foto: foto(x.jpeg_thumbnail.as_ref()), datos: d.hora("Vence", x.invite_expiration).0, botones: vec![en_telefono("Ver la invitación")], ..nueva("Invitación para administrar un canal") };
        (h, largo(x.caption.as_deref()))
    } else if let Some(x) = b.newsletter_follower_invite_message_v2.as_option() {
        let h = Hoja { titulo: corto(x.newsletter_name.as_deref()), foto: foto(x.jpeg_thumbnail.as_ref()), botones: vec![en_telefono("Ver el canal")], ..nueva("Invitación a un canal") };
        (h, largo(x.caption.as_deref()))
    } else if let Some(x) = b.scheduled_call_creation_message.as_option() {
        use wa::message::scheduled_call_creation_message::CallType;
        let r = if x.call_type == Some(CallType::VIDEO) { "Videollamada programada" } else { "Llamada programada" };
        (Hoja { titulo: corto(x.title.as_deref()), datos: d.hora("Empieza", x.scheduled_timestamp_ms).0, ..nueva(r) }, String::new())
    } else if let Some(x) = b.call_log_messsage.as_option() {
        use wa::message::call_log_message::{CallOutcome as O, CallType};
        let r = match (x.call_type, x.is_video) {
            (Some(CallType::VOICE_CHAT), _) => "Chat de voz",
            (_, Some(true)) => "Videollamada",
            _ => "Llamada",
        };
        let estado = match x.call_outcome {
            Some(O::MISSED | O::SILENCED_BY_DND | O::SILENCED_UNKNOWN_CALLER) => "Perdida",
            Some(O::FAILED) => "Falló",
            Some(O::REJECTED) => "Rechazada",
            Some(O::ACCEPTED_ELSEWHERE) => "En otro dispositivo",
            Some(O::ONGOING) => "En curso",
            _ => "",
        };
        let s = x.duration_secs.unwrap_or(0).max(0);
        let dura = match s {
            0 => String::new(),
            1..3600 => format!("{}:{:02}", s / 60, s % 60),
            _ => format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60),
        };
        let mut d = d.t("Duró", dura);
        for p in x.participants.iter().take(32) {
            d = d.quien("Estuvo", p.jid.as_deref());
        }
        (Hoja { estado: estado.into(), datos: d.0, ..nueva(r) }, String::new())
    } else if let Some(x) = b.poll_result_snapshot_message.as_option().or(b.poll_result_snapshot_message_v3.as_option()) {
        let mut d = d;
        for v in x.poll_votes.iter().take(64) {
            let n = v.option_vote_count.unwrap_or(0).max(0);
            d.0.push(dato(&corto(v.option_name.as_deref()), if n == 1 { "1 voto".to_owned() } else { format!("{n} votos") }));
        }
        (Hoja { titulo: corto(x.name.as_deref()), datos: d.0, ..nueva("Resultado de una encuesta") }, String::new())
    } else if b.request_phone_number_message.is_set() {
        (Hoja { botones: vec![en_telefono("Responder")], ..nueva("Pide tu número de teléfono") }, String::new())
    } else if b.request_location_message.is_set() {
        (Hoja { botones: vec![en_telefono("Responder")], ..nueva("Pide tu ubicación") }, String::new())
    } else if let Some(x) = b.music_message.as_option() {
        let m = x.embedded_music.as_option();
        let mut h = Hoja { titulo: corto(m.and_then(|m| m.title.as_deref())), ..nueva("Música") };
        boton_web(&mut h, "Abrir la canción", x.song_uri.as_deref());
        (h, corto(m.and_then(|m| m.author.as_deref())))
    } else if let Some(x) = b.sticker_pack_message.as_option() {
        let datos = d.t("De", corto(x.publisher.as_deref())).t("Stickers", if x.stickers.is_empty() { String::new() } else { x.stickers.len().to_string() }).0;
        let h = Hoja { titulo: corto(x.name.as_deref()), datos, botones: vec![en_telefono("Ver el paquete")], ..nueva("Paquete de stickers") };
        (h, primero([x.caption.as_deref(), x.pack_description.as_deref()]))
    } else {
        return None;
    };
    pon(&mut c, h, texto);
    c.reserva = fotos.reserva();
    Some(c)
}

/// La tarjeta que va debajo de un texto: la vista de su enlace, un anuncio o
/// un botón suelto. No se visita nada: es lo que mandó quien lo escribió.
pub(super) fn adjunta(c: &mut Contenido, b: &wa::Message) {
    if c.tipo != Tipo::Texto || c.extra != Extra::Nada {
        return;
    }
    let Some(t) = b.extended_text_message.as_option() else { return };
    let mut h = Hoja { adjunta: true, ..Default::default() };
    let x = t.context_info.as_option();
    if let Some(a) = x.and_then(|x| x.external_ad_reply.as_option()) {
        (h.titulo, h.texto) = (corto(a.title.as_deref()), corto(a.body.as_deref()));
        h.foto = foto(a.thumbnail.as_ref());
        if a.show_ad_attribution == Some(true) {
            h.rotulo = "Anuncio".into();
        }
        boton_web(&mut h, "Abrir", a.source_url.as_deref().filter(|u| !u.is_empty()).or(a.media_url.as_deref()));
    } else if let Some(u) = t.matched_text.as_deref().filter(|u| !u.is_empty()) {
        // Muchos enlaces van sin el https.
        let u = if u.contains("://") { u.to_owned() } else { format!("https://{u}") };
        (h.titulo, h.texto) = (corto(t.title.as_deref()), corto(t.description.as_deref()));
        h.foto = foto(t.jpeg_thumbnail.as_ref());
        if !(h.titulo.is_empty() && h.texto.is_empty() && h.foto.is_empty()) {
            boton_web(&mut h, "Abrir", Some(&u));
        }
        if let Some(p) = t.payment_link_metadata.as_option().and_then(|p| p.button.as_option()) {
            boton_web(&mut h, &primero([p.display_text.as_deref(), Some("Pagar")]), Some(&u));
        }
    }
    if let Some(a) = x.and_then(|x| x.action_link.as_option()) {
        boton_web(&mut h, &primero([a.button_title.as_deref(), Some("Abrir")]), a.url.as_deref());
    }
    if h.titulo.is_empty() && h.texto.is_empty() && h.foto.is_empty() && h.botones.is_empty() {
        return;
    }
    mide(&mut h);
    let texto = std::mem::take(&mut c.texto);
    una_hoja(c, Clase::Nativo, texto.clone(), h);
    (c.tipo, c.texto) = (Tipo::Texto, texto);
}

/// Una cantidad dentro de un JSON: `{"value":1500,"offset":100}`.
fn cantidad(v: &Value, moneda: &str) -> String {
    let n = |x: &Value| x.as_i64().or_else(|| x.as_str()?.trim().parse().ok());
    match n(&v["value"]).filter(|x| *x != 0) {
        Some(x) => dinero(x, n(&v["offset"]).unwrap_or(100).clamp(1, 1_000_000) as u32, moneda),
        None => String::new(),
    }
}

/// Los cobros y pedidos que vienen como un botón con un JSON. Devuelve si lo
/// era y se entendió.
pub(super) fn cobro_nativo(h: &mut Hoja, nombre: &str, datos: &str) -> bool {
    let rotulo = match nombre {
        "review_and_pay" | "payment_info" | "payment_request" => "Solicitud de pago",
        "review_order" | "order_details" | "order_status" => "Pedido",
        "payment_status" | "payment_method" => "Pago",
        _ => return false,
    };
    let Ok(v) = serde_json::from_str::<Value>(datos) else { return false };
    let moneda = v["currency"].as_str().unwrap_or("");
    let (orden, t) = (&v["order"], |x: &Value| corto(x.as_str()));
    let monto = cantidad(&v["total_amount"], moneda);
    let mut d = Datos::default();
    for i in orden["items"].as_array().into_iter().flatten().take(20) {
        let n = i["quantity"].as_i64().unwrap_or(1);
        let que = primero([i["name"].as_str(), Some("Artículo")]);
        let vale = [&i["sale_amount"], &i["amount"]].into_iter().map(|x| cantidad(x, moneda)).find(|t| !t.is_empty()).unwrap_or_default();
        d.0.push(dato(&recorta(&if n > 1 { format!("{n} × {que}") } else { que }, 120), vale));
    }
    let hay = !d.0.is_empty();
    for (k, que) in [("subtotal", "Subtotal"), ("tax", "Impuestos"), ("shipping", "Envío"), ("discount", "Descuento")] {
        d = d.t(que, cantidad(&orden[k], moneda));
    }
    let mut botones = vec![];
    for p in v["payment_settings"].as_array().into_iter().flatten().take(8) {
        let pix = [&p["pix_static_code"], &p["pix_dynamic_code"]].into_iter().find(|x| x.is_object());
        if let Some(x) = pix {
            d = d.t("A nombre de", t(&x["merchant_name"]));
            let clave = primero([x["code"].as_str(), x["key"].as_str()]);
            if !clave.is_empty() && clave.len() < 2000 {
                botones.push(Boton { texto: "Copiar la clave Pix".into(), hace: Hace::Copia(clave) });
            }
        }
        if let Some(e @ Hace::Enlace(_)) = p["payment_link"]["uri"].as_str().map(enlace) {
            botones.push(Boton { texto: "Abrir el enlace de pago".into(), hace: e });
        }
        let boleto = t(&p["boleto"]["digitable_line"]);
        if !boleto.is_empty() {
            botones.push(Boton { texto: "Copiar el código del boleto".into(), hace: Hace::Copia(boleto) });
        }
    }
    let estado = primero([orden["status"].as_str(), v["status"].as_str(), v["payment_status"].as_str()]);
    if monto.is_empty() && !hay && botones.is_empty() && estado.is_empty() {
        return false;
    }
    d = d.t("Referencia", t(&v["reference_id"]));
    h.rotulo = rotulo.into();
    h.estado = match estado.to_ascii_lowercase().as_str() {
        "pending" => "Pendiente".into(),
        "processing" | "preparing_to_ship" | "preparing-to-ship" => "En preparación".into(),
        "partially_shipped" | "partially-shipped" | "shipped" => "Enviado".into(),
        "completed" | "delivered" => "Completado".into(),
        "canceled" | "cancelled" => "Cancelado".into(),
        "captured" | "paid" | "success" => "Pagado".into(),
        "failed" => "Falló".into(),
        "payment_requested" => "Por pagar".into(),
        _ => corto(Some(&estado)),
    };
    h.monto = monto;
    h.datos.extend(d.0);
    if botones.is_empty() && rotulo == "Solicitud de pago" {
        botones.push(en_telefono("Pagar"));
    }
    h.botones.extend(botones);
    true
}

/// Una oferta con hora de cierre, que va en los datos generales del menú.
pub(super) fn oferta(h: &mut Hoja, datos: &str) {
    let Ok(v) = serde_json::from_str::<Value>(datos) else { return };
    let o = &v["limited_time_offer"];
    if !o.is_object() {
        return;
    }
    let texto = primero([o["text"].as_str(), Some("Oferta")]);
    h.datos.push(dato("Oferta", texto));
    let vence = o["expiration_time"].as_i64().or_else(|| o["expiration_time"].as_str()?.parse().ok());
    h.datos.extend(Datos::default().hora("Vence", vence).0);
}

#[cfg(test)]
mod pruebas {
    use super::super::{Decodificado, decodifica};
    use super::*;
    use wa::message as w;

    fn como(m: &wa::Message) -> Contenido {
        match decodifica(m) {
            Decodificado::Contenido(c) => *c,
            otro => panic!("se esperaba contenido y llegó {otro:?}"),
        }
    }
    fn hojas(c: &Contenido) -> &[Hoja] {
        match &c.extra {
            Extra::Botones(b) => &b.hojas,
            otro => panic!("se esperaba una hoja y llegó {otro:?}"),
        }
    }
    fn foto_wa(n: u8) -> w::ImageMessage {
        let mut i = w::ImageMessage::default();
        i.file_sha256 = Some(vec![n; 32]);
        i.media_key = Some(vec![7; 32]);
        i.direct_path = Some(format!("/v/{n}"));
        i.file_length = Some(90_000);
        i.jpeg_thumbnail = Some(jpeg(72, 48));
        i
    }
    fn jpeg(a: u32, b: u32) -> Vec<u8> {
        let mut v = vec![];
        image::codecs::jpeg::JpegEncoder::new(&mut v).encode_image(&image::RgbImage::new(a, b)).unwrap();
        v
    }
    fn texto(t: &str) -> wa::Message {
        let mut m = wa::Message::default();
        m.conversation = Some(t.into());
        m
    }
    fn dinero_wa(v: i64, e: u32, m: &str) -> MessageField<wa::Money> {
        let mut x = wa::Money::default();
        (x.value, x.offset, x.currency_code) = (Some(v), Some(e), Some(m.into()));
        MessageField::some(x)
    }
    /// Un mensaje interactivo con esos botones: (nombre, JSON).
    fn nativo(v: &[(&str, &str)], generales: &str) -> w::InteractiveMessage {
        use w::interactive_message::{InteractiveMessage as Que, NativeFlowMessage, native_flow_message::NativeFlowButton};
        let mut n = NativeFlowMessage::default();
        n.message_params_json = Some(generales.into());
        for (a, b) in v {
            let mut x = NativeFlowButton::default();
            (x.name, x.button_params_json) = (Some((*a).into()), Some((*b).into()));
            n.buttons.push(x);
        }
        let mut x = w::InteractiveMessage::default();
        x.interactive_message = Some(Que::NativeFlowMessage(Box::new(n)));
        x
    }

    #[test]
    fn el_dinero_se_lee_bien() {
        assert_eq!(dinero(2_500_050, 100, "COP"), "25.000,50 COP");
        assert_eq!(dinero(1_000_000, 1000, "USD"), "1.000 USD");
        assert_eq!(dinero(999, 1, "XXX"), "999");
        assert_eq!(dinero(-5, 100, ""), "-0,05");
        assert_eq!(dinero(i64::MIN, 0, "IDK"), "-9.223.372.036.854.775.808 IDK");
    }

    #[test]
    fn cada_tarjeta_sabe_bajar_su_foto() {
        use w::interactive_message as im;
        let mut k = im::CarouselMessage::default();
        for n in [None, Some(1u8), Some(2)] {
            let mut h = im::Header::default();
            h.media = n.map(|n| im::header::Media::ImageMessage(Box::new(foto_wa(n))));
            let mut x = nativo(&[("quick_reply", r#"{"display_text":"Va","id":"a"}"#)], "");
            x.header = MessageField::some(h);
            k.cards.push(x);
        }
        let mut x = w::InteractiveMessage::default();
        x.interactive_message = Some(im::InteractiveMessage::CarouselMessage(Box::new(k)));
        let mut m = wa::Message::default();
        m.interactive_message = MessageField::some(x);
        let c = como(&m);
        let h = hojas(&c);
        assert_eq!((h[0].clave.as_str(), h[1].clave.len(), h[2].clave.clone()), ("", 64, "02".repeat(32)));
        assert_eq!((h[1].ancho, h[1].alto), (72, 48), "sin medidas, valen las de la miniatura");
        assert!(foto_de(&c.reserva, 0).is_none() && foto_de(&c.reserva, 3).is_none() && foto_de(b"roto", 0).is_none());
        let m: wa::Message = protobuf_codec::message_decode(&foto_de(&c.reserva, 2).unwrap()[..]).unwrap();
        let i = m.image_message.as_option().unwrap();
        assert_eq!((i.direct_path.as_deref(), i.jpeg_thumbnail.is_none()), (Some("/v/2"), true));
        // Sin la clave no hay cómo bajarla: ni se ofrece.
        let mut h = Hoja::default();
        let mut f = Fotos::default();
        let mut i = foto_wa(1);
        (i.media_key, i.width, i.height) = (None, Some(2000), Some(1000));
        f.pon(&mut h, 0, &i);
        mide(&mut h);
        assert!(h.clave.is_empty() && f.reserva().is_empty() && (h.ancho, h.alto) == (72, 48));
    }

    #[test]
    fn cobros_y_recibos() {
        let mut x = w::RequestPaymentMessage::default();
        x.amount = dinero_wa(80_000, 100, "IDK");
        x.request_from = Some("573001@s.whatsapp.net".into());
        x.note_message = MessageField::some(texto("La mitad"));
        x.expiry_timestamp = Some(1_900_000_000);
        let mut m = wa::Message::default();
        m.request_payment_message = MessageField::some(x.clone());
        let c = como(&m);
        assert_eq!((c.tipo, c.texto.as_str()), (Tipo::Interactivo, "Solicitud de pago: 800 IDK\nLa mitad"));
        let h = &hojas(&c)[0];
        assert_eq!((h.texto.as_str(), h.datos[0].jid.as_str(), h.datos[1].hora, h.botones.len()), ("La mitad", "573001@s.whatsapp.net", 1_900_000_000, 1));
        // En cero y con una fecha imposible es un adorno: nada que pagar.
        (x.amount, x.expiry_timestamp) = (dinero_wa(0, 1, "XXX"), Some(1));
        m.request_payment_message = MessageField::some(x);
        let h = hojas(&como(&m))[0].clone();
        assert_eq!((h.monto.as_str(), h.estado.as_str(), h.botones.len(), h.datos.len()), ("", "", 0, 1));

        let mut k = wa::MessageKey::default();
        k.id = Some("R".into());
        let mut x = w::CancelPaymentRequestMessage::default();
        x.key = MessageField::some(k);
        let mut m = wa::Message::default();
        m.cancel_payment_request_message = MessageField::some(x);
        assert!(matches!(decodifica(&m), Decodificado::Cobro { id, solo_autor: true, .. } if id == "R"));
    }

    #[test]
    fn un_pedido_con_su_json() {
        let json = r#"{"currency":"BRL","total_amount":{"value":15050,"offset":100},"reference_id":"A-9","order":{"status":"pending","items":[{"name":"Café","quantity":2,"amount":{"value":15000,"offset":100}}],"shipping":{"value":50,"offset":100},"tax":{"value":0,"offset":100}},"payment_settings":[{"type":"pix_static_code","pix_static_code":{"merchant_name":"La 14","key":"abc"}},{"type":"payment_link","payment_link":{"uri":"javascript:alert(1)"}}]}"#;
        let mut m = wa::Message::default();
        m.interactive_message = MessageField::some(nativo(&[("review_and_pay", json), ("quick_reply", r#"{"display_text":"Ya","id":"y"}"#)], r#"{"limited_time_offer":{"text":"Hoy","expiration_time":1900000000000}}"#));
        let c = como(&m);
        let h = &hojas(&c)[0];
        assert_eq!((h.rotulo.as_str(), h.monto.as_str(), h.estado.as_str()), ("Solicitud de pago", "150,50 BRL", "Pendiente"));
        let v: Vec<_> = h.datos.iter().map(|d| (d.que.as_str(), d.vale.as_str(), d.hora)).collect();
        assert_eq!(v, [("2 × Café", "150 BRL", 0), ("Envío", "0,50 BRL", 0), ("A nombre de", "La 14", 0), ("Referencia", "A-9", 0), ("Oferta", "Hoy", 0), ("Vence", "", 1_900_000_000)]);
        assert_eq!(h.botones.iter().map(|b| b.hace.clone()).collect::<Vec<_>>(), [Hace::Copia("abc".into()), Hace::Responde("y".into())], "un enlace raro no se ofrece");
    }

    #[test]
    fn producto_evento_e_invitacion() {
        let mut p = w::product_message::ProductSnapshot::default();
        p.title = Some("Camiseta".into());
        p.currency_code = Some("COP".into());
        (p.price_amount1000, p.sale_price_amount1000) = (Some(60_000_000), Some(45_000_000));
        p.product_image = MessageField::some(foto_wa(3));
        let mut x = w::ProductMessage::default();
        x.product = MessageField::some(p);
        let mut m = wa::Message::default();
        m.product_message = MessageField::some(x);
        let c = como(&m);
        let h = &hojas(&c)[0];
        assert_eq!((h.monto.as_str(), h.datos[0].vale.as_str(), h.clave.len()), ("45.000 COP", "60.000 COP", 64));
        assert!(foto_de(&c.reserva, 0).is_some());

        let mut x = w::EventMessage::default();
        (x.name, x.start_time, x.is_canceled) = (Some("Cine".into()), Some(1_900_000_000), Some(true));
        x.join_link = Some("https://call.whatsapp.com/video/x".into());
        let mut m = wa::Message::default();
        m.event_message = MessageField::some(x);
        let h = hojas(&como(&m))[0].clone();
        assert_eq!((h.rotulo.as_str(), h.titulo.as_str(), h.estado.as_str(), h.botones.len()), ("Evento", "Cine", "Cancelado", 1));

        let mut x = w::GroupInviteMessage::default();
        (x.group_jid, x.invite_code, x.invite_expiration) = (Some("12@g.us".into()), Some("K".into()), Some(1_900_000_000));
        let mut m = wa::Message::default();
        m.group_invite_message = MessageField::some(x);
        assert_eq!(hojas(&como(&m))[0].botones[0].hace, Hace::Entrar { grupo: "12@g.us".into(), codigo: "K".into(), vence: 1_900_000_000 });
    }

    #[test]
    fn la_cita_lleva_su_foto_en_pequeno() {
        let mut t = w::ExtendedTextMessage::default();
        t.text = Some("https://ejemplo.com/a".into());
        (t.matched_text, t.title) = (t.text.clone(), Some("T".into()));
        let ruido = image::RgbImage::from_fn(300, 200, |x, y| image::Rgb([(x * 7 ^ y * 13) as u8; 3]));
        let mut grande = vec![];
        image::codecs::jpeg::JpegEncoder::new(&mut grande).encode_image(&ruido).unwrap();
        assert!((6 * 1024..64 * 1024).contains(&grande.len()));
        let con = |mini: Vec<u8>| {
            let mut t = t.clone();
            t.jpeg_thumbnail = Some(mini);
            let mut q = wa::Message::default();
            q.extended_text_message = MessageField::some(t);
            let mut x = wa::ContextInfo::default();
            (x.stanza_id, x.quoted_message) = (Some("Q".into()), MessageField::some(q));
            let mut s = w::StickerMessage::default();
            s.context_info = MessageField::some(x);
            let mut m = wa::Message::default();
            m.sticker_message = MessageField::some(s);
            como(&m).cita.unwrap()
        };
        let c = con(grande.clone());
        assert_eq!(c.texto, "https://ejemplo.com/a");
        assert_eq!(image::load_from_memory(&c.mini).unwrap().width(), 128);
        assert_eq!(con(jpeg(72, 48)).mini, jpeg(72, 48), "la que ya es pequeña queda igual");
        assert!(con(b"no es una foto".to_vec()).mini.is_empty());
    }

    #[test]
    fn la_vista_de_un_enlace_no_cambia_el_texto() {
        let mut t = w::ExtendedTextMessage::default();
        t.text = Some("mira ejemplo.com/a".into());
        t.matched_text = Some("ejemplo.com/a".into());
        t.title = Some("Un título".into());
        let mut m = wa::Message::default();
        m.extended_text_message = MessageField::some(t.clone());
        let c = como(&m);
        let h = &hojas(&c)[0];
        assert_eq!((c.tipo, c.texto.as_str(), h.adjunta), (Tipo::Texto, "mira ejemplo.com/a", true));
        assert_eq!(h.botones[0].hace, Hace::Enlace("https://ejemplo.com/a".into()));
        // Un enlace sin vista es un texto como cualquiera.
        t.title = None;
        m.extended_text_message = MessageField::some(t);
        assert_eq!(como(&m).extra, Extra::Nada);
    }
}
