//! La contraseña en la ventana de verdad: cuándo se pide, y que bloqueada no
//! se pinta ni se copia nada.

use super::pruebas_teclado::{abre, captura, hasta};
use super::*;
use crate::cerrojo::{Fallo, Vale};
use crate::fondo::Sigue;
use eframe::App as _;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

type Banco = Harness<'static, Ventana>;
const MORA: &str = "573000000000@s.whatsapp.net";
const GRUPO: &str = "1200000000000001@g.us";
const CTRL: Modifiers = Modifiers::COMMAND;

fn con_clave(vale: Vale) -> Memoria {
    let mut m = Memoria::nueva(Motor::demo(), Default::default());
    m.cerrojo.pon("clave", vale, Momento::ya()).unwrap();
    m.cerrojo.cierra();
    m
}
fn ventana(m: Memoria) -> (Banco, Rc<RefCell<Option<Memoria>>>) {
    let casa: Rc<RefCell<Option<Memoria>>> = Default::default();
    let c = casa.clone();
    let mut h = tema::banco().with_size([1080.0, 720.0]).with_step_dt(0.05).build_eframe(move |cc| Ventana::nueva(cc, m, c));
    h.run_steps(3);
    (h, casa)
}
fn escribe(h: &mut Banco, t: &str) {
    h.event(egui::Event::Text(t.into()));
    h.run_steps(2);
}
fn t(h: &mut Banco, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.run_steps(3);
}
fn entra(h: &mut Banco, clave: &str) {
    escribe(h, clave);
    t(h, Modifiers::NONE, Key::Enter);
}

/// Todo lo escrito en el último cuadro, y si hay alguna imagen que no sea IDK.
fn pintado<T: eframe::App>(h: &Harness<'static, T>, idk: Option<egui::TextureId>) -> (String, bool) {
    fn mira(s: &Shape, idk: Option<egui::TextureId>, t: &mut String, otra: &mut bool) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| mira(s, idk, t, otra)),
            Shape::Text(x) => {
                t.push_str(x.galley.text());
                t.push('\n');
            }
            Shape::Mesh(m) => *otra |= m.texture_id != egui::TextureId::default() && Some(m.texture_id) != idk,
            Shape::Rect(r) => *otra |= r.brush.as_ref().is_some_and(|b| b.fill_texture_id != egui::TextureId::default() && Some(b.fill_texture_id) != idk),
            _ => {}
        }
    }
    let (mut t, mut otra) = (String::new(), false);
    h.output().shapes.iter().for_each(|s| mira(&s.shape, idk, &mut t, &mut otra));
    (t, otra)
}
fn copiado(h: &Banco) -> bool {
    h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(_) | egui::OutputCommand::CopyImage(_)))
}
/// Solo está la puerta: ni un nombre, ni un mensaje, ni una foto.
fn nada_a_la_vista(h: &Banco) {
    let (texto, foto) = pintado(h, Some(h.state().idk.id()));
    assert!(texto.contains("bloqueado"), "no se ve la puerta: {texto}");
    for x in ["Mora", "Kenji", "Proyecto", "Panas", "escena", "borrador", "Escribe un mensaje", "Buscar", "Todos", "Demo"] {
        assert!(!texto.contains(x), "se ve «{x}» en: {texto}");
    }
    assert!(!foto, "se ve una imagen");
    assert!(!copiado(h));
}

#[test]
fn bloqueada_no_se_pinta_ni_se_copia_nada() {
    for modo in [Modo::Tinta, Modo::Papel] {
        let mut h = abre([1080.0, 720.0], modo);
        h.state_mut().cerrojo.pon("clave", Vale::Minutos(60), Momento::ya()).unwrap();
        h.state_mut().abre_chat(GRUPO);
        hasta(&mut h, "se abre el chat", |v| !v.charla.filas.is_empty());
        escribe(&mut h, "un borrador a medias");
        let v = h.state_mut();
        v.cita = Some(v.charla.filas[1].m.clone());
        v.aj.avisar = true;
        let foto = v.motor.carpeta_envios().join("x.png");
        std::fs::write(&foto, "x").unwrap();
        v.adjunta(vec![foto]);
        v.avisa("Se le envió a Mora");
        v.avisador.llega(&v.aj, llega(MORA), &v.nombres, &v.fotos);
        h.run_steps(2);
        assert!(pintado(&h, None).0.contains("Proyecto final"));
        // Con algo encima, que tampoco debe quedarse.
        t(&mut h, CTRL, Key::K);
        h.key_press_modifiers(CTRL | Modifiers::SHIFT, Key::L);
        h.step();
        h.step();
        for _ in 0..4 {
            nada_a_la_vista(&h);
            h.step();
        }
        assert!(!h.state().avisador.notifica.puesto(MORA), "el aviso que decía algo se quita");
        captura(&mut h, &format!("clave-puerta-{modo:?}").to_lowercase());
        // Ni los atajos, ni copiar, ni pegar, ni lo que llegue del motor.
        for (m, k) in [(CTRL, Key::K), (Modifiers::NONE, Key::F1), (CTRL, Key::Num1), (Modifiers::ALT, Key::ArrowDown), (CTRL, Key::A), (CTRL, Key::W), (CTRL, Key::Comma), (Modifiers::NONE, Key::Escape)] {
            t(&mut h, m, k);
            nada_a_la_vista(&h);
        }
        h.event(egui::Event::Copy);
        h.event(egui::Event::Cut);
        h.step();
        nada_a_la_vista(&h);
        h.state().motor.manda(Orden::CambiaGrupo { chat: GRUPO.into(), cambio: idkchat_motor::CambioGrupo::Enlace { nuevo: false } });
        for _ in 0..20 {
            h.step();
            nada_a_la_vista(&h);
            std::thread::sleep(Duration::from_millis(5));
        }
        // Lo que llega avisa sin decir de quién, y no se da por leído.
        let v = h.state_mut();
        assert!(!v.foco);
        v.avisador.notifica.anotado.lock().unwrap().clear();
        v.avisador.llega(&v.aj, llega(GRUPO), &v.nombres, &v.fotos);
        assert_eq!(*v.avisador.notifica.anotado.lock().unwrap(), [("IDKChat".to_owned(), "Tienes un mensaje nuevo".to_owned())]);
        // Con la clave vuelve todo como estaba.
        h.state_mut().llave.luego.clear();
        entra(&mut h, "mala");
        assert!(h.state().cerrada() && pintado(&h, None).0.contains("Esa no es la contraseña"));
        entra(&mut h, "clave");
        let v = h.state();
        assert!(!v.cerrada() && v.charla.jid == GRUPO && v.cita.is_some() && v.adjuntos.len() == 1);
        assert_eq!(v.texto, "un borrador a medias");
        assert!(pintado(&h, None).0.contains("Proyecto final"));
    }
}
fn llega(chat: &str) -> Evento {
    Evento::Nuevo { chat: chat.into(), titulo: "Mora".into(), autor: String::new(), quien: "x".into(), texto: "la escena".into(), nombra: vec![], por: Default::default(), interes: Default::default() }
}

#[test]
fn se_pide_venga_de_donde_venga() {
    // Bandeja, menú y segunda copia piden lo mismo: Abrir.
    let enlace = "https://chat.whatsapp.com/DEMOya";
    for (r, chat) in [(Recado::Abrir, ""), (Recado::Chat(MORA.into()), MORA), (Recado::Enlace(enlace.into()), GRUPO)] {
        let mut m = con_clave(Vale::Cada);
        m.buzon.manda(r);
        // Sin ventana no se pide nada: solo se sale a abrir una.
        assert_eq!(m.espera(), Sigue::Ventana);
        let (mut h, casa) = ventana(m);
        nada_a_la_vista(&h);
        assert!(h.state().charla.jid.is_empty(), "el chat no se carga hasta entrar");
        entra(&mut h, "clave");
        assert!(!h.state().cerrada());
        hasta(&mut h, "se abre lo que se pidió", |v| v.charla.jid == chat);
        // Al cerrarla y volver, otra vez.
        h.state_mut().on_exit(None);
        let mut m = casa.borrow_mut().take().unwrap();
        m.escucha();
        assert!(m.cerrojo.cerrado(Momento::ya()) && m.avisador.oculto);
        m.buzon.manda(Recado::Abrir);
        assert_eq!(m.espera(), Sigue::Ventana);
        nada_a_la_vista(&ventana(m).0);
    }
    // Con la ventana en otro escritorio, traerla cuenta como abrirla.
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    h.state_mut().cerrojo.pon("clave", Vale::Cada, Momento::ya()).unwrap();
    h.state().buzon.manda(Recado::Abrir);
    h.run_steps(2);
    assert!(!h.state().cerrada(), "si ya la está viendo, no");
    let ctx = h.ctx.clone();
    h.state_mut().foco = false;
    h.state_mut().recibe(&ctx, Recado::Chat(MORA.into()));
    h.state_mut().recibe(&ctx, Recado::Leido(GRUPO.into()));
    h.run_steps(2);
    nada_a_la_vista(&h);
    entra(&mut h, "clave");
    assert_eq!(h.state().charla.jid, MORA, "lo que se pidió se hace al entrar");
    hasta(&mut h, "y lo otro también", |v| v.chats.iter().any(|c| c.jid == GRUPO && c.sin_leer == 0));
}

#[test]
fn en_segundo_plano_recibe_sin_pedirla() {
    let mut m = con_clave(Vale::Minutos(5));
    let espera = |m: &mut Memoria, ms: u64| {
        let b = m.buzon.clone();
        let h = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            b.manda(Recado::Abrir);
        });
        assert_eq!(m.espera(), Sigue::Ventana);
        h.join().unwrap();
    };
    for _ in 0..600 {
        espera(&mut m, 60);
        if !m.chats.is_empty() {
            break;
        }
    }
    assert!(!m.chats.is_empty() && m.cerrojo.cerrado(Momento::ya()));
    // Marcar leído desde el aviso sí la pide.
    m.buzon.manda(Recado::Leido(MORA.into()));
    assert_eq!(m.espera(), Sigue::Leido(MORA.into()));
    // Dentro de su tiempo, no; y al cumplirse se quita lo que se veía.
    m.cerrojo.prueba("clave", Momento::ya()).unwrap();
    m.escucha();
    let dormir = {
        m.avisador.llega(&m.aj, llega(MORA), &m.nombres, &m.fotos);
        assert!(m.avisador.notifica.puesto(MORA));
        m.escucha()
    };
    assert!(dormir.is_some_and(|d| d <= Duration::from_secs(301)), "tiene que despertar para quitarlo");
    m.cerrojo.envejece(301.0);
    m.escucha();
    assert!(!m.avisador.notifica.puesto(MORA) && m.escucha().is_none());
    // Bloquear el equipo solo cuenta si se eligió; suspender, siempre.
    m.cerrojo.prueba("clave", Momento::ya()).unwrap();
    m.buzon.manda(Recado::EquipoBloqueado);
    espera(&mut m, 60);
    assert!(!m.cerrojo.cerrado(Momento::ya()));
    m.buzon.manda(Recado::Duerme);
    espera(&mut m, 60);
    assert!(m.cerrojo.cerrado(Momento::ya()));
}

#[test]
fn se_bloquea_sola_sin_uso() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    h.state_mut().cerrojo.pon("clave", Vale::Minutos(5), Momento::ya()).unwrap();
    h.run_steps(2);
    h.state_mut().cerrojo.envejece(299.0);
    h.event(egui::Event::PointerMoved(pos2(500.0, 300.0)));
    h.run_steps(2);
    h.state_mut().cerrojo.envejece(200.0);
    h.run_steps(2);
    assert!(!h.state().cerrada(), "mover el ratón es usarla");
    h.state_mut().cerrojo.envejece(101.0);
    // Volver tarde no la salva: se mira antes de contar el uso.
    h.event(egui::Event::PointerMoved(pos2(400.0, 300.0)));
    h.run_steps(2);
    nada_a_la_vista(&h);
    for (vale, recado) in [(Vale::Sesion, Recado::EquipoBloqueado), (Vale::Sesion, Recado::Duerme), (Vale::Cada, Recado::Duerme), (Vale::Minutos(60), Recado::Duerme)] {
        h.state_mut().cerrojo.cambia("clave", "", vale, Momento::ya()).unwrap();
        h.run_steps(2);
        assert!(!h.state().cerrada());
        h.state().buzon.manda(recado);
        h.run_steps(2);
        nada_a_la_vista(&h);
    }
}

#[test]
fn ponerla_cambiarla_y_quitarla() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    // Sin contraseña, bloquear ofrece ponerla.
    t(&mut h, CTRL | Modifiers::SHIFT, Key::L);
    assert!(h.state().llave.formulario.is_some() && !h.state().cerrada());
    captura(&mut h, "clave-poner");
    let siguiente = |h: &mut Banco| t(h, Modifiers::NONE, Key::Tab);
    escribe(&mut h, "abc");
    siguiente(&mut h);
    entra(&mut h, "abc");
    assert!(!h.state().cerrojo.puesto(), "muy corta");
    t(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.state().llave.formulario.is_none());
    h.state_mut().pide(&egui::Context::default(), crate::atajos::Cosa::Clave);
    h.run_steps(2);
    escribe(&mut h, "luna");
    siguiente(&mut h);
    escribe(&mut h, "luna");
    h.get_by_label("Al bloquear el equipo").click();
    h.run_steps(2);
    h.get_by_label("Poner contraseña").click();
    h.run_steps(2);
    assert!(h.state().cerrojo.puesto() && h.state().cerrojo.vale() == Vale::Sesion && !h.state().cerrada());
    // Cambiarla pide la de antes.
    h.state_mut().pide(&egui::Context::default(), crate::atajos::Cosa::Clave);
    h.run_steps(2);
    captura(&mut h, "clave-cambiar");
    escribe(&mut h, "otra");
    h.get_by_label("Quitarla").click();
    h.run_steps(2);
    assert!(h.state().cerrojo.puesto() && h.state().llave.formulario.is_some());
    captura(&mut h, "clave-cambiar-mal");
    t(&mut h, Modifiers::NONE, Key::Escape);
    h.state_mut().pide(&egui::Context::default(), crate::atajos::Cosa::Clave);
    h.run_steps(2);
    escribe(&mut h, "luna");
    h.get_by_label("Quitarla").click();
    h.run_steps(2);
    assert!(!h.state().cerrojo.puesto() && h.state().llave.formulario.is_none());
}

#[test]
fn fallar_mucho_hace_esperar() {
    let (mut h, _) = ventana(con_clave(Vale::Cada));
    for _ in 0..5 {
        entra(&mut h, "mala");
    }
    let c = &h.state().cerrojo;
    assert!(matches!(c.espera(Momento::ya()), Some(28..=30)));
    assert!(pintado(&h, None).0.contains("Demasiados intentos"));
    captura(&mut h, "clave-espera");
    entra(&mut h, "clave");
    assert!(h.state().cerrada(), "ni con la buena");
    assert!(matches!(h.state_mut().cerrojo.prueba("clave", Momento::ya()), Err(Fallo::Espera(_))));
}

#[test]
fn olvidada_se_quita_solo_con_el_mismo_numero() {
    let vincula = |h: &mut Banco, numero: &str| {
        hasta(h, "pide vincular", |v| matches!(v.conexion, Conexion::SinVincular { .. }));
        assert!(!pintado(h, None).0.contains("Mora"));
        assert!(h.state().chats.is_empty() && h.state().nombres.is_empty() && h.state().borradores.is_empty());
        h.state().motor.manda(Orden::PedirCodigo(numero.into()));
        hasta(h, "vuelve a haber cuenta", |v| v.conexion == Conexion::Conectado);
    };
    let (mut h, _) = ventana(con_clave(Vale::Cada));
    hasta(&mut h, "llegan los chats", |v| !v.chats.is_empty());
    h.state_mut().borradores.insert(MORA.into(), "para Mora".into());
    let olvida = |h: &mut Banco| {
        h.get_by_label("La olvidé").click();
        h.run_steps(3);
    };
    // Primero explica, y se puede dejar.
    olvida(&mut h);
    captura(&mut h, "clave-olvidada");
    assert!(pintado(&h, None).0.contains("Con otro número, no se verá nada"));
    t(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.state().cerrada() && !h.state().cerrojo.olvidada());
    olvida(&mut h);
    h.get_by_label("Desvincular y volver a vincular").click();
    h.step();
    // Otra cuenta entra sin clave, pero no ve nada de la primera.
    vincula(&mut h, "34600111222");
    assert!(!h.state().cerrada() && h.state().chats.is_empty());
    assert!(h.state().cerrojo.olvidada(), "la de la primera sigue ahí");
    h.state().motor.manda(Orden::Desvincular);
    vincula(&mut h, "570000000000");
    hasta(&mut h, "vuelve el historial", |v| !v.chats.is_empty());
    assert!(!h.state().cerrada() && !h.state().cerrojo.puesto() && !h.state().cerrojo.olvidada());
}
