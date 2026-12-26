//! Lo que sigue vivo cuando se cierra la ventana.
//!
//! En Wayland una ventana no se puede esconder, así que se cierra de verdad
//! (y suelta su memoria) y se hace otra al volver. Entre una y otra, el motor,
//! los chats y los borradores esperan aquí.

use crate::ajustes::Ajustes;
use crate::bandeja::Bandeja;
use crate::burbuja::Nombres;
use crate::notifica::Notifica;
use crate::responde::Recibido;
use idkchat_motor::{Chat, Conexion, Entrega, Evento, Motor, Orden};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// Lo que llega de fuera de la ventana: la bandeja, un aviso u otra copia del
/// programa que se intentó abrir.
#[derive(Clone, Debug, PartialEq)]
pub enum Recado {
    Abrir,
    Chat(String),
    /// Contestar desde el aviso.
    Responde(Recibido),
    Leido(String),
    CambiaAvisos,
    Salir,
    /// Solo para despertar: el motor tiene algo.
    Motor,
}

/// Qué viene después de esperar sin ventana.
#[derive(Debug, PartialEq)]
pub enum Sigue {
    Ventana,
    Responde(Recibido),
    Salir,
}

type Timbre = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;

/// Por dónde se mandan los recados, desde cualquier hilo.
#[derive(Clone)]
pub struct Buzon {
    tx: Sender<Recado>,
    timbre: Timbre,
}
impl Buzon {
    pub fn manda(&self, r: Recado) {
        let _ = self.tx.send(r);
        if let Some(f) = self.timbre.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            f();
        }
    }
}

/// Todo lo que no depende de tener una ventana.
pub struct Memoria {
    pub motor: Rc<Motor>,
    pub aj: Ajustes,
    pub buzon: Buzon,
    pub recados: Receiver<Recado>,
    pub notifica: Notifica,
    pub bandeja: Bandeja,
    pub conexion: Conexion,
    /// Nombre de la cuenta, si ya se sabe.
    pub yo: Option<String>,
    pub sincronizando: Option<u32>,
    pub chats: Vec<Chat>,
    pub nombres: HashMap<String, String>,
    pub fotos: HashMap<String, PathBuf>,
    pub contactos: Vec<(String, String)>,
    pub stickers: Vec<PathBuf>,
    pub borradores: HashMap<String, String>,
    /// El chat que estaba abierto, para volver a él.
    pub abierto: String,
    /// Se pidió salir del todo, no solo cerrar la ventana.
    pub salir: bool,
}

impl Memoria {
    pub fn nueva(motor: Motor, aj: Ajustes) -> Memoria {
        let (tx, recados) = channel();
        let buzon = Buzon { tx, timbre: Default::default() };
        Memoria {
            motor: Rc::new(motor),
            aj,
            recados,
            notifica: Notifica::nuevo(buzon.clone()),
            bandeja: Bandeja::ninguna(),
            buzon,
            conexion: Conexion::Iniciando,
            yo: None,
            sincronizando: None,
            chats: vec![],
            nombres: HashMap::new(),
            fotos: HashMap::new(),
            contactos: vec![],
            stickers: vec![],
            borradores: HashMap::new(),
            abierto: String::new(),
            salir: false,
        }
    }

    /// A quién despertar cuando llegue algo: a la ventana, si la hay.
    pub fn despierta(&self, f: Arc<dyn Fn() + Send + Sync>) {
        *self.buzon.timbre.lock().unwrap_or_else(|e| e.into_inner()) = Some(f.clone());
        self.motor.al_recibir(f);
    }

    /// Cerrar la ventana deja el programa andando. Sin cuenta vinculada no
    /// habría nada que esperar.
    pub fn sigue(&self) -> bool {
        !self.salir && self.aj.segundo_plano && !matches!(self.conexion, Conexion::SinVincular { .. })
    }

    /// Sin ventana: se duerme hasta que haya que abrir una o salir.
    pub fn espera(&mut self) -> Sigue {
        *self.buzon.timbre.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let tx = self.buzon.tx.clone();
        self.motor.al_recibir(Arc::new(move || {
            let _ = tx.send(Recado::Motor);
        }));
        self.motor.manda(Orden::Foco(false));
        // Lo que llegó mientras se cerraba la ventana.
        self.escucha();
        loop {
            self.bandeja.pon(&self.chats, self.aj.avisar);
            match self.recados.recv() {
                Ok(Recado::Motor) => self.escucha(),
                Ok(Recado::Abrir) => return Sigue::Ventana,
                Ok(Recado::Chat(j)) => {
                    self.abierto = j;
                    return Sigue::Ventana;
                }
                Ok(Recado::Responde(r)) => return Sigue::Responde(r),
                Ok(Recado::Leido(chat)) => self.motor.manda(Orden::Leido { chat }),
                Ok(Recado::CambiaAvisos) => self.cambia_avisos(),
                Ok(Recado::Salir) | Err(_) => return Sigue::Salir,
            }
        }
    }

    pub fn cambia_avisos(&mut self) {
        self.aj.avisar = !self.aj.avisar;
        self.aj.guarda();
    }

    pub fn escucha(&mut self) {
        while let Some(e) = self.motor.siguiente() {
            self.atiende(e);
        }
    }

    fn atiende(&mut self, e: Evento) {
        match e {
            Evento::Conexion(c) => {
                if matches!(c, Conexion::SinVincular { .. }) && !matches!(self.conexion, Conexion::SinVincular { .. }) {
                    if self.yo.take().is_some() {
                        self.notifica.dice("IDKChat se desvinculó", "Ábrelo para volver a vincularlo.");
                    }
                    self.chats.clear();
                    self.abierto.clear();
                }
                self.conexion = c;
            }
            Evento::Yo { jid, nombre } => {
                if !nombre.is_empty() {
                    self.nombres.insert(jid, nombre.clone());
                }
                self.yo = Some(nombre);
                self.motor.manda(Orden::Stickers);
            }
            Evento::Chats(c) => self.chats = c,
            Evento::Nuevo { chat, titulo, autor, texto, nombra } if self.aj.avisar => {
                let foto = self.fotos.get(&chat).cloned();
                self.notifica.manda(&self.aj, Recibido { chat, titulo, texto: Nombres(&self.nombres).aviso(&autor, &texto, &nombra) }, foto);
            }
            // Se respondió desde un aviso y no hay ventana donde verlo.
            Evento::Mensaje(m) if m.mio && m.entrega == Entrega::Fallo => self.notifica.dice("Tu mensaje no se envió", "Abre IDKChat para volver a intentarlo."),
            // Se cerró la ventana antes de que llegara: nadie la va a ver.
            Evento::UnaVez { archivo, .. } => {
                let _ = std::fs::remove_file(archivo);
            }
            Evento::Contactos(v) => self.contactos = v,
            Evento::Stickers(v) => self.stickers = v,
            Evento::Nombres(v) => self.nombres.extend(v),
            Evento::Foto { jid, archivo } => {
                self.fotos.insert(jid, archivo);
            }
            Evento::Sincronizando(p) => self.sincronizando = p,
            _ => {}
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::time::Duration;

    #[test]
    fn sin_ventana_sigue_recibiendo_y_despierta() {
        let mut m = Memoria::nueva(Motor::demo(), Ajustes::default());
        m.aj.avisar = false;
        // El motor tarda lo que tarde: se le abre y se le vuelve a dejar solo.
        for _ in 0..100 {
            let b = m.buzon.clone();
            let h = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                b.manda(Recado::Abrir);
            });
            assert_eq!(m.espera(), Sigue::Ventana);
            h.join().unwrap();
            if !m.chats.is_empty() {
                break;
            }
        }
        m.buzon.manda(Recado::CambiaAvisos);
        m.buzon.manda(Recado::Chat("a@s.whatsapp.net".into()));
        assert_eq!(m.espera(), Sigue::Ventana, "se pidió abrir un chat");
        assert_eq!(m.abierto, "a@s.whatsapp.net");
        assert!(!m.chats.is_empty() && m.yo.as_deref() == Some("Demo") && m.conexion == Conexion::Conectado);
        assert!(m.aj.avisar && m.sigue());
        // Responder y marcar leído desde un aviso.
        let con = m.chats.iter().find(|c| c.sin_leer > 0).expect("la demostración trae sin leer").jid.clone();
        let r = Recibido { chat: con.clone(), titulo: "Ana".into(), texto: "hola".into() };
        m.buzon.manda(Recado::Leido(con.clone()));
        m.buzon.manda(Recado::Responde(r.clone()));
        assert_eq!(m.espera(), Sigue::Responde(r));
        for _ in 0..200 {
            m.escucha();
            if m.chats.iter().any(|c| c.jid == con && c.sin_leer == 0) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(m.chats.iter().any(|c| c.jid == con && c.sin_leer == 0));
        m.buzon.manda(Recado::Salir);
        assert_eq!(m.espera(), Sigue::Salir);
    }

    #[test]
    fn cuando_cerrar_es_salir() {
        let mut m = Memoria::nueva(Motor::demo(), Ajustes::default());
        assert!(m.sigue());
        m.aj.segundo_plano = false;
        assert!(!m.sigue());
        m.aj.segundo_plano = true;
        m.conexion = Conexion::SinVincular { qr: None };
        assert!(!m.sigue());
        m.conexion = Conexion::Conectado;
        m.salir = true;
        assert!(!m.sigue());
    }
}
