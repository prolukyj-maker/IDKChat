//! Avisos del escritorio. Al tocar uno se abre su chat.

use eframe::egui;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

pub struct Notifica {
    tx: Sender<String>,
    /// Chats que la persona tocó.
    pub tocados: Receiver<String>,
    /// El aviso de cada chat se reemplaza, no se amontona.
    ids: Arc<Mutex<HashMap<String, u32>>>,
}

impl Notifica {
    pub fn nuevo() -> Self {
        let (tx, tocados) = channel();
        Notifica { tx, tocados, ids: Default::default() }
    }

    #[cfg(target_os = "linux")]
    pub fn manda(&self, ctx: &egui::Context, chat: String, titulo: String, texto: String, foto: Option<PathBuf>) {
        let (tx, ids, ctx) = (self.tx.clone(), self.ids.clone(), ctx.clone());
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
                            let _ = tx.send(chat);
                            ctx.request_repaint();
                        }
                    });
                }
                Err(e) => log::warn!("notificación: {e}"),
            }
        });
    }
    #[cfg(not(target_os = "linux"))]
    pub fn manda(&self, _: &egui::Context, _: String, _: String, _: String, _: Option<PathBuf>) {}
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
