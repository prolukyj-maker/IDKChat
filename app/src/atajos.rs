//! Qué se puede hacer con el teclado y con qué teclas. Todo sale de una sola
//! tabla: la ayuda, la paleta de comandos y los atajos que se pueden cambiar.

use eframe::egui::{self, Event, Key, Modifiers};
use std::collections::HashMap;

/// Dónde vale un atajo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grupo {
    General,
    Chats,
    Escribir,
    /// Con un mensaje elegido: aquí las letras sueltas sirven.
    Mensaje,
    /// Con una foto o un video en grande.
    Visor,
}
impl Grupo {
    pub const TODOS: [Grupo; 5] = [Grupo::General, Grupo::Chats, Grupo::Escribir, Grupo::Mensaje, Grupo::Visor];
    pub const SIEMPRE: [Grupo; 3] = [Grupo::General, Grupo::Chats, Grupo::Escribir];
    pub fn nombre(self) -> &'static str {
        match self {
            Grupo::General => "En cualquier parte",
            Grupo::Chats => "Chats",
            Grupo::Escribir => "Escribir",
            Grupo::Mensaje => "Con un mensaje elegido",
            Grupo::Visor => "Viendo una foto o un video",
        }
    }
    fn siempre(self) -> bool {
        Grupo::SIEMPRE.contains(&self)
    }
    /// Pueden estar activos a la vez, así que no deben compartir teclas.
    fn choca(self, o: Grupo) -> bool {
        self == o || (self.siempre() && o.siempre()) || (self.siempre() != o.siempre())
    }
}

macro_rules! cosas {
    ($($v:ident $clave:literal $nombre:literal $grupo:ident [$($t:literal)*];)*) => {
        /// Algo que se puede pedir con el teclado.
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Cosa { $($v),* }
        impl Cosa {
            pub const TODAS: &'static [Cosa] = &[$(Cosa::$v),*];
            /// Clave que se guarda en los ajustes: no cambiar las existentes.
            pub fn clave(self) -> &'static str { match self { $(Cosa::$v => $clave),* } }
            pub fn nombre(self) -> &'static str { match self { $(Cosa::$v => $nombre),* } }
            pub fn grupo(self) -> Grupo { match self { $(Cosa::$v => Grupo::$grupo),* } }
            fn de_fabrica(self) -> &'static [&'static str] { match self { $(Cosa::$v => &[$($t),*]),* } }
        }
    };
}

cosas! {
    Comandos "comandos" "Paleta de comandos" General ["Ctrl+K"];
    Ayuda "ayuda" "Ayuda y atajos" General ["F1"];
    Tutorial "tutorial" "Ver el tutorial de bienvenida" General [];
    Actualizar "actualizar" "Buscar actualizaciones de IDKChat" General [];
    Zona "zona" "Pasar a la zona siguiente" General ["F6"];
    ZonaAtras "zona_atras" "Pasar a la zona anterior" General ["Shift+F6"];
    IrLista "ir_lista" "Ir a la lista de chats" General ["Ctrl+L"];
    IrMensajes "ir_mensajes" "Elegir un mensaje" General ["Ctrl+Up"];
    IrEscribir "ir_escribir" "Ir a escribir" General ["Ctrl+Down"];
    Tema "tema" "Cambiar entre tinta, papel y tu tema" General [];
    Aspecto "aspecto" "Personalizar: colores, letra, fondo, personaje y música" General ["Ctrl+Comma"];
    Temas "temas" "Temas: elegir uno, guardar el tuyo" General [];
    DePantalla "tema_pantalla" "Sacar los colores del fondo de pantalla" General [];
    Galeria "galeria" "Fondos: elegir de tu carpeta o bajar de internet" General [];
    Personaje "personaje" "Cambiar a IDK por una imagen o un GIF" General [];
    Icono "icono" "Cambiar el icono de IDKChat" General [];
    Musica "musica" "Música de fondo" General [];
    Agrandar "agrandar" "Agrandar todo" General ["Ctrl+Plus" "Ctrl+Equals" "Ctrl+Shift+Plus"];
    Achicar "achicar" "Achicar todo" General ["Ctrl+Minus"];
    TamNormal "tam_normal" "Tamaño normal" General ["Ctrl+0"];
    Exportar "aspecto_exporta" "Exportar el aspecto y los atajos" General [];
    Importar "aspecto_importa" "Importar un aspecto" General [];
    Avisar "avisar" "Activar o apagar las notificaciones" General [];
    Muestra "aviso_muestra" "Lo que enseñan las notificaciones" General [];
    Avisos "avisos" "Notificaciones: pausa, horario y contenido" General [];
    Privacidad "privacidad" "Privacidad: en línea, última vez y leído" General [];
    Callar "callar" "Callar las notificaciones una hora" General ["Ctrl+Shift+D"];
    Bloquear "bloquear" "Bloquear ahora con contraseña" General ["Ctrl+Shift+L"];
    Clave "clave" "Contraseña: ponerla, cambiarla o quitarla" General [];
    Respuestas "respuestas" "Respuestas rápidas: escribir /atajo" General [];
    Destacados "destacados" "Mensajes destacados" General ["Ctrl+Shift+S"];
    Programados "programados" "Mensajes programados" General [];
    Dictado "dictado" "Notas de voz a texto: programa y modelo" General [];
    Desvincular "desvincular" "Cerrar sesión y desvincular este equipo" General [];
    SegundoPlano "segundo_plano" "Seguir recibiendo al cerrar la ventana" General [];
    UnaVez "una_vez" "Abrir aquí lo de una sola vista" General [];
    InicioSolo "inicio_solo" "Iniciar con el sistema" General [];
    Enlaces "enlaces" "Abrir aquí los enlaces de WhatsApp" General [];
    CerrarVentana "cerrar_ventana" "Cerrar la ventana" General ["Ctrl+Shift+W"];
    Salir "salir" "Salir de IDKChat" General ["Ctrl+Q"];
    BuscarChats "buscar_chats" "Buscar chats, contactos y mensajes" Chats ["Ctrl+Shift+F"];
    SiguienteChat "chat_siguiente" "Chat siguiente" Chats ["Alt+Down"];
    AnteriorChat "chat_anterior" "Chat anterior" Chats ["Alt+Up"];
    SinLeer "chat_sin_leer" "Siguiente chat sin leer" Chats ["Alt+Shift+Down"];
    VerTodos "ver_todos" "Ver todos los chats" Chats ["Ctrl+1"];
    VerSinLeer "ver_sin_leer" "Ver los chats sin leer" Chats ["Ctrl+2"];
    VerGrupos "ver_grupos" "Ver los grupos" Chats ["Ctrl+3"];
    VerArchivados "ver_archivados" "Ver los archivados" Chats ["Ctrl+4"];
    BuscarAqui "buscar_aqui" "Buscar en este chat" Chats ["Ctrl+F"];
    NuevoGrupo "nuevo_grupo" "Crear un grupo" Chats ["Ctrl+Shift+N"];
    VerEstados "ver_estados" "Ver los estados" Chats ["Ctrl+5"];
    AlFinal "al_final" "Ir al último mensaje" Chats ["Ctrl+End"];
    FotoChat "foto_chat" "Ver la foto del chat" Chats [];
    PedirViejos "pedir_viejos" "Pedir mensajes anteriores al teléfono" Chats [];
    OpcionesChat "opciones_chat" "Opciones del chat" Chats ["Ctrl+M"];
    InfoGrupo "info_grupo" "Información del grupo" Chats ["Ctrl+I"];
    Comunidad "comunidad" "Grupos de su comunidad" Chats ["Ctrl+G"];
    FondoChat "fondo_chat" "Fondo solo para este chat" Chats [];
    CerrarChat "cerrar_chat" "Cerrar el chat" Chats ["Ctrl+W"];
    Adjuntar "adjuntar" "Adjuntar archivos" Escribir ["Ctrl+O"];
    Comprimir "comprimir" "Comprimir los adjuntos que pesan demasiado" Escribir ["Ctrl+Shift+O"];
    Emojis "emojis" "Emojis" Escribir ["Ctrl+E"];
    Stickers "stickers" "Stickers" Escribir ["Ctrl+Shift+E"];
    Programar "programar" "Programar el mensaje para más tarde" Escribir ["Ctrl+Shift+P"];
    EnviarUnaVez "enviar_una_vez" "Enviar para ver una sola vez" Escribir ["Ctrl+Shift+U"];
    Grabar "grabar" "Grabar una nota de voz" Escribir ["Ctrl+R"];
    Abrir "m_abrir" "Abrir, ver u oír" Mensaje ["Enter" "Space"];
    Acciones "m_acciones" "Todo lo que se puede hacer con él" Mensaje ["M" "Menu" "Shift+F10"];
    Responder "m_responder" "Responder" Mensaje ["R"];
    Reaccionar "m_reaccionar" "Reaccionar con cualquier emoji" Mensaje ["X"];
    Editar "m_editar" "Editar" Mensaje ["E"];
    Reenviar "m_reenviar" "Reenviar" Mensaje ["F"];
    Copiar "m_copiar" "Copiar el texto o la imagen" Mensaje ["C"];
    Guardar "m_guardar" "Guardar en Descargas" Mensaje ["G"];
    AbrirFuera "m_fuera" "Abrir con otra app" Mensaje ["O"];
    Destacar "m_destacar" "Destacar o dejar de destacar" Mensaje ["D"];
    Transcribir "m_transcribir" "Pasar a texto la nota de voz" Mensaje ["T"];
    IrCita "m_cita" "Ir al mensaje citado" Mensaje ["Q"];
    Atrasar "m_atrasar" "Audio: 5 segundos atrás" Mensaje ["Left"];
    Adelantar "m_adelantar" "Audio: 5 segundos adelante" Mensaje ["Right"];
    Velocidad "m_velocidad" "Audio: cambiar la velocidad" Mensaje ["V"];
    Eliminar "m_eliminar" "Eliminar para todos" Mensaje ["Delete"];
    VisorPausa "v_pausa" "Reproducir o pausar" Visor ["Space" "K"];
    VisorAtras "v_atras" "Video: 5 segundos atrás" Visor ["J"];
    VisorAdelante "v_adelante" "Video: 5 segundos adelante" Visor ["L"];
    VisorAcercar "v_acercar" "Acercar" Visor ["Plus" "Shift+Plus" "Equals"];
    VisorAlejar "v_alejar" "Alejar" Visor ["Minus"];
    VisorCopiar "v_copiar" "Copiar la imagen (también Ctrl+C)" Visor ["C"];
    VisorGuardar "v_guardar" "Guardar en Descargas" Visor ["G"];
    VisorFuera "v_fuera" "Abrir con otra app" Visor ["O"];
    VisorEscribir "v_escribir" "Escribirle a quien puso el estado" Visor ["R"];
}

/// Las que no se cambian: moverse es igual en todas partes.
pub const FIJAS: [(&str, &str); 12] = [
    ("↑ ↓ Inicio Fin RePág AvPág", "Moverse por chats, mensajes y listas"),
    ("Enter", "Abrir lo elegido, o enviar"),
    ("Mayús+Enter", "Bajar de línea al escribir"),
    ("Esc", "Volver atrás"),
    ("Tab", "Pasar por los botones"),
    ("↑ con el cuadro vacío", "Editar tu último mensaje"),
    ("1 a 6 en un mensaje", "Reaccionar con 👍 ❤️ 😂 😮 😢 🔥"),
    ("← →  viendo una foto", "Foto anterior o siguiente"),
    ("Mayús+flechas en una foto", "Moverla cuando está acercada"),
    ("Ctrl+Z  Ctrl+Mayús+Z", "Personalizando: deshacer y rehacer"),
    ("/atajo", "Una respuesta rápida: Enter la pone, otro la envía"),
    ("Retroceso sin texto", "Quitar el último adjunto"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub mayus: bool,
    pub tecla: Key,
}

impl Combo {
    pub fn de(m: Modifiers, tecla: Key) -> Combo {
        Combo { ctrl: m.command || m.ctrl, alt: m.alt, mayus: m.shift, tecla }
    }
    /// Lee «Ctrl+Shift+E», que es como se guarda.
    pub fn lee(t: &str) -> Option<Combo> {
        let mut c = Combo { ctrl: false, alt: false, mayus: false, tecla: Key::Escape };
        let mut partes: Vec<&str> = t.split('+').collect();
        c.tecla = Key::from_name(partes.pop()?)?;
        for p in partes {
            match p {
                "Ctrl" => c.ctrl = true,
                "Alt" => c.alt = true,
                "Shift" => c.mayus = true,
                _ => return None,
            }
        }
        Some(c)
    }
    fn une(self, ctrl: &str, alt: &str, mayus: &str, tecla: &str) -> String {
        let mut t = String::new();
        for (si, n) in [(self.ctrl, ctrl), (self.alt, alt), (self.mayus, mayus)] {
            if si {
                t.push_str(n);
                t.push('+');
            }
        }
        t + tecla
    }
    pub fn guarda(self) -> String {
        self.une("Ctrl", "Alt", "Shift", self.tecla.name())
    }
    /// Como se le muestra a la persona.
    pub fn visto(self) -> String {
        let t = match self.tecla {
            Key::ArrowUp => "↑",
            Key::ArrowDown => "↓",
            Key::ArrowLeft => "←",
            Key::ArrowRight => "→",
            Key::Space => "Espacio",
            Key::Delete => "Supr",
            Key::Backspace => "Retroceso",
            Key::Insert => "Insert",
            Key::Home => "Inicio",
            Key::End => "Fin",
            Key::PageUp => "RePág",
            Key::PageDown => "AvPág",
            Key::Plus => "+",
            Key::Minus => "-",
            Key::Equals => "=",
            Key::Comma => ",",
            Key::Menu => "Menú",
            k => k.name(),
        };
        self.une("Ctrl", "Alt", "Mayús", t)
    }
    fn es_f(self) -> bool {
        let n = self.tecla.name();
        n.len() > 1 && n.starts_with('F') && n[1..].chars().all(|c| c.is_ascii_digit())
    }
    /// Por qué no puede usarse ahí, si no se puede.
    pub fn problema(self, g: Grupo) -> Option<&'static str> {
        if matches!(self.tecla, Key::Escape | Key::Tab) {
            return Some("Esc y Tab siempre hacen lo mismo");
        }
        if g.siempre() {
            if !self.ctrl && !self.alt && !self.es_f() {
                return Some("Aquí hace falta Ctrl, Alt o una tecla F: si no, estorbaría al escribir");
            }
            if self.ctrl && !self.alt && matches!(self.tecla, Key::A | Key::C | Key::V | Key::X | Key::Z | Key::Y) {
                return Some("Esas teclas son para copiar, pegar y deshacer");
            }
        } else {
            let mueve = matches!(self.tecla, Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End | Key::PageUp | Key::PageDown);
            let numero = matches!(self.tecla, Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 | Key::Num5 | Key::Num6) && g == Grupo::Mensaje;
            let lados = matches!(self.tecla, Key::ArrowLeft | Key::ArrowRight) && g == Grupo::Visor;
            if !self.ctrl && !self.alt && (mueve || numero || lados) {
                return Some("Esas teclas ya se usan ahí para moverse o reaccionar");
            }
        }
        None
    }
}

pub struct Atajos(HashMap<Cosa, Vec<Combo>>);

impl Default for Atajos {
    fn default() -> Self {
        Atajos(Cosa::TODAS.iter().map(|c| (*c, Self::fabrica(*c))).collect())
    }
}

impl Atajos {
    fn fabrica(c: Cosa) -> Vec<Combo> {
        c.de_fabrica().iter().filter_map(|t| Combo::lee(t)).collect()
    }
    /// Los de fábrica con los cambios guardados. Lo que no se entienda, se
    /// deja como venía.
    pub fn de(v: &serde_json::Value) -> Self {
        let mut a = Self::default();
        for c in Cosa::TODAS {
            if let Some(l) = v[c.clave()].as_array() {
                let l: Option<Vec<Combo>> = l.iter().map(|x| Combo::lee(x.as_str()?).filter(|k| k.problema(c.grupo()).is_none())).collect();
                if let Some(l) = l {
                    a.0.insert(*c, l);
                }
            }
        }
        a
    }
    /// Solo lo que se cambió.
    pub fn guarda(&self) -> serde_json::Value {
        let m = Cosa::TODAS.iter().filter(|c| self.de_cosa(**c) != Self::fabrica(**c)).map(|c| (c.clave().to_owned(), self.de_cosa(*c).iter().map(|k| k.guarda()).collect::<Vec<_>>().into())).collect();
        serde_json::Value::Object(m)
    }
    pub fn de_cosa(&self, c: Cosa) -> &[Combo] {
        self.0.get(&c).map(Vec::as_slice).unwrap_or_default()
    }
    pub fn visto(&self, c: Cosa) -> String {
        self.de_cosa(c).iter().map(|k| k.visto()).collect::<Vec<_>>().join("  o  ")
    }
    pub fn cambiado(&self, c: Cosa) -> bool {
        self.de_cosa(c) != Self::fabrica(c)
    }
    /// Quién más usa esas teclas en el mismo sitio.
    pub fn ocupado(&self, c: Cosa, k: Combo) -> Option<Cosa> {
        Cosa::TODAS.iter().copied().find(|o| *o != c && o.grupo().choca(c.grupo()) && self.de_cosa(*o).contains(&k))
    }
    /// Cambia las teclas de `c`; si eran de otra cosa, esa se queda sin ellas.
    pub fn pon(&mut self, c: Cosa, k: Combo) -> Result<Option<Cosa>, &'static str> {
        if let Some(p) = k.problema(c.grupo()) {
            return Err(p);
        }
        let otra = self.ocupado(c, k);
        while let Some(o) = self.ocupado(c, k) {
            self.0.entry(o).or_default().retain(|x| *x != k);
        }
        self.0.insert(c, vec![k]);
        Ok(otra)
    }
    pub fn quita(&mut self, c: Cosa) {
        self.0.insert(c, vec![]);
    }
    pub fn restaura(&mut self) {
        *self = Self::default();
    }

    /// Lo que se acaba de pedir en alguno de esos grupos. Se queda con la
    /// pulsación, y con la letra que venía con ella, para que no se escriba.
    pub fn pulsado(&self, ctx: &egui::Context, grupos: &[Grupo]) -> Option<Cosa> {
        ctx.input_mut(|i| {
            let (n, c) = i.events.iter().enumerate().find_map(|(n, e)| {
                let Event::Key { key, pressed: true, modifiers, .. } = e else { return None };
                let k = Combo::de(*modifiers, *key);
                Cosa::TODAS.iter().copied().find(|c| grupos.contains(&c.grupo()) && self.de_cosa(*c).contains(&k)).map(|c| (n, c))
            })?;
            i.events.remove(n);
            if matches!(i.events.get(n), Some(Event::Text(_))) {
                i.events.remove(n);
            }
            Some(c)
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_de_fabrica_se_entienden_y_no_chocan() {
        let a = Atajos::default();
        for c in Cosa::TODAS {
            assert_eq!(a.de_cosa(*c).len(), c.de_fabrica().len(), "{c:?} tiene teclas que no existen");
            for k in a.de_cosa(*c) {
                assert_eq!(a.ocupado(*c, *k), None, "{c:?} comparte {}", k.visto());
                assert_eq!(k.problema(c.grupo()), None, "{c:?}: {}", k.visto());
                assert_eq!(Combo::lee(&k.guarda()), Some(*k));
            }
        }
        let claves: std::collections::HashSet<_> = Cosa::TODAS.iter().map(|c| c.clave()).collect();
        assert_eq!(claves.len(), Cosa::TODAS.len());
        assert_eq!(a.guarda(), serde_json::json!({}));
    }

    #[test]
    fn cambiar_guardar_y_volver() {
        let mut a = Atajos::default();
        let k = Combo::lee("Ctrl+F").unwrap();
        assert_eq!(a.pon(Cosa::Tema, k), Ok(Some(Cosa::BuscarAqui)));
        assert!(a.de_cosa(Cosa::BuscarAqui).is_empty());
        let b = Atajos::de(&a.guarda());
        assert_eq!(b.de_cosa(Cosa::Tema), [k]);
        assert!(b.de_cosa(Cosa::BuscarAqui).is_empty() && b.cambiado(Cosa::BuscarAqui));
        // Una letra suelta sirve en un mensaje, pero no donde se escribe.
        assert!(a.pon(Cosa::Tema, Combo::lee("T").unwrap()).is_err());
        assert!(a.pon(Cosa::Responder, Combo::lee("T").unwrap()).is_ok());
        assert!(a.pon(Cosa::Tema, Combo::lee("Ctrl+V").unwrap()).is_err());
        a.restaura();
        assert_eq!(a.guarda(), serde_json::json!({}));
    }

    #[test]
    fn ajustes_danados_no_rompen_nada() {
        let a = Atajos::de(&serde_json::json!({ "tema": ["Ctrl+Nada"], "ayuda": 7, "m_editar": ["Up"], "comandos": ["Ctrl+P"] }));
        assert_eq!(a.visto(Cosa::Ayuda), "F1");
        assert_eq!(a.visto(Cosa::Editar), "E");
        assert_eq!(a.visto(Cosa::Comandos), "Ctrl+P");
    }
}
