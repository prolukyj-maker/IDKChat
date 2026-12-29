//! El icono junto al reloj. En Windows lo pone `win.rs`; en Linux usa el
//! estándar StatusNotifierItem, y si el escritorio no tiene bandeja, el programa funciona igual y se vuelve a
//! mostrar abriéndolo otra vez.

#[cfg(not(windows))]
use crate::ajustes::Ajustes;
use idkchat_motor::Chat;

/// Mensajes sin leer que cuentan: ni silenciados ni archivados.
pub fn sin_leer(chats: &[Chat]) -> u32 {
    chats.iter().filter(|c| !c.silenciado && !c.archivado).map(|c| c.sin_leer).sum()
}

#[cfg(target_os = "linux")]
pub use linux::Bandeja;
#[cfg(windows)]
pub use crate::win::Bandeja;

/// El icono de ese tamaño, con un punto abajo si hay algo sin leer.
#[cfg(any(target_os = "linux", windows))]
pub fn con_punto(n: u32, marca: bool) -> image::RgbaImage {
    let mut i = image::imageops::resize(&*crate::icono::dibujo(), n, n, image::imageops::FilterType::Lanczos3);
    if marca {
        let (r, c) = (n as f32 * 0.24, n as f32 * 0.75);
        for (x, y, p) in i.enumerate_pixels_mut() {
            let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
            if d < r * 0.68 {
                *p = image::Rgba([255, 255, 255, 255]);
            } else if d < r {
                *p = image::Rgba([0, 0, 0, 255]);
            }
        }
    }
    i
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::fondo::{Buzon, Recado};
    use ksni::blocking::{Handle, TrayMethods};
    use ksni::menu::{CheckmarkItem, StandardItem};
    use std::sync::{Arc, OnceLock};

    struct Icono {
        buzon: Buzon,
        sin_leer: u32,
        avisar: bool,
        /// «15:30», si se pidió silencio hasta esa hora.
        callado: String,
        limpio: Vec<ksni::Icon>,
        con_marca: Vec<ksni::Icon>,
    }

    impl ksni::Tray for Icono {
        fn id(&self) -> String {
            "idkchat".into()
        }
        fn title(&self) -> String {
            "IDKChat".into()
        }
        fn category(&self) -> ksni::Category {
            ksni::Category::Communications
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            if self.sin_leer > 0 { self.con_marca.clone() } else { self.limpio.clone() }
        }
        fn tool_tip(&self) -> ksni::ToolTip {
            let description = match self.sin_leer {
                0 => "Todo leído".into(),
                1 => "1 mensaje sin leer".into(),
                n => format!("{n} mensajes sin leer"),
            };
            ksni::ToolTip { title: "IDKChat".into(), description, ..Default::default() }
        }
        fn activate(&mut self, _: i32, _: i32, _: Option<String>) {
            self.buzon.manda(Recado::Abrir);
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            let op = |label: &str, r: Recado| StandardItem { label: label.into(), activate: Box::new(move |t: &mut Self, _| t.buzon.manda(r.clone())), ..Default::default() }.into();
            vec![
                op("Abrir IDKChat", Recado::Abrir),
                CheckmarkItem { label: "Notificaciones".into(), checked: self.avisar, activate: Box::new(|t: &mut Self, _| t.buzon.manda(Recado::CambiaAvisos)), ..Default::default() }.into(),
                CheckmarkItem {
                    label: if self.callado.is_empty() { "Callar una hora".into() } else { format!("Callado hasta las {}", self.callado) },
                    enabled: self.avisar,
                    checked: !self.callado.is_empty(),
                    activate: Box::new(|t: &mut Self, _| t.buzon.manda(Recado::Calla)),
                    ..Default::default()
                }
                .into(),
                ksni::MenuItem::Separator,
                op("Salir", Recado::Salir),
            ]
        }
    }

    pub struct Bandeja {
        icono: Arc<OnceLock<Handle<Icono>>>,
        puesto: Option<(u32, bool, String)>,
        /// Con qué dibujo se hizo.
        vez: u64,
    }

    impl Bandeja {
        pub fn ninguna() -> Self {
            Bandeja { icono: Default::default(), puesto: None, vez: 0 }
        }
        /// Se conecta en otro hilo, para no retrasar la ventana.
        pub fn nueva(buzon: Buzon) -> Self {
            let icono: Arc<OnceLock<_>> = Default::default();
            let i = icono.clone();
            let vez = crate::icono::vez();
            std::thread::spawn(move || {
                let t = Icono { buzon: buzon.clone(), sin_leer: 0, avisar: true, callado: String::new(), limpio: dibujos(false), con_marca: dibujos(true) };
                // Aunque la barra no haya arrancado todavía, aparece cuando arranque.
                match t.assume_sni_available(true).spawn() {
                    Ok(h) => {
                        let _ = i.set(h);
                        // Que se vuelva a poner lo que haya sin leer.
                        buzon.manda(Recado::Motor);
                    }
                    Err(e) => log::warn!("bandeja: {e}"),
                }
            });
            Bandeja { icono, puesto: None, vez }
        }
        pub fn pon(&mut self, chats: &[Chat], aj: &Ajustes) {
            let vez = crate::icono::vez();
            if self.vez != vez
                && let Some(h) = self.icono.get()
            {
                h.update(|t| (t.limpio, t.con_marca) = (dibujos(false), dibujos(true)));
                self.vez = vez;
            }
            let ya = (sin_leer(chats), aj.avisar, aj.callado().unwrap_or_default());
            if self.puesto.as_ref() != Some(&ya)
                && let Some(h) = self.icono.get()
            {
                h.update(|t| (t.sin_leer, t.avisar, t.callado) = ya.clone());
                self.puesto = Some(ya);
            }
        }
    }

    /// El icono en varios tamaños.
    fn dibujos(marca: bool) -> Vec<ksni::Icon> {
        [22u32, 32, 48, 64]
            .into_iter()
            .map(|n| {
                // El estándar los quiere como ARGB.
                let data = con_punto(n, marca).pixels().flat_map(|p| [p.0[3], p.0[0], p.0[1], p.0[2]]).collect();
                ksni::Icon { width: n as i32, height: n as i32, data }
            })
            .collect()
    }

    #[cfg(test)]
    mod pruebas {
        use super::*;
        #[test]
        fn los_dibujos_tienen_su_medida() {
            let (a, b) = (dibujos(false), dibujos(true));
            assert!(a.len() == 4 && a.iter().all(|i| i.data.len() == (i.width * i.height * 4) as usize));
            assert_ne!(a[0].data, b[0].data);
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
pub struct Bandeja;
#[cfg(not(any(target_os = "linux", windows)))]
impl Bandeja {
    pub fn ninguna() -> Self {
        Bandeja
    }
    pub fn nueva(_: crate::fondo::Buzon) -> Self {
        Bandeja
    }
    pub fn pon(&mut self, _: &[Chat], _: &Ajustes) {}
}
