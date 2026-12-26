//! Soltar archivos en Wayland.
//!
//! winit todavía no lo hace, así que se escucha aparte, con una cola propia
//! sobre la misma conexión de la ventana. En X11 y Windows lo resuelve winit y
//! esto no se usa.

use std::path::PathBuf;

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, PartialEq)]
pub enum Suceso {
    /// Hay algo encima de la ventana que se puede soltar.
    Encima(bool),
    Archivos(Vec<PathBuf>),
    Texto(String),
}

/// Rutas locales de una lista `text/uri-list`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn rutas(t: &str) -> Vec<PathBuf> {
    t.lines()
        .filter_map(|l| {
            let r = l.trim().strip_prefix("file://")?;
            // `file://equipo/ruta` o `file:///ruta`.
            let b = r[r.find('/')?..].as_bytes();
            let (mut v, mut i) = (vec![], 0);
            while i < b.len() {
                let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
                v.push(hex.unwrap_or(b[i]));
                i += if hex.is_some() { 3 } else { 1 };
            }
            #[cfg(unix)]
            {
                use std::os::unix::ffi::OsStringExt;
                Some(PathBuf::from(std::ffi::OsString::from_vec(v)))
            }
            #[cfg(not(unix))]
            String::from_utf8(v).ok().map(PathBuf::from)
        })
        .collect()
}

#[cfg(target_os = "linux")]
pub use wayland::Arrastre;

#[cfg(target_os = "linux")]
mod wayland {
    use super::*;
    use crate::portapapeles::nombre_nuevo;
    use eframe::egui;
    use rustix::event::{PollFd, PollFlags, poll};
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::os::fd::AsFd;
    use std::os::unix::net::UnixStream;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::{Duration, Instant};
    use wayland_client::backend::{Backend, ObjectId};
    use wayland_client::protocol::{wl_data_device, wl_data_device_manager, wl_data_offer, wl_registry, wl_seat};
    use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};

    /// En orden de preferencia.
    const FORMATOS: [&str; 8] = ["text/uri-list", "image/png", "image/jpeg", "image/webp", "image/gif", "text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
    const TOPE: usize = 64 * 1024 * 1024;

    pub struct Arrastre {
        rx: Receiver<Suceso>,
        para: UnixStream,
        hilo: Option<std::thread::JoinHandle<()>>,
    }

    impl Arrastre {
        /// `None` si la ventana no está en Wayland.
        pub fn nuevo(cc: &eframe::CreationContext, carpeta: PathBuf) -> Option<Arrastre> {
            use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
            let RawDisplayHandle::Wayland(w) = cc.display_handle().ok()?.as_raw() else { return None };
            // SAFETY: el puntero es la conexión viva de la ventana. El hilo se
            // termina en `cierra`, antes de que eframe la destruya.
            let con = Connection::from_backend(unsafe { Backend::from_foreign_display(w.display.as_ptr().cast()) });
            let (tx, rx) = channel();
            let (para, fin) = UnixStream::pair().ok()?;
            let ctx = cc.egui_ctx.clone();
            let hilo = std::thread::Builder::new()
                .name("arrastre".into())
                .spawn(move || {
                    if let Err(e) = escucha(con, tx, ctx, carpeta, &fin) {
                        log::warn!("arrastrar: {e}");
                    }
                })
                .ok()?;
            Some(Arrastre { rx, para, hilo: Some(hilo) })
        }
        pub fn siguiente(&self) -> Option<Suceso> {
            self.rx.try_recv().ok()
        }
        pub fn cierra(&mut self) {
            let _ = self.para.write_all(b"x");
            if let Some(h) = self.hilo.take() {
                let _ = h.join();
            }
        }
    }
    impl Drop for Arrastre {
        fn drop(&mut self) {
            self.cierra();
        }
    }

    struct Estado {
        con: Connection,
        tx: Sender<Suceso>,
        ctx: egui::Context,
        carpeta: PathBuf,
        gestor: Option<wl_data_device_manager::WlDataDeviceManager>,
        asientos: HashMap<u32, (wl_seat::WlSeat, Option<wl_data_device::WlDataDevice>)>,
        /// Formatos que ofrece cada cosa arrastrada o copiada.
        ofertas: HashMap<ObjectId, Vec<String>>,
        actual: Option<wl_data_offer::WlDataOffer>,
    }

    impl Estado {
        fn di(&self, s: Suceso) {
            let _ = self.tx.send(s);
            self.ctx.request_repaint();
        }
        fn conecta(&mut self, qh: &QueueHandle<Self>) {
            if let Some(g) = &self.gestor {
                for (a, d) in self.asientos.values_mut().filter(|x| x.1.is_none()) {
                    *d = Some(g.get_data_device(a, qh, ()));
                }
            }
        }
        fn descarta(&mut self, o: &wl_data_offer::WlDataOffer) {
            self.ofertas.remove(&o.id());
            o.destroy();
        }
    }

    fn escucha(con: Connection, tx: Sender<Suceso>, ctx: egui::Context, carpeta: PathBuf, fin: &UnixStream) -> Result<(), Box<dyn std::error::Error>> {
        let mut cola = con.new_event_queue::<Estado>();
        let qh = cola.handle();
        con.display().get_registry(&qh, ());
        let mut e = Estado { con: con.clone(), tx, ctx, carpeta, gestor: None, asientos: HashMap::new(), ofertas: HashMap::new(), actual: None };
        loop {
            cola.dispatch_pending(&mut e)?;
            cola.flush()?;
            let Some(guarda) = cola.prepare_read() else { continue };
            {
                let f = guarda.connection_fd();
                let mut v = [PollFd::new(&f, PollFlags::IN | PollFlags::ERR), PollFd::new(fin, PollFlags::IN)];
                match poll(&mut v, None) {
                    Err(rustix::io::Errno::INTR) => continue,
                    r => r?,
                };
                if !v[1].revents().is_empty() {
                    break;
                }
            }
            // La ventana lee del mismo sitio: si se adelantó, no hay nada.
            match guarda.read() {
                Ok(_) => {}
                Err(wayland_client::backend::WaylandError::Io(x)) if x.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(x) => return Err(x.into()),
            }
        }
        for (_, d) in e.asientos.values() {
            if let Some(d) = d.as_ref().filter(|d| d.version() >= 2) {
                d.release();
            }
        }
        con.flush()?;
        Ok(())
    }

    impl Dispatch<wl_registry::WlRegistry, ()> for Estado {
        fn event(s: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
            match e {
                wl_registry::Event::Global { name, interface, version } => match interface.as_str() {
                    "wl_data_device_manager" if s.gestor.is_none() => s.gestor = Some(r.bind(name, version.min(3), qh, ())),
                    "wl_seat" => {
                        s.asientos.insert(name, (r.bind(name, version.min(5), qh, ()), None));
                    }
                    _ => return,
                },
                wl_registry::Event::GlobalRemove { name } => {
                    s.asientos.remove(&name);
                }
                _ => return,
            }
            s.conecta(qh);
        }
    }
    impl Dispatch<wl_seat::WlSeat, ()> for Estado {
        fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }
    impl Dispatch<wl_data_device_manager::WlDataDeviceManager, ()> for Estado {
        fn event(_: &mut Self, _: &wl_data_device_manager::WlDataDeviceManager, _: wl_data_device_manager::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }
    impl Dispatch<wl_data_offer::WlDataOffer, ()> for Estado {
        fn event(s: &mut Self, o: &wl_data_offer::WlDataOffer, e: wl_data_offer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            if let wl_data_offer::Event::Offer { mime_type } = e
                && let Some(v) = s.ofertas.get_mut(&o.id())
                && v.len() < 64
            {
                v.push(mime_type);
            }
        }
    }
    impl Dispatch<wl_data_device::WlDataDevice, ()> for Estado {
        fn event(s: &mut Self, _: &wl_data_device::WlDataDevice, e: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            use wl_data_device::Event as E;
            match e {
                E::DataOffer { id } => {
                    s.ofertas.insert(id.id(), vec![]);
                }
                E::Enter { serial, id: Some(o), .. } => {
                    let mejor = s.ofertas.get(&o.id()).and_then(|v| FORMATOS.into_iter().find(|f| v.iter().any(|x| x == f)));
                    o.accept(serial, mejor.map(str::to_owned));
                    if o.version() >= 3 {
                        let copia = if mejor.is_some() { wl_data_device_manager::DndAction::Copy } else { wl_data_device_manager::DndAction::None };
                        o.set_actions(copia, copia);
                    }
                    if mejor.is_some() {
                        s.di(Suceso::Encima(true));
                    }
                    s.actual = Some(o);
                }
                E::Leave => {
                    if let Some(o) = s.actual.take() {
                        s.descarta(&o);
                    }
                    s.di(Suceso::Encima(false));
                }
                E::Drop => {
                    let Some(o) = s.actual.take() else { return };
                    s.di(Suceso::Encima(false));
                    let hay = s.ofertas.remove(&o.id()).unwrap_or_default();
                    let (con, tx, ctx, dir) = (s.con.clone(), s.tx.clone(), s.ctx.clone(), s.carpeta.clone());
                    // La otra app puede tardar en entregar: no se la espera aquí.
                    std::thread::spawn(move || {
                        if let Some(r) = recibe(&con, &o, &hay, &dir) {
                            let _ = tx.send(r);
                            ctx.request_repaint();
                        }
                        if o.version() >= 3 && hay.iter().any(|h| FORMATOS.contains(&h.as_str())) {
                            o.finish();
                        }
                        o.destroy();
                        let _ = con.flush();
                    });
                }
                // Lo copiado se lee por otro lado: aquí no interesa.
                E::Selection { id: Some(o) } => s.descarta(&o),
                _ => {}
            }
        }
        event_created_child!(Estado, wl_data_device::WlDataDevice, [wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, ())]);
    }

    fn recibe(con: &Connection, o: &wl_data_offer::WlDataOffer, hay: &[String], dir: &std::path::Path) -> Option<Suceso> {
        for f in FORMATOS.into_iter().filter(|f| hay.iter().any(|h| h == f)) {
            let Some(d) = pide(con, o, f).filter(|d| !d.is_empty()) else { continue };
            match f.strip_prefix("image/") {
                Some(ext) => {
                    let r = nombre_nuevo(dir, if ext == "jpeg" { "jpg" } else { ext });
                    if std::fs::write(&r, d).is_ok() {
                        return Some(Suceso::Archivos(vec![r]));
                    }
                }
                None => {
                    let t = String::from_utf8_lossy(&d);
                    let v: Vec<_> = rutas(&t).into_iter().filter(|r| r.is_file()).collect();
                    if !v.is_empty() {
                        return Some(Suceso::Archivos(v));
                    }
                    if f != "text/uri-list" && !t.trim().is_empty() {
                        return Some(Suceso::Texto(t.trim_end_matches('\0').to_owned()));
                    }
                }
            }
        }
        None
    }

    fn pide(con: &Connection, o: &wl_data_offer::WlDataOffer, formato: &str) -> Option<Vec<u8>> {
        let (mut lee, escribe) = std::io::pipe().ok()?;
        o.receive(formato.to_owned(), escribe.as_fd());
        con.flush().ok()?;
        drop(escribe);
        let fin = Instant::now() + Duration::from_secs(10);
        let mut v = vec![];
        let mut trozo = vec![0; 64 * 1024];
        loop {
            let queda = fin.checked_duration_since(Instant::now())?;
            let t = rustix::event::Timespec { tv_sec: queda.as_secs() as i64, tv_nsec: queda.subsec_nanos() as i64 };
            if poll(&mut [PollFd::new(&lee, PollFlags::IN | PollFlags::HUP)], Some(&t)).ok()? == 0 {
                return None;
            }
            match lee.read(&mut trozo).ok()? {
                0 => return Some(v),
                n => v.extend_from_slice(&trozo[..n]),
            }
            if v.len() > TOPE {
                return None;
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_listas_de_archivos() {
        let t = "# comentario\r\nfile:///home/leo/Im%C3%A1genes/una%20captura.png\r\nfile://equipo/tmp/a%zz.txt\r\nhttps://a.com/x.png\r\n";
        assert_eq!(rutas(t), [PathBuf::from("/home/leo/Imágenes/una captura.png"), PathBuf::from("/tmp/a%zz.txt")]);
    }
}
