//! Lo que la persona elige, guardado en `ventana.json`.

use crate::atajos::Atajos;
use crate::tema::Modo;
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

pub struct Ajustes {
    /// Dónde se guardan; la demostración no guarda nada.
    pub archivo: Option<PathBuf>,
    pub modo: Modo,
    pub avisar: bool,
    pub muestra: Muestra,
    /// Velocidad de las notas de voz.
    pub vel: f32,
    /// Emojis usados hace poco.
    pub emojis: Vec<String>,
    pub atajos: Atajos,
    /// Cerrar la ventana no cierra el programa.
    pub segundo_plano: bool,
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
            modo: if v["modo"].as_str() == Some("papel") { Modo::Papel } else { Modo::Tinta },
            avisar: v["avisar"].as_bool().unwrap_or(true),
            muestra: Muestra::de(&v["aviso_muestra"]),
            vel: v["velocidad"].as_f64().map(|v| v as f32).filter(|v| [1.0, 1.5, 2.0].contains(v)).unwrap_or(1.0),
            emojis: v["emojis"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
            atajos: Atajos::de(&v["atajos"]),
            segundo_plano: v["segundo_plano"].as_bool().unwrap_or(true),
            explicado: v["explicado"].as_bool().unwrap_or(false),
        }
    }

    fn json(&self) -> Value {
        json!({
            "modo": if self.modo == Modo::Papel { "papel" } else { "tinta" },
            "avisar": self.avisar,
            "aviso_muestra": self.muestra.clave(),
            "velocidad": self.vel,
            "emojis": self.emojis,
            "atajos": self.atajos.guarda(),
            "segundo_plano": self.segundo_plano,
            "explicado": self.explicado,
        })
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
    fn van_y_vuelven() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().join("ventana.json");
        let mut a = Ajustes::abre(Some(r.clone()));
        assert!(a.avisar && a.segundo_plano && !a.explicado);
        (a.avisar, a.segundo_plano, a.vel, a.modo) = (false, false, 1.5, Modo::Papel);
        a.muestra = a.muestra.siguiente();
        assert_eq!(a.muestra, Muestra::Nombre);
        a.atajos.pon(Cosa::Tema, Combo::lee("Ctrl+T").unwrap()).unwrap();
        a.guarda();
        let b = Ajustes::abre(Some(r.clone()));
        assert_eq!(b.json(), a.json());
        // Un archivo dañado no impide abrir.
        std::fs::write(&r, "{mal").unwrap();
        assert!(Ajustes::abre(Some(r)).avisar);
    }
}
