//! Leer una hora escrita como sale: «mañana 8:30», «en 2 horas», «el lunes a
//! las 3 pm», «15/1 9:00».

use crate::burbuja::{DIAS, MESES, dia_largo, hora_corta, local};
use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveTime, Timelike};
use idkchat_motor::historial::sin_tildes;

/// La hora Unix de lo escrito, siempre después de `ya`.
pub fn lee(t: &str, ya: i64) -> Option<i64> {
    let ahora = local(ya);
    let t = sin_tildes(t).replace(',', " ").replace("a. m.", "am").replace("p. m.", "pm").replace("a.m.", "am").replace("p.m.", "pm");
    let mut p: Vec<&str> = t.split_whitespace().collect();
    if matches!(p.first(), Some(&"en" | &"dentro")) {
        let v: Vec<&str> = p[1..].iter().copied().filter(|x| *x != "de").collect();
        return dentro_de(&v).filter(|s| (60..=366 * 86400).contains(s)).map(|s| ya + s);
    }
    // «8 de la mañana» no es el día de mañana.
    let mut tarde = None;
    if let Some(i) = p.windows(3).position(|v| v[0] == "de" && v[1] == "la" && matches!(v[2], "manana" | "madrugada" | "tarde" | "noche")) {
        tarde = Some(matches!(p[i + 2], "tarde" | "noche"));
        p.drain(i..i + 3);
    }
    let (dia, resto) = dia(&p, ahora.date_naive())?;
    let resto: Vec<&str> = resto.iter().copied().filter(|x| !matches!(*x, "a" | "las" | "la" | "el")).collect();
    let hora = match resto[..] {
        // Solo el día: a una hora razonable, que se ve antes de aceptar.
        [] if dia.is_some() => NaiveTime::from_hms_opt(9, 0, 0)?,
        [h] => hora(h, tarde)?,
        [h, "am"] => hora(h, Some(false))?,
        [h, "pm"] => hora(h, Some(true))?,
        _ => return None,
    };
    let en = |d: NaiveDate| -> Option<DateTime<Local>> { d.and_time(hora).and_local_timezone(Local).earliest() };
    let r = match dia {
        Some(d) => en(d)?,
        None => en(ahora.date_naive()).filter(|x| *x > ahora).or_else(|| en(ahora.date_naive() + Days::new(1)))?,
    };
    (r > ahora).then_some(r.timestamp())
}

fn dentro_de(p: &[&str]) -> Option<i64> {
    // «2h» o «30min», pegado.
    let (n, u) = match p {
        ["media", "hora"] => return Some(1800),
        [x] => x.split_at(x.find(|c: char| !c.is_ascii_digit())?),
        [n, u] => (*n, *u),
        _ => return None,
    };
    let n: i64 = if matches!(n, "un" | "una") { 1 } else { n.parse().ok().filter(|n| *n < 100_000)? };
    Some(n * match u {
        "m" | "min" | "mins" | "minuto" | "minutos" => 60,
        "h" | "hora" | "horas" => 3600,
        "d" | "dia" | "dias" => 86400,
        "semana" | "semanas" => 7 * 86400,
        _ => return None,
    })
}

/// El día, si lo dice, y lo que queda después.
fn dia<'a, 'b>(p: &'b [&'a str], hoy: NaiveDate) -> Option<(Option<NaiveDate>, &'b [&'a str])> {
    let p = p.strip_prefix(&["el"]).unwrap_or(p);
    let mas = |n| hoy + Days::new(n);
    Some(match p {
        ["hoy", r @ ..] | ["esta", "noche" | "tarde", r @ ..] => (Some(hoy), r),
        ["pasado", "manana", r @ ..] => (Some(mas(2)), r),
        ["manana", r @ ..] => (Some(mas(1)), r),
        [d, "de", m, r @ ..] if d.parse::<u32>().is_ok() => {
            let m = MESES.iter().position(|x| x == m)? as u32 + 1;
            (Some(proximo(hoy, d.parse().ok()?, m)?), r)
        }
        [x, r @ ..] => match DIAS.iter().position(|d| sin_tildes(d) == *x) {
            Some(d) => {
                // El de hoy es el de la otra semana: para hoy se dice «hoy».
                let falta = (d as u32 + 7 - hoy.weekday().num_days_from_monday()) % 7;
                (Some(mas(if falta == 0 { 7 } else { falta.into() })), r)
            }
            None => match x.split(['/', '-']).map(str::parse::<u32>).collect::<Result<Vec<_>, _>>() {
                Ok(v) if v.len() == 2 => (Some(proximo(hoy, v[0], v[1])?), r),
                Ok(v) if v.len() == 3 => (Some(NaiveDate::from_ymd_opt(v[2] as i32 + if v[2] < 100 { 2000 } else { 0 }, v[1], v[0])?), r),
                _ => (None, p),
            },
        },
        [] => return None,
    })
}
/// Ese día de este año o, si ya pasó, del siguiente.
fn proximo(hoy: NaiveDate, d: u32, m: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(hoy.year(), m, d).filter(|x| *x >= hoy).or_else(|| NaiveDate::from_ymd_opt(hoy.year() + 1, m, d))
}
fn hora(t: &str, tarde: Option<bool>) -> Option<NaiveTime> {
    let (t, tarde) = match (t.strip_suffix("am"), t.strip_suffix("pm")) {
        (Some(t), _) => (t, Some(false)),
        (_, Some(t)) => (t, Some(true)),
        _ => (t, tarde),
    };
    let (h, m) = t.split_once([':', '.']).unwrap_or((t, "0"));
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    let h = match tarde {
        Some(x) if (1..=12).contains(&h) => h % 12 + if x { 12 } else { 0 },
        Some(true) if (13..24).contains(&h) => h,
        Some(_) => return None,
        None => h,
    };
    NaiveTime::from_hms_opt(h, m, 0)
}

/// «Hoy, 8:00 p. m.», «Mañana, 8:30 a. m.», «Lunes 29, 9:00 a. m.».
pub fn dice(t: i64, ya: i64) -> String {
    let (a, h) = (local(t).date_naive(), local(ya).date_naive());
    let d = match (a - h).num_days() {
        ..=0 => dia_largo(t, ya),
        1 => "Mañana".into(),
        2..=6 => {
            let n = DIAS[a.weekday().num_days_from_monday() as usize];
            format!("{}{} {}", n[..1].to_uppercase(), &n[1..], a.day())
        }
        _ => dia_largo(t, ya),
    };
    format!("{d}, {}", hora_corta(t))
}

/// Unas cuantas horas útiles para no tener que escribir.
pub fn sugeridas(ya: i64) -> Vec<(String, i64)> {
    let h = local(ya).hour();
    let mut v = vec!["en 1 hora", "en 3 horas"];
    if h < 19 {
        v.push("hoy 20:00");
    }
    v.extend(["mañana 8:00", "mañana 14:00", "lunes 8:00"]);
    v.into_iter().filter_map(|t| Some((dice(lee(t, ya)?, ya), lee(t, ya)?))).collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn se_escribe_como_salga() {
        // Miércoles 30 de diciembre de 2026, 10:15.
        let ya = Local.with_ymd_and_hms(2026, 12, 30, 10, 15, 0).unwrap().timestamp();
        let v = |t: &str| lee(t, ya).map(|x| local(x).format("%Y-%m-%d %H:%M").to_string());
        for (t, r) in [
            ("en 2 horas", "2026-12-30 12:15"),
            ("dentro de media hora", "2026-12-30 10:45"),
            ("en 45min", "2026-12-30 11:00"),
            ("en una semana", "2027-01-06 10:15"),
            ("18:30", "2026-12-30 18:30"),
            ("8", "2026-12-31 08:00"),
            ("8 pm", "2026-12-30 20:00"),
            ("a las 8 de la noche", "2026-12-30 20:00"),
            ("8 de la mañana", "2026-12-31 08:00"),
            ("mañana 8:30", "2026-12-31 08:30"),
            ("Mañana a las 8 de la mañana", "2026-12-31 08:00"),
            ("mañana", "2026-12-31 09:00"),
            ("pasado mañana 3 p. m.", "2027-01-01 15:00"),
            ("el lunes a las 3pm", "2027-01-04 15:00"),
            ("miércoles 9", "2027-01-06 09:00"),
            ("sábado 12am", "2027-01-02 00:00"),
            ("15/1 9:00", "2027-01-15 09:00"),
            ("31/12", "2026-12-31 09:00"),
            ("15 de enero a las 9", "2027-01-15 09:00"),
            ("1/2/27 7.45", "2027-02-01 07:45"),
        ] {
            assert_eq!(v(t).as_deref(), Some(r), "{t}");
        }
        for t in ["", "hoy 9:00", "ayer", "25:00", "mañana mañana", "en 0 min", "en mucho rato", "31/2", "13 pm x", "30/12/2025", "el", "8 9"] {
            assert_eq!(v(t), None, "{t}");
        }
        assert_eq!(dice(lee("mañana 8:30", ya).unwrap(), ya), "Mañana, 8:30 a. m.");
        assert_eq!(dice(lee("lunes 15", ya).unwrap(), ya), "Lunes 4, 3:00 p. m.");
        assert_eq!(dice(lee("18", ya).unwrap(), ya), "Hoy, 6:00 p. m.");
        assert!(sugeridas(ya).len() == 6 && sugeridas(ya).iter().all(|x| x.1 > ya));
    }
}
