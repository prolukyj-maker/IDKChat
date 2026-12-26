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
/// Una página más grande no se guarda.
const TOPE_HTML: usize = 1024 * 1024;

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
        rico(&mut c, x);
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

fn rico(c: &mut Contenido, x: &wa::AIRichResponseMessage) {
    c.tipo = Tipo::Interactivo;
    for d in [&x.unified_response, &x.original_recipient_metadata] {
        let Some(d) = d.as_option().and_then(|d| d.data.as_deref()).filter(|d| !d.is_empty() && d.len() <= 2 * TOPE_HTML) else { continue };
        let crudo = String::from_utf8_lossy(d);
        let v = serde_json::from_str::<Value>(&crudo).ok();
        let html = if parece_html(&crudo) { Some(crudo.trim().to_owned()) } else { v.as_ref().and_then(|v| busca_html(v, 0)) };
        if let Some(h) = html.filter(|h| h.len() <= TOPE_HTML) {
            c.texto = recorta(&texto_de_html(&h), 700);
            c.extra = Extra::Html;
            c.reserva = h.into_bytes();
            break;
        }
        if let Some(v) = v {
            let mut partes = vec![];
            nativo_a_texto(&v, 0, &mut partes);
            if !partes.is_empty() {
                c.texto = recorta(&partes.join("\n"), 4000);
                break;
            }
        }
    }
    if c.texto.is_empty() {
        // Las partes sueltas, que traen lo mismo en versiones viejas.
        let mut partes = vec![];
        for s in x.submessages.iter().take(60) {
            if let Some(t) = s.message_text.as_deref().filter(|t| !t.trim().is_empty()) {
                partes.push(t.trim().to_owned());
            }
            if let Some(k) = s.code_metadata.as_option() {
                partes.push(format!("```{}```", k.code_blocks.iter().filter_map(|b| b.code_content.as_deref()).collect::<String>()));
            }
            if let Some(l) = s.latex_metadata.as_option() {
                partes.extend(l.text.clone().filter(|t| !t.trim().is_empty()));
            }
            let fotos = s.grid_image_metadata.as_option().map(|g| &g.image_urls[..]).unwrap_or_default().iter().chain(s.image_metadata.as_option().and_then(|i| i.image_url.as_option()));
            for u in fotos.filter_map(|i| i.image_high_res_url.as_deref().or(i.image_preview_url.as_deref())).filter(|u| matches!(enlace(u), Hace::Enlace(_))).take(8) {
                partes.push(format!("Imagen: {u}"));
            }
            if let Some(t) = s.table_metadata.as_option() {
                partes.extend(t.rows.iter().map(|f| f.items.join(" | ")));
            }
        }
        c.texto = recorta(&partes.join("\n"), 4000);
    }
    if c.texto.is_empty() {
        c.texto = "Mensaje HTML Rich".into();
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

fn busca_html(v: &Value, hondo: usize) -> Option<String> {
    if hondo > 24 {
        return None;
    }
    match v {
        Value::String(t) if parece_html(t) => Some(t.clone()),
        Value::Array(a) => a.iter().find_map(|x| busca_html(x, hondo + 1)),
        Value::Object(o) => {
            const ANTES: [&str; 7] = ["html", "html_content", "htmlContent", "markup", "content", "body", "data"];
            ANTES.iter().filter_map(|k| o.get(*k)).chain(o.iter().filter(|x| !ANTES.contains(&x.0.as_str())).map(|x| x.1)).find_map(|x| busca_html(x, hondo + 1))
        }
        _ => None,
    }
}

/// De Markdown a las marcas de WhatsApp, sin tocar lo que va como código.
fn de_markdown(t: &str) -> String {
    let mut codigo = false;
    let mut v = vec![];
    for l in t.trim().lines() {
        if l.trim_start().starts_with("```") {
            codigo = !codigo;
        }
        if codigo || l.contains('`') {
            v.push(l.to_owned());
            continue;
        }
        let l = l.replace("**", "*").replace("~~", "~");
        let titulo = l.trim_start_matches('#');
        v.push(match titulo.strip_prefix(' ') {
            Some(x) if titulo.len() < l.len() => format!("*{}*", x.replace('*', "").trim()),
            _ => l,
        });
    }
    // Marcas de los chips de Meta: `{{X}}texto{{/X}}`.
    let mut s = String::new();
    let junto = v.join("\n");
    let mut resto = junto.as_str();
    while let Some(i) = resto.find("{{") {
        let Some(f) = resto[i..].find("}}").filter(|f| !resto[i + 2..i + f].contains(char::is_whitespace)) else { break };
        s.push_str(&resto[..i]);
        resto = &resto[i + f + 2..];
    }
    s + resto
}

/// Los textos y tablas de una respuesta que no trae HTML.
fn nativo_a_texto(v: &Value, hondo: usize, partes: &mut Vec<String>) {
    if hondo > 18 || partes.len() >= 60 {
        return;
    }
    match v {
        Value::Array(a) => a.iter().for_each(|x| nativo_a_texto(x, hondo + 1, partes)),
        Value::Object(o) => {
            let tipo = o.get("__typename").and_then(Value::as_str).unwrap_or("");
            let t = |k: &str| o.get(k).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
            let url = |k: &str| o.get(k).and_then(|x| x["url"].as_str().or(x["url_fallback"].as_str())).filter(|u| matches!(enlace(u), Hace::Enlace(_)));
            if tipo.contains("CodeUX") {
                let c: String = o.get("code_blocks").and_then(Value::as_array).into_iter().flatten().filter_map(|b| b["content"].as_str()).collect();
                if !c.trim().is_empty() {
                    partes.push(format!("```{}```", c.trim_end()));
                }
                return;
            }
            // Las fotos están en un sitio cualquiera: se deja el enlace, y solo
            // se visita si la persona lo toca.
            let suelto = match tipo {
                _ if tipo.contains("Latex") => t("latex_expression").or(o.get("item").and_then(|i| i["latex_expression"].as_str())).map(|x| format!("```{x}```")),
                _ if tipo.contains("StatusPrimitive") || tipo.contains("ProductItem") => t("title").map(str::to_owned),
                "FOATextPrimitive" | "GenAIMetadataTextPrimitive" => t("text").map(de_markdown),
                "GenAITaskPrimitive" => t("title").map(|x| [&format!("• {x}"), t("subtitle").unwrap_or("")].into_iter().filter(|t| !t.is_empty()).map(|t| t.to_string()).collect::<Vec<_>>().join("\n")),
                "GenAIImagePrimitive" => url("full_image").or(url("preview_image")).map(|u| format!("Imagen: {u}")),
                "GenAIImaginePrimitive" => url("media").map(|u| format!("Imagen: {u}")),
                "GenAIReelPrimitive" => t("reels_url").map(|u| [t("reels_title").unwrap_or("Video"), u].join("\n")),
                "GenAIPostPrimitive" => t("post_url").map(|u| [t("title").or(t("post_caption")).unwrap_or("Publicación"), u].join("\n")),
                _ => None,
            };
            if let Some(x) = suelto {
                partes.push(x);
                return;
            }
            if (tipo.contains("Markdown") || tipo.contains("TextUX"))
                && let Some(t) = o.get("text").and_then(Value::as_str).filter(|t| !t.trim().is_empty())
            {
                partes.push(de_markdown(t));
                return;
            }
            if tipo.contains("Table")
                && let Some(filas) = o.get("rows").and_then(Value::as_array)
            {
                for f in filas.iter().take(40) {
                    let f: Vec<&str> = f["cells"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                    if !f.is_empty() {
                        partes.push(f.join(" | "));
                    }
                }
                return;
            }
            for k in ["sections", "view_model", "primitive", "primitives", "children", "footer_sections"] {
                if let Some(x) = o.get(k) {
                    nativo_a_texto(x, hondo + 1, partes);
                }
            }
        }
        _ => {}
    }
}

/// Lo que se leería en la página, sin abrirla.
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
            assert_eq!((c.texto.as_str(), &c.extra), ("Menú\nHola Leo & cía", &Extra::Html));
            assert_eq!(c.reserva, h.as_bytes());
        }
        let c = rica(r#"{"sections":[{"view_model":{"primitive":{"__typename":"GenAIMarkdownTextUXPrimitive","text":"*Hola*"}}},{"view_model":{"primitive":{"__typename":"GenATableUXPrimitive","rows":[{"cells":["a","b"]}]}}}]}"#);
        assert_eq!((c.texto.as_str(), c.extra), ("*Hola*\na | b", Extra::Nada));
        assert_eq!(rica("¿?").texto, "Mensaje HTML Rich");
    }

    #[test]
    fn respuestas_de_ia_en_texto() {
        assert_eq!(de_markdown("## Hola **tú**\nusa `a**b`\n{{X}}Uno{{/X}} y {{ dos }}\n```\n# no **toca**\n```"), "*Hola tú*\nusa `a**b`\nUno y {{ dos }}\n```\n# no **toca**\n```");
        let p = |x: &str| rica(&format!(r#"{{"sections":[{{"view_model":{{"primitive":{x}}}}}]}}"#)).texto;
        assert_eq!(p(r#"{"__typename":"GenAICodeUXPrimitive","code_blocks":[{"content":"let a"},{"content":" = 1;\n"}]}"#), "```let a = 1;```");
        assert_eq!(p(r#"{"__typename":"GenAITaskPrimitive","title":"Pan","subtitle":"Hoy"}"#), "• Pan\nHoy");
        assert_eq!(p(r#"{"__typename":"GenAIPostPrimitive","title":"Foto","post_url":"https://ejemplo.com/p"}"#), "Foto\nhttps://ejemplo.com/p");
        assert_eq!(p(r#"{"__typename":"GenAIImaginePrimitive","media":{"url":"file:///etc/passwd"}}"#), "Mensaje HTML Rich", "un enlace raro no se enseña");
    }
}
