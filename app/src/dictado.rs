//! Pasar una nota de voz a texto con el `whisper-cli` que tenga el equipo.
//! Nada se descarga ni sale de aquí: son dos procesos que terminan solos.

use crate::sonido::silencioso;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

pub const PROGRAMA: &str = "whisper-cli";

/// Una transcripción en marcha. Al soltarla se detiene.
pub struct Dictado {
    pub chat: String,
    pub id: String,
    pub rx: Receiver<Result<String, String>>,
    turno: Arc<Turno>,
}
#[derive(Default)]
struct Turno {
    hijo: Mutex<Option<Child>>,
    basta: AtomicBool,
}
impl Drop for Dictado {
    fn drop(&mut self) {
        self.turno.basta.store(true, Ordering::Relaxed);
        if let Some(h) = self.turno.hijo.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = h.kill();
        }
    }
}

impl Dictado {
    pub fn nuevo(chat: String, id: String, voz: PathBuf, programa: PathBuf, modelo: PathBuf, listo: impl Fn() + Send + 'static) -> Dictado {
        let (tx, rx) = channel();
        let turno = Arc::new(Turno::default());
        let t = turno.clone();
        std::thread::spawn(move || {
            let _ = tx.send(t.transcribe(&voz, &programa, &modelo));
            listo();
        });
        Dictado { chat, id, rx, turno }
    }
}

impl Turno {
    fn transcribe(&self, voz: &Path, programa: &Path, modelo: &Path) -> Result<String, String> {
        // El audio que entiende whisper, en una carpeta que solo lee la persona.
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("idkchat-voz-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        privada(&dir).map_err(|e| e.to_string())?;
        let wav = dir.join("voz.wav");
        let r = self
            .corre(Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-i"]).arg(voz).args(["-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"]).arg(&wav), "ffmpeg")
            .and_then(|_| {
                // La mitad del procesador: lo demás tiene que seguir andando.
                let n = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 8);
                self.corre(Command::new(programa).arg("-m").arg(modelo).arg("-f").arg(&wav).args(["-l", "auto", "-nt", "-np", "-t", &n.to_string()]), "whisper")
            });
        let _ = std::fs::remove_dir_all(&dir);
        r.map(|t| limpia(&t))
    }

    fn corre(&self, c: &mut Command, nombre: &str) -> Result<String, String> {
        let mut h = silencioso(c.stdin(Stdio::null()).stdout(Stdio::piped())).spawn().map_err(|e| format!("No se pudo abrir {nombre}: {e}"))?;
        let mut sale = h.stdout.take().ok_or("sin salida")?;
        {
            let mut g = self.hijo.lock().unwrap_or_else(|e| e.into_inner());
            // Si se canceló justo antes, nadie más lo va a detener.
            if self.basta.load(Ordering::Relaxed) {
                let _ = h.kill();
            }
            *g = Some(h);
        }
        let mut t = vec![];
        let _ = sale.read_to_end(&mut t);
        let h = self.hijo.lock().unwrap_or_else(|e| e.into_inner()).take();
        let bien = h.and_then(|mut h| h.wait().ok()).is_some_and(|e| e.success());
        if self.basta.load(Ordering::Relaxed) {
            return Err("cancelado".into());
        }
        if bien { Ok(String::from_utf8_lossy(&t).into_owned()) } else { Err(format!("{nombre} no pudo con ese audio. Revisa el programa y el modelo")) }
    }
}

fn privada(d: &Path) -> std::io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(d)
}

/// Una sola línea seguida, sin marcas de tiempo ni «[BLANK_AUDIO]».
fn limpia(t: &str) -> String {
    t.lines()
        .map(|l| {
            let l = l.trim();
            l.strip_prefix('[').and_then(|r| r.split_once(']')).map_or(l, |x| x.1.trim())
        })
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// El programa elegido o el que esté instalado.
pub fn programa(elegido: Option<&Path>) -> Option<PathBuf> {
    match elegido {
        Some(r) => r.is_file().then(|| r.to_owned()),
        None => crate::sonido::hay(PROGRAMA).then(|| PROGRAMA.into()),
    }
}
/// Los modelos de whisper.cpp empiezan siempre igual.
pub fn es_modelo(r: &Path) -> bool {
    let mut b = [0; 4];
    std::fs::File::open(r).and_then(|mut f| f.read_exact(&mut b)).is_ok() && (&b == b"lmgg" || &b == b"GGUF")
}

#[cfg(test)]
pub mod pruebas {
    #[cfg(unix)]
    use super::*;

    /// Un whisper de mentira: comprueba que le llega el audio que espera.
    #[cfg(unix)]
    pub fn de_mentira(d: &Path, hace: &str) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let (p, m) = (d.join("whisper-cli"), d.join("modelo.bin"));
        std::fs::write(&p, format!("#!/bin/sh\n[ \"$1\" = -m ] && [ \"$(head -c 4 \"$4\")\" = RIFF ] || exit 3\n{hace}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(&m, b"lmgg...").unwrap();
        (p, m)
    }

    #[cfg(unix)]
    #[test]
    fn transcribe_falla_y_se_cancela() {
        let d = tempfile::tempdir().unwrap();
        let voz = d.path().join("v.ogg");
        if !silencioso(Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "sine=d=1", "-c:a", "libopus"]).arg(&voz)).status().is_ok_and(|s| s.success()) {
            return;
        }
        let corre = |hace: &str| {
            let (p, m) = de_mentira(d.path(), hace);
            assert!(es_modelo(&m) && !es_modelo(&p) && programa(Some(&p)).is_some());
            Dictado::nuevo("c".into(), "i".into(), voz.clone(), p, m, || {})
        };
        let espera = std::time::Duration::from_secs(20);
        assert_eq!(corre("printf '\\n [00:00:00.000 --> 00:00:01.000]  Hola,\\n qué más\\n[BLANK_AUDIO]\\n'").rx.recv_timeout(espera).unwrap().as_deref(), Ok("Hola, qué más"));
        assert!(corre("exit 1").rx.recv_timeout(espera).unwrap().is_err());
        // Soltarlo detiene el proceso y no deja nada atrás.
        let x = corre(&format!("echo $$ > '{}'; exec sleep 60", d.path().join("pid").display()));
        let t0 = std::time::Instant::now();
        while !std::fs::read_to_string(d.path().join("pid")).is_ok_and(|t| t.ends_with('\n')) {
            assert!(t0.elapsed() < espera);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let turno = x.turno.clone();
        drop(x);
        while Arc::strong_count(&turno) > 1 {
            assert!(t0.elapsed() < espera, "el hilo termina");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let pid = std::fs::read_to_string(d.path().join("pid")).unwrap();
        assert!(!Path::new("/proc").join(pid.trim()).exists());
    }
}
