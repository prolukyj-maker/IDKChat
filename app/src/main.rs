//! IDKChat en Rust.
//!
//!   idkchat            abre la app
//!   idkchat --demo     chats inventados, sin WhatsApp
//!   idkchat --datos X  usa otra carpeta de datos
//!   idkchat --oculto   sin ventana, solo en la bandeja
//!   idkchat --enlace X abre un enlace de WhatsApp; va de último
//!   idkchat --enlaces  dice si los del sistema se abren aquí; con si, no o quita lo cambia
//!   idkchat --salir    cierra el que esté abierto (solo Windows, para el instalador)
//!   idkchat --version  dice cuál es, sin abrir nada

#![cfg_attr(all(windows, not(debug_assertions), not(test)), windows_subsystem = "windows")]

mod actualiza;
mod ajustes;
mod arrastre;
mod aspecto;
mod atajos;
mod bandeja;
mod brat;
mod burbuja;
mod cerrojo;
mod colores;
mod equipo;
mod cuando;
mod dictado;
mod escritorio;
mod fondo;
mod enlaces;
mod especial;
mod formato;
mod grafica;
mod icono;
mod imagenes;
mod instancia;
mod nebula;
mod notifica;
mod paneles;
mod portapapeles;
mod premium;
mod puerta;
mod reglas;
mod responde;
mod rich;
mod sonido;
mod suave;
mod tema;
mod ventana;
#[cfg(windows)]
mod win;

use eframe::egui;
use fondo::{Memoria, Sigue};
use idkchat_motor::Motor;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

fn carpeta() -> PathBuf {
    let casa = || std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(casa).join("idkchat-rs")
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| casa().join(".local/share")).join("idkchat-rs")
    }
}

/// En Windows no hay terminal donde leer lo que pasó: sale en un recuadro.
fn dice_error(t: &str) {
    eprintln!("{t}");
    #[cfg(windows)]
    win::recuadro(t);
}

fn main() -> std::process::ExitCode {
    match corre() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            dice_error(&format!("No se pudo abrir la ventana de IDKChat. Hace falta una tarjeta gráfica con OpenGL y su controlador al día.\n\n{e}"));
            std::process::ExitCode::FAILURE
        }
    }
}

fn corre() -> eframe::Result {
    ajusta_memoria();
    grafica::elige();
    // Los avisos de la librería pueden llevar números: solo con RUST_LOG.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("off")).init();
    let mut datos = carpeta();
    let (mut demo, mut oculto) = (false, false);
    let mut enlace = None;
    let mut a = std::env::args_os().skip(1);
    while let Some(x) = a.next() {
        match x.to_str() {
            Some("--demo") => demo = true,
            Some("--oculto") => oculto = true,
            #[cfg(windows)]
            Some("--salir") => {
                win::que_salgan();
                return Ok(());
            }
            Some("--version") => {
                println!("IDKChat {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            // Viene de una página: lo que siga, aunque parezca una opción, no lo es.
            Some("--enlace") => {
                enlace = a.next().and_then(|u| u.into_string().ok()).filter(|u| !u.is_empty());
                break;
            }
            Some("--enlaces") => {
                let si = match a.next().as_ref().and_then(|x| x.to_str()) {
                    Some("si") => Some(true),
                    Some("no") => Some(false),
                    Some("quita") => None,
                    _ => {
                        println!("{}", if enlaces::abre_aqui() == Some(true) { "si" } else { "no" });
                        return Ok(());
                    }
                };
                if let Err(e) = enlaces::pon(si) {
                    eprintln!("No se pudo cambiar: {e}");
                    std::process::exit(1);
                }
                return Ok(());
            }
            Some("--datos") => datos = a.next().map(PathBuf::from).unwrap_or(datos),
            _ => {
                eprintln!("Uso: idkchat [--demo] [--oculto] [--datos CARPETA] [--version] [--enlaces [si|no|quita]] [--enlace ENLACE]");
                return Ok(());
            }
        }
    }
    // La demostración cuenta como otra carpeta: puede estar abierta a la vez.
    let quien = if demo { datos.join("demo") } else { datos.clone() };
    if !demo && let Err(e) = std::fs::create_dir_all(&datos) {
        dice_error(&format!("No se pudo usar {}: {e}", datos.display()));
        std::process::exit(1);
    }
    let mut unica = match instancia::llega(&instancia::carpeta(&datos), &quien, enlace.as_deref()) {
        Ok(instancia::Llegada::Primera(i)) => i,
        Ok(instancia::Llegada::YaEstaba) => return Ok(()),
        Err(e) => {
            dice_error(&format!("IDKChat ya está abierto y no responde, o no se pudo comprobar: {e}"));
            std::process::exit(1);
        }
    };
    let mut aj = ajustes::Ajustes::abre((!demo).then(|| datos.join("ventana.json")));
    let motor = if demo {
        Motor::demo()
    } else {
        match Motor::iniciar(datos.clone(), aj.una_vez) {
            Ok(m) => m,
            Err(e) => {
                dice_error(&format!("No se pudo usar {}: {e}", datos.display()));
                std::process::exit(1);
            }
        }
    };
    // La demostración también deja probar una letra o una foto, sin guardarlas.
    aj.carpeta = Some(if demo { motor.carpeta_envios() } else { datos.clone() });
    // Y abrir con unos ajustes puestos: se leen, pero no se tocan.
    if demo && let Some(a) = std::env::var_os("IDKCHAT_AJUSTES").map(PathBuf::from) {
        aj = ajustes::Ajustes::abre(Some(a.clone()));
        (aj.archivo, aj.carpeta) = (None, a.parent().map(PathBuf::from));
    }
    if demo && let Some(s) = std::env::var("IDKCHAT_PAUSA").ok().and_then(|v| v.parse().ok()) {
        aj.pausa = s;
    }
    let mut m = Memoria::nueva(motor, aj);
    oculto &= enlace.is_none();
    m.enlace = enlace;
    m.cerrojo = cerrojo::Cerrojo::abre((!demo).then(|| datos.join("bloqueo.json")));
    if demo && let Ok(c) = std::env::var("IDKCHAT_CLAVE") {
        let _ = m.cerrojo.pon(&c, Default::default(), cerrojo::Momento::ya());
        m.cerrojo.cierra();
    }
    #[cfg(windows)]
    win::prepara(&if demo { m.motor.carpeta_envios() } else { datos.clone() });
    // Con otra carpeta de datos no se toca el del menú, que es uno para todos.
    if !demo && datos == carpeta() {
        icono::cambia_menu(&datos);
    }
    icono::usa(m.aj.carpeta.as_deref(), &m.aj.aspecto.icono);
    equipo::vigila(m.buzon.clone());
    m.bandeja = bandeja::Bandeja::nueva(m.buzon.clone());
    unica.atiende(m.buzon.clone());

    // Una ventana tras otra, con las mismas conversaciones.
    let mut que = if oculto { m.espera() } else { Sigue::Ventana };
    loop {
        let casa: Rc<RefCell<Option<Memoria>>> = Default::default();
        let c = casa.clone();
        let v = egui::ViewportBuilder::default().with_app_id("idkchat");
        let opciones = |v: egui::ViewportBuilder| {
            eframe::NativeOptions { viewport: v.with_icon(icono::para_ventana()), renderer: eframe::Renderer::Glow, run_and_return: true, ..Default::default() }
        };
        match que {
            Sigue::Salir => return Ok(()),
            Sigue::Ventana => {
                let v = v.with_title("IDKChat").with_inner_size([1080.0, 720.0]).with_min_inner_size([420.0, 420.0]).with_drag_and_drop(true);
                eframe::run_native("idkchat", opciones(v), Box::new(move |cc| Ok(Box::new(ventana::Ventana::nueva(cc, m, c)))))?;
            }
            Sigue::Responde(_) | Sigue::Leido(_) => {
                // De tamaño fijo: así los escritorios en mosaico la dejan flotando.
                let v = v.with_title("Responder - IDKChat").with_inner_size(responde::TAM.map(|x| x * m.aj.aspecto.escala())).with_resizable(false);
                eframe::run_native("idkchat", opciones(v), Box::new(move |cc| Ok(Box::new(responde::Responde::nueva(cc, m, c, que)))))?;
            }
        }
        let queda = casa.borrow_mut().take();
        m = match queda {
            Some(m) if m.sigue() => m,
            queda => {
                // En Windows, quien vuelve a abrir es el instalador.
                #[cfg(unix)]
                if queda.as_ref().is_some_and(|m| m.reabrir) {
                    // Primero se cierra todo bien: el motor termina de guardar
                    // y se suelta el turno de única copia.
                    drop(queda);
                    drop(unica);
                    dice_error(&format!("IDKChat se actualizó, pero no se pudo volver a abrir: {}", actualiza::reabre()));
                }
                return Ok(());
            }
        };
        libera();
        que = m.espera();
    }
}

/// Lo que pesa megas se pide aparte y se devuelve en cuanto se suelta. Sin esto,
/// glibc sube sola ese límite al ver la primera imagen grande, y cada hilo se
/// queda con decenas de megas que ya nadie usa. Por debajo quedan los cuadros de
/// un video de fondo: pedirlos cada vez gasta más procesador.
fn ajusta_memoria() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        const M_MMAP_THRESHOLD: i32 = -3;
        const M_ARENA_MAX: i32 = -8;
        unsafe extern "C" {
            fn mallopt(que: i32, cuanto: i32) -> i32;
        }
        // SAFETY: es de glibc y no recibe punteros; se llama antes de crear hilos.
        unsafe {
            mallopt(M_MMAP_THRESHOLD, 4 << 20);
            // De fábrica son hasta ocho reservas por núcleo.
            mallopt(M_ARENA_MAX, 4);
        }
    }
}

/// Devuelve al sistema la memoria que dejó la ventana, o la galería.
fn libera() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        // SAFETY: es de glibc, no recibe punteros y se puede llamar siempre.
        unsafe { malloc_trim(0) };
    }
}
