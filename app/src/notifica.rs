//! Avisos del escritorio. Al tocar uno se abre su chat.

use crate::fondo::{Buzon, Recado};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Notifica {
    /// Por dónde se cuenta lo que la persona tocó.
    buzon: Buzon,
    /// El aviso de cada chat se reemplaza, no se amontona.
    ids: Arc<Mutex<HashMap<String, u32>>>,
}

impl Notifica {
    pub fn nuevo(buzon: Buzon) -> Self {
        Notifica { buzon, ids: Default::default() }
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

    #[cfg(target_os = "linux")]
    pub fn manda(&self, chat: String, titulo: String, texto: String, foto: Option<PathBuf>) {
        let (buzon, ids) = (self.buzon.clone(), self.ids.clone());
        std::thread::spawn(move || {
            let mut n = notify_rust::Notification::new();
            n.appname("IDKChat").summary(&titulo).body(&escapa(&texto)).icon("idkchat").action("default", "Abrir").hint(notify_rust::Hint::DesktopEntry("idkchat".into())).hint(notify_rust::Hint::Category("im.received".into()));
            if let Some(f) = foto.as_ref().and_then(|f| f.to_str()) {
                n.image_path(f);
            }
            if let Some(i) = ids.lock().unwrap_or_else(|e| e.into_inner()).get(&chat) {
                n.id(*i);
            }
            match n.show() {
                Ok(h) => {
                    ids.lock().unwrap_or_else(|e| e.into_inner()).insert(chat.clone(), h.id());
                    h.wait_for_action(|a| {
                        if a == "default" {
                            buzon.manda(Recado::Chat(chat));
                        }
                    });
                }
                Err(e) => log::warn!("notificación: {e}"),
            }
        });
    }
    #[cfg(not(target_os = "linux"))]
    pub fn manda(&self, _: String, _: String, _: String, _: Option<PathBuf>) {}
}

/// Algunos servidores de avisos leen HTML: lo que escriba otra persona no
/// debe interpretarse.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn escapa(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn no_pasa_html() {
        assert_eq!(super::escapa("<b>a & b</b>"), "&lt;b&gt;a &amp; b&lt;/b&gt;");
    }
}
