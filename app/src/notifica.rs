//! Avisos del escritorio. Al tocar uno se abre su chat.

use crate::ajustes::{Ajustes, Muestra};
use crate::burbuja::Nombres;
use crate::fondo::{Buzon, Recado};
use crate::reglas::{Ahora, Llegada, Reglas, Sale};
use crate::responde::Recibido;
use idkchat_motor::{Chat, Evento};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// El aviso que junta varios chats se guarda como si fuera de este.
const VARIOS: &str = "";

/// Los avisos a la vista: de cada chat, su número y lo último que llegó.
type Vivos = Arc<Mutex<HashMap<String, (u32, Recibido)>>>;

#[cfg_attr(not(any(target_os = "linux", all(windows, not(test)))), allow(dead_code))]
#[derive(Clone)]
pub struct Notifica {
    /// Por dónde se cuenta lo que la persona tocó.
    buzon: Buzon,
    /// El aviso de cada chat se reemplaza, no se amontona.
    vivos: Vivos,
    /// Lo último que se pidió con cada chat, ponerlo o quitarlo. Cada cosa va
    /// en su hilo: la que llega tarde se da cuenta y no hace nada.
    turnos: Arc<Mutex<HashMap<String, u64>>>,
    /// En las pruebas no se molesta a nadie: solo se anota.
    #[cfg(test)]
    pub anotado: Arc<Mutex<Vec<(String, String)>>>,
}

/// Lo que se ve en el aviso: (título, texto, si va la foto).
fn visible(m: Muestra, r: &Recibido) -> (String, String, bool) {
    let varios = r.cuantos > 1;
    let tuyos = match r.tuyos {
        _ if !varios => String::new(),
        0 => String::new(),
        1 => "Uno es para ti".into(),
        n => format!("{n} son para ti"),
    };
    match m {
        Muestra::Todo if varios => {
            let en = if r.chat.ends_with("@g.us") { "en" } else { "de" };
            (format!("{} mensajes {en} {}", r.cuantos, r.titulo), if tuyos.is_empty() { r.texto.clone() } else { format!("{tuyos}\n{}", r.texto) }, true)
        }
        Muestra::Todo => (r.titulo.clone(), r.texto.clone(), true),
        Muestra::Nombre if varios => (r.titulo.clone(), format!("{} mensajes nuevos", r.cuantos), true),
        Muestra::Nombre => (r.titulo.clone(), "Mensaje nuevo".into(), true),
        Muestra::Nada if varios => ("IDKChat".into(), format!("Tienes {} mensajes nuevos", r.cuantos), false),
        Muestra::Nada => ("IDKChat".into(), "Tienes un mensaje nuevo".into(), false),
    }
}

/// Lo que se juntó de varios chats, en un solo aviso.
fn varios(m: Muestra, v: &[Recibido]) -> (String, String) {
    let n: u32 = v.iter().map(|r| r.cuantos).sum();
    if m == Muestra::Nada {
        return ("IDKChat".into(), format!("Tienes {n} mensajes nuevos"));
    }
    let mut l: Vec<String> = v.iter().take(3).map(|r| format!("{} ({})", r.titulo, r.cuantos)).collect();
    if v.len() > 3 {
        l.push(format!("y {} más", v.len() - 3));
    }
    let tuyos: u32 = v.iter().map(|r| r.tuyos).sum();
    if tuyos > 0 {
        l.push(if tuyos == 1 { "Uno es para ti".into() } else { format!("{tuyos} son para ti") });
    }
    (format!("{n} mensajes en {} chats", v.len()), l.join("\n"))
}

impl Notifica {
    pub fn nuevo(buzon: Buzon) -> Self {
        Notifica {
            buzon,
            vivos: Default::default(),
            turnos: Default::default(),
            #[cfg(test)]
            anotado: Default::default(),
        }
    }

    #[cfg_attr(not(any(target_os = "linux", all(windows, not(test)))), allow(dead_code))]
    fn turno(&self, chat: &str) -> u64 {
        let mut t = self.turnos.lock().unwrap_or_else(|e| e.into_inner());
        let n = t.entry(chat.to_owned()).or_default();
        *n += 1;
        *n
    }

    /// Algo que dice el propio programa.
    #[cfg(target_os = "linux")]
    pub fn dice(&self, titulo: &str, texto: &str) {
        #[cfg(test)]
        return self.anota(titulo, texto);
        #[cfg(not(test))]
        let (titulo, texto) = (titulo.to_owned(), texto.to_owned());
        #[cfg(not(test))]
        std::thread::spawn(move || {
            if let Err(e) = notify_rust::Notification::new().appname("IDKChat").summary(&titulo).body(&escapa(&texto)).icon("idkchat").show() {
                log::warn!("notificación: {e}");
            }
        });
    }
    #[cfg(not(target_os = "linux"))]
    pub fn dice(&self, _titulo: &str, _texto: &str) {
        #[cfg(test)]
        self.anota(_titulo, _texto);
        #[cfg(all(windows, not(test)))]
        {
            let b = self.buzon.clone();
            crate::win::avisa("IDKChat", tarjeta(_titulo, _texto, None, false), move |_| b.manda(Recado::Abrir), || {});
        }
    }

    #[cfg(test)]
    fn anota(&self, titulo: &str, texto: &str) {
        self.anotado.lock().unwrap().push((titulo.to_owned(), texto.to_owned()));
    }

    #[cfg(test)]
    pub fn puesto(&self, chat: &str) -> bool {
        self.vivos.lock().unwrap().contains_key(chat)
    }

    fn manda(&self, m: Muestra, r: Recibido, foto: Option<PathBuf>) {
        let (titulo, texto, con_foto) = visible(m, &r);
        self.pon(titulo, texto, r, foto.filter(|_| con_foto));
    }
    fn manda_varios(&self, m: Muestra, v: &[Recibido]) {
        let (titulo, texto) = varios(m, v);
        self.pon(titulo, texto, Recibido { chat: VARIOS.into(), ..Default::default() }, None);
    }

    /// Cada chat tiene un solo aviso y un solo hilo que lo atiende, por muchos
    /// mensajes que lleguen.
    #[cfg(target_os = "linux")]
    fn pon(&self, titulo: String, texto: String, r: Recibido, foto: Option<PathBuf>) {
        let mio = self.turno(&r.chat);
        #[cfg(test)]
        if mio > 0 {
            self.vivos.lock().unwrap().insert(r.chat.clone(), (0, r));
            return self.anota(&titulo, &texto);
        }
        let (buzon, vivos, turnos) = (self.buzon.clone(), self.vivos.clone(), self.turnos.clone());
        std::thread::spawn(move || {
            let mut n = notify_rust::Notification::new();
            n.appname("IDKChat").summary(&titulo).body(&escapa(&texto)).icon("idkchat").hint(notify_rust::Hint::DesktopEntry("idkchat".into())).hint(notify_rust::Hint::Category("im.received".into()));
            n.action("default", "Abrir");
            if r.chat != VARIOS {
                n.action("responder", "Responder").action("leido", "Marcar leído");
            }
            if let Some(f) = foto.as_ref().and_then(|f| f.to_str()) {
                n.image_path(f);
            }
            let chat = r.chat.clone();
            // Se muestra con la lista tomada: dos seguidos no abren dos avisos.
            let mut v = vivos.lock().unwrap_or_else(|e| e.into_inner());
            if turnos.lock().unwrap_or_else(|e| e.into_inner()).get(&chat) != Some(&mio) {
                // Mientras tanto llegó otro, o ya se leyó.
                return;
            }
            let antes = v.get(&chat).map(|x| x.0);
            if let Some(i) = antes {
                n.id(i);
            }
            let h = match n.show() {
                Ok(h) => h,
                Err(e) => return log::warn!("notificación: {e}"),
            };
            let id = h.id();
            v.insert(chat.clone(), (id, r));
            drop(v);
            if antes == Some(id) {
                // Ya hay quien lo atienda.
                return;
            }
            h.wait_for_action(|a| {
                let mut v = vivos.lock().unwrap_or_else(|e| e.into_inner());
                if v.get(&chat).is_none_or(|x| x.0 != id) {
                    return;
                }
                let Some((_, r)) = v.remove(&chat) else { return };
                drop(v);
                if let Some(x) = recado(a, r) {
                    buzon.manda(x);
                }
            });
        });
    }
    #[cfg(not(target_os = "linux"))]
    fn pon(&self, _titulo: String, _texto: String, _r: Recibido, _foto: Option<PathBuf>) {
        #[cfg(test)]
        {
            self.vivos.lock().unwrap().insert(_r.chat.clone(), (0, _r));
            self.anota(&_titulo, &_texto);
        }
        #[cfg(all(windows, not(test)))]
        {
            // El número distingue este aviso de otro más nuevo del mismo chat.
            let (chat, mio) = (_r.chat.clone(), self.turno(&_r.chat) as u32);
            let xml = tarjeta(&_titulo, &_texto, _foto.as_deref(), chat != VARIOS);
            self.vivos.lock().unwrap_or_else(|e| e.into_inner()).insert(chat.clone(), (mio, _r));
            let (vivos, c) = (self.vivos.clone(), chat.clone());
            let saca = move || {
                let mut v = vivos.lock().unwrap_or_else(|e| e.into_inner());
                if v.get(&c).is_some_and(|x| x.0 == mio) { v.remove(&c).map(|x| x.1) } else { None }
            };
            let (buzon, descarta) = (self.buzon.clone(), saca.clone());
            let toca = move |boton: &str| {
                if let Some(x) = saca().and_then(|r| recado(boton, r)) {
                    buzon.manda(x);
                }
            };
            crate::win::avisa(&chat, xml, toca, move || _ = descarta());
        }
    }

    /// Quita el aviso de ese chat, si sigue a la vista.
    #[cfg(target_os = "linux")]
    fn quita(&self, chat: &str) {
        let mio = self.turno(chat);
        #[cfg(test)]
        if mio > 0 {
            self.vivos.lock().unwrap().remove(chat);
            return;
        }
        let (chat, vivos, turnos) = (chat.to_owned(), self.vivos.clone(), self.turnos.clone());
        std::thread::spawn(move || {
            let mut v = vivos.lock().unwrap_or_else(|e| e.into_inner());
            if turnos.lock().unwrap_or_else(|e| e.into_inner()).get(&chat) != Some(&mio) {
                return;
            }
            let Some((id, _)) = v.remove(&chat) else { return };
            drop(v);
            const N: &str = "org.freedesktop.Notifications";
            let r = zbus::blocking::Connection::session().and_then(|c| c.call_method(Some(N), "/org/freedesktop/Notifications", Some(N), "CloseNotification", &(id,)));
            if let Err(e) = r {
                log::warn!("quitar una notificación: {e}");
            }
        });
    }
    #[cfg(not(target_os = "linux"))]
    fn quita(&self, _chat: &str) {
        #[cfg(test)]
        self.vivos.lock().unwrap().remove(_chat);
        #[cfg(all(windows, not(test)))]
        if self.vivos.lock().unwrap_or_else(|e| e.into_inner()).remove(_chat).is_some() {
            crate::win::quita_aviso(_chat);
        }
    }
}

/// Los avisos con sus reglas. Pasa de una ventana a otra y al segundo plano,
/// para que una pausa no se corte al cerrar.
pub struct Avisador {
    pub notifica: Notifica,
    reglas: Reglas,
    /// De qué chats hay un aviso puesto o por poner.
    con_aviso: HashSet<String>,
    /// Los que siguen sin leer del aviso que junta varios.
    juntos: HashSet<String>,
    /// Está bloqueado: los avisos no enseñan nada.
    pub oculto: bool,
}

impl Avisador {
    pub fn nuevo(buzon: Buzon) -> Self {
        Avisador { notifica: Notifica::nuevo(buzon), reglas: Default::default(), con_aviso: Default::default(), juntos: Default::default(), oculto: false }
    }
    fn muestra(&self, aj: &Ajustes) -> Muestra {
        if self.oculto { Muestra::Nada } else { aj.muestra }
    }

    /// Se bloqueó: lo que ya estaba a la vista tampoco debe decir nada. Lo que
    /// falta por resumir sigue contando.
    pub fn oculta(&mut self) {
        for c in &self.con_aviso {
            self.notifica.quita(c);
        }
        if !self.juntos.is_empty() {
            self.notifica.quita(VARIOS);
        }
    }
    /// Hay algo a la vista que se debe quitar cuando se bloquee.
    pub fn a_la_vista(&self) -> bool {
        !self.oculto && !self.con_aviso.is_empty()
    }
    /// Ya no hay cuenta: ni avisos ni cuentas pendientes.
    pub fn vacia(&mut self) {
        self.oculta();
        self.reglas.olvida();
        self.con_aviso.clear();
        self.juntos.clear();
    }

    /// Llegó algo que no se está viendo. Solo entiende `Evento::Nuevo`.
    pub fn llega(&mut self, aj: &Ajustes, e: Evento, nombres: &HashMap<String, String>, fotos: &HashMap<String, PathBuf>) {
        let Evento::Nuevo { chat, titulo, autor, quien, texto, nombra, por, interes } = e else { return };
        if !aj.avisar {
            return;
        }
        let que = Recibido { texto: Nombres(nombres).aviso(&autor, &texto, &nombra), chat, titulo, cuantos: 1, tuyos: 0 };
        self.con_aviso.insert(que.chat.clone());
        if let Some(r) = self.reglas.llega(Ahora::ya(), &aj.gustos(), Llegada { grupo: que.chat.ends_with("@g.us"), quien, por, interes, que }) {
            let foto = fotos.get(&r.chat).cloned();
            self.notifica.manda(self.muestra(aj), r, foto);
        }
    }

    /// Un programado al que se le pasó la hora: hay que abrir para decidir.
    pub fn atrasado(&self, aj: &Ajustes, chat: &str) {
        let para = if self.muestra(aj) == Muestra::Nada { String::new() } else { format!(" para {chat}") };
        self.notifica.dice(&format!("Un mensaje programado{para} no salió a tiempo"), "Abre IDKChat para decidir si lo envías.");
    }

    /// Enseña los resúmenes a los que ya les tocó y dice cuánto se puede
    /// dormir hasta el siguiente. `None`: hasta que llegue algo.
    pub fn al_dia(&mut self, aj: &Ajustes, fotos: &HashMap<String, PathBuf>) -> Option<Duration> {
        if !aj.avisar {
            self.reglas.olvida();
            return None;
        }
        let (t, g) = (Ahora::ya(), aj.gustos());
        for s in self.reglas.vence(t, &g) {
            match s {
                Sale::Uno(r) => {
                    let foto = fotos.get(&r.chat).cloned();
                    self.notifica.manda(self.muestra(aj), r, foto);
                }
                Sale::Varios(v) => {
                    self.juntos = v.iter().map(|r| r.chat.clone()).collect();
                    self.notifica.manda_varios(self.muestra(aj), &v);
                }
            }
        }
        // Un poco de más: despertar antes de tiempo sería despertar dos veces.
        self.reglas.proximo(t, &g).map(|p| Duration::from_secs((p - t.unix).max(0) as u64) + Duration::from_millis(50))
    }

    /// Lo que ya se leyó, aquí o en el teléfono, no necesita su aviso.
    pub fn leidos(&mut self, chats: &[Chat]) {
        if self.con_aviso.is_empty() {
            return;
        }
        for c in chats.iter().filter(|c| c.sin_leer == 0) {
            self.visto(&c.jid);
        }
    }
    pub fn visto(&mut self, chat: &str) {
        if !self.con_aviso.remove(chat) {
            return;
        }
        self.reglas.leido(chat);
        self.notifica.quita(chat);
        if self.juntos.remove(chat) && self.juntos.is_empty() {
            self.notifica.quita(VARIOS);
        }
    }
}

/// Lo que pide cada botón del aviso. Cerrarlo no pide nada.
#[cfg_attr(not(any(target_os = "linux", all(windows, not(test)))), allow(dead_code))]
fn recado(accion: &str, r: Recibido) -> Option<Recado> {
    match accion {
        "default" if r.chat == VARIOS => Some(Recado::Abrir),
        "default" => Some(Recado::Chat(r.chat)),
        "responder" => Some(Recado::Responde(r)),
        "leido" => Some(Recado::Leido(r.chat)),
        _ => None,
    }
}

/// Algunos servidores de avisos leen HTML: lo que escriba otra persona no
/// debe interpretarse.
#[cfg_attr(not(any(target_os = "linux", all(windows, not(test)))), allow(dead_code))]
fn escapa(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// El aviso como lo pide Windows.
#[cfg(any(windows, test))]
pub fn tarjeta(titulo: &str, texto: &str, foto: Option<&std::path::Path>, botones: bool) -> String {
    // Hay caracteres que en XML no pueden ir ni escapados: con uno solo, no
    // saldría el aviso.
    let limpia = |t: &str| escapa(&t.chars().filter(|c| !c.is_control() && !matches!(c, '\u{fffe}' | '\u{ffff}') || *c == '\n').collect::<String>()).replace('"', "&quot;");
    let foto = foto.map_or(String::new(), |f| {
        let r = f.to_string_lossy().replace('\\', "/").replace('%', "%25").replace('#', "%23");
        format!("<image placement=\"appLogoOverride\" hint-crop=\"circle\" src=\"file:///{}\"/>", limpia(&r))
    });
    let botones = if botones { "<actions><action content=\"Responder\" arguments=\"responder\"/><action content=\"Marcar leído\" arguments=\"leido\"/></actions>" } else { "" };
    format!("<toast launch=\"default\"><visual><binding template=\"ToastGeneric\">{foto}<text>{}</text><text>{}</text></binding></visual>{botones}</toast>", limpia(titulo), limpia(texto))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn r() -> Recibido {
        Recibido { chat: "a@s.whatsapp.net".into(), titulo: "Ana".into(), texto: "el secreto".into(), cuantos: 1, tuyos: 0 }
    }

    #[test]
    fn los_resumenes_tambien_ocultan() {
        let m = |chat: &str, titulo: &str, cuantos, tuyos| Recibido { chat: chat.into(), titulo: titulo.into(), texto: "Beto: el secreto".into(), cuantos, tuyos };
        let panas = m("1@g.us", "Los Panas", 23, 2);
        assert_eq!(visible(Muestra::Todo, &panas), ("23 mensajes en Los Panas".into(), "2 son para ti\nBeto: el secreto".into(), true));
        assert_eq!(visible(Muestra::Todo, &m("a", "Ana", 3, 0)).0, "3 mensajes de Ana");
        assert_eq!(visible(Muestra::Nombre, &panas), ("Los Panas".into(), "23 mensajes nuevos".into(), true));
        assert_eq!(visible(Muestra::Nada, &panas), ("IDKChat".into(), "Tienes 23 mensajes nuevos".into(), false));
        let v = [panas, m("a", "Ana", 3, 0), m("b", "Beto", 1, 0), m("c", "Cami", 1, 0), m("d", "Dani", 1, 0)];
        assert_eq!(varios(Muestra::Todo, &v), ("29 mensajes en 5 chats".into(), "Los Panas (23)\nAna (3)\nBeto (1)\ny 2 más\n2 son para ti".into()));
        assert_eq!(varios(Muestra::Nombre, &v), varios(Muestra::Todo, &v), "nunca lleva lo escrito");
        assert_eq!(varios(Muestra::Nada, &v).1, "Tienes 29 mensajes nuevos");
    }

    #[test]
    fn oculta_lo_que_se_pidio() {
        assert_eq!(visible(Muestra::Todo, &r()), ("Ana".into(), "el secreto".into(), true));
        let (t, x, _) = visible(Muestra::Nombre, &r());
        assert!(t == "Ana" && !x.contains("secreto"));
        let (t, x, foto) = visible(Muestra::Nada, &r());
        assert!(!format!("{t}{x}").contains("Ana") && !x.contains("secreto") && !foto);
    }
    #[test]
    fn cada_boton_pide_lo_suyo() {
        assert_eq!(recado("default", r()), Some(Recado::Chat(r().chat)));
        assert_eq!(recado("responder", r()), Some(Recado::Responde(r())));
        assert_eq!(recado("leido", r()), Some(Recado::Leido(r().chat)));
        assert_eq!(recado("__closed", r()), None);
        assert_eq!(recado("default", Recibido::default()), Some(Recado::Abrir), "el que junta varios abre la ventana");
    }
    #[test]
    fn la_tarjeta_de_windows_no_se_rompe() {
        let t = tarjeta("<Ana> \u{1b}\"&\"", "a\nb", Some(std::path::Path::new("C:\\mis cosas\\100%#.jpg")), true);
        assert!(t.contains("<text>&lt;Ana&gt; &quot;&amp;&quot;</text><text>a\nb</text>"));
        assert!(t.contains("src=\"file:///C:/mis cosas/100%25%23.jpg\"") && t.contains("arguments=\"leido\""));
        assert!(!tarjeta("a", "b", None, false).contains("action"));
    }
    #[test]
    fn no_pasa_html() {
        assert_eq!(super::escapa("<b>a & b</b>"), "&lt;b&gt;a &amp; b&lt;/b&gt;");
    }
}
