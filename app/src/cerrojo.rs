//! La contraseña de la ventana: cuándo se pide, si es la buena y cuánto hay
//! que esperar después de fallar. No sabe dibujar ni mirar el reloj: el
//! momento llega de fuera, para poder probar cada tiempo sin esperarlo.
//!
//! Protege la ventana, no cifra los archivos: quien pueda leer la carpeta de
//! datos puede leer el historial, y también borrar esto.

use argon2::{Algorithm, Argon2, Params, Version};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;
use zeroize::Zeroize;

/// Menos que esto se adivina a mano.
pub const MINIMO: usize = 4;
/// Memoria (KiB) y vueltas de Argon2id: cerca de una décima de segundo.
const COSTO: (u32, u32) = (64 * 1024, 3);
/// Fallos seguidos que no hacen esperar.
const GRATIS: u32 = 4;

/// Cuánto vale haberla escrito.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Vale {
    /// Se pide cada vez que se abre la ventana.
    #[default]
    Cada,
    /// Minutos desde el último uso.
    Minutos(u32),
    /// Hasta que se bloquee el equipo.
    Sesion,
}
impl Vale {
    pub const TODOS: [(Vale, &'static str); 5] = [
        (Vale::Cada, "Cada vez que se abre"),
        (Vale::Minutos(5), "Tras 5 minutos sin usarla"),
        (Vale::Minutos(15), "Tras 15 minutos sin usarla"),
        (Vale::Minutos(60), "Tras 1 hora sin usarla"),
        (Vale::Sesion, "Al bloquear el equipo"),
    ];
    fn numero(self) -> i64 {
        match self {
            Vale::Cada => 0,
            Vale::Minutos(m) => m as i64,
            Vale::Sesion => -1,
        }
    }
    /// Lo que no se entienda, lo más estricto.
    fn de(n: i64) -> Vale {
        Vale::TODOS.iter().map(|x| x.0).find(|v| v.numero() == n).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Momento {
    pub unix: i64,
    /// Segundos desde que arrancó el equipo, dormido o no.
    pub corrido: f64,
    /// De esos, cuántos estuvo suspendido.
    pub dormido: f64,
}
impl Momento {
    pub fn ya() -> Momento {
        let unix = chrono::Utc::now().timestamp();
        #[cfg(target_os = "linux")]
        {
            use rustix::time::{ClockId, clock_gettime};
            let s = |c| {
                let t = clock_gettime(c);
                t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
            };
            let (m, b) = (s(ClockId::Monotonic), s(ClockId::Boottime));
            Momento { unix, corrido: b, dormido: b - m }
        }
        #[cfg(not(target_os = "linux"))]
        {
            static T: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            Momento { unix, corrido: T.get_or_init(std::time::Instant::now).elapsed().as_secs_f64(), dormido: 0.0 }
        }
    }
}

/// Por qué no se abrió.
#[derive(Debug, PartialEq)]
pub enum Fallo {
    Mala,
    /// Demasiados fallos: segundos que faltan.
    Espera(i64),
    /// No se pudo guardar.
    Disco(String),
}
impl std::fmt::Display for Fallo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fallo::Mala => write!(f, "Esa no es la contraseña"),
            Fallo::Espera(s) => write!(f, "Demasiados intentos. Espera {}", dice_espera(*s)),
            Fallo::Disco(e) => write!(f, "No se pudo guardar: {e}"),
        }
    }
}
pub fn dice_espera(s: i64) -> String {
    if s < 60 { format!("{s} s") } else { format!("{}:{:02} min", s / 60, s % 60) }
}

/// Cómo va lo de «Olvidé la contraseña».
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Olvido {
    #[default]
    No,
    /// Se pidió desvincular, pero todavía no consta que pasara.
    Pedido,
    /// Ya no hay cuenta: si vuelve la misma, es de quien tiene el teléfono.
    Desvinculado,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Guardado {
    sal: Vec<u8>,
    hash: Vec<u8>,
    costo: (u32, u32),
    vale: Vale,
    /// De qué cuenta es, sin decir el número.
    cuenta: String,
    fallos: u32,
    /// Hora Unix desde la que se puede volver a intentar.
    espera: i64,
    olvido: Olvido,
}

fn hexa(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
fn de_hexa(v: &Value) -> Option<Vec<u8>> {
    let t = v.as_str().filter(|t| t.len() % 2 == 0 && t.is_ascii())?;
    (0..t.len()).step_by(2).map(|i| u8::from_str_radix(&t[i..i + 2], 16).ok()).collect()
}

fn deriva(clave: &str, sal: &[u8], (m, t): (u32, u32)) -> Option<[u8; 32]> {
    let mut r = [0; 32];
    let p = Params::new(m, t, 1, Some(32)).ok()?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, p).hash_password_into(clave.as_bytes(), sal, &mut r).ok()?;
    Some(r)
}

impl Guardado {
    fn nuevo(clave: &str, vale: Vale, cuenta: String) -> Option<Guardado> {
        let mut sal = vec![0; 16];
        getrandom::fill(&mut sal).ok()?;
        Some(Guardado { hash: deriva(clave, &sal, COSTO)?.into(), sal, costo: COSTO, vale, cuenta, ..Default::default() })
    }
    fn es(&self, clave: &str) -> bool {
        let Some(mut h) = deriva(clave, &self.sal, self.costo) else { return false };
        // Sin parar en la primera diferencia, para no dar pistas con el tiempo.
        let igual = self.hash.len() == h.len() && h.iter().zip(&self.hash).fold(0, |d, (a, b)| d | (a ^ b)) == 0;
        h.zeroize();
        igual
    }
    fn lee(b: &[u8]) -> Option<Guardado> {
        let v: Value = serde_json::from_slice(b).ok()?;
        let n = |c: &str, tope: u64| v[c].as_u64().filter(|x| *x > 0 && *x <= tope).map(|x| x as u32);
        Some(Guardado {
            sal: de_hexa(&v["sal"]).filter(|s| s.len() >= 8)?,
            hash: de_hexa(&v["hash"]).filter(|h| h.len() == 32)?,
            // Un archivo raro no debe poder pedir toda la memoria.
            costo: (n("memoria", 1 << 20)?, n("vueltas", 64)?),
            vale: Vale::de(v["vale"].as_i64().unwrap_or(0)),
            cuenta: v["cuenta"].as_str().unwrap_or_default().into(),
            fallos: v["fallos"].as_u64().unwrap_or(0).min(1000) as u32,
            espera: v["espera"].as_i64().unwrap_or(0),
            olvido: match v["olvido"].as_u64() {
                Some(1) => Olvido::Pedido,
                Some(2) => Olvido::Desvinculado,
                _ => Olvido::No,
            },
        })
    }
    fn json(&self) -> Value {
        json!({
            "algoritmo": "argon2id", "sal": hexa(&self.sal), "hash": hexa(&self.hash), "memoria": self.costo.0, "vueltas": self.costo.1,
            "vale": self.vale.numero(), "cuenta": self.cuenta, "fallos": self.fallos, "espera": self.espera, "olvido": self.olvido as u8,
        })
    }
}

/// Lo que se espera tras tantos fallos seguidos, en segundos.
fn castigo(fallos: u32) -> i64 {
    match fallos {
        0..=GRATIS => 0,
        n => (30i64 << (n - GRATIS - 1).min(7)).min(3600),
    }
}

/// Desde cuándo está abierto.
#[derive(Clone, Copy, Debug)]
struct Uso {
    ultimo: f64,
    dormido: f64,
}

#[derive(Default)]
pub struct Cerrojo {
    /// Dónde se guarda. La demostración no guarda nada.
    archivo: Option<PathBuf>,
    guardado: Option<Guardado>,
    /// Había contraseña pero su archivo no se entiende: se queda cerrado y
    /// solo se sale volviendo a vincular.
    danado: bool,
    /// La cuenta vinculada, cuando se sabe.
    cuenta: String,
    abierto: Option<Uso>,
}

impl Cerrojo {
    pub fn abre(archivo: Option<PathBuf>) -> Cerrojo {
        let mut c = Cerrojo { archivo, ..Default::default() };
        if let Some(a) = &c.archivo {
            match std::fs::read(a) {
                Ok(b) => {
                    c.guardado = Guardado::lee(&b);
                    c.danado = c.guardado.is_none();
                }
                // Si está pero no se puede leer, tampoco se abre.
                Err(e) => c.danado = e.kind() != std::io::ErrorKind::NotFound,
            }
        }
        if c.danado {
            c.guardado = Some(Guardado::default());
        }
        c
    }

    /// Solo del usuario, y de golpe: un corte de luz no la deja a medias.
    fn escribe(&self) -> Result<(), Fallo> {
        let Some(a) = &self.archivo else { return Ok(()) };
        let r = match &self.guardado {
            None => match std::fs::remove_file(a) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
            Some(g) => {
                let nuevo = a.with_extension("json.nuevo");
                let _ = std::fs::remove_file(&nuevo);
                let mut o = std::fs::OpenOptions::new();
                o.write(true).create_new(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
                o.open(&nuevo)
                    .and_then(|mut f| {
                        use std::io::Write;
                        f.write_all(g.json().to_string().as_bytes())?;
                        f.sync_all()
                    })
                    .and_then(|()| std::fs::rename(&nuevo, a))
            }
        };
        r.map_err(|e| Fallo::Disco(e.to_string()))
    }

    /// Hay contraseña y es de esta cuenta. Mientras no se sepa cuál es la
    /// cuenta, cuenta como suya.
    pub fn puesto(&self) -> bool {
        self.guardado.as_ref().is_some_and(|g| g.cuenta.is_empty() || self.cuenta.is_empty() || g.cuenta == self.cuenta)
    }
    pub fn vale(&self) -> Vale {
        self.guardado.as_ref().map(|g| g.vale).unwrap_or_default()
    }

    pub fn cerrado(&self, t: Momento) -> bool {
        self.puesto()
            && match self.abierto {
                None => true,
                // Un poco de margen: los dos relojes no se leen a la vez.
                Some(u) => t.dormido - u.dormido > 0.5 || matches!(self.vale(), Vale::Minutos(m) if t.corrido - u.ultimo >= m as f64 * 60.0),
            }
    }
    /// Dice una sola vez que se acaba de cerrar.
    pub fn mira(&mut self, t: Momento) -> bool {
        self.abierto.is_some() && self.cerrado(t) && {
            self.abierto = None;
            true
        }
    }
    /// Alguien la está usando.
    pub fn usa(&mut self, t: Momento) {
        if !self.cerrado(t)
            && let Some(u) = &mut self.abierto
        {
            u.ultimo = t.corrido;
        }
    }
    /// Cuánto falta para que se cierre sola. `None`: el tiempo no la cierra.
    pub fn falta(&self, t: Momento) -> Option<Duration> {
        let (Some(u), Vale::Minutos(m), true) = (self.abierto, self.vale(), self.puesto()) else { return None };
        // Un poco más, para no despertar justo antes.
        Some(Duration::from_secs_f64((u.ultimo + m as f64 * 60.0 - t.corrido).max(0.0) + 0.05))
    }

    #[cfg(test)]
    pub fn envejece(&mut self, s: f64) {
        self.abierto.as_mut().expect("abierto").ultimo -= s;
    }

    // ── Lo que la cierra ─────────────────────────────────────────────────
    // Con `falta` y `cerrado` basta para el tiempo; esto es lo demás. Quien
    // llama no pregunta si pasó algo: lo dirá `mira`.
    pub fn cierra(&mut self) {
        if let Some(u) = &mut self.abierto {
            u.dormido = f64::NEG_INFINITY;
        }
    }
    /// Se cerró la ventana, o se va a mostrar de nuevo.
    pub fn otra_vez(&mut self) {
        if self.vale() == Vale::Cada {
            self.cierra();
        }
    }
    pub fn equipo_bloqueado(&mut self) {
        if self.vale() == Vale::Sesion {
            self.cierra();
        }
    }

    // ── La contraseña ────────────────────────────────────────────────────
    /// Segundos que faltan para poder intentarlo.
    pub fn espera(&self, t: Momento) -> Option<i64> {
        let g = self.guardado.as_ref()?;
        // Si atrasaron el reloj, no más de lo que tocaba.
        Some((g.espera - t.unix).min(castigo(g.fallos))).filter(|s| *s > 0)
    }

    fn comprueba(&mut self, clave: &str, t: Momento) -> Result<(), Fallo> {
        if let Some(s) = self.espera(t) {
            return Err(Fallo::Espera(s));
        }
        let danado = self.danado;
        let Some(g) = &mut self.guardado else { return Ok(()) };
        // Se anota antes de probar: cerrar el programa a la mitad no lo borra.
        g.fallos += 1;
        g.espera = t.unix + castigo(g.fallos);
        self.escribe()?;
        let g = self.guardado.as_mut().expect("se acaba de usar");
        if danado || !g.es(clave) {
            return Err(self.espera(t).map_or(Fallo::Mala, Fallo::Espera));
        }
        (g.fallos, g.espera, g.olvido) = (0, 0, Olvido::No);
        self.escribe()
    }

    pub fn prueba(&mut self, clave: &str, t: Momento) -> Result<(), Fallo> {
        self.comprueba(clave, t)?;
        self.abierto = Some(Uso { ultimo: t.corrido, dormido: t.dormido });
        Ok(())
    }

    /// Pone la primera. Para lo demás está `cambia`.
    pub fn pon(&mut self, clave: &str, vale: Vale, t: Momento) -> Result<(), Fallo> {
        if self.puesto() {
            return Err(Fallo::Mala);
        }
        self.reemplaza(Guardado::nuevo(clave, vale, self.cuenta.clone()), t)
    }
    /// `nueva` vacía deja la misma.
    pub fn cambia(&mut self, actual: &str, nueva: &str, vale: Vale, t: Momento) -> Result<(), Fallo> {
        self.comprueba(actual, t)?;
        let g = self.guardado.clone().map(|g| Guardado { vale, ..g });
        self.reemplaza(if nueva.is_empty() { g } else { Guardado::nuevo(nueva, vale, self.cuenta.clone()) }, t)
    }
    fn reemplaza(&mut self, g: Option<Guardado>, t: Momento) -> Result<(), Fallo> {
        let Some(g) = g else { return Err(Fallo::Disco("el sistema no dio números al azar".into())) };
        let antes = self.guardado.replace(g);
        if let Err(e) = self.escribe() {
            self.guardado = antes;
            return Err(e);
        }
        self.abierto = Some(Uso { ultimo: t.corrido, dormido: t.dormido });
        Ok(())
    }
    pub fn quita(&mut self, actual: &str, t: Momento) -> Result<(), Fallo> {
        self.comprueba(actual, t)?;
        self.guardado = None;
        self.escribe()
    }

    // ── Olvidada ─────────────────────────────────────────────────────────
    /// Se va a desvincular para volver a entrar. La contraseña sigue hasta que
    /// vuelva la misma cuenta, que solo puede vincular quien tiene el teléfono.
    pub fn olvida(&mut self) -> Result<(), Fallo> {
        if let Some(g) = &mut self.guardado {
            g.olvido = Olvido::Pedido;
        }
        self.escribe()
    }
    pub fn olvidada(&self) -> bool {
        self.guardado.as_ref().is_some_and(|g| g.olvido != Olvido::No)
    }
    /// El motor dice que no hay ninguna cuenta vinculada.
    pub fn sin_cuenta(&mut self) {
        self.cuenta.clear();
        self.cierra();
        if let Some(g) = &mut self.guardado
            && g.olvido == Olvido::Pedido
        {
            g.olvido = Olvido::Desvinculado;
            if let Err(e) = self.escribe() {
                log::warn!("contraseña: {e}");
            }
        }
    }
    /// Ya se sabe qué cuenta es. Devuelve si con eso se quitó la olvidada.
    pub fn de_cuenta(&mut self, jid: &str) -> bool {
        self.cuenta = idkchat_motor::huella(jid.as_bytes());
        let (danado, antes) = (self.danado, self.guardado.clone());
        let Some(g) = &mut self.guardado else { return false };
        if g.cuenta.is_empty() && !danado {
            g.cuenta.clone_from(&self.cuenta);
        }
        // De un archivo dañado no se sabe de quién era: vale cualquiera que
        // se acabe de vincular, porque el historial es de cada cuenta.
        if g.olvido == Olvido::Desvinculado && (danado || g.cuenta == self.cuenta) {
            (self.guardado, self.danado) = (None, false);
        }
        if antes != self.guardado
            && let Err(e) = self.escribe()
        {
            log::warn!("contraseña: {e}");
        }
        self.guardado.is_none()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const YO: &str = "573002@s.whatsapp.net";

    fn t(s: f64) -> Momento {
        Momento { unix: 1_000_000 + s as i64, corrido: s, dormido: 0.0 }
    }
    fn con(vale: Vale) -> Cerrojo {
        let mut c = Cerrojo::default();
        assert!(!c.cerrado(t(0.0)), "sin contraseña no se pide nada");
        c.pon("clave", vale, t(0.0)).unwrap();
        assert!(!c.cerrado(t(0.0)), "quien la pone sigue dentro");
        c
    }

    #[test]
    fn cada_tiempo_cuenta_desde_el_ultimo_uso() {
        for m in [5, 15, 60] {
            let mut c = con(Vale::Minutos(m));
            let s = m as f64 * 60.0;
            assert!(!c.cerrado(t(s - 1.0)));
            c.usa(t(s - 1.0));
            assert!(!c.cerrado(t(s + 60.0)), "se usó hace poco");
            assert_eq!(c.falta(t(s + 60.0)).map(|d| d.as_secs()), Some((s - 61.0) as u64));
            // Cerrar la ventana y volver antes de tiempo no la pide.
            c.otra_vez();
            c.equipo_bloqueado();
            assert!(!c.cerrado(t(2.0 * s - 2.0)));
            assert!(c.cerrado(t(2.0 * s - 1.0)));
            c.usa(t(2.0 * s));
            assert!(c.cerrado(t(2.0 * s)), "usarla ya cerrada no la abre");
            assert!(c.mira(t(2.0 * s)) && !c.mira(t(2.0 * s)), "se dice una sola vez");
            assert_eq!(c.falta(t(2.0 * s)), None);
        }
    }
    #[test]
    fn cada_vez_que_se_abre() {
        let mut c = con(Vale::Cada);
        assert!(!c.cerrado(t(1e6)) && c.falta(t(0.0)).is_none(), "abierta no se cierra sola");
        c.equipo_bloqueado();
        assert!(!c.cerrado(t(1.0)));
        c.otra_vez();
        assert!(c.cerrado(t(1.0)));
        c.prueba("clave", t(2.0)).unwrap();
        assert!(!c.cerrado(t(2.0)));
    }
    #[test]
    fn hasta_bloquear_el_equipo() {
        let mut c = con(Vale::Sesion);
        c.otra_vez();
        assert!(!c.cerrado(t(1e6)));
        c.equipo_bloqueado();
        assert!(c.cerrado(t(1.0)) && c.mira(t(1.0)));
    }
    #[test]
    fn suspender_y_bloquear_ya_cierran_siempre() {
        for (v, _) in Vale::TODOS {
            let mut c = con(v);
            c.cierra();
            assert!(c.mira(t(1.0)) && c.cerrado(t(1.0)), "{v:?}");
            c.prueba("clave", t(1.0)).unwrap();
            // Aunque nadie avise que se suspendió, el reloj lo dice.
            let despierta = Momento { dormido: 3.0, ..t(5.0) };
            assert!(c.cerrado(despierta), "{v:?}");
            c.usa(despierta);
            assert!(c.mira(despierta));
        }
    }

    #[test]
    fn fallar_hace_esperar_y_reiniciar_no_lo_salta() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("bloqueo.json");
        let mut c = Cerrojo::abre(Some(a.clone()));
        c.pon("secreta-ñ", Vale::Cada, t(0.0)).unwrap();
        for _ in 0..GRATIS {
            assert_eq!(c.prueba("otra", t(0.0)), Err(Fallo::Mala));
        }
        assert_eq!(c.prueba("otra", t(0.0)), Err(Fallo::Espera(30)));
        assert_eq!(c.prueba("secreta-ñ", t(10.0)), Err(Fallo::Espera(20)), "ni con la buena");
        let mut c = Cerrojo::abre(Some(a.clone()));
        assert_eq!(c.prueba("secreta-ñ", t(29.0)), Err(Fallo::Espera(1)));
        // Cambiarla o quitarla tampoco sirve de atajo.
        assert_eq!(c.quita("secreta-ñ", t(29.0)), Err(Fallo::Espera(1)));
        assert_eq!(c.prueba("otra", t(30.0)), Err(Fallo::Espera(60)));
        // Con el reloj atrasado se espera lo que tocaba, no años.
        assert_eq!(c.espera(t(-900_000.0)), Some(60));
        c.prueba("secreta-ñ", t(100.0)).unwrap();
        assert_eq!(c.prueba("otra", t(101.0)), Err(Fallo::Mala), "acertar empieza de cero");
        assert_eq!([5, 6, 7, 11, 12, 900].map(castigo), [30, 60, 120, 1920, 3600, 3600]);
    }

    #[test]
    fn el_archivo_es_privado_y_no_dice_nada() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("bloqueo.json");
        let mut c = Cerrojo::abre(Some(a.clone()));
        c.de_cuenta(YO);
        c.pon("abre sésamo", Vale::Minutos(15), t(0.0)).unwrap();
        let t1 = std::fs::read_to_string(&a).unwrap();
        assert!(!t1.contains("abre") && !t1.contains("573002") && t1.contains("argon2id"));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&a).unwrap().permissions()) & 0o777, 0o600);
        // La misma contraseña no se guarda igual dos veces.
        c.cambia("abre sésamo", "abre sésamo", Vale::Sesion, t(0.0)).unwrap();
        let t2 = std::fs::read_to_string(&a).unwrap();
        assert_ne!(serde_json::from_str::<Value>(&t1).unwrap()["hash"], serde_json::from_str::<Value>(&t2).unwrap()["hash"]);
        // Al volver a abrir el programa está cerrada, valga lo que valga.
        let mut c = Cerrojo::abre(Some(a.clone()));
        assert!(c.cerrado(t(0.0)) && c.vale() == Vale::Sesion);
        assert_eq!(c.cambia("mala", "x", Vale::Cada, t(0.0)), Err(Fallo::Mala));
        assert_eq!(c.pon("x", Vale::Cada, t(0.0)), Err(Fallo::Mala), "no se pisa la que hay");
        c.cambia("abre sésamo", "", Vale::Cada, t(0.0)).unwrap();
        c.prueba("abre sésamo", t(0.0)).unwrap();
        assert_eq!(c.quita("mala", t(0.0)), Err(Fallo::Mala));
        c.quita("abre sésamo", t(0.0)).unwrap();
        assert!(!a.exists() && !c.cerrado(t(1e9)));
        // Dañado no es lo mismo que sin contraseña.
        std::fs::write(&a, "{}").unwrap();
        let mut c = Cerrojo::abre(Some(a));
        assert!(c.cerrado(t(0.0)));
        assert_eq!(c.prueba("", t(0.0)), Err(Fallo::Mala));
        assert!(!c.de_cuenta(YO) && c.cerrado(t(0.0)));
        c.olvida().unwrap();
        c.sin_cuenta();
        assert!(c.de_cuenta(YO) && !c.cerrado(t(0.0)));
    }

    #[test]
    fn olvidada_vuelve_con_el_mismo_numero() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("bloqueo.json");
        let mut c = Cerrojo::abre(Some(a.clone()));
        c.de_cuenta(YO);
        c.pon("clave", Vale::Cada, t(0.0)).unwrap();
        // Desvincular sin haberla olvidado no la quita.
        c.sin_cuenta();
        assert!(!c.de_cuenta(YO) && c.cerrado(t(0.0)));
        // Pedirlo y matar el programa antes de desvincular, tampoco.
        c.olvida().unwrap();
        let mut c = Cerrojo::abre(Some(a.clone()));
        assert!(!c.de_cuenta(YO) && c.cerrado(t(0.0)));
        // Con otro número no se pide, pero la del primero sigue esperando.
        c.sin_cuenta();
        assert!(!c.de_cuenta("999@s.whatsapp.net") && !c.cerrado(t(0.0)) && !c.puesto());
        let mut c = Cerrojo::abre(Some(a.clone()));
        c.sin_cuenta();
        assert!(c.de_cuenta(YO) && !c.cerrado(t(0.0)) && !a.exists());
    }
}
