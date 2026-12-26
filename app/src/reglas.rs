//! Cuándo avisar y cuándo callar. Aquí no hay ventana, ni avisos, ni reloj:
//! la hora llega de fuera, así que todo se puede probar sin esperar.
//!
//! - Un grupo avisa una vez y se calla un rato; si hubo más, al final sale un
//!   solo resumen y empieza otra pausa. Con las personas pasa igual, pero la
//!   pausa es de segundos: solo junta una ráfaga.
//! - Lo que es para mí (una mención, a todos, una respuesta) avisa aunque el
//!   grupo esté en pausa, con un límite por persona y otro por grupo.
//! - Mientras no se quiere molestar se junta todo, y al terminar sale un solo
//!   resumen.

use crate::responde::Recibido;
use idkchat_motor::{Interes, Por};
use std::collections::HashMap;

/// Lo que dura la pausa con una persona, en segundos.
const RAFAGA: i64 = 15;
/// Cada cuánto se renueva el límite de lo que es para mí, como mínimo.
const VENTANA: i64 = 300;
const POR_PERSONA: usize = 2;
const POR_CHAT: usize = 4;
const DIA: i64 = 86_400;

/// El momento, dicho por quien pregunta.
#[derive(Clone, Copy, Debug)]
pub struct Ahora {
    pub unix: i64,
    /// Segundos desde la medianoche, en la hora de aquí.
    pub dia: i64,
}
impl Ahora {
    pub fn ya() -> Ahora {
        use chrono::Timelike;
        let t = chrono::Local::now();
        Ahora { unix: t.timestamp(), dia: t.num_seconds_from_midnight() as i64 }
    }
}

/// Lo que la persona eligió.
#[derive(Clone, Copy, Debug, Default)]
pub struct Gustos {
    /// Segundos de pausa de un grupo; 0 avisa de cada mensaje.
    pub pausa: i64,
    /// (desde, hasta) en minutos del día. Puede cruzar la medianoche.
    pub horario: Option<(u16, u16)>,
    /// Hasta qué hora Unix se pidió silencio.
    pub callado_hasta: i64,
}
impl Gustos {
    /// Si ahora no se molesta, cuándo hay que volver a mirarlo. Con el horario
    /// y el silencio a la vez, primero el que termine antes.
    pub fn callado(&self, t: Ahora) -> Option<i64> {
        let pedido = Some(self.callado_hasta).filter(|h| *h > t.unix);
        let horario = self.horario.and_then(|(a, b)| {
            let (a, b) = (a as i64 * 60, b as i64 * 60);
            let dentro = if a <= b { (a..b).contains(&t.dia) } else { t.dia >= a || t.dia < b };
            dentro.then(|| t.unix + (b - t.dia).rem_euclid(DIA))
        });
        pedido.into_iter().chain(horario).min()
    }
    fn pausa_de(&self, grupo: bool) -> i64 {
        if grupo { self.pausa } else { self.pausa.min(RAFAGA) }
    }
}

/// Un mensaje que acaba de llegar.
pub struct Llegada {
    pub grupo: bool,
    pub quien: String,
    pub por: Por,
    pub interes: Interes,
    pub que: Recibido,
}

/// Lo que se juntó de un chat.
#[derive(Clone, Debug, Default, PartialEq)]
struct Junto {
    cuantos: u32,
    /// De esos, cuántos eran para mí.
    tuyos: u32,
    grupo: bool,
    ultimo: Option<Recibido>,
}
impl Junto {
    fn suma(&mut self, o: Junto) {
        self.cuantos += o.cuantos;
        self.tuyos += o.tuyos;
        self.grupo = o.grupo;
        self.ultimo = o.ultimo.or(self.ultimo.take());
    }
    fn recibido(self) -> Option<Recibido> {
        Some(Recibido { cuantos: self.cuantos, tuyos: self.tuyos, ..self.ultimo? })
    }
}

#[derive(Default)]
struct Pausa {
    hasta: i64,
    junto: Junto,
    /// Lo que era para mí y avisó: cuándo y de quién.
    pasaron: Vec<(i64, String)>,
}

/// Algo que hay que enseñar ya.
#[derive(Clone, Debug, PartialEq)]
pub enum Sale {
    /// Un mensaje, o el resumen de varios del mismo chat.
    Uno(Recibido),
    /// Lo de varios chats mientras no se quería molestar.
    Varios(Vec<Recibido>),
}

#[derive(Default)]
pub struct Reglas {
    chats: HashMap<String, Pausa>,
    /// Lo que llegó mientras no se quería molestar.
    retenido: HashMap<String, Junto>,
}

impl Reglas {
    /// Lo que se enseña ahora por ese mensaje. Lo demás se junta.
    pub fn llega(&mut self, t: Ahora, g: &Gustos, l: Llegada) -> Option<Recibido> {
        let mio = l.por != Por::Nada;
        if l.interes == Interes::Nada || (l.interes == Interes::Menciones && !mio) {
            return None;
        }
        let chat = l.que.chat.clone();
        let uno = Junto { cuantos: 1, tuyos: mio as u32, grupo: l.grupo, ultimo: Some(l.que) };
        if g.callado(t).is_some() {
            self.retenido.entry(chat).or_default().suma(uno);
            return None;
        }
        let pausa = g.pausa_de(l.grupo);
        if pausa <= 0 {
            return uno.recibido();
        }
        let c = self.chats.entry(chat).or_default();
        let empieza = t.unix >= c.hasta && c.junto.cuantos == 0;
        let pasa = mio && l.grupo && {
            let desde = t.unix - pausa.max(VENTANA);
            c.pasaron.retain(|x| x.0 > desde);
            c.pasaron.len() < POR_CHAT && c.pasaron.iter().filter(|x| x.1 == l.quien).count() < POR_PERSONA
        };
        if pasa {
            c.pasaron.push((t.unix, l.quien));
        }
        if empieza {
            c.hasta = t.unix + pausa;
        }
        if empieza || pasa {
            return uno.recibido();
        }
        c.junto.suma(uno);
        None
    }

    /// Los resúmenes a los que ya les tocó.
    pub fn vence(&mut self, t: Ahora, g: &Gustos) -> Vec<Sale> {
        if g.callado(t).is_some() {
            // Lo que esperaba el final de una pausa espera ahora el del silencio.
            for (chat, c) in self.chats.drain().filter(|c| c.1.junto.cuantos > 0) {
                self.retenido.entry(chat).or_default().suma(c.junto);
            }
            return vec![];
        }
        let mut v = vec![];
        if !self.retenido.is_empty() {
            let mut juntos: Vec<Recibido> = vec![];
            for (chat, j) in std::mem::take(&mut self.retenido) {
                let pausa = g.pausa_de(j.grupo);
                if pausa > 0 {
                    self.chats.insert(chat, Pausa { hasta: t.unix + pausa, ..Default::default() });
                }
                juntos.extend(j.recibido());
            }
            // Primero de donde más llegó; el orden no depende del azar.
            juntos.sort_by(|a, b| (b.cuantos, &a.chat).cmp(&(a.cuantos, &b.chat)));
            v.push(if juntos.len() == 1 { Sale::Uno(juntos.remove(0)) } else { Sale::Varios(juntos) });
        }
        let mut listos = vec![];
        self.chats.retain(|_, c| {
            if t.unix < c.hasta {
                return true;
            }
            if c.junto.cuantos > 0 {
                let j = std::mem::take(&mut c.junto);
                let pausa = g.pausa_de(j.grupo);
                c.hasta = t.unix + pausa;
                listos.extend(j.recibido());
                return pausa > 0;
            }
            c.pasaron.retain(|x| x.0 > t.unix - g.pausa.max(VENTANA));
            !c.pasaron.is_empty()
        });
        listos.sort_by(|a, b| a.chat.cmp(&b.chat));
        v.extend(listos.into_iter().map(Sale::Uno));
        v
    }

    /// Cuándo hay que volver a llamar a `vence`. `None`: nada pendiente, se
    /// puede dormir tranquilo.
    pub fn proximo(&self, t: Ahora, g: &Gustos) -> Option<i64> {
        let espera = self.chats.values().filter(|c| c.junto.cuantos > 0).map(|c| c.hasta).min();
        match g.callado(t) {
            // El silencio pedido se despierta aunque no haya llegado nada,
            // para que la bandeja deje de decir que está callado.
            Some(f) if !self.retenido.is_empty() || espera.is_some() || g.callado_hasta > t.unix => Some(f),
            Some(_) => None,
            None if !self.retenido.is_empty() => Some(t.unix),
            None => espera,
        }
    }

    /// Ya se vio ese chat, aquí o en el teléfono: empieza de cero.
    pub fn leido(&mut self, chat: &str) {
        self.chats.remove(chat);
        self.retenido.remove(chat);
    }
    pub fn olvida(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const G: &str = "1@g.us";
    const T0: i64 = 1_000_000;

    fn a(s: i64) -> Ahora {
        // Empieza al mediodía.
        Ahora { unix: T0 + s, dia: (12 * 3600 + s).rem_euclid(DIA) }
    }
    fn hora(h: i64, m: i64) -> Ahora {
        Ahora { unix: T0, dia: h * 3600 + m * 60 }
    }
    fn g(pausa: i64) -> Gustos {
        Gustos { pausa, ..Default::default() }
    }
    fn l(chat: &str, quien: &str, por: Por, texto: &str) -> Llegada {
        Llegada { grupo: chat.ends_with("@g.us"), quien: quien.into(), por, interes: Interes::Todo, que: Recibido { chat: chat.into(), titulo: chat.into(), texto: texto.into(), cuantos: 1, tuyos: 0 } }
    }
    fn resumen(s: &[Sale]) -> Vec<(String, u32, u32)> {
        let u = |r: &Recibido| (r.chat.clone(), r.cuantos, r.tuyos);
        s.iter().flat_map(|s| match s { Sale::Uno(r) => vec![u(r)], Sale::Varios(v) => v.iter().map(u).collect() }).collect()
    }

    #[test]
    fn un_grupo_avisa_una_vez_y_luego_resume() {
        let (mut r, g) = (Reglas::default(), g(300));
        assert_eq!(r.llega(a(0), &g, l(G, "ana", Por::Nada, "1")).unwrap().texto, "1");
        assert_eq!(r.proximo(a(0), &g), None, "sin nada nuevo no hay por qué despertar");
        for s in 1..=23 {
            assert!(r.llega(a(s), &g, l(G, "ana", Por::Nada, &format!("m{s}"))).is_none());
            assert!(r.vence(a(s), &g).is_empty());
        }
        assert_eq!(r.proximo(a(30), &g), Some(T0 + 300));
        assert!(r.vence(a(299), &g).is_empty());
        let v = r.vence(a(300), &g);
        assert_eq!(resumen(&v), [(G.into(), 23, 0)]);
        assert!(matches!(&v[0], Sale::Uno(r) if r.texto == "m23"), "lleva lo último que se dijo");
        // Tras el resumen hay otra pausa: nunca más de un aviso por pausa.
        assert!(r.llega(a(301), &g, l(G, "ana", Por::Nada, "x")).is_none());
        assert_eq!(resumen(&r.vence(a(600), &g)), [(G.into(), 1, 0)]);
        // Si después no llega nada, no hay resumen y se olvida.
        assert_eq!((r.vence(a(900), &g), r.proximo(a(900), &g)), (vec![], None));
        assert!(r.chats.is_empty());
        assert!(r.llega(a(901), &g, l(G, "ana", Por::Nada, "y")).is_some());
    }

    #[test]
    fn cada_grupo_lleva_su_pausa_y_cero_la_apaga() {
        let mut r = Reglas::default();
        assert!(r.llega(a(0), &g(300), l(G, "ana", Por::Nada, "")).is_some());
        assert!(r.llega(a(1), &g(300), l("2@g.us", "ana", Por::Nada, "")).is_some());
        let mut r = Reglas::default();
        for s in 0..20 {
            assert!(r.llega(a(s), &g(0), l(G, "ana", Por::Nada, "")).is_some());
            assert!(r.llega(a(s), &g(0), l("ana", "ana", Por::Nada, "")).is_some());
        }
        assert_eq!(r.proximo(a(20), &g(0)), None);
    }

    #[test]
    fn una_persona_solo_junta_la_rafaga() {
        let (mut r, g) = (Reglas::default(), g(300));
        assert!(r.llega(a(0), &g, l("ana", "ana", Por::Nada, "hola")).is_some());
        assert!(r.llega(a(2), &g, l("ana", "ana", Por::Nada, "estás?")).is_none());
        assert!(r.llega(a(3), &g, l("ana", "ana", Por::Respuesta, "oye")).is_none(), "aquí todo es para mí: no hay excepción");
        assert_eq!(resumen(&r.vence(a(15), &g)), [("ana".into(), 2, 1)]);
        // Más tarde vuelve a avisar en el acto.
        r.vence(a(40), &g);
        assert!(r.llega(a(41), &g, l("ana", "ana", Por::Nada, "")).is_some());
    }

    #[test]
    fn lo_que_es_para_mi_pasa_con_limite() {
        let (mut r, g) = (Reglas::default(), g(300));
        assert!(r.llega(a(0), &g, l(G, "ana", Por::Nada, "")).is_some());
        for (s, por) in [(1, Por::Mencion), (2, Por::Todos)] {
            assert!(r.llega(a(s), &g, l(G, "ana", por, "")).is_some());
        }
        assert!(r.llega(a(3), &g, l(G, "ana", Por::Respuesta, "")).is_none(), "la misma persona no insiste");
        assert!(r.llega(a(4), &g, l(G, "beto", Por::Respuesta, "")).is_some());
        assert!(r.llega(a(5), &g, l(G, "cami", Por::Mencion, "")).is_some());
        for (s, q) in [(6, "dani"), (7, "eva"), (8, "fer")] {
            assert!(r.llega(a(s), &g, l(G, q, Por::Mencion, "")).is_none(), "ni entre muchos");
        }
        // Lo que no pasó se cuenta en el resumen, que no lo pierde nadie.
        assert_eq!(resumen(&r.vence(a(300), &g)), [(G.into(), 4, 4)]);
        // El límite se renueva solo, no con el resumen.
        assert!(r.llega(a(300), &g, l(G, "ana", Por::Mencion, "")).is_none());
        assert!(r.llega(a(303), &g, l(G, "ana", Por::Mencion, "")).is_some());
    }

    #[test]
    fn el_limite_vale_aunque_la_pausa_sea_corta() {
        let (mut r, g) = (Reglas::default(), g(60));
        let mut n = 0;
        for s in 0..290 {
            n += r.llega(a(s), &g, l(G, "ana", Por::Mencion, "")).is_some() as u32;
            n += r.vence(a(s), &g).len() as u32;
        }
        assert!(n <= 2 + 5, "casi 300 menciones seguidas dieron {n} avisos");
    }

    #[test]
    fn cada_chat_avisa_de_lo_que_interesa() {
        let (mut r, g) = (Reglas::default(), g(300));
        let con = |i, por| Llegada { interes: i, ..l(G, "ana", por, "") };
        assert!(r.llega(a(0), &g, con(Interes::Nada, Por::Mencion)).is_none());
        assert!(r.llega(a(0), &g, con(Interes::Menciones, Por::Nada)).is_none());
        assert!(r.vence(a(400), &g).is_empty(), "lo que no interesa no se cuenta");
        assert!(r.llega(a(400), &g, con(Interes::Menciones, Por::Todos)).is_some());
    }

    #[test]
    fn el_horario_cruza_la_medianoche() {
        let noche = Gustos { pausa: 300, horario: Some((22 * 60, 7 * 60)), ..Default::default() };
        assert_eq!(noche.callado(hora(21, 59)), None);
        assert_eq!(noche.callado(hora(22, 0)), Some(T0 + 9 * 3600));
        assert_eq!(noche.callado(hora(0, 0)), Some(T0 + 7 * 3600));
        assert_eq!(noche.callado(hora(6, 59)), Some(T0 + 60));
        assert_eq!(noche.callado(hora(7, 0)), None);
        let siesta = Gustos { horario: Some((13 * 60, 14 * 60 + 30)), ..noche };
        assert_eq!(siesta.callado(hora(12, 59)), None);
        assert_eq!(siesta.callado(hora(13, 30)), Some(T0 + 3600));
        assert_eq!(siesta.callado(hora(14, 30)), None);
        // Con los dos, se mira cuando termine el primero.
        let dos = Gustos { callado_hasta: T0 + 600, ..siesta };
        assert_eq!(dos.callado(hora(13, 30)), Some(T0 + 600));
        assert_eq!(dos.callado(hora(15, 0)), Some(T0 + 600));
    }

    #[test]
    fn no_molestar_termina_con_un_solo_resumen() {
        let mut r = Reglas::default();
        let g = Gustos { pausa: 300, callado_hasta: T0 + 3600, horario: None };
        // Una pausa a medias se queda para el final del silencio.
        let antes = Gustos { callado_hasta: 0, ..g };
        r.llega(a(0), &antes, l(G, "ana", Por::Nada, ""));
        r.llega(a(1), &antes, l(G, "ana", Por::Nada, ""));
        assert!(r.vence(a(2), &g).is_empty());
        for s in 3..13 {
            assert!(r.llega(a(s), &g, l(G, "ana", Por::Mencion, "")).is_none(), "ni las menciones");
        }
        r.llega(a(20), &g, l("ana", "ana", Por::Nada, "")); 
        assert_eq!(r.proximo(a(400), &g), Some(T0 + 3600));
        assert!(r.vence(a(3599), &g).is_empty());
        let v = r.vence(a(3600), &g);
        assert!(v.len() == 1 && matches!(v[0], Sale::Varios(_)));
        assert_eq!(resumen(&v), [(G.into(), 11, 10), ("ana".into(), 1, 0)]);
        // Y las pausas empiezan de nuevo.
        assert!(r.llega(a(3601), &g, l(G, "ana", Por::Nada, "")).is_none());
        // De un solo chat, el resumen es el suyo.
        let mut r = Reglas::default();
        r.llega(a(5), &g, l(G, "ana", Por::Nada, ""));
        assert!(matches!(r.vence(a(3600), &g)[..], [Sale::Uno(_)]));
        // Sin nada, ninguno; pero el silencio pedido sí avisa que terminó.
        let mut r = Reglas::default();
        assert_eq!(r.proximo(a(0), &g), Some(T0 + 3600));
        assert!(r.vence(a(3600), &g).is_empty());
        let horario = Gustos { horario: Some((0, 1439)), ..Default::default() };
        assert_eq!(r.proximo(a(0), &horario), None, "el horario no despierta para nada");
    }

    #[test]
    fn leerlo_reinicia_todo() {
        let (mut r, g) = (Reglas::default(), g(300));
        for s in 0..5 {
            r.llega(a(s), &g, l(G, "ana", Por::Nada, ""));
        }
        r.leido(G);
        assert_eq!(r.proximo(a(5), &g), None);
        assert!(r.llega(a(6), &g, l(G, "ana", Por::Nada, "")).is_some(), "vuelve a avisar en el acto");
        let callado = Gustos { callado_hasta: T0 + 100, ..g };
        r.llega(a(7), &callado, l(G, "ana", Por::Nada, ""));
        r.leido(G);
        assert!(r.vence(a(100), &callado).is_empty());
    }
}
