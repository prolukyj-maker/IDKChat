//! Lo que la persona elige, guardado en `ventana.json`.

use crate::aspecto::{Aspecto, Letra, Temas};
use crate::atajos::Atajos;
use crate::reglas::{Ahora, Gustos};
use crate::tema::{Modo, Paleta};
use serde_json::{Value, json};
use std::path::PathBuf;

/// Cuánto enseñan los avisos, que se ven aunque haya alguien al lado.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Muestra {
    Todo,
    Nombre,
    Nada,
}
impl Muestra {
    const TODAS: [(Muestra, &'static str, &'static str); 3] = [(Muestra::Todo, "todo", "el mensaje"), (Muestra::Nombre, "nombre", "solo de quién"), (Muestra::Nada, "nada", "nada")];
    fn de(v: &Value) -> Self {
        Self::TODAS.iter().find(|x| v.as_str() == Some(x.1)).map_or(Muestra::Todo, |x| x.0)
    }
    fn clave(self) -> &'static str {
        Self::TODAS[self as usize].1
    }
    pub fn dicho(self) -> &'static str {
        Self::TODAS[self as usize].2
    }
    pub fn siguiente(self) -> Self {
        Self::TODAS[(self as usize + 1) % 3].0
    }
}

/// Dos horas distintas del día, en minutos.
fn horario(v: &Value) -> Option<(u16, u16)> {
    let (a, b) = (v[0].as_u64()?, v[1].as_u64()?);
    (a < 1440 && b < 1440 && a != b).then_some((a as u16, b as u16))
}

/// Lee «22:30 a 7», «de 22 a 7:15» o «10 pm - 7 am».
pub fn lee_horario(t: &str) -> Option<(u16, u16)> {
    let t = t.to_lowercase().replace([' ', '.'], "");
    let t = t.strip_prefix("de").unwrap_or(&t);
    let hora = |t: &str| {
        let t = t.strip_prefix("las").unwrap_or(t);
        let (t, tarde) = match (t.strip_suffix("am"), t.strip_suffix("pm")) {
            (Some(t), _) => (t, Some(0)),
            (_, Some(t)) => (t, Some(12)),
            _ => (t, None),
        };
        let (h, m) = t.split_once(':').unwrap_or((t, "0"));
        let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
        let h = match tarde {
            Some(x) if (1..=12).contains(&h) => h % 12 + x,
            Some(_) => return None,
            None => h % 24 + if h > 24 { 24 } else { 0 },
        };
        (h < 24 && m < 60).then_some(h * 60 + m)
    };
    // La «a» de «a las» no es la de «am».
    (1..t.len()).filter(|i| t.is_char_boundary(*i)).find_map(|i| {
        let resto = t[i..].strip_prefix(['a', '-', '–'])?;
        let (a, b) = (hora(&t[..i])?, hora(resto)?);
        (a != b).then_some((a, b))
    })
}
pub fn dice_horario((a, b): (u16, u16)) -> String {
    format!("de {}:{:02} a {}:{:02}", a / 60, a % 60, b / 60, b % 60)
}

pub struct Ajustes {
    /// Dónde se guardan; la demostración no guarda nada.
    pub archivo: Option<PathBuf>,
    /// Donde van la letra y la foto del fondo que se elijan.
    pub carpeta: Option<PathBuf>,
    pub modo: Modo,
    pub aspecto: Aspecto,
    /// Los temas propios que guardó.
    pub temas: Temas,
    pub avisar: bool,
    pub muestra: Muestra,
    /// Segundos que calla un grupo después de avisar; 0, nunca.
    pub pausa: u32,
    /// Cuándo no molestar: (desde, hasta) en minutos del día.
    pub horario: Option<(u16, u16)>,
    /// Hasta qué hora Unix se pidió silencio.
    pub callado_hasta: i64,
    /// Velocidad de las notas de voz.
    pub vel: f32,
    /// Emojis usados hace poco.
    pub emojis: Vec<String>,
    pub atajos: Atajos,
    /// Cerrar la ventana no cierra el programa.
    pub segundo_plano: bool,
    /// (atajo sin la barra, texto).
    pub respuestas: Vec<(String, String)>,
    /// `whisper-cli`, si no es el instalado, y su modelo.
    pub whisper: Option<PathBuf>,
    pub modelo: Option<PathBuf>,
    /// Ya se explicó que sigue abierto.
    pub explicado: bool,
}

impl Default for Ajustes {
    fn default() -> Self {
        Self::de(&Value::Null)
    }
}

impl Ajustes {
    /// Los guardados en ese archivo. Lo que falte o esté mal, de fábrica.
    pub fn abre(archivo: Option<PathBuf>) -> Self {
        let v = archivo.as_ref().and_then(|a| std::fs::read(a).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut a = Self::de(&v);
        if std::env::var("IDKCHAT_MODO").as_deref() == Ok("papel") {
            a.modo = Modo::Papel;
        }
        a.archivo = archivo;
        a
    }

    fn de(v: &Value) -> Self {
        Ajustes {
            archivo: None,
            carpeta: None,
            modo: Modo::de(&v["modo"]),
            aspecto: Aspecto::de(&v["aspecto"]),
            temas: Temas::de(&v["temas"], Aspecto::de(&v["aspecto"]).propio),
            avisar: v["avisar"].as_bool().unwrap_or(true),
            muestra: Muestra::de(&v["aviso_muestra"]),
            pausa: v["aviso_pausa"].as_u64().map_or(300, |p| p.min(86_400) as u32),
            horario: horario(&v["aviso_horario"]),
            callado_hasta: v["aviso_callado"].as_i64().unwrap_or(0),
            vel: v["velocidad"].as_f64().map(|v| v as f32).filter(|v| [1.0, 1.5, 2.0].contains(v)).unwrap_or(1.0),
            emojis: v["emojis"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
            atajos: Atajos::de(&v["atajos"]),
            segundo_plano: v["segundo_plano"].as_bool().unwrap_or(true),
            respuestas: v["respuestas"].as_array().map(|a| a.iter().filter_map(|x| Some((x[0].as_str()?.to_owned(), x[1].as_str()?.to_owned()))).collect()).unwrap_or_default(),
            whisper: v["whisper"].as_str().map(PathBuf::from),
            modelo: v["whisper_modelo"].as_str().map(PathBuf::from),
            explicado: v["explicado"].as_bool().unwrap_or(false),
        }
    }

    fn json(&self) -> Value {
        json!({
            "modo": self.modo.clave(),
            "aspecto": self.aspecto.guarda(),
            "temas": self.temas.guarda(),
            "avisar": self.avisar,
            "aviso_muestra": self.muestra.clave(),
            "aviso_pausa": self.pausa,
            "aviso_horario": self.horario,
            "aviso_callado": self.callado_hasta,
            "velocidad": self.vel,
            "emojis": self.emojis,
            "atajos": self.atajos.guarda(),
            "segundo_plano": self.segundo_plano,
            "respuestas": self.respuestas,
            "whisper": self.whisper,
            "whisper_modelo": self.modelo,
            "explicado": self.explicado,
        })
    }

    /// Lo que las reglas de los avisos necesitan saber.
    pub fn gustos(&self) -> Gustos {
        Gustos { pausa: self.pausa as i64, horario: self.horario, callado_hasta: self.callado_hasta }
    }
    /// Hasta qué hora se pidió silencio, si sigue.
    pub fn callado(&self) -> Option<String> {
        (self.callado_hasta > Ahora::ya().unix).then(|| crate::burbuja::hora_corta(self.callado_hasta))
    }
    /// Calla una hora; si ya estaba callado, vuelve a avisar.
    pub fn calla(&mut self) {
        self.callado_hasta = if self.callado().is_some() { 0 } else { Ahora::ya().unix + 3600 };
        self.guarda();
    }

    pub fn paleta(&self) -> Paleta {
        self.aspecto.paleta(self.modo)
    }
    /// La letra elegida, si su copia sigue bien.
    pub fn letra(&self) -> Option<Letra> {
        Letra::guardada(self.carpeta.as_ref()?, self.aspecto.letra.as_ref()?)
    }
    /// Tinta, papel y, si hay uno, el tema propio.
    pub fn siguiente_modo(&self) -> Modo {
        match self.modo {
            Modo::Tinta => Modo::Papel,
            Modo::Papel if self.aspecto.propio.is_some() => Modo::Propio,
            _ => Modo::Tinta,
        }
    }

    /// Se escribe aparte y se cambia de golpe: un corte de luz no deja el
    /// archivo a medias.
    pub fn guarda(&self) {
        let Some(a) = &self.archivo else { return };
        let nuevo = a.with_extension("json.nuevo");
        if let Err(e) = std::fs::write(&nuevo, self.json().to_string()).and_then(|()| std::fs::rename(&nuevo, a)) {
            log::warn!("no se guardaron los ajustes: {e}");
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::atajos::{Combo, Cosa};

    #[test]
    fn el_horario_se_escribe_como_sea() {
        for t in ["22 a 7", "22:00-7:00", "de 22 a 7", "De las 22:00 a las 7:00", "10pm a 7am", "10 p.m. a 7 a.m."] {
            assert_eq!(lee_horario(t), Some((1320, 420)), "{t}");
        }
        assert_eq!(lee_horario("23:45 a 24"), Some((1425, 0)));
        assert_eq!(lee_horario("12am a 12pm"), Some((0, 720)));
        for t in ["", "22", "a", "22 a 22", "25 a 7", "22:70 a 7", "13pm a 7", "ñ a é"] {
            assert_eq!(lee_horario(t), None, "{t}");
        }
        assert_eq!(dice_horario((1320, 425)), "de 22:00 a 7:05");
        assert_eq!(horario(&json!([1320, 9999])), None);
    }

    #[test]
    fn van_y_vuelven() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().join("ventana.json");
        let mut a = Ajustes::abre(Some(r.clone()));
        assert!(a.avisar && a.segundo_plano && !a.explicado);
        (a.avisar, a.segundo_plano, a.vel, a.modo) = (false, false, 1.5, Modo::Papel);
        assert_eq!(a.siguiente_modo(), Modo::Tinta);
        a.aspecto.propio = Some(crate::aspecto::MUESTRAS[3].1);
        assert_eq!(a.siguiente_modo(), Modo::Propio);
        a.modo = Modo::Propio;
        a.aspecto.tam = 18.0;
        a.muestra = a.muestra.siguiente();
        assert_eq!(a.muestra, Muestra::Nombre);
        assert_eq!((a.pausa, a.horario, a.callado()), (300, None, None));
        (a.pausa, a.horario) = (0, Some((1320, 420)));
        a.calla();
        assert!(a.callado().is_some());
        a.respuestas = vec![("gracias".into(), "Mil\ngracias".into())];
        a.modelo = Some("/m.bin".into());
        a.atajos.pon(Cosa::Tema, Combo::lee("Ctrl+T").unwrap()).unwrap();
        a.guarda();
        let b = Ajustes::abre(Some(r.clone()));
        assert_eq!(b.json(), a.json());
        // Un archivo dañado no impide abrir.
        std::fs::write(&r, "{mal").unwrap();
        assert!(Ajustes::abre(Some(r)).avisar);
    }
}
