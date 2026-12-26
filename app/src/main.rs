//! IDKChat en Rust.
//!
//!   idkchat            abre la app
//!   idkchat --demo     chats inventados, sin WhatsApp
//!   idkchat --datos X  usa otra carpeta de datos
//!   idkchat --oculto   sin ventana, solo en la bandeja
//!   idkchat --salir    cierra el que esté abierto (solo Windows, para el instalador)
//!   idkchat --version  dice cuál es, sin abrir nada

#![cfg_attr(all(windows, not(debug_assertions), not(test)), windows_subsystem = "windows")]

mod ajustes;
mod arrastre;
mod aspecto;
mod atajos;
mod bandeja;
mod burbuja;
mod cerrojo;
mod equipo;
mod cuando;
mod dictado;
mod escritorio;
mod fondo;
mod especial;
mod formato;
mod imagenes;
mod instancia;
mod notifica;
mod paneles;
mod portapapeles;
mod puerta;
mod reglas;
mod responde;
mod rich;
mod sonido;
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
    // Los avisos de la librería pueden llevar números: solo con RUST_LOG.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("off")).init();
    let mut datos = carpeta();
    let (mut demo, mut oculto) = (false, false);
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
            Some("--datos") => datos = a.next().map(PathBuf::from).unwrap_or(datos),
            _ => {
                eprintln!("Uso: idkchat [--demo] [--oculto] [--datos CARPETA] [--version]");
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
    let mut unica = match instancia::llega(&instancia::carpeta(&datos), &quien) {
        Ok(instancia::Llegada::Primera(i)) => i,
        Ok(instancia::Llegada::YaEstaba) => return Ok(()),
        Err(e) => {
            dice_error(&format!("IDKChat ya está abierto y no responde, o no se pudo comprobar: {e}"));
            std::process::exit(1);
        }
    };
    let motor = if demo {
        Motor::demo()
    } else {
        match Motor::iniciar(datos.clone()) {
            Ok(m) => m,
            Err(e) => {
                dice_error(&format!("No se pudo usar {}: {e}", datos.display()));
                std::process::exit(1);
            }
        }
    };
    let icono = image::load_from_memory(include_bytes!("../recursos/icono.png")).map(|i| i.into_rgba8()).ok().map(|i| egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() });
    let mut aj = ajustes::Ajustes::abre((!demo).then(|| datos.join("ventana.json")));
    // La demostración también deja probar una letra o una foto, sin guardarlas.
    aj.carpeta = Some(if demo { motor.carpeta_envios() } else { datos.clone() });
    if demo && let Some(s) = std::env::var("IDKCHAT_PAUSA").ok().and_then(|v| v.parse().ok()) {
        aj.pausa = s;
    }
    let mut m = Memoria::nueva(motor, aj);
    m.cerrojo = cerrojo::Cerrojo::abre((!demo).then(|| datos.join("bloqueo.json")));
    if demo && let Ok(c) = std::env::var("IDKCHAT_CLAVE") {
        let _ = m.cerrojo.pon(&c, Default::default(), cerrojo::Momento::ya());
        m.cerrojo.cierra();
    }
    #[cfg(windows)]
    win::prepara(&if demo { m.motor.carpeta_envios() } else { datos.clone() });
    equipo::vigila(m.buzon.clone());
    m.bandeja = bandeja::Bandeja::nueva(m.buzon.clone());
    unica.atiende(m.buzon.clone());

    // Una ventana tras otra, con las mismas conversaciones.
    let mut que = if oculto { m.espera() } else { Sigue::Ventana };
    loop {
        let casa: Rc<RefCell<Option<Memoria>>> = Default::default();
        let c = casa.clone();
        let v = egui::ViewportBuilder::default().with_app_id("idkchat");
        let opciones = |mut v: egui::ViewportBuilder| {
            if let Some(i) = icono.clone() {
                v = v.with_icon(i);
            }
            eframe::NativeOptions { viewport: v, renderer: eframe::Renderer::Glow, run_and_return: true, ..Default::default() }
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
        m = match casa.borrow_mut().take() {
            Some(m) if m.sigue() => m,
            _ => return Ok(()),
        };
        libera();
        que = m.espera();
    }
}

/// Devuelve al sistema la memoria que dejó la ventana.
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
