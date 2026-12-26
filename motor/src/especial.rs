//! Lo que un mensaje trae además de su texto: botones, encuestas, lugares,
//! personas y HTML. Son datos sueltos: ni WhatsApp ni la ventana.

use crate::modelo::Tipo;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Extra {
    #[default]
    Nada,
    Botones(Botonera),
    Encuesta(Encuesta),
    Lugar(Lugar),
    Personas(Vec<Tarjeta>),
    /// Trae una página: se pide aparte con `Orden::Html`.
    Html,
    UnaVez { que: Tipo, estado: UnaVez },
}

/// Botones, listas, carruseles, cobros, pedidos e invitaciones se parecen
/// tanto que son lo mismo: una o varias hojas, cada una con sus botones.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Botonera {
    pub clase: Clase,
    pub hojas: Vec<Hoja>,
}
/// Con qué mensaje se le contesta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Clase {
    #[default]
    Botones,
    Lista,
    Plantilla,
    Nativo,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hoja {
    pub titulo: String,
    /// Solo en los carruseles: si hay una hoja, es el texto del mensaje.
    pub texto: String,
    pub pie: String,
    /// Miniatura JPEG.
    #[serde(with = "hexa")]
    pub foto: Vec<u8>,
    pub botones: Vec<Boton>,
    /// Medidas de la foto, o al menos su proporción; 0 si no se saben.
    pub ancho: u32,
    pub alto: u32,
    /// Huella de la foto completa, si se puede bajar. La misma imagen en varios
    /// mensajes se baja una sola vez.
    pub clave: String,
    /// La foto completa, si ya está aquí.
    #[serde(skip)]
    pub archivo: Option<PathBuf>,
    /// Qué es: «Solicitud de pago», «Pedido»… Vacío en los botones de siempre.
    pub rotulo: String,
    pub estado: String,
    /// Ya escrito, con su moneda.
    pub monto: String,
    pub datos: Vec<Dato>,
    /// Acompaña a un mensaje de texto: la vista de un enlace o un anuncio.
    pub adjunta: bool,
}
/// Un renglón de un recibo: `que` a la izquierda y lo demás a la derecha.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dato {
    pub que: String,
    pub vale: String,
    /// Una persona: se enseña su nombre.
    pub jid: String,
    /// Segundos Unix, si es una fecha.
    pub hora: i64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Boton {
    pub texto: String,
    pub hace: Hace,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Hace {
    /// Contesta en el chat, con este identificador.
    Responde(String),
    Enlace(String),
    Copia(String),
    Lista(Vec<Seccion>),
    /// Entra a un grupo con la invitación que trae el mensaje.
    Entrar { grupo: String, codigo: String, vence: i64 },
    /// Pagos, catálogos y otros que solo entiende el teléfono.
    Telefono,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Seccion {
    pub titulo: String,
    pub filas: Vec<Renglon>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Renglon {
    pub id: String,
    pub titulo: String,
    pub nota: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Encuesta {
    pub pregunta: String,
    pub opciones: Vec<String>,
    /// Cuántas se pueden elegir; 0 = las que sean.
    pub hasta: u32,
    /// Segundos Unix en que se cierra; 0 = nunca.
    pub cierra: i64,
    /// Un cuestionario, y cuál es la buena.
    pub correcta: Option<usize>,
    /// Quien quiera puede agregar opciones.
    pub abierta: bool,
    /// Quién eligió qué. Se guarda aparte y se llena al leer.
    #[serde(skip)]
    pub votos: Vec<(String, Vec<usize>)>,
    #[serde(skip)]
    pub mios: Vec<usize>,
    /// Se guardó lo necesario para votar.
    #[serde(skip)]
    pub votable: bool,
}
impl Encuesta {
    pub fn cuenta(&self, opcion: usize) -> usize {
        self.votos.iter().filter(|v| v.1.contains(&opcion)).count()
    }
    /// Mi voto si ahora toco esa opción. Tocar la elegida la quita.
    pub fn al_tocar(&self, opcion: usize) -> Vec<usize> {
        let mut v = self.mios.clone();
        match v.iter().position(|o| *o == opcion) {
            Some(i) => {
                v.remove(i);
            }
            None if self.hasta == 1 => v = vec![opcion],
            None => v.push(opcion),
        }
        v.sort_unstable();
        v
    }
    /// ¿WhatsApp aceptaría ese voto?
    pub fn vale(&self, v: &[usize]) -> bool {
        v.iter().all(|o| *o < self.opciones.len()) && (self.hasta == 0 || v.len() <= self.hasta as usize)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lugar {
    pub lat: f64,
    pub lon: f64,
    pub nombre: String,
    pub direccion: String,
    /// Se estaba compartiendo en tiempo real.
    pub vivo: bool,
}
impl Lugar {
    pub fn punto(&self) -> String {
        format!("{:.6}, {:.6}", self.lat, self.lon)
    }
    /// En un mapa abierto, sin cuenta. Solo se visita si la persona lo pide.
    pub fn enlace(&self) -> String {
        format!("https://www.openstreetmap.org/?mlat={0:.6}&mlon={1:.6}#map=17/{0:.6}/{1:.6}", self.lat, self.lon)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tarjeta {
    pub nombre: String,
    pub telefonos: Vec<Telefono>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Telefono {
    /// Como venía escrito.
    pub visto: String,
    /// Solo dígitos, si dice que tiene WhatsApp.
    pub whatsapp: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnaVez {
    /// WhatsApp no lo entregó aquí, o se perdió al cerrar.
    #[default]
    Telefono,
    /// Se puede abrir, una vez. Vive solo en memoria.
    Aqui,
    Abierta,
}

/// Una miniatura dentro de un JSON: la mitad de lo que ocupa como lista.
mod hexa {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&b.iter().map(|b| format!("{b:02x}")).collect::<String>())
    }
    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<Vec<u8>, D::Error> {
        let t = String::deserialize(d)?;
        Ok(t.as_bytes().chunks(2).filter_map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok()).collect())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_voto_se_cambia_se_suma_y_se_quita() {
        let mut e = Encuesta { opciones: vec!["a".into(), "b".into(), "c".into()], hasta: 1, mios: vec![0], ..Default::default() };
        assert_eq!((e.al_tocar(2), e.al_tocar(0)), (vec![2], vec![]));
        e.hasta = 0;
        assert_eq!((e.al_tocar(2), e.al_tocar(0)), (vec![0, 2], vec![]));
        e.hasta = 2;
        assert!(e.vale(&[0, 2]) && !e.vale(&[0, 1, 2]) && !e.vale(&[7]) && e.vale(&[]));
    }

    #[test]
    fn se_guarda_y_se_lee_igual() {
        let h = Hoja { titulo: "uno".into(), foto: vec![0, 255, 16], botones: vec![Boton { texto: "Sí".into(), hace: Hace::Responde("si".into()) }], ..Default::default() };
        let x = Extra::Botones(Botonera { clase: Clase::Nativo, hojas: vec![h] });
        assert_eq!(serde_json::from_str::<Extra>(&serde_json::to_string(&x).unwrap()).unwrap(), x);
    }
}
