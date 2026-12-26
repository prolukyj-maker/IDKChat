//! Oír, ver y grabar. El trabajo lo hacen programas que ya están en el
//! sistema: FFmpeg decodifica y PulseAudio o PipeWire suena. Así no hay que
//! cargar con esas librerías y un archivo dañado no puede tumbar la app.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2, vec2};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Solo archivos locales: un recibido no puede hacer que FFmpeg salga a
/// internet.
const SEGURO: [&str; 2] = ["-protocol_whitelist", "file,pipe"];
/// Lo que tarda en oírse desde que se pide; el video se atrasa lo mismo.
const RETRASO: f64 = 0.12;

pub fn hay(prog: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(prog).is_file() || d.join(format!("{prog}.exe")).is_file()))
}

/// Un proceso que se termina y se recoge al soltarlo.
struct Hijo(Child);
impl Drop for Hijo {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn silencioso(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c.stderr(Stdio::null())
}

fn suena(ruta: &Path, desde: f64, vel: f32) -> Result<Vec<Hijo>, String> {
    if !hay("ffmpeg") {
        return Err("Para oír audios instala ffmpeg".into());
    }
    let salida: Option<(&str, &[&str])> = [
        ("pacat", &["--playback", "--raw", "--format=s16le", "--rate=48000", "--channels=2", "--latency-msec=60", "--client-name=IDKChat", "--stream-name=IDKChat"][..]),
        ("pw-cat", &["--playback", "--format=s16", "--rate=48000", "--channels=2", "-"]),
        ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet", "-f", "s16le", "-ar", "48000", "-ch_layout", "stereo", "-i", "-"]),
    ]
    .into_iter()
    .find(|x| hay(x.0));
    let (prog, args) = salida.ok_or("Para oír audios falta pacat, pw-cat o ffplay")?;
    let mut f = Command::new("ffmpeg");
    f.args(["-v", "quiet", "-nostdin", SEGURO[0], SEGURO[1], "-ss", &format!("{desde:.3}"), "-i"]).arg(ruta).arg("-vn");
    if (vel - 1.0).abs() > 0.01 {
        f.args(["-af", &format!("atempo={vel}")]);
    }
    f.args(["-f", "s16le", "-ar", "48000", "-ac", "2", "pipe:1"]).stdin(Stdio::null()).stdout(Stdio::piped());
    let mut f = Hijo(silencioso(&mut f).spawn().map_err(|e| format!("ffmpeg: {e}"))?);
    let tubo = f.0.stdout.take().ok_or("ffmpeg sin salida")?;
    let s = silencioso(Command::new(prog).args(args).stdin(tubo).stdout(Stdio::null())).spawn().map_err(|e| format!("{prog}: {e}"))?;
    // El que suena va de último: cuando él termina, terminó el audio.
    Ok(vec![f, Hijo(s)])
}

pub struct Audio {
    pub clave: String,
    ruta: PathBuf,
    pub dura: f64,
    base: f64,
    desde: Option<Instant>,
    pub vel: f32,
    hijos: Vec<Hijo>,
}

impl Audio {
    pub fn nuevo(clave: String, ruta: PathBuf, dura: f64, vel: f32) -> Result<Audio, String> {
        let mut a = Audio { clave, ruta, dura, base: 0.0, desde: None, vel, hijos: vec![] };
        a.sigue()?;
        Ok(a)
    }
    pub fn posicion(&self) -> f64 {
        let t = self.base + self.desde.map(|d| d.elapsed().as_secs_f64() * f64::from(self.vel)).unwrap_or(0.0);
        if self.dura > 0.0 { t.min(self.dura) } else { t }
    }
    pub fn sonando(&self) -> bool {
        self.desde.is_some()
    }
    pub fn pausa(&mut self) {
        self.base = self.posicion();
        self.desde = None;
        self.hijos.clear();
    }
    pub fn sigue(&mut self) -> Result<(), String> {
        self.hijos.clear();
        self.hijos = suena(&self.ruta, self.base, self.vel)?;
        self.desde = Some(Instant::now());
        Ok(())
    }
    pub fn alterna(&mut self) -> Result<(), String> {
        if self.sonando() {
            self.pausa();
            return Ok(());
        }
        self.sigue()
    }
    pub fn salta(&mut self, a: f64) -> Result<(), String> {
        let sonaba = self.sonando();
        self.desde = None;
        self.base = a.clamp(0.0, self.dura.max(0.0));
        if sonaba { self.sigue() } else { Ok(()) }
    }
    pub fn velocidad(&mut self, v: f32) -> Result<(), String> {
        let sonaba = self.sonando();
        self.pausa();
        self.vel = v;
        if sonaba { self.sigue() } else { Ok(()) }
    }
    /// `true` cuando llegó al final.
    pub fn termino(&mut self) -> bool {
        self.desde.is_some() && self.hijos.last_mut().is_some_and(|h| h.0.try_wait().ok().flatten().is_some())
    }
}

// ── Video ────────────────────────────────────────────────────────────────

pub struct Video {
    pub ruta: PathBuf,
    pub dura: f64,
    pub bucle: bool,
    base: f64,
    desde: Option<Instant>,
    cuadros: Option<Receiver<(f64, ColorImage)>>,
    siguiente: Option<(f64, ColorImage)>,
    tex: Option<TextureHandle>,
    hijo: Option<Arc<Mutex<Hijo>>>,
    audio: Option<Audio>,
    pub fin: bool,
    lado: u32,
    ctx: egui::Context,
    /// Última vez que se pintó: un GIF fuera de la vista se suelta.
    pub visto: Instant,
    pub error: Option<String>,
}

const FPS: f64 = 30.0;

impl Video {
    /// `lado`: tamaño máximo en píxeles. Los GIF van en bucle y sin sonido.
    pub fn nuevo(ctx: &egui::Context, ruta: PathBuf, dura: f64, lado: u32, bucle: bool) -> Video {
        let audio = (!bucle).then(|| Audio { clave: String::new(), ruta: ruta.clone(), dura: 0.0, base: 0.0, desde: None, vel: 1.0, hijos: vec![] });
        let mut v = Video { ruta, dura, bucle, base: 0.0, desde: None, cuadros: None, siguiente: None, tex: None, hijo: None, audio, fin: false, lado: lado.clamp(64, 1920), ctx: ctx.clone(), visto: Instant::now(), error: None };
        v.sigue();
        v
    }
    pub fn posicion(&self) -> f64 {
        let t = self.base + self.desde.map(|d| (d.elapsed().as_secs_f64() - RETRASO).max(0.0)).unwrap_or(0.0);
        if self.dura > 0.0 && !self.bucle { t.min(self.dura) } else { t }
    }
    pub fn sonando(&self) -> bool {
        self.cuadros.is_some() && !self.fin
    }
    pub fn pausa(&mut self) {
        self.base = self.posicion();
        self.para();
    }
    fn para(&mut self) {
        self.desde = None;
        self.cuadros = None;
        self.siguiente = None;
        self.hijo = None;
        if let Some(a) = &mut self.audio {
            a.pausa();
        }
    }
    pub fn sigue(&mut self) {
        self.para();
        if self.fin {
            self.base = 0.0;
        }
        self.fin = false;
        if let Err(e) = self.arranca() {
            self.error = Some(e);
        }
    }
    pub fn salta(&mut self, a: f64) {
        self.para();
        self.base = a.clamp(0.0, (self.dura - 0.2).max(0.0));
        self.fin = false;
        self.sigue();
    }
    fn arranca(&mut self) -> Result<(), String> {
        if !hay("ffmpeg") {
            return Err("Para ver videos aquí instala ffmpeg".into());
        }
        let l = self.lado;
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "quiet", "-nostdin", SEGURO[0], SEGURO[1]]);
        if self.bucle {
            c.args(["-stream_loop", "-1"]);
        }
        c.args(["-ss", &format!("{:.3}", self.base), "-i"]).arg(&self.ruta);
        // La medida va en cada cuadro (PAM lleva cabecera): así no hay que
        // averiguarla antes ni preocuparse por videos girados.
        c.args(["-an", "-vf", &format!("fps={FPS},scale='min({l},iw)':'min({l},ih)':force_original_aspect_ratio=decrease,format=rgba"), "-c:v", "pam", "-f", "image2pipe", "pipe:1"]);
        let mut h = silencioso(c.stdin(Stdio::null()).stdout(Stdio::piped())).spawn().map_err(|e| format!("ffmpeg: {e}"))?;
        let salida = h.stdout.take().ok_or("ffmpeg sin salida")?;
        self.hijo = Some(Arc::new(Mutex::new(Hijo(h))));
        // Pocos cuadros por delante: si no se piden, FFmpeg espera.
        let (tx, rx) = sync_channel(4);
        let (base, ctx) = (self.base, self.ctx.clone());
        std::thread::spawn(move || {
            let mut r = std::io::BufReader::with_capacity(1 << 20, salida);
            let mut n = 0u64;
            while let Some(i) = lee_pam(&mut r) {
                if tx.send((base + n as f64 / FPS, i)).is_err() {
                    return;
                }
                if n == 0 {
                    ctx.request_repaint();
                }
                n += 1;
            }
            drop(tx);
            ctx.request_repaint();
        });
        self.cuadros = Some(rx);
        Ok(())
    }

    /// El cuadro que toca y su tamaño.
    pub fn cuadro(&mut self) -> Option<(egui::TextureId, Vec2)> {
        self.visto = Instant::now();
        let mut nuevo = None;
        let mut acabo = false;
        if let Some(rx) = &self.cuadros {
            loop {
                if self.siguiente.is_none() {
                    match rx.try_recv() {
                        Ok(c) => {
                            // El reloj arranca con el primer cuadro, y con él
                            // el sonido: así van juntos.
                            if self.desde.is_none() {
                                self.desde = Some(Instant::now());
                                nuevo = Some(c.1.clone());
                                if let Some(a) = &mut self.audio {
                                    a.base = self.base;
                                    let _ = a.sigue();
                                }
                            }
                            self.siguiente = Some(c);
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            acabo = true;
                            break;
                        }
                        Err(_) => break,
                    }
                }
                let t = self.base + self.desde.map(|d| (d.elapsed().as_secs_f64() - RETRASO).max(0.0)).unwrap_or(0.0);
                match &self.siguiente {
                    Some((h, _)) if *h <= t => nuevo = self.siguiente.take().map(|x| x.1),
                    Some((h, _)) => {
                        self.ctx.request_repaint_after(Duration::from_secs_f64((h - t).clamp(0.002, 0.1)));
                        break;
                    }
                    None => break,
                }
            }
        }
        if let Some(i) = nuevo {
            match &mut self.tex {
                Some(t) => t.set(i, TextureOptions::LINEAR),
                None => self.tex = Some(self.ctx.load_texture("video", i, TextureOptions::LINEAR)),
            }
        }
        if acabo {
            if self.desde.is_none() && self.tex.is_none() {
                self.error = Some("No se pudo leer este video".into());
            }
            self.fin = true;
            self.para();
            self.base = self.dura;
        } else if self.cuadros.is_some() {
            self.ctx.request_repaint_after(Duration::from_millis(30));
        }
        self.tex.as_ref().map(|t| (t.id(), vec2(t.resolution()[0] as f32, t.resolution()[1] as f32)))
    }
}

fn lee_pam(r: &mut impl std::io::BufRead) -> Option<ColorImage> {
    let (mut a, mut b) = (0usize, 0usize);
    loop {
        let mut l = String::new();
        if r.by_ref().take(200).read_line(&mut l).ok()? == 0 {
            return None;
        }
        let l = l.trim();
        if l == "ENDHDR" {
            break;
        }
        match l.split_once(' ') {
            Some(("WIDTH", n)) => a = n.parse().ok()?,
            Some(("HEIGHT", n)) => b = n.parse().ok()?,
            _ => {}
        }
    }
    if a == 0 || b == 0 || a > 4096 || b > 4096 {
        return None;
    }
    let mut d = vec![0; a * b * 4];
    r.read_exact(&mut d).ok()?;
    Some(ColorImage::from_rgba_unmultiplied([a, b], &d))
}

// ── Grabar ───────────────────────────────────────────────────────────────

pub struct Grabacion {
    pub ruta: PathBuf,
    desde: Instant,
    mic: Hijo,
    niveles: Arc<Mutex<Vec<u8>>>,
    hilo: Option<std::thread::JoinHandle<bool>>,
}

impl Grabacion {
    pub fn nueva(ruta: PathBuf, ctx: egui::Context) -> Result<Grabacion, String> {
        if !hay("ffmpeg") {
            return Err("Para grabar notas de voz instala ffmpeg".into());
        }
        let (prog, args): (&str, &[&str]) = [
            ("parec", &["--raw", "--format=s16le", "--rate=48000", "--channels=1", "--latency-msec=40", "--client-name=IDKChat", "--stream-name=Nota de voz"][..]),
            ("pw-cat", &["--record", "--format=s16", "--rate=48000", "--channels=1", "-"]),
        ]
        .into_iter()
        .find(|x| hay(x.0))
        .ok_or(if cfg!(windows) { "En Windows todavía no se graban notas de voz" } else { "Para grabar falta parec o pw-cat" })?;
        let mut mic = Hijo(silencioso(Command::new(prog).args(args).stdin(Stdio::null()).stdout(Stdio::piped())).spawn().map_err(|e| format!("{prog}: {e}"))?);
        let mut oye = mic.0.stdout.take().ok_or("micrófono sin salida")?;
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "quiet", "-y", "-f", "s16le", "-ar", "48000", "-ac", "1", "-i", "pipe:0", "-c:a", "libopus", "-b:a", "32k", "-application", "voip", "-f", "ogg"]).arg(&ruta);
        let mut cod = silencioso(c.stdin(Stdio::piped()).stdout(Stdio::null())).spawn().map_err(|e| format!("ffmpeg: {e}"))?;
        let mut entra = cod.stdin.take().ok_or("ffmpeg sin entrada")?;
        let niveles = Arc::new(Mutex::new(vec![]));
        let n2 = niveles.clone();
        let hilo = std::thread::spawn(move || {
            // Un nivel cada 50 ms.
            let mut b = vec![0u8; 4800];
            loop {
                let mut hay = 0;
                while hay < b.len() {
                    match oye.read(&mut b[hay..]) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => hay += n,
                    }
                }
                if hay == 0 || entra.write_all(&b[..hay]).is_err() {
                    break;
                }
                n2.lock().unwrap_or_else(|e| e.into_inner()).push(nivel(&b[..hay]));
                ctx.request_repaint();
                if hay < b.len() {
                    break;
                }
            }
            drop(entra);
            cod.wait().is_ok_and(|s| s.success())
        });
        Ok(Grabacion { ruta, desde: Instant::now(), mic, niveles, hilo: Some(hilo) })
    }
    pub fn segundos(&self) -> u32 {
        // Lo grabado de verdad: el micrófono tarda un poco en arrancar.
        self.niveles.lock().unwrap_or_else(|e| e.into_inner()).len() as u32 / 20
    }
    pub fn desde_que_empezo(&self) -> Duration {
        self.desde.elapsed()
    }
    /// Los últimos `n` niveles, para dibujarlos en vivo.
    pub fn niveles(&self, n: usize) -> Vec<u8> {
        let v = self.niveles.lock().unwrap_or_else(|e| e.into_inner());
        v[v.len().saturating_sub(n)..].to_vec()
    }
    /// Cierra el archivo: (segundos, forma de onda). `None` si no se grabó.
    pub fn termina(mut self) -> Option<(PathBuf, u32, Vec<u8>)> {
        let _ = self.mic.0.kill();
        let bien = self.hilo.take()?.join().unwrap_or(false);
        let v = self.niveles.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let s = (v.len() as f32 * 0.05).round() as u32;
        if !bien || v.len() < 10 {
            let _ = std::fs::remove_file(&self.ruta);
            return None;
        }
        Some((self.ruta.clone(), s.max(1), onda(&v)))
    }
    pub fn descarta(mut self) {
        let _ = self.mic.0.kill();
        if let Some(h) = self.hilo.take() {
            let _ = h.join();
        }
        let _ = std::fs::remove_file(&self.ruta);
    }
}

fn nivel(b: &[u8]) -> u8 {
    let v: Vec<f32> = b.chunks_exact(2).map(|x| f32::from(i16::from_le_bytes([x[0], x[1]])) / 32768.0).collect();
    let rms = (v.iter().map(|x| x * x).sum::<f32>() / v.len().max(1) as f32).sqrt();
    // De -50 dB a -8 dB, que es donde se mueve la voz.
    (((20.0 * rms.max(1e-6).log10() + 50.0) / 42.0).clamp(0.0, 1.0) * 100.0) as u8
}

/// 64 alturas, como las espera WhatsApp.
fn onda(v: &[u8]) -> Vec<u8> {
    let n = v.len().max(1);
    (0..64).map(|i| v[(i * n / 64).min(n - 1)..((i + 1) * n / 64).clamp(i * n / 64 + 1, n)].iter().copied().max().unwrap_or(0)).collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_onda_tiene_64_alturas() {
        assert_eq!(onda(&[0; 10]).len(), 64);
        let v: Vec<u8> = (0..200).map(|i| if i < 100 { 10 } else { 90 }).collect();
        let o = onda(&v);
        assert_eq!((o.len(), o[0], o[63]), (64, 10, 90));
    }

    #[test]
    fn niveles_de_voz() {
        let s = |a: i16| a.to_le_bytes().repeat(100);
        assert_eq!(nivel(&s(0)), 0);
        assert!(nivel(&s(300)) < nivel(&s(5000)) && nivel(&s(32000)) == 100);
    }

    #[test]
    fn lee_cuadros() {
        let mut d = b"P7\nWIDTH 1\nHEIGHT 2\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n".to_vec();
        d.extend([1, 2, 3, 255, 4, 5, 6, 255]);
        let mut r = std::io::Cursor::new(d);
        assert_eq!(lee_pam(&mut r).unwrap().resolution(), [1, 2]);
        assert!(lee_pam(&mut r).is_none());
    }
}
