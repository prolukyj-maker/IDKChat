//! Qué imagen hay de fondo de pantalla. Cada escritorio la guarda a su manera:
//! se le pregunta al que esté, solo cuando la persona lo pide.

use std::path::{Path, PathBuf};

pub fn imagen() -> Result<PathBuf, String> {
    let sirve = |r: &PathBuf| r.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "png", "webp"].contains(&e.to_lowercase().as_str())) && r.is_file();
    // En Windows es una copia sin extensión.
    if let Some(d) = std::env::var_os("APPDATA").filter(|_| cfg!(windows)) {
        let r = PathBuf::from(d).join("Microsoft/Windows/Themes/TranscodedWallpaper");
        return if r.is_file() { Ok(r) } else { Err("no se encontró el fondo de pantalla".into()) };
    }
    let casa = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let config = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| casa.join(".config"), PathBuf::from);
    let escritorio = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    let mut v = vec![];
    if ["gnome", "unity", "budgie", "pantheon"].iter().any(|x| escritorio.contains(x)) {
        let oscuro = corre("gsettings", &["get", "org.gnome.desktop.interface", "color-scheme"]).contains("dark");
        for k in if oscuro { ["picture-uri-dark", "picture-uri"] } else { ["picture-uri", "picture-uri-dark"] } {
            v.extend(rutas(&corre("gsettings", &["get", "org.gnome.desktop.background", k]), &casa));
        }
    } else if escritorio.contains("cinnamon") {
        v.extend(rutas(&corre("gsettings", &["get", "org.cinnamon.desktop.background", "picture-uri"]), &casa));
    } else if escritorio.contains("kde") {
        v.extend(de_clave(&lee(&config.join("plasma-org.kde.plasma.desktop-appletsrc")), "Image", &casa));
    } else if escritorio.contains("xfce") {
        let t = corre("xfconf-query", &["-c", "xfce4-desktop", "-l", "-v"]);
        v.extend(t.lines().filter(|l| l.contains("last-image")).flat_map(|l| rutas(l, &casa)));
    } else {
        // Los que se arman por piezas: primero lo que está puesto ahora mismo.
        for p in ["awww", "swww"] {
            v.extend(corre(p, &["query"]).lines().filter_map(|l| l.split_once("image: ")).flat_map(|x| rutas(x.1, &casa)));
        }
        v.extend(de_swaybg(&casa));
        v.extend(corre("hyprctl", &["hyprpaper", "listactive"]).lines().filter_map(|l| l.split_once('=')).flat_map(|x| rutas(x.1, &casa)));
        v.extend(de_clave(&lee(&config.join("hypr/hyprpaper.conf")), "wallpaper", &casa));
        v.extend(de_clave(&lee(&config.join("waypaper/config.ini")), "wallpaper", &casa));
        v.extend(de_estado(&[casa.join(".cache"), casa.join(".local/state")], &casa));
        v.extend(rutas(&lee(&casa.join(".cache/wal/wal")), &casa));
        v.extend(lee(&casa.join(".fehbg")).split('\'').flat_map(|t| rutas(t, &casa)));
    }
    v.into_iter().find(sirve).ok_or_else(|| "no se encontró el fondo de pantalla. Elige la imagen con «De una imagen…»".into())
}

fn corre(programa: &str, args: &[&str]) -> String {
    std::process::Command::new(programa).args(args).stdin(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}
fn lee(r: &Path) -> String {
    std::fs::read_to_string(r).unwrap_or_default()
}

/// La ruta que haya en ese texto: con comillas, como `file://` o con `~`.
fn rutas(t: &str, casa: &Path) -> Option<PathBuf> {
    let t = t.trim().trim_matches(['\'', '"']);
    if let Some(u) = t.strip_prefix("file://") {
        return Some(sin_porcentajes(u).into());
    }
    if let Some(r) = t.strip_prefix("~/") {
        return Some(casa.join(r));
    }
    // Con algo delante, como «/pantalla/last-image   /ruta».
    let t = t.rsplit_once("  /").map_or(t, |x| &t[t.len() - x.1.len() - 1..]);
    t.starts_with('/').then(|| t.into())
}
/// Lo que siga a `clave =`. En hyprpaper, después de la pantalla y una coma.
fn de_clave(t: &str, clave: &str, casa: &Path) -> Vec<PathBuf> {
    t.lines()
        .filter_map(|l| l.split_once('='))
        .filter(|x| x.0.trim() == clave)
        .filter_map(|x| {
            let v = x.1.trim();
            rutas(v, casa).or_else(|| rutas(v.split_once(',')?.1.trim_start_matches("contain:").trim_start_matches("tile:"), casa))
        })
        .collect()
}
fn sin_porcentajes(t: &str) -> String {
    let b = t.as_bytes();
    let (mut v, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let x = (b[i] == b'%').then(|| t.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        v.push(x.unwrap_or(b[i]));
        i += if x.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&v).into_owned()
}

/// Las barras y escritorios hechos con Quickshell, AGS y parecidos anotan la
/// ruta en `<nombre>/wallpaper/current…` o `path.txt`. Primero la más nueva.
fn de_estado(dirs: &[PathBuf], casa: &Path) -> Vec<PathBuf> {
    let hay = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let mut v: Vec<_> = dirs
        .iter()
        .flat_map(|d| hay(d))
        .flat_map(|d| hay(&d.join("wallpaper")))
        .filter(|r| r.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("current") || n == "path.txt"))
        .filter_map(|r| {
            let m = std::fs::metadata(&r).ok().filter(|m| m.is_file() && m.len() < 4096)?;
            Some((m.modified().ok()?, rutas(&lee(&r), casa)?))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

/// swaybg no contesta preguntas, pero la imagen va en su orden.
fn de_swaybg(casa: &Path) -> Option<PathBuf> {
    std::fs::read_dir("/proc").ok()?.flatten().find_map(|d| {
        let r = d.path();
        if lee(&r.join("comm")).trim() != "swaybg" {
            return None;
        }
        let t = lee(&r.join("cmdline"));
        let mut a = t.split('\0').skip_while(|x| !matches!(*x, "-i" | "--image"));
        a.next()?;
        rutas(a.next()?, casa)
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Con el escritorio de verdad, solo si se pide: `IDKCHAT_FONDO=1`.
    #[test]
    fn el_de_este_equipo() {
        if std::env::var_os("IDKCHAT_FONDO").is_some() {
            let v = crate::aspecto::lee_colores(&imagen().expect("se encuentra")).expect("se entiende");
            assert!(v.len() >= 2);
        }
    }

    // Son los de Linux: en Windows no se pregunta así.
    #[cfg(not(windows))]
    #[test]
    fn cada_escritorio_lo_escribe_distinto() {
        let casa = Path::new("/home/x");
        let r = |t: &str| rutas(t, casa).map(|r| r.to_string_lossy().into_owned());
        assert_eq!(r("'file:///home/x/Mis%20fotos/a%C3%B1o.jpg'\n").as_deref(), Some("/home/x/Mis fotos/año.jpg"));
        assert_eq!(r("~/a.png").as_deref(), Some("/home/x/a.png"));
        assert_eq!(r("/backdrop/screen0/last-image    /usr/a b.jpg").as_deref(), Some("/usr/a b.jpg"));
        assert_eq!(r("nada"), None);
        let c = |t: &str, k: &str| de_clave(t, k, casa).iter().map(|r| r.to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(c("preload = /a.png\nwallpaper = eDP-1,contain:/b.png\nwallpaper=,~/c.jpg", "wallpaper"), ["/b.png", "/home/x/c.jpg"]);
        assert_eq!(c("[x]\nImage=file:///k.jpg\nImageX=/no.jpg", "Image"), ["/k.jpg"]);
        assert_eq!(sin_porcentajes("100%"), "100%");
        let d = tempfile::tempdir().unwrap();
        let w = d.path().join("barra/wallpaper");
        std::fs::create_dir_all(&w).unwrap();
        for (n, t) in [("current_eDP-1", "/fotos/año.jpg"), ("current_eDP-1_name", "año.jpg"), ("otro", "/no.jpg")] {
            std::fs::write(w.join(n), t).unwrap();
        }
        assert_eq!(de_estado(&[d.path().into(), d.path().join("no-existe")], casa), [PathBuf::from("/fotos/año.jpg")]);
    }
}
