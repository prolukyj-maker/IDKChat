//! La ventana de verdad, sin pantalla y con el motor de mentira, manejada
//! solo con teclas. Con `IDKCHAT_CAPTURAS=carpeta` guarda además imágenes.

use super::*;
use super::teclado::suelta_foco;
use crate::atajos::Cosa;
use egui_kittest::Harness;

type Banco = Harness<'static, Ventana>;

pub(super) fn abre(tam: [f32; 2], modo: Modo) -> Banco {
    let mut h = tema::banco().with_size(tam).with_step_dt(0.05).build_eframe(move |cc| {
        let mut v = Ventana::nueva(cc, Memoria::nueva(Motor::demo(), Default::default()), Default::default());
        v.aj.modo = modo;
        // Nada de avisos en el escritorio de quien prueba.
        v.aj.avisar = false;
        tema::aplica(&cc.egui_ctx, modo.paleta());
        v
    });
    hasta(&mut h, "llegan los chats", |v| !v.chats.is_empty());
    h
}
/// Dibuja hasta que se cumpla, dándole tiempo al motor.
pub(super) fn hasta(h: &mut Banco, que: &str, f: impl Fn(&Ventana) -> bool) {
    // De sobra: en GitHub hay equipos lentos.
    for _ in 0..3000 {
        h.step();
        if f(h.state()) {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("nunca pasó: {que}");
}
fn tecla(h: &mut Banco, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.run_steps(3);
}
fn t(h: &mut Banco, k: Key) {
    tecla(h, Modifiers::NONE, k);
}
/// Una letra llega como en la vida real: la tecla y lo que escribe.
fn letra(h: &mut Banco, k: Key, c: &str) {
    // En el mismo cuadro, que es como las entrega el sistema.
    h.input_mut().events.extend([egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }, egui::Event::Text(c.into())]);
    h.run_steps(3);
}
fn escribe(h: &mut Banco, c: &str) {
    h.event(egui::Event::Text(c.into()));
    h.run_steps(3);
}
pub(super) fn captura(h: &mut Banco, nombre: &str) {
    captura_de(h, nombre);
}
pub(crate) fn captura_de<T: eframe::App>(h: &mut Harness<'static, T>, nombre: &str) {
    if let Some(d) = std::env::var_os("IDKCHAT_CAPTURAS") {
        for _ in 0..12 {
            h.step();
            std::thread::sleep(Duration::from_millis(15));
        }
        // De a una: el cargador de Vulkan se cae si varias lo abren a la vez.
        static TURNO: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _turno = TURNO.lock().unwrap_or_else(|e| e.into_inner());
        h.render().expect("se pudo dibujar").save(PathBuf::from(d).join(format!("{nombre}.png"))).expect("se pudo guardar");
    }
}
/// Sin esperar a que termine lo que se mueve.
fn captura_ya(h: &mut Banco, nombre: &str) {
    if let Some(d) = std::env::var_os("IDKCHAT_CAPTURAS") {
        h.render().expect("se pudo dibujar").save(PathBuf::from(d).join(format!("{nombre}.png"))).expect("se pudo guardar");
    }
}
fn con_chat(h: &mut Banco, jid: &str) {
    h.state_mut().abre_chat(jid);
    hasta(h, "se abre el chat", |v| !v.charla.filas.is_empty());
}
const MORA: &str = "573000000000@s.whatsapp.net";
const GRUPO: &str = "1200000000000001@g.us";
const CTRL: Modifiers = Modifiers::COMMAND;

fn elige(h: &mut Banco, f: impl Fn(&Mensaje) -> bool) {
    tecla(h, CTRL, Key::ArrowUp);
    let v = h.state_mut();
    v.charla.elegido = v.charla.filas.iter().rev().find(|x| f(&x.m)).map(|x| x.m.id.clone());
    assert!(v.charla.elegido.is_some());
    v.charla.mira = true;
    h.run_steps(2);
}

#[test]
fn los_avisos_se_ajustan_con_teclas() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, GRUPO);
    h.state_mut().aj.avisar = true;
    let busca = |h: &mut Banco, q: &str| {
        escribe(h, q);
        t(h, Key::Enter);
    };
    let elegido = |h: &Banco| h.state().chats.iter().find(|c| c.jid == GRUPO).unwrap().interes;
    // De qué avisa un chat.
    tecla(&mut h, CTRL, Key::K);
    busca(&mut h, "de que avisa");
    captura(&mut h, "avisos-chat");
    busca(&mut h, "solo");
    hasta(&mut h, "se guarda", |v| v.chats.iter().any(|c| c.jid == GRUPO && c.interes == idkchat_motor::Interes::Menciones));
    assert!(h.state().comandos.is_none() && elegido(&h) == idkchat_motor::Interes::Menciones);
    // La página de las notificaciones.
    tecla(&mut h, CTRL, Key::K);
    busca(&mut h, "pausa, horario");
    captura(&mut h, "avisos-pagina");
    busca(&mut h, "pausa");
    busca(&mut h, "15");
    assert_eq!(h.state().aj.pausa, 900);
    busca(&mut h, "horario");
    escribe(&mut h, "22 y 7");
    captura(&mut h, "avisos-horario-mal");
    tecla(&mut h, CTRL, Key::A);
    escribe(&mut h, "22:30 a 7");
    captura(&mut h, "avisos-horario");
    t(&mut h, Key::Enter);
    assert_eq!(h.state().aj.horario, Some((1350, 420)));
    busca(&mut h, "callar");
    assert!(h.state().aj.callado().is_some() && h.state().comandos.is_some(), "se cambia sin salir de ahí");
    t(&mut h, Key::Escape);
    captura(&mut h, "avisos-callado");
    tecla(&mut h, CTRL | Modifiers::SHIFT, Key::D);
    assert!(h.state().aj.callado().is_none());
    // Con la ventana delante, solo avisan los otros chats.
    h.state_mut().aj.horario = None;
    let nuevo = |chat: &str| Evento::Nuevo { chat: chat.into(), titulo: "T".into(), autor: String::new(), quien: "x".into(), texto: "hola".into(), nombra: vec![], por: Default::default(), interes: Default::default() };
    let v = h.state_mut();
    v.foco = true;
    v.avisador.llega(&v.aj, nuevo(MORA), &v.nombres, &v.fotos);
    assert_eq!(v.avisador.notifica.anotado.lock().unwrap().len(), 1);
    // Abrirlo aquí lo quita.
    assert!(v.avisador.notifica.puesto(MORA));
    con_chat(&mut h, MORA);
    hasta(&mut h, "se quita al leerlo", |v| !v.avisador.notifica.puesto(MORA));
}

#[test]
fn las_menciones_se_leen() {
    const PANAS: &str = "1200000000000002@g.us";
    for modo in [Modo::Tinta, Modo::Papel] {
        let mut h = abre([1080.0, 720.0], modo);
        let visto = |v: &Ventana, q: &str| v.charla.filas.iter().find(|f| f.m.texto.starts_with(q)).map(|f| Nombres(&v.nombres).plano(&f.m.texto, &f.m.nombra)).unwrap();
        con_chat(&mut h, PANAS);
        h.run_steps(3);
        assert_eq!(visto(h.state(), "Hoy"), "Hoy juega @Camila R. contra @+573005550150, y @꧁𝕬𝖑𝖕𝖍𝖆꧂ *el_original* pone la cancha");
        assert_eq!(visto(h.state(), "Falta"), "Falta confirmar: @Participante");
        assert_eq!(visto(h.state(), "El pedido"), "El pedido es el @48748013080099, ese no es nadie", "un número suelto se queda igual");
        captura(&mut h, &format!("menciones-antes-{modo:?}").to_lowercase());
        // El nombre llega tarde y lo que está a la vista cambia solo.
        hasta(&mut h, "se averigua", |v| visto(v, "Falta") == "Falta confirmar: @Tatiana (tarde)");
        assert_eq!(visto(h.state(), "Van").matches('@').count(), 10);
        assert!(visto(h.state(), "Van").ends_with("@Tatiana (tarde) @Participante @Participante @Tú"));
        captura(&mut h, &format!("menciones-{modo:?}").to_lowercase());
        // Tocar una mención ofrece qué hacer con esa persona.
        let p = pos2(715.0, 608.0);
        h.event(egui::Event::PointerMoved(p));
        h.run_steps(2);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.step();
        }
        h.run_steps(3);
        assert_eq!(h.state().quien.as_ref().map(|q| q.2.as_str()), Some("Profe de cálculo"));
        captura(&mut h, &format!("menciones-menu-{modo:?}").to_lowercase());
        h.get_by_label("Nombrar aquí").click();
        h.run_steps(3);
        assert_eq!((h.state().texto.as_str(), h.state().quien.is_none()), ("@Profe de cálculo ", true));
        // Al copiar, los nombres; las marcas de formato siguen.
        elige(&mut h, |m| m.texto.starts_with("Falta"));
        let i = h.state().elegido().unwrap();
        let t = h.state().charla.filas[i].m.texto.clone();
        let ctx = h.ctx.clone();
        h.state_mut().haz(&ctx, i, Accion::Copiar(t));
        h.step();
        let copiado = h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == "Falta confirmar: @Tatiana (tarde)"));
        assert!(copiado, "se copia el nombre");
        // Con el teclado, sus opciones están en el menú del mensaje.
        let mut c = Comandos::default();
        c.pagina = super::teclado::Pagina::Mensaje;
        let e = h.state().entradas(&c);
        assert!(e.iter().any(|e| e.titulo == "Escribirle a Tatiana (tarde)") && e.iter().any(|e| e.titulo == "Nombrar a Tatiana (tarde)"));
    }
}

#[test]
fn de_la_lista_al_chat_y_a_enviar() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    // Recién abierta, las flechas ya mueven la lista.
    t(&mut h, Key::ArrowDown);
    t(&mut h, Key::ArrowDown);
    let j = h.state().chats[1].jid.clone();
    assert_eq!(h.state().chat_elegido.as_ref(), Some(&j));
    captura(&mut h, "lista-tinta");
    t(&mut h, Key::Enter);
    hasta(&mut h, "se abre", |v| v.charla.jid == j && !v.charla.filas.is_empty());
    assert_eq!(h.state().zona, Zona::Escribir);
    escribe(&mut h, "hola");
    assert_eq!(h.state().texto, "hola");
    t(&mut h, Key::Enter);
    hasta(&mut h, "se envía", |v| v.texto.is_empty() && v.charla.filas.iter().any(|f| f.m.mio && f.m.texto == "hola"));
    tecla(&mut h, Modifiers::ALT, Key::ArrowDown);
    hasta(&mut h, "cambia de chat", |v| v.charla.jid != j && !v.charla.jid.is_empty());
    // Escribir estando en la lista, busca.
    tecla(&mut h, CTRL, Key::L);
    letra(&mut h, Key::K, "k");
    escribe(&mut h, "enji");
    assert_eq!(h.state().buscar, "kenji");
    t(&mut h, Key::Enter);
    hasta(&mut h, "abre lo buscado", |v| v.charla.jid.starts_with("573000000003"));
    assert!(h.state().buscar.is_empty());
}

#[test]
fn elegir_un_mensaje_y_hacer_cosas_con_el() {
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    con_chat(&mut h, MORA);
    tecla(&mut h, CTRL, Key::ArrowUp);
    let ult = h.state().charla.filas.last().unwrap().m.id.clone();
    assert_eq!((h.state().zona, h.state().charla.elegido.clone()), (Zona::Mensajes, Some(ult.clone())));
    t(&mut h, Key::ArrowUp);
    assert_ne!(h.state().charla.elegido, Some(ult));
    t(&mut h, Key::ArrowDown);
    // Más abajo del último está escribir.
    t(&mut h, Key::ArrowDown);
    assert_eq!(h.state().zona, Zona::Escribir);

    elige(&mut h, |m| m.texto.contains("mirador?") && !m.mio);
    captura(&mut h, "mensaje-papel");
    let id = h.state().charla.elegido.clone().unwrap();
    letra(&mut h, Key::Num1, "1");
    let suya = |v: &Ventana| v.charla.filas.iter().find(|f| f.m.id == id).unwrap().m.mi_reaccion.clone();
    hasta(&mut h, "reacciona", |v| suya(v) == "👍");
    letra(&mut h, Key::Num1, "1");
    hasta(&mut h, "la quita", |v| suya(v).is_empty());
    // Responder no debe escribir la letra del atajo.
    letra(&mut h, Key::R, "r");
    assert_eq!(h.state().cita.as_ref().map(|m| m.id.clone()), Some(id));
    assert_eq!((h.state().texto.as_str(), h.state().zona), ("", Zona::Escribir));
    escribe(&mut h, "voy");
    assert_eq!(h.state().texto, "voy");
}

#[test]
fn eliminar_pregunta_y_cancelar_es_lo_que_tiene_el_foco() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, GRUPO);
    elige(&mut h, |m| m.mio);
    let id = h.state().charla.elegido.clone().unwrap();
    let tipo = |v: &Ventana| v.charla.filas.iter().find(|f| f.m.id == id).unwrap().m.tipo;
    t(&mut h, Key::Delete);
    assert!(h.state().pregunta.is_some());
    captura(&mut h, "pregunta-tinta");
    t(&mut h, Key::Enter);
    assert!(h.state().pregunta.is_none());
    h.run_steps(10);
    assert_eq!(tipo(h.state()), Tipo::Texto);
    t(&mut h, Key::Delete);
    tecla(&mut h, Modifiers::SHIFT, Key::Tab);
    t(&mut h, Key::Enter);
    hasta(&mut h, "se elimina", |v| tipo(v) == Tipo::Eliminado);
}

#[test]
fn paleta_de_comandos() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, GRUPO);
    tecla(&mut h, CTRL, Key::K);
    assert!(h.state().comandos.is_some());
    captura(&mut h, "paleta-tinta");
    escribe(&mut h, "papel");
    t(&mut h, Key::Enter);
    assert!(h.state().aj.modo == Modo::Papel && h.state().comandos.is_none());
    tecla(&mut h, CTRL, Key::K);
    escribe(&mut h, "mora");
    t(&mut h, Key::Enter);
    hasta(&mut h, "abre el chat", |v| v.charla.jid == MORA && !v.charla.filas.is_empty());
    // Con un mensaje elegido ofrece sus acciones, y Esc devuelve ahí.
    elige(&mut h, |m| m.tipo == Tipo::Imagen);
    letra(&mut h, Key::M, "m");
    assert!(h.state().comandos.as_ref().is_some_and(|c| c.pagina == super::teclado::Pagina::Mensaje && c.buscar.is_empty()));
    let v = h.state();
    let n: Vec<_> = v.entradas(v.comandos.as_ref().unwrap()).into_iter().map(|e| e.titulo).collect();
    assert!(n.iter().any(|x| x == "Ver en grande") && n.iter().any(|x| x == "Reenviar"), "{n:?}");
    captura(&mut h, "acciones-papel");
    t(&mut h, Key::Escape);
    assert!(h.state().comandos.is_none());
    assert_eq!(h.state().zona, Zona::Mensajes);
}

#[test]
fn ayuda_y_cambiar_un_atajo() {
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    t(&mut h, Key::F1);
    captura(&mut h, "ayuda-papel");
    escribe(&mut h, "tinta y papel");
    t(&mut h, Key::Enter);
    assert_eq!(h.state().teclado.as_ref().unwrap().espera, Some(Cosa::Tema));
    // Una letra suelta estorbaría al escribir: no se acepta.
    letra(&mut h, Key::T, "t");
    assert!(h.state().teclado.as_ref().unwrap().espera.is_some());
    tecla(&mut h, CTRL, Key::T);
    assert!(h.state().teclado.as_ref().unwrap().espera.is_none());
    assert_eq!(h.state().aj.atajos.visto(Cosa::Tema), "Ctrl+T");
    // Esc al esperar teclas cancela eso, no cierra la ayuda.
    t(&mut h, Key::Enter);
    t(&mut h, Key::Escape);
    assert!(h.state().teclado.as_ref().is_some_and(|t| t.espera.is_none()));
    t(&mut h, Key::Escape);
    assert!(h.state().teclado.is_none());
    let antes = h.state().aj.modo;
    tecla(&mut h, CTRL, Key::T);
    assert!(h.state().aj.modo != antes);
}

#[test]
fn foto_en_grande_reenviar_y_emojis() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, MORA);
    elige(&mut h, |m| m.tipo == Tipo::Imagen);
    t(&mut h, Key::Enter);
    assert!(h.state().visor.is_some());
    letra(&mut h, Key::Plus, "+");
    let ruta = h.state().visor.as_ref().unwrap().ruta.clone();
    hasta(&mut h, "se carga la foto en grande", |v| v.imagenes.lista(&ruta));
    captura(&mut h, "visor-tinta");
    t(&mut h, Key::Escape);
    assert!(h.state().visor.is_none());
    assert_eq!(h.state().zona, Zona::Mensajes);
    // Reenviar: buscar, marcar y mandar.
    letra(&mut h, Key::F, "f");
    escribe(&mut h, "kenji");
    t(&mut h, Key::Enter);
    captura(&mut h, "reenviar-tinta");
    tecla(&mut h, CTRL, Key::Enter);
    assert!(h.state().reenvio.is_none());
    // Emojis con flechas.
    tecla(&mut h, CTRL, Key::ArrowDown);
    tecla(&mut h, CTRL, Key::E);
    escribe(&mut h, "fuego");
    t(&mut h, Key::ArrowDown);
    captura(&mut h, "emojis-tinta");
    t(&mut h, Key::Enter);
    assert!(h.state().texto.contains('🔥'), "{}", h.state().texto);
    t(&mut h, Key::Escape);
    assert!(h.state().panel.is_none() && h.state().charla.jid == MORA);
}

#[test]
fn escape_vuelve_paso_a_paso() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, GRUPO);
    tecla(&mut h, CTRL, Key::ArrowUp);
    t(&mut h, Key::Escape);
    assert_eq!(h.state().zona, Zona::Escribir);
    assert_eq!(h.state().charla.jid, GRUPO);
    // El foco en un botón también se suelta antes de cerrar nada.
    t(&mut h, Key::Tab);
    captura(&mut h, "boton-con-foco-tinta");
    t(&mut h, Key::Escape);
    assert_eq!(h.state().charla.jid, GRUPO);
    t(&mut h, Key::Escape);
    assert!(h.state().charla.jid.is_empty());
    assert_eq!((h.state().zona, h.state().chat_elegido.as_deref()), (Zona::Lista, Some(GRUPO)));
}

#[test]
fn ventana_angosta() {
    let mut h = abre([480.0, 640.0], Modo::Papel);
    con_chat(&mut h, GRUPO);
    tecla(&mut h, CTRL, Key::ArrowUp);
    captura(&mut h, "angosta-papel");
    tecla(&mut h, CTRL, Key::L);
    assert!(h.state().charla.jid.is_empty());
    assert_eq!(h.state().chat_elegido.as_deref(), Some(GRUPO));
    t(&mut h, Key::Enter);
    hasta(&mut h, "vuelve al chat", |v| v.charla.jid == GRUPO);
}

#[test]
fn subir_por_un_chat_largo_lo_mantiene_a_la_vista() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, MORA);
    tecla(&mut h, CTRL, Key::ArrowUp);
    t(&mut h, Key::Home);
    let v = h.state();
    assert_eq!(v.elegido(), Some(0));
    let off = h.ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("desplazamiento"))).unwrap();
    assert!(off < 60.0, "quedó en {off}");
    t(&mut h, Key::End);
    let v = h.state();
    assert_eq!(v.elegido(), Some(v.charla.filas.len() - 1));
    assert!(v.charla.abajo);
}

#[test]
fn silenciar_un_chat_y_ocultar_los_avisos() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    // Con las teclas en la lista vale para el chat elegido, sin abrirlo.
    t(&mut h, Key::ArrowDown);
    let j = h.state().chat_elegido.clone().unwrap();
    let mudo = |v: &Ventana, j: &str| v.chats.iter().find(|c| c.jid == j).unwrap().silenciado;
    assert!(!mudo(h.state(), &j));
    tecla(&mut h, CTRL, Key::M);
    captura(&mut h, "opciones-chat-tinta");
    escribe(&mut h, "semana");
    t(&mut h, Key::Enter);
    hasta(&mut h, "se silencia", |v| mudo(v, &j));
    assert!(h.state().charla.jid.is_empty());
    captura(&mut h, "silenciado-tinta");
    tecla(&mut h, CTRL, Key::M);
    escribe(&mut h, "quitar el sil");
    t(&mut h, Key::Enter);
    hasta(&mut h, "vuelve a avisar", |v| !mudo(v, &j));
    tecla(&mut h, CTRL, Key::K);
    escribe(&mut h, "ensenan");
    t(&mut h, Key::Enter);
    assert_eq!(h.state().aj.muestra, crate::ajustes::Muestra::Nombre);
    // Y con el ratón, desde la cabecera.
    con_chat(&mut h, MORA);
    h.state_mut().aj.modo = Modo::Papel;
    let c = h.ctx.clone();
    tema::aplica(&c, Modo::Papel.paleta());
    let p = pos2(1080.0 - 70.0, CABECERA / 2.0);
    for pressed in [true, false] {
        h.event(egui::Event::PointerMoved(p));
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
    captura(&mut h, "menu-chat-papel");
    use egui_kittest::kittest::Queryable;
    h.get_by_label("Silenciar siempre").click();
    hasta(&mut h, "se silencia con el ratón", |v| mudo(v, MORA));
}

/// Abre las opciones del chat en mano, busca una y la pide.
fn opcion(h: &mut Banco, q: &str) {
    tecla(h, CTRL, Key::M);
    escribe(h, q);
    t(h, Key::Enter);
}

#[test]
fn gestionar_un_chat() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    let c = |v: &Ventana, j: &str| v.chats.iter().find(|c| c.jid == j).cloned();
    let bruno = "573000000001@s.whatsapp.net";
    con_chat(&mut h, bruno);
    opcion(&mut h, "fijar");
    hasta(&mut h, "se fija", |v| c(v, bruno).unwrap().fijado);
    // Marcarlo sin leer lo cierra: abierto se leería otra vez.
    opcion(&mut h, "no leido");
    hasta(&mut h, "queda sin leer", |v| v.charla.jid.is_empty() && c(v, bruno).unwrap().marcado);
    h.run_steps(5);
    captura(&mut h, "marcado-tinta");
    tecla(&mut h, CTRL, Key::Num2);
    assert!(h.state().visibles().iter().any(|i| h.state().chats[*i].jid == bruno));
    tecla(&mut h, CTRL, Key::Num1);
    con_chat(&mut h, bruno);
    hasta(&mut h, "se lee al abrirlo", |v| !c(v, bruno).unwrap().marcado);
    opcion(&mut h, "archivar");
    hasta(&mut h, "se archiva", |v| c(v, bruno).unwrap().archivado);
    // Vaciar y eliminar preguntan, y cancelar no hace nada.
    opcion(&mut h, "vaciar");
    captura(&mut h, "vaciar-tinta");
    t(&mut h, Key::Enter);
    h.run_steps(5);
    assert!(h.state().pregunta.is_none() && !h.state().charla.filas.is_empty());
    for (q, quedan) in [("vaciar", true), ("eliminar", false)] {
        opcion(&mut h, q);
        assert!(h.state().pregunta.is_some());
        tecla(&mut h, Modifiers::SHIFT, Key::Tab);
        t(&mut h, Key::Enter);
        hasta(&mut h, q, |v| c(v, bruno).is_some() == quedan && v.charla.filas.is_empty() && v.charla.jid.is_empty() != quedan);
    }
}

#[test]
fn no_se_fijan_mas_de_tres() {
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    for i in 1..4 {
        let j = format!("57300000000{i}@s.whatsapp.net");
        h.state_mut().cambia_chat(j, idkchat_motor::Cambio::Fijado(true));
        h.run_steps(5);
        std::thread::sleep(Duration::from_millis(40));
        h.run_steps(5);
    }
    hasta(&mut h, "hay tres", |v| v.chats.iter().filter(|c| c.fijado).count() == 3);
    assert!(h.state().avisos.iter().any(|a| a.0.contains("solo deja fijar")));
}

#[test]
fn administrar_un_grupo_con_el_teclado() {
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    con_chat(&mut h, GRUPO);
    tecla(&mut h, CTRL, Key::I);
    hasta(&mut h, "llega el grupo", |v| v.grupos.contains_key(GRUPO));
    captura(&mut h, "grupo-papel");
    let gente = |v: &Ventana| v.grupos[GRUPO].gente.clone();
    // Agregar a alguien.
    escribe(&mut h, "agregar");
    t(&mut h, Key::Enter);
    escribe(&mut h, "zoe");
    captura(&mut h, "agregar-papel");
    t(&mut h, Key::Enter);
    hasta(&mut h, "entra Zoe", |v| gente(v).iter().any(|p| p.jid.starts_with("573009999999")));
    // Que Bruno administre: persona, acción, y de vuelta al grupo.
    escribe(&mut h, "bruno");
    t(&mut h, Key::Enter);
    captura(&mut h, "persona-papel");
    t(&mut h, Key::Escape);
    assert_eq!(h.state().comandos.as_ref().unwrap().pagina, super::teclado::Pagina::Grupo(GRUPO.into()), "Esc vuelve un paso");
    escribe(&mut h, "bruno");
    t(&mut h, Key::Enter);
    escribe(&mut h, "administre");
    t(&mut h, Key::Enter);
    hasta(&mut h, "Bruno administra", |v| gente(v).iter().any(|p| p.nombre == "Bruno Salas" && p.admin));
    // A quien lo creó no se le ofrece sacarlo.
    escribe(&mut h, "kenji");
    t(&mut h, Key::Enter);
    let v = h.state();
    assert!(!v.entradas(v.comandos.as_ref().unwrap()).iter().any(|e| e.titulo.starts_with("Sacar")));
    t(&mut h, Key::Escape);
    // El nombre.
    escribe(&mut h, "cambiar el nombre");
    t(&mut h, Key::Enter);
    tecla(&mut h, CTRL, Key::A);
    escribe(&mut h, "Corto final");
    t(&mut h, Key::Enter);
    hasta(&mut h, "cambia de nombre", |v| v.chats.iter().any(|c| c.nombre == "Corto final"));
    escribe(&mut h, "copiar el enlace");
    t(&mut h, Key::Enter);
    hasta(&mut h, "copia el enlace", |v| v.avisos.iter().any(|a| a.0.contains("Enlace copiado")));
    // Salir pregunta; al salir, se puede eliminar.
    escribe(&mut h, "salir");
    t(&mut h, Key::Enter);
    tecla(&mut h, Modifiers::SHIFT, Key::Tab);
    t(&mut h, Key::Enter);
    hasta(&mut h, "sale", |v| v.chats.iter().any(|c| c.jid == GRUPO && c.fuera));
    let v = h.state().entradas_chat(GRUPO);
    assert!(v.iter().any(|e| e.titulo.starts_with("Eliminar")) && !v.iter().any(|e| e.titulo.starts_with("Salir")));
}

#[test]
fn los_grupos_van_por_comunidad() {
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    // Quien administra un grupo y nunca ha escrito no es un chat.
    assert!(!h.state().chats.iter().any(|c| c.nombre == "Administración" || c.nombre == "Vecinos del 14"));
    tecla(&mut h, CTRL, Key::Num3);
    let v = h.state();
    let ver = v.visibles();
    let nombres: Vec<&str> = ver.iter().map(|i| v.chats[*i].nombre.as_str()).collect();
    assert_eq!(nombres, ["Proyecto final 🎬", "Los Panas", "Avisos de Vecinos del 14", "Mascotas del edificio", "Parqueaderos"]);
    assert_eq!(v.titulos(&ver), [(2, "Vecinos del 14".to_owned())]);
    // Con las flechas se recorren en ese orden.
    t(&mut h, Key::Home);
    t(&mut h, Key::End);
    captura(&mut h, "grupos-papel");
    t(&mut h, Key::ArrowUp);
    t(&mut h, Key::Enter);
    hasta(&mut h, "se abre", |v| v.charla.jid == "1200000000000012@g.us" && !v.charla.filas.is_empty());
    captura(&mut h, "comunidad-papel");
}

#[test]
fn quien_puede_que_en_un_grupo() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, GRUPO);
    tecla(&mut h, CTRL, Key::I);
    hasta(&mut h, "llega el grupo", |v| v.grupos.contains_key(GRUPO));
    captura(&mut h, "grupo-tinta");
    let busca = |h: &mut Banco, q: &str| {
        escribe(h, q);
        t(h, Key::Enter);
    };
    // Quienes esperan: uno entra y el otro no.
    busca(&mut h, "quieren entrar");
    captura(&mut h, "grupo-esperan");
    assert!(h.state().solicitudes.is_some() && h.state().comandos.is_none());
    h.get_by_label("Aceptar a Elena").click();
    h.run_steps(2);
    captura_ya(&mut h, "solicitudes-se-va");
    hasta(&mut h, "entra Elena", |v| v.grupos[GRUPO].gente.iter().any(|p| p.nombre == "Elena") && v.grupos[GRUPO].esperan.len() == 1);
    h.get_by_label("Rechazar a Contacto sin número").click();
    hasta(&mut h, "no queda nadie", |v| v.grupos[GRUPO].esperan.is_empty());
    std::thread::sleep(Duration::from_millis(220));
    h.run_steps(3);
    assert!(h.query_by_label("Aceptar a Contacto sin número").is_none());
    captura(&mut h, "solicitudes-nadie");
    t(&mut h, Key::Escape);
    assert!(h.state().solicitudes.is_none() && !h.state().charla.jid.is_empty(), "Esc solo cierra la ventana");
    tecla(&mut h, CTRL, Key::I);
    // Los ajustes se cambian sin salir de ahí.
    busca(&mut h, "quien puede");
    busca(&mut h, "quien escribe");
    hasta(&mut h, "solo administradores", |v| v.grupos[GRUPO].solo_admins);
    assert!(h.state().no_se_escribe().is_none(), "yo administro");
    busca(&mut h, "temporales");
    busca(&mut h, "7 dias");
    hasta(&mut h, "duran 7 días", |v| v.grupos[GRUPO].temporal == 604_800);
    captura(&mut h, "grupo-ajustes");
    t(&mut h, Key::Escape);
    // La descripción, con varios renglones.
    busca(&mut h, "cambiar la descripcion");
    tecla(&mut h, CTRL, Key::A);
    escribe(&mut h, "Entrega el lunes.");
    t(&mut h, Key::Enter);
    escribe(&mut h, "Sin quejas.");
    captura(&mut h, "grupo-descripcion");
    tecla(&mut h, CTRL, Key::Enter);
    hasta(&mut h, "se guarda", |v| v.grupos[GRUPO].descripcion == "Entrega el lunes.\nSin quejas.");
    assert!(h.state().comandos.is_some() && !h.state().comodo.abierto());
}

#[test]
fn donde_no_se_puede_escribir() {
    const AVISOS: &str = "1200000000000011@g.us";
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    con_chat(&mut h, AVISOS);
    h.state_mut().motor.manda(Orden::Grupo { chat: AVISOS.into() });
    hasta(&mut h, "se sabe que es de avisos", |v| v.no_se_escribe().is_some());
    captura(&mut h, "solo-admins-papel");
    // Nada de lo de escribir hace nada, y lo dice.
    escribe(&mut h, "hola");
    tecla(&mut h, CTRL, Key::R);
    tecla(&mut h, CTRL, Key::E);
    let v = h.state();
    assert!(v.texto.is_empty() && v.grabacion.is_none() && v.panel.is_none());
    assert!(v.avisos.iter().any(|a| a.0.contains("Solo quienes administran")));
    // Los mensajes siguen a mano.
    t(&mut h, Key::ArrowUp);
    assert!(h.state().zona == Zona::Mensajes && h.state().charla.elegido.is_some());
    letra(&mut h, Key::R, "r");
    assert!(h.state().cita.is_none());
    // Y al pasar a otro chat se vuelve a escribir.
    con_chat(&mut h, MORA);
    escribe(&mut h, "aquí sí");
    assert_eq!(h.state().texto, "aquí sí");
}

#[test]
fn crear_un_grupo() {
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    tecla(&mut h, CTRL | Modifiers::SHIFT, Key::N);
    for q in ["mora", "kenji", "sara"] {
        escribe(&mut h, q);
        t(&mut h, Key::Enter);
    }
    captura(&mut h, "grupo-nuevo");
    // Elegirla otra vez la quita.
    escribe(&mut h, "sara");
    t(&mut h, Key::Enter);
    t(&mut h, Key::Enter);
    escribe(&mut h, "Paseo del domingo");
    captura(&mut h, "grupo-nuevo-nombre");
    t(&mut h, Key::Enter);
    hasta(&mut h, "se abre el grupo", |v| v.chats.iter().any(|c| c.jid == v.charla.jid && c.nombre == "Paseo del domingo"));
    let j = h.state().charla.jid.clone();
    tecla(&mut h, CTRL, Key::I);
    hasta(&mut h, "están los dos y yo", |v| v.grupos.get(&j).is_some_and(|g| g.gente.len() == 3 && g.soy_admin));
}

#[test]
fn ver_estados_con_el_teclado() {
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    hasta(&mut h, "llegan los estados", |v| !v.estados.is_empty());
    captura(&mut h, "estados-boton");
    tecla(&mut h, CTRL, Key::Num5);
    let gente = |v: &Ventana| v.gente_estados().iter().map(|d| (v.nombre_de(&d.jid), d.nuevos)).collect::<Vec<_>>();
    let g = gente(h.state());
    assert_eq!(g[..3], [("Mora".into(), 3), ("Kenji".into(), 1), ("Profe de cálculo".into(), 0)]);
    assert!(h.state().gente_estados()[3].mio);
    captura(&mut h, "estados-papel");
    // Los de Mora: foto, texto y video.
    t(&mut h, Key::Enter);
    assert!(h.state().mirando.is_some());
    captura(&mut h, "estado-foto");
    t(&mut h, Key::ArrowRight);
    captura(&mut h, "estado-texto");
    t(&mut h, Key::ArrowLeft);
    t(&mut h, Key::ArrowRight);
    t(&mut h, Key::ArrowRight);
    if crate::sonido::hay("ffmpeg") {
        hasta(&mut h, "anda el video", |v| v.mirando.as_ref().is_some_and(|x| x.sonando()));
        captura(&mut h, "estado-video");
        t(&mut h, Key::Space);
        assert!(!h.state().mirando.as_ref().unwrap().sonando());
    }
    // Se acabaron los suyos: sigue Kenji, que no se puede bajar.
    t(&mut h, Key::ArrowRight);
    hasta(&mut h, "dice que falló", |v| v.fallos.keys().any(|k| k.0 == idkchat_motor::ESTADOS));
    captura(&mut h, "estado-fallo");
    // Los atajos de siempre esperan mientras se mira.
    tecla(&mut h, CTRL, Key::K);
    assert!(h.state().comandos.is_none());
    t(&mut h, Key::Escape);
    assert!(h.state().mirando.is_none() && h.state().filtro == Filtro::Estados);
    hasta(&mut h, "quedan vistos", |v| v.gente_estados().iter().all(|d| d.nuevos == 0));
    captura(&mut h, "estados-vistos");
    // Escribirle abre su chat.
    t(&mut h, Key::Home);
    t(&mut h, Key::Enter);
    letra(&mut h, Key::R, "r");
    hasta(&mut h, "se abre su chat", |v| v.charla.jid == MORA && !v.charla.filas.is_empty());
    assert!(h.state().texto.is_empty() && h.state().filtro == Filtro::Todos);
}

#[test]
fn estados_despues_del_ultimo_y_al_bloquear() {
    let mut h = abre([700.0, 560.0], Modo::Tinta);
    hasta(&mut h, "llegan los estados", |v| !v.estados.is_empty());
    tecla(&mut h, CTRL, Key::Num5);
    captura(&mut h, "estados-angosta");
    // El mío, solo: después no sigue nadie.
    t(&mut h, Key::End);
    t(&mut h, Key::Enter);
    captura(&mut h, "estado-mio");
    letra(&mut h, Key::R, "r");
    assert!(h.state().mirando.is_some(), "a mí no me escribo");
    t(&mut h, Key::ArrowRight);
    assert!(h.state().mirando.is_none());
    // Al bloquear se cierra lo que se veía.
    t(&mut h, Key::Home);
    t(&mut h, Key::Enter);
    assert!(h.state().mirando.is_some());
    let ctx = h.ctx.clone();
    h.state_mut().al_cerrar(&ctx);
    assert!(h.state().mirando.is_none());
    // Esc sale de los estados.
    t(&mut h, Key::Escape);
    assert!(h.state().filtro == Filtro::Todos);
    // Uno que su autor borra mientras se mira lo dice y deja seguir.
    tecla(&mut h, CTRL, Key::Num5);
    t(&mut h, Key::Home);
    t(&mut h, Key::Enter);
    h.state_mut().estados.clear();
    h.run_steps(3);
    captura(&mut h, "estado-borrado");
    t(&mut h, Key::Escape);
    assert!(h.state().mirando.is_none());
}

const RAROS: &str = "573000000008@s.whatsapp.net";

fn extra(v: &Ventana, f: impl Fn(&Extra) -> bool) -> Option<&Mensaje> {
    v.charla.filas.iter().map(|x| &x.m).find(|m| f(&m.extra))
}

#[test]
fn botones_listas_y_carruseles_sin_raton() {
    let mut h = abre([1080.0, 860.0], Modo::Tinta);
    con_chat(&mut h, RAROS);
    elige(&mut h, |m| m.texto.contains("#1042"));
    captura(&mut h, "botones-tinta");
    // Enter enseña lo que se puede hacer, empezando por sus botones.
    t(&mut h, Key::Enter);
    let p = h.state().comandos.as_ref().unwrap();
    let v: Vec<String> = h.state().entradas(p).into_iter().map(|e| e.titulo).collect();
    assert_eq!(v[..3], ["Confirmar", "Cambiar la dirección", "Ver el pedido"]);
    assert!(!v.iter().any(|t| t == "Pagar"), "lo que solo hace el teléfono no se ofrece");
    t(&mut h, Key::Enter);
    hasta(&mut h, "contesta", |v| v.charla.filas.iter().any(|f| f.m.mio && f.m.texto == "Confirmar" && f.m.cita.is_some()));

    elige(&mut h, |m| m.texto.contains("te lo llevamos"));
    t(&mut h, Key::Enter);
    t(&mut h, Key::Enter);
    assert!(matches!(h.state().comandos.as_ref().unwrap().pagina, Pagina::Lista { .. }));
    captura(&mut h, "renglones-tinta");
    escribe(&mut h, "manana");
    t(&mut h, Key::Enter);
    hasta(&mut h, "elige la hora", |v| v.charla.filas.iter().any(|f| f.m.mio && f.m.texto == "9 a 10 a. m."));

    elige(&mut h, |m| m.texto.contains("más pedido"));
    let i = h.state().elegido().unwrap();
    for (k, hoja) in [(Key::ArrowRight, 1), (Key::ArrowRight, 2), (Key::ArrowRight, 2), (Key::ArrowLeft, 1)] {
        t(&mut h, k);
        assert_eq!(h.state().charla.filas[i].hoja, hoja);
    }
    captura(&mut h, "carrusel-tinta");
}

#[test]
fn votar_con_el_raton_y_con_teclas() {
    let mut h = abre([1080.0, 860.0], Modo::Papel);
    con_chat(&mut h, RAROS);
    let mios = |v: &Ventana| match &extra(v, |x| matches!(x, Extra::Encuesta(_))).unwrap().extra {
        Extra::Encuesta(e) => (e.mios.clone(), e.votos.len()),
        _ => unreachable!(),
    };
    elige(&mut h, |m| m.texto.contains("#1042"));
    captura(&mut h, "botones-papel");
    elige(&mut h, |m| m.tipo == Tipo::Encuesta);
    t(&mut h, Key::Enter);
    escribe(&mut h, "domingo");
    t(&mut h, Key::Enter);
    hasta(&mut h, "vota", |v| mios(v) == (vec![1], 4));
    let i = h.state().elegido().unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().haz(&ctx, i, Accion::Votar(2));
    hasta(&mut h, "cambia el voto", |v| mios(v) == (vec![2], 4));
    captura(&mut h, "encuesta-papel");
    h.state_mut().haz(&ctx, i, Accion::Votar(2));
    hasta(&mut h, "lo quita", |v| mios(v) == (vec![], 3));
}

#[test]
fn una_sola_vista_pregunta_se_ve_y_desaparece() {
    let mut h = abre([1080.0, 860.0], Modo::Papel);
    con_chat(&mut h, RAROS);
    captura(&mut h, "una-vez-papel");
    let aqui = |m: &Mensaje, t| matches!(m.extra, Extra::UnaVez { que, estado: idkchat_motor::especial::UnaVez::Aqui } if que == t);
    elige(&mut h, |m| aqui(m, Tipo::Imagen));
    t(&mut h, Key::Enter);
    assert!(h.state().pregunta.is_some(), "abrirla no se deshace: se pregunta");
    captura(&mut h, "una-vez-pregunta-papel");
    // El foco está en «Cancelar»: con Mayús+Tab se llega a «Abrir».
    tecla(&mut h, Modifiers::SHIFT, Key::Tab);
    t(&mut h, Key::Enter);
    hasta(&mut h, "se ve", |v| v.visor.is_some());
    let r = h.state().visor.as_ref().unwrap().ruta.clone();
    assert!(r.exists());
    captura(&mut h, "una-vez-abierta-papel");
    // Guardarla o sacarla a otra app no hace nada.
    let n = h.state().avisos.len();
    h.state_mut().visor.as_mut().unwrap().pide = super::extras::Pedido { copiar: true, guardar: true, abrir: true };
    h.run_steps(3);
    assert_eq!(h.state().avisos.len(), n);
    t(&mut h, Key::Escape);
    assert!(h.state().visor.is_none() && !r.exists());
    assert!(!h.state().charla.filas.iter().any(|f| aqui(&f.m, Tipo::Imagen)));
    // Un texto se lee ahí mismo, sin archivo.
    elige(&mut h, |m| aqui(m, Tipo::Texto));
    t(&mut h, Key::Enter);
    tecla(&mut h, Modifiers::SHIFT, Key::Tab);
    t(&mut h, Key::Enter);
    hasta(&mut h, "se lee", |v| v.visor.is_some());
    assert!(h.state().visor.as_ref().unwrap().texto.as_ref().unwrap().contains("regalo"));
    captura(&mut h, "una-vez-texto-papel");
    t(&mut h, Key::Escape);
    assert!(h.state().visor.is_none());
    assert!(!h.state().charla.filas.iter().any(|f| aqui(&f.m, Tipo::Texto)));
}

#[test]
fn un_texto_sale_para_ver_una_sola_vez() {
    let mut h = abre([1080.0, 860.0], Modo::Papel);
    con_chat(&mut h, MORA);
    let una_vez = |v: &Ventana| v.charla.filas.iter().filter(|f| f.m.mio && f.m.tipo == Tipo::UnaVez).count();
    // Con el ① encendido, enviar como siempre.
    h.state_mut().texto = "la clave es 1234".into();
    h.run_steps(3);
    h.get_by_label("Una sola vez").click();
    h.run_steps(3);
    assert!(h.state().una_vez);
    captura(&mut h, "una-vez-boton-papel");
    t(&mut h, Key::Enter);
    hasta(&mut h, "sale", |v| una_vez(v) == 1);
    assert!(!h.state().una_vez, "solo vale para uno");
    assert!(h.state().texto.is_empty());
    assert!(!h.state().charla.filas.iter().any(|f| f.m.texto.contains("1234")), "aquí no queda lo que decía");
    // Con el atajo, y sin perder lo escrito cuando no se puede.
    h.state_mut().texto = "otra".into();
    h.state_mut().adjuntos = vec!["/tmp/a.pdf".into()];
    tecla(&mut h, CTRL | Modifiers::SHIFT, Key::U);
    assert_eq!((h.state().texto.as_str(), una_vez(h.state())), ("otra", 1));
    h.state_mut().adjuntos.clear();
    tecla(&mut h, CTRL | Modifiers::SHIFT, Key::U);
    hasta(&mut h, "sale otra", |v| una_vez(v) == 2);
    // Dos fotos: cada una se abre por su lado, y aquí no quedan.
    let d = h.state().motor.carpeta_envios();
    let fotos = ["a.jpg", "b.jpg"].map(|n| d.join(n));
    for f in &fotos {
        std::fs::write(f, foto_prueba()).unwrap();
    }
    h.state_mut().adjuntos = fotos.to_vec();
    tecla(&mut h, CTRL | Modifiers::SHIFT, Key::U);
    hasta(&mut h, "salen las fotos", |v| una_vez(v) == 4);
    assert!(h.state().adjuntos.is_empty());
    assert_eq!(h.state().charla.filas.iter().filter(|f| f.m.extra == Extra::UnaVez { que: Tipo::Imagen, estado: idkchat_motor::especial::UnaVez::Telefono } && f.m.archivo.is_none() && f.m.mio).count(), 2);
    captura(&mut h, "una-vez-enviado-papel");
    // Encendido no se programa, y no pasa a otro chat.
    h.state_mut().una_vez = true;
    h.state_mut().texto = "luego".into();
    tecla(&mut h, CTRL | Modifiers::SHIFT, Key::P);
    assert!(h.state().comandos.is_none());
    con_chat(&mut h, GRUPO);
    assert!(!h.state().una_vez);
}

#[test]
fn lugares_personas_y_paginas() {
    let mut h = abre([1080.0, 860.0], Modo::Tinta);
    con_chat(&mut h, RAROS);
    elige(&mut h, |m| m.tipo == Tipo::Contacto);
    captura(&mut h, "lugar-persona-tinta");
    elige(&mut h, |m| m.extra == Extra::Html);
    t(&mut h, Key::Enter);
    hasta(&mut h, "abre la página", |v| v.avisos.iter().any(|a| a.0.contains("navegador")));
    elige(&mut h, |m| m.tipo == Tipo::Contacto);
    t(&mut h, Key::Enter);
    t(&mut h, Key::Enter);
    hasta(&mut h, "abre el chat de esa persona", |v| v.charla.jid.starts_with("573000000016"));
}

#[test]
fn las_imagenes_de_meta_se_ven_en_el_chat() {
    let mut h = abre([1080.0, 860.0], Modo::Tinta);
    con_chat(&mut h, RAROS);
    elige(&mut h, |m| m.texto.contains("tu paisaje"));
    let i = h.state().elegido().unwrap();
    hasta(&mut h, "baja sola", |v| v.charla.filas[i].m.extra.hojas()[0].archivo.is_some());
    h.run_steps(8);
    captura(&mut h, "meta-imagen");
    t(&mut h, Key::Enter);
    hasta(&mut h, "se ve en grande", |v| v.visor.is_some());
}

#[test]
fn los_videos_de_meta_se_ven_en_el_chat() {
    if !crate::sonido::hay("ffmpeg") {
        return; // Sin ffmpeg la demostración no trae videos.
    }
    for modo in [Modo::Tinta, Modo::Papel] {
        let mut h = abre([1080.0, 860.0], modo);
        con_chat(&mut h, RAROS);
        elige(&mut h, |m| m.texto.contains("está animado"));
        let i = h.state().elegido().unwrap();
        hasta(&mut h, "baja solo", |v| v.charla.filas[i].m.extra.hojas()[0].archivo.is_some());
        h.run_steps(8);
        captura(&mut h, &format!("meta-video-{}", modo.nombre()));
        let m = h.state().charla.filas[i].m.clone();
        let hay: Vec<String> = crate::burbuja::opciones(&m).into_iter().map(|o| o.0).collect();
        assert!(hay.contains(&"Ver el video".to_owned()) && !hay.iter().any(|t| t.contains("la imagen")), "{hay:?}");
        t(&mut h, Key::Enter);
        hasta(&mut h, "se reproduce", |v| v.visor.as_ref().is_some_and(|v| v.sonando()));
    }
}

#[test]
fn los_rich_se_ven_por_partes() {
    use idkchat_motor::especial::{Extra, Rico};
    for (modo, tam) in [(Modo::Tinta, [1080.0, 860.0]), (Modo::Papel, [1080.0, 860.0]), (Modo::Papel, [420.0, 860.0])] {
        let mut h = abre(tam, modo);
        con_chat(&mut h, RAROS);
        elige(&mut h, |m| matches!(&m.extra, Extra::Rico(Rico { pagina: Some(_), .. })));
        h.run_steps(4);
        captura(&mut h, &format!("rich-{}-{}", modo.nombre(), tam[0]));
    }
    let mut h = abre([1080.0, 860.0], Modo::Tinta);
    con_chat(&mut h, RAROS);
    elige(&mut h, |m| matches!(&m.extra, Extra::Rico(Rico { pagina: Some(_), .. })));
    t(&mut h, Key::Enter);
    hasta(&mut h, "abre la página", |v| v.avisos.iter().any(|a| a.0.contains("navegador")));
    let m = h.state().charla.filas.iter().find(|f| matches!(&f.m.extra, Extra::Rico(Rico { pagina: None, .. }))).unwrap().m.clone();
    let hay: Vec<String> = crate::burbuja::opciones(&m).into_iter().map(|o| o.0).collect();
    assert!(hay.contains(&"Copiar el código".to_owned()) && hay.iter().filter(|t| *t == "Copiar enlace").count() == 2, "{hay:?}");
}

// ── Personalizar ─────────────────────────────────────────────────────────
use crate::aspecto::{Aspecto, Densidad, Globo, MUESTRAS, Paquete, Personaje, Tapiz, Traido};
use egui_kittest::kittest::Queryable;

fn toca(h: &mut Banco, t: &str) {
    h.get_by_label(t).click();
    h.run_steps(4);
}
/// Una foto con luces y sombras, para ver si se lee encima.
fn foto_prueba() -> Vec<u8> {
    let i = image::RgbImage::from_fn(900, 600, |x, y| if (x / 90 + y / 75) % 2 == 0 { image::Rgb([240, (x / 4) as u8, 60]) } else { image::Rgb([20, 60, (y / 3) as u8]) });
    let mut d = std::io::Cursor::new(vec![]);
    i.write_to(&mut d, image::ImageFormat::Png).unwrap();
    crate::imagenes::para_fondo(&d.into_inner()).unwrap()
}

/// Con dónde guardar, un chat abierto y el panel a la vista.
fn personaliza(d: &std::path::Path, m: Modo) -> Banco {
    let mut h = abre([1080.0, 860.0], m);
    let v = h.state_mut();
    (v.aj.carpeta, v.aj.archivo) = (Some(d.into()), Some(d.join("ventana.json")));
    con_chat(&mut h, GRUPO);
    tecla(&mut h, CTRL, Key::Comma);
    assert!(h.state().gusto.is_some());
    h
}
fn guardado(d: &std::path::Path) -> crate::ajustes::Ajustes {
    crate::ajustes::Ajustes::abre(Some(d.join("ventana.json")))
}

#[test]
fn personalizar_a_la_vista_y_guardado() {
    let d = tempfile::tempdir().unwrap();
    let mut h = personaliza(d.path(), Modo::Tinta);
    captura(&mut h, "gusto-tinta");
    // Un tema se pone al tocarlo, como todo lo demás, y se deshace igual.
    toca(&mut h, "Papel");
    assert_eq!((h.state().aj.modo, guardado(d.path()).modo), (Modo::Papel, Modo::Papel));
    toca(&mut h, "Deshacer");
    assert!(h.state().aj.modo == Modo::Tinta && h.state().pal() == Modo::Tinta.paleta());
    toca(&mut h, "Papel");
    // Lo avanzado está plegado. Tinta y Papel no se editan: al mover un color
    // nace uno propio con lo que se veía.
    assert!(h.query_by_label("Resalte").is_none());
    toca(&mut h, "Cambiar los colores");
    h.run_steps(8);
    captura(&mut h, "gusto-colores");
    // El último es el resalte.
    h.get_all_by(|x| x.role() == egui::Role::TextInput && x.value().as_deref() == Some(crate::aspecto::hex(Modo::Papel.paleta().realce).as_str())).last().unwrap().focus();
    h.run_steps(2);
    tecla(&mut h, CTRL, Key::A);
    escribe(&mut h, "#2040C0");
    assert_eq!((h.state().aj.modo, h.state().aj.aspecto.propio.map(|c| c.fondo)), (Modo::Propio, Some(Modo::Papel.paleta().fondo)));
    suelta_foco(&h.ctx);
    toca(&mut h, "Cambiar los colores");
    h.run_steps(8);
    toca(&mut h, "Cianotipo");
    toca(&mut h, "Mensajes");
    captura(&mut h, "gusto-mensajes");
    toca(&mut h, "Compacta");
    toca(&mut h, "Rectos");
    toca(&mut h, "Fondos");
    captura(&mut h, "gusto-fondos");
    toca(&mut h, "Rayas");
    let a = h.state().aj.aspecto.clone();
    assert_eq!((a.propio, a.densidad, a.globo, a.tapiz), (Some(MUESTRAS[4].1), Densidad::Compacta, Globo::Recto, Tapiz::Rayas));
    captura(&mut h, "gusto-propio");
    // Todo quedó en el disco.
    let b = guardado(d.path());
    assert_eq!((b.modo, &b.aspecto), (Modo::Propio, &a));
    // Paso por paso hacia atrás, y otra vez hacia adelante.
    for _ in 0..3 {
        tecla(&mut h, CTRL, Key::Z);
    }
    let x = &h.state().aj.aspecto;
    assert_eq!((x.densidad, x.globo, x.tapiz, x.propio), (Densidad::Normal, Globo::Manga, Tapiz::Puntos, Some(MUESTRAS[4].1)));
    for _ in 0..9 {
        tecla(&mut h, CTRL, Key::Z);
    }
    assert!(h.state().aj.modo == Modo::Tinta && h.state().aj.aspecto == Aspecto::default());
    for _ in 0..9 {
        tecla(&mut h, CTRL | Modifiers::SHIFT, Key::Z);
    }
    assert_eq!((h.state().aj.modo, &h.state().aj.aspecto), (Modo::Propio, &a));
    assert_eq!(guardado(d.path()).aspecto, a);
    t(&mut h, Key::Escape);
    assert!(h.state().gusto.is_none() && !h.state().charla.jid.is_empty(), "Esc cierra el panel, no el chat");
    // Cambiar de tema pasa también por el propio.
    h.state_mut().aj.modo = Modo::Papel;
    let c = h.ctx.clone();
    h.state_mut().pide(&c, Cosa::Tema);
    assert_eq!(h.state().aj.modo, Modo::Propio);
}

#[test]
fn temas_propios_solo_con_teclas() {
    let d = tempfile::tempdir().unwrap();
    let mut h = personaliza(d.path(), Modo::Tinta);
    // El foco empieza en la búsqueda, que encuentra por el nombre de un tema.
    escribe(&mut h, "riso");
    captura(&mut h, "gusto-busqueda");
    let hasta_foco = |h: &mut Banco, n: &str| {
        for _ in 0..60 {
            t(h, Key::Tab);
            if h.query_by_label(n).is_some_and(|x| x.is_focused()) {
                return;
            }
        }
        panic!("no se llega a «{n}» con Tab");
    };
    hasta_foco(&mut h, "Riso");
    t(&mut h, Key::Enter);
    assert_eq!((h.state().aj.modo, h.state().aj.aspecto.propio), (Modo::Propio, Some(MUESTRAS[5].1)));
    // Guardarlo con nombre, cambiarlo y volver a guardarlo.
    toca(&mut h, "Tema");
    toca(&mut h, "Cambiar los colores");
    h.run_steps(8);
    let pinta = |h: &mut Banco, de: &str, a: &str| {
        h.get_by(|x| x.role() == egui::Role::TextInput && x.value().as_deref() == Some(de)).focus();
        h.run_steps(2);
        tecla(h, CTRL, Key::A);
        escribe(h, a);
        h.run_steps(3);
    };
    let nombra = |h: &mut Banco, pista: &str, n: &str| {
        h.get_by(|x| x.placeholder().as_deref() == Some(pista)).focus();
        h.run_steps(2);
        escribe(h, n);
        t(h, Key::Enter);
        h.run_steps(3);
    };
    // Sin cambios no hay nada que guardar. De uno de fábrica sale uno propio,
    // que ya trae un nombre sugerido.
    assert!(h.query_by_label("Guardar").is_none());
    pinta(&mut h, "#C4203A", "#208040");
    assert!(h.query_by_label("Sin guardar").is_none() && h.query_by_label("Guardar como otro").is_none());
    captura(&mut h, "gusto-de-fabrica");
    toca(&mut h, "Descartar");
    assert!(h.state().aj.aspecto.propio == Some(MUESTRAS[5].1) && h.query_by_label("Guardar").is_none());
    pinta(&mut h, "#C4203A", "#208040");
    toca(&mut h, "Guardar");
    assert_eq!(h.state().aj.temas.actual.as_deref(), Some("Riso 2"));
    // Uno nuevo nace con lo que se ve, y ya es de la persona.
    toca(&mut h, "Riso");
    toca(&mut h, "Nuevo");
    h.run_steps(8);
    assert_eq!((h.state().aj.temas.actual.as_deref(), h.state().aj.aspecto.propio), (Some("Mi tema"), Some(MUESTRAS[5].1)));
    captura(&mut h, "gusto-nuevo");
    h.get_by_label("Renombrar o borrar tu tema").focus();
    h.run_steps(8);
    t(&mut h, Key::Enter);
    h.run_steps(8);
    nombra(&mut h, "Mi tema", "Mío");
    assert_eq!(h.state().aj.temas.busca("Mío"), Some(MUESTRAS[5].1));
    pinta(&mut h, "#C4203A", "#2040C0");
    assert_eq!(h.state().aj.aspecto.propio.map(|c| c.realce), Some(Color32::from_rgb(0x20, 0x40, 0xC0)));
    assert_eq!(h.state().aj.temas.busca("Mío"), Some(MUESTRAS[5].1), "el guardado no cambia solo");
    captura(&mut h, "gusto-mios");
    toca(&mut h, "Guardar");
    assert_eq!(h.state().aj.temas.busca("Mío"), h.state().aj.aspecto.propio);
    // O aparte: el de antes se queda como estaba, y ninguno se pisa.
    pinta(&mut h, "#2040C0", "#208040");
    toca(&mut h, "Guardar como otro");
    captura(&mut h, "gusto-otro");
    escribe(&mut h, "Mío");
    toca(&mut h, "Guardar");
    assert_eq!(h.state().aj.temas.actual.as_deref(), Some("Mío"));
    assert_eq!(h.state().aj.temas.busca("Mío").map(|c| c.realce), Some(Color32::from_rgb(0x20, 0x40, 0xC0)));
    h.get_by(|x| x.role() == egui::Role::TextInput && x.value().as_deref() == Some("Mío")).focus();
    h.run_steps(2);
    tecla(&mut h, CTRL, Key::A);
    escribe(&mut h, "Otro");
    t(&mut h, Key::Enter);
    h.run_steps(3);
    assert_eq!((h.state().aj.temas.lista.len(), h.state().aj.temas.actual.as_deref()), (3, Some("Otro")));
    assert_eq!(h.state().aj.temas.busca("Mío").map(|c| c.realce), Some(Color32::from_rgb(0x20, 0x40, 0xC0)));
    assert!(h.query_by_label("Guardar").is_none());
    // Borrar no pregunta porque se deshace.
    h.get_by_label("Borrar «Otro»").focus();
    h.run_steps(3);
    captura(&mut h, "gusto-borrar");
    t(&mut h, Key::Enter);
    assert_eq!(h.state().aj.temas.lista.len(), 2);
    tecla(&mut h, CTRL, Key::Z);
    assert_eq!(h.state().aj.temas.lista.len(), 3);
    // Elegir otro y volver al suyo.
    toca(&mut h, "Tinta");
    toca(&mut h, "Mío");
    let a = guardado(d.path());
    assert_eq!((a.modo, a.temas.actual.as_deref(), a.temas.lista.len()), (Modo::Propio, Some("Mío"), 3));
    // Una búsqueda sin nada lo dice.
    tecla(&mut h, CTRL, Key::Comma);
    tecla(&mut h, CTRL, Key::Comma);
    escribe(&mut h, "zzz");
    h.get_by_label("Nada con ese nombre");
}

#[test]
fn cada_chat_con_su_fondo() {
    let d = tempfile::tempdir().unwrap();
    let mut h = personaliza(d.path(), Modo::Papel);
    let c = h.ctx.clone();
    toca(&mut h, "Fondos");
    toca(&mut h, "Solo Proyecto final 🎬");
    toca(&mut h, "Rayas");
    hasta(&mut h, "queda en la base", |v| v.chats.iter().any(|c| c.jid == GRUPO && c.fondo.as_deref().is_some_and(|f| f.starts_with("rayas"))));
    assert_eq!((h.state().fondo_ya().tapiz, h.state().aj.aspecto.tapiz), (Tapiz::Rayas, Tapiz::Puntos));
    // Una foto solo para él.
    h.state_mut().recibe_traido(&c, Traido::Foto(Ok(foto_prueba())));
    h.run_steps(4);
    let foto = h.state().fondo_ya().foto;
    assert!(d.path().join(&foto).is_file() && h.state().aj.aspecto.tapiz == Tapiz::Puntos);
    captura(&mut h, "gusto-fondo-chat");
    // Sus colores, puestos.
    let v = crate::aspecto::de_imagen(&foto_prueba()).unwrap();
    h.state_mut().recibe_traido(&c, Traido::Colores(Ok(v.clone())));
    h.run_steps(4);
    assert!(h.state().pal() == v[0].paleta() && h.state().aj.modo == Modo::Propio);
    captura(&mut h, "gusto-sacados");
    toca(&mut h, "Deshacer");
    t(&mut h, Key::Escape);
    assert!(h.state().gusto.is_none() && h.state().pal() == Modo::Papel.paleta());
    assert!(d.path().join(&foto).is_file(), "la usa un chat: no se borra");
    // Otro chat sigue con el de todos, y al volver está el suyo.
    con_chat(&mut h, MORA);
    assert_eq!(h.state().fondo_ya().tapiz, Tapiz::Puntos);
    con_chat(&mut h, GRUPO);
    assert_eq!(h.state().fondo_ya().foto, foto);
    // Desde la paleta se va directo a elegir, y de ahí a los ajustes. «Como los
    // demás» lo quita y se deshace.
    h.state_mut().pide(&c, Cosa::FondoChat);
    h.run_steps(4);
    assert!(h.state().gusto.is_none() && h.state().galeria.is_some());
    toca(&mut h, "Ajustar");
    assert!(h.state().gusto.as_ref().is_some_and(|g| g.solo_chat) && h.state().galeria.is_none());
    toca(&mut h, "Como los demás");
    assert_eq!(h.state().fondo_ya().tapiz, Tapiz::Puntos);
    tecla(&mut h, CTRL, Key::Z);
    // La lista de antes puede llegar todavía después de deshacer.
    hasta(&mut h, "vuelve la foto", |v| v.fondo_ya().foto == foto);
    tecla(&mut h, CTRL | Modifiers::SHIFT, Key::Z);
    // Al cerrar, la foto que ya nadie usa se va.
    t(&mut h, Key::Escape);
    assert!(h.state().gusto.is_none() && !d.path().join(&foto).exists());
}

#[test]
fn foto_de_fondo_letra_y_tamanos() {
    let d = tempfile::tempdir().unwrap();
    let mut h = abre([1080.0, 860.0], Modo::Papel);
    h.state_mut().aj.carpeta = Some(d.path().into());
    con_chat(&mut h, MORA);
    let c = h.ctx.clone();
    h.state_mut().abre_gusto();
    h.state_mut().recibe_traido(&c, Traido::Foto(Ok(foto_prueba())));
    let letra = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("recursos/Shippori-ExtraBold.ttf");
    h.state_mut().recibe_traido(&c, Traido::Letra(crate::aspecto::Letra::abre(&letra)));
    h.run_steps(4);
    assert_eq!(h.state().aj.aspecto.letra.as_deref(), Some("Shippori-ExtraBold"));
    let foto = d.path().join(&h.state().aj.aspecto.foto);
    assert!(foto.is_file() && d.path().join("letra.ttf").exists());
    toca(&mut h, "Mensajes");
    captura(&mut h, "gusto-foto-letra");
    // Un archivo que no sirve no cambia nada y lo dice.
    h.state_mut().recibe_traido(&c, Traido::Foto(Err("no es una imagen".into())));
    assert_eq!(h.state().aj.aspecto.tapiz, Tapiz::Foto);
    // Agrandar todo, con su atajo y a la medida siguiente.
    let antes = h.ctx.content_rect().width();
    h.state_mut().cierra_gusto();
    h.state_mut().aj.aspecto = Aspecto { tam: 20.0, globo: Globo::Redondo, densidad: Densidad::Amplia, ..h.state().aj.aspecto.clone() };
    tecla(&mut h, CTRL, Key::Plus);
    assert_eq!(h.state().aj.aspecto.zoom, 110);
    assert!((antes / h.ctx.content_rect().width() - 1.1).abs() < 0.01);
    captura(&mut h, "gusto-grande");
    tecla(&mut h, CTRL, Key::Num0);
    assert_eq!(h.state().aj.aspecto.zoom, 100);
    // Dejarlo como venía pregunta, y borra las copias.
    h.state_mut().abre_gusto();
    h.run_steps(3);
    toca(&mut h, "Más");
    toca(&mut h, "Dejar todo como venía");
    captura(&mut h, "gusto-fabrica");
    t(&mut h, Key::Escape);
    assert!(h.state().gusto.is_some() && h.state().aj.aspecto.tam == 20.0, "Esc solo cancela la pregunta");
    toca(&mut h, "Dejar todo como venía");
    toca(&mut h, "Dejar como venía");
    assert_eq!(h.state().aj.aspecto, Aspecto::default());
    assert!(!d.path().join("letra.ttf").exists());
    // Hasta eso se deshace, con la letra y la foto.
    tecla(&mut h, CTRL, Key::Z);
    assert_eq!((h.state().aj.aspecto.tam, h.state().aj.aspecto.letra.as_deref()), (20.0, Some("Shippori-ExtraBold")));
    assert!(foto.is_file() && d.path().join("letra.ttf").exists());
    tecla(&mut h, CTRL | Modifiers::SHIFT, Key::Z);
    t(&mut h, Key::Escape);
    assert!(!foto.exists() && !d.path().join("letra.ttf").exists(), "al cerrar no quedan copias");
}

#[test]
fn idk_se_cambia_por_un_gif() {
    if !crate::sonido::hay("ffmpeg") {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let mut h = personaliza(d.path(), Modo::Tinta);
    let c = h.ctx.clone();
    let dice = |h: &Banco, q: &str| h.output().shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text().contains(q)));
    assert!(!dice(&h, "Elige un chat"));
    // Con un chat abierto, la bienvenida se enseña mientras se cambia.
    toca(&mut h, "Bienvenida");
    assert!(dice(&h, "Elige un chat") && !h.state().charla.jid.is_empty());
    captura(&mut h, "personaje-idk");
    let gif = crate::imagenes::pruebas::gif(6);
    h.state_mut().recibe_traido(&c, Traido::Figura(Ok(gif.clone())));
    hasta(&mut h, "se ve el GIF", |v| v.adornos.len() == 1 && v.adornos.values().all(|a| a.se_ve()));
    let a = guardado(d.path()).aspecto;
    let figura = d.path().join(&a.figura);
    assert!(a.personaje == Personaje::Propio && figura.is_file() && a.figura.ends_with(".gif"));
    captura(&mut h, "personaje-gif");
    // El saludo se ve mientras se escribe, y es un solo paso.
    h.get_by(|x| x.placeholder() == Some("Elige un chat")).focus();
    h.run_steps(2);
    for l in ["¿Con ", "quién ", "hoy?"] {
        escribe(&mut h, l);
    }
    assert!(dice(&h, "¿Con quién hoy?"));
    toca(&mut h, "Fondos");
    assert_eq!(guardado(d.path()).aspecto.saludo[0], "¿Con quién hoy?");
    assert!(h.state().adornos.is_empty(), "sin verse, no gasta");
    // El mismo GIF detrás de los mensajes y de la bienvenida.
    h.state_mut().recibe_traido(&c, Traido::Foto(Ok(gif)));
    hasta(&mut h, "se mueve detrás del chat", |v| v.adornos.len() == 1 && v.adornos.values().all(|a| a.se_ve()));
    captura(&mut h, "gif-fondo-chat");
    for _ in 0..3 {
        h.state_mut().deshace(&c, false);
    }
    h.run_steps(3);
    assert_eq!(h.state().aj.aspecto, Aspecto::default());
    for _ in 0..3 {
        h.state_mut().deshace(&c, true);
    }
    t(&mut h, Key::Escape);
    h.state_mut().cierra_chat();
    hasta(&mut h, "la bienvenida con todo", |v| v.adornos.len() == 1 && v.adornos.values().all(|a| a.se_ve()));
    captura(&mut h, "bienvenida-propia");
    assert!(figura.is_file(), "la usan el fondo y el personaje");
    // Con otra ventana delante se queda quieto, y al volver sigue.
    let delante = |h: &mut Banco, si: bool| {
        let i = h.input_mut();
        i.focused = si;
        i.viewports.values_mut().for_each(|v| v.focused = Some(si));
        h.run_steps(2);
    };
    let va = |v: &Ventana| v.adornos.values().next().and_then(|a| a.va());
    hasta(&mut h, "avanza", |v| va(v).is_some_and(|t| t > 0.2));
    delante(&mut h, false);
    assert!(!h.state().foco);
    let antes = va(h.state());
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(40));
        h.step();
    }
    assert_eq!(va(h.state()), antes);
    delante(&mut h, true);
    hasta(&mut h, "sigue", |v| va(v) > antes);
    // Bloqueada no se ve nada suyo, tampoco el GIF.
    h.state_mut().cerrojo.pon("1234", Default::default(), Momento::ya()).unwrap();
    h.state_mut().cerrojo.cierra();
    h.run_steps(4);
    assert!(h.state().cerrada() && h.state().adornos.is_empty() && !dice(&h, "hoy?"));
}

/// Como quien abre el programa de verdad, con dónde guardar.
fn primera_vez(d: &std::path::Path, tam: [f32; 2], modo: Modo) -> Banco {
    let archivo = d.join("ventana.json");
    let mut h = tema::banco().with_size(tam).with_step_dt(0.05).build_eframe(move |cc| {
        let mut aj = crate::ajustes::Ajustes::abre(Some(archivo));
        (aj.modo, aj.avisar) = (modo, false);
        Ventana::nueva(cc, Memoria::nueva(Motor::demo(), aj), Default::default())
    });
    hasta(&mut h, "llegan los chats", |v| !v.chats.is_empty());
    h
}

#[test]
fn una_version_nueva_se_ofrece_sin_insistir() {
    use super::novedades::{Llega, Que};
    use crate::actualiza::Version;
    let d = tempfile::tempdir().unwrap();
    let mut h = personaliza(d.path(), Modo::Tinta);
    t(&mut h, Key::Escape);
    let c = h.ctx.clone();
    let nueva = Version::lee("9.8.7").unwrap();
    let franja = |h: &Banco| h.query_by_label("Salió IDKChat 9.8.7").is_some();
    // Lo que falla sin que nadie lo pidiera no molesta, y se intenta luego.
    h.state_mut().recibe_novedad(&c, Llega::Mirada(Err("sin internet".into())));
    h.run_steps(3);
    assert!(h.state().novedades.que == Que::Nada && !h.state().tapado());
    let falta = ahora() - h.state().aj.nuevas.mirado;
    assert!((crate::actualiza::CADA - crate::actualiza::OTRA_VEZ..crate::actualiza::CADA).contains(&falta));
    // Esta misma no es una novedad.
    h.state_mut().recibe_novedad(&c, Llega::Mirada(Ok(Version::propia())));
    h.run_steps(3);
    assert!(h.state().version_nueva().is_none());
    h.state_mut().pide(&c, Cosa::Actualizar);
    h.run_steps(3);
    assert!(h.state().novedades.que == Que::Buscando && h.query_by_label("Buscando…").is_some());
    h.state_mut().recibe_novedad(&c, Llega::Mirada(Ok(Version::propia())));
    h.run_steps(3);
    assert!(h.query_by_label("Estás al día").is_some());
    captura(&mut h, "version-al-dia");
    // Pedido a mano, el fallo sí se dice.
    t(&mut h, Key::Escape);
    h.state_mut().pide(&c, Cosa::Actualizar);
    h.state_mut().recibe_novedad(&c, Llega::Mirada(Err("sin internet".into())));
    h.run_steps(3);
    assert!(h.query_by_label("sin internet").is_some());
    t(&mut h, Key::Escape);
    assert!(!h.state().novedades.abierta);
    // Una de verdad: una franja en la lista, y nada encima de la ventana.
    h.state_mut().recibe_novedad(&c, Llega::Mirada(Ok(nueva)));
    h.run_steps(3);
    assert!(franja(&h) && !h.state().tapado() && guardado(d.path()).nuevas.hay == Some(nueva));
    captura(&mut h, "version-franja");
    toca(&mut h, "Salió IDKChat 9.8.7");
    assert!(h.get_by_label("Abrir la página").is_focused(), "aunque se abrió con el ratón");
    // Este programa no lo puso el instalador: no se ofrece cambiarlo.
    assert!(h.query_by_label("Abrir la página").is_some() && h.query_by_label("Actualizar").is_none());
    captura(&mut h, "version-pagina");
    toca(&mut h, "Omitir esta");
    assert!(!franja(&h) && !h.state().novedades.abierta && guardado(d.path()).nuevas.omite == Some(nueva));
    // La siguiente sí se ofrece.
    h.state_mut().recibe_novedad(&c, Llega::Mirada(Ok(Version::lee("9.9.0").unwrap())));
    h.run_steps(3);
    assert!(h.query_by_label("Salió IDKChat 9.9.0").is_some());
    // Mientras se instala se puede seguir en lo suyo; al acabar no se cierra sola.
    h.state_mut().novedades.que = Que::Poniendo(nueva);
    h.state_mut().novedades.abierta = true;
    h.run_steps(3);
    captura(&mut h, "version-poniendo");
    t(&mut h, Key::Escape);
    h.state_mut().recibe_novedad(&c, Llega::Puesta(nueva, Ok(())));
    h.run_steps(3);
    assert!(!h.state().reabrir && h.query_by_label("IDKChat 9.8.7 está lista").is_some());
    captura(&mut h, "version-lista");
    toca(&mut h, "IDKChat 9.8.7 está lista");
    assert!(h.state().reabrir && h.state().salir);
    // Con el recuadro abierto, sí; y si falla, lo dice y sigue todo igual.
    (h.state_mut().reabrir, h.state_mut().salir) = (false, false);
    h.state_mut().recibe_novedad(&c, Llega::Puesta(nueva, Err("La descarga llegó dañada: no se instaló nada.".into())));
    h.run_steps(3);
    assert!(!h.state().salir && h.query_by_label("Probar otra vez").is_some());
    captura(&mut h, "version-fallo");
    h.state_mut().recibe_novedad(&c, Llega::Puesta(nueva, Ok(())));
    assert!(h.state().reabrir && h.state().salir);
}

#[test]
fn el_tutorial_sale_una_vez_y_se_repite_desde_la_paleta() {
    let d = tempfile::tempdir().unwrap();
    let mut h = primera_vez(d.path(), [1080.0, 720.0], Modo::Tinta);
    assert_eq!(h.state().tutorial, Some(0));
    // Lo que se escribe no se cuela a lo de abajo, ni hacer clic.
    escribe(&mut h, "hola");
    let pos = egui::pos2(150.0, 180.0);
    h.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
    assert!(h.state().buscar.is_empty() && h.state().charla.jid.is_empty() && h.state().tutorial == Some(0));
    t(&mut h, Key::Enter);
    assert_eq!(h.state().tutorial, Some(1), "aunque el botón perdió el foco");
    t(&mut h, Key::ArrowLeft);
    // Enter lo recorre entero; las flechas van y vienen.
    for i in 0..super::tutorial::PASOS {
        assert_eq!(h.state().tutorial, Some(i));
        captura(&mut h, &format!("tutorial-{i}"));
        t(&mut h, Key::ArrowRight);
        if i + 1 < super::tutorial::PASOS {
            t(&mut h, Key::ArrowLeft);
            assert_eq!(h.state().tutorial, Some(i));
            t(&mut h, Key::Enter);
        }
    }
    assert!(h.state().tutorial.is_none() && guardado(d.path()).tutorial);
    // Las teclas vuelven a ser de la ventana.
    tecla(&mut h, CTRL, Key::K);
    assert!(h.state().comandos.is_some());
    escribe(&mut h, "tutorial");
    t(&mut h, Key::Enter);
    assert!(h.state().tutorial == Some(0) && h.state().comandos.is_none());
    // El tema se cambia ahí mismo.
    for _ in 0..super::tutorial::TEMA {
        t(&mut h, Key::ArrowRight);
    }
    toca(&mut h, "Papel");
    assert!(h.state().aj.modo == Modo::Papel && h.state().tutorial == Some(super::tutorial::TEMA));
    captura(&mut h, "tutorial-papel");
    t(&mut h, Key::Escape);
    assert!(h.state().tutorial.is_none());
    drop(h);
    let h = primera_vez(d.path(), [1080.0, 720.0], Modo::Tinta);
    assert!(h.state().tutorial.is_none(), "ya lo vio");
}

#[test]
fn el_tutorial_en_una_ventana_angosta_y_saltado() {
    let d = tempfile::tempdir().unwrap();
    let mut h = primera_vez(d.path(), [420.0, 480.0], Modo::Papel);
    for i in 0..super::tutorial::PASOS - 1 {
        captura(&mut h, &format!("tutorial-angosta-{i}"));
        for b in ["Saltar", if i == 0 { "Empezar" } else { "Siguiente" }] {
            let r = h.get_by_label(b).rect();
            assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(420.0, 480.0)).contains_rect(r), "{b} a la vista en el paso {i}: {r:?}");
        }
        toca(&mut h, if i == 0 { "Empezar" } else { "Siguiente" });
    }
    t(&mut h, Key::ArrowLeft);
    toca(&mut h, "Saltar");
    assert!(h.state().tutorial.is_none() && guardado(d.path()).tutorial);
}

#[test]
fn la_imagen_de_la_lista_se_guarda_chica() {
    use crate::imagenes::{Clase, clase, entera};
    let d = tempfile::tempdir().unwrap();
    let r = |n: &str| d.path().join(n);
    // Una vertical de 4K: 640 de ancho y todo su alto, para elegir qué se ve.
    let mut v = std::io::Cursor::new(vec![]);
    image::RgbImage::from_fn(2160, 3840, |x, y| image::Rgb([(x / 9) as u8, (y / 16) as u8, 90])).write_to(&mut v, image::ImageFormat::Png).unwrap();
    std::fs::write(r("alta.png"), v.into_inner()).unwrap();
    let x = crate::aspecto::lee_franja(&r("alta.png")).unwrap();
    assert_eq!(entera(&x).unwrap().dimensions(), (640, 1137));
    assert!(x.len() < 150_000, "{}", x.len());
    std::fs::write(r("nada.png"), b"nada").unwrap();
    assert!(crate::aspecto::lee_franja(&r("nada.png")).is_err());
    if !crate::sonido::hay("ffmpeg") {
        return;
    }
    for (n, tipo) in [("largo.mp4", Clase::Video("mp4")), ("largo.gif", Clase::Gif)] {
        let bien = std::process::Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", "testsrc2=s=960x541:r=25:d=13"]).arg(r(n)).status().unwrap();
        assert!(bien.success());
        let x = crate::aspecto::lee_franja(&r(n)).unwrap();
        assert!(clase(&x) == tipo && x.len() * 3 < std::fs::metadata(r(n)).unwrap().len() as usize, "{n}: {}", x.len());
        // Diez segundos, sin perder cuadros.
        std::fs::write(r("chico"), &x).unwrap();
        let v = crate::sonido::bucle(&r("chico"), 256, crate::imagenes::FRANJA, 0.5).unwrap();
        assert!((98..=100).contains(&v.len()) && v.cuadro(0).width() == 256 && v.cuadro(0) != v.cuadro(50), "{n}: {}", v.len());
        // De fondo o de personaje, lo mismo a su medida; y se repite.
        for (figura, lado) in [(false, 960), (true, 640)] {
            let x = crate::aspecto::lee_foto(&r(n), figura).unwrap();
            assert_eq!(matches!(clase(&x), Clase::Gif), figura && tipo == Clase::Gif, "{n}");
            std::fs::write(r("corto"), &x).unwrap();
            let o = std::process::Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-stream_loop", "1", "-i"]).arg(r("corto")).args(["-f", "framecrc", "-"]).output().unwrap();
            let t = String::from_utf8_lossy(&o.stdout).into_owned();
            let k = t.lines().filter(|l| !l.starts_with('#')).count();
            assert!((396..=402).contains(&k) && t.contains(&format!("dimensions 0: {lado}x")), "{n} {figura}: {k}");
        }
    }
    // Un GIF corto y chico se queda como está.
    let g = crate::imagenes::pruebas::gif(6);
    assert_eq!(crate::imagenes::mide_gif(&g), Some((600, 240)));
    std::fs::write(r("ya.gif"), &g).unwrap();
    assert_eq!(crate::aspecto::lee_foto(&r("ya.gif"), true).unwrap(), g);
    // Lo transparente sigue siéndolo en la lista.
    let v = crate::sonido::bucle(&r("ya.gif"), 256, crate::imagenes::FRANJA, 0.0).unwrap();
    assert_eq!((v.len(), v.cuadro(0).pixels()[0].a()), (6, 0));
}

#[test]
fn cada_chat_con_su_imagen_en_la_lista() {
    if !crate::sonido::hay("ffmpeg") {
        return;
    }
    for modo in [Modo::Tinta, Modo::Papel] {
        let d = tempfile::tempdir().unwrap();
        let mut h = personaliza(d.path(), modo);
        let c = h.ctx.clone();
        let bruno = "573000000001@s.whatsapp.net";
        let de = |v: &Ventana, j: &str| crate::aspecto::DelChat::lee(v.chats.iter().find(|c| c.jid == j).and_then(|c| c.fondo.as_deref()));
        // El grupo abierto ya tiene su propio fondo: uno no pisa al otro.
        toca(&mut h, "Fondos");
        toca(&mut h, "Solo Proyecto final 🎬");
        toca(&mut h, "Rayas");
        let rayas = de(h.state(), GRUPO).fondo;
        assert!(rayas.is_some());
        t(&mut h, Key::Escape);
        // A otro, desde su menú y sin abrirlo.
        let haz = h.state().entradas_chat(bruno).into_iter().find(|e| e.titulo == "Imagen en la lista").expect("está en el menú").haz;
        h.state_mut().haz_entrada(&c, haz);
        h.run_steps(4);
        // Va directo a elegir: sin panel, y sin abrir ese chat.
        assert!(h.state().gusto.is_none() && h.state().galeria.is_some() && h.state().charla.jid == GRUPO);
        assert!(h.query_by_label("Quitar la imagen").is_none(), "todavía no tiene");
        t(&mut h, Key::Escape);
        h.state_mut().abre_franja(bruno.into());
        h.run_steps(4);
        let gif = crate::imagenes::pruebas::gif(6);
        h.state_mut().recibe_traido(&c, Traido::Franja(bruno.into(), Ok(gif)));
        hasta(&mut h, "queda en la base", |v| de(v, bruno).franja.is_some());
        let f = de(h.state(), bruno).franja.unwrap();
        assert!(f.foto.ends_with(".gif") && d.path().join(&f.foto).is_file() && de(h.state(), bruno).fondo.is_none());
        hasta(&mut h, "se mueve", |v| v.imagenes.franjas().contains(&6));
        assert!(h.state().adornos.is_empty(), "sin un proceso por cada una");
        captura(&mut h, &format!("lista-gif-{modo:?}"));
        h.get_all_by_label("+").last().unwrap().click();
        h.run_steps(4);
        hasta(&mut h, "se corre", |v| de(v, bruno).franja.is_some_and(|f| f.alto == 60));
        // Y al abierto, con una foto.
        h.state_mut().abre_franja(GRUPO.into());
        h.state_mut().recibe_traido(&c, Traido::Franja(GRUPO.into(), Ok(foto_prueba())));
        hasta(&mut h, "las dos", |v| de(v, GRUPO).franja.is_some() && v.imagenes.franjas().contains(&1));
        assert_eq!(de(h.state(), GRUPO).fondo, rayas);
        // Lo más difícil de leer: blanco en el oscuro, negro en el claro.
        let liso = image::DynamicImage::from(image::RgbImage::from_pixel(600, 300, image::Rgb([if modo == Modo::Tinta { 255 } else { 0 }; 3])));
        let mut png = std::io::Cursor::new(vec![]);
        liso.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let otros: Vec<String> = h.state().chats.iter().filter(|c| c.jid != bruno && c.jid != GRUPO && !c.archivado).map(|c| c.jid.clone()).take(2).collect();
        h.state_mut().recibe_traido(&c, Traido::Franja(otros[0].clone(), Ok(crate::imagenes::para_fondo(png.get_ref()).unwrap())));
        h.state_mut().recibe_traido(&c, Traido::Franja(otros[1].clone(), Ok(foto_prueba())));
        hasta(&mut h, "todas", |v| v.imagenes.franjas().len() >= 4);
        captura(&mut h, &format!("lista-varias-{modo:?}"));
        // Quitarla no toca el fondo, y se puede deshacer.
        toca(&mut h, "Quitar la imagen");
        assert!(de(h.state(), GRUPO) == crate::aspecto::DelChat { fondo: rayas.clone(), franja: None });
        h.state_mut().deshace(&c, false);
        hasta(&mut h, "vuelve", |v| de(v, GRUPO).franja.is_some());
        // Cerrar el panel no borra lo que un chat usa.
        t(&mut h, Key::Escape);
        assert!(h.state().gusto.is_none() && d.path().join(&f.foto).is_file());
    }
}

#[test]
fn del_menu_del_chat_a_la_imagen_puesta() {
    let d = tempfile::tempdir().unwrap();
    let fondos = d.path().join("fondos");
    std::fs::create_dir(&fondos).unwrap();
    std::fs::write(fondos.join("Cielo.jpg"), foto_prueba()).unwrap();
    let mut h = personaliza(d.path(), Modo::Papel);
    t(&mut h, Key::Escape);
    h.state_mut().aj.fondos.carpeta = Some(fondos.clone());
    let c = h.ctx.clone();
    let bruno = "573000000001@s.whatsapp.net";
    let de = |v: &Ventana| crate::aspecto::DelChat::lee(v.chats.iter().find(|c| c.jid == bruno).and_then(|c| c.fondo.as_deref()));
    let menu = |h: &mut Banco, que: &str| {
        let haz = h.state().entradas_chat(bruno).into_iter().find(|e| e.titulo == que).expect("está en el menú").haz;
        h.state_mut().haz_entrada(&c, haz);
        hasta(h, "la carpeta", |v| v.galeria.is_some());
        for _ in 0..200 {
            if h.query_by_label("Cielo").is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
            h.run_steps(1);
        }
        panic!("no salen las fotos de la carpeta");
    };
    // Un toque y queda, sin panel ni confirmar. Las dos no se pisan.
    menu(&mut h, "Imagen en la lista");
    captura(&mut h, "directo-lista");
    toca(&mut h, "Cielo");
    hasta(&mut h, "en la lista", |v| de(v).franja.is_some() && v.galeria.is_none());
    menu(&mut h, "Fondo del chat");
    toca(&mut h, "Cielo");
    hasta(&mut h, "de fondo", |v| de(v).fondo.is_some() && v.galeria.is_none());
    let x = de(h.state());
    assert!(x.franja.is_some() && h.state().gusto.is_none() && h.state().charla.jid == GRUPO);
    let (franja, fondo) = (d.path().join(x.franja.unwrap().foto), d.path().join(x.fondo.unwrap().foto));
    assert!(franja.is_file() && fondo.is_file());
    // Quitar una borra solo su copia; la de la carpeta ni se toca.
    menu(&mut h, "Imagen en la lista");
    captura(&mut h, "directo-puesta");
    toca(&mut h, "Quitar la imagen");
    hasta(&mut h, "sin ella", |v| de(v).franja.is_none() && v.galeria.is_none());
    assert!(!franja.exists() && fondo.is_file() && fondos.join("Cielo.jpg").is_file() && de(h.state()).fondo.is_some());
    // Ajustar el de otro chat lo abre, para verlo mientras tanto.
    menu(&mut h, "Fondo del chat");
    toca(&mut h, "Ajustar");
    h.run_steps(4);
    assert!(h.state().charla.jid == bruno && h.state().gusto.as_ref().is_some_and(|g| g.solo_chat));
    captura(&mut h, "directo-ajustar");
}

#[test]
fn la_bienvenida_puede_no_decir_nada() {
    let d = tempfile::tempdir().unwrap();
    let mut h = personaliza(d.path(), Modo::Tinta);
    let c = h.ctx.clone();
    let dice = |h: &Banco, q: &str| h.output().shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text().contains(q)));
    h.state_mut().recibe_traido(&c, Traido::Foto(Ok(foto_prueba())));
    h.state_mut().aj.aspecto.saludo[0] = "Hola, Mora".into();
    toca(&mut h, "Bienvenida");
    assert!(dice(&h, "Hola, Mora") && dice(&h, "IDK no te va"));
    captura(&mut h, "saludo-con");
    toca(&mut h, "Sin texto");
    assert!(!dice(&h, "Hola, Mora") && !dice(&h, "IDK no te va"));
    assert!(!guardado(d.path()).aspecto.con_saludo);
    captura(&mut h, "saludo-sin");
    toca(&mut h, "Nadie");
    captura(&mut h, "saludo-sin-nadie");
    toca(&mut h, "Deshacer");
    toca(&mut h, "Deshacer");
    assert!(dice(&h, "Hola, Mora"), "lo escrito sigue ahí");
    toca(&mut h, "Sin texto");
    toca(&mut h, "Con texto");
    assert!(dice(&h, "Hola, Mora") && guardado(d.path()).aspecto.con_saludo);
}

#[test]
fn nadie_en_la_bienvenida_y_ventana_baja() {
    let mut h = abre([760.0, 430.0], Modo::Papel);
    h.state_mut().aj.aspecto.figura_tam = 150;
    h.state_mut().aj.aspecto.saludo = ["Un título bastante largo que no cabe en una sola línea".into(), String::new()];
    captura(&mut h, "bienvenida-baja");
    h.state_mut().aj.aspecto.personaje = Personaje::Nadie;
    h.run_steps(3);
    captura(&mut h, "bienvenida-nadie");
}

#[test]
fn la_musica_se_pone_y_se_calla_sola() {
    let d = tempfile::tempdir().unwrap();
    let mut h = personaliza(d.path(), Modo::Papel);
    let c = h.ctx.clone();
    // Sin canción, el atajo lleva a elegirla.
    h.state_mut().pide(&c, Cosa::Musica);
    h.run_steps(4);
    h.get_by_label("Elegir una canción");
    captura(&mut h, "musica-sin");
    h.state_mut().recibe_traido(&c, Traido::Cancion("/música/Mi canción favorita.mp3".into()));
    h.run_steps(4);
    captura(&mut h, "musica-con");
    let m = guardado(d.path()).musica;
    assert!(m.si && m.volumen == 40 && h.state().toca_musica());
    toca(&mut h, "Solo con la ventana delante");
    let v = h.state_mut();
    v.foco = false;
    assert!(!v.toca_musica());
    v.aj.musica.delante = false;
    assert!(v.toca_musica());
    v.foco = true;
    // El aspecto que se lleva a otro equipo no dice qué se oye ni dónde está.
    assert!(!v.paquete().escribe().contains("favorita"));
    toca(&mut h, "Pausar");
    assert!(!h.state().toca_musica() && !guardado(d.path()).musica.si);
    h.state_mut().pide(&c, Cosa::Musica);
    assert!(h.state().toca_musica());
    h.state_mut().cerrojo.pon("1234", Default::default(), Momento::ya()).unwrap();
    h.state_mut().cerrojo.cierra();
    assert!(!h.state().toca_musica(), "bloqueada, en silencio");
    // Quitarla no la borra del equipo, solo la olvida.
    h.state_mut().aj.musica.ruta = None;
    assert!(!h.state().toca_musica());
}

#[test]
fn llevar_el_aspecto_a_otro_equipo() {
    let (d, e) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut h = abre([1080.0, 860.0], Modo::Tinta);
    let c = h.ctx.clone();
    let v = h.state_mut();
    v.aj.carpeta = Some(d.path().into());
    v.recibe_traido(&c, Traido::Foto(Ok(foto_prueba())));
    (v.aj.modo, v.aj.aspecto.propio, v.aj.aspecto.letra) = (Modo::Propio, Some(MUESTRAS[3].1), Some("Lora".into()));
    v.aj.atajos.pon(Cosa::Tema, crate::atajos::Combo::lee("Ctrl+T").unwrap()).unwrap();
    let archivo = v.paquete().escribe();
    assert!(!archivo.contains(d.path().to_str().unwrap()), "no lleva rutas del equipo");
    // El otro equipo.
    let mut h = abre([1080.0, 860.0], Modo::Papel);
    h.state_mut().aj.carpeta = Some(e.path().into());
    con_chat(&mut h, MORA);
    let c = h.ctx.clone();
    h.state_mut().recibe_traido(&c, Traido::Paquete(Paquete::lee(archivo.as_bytes()).map(Box::new)));
    h.run_steps(4);
    captura(&mut h, "gusto-importar");
    // El foco está en «Cancelar»: un Enter de más no cambia nada.
    t(&mut h, Key::Enter);
    assert!(h.state().aj.modo == Modo::Papel && h.state().gusto.as_ref().unwrap().trae.is_none());
    h.state_mut().recibe_traido(&c, Traido::Paquete(Paquete::lee(archivo.as_bytes()).map(Box::new)));
    h.run_steps(4);
    toca(&mut h, "Usarlo");
    let a = &h.state().aj;
    assert_eq!((a.modo, a.aspecto.propio, a.aspecto.tapiz), (Modo::Propio, Some(MUESTRAS[3].1), Tapiz::Foto));
    assert_eq!(a.aspecto.letra, None, "la letra no viaja");
    assert_eq!(a.atajos.visto(Cosa::Tema), "Ctrl+T");
    assert!(e.path().join(&a.aspecto.foto).is_file());
    captura(&mut h, "gusto-importado");
}

#[test]
fn personalizar_en_ventana_angosta() {
    let mut h = abre([480.0, 640.0], Modo::Papel);
    con_chat(&mut h, MORA);
    h.state_mut().aj.aspecto.zoom = 130;
    let c = h.ctx.clone();
    h.state_mut().viste(&c);
    tecla(&mut h, CTRL, Key::Comma);
    captura(&mut h, "gusto-angosta");
    t(&mut h, Key::Escape);
    captura(&mut h, "angosta-grande");
}

#[test]
fn respuestas_rapidas_se_ven_antes_de_enviar() {
    let d = tempfile::tempdir().unwrap();
    let mut h = personaliza(d.path(), Modo::Tinta);
    t(&mut h, Key::Escape);
    con_chat(&mut h, MORA);
    // Sin ninguna guardada, la barra es una barra.
    let ctx = h.ctx.clone();
    h.state_mut().pide(&ctx, Cosa::Respuestas);
    h.run_steps(3);
    t(&mut h, Key::Enter);
    captura(&mut h, "rapida-nueva");
    tecla(&mut h, CTRL, Key::Enter);
    assert!(h.state().comodo.respuesta.is_some(), "vacía no se guarda");
    for (k, x) in [("/Gracias", "¡Mil gracias! 🙌\nQuedo atento."), ("grupo", "Nos vemos en el grupo")] {
        if h.state().comodo.respuesta.is_none() {
            h.state_mut().haz_comodo(&ctx, super::teclado::Haz::Respuesta(None));
            h.run_steps(3);
        }
        escribe(&mut h, k);
        t(&mut h, Key::Enter);
        escribe(&mut h, x);
        tecla(&mut h, CTRL, Key::Enter);
        assert!(h.state().comodo.respuesta.is_none());
    }
    assert_eq!(guardado(d.path()).respuestas, h.state().aj.respuestas);
    assert_eq!(h.state().aj.respuestas.len(), 2);
    let n = h.state().charla.filas.len();
    h.state_mut().enfocar = true;
    h.run_steps(3);
    escribe(&mut h, "Hola. /g");
    captura(&mut h, "rapida-lista");
    escribe(&mut h, "ra");
    t(&mut h, Key::Enter);
    assert_eq!(h.state().texto, "Hola. ¡Mil gracias! 🙌\nQuedo atento.", "se cambia y se ve");
    assert_eq!(h.state().charla.filas.len(), n, "todavía no se envía");
    captura(&mut h, "rapida-puesta");
    t(&mut h, Key::Enter);
    hasta(&mut h, "el segundo Enter la envía", |v| v.texto.is_empty() && v.charla.filas.iter().any(|f| f.m.texto.starts_with("Hola. ¡Mil")));
    // Una que no existe se envía tal cual.
    escribe(&mut h, "/nada");
    t(&mut h, Key::Enter);
    hasta(&mut h, "sale tal cual", |v| v.charla.filas.iter().any(|f| f.m.texto == "/nada"));
    // Corregirla y borrarla.
    h.state_mut().haz_comodo(&ctx, super::teclado::Haz::Respuesta(Some("grupo".into())));
    h.run_steps(3);
    toca(&mut h, "Borrar");
    assert_eq!(guardado(d.path()).respuestas.len(), 1);
}

#[test]
fn destacar_y_volver_al_mensaje() {
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    con_chat(&mut h, GRUPO);
    elige(&mut h, |m| !m.texto.is_empty() && !m.mio);
    let id = h.state().charla.elegido.clone().unwrap();
    letra(&mut h, Key::D, "d");
    hasta(&mut h, "se marca", |v| v.charla.filas.iter().any(|f| f.m.id == id && f.m.destacado));
    captura(&mut h, "destacado");
    con_chat(&mut h, MORA);
    tecla(&mut h, CTRL | Modifiers::SHIFT, Key::S);
    hasta(&mut h, "llega la lista", |v| v.comodo.destacados.len() == 1);
    captura(&mut h, "destacados");
    t(&mut h, Key::Enter);
    hasta(&mut h, "se abre en ese mensaje", |v| v.charla.jid == GRUPO && v.charla.filas.iter().any(|f| f.m.id == id));
    // Quitarlo vacía la lista.
    h.state_mut().motor.manda(Orden::Destacar { chat: GRUPO.into(), id: id.clone(), si: false });
    tecla(&mut h, CTRL | Modifiers::SHIFT, Key::S);
    hasta(&mut h, "queda vacía", |v| v.comodo.destacados.is_empty());
    captura(&mut h, "destacados-vacia");
}

#[test]
fn programar_cambiar_y_cancelar() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, MORA);
    let programa = |h: &mut Banco, t_: &str, cuando: &str| {
        h.state_mut().enfocar = true;
        h.run_steps(3);
        escribe(h, t_);
        tecla(h, CTRL | Modifiers::SHIFT, Key::P);
        assert!(h.state().comandos.is_some());
        if !cuando.is_empty() {
            escribe(h, cuando);
        }
    };
    // Sin texto no hay qué programar.
    tecla(&mut h, CTRL | Modifiers::SHIFT, Key::P);
    assert!(h.state().comandos.is_none());
    programa(&mut h, "Feliz cumpleaños", "");
    captura(&mut h, "programar");
    escribe(&mut h, "cuando sea");
    t(&mut h, Key::Enter);
    captura(&mut h, "programar-mal");
    assert!(h.state().comodo.programados.is_empty() && h.state().texto == "Feliz cumpleaños");
    tecla(&mut h, CTRL, Key::A);
    escribe(&mut h, "mañana 8:30");
    captura(&mut h, "programar-bien");
    t(&mut h, Key::Enter);
    hasta(&mut h, "queda en la lista", |v| v.comodo.programados.len() == 1);
    assert!(h.state().texto.is_empty() && h.state().comandos.is_none());
    let antes = h.state().comodo.programados[0].clone();
    assert!(!h.state().charla.filas.iter().any(|f| f.m.texto == "Feliz cumpleaños"));
    // Cambiarle la hora.
    let ctx = h.ctx.clone();
    h.state_mut().pide(&ctx, Cosa::Programados);
    h.run_steps(3);
    captura(&mut h, "programados");
    t(&mut h, Key::Enter);
    captura(&mut h, "programado");
    t(&mut h, Key::Enter);
    escribe(&mut h, "en 3 dias");
    t(&mut h, Key::Enter);
    hasta(&mut h, "cambia", |v| v.comodo.programados.first().is_some_and(|p| p.hora > antes.hora));
    // Volver a escribirlo no pierde lo que hubiera en el cuadro.
    h.state_mut().texto = "Oye".into();
    h.state_mut().haz_comodo(&ctx, super::teclado::Haz::Retoma(antes.n));
    hasta(&mut h, "se quita", |v| v.comodo.programados.is_empty());
    assert_eq!(h.state().texto, "Oye\nFeliz cumpleaños");
    // Enviar ya.
    h.state_mut().texto.clear();
    programa(&mut h, "Sale ya", "en 2 horas");
    t(&mut h, Key::Enter);
    hasta(&mut h, "queda", |v| v.comodo.programados.len() == 1);
    let n = h.state().comodo.programados[0].n;
    h.state_mut().haz_comodo(&ctx, super::teclado::Haz::Programado(n, idkchat_motor::ConProgramado::EnviaYa));
    hasta(&mut h, "sale una vez", |v| v.comodo.programados.is_empty() && v.charla.filas.iter().filter(|f| f.m.texto == "Sale ya").count() == 1);
}

#[test]
fn a_un_programado_atrasado_se_le_pregunta() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, MORA);
    let programa = |h: &mut Banco, texto: &str, hace: i64| h.state_mut().motor.manda(Orden::Programar { chat: MORA.into(), texto: texto.into(), cita: None, menciones: vec![], hora: ahora() - hace });
    // Por poco, sale; por más de diez minutos, pregunta.
    programa(&mut h, "Por poco", 60);
    hasta(&mut h, "sale", |v| v.charla.filas.iter().any(|f| f.m.texto == "Por poco"));
    // Con una foto abierta espera, y Esc sigue siendo de la foto.
    elige(&mut h, |m| m.tipo == Tipo::Imagen && m.archivo.is_some());
    t(&mut h, Key::Enter);
    assert!(h.state().visor.is_some());
    programa(&mut h, "Buenos días", 3 * 3600);
    hasta(&mut h, "llega", |v| v.comodo.programados.len() == 1);
    assert!(h.state().atrasado().is_none());
    t(&mut h, Key::Escape);
    assert!(h.state().visor.is_none());
    hasta(&mut h, "pregunta", |v| v.atrasado().is_some());
    captura(&mut h, "atrasado");
    // Un Enter de más no lo manda ni lo borra.
    t(&mut h, Key::Enter);
    assert!(h.state().atrasado().is_none() && h.state().comodo.programados.len() == 1);
    // Otro, y esta vez no se envía.
    programa(&mut h, "Buenas tardes", 7200);
    hasta(&mut h, "pregunta por el otro", |v| v.atrasado().is_some_and(|p| p.texto == "Buenas tardes"));
    toca(&mut h, "No enviarlo");
    hasta(&mut h, "se quita", |v| v.comodo.programados.len() == 1);
    programa(&mut h, "Buenas noches", 7200);
    hasta(&mut h, "pregunta", |v| v.atrasado().is_some());
    toca(&mut h, "Enviar ahora");
    hasta(&mut h, "sale", |v| v.charla.filas.iter().any(|f| f.m.texto == "Buenas noches"));
    assert!(!h.state().charla.filas.iter().any(|f| matches!(f.m.texto.as_str(), "Buenos días" | "Buenas tardes")));
    // Con la ventana atrás se avisa, y bloqueada no dice para quién.
    let p = idkchat_motor::Programado { n: 99, chat: MORA.into(), texto: "secreto".into(), ..Default::default() };
    let v = h.state_mut();
    v.aj.avisar = true;
    for oculto in [false, true] {
        v.avisador.oculto = oculto;
        v.avisador.atrasado(&v.aj, &v.nombre_de(&p.chat));
    }
    let a = v.avisador.notifica.anotado.lock().unwrap().iter().map(|x| format!("{x:?}")).collect::<Vec<_>>();
    assert_eq!(a.len(), 2, "{a:?}");
    assert!(!a.iter().any(|x| x.contains("secreto")) && a[0].contains("para Mora") && !a[1].contains("Mora"), "{a:?}");
}

#[cfg(unix)]
#[test]
fn una_nota_de_voz_a_texto() {
    let d = tempfile::tempdir().unwrap();
    let mut h = personaliza(d.path(), Modo::Tinta);
    t(&mut h, Key::Escape);
    con_chat(&mut h, MORA);
    let es = |m: &Mensaje| m.tipo == Tipo::Voz && m.archivo.is_some();
    if !h.state().charla.filas.iter().any(|f| es(&f.m)) {
        return; // Sin ffmpeg la demostración no trae notas.
    }
    elige(&mut h, es);
    let id = h.state().charla.elegido.clone().unwrap();
    // Sin elegir programa ni modelo, lleva a donde se eligen.
    letra(&mut h, Key::T, "t");
    assert!(h.state().comandos.is_some() && h.state().comodo.dictado.is_none());
    captura(&mut h, "dictado-pagina");
    let (p, m) = crate::dictado::pruebas::de_mentira(d.path(), "echo ' Nos vemos a las ocho en la entrada del parque, la que queda al lado de la panadería. Lleva el balón.'");
    h.state_mut().recibe_dictado(p.clone(), true);
    assert!(h.state().aj.modelo.is_none(), "eso no es un modelo");
    h.state_mut().recibe_dictado(p, false);
    h.state_mut().recibe_dictado(m, true);
    assert!(guardado(d.path()).modelo.is_some() && guardado(d.path()).whisper.is_some());
    h.state_mut().comandos = None;
    h.run_steps(2);
    elige(&mut h, es);
    letra(&mut h, Key::T, "t");
    assert!(h.state().comodo.dictado.is_some());
    hasta(&mut h, "queda escrito", |v| v.charla.filas.iter().any(|f| f.m.id == id && f.m.transcrito.starts_with("Nos vemos")));
    captura(&mut h, "dictado");
    // Pedirlo otra vez mientras trabaja lo cancela.
    crate::dictado::pruebas::de_mentira(d.path(), "exec sleep 60");
    for si in [true, false] {
        elige(&mut h, es);
        letra(&mut h, Key::T, "t");
        assert_eq!(h.state().comodo.dictado.is_some(), si);
    }
    // Bloquear también.
    elige(&mut h, es);
    letra(&mut h, Key::T, "t");
    h.state_mut().cierra_comodo();
    assert!(h.state().comodo.dictado.is_none());
}

#[test]
fn las_tarjetas_se_ven_nitidas_y_en_grande() {
    let mut h = abre([1080.0, 860.0], Modo::Tinta);
    con_chat(&mut h, RAROS);
    elige(&mut h, |m| m.texto.contains("más pedido"));
    let i = h.state().elegido().unwrap();
    let foto = |v: &Ventana, n: usize| match &v.charla.filas[i].m.extra {
        Extra::Botones(b) => b.hojas[n].archivo.clone(),
        _ => None,
    };
    hasta(&mut h, "llegan la primera y la que sigue", |v| foto(v, 0).is_some() && foto(v, 1).is_some());
    assert!(foto(h.state(), 2).is_none(), "la que no se ha visto no se baja");
    let a = foto(h.state(), 0).unwrap();
    captura(&mut h, "carrusel-nitido");
    t(&mut h, Key::ArrowRight);
    hasta(&mut h, "llega la tercera", |v| foto(v, 2).is_some());
    t(&mut h, Key::Enter);
    escribe(&mut h, "bandeja ver la foto");
    t(&mut h, Key::Enter);
    assert_eq!(h.state().visor.as_ref().map(|v| v.ruta.clone()), Some(a));
}

#[test]
fn copiar_imagenes_desde_el_chat_y_el_visor() {
    let mut h = abre([1080.0, 860.0], Modo::Tinta);
    let copiada = |h: &mut Banco, que: &str| {
        hasta(h, que, |v| v.avisos.iter().any(|a| a.0 == "Imagen copiada"));
        h.state_mut().avisos.clear();
    };
    con_chat(&mut h, GRUPO);
    elige(&mut h, |m| m.tipo == Tipo::Imagen && m.archivo.is_some() && !m.texto.is_empty());
    h.event(egui::Event::Copy);
    copiada(&mut h, "Ctrl+C con la foto elegida, aunque tenga texto");
    t(&mut h, Key::Enter);
    hasta(&mut h, "se ve en grande", |v| v.visor.is_some());
    h.event(egui::Event::Copy);
    copiada(&mut h, "Ctrl+C en el visor");
    letra(&mut h, Key::C, "c");
    copiada(&mut h, "C en el visor");
    // Clic derecho: el menú, y Esc lo cierra sin cerrar la foto.
    let c = egui::pos2(540.0, 430.0);
    let clic = |h: &mut Banco, c: egui::Pos2, button: egui::PointerButton| {
        h.event(egui::Event::PointerMoved(c));
        h.run_steps(2);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: c, button, pressed, modifiers: Modifiers::NONE });
            h.run_steps(2);
        }
    };
    clic(&mut h, c, egui::PointerButton::Secondary);
    captura(&mut h, "visor-menu");
    t(&mut h, Key::Escape);
    assert!(h.state().visor.is_some());
    clic(&mut h, c, egui::PointerButton::Secondary);
    clic(&mut h, c + egui::vec2(30.0, 16.0), egui::PointerButton::Primary);
    copiada(&mut h, "«Copiar imagen» del menú");
    t(&mut h, Key::Escape);
    assert!(h.state().visor.is_none());
    // Un sticker también, aunque sea WebP.
    con_chat(&mut h, RAROS);
    elige(&mut h, |m| m.tipo == Tipo::Sticker && !m.mio);
    captura(&mut h, "sticker-cita");
    letra(&mut h, Key::C, "c");
    copiada(&mut h, "un sticker");
}

#[test]
fn recibos_invitaciones_y_vistas_de_enlaces() {
    for (modo, n) in [(Modo::Tinta, "tinta"), (Modo::Papel, "papel")] {
        let mut h = abre([1080.0, 860.0], modo);
        con_chat(&mut h, RAROS);
        elige(&mut h, |m| m.tipo == Tipo::Sticker && m.mio);
        captura(&mut h, &format!("cita-{n}"));
        for (k, que) in ["Solicitud de pago", "Comprobante", "Producto", "Invitación a un grupo", "menú nuevo", "bot de la tienda"].into_iter().enumerate() {
            elige(&mut h, |m| m.texto.contains(que));
            captura(&mut h, &format!("recibo-{n}-{k}"));
        }
        if n == "papel" {
            continue;
        }
        // En un texto, lo primero sigue siendo responder.
        t(&mut h, Key::Enter);
        let titulos = |h: &Banco| h.state().entradas(h.state().comandos.as_ref().unwrap()).into_iter().map(|e| e.titulo).collect::<Vec<_>>();
        let v = titulos(&h);
        assert!(v[0] == "Responder" && v.iter().any(|t| t == "Abrir (promo.ejemplo.com)"), "{v:?}");
        t(&mut h, Key::Escape);
        // A un grupo se entra después de preguntar.
        elige(&mut h, |m| m.texto.contains("Invitación a un grupo"));
        t(&mut h, Key::Enter);
        assert_eq!(titulos(&h)[0], "Entrar al grupo");
        t(&mut h, Key::Enter);
        assert!(h.state().pregunta.is_some());
        captura(&mut h, "entrar-tinta");
        tecla(&mut h, Modifiers::SHIFT, Key::Tab);
        t(&mut h, Key::Enter);
        hasta(&mut h, "se abre el grupo", |v| v.charla.jid == "1200000000000014@g.us");
    }
}

/// Un video corto pero que pesa más de lo que se puede enviar.
fn pesado(d: &std::path::Path, n: &str) -> Option<PathBuf> {
    let r = d.join(n);
    let args = ["-v", "quiet", "-nostdin", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=3", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"];
    std::process::Command::new("ffmpeg").args(args).arg(&r).status().is_ok_and(|s| s.success()).then_some(())?;
    // Relleno sin escribir de verdad: en disco no ocupa.
    std::fs::OpenOptions::new().write(true).open(&r).unwrap().set_len(idkchat_motor::TOPE_ARCHIVO + 1).unwrap();
    Some(r)
}

#[test]
fn lo_que_pesa_demasiado_se_comprime() {
    let d = tempfile::tempdir().unwrap();
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, MORA);
    // Un .zip no se puede achicar, pero tampoco se pierde lo escrito.
    let zip = d.path().join("todo.zip");
    std::fs::File::create(&zip).unwrap().set_len(idkchat_motor::TOPE_ARCHIVO + 1).unwrap();
    h.state_mut().adjunta(vec![zip]);
    escribe(&mut h, "mira");
    captura(&mut h, "pesado-zip");
    t(&mut h, Key::Enter);
    assert!(h.state().adjuntos.len() == 1 && h.state().texto == "mira");
    t(&mut h, Key::Escape);

    let Some(a) = pesado(d.path(), "clase.mp4") else { return };
    let b = pesado(d.path(), "fiesta.mp4").unwrap();
    h.state_mut().adjunta(vec![a.clone()]);
    h.run_steps(2);
    captura(&mut h, "pesado-uno");
    t(&mut h, Key::Enter);
    assert_eq!(h.state().adjuntos, [a.clone()], "no se envía así");
    toca(&mut h, "Comprimir a 64 MB");
    hasta(&mut h, "se comprime", |v| v.comprimiendo.is_empty());
    let liviano = h.state().adjuntos[0].clone();
    assert!(liviano != a && a.exists() && std::fs::metadata(&liviano).unwrap().len() < idkchat_motor::TOPE_ARCHIVO);
    captura(&mut h, "pesado-listo");
    // Quitarlo borra el comprimido, nunca el original.
    h.state_mut().adjuntos.clear();
    h.run_steps(2);
    assert!(!liviano.exists() && a.exists());

    // Varios, con el teclado; el que se quita deja de comprimirse.
    h.state_mut().adjunta(vec![a.clone(), b.clone()]);
    h.run_steps(2);
    captura(&mut h, "pesado-varios");
    tecla(&mut h, CTRL | Modifiers::SHIFT, Key::O);
    h.state_mut().adjuntos.retain(|r| *r != b);
    hasta(&mut h, "queda uno", |v| v.comprimiendo.is_empty());
    let liviano = h.state().adjuntos[0].clone();
    assert!(h.state().adjuntos.len() == 1 && liviano != a);
    t(&mut h, Key::Enter);
    hasta(&mut h, "se envía", |v| v.adjuntos.is_empty() && v.charla.filas.iter().any(|f| f.m.texto == "mira"));
    h.run_steps(2);
    assert!(liviano.exists(), "enviado, es del mensaje");
}

/// Contesta esa imagen a quien pregunte, en este equipo.
fn sitio_de_mentira() -> String {
    use std::io::{Read, Write};
    let oye = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let a = format!("http://{}", oye.local_addr().unwrap());
    let d = foto_prueba();
    std::thread::spawn(move || {
        for s in oye.incoming().flatten() {
            let mut s = s;
            let _ = s.read(&mut [0; 4096]);
            let _ = s.write_all(&[format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", d.len()).as_bytes(), &d].concat());
        }
    });
    a
}

#[test]
fn la_galeria_de_una_carpeta() {
    let d = tempfile::tempdir().unwrap();
    let mias = d.path().join("Mis fondos");
    std::fs::create_dir(&mias).unwrap();
    for i in 0..40 {
        std::fs::write(mias.join(format!("Playa {i}.jpg")), foto_prueba()).unwrap();
    }
    std::fs::write(mias.join("Lluvia.gif"), crate::imagenes::pruebas::gif(6)).unwrap();
    std::fs::write(mias.join("Dañada.png"), b"nada").unwrap();
    std::fs::write(mias.join("cuentas.txt"), b"nada").unwrap();
    for modo in [Modo::Tinta, Modo::Papel] {
        let mut h = personaliza(d.path(), modo);
        let c = h.ctx.clone();
        toca(&mut h, "Fondos");
        // El primero es el de los mensajes; el otro, el de la lista.
        h.get_all_by_label("Elegir de tu equipo").next().unwrap().click();
        h.run_steps(4);
        hasta(&mut h, "sin carpeta todavía", |v| v.galeria.is_some());
        h.run_steps(4);
        captura(&mut h, &format!("galeria-vacia-{modo:?}"));
        // La que se elige se recuerda.
        h.state_mut().recibe_traido(&c, Traido::Carpeta(mias.clone()));
        assert_eq!(guardado(d.path()).fondos.carpeta.as_ref(), Some(&mias));
        for _ in 0..200 {
            std::thread::sleep(Duration::from_millis(10));
            h.step();
            if h.query_by_label("Dañada").is_some() {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(500));
        h.run_steps(4);
        captura(&mut h, &format!("galeria-carpeta-{modo:?}"));
        assert!(h.query_by_label("cuentas").is_none());
        // Por nombre, sin importar tildes, y por si se mueven.
        escribe(&mut h, "danada");
        h.run_steps(3);
        assert!(h.query_by_label("Dañada").is_some() && h.query_by_label("Lluvia").is_none());
        // Lo que no se puede leer lo dice, y la galería sigue ahí.
        toca(&mut h, "Dañada");
        toca(&mut h, "Usar");
        hasta(&mut h, "se sabe que no", |v| v.trayendo.is_none());
        h.run_steps(3);
        assert!(h.state().galeria.is_some() && h.state().aj.aspecto.tapiz == Tapiz::Puntos);
        captura(&mut h, &format!("galeria-danada-{modo:?}"));
        h.get_by(|x| x.role() == egui::Role::TextInput && x.value().as_deref() == Some("danada")).focus();
        h.run_steps(2);
        tecla(&mut h, CTRL, Key::A);
        t(&mut h, Key::Backspace);
        // Tocarlo dos veces es ponerlo, y la galería se cierra sola.
        toca(&mut h, "Fotos");
        assert!(h.query_by_label("Lluvia").is_none());
        let una = (0..40).map(|i| format!("Playa {i}")).filter_map(|n| Some((h.query_by_label(&n)?.rect().top() as i32, n))).min().unwrap().1;
        toca(&mut h, &una);
        captura(&mut h, &format!("galeria-elegida-{modo:?}"));
        // Su nombre también sale abajo.
        h.get_all_by_label(&una).next().unwrap().click();
        hasta(&mut h, "queda puesta", |v| v.galeria.is_none());
        let a = guardado(d.path()).aspecto;
        assert!(a.tapiz == Tapiz::Foto && d.path().join(&a.foto).is_file() && h.state().gusto.is_some());
        assert!(mias.join(format!("{una}.jpg")).is_file(), "la suya no se mueve");
        // Esc cierra la galería y no el panel.
        h.get_all_by_label("Buscar en internet").next().unwrap().click();
        h.run_steps(4);
        assert!(h.state().galeria.as_ref().is_some_and(|g| g.internet && g.buscando), "directo a internet");
        t(&mut h, Key::Escape);
        assert!(h.state().galeria.is_none() && h.state().gusto.is_some());
        // Bloquear se lleva también la galería.
        h.state_mut().pide(&c, Cosa::Galeria);
        h.run_steps(2);
        assert!(h.state().galeria.is_some());
        h.state_mut().cierra_gusto();
        assert!(h.state().galeria.is_none());
        let _ = std::fs::remove_file(d.path().join("ventana.json"));
    }
}

#[test]
fn la_galeria_de_internet() {
    use super::galeria::Llega;
    use crate::nebula::{Hallado, Sitio};
    let d = tempfile::tempdir().unwrap();
    let sitio = sitio_de_mentira();
    let uno = |i: usize| Hallado {
        sitio: Sitio::Wallhaven,
        id: format!("whx{i}"),
        titulo: format!("bosque {i}"),
        autor: String::new(),
        medida: (2560, 1440),
        mini: format!("{sitio}/{i}.jpg"),
        url: format!("{sitio}/{i}.jpg"),
        pagina: "https://wallhaven.cc/w/x".into(),
        se_mueve: false,
    };
    for (k, tam) in [[1080.0, 860.0], [560.0, 640.0]].into_iter().enumerate() {
        let mut h = abre(tam, if k == 0 { Modo::Tinta } else { Modo::Papel });
        h.state_mut().aj.carpeta = Some(d.path().into());
        h.state_mut().aj.fondos.carpeta = Some(d.path().join("fondos"));
        let c = h.ctx.clone();
        h.state_mut().pide(&c, Cosa::Galeria);
        h.run_steps(4);
        assert!(!h.state().galeria.as_ref().unwrap().buscando, "sin pedirlo no se sale a internet");
        toca(&mut h, "En internet");
        assert!(h.state().galeria.as_ref().unwrap().buscando);
        // Lo de una búsqueda anterior ya no cuenta.
        let turno = h.state().galeria.as_ref().unwrap().turno;
        h.state_mut().recibe_fondos(&c, Llega::Hallados(turno - 1, Ok((vec![uno(99)], false))));
        h.run_steps(2);
        assert!(h.query_by_label("bosque 99").is_none());
        h.state_mut().recibe_fondos(&c, Llega::Hallados(turno, Ok(((0..24).map(uno).collect(), true))));
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(15));
            h.step();
        }
        captura(&mut h, &format!("galeria-internet-{k}"));
        toca(&mut h, "bosque 1");
        toca(&mut h, "Usar");
        h.run_steps(2);
        captura(&mut h, &format!("galeria-bajando-{k}"));
        assert!(h.query_by_label("Bajando… 0 %").is_some());
        // Un fallo se dice y deja probar otra vez.
        h.state_mut().recibe_fondos(&c, Llega::Bajado(uno(1), true, Err("la descarga se cortó".into())));
        h.run_steps(2);
        assert!(h.query_by_label_contains("la descarga se cortó").is_some());
        // Bajado de verdad, de este mismo equipo: queda en la carpeta y puesto.
        let r = crate::nebula::baja(&uno(1), &d.path().join("fondos"), &Default::default(), || {}).unwrap();
        h.state_mut().recibe_fondos(&c, Llega::Bajado(uno(1), true, Ok(r.clone())));
        hasta(&mut h, "queda puesto", |v| v.galeria.is_none());
        assert!(r.is_file() && h.state().aj.aspecto.tapiz == Tapiz::Foto);
        // Los videos piden una clave, y sin ella no se pregunta nada.
        h.state_mut().pide(&c, Cosa::Galeria);
        h.run_steps(3);
        toca(&mut h, "En internet");
        toca(&mut h, "Otros videos");
        assert!(h.query_by_label("Usar esta clave").is_some() && !h.state().galeria.as_ref().unwrap().buscando);
        captura(&mut h, &format!("galeria-clave-{k}"));
    }
}

#[test]
fn el_menu_agrupado() {
    for (k, tam) in [[1080.0, 720.0], [420.0, 600.0]].into_iter().enumerate() {
        let mut h = abre(tam, if k == 0 { Modo::Tinta } else { Modo::Papel });
        let boton = |h: &Banco| h.state().partes.menu.unwrap().center();
        let clic = |h: &mut Banco, p: egui::Pos2| {
            for si in [true, false] {
                h.input_mut().events.push(egui::Event::PointerMoved(p));
                h.input_mut().events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: si, modifiers: Modifiers::NONE });
                h.step();
            }
            h.run_steps(4);
        };
        for g in ["Mensajes", "Notificaciones", "Seguridad y arranque", "Ayuda"] {
            if egui::Popup::is_any_open(&h.ctx) {
                // En una ventana angosta un grupo tapa a los demás.
                t(&mut h, Key::Escape);
                h.run_steps(3);
            }
            let p = boton(&h);
            clic(&mut h, p);
            captura(&mut h, &format!("menu-{k}"));
            let p = h.get_all_by_label_contains(g).last().unwrap().rect().center();
            clic(&mut h, p);
            captura(&mut h, &format!("menu-{k}-{}", &g[..5]));
        }
        let p = h.get_by_label("Tutorial").rect().center();
        clic(&mut h, p);
        assert!(h.state().tutorial == Some(0) && !egui::Popup::is_any_open(&h.ctx), "elegir cierra todo el menú");
    }
}

#[test]
fn un_sticker_con_sonido_se_oye_se_guarda_y_se_manda() {
    use egui_kittest::kittest::Queryable;
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, MORA);
    if !h.state().charla.filas.iter().any(|f| f.m.suena()) {
        return; // Sin FFmpeg la demostración no lo trae.
    }
    elige(&mut h, |m| m.suena());
    let suena = |h: &Banco| h.state().audio.as_ref().is_some_and(|a| a.sonando());
    assert!(!suena(&h), "no suena solo");
    captura(&mut h, "sticker-callado");
    // Con el ratón: un toque suena y otro lo calla.
    h.get_by_label("Oír el sticker").click();
    h.run_steps(3);
    assert!(suena(&h));
    captura(&mut h, "sticker-suena");
    h.get_by_label("Callar el sticker").click();
    h.run_steps(3);
    assert!(h.state().audio.is_none());
    // Con el teclado, igual.
    elige(&mut h, |m| m.suena());
    t(&mut h, Key::Enter);
    assert!(suena(&h));
    t(&mut h, Key::Enter);
    assert!(h.state().audio.is_none());
    // Guardado y mandado sigue sonando.
    let m = h.state().charla.filas.iter().find(|f| f.m.suena()).unwrap().m.clone();
    let ruta = m.archivo.clone().unwrap();
    h.state().motor.manda(Orden::GuardarSticker { chat: m.chat.clone(), id: m.id.clone() });
    hasta(&mut h, "se guarda", |v| v.selector.stickers.contains(&ruta));
    h.state_mut().charla.elegido = None;
    tecla(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    captura(&mut h, "sticker-panel");
    t(&mut h, Key::Escape);
    h.state().motor.manda(Orden::Sticker { chat: m.chat.clone(), ruta: ruta.clone(), cita: None });
    hasta(&mut h, "sale con su sonido", |v| v.charla.filas.iter().any(|f| f.m.mio && f.m.suena() && f.m.que_suena().is_some()));
    // Si el sonido falta, se pide otra vez y se dice que no llegó.
    let sonido = idkchat_motor::sonido_de(&ruta);
    std::fs::remove_file(&sonido).unwrap();
    h.state_mut().oye(&m);
    hasta(&mut h, "se dice que no llegó", |v| v.bajando.is_empty() && v.audio.is_none() && v.abrir_luego.is_empty());
}

#[test]
fn un_sticker_premium_se_ve_se_guarda_y_se_manda() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, MORA);
    let es = |m: &idkchat_motor::Mensaje| m.archivo.as_ref().is_some_and(|a| a.extension().is_some_and(|e| e == "was"));
    let m = h.state().charla.filas.iter().find(|f| es(&f.m)).expect("la demostración trae uno").m.clone();
    let ruta = m.archivo.clone().unwrap();
    elige(&mut h, es);
    hasta(&mut h, "se dibuja", |v| v.imagenes.cuantos(&ruta) == 30);
    h.run_steps(3);
    captura(&mut h, "sticker-premium");
    h.state().motor.manda(Orden::GuardarSticker { chat: m.chat.clone(), id: m.id.clone() });
    hasta(&mut h, "se guarda", |v| v.selector.stickers.contains(&ruta));
    h.state_mut().charla.elegido = None;
    tecla(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    h.run_steps(20);
    captura(&mut h, "sticker-premium-panel");
    t(&mut h, Key::Escape);
    let antes = h.state().charla.filas.iter().filter(|f| es(&f.m)).count();
    h.state().motor.manda(Orden::Sticker { chat: m.chat.clone(), ruta: ruta.clone(), cita: None });
    hasta(&mut h, "sale", |v| v.charla.filas.iter().filter(|f| es(&f.m)).count() == antes + 1);
}

#[test]
fn los_grupos_de_la_comunidad_salen_por_la_derecha() {
    use egui_kittest::kittest::Queryable;
    const MASCOTAS: &str = "1200000000000012@g.us";
    for modo in [Modo::Tinta, Modo::Papel] {
        let d = tempfile::tempdir().unwrap();
        let mut h = personaliza(d.path(), modo);
        let c = h.ctx.clone();
        t(&mut h, Key::Escape);
        // Un chat cualquiera no lleva el botón.
        con_chat(&mut h, MORA);
        assert!(h.query_by_label("Grupos de la comunidad").is_none());
        tecla(&mut h, CTRL, Key::G);
        assert!(h.state().comunidad.is_none());
        h.state_mut().avisos.clear();
        // En «Grupos» se ve también en la lista.
        tecla(&mut h, CTRL, Key::Num3);
        con_chat(&mut h, MASCOTAS);
        // La imagen que tiene en la lista es la misma en el panel.
        h.state_mut().recibe_traido(&c, Traido::Franja(MASCOTAS.into(), Ok(foto_prueba())));
        hasta(&mut h, "carga la imagen", |v| v.imagenes.franjas().len() == 1);
        captura(&mut h, &format!("comunidad-boton-{modo:?}").to_lowercase());
        h.get_by_label("Grupos de la comunidad").click();
        hasta(&mut h, "se abre", |v| v.comunidad.is_some());
        std::thread::sleep(Duration::from_millis(200));
        h.run_steps(4);
        captura(&mut h, &format!("comunidad-abierta-{modo:?}").to_lowercase());
        let v = h.state();
        let nombres: Vec<&str> = v.grupos_de("1200000000000010@g.us").iter().map(|i| v.chats[*i].nombre.as_str()).collect();
        assert_eq!(nombres, ["Avisos de Vecinos del 14", "Mascotas del edificio", "Parqueaderos"]);
        assert_eq!(v.imagenes.franjas().len(), 1, "no se carga dos veces");
        // Esc lo guarda y el chat sigue abierto.
        t(&mut h, Key::Escape);
        hasta(&mut h, "se guarda", |v| v.comunidad.is_none());
        assert_eq!(h.state().charla.jid, MASCOTAS);
        // Con el teclado se va a otro.
        tecla(&mut h, CTRL, Key::G);
        assert!(h.state().comunidad.is_some());
        t(&mut h, Key::ArrowDown);
        t(&mut h, Key::Enter);
        assert!(h.state().charla.jid == "1200000000000013@g.us" && h.state().comunidad.is_none());
        // Y tocando lo de atrás también se cierra.
        hasta(&mut h, "carga el otro", |v| !v.charla.filas.is_empty());
        tecla(&mut h, CTRL, Key::G);
        std::thread::sleep(Duration::from_millis(200));
        h.run_steps(3);
        let pos = pos2(480.0, 400.0);
        h.event(egui::Event::PointerMoved(pos));
        h.run_steps(2);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.run_steps(2);
        }
        hasta(&mut h, "se cierra", |v| v.comunidad.is_none());
    }
    // Donde no estoy también sale, y para entrar se pregunta.
    const VECINOS: &str = "1200000000000010@g.us";
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    con_chat(&mut h, MASCOTAS);
    tecla(&mut h, CTRL, Key::G);
    hasta(&mut h, "llegan los demás", |v| v.otros_de(VECINOS).len() == 2);
    std::thread::sleep(Duration::from_millis(200));
    h.run_steps(4);
    captura(&mut h, "comunidad-otros");
    h.get_by_label("Entrar: Bicicletas").click();
    h.run_steps(3);
    assert!(h.state().pregunta.is_some() && h.state().comunidad.is_some(), "nunca con un solo toque");
    captura(&mut h, "comunidad-entrar");
    t(&mut h, Key::Escape);
    h.run_steps(3);
    assert!(h.state().pregunta.is_none() && h.state().comunidad.is_some());
    // Con las flechas se llega a ellos saltando el título.
    for _ in 0..2 {
        t(&mut h, Key::ArrowDown);
    }
    t(&mut h, Key::Enter);
    h.run_steps(2);
    let o = h.state_mut().pregunta.take().unwrap().orden.unwrap();
    assert!(matches!(&o, Orden::EntraEnComunidad { nombre, .. } if nombre == "Bicicletas"));
    h.state().motor.manda(o);
    hasta(&mut h, "se abre", |v| v.charla.jid == "1200000000000016@g.us");
    // Ya es de los míos, sin volver a conectarse.
    hasta(&mut h, "se pone al día", |v| v.grupos_de(VECINOS).len() == 4 && v.otros_de(VECINOS).len() == 1);
    // Si cambia con el panel abierto, se actualiza solo.
    tecla(&mut h, CTRL, Key::G);
    hasta(&mut h, "la lista de antes sale de una vez", |v| v.otros_de(VECINOS).len() == 1);
    h.state_mut().subgrupos.clear();
    h.state_mut().refresca_comunidad();
    hasta(&mut h, "vuelve a preguntar", |v| v.otros_de(VECINOS).len() == 1);
    // Donde solo cabe una cosa, ocupa lo que necesita.
    let mut h = abre([420.0, 720.0], Modo::Tinta);
    con_chat(&mut h, MASCOTAS);
    tecla(&mut h, CTRL, Key::G);
    std::thread::sleep(Duration::from_millis(200));
    h.run_steps(4);
    captura(&mut h, "comunidad-angosta");
    assert!(h.state().comunidad.is_some());
}

#[test]
fn todo_entra_suave_y_luego_se_queda_quieto() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    // Uno sin GIF: esos sí se mueven siempre.
    con_chat(&mut h, GRUPO);
    h.state_mut().avisos.clear();
    let quieta = |h: &mut Banco, que: &str| {
        // Medio segundo basta para que todo termine.
        h.run_steps(12);
        // Un aviso suelto del motor también pide un cuadro, y puede caer justo
        // aquí. Lo que se anima sin parar no se calma por más que se espere.
        let mut pide = Duration::ZERO;
        for _ in 0..30 {
            h.step();
            pide = h.output().viewport_output.values().map(|v| v.repaint_delay).min().unwrap();
            if pide > Duration::from_millis(50) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(pide > Duration::from_millis(50), "sigue dibujando sin motivo: {que}, {pide:?}, {:?}", h.ctx.repaint_causes());
        assert_eq!(crate::suave::cuantas_se_van(&h.ctx), 0, "{que}");
    };
    quieta(&mut h, "el chat abierto");
    // La paleta entra, se queda, y al cerrarla se desvanece.
    h.key_press_modifiers(CTRL, Key::K);
    h.run_steps(2);
    captura_ya(&mut h, "suave-entra");
    quieta(&mut h, "la paleta");
    // En un solo cuadro, para mirar el siguiente: ahí ya no está, pero se ve irse.
    h.input_mut().events.push(egui::Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.step();
    assert!(h.state().comandos.is_none());
    h.run_steps(2);
    assert_eq!(crate::suave::cuantas_se_van(&h.ctx), 1);
    captura_ya(&mut h, "suave-sale");
    quieta(&mut h, "la paleta cerrada");
    // Lo que llega abajo empuja, y termina en su sitio.
    let n = h.state().charla.filas.len();
    h.state_mut().foco = true;
    let m = Mensaje { chat: GRUPO.into(), id: "NUEVO".into(), autor: MORA.into(), hora: super::ahora(), texto: "Ya salí para allá".into(), ..Default::default() };
    h.state_mut().mensaje(m);
    assert_eq!(h.state().charla.filas.len(), n + 1);
    assert_eq!(h.state().charla.llega.as_deref(), Some("NUEVO"));
    h.step();
    captura_ya(&mut h, "suave-llega");
    assert!(h.state().charla.empuja.is_some_and(|e| e.1 > 20.0));
    quieta(&mut h, "un mensaje nuevo");
    assert!(h.state().charla.empuja.is_none() && h.state().charla.abajo);
    // Al bloquear no queda nada de lo que se veía.
    h.key_press_modifiers(CTRL, Key::K);
    h.run_steps(4);
    crate::suave::olvida(&h.ctx);
    h.state_mut().comandos = None;
    h.step();
    assert_eq!(crate::suave::cuantas_se_van(&h.ctx), 0);
}

fn ultimo(v: &Ventana) -> &Mensaje {
    &v.charla.filas.iter().rev().find(|f| f.m.mio).unwrap().m
}
fn manda(h: &mut Banco, c: &str) {
    escribe(h, c);
    t(h, Key::Enter);
}

#[test]
fn hablar_con_meta_ai() {
    use idkchat_motor::META;
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, GRUPO);
    hasta(&mut h, "se sabe quién está", |v| v.miembros.contains_key(GRUPO));
    escribe(&mut h, "@me");
    captura(&mut h, "meta-lista");
    t(&mut h, Key::Enter);
    assert_eq!(h.state().texto, "@Meta AI ");
    manda(&mut h, "¿cuánto es 2+2?");
    hasta(&mut h, "contesta en el grupo", |v| v.charla.filas.last().is_some_and(|f| f.m.autor == META));
    assert_eq!(ultimo(h.state()).nombra.iter().map(|n| n.jid.as_str()).collect::<Vec<_>>(), [META]);
    captura(&mut h, "meta-grupo");
    // En privado se busca por su nombre.
    tecla(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    escribe(&mut h, "meta ai");
    captura(&mut h, "meta-busca");
    t(&mut h, Key::Enter);
    hasta(&mut h, "se abre su chat", |v| v.charla.jid == META);
    manda(&mut h, "hola");
    hasta(&mut h, "contesta en su chat", |v| v.charla.filas.last().is_some_and(|f| f.m.autor == META));
    captura(&mut h, "meta-chat");
}

#[test]
fn los_comandos_con_punto_los_hace_la_ventana() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, GRUPO);
    hasta(&mut h, "se sabe quién está", |v| v.grupos.contains_key(GRUPO) && v.miembros.contains_key(GRUPO));
    h.state_mut().avisos.clear();
    escribe(&mut h, ".");
    captura(&mut h, "puntos-lista");
    t(&mut h, Key::ArrowDown);
    t(&mut h, Key::Enter);
    assert_eq!(h.state().texto, ".todos ", "le falta el texto: se completa");
    manda(&mut h, "hola a todos");
    hasta(&mut h, "avisa a todos", |v| ultimo(v).texto == "hola a todos");
    assert!(ultimo(h.state()).a_todos && ultimo(h.state()).nombra.is_empty() && h.state().texto.is_empty());
    manda(&mut h, "@todos vengan");
    hasta(&mut h, "también con arroba", |v| ultimo(v).texto == "vengan" && ultimo(v).a_todos);
    // Sin nada que decir, no se envía y no se borra.
    let n = h.state().charla.filas.iter().filter(|f| f.m.mio).count();
    manda(&mut h, ".todos");
    assert!(h.state().texto == ".todos" && h.state().avisos.last().unwrap().0.starts_with("Escribe qué"));
    // Respondiendo, repite lo que se responde.
    let m = h.state().charla.filas.iter().find(|f| f.m.texto.starts_with("Dale")).unwrap().m.clone();
    h.state_mut().cita = Some(m.clone());
    t(&mut h, Key::Enter);
    hasta(&mut h, "lo repite", |v| ultimo(v).texto == m.texto && ultimo(v).a_todos);
    assert!(h.state().cita.is_none() && h.state().charla.filas.iter().filter(|f| f.m.mio).count() == n + 1);
    // Para el bot: con dos puntos, o apagándolos en ese chat.
    manda(&mut h, "..todos hey");
    hasta(&mut h, "sale tal cual", |v| ultimo(v).texto == ".todos hey" && !ultimo(v).a_todos);
    h.state_mut().alterna_puntos(GRUPO.into());
    manda(&mut h, ".link");
    hasta(&mut h, "apagados, se envían", |v| ultimo(v).texto == ".link");
    h.state_mut().alterna_puntos(GRUPO.into());
    // Uno que no es de aquí se envía como siempre.
    manda(&mut h, ".play algo");
    hasta(&mut h, "no es de aquí", |v| ultimo(v).texto == ".play algo");
    // Lo del grupo.
    manda(&mut h, ".close");
    hasta(&mut h, "se cierra", |v| v.grupos[GRUPO].solo_admins);
    manda(&mut h, ".open");
    hasta(&mut h, "se abre", |v| !v.grupos[GRUPO].solo_admins);
    h.state_mut().cita = Some(m.clone());
    manda(&mut h, ".promote");
    let admin = |v: &Ventana| v.grupos[GRUPO].gente.iter().find(|p| p.jid == m.autor).map(|p| p.admin);
    hasta(&mut h, "administra", |v| admin(v) == Some(true));
    h.state_mut().cita = Some(m.clone());
    manda(&mut h, ".demote");
    hasta(&mut h, "deja de administrar", |v| admin(v) == Some(false));
    // Aunque aquí se crea que ya administra, se pide igual.
    // El nombre de mentira solo se va cuando el motor contesta.
    let p = h.state_mut().grupos.get_mut(GRUPO).unwrap().gente.iter_mut().find(|p| p.jid == m.autor).unwrap();
    (p.admin, p.nombre) = (true, "sin contestar".into());
    h.state_mut().cita = Some(m.clone());
    manda(&mut h, ".promote");
    hasta(&mut h, "vuelve a administrar", |v| admin(v) == Some(true) && v.grupos[GRUPO].gente.iter().all(|p| p.nombre != "sin contestar"));
    h.state_mut().cita = Some(m.clone());
    manda(&mut h, ".kick");
    assert!(h.state().pregunta.as_ref().is_some_and(|p| p.titulo.contains("Sacar")), "sacar siempre pregunta");
    t(&mut h, Key::Escape);
    assert!(admin(h.state()).is_some());
    h.state_mut().cita = Some(m.clone());
    manda(&mut h, ".del");
    hasta(&mut h, "se elimina", |v| v.charla.filas.iter().any(|f| f.m.id == m.id && f.m.tipo == Tipo::Eliminado));
    manda(&mut h, ".aceptar");
    assert!(h.state().solicitudes.is_some());
    captura(&mut h, "solicitudes");
    t(&mut h, Key::Escape);
    escribe(&mut h, "oigan @to");
    captura(&mut h, "arroba-todos");
    t(&mut h, Key::Enter);
    assert!(h.state().texto == "oigan @todos " && h.state().menciones.is_empty());
    t(&mut h, Key::Enter);
    hasta(&mut h, "en medio se queda", |v| ultimo(v).texto == "oigan @todos" && ultimo(v).a_todos);
    // Entre dos no hay a quién avisar.
    con_chat(&mut h, MORA);
    manda(&mut h, "@todos bien?");
    hasta(&mut h, "es solo una palabra", |v| ultimo(v).texto == "@todos bien?" && !ultimo(v).a_todos);
}

#[test]
fn con_mucha_gente_pregunta_antes() {
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    con_chat(&mut h, GRUPO);
    hasta(&mut h, "se sabe quién está", |v| v.miembros.contains_key(GRUPO));
    h.state_mut().miembros.insert(GRUPO.into(), (0..80).map(|i| (format!("57300{i:07}@s.whatsapp.net"), format!("P{i}"))).collect());
    manda(&mut h, ".todos hola");
    assert!(h.state().pregunta.is_some() && h.state().texto == ".todos hola");
    t(&mut h, Key::Escape);
    assert!(h.state().pregunta.is_none() && h.state().texto == ".todos hola", "decir que no deja lo escrito");
    h.run_steps(3);
    t(&mut h, Key::Enter);
    tecla(&mut h, Modifiers::SHIFT, Key::Tab);
    t(&mut h, Key::Enter);
    hasta(&mut h, "ahora sí", |v| ultimo(v).texto == "hola" && ultimo(v).a_todos);
    assert!(!h.state().seguro, "la próxima vuelve a preguntar");
}

#[test]
fn un_sticker_con_sonido_sin_salir_del_chat() {
    if !crate::sonido::hay("ffmpeg") {
        return;
    }
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, MORA);
    h.state_mut().avisos.clear();
    manda(&mut h, ".sa");
    assert!(h.state().hechura.is_some() && h.state().texto.is_empty());
    hasta(&mut h, "llega lo del chat", |v| v.hechura.as_ref().is_some_and(|x| x.medios.is_some()));
    for i in 0..3 {
        captura_ya(&mut h, &format!("hechura-baja-{i}"));
        h.run_steps(2);
    }
    captura(&mut h, "hechura-que");
    assert!(h.state().gifs.is_empty(), "lo que no se ve no se mueve");
    // Mientras se decide solo se mueven los stickers animados.
    h.run_steps(10);
    let causas = h.ctx.repaint_causes();
    assert!(causas.iter().all(|c| c.file.ends_with("imagenes.rs")), "{causas:?}");
    h.get_by_label_contains("Video · ").click();
    hasta(&mut h, "pregunta el sonido", |v| v.hechura.as_ref().is_some_and(|x| x.imagen.is_some()));
    captura(&mut h, "hechura-sonido");
    // Esc vuelve al video, y otro lo deja.
    t(&mut h, Key::Escape);
    assert!(h.state().hechura.as_ref().is_some_and(|x| x.imagen.is_none() && !x.cierra));
    h.run_steps(8);
    h.get_by_label_contains("Video · ").click();
    hasta(&mut h, "otra vez", |v| v.hechura.as_ref().is_some_and(|x| x.imagen.is_some()));
    h.run_steps(8);
    t(&mut h, Key::ArrowDown);
    t(&mut h, Key::Enter);
    assert_eq!(h.state().haciendo.len(), 1);
    // Los mensajes vuelven y la barra queda sobre el cuadro de texto.
    let desde = Instant::now();
    while desde.elapsed() < Duration::from_millis(420) {
        h.run_steps(1);
    }
    captura_ya(&mut h, "hechura-barra");
    hasta(&mut h, "se envía solo", |v| ultimo(v).suena());
    hasta(&mut h, "la barra se va", |v| v.haciendo.is_empty() && v.hechura.is_none());
    let a = ultimo(h.state()).archivo.clone().unwrap();
    assert!(a.is_file() && idkchat_motor::sonido_de(&a).is_file());
    captura(&mut h, "hechura-hecho");
    // Sin sonido y respondiendo a una foto, no hay nada que preguntar.
    let m = h.state().charla.filas.iter().find(|f| f.m.tipo == Tipo::Imagen && f.m.archivo.is_some()).unwrap().m.clone();
    h.state_mut().cita = Some(m);
    manda(&mut h, ".s");
    assert!(h.state().hechura.as_ref().is_none_or(|x| x.cierra));
    hasta(&mut h, "sale el otro", |v| ultimo(v).tipo == Tipo::Sticker && !ultimo(v).suena());
    // Al bloquear o cambiar de chat no se queda nada abierto.
    h.run_steps(10);
    manda(&mut h, ".s");
    h.run_steps(8);
    t(&mut h, Key::Escape);
    assert!(h.state().hechura.as_ref().is_none_or(|x| x.cierra) && h.state().charla.jid == MORA, "Esc solo cancela");
    h.run_steps(8);
    manda(&mut h, ".s");
    h.state_mut().abre_chat(GRUPO);
    assert!(h.state().hechura.is_none());
}

#[test]
fn para_un_sticker_se_ve_todo_lo_del_chat() {
    if !crate::sonido::hay("ffmpeg") {
        return;
    }
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    con_chat(&mut h, MORA);
    manda(&mut h, ".sa");
    hasta(&mut h, "llega lo del chat", |v| v.hechura.as_ref().is_some_and(|x| x.medios.is_some()));
    // Como si nada estuviera descargado ni trajera miniatura; uno ya no existe.
    let v = h.state_mut();
    v.bajando.clear();
    v.fallos.clear();
    let medios = v.hechura.as_mut().unwrap().medios.as_mut().unwrap();
    for m in medios.iter_mut().filter(|m| m.tipo != Tipo::Video).map(Arc::make_mut) {
        (m.archivo, m.mini) = (None, vec![]);
    }
    let mut perdido = Mensaje::clone(medios.iter().find(|m| m.tipo == Tipo::Sticker).unwrap());
    perdido.id = "NO ESTA".into();
    medios.insert(0, Arc::new(perdido));
    let bajan = |t: Tipo| matches!(t, Tipo::Imagen | Tipo::Sticker | Tipo::Gif);
    hasta(&mut h, "se bajan solos", |v| v.hechura.as_ref().unwrap().medios.iter().flatten().all(|m| !bajan(m.tipo) || m.archivo.is_some() || v.fallos.contains_key(&(m.chat.clone(), m.id.clone()))));
    let v = h.state();
    assert_eq!(v.fallos.keys().filter(|k| k.0 == MORA).map(|k| k.1.as_str()).collect::<Vec<_>>(), ["NO ESTA"]);
    let hay: Vec<PathBuf> = v.hechura.as_ref().unwrap().medios.iter().flatten().filter(|m| bajan(m.tipo)).filter_map(|m| m.archivo.clone()).collect();
    assert!(hay.len() > 3 && hay.iter().any(|a| a.extension().is_some_and(|e| e == "mp4")), "{hay:?}");
    hasta(&mut h, "se ven todos", |v| hay.iter().all(|a| v.imagenes.quieta(a)));
    captura(&mut h, "hechura-todo");
}

#[test]
fn un_album_se_ve_en_una_burbuja() {
    let mut h = abre([1080.0, 860.0], Modo::Tinta);
    con_chat(&mut h, GRUPO);
    let album = |v: &Ventana, id: &str| -> Vec<usize> { v.charla.filas.iter().find(|f| !f.album.is_empty() && f.m.album == id).map(|f| f.album.clone()).unwrap_or_default() };
    let v = album(h.state(), "TOMAS");
    assert_eq!(v.len(), 6);
    assert_eq!(h.state().charla.filas.iter().filter(|f| f.bajo == Some(v[0])).count(), 5, "las demás no ocupan sitio");
    let id = |h: &Banco, k: usize| h.state().charla.filas[v[k]].m.id.clone();
    h.state_mut().charla.ir_a = Some("TOMAS".into());
    h.run_steps(4);
    assert_eq!(h.state().charla.resaltado.as_ref().map(|x| x.0.clone()), Some(id(&h, 0)), "ir al álbum es ir a la primera");
    h.state_mut().charla.resaltado = None;
    captura(&mut h, "album");
    // Cada foto se abre por su cuenta, y con las flechas se pasa a la otra.
    let ruta = |h: &Banco, k: usize| h.state().charla.filas[v[k]].m.archivo.clone();
    h.get_by_label("Foto 2 de 6").click();
    h.run_steps(3);
    assert_eq!(h.state().visor.as_ref().map(|x| x.ruta.clone()), ruta(&h, 1));
    t(&mut h, Key::ArrowRight);
    assert_eq!(h.state().visor.as_ref().map(|x| x.ruta.clone()), ruta(&h, 2));
    t(&mut h, Key::Escape);
    h.run_steps(10);
    // El clic derecho es de esa foto, y también ofrece el álbum entero.
    h.get_by_label("Foto 3 de 6").click_secondary();
    h.run_steps(4);
    captura(&mut h, "album-menu");
    h.get_by_label("Reenviar el álbum").click();
    h.run_steps(4);
    assert!(h.state().reenvio.is_some());
    t(&mut h, Key::Escape);
    h.run_steps(10);
    h.get_by_label("Foto 3 de 6").click_secondary();
    h.run_steps(4);
    h.get_by_label("🔥").click();
    let tercera = id(&h, 2);
    hasta(&mut h, "reacciona a la tercera", |v| v.charla.filas.iter().any(|f| f.m.id == tercera && f.m.mi_reaccion == "🔥"));
    // Con el teclado se recorren todas, también las que no caben.
    let quinta = id(&h, 4);
    elige(&mut h, |m| m.id == quinta);
    captura(&mut h, "album-teclado");
    h.get_by_label("Foto 5 de 6");
    t(&mut h, Key::ArrowUp);
    assert_eq!(h.state().charla.elegido, Some(id(&h, 3)));
    // Mandar dos fotos y un documento: las fotos juntas, lo demás suelto.
    let d = tempfile::tempdir().unwrap();
    let pon = |n: &str| {
        let r = d.path().join(n);
        if n.ends_with("png") { image::RgbImage::from_pixel(60, 40, image::Rgb([90, 90, 90])).save(&r).unwrap() } else { std::fs::write(&r, b"hola").unwrap() }
        r
    };
    let v = vec![pon("a.png"), pon("notas.txt"), pon("b.png")];
    let hay = h.state().charla.filas.len();
    h.state_mut().adjunta(v);
    h.state_mut().texto = "van las dos".into();
    h.state_mut().envia();
    hasta(&mut h, "salen las tres", |v| v.charla.filas.len() == hay + 3);
    let f = &h.state().charla.filas;
    let mias: Vec<&Fila> = f[hay..].iter().filter(|f| !f.m.album.is_empty()).collect();
    assert!(mias.len() == 2 && mias.iter().any(|f| f.album.len() == 2), "las fotos van juntas");
    assert_eq!(f[hay..].iter().filter(|f| f.m.texto == "van las dos").count(), 1);
    h.run_steps(20);
    captura(&mut h, "album-mio");
    // Se elimina entero, y pregunta antes.
    h.get_by_label("Foto 1 de 2").click_secondary();
    h.run_steps(4);
    h.get_by_label("Eliminar todo el álbum").click();
    h.run_steps(4);
    let p = h.state_mut().pregunta.take().unwrap();
    assert!(p.texto.contains("Se eliminan 2"));
    let o = p.orden.unwrap();
    h.state().motor.manda(o);
    hasta(&mut h, "se eliminan las dos", |v| v.charla.filas.iter().filter(|f| f.m.tipo == Tipo::Eliminado).count() == 2);
}

#[test]
fn lo_de_una_sola_vista_viene_prendido_y_se_puede_apagar() {
    let mut h = abre([1080.0, 720.0], Modo::Tinta);
    assert!(h.state().aj.una_vez);
    for si in [false, true] {
        let ctx = h.ctx.clone();
        h.state_mut().pide(&ctx, Cosa::UnaVez);
        h.run_steps(8);
        assert!(h.state().aj.una_vez == si && h.state().pregunta.is_none());
    }
}

#[test]
fn el_icono_se_cambia_y_se_puede_volver_a_idk() {
    let d = tempfile::tempdir().unwrap();
    let mut h = personaliza(d.path(), Modo::Tinta);
    let c = h.ctx.clone();
    h.state_mut().pide(&c, Cosa::Icono);
    h.run_steps(8);
    captura(&mut h, "icono-idk");
    assert!(h.query_by_label("Volver a IDK").is_none());
    h.state_mut().recibe_traido(&c, Traido::Icono(crate::imagenes::para_icono(&foto_prueba())));
    h.run_steps(8);
    captura(&mut h, "icono-propio");
    let suyo = guardado(d.path()).aspecto.icono;
    assert!(suyo.ends_with(".png") && d.path().join(&suyo).is_file());
    assert!(h.state().paquete().aspecto.icono.is_empty(), "no viaja");
    toca(&mut h, "Volver a IDK");
    assert!(guardado(d.path()).aspecto.icono.is_empty());
    h.state_mut().deshace(&c, false);
    h.run_steps(4);
    assert_eq!(guardado(d.path()).aspecto.icono, suyo);
    // Uno que no se puede leer deja el que había.
    h.state_mut().recibe_traido(&c, Traido::Icono(Err("tiene que ser una imagen".into())));
    assert_eq!(h.state().aj.aspecto.icono, suyo);
}

#[test]
fn nadie_mete_fotos_en_el_album_de_otro() {
    let foto = |id: &str, de: &str, lugar: u32, e: idkchat_motor::Entrega| Fila::nueva(Mensaje { id: id.into(), autor: de.into(), tipo: Tipo::Imagen, album: "P".into(), lugar, entrega: e, ..Default::default() });
    use idkchat_motor::Entrega as E;
    let mut c = Charla { filas: vec![foto("a", "x", 1, E::Leido), foto("b", "y", 0, E::Enviado), foto("c", "x", 0, E::Fallo)], ..Default::default() };
    c.ordena();
    assert_eq!((c.filas[0].album.clone(), c.filas[2].bajo), (vec![2, 0], Some(0)));
    assert!(c.filas[1].album.is_empty() && c.filas[1].bajo.is_none());
    assert_eq!(c.a_la_vista(), [2, 0, 1]);
    // Si se va una, la otra vuelve a ser una foto suelta.
    c.filas.pop();
    c.ordena();
    assert!(c.filas[0].album.is_empty() && c.a_la_vista() == [0, 1]);
}

#[test]
fn cerrar_sesion_esta_en_el_menu_y_pregunta() {
    let mut h = abre([1080.0, 860.0], Modo::Papel);
    let p = h.state().partes.menu.unwrap().center();
    h.hover_at(p);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(3);
    }
    captura(&mut h, "cerrar-sesion-menu-papel");
    h.get_by_label("Cerrar sesión").click();
    h.run_steps(5);
    assert!(h.state().confirma_desvincular, "se pregunta antes");
    captura(&mut h, "cerrar-sesion-pregunta-papel");
    t(&mut h, Key::Escape);
    assert!(!h.state().confirma_desvincular && h.state().yo.is_some());
}

#[test]
fn pfp_ensena_la_foto_sin_enviar_nada() {
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    con_chat(&mut h, MORA);
    let n = h.state().charla.filas.len();
    manda(&mut h, ".pfp");
    hasta(&mut h, "se ve", |v| v.visor.is_some());
    captura(&mut h, "pfp-papel");
    let suya = h.state().visor.as_ref().unwrap().ruta.clone();
    t(&mut h, Key::Escape);
    assert!(h.state().visor.is_none() && h.state().texto.is_empty());
    assert_eq!(h.state().charla.filas.len(), n, "al chat no llega nada");
    // En un grupo, la de quien se responde.
    con_chat(&mut h, GRUPO);
    let m = h.state().charla.filas.iter().find(|f| !f.m.mio && h.state().fotos.contains_key(&f.m.autor)).unwrap().m.clone();
    h.state_mut().cita = Some(m);
    manda(&mut h, ".pfp");
    hasta(&mut h, "se ve la otra", |v| v.visor.is_some());
    assert!(h.state().visor.as_ref().unwrap().ruta != suya && h.state().cita.is_none());
    t(&mut h, Key::Escape);
    // O la de quien se nombra, elegido de la lista.
    escribe(&mut h, ".pfp @");
    t(&mut h, Key::ArrowDown);
    t(&mut h, Key::Enter);
    let j = h.state().menciones[0].1.clone();
    assert!(h.state().texto.starts_with(".pfp @") && j.ends_with("@s.whatsapp.net"), "{}", h.state().texto);
    t(&mut h, Key::Enter);
    hasta(&mut h, "se ve la nombrada", |v| v.visor.is_some());
    t(&mut h, Key::Escape);
}

#[test]
fn pfp_en_un_grupo_ensena_a_todos_para_elegir() {
    use egui_kittest::kittest::Queryable;
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    con_chat(&mut h, GRUPO);
    hasta(&mut h, "se sabe quién está", |v| v.miembros.contains_key(GRUPO));
    let n = h.state().charla.filas.len();
    // Como si fuera un grupo grande.
    let mas = (0..300).map(|i| (format!("5731000{i:05}@s.whatsapp.net"), format!("Vecino {i}")));
    h.state_mut().miembros.get_mut(GRUPO).unwrap().extend(mas);
    let antes = h.state().fotos_pedidas.len();
    escribe(&mut h, ".pfp");
    std::thread::sleep(Duration::from_millis(250));
    h.run_steps(20);
    captura(&mut h, "caras-papel");
    let pedidas = h.state().fotos_pedidas.len() - antes;
    assert!(pedidas < 14 && h.state().miembros[GRUPO].len() > 20, "solo las que se ven: {pedidas}");
    // Con las flechas se llega a quien no se ve.
    for _ in 0..12 {
        t(&mut h, Key::ArrowDown);
    }
    assert_eq!(h.state().caras.i, 12);
    let quien = h.state().miembros[GRUPO][11].1.clone();
    h.get_by_label(&format!("Ver la foto de {quien}"));
    // Buscando y con el ratón.
    escribe(&mut h, " kénj");
    captura(&mut h, "caras-busca-papel");
    h.get_by_label_contains("Ver la foto de Kenji").click();
    hasta(&mut h, "se ve", |v| v.visor.is_some());
    captura(&mut h, "caras-visor-papel");
    // Al cerrarla sigue la lista, para ver otra.
    t(&mut h, Key::Escape);
    assert!(h.state().visor.is_none() && h.state().texto == ".pfp kénj");
    h.run_steps(3);
    t(&mut h, Key::Enter);
    hasta(&mut h, "otra vez", |v| v.visor.is_some());
    t(&mut h, Key::Escape);
    h.run_steps(3);
    t(&mut h, Key::Escape);
    assert!(h.state().texto.is_empty() && h.state().charla.jid == GRUPO, "Esc cierra la lista, no el chat");
    // Quien no está no se busca, y nada llegó al chat.
    manda(&mut h, ".pfp nadie así");
    assert!(h.state().visor.is_none() && h.state().texto == ".pfp nadie así");
    assert_eq!(h.state().charla.filas.len(), n);
}

#[test]
fn los_enlaces_de_whatsapp_se_abren_aqui() {
    use crate::fondo::Recado;
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    hasta(&mut h, "conecta", |v| v.conexion == Conexion::Conectado);
    let ctx = h.ctx.clone();
    let llega = |h: &mut Banco, u: &str| h.state_mut().recibe(&ctx, Recado::Enlace(u.into()));
    // De un grupo se pregunta antes, y «Cancelar» es lo que tiene el foco.
    llega(&mut h, "whatsapp://chat?code=HZqGRUPOxWFyH093Ny1wwxv");
    hasta(&mut h, "pregunta", |v| v.pregunta.is_some());
    captura(&mut h, "enlace-grupo");
    assert!(h.state().charla.jid.is_empty());
    t(&mut h, Key::Enter);
    h.run_steps(3);
    assert!(h.state().pregunta.is_none() && h.state().charla.jid.is_empty(), "un Enter de más no entra");
    llega(&mut h, "https://chat.whatsapp.com/HZqGRUPOxWFyH093Ny1wwxv");
    hasta(&mut h, "pregunta otra vez", |v| v.pregunta.is_some());
    let o = h.state_mut().pregunta.take().unwrap().orden.unwrap();
    assert!(matches!(&o, Orden::EntraConEnlace { codigo, .. } if codigo == "HZqGRUPOxWFyH093Ny1wwxv"));
    h.state().motor.manda(o);
    hasta(&mut h, "entra", |v| v.charla.jid.ends_with("@g.us"));
    // Si ya estoy, se abre sin preguntar.
    llega(&mut h, "https://chat.whatsapp.com/DEMOya");
    hasta(&mut h, "se abre", |v| v.charla.jid == GRUPO);
    assert!(h.state().pregunta.is_none());
    // A un número: el texto queda escrito, sin borrar lo que hubiera ni enviarse.
    let numero = MORA.split('@').next().unwrap();
    con_chat(&mut h, MORA);
    let n = h.state().charla.filas.len();
    escribe(&mut h, "a medias");
    con_chat(&mut h, GRUPO);
    h.state_mut().abre_enlace(&format!("https://wa.me/{numero}?text=hola%20%C2%BFya%3F"));
    hasta(&mut h, "abre el chat", |v| v.charla.jid == MORA && !v.charla.cargando);
    assert_eq!(h.state().texto, "a medias\nhola ¿ya?");
    assert_eq!(h.state().charla.filas.len(), n, "no se envía nada");
    // Un texto suelto va al chat que se elija, y solo a ese.
    h.state_mut().texto.clear();
    llega(&mut h, "https://wa.me/?text=mira");
    h.run_steps(2);
    h.state_mut().abre_chat(GRUPO);
    assert_eq!(h.state().texto, "mira");
    h.state_mut().abre_chat(MORA);
    assert_eq!(h.state().texto, "");
    // Lo que no se sabe abrir se dice, y no vuelve al navegador.
    llega(&mut h, "whatsapp://channel?x=1");
    assert!(h.state().enlace.is_none() && h.state().avisos.last().unwrap().0.contains("todavía no abre"));
    // Sin conexión espera.
    h.state_mut().conexion = Conexion::Conectando;
    llega(&mut h, "https://chat.whatsapp.com/HZqGRUPOxWFyH093Ny1wwxv");
    h.run_steps(3);
    assert!(h.state().enlace.is_some() && h.state().pregunta.is_none());
    h.state_mut().conexion = Conexion::Conectado;
    hasta(&mut h, "al volver, sigue", |v| v.pregunta.is_some());
}

#[test]
fn brat_hace_un_sticker_con_el_texto() {
    if !crate::sonido::hay("ffmpeg") {
        return;
    }
    let mut h = abre([1080.0, 720.0], Modo::Papel);
    con_chat(&mut h, MORA);
    // Sin nada que decir no se borra lo escrito.
    manda(&mut h, ".brat");
    assert!(h.state().texto == ".brat" && h.state().haciendo.is_empty());
    h.state_mut().texto.clear();
    h.run_steps(2);
    manda(&mut h, ".brat me gusta mucho el pan 😀");
    assert!(h.state().texto.is_empty() && h.state().haciendo.len() == 1);
    hasta(&mut h, "se envía", |v| ultimo(v).mio && ultimo(v).tipo == Tipo::Sticker);
    hasta(&mut h, "la barra se va", |v| v.haciendo.is_empty());
    captura(&mut h, "brat-papel");
    let quedan = std::fs::read_dir(h.state().motor.carpeta_envios()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("dibujo")).count();
    assert_eq!(quedan, 0, "lo que se dibujó no se queda");
    // Respondiendo, con lo que dice ese mensaje.
    let m = h.state().charla.filas.iter().find(|f| !f.m.mio && f.m.tipo == Tipo::Texto).unwrap().m.clone();
    let id = ultimo(h.state()).id.clone();
    h.state_mut().cita = Some(m);
    manda(&mut h, ".brat");
    hasta(&mut h, "sale el otro", |v| ultimo(v).tipo == Tipo::Sticker && ultimo(v).id != id);
    assert!(h.state().cita.is_none());
}

#[test]
fn la_privacidad_se_cambia_sin_salir_de_ahi() {
    use idkchat_motor::Ve;
    let mut h = abre([1080.0, 860.0], Modo::Papel);
    let c = h.ctx.clone();
    h.state_mut().pide(&c, Cosa::Privacidad);
    let sabe = |v: &Ventana| v.privacidad.as_ref().filter(|p| !p.guarda).and_then(|p| p.sabe.flatten());
    hasta(&mut h, "WhatsApp la dice", |v| sabe(v).is_some());
    toca(&mut h, "Nadie");
    hasta(&mut h, "nadie ve la última vez", |v| sabe(v).is_some_and(|p| p.ultima == Ve::Nadie && p.en_linea && p.lectura));
    toca(&mut h, "Los mismos de arriba");
    hasta(&mut h, "ni en línea", |v| sabe(v).is_some_and(|p| !p.en_linea));
    assert!(h.query_by_label("Ahora: nadie te ve en línea.").is_some());
    toca(&mut h, "No");
    hasta(&mut h, "ni leído", |v| sabe(v).is_some_and(|p| !p.lectura));
    captura(&mut h, "privacidad-papel");
    h.state_mut().privacidad.as_mut().unwrap().sabe = Some(None);
    h.run_steps(3);
    toca(&mut h, "Probar otra vez");
    hasta(&mut h, "contesta", |v| sabe(v).is_some());
    t(&mut h, Key::Escape);
    assert!(h.state().privacidad.is_none());
}
