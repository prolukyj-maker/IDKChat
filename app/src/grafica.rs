//! Con qué tarjeta se dibuja. En un portátil con dos, la ventana usa la que
//! mueve la pantalla, pero al arrancar se cargan los controladores de ambas:
//! el de NVIDIA son unos 100 MB que después nadie usa.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const VAR: &str = "__EGL_VENDOR_LIBRARY_FILENAMES";
static PUESTA: AtomicBool = AtomicBool::new(false);

/// Deja fuera el controlador de NVIDIA si esa tarjeta no mueve ninguna
/// pantalla. Hay que llamarla antes de crear hilos.
pub fn elige() {
    const MESA: &str = "/usr/share/glvnd/egl_vendor.d/50_mesa.json";
    // Si la persona ya eligió, manda ella.
    let ya = [VAR, "__EGL_VENDOR_LIBRARY_DIRS", "__NV_PRIME_RENDER_OFFLOAD", "__GLX_VENDOR_LIBRARY_NAME", "DRI_PRIME"].iter().any(|v| std::env::var_os(v).is_some());
    if cfg!(target_os = "linux") && !ya && Path::new(MESA).is_file() && sobra_nvidia(Path::new("/sys/class/drm")) {
        // SAFETY: todavía hay un solo hilo.
        unsafe { std::env::set_var(VAR, MESA) };
        PUESTA.store(true, Relaxed);
    }
}

/// Lo que se abre desde aquí (un reproductor, un juego) elige por su cuenta.
pub fn limpia(c: &mut Command) -> &mut Command {
    if PUESTA.load(Relaxed) { c.env_remove(VAR) } else { c }
}

/// Hay una NVIDIA sin ninguna pantalla, y otra tarjeta que sí tiene. Ante la
/// duda, no.
fn sobra_nvidia(drm: &Path) -> bool {
    let nombres: Vec<String> = std::fs::read_dir(drm).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
    let (mut nvidia, mut otra) = (false, false);
    for t in nombres.iter().filter(|n| n.starts_with("card") && !n.contains('-')) {
        let Ok(c) = std::fs::canonicalize(drm.join(t).join("device/driver")) else { continue };
        let salida = format!("{t}-");
        let pantalla = nombres.iter().filter(|n| n.starts_with(&salida)).any(|n| std::fs::read_to_string(drm.join(n).join("status")).is_ok_and(|s| s.trim() == "connected"));
        let principal = std::fs::read_to_string(drm.join(t).join("device/boot_vga")).is_ok_and(|s| s.trim() == "1");
        match c.file_name().and_then(|n| n.to_str()) {
            Some("nvidia") if pantalla || principal => return false,
            Some("nvidia") => nvidia = true,
            Some("i915" | "xe" | "amdgpu") => otra |= pantalla,
            _ => {}
        }
    }
    nvidia && otra
}

#[cfg(all(test, target_os = "linux"))]
mod pruebas {
    use super::*;

    #[test]
    fn la_nvidia_solo_sobra_si_no_mueve_nada() {
        // (controlador, es la principal, pantallas)
        let caso = |v: &[(&str, bool, &[&str])]| {
            let d = tempfile::tempdir().unwrap();
            for (i, (driver, principal, salidas)) in v.iter().enumerate() {
                let (c, r) = (d.path().join(format!("card{i}")), d.path().join("bus").join(driver));
                std::fs::create_dir_all(c.join("device")).unwrap();
                std::fs::create_dir_all(&r).unwrap();
                std::os::unix::fs::symlink(&r, c.join("device/driver")).unwrap();
                std::fs::write(c.join("device/boot_vga"), if *principal { "1\n" } else { "0\n" }).unwrap();
                for (n, s) in salidas.iter().enumerate() {
                    let p = d.path().join(format!("card{i}-DP-{n}"));
                    std::fs::create_dir_all(&p).unwrap();
                    std::fs::write(p.join("status"), format!("{s}\n")).unwrap();
                }
            }
            sobra_nvidia(d.path())
        };
        let (si, no) = (&["disconnected", "connected"][..], &["disconnected"][..]);
        assert!(caso(&[("nvidia", false, no), ("i915", true, si)]));
        assert!(caso(&[("amdgpu", true, si), ("nvidia", false, &[])]));
        assert!(!caso(&[("nvidia", false, si), ("i915", true, si)]), "mueve una pantalla");
        assert!(!caso(&[("nvidia", true, no), ("i915", false, si)]), "es la principal");
        assert!(!caso(&[("nvidia", false, no), ("i915", true, no)]), "no se sabe cuál mueve la pantalla");
        assert!(!caso(&[("nvidia", true, si)]) && !caso(&[("i915", true, si)]) && !caso(&[]));
    }
}
