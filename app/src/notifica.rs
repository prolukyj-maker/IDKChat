//! Avisos del escritorio. Al tocar uno se abre su chat.

use crate::ajustes::{Ajustes, Muestra};
use crate::fondo::{Buzon, Recado};
use crate::responde::Recibido;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Los avisos a la vista: de cada chat, su número y lo último que llegó.
type Vivos = Arc<Mutex<HashMap<String, (u32, Recibido)>>>;

#[derive(Clone)]
pub struct Notifica {
    /// Por dónde se cuenta lo que la persona tocó.
    buzon: Buzon,
    /// El aviso de cada chat se reemplaza, no se amontona.
    vivos: Vivos,
}

/// Lo que se ve en el aviso: (título, texto, si va la foto).
fn visible(m: Muestra, r: &Recibido) -> (String, String, bool) {
    match m {
        Muestra::Todo => (r.titulo.clone(), r.texto.clone(), true),
        Muestra::Nombre => (r.titulo.clone(), "Mensaje nuevo".into(), true),
        Muestra::Nada => ("IDKChat".into(), "Tienes un mensaje nuevo".into(), false),
    }
}

impl Notifica {
    pub fn nuevo(buzon: Buzon) -> Self {
        Notifica { buzon, vivos: Default::default() }
    }

    /// Algo que dice el propio programa.
    #[cfg(target_os = "linux")]
    pub fn dice(&self, titulo: &str, texto: &str) {
        let (titulo, texto) = (titulo.to_owned(), texto.to_owned());
        std::thread::spawn(move || {
            if let Err(e) = notify_rust::Notification::new().appname("IDKChat").summary(&titulo).body(&escapa(&texto)).icon("idkchat").show() {
                log::warn!("notificación: {e}");
            }
        });
    }
    #[cfg(not(target_os = "linux"))]
    pub fn dice(&self, _: &str, _: &str) {}

    /// Llegó un mensaje. Cada chat tiene un solo aviso y un solo hilo que lo
    /// atiende, por muchos mensajes que lleguen.
    #[cfg(target_os = "linux")]
    pub fn manda(&self, aj: &Ajustes, r: Recibido, foto: Option<PathBuf>) {
        let (buzon, vivos, muestra) = (self.buzon.clone(), self.vivos.clone(), aj.muestra);
        std::thread::spawn(move || {
            let (titulo, texto, con_foto) = visible(muestra, &r);
            let mut n = notify_rust::Notification::new();
            n.appname("IDKChat").summary(&titulo).body(&escapa(&texto)).icon("idkchat").hint(notify_rust::Hint::DesktopEntry("idkchat".into())).hint(notify_rust::Hint::Category("im.received".into()));
            n.action("default", "Abrir").action("responder", "Responder").action("leido", "Marcar leído");
            if let Some(f) = foto.as_ref().filter(|_| con_foto).and_then(|f| f.to_str()) {
                n.image_path(f);
            }
            let chat = r.chat.clone();
            // Se muestra con la lista tomada: dos seguidos no abren dos avisos.
            let mut v = vivos.lock().unwrap_or_else(|e| e.into_inner());
            let antes = v.get(&chat).map(|x| x.0);
            if let Some(i) = antes {
                n.id(i);
            }
            let h = match n.show() {
                Ok(h) => h,
                Err(e) => return log::warn!("notificación: {e}"),
            };
            let id = h.id();
            v.insert(chat.clone(), (id, r));
            drop(v);
            if antes == Some(id) {
                // Ya hay quien lo atienda.
                return;
            }
            h.wait_for_action(|a| {
                let mut v = vivos.lock().unwrap_or_else(|e| e.into_inner());
                if v.get(&chat).is_none_or(|x| x.0 != id) {
                    return;
                }
                let Some((_, r)) = v.remove(&chat) else { return };
                drop(v);
                if let Some(x) = recado(a, r) {
                    buzon.manda(x);
                }
            });
        });
    }
    #[cfg(not(target_os = "linux"))]
    pub fn manda(&self, _: &Ajustes, _: Recibido, _: Option<PathBuf>) {}
}

/// Lo que pide cada botón del aviso. Cerrarlo no pide nada.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn recado(accion: &str, r: Recibido) -> Option<Recado> {
    match accion {
        "default" => Some(Recado::Chat(r.chat)),
        "responder" => Some(Recado::Responde(r)),
        "leido" => Some(Recado::Leido(r.chat)),
        _ => None,
    }
}

/// Algunos servidores de avisos leen HTML: lo que escriba otra persona no
/// debe interpretarse.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn escapa(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn r() -> Recibido {
        Recibido { chat: "a@s.whatsapp.net".into(), titulo: "Ana".into(), texto: "el secreto".into() }
    }

    #[test]
    fn oculta_lo_que_se_pidio() {
        assert_eq!(visible(Muestra::Todo, &r()), ("Ana".into(), "el secreto".into(), true));
        let (t, x, _) = visible(Muestra::Nombre, &r());
        assert!(t == "Ana" && !x.contains("secreto"));
        let (t, x, foto) = visible(Muestra::Nada, &r());
        assert!(!format!("{t}{x}").contains("Ana") && !x.contains("secreto") && !foto);
    }
    #[test]
    fn cada_boton_pide_lo_suyo() {
        assert_eq!(recado("default", r()), Some(Recado::Chat(r().chat)));
        assert_eq!(recado("responder", r()), Some(Recado::Responde(r())));
        assert_eq!(recado("leido", r()), Some(Recado::Leido(r().chat)));
        assert_eq!(recado("__closed", r()), None);
    }
    #[test]
    fn no_pasa_html() {
        assert_eq!(super::escapa("<b>a & b</b>"), "&lt;b&gt;a &amp; b&lt;/b&gt;");
    }
}
