//! Lo propio de Windows: el icono junto al reloj, los avisos, saber si se
//! bloquea o se suspende el equipo, e iniciar con el sistema.
//!
//! Un hilo tiene una ventana que nunca se ve, porque así es como Windows
//! cuenta las cosas. Otro pone y quita los avisos. Los dos duermen.

use crate::ajustes::Ajustes;
use crate::bandeja::{con_punto, sin_leer};
use crate::fondo::{Buzon, Recado};
use idkchat_motor::Chat;
use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastActivatedEventArgs, ToastDismissalReason, ToastDismissedEventArgs, ToastNotification, ToastNotificationManager};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW};
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, Shell_NotifyIconW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, IInspectable, Interface, PCWSTR, w};

// ── Bandeja ──────────────────────────────────────────────────────────────

const CLASE: PCWSTR = w!("IDKChatBandeja");
/// Cambió algo del icono.
const PINTA: u32 = WM_APP + 1;
/// Tocaron el icono.
const TOCA: u32 = WM_APP + 2;
/// El programa termina: sin esto, el icono se queda hasta pasarle el ratón.
const ADIOS: u32 = WM_APP + 3;
/// Los de NOTIFYICON_VERSION_4: elegirlo con el ratón o con el teclado.
const ELIGE: u32 = WM_USER;
const ELIGE_TECLA: u32 = WM_USER + 1;
const SESION_BLOQUEADA: usize = 7;
const SE_SUSPENDE: usize = 4;

#[derive(Clone, PartialEq)]
struct Estado {
    sin_leer: u32,
    avisar: bool,
    callado: String,
    /// Qué dibujo toca.
    vez: u64,
}

pub struct Bandeja {
    ventana: Arc<AtomicIsize>,
    estado: Arc<Mutex<Estado>>,
}

struct Hilo {
    buzon: Buzon,
    estado: Arc<Mutex<Estado>>,
    /// Limpio y con el punto, y de qué dibujo salieron.
    iconos: Cell<([HICON; 2], u64)>,
    /// Lo manda el escritorio cuando se reinicia y pierde los iconos.
    renace: u32,
}
thread_local! {
    static HILO: std::cell::OnceCell<Rc<Hilo>> = const { std::cell::OnceCell::new() };
}

impl Bandeja {
    pub fn ninguna() -> Self {
        Bandeja { ventana: Default::default(), estado: Arc::new(Mutex::new(Estado { sin_leer: 0, avisar: true, callado: String::new(), vez: crate::icono::vez() })) }
    }
    pub fn nueva(buzon: Buzon) -> Self {
        let b = Bandeja::ninguna();
        let (v, e) = (b.ventana.clone(), b.estado.clone());
        let r = std::thread::Builder::new().name("bandeja".into()).spawn(move || {
            if let Err(e) = atiende(buzon, e, &v) {
                log::warn!("bandeja: {e}");
            }
            v.store(0, Ordering::Release);
        });
        if let Err(e) = r {
            log::warn!("bandeja: {e}");
        }
        b
    }
    pub fn pon(&mut self, chats: &[Chat], aj: &Ajustes) {
        let ya = Estado { sin_leer: sin_leer(chats), avisar: aj.avisar, callado: aj.callado().unwrap_or_default(), vez: crate::icono::vez() };
        {
            let mut e = self.estado.lock().unwrap_or_else(|e| e.into_inner());
            if *e == ya {
                return;
            }
            *e = ya;
        }
        // Si la ventana aún no existe, al nacer leerá lo que hay.
        if let Some(h) = self.asa() {
            // SAFETY: solo se deja un mensaje; si ya no existe, falla y listo.
            let _ = unsafe { PostMessageW(Some(h), PINTA, WPARAM(0), LPARAM(0)) };
        }
    }
    fn asa(&self) -> Option<HWND> {
        Some(self.ventana.load(Ordering::Acquire)).filter(|h| *h != 0).map(|h| HWND(h as *mut c_void))
    }
}
impl Drop for Bandeja {
    fn drop(&mut self) {
        if let Some(h) = self.asa() {
            // SAFETY: con límite de tiempo, por si ese hilo no contesta.
            unsafe { SendMessageTimeoutW(h, ADIOS, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None) };
            limpia_avisos();
        }
    }
}

fn atiende(buzon: Buzon, estado: Arc<Mutex<Estado>>, ventana: &AtomicIsize) -> windows::core::Result<()> {
    // SAFETY: las llamadas de siempre para una ventana sencilla. Todo lo que
    // reciben vive hasta que el hilo termina.
    unsafe {
        let yo = GetModuleHandleW(None)?.into();
        let clase = WNDCLASSW { lpfnWndProc: Some(oye), hInstance: yo, lpszClassName: CLASE, ..Default::default() };
        RegisterClassW(&clase);
        let vez = crate::icono::vez();
        let h = Hilo { buzon, estado, iconos: Cell::new(([icono(false)?, icono(true)?], vez)), renace: RegisterWindowMessageW(w!("TaskbarCreated")) };
        HILO.with(|c| _ = c.set(Rc::new(h)));
        // Normal y sin mostrar: las que son «solo de mensajes» no se enteran de
        // que el escritorio se reinició ni de que se cierra la sesión.
        let v = CreateWindowExW(WINDOW_EX_STYLE(0), CLASE, w!("IDKChat (bandeja)"), WS_OVERLAPPED, 0, 0, 0, 0, None, None, Some(yo), None)?;
        ventana.store(v.0 as isize, Ordering::Release);
        if let Err(e) = WTSRegisterSessionNotification(v, NOTIFY_FOR_THIS_SESSION) {
            log::warn!("no se sabrá si se bloquea la pantalla: {e}");
        }
        pinta(v);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(())
}

unsafe extern "system" fn oye(v: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let hilo = HILO.with(|c| c.get().cloned());
    if let Some(h) = hilo {
        match m {
            PINTA => return hecho(|| pinta(v)),
            TOCA => match (l.0 as u32) & 0xffff {
                ELIGE | ELIGE_TECLA => return hecho(|| h.buzon.manda(Recado::Abrir)),
                WM_CONTEXTMENU => {
                    // Mientras el menú está abierto esta función se llama sola.
                    return hecho(|| {
                        if let Some(r) = menu(v, &h) {
                            h.buzon.manda(r);
                        }
                    });
                }
                _ => return LRESULT(0),
            },
            ADIOS => {
                return hecho(|| {
                    let d = datos(v);
                    // SAFETY: `d` vive durante la llamada; la ventana es de este hilo.
                    unsafe {
                        _ = Shell_NotifyIconW(NIM_DELETE, &d);
                        _ = DestroyWindow(v);
                    }
                });
            }
            // El instalador, el administrador de tareas o el cierre de sesión.
            WM_CLOSE => return hecho(|| h.buzon.manda(Recado::Salir)),
            WM_ENDSESSION if w.0 != 0 => return hecho(|| h.buzon.manda(Recado::Salir)),
            WM_WTSSESSION_CHANGE if w.0 == SESION_BLOQUEADA => h.buzon.manda(Recado::EquipoBloqueado),
            WM_POWERBROADCAST if w.0 == SE_SUSPENDE => h.buzon.manda(Recado::Duerme),
            // SAFETY: solo termina el ciclo de este hilo.
            WM_DESTROY => return hecho(|| unsafe { PostQuitMessage(0) }),
            _ if m == h.renace => return hecho(|| pinta(v)),
            _ => {}
        }
    }
    // SAFETY: lo que no es nuestro se deja como lo mandó Windows.
    unsafe { DefWindowProcW(v, m, w, l) }
}
fn hecho(f: impl FnOnce()) -> LRESULT {
    f();
    LRESULT(0)
}

fn datos(v: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: v, uID: 1, ..Default::default() }
}

fn pinta(v: HWND) {
    let Some(h) = HILO.with(|c| c.get().cloned()) else { return };
    let n = h.estado.lock().unwrap_or_else(|e| e.into_inner()).sin_leer;
    let vez = crate::icono::vez();
    let (viejos, de) = h.iconos.get();
    let mut sobran = None;
    if vez != de
        && let (Ok(a), Ok(b)) = (icono(false), icono(true))
    {
        h.iconos.set(([a, b], vez));
        sobran = Some(viejos);
    }
    let mut d = datos(v);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    d.uCallbackMessage = TOCA;
    d.hIcon = h.iconos.get().0[usize::from(n > 0)];
    let dice = match n {
        0 => "IDKChat: todo leído".to_owned(),
        1 => "IDKChat: 1 mensaje sin leer".into(),
        n => format!("IDKChat: {n} mensajes sin leer"),
    };
    // Queda en cero lo que sobra, que es como sabe dónde termina.
    let tope = d.szTip.len() - 1;
    for (a, b) in d.szTip[..tope].iter_mut().zip(dice.encode_utf16()) {
        *a = b;
    }
    d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    // SAFETY: `d` vive durante las llamadas.
    unsafe {
        // Si no estaba, o el escritorio se reinició, se vuelve a poner.
        if !Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() && Shell_NotifyIconW(NIM_ADD, &d).as_bool() {
            _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
        }
        // Ya nadie los usa.
        for i in sobran.into_iter().flatten() {
            let _ = DestroyIcon(i);
        }
    }
}

fn menu(v: HWND, h: &Hilo) -> Option<Recado> {
    let e = h.estado.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let si = |x: bool| if x { MF_CHECKED } else { MF_UNCHECKED };
    let callar = if e.callado.is_empty() { "Callar una hora".to_owned() } else { format!("Callado hasta las {}", e.callado) };
    // SAFETY: el menú se crea, se usa y se destruye aquí.
    unsafe {
        let m = CreatePopupMenu().ok()?;
        let _ = AppendMenuW(m, MF_STRING, 1, w!("Abrir IDKChat"));
        let _ = AppendMenuW(m, MF_STRING | si(e.avisar), 2, w!("Notificaciones"));
        let _ = AppendMenuW(m, MF_STRING | si(!e.callado.is_empty()) | if e.avisar { MF_ENABLED } else { MF_GRAYED }, 3, &HSTRING::from(callar));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, MF_STRING, 4, w!("Salir"));
        let _ = SetMenuDefaultItem(m, 1, 0);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Sin esto, el menú no se cierra al tocar fuera.
        _ = SetForegroundWindow(v);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, v, None).0;
        let _ = PostMessageW(Some(v), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        match r {
            1 => Some(Recado::Abrir),
            2 => Some(Recado::CambiaAvisos),
            3 => Some(Recado::Calla),
            4 => Some(Recado::Salir),
            _ => None,
        }
    }
}

fn icono(marca: bool) -> windows::core::Result<HICON> {
    const N: u32 = 32;
    // Windows los quiere como BGRA; la máscara en cero deja mandar a la
    // transparencia de cada punto.
    let color: Vec<u8> = con_punto(N, marca).pixels().flat_map(|p| [p.0[2], p.0[1], p.0[0], p.0[3]]).collect();
    let mascara = [0u8; (N * N / 8) as usize];
    if color.len() != (N * N * 4) as usize {
        return Err(windows::core::Error::empty());
    }
    // SAFETY: los dos tienen justo la medida que se dice.
    unsafe { CreateIcon(None, N as i32, N as i32, 1, 32, mascara.as_ptr(), color.as_ptr()) }
}

pub fn recuadro(t: &str) {
    // SAFETY: los textos viven durante la llamada.
    unsafe { MessageBoxW(None, &HSTRING::from(t), w!("IDKChat"), MB_OK | MB_ICONERROR | MB_SETFOREGROUND) };
}

/// Le pide a cualquier IDKChat abierto que se cierre del todo.
pub fn que_salgan() {
    let mut v = None;
    // SAFETY: solo se buscan ventanas y se les deja un mensaje.
    while let Ok(h) = unsafe { FindWindowExW(None, v, CLASE, None) } {
        let _ = unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        v = Some(h);
    }
}

// ── Avisos ───────────────────────────────────────────────────────────────

/// Con este nombre conoce Windows a quien avisa.
const QUIEN: &str = "IDKChat.Escritorio";
const GRUPO: &str = "chats";

enum Pide {
    Pon { marca: String, xml: String, toca: Box<dyn Fn(&str) + Send>, cierra: Box<dyn Fn() + Send> },
    Quita(String),
    Limpia(Sender<()>),
}
static AVISOS: OnceLock<Sender<Pide>> = OnceLock::new();

/// Le dice a Windows cómo se llama y qué icono tiene quien avisa. Sin esto,
/// los avisos no salen.
pub fn prepara(carpeta: &Path) {
    let png = carpeta.join("icono.png");
    if !png.is_file() {
        let _ = std::fs::write(&png, include_bytes!("../recursos/icono.png"));
    }
    let clave = format!("Software\\Classes\\AppUserModelId\\{QUIEN}");
    for (n, v) in [("DisplayName", "IDKChat"), ("IconUri", &*png.to_string_lossy())] {
        if let Err(e) = anota(&clave, n, v) {
            log::warn!("nombre para los avisos: {e}");
        }
    }
    let (tx, rx) = channel();
    let r = std::thread::Builder::new().name("avisos".into()).spawn(move || {
        // SAFETY: es lo primero que hace este hilo.
        if let Err(e) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
            return log::warn!("avisos: {e}");
        }
        // Los de la vez pasada ya no llevan a ninguna parte.
        let _ = limpia();
        // Si se sueltan, tocarlos no avisa a nadie.
        let mut puestos: HashMap<String, ToastNotification> = HashMap::new();
        for p in rx {
            match p {
                Pide::Pon { marca, xml, toca, cierra } => match muestra(&marca, &xml, toca, cierra) {
                    Ok(t) => _ = puestos.insert(marca, t),
                    Err(e) => log::warn!("notificación: {e}"),
                },
                Pide::Quita(marca) => {
                    puestos.remove(&marca);
                    if let Err(e) = quita(&marca) {
                        log::warn!("quitar una notificación: {e}");
                    }
                }
                Pide::Limpia(tx) => {
                    puestos.clear();
                    let _ = limpia();
                    let _ = tx.send(());
                }
            }
        }
    });
    if r.is_ok() {
        let _ = AVISOS.set(tx);
    }
}

/// `clave` distingue un aviso de otro: con la misma, el nuevo reemplaza al
/// anterior. `toca` recibe el botón, y `cierra` avisa si lo descartaron.
pub fn avisa(clave: &str, xml: String, toca: impl Fn(&str) + Send + 'static, cierra: impl Fn() + Send + 'static) {
    if let Some(a) = AVISOS.get() {
        let _ = a.send(Pide::Pon { marca: marca(clave), xml, toca: Box::new(toca), cierra: Box::new(cierra) });
    }
}
pub fn quita_aviso(clave: &str) {
    if let Some(a) = AVISOS.get() {
        let _ = a.send(Pide::Quita(marca(clave)));
    }
}
/// Al salir. Con límite, para no retrasar el cierre.
fn limpia_avisos() {
    let (tx, rx) = channel();
    if AVISOS.get().is_some_and(|a| a.send(Pide::Limpia(tx)).is_ok()) {
        let _ = rx.recv_timeout(Duration::from_secs(1));
    }
}

/// Windows admite marcas cortas, y un número de teléfono no tiene por qué
/// quedar ahí.
fn marca(clave: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    clave.hash(&mut h);
    format!("{:016x}", h.finish())
}
fn muestra(marca: &str, xml: &str, toca: Box<dyn Fn(&str) + Send>, cierra: Box<dyn Fn() + Send>) -> windows::core::Result<ToastNotification> {
    let x = XmlDocument::new()?;
    x.LoadXml(&HSTRING::from(xml))?;
    let t = ToastNotification::CreateToastNotification(&x)?;
    t.SetTag(&HSTRING::from(marca))?;
    t.SetGroup(&HSTRING::from(GRUPO))?;
    t.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, a| {
        let boton = a.as_ref().and_then(|a| a.cast::<ToastActivatedEventArgs>().ok()).and_then(|a| a.Arguments().ok()).map(|a| a.to_string()).unwrap_or_default();
        toca(if boton.is_empty() { "default" } else { &boton });
        Ok(())
    }))?;
    t.Dismissed(&TypedEventHandler::<ToastNotification, ToastDismissedEventArgs>::new(move |_, a| {
        // Si solo se le pasó el tiempo, sigue en el centro de notificaciones.
        if a.as_ref().and_then(|a| a.Reason().ok()) == Some(ToastDismissalReason::UserCanceled) {
            cierra();
        }
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(QUIEN))?.Show(&t)?;
    Ok(t)
}
fn quita(marca: &str) -> windows::core::Result<()> {
    ToastNotificationManager::History()?.RemoveGroupedTagWithId(&HSTRING::from(marca), &HSTRING::from(GRUPO), &HSTRING::from(QUIEN))
}
fn limpia() -> windows::core::Result<()> {
    ToastNotificationManager::History()?.ClearWithId(&HSTRING::from(QUIEN))
}

// ── Registro ─────────────────────────────────────────────────────────────

const ARRANQUE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// Aquí anota el administrador de tareas lo que la persona deshabilitó.
const ARRANQUE_PERMITIDO: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";

fn anota(clave: &str, nombre: &str, valor: &str) -> std::io::Result<()> {
    let v: Vec<u16> = valor.encode_utf16().chain([0]).collect();
    // SAFETY: la medida es la del texto con su cero final.
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(clave), &HSTRING::from(nombre), REG_SZ.0, Some(v.as_ptr().cast()), (v.len() * 2) as u32) }.ok().map_err(std::io::Error::other)
}
fn borra(clave: &str, nombre: &str) {
    // SAFETY: si no está, no pasa nada.
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(clave), &HSTRING::from(nombre)) };
}
fn anotado(clave: &str, nombre: &str) -> bool {
    // SAFETY: solo se pregunta si existe.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(clave), &HSTRING::from(nombre), RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

pub fn inicia_solo(nombre: &str) -> bool {
    anotado(ARRANQUE, nombre)
}
pub fn pon_inicio(nombre: &str, si: bool, programa: &Path) -> std::io::Result<()> {
    // Lo último que se eligió es lo que vale.
    borra(ARRANQUE_PERMITIDO, nombre);
    if si {
        return anota(ARRANQUE, nombre, &format!("\"{}\" --oculto", programa.display()));
    }
    borra(ARRANQUE, nombre);
    if anotado(ARRANQUE, nombre) { Err(std::io::ErrorKind::PermissionDenied.into()) } else { Ok(()) }
}

fn lee_nota(clave: &str, nombre: &str) -> Option<String> {
    let mut b = [0u16; 1024];
    let mut n = size_of_val(&b) as u32;
    // SAFETY: la medida es la del arreglo, y Windows deja en ella lo que escribió.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(clave), &HSTRING::from(nombre), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) }.ok().ok()?;
    let t = &b[..(n as usize / 2).min(b.len())];
    Some(String::from_utf16_lossy(t.split(|c| *c == 0).next()?))
}
fn poda(clave: &str) {
    // SAFETY: si no está, no pasa nada.
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(clave)) };
}

/// Quien abre los enlaces, como lo conoce Windows.
const DE_ENLACES: &str = "IDKChat.whatsapp";
const ENLACES: &str = "Software\\Classes\\whatsapp";
const PROPIA: &str = "Software\\IDKChat";
const REGISTRADAS: &str = "Software\\RegisteredApplications";
/// Lo que la persona eligió en Configuración manda, y una app no lo cambia.
const ELEGIDA: &str = "Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\whatsapp\\UserChoice";

fn son_mios() -> bool {
    lee_nota(&format!("{ENLACES}\\shell\\open\\command"), "").is_some_and(|c| c.contains("\" --enlace \""))
}
pub fn abre_enlaces() -> bool {
    lee_nota(ELEGIDA, "ProgId").map_or_else(son_mios, |p| p == DE_ENLACES)
}
/// `None` lo quita todo; `Some(false)` recuerda que no se quiso.
pub fn pon_enlaces(si: Option<bool>, programa: &Path) -> std::io::Result<()> {
    if si == Some(true) {
        let p = programa.display();
        let clase = format!("Software\\Classes\\{DE_ENLACES}");
        for c in [&clase, ENLACES] {
            anota(c, "", "URL:WhatsApp")?;
            anota(c, "URL Protocol", "")?;
            anota(&format!("{c}\\DefaultIcon"), "", &format!("\"{p}\",0"))?;
            anota(&format!("{c}\\shell\\open\\command"), "", &format!("\"{p}\" --enlace \"%1\""))?;
        }
        let puede = format!("{PROPIA}\\Capabilities");
        anota(&puede, "ApplicationName", "IDKChat")?;
        anota(&puede, "ApplicationDescription", "WhatsApp de escritorio")?;
        anota(&format!("{puede}\\URLAssociations"), "whatsapp", DE_ENLACES)?;
        anota(REGISTRADAS, "IDKChat", &puede)?;
    } else {
        // Si ahora son de otra app, se quedan.
        if son_mios() {
            poda(ENLACES);
        }
        poda(&format!("Software\\Classes\\{DE_ENLACES}"));
        poda(PROPIA);
        borra(REGISTRADAS, "IDKChat");
    }
    if let Some(si) = si {
        anota(PROPIA, "Enlaces", if si { "si" } else { "no" })?;
    }
    // SAFETY: así se entera el explorador; no recibe punteros.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_enlaces_se_abren_aqui() {
        // En el equipo de alguien no se toca lo que ya tenga.
        if std::env::var_os("CI").is_none() {
            return;
        }
        pon_enlaces(Some(true), Path::new("C:\\mis cosas\\IDKChat.exe")).unwrap();
        assert!(abre_enlaces());
        assert_eq!(lee_nota(&format!("{ENLACES}\\shell\\open\\command"), "").as_deref(), Some("\"C:\\mis cosas\\IDKChat.exe\" --enlace \"%1\""));
        pon_enlaces(Some(false), Path::new("x")).unwrap();
        assert!(!abre_enlaces() && lee_nota(PROPIA, "Enlaces").as_deref() == Some("no"));
        pon_enlaces(None, Path::new("x")).unwrap();
        assert!(!abre_enlaces() && lee_nota(PROPIA, "Enlaces").is_none() && !anotado(REGISTRADAS, "IDKChat"));
    }

    #[test]
    fn iniciar_con_windows() {
        const N: &str = "IDKChat de prueba";
        pon_inicio(N, true, Path::new("C:\\mis cosas\\IDKChat.exe")).unwrap();
        assert!(inicia_solo(N));
        pon_inicio(N, false, Path::new("x")).unwrap();
        pon_inicio(N, false, Path::new("x")).unwrap();
        assert!(!inicia_solo(N));
    }

    #[test]
    fn el_icono_se_crea() {
        assert!(icono(false).is_ok() && icono(true).is_ok());
    }

    /// Pide un escritorio de verdad: se corre aparte, con `--ignored`.
    #[test]
    #[ignore]
    fn un_aviso_se_pone_se_reemplaza_y_se_quita() {
        let d = tempfile::tempdir().unwrap();
        prepara(d.path());
        let cuantos = || {
            std::thread::sleep(Duration::from_secs(2));
            ToastNotificationManager::History().unwrap().GetHistoryWithId(&HSTRING::from(QUIEN)).unwrap().Size().unwrap()
        };
        let xml = |t: &str| crate::notifica::tarjeta(t, "hola & <adiós>", None, true);
        avisa("a", xml("uno"), |_| {}, || {});
        avisa("a", xml("dos"), |_| {}, || {});
        avisa("b", xml("tres"), |_| {}, || {});
        assert_eq!(cuantos(), 2);
        quita_aviso("a");
        assert_eq!(cuantos(), 1);
        limpia_avisos();
        assert_eq!(cuantos(), 0);
    }
}
