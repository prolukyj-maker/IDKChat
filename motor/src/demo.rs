//! Motor sin WhatsApp: todo lo que aparece es inventado. Sirve para ver la
//! ventana, medir y sacar capturas sin tocar ninguna cuenta.

use crate::decodifica::Contenido;
use crate::especial::*;
use crate::historial::{Historial, Marca, Nuevo, Origen};
use crate::*;
use std::collections::VecDeque;

/// Lo que contesta la Meta AI de mentira.
const DICE_META: &str = "Soy la Meta AI de la demostración";

const YO: &str = "570000000000@s.whatsapp.net";
const STICKER: &[u8] = include_bytes!("../recursos/demo.webp");

struct Demo {
    h: Historial,
    tx: Emisor,
    dir: PathBuf,
    n: u32,
    grupos: std::collections::HashMap<String, Grupo>,
    privacidad: Privacidad,
}

fn persona(i: u32) -> String {
    format!("57300000{i:04}@s.whatsapp.net")
}
const GRUPO: &str = "1200000000000001@g.us";
const PANAS: &str = "1200000000000002@g.us";
const COMUNIDAD: &str = "1200000000000010@g.us";
const CLIENTES: &str = "1200000000000014@g.us";
const AVISOS: &str = "1200000000000011@g.us";
const MASCOTAS: &str = "1200000000000012@g.us";
const PARQUEO: &str = "1200000000000013@g.us";
/// De la misma comunidad, pero no estoy.
const BICIS: &str = "1200000000000016@g.us";
const TRASTEOS: &str = "1200000000000017@g.us";
const ADMIN: &str = "573000000900@s.whatsapp.net";
/// De un grupo donde casi nadie se conoce: nombrada con su `@lid`.
fn lid(i: u32) -> String {
    format!("4874801308{i:04}@lid")
}
/// La que se conoce un rato después de abrir el grupo.
const TARDE: u32 = 90;
const NOMBRES: [&str; 24] = [
    "Mora", "Bruno Salas", "Tía Nubia", "Kenji", "Camila R.", "Profe de cálculo", "Santi", "Valentina Ríos", "Domicilios La 14", "Andrés Gym", "Lucía", "Mateo (vecino)",
    "Sara Peña", "Dana", "Óscar", "Julián Díaz", "Nico", "Elena", "Taller de motos", "Paula", "Iván", "Rosa", "Felipe", "Manu",
];

impl Demo {
    fn pon(&mut self, chat: &str, autor: Option<&str>, hora: i64, contenido: Contenido) -> String {
        self.n += 1;
        let id = format!("DEMO{:06}", self.n);
        let entrega = if autor.is_none() { Entrega::Leido } else { Entrega::Enviado };
        let _ = self.h.guarda(&Nuevo { chat: chat.into(), id: id.clone(), autor: autor.unwrap_or(YO).into(), mio: autor.is_none(), hora, entrega, contenido });
        id
    }
    fn texto(&mut self, chat: &str, autor: Option<&str>, hora: i64, t: &str) -> String {
        self.pon(chat, autor, hora, Contenido { texto: t.into(), ..Default::default() })
    }
    fn archivo(&mut self, chat: &str, autor: Option<&str>, hora: i64, tipo: Tipo, nombre: &str, datos: &[u8], medio: Medio, texto: &str) -> String {
        let id = self.pon(chat, autor, hora, Contenido { tipo, texto: texto.into(), medio: Some(medio), ..Default::default() });
        let ruta = self.dir.join(nombre);
        let _ = std::fs::write(&ruta, datos);
        let _ = self.h.pon_archivo(chat, &id, &ruta);
        id
    }
    /// Un archivo que hace FFmpeg; sin él, la demostración sigue sin eso.
    fn hecho(&self, nombre: &str, args: &[&str]) -> Vec<u8> {
        // En las pruebas, que abren muchas demostraciones, se hace una vez.
        let guardado = std::env::var_os("IDKCHAT_DEMO_HECHO").map(|d| PathBuf::from(d).join(nombre));
        if let Some(d) = guardado.as_ref().and_then(|g| std::fs::read(g).ok()) {
            return d;
        }
        let r = self.dir.join(nombre);
        let _ = std::process::Command::new("ffmpeg").args(["-v", "quiet", "-nostdin", "-y"]).args(args).arg(&r).status();
        let d = std::fs::read(&r).unwrap_or_default();
        if let Some(g) = guardado.filter(|_| !d.is_empty()) {
            // Entero o nada: otra prueba puede estar leyéndolo.
            let a_medias = g.with_extension(format!("{:?}", std::thread::current().id()));
            let _ = std::fs::write(&a_medias, &d).and_then(|_| std::fs::rename(&a_medias, &g));
        }
        d
    }
    /// Caras de mentira: un círculo con trama, distinto para cada quien.
    fn cara(i: u32) -> Vec<u8> {
        let k = i as f32;
        let im = image::RgbImage::from_fn(192, 192, |x, y| {
            let (u, v) = (x as f32 / 96.0 - 1.0, y as f32 / 96.0 - 1.0);
            let cabeza = (u * u * 1.4 + (v + 0.05).powi(2) * 1.1).sqrt() < 0.52;
            let pelo = (u * u + (v + 0.28).powi(2)).sqrt() < 0.55 + 0.1 * (u * (5.0 + k) + k).sin() && v < -0.12 + 0.12 * (u * 9.0 + k).sin();
            let cuerpo = v > 0.52 && u.abs() < 0.75;
            let ojo = (u.abs() - 0.2).powi(2) + (v - 0.05).powi(2) < 0.004;
            let trama = (x / 6 + y / 6 + i) % 2 == 0;
            let g = if ojo { 10 } else if pelo { if i % 3 == 0 { 235 } else { 24 } } else if cabeza { 250 } else if cuerpo { if i % 2 == 0 { 20 } else { 200 } } else if trama { 120 + (i * 13 % 60) as u8 } else { 170 };
            image::Rgb([g, g, g])
        });
        let mut v = vec![];
        let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, 90).encode_image(&im);
        v
    }

    /// Un paisaje, chiquito, como las miniaturas de WhatsApp.
    fn mini(a: u32, b: u32) -> Vec<u8> {
        let i = image::load_from_memory(&Self::paisaje(a, b)).map(|i| i.thumbnail(72, 72)).unwrap_or_default();
        let mut v = vec![];
        let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, 60).encode_image(&i);
        v
    }
    /// Un paisaje en tinta, para no usar fotos de nadie.
    fn paisaje(a: u32, b: u32) -> Vec<u8> {
        let i = image::RgbImage::from_fn(a, b, |x, y| {
            let (u, v) = (x as f32 / a as f32, y as f32 / b as f32);
            let sol = ((u - 0.7).powi(2) + ((v - 0.32) * b as f32 / a as f32).powi(2)).sqrt() < 0.12;
            let monte = v > 0.62 - 0.22 * (u * 5.0).sin().abs() - 0.05 * (u * 23.0).sin();
            let trama = ((x / 5 + y / 5) % 2 == 0) && (x % 5 < 3 && y % 5 < 3) && v > 0.25;
            let g = if monte { 24 } else if sol { 255 } else if trama { 150 } else { 226 };
            image::Rgb([g, g, g])
        });
        let mut v = vec![];
        let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, 88).encode_image(&i);
        v
    }

    fn llena(&mut self, muchos: usize) {
        let ya = ahora();
        for (i, n) in NOMBRES.iter().enumerate() {
            let j = persona(i as u32);
            let _ = self.h.nombra(&j, n, Origen::Guardado);
            if i > 0 {
                let frases = ["¿Vienes el sábado?", "Listo, quedamos así", "jajaja no puede ser", "Mándame la dirección porfa", "Gracias!!", "Te llamo en un rato", "Ya salí", "¿Cuánto sería?"];
                self.texto(&j, (i % 3 != 0).then_some(j.as_str()), ya - 1400 * (i as i64).pow(2) - 300, frases[i % frases.len()]);
            }
        }
        let _ = self.h.nombra(GRUPO, "Proyecto final 🎬", Origen::Guardado);
        let (a, b, c) = (persona(1), persona(3), persona(4));
        let g = ya - 1500;
        self.texto(GRUPO, Some(&a), g - 90000, "Subí el guion a la carpeta. Falta revisar el final.");
        self.texto(GRUPO, Some(&b), g, "Ya quedó la escena 3");
        self.archivo(GRUPO, Some(&b), g + 40, Tipo::Imagen, "e3.jpg", &Self::paisaje(1000, 640), Medio { mime: "image/jpeg".into(), ancho: 1000, alto: 640, ..Default::default() }, "Escena 3, versión final");
        for (i, (x, y)) in [(1200, 800), (800, 1200), (1000, 1000), (1400, 700), (900, 1100), (1100, 900)].into_iter().enumerate() {
            let nombre = format!("toma{}.jpg", i + 1);
            let datos = Self::paisaje(x, y);
            let medio = Medio { mime: "image/jpeg".into(), ancho: x, alto: y, bytes: datos.len() as u64, ..Default::default() };
            let texto = if i == 0 { "Las tomas de hoy" } else { "" };
            let id = self.pon(GRUPO, Some(&b), g + 60, Contenido { tipo: Tipo::Imagen, texto: texto.into(), medio: Some(medio), album: "TOMAS".into(), ..Default::default() });
            let ruta = self.dir.join(&nombre);
            let _ = std::fs::write(&ruta, datos).and_then(|_| Ok(drop(self.h.pon_archivo(GRUPO, &id, &ruta))));
        }
        let id = self.texto(GRUPO, Some(&c), g + 90, "Me encanta ese cielo");
        let _ = self.h.reacciona(GRUPO, &id, &a, "🔥");
        let _ = self.h.reacciona(GRUPO, &id, &b, "🔥");
        self.texto(GRUPO, None, g + 200, "Quedó buenísima. Yo exporto el video esta noche");
        self.texto(GRUPO, Some(&a), g + 260, "Dale, y yo hago los créditos");
        self.texto(GRUPO, Some(&a), g + 270, "*Pendientes:*\n- exportar en _1080p_\n- quitar el ~audio viejo~\n- correr `ffmpeg -i final.mov`\n> que no pase de 64 MB\n@573000000003 ¿tú subes la música?");
        self.texto(GRUPO, Some(&b), g + 300, "Yo la subo 👍🏽 𝓬𝓸𝓷 𝓮𝓼𝓽𝓲𝓵𝓸 ꧁𝕂𝕖𝕟𝕛𝕚꧂ 🇨🇴👨‍👩‍👧 音楽 ✦ ⚔︎");
        let _ = self.h.pon_sin_leer(GRUPO, 3);

        self.panas(ya - 1400 * 30 * 30);
        self.vecinos(ya - 1400 * 18 * 18);

        let m = persona(0);
        let d = ya - 86400;
        self.texto(&m, Some(&m), d, "Oye, ¿al fin viste la película?");
        self.texto(&m, None, d + 60, "Siii, anoche. El final me dejó pensando un buen rato, no esperaba que la hermana fuera la que escribía las cartas");
        self.texto(&m, Some(&m), d + 120, "SABÍA que te iba a gustar");
        self.archivo(&m, Some(&m), d + 125, Tipo::Sticker, "s.webp", STICKER, Medio { mime: "image/webp".into(), ancho: 256, alto: 256, animado: true, ..Default::default() }, "");
        self.archivo(&m, None, d + 180, Tipo::Sticker, "bola.was", &crate::was::de_muestra(), Medio { mime: crate::was::MIME.into(), ancho: 512, alto: 512, animado: true, ..Default::default() }, "");
        let h = ya - 700;
        let q = self.texto(&m, Some(&m), h, "¿Vamos hoy al mirador? Dicen que hay luna llena");
        self.archivo(&m, Some(&m), h + 8, Tipo::Imagen, "mirador.jpg", &Self::paisaje(900, 1200), Medio { mime: "image/jpeg".into(), ancho: 900, alto: 1200, ..Default::default() }, "");
        self.pon(&m, None, h + 90, Contenido { texto: "Hágale, paso por ti a las 7".into(), cita: Some(Cita { id: q, autor: m.clone(), texto: "¿Vamos hoy al mirador? Dicen que hay luna llena".into(), ..Default::default() }), ..Default::default() });
        self.pon(&m, Some(&m), h + 140, Contenido { tipo: Tipo::Documento, medio: Some(Medio { nombre: "ruta-mirador.pdf".into(), mime: "application/pdf".into(), bytes: 482_133, ..Default::default() }), ..Default::default() });
        self.pon(&m, Some(&m), h + 150, Contenido { tipo: Tipo::Voz, medio: Some(Medio { segundos: 14, mime: "audio/ogg".into(), bytes: 40_000, ..Default::default() }), ..Default::default() });
        let id = self.texto(&m, Some(&m), h + 200, "Lleva chaqueta, allá arriba hace frío. Mira https://es.wikipedia.org/wiki/Mirador");
        let _ = self.h.reacciona(&m, &id, YO, "👍");
        let voz = self.hecho("v.ogg", &["-f", "lavfi", "-i", "sine=f=330:d=9,volume='0.5+0.5*sin(3*t)':eval=frame", "-c:a", "libopus"]);
        if !voz.is_empty() {
            let onda = (0..64).map(|i| (50.0 + 48.0 * (i as f32 * 0.42).sin() * (i as f32 * 0.13).cos()) as u8).collect();
            self.archivo(&m, None, h + 210, Tipo::Voz, "v.ogg", &voz, Medio { segundos: 9, mime: "audio/ogg".into(), bytes: voz.len() as u64, onda, ..Default::default() }, "");
            let bulla = Medio { mime: "image/webp".into(), ancho: 256, alto: 256, animado: true, segundos: 9, ..Default::default() };
            self.archivo(&m, Some(&m), d + 126, Tipo::Sticker, "bulla.webp", STICKER, bulla, "");
            let _ = std::fs::write(crate::sonido_de(&self.dir.join("bulla.webp")), &voz);
            let gif = self.hecho("g.mp4", &["-f", "lavfi", "-i", "mandelbrot=s=320x240:r=15", "-t", "3", "-vf", "hue=s=0", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast"]);
            self.archivo(&m, Some(&m), h + 220, Tipo::Gif, "g.mp4", &gif, Medio { mime: "video/mp4".into(), ancho: 320, alto: 240, ..Default::default() }, "");
            let vid = self.hecho("c.mp4", &["-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=12", "-f", "lavfi", "-i", "sine=f=440:d=12", "-vf", "hue=s=0", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast", "-shortest"]);
            let id = self.archivo(&m, Some(&m), h + 230, Tipo::Video, "c.mp4", &vid, Medio { mime: "video/mp4".into(), ancho: 1280, alto: 720, segundos: 12, bytes: vid.len() as u64, ..Default::default() }, "Mira cómo quedó");
            let _ = self.h.reacciona(&m, &id, &m, "🎬");
        }
        self.especiales(ya);
        self.con_estados(ya);
        let _ = self.h.usa_sticker(&self.dir.join("s.webp"), 1);
        let _ = self.h.usa_sticker(&self.dir.join("bola.was"), 1);
        let _ = self.h.marca(&m, Marca::Fijado, true);
        let _ = self.h.pon_sin_leer(&persona(2), 1);
        let _ = self.h.silencia(&persona(8), Silencio::Siempre);
        let _ = self.h.marca(&persona(20), Marca::Archivado, true);
        if muchos > 0 {
            let j = persona(6);
            let _ = self.h.lote(|h| {
                for i in 0..muchos {
                    let t = format!("Mensaje {i}. {}", "relleno para medir ".repeat(i % 9));
                    let mio = i % 3 == 0;
                    h.guarda(&Nuevo { chat: j.clone(), id: format!("M{i:07}"), autor: if mio { YO.into() } else { j.clone() }, mio, hora: ya - (muchos - i) as i64 * 40, entrega: Entrega::Leido, contenido: Contenido { texto: t, ..Default::default() } })?;
                }
                Ok(())
            });
        }
    }

    /// Un grupo con menciones de todas las formas en que llegan.
    fn panas(&mut self, t: i64) {
        let _ = self.h.nombra(PANAS, "Los Panas", Origen::Guardado);
        // Se conocen por contacto (1), por perfil (2) y solo por teléfono (3).
        for i in [1, 4, 5, 7] {
            let _ = self.h.une(&lid(i), &persona(i));
        }
        let _ = self.h.une(&lid(50), "573005550150@s.whatsapp.net");
        let _ = self.h.nombra(&lid(51), "꧁𝕬𝖑𝖕𝖍𝖆꧂ *el_original*", Origen::Perfil);
        let _ = self.h.une(&lid(0), YO);
        let a = persona(1);
        let mut n = 0;
        let mut pon = |d: &mut Self, t0: &str, quienes: &[u32]| {
            n += 1;
            let numeros: Vec<String> = quienes.iter().map(|i| lid(*i)).collect();
            let texto = numeros.iter().fold(t0.to_owned(), |t, j| t.replacen("{}", &format!("@{}", &j[..j.len() - 4]), 1));
            d.pon(PANAS, Some(&a), t + n * 60, Contenido { texto, nombra: Some(numeros), ..Default::default() })
        };
        pon(self, "Hoy juega {} contra {}, y {} pone la cancha", &[4, 50, 51]);
        pon(self, "Falta confirmar: {}", &[TARDE]);
        pon(self, "Van {} {} {} {} {} {} {} {} {} {}", &[1, 4, 5, 7, 50, 51, TARDE, 91, 92, 0]);
        pon(self, "El pedido es el @48748013080099, ese no es nadie", &[]);
        let id = pon(self, "{} ¿llevas el balón? Pregúntale a {}", &[0, 5]);
        let _ = self.h.reacciona(PANAS, &id, &a, "⚽");
    }

    /// Una comunidad con sus avisos y dos grupos, y alguien que administra
    /// uno de ellos y con quien nunca se habló.
    fn vecinos(&mut self, t: i64) {
        let _ = self.h.nombra(COMUNIDAD, "Vecinos del 14", Origen::Guardado);
        let _ = self.h.nombra(AVISOS, "Vecinos del 14", Origen::Guardado);
        let _ = self.h.nombra(MASCOTAS, "Mascotas del edificio", Origen::Guardado);
        let _ = self.h.nombra(PARQUEO, "Parqueaderos", Origen::Guardado);
        let _ = self.h.nombra(ADMIN, "Administración", Origen::Perfil);
        let de = || COMUNIDAD.to_owned();
        let _ = self.h.pon_comunidades(&[(COMUNIDAD.into(), Puesto::Padre), (AVISOS.into(), Puesto::Avisos { de: de() }), (MASCOTAS.into(), Puesto::Grupo { de: de() }), (PARQUEO.into(), Puesto::Grupo { de: de() })]);
        for j in [COMUNIDAD, ADMIN] {
            let _ = self.h.toca(j, t);
        }
        self.texto(AVISOS, Some(ADMIN), t, "Mañana cortan el agua de 8 a. m. a 12 m.");
        self.texto(MASCOTAS, Some(&persona(11)), t - 5000, "¿Alguien vio a un gato gris con collar?");
        self.texto(PARQUEO, Some(&persona(18)), t - 90000, "El del Renault dejó las luces prendidas");
    }

    /// Un chat con uno de cada mensaje raro.
    fn especiales(&mut self, ya: i64) {
        let j = persona(8);
        let r = |id: &str, t: &str, n: &str| Renglon { id: id.into(), titulo: t.into(), nota: n.into() };
        let b = |t: &str, hace: Hace| Boton { texto: t.into(), hace };
        let resp = |t: &str| b(t, Hace::Responde(t.to_lowercase()));
        let mut t = ya - 9600;
        let mut pon = |d: &mut Self, mio: bool, tipo: Tipo, texto: &str, extra: Extra, reserva: &[u8], mini: Vec<u8>| {
            t += 60;
            d.pon(&j, (!mio).then_some(j.as_str()), t, Contenido { tipo, texto: texto.into(), extra, reserva: reserva.to_vec(), mini, ..Default::default() })
        };
        let bot = |clase, hojas| Extra::Botones(Botonera { clase, hojas });
        let d = |que: &str, vale: &str| Dato { que: que.into(), vale: vale.into(), ..Default::default() };
        let cuando = |que: &str, hora: i64| Dato { hora, ..d(que, "") };
        let quien = |que: &str, vale: &str, jid: &str| Dato { jid: jid.into(), ..d(que, vale) };
        // Lo que mandan los bots: cobros, pedidos, invitaciones…
        let fichas = [
            ("Va la mitad del regalo de Nubia", Hoja { rotulo: "Solicitud de pago".into(), monto: "25.000,50 COP".into(), datos: vec![quien("Se le pide a", "", YO), cuando("Vence", ya + 86400 * 3)], botones: vec![b("Pagar", Hace::Telefono)], ..Default::default() }),
            ("Gracias por tu compra", Hoja { rotulo: "Pedido".into(), estado: "En preparación".into(), monto: "61.000 COP".into(), datos: vec![d("2 × Bandeja paisa", "56.000 COP"), d("Limonada de coco", "9.000 COP"), d("Descuento", "4.000 COP"), d("Referencia", "LA14-1042")], botones: vec![b("Copiar la clave Pix", Hace::Copia("00020126-demo".into())), b("Abrir el enlace de pago", Hace::Enlace("https://pagos.ejemplo.com/1042".into()))], ..Default::default() }),
            ("", Hoja { rotulo: "Comprobante de pago".into(), estado: "Completado".into(), monto: "61.000 COP".into(), datos: vec![d("De", "Leonor P."), d("Para", "Domicilios La 14"), cuando("Fecha", ya - 86400), d("Número", "T-88213")], pie: "Lo dice el mensaje: compruébalo en tu banco".into(), botones: vec![b("Copiar el número", Hace::Copia("T-88213".into()))], ..Default::default() }),
            ("Lo que falta para la finca", Hoja { rotulo: "Cuenta dividida".into(), estado: "1 de 3".into(), monto: "90.000 COP".into(), datos: vec![quien("", "30.000 COP · pagó", &persona(0)), quien("", "30.000 COP · falta", &persona(1)), quien("", "30.000 COP · falta", YO)], ..Default::default() }),
            ("Hecha a mano, en algodón. Tallas de la S a la XL.", Hoja { rotulo: "Producto".into(), titulo: "Camiseta IDK".into(), monto: "45.000 COP".into(), datos: vec![d("Antes", "60.000 COP")], foto: Self::mini(900, 900), ancho: 900, alto: 900, clave: "demo-900x900".into(), botones: vec![b("Ver el producto", Hace::Enlace("https://ejemplo.com/camiseta".into()))], ..Default::default() }),
            ("Traigan saco, que en la terraza hace frío.", Hoja { rotulo: "Evento".into(), titulo: "Noche de películas".into(), datos: vec![cuando("Empieza", ya + 86400 * 2), cuando("Termina", ya + 86400 * 2 + 10800), d("Dónde", "Terraza de la torre B")], pie: "Di si vas desde tu teléfono".into(), botones: vec![b("Unirse", Hace::Enlace("https://call.whatsapp.com/video/demo".into()))], ..Default::default() }),
            ("Te guardamos un cupo", Hoja { rotulo: "Invitación a un grupo".into(), titulo: "Clientes de La 14".into(), datos: vec![cuando("Vence", ya + 86400 * 3)], botones: vec![b("Entrar al grupo", Hace::Entrar { grupo: CLIENTES.into(), codigo: "demo".into(), vence: ya + 86400 * 3 })], ..Default::default() }),
        ];
        // Un premio de un juego: el bot lo manda como si se cobrara a sí mismo.
        let premio = Hoja { rotulo: "Solicitud de pago".into(), monto: "110 IDK".into(), datos: vec![quien("Se le pide a", "", &j)], ..Default::default() };
        let fichas = [("🎣 Tu pesca terminó sin peces pero con una pequeña pieza de plata.\n\nGanaste *110 IDKCoins*. 🪙\nCartera: *110 IDKCoins*", premio)].into_iter().chain(fichas);
        for (texto, mut h) in fichas {
            let todo = [&if h.monto.is_empty() { h.rotulo.clone() } else { format!("{}: {}", h.rotulo, h.monto) }, &h.titulo, &texto.to_owned()].into_iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join("\n");
            h.texto = texto.into();
            pon(self, false, Tipo::Interactivo, &todo, bot(Clase::Nativo, vec![h]), &[], vec![]);
        }
        let vista = |rotulo: &str, titulo: &str, texto: &str, u: &str| Hoja { adjunta: true, rotulo: rotulo.into(), titulo: titulo.into(), texto: texto.into(), foto: Self::mini(400, 300), ancho: 100, alto: 75, botones: vec![b("Abrir", Hace::Enlace(u.into()))], ..Default::default() };
        pon(self, false, Tipo::Texto, "Mira el menú nuevo: https://ejemplo.com/menu", bot(Clase::Nativo, vec![vista("", "Menú de Domicilios La 14", "Almuerzos, asados y postres hasta las 10 p. m.", "https://ejemplo.com/menu")]), &[], vec![]);
        pon(self, false, Tipo::Texto, "Hola, soy el bot de la tienda. Escribe *menú* para empezar.", bot(Clase::Nativo, vec![vista("Anuncio", "Dos por uno los martes", "Solo en la sede de la 14", "https://promo.ejemplo.com/dos")]), &[], vec![]);
        pon(self, false, Tipo::Interactivo, "Tu pedido *#1042* ya casi sale. ¿Lo confirmas?", bot(Clase::Botones, vec![Hoja { titulo: "Domicilios La 14".into(), pie: "Responde antes de las 8 p. m.".into(), botones: vec![resp("Confirmar"), resp("Cambiar la dirección"), b("Ver el pedido", Hace::Enlace("https://ejemplo.com/pedido/1042".into())), b("Copiar el código", Hace::Copia("LA14-1042".into())), b("Pagar", Hace::Telefono)], ..Default::default() }]), &[], vec![]);
        pon(self, false, Tipo::Interactivo, "¿A qué hora te lo llevamos?", bot(Clase::Lista, vec![Hoja { botones: vec![b("Ver horas", Hace::Lista(vec![Seccion { titulo: "Hoy".into(), filas: vec![r("h6", "6 a 7 p. m.", "Quedan dos cupos"), r("h7", "7 a 8 p. m.", "")] }, Seccion { titulo: "Mañana".into(), filas: vec![r("m9", "9 a 10 a. m.", "Sin costo de envío")] }]))], ..Default::default() }]), &[], vec![]);
        let hoja = |n: u32, titulo: &str, texto: &str| Hoja { titulo: titulo.into(), texto: texto.into(), foto: Self::mini(1080, 760 + n * 7), ancho: 1080, alto: 760 + n * 7, clave: format!("demo-1080x{}", 760 + n * 7), botones: vec![b("Lo quiero", Hace::Responde(format!("p{n}"))), b("Ver más", Hace::Enlace(format!("https://ejemplo.com/{n}")))], ..Default::default() };
        pon(self, false, Tipo::Interactivo, "Lo más pedido esta semana", bot(Clase::Nativo, vec![hoja(1, "Bandeja paisa", "Con chicharrón y aguacate. $28.000"), hoja(2, "Ajiaco", "Para dos personas, con alcaparras y crema aparte. $34.000"), hoja(3, "Lechona", "Solo domingos. $22.000")]), &[], vec![]);
        let e = pon(self, false, Tipo::Encuesta, "¿Qué día hacemos la entrega?\n○ Sábado\n○ Domingo\n○ El lunes festivo", Extra::Encuesta(Encuesta { pregunta: "¿Qué día hacemos la entrega?".into(), opciones: vec!["Sábado".into(), "Domingo".into(), "El lunes festivo".into()], hasta: 1, ..Default::default() }), &[1; 32], vec![]);
        for (i, o) in [(1, 0), (3, 0), (4, 2)] {
            let _ = self.h.pon_voto(&j, &e, &persona(i), &[o], 1);
        }
        pon(self, false, Tipo::Ubicacion, "Domicilios La 14\nCarrera 14 # 85-20, Bogotá\n4.669300, -74.052100", Extra::Lugar(Lugar { lat: 4.6693, lon: -74.0521, nombre: "Domicilios La 14".into(), direccion: "Carrera 14 # 85-20, Bogotá".into(), vivo: false }), &[], vec![]);
        let tel = |v: &str, w: &str| Telefono { visto: v.into(), whatsapp: w.into() };
        pon(self, false, Tipo::Contacto, "Nico, el del domicilio, Oficina", Extra::Personas(vec![Tarjeta { nombre: "Nico, el del domicilio".into(), telefonos: vec![tel("+57 300 000 0016", "573000000016")] }, Tarjeta { nombre: "Oficina".into(), telefonos: vec![tel("601 555 0101", "")] }]), &[], vec![]);
        let html = include_str!("../recursos/rich.html");
        pon(self, false, Tipo::Interactivo, "Calculadora de propina\nCuenta\nPropina\nTotal", Extra::Html, html.as_bytes(), vec![]);
        // Como los de idkbot: uno con tabla y código, y un juego en su hoja.
        let fila = |c: [&str; 3]| (false, c.map(String::from).to_vec());
        let bloques = vec![
            Bloque::Titulo(1, "✦ IDKBOT".into()),
            Bloque::Texto("Tu inventario, *Leo*. Usa `.usar pico` o mira _todo_ en https://ejemplo.com/tienda".into()),
            Bloque::Tabla(vec![(true, vec!["Tipo".into(), "Artículo".into(), "Cantidad / restante".into()]), fila(["🎒 Consumible", "Poción de energía", "x3"]), fila(["🛠️ Herramienta", "Pico de diamante", "128 usos"]), fila(["⏳ Efecto", "🌴 Luna de miel", "2 h 15 min"])]),
            Bloque::Titulo(3, "Para programar".into()),
            Bloque::Codigo(vec![(false, "package main\n".into()), (true, "// Rich nativo en WhatsApp".into())]),
            Bloque::Raya,
            Bloque::Texto("📢 *Canal oficial:* https://ejemplo.com/canal".into()),
        ];
        let texto = bloques.iter().map(Bloque::plano).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
        pon(self, false, Tipo::Interactivo, &texto, Extra::Rico(Rico { bloques, pagina: None }), &[], vec![]);
        pon(self, false, Tipo::Interactivo, "Listo · 100 %", Extra::Rico(Rico { bloques: vec![Bloque::Estado("Listo · 100 %".into(), false)], pagina: Some("Propinas".into()) }), html.as_bytes(), vec![]);
        // Como las que hace Meta AI.
        let bloques = vec![Bloque::Texto("Aquí está tu paisaje:".into()), Bloque::Foto(Box::new(Hoja { ancho: 900, alto: 900, clave: "ab".repeat(32), ..Default::default() }))];
        pon(self, false, Tipo::Interactivo, "Aquí está tu paisaje:\nImagen", Extra::Rico(Rico { bloques, pagina: None }), &[], vec![]);
        let bloques = vec![Bloque::Texto("Aquí está animado:".into()), Bloque::Foto(Box::new(Hoja { ancho: 1280, alto: 720, clave: "cd".repeat(32), video: true, segundos: 12, ..Default::default() }))];
        pon(self, false, Tipo::Interactivo, "Aquí está animado:\nVideo", Extra::Rico(Rico { bloques, pagina: None }), &[], vec![]);
        pon(self, false, Tipo::UnaVez, "", Extra::UnaVez { que: Tipo::Imagen, estado: UnaVez::Telefono }, &[1], vec![]);
        pon(self, false, Tipo::UnaVez, "", Extra::UnaVez { que: Tipo::Video, estado: UnaVez::Telefono }, &[], vec![]);
        pon(self, false, Tipo::UnaVez, "", Extra::UnaVez { que: Tipo::Texto, estado: UnaVez::Telefono }, &[1], vec![]);
        // Stickers que responden a un enlace con foto.
        for (k, mio) in [(0, false), (1, true)] {
            let cita = Some(Cita { id: "ENLACE".into(), autor: j.clone(), texto: "https://tienda.ejemplo.com/catalogo/oficial".into(), mini: Self::mini(600, 600), ..Default::default() });
            let id = self.pon(&j, (!mio).then_some(j.as_str()), ya - 9700 + k * 20, Contenido { tipo: Tipo::Sticker, cita, medio: Some(Medio { mime: "image/webp".into(), ..Default::default() }), ..Default::default() });
            let ruta = self.dir.join("s.webp");
            let _ = std::fs::write(&ruta, STICKER);
            let _ = self.h.pon_archivo(&j, &id, &ruta);
        }
    }

    fn grupo(&mut self, chat: &str) {
        let Some(g) = self.grupos.get_mut(chat) else { return };
        g.gente.sort_by_key(|p| (!p.admin, crate::historial::sin_tildes(&p.nombre)));
        self.tx.manda(Evento::Miembros { chat: g.chat.clone(), quienes: g.gente.iter().filter(|p| !p.yo).map(|p| (p.jid.clone(), p.nombre.clone())).collect() });
        self.tx.manda(Evento::Grupo(Box::new(g.clone())));
    }
    /// Los nombres de esa gente, como los da el motor de verdad.
    fn nombra(&self, v: &[Mensaje]) {
        let jids = v.iter().flat_map(|m| m.nombra.iter().chain(m.cita.iter().flat_map(|c| &c.nombra))).map(|n| n.jid.clone());
        self.tx.manda(Evento::Nombres(jids.filter_map(|j| Some((j.clone(), self.h.visible(&j).ok()??))).collect()));
    }
    fn chats(&self) {
        if let Ok(c) = self.h.chats() {
            let j = c.iter().flat_map(|c| &c.nombra).filter_map(|n| Some((n.jid.clone(), self.h.visible(&n.jid).ok()??)));
            self.tx.manda(Evento::Nombres(j.collect()));
            self.tx.manda(Evento::Chats(c));
        }
    }
    fn estados(&self) {
        self.tx.manda(Evento::Estados(self.h.estados(ahora()).unwrap_or_default()));
    }
    /// Estados de tres personas y uno mío.
    fn con_estados(&mut self, ya: i64) {
        let dura = |c: Contenido| Contenido { expira: DURA_ESTADO as u32, ..c };
        let (mora, kenji, profe) = (persona(0), persona(3), persona(5));
        let texto = |t: &str| dura(Contenido { texto: t.into(), ..Default::default() });
        let con = |d: &mut Self, de: &str, hora: i64, tipo: Tipo, nombre: &str, datos: Vec<u8>, medio: Medio, t: &str| {
            let id = d.pon(ESTADOS, Some(de), hora, dura(Contenido { tipo, texto: t.into(), medio: Some(medio), ..Default::default() }));
            let ruta = d.dir.join(nombre);
            if !datos.is_empty() && std::fs::write(&ruta, datos).is_ok() {
                let _ = d.h.pon_archivo(ESTADOS, &id, &ruta);
            }
        };
        self.pon(ESTADOS, Some(&profe), ya - 40000, texto("Mañana no hay clase. Repasen integrales por partes, que el parcial no se corre."));
        let _ = self.h.ve_estado(&format!("DEMO{:06}", self.n));
        self.pon(ESTADOS, None, ya - 30000, texto("Exportando video, no molestar"));
        let foto = |a, b| Medio { mime: "image/jpeg".into(), ancho: a, alto: b, ..Default::default() };
        con(self, &mora, ya - 9000, Tipo::Imagen, "estado1.jpg", Self::paisaje(900, 1500), foto(900, 1500), "Llegamos al mirador 🌕");
        self.pon(ESTADOS, Some(&mora), ya - 8000, texto("Nadie me dijo que hacía tanto frío"));
        let video = std::fs::read(self.dir.join("c.mp4")).unwrap_or_default();
        con(self, &mora, ya - 7000, Tipo::Video, "estado2.mp4", video, Medio { mime: "video/mp4".into(), ancho: 1280, alto: 720, segundos: 12, ..Default::default() }, "");
        con(self, &kenji, ya - 20000, Tipo::Imagen, "estado3.jpg", vec![], foto(1000, 700), "La que no baja");
    }
    fn mensaje(&self, chat: &str, id: &str) {
        if let Ok(Some(m)) = self.h.mensaje(chat, id) {
            self.tx.manda(Evento::Mensaje(Box::new(m)));
        }
        self.chats();
    }
}

pub(crate) fn corre(dir: PathBuf, tx: Emisor, mut ordenes: cola::UnboundedReceiver<Orden>) {
    let modo = std::env::var("IDKCHAT_DEMO").unwrap_or_default();
    if modo == "vincular" {
        tx.manda(Evento::Conexion(Conexion::SinVincular { qr: Some("2@EsteQrEsDeMentira/SoloSirveParaVerLaPantalla,abcdefghijklmnopqrstuvwxyz0123456789,ABCDEFGHIJKLMNOPQRSTUVWXYZ=,demo".into()) }));
        while let Some(o) = ordenes.blocking_recv() {
            match o {
                Orden::PedirCodigo(_) => tx.manda(Evento::Codigo("DEMO1234".into())),
                Orden::Salir => break,
                _ => {}
            }
        }
        return;
    }
    let mut d = Demo { h: Historial::en_memoria().expect("base en memoria"), tx: tx.clone(), dir: dir.clone(), n: 0, grupos: Default::default(), privacidad: Privacidad { ultima: Ve::Todos, en_linea: true, lectura: true } };
    d.h.hojas = dir.join("tarjetas");
    let gente = [(3, true), (1, false), (4, false), (7, false)].map(|(i, admin)| Persona { jid: persona(i), nombre: NOMBRES[i as usize].into(), admin, creador: i == 3, yo: false });
    let tu = |admin| Persona { jid: YO.into(), nombre: "Tú".into(), admin, creador: false, yo: true };
    // Los de la comunidad: ahí no mando yo.
    for (chat, nombre, solo_admins, n) in [(AVISOS, "Avisos de Vecinos del 14", true, 14), (MASCOTAS, "Mascotas del edificio", false, 6), (PARQUEO, "Parqueaderos", false, 9)] {
        let admin = Persona { jid: ADMIN.into(), nombre: "Administración".into(), admin: true, creador: true, yo: false };
        let otros = (9..9 + n).map(|i| Persona { jid: persona(i), nombre: NOMBRES[i as usize].into(), ..Default::default() });
        d.grupos.insert(chat.into(), Grupo { chat: chat.into(), nombre: nombre.into(), solo_admins, cerrado: true, gente: [admin, tu(false)].into_iter().chain(otros).collect(), ..Default::default() });
    }
    let g = Grupo {
        chat: GRUPO.into(),
        nombre: "Proyecto final 🎬".into(),
        descripcion: "Entrega el viernes. Aquí va todo: guion, tomas y quejas.".into(),
        soy_admin: true,
        puedo_editar: true,
        puedo_agregar: true,
        aprobar: true,
        todos_agregan: true,
        esperan: vec![(persona(17), "Elena".into()), (lid(93), "Contacto sin número".into())],
        gente: gente.into_iter().chain([tu(true)]).collect(),
        ..Default::default()
    };
    d.grupos.insert(GRUPO.into(), g);
    d.h.yo = YO.into();
    d.llena(modo.parse().unwrap_or(0));
    tx.manda(Evento::Yo { jid: YO.into(), nombre: "Demo".into() });
    tx.manda(Evento::Conexion(Conexion::Conectado));
    d.chats();
    tx.manda(Evento::Contactos((0..NOMBRES.len() as u32).map(|i| (persona(i), NOMBRES[i as usize].to_owned())).chain([("573009999999@s.whatsapp.net".into(), "Zoe".into())]).collect()));
    // Lo que pasará solo dentro de un rato: respuestas y confirmaciones.
    let mut luego: VecDeque<(std::time::Instant, Orden)> = VecDeque::new();
    // Las que llegaron juntas y faltan por hacer.
    let mut seguidas: VecDeque<Orden> = VecDeque::new();
    // El historial de cada cuenta que se desvinculó, como en el de verdad.
    let mut cuentas = std::collections::HashMap::<String, Historial>::new();
    let en = |ms: u64| std::time::Instant::now() + Duration::from_millis(ms);
    // Para probar los avisos: que llegue algo pasados esos milisegundos.
    if let Some(ms) = std::env::var("IDKCHAT_LLEGA").ok().and_then(|v| v.parse::<u64>().ok()) {
        for (k, t) in ["¿Estás?", "Es que <b>necesito</b> contarte algo"].into_iter().enumerate() {
            luego.push_back((en(ms + 300 * k as u64), Orden::Texto { chat: persona(3), texto: t.into(), cita: None, menciones: vec![] }));
        }
        // Y un grupo que no para de hablar, con una mención en medio.
        for k in 0..8u64 {
            let (texto, menciones) = if k == 4 { (format!("¿y tú qué dices, @{}?", YO.split('@').next().unwrap_or_default()), vec![YO.to_owned()]) } else { (format!("mensaje {k} de muchos"), vec![]) };
            luego.push_back((en(ms + 1000 + 200 * k), Orden::Texto { chat: PANAS.into(), texto, cita: None, menciones }));
        }
        // Lo del primero se lee en el teléfono.
        luego.push_back((en(ms + 9000), Orden::Chat { chat: persona(3), cambio: Cambio::NoLeido(false) }));
    }
    loop {
        // Un programado puede estar para mañana: lo de antes no espera por él.
        luego.make_contiguous().sort_by_key(|x| x.0);
        let o = match luego.front() {
            _ if !seguidas.is_empty() => seguidas.pop_front().expect("hay una"),
            Some((t, _)) if *t <= std::time::Instant::now() => {
                let (_, o) = luego.pop_front().expect("hay uno");
                match &o {
                    Orden::Leido { chat } => {
                        for m in d.h.pagina(chat, None, 20).unwrap_or_default().into_iter().filter(|m| m.mio && m.entrega < Entrega::Leido) {
                            let sig = Entrega::de(m.entrega as i64 + 1);
                            let _ = d.h.entrega(chat, &m.id, sig);
                            d.mensaje(chat, &m.id);
                        }
                    }
                    // Se escribió el código en el teléfono.
                    Orden::PedirCodigo(numero) if d.h.yo.is_empty() => {
                        let yo = format!("{numero}@s.whatsapp.net");
                        d.h = cuentas.remove(&yo).unwrap_or_else(|| Historial::en_memoria().expect("base en memoria"));
                        d.h.yo.clone_from(&yo);
                        tx.manda(Evento::Yo { jid: yo, nombre: "Demo".into() });
                        tx.manda(Evento::Conexion(Conexion::Conectado));
                        d.chats();
                    }
                    Orden::Chat { chat, cambio } => {
                        let _ = d.h.aplica(chat, cambio);
                        d.chats();
                    }
                    Orden::Miembros { chat } => {
                        let _ = d.h.nombra(&lid(TARDE), "Tatiana (tarde)", Origen::Perfil);
                        d.nombra(&d.h.pagina(chat, None, 60).unwrap_or_default());
                        d.chats();
                    }
                    Orden::Escribiendo { chat, si } => {
                        let nombre = d.h.nombre(chat).unwrap_or_default();
                        d.tx.manda(Evento::Escribiendo { chat: chat.clone(), autor: nombre, si: *si });
                    }
                    Orden::Texto { chat, texto, menciones, .. } => {
                        let grupo = chat.ends_with("@g.us");
                        let quien = if texto == DICE_META { META.to_owned() } else if grupo { persona(3) } else { chat.clone() };
                        let id = d.pon(chat, Some(&quien), ahora(), Contenido { texto: texto.clone(), nombra: Some(menciones.clone()), ..Default::default() });
                        let _ = d.h.suma_sin_leer(chat);
                        d.mensaje(chat, &id);
                        let Ok(Some(m)) = d.h.mensaje(chat, &id) else { continue };
                        if !d.h.silenciado(chat).unwrap_or(false) {
                            tx.manda(Evento::Nuevo {
                                chat: chat.clone(),
                                titulo: d.h.nombre(chat).unwrap_or_default(),
                                autor: if grupo { d.h.nombre(&quien).unwrap_or_default() } else { String::new() },
                                quien,
                                texto: texto.clone(),
                                por: d.h.por(&m).unwrap_or_default(),
                                interes: d.h.interes(chat).unwrap_or_default(),
                                nombra: m.nombra,
                            });
                        }
                    }
                    // La hora de un programado, o que cambió la lista.
                    Orden::Programados => {
                        let (salen, tarde, proximo) = d.h.les_toca(ahora(), true).unwrap_or_default();
                        for p in salen {
                            let _ = d.h.saca_programado(p.n);
                            let id = d.pon(&p.chat, None, ahora(), Contenido { texto: p.texto, nombra: Some(p.menciones), ..Default::default() });
                            d.mensaje(&p.chat, &id);
                        }
                        tx.manda(Evento::Programados(d.h.programados().unwrap_or_default()));
                        for p in tarde {
                            tx.manda(Evento::Atrasado(p));
                        }
                        luego.retain(|x| !matches!(x.1, Orden::Programados));
                        if let Some(p) = proximo {
                            luego.push_back((en((p - ahora()).max(0) as u64 * 1000), Orden::Programados));
                        }
                    }
                    _ => {}
                }
                continue;
            }
            _ => match ordenes.try_recv() {
                Ok(o) => o,
                Err(cola::error::TryRecvError::Disconnected) => break,
                Err(_) if luego.is_empty() => match ordenes.blocking_recv() {
                    Some(o) => o,
                    None => break,
                },
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(15));
                    continue;
                }
            },
        };
        let (o, a_todos) = if let Orden::ATodos { que, gente } = o { (*que, gente) } else { (o, vec![]) };
        match o {
            Orden::Salir => break,
            Orden::Medios { chat } => {
                let mensajes = d.h.medios(&chat).unwrap_or_default();
                tx.manda(Evento::Medios { chat, mensajes });
            }
            Orden::Abrir { chat } | Orden::PedirAlTelefono { chat } => {
                let v = d.h.pagina(&chat, None, 60).unwrap_or_default();
                if chat == PANAS {
                    d.nombra(&v);
                    luego.push_back((en(1500), Orden::Miembros { chat: chat.clone() }));
                }
                let n = (0..NOMBRES.len() as u32).map(|i| (persona(i), NOMBRES[i as usize].to_owned())).chain([(YO.to_owned(), "Tú".to_owned())]).collect();
                tx.manda(Evento::Nombres(n));
                tx.manda(Evento::Pagina { chat, hay_mas: v.len() == 60, mensajes: v, anteriores: false });
            }
            Orden::Anteriores { chat, antes_de } => {
                let v = d.h.pagina(&chat, Some((antes_de.0, &antes_de.1)), 60).unwrap_or_default();
                tx.manda(Evento::Pagina { chat, hay_mas: v.len() == 60, mensajes: v, anteriores: true });
            }
            Orden::Texto { chat, texto, cita, mut menciones } => {
                menciones.extend_from_slice(&a_todos);
                let cita = cita.and_then(|i| d.h.mensaje(&chat, &i).ok().flatten()).map(|m| Cita { id: m.id, autor: m.autor, texto: if m.texto.is_empty() { m.tipo.resumen().into() } else { m.texto }, dichos: Some(m.nombra.iter().map(Nombrado::escrito).collect()), ..Default::default() });
                let a_meta = chat == META || menciones.iter().any(|j| j == META) || cita.as_ref().is_some_and(|c| c.autor == META);
                let responde = if a_meta { DICE_META } else { "Esto es una demostración: nadie lo va a leer, pero se ve bonito" };
                d.n += 1;
                let id = format!("DEMO{:06}", d.n);
                let _ = d.h.guarda(&Nuevo { chat: chat.clone(), id: id.clone(), autor: YO.into(), mio: true, hora: ahora(), entrega: Entrega::Pendiente, contenido: Contenido { texto, cita, nombra: Some(menciones), a_todos: !a_todos.is_empty(), ..Default::default() } });
                d.mensaje(&chat, &id);
                for (ms, o) in [
                    (180, Orden::Leido { chat: chat.clone() }),
                    (500, Orden::Leido { chat: chat.clone() }),
                    (900, Orden::Leido { chat: chat.clone() }),
                    (1000, Orden::Escribiendo { chat: chat.clone(), si: true }),
                    (2400, Orden::Escribiendo { chat: chat.clone(), si: false }),
                    (2410, Orden::Texto { chat, texto: responde.into(), cita: None, menciones: vec![] }),
                ] {
                    luego.push_back((en(ms), o));
                }
            }
            o @ (Orden::TextoUnaVez { .. } | Orden::ArchivoUnaVez { .. }) => {
                let (chat, que) = match o {
                    Orden::ArchivoUnaVez { chat, voz: None, ruta, .. } => (chat, if image::image_dimensions(ruta).is_ok() { Tipo::Imagen } else { Tipo::Video }),
                    Orden::ArchivoUnaVez { chat, .. } => (chat, Tipo::Voz),
                    Orden::TextoUnaVez { chat, .. } => (chat, Tipo::Texto),
                    _ => continue,
                };
                d.n += 1;
                let id = format!("DEMO{:06}", d.n);
                let extra = Extra::UnaVez { que, estado: UnaVez::Telefono };
                let _ = d.h.guarda(&Nuevo { chat: chat.clone(), id: id.clone(), autor: YO.into(), mio: true, hora: ahora(), entrega: Entrega::Pendiente, contenido: Contenido { tipo: Tipo::UnaVez, extra, ..Default::default() } });
                d.mensaje(&chat, &id);
                luego.extend([180, 500, 900].map(|ms| (en(ms), Orden::Leido { chat: chat.clone() })));
            }
            Orden::Archivo { chat, ruta, texto, mut menciones, .. } => {
                menciones.extend_from_slice(&a_todos);
                let (a, b) = image::image_dimensions(&ruta).unwrap_or((0, 0));
                let tipo = if a > 0 { Tipo::Imagen } else { Tipo::Documento };
                let id = d.pon(&chat, None, ahora(), Contenido { tipo, texto, nombra: Some(menciones), a_todos: !a_todos.is_empty(), medio: Some(Medio { ancho: a, alto: b, nombre: ruta.file_name().map(|n| n.to_string_lossy().into()).unwrap_or_default(), ..Default::default() }), ..Default::default() });
                let _ = d.h.pon_archivo(&chat, &id, &ruta);
                d.mensaje(&chat, &id);
            }
            Orden::Album { chat, rutas, texto, cita, menciones } => {
                let padre = format!("ALBUM{:06}", d.n);
                if let Some(m) = cita.and_then(|i| d.h.mensaje(&chat, &i).ok().flatten()) {
                    let _ = d.h.pon_padre(&chat, &padre, &Cita { id: m.id, autor: m.autor, texto: if m.texto.is_empty() { m.tipo.resumen().into() } else { m.texto }, ..Default::default() });
                }
                for (i, ruta) in rutas.into_iter().enumerate() {
                    let (a, b) = image::image_dimensions(&ruta).unwrap_or((0, 0));
                    let mut c = Contenido { tipo: if a > 0 { Tipo::Imagen } else { Tipo::Video }, medio: Some(Medio { ancho: a, alto: b, ..Default::default() }), album: padre.clone(), ..Default::default() };
                    if i == 0 {
                        let nombra = menciones.iter().chain(&a_todos).cloned().collect();
                        (c.texto, c.nombra, c.a_todos) = (texto.clone(), Some(nombra), !a_todos.is_empty());
                    }
                    let id = d.pon(&chat, None, ahora(), c);
                    let _ = d.h.pon_archivo(&chat, &id, &ruta);
                    d.mensaje(&chat, &id);
                }
            }
            Orden::Reaccionar { chat, id, emoji } => {
                let _ = d.h.reacciona(&chat, &id, YO, &emoji);
                d.mensaje(&chat, &id);
            }
            Orden::EliminarParaTodos { chat, id } => {
                let _ = d.h.elimina(&chat, &id);
                d.mensaje(&chat, &id);
            }
            Orden::Descargar { chat, id } => match d.h.mensaje(&chat, &id).ok().flatten().and_then(|m| m.archivo) {
                Some(archivo) => tx.manda(Evento::Descargado { chat, id, archivo }),
                None => tx.manda(Evento::DescargaFallida { chat, id, motivo: "La demostración no tiene este archivo".into() }),
            },
            Orden::Leido { chat } => {
                if d.h.pon_sin_leer(&chat, 0) == Ok(true) {
                    d.chats();
                }
            }
            Orden::Chats => d.chats(),
            Orden::Estados => d.estados(),
            Orden::EstadoVisto { id } => {
                let _ = d.h.ve_estado(&id);
                d.estados();
            }
            Orden::Chat { chat, cambio } => {
                let _ = d.h.aplica(&chat, &cambio);
                if let Cambio::Vaciar { hasta } | Cambio::Eliminar { hasta } = cambio {
                    tx.manda(Evento::Vaciado { chat, hasta, eliminado: matches!(cambio, Cambio::Eliminar { .. }) });
                }
                d.chats();
            }
            Orden::Desvincular => {
                let h = std::mem::replace(&mut d.h, Historial::en_memoria().expect("base en memoria"));
                cuentas.insert(h.yo.clone(), h);
                luego.clear();
                tx.manda(Evento::Chats(vec![]));
                tx.manda(Evento::Conexion(Conexion::SinVincular { qr: Some("2@EsteQrEsDeMentira,demo".into()) }));
            }
            Orden::PedirCodigo(n) => {
                tx.manda(Evento::Codigo("DEMO1234".into()));
                luego.push_back((en(300), Orden::PedirCodigo(n.chars().filter(char::is_ascii_digit).collect())));
            }
            Orden::Destacar { chat, id, si } => {
                let _ = d.h.destaca(&chat, &id, si);
                d.mensaje(&chat, &id);
            }
            Orden::Destacados => tx.manda(Evento::Destacados(d.h.destacados().unwrap_or_default())),
            Orden::Transcrito { chat, id, texto } => {
                let _ = d.h.pon_transcrito(&chat, &id, &texto);
                d.mensaje(&chat, &id);
            }
            Orden::Programar { chat, texto, cita, menciones, hora } => {
                let _ = d.h.programa(&Programado { chat, texto, cita, menciones, hora, ..Default::default() });
                luego.push_front((en(0), Orden::Programados));
            }
            Orden::Programado { n, que } => {
                let p = d.h.programados().unwrap_or_default().into_iter().find(|p| p.n == n);
                match que {
                    ConProgramado::Mueve(hora) => drop(d.h.mueve_programado(n, hora)),
                    ConProgramado::Cancela => drop(d.h.saca_programado(n)),
                    ConProgramado::EnviaYa => {
                        if let Some(p) = p.filter(|_| d.h.saca_programado(n) == Ok(true)) {
                            let id = d.pon(&p.chat, None, ahora(), Contenido { texto: p.texto, nombra: Some(p.menciones), ..Default::default() });
                            d.mensaje(&p.chat, &id);
                        }
                    }
                }
                luego.push_front((en(0), Orden::Programados));
            }
            Orden::Programados => luego.push_front((en(0), Orden::Programados)),
            Orden::Fondo { chat, fondo } => {
                let _ = d.h.pon_fondo(&chat, fondo.as_deref());
                d.chats();
            }
            Orden::Interes { chat, interes } => {
                let _ = d.h.pon_interes(&chat, interes);
                d.chats();
            }
            Orden::Voz { chat, ruta, segundos, onda, .. } => {
                let id = d.pon(&chat, None, ahora(), Contenido { tipo: Tipo::Voz, medio: Some(Medio { segundos, onda, mime: "audio/ogg".into(), ..Default::default() }), ..Default::default() });
                let _ = d.h.pon_archivo(&chat, &id, &ruta);
                d.mensaje(&chat, &id);
            }
            Orden::Sticker { chat, ruta, .. } => {
                let id = d.pon(&chat, None, ahora(), Contenido { tipo: Tipo::Sticker, medio: Some(Medio { segundos: std::fs::read(crate::sonido_de(&ruta)).map_or(0, |d| crate::modelo::dura_ogg(&d).unwrap_or(1)), ..Default::default() }), ..Default::default() });
                let _ = d.h.pon_archivo(&chat, &id, &ruta);
                d.mensaje(&chat, &id);
            }
            Orden::Editar { chat, id, texto, menciones } => {
                let _ = d.h.edita(&chat, &id, &texto, &menciones);
                d.mensaje(&chat, &id);
            }
            Orden::Reenviar { chat, id, a } => {
                if let Ok(Some(m)) = d.h.mensaje(&chat, &id) {
                    for c in a {
                        let n = d.pon(&c, None, ahora(), Contenido { a_todos: !a_todos.is_empty(), nombra: Some(a_todos.clone()), tipo: m.tipo, texto: m.texto.clone(), medio: m.medio.clone(), ..Default::default() });
                        if let Some(r) = &m.archivo {
                            let _ = d.h.pon_archivo(&c, &n, r);
                        }
                        d.mensaje(&c, &n);
                    }
                }
            }
            Orden::ReenviarAlbum { chat, ids, a } => {
                for c in a {
                    let padre = format!("ALBUM{:06}", d.n);
                    let v: Vec<Mensaje> = ids.iter().filter_map(|i| d.h.mensaje(&chat, i).ok().flatten()).collect();
                    for m in v {
                        let n = d.pon(&c, None, ahora(), Contenido { tipo: m.tipo, texto: m.texto, medio: m.medio, mini: m.mini, album: padre.clone(), ..Default::default() });
                        if let Some(r) = &m.archivo {
                            let _ = d.h.pon_archivo(&c, &n, r);
                        }
                        d.mensaje(&c, &n);
                    }
                }
            }
            Orden::Varias(v) => seguidas.extend(v),
            Orden::AbrirEn { chat, id } => {
                let id = d.h.visto_en(&chat, &id).unwrap_or(id);
                if let Ok(Some((v, hay_antes, hay_despues))) = d.h.alrededor(&chat, &id) {
                    tx.manda(Evento::PaginaEn { chat, id, mensajes: v, hay_antes, hay_despues });
                }
            }
            Orden::Siguientes { chat, despues_de } => {
                let v = d.h.siguientes(&chat, (despues_de.0, &despues_de.1), 60).unwrap_or_default();
                tx.manda(Evento::Despues { chat, hay_mas: v.len() == 60, mensajes: v });
            }
            Orden::Buscar { texto, chat } => {
                let v = d.h.busca(&texto, chat.as_deref()).unwrap_or_default();
                tx.manda(Evento::Resultados { texto, chat, mensajes: v });
            }
            Orden::Miembros { chat } | Orden::Grupo { chat } => d.grupo(&chat),
            Orden::CreaGrupo { nombre, gente } => {
                d.n += 1;
                let chat = format!("12000000009{:05}@g.us", d.n);
                let _ = d.h.nombra(&chat, &nombre, Origen::Guardado);
                let _ = d.h.toca(&chat, ahora());
                let otros = gente.into_iter().map(|jid| Persona { nombre: d.h.nombre(&jid).unwrap_or_default(), jid, ..Default::default() });
                let gente = [Persona { jid: YO.into(), nombre: "Tú".into(), admin: true, creador: true, yo: true }].into_iter().chain(otros).collect();
                d.grupos.insert(chat.clone(), Grupo { chat: chat.clone(), nombre, soy_admin: true, puedo_editar: true, puedo_agregar: true, todos_agregan: true, gente, ..Default::default() });
                d.chats();
                tx.manda(Evento::ChatListo { jid: chat });
            }
            Orden::CambiaGrupo { chat, cambio } => {
                let Some(g) = d.grupos.get_mut(&chat) else { continue };
                match cambio {
                    CambioGrupo::Nombre(n) => {
                        let _ = d.h.nombra(&chat, &n, Origen::Guardado);
                        g.nombre = n;
                    }
                    CambioGrupo::Foto(archivo) => tx.manda(Evento::Foto { jid: chat.clone(), archivo }),
                    CambioGrupo::Descripcion(t) => g.descripcion = t,
                    CambioGrupo::SoloAdmins(si) => g.solo_admins = si,
                    CambioGrupo::Cerrado(si) => g.cerrado = si,
                    CambioGrupo::TodosAgregan(si) => g.todos_agregan = si,
                    CambioGrupo::Aprobar(si) => g.aprobar = si,
                    CambioGrupo::Temporal(s) => g.temporal = s,
                    CambioGrupo::Entra(v, si) => {
                        let (salen, quedan) = std::mem::take(&mut g.esperan).into_iter().partition(|x| v.contains(&x.0));
                        g.esperan = quedan;
                        let salen: Vec<(String, String)> = salen;
                        g.gente.extend(salen.into_iter().filter(|_| si).map(|(jid, nombre)| Persona { jid, nombre, ..Default::default() }));
                    }
                    CambioGrupo::Agregar(v) => g.gente.extend(v.into_iter().map(|jid| Persona { nombre: d.h.nombre(&jid).unwrap_or_default(), jid, ..Default::default() })),
                    CambioGrupo::Sacar(q) => g.gente.retain(|p| p.jid != q),
                    CambioGrupo::Admin(q, si) => g.gente.iter_mut().filter(|p| p.jid == q).for_each(|p| p.admin = si),
                    CambioGrupo::Enlace { nuevo } => tx.manda(Evento::Enlace { enlace: format!("https://chat.whatsapp.com/DEMO{}", if nuevo { "nuevo" } else { "" }) }),
                    CambioGrupo::Salir => {
                        g.gente.retain(|p| !p.yo);
                        let _ = d.h.pon_marca(&chat, crate::historial::FUERA, true);
                    }
                }
                d.grupo(&chat);
                d.chats();
            }
            Orden::FotoHoja { chat, id, hoja } => {
                let Some(m) = d.h.mensaje(&chat, &id).ok().flatten() else { continue };
                let v = m.extra.hojas();
                let Some(j) = v.get(hoja).filter(|j| !j.clave.is_empty()) else { continue };
                let _ = crate::crear_privada(&d.h.hojas);
                let a = d.h.archivo_hoja(j);
                let _ = std::fs::write(a.with_extension("jpg"), Demo::paisaje(j.ancho, j.alto));
                if j.video {
                    let _ = std::fs::copy(d.dir.join("c.mp4"), a);
                }
                if let Ok(Some(m)) = d.h.mensaje(&chat, &id) {
                    tx.manda(Evento::Mensaje(Box::new(m)));
                }
            }
            Orden::Comunidad { jid } => {
                let g = |j: &str, nombre: &str, n| Subgrupo { jid: j.into(), nombre: nombre.into(), cuantos: Some(n), estoy: d.h.comunidad(j).ok().flatten().is_some() };
                let v = vec![g(AVISOS, "Vecinos del 14", 16), g(MASCOTAS, "Mascotas del edificio", 8), g(PARQUEO, "Parqueaderos", 11), g(BICIS, "Bicicletas", 23), g(TRASTEOS, "Trasteos y objetos perdidos en el sótano", 5)];
                tx.manda(Evento::Comunidad { grupos: (jid == COMUNIDAD).then_some(v), jid });
            }
            Orden::EntraEnComunidad { grupo, nombre, .. } => {
                let _ = d.h.nombra(&grupo, &nombre, Origen::Guardado);
                let _ = d.h.toca(&grupo, ahora());
                let mut v = vec![(COMUNIDAD.to_owned(), Puesto::Padre), (AVISOS.into(), Puesto::Avisos { de: COMUNIDAD.into() })];
                v.extend([MASCOTAS, PARQUEO, BICIS, TRASTEOS].into_iter().filter(|j| *j == grupo || d.h.comunidad(j).ok().flatten().is_some()).map(|j| (j.to_owned(), Puesto::Grupo { de: COMUNIDAD.into() })));
                let _ = d.h.pon_comunidades(&v);
                d.chats();
                tx.manda(Evento::ComunidadCambio);
                tx.manda(Evento::ChatListo { jid: grupo });
            }
            Orden::Invitacion { codigo } if codigo.starts_with("DEMO") => tx.manda(Evento::ChatListo { jid: GRUPO.into() }),
            Orden::Invitacion { codigo } => tx.manda(Evento::Invitacion(Box::new(Invitacion {
                codigo,
                nombre: "Clientes de La 14".into(),
                descripcion: "Promociones y pedidos.\nSin cadenas, por favor.".into(),
                cuantos: 214,
                aprobar: false,
            }))),
            Orden::Entrar { .. } | Orden::EntraConEnlace { .. } => {
                let _ = d.h.nombra(CLIENTES, "Clientes de La 14", Origen::Guardado);
                let _ = d.h.toca(CLIENTES, ahora());
                d.chats();
                tx.manda(Evento::ChatListo { jid: CLIENTES.into() });
            }
            Orden::Pulsar { chat, id, hoja, boton, fila } => {
                let Some(m) = d.h.mensaje(&chat, &id).ok().flatten() else { continue };
                let Extra::Botones(b) = &m.extra else { continue };
                let texto = match (b.hojas.get(hoja).and_then(|h| h.botones.get(boton)), fila) {
                    (Some(Boton { hace: Hace::Lista(s), .. }), Some((i, j))) => s[i].filas[j].titulo.clone(),
                    (Some(b), None) => b.texto.clone(),
                    _ => continue,
                };
                let cita = Some(Cita { id, autor: m.autor, texto: m.texto, ..Default::default() });
                let id = d.pon(&chat, None, ahora(), Contenido { texto, cita, ..Default::default() });
                d.mensaje(&chat, &id);
            }
            Orden::Votar { chat, id, opciones } => {
                let _ = d.h.pon_voto(&chat, &id, YO, &opciones, ahora() * 1000);
                d.mensaje(&chat, &id);
            }
            Orden::Html { chat, id } => {
                if let Some(html) = d.h.reserva(&chat, &id).ok().flatten().and_then(|b| String::from_utf8(b).ok()) {
                    tx.manda(Evento::Html { chat, id, html });
                }
            }
            Orden::AbrirUnaVez { chat, id } => {
                let que = d.h.mensaje(&chat, &id).ok().flatten().map(|m| m.extra);
                if d.h.abierto(&chat, &id) == Ok(true) {
                    if matches!(que, Some(Extra::UnaVez { que: Tipo::Texto, .. })) {
                        d.mensaje(&chat, &id);
                        tx.manda(Evento::TextoUnaVez { chat, id, texto: "El regalo de Vale está en el clóset, detrás de las cobijas.\n\n¡No le digas nada!".into() });
                    } else {
                        let archivo = dir.join("vistas").join(format!("{id}.jpg"));
                        let _ = std::fs::write(&archivo, Demo::paisaje(800, 1000));
                        d.mensaje(&chat, &id);
                        tx.manda(Evento::UnaVez { chat, id, tipo: Tipo::Imagen, archivo });
                    }
                }
            }
            Orden::ChatDe { jid } => tx.manda(Evento::ChatListo { jid }),
            Orden::NuevoChat { numero } => tx.manda(Evento::ChatListo { jid: format!("{numero}@s.whatsapp.net") }),
            Orden::Stickers => tx.manda(Evento::Stickers(d.h.stickers().unwrap_or_default())),
            Orden::GuardarSticker { chat, id } => {
                if let Some(a) = d.h.mensaje(&chat, &id).ok().flatten().and_then(|m| m.archivo) {
                    let _ = d.h.usa_sticker(&a, ahora());
                    tx.manda(Evento::Stickers(d.h.stickers().unwrap_or_default()));
                    tx.manda(Evento::Aviso("Sticker guardado".into()));
                }
            }
            Orden::QuitarSticker { ruta } => {
                let _ = d.h.quita_sticker(&ruta);
                tx.manda(Evento::Stickers(d.h.stickers().unwrap_or_default()));
            }
            Orden::Foto { jid } | Orden::FotoGrande { jid } if (0..NOMBRES.len() as u32).any(|i| i % 4 != 2 && persona(i) == jid) => {
                let i = (0..NOMBRES.len() as u32).find(|i| persona(*i) == jid).unwrap_or(0);
                let archivo = dir.join(format!("cara{i}.jpg"));
                if std::fs::write(&archivo, Demo::cara(i)).is_ok() {
                    tx.manda(Evento::Foto { jid: jid.clone(), archivo: archivo.clone() });
                    tx.manda(Evento::FotoGrande { jid, archivo });
                }
            }
            o @ (Orden::Privacidad | Orden::PonPrivacidad(_)) => {
                match o {
                    Orden::PonPrivacidad(CambioPrivacidad::Ultima(v)) => d.privacidad.ultima = v,
                    Orden::PonPrivacidad(CambioPrivacidad::EnLinea(si)) => d.privacidad.en_linea = si,
                    Orden::PonPrivacidad(CambioPrivacidad::Lectura(si)) => d.privacidad.lectura = si,
                    _ => {}
                }
                tx.manda(Evento::Privacidad(Some(d.privacidad)));
            }
            // Aquí no hay a dónde conectarse: solo se ve el ir y venir.
            Orden::ComoAndroid(_) => {
                tx.manda(Evento::Conexion(Conexion::Conectando));
                tx.manda(Evento::Conexion(Conexion::Conectado));
            }
            _ => {}
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
