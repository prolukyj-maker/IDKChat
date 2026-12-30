//! Saber si salió otra versión y ponerla.
//!
//! Se le pregunta a GitHub por la última estable. Para instalarla se usa el
//! instalador que viene dentro de este mismo programa, no uno bajado: él baja
//! la versión, comprueba su SHA-256 y que arranque antes de cambiar nada.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const REPO: &str = "prolukyj-maker/IDKChat";
/// Cada cuánto se mira solo, en segundos, y cuánto se espera si no se pudo.
pub const CADA: i64 = 12 * 3600;
pub const OTRA_VEZ: i64 = 3600;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version(u32, u32, u32);
impl Version {
    /// «v1.2.3» o «1.2.3». Las de prueba, como «1.2.3-beta», no cuentan.
    pub fn lee(t: &str) -> Option<Version> {
        let mut p = t.strip_prefix('v').unwrap_or(t).split('.').map(|x| if x.bytes().all(|b| b.is_ascii_digit()) { x.parse().ok() } else { None });
        let v = Version(p.next()??, p.next()??, p.next()??);
        p.next().is_none().then_some(v)
    }
    /// Esta.
    pub fn propia() -> Version {
        Self::lee(env!("CARGO_PKG_VERSION")).expect("la versión de Cargo.toml es x.y.z")
    }
    /// Dónde se lee qué cambió.
    pub fn pagina(self) -> String {
        format!("https://github.com/{REPO}/releases/tag/v{self}")
    }
}
impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Para probar sin publicar: una carpeta con `latest` y los archivos, la misma
/// variable que entienden los instaladores.
fn origen() -> Option<String> {
    std::env::var("IDKCHAT_ORIGEN").ok().filter(|o| !o.is_empty())
}

/// La última versión publicada. Tarda: va en su propio hilo.
pub fn mira() -> Result<Version, String> {
    mira_en(&origen().map_or_else(|| format!("https://api.github.com/repos/{REPO}/releases/latest"), |o| format!("{o}/latest")))
}
fn mira_en(url: &str) -> Result<Version, String> {
    const NO: &str = "No se pudo preguntar por versiones nuevas. Revisa tu internet y prueba otra vez.";
    let a: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into();
    let mut r = a.get(url).header("User-Agent", "IDKChat").header("Accept", "application/vnd.github+json").call().map_err(|e| {
        log::info!("versiones: {e}");
        match e {
            // Desde una red compartida, GitHub solo contesta unas veces por hora.
            ureq::Error::StatusCode(403 | 429) => "GitHub pide esperar un rato antes de volver a preguntar.",
            _ => NO,
        }
    })?;
    let t = r.body_mut().with_config().limit(1 << 20).read_to_string().map_err(|_| NO)?;
    lee_respuesta(&t).ok_or_else(|| NO.into())
}
fn lee_respuesta(t: &str) -> Option<Version> {
    let v: serde_json::Value = serde_json::from_str(t).ok()?;
    if v["draft"].as_bool() == Some(true) || v["prerelease"].as_bool() == Some(true) {
        // No hay ninguna estable más nueva que ofrecer.
        return Some(Version(0, 0, 0));
    }
    Version::lee(v["tag_name"].as_str()?)
}

/// Dónde deja el instalador el programa.
pub fn destino() -> Option<PathBuf> {
    if cfg!(windows) {
        Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Programs\idkchat-rs\IDKChat.exe"))
    } else {
        Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/bin/idkchat"))
    }
}
/// Este programa lo puso el instalador, así que él puede cambiarlo. Una copia
/// compilada o puesta a mano en otra parte no se toca.
pub fn se_puede() -> bool {
    let Ok(yo) = std::env::current_exe() else { return false };
    cfg!(all(target_arch = "x86_64", any(target_os = "linux", windows))) && destino().is_some_and(|d| es(&yo, &d))
}
fn es(yo: &Path, destino: &Path) -> bool {
    // Linux lo dice así si el archivo se cambió con el programa abierto.
    let yo = yo.to_string_lossy();
    let yo = Path::new(yo.strip_suffix(" (deleted)").unwrap_or(&yo));
    let real = |r: &Path| std::fs::canonicalize(r).unwrap_or_else(|_| r.to_owned());
    real(yo) == real(destino)
}

/// Baja e instala esa versión. En Linux, al volver bien ya está puesta y falta
/// abrirla. En Windows el instalador cierra este programa y lo abre él mismo:
/// si esto vuelve, es que no se pudo.
pub fn instala(v: Version) -> Result<(), String> {
    let origen = origen().unwrap_or_else(|| format!("https://github.com/{REPO}/releases/download/v{v}"));
    if cfg!(windows) { en_windows(&origen) } else { en_linux(v, &origen, &destino().ok_or("No se sabe cuál es tu carpeta personal.")?) }
}

fn en_linux(v: Version, origen: &str, destino: &Path) -> Result<(), String> {
    en_linux_con(v, origen, destino, &[])
}
fn en_linux_con(v: Version, origen: &str, destino: &Path, entorno: &[(&str, &Path)]) -> Result<(), String> {
    let mut c = Command::new("bash");
    c.envs(entorno.iter().copied()).arg("-s").env("IDKCHAT_ORIGEN", origen).env("IDKCHAT_SIMPLE", "1").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut h = c.spawn().map_err(|e| format!("No se pudo correr el instalador: {e}"))?;
    if let Some(mut e) = h.stdin.take() {
        let _ = e.write_all(include_bytes!("../../instalar.sh"));
    }
    let mut dice = String::new();
    if let Some(e) = h.stderr.take() {
        let _ = e.take(64 * 1024).read_to_string(&mut dice);
    }
    if !h.wait().is_ok_and(|s| s.success()) {
        return Err(que_dijo(&dice));
    }
    // El instalador ya probó que arranca. Esto, que sea la que se ofreció.
    let o = Command::new(destino).arg("--version").stdin(Stdio::null()).output().map_err(|e| format!("Se instaló, pero no arranca: {e}"))?;
    if String::from_utf8_lossy(&o.stdout).trim() != format!("IDKChat {v}") {
        return Err(format!("Se instaló, pero no es la {v}. Baja la versión desde su página."));
    }
    Ok(())
}

fn en_windows(origen: &str) -> Result<(), String> {
    let d = std::env::temp_dir().join(format!("idkchat-actualiza-{}", std::process::id()));
    let guion = d.join("instalar.ps1");
    // Con la marca, para que PowerShell 5 lea bien las tildes.
    let texto = [b"\xEF\xBB\xBF".as_slice(), b"[Console]::OutputEncoding = [Text.Encoding]::UTF8\r\n", include_bytes!("../../instalar.ps1")].concat();
    std::fs::create_dir_all(&d).and_then(|()| std::fs::write(&guion, texto)).map_err(|e| format!("No se pudo preparar el instalador: {e}"))?;
    let mut c = Command::new("powershell.exe");
    crate::sonido::silencioso(&mut c).args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(&guion).env("IDKCHAT_ORIGEN", origen).stdin(Stdio::null());
    // A un archivo y no a una tubería: este programa se cierra antes que él.
    let salida = d.join("salida.txt");
    let f = std::fs::File::create(&salida).map_err(|e| e.to_string())?;
    let _ = c.stdout(f).status().map_err(|e| format!("No se pudo correr el instalador: {e}"))?;
    let dice = std::fs::read(&salida).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&d);
    Err(que_dijo(&dice))
}

/// Lo que explicó el instalador, corto.
fn que_dijo(t: &str) -> String {
    let v: Vec<&str> = t.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let t: String = v[v.len().saturating_sub(3)..].join(" ").chars().take(300).collect();
    if t.is_empty() { "El instalador no terminó. Sigues con la versión de antes.".into() } else { t }
}

/// Deja este proceso y pone en su lugar el programa recién instalado, con las
/// mismas opciones. Solo vuelve si no se pudo.
#[cfg(unix)]
pub fn reabre() -> std::io::Error {
    use std::os::unix::process::CommandExt;
    let Some(d) = destino() else { return std::io::Error::other("sin carpeta personal") };
    crate::grafica::limpia(&mut Command::new(d)).args(std::env::args_os().skip(1).take_while(|a| a != "--enlace").filter(|a| a != "--oculto")).exec()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn versiones() {
        let v = |t| Version::lee(t);
        assert!(v("v1.10.0") > v("1.9.9") && v("2.0.0") > v("v1.99.99") && v("v1.0.0") == Some(Version(1, 0, 0)));
        for t in ["", "v", "1.2", "1.2.3.4", "1.2.3-beta", "v1.+2.3", "1..3", "../1.2.3", "1.2.99999999999"] {
            assert_eq!(v(t), None, "{t}");
        }
        assert_eq!(Version::propia().to_string(), env!("CARGO_PKG_VERSION"));
        assert_eq!(lee_respuesta(r#"{"tag_name":"v1.2.3","draft":false,"prerelease":false}"#), v("1.2.3"));
        assert!(lee_respuesta(r#"{"tag_name":"v9.0.0","prerelease":true}"#).unwrap() < Version::propia());
        assert_eq!(lee_respuesta(r#"{"message":"Not Found"}"#), None);
        assert_eq!(lee_respuesta("<html>"), None);
    }

    #[test]
    fn solo_la_del_instalador() {
        let d = Path::new("/casa/ana/.local/bin/idkchat");
        assert!(es(d, d) && es(Path::new("/casa/ana/.local/bin/idkchat (deleted)"), d));
        assert!(!es(Path::new("/casa/ana/idkchat-rs/target/release/idkchat"), d));
        assert!(!se_puede(), "el programa de las pruebas no es el instalado");
    }

    #[test]
    fn lo_que_dijo_el_instalador() {
        assert_eq!(que_dijo("\n  La descarga llegó dañada: no se instaló nada.\n\n"), "La descarga llegó dañada: no se instaló nada.");
        assert!(que_dijo("").contains("versión de antes") && que_dijo(&"x".repeat(9000)).len() == 300);
    }

    /// Todo de verdad menos GitHub: el servidor es de aquí, la carpeta
    /// personal es una de paso y el programa nuevo, un guion que dice su versión.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn mira_baja_comprueba_e_instala() {
        use std::io::{BufRead, BufReader};
        use std::os::unix::fs::PermissionsExt;
        let hay = |p: &str| Command::new("sh").args(["-c", &format!("command -v {p}")]).stdout(Stdio::null()).status().is_ok_and(|s| s.success());
        if !["bash", "curl", "tar", "sha256sum"].into_iter().all(hay) {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let (dist, casa) = (d.path().join("dist"), d.path().join("casa"));
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::create_dir_all(casa.join(".local/bin")).unwrap();
        let sh = |t: &str| assert!(Command::new("sh").args(["-ec", t]).current_dir(&dist).status().unwrap().success());
        std::fs::write(dist.join("idkchat"), "#!/bin/sh\necho 'IDKChat 9.8.7'\n").unwrap();
        std::fs::write(dist.join("idkchat.png"), "png").unwrap();
        std::fs::write(dist.join("latest"), r#"{"tag_name":"v9.8.7","draft":false,"prerelease":false}"#).unwrap();
        sh("chmod +x idkchat; tar -czf idkchat-linux-x86_64.tar.gz idkchat idkchat.png; sha256sum idkchat-linux-x86_64.tar.gz > SHA256SUMS");
        // Un servidor de los de antes, con lo justo.
        let oye = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", oye.local_addr().unwrap());
        let sirve = dist.clone();
        std::thread::spawn(move || {
            for c in oye.incoming() {
                let Ok(mut c) = c else { return };
                let mut l = BufReader::new(c.try_clone().unwrap()).lines().map_while(Result::ok).take_while(|l| !l.is_empty());
                let que = l.next().unwrap_or_default().split(' ').nth(1).unwrap_or("/").trim_start_matches('/').to_owned();
                l.for_each(drop);
                let (n, b) = std::fs::read(sirve.join(que)).map_or(("404 No", vec![]), |b| ("200 OK", b));
                let _ = write!(c, "HTTP/1.1 {n}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).and_then(|()| c.write_all(&b));
            }
        });
        let v = mira_en(&format!("{base}/latest")).unwrap();
        assert_eq!(v, Version(9, 8, 7));
        assert!(mira_en(&format!("{base}/nada")).is_err());

        let bin = casa.join(".local/bin/idkchat");
        // Con otra carpeta personal: el guion la lee de su entorno.
        let corre = |origen: &str| en_linux_con(v, origen, &bin, &[("HOME", &casa), ("XDG_DATA_HOME", &casa.join("datos")), ("XDG_CONFIG_HOME", &casa.join("conf"))]);
        let viejo = "#!/bin/sh\necho 'IDKChat 1.0.0'\n";
        let pon_viejo = || {
            std::fs::write(&bin, viejo).unwrap();
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        // Alterada, cortada o que no arranca: queda la de antes, entera.
        pon_viejo();
        let sumas = std::fs::read(dist.join("SHA256SUMS")).unwrap();
        std::fs::write(dist.join("SHA256SUMS"), format!("{}  idkchat-linux-x86_64.tar.gz\n", "0".repeat(64))).unwrap();
        assert!(corre(&base).unwrap_err().contains("dañada"));
        assert_eq!(std::fs::read_to_string(&bin).unwrap(), viejo);
        std::fs::write(dist.join("SHA256SUMS"), &sumas).unwrap();
        assert!(corre(&format!("{base}/no-esta")).unwrap_err().contains("No se pudo bajar"));
        assert_eq!(std::fs::read_to_string(&bin).unwrap(), viejo);
        let bueno = std::fs::read(dist.join("idkchat-linux-x86_64.tar.gz")).unwrap();
        sh("printf '#!/bin/sh\\nexit 1\\n' > idkchat; tar -czf idkchat-linux-x86_64.tar.gz idkchat idkchat.png; sha256sum idkchat-linux-x86_64.tar.gz > SHA256SUMS");
        assert!(corre(&base).unwrap_err().contains("no arranca"));
        assert_eq!(std::fs::read_to_string(&bin).unwrap(), viejo);
        // Y la buena.
        std::fs::write(dist.join("idkchat-linux-x86_64.tar.gz"), bueno).unwrap();
        std::fs::write(dist.join("SHA256SUMS"), sumas).unwrap();
        assert_eq!(corre(&base), Ok(()));
        assert!(std::fs::read_to_string(&bin).unwrap().contains("9.8.7"));
        assert_eq!(std::fs::read_dir(bin.parent().unwrap()).unwrap().count(), 1, "sin restos al lado");
    }
}
