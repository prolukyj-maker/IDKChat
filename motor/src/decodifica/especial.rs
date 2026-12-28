//! Botones, listas, carruseles, encuestas, lugares, personas y HTML Rich.
//!
//! Todo lo que llega aquí lo escribió otra persona: se recorta, solo se
//! aceptan enlaces web y lo que no se entiende manda al teléfono.

use super::ficha::{self, Fotos};
use super::{Contenido, limpio, primero, recorta};
use crate::especial::*;
use crate::modelo::Tipo;
use serde_json::Value;
use whatsapp_rust::prelude::*;

const HOJAS: usize = 20;
const BOTONES: usize = 20;
const FILAS: usize = 200;
/// Una página más grande no se guarda. Hay juegos de casi dos megas.
const TOPE_HTML: usize = 4 * 1024 * 1024;
const BLOQUES: usize = 60;

pub(super) fn corto(t: Option<&str>) -> String {
    recorta(&limpio(t), 200)
}
pub(super) fn largo(t: Option<&str>) -> String {
    recorta(&limpio(t), 4000)
}
pub(super) fn foto(b: Option<&Vec<u8>>) -> Vec<u8> {
    b.filter(|b| b.len() <= 64 * 1024).cloned().unwrap_or_default()
}
pub(super) fn enlace(u: &str) -> Hace {
    let u = u.trim();
    let web = ["https://", "http://"].iter().any(|p| u.get(..p.len()).is_some_and(|i| i.eq_ignore_ascii_case(p)));
    if web && u.len() < 4096 && !u.chars().any(|c| c.is_control() || c.is_whitespace()) { Hace::Enlace(u.to_owned()) } else { Hace::Telefono }
}
fn numero(t: &str) -> Hace {
    let n: String = t.chars().filter(|c| c.is_ascii_digit() || *c == '+').take(24).collect();
    if n.is_empty() { Hace::Telefono } else { Hace::Copia(n) }
}
fn responde(id: Option<&str>) -> Hace {
    match id.filter(|i| !i.is_empty()) {
        Some(i) => Hace::Responde(i.to_owned()),
        None => Hace::Telefono,
    }
}

/// Lo especial de un mensaje, o `None` si no es de estos.
pub(super) fn contenido(b: &wa::Message, afuera: &wa::Message) -> Option<Contenido> {
    let mut c = Contenido::default();
    if let Some(x) = b.contact_message.as_option() {
        personas(&mut c, &[x]);
        let mut m = wa::Message::default();
        let mut x = x.clone();
        x.context_info = Default::default();
        m.contact_message = MessageField::some(x);
        c.crudo = m.encode_to_vec();
    } else if let Some(x) = b.contacts_array_message.as_option() {
        personas(&mut c, &x.contacts.iter().take(50).collect::<Vec<_>>());
        let mut m = wa::Message::default();
        let mut x = x.clone();
        x.context_info = Default::default();
        m.contacts_array_message = MessageField::some(x);
        c.crudo = m.encode_to_vec();
    } else if let Some(x) = b.location_message.as_option() {
        c.tipo = Tipo::Ubicacion;
        lugar(&mut c, x.degrees_latitude, x.degrees_longitude, corto(x.name.as_deref()), corto(x.address.as_deref()), x.is_live == Some(true));
        c.mini = foto(x.jpeg_thumbnail.as_ref());
        let mut m = wa::Message::default();
        let mut x = x.clone();
        x.context_info = Default::default();
        m.location_message = MessageField::some(x);
        c.crudo = m.encode_to_vec();
    } else if let Some(x) = b.live_location_message.as_option() {
        c.tipo = Tipo::Ubicacion;
        lugar(&mut c, x.degrees_latitude, x.degrees_longitude, corto(x.caption.as_deref()), String::new(), true);
        c.mini = foto(x.jpeg_thumbnail.as_ref());
    } else if let Some(p) = [&b.poll_creation_message, &b.poll_creation_message_v2, &b.poll_creation_message_v3, &b.poll_creation_message_v5, &b.poll_creation_message_v6].into_iter().find_map(|p| p.as_option()) {
        c.tipo = Tipo::Encuesta;
        let e = Encuesta {
            pregunta: largo(p.name.as_deref()),
            // Sin recortar: el voto lleva la huella del nombre exacto.
            opciones: p.options.iter().filter_map(|o| o.option_name.clone()).take(64).collect(),
            hasta: p.selectable_options_count.unwrap_or(0),
            cierra: p.end_time.map(ficha::segundos).unwrap_or(0),
            correcta: p.correct_answer.as_option().and_then(|c| p.options.iter().position(|o| o.option_name.is_some() && o.option_name == c.option_name)),
            abierta: p.allow_add_option == Some(true),
            ..Default::default()
        };
        // El texto sirve para buscar, reenviar y para versiones anteriores.
        c.texto = e.pregunta.clone();
        for o in &e.opciones {
            c.texto.push_str("\n○ ");
            c.texto.push_str(o.trim());
        }
        let secreto = [b, afuera].into_iter().find_map(|m| m.message_context_info.as_option()?.message_secret.clone());
        c.reserva = secreto.filter(|s| s.len() == 32).unwrap_or_default();
        c.extra = Extra::Encuesta(e);
    } else if let Some(x) = b.buttons_message.as_option() {
        use wa::message::buttons_message::Header;
        let mut h = Hoja { pie: corto(x.footer_text.as_deref()), ..Default::default() };
        let mut fotos = Fotos::default();
        match &x.header {
            Some(Header::Text(t)) => h.titulo = corto(Some(t)),
            Some(Header::ImageMessage(i)) => fotos.pon(&mut h, 0, i),
            Some(Header::VideoMessage(i)) => h.foto = foto(i.jpeg_thumbnail.as_ref()),
            Some(Header::DocumentMessage(i)) => h.titulo = primero([i.file_name.as_deref(), i.title.as_deref()]),
            Some(Header::LocationMessage(i)) => h.foto = foto(i.jpeg_thumbnail.as_ref()),
            _ => {}
        }
        for b in x.buttons.iter().take(BOTONES) {
            let texto = b.button_text.as_option().map(|t| corto(t.display_text.as_deref())).unwrap_or_default();
            h.botones.push(match b.native_flow_info.as_option() {
                Some(n) => nativo(n.name.as_deref().unwrap_or(""), n.params_json.as_deref().unwrap_or(""), &texto),
                None => Boton { texto, hace: responde(b.button_id.as_deref()) },
            });
        }
        una_hoja(&mut c, Clase::Botones, largo(x.content_text.as_deref()), h);
        c.reserva = fotos.reserva();
    } else if let Some(x) = b.list_message.as_option() {
        let mut quedan = FILAS;
        let secciones: Vec<Seccion> = x
            .sections
            .iter()
            .map(|s| {
                let filas: Vec<Renglon> = s.rows.iter().take(quedan).map(|f| Renglon { id: f.row_id.clone().unwrap_or_default(), titulo: corto(f.title.as_deref()), nota: corto(f.description.as_deref()) }).collect();
                quedan -= filas.len();
                Seccion { titulo: corto(s.title.as_deref()), filas }
            })
            .filter(|s| !s.filas.is_empty())
            .collect();
        let hace = if secciones.is_empty() { Hace::Telefono } else { Hace::Lista(secciones) };
        let texto = primero([x.button_text.as_deref(), Some("Ver opciones")]);
        let h = Hoja { titulo: corto(x.title.as_deref()), pie: corto(x.footer_text.as_deref()), botones: vec![Boton { texto: recorta(&texto, 200), hace }], ..Default::default() };
        una_hoja(&mut c, Clase::Lista, largo(x.description.as_deref()), h);
    } else if let Some(x) = b.interactive_message.as_option() {
        interactivo(&mut c, x);
    } else if let Some(x) = b.template_message.as_option().or(b.highly_structured_message.as_option().and_then(|x| x.hydrated_hsm.as_option())) {
        plantilla(&mut c, x);
    } else if let Some(x) = b.interactive_response_message.as_option() {
        c.tipo = Tipo::Texto;
        c.texto = largo(x.body.as_option().and_then(|t| t.text.as_deref()));
        if c.texto.is_empty() {
            c.texto = "Respondió a un mensaje interactivo".into();
        }
    } else if let Some(x) = b.rich_response_message.as_option() {
        rico(&mut c, x, [b, afuera]);
    } else {
        return None;
    }
    Some(c)
}

pub(super) fn una_hoja(c: &mut Contenido, clase: Clase, texto: String, h: Hoja) {
    c.tipo = Tipo::Interactivo;
    c.texto = texto;
    if c.texto.is_empty() {
        c.texto = h.titulo.clone();
    }
    let mut h = Hoja { titulo: if h.titulo == c.texto { String::new() } else { h.titulo }, ..h };
    ficha::mide(&mut h);
    c.extra = Extra::Botones(Botonera { clase, hojas: vec![h] });
}

fn hoja(x: &wa::message::InteractiveMessage, i: usize, fotos: &mut Fotos) -> Hoja {
    use wa::message::interactive_message::{InteractiveMessage as Que, header::Media};
    let mut h = Hoja {
        texto: largo(x.body.as_option().and_then(|t| t.text.as_deref())),
        pie: corto(x.footer.as_option().and_then(|t| t.text.as_deref())),
        ..Default::default()
    };
    if let Some(k) = x.header.as_option() {
        h.titulo = [corto(k.title.as_deref()), corto(k.subtitle.as_deref())].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
        h.foto = match &k.media {
            Some(Media::ImageMessage(x)) => {
                fotos.pon(&mut h, i, x);
                std::mem::take(&mut h.foto)
            }
            Some(Media::ProductMessage(x)) => {
                if let Some(x) = x.product.as_option() {
                    ficha::producto(&mut h, x, i, fotos);
                }
                std::mem::take(&mut h.foto)
            }
            Some(Media::DocumentMessage(d)) => {
                h.datos.push(ficha::dato("Archivo", primero([d.file_name.as_deref(), d.title.as_deref(), Some("Documento")])));
                foto(d.jpeg_thumbnail.as_ref())
            }
            Some(Media::VideoMessage(i)) => foto(i.jpeg_thumbnail.as_ref()),
            Some(Media::LocationMessage(i)) => foto(i.jpeg_thumbnail.as_ref()),
            Some(Media::JpegThumbnail(i)) => foto(Some(i)),
            _ => vec![],
        };
    }
    match &x.interactive_message {
        Some(Que::NativeFlowMessage(n)) => {
            for b in n.buttons.iter().take(BOTONES) {
                let (nombre, datos) = (b.name.as_deref().unwrap_or(""), b.button_params_json.as_deref().unwrap_or(""));
                if !ficha::cobro_nativo(&mut h, nombre, datos) {
                    h.botones.push(nativo(nombre, datos, ""));
                }
            }
            ficha::oferta(&mut h, n.message_params_json.as_deref().unwrap_or(""));
        }
        Some(Que::ShopStorefrontMessage(_) | Que::CollectionMessage(_)) => h.botones.push(Boton { texto: "Ver el catálogo".into(), hace: Hace::Telefono }),
        _ => {}
    }
    ficha::mide(&mut h);
    h
}

fn interactivo(c: &mut Contenido, x: &wa::message::InteractiveMessage) {
    use wa::message::interactive_message::InteractiveMessage as Que;
    let mut fotos = Fotos::default();
    let mut h = hoja(x, 0, &mut fotos);
    let texto = std::mem::take(&mut h.texto);
    match &x.interactive_message {
        Some(Que::CarouselMessage(k)) if !k.cards.is_empty() => {
            c.tipo = Tipo::Interactivo;
            c.texto = primero([Some(&texto), Some(&h.titulo), Some(&h.pie)]);
            c.extra = Extra::Botones(Botonera { clase: Clase::Nativo, hojas: k.cards.iter().take(HOJAS).enumerate().map(|(i, x)| hoja(x, i, &mut fotos)).collect() });
        }
        _ if !h.rotulo.is_empty() => ficha::pon(c, h, texto),
        _ => una_hoja(c, Clase::Nativo, texto, h),
    }
    c.reserva = fotos.reserva();
}

fn plantilla(c: &mut Contenido, x: &wa::message::TemplateMessage) {
    use wa::hydrated_template_button::HydratedButton as B;
    use wa::message::template_message::{Format, hydrated_four_row_template::Title};
    let t = match &x.format {
        Some(Format::InteractiveMessageTemplate(i)) => return interactivo(c, i),
        Some(Format::HydratedFourRowTemplate(t)) => Some(&**t),
        _ => x.hydrated_template.as_option(),
    };
    let Some(t) = t else {
        c.tipo = Tipo::Interactivo;
        return;
    };
    let mut h = Hoja { pie: corto(t.hydrated_footer_text.as_deref()), ..Default::default() };
    let mut fotos = Fotos::default();
    match &t.title {
        Some(Title::HydratedTitleText(x)) => h.titulo = corto(Some(x)),
        Some(Title::ImageMessage(i)) => fotos.pon(&mut h, 0, i),
        Some(Title::VideoMessage(i)) => h.foto = foto(i.jpeg_thumbnail.as_ref()),
        Some(Title::LocationMessage(i)) => h.foto = foto(i.jpeg_thumbnail.as_ref()),
        Some(Title::DocumentMessage(i)) => h.titulo = primero([i.file_name.as_deref(), i.title.as_deref()]),
        _ => {}
    }
    h.botones = t
        .hydrated_buttons
        .iter()
        .take(BOTONES)
        .filter_map(|b| {
            Some(match b.hydrated_button.as_ref()? {
                B::QuickReplyButton(q) => Boton { texto: corto(q.display_text.as_deref()), hace: responde(q.id.as_deref()) },
                B::UrlButton(u) => Boton { texto: corto(u.display_text.as_deref()), hace: enlace(u.url.as_deref().unwrap_or("")) },
                B::CallButton(l) => Boton { texto: corto(l.display_text.as_deref()), hace: numero(l.phone_number.as_deref().unwrap_or("")) },
                _ => return None,
            })
        })
        .collect();
    una_hoja(c, Clase::Plantilla, largo(t.hydrated_content_text.as_deref()), h);
    c.reserva = fotos.reserva();
}

/// Los botones nuevos traen lo suyo en un JSON.
fn nativo(nombre: &str, datos: &str, texto: &str) -> Boton {
    let v: Value = serde_json::from_str(datos).unwrap_or_default();
    let t = |k: &str| v[k].as_str().unwrap_or("");
    let texto = primero([Some(t("display_text")), Some(t("title")), Some(texto), Some("Abrir")]);
    let hace = match nombre {
        "quick_reply" => responde(v["id"].as_str()),
        "cta_url" | "open_webview" => enlace(v["url"].as_str().or_else(|| v["link"]["url"].as_str()).unwrap_or("")),
        "cta_call" => numero(t("phone_number")),
        "cta_copy" if !t("copy_code").is_empty() => Hace::Copia(corto(Some(t("copy_code")))),
        "single_select" => {
            let mut quedan = FILAS;
            let s: Vec<Seccion> = v["sections"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| {
                    let filas: Vec<Renglon> = s["rows"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .take(quedan)
                        .map(|f| Renglon {
                            id: f["id"].as_str().unwrap_or("").to_owned(),
                            titulo: primero([f["title"].as_str(), f["header"].as_str()]),
                            nota: corto(f["description"].as_str()),
                        })
                        .collect();
                    quedan -= filas.len();
                    Seccion { titulo: corto(s["title"].as_str()), filas }
                })
                .filter(|s| !s.filas.is_empty())
                .collect();
            if s.is_empty() { Hace::Telefono } else { Hace::Lista(s) }
        }
        _ => Hace::Telefono,
    };
    Boton { texto: recorta(&texto, 200), hace }
}

/// El mensaje que contesta a un botón. `indice`: cuál era; `hoja`: en qué
/// tarjeta de un carrusel.
pub fn contesta(clase: Clase, id: &str, texto: &str, indice: usize, hoja: Option<usize>) -> wa::Message {
    let mut m = wa::Message::default();
    if clase == Clase::Botones {
        use wa::message::buttons_response_message::{Response, Type};
        let mut r = wa::message::ButtonsResponseMessage::default();
        r.selected_button_id = Some(id.to_owned());
        r.r#type = Some(Type::DISPLAY_TEXT);
        r.response = Some(Response::SelectedDisplayText(texto.to_owned()));
        m.buttons_response_message = MessageField::some(r);
    } else {
        // Los nativos de respuesta rápida contestan igual que las plantillas.
        let mut r = wa::message::TemplateButtonReplyMessage::default();
        r.selected_id = Some(id.to_owned());
        r.selected_display_text = Some(texto.to_owned());
        r.selected_index = Some(indice as u32);
        r.selected_carousel_card_index = hoja.map(|h| h as u32);
        m.template_button_reply_message = MessageField::some(r);
    }
    m
}

/// El que contesta con un renglón de una lista.
pub fn contesta_lista(clase: Clase, f: &Renglon) -> wa::Message {
    let mut m = wa::Message::default();
    if clase == Clase::Lista {
        use wa::message::list_response_message::{ListType, SingleSelectReply};
        let mut s = SingleSelectReply::default();
        s.selected_row_id = Some(f.id.clone());
        let mut r = wa::message::ListResponseMessage::default();
        r.title = Some(f.titulo.clone());
        r.description = Some(f.nota.clone()).filter(|n| !n.is_empty());
        r.list_type = Some(ListType::SINGLE_SELECT);
        r.single_select_reply = MessageField::some(s);
        m.list_response_message = MessageField::some(r);
    } else {
        use wa::message::interactive_response_message::{Body, InteractiveResponseMessage as Que, NativeFlowResponseMessage};
        let mut n = NativeFlowResponseMessage::default();
        n.name = Some("menu_options".into());
        n.params_json = Some(serde_json::json!({"id": f.id, "title": f.titulo, "description": f.nota}).to_string());
        n.version = Some(3);
        let mut t = Body::default();
        t.text = Some(f.titulo.clone());
        let mut r = wa::message::InteractiveResponseMessage::default();
        r.body = MessageField::some(t);
        r.interactive_response_message = Some(Que::NativeFlowResponseMessage(Box::new(n)));
        m.interactive_response_message = MessageField::some(r);
    }
    m
}

fn lugar(c: &mut Contenido, lat: Option<f64>, lon: Option<f64>, nombre: String, direccion: String, vivo: bool) {
    let l = Lugar { lat: lat.unwrap_or(0.0), lon: lon.unwrap_or(0.0), nombre, direccion, vivo };
    let vale = l.lat.is_finite() && l.lon.is_finite() && l.lat.abs() <= 90.0 && l.lon.abs() <= 180.0 && (l.lat, l.lon) != (0.0, 0.0);
    let punto = if vale { l.punto() } else { String::new() };
    c.texto = [if vivo { "Ubicación en tiempo real" } else { "" }, &l.nombre, &l.direccion, &punto].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
    if vale {
        c.extra = Extra::Lugar(l);
    }
}

fn personas(c: &mut Contenido, v: &[&wa::message::ContactMessage]) {
    c.tipo = Tipo::Contacto;
    let t: Vec<Tarjeta> = v.iter().map(|x| tarjeta(x.display_name.as_deref(), x.vcard.as_deref().unwrap_or(""))).collect();
    c.texto = t.iter().map(|k| k.nombre.as_str()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ");
    c.extra = Extra::Personas(t);
}

/// Nombre y teléfonos de una vCard. Lo demás no se usa.
fn tarjeta(nombre: Option<&str>, vcard: &str) -> Tarjeta {
    let mut k = Tarjeta { nombre: corto(nombre), telefonos: vec![] };
    // Un renglón que empieza con espacio continúa el anterior.
    let v = vcard.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    for l in v.lines().take(400) {
        let Some((clave, valor)) = l.split_once(':') else { continue };
        let mut partes = clave.split(';');
        let campo = partes.next().unwrap_or("").rsplit('.').next().unwrap_or("").to_ascii_uppercase();
        let valor = valor.trim();
        if campo == "FN" && k.nombre.is_empty() {
            k.nombre = corto(Some(&valor.replace("\\,", ",").replace("\\;", ";")));
        } else if campo == "TEL" && k.telefonos.len() < 6 && !valor.is_empty() {
            let whatsapp = partes.find_map(|p| p.split_once('=').filter(|x| x.0.eq_ignore_ascii_case("waid"))).map(|x| x.1.chars().filter(char::is_ascii_digit).take(20).collect()).unwrap_or_default();
            k.telefonos.push(Telefono { visto: recorta(valor.trim_start_matches("tel:"), 40), whatsapp });
        }
    }
    k
}

// ── HTML Rich ────────────────────────────────────────────────────────────

/// Una imagen cifrada de un mensaje Rich: su sitio entre los bloques y lo que
/// sirve para encontrar su llave, que viene aparte.
struct Cifrada {
    en: usize,
    url: String,
    id: Option<String>,
    mime: String,
    ancho: u32,
    alto: u32,
}
/// Un archivo de los servidores de WhatsApp: como enlace no sirve, porque suele
/// estar cifrado.
pub(crate) fn va_cifrada(u: &str) -> bool {
    let Some(r) = u.trim().strip_prefix("https://") else { return false };
    let (sitio, ruta) = r.split_once('/').unwrap_or((r, ""));
    (sitio == "whatsapp.net" || sitio.ends_with(".whatsapp.net")) && sin_datos(ruta).ends_with(".enc")
}
fn sin_datos(u: &str) -> &str {
    u.split(['?', '#']).next().unwrap_or(u)
}
fn pon_imagen(u: &str, v: &Value, video: bool, partes: &mut Vec<Bloque>, cifradas: &mut Vec<Cifrada>) {
    let mime = v["mime_type"].as_str().unwrap_or("");
    let video = video || mime.starts_with("video");
    let Some(b) = aparte(if video { "Video" } else { "Imagen" }, u) else { return };
    if va_cifrada(u) {
        let mide = |k: &str| v[k].as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| (1..=20_000).contains(n)).unwrap_or(0);
        let id = ["id", "media_id"].iter().find_map(|k| v[*k].as_str()).map(String::from);
        cifradas.push(Cifrada { en: partes.len(), url: u.trim().into(), id, mime: if video && !mime.starts_with("video") { "video/mp4".into() } else { recorta(mime, 100) }, ancho: mide("width"), alto: mide("height") });
    }
    partes.push(b);
}

type Llaves = wa::bot_unified_response_mutation::MediaDetailsMetadata;
fn llaves(m: &wa::Message) -> &[Llaves] {
    let x = m.message_context_info.as_option().and_then(|x| x.bot_metadata.as_option()?.unified_response_mutation.as_option());
    x.map(|x| &x.media_details_metadata_list[..]).unwrap_or_default()
}
pub(super) fn trae_llaves(m: &wa::Message) -> bool {
    !llaves(m).is_empty()
}

/// Los bytes de una llave, que en estos mensajes va escrita: en base 64 o en
/// hexadecimal.
fn treinta_y_dos(t: Option<&str>) -> Option<Vec<u8>> {
    use base64::{Engine, alphabet, engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig}};
    const LEE: GeneralPurpose = GeneralPurpose::new(&alphabet::STANDARD, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent));
    let t = t?.trim();
    if t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return (0..64).step_by(2).map(|i| u8::from_str_radix(&t[i..i + 2], 16).ok()).collect();
    }
    let t = t.replace('-', "+").replace('_', "/");
    LEE.decode(t).ok().filter(|b| b.len() == 32)
}

/// Lo que hace falta para bajarla, como si fuera una foto normal.
fn como_foto(k: &wa::BotMediaMetadata, x: &Cifrada) -> Option<wa::message::ImageMessage> {
    let ruta = k.direct_path.clone().filter(|r| r.starts_with('/')).or_else(|| x.url.strip_prefix("https://")?.split_once('/').map(|r| format!("/{}", r.1)))?;
    let mut i = wa::message::ImageMessage::default();
    let cifrada = treinta_y_dos(k.file_enc_sha256.as_deref());
    (i.media_key, i.direct_path) = (Some(treinta_y_dos(k.media_key.as_deref())?), Some(ruta));
    // Su huella solo le da nombre al guardarla: si no vino, sirve la otra.
    i.file_sha256 = Some(treinta_y_dos(k.file_sha256.as_deref()).or_else(|| cifrada.clone())?);
    i.file_enc_sha256 = cifrada;
    (i.media_key_timestamp, i.mimetype) = (k.media_key_timestamp, k.mimetype.clone().or_else(|| Some(x.mime.clone())));
    (i.width, i.height) = (Some(x.ancho), Some(x.alto));
    Some(i)
}

/// Meta AI manda las suyas sin llave, solo con la dirección: se piden tal cual.
fn sin_llave(x: &Cifrada) -> wa::message::ImageMessage {
    use sha2::{Digest, Sha256};
    let mut i = wa::message::ImageMessage::default();
    (i.url, i.mimetype) = (Some(x.url.clone()), Some(x.mime.clone()));
    (i.width, i.height) = (Some(x.ancho), Some(x.alto));
    // No dice su huella: esta solo le da nombre al guardarla.
    i.file_sha256 = Some(Sha256::digest(sin_datos(&x.url)).to_vec());
    i
}

/// Cambia el enlace de cada imagen cifrada por la imagen.
fn descifra(r: &mut Rico, c: &mut Contenido, cifradas: Vec<Cifrada>, donde: [&wa::Message; 2]) {
    let hay = donde.into_iter().map(llaves).find(|l| !l.is_empty()).unwrap_or_default();
    let archivo = |u: &str| sin_datos(u).rsplit('/').next().unwrap_or("").to_owned();
    let todas = cifradas.len();
    let mut fotos = Fotos::default();
    let mut van = 0;
    for (n, x) in cifradas.into_iter().enumerate() {
        let de = |l: &Llaves| [&l.high_res_media, &l.preview_media].into_iter().filter_map(|k| k.as_option()).any(|k| k.direct_path.as_deref().is_some_and(|r| archivo(r) == archivo(&x.url)));
        let suya = hay.iter().find(|l| de(l)).or_else(|| hay.iter().find(|l| x.id.is_some() && l.id == x.id)).or_else(|| hay.get(n).filter(|_| hay.len() == todas));
        // Si la grande no trae lo necesario, la de muestra.
        let foto = suya.and_then(|l| [&l.high_res_media, &l.preview_media].into_iter().filter_map(|k| k.as_option()).find_map(|k| como_foto(k, &x))).or_else(|| suya.is_none().then(|| sin_llave(&x)));
        let video = foto.as_ref().map_or(x.mime.as_str(), |f| f.mimetype.as_deref().unwrap_or("")).starts_with("video");
        r.bloques[x.en] = match foto {
            // La reserva es una sola: si trae página, es para ella.
            Some(f) if r.pagina.is_none() => {
                let mut h = Hoja { video, ..Default::default() };
                fotos.pon(&mut h, van, &f);
                van += 1;
                Bloque::Foto(Box::new(h))
            }
            f => {
                log::warn!(target: "meta_ai", "imagen de un bot que no se puede bajar: {} llaves para {todas}, la suya {}, sirve {}", hay.len(), suya.is_some(), f.is_some());
                Bloque::Texto(format!("_{}: se ve en tu teléfono_", if video { "Video" } else { "Imagen" }))
            }
        };
    }
    if van > 0 {
        c.reserva = fotos.reserva();
    }
}

fn rico(c: &mut Contenido, x: &wa::AIRichResponseMessage, donde: [&wa::Message; 2]) {
    c.tipo = Tipo::Interactivo;
    let mut r = Rico::default();
    let mut cifradas = vec![];
    for d in [&x.unified_response, &x.original_recipient_metadata] {
        // Dentro de un JSON cada comilla ocupa el doble.
        let Some(d) = d.as_option().and_then(|d| d.data.as_deref()).filter(|d| !d.is_empty() && d.len() <= 2 * TOPE_HTML) else { continue };
        let crudo = String::from_utf8_lossy(d);
        if parece_html(&crudo) {
            pon_pagina(c, &mut r, crudo.trim(), None, true);
        } else if let Ok(v) = serde_json::from_str::<Value>(&crudo) {
            bloques(&v, 0, &mut r.bloques, &mut cifradas);
            let sola = r.bloques.is_empty();
            // La página va a la vista o en una hoja que se abre aparte.
            if let Some((h, t)) = busca_html(&v["sections"], 0, None) {
                pon_pagina(c, &mut r, h, t, sola);
            } else if let Some((h, t)) = busca_html(&v["embedded_screens"], 0, None) {
                pon_pagina(c, &mut r, h, t, false);
            } else if let Some((h, t)) = busca_html(&v, 0, None) {
                pon_pagina(c, &mut r, h, t, sola);
            }
        }
        if r != Rico::default() {
            break;
        }
    }
    if r == Rico::default() {
        // Las partes sueltas, que traen lo mismo en versiones viejas.
        for s in x.submessages.iter().take(BLOQUES) {
            if let Some(t) = s.message_text.as_deref() {
                markdown(t, &mut r.bloques);
            }
            if let Some(k) = s.code_metadata.as_option() {
                codigo(k.code_blocks.iter().filter_map(|b| Some((false, b.code_content.as_deref()?))), &mut r.bloques);
            }
            if let Some(l) = s.latex_metadata.as_option() {
                r.bloques.extend(l.text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(|t| Bloque::Texto(recorta(t, 4000))));
            }
            let fotos = s.grid_image_metadata.as_option().map(|g| &g.image_urls[..]).unwrap_or_default().iter().chain(s.image_metadata.as_option().and_then(|i| i.image_url.as_option()));
            for u in fotos.filter_map(|i| i.image_high_res_url.as_deref().or(i.image_preview_url.as_deref())).take(8) {
                pon_imagen(u, &Value::Null, false, &mut r.bloques, &mut cifradas);
            }
            if let Some(t) = s.table_metadata.as_option() {
                tabla(t.rows.iter().map(|f| (f.is_heading == Some(true), f.items.iter().map(String::as_str).collect())), &mut r.bloques);
            }
        }
    }
    descifra(&mut r, c, cifradas, donde);
    r.bloques.truncate(BLOQUES);
    let partes: Vec<String> = r.bloques.iter().map(Bloque::plano).filter(|t| !t.is_empty()).collect();
    c.texto = recorta(&partes.join("\n"), 4000);
    if c.texto.is_empty() {
        c.texto = r.pagina.clone().unwrap_or_else(|| "Mensaje HTML Rich".into());
    }
    if r != Rico::default() {
        c.extra = Extra::Rico(r);
    }
}

/// Guarda la página para abrirla aparte. `se_lee`: sin nada más que enseñar,
/// se muestra lo que dice.
fn pon_pagina(c: &mut Contenido, r: &mut Rico, h: &str, titulo: Option<&str>, se_lee: bool) {
    let h = h.trim();
    if h.len() > TOPE_HTML {
        return;
    }
    let suyo = etiqueta(h, "title").or(titulo).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty());
    let dice = if se_lee { recorta(&texto_de_html(h), 700) } else { String::new() };
    if !dice.is_empty() {
        r.bloques.push(Bloque::Texto(dice));
    }
    r.pagina = Some(recorta(suyo.as_deref().unwrap_or("Página"), 60));
    c.reserva = h.as_bytes().to_vec();
}
/// Lo que hay dentro de la primera etiqueta con ese nombre, sin atributos.
fn etiqueta<'a>(h: &'a str, nombre: &str) -> Option<&'a str> {
    let i = h.find(&format!("<{nombre}>"))? + nombre.len() + 2;
    Some(&h[i..i + h[i..].find("</")?])
}

/// Algo que está en otro sitio: solo se visita si la persona lo toca.
fn aparte(titulo: &str, u: &str) -> Option<Bloque> {
    let Hace::Enlace(url) = enlace(u) else { return None };
    Some(Bloque::Enlace { titulo: recorta(titulo, 200), url })
}
fn codigo<'a>(trozos: impl Iterator<Item = (bool, &'a str)>, v: &mut Vec<Bloque>) {
    let mut queda = 6000usize;
    let mut t: Vec<(bool, String)> = vec![];
    for (tenue, x) in trozos {
        if queda == 0 || t.len() >= 400 {
            break;
        }
        let x = recorta(x, queda);
        queda = queda.saturating_sub(x.chars().count());
        match t.last_mut() {
            Some(u) if u.0 == tenue => u.1.push_str(&x),
            _ => t.push((tenue, x)),
        }
    }
    if let Some(u) = t.last_mut() {
        u.1.truncate(u.1.trim_end().len());
    }
    if t.iter().any(|x| !x.1.trim().is_empty()) {
        v.push(Bloque::Codigo(t));
    }
}
fn tabla<'a>(filas: impl Iterator<Item = (bool, Vec<&'a str>)>, v: &mut Vec<Bloque>) {
    let f: Vec<_> = filas.take(80).filter(|f| !f.1.is_empty()).map(|(si, c)| (si, c.into_iter().take(8).map(|c| recorta(en_linea(c).trim(), 300)).collect::<Vec<_>>())).collect();
    if !f.is_empty() {
        v.push(Bloque::Tabla(f));
    }
}

fn parece_html(t: &str) -> bool {
    let t = t.trim();
    if t.len() < 12 || !t.contains('>') {
        return false;
    }
    let i: String = t.chars().take(16).collect::<String>().to_ascii_lowercase();
    ["<!doctype html", "<html", "<head", "<body", "<div", "<main", "<section", "<article", "<style", "<script", "<svg", "<canvas", "<table", "<form", "<button", "<meta", "<link", "<title", "<p", "<h1", "<h2"].iter().any(|p| i.starts_with(p))
}

/// La primera página que haya, y el título de donde está.
fn busca_html<'a>(v: &'a Value, hondo: usize, titulo: Option<&'a str>) -> Option<(&'a str, Option<&'a str>)> {
    if hondo > 24 {
        return None;
    }
    match v {
        Value::String(t) if parece_html(t) => Some((t, titulo)),
        Value::Array(a) => a.iter().find_map(|x| busca_html(x, hondo + 1, titulo)),
        Value::Object(o) => {
            let t = |k: &str| o.get(k).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
            // Aquí va la página diga como diga.
            if t("__typename").is_some_and(|n| n.to_ascii_lowercase().contains("html"))
                && let Some(h) = t("payload").or(t("html")).filter(|h| h.contains('<'))
            {
                return Some((h, titulo));
            }
            let titulo = t("tab_header").or(t("title")).or(titulo);
            const ANTES: [&str; 8] = ["payload", "html", "html_content", "htmlContent", "markup", "content", "body", "data"];
            ANTES.iter().filter_map(|k| o.get(*k)).chain(o.iter().filter(|x| !ANTES.contains(&x.0.as_str())).map(|x| x.1)).find_map(|x| busca_html(x, hondo + 1, titulo))
        }
        _ => None,
    }
}

/// Un texto en Markdown, partido en lo que se dibuja distinto.
fn markdown(t: &str, v: &mut Vec<Bloque>) {
    fn suelta(junto: &mut Vec<String>, v: &mut Vec<Bloque>) {
        let t = junto.join("\n");
        junto.clear();
        if !t.trim().is_empty() {
            v.push(Bloque::Texto(recorta(t.trim_matches('\n').trim_end(), 4000)));
        }
    }
    fn celdas(l: &str) -> Option<Vec<&str>> {
        let l = l.trim();
        let l = l.strip_prefix('|')?;
        Some(l.strip_suffix('|').unwrap_or(l).split('|').map(str::trim).collect())
    }
    let lineas: Vec<&str> = t.trim().lines().collect();
    let mut junto: Vec<String> = vec![];
    let mut i = 0;
    while i < lineas.len() && v.len() < BLOQUES {
        let l = lineas[i];
        let s = l.trim();
        i += 1;
        if let Some(x) = s.strip_prefix("```") {
            suelta(&mut junto, v);
            // En una sola línea: ```así```
            if let Some(x) = x.strip_suffix("```").filter(|x| !x.is_empty()) {
                codigo([(false, x)].into_iter(), v);
                continue;
            }
            let fin = (i..lineas.len()).find(|j| lineas[*j].trim_start().starts_with("```")).unwrap_or(lineas.len());
            codigo([(false, lineas[i..fin].join("\n").as_str())].into_iter(), v);
            i = fin + 1;
            continue;
        }
        let marcas = s.len() - s.trim_start_matches('#').len();
        if (1..=6).contains(&marcas) && s[marcas..].starts_with(' ') {
            suelta(&mut junto, v);
            let t = en_linea(&s[marcas..]).replace(['*', '`'], "");
            if !t.trim().is_empty() {
                v.push(Bloque::Titulo(marcas as u8, recorta(t.trim(), 300)));
            }
            continue;
        }
        if s.len() >= 3 && ['-', '*', '_'].iter().any(|c| s.chars().all(|x| x == *c)) {
            suelta(&mut junto, v);
            v.push(Bloque::Raya);
            continue;
        }
        let raya = |l: &&str| celdas(l).is_some_and(|c| c.iter().all(|c| c.contains('-') && c.chars().all(|x| matches!(x, '-' | ':'))));
        if let Some(cabeza) = celdas(s).filter(|_| lineas.get(i).is_some_and(raya)) {
            suelta(&mut junto, v);
            let fin = (i + 1..lineas.len()).find(|j| celdas(lineas[*j]).is_none()).unwrap_or(lineas.len());
            tabla(std::iter::once((true, cabeza)).chain(lineas[i + 1..fin].iter().filter_map(|l| Some((false, celdas(l)?)))), v);
            i = fin;
            continue;
        }
        junto.push(en_linea(l));
    }
    suelta(&mut junto, v);
}

/// Una línea de Markdown con las marcas de WhatsApp. Lo que va como código no
/// se toca.
fn en_linea(l: &str) -> String {
    let c: Vec<char> = l.chars().collect();
    let busca = |desde: usize, que: &[char]| (desde..(c.len() + 1).saturating_sub(que.len())).find(|j| c[*j..].starts_with(que));
    let junta = |a: usize, b: usize| c[a..b].iter().collect::<String>();
    let mut s = String::with_capacity(l.len());
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '`' => {
                let fin = busca(i + 1, &['`']).map_or(c.len(), |f| f + 1);
                s += &junta(i, fin);
                i = fin;
            }
            '\\' if c.get(i + 1).is_some_and(char::is_ascii_punctuation) => {
                s.push(c[i + 1]);
                i += 2;
            }
            '*' | '_' if c.get(i + 1) == Some(&c[i]) => {
                s.push('*');
                i += 2;
            }
            '~' if c.get(i + 1) == Some(&'~') => {
                s.push('~');
                i += 2;
            }
            // Una sola es cursiva; la viñeta lleva un espacio después.
            '*' if s.trim().is_empty() && c.get(i + 1) == Some(&' ') => {
                s += "-";
                i += 1;
            }
            '*' => {
                s.push('_');
                i += 1;
            }
            // [texto](https://…), y con una ! delante si es una imagen. Se ve
            // siempre a dónde lleva.
            '[' | '!' if c[i] == '[' || c.get(i + 1) == Some(&'[') => {
                let a = i + usize::from(c[i] == '!') + 1;
                let partes = busca(a, &[']', '(']).and_then(|m| Some((m, busca(m + 2, &[')'])?)));
                match partes.map(|(m, f)| (junta(a, m), junta(m + 2, f), f)) {
                    Some((t, u, f)) if matches!(enlace(&u), Hace::Enlace(_)) => {
                        let t = en_linea(t.trim());
                        s += &if t.is_empty() || t == u { u } else { format!("{t}: {u}") };
                        i = f + 1;
                    }
                    _ => {
                        s.push(c[i]);
                        i += 1;
                    }
                }
            }
            // Marcas de los chips de Meta: `{{X}}texto{{/X}}`.
            '{' if c.get(i + 1) == Some(&'{') && busca(i, &['}', '}']).is_some_and(|f| !c[i..f].iter().any(|x| x.is_whitespace())) => {
                i = busca(i, &['}', '}']).unwrap_or(i) + 2;
            }
            x => {
                s.push(x);
                i += 1;
            }
        }
    }
    // Una viñeta de adentro: WhatsApp solo entiende las del borde.
    let borde = s.len() - s.trim_start().len();
    match s[borde..].strip_prefix("- ") {
        Some(x) if borde > 0 => format!("{}• {x}", &s[..borde]),
        _ => s,
    }
}

/// Lo que trae una respuesta fuera de su página.
fn bloques(v: &Value, hondo: usize, partes: &mut Vec<Bloque>, cifradas: &mut Vec<Cifrada>) {
    if hondo > 18 || partes.len() >= BLOQUES {
        return;
    }
    match v {
        Value::Array(a) => a.iter().for_each(|x| bloques(x, hondo + 1, partes, cifradas)),
        Value::Object(o) => {
            let tipo = o.get("__typename").and_then(Value::as_str).unwrap_or("");
            let t = |k: &str| o.get(k).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
            let url = |k: &str| o.get(k).and_then(|x| Some((["url", "url_fallback"].iter().find_map(|k| x[*k].as_str().filter(|u| !u.trim().is_empty()))?, x)));
            let animado = o.get("imagine_type").and_then(Value::as_str) == Some("ANIMATE");
            let texto = |t: &str| Bloque::Texto(recorta(t, 4000));
            if tipo.contains("CodeUX") {
                let b = o.get("code_blocks").and_then(Value::as_array).into_iter().flatten();
                codigo(b.filter_map(|b| Some((b["type"].as_str() == Some("COMMENT"), b["content"].as_str()?))), partes);
                return;
            }
            if let Some((u, x)) = match tipo {
                "GenAIImagePrimitive" => url("full_image").or(url("preview_image")),
                "GenAIImaginePrimitive" => url("media"),
                _ => None,
            } {
                pon_imagen(u, x, animado, partes, cifradas);
                return;
            }
            let suelto = match tipo {
                _ if tipo.contains("Latex") => t("latex_expression").or(o.get("item").and_then(|i| i["latex_expression"].as_str())).map(|x| Bloque::Codigo(vec![(false, recorta(x, 2000))])),
                _ if tipo.contains("StatusPrimitive") => t("title").map(|x| Bloque::Estado(recorta(x, 300), o.get("is_in_progress").and_then(Value::as_bool).unwrap_or(false))),
                _ if tipo.contains("ProductItem") => t("title").map(texto),
                _ if tipo.contains("DividerPrimitive") => Some(Bloque::Raya),
                "GenAITaskPrimitive" => t("title").map(|x| texto(&[&format!("• {x}"), t("subtitle").unwrap_or("")].into_iter().filter(|t| !t.is_empty()).map(|t| t.to_string()).collect::<Vec<_>>().join("\n"))),
                "GenAIImaginePrimitive" => match o.get("status").and_then(|s| s["status"].as_str()) {
                    Some("FAILED") => Some(texto(if animado { "No se pudo crear el video." } else { "No se pudo crear la imagen." })),
                    // Del video primero avisa y después llega su dirección.
                    _ if animado => Some(Bloque::Estado("Creando el video…".into(), true)),
                    Some("GENERATING") => Some(Bloque::Estado("Creando la imagen…".into(), true)),
                    _ => None,
                },
                "GenAIReelPrimitive" => t("reels_url").and_then(|u| aparte(t("reels_title").unwrap_or("Video"), u)),
                "GenAIPostPrimitive" => t("post_url").and_then(|u| aparte(t("title").or(t("post_caption")).unwrap_or("Publicación"), u)),
                _ => None,
            };
            if let Some(x) = suelto {
                partes.push(x);
                return;
            }
            if (tipo.contains("Markdown") || tipo.contains("TextUX") || matches!(tipo, "FOATextPrimitive" | "GenAIMetadataTextPrimitive"))
                && let Some(t) = t("text")
            {
                markdown(t, partes);
                return;
            }
            if tipo.contains("Table")
                && let Some(filas) = o.get("rows").and_then(Value::as_array)
            {
                tabla(filas.iter().map(|f| (f["is_header"].as_bool().unwrap_or(false), f["cells"].as_array().into_iter().flatten().filter_map(Value::as_str).collect())), partes);
                return;
            }
            for k in ["sections", "view_model", "primitive", "primitives", "children", "footer_sections"] {
                if let Some(x) = o.get(k) {
                    bloques(x, hondo + 1, partes, cifradas);
                }
            }
        }
        _ => {}
    }
}

fn texto_de_html(h: &str) -> String {
    let mut t = String::new();
    let mut resto = h;
    while let Some(i) = resto.find('<') {
        t.push_str(&resto[..i]);
        resto = &resto[i..];
        if let Some(r) = resto.strip_prefix("<!--") {
            resto = r.find("-->").map(|f| &r[f + 3..]).unwrap_or("");
            continue;
        }
        let nombre: String = resto[1..].trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
        let Some(f) = resto.find('>') else {
            resto = "";
            break;
        };
        let abre = !resto.starts_with("</");
        resto = &resto[f + 1..];
        if abre && matches!(nombre.as_str(), "script" | "style" | "svg" | "template" | "noscript") {
            let fin = format!("</{nombre}");
            // Buscar sin mirar mayúsculas y sin partir letras.
            let j = resto.as_bytes().windows(fin.len()).position(|w| w.eq_ignore_ascii_case(fin.as_bytes()));
            resto = j.map(|j| &resto[j..]).unwrap_or("");
        } else if !matches!(nombre.as_str(), "b" | "i" | "em" | "strong" | "span" | "a" | "u" | "small" | "code" | "sub" | "sup") {
            t.push('\n');
        }
    }
    t.push_str(resto);
    for (a, b) in [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")] {
        t = t.replace(a, b);
    }
    t.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod pruebas {
    use super::super::{Decodificado, decodifica};
    use super::*;

    fn como(m: &wa::Message) -> Contenido {
        match decodifica(m) {
            Decodificado::Contenido(c) => *c,
            otro => panic!("se esperaba contenido y llegó {otro:?}"),
        }
    }
    fn botones(c: &Contenido) -> &Botonera {
        match &c.extra {
            Extra::Botones(b) => b,
            otro => panic!("se esperaban botones y llegó {otro:?}"),
        }
    }
    /// Una tarjeta con botones nativos: (nombre, JSON).
    fn nativa(texto: &str, v: &[(&str, &str)]) -> wa::message::InteractiveMessage {
        use wa::message::interactive_message::{Body, InteractiveMessage as Que, NativeFlowMessage, native_flow_message::NativeFlowButton};
        let mut n = NativeFlowMessage::default();
        for (nombre, datos) in v {
            let mut b = NativeFlowButton::default();
            b.name = Some((*nombre).into());
            b.button_params_json = Some((*datos).into());
            n.buttons.push(b);
        }
        let mut t = Body::default();
        t.text = Some(texto.into());
        let mut x = wa::message::InteractiveMessage::default();
        x.body = MessageField::some(t);
        x.interactive_message = Some(Que::NativeFlowMessage(Box::new(n)));
        x
    }

    #[test]
    fn botones_nativos_y_enlaces_sospechosos() {
        let mut m = wa::Message::default();
        m.interactive_message = MessageField::some(nativa(
            "¿Confirmas?",
            &[
                ("quick_reply", r#"{"display_text":"Sí","id":"si"}"#),
                ("cta_url", r#"{"display_text":"Ver","url":"https://ejemplo.com/x"}"#),
                ("cta_url", r#"{"display_text":"Mal","url":"file:///etc/passwd"}"#),
                ("cta_url", r#"{"display_text":"Peor","url":"javascript:alert(1)"}"#),
                ("cta_copy", r#"{"display_text":"Código","copy_code":"A1B2"}"#),
                ("cta_call", r#"{"display_text":"Llamar","phone_number":"+57 300"}"#),
                ("single_select", r#"{"title":"Horas","sections":[{"title":"Hoy","rows":[{"id":"h1","title":"3 p. m.","description":"queda uno"}]}]}"#),
                ("review_and_pay", "esto no es json"),
            ],
        ));
        // Los bots lo envuelven así, y no por eso es de una sola vista.
        let mut f = wa::message::FutureProofMessage::default();
        f.message = MessageField::some(m);
        let mut m = wa::Message::default();
        m.view_once_message = MessageField::some(f);
        let c = como(&m);
        assert_eq!((c.tipo, c.texto.as_str()), (Tipo::Interactivo, "¿Confirmas?"));
        let h: Vec<Hace> = botones(&c).hojas[0].botones.iter().map(|b| b.hace.clone()).collect();
        assert_eq!(h[..6], [Hace::Responde("si".into()), Hace::Enlace("https://ejemplo.com/x".into()), Hace::Telefono, Hace::Telefono, Hace::Copia("A1B2".into()), Hace::Copia("+57300".into())]);
        assert!(matches!(&h[6], Hace::Lista(s) if s[0].filas[0].id == "h1" && s[0].filas[0].nota == "queda uno"));
        assert_eq!((h[7].clone(), h.len()), (Hace::Telefono, 8));
    }

    #[test]
    fn listas_plantillas_y_carruseles() {
        use wa::message::list_message::{Row, Section};
        let mut f = Row::default();
        (f.row_id, f.title) = (Some("r1".into()), Some("Pizza".into()));
        let mut s = Section::default();
        s.rows.push(f);
        let mut l = wa::message::ListMessage::default();
        (l.title, l.description, l.button_text) = (Some("Menú".into()), Some("Elige algo".into()), Some("Ver".into()));
        l.sections.push(s);
        let mut m = wa::Message::default();
        m.list_message = MessageField::some(l);
        let c = como(&m);
        let b = botones(&c);
        assert_eq!((c.texto.as_str(), b.clase, b.hojas[0].titulo.as_str(), b.hojas[0].botones[0].texto.as_str()), ("Elige algo", Clase::Lista, "Menú", "Ver"));

        use wa::hydrated_template_button::{HydratedButton, HydratedQuickReplyButton};
        let mut q = HydratedQuickReplyButton::default();
        (q.display_text, q.id) = (Some("Vale".into()), Some("ok".into()));
        let mut b = wa::HydratedTemplateButton::default();
        b.hydrated_button = Some(HydratedButton::QuickReplyButton(Box::new(q)));
        let mut t = wa::message::template_message::HydratedFourRowTemplate::default();
        t.hydrated_content_text = Some("Tu pedido salió".into());
        t.hydrated_buttons.push(b);
        let mut p = wa::message::TemplateMessage::default();
        p.hydrated_template = MessageField::some(t);
        let mut m = wa::Message::default();
        m.template_message = MessageField::some(p);
        let c = como(&m);
        assert_eq!((botones(&c).clase, botones(&c).hojas[0].botones[0].hace.clone()), (Clase::Plantilla, Hace::Responde("ok".into())));

        use wa::message::interactive_message::{CarouselMessage, InteractiveMessage as Que};
        let mut k = CarouselMessage::default();
        k.cards = vec![nativa("Una", &[("quick_reply", r#"{"display_text":"Quiero","id":"a"}"#)]), nativa("Otra", &[])];
        let mut x = nativa("Mira", &[]);
        x.interactive_message = Some(Que::CarouselMessage(Box::new(k)));
        let mut m = wa::Message::default();
        m.interactive_message = MessageField::some(x);
        let c = como(&m);
        let b = botones(&c);
        assert_eq!((c.texto.as_str(), b.hojas.len(), b.hojas[1].texto.as_str()), ("Mira", 2, "Otra"));
    }

    #[test]
    fn lo_que_se_contesta_se_lee_como_texto() {
        let f = Renglon { id: "r1".into(), titulo: "Pizza".into(), nota: "grande".into() };
        for m in [
            contesta(Clase::Botones, "si", "Pizza", 0, None),
            contesta(Clase::Plantilla, "si", "Pizza", 1, None),
            contesta(Clase::Nativo, "si", "Pizza", 1, Some(2)),
            contesta_lista(Clase::Lista, &f),
            contesta_lista(Clase::Nativo, &f),
        ] {
            let c = como(&m);
            assert_eq!((c.tipo, c.texto.as_str()), (Tipo::Texto, "Pizza"));
        }
        let m = contesta(Clase::Nativo, "si", "Sí", 1, Some(2));
        let r = m.template_button_reply_message.as_option().unwrap();
        assert_eq!((r.selected_id.as_deref(), r.selected_index, r.selected_carousel_card_index), (Some("si"), Some(1), Some(2)));
        let m = contesta_lista(Clase::Lista, &f);
        let r = m.list_response_message.as_option().unwrap();
        assert_eq!(r.single_select_reply.as_option().unwrap().selected_row_id.as_deref(), Some("r1"));
    }

    #[test]
    fn una_encuesta_guarda_su_secreto_aparte() {
        use wa::message::poll_creation_message::Option as Op;
        let mut p = wa::message::PollCreationMessage::default();
        p.name = Some("¿Cuándo?".into());
        p.selectable_options_count = Some(1);
        for t in ["Sábado ", "Domingo"] {
            let mut o = Op::default();
            o.option_name = Some(t.into());
            p.options.push(o);
        }
        let mut x = wa::MessageContextInfo::default();
        x.message_secret = Some(vec![9; 32]);
        let mut m = wa::Message::default();
        m.poll_creation_message_v3 = MessageField::some(p);
        m.message_context_info = MessageField::some(x);
        let c = como(&m);
        assert_eq!((c.texto.as_str(), c.reserva.len()), ("¿Cuándo?\n○ Sábado\n○ Domingo", 32));
        // El nombre exacto, con su espacio: de ahí sale la huella del voto.
        assert!(matches!(&c.extra, Extra::Encuesta(e) if e.opciones[0] == "Sábado " && e.hasta == 1));
    }

    #[test]
    fn personas_y_lugares() {
        let k = tarjeta(None, "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ana\\, la de\r\n  siempre\r\nitem1.TEL;type=CELL;waid=573001112233:+57 300 111 2233\r\nTEL:601 555\r\nEND:VCARD");
        assert_eq!(k.nombre, "Ana, la de siempre");
        assert_eq!(k.telefonos, [Telefono { visto: "+57 300 111 2233".into(), whatsapp: "573001112233".into() }, Telefono { visto: "601 555".into(), whatsapp: String::new() }]);

        let mut l = wa::message::LocationMessage::default();
        (l.degrees_latitude, l.degrees_longitude, l.name) = (Some(4.6), Some(-74.08), Some("Monserrate".into()));
        let mut m = wa::Message::default();
        m.location_message = MessageField::some(l.clone());
        let c = como(&m);
        assert_eq!(c.texto, "Monserrate\n4.600000, -74.080000");
        assert!(matches!(&c.extra, Extra::Lugar(l) if l.enlace().contains("mlat=4.600000&mlon=-74.080000")));
        l.degrees_latitude = Some(f64::NAN);
        m.location_message = MessageField::some(l);
        assert_eq!(como(&m).extra, Extra::Nada, "un punto imposible no lleva a ningún mapa");
    }

    fn rica(datos: &str) -> Contenido {
        let mut u = wa::AIRichResponseUnifiedResponse::default();
        u.data = Some(datos.as_bytes().to_vec());
        let mut r = wa::AIRichResponseMessage::default();
        r.unified_response = MessageField::some(u);
        let mut m = wa::Message::default();
        m.rich_response_message = MessageField::some(r);
        como(&m)
    }

    #[test]
    fn html_rich_se_guarda_aparte_y_se_lee_sin_abrirlo() {
        let h = "<html><head><title>Menú</title><style>p{color:red}</style></head><body><p>Hola <b>Leo</b> &amp; cía</p><SCRIPT>robar()</SCRIPT></body></html>";
        for d in [h.to_owned(), serde_json::json!({"sections":[{"view_model":{"primitive":{"__typename":"GenAIHTMLPrimitive","html":h}}}]}).to_string()] {
            let c = rica(&d);
            let r = Rico { bloques: vec![Bloque::Texto("Menú\nHola Leo & cía".into())], pagina: Some("Menú".into()) };
            assert_eq!((c.texto.as_str(), &c.extra), ("Menú\nHola Leo & cía", &Extra::Rico(r)));
            assert_eq!(c.reserva, h.as_bytes());
        }
        let c = rica(r#"{"sections":[{"view_model":{"primitive":{"__typename":"GenAIMarkdownTextUXPrimitive","text":"*Hola*"}}},{"view_model":{"primitive":{"__typename":"GenATableUXPrimitive","rows":[{"cells":["a","b"]}]}}}]}"#);
        assert_eq!(c.texto, "_Hola_\na | b");
        assert_eq!(rica("¿?").texto, "Mensaje HTML Rich");
    }

    /// Como manda idkbot sus juegos: en el chat se ve el estado, y la página
    /// va en una hoja aparte.
    fn juego(titulo: &str, sigue: bool, html: &str) -> String {
        let vista = |p: Value| serde_json::json!({"__typename":"GenAIUnifiedResponseSection","view_model":{"__typename":"GenAISingleLayoutViewModel","primitive":p}});
        let hoja = vista(serde_json::json!({"__typename":"GenAIaeacdsnwHtmlPrimitive","payload":html,"trusted_sources":["example.com"],"url":"https://whatsapp.com"}));
        serde_json::json!({
            "response_id": "x",
            "sections": [vista(serde_json::json!({"__typename":"GenAIBotProgressStatusPrimitive","is_in_progress":sigue,"title":titulo}))],
            "embedded_screens": [{"title":"IDKBOT","content":[{"__typename":"FOAIDNixelButtonSheets","tabs":[{"id":"tab_0","tab_header":"Ajedrez","sections":[hoja]}]}]}],
        })
        .to_string()
    }

    #[test]
    fn un_juego_en_hoja_y_sus_ediciones() {
        // Uno grande, que no empieza como una página.
        let h = format!("algo <canvas></canvas><script>/*{}*/</script>", "\"".repeat(1_700_000));
        let c = rica(&juego("Cargando · 0 %", true, &h));
        assert_eq!(c.extra, Extra::Rico(Rico { bloques: vec![Bloque::Estado("Cargando · 0 %".into(), true)], pagina: Some("Ajedrez".into()) }));
        assert_eq!((c.texto.as_str(), c.reserva.len()), ("Cargando · 0 %", h.len()));

        // La edición, envuelta como la manda cada modo de idkbot.
        let mut u = wa::AIRichResponseUnifiedResponse::default();
        u.data = Some(juego("Listo · 100 %", false, "<p>ya</p><b></b>").into_bytes());
        let mut r = wa::AIRichResponseMessage::default();
        r.unified_response = MessageField::some(u);
        let mut nuevo = wa::Message::default();
        nuevo.rich_response_message = MessageField::some(r);
        let envuelve = |m: wa::Message| {
            let mut f = wa::message::FutureProofMessage::default();
            f.message = MessageField::some(m);
            f
        };
        let edita = |nuevo: wa::Message| {
            let mut k = wa::MessageKey::default();
            k.id = Some("A".into());
            let mut p = wa::message::ProtocolMessage::default();
            (p.key, p.r#type) = (MessageField::some(k), Some(wa::message::protocol_message::Type::MESSAGE_EDIT));
            p.edited_message = MessageField::some(nuevo);
            let mut m = wa::Message::default();
            m.protocol_message = MessageField::some(p);
            m
        };
        let mut del_bot = wa::Message::default();
        del_bot.bot_forwarded_message = MessageField::some(envuelve(nuevo.clone()));
        let mut a = wa::Message::default();
        a.bot_forwarded_message = MessageField::some(envuelve(edita(del_bot)));
        let mut b = wa::Message::default();
        b.edited_message = MessageField::some(envuelve(edita(nuevo)));
        for m in [a, b] {
            let Decodificado::Rehace { id, contenido } = decodifica(&m) else { panic!("se perdió la edición") };
            assert_eq!((id.as_str(), contenido.texto.as_str()), ("A", "Listo · 100 %"));
            assert_eq!(contenido.reserva, b"<p>ya</p><b></b>");
        }
    }

    #[test]
    fn las_imagenes_de_meta_ai_se_pueden_bajar() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let url = |n: &str| format!("https://mmg.whatsapp.net/v/t62.7118-24/{n}_n.enc?ccb=11-4&oh=01_x");
        let llave = |n: &str, k: u8| {
            let mut b = wa::BotMediaMetadata::default();
            (b.media_key, b.file_sha256, b.file_enc_sha256) = (Some(STANDARD.encode([k; 32])), Some(STANDARD.encode([k + 1; 32])), Some(STANDARD.encode([k + 2; 32])));
            b.direct_path = Some(format!("/v/t62.7118-24/{n}_n.enc?ccb=11-4&oh=otra"));
            let mut l = Llaves::default();
            l.high_res_media = MessageField::some(b);
            l
        };
        let mensaje = |fotos: &[&str]| {
            let v: Vec<Value> = fotos.iter().map(|n| serde_json::json!({"view_model":{"primitive":{"__typename":"GenAIImaginePrimitive","media":{"url":url(n),"width":1024,"height":768},"status":{"status":"READY"}}}})).collect();
            let mut u = wa::AIRichResponseUnifiedResponse::default();
            u.data = Some(serde_json::json!({ "sections": v }).to_string().into_bytes());
            let mut x = wa::AIRichResponseMessage::default();
            x.unified_response = MessageField::some(u);
            let mut m = wa::Message::default();
            m.rich_response_message = MessageField::some(x);
            m
        };
        let con = |m: &mut wa::Message, l: Vec<Llaves>| {
            let mut u = wa::BotUnifiedResponseMutation::default();
            u.media_details_metadata_list = l;
            m.message_context_info.get_or_insert_default().bot_metadata.get_or_insert_default().unified_response_mutation = MessageField::some(u);
        };
        // Cada una con la suya, aunque lleguen en otro orden.
        let mut m = mensaje(&["1", "2"]);
        con(&mut m, vec![llave("2", 20), llave("1", 10)]);
        let baja = |c: &Contenido, n: usize| {
            let m: wa::Message = whatsapp_rust::waproto::codec::message_decode(&ficha::foto_de(&c.reserva, n).unwrap()[..]).unwrap();
            m.image_message.as_option().unwrap().clone()
        };
        let revisa = |c: &Contenido| {
            let h = c.extra.hojas();
            assert_eq!((h.len(), h[0].ancho, h[0].alto, h[0].clave.as_str()), (2, 1024, 768, "0b".repeat(32).as_str()));
            assert_eq!((baja(c, 0).media_key, baja(c, 1).media_key), (Some(vec![10; 32]), Some(vec![20; 32])));
            assert!(baja(c, 0).direct_path.unwrap().starts_with("/v/t62.7118-24/1_n.enc?"));
            assert_eq!(c.texto, "Imagen\nImagen", "el enlace cifrado no se enseña");
        };
        let Decodificado::Contenido(c) = decodifica(&m) else { panic!() };
        revisa(&c);
        // Mientras la hace la va editando, y las llaves pueden venir por fuera.
        let mut k = wa::MessageKey::default();
        k.id = Some("A".into());
        let mut p = wa::message::ProtocolMessage::default();
        (p.key, p.r#type, p.edited_message) = (MessageField::some(k), Some(wa::message::protocol_message::Type::MESSAGE_EDIT), MessageField::some(mensaje(&["1", "2"])));
        let mut e = wa::Message::default();
        e.protocol_message = MessageField::some(p);
        con(&mut e, vec![llave("1", 10), llave("2", 20)]);
        let Decodificado::Rehace { contenido, .. } = decodifica(&e) else { panic!() };
        revisa(&contenido);
        // También escrita en hexadecimal y sin la huella de la foto abierta.
        let mut l = llave("1", 10);
        let k = l.high_res_media.as_option_mut().unwrap();
        (k.media_key, k.file_sha256) = (Some("0a".repeat(32)), None);
        let mut m = mensaje(&["1"]);
        con(&mut m, vec![l]);
        let Decodificado::Contenido(c) = decodifica(&m) else { panic!() };
        assert_eq!((baja(&c, 0).media_key, c.extra.hojas()[0].clave.as_str()), (Some(vec![10; 32]), "0c".repeat(32).as_str()));
        // Las de Meta AI vienen sin llave: se piden a su dirección.
        let Decodificado::Contenido(c) = decodifica(&mensaje(&["1"])) else { panic!() };
        let (i, h) = (baja(&c, 0), c.extra.hojas()[0]);
        assert_eq!((i.media_key, i.url, h.clave.len(), h.ancho, c.texto.as_str()), (None, Some(url("1")), 64, 1024, "Imagen"));
        // Si vino una llave que no sirve, no hay botón a algo que no se abre.
        let mut m = mensaje(&["1"]);
        let mut l = llave("1", 10);
        l.high_res_media.as_option_mut().unwrap().media_key = Some("corta".into());
        con(&mut m, vec![l]);
        let Decodificado::Contenido(c) = decodifica(&m) else { panic!() };
        assert_eq!((c.texto.as_str(), c.reserva.len(), c.extra.hojas().len()), ("_Imagen: se ve en tu teléfono_", 0, 0));
        // Una de Internet se abre como siempre.
        assert!(!va_cifrada("https://ejemplo.com/a.enc") && !va_cifrada("https://malwhatsapp.net/a.enc") && !va_cifrada("https://mmg.whatsapp.net/a.jpg"));
        let p = |x: &str| rica(&format!(r#"{{"sections":[{{"view_model":{{"primitive":{x}}}}}]}}"#)).texto;
        assert_eq!(p(r#"{"__typename":"GenAIImagePrimitive","full_image":{"url":"https://ejemplo.com/a.jpg"}}"#), "Imagen\nhttps://ejemplo.com/a.jpg");
        assert_eq!(p(r#"{"__typename":"GenAIImaginePrimitive","media":null,"status":{"status":"GENERATING"}}"#), "Creando la imagen…");
        // Los videos: primero sin dirección, después para bajarlos como video.
        let v = |u: &str, mime: &str| rica(&format!(r#"{{"sections":[{{"view_model":{{"primitive":{{"__typename":"GenAIImaginePrimitive","imagine_type":"ANIMATE","media":{{"url":"{u}","mime_type":"{mime}","width":720,"height":1280}},"status":{{"status":"READY"}}}}}}}}]}}"#));
        assert_eq!(v("", "video/mp4").texto, "Creando el video…");
        for mime in ["video/mp4", ""] {
            let c = v(&url("9"), mime);
            let h = c.extra.hojas()[0];
            assert_eq!((c.texto.as_str(), h.video, h.ancho, h.alto), ("Video", true, 720, 1280));
            let m: wa::Message = whatsapp_rust::waproto::codec::message_decode(&ficha::foto_de(&c.reserva, 0).unwrap()[..]).unwrap();
            assert!(m.image_message.is_unset());
            let x = m.video_message.as_option().unwrap();
            assert_eq!((x.url.clone(), x.mimetype.as_deref(), x.media_key.is_none()), (Some(url("9")), Some("video/mp4"), true));
        }
    }

    #[test]
    fn respuestas_de_ia_en_texto() {
let mut v = vec![];
        markdown("## Hola **tú**\nusa `a**b`, *así* y ~~no~~\n{{X}}Uno{{/X}} y {{ dos }} \\*tres\\*\n- a\n  - b\n[Canal](https://ejemplo.com/c) [malo](javascript:x)\n---\n```rs\n# no **toca**\n```\n| a | **b** |\n|---|:-:|\n| 1 | 2 |\nfin", &mut v);
        let t = |t: &str| Bloque::Texto(t.into());
        assert_eq!(
            v,
            [
                Bloque::Titulo(2, "Hola tú".into()),
                t("usa `a**b`, _así_ y ~no~\nUno y {{ dos }} *tres*\n- a\n  • b\nCanal: https://ejemplo.com/c [malo](javascript:x)"),
                Bloque::Raya,
                Bloque::Codigo(vec![(false, "# no **toca**".into())]),
                Bloque::Tabla(vec![(true, vec!["a".into(), "*b*".into()]), (false, vec!["1".into(), "2".into()])]),
                t("fin"),
            ]
        );
        let p = |x: &str| rica(&format!(r#"{{"sections":[{{"view_model":{{"primitive":{x}}}}}]}}"#)).texto;
        assert_eq!(p(r#"{"__typename":"GenAICodeUXPrimitive","code_blocks":[{"content":"let a"},{"content":" = 1;\n"}]}"#), "```let a = 1;```");
        assert_eq!(p(r#"{"__typename":"GenAITaskPrimitive","title":"Pan","subtitle":"Hoy"}"#), "• Pan\nHoy");
        assert_eq!(p(r#"{"__typename":"GenAIPostPrimitive","title":"Foto","post_url":"https://ejemplo.com/p"}"#), "Foto\nhttps://ejemplo.com/p");
        assert_eq!(p(r#"{"__typename":"GenAIImaginePrimitive","media":{"url":"file:///etc/passwd"}}"#), "Mensaje HTML Rich", "un enlace raro no se enseña");
    }
}
