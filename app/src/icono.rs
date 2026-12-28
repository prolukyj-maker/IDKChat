//! El icono de la app: IDK, o la imagen que ponga la persona. Sale en la
//! ventana, junto al reloj, en los avisos y en el menú del escritorio.

use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

const IDK: &[u8] = include_bytes!("../recursos/icono.png");
pub const LADO: u32 = 256;

struct Puesto {
    /// Su archivo en la carpeta de datos; vacío, el de IDK.
    nombre: String,
    dibujo: Arc<RgbaImage>,
    /// Sube con cada cambio.
    vez: u64,
}
fn puesto() -> MutexGuard<'static, Puesto> {
    static PUESTO: OnceLock<Mutex<Puesto>> = OnceLock::new();
    PUESTO.get_or_init(|| Mutex::new(Puesto { nombre: String::new(), dibujo: Arc::new(abre(IDK)), vez: 0 })).lock().unwrap_or_else(|e| e.into_inner())
}
fn abre(d: &[u8]) -> RgbaImage {
    image::load_from_memory(d).map(image::DynamicImage::into_rgba8).unwrap_or_default()
}
/// Los bytes de ese icono. Si su archivo ya no está o no se puede ver, IDK.
fn lee(carpeta: Option<&Path>, nombre: &str) -> Vec<u8> {
    let suyo = carpeta.filter(|_| !nombre.is_empty()).and_then(|c| std::fs::read(c.join(nombre)).ok());
    suyo.filter(|d| image::load_from_memory(d).is_ok()).unwrap_or_else(|| IDK.to_vec())
}

/// El que está puesto.
pub fn dibujo() -> Arc<RgbaImage> {
    puesto().dibujo.clone()
}
pub fn vez() -> u64 {
    puesto().vez
}
pub fn para_ventana() -> eframe::egui::IconData {
    let i = dibujo();
    eframe::egui::IconData { width: i.width(), height: i.height(), rgba: i.as_raw().clone() }
}
/// Para enseñarlo en el panel, sin tener que ponerlo.
pub fn muestra(carpeta: Option<&Path>, nombre: &str) -> eframe::egui::ColorImage {
    let i = abre(&lee(carpeta, nombre));
    eframe::egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
}

/// Pone ese. Dice si cambió.
pub fn usa(carpeta: Option<&Path>, nombre: &str) -> bool {
    let mut p = puesto();
    if p.nombre == nombre {
        return false;
    }
    let d = lee(carpeta, nombre);
    *p = Puesto { nombre: nombre.into(), dibujo: Arc::new(abre(&d)), vez: p.vez + 1 };
    if let Some(m) = MENU.get() {
        en_menu(m, &d);
    }
    true
}

/// El archivo de donde lo sacan el menú y los avisos del escritorio. Solo lo
/// dice el programa de verdad: ni la demostración ni las pruebas lo tocan.
static MENU: OnceLock<PathBuf> = OnceLock::new();
pub fn cambia_menu(datos: &Path) {
    let r = if cfg!(windows) { Some(datos.join("icono.png")) } else { datos.parent().map(|d| d.join("icons/hicolor/256x256/apps/idkchat.png")) };
    if let Some(r) = r {
        let _ = MENU.set(r);
    }
}
/// Solo si ya hay uno: es el que dejó el instalador, que al actualizar vuelve a
/// poner a IDK.
fn en_menu(r: &Path, d: &[u8]) {
    if std::fs::read(r).is_ok_and(|ya| ya != d)
        && let Err(e) = crate::aspecto::pon(r, d)
    {
        log::warn!("icono del menú: {e}");
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn sin_su_archivo_vuelve_idk() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("mal.png"), "no es una imagen").unwrap();
        for n in ["", "falta.png", "mal.png"] {
            assert_eq!(lee(Some(d.path()), n), IDK);
        }
        let suyo = crate::imagenes::para_icono(&crate::imagenes::pruebas::gif(3)).unwrap();
        std::fs::write(d.path().join("mio.png"), &suyo).unwrap();
        assert_eq!(lee(Some(d.path()), "mio.png"), suyo);
        assert_eq!(abre(&suyo).dimensions(), (LADO, LADO));
    }

    #[test]
    fn el_menu_solo_cambia_si_estaba_instalado() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().join("idkchat.png");
        en_menu(&r, IDK);
        assert!(!r.exists());
        std::fs::write(&r, "otro").unwrap();
        en_menu(&r, IDK);
        assert_eq!(std::fs::read(&r).unwrap(), IDK);
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1, "no deja restos");
    }
}
