//! Los enlaces de WhatsApp: qué piden, y que el sistema los abra aquí.
//!
//! Vienen de fuera, de cualquier página: nada se envía ni se entra a ningún
//! grupo sin que la persona lo diga en la ventana.

/// Lo que pide un enlace.
#[derive(Clone, Debug, PartialEq)]
pub enum Vinculo {
    /// Ver un grupo, con el código de su invitación.
    Grupo(String),
    /// Escribirle a un número, quizá con un texto ya puesto.
    Chat { numero: String, texto: String },
    /// Un texto para mandarle a quien se elija.
    Texto(String),
}

/// Lo más que cabe en un enlace que llega de fuera.
pub const TOPE: usize = 16 * 1024;

/// `None` si no es de WhatsApp, o pide algo que aquí no hay.
pub fn lee(u: &str) -> Option<Vinculo> {
    let u = u.trim();
    if u.len() > TOPE {
        return None;
    }
    let (esquema, resto) = u.split_once(':')?;
    let resto = resto.trim_start_matches('/');
    let resto = resto.split('#').next()?;
    let (sitio, consulta) = resto.split_once('?').unwrap_or((resto, ""));
    let mut p = sitio.split('/').filter(|x| !x.is_empty());
    let casa = match esquema.to_ascii_lowercase().as_str() {
        "whatsapp" => String::new(),
        "http" | "https" => {
            let h = p.next()?.to_ascii_lowercase();
            h.strip_prefix("www.").map(str::to_owned).unwrap_or(h)
        }
        _ => return None,
    };
    let p: Vec<&str> = p.collect();
    let dato = |n: &str| consulta.split('&').filter_map(|x| x.split_once('=')).find(|x| x.0 == n).map(|x| suelta(x.1)).filter(|x| !x.is_empty());
    match (casa.as_str(), p.as_slice()) {
        ("chat.whatsapp.com", [c] | ["invite", c]) => grupo(c),
        ("", ["chat"]) | ("web.whatsapp.com", ["accept"]) => grupo(&dato("code")?),
        ("wa.me", []) => a_quien(None, dato("text")),
        ("wa.me", [n]) => a_quien(Some(suelta(n)), dato("text")),
        ("" | "api.whatsapp.com" | "web.whatsapp.com" | "whatsapp.com", ["send"]) => a_quien(dato("phone"), dato("text")),
        _ => None,
    }
}

fn grupo(c: &str) -> Option<Vinculo> {
    let vale = (4..=64).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    vale.then(|| Vinculo::Grupo(c.to_owned()))
}

fn a_quien(numero: Option<String>, texto: Option<String>) -> Option<Vinculo> {
    let texto: String = texto.unwrap_or_default().replace("\r\n", "\n").chars().filter(|c| *c == '\n' || !c.is_control()).take(4000).collect();
    let Some(n) = numero else { return (!texto.trim().is_empty()).then_some(Vinculo::Texto(texto)) };
    if !n.chars().all(|c| c.is_ascii_digit() || "+-() ".contains(c)) {
        return None;
    }
    let numero: String = n.chars().filter(char::is_ascii_digit).collect();
    (8..=15).contains(&numero.len()).then_some(Vinculo::Chat { numero, texto })
}

/// Lo que va tras un «%» son dos cifras de un byte, y un «+» es un espacio.
fn suelta(t: &str) -> String {
    let b = t.as_bytes();
    let mut v = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let cifra = |k: usize| b.get(k).and_then(|c| (*c as char).to_digit(16)).map(|d| d as u8);
        match (b[i], cifra(i + 1), cifra(i + 2)) {
            (b'%', Some(x), Some(y)) => {
                v.push(x * 16 + y);
                i += 2;
            }
            (b'+', ..) => v.push(b' '),
            (c, ..) => v.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&v).into_owned()
}

// ── Que el sistema los traiga aquí ───────────────────────────────────────

/// Si los enlaces `whatsapp://` se abren con IDKChat. `None` si en este sistema
/// no se sabe hacer, o si no está instalado.
#[cfg(windows)]
pub fn abre_aqui() -> Option<bool> {
    Some(crate::win::abre_enlaces())
}
/// `None` no deja ni rastro: es para desinstalar.
#[cfg(windows)]
pub fn pon(si: Option<bool>) -> std::io::Result<()> {
    crate::win::pon_enlaces(si, &std::env::current_exe()?)
}
#[cfg(not(windows))]
pub use linux::{abre_aqui, pon};

/// Lo mismo que hace `xdg-mime`, sin depender de él.
#[cfg_attr(windows, allow(dead_code))]
mod linux {
    use std::path::PathBuf;

    pub const TIPO: &str = "x-scheme-handler/whatsapp";
    pub const ACCESO: &str = "idkchat.desktop";
    const DE_FABRICA: &str = "[Default Applications]";
    const QUITADAS: &str = "[Removed Associations]";

    fn carpeta(var: &str, casa: &str) -> Option<PathBuf> {
        std::env::var_os(var).map(PathBuf::from).filter(|d| d.is_absolute()).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(casa)))
    }
    fn tipos() -> Option<PathBuf> {
        Some(carpeta("XDG_CONFIG_HOME", ".config")?.join("mimeapps.list"))
    }

    pub fn abre_aqui() -> Option<bool> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        // El acceso lo pone el instalador; sin él no habría qué abrir.
        let a = carpeta("XDG_DATA_HOME", ".local/share")?.join("applications").join(ACCESO);
        if !std::fs::read_to_string(a).is_ok_and(|t| t.contains(TIPO)) {
            return None;
        }
        Some(tipos().and_then(|a| std::fs::read_to_string(a).ok()).is_some_and(|t| es_la_primera(&t)))
    }
    pub fn pon(si: Option<bool>) -> std::io::Result<()> {
        let a = tipos().filter(|_| cfg!(target_os = "linux")).ok_or(std::io::ErrorKind::Unsupported)?;
        pon_en(&a, si)
    }
    pub fn pon_en(a: &std::path::Path, si: Option<bool>) -> std::io::Result<()> {
        // Hay quien lo tiene como enlace a otra carpeta: se cambia el de verdad.
        let a = a.canonicalize().unwrap_or_else(|_| a.to_owned());
        let t = match std::fs::read_to_string(&a) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            t => t?,
        };
        let n = cambia(&t, si);
        if n == t {
            return Ok(());
        }
        if let Some(d) = a.parent() {
            std::fs::create_dir_all(d)?;
        }
        crate::aspecto::pon(&a, n.as_bytes())
    }

    /// Dónde está el renglón de los enlaces en esa parte, y qué dice.
    fn renglon<'a>(t: &[&'a str], parte: &str) -> Option<(usize, Vec<&'a str>)> {
        let i = t.iter().position(|l| l.trim() == parte)? + 1;
        t[i..].iter().take_while(|l| !l.trim_start().starts_with('[')).enumerate().find_map(|(k, l)| {
            let (n, v) = l.split_once('=')?;
            (n.trim() == TIPO).then(|| (i + k, v.split(';').map(str::trim).filter(|x| !x.is_empty()).collect()))
        })
    }
    pub fn es_la_primera(t: &str) -> bool {
        renglon(&t.lines().collect::<Vec<_>>(), DE_FABRICA).is_some_and(|r| r.1.first() == Some(&ACCESO))
    }
    /// Solo se toca el renglón de los enlaces de WhatsApp.
    pub fn cambia(t: &str, si: Option<bool>) -> String {
        let mut t = t.to_owned();
        for (parte, va) in [(DE_FABRICA, si == Some(true)), (QUITADAS, si == Some(false))] {
            let l: Vec<&str> = t.lines().collect();
            let r = renglon(&l, parte);
            let mut v = r.as_ref().map(|r| r.1.clone()).unwrap_or_default();
            v.retain(|x| *x != ACCESO);
            if va {
                v.insert(0, ACCESO);
            }
            if r.as_ref().map(|r| &r.1).unwrap_or(&vec![]) == &v {
                continue;
            }
            let nuevo = format!("{TIPO}={}", v.join(";"));
            let mut l: Vec<String> = l.into_iter().map(str::to_owned).collect();
            match r {
                Some((i, _)) if v.is_empty() => _ = l.remove(i),
                Some((i, _)) => l[i] = nuevo,
                None => match l.iter().position(|x| x.trim() == parte) {
                    Some(i) => l.insert(i + 1, nuevo),
                    None => {
                        if l.last().is_some_and(|x| !x.is_empty()) {
                            l.push(String::new());
                        }
                        l.extend([parte.to_owned(), nuevo]);
                    }
                },
            }
            t = l.join("\n") + "\n";
        }
        t
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn que_pide_cada_enlace() {
        let g = |c: &str| Some(Vinculo::Grupo(c.into()));
        for u in [
            "https://chat.whatsapp.com/HZqDEMOxWFyH093Ny1wwxv",
            "https://chat.whatsapp.com/HZqDEMOxWFyH093Ny1wwxv?mode=ac_t",
            "http://CHAT.whatsapp.com/invite/HZqDEMOxWFyH093Ny1wwxv/",
            "whatsapp://chat?code=HZqDEMOxWFyH093Ny1wwxv",
            "whatsapp://chat/?code=HZqDEMOxWFyH093Ny1wwxv&x=1",
            "https://web.whatsapp.com/accept?code=HZqDEMOxWFyH093Ny1wwxv",
        ] {
            assert_eq!(lee(u), g("HZqDEMOxWFyH093Ny1wwxv"), "{u}");
        }
        let c = |n: &str, t: &str| Some(Vinculo::Chat { numero: n.into(), texto: t.into() });
        assert_eq!(lee("https://wa.me/573001234567"), c("573001234567", ""));
        assert_eq!(lee("https://wa.me/+573001234567?text=Hola%2C+%C2%BFqu%C3%A9%20tal%3F%0A2%2B2"), c("573001234567", "Hola, ¿qué tal?\n2+2"));
        assert_eq!(lee("whatsapp://send/?phone=%2B57%20300%20123%204567&text=100%&app_absent=0"), c("573001234567", "100%"));
        assert_eq!(lee("https://api.whatsapp.com/send?phone=573001234567&text=a%00b%1B[1m"), c("573001234567", "ab[1m"));
        assert_eq!(lee("https://wa.me/?text=mira%20esto"), Some(Vinculo::Texto("mira esto".into())));
        // Lo que aquí no hay, o solo se parece.
        for u in [
            "", "whatsapp:", "whatsapp://send", "whatsapp://chat?code=", "whatsapp://chat?code=../../x", "https://wa.me/message/ABCDEF",
            "https://wa.me/57300", "https://wa.me/573001234567x", "https://whatsapp.com/channel/0029Va", "https://chat.whatsapp.com.malo.com/HZqDEMOxWFyH093Ny1wwxv",
            "https://malo.com/chat.whatsapp.com/HZqDEMOxWFyH093Ny1wwxv", "https://yo@chat.whatsapp.com/HZqDEMOxWFyH093Ny1wwxv", "javascript:alert(1)", "--salir",
        ] {
            assert_eq!(lee(u), None, "{u}");
        }
        assert_eq!(lee(&format!("https://wa.me/573001234567?text={}", "a".repeat(TOPE))), None);
    }

    #[test]
    fn la_predeterminada_se_pone_y_se_quita() {
        use linux::*;
        let antes = "[Added Associations]\nx-scheme-handler/http=zen.desktop;\n\n[Default Applications]\nx-scheme-handler/http=brave.desktop\nx-scheme-handler/whatsapp=otra.desktop;\ntext/html=zen.desktop\n";
        let si = cambia(antes, Some(true));
        assert!(es_la_primera(&si) && !es_la_primera(antes));
        assert_eq!(si, antes.replace("otra.desktop;", "idkchat.desktop;otra.desktop"), "lo demás queda igual");
        assert_eq!(cambia(&si, Some(true)), si);
        let no = cambia(&si, Some(false));
        assert!(!es_la_primera(&no) && no.contains("whatsapp=otra.desktop\n") && no.ends_with("\n[Removed Associations]\nx-scheme-handler/whatsapp=idkchat.desktop\n"));
        assert!(es_la_primera(&cambia(&no, Some(true))) && !cambia(&no, Some(true)).contains("whatsapp=idkchat.desktop\n"));
        assert!(!cambia(&si, None).contains("idkchat") && !cambia(&no, None).contains("idkchat"));
        assert_eq!(cambia("", None), "");
        // Sin archivo se crea, y si es un enlace a otra parte lo sigue siendo.
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("config/mimeapps.list");
        pon_en(&a, Some(true)).unwrap();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "[Default Applications]\nx-scheme-handler/whatsapp=idkchat.desktop\n");
        #[cfg(unix)]
        {
            let e = d.path().join("enlazado.list");
            std::os::unix::fs::symlink(&a, &e).unwrap();
            pon_en(&e, Some(false)).unwrap();
            assert!(e.is_symlink() && std::fs::read_to_string(&a).unwrap().contains("Removed"));
        }
        // Lo que no se entiende no se pisa.
        std::fs::write(&a, [0xff, 0xfe, 0]).unwrap();
        assert!(pon_en(&a, Some(true)).is_err() && std::fs::read(&a).unwrap() == [0xff, 0xfe, 0]);
    }
}
