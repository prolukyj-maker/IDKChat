//! El formato que la gente escribe en WhatsApp: *negrita*, _cursiva_,
//! ~tachado~, `código`, citas, viñetas, enlaces y menciones.

use std::ops::Range;

pub const NEGRITA: u8 = 1;
pub const CURSIVA: u8 = 2;
pub const TACHADO: u8 = 4;
pub const CODIGO: u8 = 8;
pub const CITA: u8 = 16;
pub const MENCION: u8 = 32;

#[derive(Default, Debug, PartialEq)]
pub struct Texto {
    /// Tramos seguidos con el mismo estilo, ya sin las marcas.
    pub tramos: Vec<(String, u8)>,
    /// Enlaces, en caracteres del texto que se ve.
    pub enlaces: Vec<(Range<usize>, String)>,
    /// Dónde quedó cada nombre, y con qué número venía en el texto.
    pub menciones: Vec<(Range<usize>, String)>,
}

impl Texto {
    pub fn plano(&self) -> String {
        self.tramos.iter().map(|t| t.0.as_str()).collect()
    }
}

/// Tramos de `t` que son enlaces, en caracteres.
pub fn enlaces(t: &str) -> Vec<(Range<usize>, String)> {
    const ABRE: [char; 9] = ['(', '<', '"', '«', '¡', '¿', '*', '_', '~'];
    const CIERRA: [char; 13] = ['.', ',', ';', ':', '!', '?', ')', '>', '"', '»', '*', '_', '~'];
    let mut v = vec![];
    let mut i = 0;
    for p in t.split_inclusive(char::is_whitespace) {
        let largo = p.chars().count();
        let limpio = p.trim_end().trim_start_matches(ABRE);
        let salto = p.trim_end().chars().count() - limpio.chars().count();
        let limpio = limpio.trim_end_matches(CIERRA);
        let minus = limpio.to_ascii_lowercase();
        let url = if minus.starts_with("https://") || minus.starts_with("http://") {
            Some(limpio.to_owned())
        } else if minus.starts_with("www.") && minus.matches('.').count() >= 2 {
            Some(format!("https://{limpio}"))
        } else {
            None
        };
        if let Some(u) = url.filter(|u| u.len() > 11) {
            v.push((i + salto..i + salto + limpio.chars().count(), u));
        }
        i += largo;
    }
    v
}

/// `nombre`: cómo se llama quien tiene ese número o identidad, si se sabe.
pub fn lee(t: &str, nombre: &dyn Fn(&str) -> Option<String>) -> Texto {
    let c: Vec<char> = t.chars().collect();
    let n = c.len();
    let mut estilo = vec![0u8; n];
    let mut quita = vec![false; n];
    // Lo que va literal: código y enlaces.
    let mut fijo = vec![false; n];

    let mut bloque = |marca: &[char], varias: bool| {
        let k = marca.len();
        let mut i = 0;
        while i + k <= n {
            if c[i..i + k] != *marca || fijo[i] {
                i += 1;
                continue;
            }
            let a = i + k;
            let fin = (a..n.saturating_sub(k - 1)).take_while(|j| varias || c[*j] != '\n').find(|j| c[*j..*j + k] == *marca && !fijo[*j]);
            match fin {
                Some(b) if c[a..b].iter().any(|x| !x.is_whitespace()) => {
                    (i..b + k).for_each(|j| fijo[j] = true);
                    (a..b).for_each(|j| estilo[j] |= CODIGO);
                    (i..a).chain(b..b + k).for_each(|j| quita[j] = true);
                    i = b + k;
                }
                _ => i += k,
            }
        }
    };
    bloque(&['`'; 3], true);
    bloque(&['`'], false);
    for (r, _) in enlaces(t) {
        r.for_each(|j| fijo[j] = true);
    }

    for (marca, e) in [('*', NEGRITA), ('_', CURSIVA), ('~', TACHADO)] {
        // Una marca abre si viene tras un borde y pegada a algo, y cierra al
        // revés: así «2*3*4» y «mi_archivo_final» se quedan como están.
        let borde = |j: Option<usize>| j.and_then(|j| c.get(j)).is_none_or(|x| !x.is_alphanumeric());
        let mut i = 0;
        while i < n {
            if c[i] != marca || fijo[i] || !borde(i.checked_sub(1)) || c.get(i + 1).is_none_or(|x| x.is_whitespace() || *x == marca) {
                i += 1;
                continue;
            }
            let fin = (i + 2..n).take_while(|j| c[*j] != '\n').find(|j| c[*j] == marca && !fijo[*j] && !c[*j - 1].is_whitespace() && borde(Some(*j + 1)));
            match fin {
                Some(b) => {
                    (i + 1..b).for_each(|j| estilo[j] |= e);
                    (quita[i], quita[b]) = (true, true);
                    i = b + 1;
                }
                None => i += 1,
            }
        }
    }

    // Se arma lo que se ve, cambiando viñetas, citas y menciones.
    let mut ver: Vec<(char, u8)> = Vec::with_capacity(n);
    let mut menciones = vec![];
    let mut linea = 0u8;
    let mut i = 0;
    while i < n {
        let inicio = i == 0 || c[i - 1] == '\n';
        if inicio {
            linea = 0;
            if !fijo[i] && c.get(i + 1) == Some(&' ') {
                if c[i] == '>' {
                    linea = CITA;
                    ver.extend([('┃', CITA), (' ', CITA)]);
                    i += 2;
                    continue;
                }
                if matches!(c[i], '-' | '*') && c.get(i + 2).is_some_and(|x| !x.is_whitespace()) {
                    ver.extend([('•', estilo[i]), (' ', estilo[i])]);
                    i += 2;
                    continue;
                }
            }
        }
        if quita[i] {
            i += 1;
            continue;
        }
        if c[i] == '@' && !fijo[i] {
            let num: String = c[i + 1..].iter().take_while(|x| x.is_ascii_digit()).collect();
            if num.len() >= 7
                && let Some(x) = nombre(&num)
            {
                // El nombre va tal cual lo escribió su dueño, con adornos y
                // todo: lo que parezca una marca de formato no lo es.
                let a = ver.len();
                ver.extend(std::iter::once('@').chain(x.chars().map(|x| if x.is_control() { ' ' } else { x })).map(|x| (x, estilo[i] | linea | NEGRITA | MENCION)));
                menciones.push((a..ver.len(), num.clone()));
                i += 1 + num.len();
                continue;
            }
        }
        ver.push((c[i], estilo[i] | linea));
        i += 1;
    }

    let mut x = Texto::default();
    for (ch, e) in &ver {
        match x.tramos.last_mut() {
            Some((t, u)) if u == e => t.push(*ch),
            _ => x.tramos.push((ch.to_string(), *e)),
        }
    }
    x.enlaces = enlaces(&x.plano());
    x.enlaces.retain(|e| !menciones.iter().any(|m| m.0.start < e.0.end && e.0.start < m.0.end));
    x.menciones = menciones;
    x
}

/// En una sola línea y sin marcas, para la lista de chats y las citas.
pub fn plano(t: &str, nombre: &dyn Fn(&str) -> Option<String>) -> String {
    lee(t, nombre).plano()
}

/// Cambia solo las menciones y deja las marcas: es lo que se copia.
pub fn con_nombres(t: &str, nombre: &dyn Fn(&str) -> Option<String>) -> String {
    let mut s = String::with_capacity(t.len());
    let mut resto = t;
    while let Some(i) = resto.find('@') {
        s.push_str(&resto[..=i]);
        resto = &resto[i + 1..];
        let n = resto.find(|c: char| !c.is_ascii_digit()).unwrap_or(resto.len());
        if n >= 7
            && let Some(x) = nombre(&resto[..n])
        {
            s.push_str(&x);
            resto = &resto[n..];
        }
    }
    s + resto
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn l(t: &str) -> Vec<(String, u8)> {
        lee(t, &|n| (n == "573001112233").then(|| "Mora".to_owned())).tramos
    }
    fn v(x: &[(&str, u8)]) -> Vec<(String, u8)> {
        x.iter().map(|(t, e)| (t.to_string(), *e)).collect()
    }

    #[test]
    fn estilos() {
        assert_eq!(l("ya *listo* y _muy ~bien~_"), v(&[("ya ", 0), ("listo", NEGRITA), (" y ", 0), ("muy ", CURSIVA), ("bien", CURSIVA | TACHADO)]));
        assert_eq!(l("*_a_*"), v(&[("a", NEGRITA | CURSIVA)]));
        assert_eq!(l("usa `a*b*c` o ```x\n_y_```"), v(&[("usa ", 0), ("a*b*c", CODIGO), (" o ", 0), ("x\n_y_", CODIGO)]));
    }

    #[test]
    fn lo_que_no_es_formato() {
        for t in ["2*3*4", "mi_archivo_final.txt", "*sin\ncerrar*", "**", "~", "`", "```", "``````", "a * b * c"] {
            assert_eq!(lee(t, &|_| None).plano(), t, "{t:?}");
        }
        assert_eq!(l("https://a.com/_x_/*y*"), v(&[("https://a.com/_x_/*y*", 0)]));
    }

    #[test]
    fn menciones_vinetas_y_citas() {
        assert_eq!(l("hola @573001112233, y @999888777"), v(&[("hola ", 0), ("@Mora", NEGRITA | MENCION), (", y @999888777", 0)]));
        assert_eq!(l("- uno\n- *dos*"), v(&[("• uno\n• ", 0), ("dos", NEGRITA)]));
        assert_eq!(l("> cita\nno"), v(&[("┃ cita\n", CITA), ("no", 0)]));
    }

    #[test]
    fn diez_menciones_seguidas_y_nombres_con_adornos() {
        let adorno = "꧁𝕬𝖑𝖕𝖍𝖆꧂ *_x_* www.a.b.co";
        let t: String = (0..10).map(|i| format!("@4874801308489{i} ")).collect();
        let f = |n: &str| Some(if n.ends_with('4') { adorno.to_owned() } else { format!("P{}", &n[13..]) });
        let x = lee(&t, &f);
        let c: Vec<char> = x.plano().chars().collect();
        assert_eq!(x.menciones.len(), 10);
        for (i, (r, n)) in x.menciones.iter().enumerate() {
            assert_eq!(c[r.clone()].iter().collect::<String>(), format!("@{}", f(n).unwrap()), "la {i} cae donde es");
        }
        assert!(x.plano().contains(adorno) && x.enlaces.is_empty(), "un nombre no se formatea ni es un enlace");
        assert_eq!(con_nombres("*hola* @48748013084890, a@b y @12", &f), "*hola* @P0, a@b y @12");
    }

    #[test]
    fn encuentra_enlaces() {
        let x = lee("*mira* (https://a.com/ñ?x=1), y *www.b.co*. fin http:// no", &|_| None);
        let c: Vec<char> = x.plano().chars().collect();
        let vistos: Vec<_> = x.enlaces.iter().map(|(r, u)| (c[r.clone()].iter().collect::<String>(), u.as_str())).collect();
        assert_eq!(vistos, [("https://a.com/ñ?x=1".into(), "https://a.com/ñ?x=1"), ("www.b.co".into(), "https://www.b.co")]);
    }
}
