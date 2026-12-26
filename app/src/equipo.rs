//! Lo que le pasa al equipo y nos importa: que se suspenda o que se bloquee la
//! pantalla. El sistema lo cuenta por D-Bus; mientras tanto, los hilos duermen.

use crate::fondo::Buzon;
#[cfg(target_os = "linux")]
use crate::fondo::Recado;

/// En Windows lo oye la ventana escondida de la bandeja, en `win.rs`.
#[cfg(not(target_os = "linux"))]
pub fn vigila(_: Buzon) {}

#[cfg(target_os = "linux")]
pub fn vigila(buzon: Buzon) {
    let b = buzon.clone();
    hilo("equipo", move || {
        let c = zbus::blocking::Connection::system()?;
        let mia = mi_sesion(&c);
        for m in oye(&c, |r| r.sender("org.freedesktop.login1"))? {
            let m = m?;
            let h = m.header();
            let de_mi_sesion = || h.path().is_some_and(|p| mia.as_ref().is_none_or(|x| x == p.as_str()));
            match h.member().map(|x| x.as_str()) {
                Some("PrepareForSleep") => b.manda(if m.body().deserialize::<bool>().unwrap_or(true) { Recado::Duerme } else { Recado::Motor }),
                Some("Lock") if de_mi_sesion() => b.manda(Recado::EquipoBloqueado),
                Some("PropertiesChanged") if mia.is_some() && de_mi_sesion() => {
                    type Cambios<'a> = (String, std::collections::HashMap<String, zbus::zvariant::Value<'a>>, Vec<String>);
                    let cuerpo = m.body();
                    if let Ok((_, v, _)) = cuerpo.deserialize::<Cambios>()
                        && matches!(v.get("LockedHint"), Some(zbus::zvariant::Value::Bool(true)))
                    {
                        b.manda(Recado::EquipoBloqueado);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    });
    // Los protectores de pantalla de cada escritorio dicen lo mismo con su
    // propio nombre.
    hilo("pantalla", move || {
        let c = zbus::blocking::Connection::session()?;
        for m in oye(&c, |r| r.member("ActiveChanged"))? {
            let m = m?;
            if m.header().interface().is_some_and(|i| i.as_str().ends_with(".ScreenSaver")) && m.body().deserialize::<bool>().unwrap_or(false) {
                buzon.manda(Recado::EquipoBloqueado);
            }
        }
        Ok(())
    });
}

#[cfg(target_os = "linux")]
fn hilo(nombre: &'static str, f: impl FnOnce() -> zbus::Result<()> + Send + 'static) {
    let r = std::thread::Builder::new().name(nombre.into()).stack_size(256 * 1024).spawn(move || {
        // Sin esto queda el reloj, que también nota las suspensiones.
        if let Err(e) = f() {
            log::warn!("{nombre}: {e}");
        }
    });
    if let Err(e) = r {
        log::warn!("{nombre}: {e}");
    }
}

#[cfg(target_os = "linux")]
fn oye(c: &zbus::blocking::Connection, f: impl FnOnce(zbus::match_rule::Builder<'static>) -> zbus::Result<zbus::match_rule::Builder<'static>>) -> zbus::Result<zbus::blocking::MessageIterator> {
    let r = f(zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal))?.build();
    zbus::blocking::MessageIterator::for_match_rule(r, c, None)
}

/// La ruta de esta sesión, para no hacer caso cuando se bloquea la de otra
/// persona. `None` si no se pudo saber.
#[cfg(target_os = "linux")]
fn mi_sesion(c: &zbus::blocking::Connection) -> Option<String> {
    const L: &str = "org.freedesktop.login1";
    let pide = |metodo: &str, id: Result<u32, String>| {
        let r = match &id {
            Ok(pid) => c.call_method(Some(L), "/org/freedesktop/login1", Some("org.freedesktop.login1.Manager"), metodo, &(*pid,)),
            Err(s) => c.call_method(Some(L), "/org/freedesktop/login1", Some("org.freedesktop.login1.Manager"), metodo, &(s.as_str(),)),
        };
        r.ok()?.body().deserialize::<zbus::zvariant::OwnedObjectPath>().ok().map(|p| p.to_string())
    };
    std::env::var("XDG_SESSION_ID").ok().and_then(|s| pide("GetSession", Err(s))).or_else(|| pide("GetSessionByPID", Ok(std::process::id())))
}

#[cfg(all(test, target_os = "linux"))]
mod pruebas {
    use super::*;
    use std::time::Duration;

    /// Hace falta un bus aparte, para no decirle al escritorio de nadie que se
    /// bloqueó: `IDKCHAT_BUS=1 dbus-run-session -- cargo test --release`.
    #[test]
    fn oye_que_la_pantalla_se_bloquea() {
        if std::env::var_os("IDKCHAT_BUS").is_none() {
            return;
        }
        let m = crate::fondo::Memoria::nueva(idkchat_motor::Motor::demo(), Default::default());
        vigila(m.buzon.clone());
        let c = zbus::blocking::Connection::session().unwrap();
        let emite = |interfaz: &str, si: bool| c.emit_signal(None::<&str>, "/ScreenSaver", interfaz, "ActiveChanged", &(si,)).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        emite("org.freedesktop.ScreenSaver", false);
        emite("org.otra.Cosa", true);
        assert!(m.recados.recv_timeout(Duration::from_millis(300)).is_err());
        for i in ["org.freedesktop.ScreenSaver", "org.gnome.ScreenSaver"] {
            emite(i, true);
            assert_eq!(m.recados.recv_timeout(Duration::from_secs(2)), Ok(Recado::EquipoBloqueado));
        }
        println!("sesión: {:?}", zbus::blocking::Connection::system().ok().and_then(|c| mi_sesion(&c)));
    }
}
