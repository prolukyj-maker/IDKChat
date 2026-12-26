//! El dibujo de lo que no es solo texto: botones, listas, carruseles,
//! cobros, encuestas, lugares, personas, páginas y lo de una sola vista.
//!
//! Como el resto del globo, se mide una vez y luego solo se pinta.

use crate::burbuja::{Accion, Contexto, dia_y_hora, pinta_foto};
use crate::imagenes::Fuente;
use crate::tema;
use eframe::egui::{self, Align2, Color32, Galley, Painter, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, text::LayoutJob, vec2};
use idkchat_motor::especial::{Boton, Botonera, Dato, Encuesta, Extra, Hace, Hoja, UnaVez};
use idkchat_motor::{Mensaje, Tipo};
use std::sync::Arc;

/// El número y su moneda, sobre el mismo renglón.
struct Monto {
    numero: Arc<Galley>,
    moneda: Arc<Galley>,
    tam: Vec2,
}
impl Monto {
    fn nuevo(ui: &Ui, numero: &str, moneda: &str, t: f32) -> Self {
        let numero = letras(ui, numero, tema::titulo(t), f32::INFINITY, 1);
        let moneda = letras(ui, moneda, tema::fuerte(t * 0.42), f32::INFINITY, 1);
        let w = numero.size().x + if moneda.size().x > 0.0 { moneda.size().x + t * 0.18 } else { 0.0 };
        Monto { tam: vec2(w, numero.size().y), numero, moneda }
    }
    fn pinta(&self, p: &Painter, c: egui::Pos2, color: Color32) {
        let base = |g: &Galley| g.rows.first().and_then(|r| r.glyphs.first()).map_or(0.0, |x| x.pos.y);
        let r = Rect::from_center_size(c, self.tam);
        p.galley(r.min, self.numero.clone(), color);
        p.galley(pos2(r.right() - self.moneda.size().x, r.top() + base(&self.numero) - base(&self.moneda)), self.moneda.clone(), color);
    }
}

const ANCHO: f32 = 290.0;
const ENTRE: f32 = 6.0;

enum Que {
    Texto(Arc<Galley>, bool),
    /// Lo que dice, una nota debajo y lo que hace. Sin acción, va apagado.
    Boton(Arc<Galley>, Option<Arc<Galley>>, Option<Accion>),
    /// Una opción de encuesta: texto, cuántos la eligieron, qué parte y si es mía.
    Opcion { texto: Arc<Galley>, cuenta: Arc<Galley>, parte: f32, mia: bool, varias: bool, accion: Option<Accion>, quienes: String },
    /// La foto de esa hoja, y qué tan ancha va.
    Foto(usize, f32),
    /// Un renglón de un recibo: lo que es y lo que vale.
    Dato(Arc<Galley>, Arc<Galley>),
    /// Un cobro o un comprobante, como un tiquete: qué es, cuánto y, en el
    /// talón, para quién.
    Tiquete { que: Arc<Galley>, sello: Option<Arc<Galley>>, monto: Monto, talon: Option<Arc<Galley>> },
    /// La vista de un enlace: título y demás, junto a la miniatura.
    Vista { textos: Vec<(Arc<Galley>, bool)>, foto: bool, accion: Option<Accion> },
    Mapa,
    /// En qué hoja va un carrusel, y cuántas hay.
    Pasa(usize, usize),
}

/// Una columna de cosas, con su sitio desde la esquina.
#[derive(Default)]
pub struct Columna {
    trozos: Vec<(Rect, Que)>,
    pub tam: Vec2,
    /// Por cuánto se multiplica la letra.
    k: f32,
}
impl Columna {
    fn con(ancho: f32, k: f32) -> Self {
        Columna { trozos: vec![], tam: vec2(ancho, 0.0), k }
    }
    fn pon(&mut self, alto: f32, q: Que) {
        let y = if self.trozos.is_empty() { 0.0 } else { self.tam.y + ENTRE };
        self.trozos.push((Rect::from_min_size(pos2(0.0, y), vec2(self.tam.x, alto)), q));
        self.tam.y = y + alto;
    }
    fn texto(&mut self, ui: &Ui, t: &str, f: egui::FontId, suave: bool) {
        if !t.is_empty() {
            let g = letras(ui, t, f, self.tam.x, 12);
            self.pon(g.size().y, Que::Texto(g, suave));
        }
    }
    fn boton(&mut self, ui: &Ui, texto: &str, nota: &str, a: Option<Accion>) {
        let g = letras(ui, texto, tema::fuerte(13.5 * self.k), self.tam.x - 20.0, 3);
        let n = (!nota.is_empty()).then(|| letras(ui, nota, tema::normal(11.0 * self.k), self.tam.x - 20.0, 1));
        let alto = g.size().y + n.as_ref().map(|n| n.size().y).unwrap_or(0.0) + 14.0;
        self.pon(alto.max(32.0), Que::Boton(g, n, a));
    }
}

fn letras(ui: &Ui, t: &str, f: egui::FontId, ancho: f32, filas: usize) -> Arc<Galley> {
    let mut j = LayoutJob::simple(t.to_owned(), f, Color32::PLACEHOLDER, ancho);
    j.wrap.max_rows = filas;
    ui.fonts_mut(|x| x.layout_job(j))
}

/// Lo que va antes y después del texto del mensaje.
#[derive(Default)]
pub struct Partes {
    pub arriba: Option<Columna>,
    pub abajo: Option<Columna>,
}

/// El sitio de un enlace, para ver a dónde lleva antes de tocarlo.
fn sitio(u: &str) -> String {
    let r = u.split_once("://").map(|x| x.1).unwrap_or(u);
    let r = r.split(['/', '?', '#', '\\']).next().unwrap_or(r);
    // Lo de antes de una @ es un usuario: sirve para disfrazar el sitio.
    r.rsplit('@').next().unwrap_or(r).to_owned()
}

fn que_es(t: Tipo) -> &'static str {
    match t {
        Tipo::Imagen => "Foto",
        Tipo::Video | Tipo::Gif => "Video",
        Tipo::Voz | Tipo::Audio => "Nota de voz",
        _ => "Mensaje",
    }
}

/// Si el mensaje es de texto y la hoja solo lo acompaña.
fn adjunta(x: &Extra) -> Option<&Hoja> {
    match x {
        Extra::Botones(b) => b.hojas.first().filter(|h| h.adjunta),
        _ => None,
    }
}

/// El texto del globo, si no es el del mensaje tal cual.
pub fn cuerpo(m: &Mensaje) -> Option<String> {
    Some(match &m.extra {
        // Lo demás va repartido en el recibo.
        Extra::Botones(b) if b.hojas.len() == 1 && !b.hojas[0].rotulo.is_empty() && !b.hojas[0].adjunta => b.hojas[0].texto.clone(),
        Extra::Encuesta(e) => e.pregunta.clone(),
        Extra::Lugar(l) => {
            let t = [if l.vivo { "Compartía su ubicación en tiempo real. Este es el primer punto." } else { "" }, &l.nombre, &l.direccion].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
            if t.is_empty() { l.punto() } else { t }
        }
        Extra::Personas(_) => String::new(),
        Extra::UnaVez { que, estado } => match estado {
            _ if m.mio => format!("{} de una sola vista", que_es(*que)),
            UnaVez::Telefono => "Mensaje de una sola vista. WhatsApp solo deja verlo en tu teléfono.".into(),
            UnaVez::Aqui => format!("{} de una sola vista", que_es(*que)),
            UnaVez::Abierta => format!("{} de una sola vista. Ya se abrió.", que_es(*que)),
        },
        _ => return None,
    })
}

fn accion_boton(b: &Boton, m: &Mensaje, hoja: usize, boton: usize) -> Option<Accion> {
    match &b.hace {
        // Los botones de lo que mandé yo son para la otra persona.
        Hace::Responde(_) => (!m.mio).then_some(Accion::Pulsar(hoja, boton)),
        Hace::Lista(_) => (!m.mio).then_some(Accion::Lista(hoja, boton)),
        Hace::Enlace(u) => Some(Accion::Enlace(u.clone())),
        Hace::Copia(t) => Some(Accion::Copiar(t.clone())),
        Hace::Entrar { vence, .. } => (!m.mio && !paso(*vence)).then_some(Accion::Entrar(boton)),
        Hace::Telefono => None,
    }
}
fn paso(hora: i64) -> bool {
    hora > 0 && hora <= chrono::Utc::now().timestamp()
}
fn nota_boton(b: &Boton) -> String {
    match &b.hace {
        Hace::Responde(_) => String::new(),
        Hace::Lista(s) => format!("{} opciones", s.iter().map(|s| s.filas.len()).sum::<usize>()),
        Hace::Enlace(u) => format!("Abre {}", sitio(u)),
        Hace::Copia(t) => format!("Copia {t}"),
        Hace::Entrar { vence, .. } if paso(*vence) => "La invitación venció".into(),
        Hace::Entrar { .. } => "Te pregunta antes".into(),
        Hace::Telefono => "Solo se puede en tu teléfono".into(),
    }
}

/// `texto`: ancho del texto del mensaje, para que todo quede parejo.
/// `nombre`: cómo se llama alguien, para saber quién votó.
pub fn mide(ui: &Ui, m: &Mensaje, util: f32, texto: f32, hoja: usize, k: f32, nombre: &dyn Fn(&str) -> String) -> Partes {
    let w = ANCHO.max(texto).min(util);
    let mut p = Partes::default();
    match &m.extra {
        Extra::Nada => {}
        Extra::Botones(b) if b.hojas.len() > 1 => {
            let mut v: Vec<Columna> = b.hojas.iter().enumerate().map(|(i, h)| tarjeta(ui, m, h, i, b.hojas.len(), w, k, nombre)).collect();
            // Todas miden lo mismo: pasar de una a otra no mueve el chat.
            let alto = v.iter().map(|c| c.tam.y).fold(0.0, f32::max);
            let mut c = v.swap_remove(hoja.min(b.hojas.len() - 1));
            c.tam.y = alto;
            p.abajo = Some(c);
        }
        Extra::Botones(b) => {
            let Some(h) = b.hojas.first() else { return p };
            if h.adjunta {
                p.abajo = Some(vista(ui, m, h, w, k)).filter(|c| !c.trozos.is_empty());
                return p;
            }
            let mut a = Columna::con(w, k);
            cabeza(ui, &mut a, h, 0, nombre);
            p.arriba = Some(a).filter(|a| !a.trozos.is_empty());
            let mut c = Columna::con(w, k);
            pon_datos(ui, &mut c, h, nombre);
            c.texto(ui, &h.pie, tema::normal(12.0 * k), true);
            pon_botones(ui, &mut c, m, h, 0);
            p.abajo = Some(c).filter(|c| !c.trozos.is_empty());
        }
        Extra::Encuesta(e) => {
            let mut a = Columna::con(w, k);
            let cerrada = e.cierra > 0 && e.cierra <= chrono::Utc::now().timestamp();
            let como = match e.hasta {
                _ if cerrada => "Encuesta cerrada".to_owned(),
                1 if e.correcta.is_some() => "Pregunta: una sola es la correcta".into(),
                1 => "Encuesta: elige una".into(),
                0 => "Encuesta: elige una o varias".into(),
                n => format!("Encuesta: elige hasta {n}"),
            };
            a.texto(ui, &como, tema::normal(12.0 * k), true);
            p.arriba = Some(a);
            let mut c = Columna::con(w, k);
            for (i, o) in e.opciones.iter().enumerate() {
                let n = e.cuenta(i);
                let texto = letras(ui, o.trim(), tema::normal(14.0 * k), w - 62.0, 4);
                let cuenta = letras(ui, &n.to_string(), tema::fuerte(12.5 * k), 40.0, 1);
                let quienes = e.votos.iter().filter(|v| v.1.contains(&i)).map(|v| nombre(&v.0)).collect::<Vec<_>>().join("\n");
                let parte = n as f32 / e.votos.len().max(1) as f32;
                c.pon(texto.size().y + 18.0, Que::Opcion { texto, cuenta, parte, mia: e.mios.contains(&i), varias: e.hasta != 1, accion: puede_votar(e, cerrada).then_some(Accion::Votar(i)), quienes });
            }
            // La respuesta se dice cuando ya no hay trampa.
            if let Some(o) = e.correcta.filter(|_| cerrada || m.mio || !e.mios.is_empty()).and_then(|i| e.opciones.get(i)) {
                c.texto(ui, &format!("La correcta: {}", o.trim()), tema::fuerte(12.5 * k), false);
            }
            if !e.votable {
                c.texto(ui, "Para votar en esta, usa tu teléfono.", tema::normal(12.0 * k), true);
            }
            p.abajo = Some(c);
        }
        Extra::Lugar(l) => {
            let mut a = Columna::con(w, k);
            a.pon(w * 0.46, Que::Mapa);
            p.arriba = Some(a);
            let mut c = Columna::con(w, k);
            c.boton(ui, "Ver en el mapa", &format!("Abre {}", sitio(&l.enlace())), Some(Accion::Enlace(l.enlace())));
            p.abajo = Some(c);
        }
        Extra::Personas(v) => {
            let mut c = Columna::con(w.min(250.0), k);
            for x in v.iter().take(12) {
                c.texto(ui, if x.nombre.is_empty() { "Contacto" } else { &x.nombre }, tema::fuerte(14.0 * k), false);
                for t in &x.telefonos {
                    if t.whatsapp.is_empty() {
                        c.boton(ui, &t.visto, "Copia el número", Some(Accion::Copiar(t.visto.clone())));
                    } else {
                        c.boton(ui, "Escribirle", &t.visto, Some(Accion::Escribirle(t.whatsapp.clone())));
                    }
                }
            }
            if v.len() > 12 {
                c.texto(ui, &format!("y {} más", v.len() - 12), tema::normal(12.0 * k), true);
            }
            p.abajo = Some(c);
        }
        Extra::Html => {
            let mut c = Columna::con(w, k);
            c.boton(ui, "Abrir la página", "Aislada, en tu navegador", Some(Accion::Html));
            p.abajo = Some(c);
        }
        Extra::UnaVez { estado: UnaVez::Aqui, .. } if !m.mio => {
            let mut c = Columna::con(w, k);
            c.boton(ui, "Abrir", "Solo una vez", Some(Accion::AbrirUnaVez));
            p.abajo = Some(c);
        }
        Extra::UnaVez { .. } => {}
    }
    p
}

fn puede_votar(e: &Encuesta, cerrada: bool) -> bool {
    e.votable && !cerrada
}

fn pon_botones(ui: &Ui, c: &mut Columna, m: &Mensaje, h: &Hoja, i: usize) {
    for (k, b) in h.botones.iter().enumerate() {
        c.boton(ui, &b.texto, &nota_boton(b), accion_boton(b, m, i, k));
    }
}

/// Con cantidad y sin foto, lo que se ve es la cantidad.
fn es_tiquete(h: &Hoja) -> bool {
    !h.rotulo.is_empty() && !h.monto.is_empty() && h.foto.is_empty() && h.clave.is_empty()
}
/// Lo que va en el talón: a quién se le pide, quién cobra…
fn talon(h: &Hoja) -> Option<&Dato> {
    h.datos.first().filter(|d| es_tiquete(h) && !d.jid.is_empty() && !d.que.is_empty())
}
/// «Vencida» era como se guardaban antes las de adorno, y no lo están.
fn estado(h: &Hoja) -> &str {
    if h.estado == "Vencida" { "" } else { &h.estado }
}

fn tiquete(ui: &Ui, c: &mut Columna, h: &Hoja, nombre: &dyn Fn(&str) -> String) {
    let (k, w) = (c.k, c.tam.x);
    let sello = Some(estado(h)).filter(|t| !t.is_empty()).map(|t| letras(ui, &t.to_uppercase(), tema::fuerte(10.5 * k), w * 0.5, 1));
    let que = letras(ui, &h.rotulo, tema::fuerte(12.0 * k), w - 28.0 - sello.as_ref().map_or(0.0, |s| s.size().x + 24.0), 1);
    // El número grande y la moneda al lado, más pequeña.
    let (n, moneda) = h.monto.rsplit_once(' ').unwrap_or((&h.monto, ""));
    let mut monto = Monto::nuevo(ui, n, moneda, 44.0 * k);
    if monto.tam.x > w - 44.0 {
        monto = Monto::nuevo(ui, n, moneda, 44.0 * k * (w - 44.0) / monto.tam.x);
    }
    let talon = talon(h).map(|d| {
        let t = match (d.que.as_str(), nombre(&d.jid)) {
            ("Se le pide a", n) if n == "Tú" => "Te la enviaron a ti".to_owned(),
            ("Se le pide a", n) => format!("Solicitud enviada a {n}"),
            (que, n) => format!("{que}: {n}"),
        };
        letras(ui, &t, tema::fuerte(12.5 * k), w - 40.0, 1)
    });
    let alto = que.size().y + 14.0 + monto.tam.y + 22.0 + talon.as_ref().map_or(0.0, |t| t.size().y + 18.0);
    c.pon(alto, Que::Tiquete { que, sello, monto, talon });
}

/// Foto, qué es, cuánto y cómo se llama.
fn cabeza(ui: &Ui, c: &mut Columna, h: &Hoja, i: usize, nombre: &dyn Fn(&str) -> String) {
    let k = c.k;
    if es_tiquete(h) {
        tiquete(ui, c, h, nombre);
        c.texto(ui, &h.titulo, tema::fuerte(14.5 * k), false);
        return;
    }
    if !h.foto.is_empty() || !h.clave.is_empty() {
        let (a, b) = if h.ancho > 0 && h.alto > 0 { (h.ancho, h.alto) } else { medidas(&h.foto) };
        // Sin cómo bajar la completa, estirar la miniatura solo la ensucia.
        let ancho = if h.clave.is_empty() { c.tam.x.min(a as f32 * 1.6).max(90.0) } else { c.tam.x };
        c.pon((ancho * b as f32 / a as f32).clamp(ancho * 0.4, ancho * 1.1), Que::Foto(i, ancho));
    }
    if !h.rotulo.is_empty() {
        c.texto(ui, &[h.rotulo.as_str(), estado(h)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · "), tema::normal(12.0 * k), true);
    }
    c.texto(ui, &h.monto, tema::fuerte(21.0 * k), false);
    c.texto(ui, &h.titulo, tema::fuerte(14.5 * k), false);
}

/// Lo que mide una miniatura guardada antes de que se anotara.
fn medidas(d: &[u8]) -> (u32, u32) {
    let r = image::ImageReader::new(std::io::Cursor::new(d)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok());
    r.filter(|r| r.0 > 0 && r.1 > 0).unwrap_or((100, 100))
}

fn pon_datos(ui: &Ui, c: &mut Columna, h: &Hoja, nombre: &dyn Fn(&str) -> String) {
    for d in h.datos.iter().skip(usize::from(talon(h).is_some())) {
        let (que, vale) = renglon(d, nombre);
        let v = letras(ui, &vale, tema::fuerte(12.5 * c.k), c.tam.x * 0.62, 3);
        let q = letras(ui, &que, tema::normal(12.5 * c.k), (c.tam.x - v.size().x - 12.0).max(60.0), 3);
        c.pon(q.size().y.max(v.size().y), Que::Dato(q, v));
    }
}
fn renglon(d: &Dato, nombre: &dyn Fn(&str) -> String) -> (String, String) {
    match d {
        _ if d.hora > 0 => (if d.que == "Vence" && paso(d.hora) { "Venció".into() } else { d.que.clone() }, dia_y_hora(d.hora)),
        _ if d.jid.is_empty() => (d.que.clone(), d.vale.clone()),
        // Sin decir qué es, la persona va a la izquierda.
        _ if d.que.is_empty() => (nombre(&d.jid), d.vale.clone()),
        _ => (d.que.clone(), nombre(&d.jid)),
    }
}

/// Un enlace o un anuncio, como una tarjeta baja. Siempre dice a qué sitio
/// lleva de verdad: el título lo escribe quien lo manda.
fn vista(ui: &Ui, m: &Mensaje, h: &Hoja, w: f32, k: f32) -> Columna {
    let mut c = Columna::con(w, k);
    let mut botones = h.botones.iter().enumerate();
    if !(h.titulo.is_empty() && h.texto.is_empty() && h.foto.is_empty()) {
        let b = botones.next();
        let foto = !h.foto.is_empty();
        let util = w - 20.0 - if foto { 66.0 } else { 0.0 };
        let sitio = match b.map(|b| &b.1.hace) {
            Some(Hace::Enlace(u)) => sitio(u),
            _ => String::new(),
        };
        let abajo = [h.rotulo.as_str(), &sitio].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        let textos: Vec<_> = [(&h.titulo, tema::fuerte(13.0 * k), 2, false), (&h.texto, tema::normal(12.0 * k), 2, false), (&abajo, tema::normal(11.5 * k), 1, true)]
            .into_iter()
            .filter(|t| !t.0.is_empty())
            .map(|(t, f, n, tenue)| (letras(ui, t, f, util, n), tenue))
            .collect();
        let alto = textos.iter().map(|t| t.0.size().y).sum::<f32>() + 14.0;
        c.pon(alto.max(if foto { 72.0 } else { 0.0 }), Que::Vista { textos, foto, accion: b.and_then(|(i, b)| accion_boton(b, m, 0, i)) });
    }
    for (i, b) in botones {
        c.boton(ui, &b.texto, &nota_boton(b), accion_boton(b, m, 0, i));
    }
    c
}

#[allow(clippy::too_many_arguments)]
fn tarjeta(ui: &Ui, m: &Mensaje, h: &Hoja, i: usize, n: usize, w: f32, k: f32, nombre: &dyn Fn(&str) -> String) -> Columna {
    let mut c = Columna::con(w, k);
    c.pon(26.0, Que::Pasa(i, n));
    cabeza(ui, &mut c, h, i, nombre);
    c.texto(ui, &h.texto, tema::normal(13.5 * k), false);
    pon_datos(ui, &mut c, h, nombre);
    c.texto(ui, &h.pie, tema::normal(12.0 * k), true);
    pon_botones(ui, &mut c, m, h, i);
    c
}

/// Lo de la tarjeta que acompaña a un texto. Va al final del menú, porque lo
/// primero ahí es responder; y sin repetir los enlaces que ya están escritos.
pub fn opciones_adjuntas(m: &Mensaje) -> Vec<(String, Accion)> {
    let Some(h) = adjunta(&m.extra) else { return vec![] };
    let escritos: Vec<String> = crate::formato::enlaces(&m.texto).into_iter().map(|e| e.1).collect();
    let mut v: Vec<(String, Accion)> = vec![];
    for b in &h.botones {
        if let Hace::Enlace(u) = &b.hace
            && !escritos.contains(u)
            && !v.iter().any(|x| x.1 == Accion::Enlace(u.clone()))
        {
            v.push((format!("{} ({})", b.texto, sitio(u)), Accion::Enlace(u.clone())));
        }
    }
    v
}

/// Lo mismo, para el menú y la paleta: todo se puede hacer con el teclado.
pub fn opciones(m: &Mensaje) -> Vec<(String, Accion)> {
    let mut v = vec![];
    match &m.extra {
        Extra::Botones(_) if adjunta(&m.extra).is_some() => {}
        Extra::Botones(Botonera { hojas, .. }) => {
            for (i, h) in hojas.iter().enumerate() {
                let de = if hojas.len() > 1 { format!("{}: ", if h.titulo.is_empty() { format!("Tarjeta {}", i + 1) } else { h.titulo.replace('\n', " ") }) } else { String::new() };
                for (k, b) in h.botones.iter().enumerate() {
                    if let Some(a) = accion_boton(b, m, i, k) {
                        v.push((format!("{de}{}", b.texto), a));
                    }
                }
                if let Some(a) = &h.archivo {
                    v.push((format!("{de}{}", if de.is_empty() { "Copiar la foto" } else { "copiar la foto" }), Accion::CopiarImagen(a.clone())));
                    v.push((format!("{de}{}", if de.is_empty() { "Ver la foto" } else { "ver la foto" }), Accion::VerHoja(i)));
                }
            }
        }
        Extra::Encuesta(e) if puede_votar(e, e.cierra > 0 && e.cierra <= chrono::Utc::now().timestamp()) => {
            for (i, o) in e.opciones.iter().enumerate() {
                v.push((format!("{} «{}»", if e.mios.contains(&i) { "Quitar mi voto por" } else { "Votar por" }, o.trim()), Accion::Votar(i)));
            }
        }
        Extra::Lugar(l) => {
            v.push(("Ver en el mapa".into(), Accion::Enlace(l.enlace())));
            v.push(("Copiar las coordenadas".into(), Accion::Copiar(l.punto())));
        }
        Extra::Personas(p) => {
            for k in p {
                for t in &k.telefonos {
                    if !t.whatsapp.is_empty() {
                        v.push((format!("Escribirle a {}", k.nombre), Accion::Escribirle(t.whatsapp.clone())));
                    }
                    v.push((format!("Copiar {}", t.visto), Accion::Copiar(t.visto.clone())));
                }
            }
        }
        Extra::Html => v.push(("Abrir la página, aislada".into(), Accion::Html)),
        Extra::UnaVez { estado: UnaVez::Aqui, .. } if !m.mio => v.push(("Abrir, solo una vez".into(), Accion::AbrirUnaVez)),
        _ => {}
    }
    v
}

impl Columna {
    /// Devuelve lo que se tocó. `sobre`: para poner el menú en cada cosa.
    #[allow(clippy::too_many_arguments)]
    pub fn pinta(&self, ui: &Ui, p: &Painter, desde: egui::Pos2, m: &Mensaje, cx: &mut Contexto, tinta: Color32, suave: Color32, id: egui::Id, sobre: &mut dyn FnMut(&egui::Response)) -> Option<Accion> {
        let mut acc = None;
        for (i, (r, q)) in self.trozos.iter().enumerate() {
            let r = r.translate(desde.to_vec2());
            if !ui.is_rect_visible(r) {
                continue;
            }
            let mut toca = |r: Rect, k: usize, si: bool| {
                let x = ui.interact(r, id.with(("trozo", i, k)), Sense::click());
                sobre(&x);
                if si { x.on_hover_cursor(egui::CursorIcon::PointingHand) } else { x }
            };
            match q {
                Que::Texto(g, tenue) => {
                    p.galley(r.min, g.clone(), if *tenue { suave } else { tinta });
                }
                Que::Boton(g, nota, a) => {
                    let x = toca(r, 0, a.is_some());
                    let c = if a.is_some() { tinta } else { suave };
                    p.rect(r, 4, if x.hovered() && a.is_some() { tinta.gamma_multiply(0.14) } else { Color32::TRANSPARENT }, Stroke::new(if a.is_some() { 1.5 } else { 1.0 }, c), StrokeKind::Inside);
                    let alto = g.size().y + nota.as_ref().map(|n| n.size().y).unwrap_or(0.0);
                    let y = r.center().y - alto / 2.0;
                    p.galley(pos2(r.center().x - g.size().x / 2.0, y), g.clone(), c);
                    if let Some(n) = nota {
                        p.galley(pos2(r.center().x - n.size().x / 2.0, y + g.size().y), n.clone(), suave);
                    }
                    if x.clicked() {
                        acc = a.clone();
                    }
                }
                Que::Opcion { texto, cuenta, parte, mia, varias, accion, quienes } => {
                    let x = toca(r, 0, accion.is_some());
                    if x.hovered() && accion.is_some() {
                        p.rect_filled(r.expand2(vec2(4.0, 0.0)), 4, tinta.gamma_multiply(0.08));
                    }
                    let c = pos2(r.left() + 9.0, r.top() + 11.0);
                    let caja = Rect::from_center_size(c, vec2(17.0, 17.0));
                    // Cuadro si se puede más de una, círculo si es una sola.
                    p.rect(caja, if *varias { 3 } else { 9 }, if *mia { tinta } else { Color32::TRANSPARENT }, Stroke::new(1.6, if accion.is_some() || *mia { tinta } else { suave }), StrokeKind::Inside);
                    if *mia {
                        let dentro = if m.mio { cx.pal.realce } else { cx.pal.panel };
                        p.add(Shape::line(vec![c + vec2(-4.0, 0.0), c + vec2(-1.0, 3.5), c + vec2(4.5, -3.5)], Stroke::new(2.0, dentro)));
                    }
                    p.galley(pos2(r.left() + 26.0, r.top() + 2.0), texto.clone(), tinta);
                    p.galley(pos2(r.right() - cuenta.size().x, r.top() + 3.0), cuenta.clone(), tinta);
                    let b = Rect::from_min_max(pos2(r.left() + 26.0, r.bottom() - 9.0), pos2(r.right(), r.bottom() - 4.0));
                    p.rect_filled(b, 2, tinta.gamma_multiply(0.16));
                    if *parte > 0.0 {
                        p.rect_filled(b.with_max_x(b.left() + b.width() * parte.min(1.0)), 2, tinta);
                    }
                    if x.clicked() {
                        acc = accion.clone();
                    }
                    if !quienes.is_empty() {
                        x.on_hover_text(quienes);
                    }
                }
                Que::Foto(n, ancho) => {
                    let Extra::Botones(b) = &m.extra else { continue };
                    let Some(h) = b.hojas.get(*n) else { continue };
                    let r = Rect::from_center_size(r.center(), vec2(*ancho, r.height()));
                    p.rect_filled(r, 3, Color32::from_gray(38));
                    // Del tamaño que ocupa en esta pantalla. Mientras se abre
                    // o se baja, la miniatura guarda el puesto.
                    let lado = r.width().max(r.height()) * ui.ctx().pixels_per_point();
                    let entera = h.archivo.as_ref().and_then(|a| cx.imagenes.archivo(a, lado)).map(|i| (i.cuadro(ui.ctx()), i.tam));
                    if let Some((t, tam)) = entera.or_else(|| mini(ui, cx, m, *n, h)) {
                        pinta_foto(p, r, t, tam, 3, false);
                    }
                    if h.archivo.is_some() && toca(r, 0, true).clicked() {
                        acc = Some(Accion::VerHoja(*n));
                    }
                }
                Que::Tiquete { que, sello, monto, talon } => {
                    // Al revés que el globo: resalta sin usar colores.
                    let papel = if m.mio { cx.pal.realce } else { cx.pal.panel };
                    p.rect_filled(r, 5, tinta);
                    let corte = talon.as_ref().map(|t| r.bottom() - t.size().y - 18.0);
                    let arriba = r.with_max_y(corte.unwrap_or(r.bottom()));
                    let c = pos2(r.center().x, arriba.bottom() - 13.0 - monto.tam.y / 2.0);
                    impacto(p, arriba, c, monto.tam, papel.gamma_multiply(0.2));
                    p.galley(r.min + vec2(14.0, 9.0), que.clone(), papel);
                    if let Some(s) = sello {
                        let caja = Rect::from_min_size(pos2(r.right() - s.size().x - 24.0, r.top() + 8.0), s.size() + vec2(14.0, 4.0));
                        p.rect_filled(caja, 3, papel);
                        p.galley(caja.min + vec2(7.0, 2.0), s.clone(), tinta);
                    }
                    monto.pinta(p, c, papel);
                    if let (Some(y), Some(t)) = (corte, talon) {
                        tema::pinta_trama(p, cx.trama, Rect::from_min_max(pos2(r.left() + 2.0, y), r.max - vec2(2.0, 2.0)), 12.0, papel.gamma_multiply(0.16));
                        p.extend(Shape::dashed_line(&[pos2(r.left() + 12.0, y), pos2(r.right() - 10.0, y)], Stroke::new(1.5, papel), 5.0, 4.0));
                        for x in [r.left(), r.right()] {
                            p.circle_filled(pos2(x, y), 6.5, papel);
                        }
                        // Detrás de las letras no hay puntos: se leen limpias.
                        let k = Rect::from_center_size(pos2(r.center().x, (y + r.bottom()) / 2.0), t.size());
                        p.rect_filled(k.expand2(vec2(8.0, 2.0)), 3, tinta);
                        p.galley(k.min, t.clone(), papel);
                    }
                }
                Que::Dato(q, v) => {
                    p.galley(r.min, q.clone(), suave);
                    p.galley(pos2(r.right() - v.size().x, r.top()), v.clone(), tinta);
                }
                Que::Vista { textos, foto, accion } => {
                    let x = toca(r, 0, accion.is_some());
                    p.rect(r, 4, tinta.gamma_multiply(if x.hovered() && accion.is_some() { 0.14 } else { 0.06 }), Stroke::new(1.0, suave), StrokeKind::Inside);
                    let mut y = r.center().y - textos.iter().map(|t| t.0.size().y).sum::<f32>() / 2.0;
                    let mut izq = r.left() + 10.0;
                    if *foto && let Some(h) = adjunta(&m.extra) {
                        let f = Rect::from_center_size(pos2(r.left() + 36.0, r.center().y), vec2(56.0, 56.0));
                        p.rect_filled(f, 3, Color32::from_gray(38));
                        if let Some((t, tam)) = mini(ui, cx, m, 0, h) {
                            pinta_foto(p, f, t, tam, 3, false);
                        }
                        izq += 66.0;
                    }
                    for (g, tenue) in textos {
                        p.galley(pos2(izq, y), g.clone(), if *tenue { suave } else { tinta });
                        y += g.size().y;
                    }
                    if x.clicked() {
                        acc = accion.clone();
                    }
                }
                Que::Mapa => {
                    let x = toca(r, 0, true);
                    let mini = (!m.mini.is_empty()).then(|| cx.imagenes.pide(Fuente::Dentro(format!("{}|{}", m.chat, m.id)), 320.0, || Some(m.mini.clone()))).flatten().map(|i| (i.cuadro(ui.ctx()), i.tam));
                    match mini {
                        Some((t, tam)) => pinta_foto(p, r, t, tam, 3, false),
                        None => calles(p, r, tinta, suave),
                    }
                    alfiler(p, r.center() + vec2(0.0, 10.0));
                    if let (true, Extra::Lugar(l)) = (x.clicked(), &m.extra) {
                        acc = Some(Accion::Enlace(l.enlace()));
                    }
                }
                Que::Pasa(h, n) => {
                    p.text(r.center(), Align2::CENTER_CENTER, format!("{} de {n}", h + 1), tema::normal(12.0), suave);
                    for (k, si, x, d) in [(0, *h > 0, r.left() + 13.0, -1.0), (1, h + 1 < *n, r.right() - 13.0, 1.0)] {
                        let c = pos2(x, r.center().y);
                        let t = toca(Rect::from_center_size(c, vec2(26.0, 26.0)), k, si);
                        let color = if si { tinta } else { suave.gamma_multiply(0.5) };
                        p.circle_stroke(c, 12.0, Stroke::new(1.5, color));
                        p.add(Shape::line(vec![c + vec2(-2.5 * d, -5.0), c + vec2(2.5 * d, 0.0), c + vec2(-2.5 * d, 5.0)], Stroke::new(2.0, color)));
                        if si && t.clicked() {
                            acc = Some(Accion::Hoja(if k == 0 { h - 1 } else { h + 1 }));
                        }
                    }
                }
            }
        }
        acc
    }
}

/// Líneas de impacto de manga, desde afuera hacia la cantidad y sin tocarla.
fn impacto(p: &Painter, r: Rect, c: egui::Pos2, libre: Vec2, color: Color32) {
    let p = p.with_clip_rect(p.clip_rect().intersect(r));
    let radio = libre / 2.0 + vec2(18.0, 6.0);
    for i in 0..44 {
        // Irregulares pero siempre iguales: nada de azar al redibujar.
        let k = ((i * 7919 + 13) % 97) as f32 / 97.0;
        let d = Vec2::angled((i as f32 + k * 0.7) / 44.0 * std::f32::consts::TAU);
        let punta = c + vec2(d.x * radio.x, d.y * radio.y) * (1.0 + k * 0.35);
        let lejos = c + d * r.width();
        let n = d.rot90() * (2.0 + k * 7.0);
        p.add(Shape::convex_polygon(vec![punta, lejos + n, lejos - n], color, Stroke::NONE));
    }
}

fn mini(ui: &Ui, cx: &mut Contexto, m: &Mensaje, n: usize, h: &Hoja) -> Option<(egui::TextureId, Vec2)> {
    if h.foto.is_empty() {
        return None;
    }
    cx.imagenes.pide(Fuente::Dentro(format!("{}|{}|{n}", m.chat, m.id)), 160.0, || Some(h.foto.clone())).map(|i| (i.cuadro(ui.ctx()), i.tam))
}

/// Un mapa de mentira para cuando no llega miniatura: pedir el de verdad
/// diría a un tercero qué sitio se está mirando.
fn calles(p: &Painter, r: Rect, tinta: Color32, suave: Color32) {
    let p = p.with_clip_rect(p.clip_rect().intersect(r));
    p.rect_filled(r, 3, tinta.gamma_multiply(0.07));
    let s = Stroke::new(1.0, suave.gamma_multiply(0.6));
    for k in -6..14 {
        let x = r.left() + k as f32 * 34.0;
        p.line_segment([pos2(x, r.bottom()), pos2(x + 60.0, r.top())], s);
    }
    for k in 0..6 {
        let y = r.top() + 12.0 + k as f32 * 26.0;
        p.line_segment([pos2(r.left(), y), pos2(r.right(), y + 16.0)], s);
    }
    p.line_segment([pos2(r.left(), r.bottom() - 26.0), pos2(r.right(), r.top() + 30.0)], Stroke::new(5.0, suave.gamma_multiply(0.6)));
    p.rect_stroke(r, 3, Stroke::new(1.0, suave), StrokeKind::Inside);
}

fn alfiler(p: &Painter, punta: egui::Pos2) {
    let c = punta - vec2(0.0, 24.0);
    p.circle_filled(c, 15.0, Color32::WHITE);
    p.add(Shape::convex_polygon(vec![punta + vec2(0.0, 5.0), c + vec2(-13.0, 7.0), c + vec2(13.0, 7.0)], Color32::WHITE, Stroke::NONE));
    p.circle_filled(c, 12.5, Color32::BLACK);
    p.add(Shape::convex_polygon(vec![punta, c + vec2(-10.8, 6.0), c + vec2(10.8, 6.0)], Color32::BLACK, Stroke::NONE));
    p.circle_filled(c, 4.5, Color32::WHITE);
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_recibo_dice_quien_cuando_y_cuanto() {
        let n = |j: &str| format!("<{j}>");
        let d = |que: &str, vale: &str, jid: &str, hora| Dato { que: que.into(), vale: vale.into(), jid: jid.into(), hora };
        assert_eq!(renglon(&d("Envío", "2 COP", "", 0), &n), ("Envío".into(), "2 COP".into()));
        assert_eq!(renglon(&d("Paga", "", "a@x", 0), &n), ("Paga".into(), "<a@x>".into()));
        assert_eq!(renglon(&d("", "pagó", "a@x", 0), &n), ("<a@x>".into(), "pagó".into()));
        assert_eq!(renglon(&d("Vence", "", "", 1_500_000_000), &n).0, "Venció");
        assert_eq!(renglon(&d("Vence", "", "", 32_000_000_000), &n).0, "Vence");
    }

    #[test]
    fn se_ve_a_donde_lleva_un_enlace() {
        assert_eq!(sitio("https://ejemplo.com/a?b"), "ejemplo.com");
        assert_eq!(sitio("https://banco.com@malo.net/x"), "malo.net");
        assert_eq!(sitio("https://malo.net\\@banco.com"), "malo.net");
    }
}
