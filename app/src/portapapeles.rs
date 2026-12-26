//! Copiar y pegar, con imágenes y archivos además de texto.
//!
//! egui trae su propio portapapeles, pero en Wayland abre el mismo canal que
//! usa el compositor para entregar lo que se arrastra, y algunos (Hyprland)
//! solo le hablan al primero que lo abre. Por eso va aquí aparte: a egui se le
//! deja un texto de marca, y cuando «pega» esa marca se lee lo de verdad.

use eframe::egui::{self, Event, OutputCommand};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

const MARCA: &str = "\u{e000}idkchat\u{e000}";

#[derive(Debug, PartialEq)]
pub enum Pegado {
    Texto(String),
    Archivos(Vec<PathBuf>),
    /// Una imagen suelta, ya guardada como archivo.
    Imagen(PathBuf),
}

enum Copia {
    Texto(String),
    Imagen(usize, usize, Vec<u8>),
    /// Una imagen guardada. Se abre en el hilo: una foto grande tarda. Luego
    /// se despierta a la ventana para que diga cómo salió.
    Archivo(PathBuf, egui::Context),
}

fn abre(r: &Path) -> Result<arboard::ImageData<'static>, String> {
    let i = crate::imagenes::entera(&std::fs::read(r).map_err(|e| e.to_string())?)?;
    let (a, b) = i.dimensions();
    Ok(arboard::ImageData { width: a as usize, height: b as usize, bytes: i.into_raw().into() })
}

pub struct Portapapeles {
    copia: Sender<Copia>,
    /// Cómo salió cada imagen que se mandó a copiar.
    pub copiadas: Receiver<Result<(), String>>,
    lee: Option<Receiver<Option<Pegado>>>,
    carpeta: PathBuf,
    marcado: bool,
}

impl Portapapeles {
    /// `carpeta`: dónde guardar las imágenes pegadas.
    pub fn nuevo(carpeta: PathBuf) -> Self {
        let (copia, rx) = channel();
        let (dice, copiadas) = channel();
        // Quien copia tiene que seguir vivo para entregarlo cuando otra app lo
        // pida: por eso el hilo y su conexión duran lo mismo que la ventana.
        std::thread::Builder::new()
            .name("portapapeles".into())
            .spawn(move || {
                let mut p = None;
                while let Ok(c) = rx.recv() {
                    // Las pruebas no tocan lo que la persona tenga copiado.
                    if cfg!(test) {
                        if let Copia::Archivo(r, _) = c {
                            let _ = dice.send(abre(&r).map(|_| ()));
                        }
                        continue;
                    }
                    if p.is_none() {
                        p = arboard::Clipboard::new().ok();
                    }
                    let Some(p) = &mut p else {
                        if let Copia::Archivo(_, ctx) = c {
                            let _ = dice.send(Err("el sistema no dejó usar el portapapeles".into()));
                            ctx.request_repaint();
                        }
                        continue;
                    };
                    let r = match c {
                        Copia::Archivo(r, ctx) => {
                            let _ = dice.send(abre(&r).and_then(|i| p.set_image(i).map_err(|e| e.to_string())));
                            ctx.request_repaint();
                            continue;
                        }
                        Copia::Texto(t) => p.set_text(t),
                        Copia::Imagen(width, height, d) => p.set_image(arboard::ImageData { width, height, bytes: d.into() }),
                    };
                    if let Err(e) = r {
                        log::warn!("no se pudo copiar: {e}");
                    }
                }
            })
            .expect("hilo del portapapeles");
        Portapapeles { copia, copiadas, lee: None, carpeta, marcado: false }
    }

    pub fn copia_archivo(&self, r: PathBuf, ctx: &egui::Context) {
        let _ = self.copia.send(Copia::Archivo(r, ctx.clone()));
    }

    /// Antes de cada cuadro. El texto entra como si egui lo hubiera pegado;
    /// lo demás se devuelve.
    pub fn entra(&mut self, ctx: &egui::Context, r: &mut egui::RawInput) -> Option<Pegado> {
        if let Some(i) = r.events.iter().position(|e| matches!(e, Event::Paste(t) if t == MARCA)) {
            r.events.remove(i);
            if self.lee.is_none() {
                let (tx, rx) = channel();
                let (dir, c) = (self.carpeta.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(lee(&dir));
                    c.request_repaint();
                });
                self.lee = Some(rx);
                // Lo normal son milésimas: se espera un poco para que quede en
                // orden con lo que se escriba después.
                if let Ok(p) = self.lee.as_ref()?.recv_timeout(Duration::from_millis(120)) {
                    self.lee = None;
                    return entrega(p, r);
                }
            }
            return None;
        }
        match self.lee.as_ref()?.try_recv() {
            Ok(p) => {
                self.lee = None;
                entrega(p, r)
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.lee = None;
                None
            }
            Err(_) => None,
        }
    }

    /// Después de cada cuadro: lo que egui quiere copiar sale al sistema.
    pub fn sale(&mut self, o: &mut egui::PlatformOutput) {
        let mut marca = !self.marcado;
        o.commands.retain(|c| match c {
            OutputCommand::CopyText(t) => {
                let _ = self.copia.send(Copia::Texto(t.clone()));
                marca = true;
                false
            }
            OutputCommand::CopyImage(i) => {
                let d = i.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
                let _ = self.copia.send(Copia::Imagen(i.width(), i.height(), d));
                false
            }
            _ => true,
        });
        if marca {
            o.commands.push(OutputCommand::CopyText(MARCA.into()));
            self.marcado = true;
        }
    }
}

fn entrega(p: Option<Pegado>, r: &mut egui::RawInput) -> Option<Pegado> {
    match p? {
        Pegado::Texto(t) => {
            r.events.push(Event::Paste(t.replace("\r\n", "\n")));
            None
        }
        p => Some(p),
    }
}

fn una_direccion(t: &str) -> bool {
    let t = t.trim();
    (t.starts_with("http://") || t.starts_with("https://") || t.starts_with("data:image/")) && !t.contains(char::is_whitespace)
}

fn lee(dir: &Path) -> Option<Pegado> {
    let mut p = arboard::Clipboard::new().ok()?;
    if let Ok(v) = p.get().file_list() {
        let v: Vec<_> = v.into_iter().filter(|r| r.is_file()).collect();
        if !v.is_empty() {
            return Some(Pegado::Archivos(v));
        }
    }
    let texto = p.get_text().ok().filter(|t| !t.is_empty());
    // Al copiar una foto en el navegador viene también su dirección; al copiar
    // celdas o texto con formato, también una imagen. Gana lo que se copió.
    if texto.as_ref().is_none_or(|t| t.trim().is_empty() || una_direccion(t))
        && let Ok(i) = p.get_image()
        && let Some(r) = guarda(dir, i)
    {
        return Some(Pegado::Imagen(r));
    }
    texto.map(Pegado::Texto)
}

fn guarda(dir: &Path, i: arboard::ImageData) -> Option<PathBuf> {
    let i = image::RgbaImage::from_raw(i.width as u32, i.height as u32, i.bytes.into_owned())?;
    let r = nombre_nuevo(dir, "png");
    // Sin transparencia pesa menos y se abre en cualquier parte.
    let ok = if i.pixels().all(|p| p.0[3] == 255) { image::DynamicImage::ImageRgba8(i).into_rgb8().save(&r) } else { i.save(&r) };
    ok.ok().map(|_| r)
}

pub fn nombre_nuevo(dir: &Path, ext: &str) -> PathBuf {
    let base = chrono::Local::now().format("%Y%m%d-%H%M%S%3f").to_string();
    (0..).map(|n| dir.join(if n == 0 { format!("{base}.{ext}") } else { format!("{base}-{n}.{ext}") })).find(|r| !r.exists()).expect("siempre hay uno libre")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_texto_copiado_sale_y_queda_la_marca() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Portapapeles::nuevo(d.path().into());
        let mut o = egui::PlatformOutput::default();
        p.sale(&mut o);
        assert!(matches!(&o.commands[..], [OutputCommand::CopyText(t)] if t == MARCA));
        o.commands.clear();
        p.sale(&mut o);
        assert!(o.commands.is_empty());
    }

    #[test]
    fn distingue_una_direccion() {
        assert!(una_direccion(" https://a.com/x.png\n") && !una_direccion("mira https://a.com") && !una_direccion("hola"));
    }

    #[test]
    fn guarda_lo_pegado() {
        let d = tempfile::tempdir().unwrap();
        let i = |a: u8| arboard::ImageData { width: 2, height: 1, bytes: vec![9, 8, 7, 255, 1, 2, 3, a].into() };
        let r = guarda(d.path(), i(255)).unwrap();
        assert_eq!(image::open(&r).unwrap().color(), image::ColorType::Rgb8);
        let r2 = guarda(d.path(), i(10)).unwrap();
        assert!(r2 != r && image::open(&r2).unwrap().to_rgba8().get_pixel(1, 0).0 == [1, 2, 3, 10]);
    }
}
