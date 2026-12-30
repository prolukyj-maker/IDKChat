//! Fondos de internet y de una carpeta: lo que hace Nébula, el buscador de
//! fondos de Leo para Serpantinum, traído aquí.
//!
//! Solo se sale a internet cuando la persona busca o baja algo. A esos sitios no
//! se les dice qué programa es ni nada de quien lo usa.

use crate::imagenes::Clase;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};
use ureq::http::Uri;

/// Lo mismo que se acepta como fondo.
const TOPE: u64 = 64 * 1024 * 1024;
const TOPE_MINI: u64 = 4 * 1024 * 1024;
const POR_PAGINA: usize = 24;
/// Aquí se quitan bastantes después: se piden más.
const DE_KONACHAN: usize = 60;
const DE_SAFEBOORU: usize = 100;

// ── La carpeta ───────────────────────────────────────────────────────────
/// Lo que sirve de fondo o de personaje.
pub const VISTAS: [&str; 11] = ["jpg", "jpeg", "png", "webp", "gif", "mp4", "m4v", "mov", "webm", "mkv", "jfif"];

/// Un archivo de la carpeta de fondos.
#[derive(Clone, PartialEq, Debug)]
pub struct Suelto {
    pub ruta: PathBuf,
    pub nombre: String,
    pub se_mueve: bool,
    pub peso: u64,
}

/// Los fondos de una carpeta, los más nuevos primero.
pub fn lista(dir: &Path) -> Result<Vec<Suelto>, String> {
    let d = match std::fs::read_dir(dir) {
        Ok(d) => d,
        // Se crea al bajar el primero.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(format!("no se puede leer esa carpeta: {e}")),
    };
    let mut v: Vec<_> = d
        .flatten()
        .filter_map(|e| {
            let ruta = e.path();
            let ext = ruta.extension()?.to_str()?.to_lowercase();
            let nombre = ruta.file_stem()?.to_string_lossy().into_owned();
            if !VISTAS.contains(&ext.as_str()) || nombre.starts_with('.') {
                return None;
            }
            // Siguiendo los enlaces: una colección puede estar hecha de ellos.
            let m = std::fs::metadata(&ruta).ok().filter(|m| m.is_file() && m.len() > 0)?;
            Some((m.modified().ok(), Suelto { se_mueve: ["gif", "mp4", "m4v", "mov", "webm", "mkv"].contains(&ext.as_str()), ruta, nombre, peso: m.len() }))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.nombre.cmp(&b.1.nombre)));
    Ok(v.into_iter().map(|x| x.1).collect())
}

/// El que ya se bajó, aunque el título haya cambiado.
pub fn ya_esta(v: &[Suelto], id: &str) -> Option<PathBuf> {
    v.iter().find(|s| s.nombre.strip_suffix(id).is_some_and(|r| r.is_empty() || r.ends_with('-'))).map(|s| s.ruta.clone())
}

// ── Los sitios ───────────────────────────────────────────────────────────
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Sitio {
    #[default]
    Wallhaven,
    /// El mismo Wallhaven, solo con anime.
    Anime,
    MotionBgs,
    Konachan,
    Safebooru,
    Pixabay,
}
impl Sitio {
    pub const TODOS: [Sitio; 6] = [Sitio::Wallhaven, Sitio::Anime, Sitio::MotionBgs, Sitio::Konachan, Sitio::Safebooru, Sitio::Pixabay];
    pub fn clave(self) -> &'static str {
        ["wallhaven", "anime", "motionbgs", "konachan", "safebooru", "pixabay"][self as usize]
    }
    pub fn de(t: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|s| s.clave() == t)
    }
    pub fn nombre(self) -> &'static str {
        ["Wallhaven", "Wallhaven", "MotionBGs", "Konachan", "Safebooru", "Pixabay"][self as usize]
    }
    /// Lo que se encuentra en él.
    pub fn que_hay(self) -> &'static str {
        ["Fotos y arte", "Anime", "Videos de anime", "Anime de Konachan", "Anime de Safebooru", "Otros videos"][self as usize]
    }
    /// Los únicos sitios a los que se le pide algo suyo.
    fn casas(self) -> &'static [&'static str] {
        match self {
            Sitio::Wallhaven | Sitio::Anime => &["wallhaven.cc", "th.wallhaven.cc", "w.wallhaven.cc"],
            Sitio::MotionBgs => &["motionbgs.com"],
            Sitio::Konachan => &["konachan.net"],
            Sitio::Safebooru => &["safebooru.org"],
            Sitio::Pixabay => &["pixabay.com", "cdn.pixabay.com"],
        }
    }
    fn permite(self, url: &str) -> bool {
        let Ok(u) = url.parse::<Uri>() else { return false };
        let Some(a) = u.authority() else { return false };
        if a.as_str().contains('@') {
            return false;
        }
        // Las pruebas ponen su propio sitio en este equipo.
        if cfg!(test) && u.scheme_str() == Some("http") && a.host() == "127.0.0.1" {
            return true;
        }
        u.scheme_str() == Some("https") && a.port_u16().is_none_or(|p| p == 443) && self.casas().contains(&a.host().to_lowercase().as_str())
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Medida {
    #[default]
    Cualquiera,
    FullHd,
    CuatroK,
}
impl Medida {
    pub const TODAS: [Medida; 3] = [Medida::Cualquiera, Medida::FullHd, Medida::CuatroK];
    pub fn nombre(self) -> &'static str {
        ["Cualquier tamaño", "Full HD o más", "4K"][self as usize]
    }
    fn minimo(self) -> (u32, u32) {
        [(0, 0), (1920, 1080), (3840, 2160)][self as usize]
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Busqueda {
    pub sitio: Sitio,
    pub que: String,
    pub medida: Medida,
    pub pagina: u32,
    /// La de Pixabay, que cada quien pide en su página.
    pub llave: String,
}

/// Uno de los que se encontraron.
#[derive(Clone, PartialEq, Debug)]
pub struct Hallado {
    pub sitio: Sitio,
    /// Con el sitio delante, para reconocerlo en la carpeta.
    pub id: String,
    pub titulo: String,
    pub autor: String,
    pub medida: (u32, u32),
    pub mini: String,
    pub url: String,
    /// Dónde se ve en su sitio, con su autor y su licencia.
    pub pagina: String,
    pub se_mueve: bool,
}

/// Lo que «safe» deja pasar en los de anime y no es para tener detrás de un chat.
fn no_apto(etiqueta: &str) -> bool {
    const PARTES: [&str; 17] = ["breast", "nipple", "cleavage", "boob", "bikini", "swimsuit", "underwear", "lingerie", "pantie", "pantsu", "panty", "naked", "nude", "topless", "bottomless", "bondage", "ecchi"];
    ["ass", "bra", "thong", "cameltoe", "bath", "wet"].contains(&etiqueta) || PARTES.iter().any(|p| etiqueta.contains(p))
}

/// Lo que se va a pedir. Lo no apto se deja fuera desde aquí.
fn direccion(b: &Busqueda) -> String {
    let que = b.que.split_whitespace().collect::<Vec<_>>().join(" ");
    let (w, h) = b.medida.minimo();
    let p = b.pagina.max(1);
    match b.sitio {
        Sitio::Wallhaven | Sitio::Anime => {
            let cuales = if b.sitio == Sitio::Anime { "010" } else { "111" };
            let mut u = format!("https://wallhaven.cc/api/v1/search?categories={cuales}&purity=100&sorting=favorites&order=desc&ratios=landscape&page={p}");
            if w > 0 {
                u += &format!("&atleast={w}x{h}");
            }
            if !que.is_empty() {
                u += &format!("&q={}", escapa(&que));
            }
            u
        }
        // Buscando, su página lleva a la etiqueta que se parezca.
        Sitio::MotionBgs if que.is_empty() => pagina_motion("tag:anime", p),
        Sitio::MotionBgs => format!("https://motionbgs.com/search?q={}", escapa(&que)),
        Sitio::Safebooru => {
            let mut t = etiquetas(&que);
            t.extend([format!("width:>={}", w.max(1280)), format!("height:>={}", h.max(720)), "sort:score:desc".into(), "rating:general".into()]);
            format!("https://safebooru.org/index.php?page=dapi&s=post&q=index&json=1&limit={DE_SAFEBOORU}&pid={}&tags={}", p - 1, escapa(&t.join(" ")))
        }
        Sitio::Konachan => {
            let mut t = etiquetas(&que);
            if w > 0 {
                t.extend([format!("width:>={w}"), format!("height:>={h}")]);
            }
            if que.is_empty() {
                t.push("order:score".into());
            }
            t.push("rating:safe".into());
            format!("https://konachan.net/post.json?limit={DE_KONACHAN}&page={p}&tags={}", escapa(&t.join(" ")))
        }
        Sitio::Pixabay => {
            let mut u = format!("https://pixabay.com/api/videos/?key={}&safesearch=true&lang=es&per_page={POR_PAGINA}&page={p}", escapa(b.llave.trim()));
            if w > 0 {
                u += &format!("&min_width={w}");
            }
            if !que.is_empty() {
                u += &format!("&q={}", escapa(&que));
            }
            u
        }
    }
}
/// La clasificación y el orden no se cambian desde la búsqueda.
fn etiquetas(que: &str) -> Vec<String> {
    let fija = |t: &str| ["rating", "sort", "order"].iter().any(|k| t.trim_start_matches(['-', '~', '(', '{']).starts_with(k));
    que.to_lowercase().split(' ').filter(|t| !t.is_empty() && !fija(t)).take(6).map(str::to_owned).collect()
}
fn pagina_motion(etiqueta: &str, p: u32) -> String {
    format!("https://motionbgs.com/{etiqueta}/{}", if p > 1 { format!("{p}/") } else { String::new() })
}
fn escapa(t: &str) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Lo encontrado, y si queda más. Tarda: va en su propio hilo.
pub fn busca(b: &Busqueda) -> Result<(Vec<Hallado>, bool), String> {
    let mut url = direccion(b);
    if b.sitio == Sitio::MotionBgs && b.pagina > 1 && !b.que.trim().is_empty() {
        // La página que sigue es de la etiqueta a la que llevó la búsqueda.
        let v = de_motion(&texto(b.sitio, &url)?);
        let Some(e) = v["sigue"].as_str() else { return Ok((vec![], false)) };
        url = pagina_motion(e, b.pagina);
    }
    busca_en(b, &url)
}
fn texto(sitio: Sitio, url: &str) -> Result<String, String> {
    let mut r = pide(sitio, url, Duration::from_secs(25), true)?;
    r.body_mut().with_config().limit(8 << 20).read_to_string().map_err(|_| format!("la respuesta de {} llegó cortada", sitio.nombre()))
}
/// MotionBGs solo tiene su página: de ella se saca cada video, con su número, y
/// la etiqueta donde siguen los demás.
fn de_motion(t: &str) -> Value {
    let entre = |t: &str, a: &str, b: &str| t.split_once(a).and_then(|x| x.1.split_once(b)).map(|x| x.0.to_owned());
    let uno = |x: &str| {
        let x = x.split("</a>").next()?;
        let mini = entre(x, "/i/c/364x205/media/", ".jpg")?;
        Some(serde_json::json!({ "id": mini.split('/').next()?.parse::<u32>().ok()?, "mini": mini, "nombre": entre(x, " href=/", ">")?, "4k": x.contains(" 4K ") }))
    };
    let sigue = t.split("<link ").find(|x| x.split('>').next().is_some_and(|x| x.ends_with("rel=next"))).and_then(|x| entre(x, "https://motionbgs.com/", "/"));
    serde_json::json!({ "data": t.split("<a title=").skip(1).filter_map(uno).collect::<Vec<_>>(), "sigue": sigue.filter(|e| e.starts_with("tag:")) })
}
fn busca_en(b: &Busqueda, url: &str) -> Result<(Vec<Hallado>, bool), String> {
    let n = b.sitio.nombre();
    let t = texto(b.sitio, url)?;
    let r = match b.sitio {
        Sitio::MotionBgs if !t.contains("motionbgs.com") => return Err(format!("{n} contestó algo que no se entiende. Puede estar en mantenimiento")),
        Sitio::MotionBgs => Ok(de_motion(&t)),
        // Sin resultados no contesta nada.
        Sitio::Safebooru if t.trim().is_empty() => Ok(Value::Array(vec![])),
        _ => serde_json::from_str(&t),
    };
    let v: Value = r.map_err(|_| format!("{n} contestó algo que no se entiende. Puede estar en mantenimiento"))?;
    lee(b, &v).ok_or_else(|| format!("{n} no aceptó esa búsqueda"))
}
fn lee(b: &Busqueda, v: &Value) -> Option<(Vec<Hallado>, bool)> {
    let s = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let n = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
    let (todos, mas) = match b.sitio {
        Sitio::MotionBgs => (v["data"].as_array()?, v["sigue"].is_string()),
        Sitio::Safebooru => {
            let a = v.as_array()?;
            (a, a.len() >= DE_SAFEBOORU)
        }
        Sitio::Wallhaven | Sitio::Anime => (v["data"].as_array()?, n(&v["meta"]["current_page"]) < n(&v["meta"]["last_page"])),
        Sitio::Konachan => {
            let a = v.as_array()?;
            (a, a.len() >= DE_KONACHAN)
        }
        Sitio::Pixabay => {
            let a = v["hits"].as_array()?;
            (a, b.pagina.max(1) as usize * POR_PAGINA < n(&v["totalHits"]) as usize)
        }
    };
    let uno = |x: &Value| {
        let h = match b.sitio {
            Sitio::MotionBgs => {
                let (id, nombre, cuatro_k) = (n(&x["id"]), s(&x["nombre"]), x["4k"] == true);
                let grande = b.medida == Medida::CuatroK;
                if (grande && !cuatro_k) || nombre.is_empty() || !nombre.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c)) || nombre.split('-').any(no_apto) {
                    return None;
                }
                Hallado {
                    sitio: b.sitio,
                    id: format!("mb{id}"),
                    titulo: nombre.replace('-', " "),
                    autor: String::new(),
                    medida: if grande { (3840, 2160) } else { (1920, 1080) },
                    mini: format!("https://motionbgs.com/i/c/364x205/media/{}.jpg", s(&x["mini"])),
                    url: format!("https://motionbgs.com/dl/{}/{id}/", if grande { "4k" } else { "hd" }),
                    pagina: format!("https://motionbgs.com/{nombre}"),
                    se_mueve: true,
                }
            }
            Sitio::Wallhaven | Sitio::Anime => {
                if x["purity"] != "sfw" {
                    return None;
                }
                let id = s(&x["id"]);
                let medida = (n(&x["dimension_x"]), n(&x["dimension_y"]));
                // La búsqueda no trae etiquetas: el nombre es lo que se buscó.
                let titulo = if b.que.trim().is_empty() { "Wallhaven".into() } else { b.que.trim().to_owned() };
                Hallado { sitio: b.sitio, id: format!("wh{id}"), titulo, autor: String::new(), medida, mini: s(&x["thumbs"]["large"]), url: s(&x["path"]), pagina: format!("https://wallhaven.cc/w/{id}"), se_mueve: false }
            }
            Sitio::Konachan | Sitio::Safebooru => {
                let kona = b.sitio == Sitio::Konachan;
                let etiquetas = s(&x["tags"]);
                let quieta = [".jpg", ".jpeg", ".png", ".webp"].iter().any(|e| s(&x["file_url"]).ends_with(e));
                if !quieta || x["rating"] != if kona { "s" } else { "general" } || x["status"] == "deleted" || n(&x["width"]) < n(&x["height"]) || etiquetas.split(' ').any(no_apto) {
                    return None;
                }
                let id = n(&x["id"]);
                let titulo: Vec<_> = etiquetas.split(' ').filter(|t| !t.is_empty() && *t != "tagme").take(4).map(|t| t.replace('_', " ")).collect();
                Hallado {
                    sitio: b.sitio,
                    id: format!("{}{id}", if kona { "kc" } else { "sb" }),
                    titulo: if titulo.is_empty() { b.sitio.nombre().into() } else { titulo.join(", ") },
                    autor: s(&x["author"]),
                    medida: (n(&x["width"]), n(&x["height"])),
                    mini: s(&x["preview_url"]),
                    url: s(&x["file_url"]),
                    pagina: if kona { format!("https://konachan.net/post/show/{id}") } else { format!("https://safebooru.org/index.php?page=post&s=view&id={id}") },
                    se_mueve: false,
                }
            }
            Sitio::Pixabay => {
                let id = n(&x["id"]);
                // El más grande que quepa; sin saber el peso, no el de 4K.
                let d = ["large", "medium", "small", "tiny"].iter().map(|k| &x["videos"][*k]).find(|d| {
                    let peso = d["size"].as_u64().unwrap_or(0);
                    !s(&d["url"]).is_empty() && peso > 0 && peso <= TOPE
                })?;
                Hallado {
                    sitio: b.sitio,
                    id: format!("px{id}"),
                    titulo: Some(s(&x["tags"])).filter(|t| !t.is_empty()).unwrap_or_else(|| "Video".into()),
                    autor: s(&x["user"]),
                    medida: (n(&d["width"]), n(&d["height"])),
                    mini: s(&x["videos"]["tiny"]["thumbnail"]),
                    url: s(&d["url"]),
                    pagina: format!("https://pixabay.com/videos/id-{id}/"),
                    se_mueve: true,
                }
            }
        };
        (h.id.len() > 2 && h.id.bytes().all(|c| c.is_ascii_alphanumeric()) && b.sitio.permite(&h.url) && b.sitio.permite(&h.mini)).then_some(h)
    };
    Some((todos.iter().filter_map(uno).collect(), mas))
}

// ── La red ───────────────────────────────────────────────────────────────
/// Cuándo se le puede volver a pedir algo a cada sitio, y hasta cuándo dijo
/// que esperáramos.
static RITMO: Mutex<[(Option<Instant>, Option<Instant>); 6]> = Mutex::new([(None, None); 6]);
const ENTRE: Duration = Duration::from_secs(1);

fn pide(sitio: Sitio, url: &str, plazo: Duration, despacio: bool) -> Result<ureq::http::Response<ureq::Body>, String> {
    let n = sitio.nombre();
    let a: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(12))).timeout_recv_response(Some(Duration::from_secs(25))).timeout_global(Some(plazo)).max_redirects(0).http_status_as_error(false).build().into();
    let mut url = url.to_owned();
    for _ in 0..4 {
        // También cada desvío: solo se habla con ese sitio.
        if !sitio.permite(&url) {
            return Err(format!("{n} mandó a otro sitio, y ahí no se entra"));
        }
        let espera = {
            let mut r = RITMO.lock().unwrap_or_else(|e| e.into_inner());
            let (turno, hasta) = &mut r[sitio as usize];
            let ya = Instant::now();
            if let Some(h) = hasta.filter(|h| *h > ya) {
                return Err(format!("{n} pidió ir más despacio. Prueba en {} s", (h - ya).as_secs() + 1));
            }
            if despacio {
                let mio = turno.map_or(ya, |t| t.max(ya));
                *turno = Some(mio + ENTRE);
                mio - ya
            } else {
                Duration::ZERO
            }
        };
        std::thread::sleep(espera);
        let r = a.get(&url).header("User-Agent", "fondos-de-escritorio/1.0").call().map_err(|e| {
            log::info!("fondos: {n}: {}", e.to_string().split('?').next().unwrap_or_default());
            if matches!(e, ureq::Error::Timeout(_)) { format!("{n} tardó demasiado. Prueba otra vez") } else { format!("no se pudo conectar con {n}. Revisa tu internet") }
        })?;
        let c = r.status().as_u16();
        let cabecera = |k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
        match c {
            200..=299 => return Ok(r),
            301 | 302 | 303 | 307 | 308 => {
                let a = cabecera("location");
                url = match (a.strip_prefix('/'), url.parse::<Uri>()) {
                    (Some(x), Ok(u)) if !x.starts_with('/') => format!("{}://{}{a}", u.scheme_str().unwrap_or("https"), u.authority().map_or("", |x| x.as_str())),
                    _ => a,
                };
            }
            421 | 429 => {
                let s = cabecera("retry-after").parse::<u64>().unwrap_or(60).clamp(5, 3600);
                RITMO.lock().unwrap_or_else(|e| e.into_inner())[sitio as usize].1 = Some(Instant::now() + Duration::from_secs(s));
                return Err(format!("{n} pidió ir más despacio. Prueba en {s} s"));
            }
            400 | 401 if sitio == Sitio::Pixabay => return Err("Pixabay no aceptó esa clave. Revisa que esté completa".into()),
            401 | 403 => return Err(format!("{n} no dejó entrar. Prueba más tarde")),
            404 | 410 => return Err(format!("{n} ya no lo tiene")),
            _ => return Err(format!("{n} tiene problemas ahora mismo ({c}). Prueba más tarde")),
        }
    }
    Err(format!("{n} da demasiadas vueltas"))
}

/// La miniatura de uno de los que se encontraron.
pub fn miniatura(sitio: Sitio, url: &str, lado: u32) -> Result<egui::ColorImage, String> {
    let mut r = pide(sitio, url, Duration::from_secs(40), false)?;
    let d = r.body_mut().with_config().limit(TOPE_MINI).read_to_vec().map_err(|e| e.to_string())?;
    crate::imagenes::primera(&d, lado)
}

/// Baja uno a esa carpeta. `va` es cuánto lleva, de 0 a 100, y `aviso` se llama
/// cada vez que cambia. No abre nada que no sea una imagen o un video.
pub fn baja(h: &Hallado, dir: &Path, va: &AtomicU8, aviso: impl Fn()) -> Result<PathBuf, String> {
    if let Some(r) = ya_esta(&lista(dir)?, &h.id) {
        return Ok(r);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("no se puede usar esa carpeta: {e}"))?;
    let mut r = pide(h.sitio, &h.url, Duration::from_secs(600), false)?;
    let grande = || format!("pesa más de {} MB", TOPE >> 20);
    let total = r.body().content_length();
    if total.is_some_and(|t| t > TOPE) {
        return Err(grande());
    }
    // Junto a donde va a quedar, y con otro nombre hasta que esté entero.
    let mut f = tempfile_en(dir)?;
    let mut lee = r.body_mut().as_reader().take(TOPE + 1);
    let mut trozo = vec![0; 128 * 1024];
    let mut lleva = 0u64;
    loop {
        let n = lee.read(&mut trozo).map_err(|_| "la descarga se cortó")?;
        if n == 0 {
            break;
        }
        f.1.write_all(&trozo[..n]).map_err(|e| format!("no se pudo guardar: {e}"))?;
        lleva += n as u64;
        if lleva > TOPE {
            return Err(grande());
        }
        if let Some(t) = total.filter(|t| *t > 0) {
            let p = (lleva * 100 / t).min(99) as u8;
            if va.swap(p, Ordering::Relaxed) != p {
                aviso();
            }
        }
    }
    if lleva == 0 || total.is_some_and(|t| t != lleva) {
        return Err("la descarga se cortó".into());
    }
    f.1.sync_all().map_err(|e| format!("no se pudo guardar: {e}"))?;
    let ext = extension(&f.0.0, h.se_mueve).ok_or("lo que llegó no es una imagen ni un video")?;
    // Que se pueda ver entero: así no queda uno dañado en la carpeta.
    if !h.se_mueve || crate::sonido::hay("ffmpeg") {
        crate::imagenes::miniatura(&f.0.0, 64).map_err(|_| "llegó dañado")?;
    }
    let a = crate::ventana::destino_libre(dir, &format!("{}-{}.{ext}", limpio(&h.titulo), h.id));
    std::fs::rename(&f.0.0, &a).map_err(|e| format!("no se pudo guardar: {e}"))?;
    Ok(a)
}

/// Se borra solo si no llegó a su nombre.
struct Parte(PathBuf);
impl Drop for Parte {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
fn tempfile_en(dir: &Path) -> Result<(Parte, std::fs::File), String> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let r = dir.join(format!(".fondo-{}-{}.parte", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let f = std::fs::File::create(&r).map_err(|e| format!("no se puede guardar en esa carpeta: {e}"))?;
    Ok((Parte(r), f))
}
/// Por lo que es, no por lo que dice su dirección.
fn extension(r: &Path, se_mueve: bool) -> Option<&'static str> {
    let mut d = vec![];
    std::fs::File::open(r).ok()?.take(64).read_to_end(&mut d).ok()?;
    match crate::imagenes::clase(&d) {
        Clase::Video(e) => se_mueve.then_some(e),
        _ if se_mueve => None,
        _ => match image::guess_format(&d).ok()? {
            image::ImageFormat::Jpeg => Some("jpg"),
            image::ImageFormat::Png => Some("png"),
            image::ImageFormat::WebP => Some("webp"),
            image::ImageFormat::Gif => Some("gif"),
            _ => None,
        },
    }
}
fn limpio(t: &str) -> String {
    let t: String = t.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let t = t.split('-').filter(|x| !x.is_empty()).collect::<Vec<_>>().join("-");
    // En bytes caben 255, y hay letras de varios.
    let t: String = t.chars().take(50).collect();
    if t.is_empty() { "fondo".into() } else { t }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    fn b(sitio: Sitio, que: &str, medida: Medida) -> Busqueda {
        Busqueda { sitio, que: que.into(), medida, pagina: 2, llave: "K 1".into() }
    }
    fn png() -> Vec<u8> {
        let mut v = std::io::Cursor::new(vec![]);
        image::RgbImage::from_fn(320, 180, |x, y| image::Rgb([x as u8, y as u8, 90])).write_to(&mut v, image::ImageFormat::Png).unwrap();
        v.into_inner()
    }
    /// Contesta lo mismo a cada pedido, una vez por respuesta.
    fn sitio(v: Vec<Vec<u8>>) -> String {
        let oye = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let a = format!("http://{}", oye.local_addr().unwrap());
        std::thread::spawn(move || {
            for r in v {
                let (mut s, _) = oye.accept().unwrap();
                let mut b = [0; 4096];
                let _ = s.read(&mut b);
                let _ = s.write_all(&r);
            }
        });
        a
    }
    fn http(cabeza: &str, d: &[u8]) -> Vec<u8> {
        [format!("HTTP/1.1 {cabeza}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", d.len()).as_bytes(), d].concat()
    }
    fn hallado(url: String) -> Hallado {
        Hallado { sitio: Sitio::Wallhaven, id: "whabc1".into(), titulo: "Montañas / de «noche»: ../x".into(), autor: String::new(), medida: (320, 180), mini: url.clone(), url, pagina: String::new(), se_mueve: false }
    }

    #[test]
    fn siempre_se_pide_lo_apto() {
        let u = direccion(&b(Sitio::Wallhaven, " cielo  azul&purity=111 ", Medida::FullHd));
        assert!(u.contains("purity=100&") && u.contains("&q=cielo%20azul%26purity%3D111") && u.contains("atleast=1920x1080") && u.contains("page=2"), "{u}");
        let u = direccion(&b(Sitio::Konachan, "Night_Sky rating:e -rating:safe ~rating:q", Medida::CuatroK));
        assert!(u.ends_with("tags=night_sky%20width%3A%3E%3D3840%20height%3A%3E%3D2160%20rating%3Asafe"), "{u}");
        assert!(direccion(&b(Sitio::Anime, "x", Medida::Cualquiera)).contains("categories=010&purity=100&"));
        let u = direccion(&b(Sitio::Safebooru, "Scenery rating:explicit -rating:general {rating:e sort:id", Medida::FullHd));
        assert!(u.ends_with("pid=1&tags=scenery%20width%3A%3E%3D1920%20height%3A%3E%3D1080%20sort%3Ascore%3Adesc%20rating%3Ageneral"), "{u}");
        assert_eq!(direccion(&b(Sitio::MotionBgs, "", Medida::Cualquiera)), "https://motionbgs.com/tag:anime/2/");
        let u = direccion(&b(Sitio::Pixabay, "mar", Medida::Cualquiera));
        assert!(u.contains("safesearch=true") && u.contains("key=K%201&") && u.contains("&q=mar"), "{u}");
        for s in Sitio::TODOS {
            assert!(s.permite(&direccion(&b(s, "ñandú 日本", Medida::CuatroK))));
        }
    }

    #[test]
    fn solo_se_habla_con_su_sitio() {
        let w = Sitio::Wallhaven;
        assert!(w.permite("https://w.wallhaven.cc/full/a.jpg") && w.permite("https://wallhaven.cc:443/x"));
        for u in ["http://wallhaven.cc/x", "https://wallhaven.cc.malo.com/x", "https://malo.com/wallhaven.cc", "https://yo@wallhaven.cc/x", "https://wallhaven.cc:8443/x", "file:///etc/passwd", "/x", ""] {
            assert!(!w.permite(u), "{u}");
        }
        assert!(!w.permite("https://konachan.net/x"));
    }

    #[test]
    fn se_leen_las_respuestas() {
        let v = json!({"data": [
            {"id": "rddgwm", "purity": "sfw", "dimension_x": 2500, "dimension_y": 1401, "path": "https://w.wallhaven.cc/full/rd/wallhaven-rddgwm.jpg", "thumbs": {"large": "https://th.wallhaven.cc/lg/rd/rddgwm.jpg"}},
            {"id": "otro", "purity": "sketchy", "path": "https://w.wallhaven.cc/o.jpg", "thumbs": {"large": "https://th.wallhaven.cc/o.jpg"}},
            {"id": "../x", "purity": "sfw", "path": "https://w.wallhaven.cc/o.jpg", "thumbs": {"large": "https://th.wallhaven.cc/o.jpg"}},
            {"id": "fuera", "purity": "sfw", "path": "https://malo.com/o.jpg", "thumbs": {"large": "https://th.wallhaven.cc/o.jpg"}},
        ], "meta": {"current_page": 1, "last_page": 9}});
        let (h, mas) = lee(&b(Sitio::Wallhaven, "bosque", Medida::Cualquiera), &v).unwrap();
        assert!(mas && h.len() == 1);
        assert_eq!((h[0].id.as_str(), h[0].titulo.as_str(), h[0].medida, h[0].pagina.as_str()), ("whrddgwm", "bosque", (2500, 1401), "https://wallhaven.cc/w/rddgwm"));

        let k = |id: u32, rating: &str, tags: &str| json!({"id": id, "rating": rating, "tags": tags, "author": "ana", "status": "active", "width": 1920, "height": 1080, "file_url": "https://konachan.net/image/a/b%20c.png", "preview_url": "https://konachan.net/data/preview/a.jpg"});
        let v = json!([k(1, "s", "night_sky scenery tagme stars"), k(2, "q", "sky"), k(3, "s", "sky bikini"), {"id": "raro"}, 7]);
        let (h, mas) = lee(&b(Sitio::Konachan, "", Medida::Cualquiera), &v).unwrap();
        assert!(!mas && h.len() == 1);
        assert_eq!((h[0].id.as_str(), h[0].titulo.as_str(), h[0].autor.as_str()), ("kc1", "night sky, scenery, stars", "ana"));

        let v = json!({"totalHits": 100, "hits": [{"id": 125, "tags": "mar, olas", "user": "leo", "videos": {
            "large": {"url": "https://cdn.pixabay.com/video/l.mp4", "size": 90_000_000, "width": 3840, "height": 2160},
            "medium": {"url": "https://cdn.pixabay.com/video/m.mp4", "size": 9_000_000, "width": 1920, "height": 1080},
            "tiny": {"url": "https://cdn.pixabay.com/video/t.mp4", "size": 900_000, "thumbnail": "https://cdn.pixabay.com/video/t.jpg"}}}]});
        let (h, mas) = lee(&b(Sitio::Pixabay, "mar", Medida::Cualquiera), &v).unwrap();
        assert!(mas && h[0].se_mueve && h[0].medida == (1920, 1080), "el de 4K pesa demasiado: {h:?}");
        let s = |id: u32, rating: &str, tags: &str, ext: &str| json!({"id": id, "rating": rating, "tags": tags, "width": 1920, "height": 1080, "file_url": format!("https://safebooru.org/images/1/a.{ext}"), "preview_url": "https://safebooru.org/thumbnails/1/a.jpg"});
        let v = json!([s(1, "general", "city night", "png"), s(2, "questionable", "city", "png"), s(3, "general", "bikini", "png"), s(4, "general", "city", "mp4")]);
        let (h, mas) = lee(&b(Sitio::Safebooru, "", Medida::Cualquiera), &v).unwrap();
        assert!(!mas && h.len() == 1 && h[0].id == "sb1");
        // Un error con forma de respuesta.
        assert!(lee(&b(Sitio::Konachan, "", Medida::Cualquiera), &json!({"success": false})).is_none());
    }

    #[test]
    fn los_videos_de_anime_salen_de_la_pagina() {
        let uno = |id: u32, n: &str, k: &str| format!(r#"<a title="X &amp; Y" href=/{n}> <figure><source srcset=/i/c/364x205/media/{id}/{n}.3840x2160.jpg.webp type=image/webp><img src=/i/c/364x205/media/{id}/{n}.3840x2160.jpg></figure> <span class=ttl>X</span> <span class=frm> {k} </span> </a>"#);
        let t = format!("<link href=https://motionbgs.com/tag:naruto-art/ rel=canonical><link href=https://motionbgs.com/tag:naruto-art/2/ rel=next><a title=\"Otro\" href=/tag:car/>Car</a>{}{}{}", uno(10050, "galaxy-eyes", "4K"), uno(7, "girl-in-bikini", "4K"), uno(8, "old-one", "HD"));
        let v = de_motion(&t);
        assert_eq!(v["sigue"], "tag:naruto-art");
        let (h, mas) = lee(&b(Sitio::MotionBgs, "naruto", Medida::Cualquiera), &v).unwrap();
        assert!(mas && h.iter().map(|h| h.id.as_str()).eq(["mb10050", "mb8"]));
        assert_eq!((h[0].titulo.as_str(), h[0].url.as_str(), h[0].mini.as_str()), ("galaxy eyes", "https://motionbgs.com/dl/hd/10050/", "https://motionbgs.com/i/c/364x205/media/10050/galaxy-eyes.3840x2160.jpg"));
        let (h, _) = lee(&b(Sitio::MotionBgs, "", Medida::CuatroK), &v).unwrap();
        assert!(h.len() == 1 && h[0].url.contains("/dl/4k/10050/"));
        assert_eq!(de_motion("<html>nada</html>"), json!({"data": [], "sigue": null}));
    }

    #[test]
    fn baja_una_vez_y_solo_imagenes() {
        let d = tempfile::tempdir().unwrap();
        // La carpeta todavía no existe: se crea.
        let dir = d.path().join("Mis fondos");
        assert_eq!(lista(&dir), Ok(vec![]));
        let va = AtomicU8::new(0);
        let a = sitio(vec![http("302 Found\r\nLocation: /otra", b""), http("200 OK", &png())]);
        let r = baja(&hallado(format!("{a}/x.jpg")), &dir, &va, || {}).unwrap();
        assert_eq!(r, dir.join("Montañas-de-noche-x-whabc1.png"), "por lo que es, no por su dirección");
        assert!(va.load(Ordering::Relaxed) == 99);
        // Otra vez no se pide: ese sitio ya no contesta.
        assert_eq!(baja(&hallado(format!("{a}/x.jpg")), &dir, &va, || {}), Ok(r.clone()));
        let v = lista(&dir).unwrap();
        assert!(v.len() == 1 && ya_esta(&v, "whabc1").is_some() && ya_esta(&v, "abc1").is_none() && ya_esta(&v, "whabc").is_none());

        // Lo que no sirve no deja rastro.
        let cortada = {
            let p = png();
            [format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", p.len()).as_bytes(), &p[..p.len() / 2]].concat()
        };
        let danada = png()[..200].to_vec();
        let mala = |r: Vec<u8>| baja(&Hallado { id: "whotro".into(), ..hallado(format!("{}/x.jpg", sitio(vec![r]))) }, &dir, &va, || {}).unwrap_err();
        assert!(mala(http("200 OK", b"<html>hola</html>")).contains("no es una imagen"));
        assert!(mala(http("200 OK", b"MZ\x90\0 programa")).contains("no es una imagen"));
        assert!(mala(cortada).contains("cortó"));
        assert!(mala(http("200 OK", &danada)).contains("dañado"));
        assert!(mala(http("302 Found\r\nLocation: https://malo.com/x.jpg", b"")).contains("otro sitio"));
        assert!(mala(b"HTTP/1.1 200 OK\r\nContent-Length: 99000000\r\n\r\n".to_vec()).contains("64 MB"));
        assert!(mala(http("404 Not Found", b"")).contains("ya no lo tiene"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn si_piden_esperar_se_espera() {
        // Pixabay, para no frenar a las otras pruebas.
        let x = b(Sitio::Pixabay, "", Medida::Cualquiera);
        assert!(busca_en(&x, &sitio(vec![http("400 Bad Request", b"[ERROR 400]")])).unwrap_err().contains("clave"));
        let a = sitio(vec![http("429 Too Many Requests\r\nRetry-After: 30", b"")]);
        assert!(busca_en(&x, &a).unwrap_err().contains("30 s"));
        // Sin volver a pedirle nada.
        assert!(busca_en(&x, &a).unwrap_err().contains("más despacio"));
    }

    #[test]
    fn la_carpeta_los_nuevos_primero() {
        let d = tempfile::tempdir().unwrap();
        for (i, n) in ["viejo.PNG", "nota.txt", ".oculto.png", "video.mp4", "vacio.jpg"].iter().enumerate() {
            let f = std::fs::File::create(d.path().join(n)).unwrap();
            f.set_len(if *n == "vacio.jpg" { 0 } else { 9 }).unwrap();
            f.set_modified(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(i as u64 * 60)).unwrap();
        }
        std::fs::create_dir(d.path().join("dir.png")).unwrap();
        let v = lista(d.path()).unwrap();
        assert_eq!(v.iter().map(|s| (s.nombre.as_str(), s.se_mueve)).collect::<Vec<_>>(), [("video", true), ("viejo", false)]);
    }

    /// A mano: `cargo test --release sitios_de_verdad -- --ignored`. Busca una vez en cada
    /// sitio, mira una miniatura y baja un video, que se borra.
    #[test]
    #[ignore = "sale a internet"]
    fn sitios_de_verdad() {
        for (sitio, que) in [(Sitio::Wallhaven, "forest"), (Sitio::Wallhaven, ""), (Sitio::Anime, "naruto"), (Sitio::Anime, ""), (Sitio::MotionBgs, "naruto"), (Sitio::MotionBgs, ""), (Sitio::Safebooru, "scenery"), (Sitio::Safebooru, ""), (Sitio::Konachan, "scenic"), (Sitio::Konachan, "")] {
            for medida in [Medida::Cualquiera, Medida::FullHd] {
                let (v, mas) = busca(&Busqueda { sitio, que: que.into(), medida, pagina: 1, llave: String::new() }).unwrap();
                println!("{sitio:?} «{que}» {medida:?}: {} mas={mas} {:?}", v.len(), v.first().map(|h| (&h.titulo, h.medida)));
                assert!(v.len() > 5 && mas);
                let (w, _) = busca(&Busqueda { sitio, que: que.into(), medida, pagina: 2, llave: String::new() }).unwrap();
                assert!(!w.is_empty() && w[0].id != v[0].id, "la segunda página es otra");
                assert!(v.iter().all(|h| h.medida.0 >= h.medida.1 && h.medida.0 >= medida.minimo().0));
                miniatura(sitio, &v[0].mini, 320).unwrap();
            }
        }
        // Los videos salen de una página y no de un servicio: que de verdad bajen.
        let d = tempfile::tempdir().unwrap();
        let (v, _) = busca(&Busqueda { sitio: Sitio::MotionBgs, pagina: 1, ..Default::default() }).unwrap();
        let r = baja(&v[0], d.path(), &Default::default(), || {}).unwrap();
        assert!(r.extension().is_some_and(|e| e == "mp4"), "{r:?}");
    }
}
