//! La ventana de verdad, sin pantalla y con el motor de mentira, manejada
//! solo con teclas. Con `IDKCHAT_CAPTURAS=carpeta` guarda además imágenes.

use super::*;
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
    busca(&mut h, "elena");
    busca(&mut h, "dejar que");
    hasta(&mut h, "entra Elena", |v| v.grupos[GRUPO].gente.iter().any(|p| p.nombre == "Elena") && v.grupos[GRUPO].esperan.len() == 1);
    t(&mut h, Key::Enter);
    busca(&mut h, "no dejar");
    hasta(&mut h, "no queda nadie", |v| v.grupos[GRUPO].esperan.is_empty());
    t(&mut h, Key::Escape);
    assert_eq!(h.state().comandos.as_ref().unwrap().pagina, super::teclado::Pagina::Grupo(GRUPO.into()), "Esc vuelve al grupo");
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
    elige(&mut h, |m| m.tipo == Tipo::UnaVez && matches!(m.extra, Extra::UnaVez { estado: idkchat_motor::especial::UnaVez::Aqui, .. }));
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
    assert!(!h.state().charla.filas.iter().any(|f| matches!(f.m.extra, Extra::UnaVez { estado: idkchat_motor::especial::UnaVez::Aqui, .. })));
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

// ── Personalizar ─────────────────────────────────────────────────────────
use crate::aspecto::{Aspecto, Densidad, Globo, MUESTRAS, Paquete, Tapiz, Traido};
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
    // Un tema se ve puesto antes de aceptarlo, y no se guarda.
    toca(&mut h, "Papel");
    assert!(h.state().pal() == Modo::Papel.paleta() && h.state().aj.modo == Modo::Tinta);
    captura(&mut h, "gusto-probando");
    t(&mut h, Key::Escape);
    assert!(h.state().gusto.is_some() && h.state().pal() == Modo::Tinta.paleta(), "Esc deja de probarlo, sin cerrar");
    toca(&mut h, "Papel");
    toca(&mut h, "Usarlo");
    assert_eq!((h.state().aj.modo, guardado(d.path()).modo), (Modo::Papel, Modo::Papel));
    // Tinta y Papel no se editan: se parte de ellos.
    toca(&mut h, "Colores");
    toca(&mut h, "Hacer mi tema");
    assert_eq!(h.state().aj.aspecto.propio.map(|c| c.fondo), Some(Modo::Papel.paleta().fondo), "empieza con lo que se veía");
    captura(&mut h, "gusto-colores");
    toca(&mut h, "Temas");
    toca(&mut h, "Cianotipo");
    // Otra vez el mismo también es aceptarlo.
    toca(&mut h, "Cianotipo");
    toca(&mut h, "Mensajes");
    toca(&mut h, "Compacta");
    toca(&mut h, "Rectos");
    toca(&mut h, "Fondo");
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
    assert!(h.state().prueba.is_some() && h.state().aj.modo == Modo::Tinta);
    t(&mut h, Key::Enter);
    assert_eq!((h.state().aj.modo, h.state().aj.aspecto.propio), (Modo::Propio, Some(MUESTRAS[5].1)));
    // Guardarlo con nombre, cambiarlo y volver a guardarlo.
    toca(&mut h, "Temas");
    let guarda = |h: &mut Banco, n: &str| {
        h.get_by(|x| x.placeholder().is_some_and(|p| p == "Nombre" || p == "Mío")).focus();
        h.run_steps(2);
        escribe(h, n);
        t(h, Key::Enter);
        h.run_steps(3);
    };
    guarda(&mut h, "Mío");
    assert_eq!(h.state().aj.temas.busca("Mío"), Some(MUESTRAS[5].1));
    toca(&mut h, "Colores");
    h.get_by(|x| x.role() == egui::Role::TextInput && x.value().as_deref() == Some("#C4203A")).focus();
    h.run_steps(2);
    tecla(&mut h, CTRL, Key::A);
    escribe(&mut h, "#2040C0");
    assert_eq!(h.state().aj.aspecto.propio.map(|c| c.realce), Some(Color32::from_rgb(0x20, 0x40, 0xC0)));
    assert_eq!(h.state().aj.temas.busca("Mío"), Some(MUESTRAS[5].1), "el guardado no cambia solo");
    toca(&mut h, "Temas");
    captura(&mut h, "gusto-mios");
    toca(&mut h, "Guardar");
    assert_eq!(h.state().aj.temas.busca("Mío"), h.state().aj.aspecto.propio);
    guarda(&mut h, "Otro");
    assert_eq!((h.state().aj.temas.lista.len(), h.state().aj.temas.actual.as_deref()), (2, Some("Otro")));
    // Borrar no pregunta porque se deshace.
    h.get_by_label("Borrar «Otro»").focus();
    h.run_steps(3);
    captura(&mut h, "gusto-borrar");
    t(&mut h, Key::Enter);
    assert_eq!(h.state().aj.temas.lista.len(), 1);
    tecla(&mut h, CTRL, Key::Z);
    assert_eq!(h.state().aj.temas.lista.len(), 2);
    // Elegir otro y volver al suyo.
    toca(&mut h, "Tinta");
    toca(&mut h, "Usarlo");
    toca(&mut h, "Mío");
    toca(&mut h, "Usarlo");
    let a = guardado(d.path());
    assert_eq!((a.modo, a.temas.actual.as_deref(), a.temas.lista.len()), (Modo::Propio, Some("Mío"), 2));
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
    toca(&mut h, "Fondo");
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
    // Sus colores, puestos a prueba.
    let v = crate::aspecto::de_imagen(&foto_prueba()).unwrap();
    h.state_mut().recibe_traido(&c, Traido::Colores(Ok(v.clone())));
    h.run_steps(4);
    assert!(h.state().pal() == v[0].paleta() && h.state().aj.modo == Modo::Papel);
    captura(&mut h, "gusto-sacados");
    toca(&mut h, "Volver");
    t(&mut h, Key::Escape);
    assert!(h.state().gusto.is_none() && h.state().pal() == Modo::Papel.paleta());
    assert!(d.path().join(&foto).is_file(), "la usa un chat: no se borra");
    // Otro chat sigue con el de todos, y al volver está el suyo.
    con_chat(&mut h, MORA);
    assert_eq!(h.state().fondo_ya().tapiz, Tapiz::Puntos);
    con_chat(&mut h, GRUPO);
    assert_eq!(h.state().fondo_ya().foto, foto);
    // Desde la paleta se llega directo; «Como los demás» lo quita y se deshace.
    h.state_mut().pide(&c, Cosa::FondoChat);
    h.run_steps(4);
    toca(&mut h, "Como los demás");
    assert_eq!(h.state().fondo_ya().tapiz, Tapiz::Puntos);
    tecla(&mut h, CTRL, Key::Z);
    assert_eq!(h.state().fondo_ya().foto, foto);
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
    toca(&mut h, "Letra");
    captura(&mut h, "gusto-foto-letra");
    // Un archivo que no sirve no cambia nada y lo dice.
    h.state_mut().recibe_traido(&c, Traido::Foto(Err("no es una imagen".into())));
    assert_eq!(h.state().aj.aspecto.tapiz, Tapiz::Foto);
    // Agrandar todo, con su atajo y a la medida siguiente.
    let antes = h.ctx.content_rect().width();
    h.state_mut().cierra_gusto(&c);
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
    toca(&mut h, "Como venía…");
    captura(&mut h, "gusto-fabrica");
    t(&mut h, Key::Escape);
    assert!(h.state().gusto.is_some() && h.state().aj.aspecto.tam == 20.0, "Esc solo cancela la pregunta");
    toca(&mut h, "Como venía…");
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
