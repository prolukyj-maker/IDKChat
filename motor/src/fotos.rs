//! La cola de fotos de perfil que se traen por detrás: de a una, con pausa, y
//! otra vez las que fallan. Vacía no despierta a nadie.

use std::collections::HashMap;
use std::time::Duration;
use tokio::time::Instant;

/// Entre una y otra. Pedir cientos seguidas molesta a WhatsApp.
const PAUSA: Duration = Duration::from_secs(2);
/// Cuánto se espera tras cada fallo. Después se deja hasta reconectar.
const ESPERAS: [u64; 5] = [30, 120, 600, 3600, 6 * 3600];

pub struct Cola {
    espera: HashMap<String, Instant>,
    fallos: HashMap<String, usize>,
    /// Antes de esto no sale ninguna de la cola.
    libre: Instant,
    /// WhatsApp pidió ir más despacio: hasta entonces, ni las que están a la vista.
    pub freno: Option<Instant>,
    /// Un grupo que se comparte con esa persona. Hay fotos que solo se dejan
    /// ver diciendo cuál.
    pub grupo: HashMap<String, String>,
}

impl Cola {
    pub fn nueva(ya: Instant) -> Cola {
        Cola { espera: HashMap::new(), fallos: HashMap::new(), libre: ya, freno: None, grupo: HashMap::new() }
    }
    pub fn cuantas(&self) -> usize {
        self.espera.len()
    }
    /// Al final de la cola, si no estaba ya.
    pub fn pon(&mut self, jid: &str, ya: Instant) {
        // Un poquito después que la anterior, para que salgan en orden.
        let t = ya + Duration::from_micros(self.espera.len() as u64);
        if !self.espera.contains_key(jid) {
            self.espera.insert(jid.to_owned(), t);
        }
    }
    /// Ya se sabe si tiene o no.
    pub fn lista(&mut self, jid: &str) {
        self.espera.remove(jid);
        self.fallos.remove(jid);
    }
    pub fn falla(&mut self, jid: &str, ya: Instant) {
        let n = self.fallos.entry(jid.to_owned()).or_default();
        if let Some(s) = ESPERAS.get(*n) {
            self.espera.insert(jid.to_owned(), ya + Duration::from_secs(*s));
        } else {
            self.espera.remove(jid);
        }
        *n += 1;
    }
    pub fn frena(&mut self, segundos: u64, ya: Instant) {
        self.freno = Some(ya + Duration::from_secs(segundos.clamp(60, 3600)));
    }
    pub fn frenada(&self, ya: Instant) -> bool {
        self.freno.is_some_and(|t| t > ya)
    }
    /// Al conectar: las que se dejaron por imposibles tienen otra oportunidad,
    /// pero primero pasa lo importante.
    pub fn de_nuevo(&mut self, ya: Instant) {
        self.fallos.clear();
        self.libre = ya + Duration::from_secs(8);
    }
    /// Cuándo sale la siguiente. `None`: no hay nada que esperar.
    pub fn proxima(&self) -> Option<Instant> {
        let t = (*self.espera.values().min()?).max(self.libre);
        Some(self.freno.map_or(t, |f| t.max(f)))
    }
    pub fn toma(&mut self, ya: Instant) -> Option<String> {
        if self.proxima()? > ya {
            return None;
        }
        let j = self.espera.iter().min_by_key(|x| x.1)?.0.clone();
        self.espera.remove(&j);
        self.libre = ya + PAUSA;
        Some(j)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn de_a_una_y_otra_vez_las_que_fallan() {
        let mut ya = Instant::now();
        let mut c = Cola::nueva(ya);
        assert!(c.proxima().is_none());
        for j in ["a", "b", "a", "c"] {
            c.pon(j, ya);
        }
        ya += Duration::from_secs(1);
        assert_eq!((c.cuantas(), c.toma(ya).as_deref(), c.toma(ya)), (3, Some("a"), None), "en orden y con pausa");
        // «a» falla: las demás no la esperan.
        c.falla("a", ya);
        ya += Duration::from_secs(2);
        assert_eq!(c.toma(ya).as_deref(), Some("b"));
        ya += Duration::from_secs(2);
        assert_eq!((c.toma(ya).as_deref(), c.toma(ya)), (Some("c"), None));
        ya += Duration::from_secs(30);
        assert_eq!(c.toma(ya).as_deref(), Some("a"));
        // Cada vez espera más y al final la deja, hasta que se reconecte.
        for s in [120, 600, 3600, 6 * 3600] {
            c.falla("a", ya);
            ya += Duration::from_secs(s - 5);
            assert!(c.toma(ya).is_none());
            ya += Duration::from_secs(5);
            assert_eq!(c.toma(ya).as_deref(), Some("a"));
        }
        c.falla("a", ya);
        assert!(c.proxima().is_none());
        c.de_nuevo(ya);
        c.pon("a", ya);
        assert!(c.toma(ya).is_none(), "al conectar, primero lo demás");
        ya += Duration::from_secs(8);
        c.frena(100, ya);
        assert!(c.frenada(ya) && c.toma(ya).is_none());
        ya += Duration::from_secs(100);
        assert!(!c.frenada(ya));
        assert_eq!(c.toma(ya).as_deref(), Some("a"));
        c.falla("a", ya);
        c.lista("a");
        assert!(c.proxima().is_none());
    }
}
