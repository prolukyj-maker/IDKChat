//! Achicar lo que pesa demasiado para enviarse. Lo pide la persona con un
//! botón, va por su cuenta en otro hilo y se puede cancelar.

use crate::externo::{SEGURO, lee_ficha};
use crate::{Emisor, Evento, TOPE_ARCHIVO};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

const VIDEO: [&str; 13] = ["mp4", "mov", "mkv", "webm", "avi", "m4v", "mpg", "mpeg", "3gp", "ts", "wmv", "flv", "gif"];
const AUDIO: [&str; 7] = ["mp3", "m4a", "ogg", "opus", "wav", "flac", "aac"];
const IMAGEN: [&str; 7] = ["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff"];

fn es(ruta: &Path, v: &[&str]) -> bool {
    ruta.extension().and_then(|e| e.to_str()).is_some_and(|e| v.contains(&e.to_ascii_lowercase().as_str()))
}

/// Un documento o un .zip no se pueden achicar sin dañarlos.
pub fn se_comprime(ruta: &Path) -> bool {
    es(ruta, &VIDEO) || es(ruta, &AUDIO) || es(ruta, &IMAGEN)
}

#[derive(Default)]
pub(crate) struct Corte {
    pub(crate) ya: bool,
    hijo: Option<Child>,
}

/// Qué se está haciendo.
#[derive(PartialEq)]
pub(crate) enum Clave {
    Achicar(PathBuf),
    Sticker(u64),
}

struct Trabajo {
    clave: Clave,
    corte: Arc<Mutex<Corte>>,
    hilo: std::thread::JoinHandle<()>,
}

impl Trabajo {
    fn corta(&self) {
        let mut c = self.corte.lock().unwrap_or_else(|e| e.into_inner());
        c.ya = true;
        if let Some(h) = &mut c.hijo {
            let _ = h.kill();
        }
    }
}

#[derive(Default)]
pub(crate) struct Taller(Vec<Trabajo>);

impl Taller {
    pub(crate) fn empieza(&mut self, ruta: PathBuf, dir: PathBuf, tx: Emisor) {
        let r = ruta.clone();
        self.pon(Clave::Achicar(ruta), move |c| {
            let res = comprime(&r, &dir, TOPE_ARCHIVO, c, &|por| tx.manda(Evento::Comprimiendo { ruta: r.clone(), por }));
            // Si se canceló, a nadie le importa cómo terminó.
            if c.lock().unwrap_or_else(|e| e.into_inner()).ya {
                if let Ok(a) = res {
                    let _ = std::fs::remove_file(a);
                }
                return;
            }
            tx.manda(Evento::Comprimido { ruta: r, res });
        });
    }
    /// Lo hace en otro hilo. Si ya se estaba haciendo, empieza de nuevo.
    pub(crate) fn pon(&mut self, clave: Clave, f: impl FnOnce(&Mutex<Corte>) + Send + 'static) {
        self.deja(&clave);
        self.0.retain(|t| !t.hilo.is_finished());
        let corte = Arc::new(Mutex::new(Corte::default()));
        let c = corte.clone();
        self.0.push(Trabajo { clave, corte, hilo: std::thread::spawn(move || f(&c)) });
    }
    pub(crate) fn deja(&self, clave: &Clave) {
        self.0.iter().filter(|t| t.clave == *clave).for_each(Trabajo::corta);
    }
}

/// Al salir no queda ningún FFmpeg trabajando ni archivos a medias.
impl Drop for Taller {
    fn drop(&mut self) {
        self.0.iter().for_each(Trabajo::corta);
        for t in self.0.drain(..) {
            let _ = t.hilo.join();
        }
    }
}

pub(crate) fn programa(nombre: &str) -> Command {
    let mut c = Command::new(nombre);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c.stdin(Stdio::null()).stderr(Stdio::null());
    c
}

/// Lo que cabe en `tope`: (bits de imagen, bits de sonido, lado corto).
fn reparte(tope: u64, segundos: u32) -> Option<(u64, u64, u32)> {
    // Un margen para la envoltura del archivo.
    let total = tope * 8 * 92 / 100 / u64::from(segundos.max(1));
    let audio = if total < 400_000 { 48_000 } else { 96_000 };
    let video = total.saturating_sub(audio).min(8_000_000);
    let lado = match video {
        2_500_000.. => 1080,
        1_200_000.. => 720,
        450_000.. => 480,
        100_000.. => 360,
        _ => return None,
    };
    Some((video, audio, lado))
}

/// Un nombre que nadie esté usando, ya reservado.
fn reserva(dir: &Path, ruta: &Path, ext: &str) -> Result<PathBuf, String> {
    let base = ruta.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archivo".into());
    for i in 0..1000 {
        let r = dir.join(if i == 0 { format!("{base}.{ext}") } else { format!("{base} ({i}).{ext}") });
        match std::fs::File::create_new(&r) {
            Ok(_) => return Ok(r),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("No se pudo comprimir: {e}")),
        }
    }
    Err("No se pudo comprimir: hay demasiados con ese nombre".into())
}

fn comprime(ruta: &Path, dir: &Path, tope: u64, corte: &Mutex<Corte>, avance: &dyn Fn(u32)) -> Result<PathBuf, String> {
    let s = programa("ffprobe")
        .args(["-v", "error", SEGURO[0], SEGURO[1], "-show_entries", "stream=codec_type,width,height:stream_side_data=rotation:format=duration", "-of", "json", "-i"])
        .arg(ruta)
        .output()
        .map_err(|_| "Para comprimir instala ffmpeg".to_owned())?;
    let f = lee_ficha(&s.stdout).filter(|_| s.status.success()).ok_or("Ese archivo no se puede leer para comprimirlo")?;
    let sin_duracion = || "Ese archivo no dice cuánto dura y no se puede comprimir".to_owned();
    let texto = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let (args, ext) = if es(ruta, &IMAGEN) {
        (texto(&["-frames:v", "1", "-vf", "scale=w='min(iw,4096)':h='min(ih,4096)':force_original_aspect_ratio=decrease", "-q:v", "3"]), "jpg")
    } else if f.segundos == 0 {
        return Err(sin_duracion());
    } else if es(ruta, &AUDIO) || f.ancho == 0 {
        let bits = (tope * 8 * 92 / 100 / u64::from(f.segundos)).min(128_000);
        if bits < 16_000 {
            return Err("Dura demasiado para caber en 64 MB: envíalo por partes".into());
        }
        (texto(&["-map", "0:a:0", "-map_metadata", "-1", "-c:a", "aac", "-b:a", &bits.to_string(), "-ac", if bits < 64_000 { "1" } else { "2" }, "-movflags", "+faststart"]), "m4a")
    } else {
        let (v, a, lado) = reparte(tope, f.segundos).ok_or("Dura demasiado para caber en 64 MB: envíalo por partes")?;
        let largo = lado * 16 / 9;
        let escala = format!("scale=w='min(iw,if(gt(iw,ih),{largo},{lado}))':h='min(ih,if(gt(iw,ih),{lado},{largo}))':force_original_aspect_ratio=decrease:force_divisible_by=2,setsar=1,fps=30");
        let (v, a) = (v.to_string(), a.to_string());
        // Buena calidad si cabe; `maxrate` es lo que asegura el peso.
        (
            texto(&[
                "-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn", "-map_metadata", "-1", "-vf", &escala, "-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-maxrate", &v, "-bufsize", &v,
                "-profile:v", "high", "-level:v", "4.0", "-pix_fmt", "yuv420p", "-video_track_timescale", "30000", "-c:a", "aac", "-b:a", &a, "-ar", "48000", "-ac", "2", "-movflags", "+faststart",
            ]),
            "mp4",
        )
    };
    let destino = reserva(dir, ruta, ext)?;
    let r = corre(&[], ruta, &args, &destino, f.segundos, corte, avance).and_then(|()| match std::fs::metadata(&destino).map(|m| m.len()) {
        Ok(n) if n > 0 && n <= tope => Ok(destino.clone()),
        Ok(n) if n > tope => Err("Ni comprimido cabe en 64 MB".into()),
        _ => Err("No se pudo comprimir".into()),
    });
    if r.is_err() {
        let _ = std::fs::remove_file(&destino);
    }
    r
}

/// FFmpeg de `ruta` a `destino`, contando cuánto lleva de 0 a 99.
pub(crate) fn corre(antes_de: &[&str], ruta: &Path, args: &[String], destino: &Path, segundos: u32, corte: &Mutex<Corte>, avance: &dyn Fn(u32)) -> Result<(), String> {
    let salida = {
        let mut c = corte.lock().unwrap_or_else(|e| e.into_inner());
        if c.ya {
            return Err("Cancelado".into());
        }
        let mut h = programa("ffmpeg")
            .args(["-v", "error", "-nostdin", "-nostats", "-progress", "pipe:1", "-y", SEGURO[0], SEGURO[1]])
            .args(antes_de)
            .arg("-i")
            .arg(ruta)
            .args(args)
            .arg(destino)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| "Para esto instala ffmpeg".to_owned())?;
        let s = h.stdout.take().ok_or("ffmpeg sin salida")?;
        c.hijo = Some(h);
        s
    };
    let mut antes = 0;
    for l in std::io::BufReader::new(salida).lines().map_while(Result::ok) {
        let Some(us) = l.strip_prefix("out_time_us=").and_then(|t| t.parse::<u64>().ok()) else { continue };
        let por = (us / 10_000 / u64::from(segundos.max(1))).min(99) as u32;
        if por > antes {
            antes = por;
            avance(por);
        }
    }
    // Ya cerró su salida: terminar es cosa de nada.
    let bien = corte.lock().unwrap_or_else(|e| e.into_inner()).hijo.take().is_some_and(|mut h| h.wait().is_ok_and(|s| s.success()));
    if bien { Ok(()) } else { Err("FFmpeg no pudo con ese archivo".into()) }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_peso_se_reparte_segun_lo_que_dura() {
        let mb = 1024 * 1024;
        assert_eq!(reparte(64 * mb, 30), Some((8_000_000, 96_000, 1080)));
        for s in [60, 300, 900, 1800, 3000] {
            let (v, a, _) = reparte(64 * mb, s).unwrap();
            assert!((v + a) * u64::from(s) / 8 < 64 * mb);
        }
        assert_eq!(reparte(64 * mb, 1200).unwrap().2, 360);
        assert!(reparte(64 * mb, 3 * 3600).is_none(), "tres horas no caben");
        assert!(se_comprime(Path::new("a.MKV")) && !se_comprime(Path::new("a.zip")) && !se_comprime(Path::new("a")));
    }

    #[test]
    fn un_video_queda_por_debajo_del_tope() {
        let d = tempfile::tempdir().unwrap();
        let de = d.path().join("ruido.mkv");
        // Ruido: lo que peor se comprime.
        if !programa("ffmpeg")
            .args(["-v", "quiet", "-nostdin", "-f", "lavfi", "-i", "nullsrc=s=640x360:r=30:d=6,geq=random(1)*255:128:128", "-f", "lavfi", "-i", "sine=d=6", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"])
            .arg(&de)
            .status()
            .is_ok_and(|s| s.success())
        {
            return; // Sin ffmpeg no hay nada que probar.
        }
        let tope = 1_000_000;
        assert!(std::fs::metadata(&de).unwrap().len() > tope);
        let a = comprime(&de, d.path(), tope, &Default::default(), &|p| assert!(p < 100)).unwrap();
        assert!(a.ends_with("ruido.mp4") && std::fs::metadata(&a).unwrap().len() <= tope);
        // Cancelado o imposible, no deja nada a medias.
        let corte = Mutex::new(Corte { ya: true, hijo: None });
        assert!(comprime(&de, d.path(), tope, &corte, &|_| {}).is_err());
        assert!(comprime(&de, d.path(), 1000, &Default::default(), &|_| {}).is_err());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
    }
}
