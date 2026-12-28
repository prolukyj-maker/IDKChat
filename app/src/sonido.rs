//! Oír, ver y grabar. El trabajo lo hacen programas que ya están en el
//! sistema: FFmpeg decodifica y PulseAudio o PipeWire suena. Así no hay que
//! cargar con esas librerías y un archivo dañado no puede tumbar la app.

use crate::imagenes::Cinta;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2, vec2};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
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

/// Lo que suena en este equipo: recibe el sonido crudo por la entrada.
fn parlante() -> Result<Command, String> {
    // En las pruebas «suena» sin que se oiga nada.
    if cfg!(test) {
        let mut c = Command::new("sleep");
        silencioso(c.arg("60").stdout(Stdio::null()));
        return Ok(c);
    }
    let salida: Option<(&str, &[&str])> = [
        ("pacat", &["--playback", "--raw", "--format=s16le", "--rate=48000", "--channels=2", "--latency-msec=60", "--client-name=IDKChat", "--stream-name=IDKChat"][..]),
        ("pw-cat", &["--playback", "--format=s16", "--rate=48000", "--channels=2", "-"]),
        ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet", "-f", "s16le", "-ar", "48000", "-ch_layout", "stereo", "-i", "-"]),
    ]
    .into_iter()
    .find(|x| hay(x.0));
    let (prog, args) = salida.ok_or("Para oír audios falta pacat, pw-cat o ffplay")?;
    let mut c = Command::new(prog);
    silencioso(c.args(args).stdout(Stdio::null()));
    Ok(c)
}

fn suena(ruta: &Path, desde: f64, vel: f32) -> Result<Vec<Hijo>, String> {
    if !hay("ffmpeg") {
        return Err("Para oír audios instala ffmpeg".into());
    }
    let mut parlante = parlante()?;
    let mut f = Command::new("ffmpeg");
    f.args(["-v", "quiet", "-nostdin", SEGURO[0], SEGURO[1], "-ss", &format!("{desde:.3}"), "-i"]).arg(ruta).arg("-vn");
    if (vel - 1.0).abs() > 0.01 {
        f.args(["-af", &format!("atempo={vel}")]);
    }
    f.args(["-f", "s16le", "-ar", "48000", "-ac", "2", "pipe:1"]).stdin(Stdio::null()).stdout(Stdio::piped());
    let mut f = Hijo(silencioso(&mut f).spawn().map_err(|e| format!("ffmpeg: {e}"))?);
    let tubo = f.0.stdout.take().ok_or("ffmpeg sin salida")?;
    let s = parlante.stdin(tubo).spawn().map_err(|e| format!("No se pudo oír: {e}"))?;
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

// ── Música de fondo ──────────────────────────────────────────────────────

/// Una canción que se repite mientras la ventana está abierta. Pasa por aquí
/// para subirla y bajarla sin cortes; en pausa no queda nada sonando ni gasta.
pub struct Musica {
    mando: Arc<Mando>,
}
#[derive(Default)]
struct Mando {
    e: Mutex<Pedido>,
    cambia: Condvar,
}
#[derive(Default)]
struct Pedido {
    volumen: f32,
    pausa: bool,
    fin: bool,
    fallo: Option<String>,
    /// El que lee la canción y el que suena.
    lee: Option<Hijo>,
    toca: Option<Hijo>,
}
impl Mando {
    fn mira(&self) -> MutexGuard<'_, Pedido> {
        self.e.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn duerme(&self, d: Duration) {
        drop(self.cambia.wait_timeout_while(self.mira(), d, |e| !e.fin));
    }
}
/// 20 milisegundos de sonido.
const TROZO: usize = 3840;

impl Musica {
    /// `volumen`: de 0 a 100.
    pub fn nueva(ruta: PathBuf, volumen: u8, ctx: egui::Context) -> Musica {
        Self::con(ruta, volumen, ctx, parlante)
    }
    fn con(ruta: PathBuf, volumen: u8, ctx: egui::Context, parlante: impl Fn() -> Result<Command, String> + Send + 'static) -> Musica {
        let m = Musica { mando: Arc::default() };
        m.pon(volumen, false);
        let mando = m.mando.clone();
        std::thread::spawn(move || {
            if let Err(e) = toca(&mando, &ruta, parlante) {
                mando.mira().fallo = Some(e);
                ctx.request_repaint();
            }
        });
        m
    }
    pub fn pon(&self, volumen: u8, pausa: bool) {
        // El oído no es lineal: así la mitad suena a la mitad.
        let volumen = (f32::from(volumen.min(100)) / 100.0).powi(2);
        let mut e = self.mando.mira();
        if (e.volumen, e.pausa) != (volumen, pausa) {
            (e.volumen, e.pausa) = (volumen, pausa);
            self.mando.cambia.notify_all();
        }
    }
    /// Por qué dejó de sonar, si fue sola.
    pub fn fallo(&self) -> Option<String> {
        self.mando.mira().fallo.clone()
    }
}
impl Drop for Musica {
    fn drop(&mut self) {
        let mut e = self.mando.mira();
        e.fin = true;
        // Sin ellos, el hilo sale de donde esté esperando.
        (e.lee, e.toca) = (None, None);
        self.mando.cambia.notify_all();
    }
}

/// Llena `b` hasta donde alcance.
fn llena(r: &mut impl Read, b: &mut [u8]) -> usize {
    let mut n = 0;
    while n < b.len() {
        match r.read(&mut b[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    n
}
/// Cambia el volumen de un trozo, de `a` a `b` poco a poco: de golpe suena
/// como un chasquido.
fn gradua(d: &mut [u8], a: f32, b: f32) {
    let n = (d.len() / 2).max(1) as f32;
    for (i, x) in d.chunks_exact_mut(2).enumerate() {
        let v = f32::from(i16::from_le_bytes([x[0], x[1]])) * (a + (b - a) * i as f32 / n);
        x.copy_from_slice(&(v as i16).to_le_bytes());
    }
}

fn toca(m: &Mando, ruta: &Path, parlante: impl Fn() -> Result<Command, String>) -> Result<(), String> {
    if !hay("ffmpeg") {
        return Err("Para la música de fondo instala ffmpeg".into());
    }
    if !ruta.is_file() {
        return Err("La canción de fondo ya no está donde estaba".into());
    }
    let (mut volumen, mut cortes) = (0.0f32, 0);
    let mut entra: Option<std::process::ChildStdin> = None;
    loop {
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "quiet", "-nostdin", SEGURO[0], SEGURO[1], "-stream_loop", "-1", "-i"]).arg(ruta).args(["-vn", "-f", "s16le", "-ar", "48000", "-ac", "2", "pipe:1"]);
        let mut h = Hijo(silencioso(c.stdin(Stdio::null()).stdout(Stdio::piped())).spawn().map_err(|e| format!("ffmpeg: {e}"))?);
        let mut sale = h.0.stdout.take().ok_or("ffmpeg sin salida")?;
        {
            let mut e = m.mira();
            if e.fin {
                return Ok(());
            }
            e.lee = Some(h);
        }
        let mut trozos = 0u32;
        let mut b = [0u8; TROZO];
        loop {
            let meta = {
                let mut e = m.mira();
                if e.pausa && volumen == 0.0 && !e.fin {
                    if entra.is_some() {
                        // Que alcance a oírse cómo baja.
                        drop(e);
                        m.duerme(Duration::from_millis(120));
                        e = m.mira();
                    }
                    (entra, e.toca) = (None, None);
                    e = m.cambia.wait_while(e, |e| e.pausa && !e.fin).unwrap_or_else(|e| e.into_inner());
                }
                if e.fin {
                    return Ok(());
                }
                if e.pausa { 0.0 } else { e.volumen }
            };
            let n = llena(&mut sale, &mut b);
            if n == 0 {
                break;
            }
            trozos = trozos.saturating_add(1);
            if trozos.is_multiple_of(500) {
                cortes = 0;
            }
            if entra.is_none() {
                let mut h = Hijo(parlante()?.stdin(Stdio::piped()).spawn().map_err(|e| format!("No se pudo oír la música: {e}"))?);
                entra = h.0.stdin.take();
                // Poco por delante, o el volumen tardaría en notarse.
                #[cfg(target_os = "linux")]
                if let Some(t) = &entra {
                    let _ = rustix::pipe::fcntl_setpipe_size(t, 2 * TROZO);
                }
                let mut e = m.mira();
                if e.fin {
                    return Ok(());
                }
                e.toca = Some(h);
            }
            // De nada a todo en un tercio de segundo.
            let sigue = volumen + (meta - volumen).clamp(-0.06, 0.06);
            gradua(&mut b[..n], volumen, sigue);
            volumen = sigue;
            if entra.as_mut().is_some_and(|t| t.write_all(&b[..n]).is_err()) {
                // El sonido del equipo se reinició, o se quitó la canción.
                (entra, m.mira().toca) = (None, None);
                cortes += 1;
                if cortes > 5 {
                    return Err("El sonido del equipo no responde: la música se apagó".into());
                }
                m.duerme(Duration::from_millis(400));
            }
        }
        // Hay formatos que no se dejan repetir: se empieza otra vez.
        if m.mira().fin {
            return Ok(());
        }
        if trozos == 0 {
            return Err("No se pudo leer esa canción".into());
        }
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
    /// Va de adorno: lo que importa es que gaste poco, no que llegue a tiempo.
    adorno: bool,
    ctx: egui::Context,
    /// Última vez que se pintó: un GIF fuera de la vista se suelta.
    pub visto: Instant,
    pub error: Option<String>,
}

const FPS: f64 = 30.0;
const FPS_ADORNO: f64 = 20.0;

impl Video {
    /// `lado`: tamaño máximo en píxeles. Los GIF van en bucle y sin sonido.
    pub fn nuevo(ctx: &egui::Context, ruta: PathBuf, dura: f64, lado: u32, bucle: bool) -> Video {
        Self::con(ctx, ruta, dura, lado, bucle, false)
    }
    /// Un fondo o un personaje que se mueve: en bucle y sin sonido.
    pub fn adorno(ctx: &egui::Context, ruta: PathBuf, lado: u32) -> Video {
        Self::con(ctx, ruta, 0.0, lado, true, true)
    }
    fn con(ctx: &egui::Context, ruta: PathBuf, dura: f64, lado: u32, bucle: bool, adorno: bool) -> Video {
        let audio = (!bucle).then(|| Audio { clave: String::new(), ruta: ruta.clone(), dura: 0.0, base: 0.0, desde: None, vel: 1.0, hijos: vec![] });
        let mut v = Video { ruta, dura, bucle, base: 0.0, desde: None, cuadros: None, siguiente: None, tex: None, hijo: None, audio, fin: false, lado: lado.clamp(64, 1920), adorno, ctx: ctx.clone(), visto: Instant::now(), error: None };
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
    /// Se oye: los GIF andan callados.
    pub fn se_oye(&self) -> bool {
        self.sonando() && !self.bucle
    }
    fn fps(&self) -> f64 {
        if self.adorno { FPS_ADORNO } else { FPS }
    }
    pub fn pausa(&mut self) {
        self.base = self.posicion();
        self.para();
    }
    /// Lo pide otra vez a esa medida. Lo que se veía se queda hasta que llegue.
    pub fn cambia_lado(&mut self, lado: u32) {
        self.para();
        (self.lado, self.base) = (lado.clamp(64, 1920), 0.0);
        self.sigue();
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
        let (l, fps) = (self.lado, self.fps());
        // Achicar bien cuesta el doble, y detrás de los mensajes no se nota.
        let modo = if self.adorno { ":flags=fast_bilinear" } else { "" };
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "quiet", "-nostdin", SEGURO[0], SEGURO[1]]);
        if self.adorno {
            // Repartido en hilos llega antes, pero gasta el doble.
            c.args(["-threads", "1", "-filter_threads", "1"]);
        }
        if self.bucle {
            c.args(["-stream_loop", "-1"]);
        }
        c.args(["-ss", &format!("{:.3}", self.base), "-i"]).arg(&self.ruta);
        // La medida va en cada cuadro (PAM lleva cabecera): así no hay que
        // averiguarla antes ni preocuparse por videos girados.
        c.args(["-an", "-vf", &format!("fps={fps},scale='min({l},iw)':'min({l},ih)':force_original_aspect_ratio=decrease{modo},format=rgba"), "-c:v", "pam", "-f", "image2pipe", "pipe:1"]);
        let mut h = silencioso(c.stdin(Stdio::null()).stdout(Stdio::piped())).spawn().map_err(|e| format!("ffmpeg: {e}"))?;
        let salida = h.stdout.take().ok_or("ffmpeg sin salida")?;
        // Un cuadro pesa megas: de a 64 KB, FFmpeg y la app se despiertan
        // decenas de veces por cada uno.
        #[cfg(target_os = "linux")]
        let _ = rustix::pipe::fcntl_setpipe_size(&salida, 1 << 20);
        self.hijo = Some(Arc::new(Mutex::new(Hijo(h))));
        // Pocos cuadros por delante: si no se piden, FFmpeg espera.
        // De adorno, uno: cada cuadro son varios megas.
        let (tx, rx) = sync_channel(if self.adorno { 1 } else { 4 });
        let (base, ctx) = (self.base, self.ctx.clone());
        std::thread::spawn(move || {
            let mut r = std::io::BufReader::with_capacity(1 << 20, salida);
            let mut n = 0u64;
            while let Some(i) = lee_pam(&mut r) {
                if tx.send((base + n as f64 / fps, i)).is_err() {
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

    #[cfg(test)]
    pub fn tiene_cuadro(&self) -> bool {
        self.tex.is_some()
    }
    /// En qué segundo va lo que sigue.
    #[cfg(test)]
    pub fn va(&self) -> Option<f64> {
        self.siguiente.as_ref().map(|x| x.0)
    }
    /// El último que se vio, sin avanzar. FFmpeg espera sin gastar.
    pub fn quieto(&mut self) -> Option<(egui::TextureId, Vec2)> {
        if self.tex.is_none() {
            return self.cuadro();
        }
        self.tex.as_ref().map(|t| (t.id(), vec2(t.resolution()[0] as f32, t.resolution()[1] as f32)))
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
                if let (Some((h, _)), Some(d)) = (&self.siguiente, &mut self.desde)
                    && self.adorno
                    && t - h > 0.5
                {
                    // Estuvo quieto: sigue donde iba, sin correr a alcanzarse.
                    *d += Duration::from_secs_f64(t - h);
                }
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
        } else if self.cuadros.is_some() && (self.siguiente.is_none() || !self.adorno) {
            self.ctx.request_repaint_after(Duration::from_millis(30));
        }
        self.tex.as_ref().map(|t| (t.id(), vec2(t.resolution()[0] as f32, t.resolution()[1] as f32)))
    }
}

/// Un solo cuadro de un video, o el motivo por el que no se puede ver.
pub fn primer_cuadro(ruta: &Path, lado: u32) -> Result<ColorImage, String> {
    if !hay("ffmpeg") {
        return Err("para los videos hace falta ffmpeg".into());
    }
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "quiet", "-nostdin", SEGURO[0], SEGURO[1], "-i"]).arg(ruta);
    c.args(["-an", "-frames:v", "1", "-vf", &format!("scale='min({lado},iw)':'min({lado},ih)':force_original_aspect_ratio=decrease,format=rgba"), "-c:v", "pam", "-f", "image2pipe", "pipe:1"]);
    let mut h = Hijo(silencioso(c.stdin(Stdio::null()).stdout(Stdio::piped())).spawn().map_err(|e| format!("ffmpeg: {e}"))?);
    let sale = h.0.stdout.take().ok_or("ffmpeg sin salida")?;
    lee_pam(&mut std::io::BufReader::new(sale)).ok_or_else(|| "ese video no se puede leer".into())
}

/// Lo más que dura algo que se mueve de adorno; de ahí vuelve a empezar.
pub const SEGUNDOS: u32 = 10;
/// Y lo más que mide. Un video de 4K se lee entero cada vez, aunque se vea
/// chico: FFmpeg pide el doble de memoria y seis veces más procesador.
pub const LADO_ADORNO: u32 = 1280;
pub const LADO_FIGURA: u32 = 640;
const FPS_FRANJA: u32 = 10;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Uso {
    Franja,
    Fondo,
    Figura,
}

/// Una copia corta, sin sonido y a la medida en que se va a ver. `gif`: que
/// siga siéndolo, para guardar lo transparente.
pub fn chico(ruta: &Path, uso: Uso, gif: bool) -> Result<Vec<u8>, String> {
    if !hay("ffmpeg") {
        return Err("para lo que se mueve hace falta ffmpeg".into());
    }
    let (l, fps) = match uso {
        Uso::Franja => (crate::imagenes::LADO_FRANJA, FPS_FRANJA),
        Uso::Fondo => (LADO_ADORNO, FPS_ADORNO as u32),
        Uso::Figura => (LADO_FIGURA, FPS_ADORNO as u32),
    };
    // La de la lista guarda todo su alto: después se elige qué parte se ve.
    let medida = match (uso, gif) {
        (Uso::Franja, true) => format!("scale='min({l},iw)':-1:flags=area"),
        (Uso::Franja, false) => format!("scale='trunc(min({l},iw)/2)*2':-2:flags=area"),
        _ => format!("scale='min({l},iw)':'min({l},ih)':force_original_aspect_ratio=decrease:force_divisible_by=2:flags=area"),
    };
    // Con una sola paleta para todo hay que tener todos los cuadros a la vez:
    // solo si son chicos.
    let paleta = if uso == Uso::Franja { "[a]palettegen[p];[b][p]paletteuse" } else { "[a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1" };
    let intentos: &[&[&str]] = if gif {
        &[&["-f", "gif"]]
    } else {
        &[
            // Sin depender de otros cuadros se lee con menos memoria.
            &["-c:v", "libx264", "-preset", "veryfast", "-tune", "fastdecode", "-refs", "1", "-bf", "0", "-crf", "20", "-movflags", "frag_keyframe+empty_moov", "-f", "mp4"],
            // Hay FFmpeg que vienen sin libx264.
            &["-c:v", "mpeg4", "-q:v", "3", "-movflags", "frag_keyframe+empty_moov", "-f", "mp4"],
        ]
    };
    for args in intentos {
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "quiet", "-nostdin", SEGURO[0], SEGURO[1], "-threads", "4", "-t", &SEGUNDOS.to_string(), "-i"]).arg(ruta).args(["-an", "-sn", "-dn", "-map_metadata", "-1"]);
        c.args(["-vf", &if gif { format!("fps={fps},{medida},split[a][b];{paleta}") } else { format!("fps={fps},{medida},format=yuv420p") }]);
        let o = silencioso(c.args(*args).arg("pipe:1").stdin(Stdio::null())).output().map_err(|e| format!("ffmpeg: {e}"))?;
        if o.status.success() && !o.stdout.is_empty() {
            return Ok(o.stdout);
        }
    }
    Err("ese video no se puede leer".into())
}

/// Algo que se mueve, recortado a lo largo y chico, para tenerlo entero en
/// memoria. Los cuadros van a décimas justas, para que varios cambien a la vez
/// y la ventana se redibuje una sola vez por todos.
pub fn bucle(ruta: &Path, ancho: u32, forma: f64, alto: f64) -> Result<Cinta, String> {
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "quiet", "-nostdin", SEGURO[0], SEGURO[1], "-threads", "1", "-t", &SEGUNDOS.to_string(), "-i"]).arg(ruta);
    let corta = format!("crop=w='min(iw,ih/{forma})':h='min(ih,iw*{forma})':x='(iw-ow)/2':y='(ih-oh)*{alto}'");
    // En GIF cada punto es un byte y no cuatro. Sin sus atajos, para que cada
    // cuadro venga entero.
    c.args(["-an", "-vf", &format!("fps={FPS_FRANJA},{corta},scale='min({ancho},iw)':-1:flags=area,split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=bayer:bayer_scale=4"), "-gifflags", "-offsetting-transdiff", "-f", "gif", "pipe:1"]);
    let mut h = Hijo(silencioso(c.stdin(Stdio::null()).stdout(Stdio::piped())).spawn().map_err(|e| format!("ffmpeg: {e}"))?);
    Cinta::de_gif(h.0.stdout.take().ok_or("ffmpeg sin salida")?, 1000 / FPS_FRANJA, (SEGUNDOS * FPS_FRANJA) as usize).ok_or_else(|| "no se puede leer".into())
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
    fn el_volumen_cambia_poco_a_poco() {
        let mut d = 10000i16.to_le_bytes().repeat(100);
        gradua(&mut d, 0.0, 1.0);
        let v: Vec<i16> = d.chunks(2).map(|x| i16::from_le_bytes([x[0], x[1]])).collect();
        assert!(v[0] == 0 && v[99] == 9900 && v.windows(2).all(|w| w[1] - w[0] <= 101));
    }

    /// Con un parlante de mentira que lo guarda en un archivo.
    #[cfg(unix)]
    #[test]
    fn la_musica_se_repite_se_calla_y_sigue() {
        if !hay("ffmpeg") {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let (cancion, oido) = (d.path().join("tono.wav"), d.path().join("oido"));
        let bien = Command::new("ffmpeg").args(["-v", "quiet", "-f", "lavfi", "-i", "sine=frequency=440:duration=0.4"]).arg(&cancion).status().unwrap().success();
        assert!(bien);
        let pone = |c: PathBuf| {
            let o = oido.clone();
            Musica::con(c, 100, Default::default(), move || {
                let mut c = Command::new("sh");
                // Despacio, como uno de verdad.
                c.args(["-c", "while head -c 19200 >> \"$0\" && [ -e \"$0.ya\" ]; do sleep 0.02; done"]).arg(&o);
                Ok(c)
            })
        };
        std::fs::write(d.path().join("oido.ya"), "").unwrap();
        let pesa = || std::fs::metadata(&oido).map_or(0, |m| m.len());
        let espera = |que: &str, f: &dyn Fn() -> bool| {
            for _ in 0..500 {
                if f() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("nunca pasó: {que}");
        };
        let m = pone(cancion.clone());
        // Más de lo que dura: 0,4 s son 76 800.
        espera("suena más de una vuelta", &|| pesa() > 200_000);
        m.pon(100, true);
        espera("en pausa no queda nadie sonando", &|| m.mando.mira().toca.is_none());
        let n = pesa();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(pesa(), n);
        m.pon(100, false);
        espera("vuelve", &|| pesa() > n + 50_000);
        assert_eq!(m.fallo(), None);
        let mando = m.mando.clone();
        drop(m);
        espera("al soltarla termina todo", &|| Arc::strong_count(&mando) == 1);
        assert!(mando.mira().lee.is_none() && mando.mira().toca.is_none());
        // Lo que no se puede oír lo dice, y no insiste.
        let malo = d.path().join("malo.mp3");
        std::fs::write(&malo, "no soy música").unwrap();
        for (r, que) in [(malo, "leer"), (d.path().join("no está"), "donde estaba")] {
            let m = pone(r);
            espera("lo dice", &|| m.fallo().is_some_and(|f| f.contains(que)));
        }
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
