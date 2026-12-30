//! Una sola copia abierta por carpeta de datos, e iniciar con el sistema.
//!
//! Dos copias con la misma sesión se echarían la una a la otra. La segunda le
//! pide a la primera que se muestre y termina.

use crate::fondo::{Buzon, Recado};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub enum Llegada {
    /// Es la única: hay que guardarla mientras el programa viva.
    Primera(Instancia),
    /// Ya había otra, y se le avisó.
    YaEstaba,
}

pub struct Instancia {
    oye: Option<Oido>,
    /// El candado se suelta solo si el programa muere: no quedan restos.
    _candado: std::fs::File,
    enchufe: PathBuf,
}

/// Donde no hay enchufes de Unix se usa un puerto que solo se ve desde este
/// equipo, y su número queda anotado en el archivo del enchufe.
#[cfg(unix)]
type Oido = std::os::unix::net::UnixListener;
#[cfg(not(unix))]
type Oido = std::net::TcpListener;

#[cfg(unix)]
fn pon_oido(enchufe: &Path) -> std::io::Result<Oido> {
    Oido::bind(enchufe)
}
#[cfg(not(unix))]
fn pon_oido(enchufe: &Path) -> std::io::Result<Oido> {
    let o = Oido::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    std::fs::write(enchufe, o.local_addr()?.port().to_string())?;
    Ok(o)
}

#[cfg(unix)]
fn toca(enchufe: &Path) -> std::io::Result<impl std::io::Write> {
    std::os::unix::net::UnixStream::connect(enchufe)
}
#[cfg(not(unix))]
fn toca(enchufe: &Path) -> std::io::Result<impl std::io::Write> {
    let p: u16 = std::fs::read_to_string(enchufe)?.trim().parse().map_err(std::io::Error::other)?;
    std::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, p))
}

/// `datos` distingue unas copias de otras. `enlace`: lo que hay que abrir, por
/// si ya hay otra que lo haga.
pub fn llega(dir: &Path, datos: &Path, enlace: Option<&str>) -> std::io::Result<Llegada> {
    use std::hash::{Hash, Hasher};
    // La primera vez, y con la demostración, puede no estar.
    std::fs::create_dir_all(dir)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::path::absolute(datos)?.hash(&mut h);
    let base = dir.join(format!("idkchat-{:016x}", h.finish()));
    let candado = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(base.with_extension("candado"))?;
    let enchufe = base.with_extension("sock");
    match candado.try_lock() {
        Ok(()) => {
            let _ = std::fs::remove_file(&enchufe);
            let oye = Some(pon_oido(&enchufe)?);
            Ok(Llegada::Primera(Instancia {
                oye,
                _candado: candado,
                enchufe,
            }))
        }
        Err(std::fs::TryLockError::WouldBlock) => {
            llama(&enchufe, enlace)?;
            Ok(Llegada::YaEstaba)
        }
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

fn llama(enchufe: &Path, enlace: Option<&str>) -> std::io::Result<()> {
    // La otra puede estar todavía arrancando.
    let mut r = Ok(());
    for _ in 0..20 {
        match toca(enchufe) {
            Ok(mut o) => return o.write_all(enlace.unwrap_or_default().as_bytes()),
            Err(e) => r = Err(e),
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    r
}

impl Instancia {
    /// Desde ahora, abrir otra copia muestra esta.
    pub fn atiende(&mut self, buzon: Buzon) {
        if let Some(o) = self.oye.take() {
            std::thread::spawn(move || {
                for c in o.incoming().flatten() {
                    // Conectarse ya es el recado; si además trae algo, es un
                    // enlace. Quien se quede callado no detiene a los demás.
                    let _ = c.set_read_timeout(Some(std::time::Duration::from_secs(1)));
                    let mut t = vec![];
                    let _ = c.take(crate::enlaces::TOPE as u64 + 1).read_to_end(&mut t);
                    buzon.manda(match String::from_utf8(t) {
                        Ok(t) if !t.is_empty() => Recado::Enlace(t),
                        _ => Recado::Abrir,
                    });
                }
            });
        }
    }
}
impl Drop for Instancia {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.enchufe);
    }
}

/// Dónde poner el enchufe: una carpeta del usuario que se vacía al reiniciar.
pub fn carpeta(datos: &Path) -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_dir()).unwrap_or_else(|| datos.to_owned())
}

// ── Iniciar con el sistema ───────────────────────────────────────────────

#[cfg(not(windows))]
fn archivo_inicio() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let c = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(c.join("autostart").join("idkchat.desktop"))
}

/// `None` si en este sistema no se sabe hacer.
#[cfg(windows)]
pub fn inicia_solo() -> Option<bool> {
    Some(crate::win::inicia_solo("IDKChat"))
}
#[cfg(windows)]
pub fn pon_inicio(si: bool) -> std::io::Result<()> {
    crate::win::pon_inicio("IDKChat", si, &std::env::current_exe()?)
}
#[cfg(not(windows))]
pub fn inicia_solo() -> Option<bool> {
    archivo_inicio().map(|a| a.is_file())
}
#[cfg(not(windows))]
pub fn pon_inicio(si: bool) -> std::io::Result<()> {
    let a = archivo_inicio().ok_or(std::io::ErrorKind::Unsupported)?;
    pon_inicio_en(&a, si, &std::env::current_exe()?)
}

#[cfg_attr(windows, allow(dead_code))]
fn pon_inicio_en(a: &Path, si: bool, programa: &Path) -> std::io::Result<()> {
    if !si {
        return match std::fs::remove_file(a) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(d) = a.parent() {
        std::fs::create_dir_all(d)?;
    }
    // Las comillas y los signos especiales de una ruta rara van escapados.
    let p: String = programa.to_string_lossy().chars().flat_map(|c| match c {
        '"' | '`' | '$' | '\\' => vec!['\\', '\\', c],
        '%' => vec!['%', '%'],
        c => vec![c],
    }).collect();
    std::fs::write(a, format!("[Desktop Entry]\nType=Application\nName=IDKChat\nComment=WhatsApp de escritorio\nExec=\"{p}\" --oculto\nIcon=idkchat\nX-GNOME-Autostart-enabled=true\n"))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_segunda_llama_a_la_primera() {
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::Builder::new().tempdir_in(t.path()).unwrap();
        std::fs::remove_dir(d.path()).unwrap();
        let datos = d.path().join("datos");
        let Llegada::Primera(mut a) = llega(d.path(), &datos, None).unwrap() else { panic!("no había otra") };
        let m = crate::fondo::Memoria::nueva(idkchat_motor::Motor::demo(), Default::default());
        a.atiende(m.buzon.clone());
        assert!(matches!(llega(d.path(), &datos, None).unwrap(), Llegada::YaEstaba));
        assert_eq!(m.recados.recv_timeout(std::time::Duration::from_secs(2)), Ok(Recado::Abrir));
        // Con un enlace, lo abre la primera.
        let u = "whatsapp://send?phone=573001234567&text=ma%C3%B1ana";
        assert!(matches!(llega(d.path(), &datos, Some(u)).unwrap(), Llegada::YaEstaba));
        assert_eq!(m.recados.recv_timeout(std::time::Duration::from_secs(2)), Ok(Recado::Enlace(u.into())));
        // Otra carpeta de datos es otra cuenta: no estorba.
        assert!(matches!(llega(d.path(), &d.path().join("otros"), None).unwrap(), Llegada::Primera(_)));
        drop(a);
        assert!(matches!(llega(d.path(), &datos, None).unwrap(), Llegada::Primera(_)));
    }

    #[test]
    fn inicio_con_el_sistema() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("autostart/idkchat.desktop");
        pon_inicio_en(&a, true, Path::new("/opt/mis cosas/idk$chat")).unwrap();
        assert!(std::fs::read_to_string(&a).unwrap().contains("Exec=\"/opt/mis cosas/idk\\\\$chat\" --oculto\n"));
        pon_inicio_en(&a, false, Path::new("x")).unwrap();
        pon_inicio_en(&a, false, Path::new("x")).unwrap();
        assert!(!a.exists());
    }
}
