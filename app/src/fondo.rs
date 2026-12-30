//! Lo que sigue vivo cuando se cierra la ventana.
//!
//! En Wayland una ventana no se puede esconder, así que se cierra de verdad
//! (y suelta su memoria) y se hace otra al volver. Entre una y otra, el motor,
//! los chats y los borradores esperan aquí.

use crate::ajustes::Ajustes;
use crate::bandeja::Bandeja;
use crate::cerrojo::{Cerrojo, Momento};
use crate::notifica::Avisador;
use crate::responde::Recibido;
use idkchat_motor::{Chat, Conexion, Entrega, Evento, Motor, Orden};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Lo que llega de fuera de la ventana: la bandeja, un aviso u otra copia del
/// programa que se intentó abrir.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
#[derive(Clone, Debug, PartialEq)]
pub enum Recado {
    Abrir,
    Chat(String),
    /// Un enlace de WhatsApp que se tocó en otra parte.
    Enlace(String),
    /// Contestar desde el aviso.
    Responde(Recibido),
    Leido(String),
    CambiaAvisos,
    /// Callar una hora, o dejar de callar.
    Calla,
    /// El equipo se va a suspender.
    Duerme,
    EquipoBloqueado,
    Salir,
    /// Solo para despertar: el motor tiene algo.
    Motor,
}

/// Seguir sin ventana solo sirve donde hay bandeja y avisos. Donde todavía no
/// los hay, quedaría un programa escondido del que nadie se entera.
pub const SE_PUEDE: bool = cfg!(any(target_os = "linux", windows, test));

/// Qué viene después de esperar sin ventana.
#[derive(Debug, PartialEq)]
pub enum Sigue {
    Ventana,
    Responde(Recibido),
    /// Marcar leído ese chat, que está bloqueado: hay que pedir la contraseña.
    Leido(String),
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
    pub avisador: Avisador,
    pub cerrojo: Cerrojo,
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
    /// El enlace por el que se abre la ventana.
    pub enlace: Option<String>,
    /// Se pidió salir del todo, no solo cerrar la ventana.
    pub salir: bool,
    /// Y volver a abrir: se instaló otra versión.
    pub reabrir: bool,
}

impl Memoria {
    pub fn nueva(motor: Motor, aj: Ajustes) -> Memoria {
        let (tx, recados) = channel();
        let buzon = Buzon { tx, timbre: Default::default() };
        Memoria {
            motor: Rc::new(motor),
            aj,
            recados,
            avisador: Avisador::nuevo(buzon.clone()),
            cerrojo: Cerrojo::default(),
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
            enlace: None,
            salir: false,
            reabrir: false,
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
        SE_PUEDE && !self.salir && self.aj.segundo_plano && !matches!(self.conexion, Conexion::SinVincular { .. })
    }

    /// Sin ventana: se duerme hasta que haya que abrir una o salir.
    pub fn espera(&mut self) -> Sigue {
        *self.buzon.timbre.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let tx = self.buzon.tx.clone();
        self.motor.al_recibir(Arc::new(move || {
            let _ = tx.send(Recado::Motor);
        }));
        self.motor.manda(Orden::Foco(false));
        loop {
            let duerme = self.escucha();
            self.bandeja.pon(&self.chats, &self.aj);
            // Solo hay hora de despertar si se juntó algo para un resumen.
            let r = match duerme {
                Some(d) => match self.recados.recv_timeout(d) {
                    Err(RecvTimeoutError::Timeout) => continue,
                    r => r.ok(),
                },
                None => self.recados.recv().ok(),
            };
            match r {
                Some(Recado::Motor) => {}
                Some(Recado::Abrir) => return Sigue::Ventana,
                Some(Recado::Chat(j)) => {
                    self.abierto = j;
                    return Sigue::Ventana;
                }
                Some(Recado::Enlace(u)) => {
                    self.enlace = Some(u);
                    return Sigue::Ventana;
                }
                Some(Recado::Responde(r)) => return Sigue::Responde(r),
                Some(Recado::Leido(chat)) if self.cerrojo.cerrado(Momento::ya()) => return Sigue::Leido(chat),
                Some(Recado::Leido(chat)) => self.motor.manda(Orden::Leido { chat }),
                Some(Recado::CambiaAvisos) => self.cambia_avisos(),
                Some(Recado::Calla) => self.aj.calla(),
                Some(Recado::Duerme) => self.cerrojo.cierra(),
                Some(Recado::EquipoBloqueado) => self.cerrojo.equipo_bloqueado(),
                Some(Recado::Salir) | None => return Sigue::Salir,
            }
        }
    }

    pub fn cambia_avisos(&mut self) {
        self.aj.avisar = !self.aj.avisar;
        self.aj.guarda();
    }

    /// Atiende lo que haya y dice cuánto se puede dormir, si hay algo
    /// pendiente de enseñar.
    pub fn escucha(&mut self) -> Option<Duration> {
        let t = Momento::ya();
        if self.cerrojo.mira(t) {
            self.avisador.oculta();
        }
        self.avisador.oculto = self.cerrojo.cerrado(t);
        while let Some(e) = self.motor.siguiente() {
            self.atiende(e);
        }
        let avisos = self.avisador.al_dia(&self.aj, &self.fotos);
        // Al cerrarse sola solo importa si hay un aviso que quitar.
        let cierre = self.cerrojo.falta(t).filter(|_| self.avisador.a_la_vista());
        avisos.into_iter().chain(cierre).min()
    }

    fn atiende(&mut self, e: Evento) {
        match e {
            Evento::Conexion(c) => {
                if matches!(c, Conexion::SinVincular { .. }) && !matches!(self.conexion, Conexion::SinVincular { .. }) {
                    if self.yo.take().is_some() {
                        self.avisador.notifica.dice("IDKChat se desvinculó", "Ábrelo para volver a vincularlo.");
                    }
                    // La próxima cuenta puede ser de otra persona.
                    self.chats.clear();
                    self.abierto.clear();
                    self.nombres.clear();
                    self.fotos.clear();
                    self.contactos.clear();
                    self.stickers.clear();
                    self.borradores.clear();
                    self.avisador.vacia();
                }
                if matches!(c, Conexion::SinVincular { .. }) {
                    self.cerrojo.sin_cuenta();
                }
                self.conexion = c;
            }
            Evento::Yo { jid, nombre } => {
                self.cerrojo.de_cuenta(&jid);
                if !nombre.is_empty() {
                    self.nombres.insert(jid, nombre.clone());
                }
                self.yo = Some(nombre);
                self.motor.manda(Orden::Stickers);
            }
            Evento::Chats(c) => {
                self.chats = c;
                self.avisador.leidos(&self.chats);
            }
            e @ Evento::Nuevo { .. } => self.avisador.llega(&self.aj, e, &self.nombres, &self.fotos),
            // Se respondió desde un aviso y no hay ventana donde verlo.
            Evento::Mensaje(m) if m.mio && m.entrega == Entrega::Fallo => self.avisador.notifica.dice("Tu mensaje no se envió", "Abre IDKChat para volver a intentarlo."),
            // Se cerró la ventana antes de que llegara: nadie la va a ver.
            Evento::UnaVez { archivo, .. } => {
                let _ = std::fs::remove_file(archivo);
            }
            // Salir sale igual; si falló, hay que decirlo.
            Evento::StickerHecho { res: Err(e), .. } => self.avisador.notifica.dice("Tu sticker no se envió", &e),
            // Ya no hay a qué adjuntarlo.
            Evento::Comprimido { res: Ok(a), .. } => {
                let _ = std::fs::remove_file(a);
            }
            Evento::Contactos(v) => self.contactos = v,
            Evento::Stickers(v) => self.stickers = v,
            Evento::Nombres(v) => self.nombres.extend(v),
            Evento::Foto { jid, archivo } => {
                self.fotos.insert(jid, archivo);
            }
            Evento::Atrasado(p) => {
                let n = self.chats.iter().find(|c| c.jid == p.chat).map_or_else(|| idkchat_motor::nombre_de_jid(&p.chat), |c| c.nombre.clone());
                self.avisador.oculto = self.cerrojo.cerrado(Momento::ya());
                self.avisador.atrasado(&self.aj, &n);
            }
            Evento::Sincronizando(p) => self.sincronizando = p,
            _ => {}
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn sin_ventana_sigue_recibiendo_y_despierta() {
        let mut m = Memoria::nueva(Motor::demo(), Ajustes::default());
        m.aj.avisar = false;
        // El motor tarda lo que tarde: se le abre y se le vuelve a dejar solo.
        for _ in 0..600 {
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
        let r = Recibido { chat: con.clone(), titulo: "Ana".into(), texto: "hola".into(), ..Default::default() };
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
    fn los_avisos_se_juntan_y_se_quitan_al_leer() {
        use idkchat_motor::{Interes, Por};
        // Uno que la demostración no tiene: su lista diría que ya se leyó, y
        // llega antes o después según lo rápido que sea el equipo.
        const G: &str = "1200000000009999@g.us";
        let mut m = Memoria::nueva(Motor::demo(), Ajustes::default());
        m.aj.pausa = 1;
        let nuevo = |t: &str, por| Evento::Nuevo { chat: G.into(), titulo: "Los Panas".into(), autor: "Beto".into(), quien: "beto".into(), texto: t.into(), nombra: vec![], por, interes: Interes::Todo };
        let vistos = |m: &Memoria| std::mem::take(&mut *m.avisador.notifica.anotado.lock().unwrap());
        m.atiende(nuevo("uno", Por::Nada));
        for i in 0..20 {
            m.atiende(nuevo(&format!("n{i}"), Por::Nada));
        }
        m.atiende(nuevo("oye tú", Por::Mencion));
        assert_eq!(vistos(&m), [("Los Panas".to_owned(), "Beto: uno".to_owned()), ("Los Panas".into(), "Beto: oye tú".into())]);
        // Dormido y sin ventana, despierta solo para el resumen.
        let despierta = |m: &Memoria, ms| {
            let b = m.buzon.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(ms));
                b.manda(Recado::Abrir);
            })
        };
        let h = despierta(&m, 1900);
        assert_eq!(m.espera(), Sigue::Ventana);
        h.join().unwrap();
        assert_eq!(vistos(&m), [("20 mensajes en Los Panas".to_owned(), "Beto: n19".to_owned())]);
        // Leerlo, aquí o en el teléfono, lo quita y reinicia la pausa.
        let leido = Chat { jid: G.into(), ..Default::default() };
        m.atiende(nuevo("otro", Por::Nada));
        m.atiende(Evento::Chats(vec![Chat { sin_leer: 3, ..leido.clone() }]));
        assert!(m.avisador.notifica.puesto(G), "sin leer se queda");
        m.atiende(Evento::Chats(vec![leido]));
        assert!(!m.avisador.notifica.puesto(G));
        m.atiende(nuevo("y otro", Por::Nada));
        assert!(m.avisador.notifica.puesto(G));
        // Callado no sale nada; al quitarlo, un solo resumen.
        vistos(&m);
        m.aj.calla();
        for c in ["a", "b"] {
            m.atiende(Evento::Nuevo { chat: c.into(), titulo: c.into(), autor: String::new(), quien: c.into(), texto: "hola".into(), nombra: vec![], por: Por::Nada, interes: Interes::Todo });
        }
        assert!(m.escucha().is_some_and(|d| d > Duration::from_secs(3500)) && vistos(&m).is_empty());
        m.aj.calla();
        m.escucha();
        assert_eq!(vistos(&m), [("2 mensajes en 2 chats".to_owned(), "a (1)\nb (1)".to_owned())]);
        // Apagados, ni se juntan.
        m.aj.avisar = false;
        m.atiende(nuevo("nada", Por::Mencion));
        assert!(m.escucha().is_none() && vistos(&m).is_empty());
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
