//! Base local (SQLite). Es de esta app: la del IDKChat de Electron solo se
//! lee, para importarla, y nunca se modifica.

use crate::decodifica::{self, Contenido, Decodificado, nombrados, recorta};
use crate::especial::{Extra, Hoja, UnaVez};
use crate::modelo::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use whatsapp_rust::prelude::protobuf_codec;

pub type Res<T> = rusqlite::Result<T>;

/// Señales de `marcas`.
pub const NO_LEIDO: &str = "no_leido";
pub const FUERA: &str = "fuera";
/// Grupos donde Meta AI es integrante.
pub const CON_META_AI: &str = "con_meta_ai";
/// Aquí hubo mensajes: se queda en la lista aunque se vacíe.
const HUBO: &str = "hubo";
const SOLO_MENCIONES: &str = "solo_menciones";
const SIN_AVISOS: &str = "sin_avisos";

const ESQUEMA: &str = "
CREATE TABLE IF NOT EXISTS mensajes(
  chat TEXT NOT NULL, id TEXT NOT NULL, autor TEXT NOT NULL, mio INTEGER NOT NULL,
  hora INTEGER NOT NULL, tipo TEXT NOT NULL, texto TEXT NOT NULL, medio TEXT, cita TEXT,
  editado INTEGER NOT NULL DEFAULT 0, entrega INTEGER NOT NULL DEFAULT 2,
  caduca INTEGER NOT NULL DEFAULT 0, mini BLOB, crudo BLOB, archivo TEXT,
  PRIMARY KEY(chat,id)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS mensajes_hora ON mensajes(chat,hora,id);
CREATE INDEX IF NOT EXISTS mensajes_caduca ON mensajes(caduca) WHERE caduca>0;
CREATE TABLE IF NOT EXISTS chats(
  jid TEXT PRIMARY KEY, hora INTEGER NOT NULL DEFAULT 0, sin_leer INTEGER NOT NULL DEFAULT 0,
  fijado INTEGER NOT NULL DEFAULT 0, silenciado INTEGER NOT NULL DEFAULT 0,
  archivado INTEGER NOT NULL DEFAULT 0, temporal INTEGER NOT NULL DEFAULT 0, envio TEXT) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS nombres(jid TEXT PRIMARY KEY, nombre TEXT NOT NULL, origen INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS alias(lid TEXT PRIMARY KEY, pn TEXT NOT NULL) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS alias_pn ON alias(pn);
CREATE TABLE IF NOT EXISTS reacciones(
  chat TEXT NOT NULL, id TEXT NOT NULL, autor TEXT NOT NULL, emoji TEXT NOT NULL,
  PRIMARY KEY(chat,id,autor)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS eliminados(chat TEXT NOT NULL, id TEXT NOT NULL, PRIMARY KEY(chat,id)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS marcas(chat TEXT NOT NULL, que TEXT NOT NULL, PRIMARY KEY(chat,que)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS fotos(jid TEXT PRIMARY KEY, hora INTEGER NOT NULL, archivo TEXT) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS stickers(ruta TEXT PRIMARY KEY, usado INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS extras(chat TEXT NOT NULL, id TEXT NOT NULL, datos TEXT NOT NULL, reserva BLOB, PRIMARY KEY(chat,id));
CREATE TABLE IF NOT EXISTS votos(
  chat TEXT NOT NULL, id TEXT NOT NULL, quien TEXT NOT NULL, opciones TEXT NOT NULL, hora INTEGER NOT NULL,
  PRIMARY KEY(chat,id,quien)) WITHOUT ROWID;
CREATE TRIGGER IF NOT EXISTS extras_quita AFTER DELETE ON mensajes BEGIN
  DELETE FROM extras WHERE chat=old.chat AND id=old.id; DELETE FROM votos WHERE chat=old.chat AND id=old.id; END;
CREATE TRIGGER IF NOT EXISTS extras_elimina AFTER UPDATE OF tipo ON mensajes WHEN new.tipo='eliminado' BEGIN
  DELETE FROM extras WHERE chat=old.chat AND id=old.id; DELETE FROM votos WHERE chat=old.chat AND id=old.id; END;
CREATE TRIGGER IF NOT EXISTS extras_muda AFTER UPDATE OF chat ON mensajes BEGIN
  UPDATE OR REPLACE extras SET chat=new.chat WHERE chat=old.chat AND id=old.id;
  UPDATE OR REPLACE votos SET chat=new.chat WHERE chat=old.chat AND id=old.id; END;
CREATE TABLE IF NOT EXISTS menciones(chat TEXT NOT NULL, id TEXT NOT NULL, quienes TEXT NOT NULL, todos INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(chat,id)) WITHOUT ROWID;
CREATE TRIGGER IF NOT EXISTS menciones_quita AFTER DELETE ON mensajes BEGIN DELETE FROM menciones WHERE chat=old.chat AND id=old.id; END;
CREATE TRIGGER IF NOT EXISTS menciones_elimina AFTER UPDATE OF tipo ON mensajes WHEN new.tipo='eliminado' BEGIN DELETE FROM menciones WHERE chat=old.chat AND id=old.id; END;
CREATE TRIGGER IF NOT EXISTS menciones_muda AFTER UPDATE OF chat ON mensajes BEGIN UPDATE OR REPLACE menciones SET chat=new.chat WHERE chat=old.chat AND id=old.id; END;
CREATE TABLE IF NOT EXISTS anotados(
  chat TEXT NOT NULL, id TEXT NOT NULL, destacado INTEGER NOT NULL DEFAULT 0, transcrito TEXT NOT NULL DEFAULT '',
  PRIMARY KEY(chat,id)) WITHOUT ROWID;
CREATE TRIGGER IF NOT EXISTS anotados_quita AFTER DELETE ON mensajes BEGIN DELETE FROM anotados WHERE chat=old.chat AND id=old.id; END;
CREATE TRIGGER IF NOT EXISTS anotados_elimina AFTER UPDATE OF tipo ON mensajes WHEN new.tipo='eliminado' BEGIN DELETE FROM anotados WHERE chat=old.chat AND id=old.id; END;
CREATE TRIGGER IF NOT EXISTS anotados_muda AFTER UPDATE OF chat ON mensajes BEGIN UPDATE OR REPLACE anotados SET chat=new.chat WHERE chat=old.chat AND id=old.id; END;
-- De qué álbum es cada foto. Lo que las une no es un mensaje que se vea: su
-- fila, sin padre, solo guarda a qué responde el álbum.
CREATE TABLE IF NOT EXISTS albumes(
  chat TEXT NOT NULL, id TEXT NOT NULL, padre TEXT NOT NULL DEFAULT '', lugar INTEGER NOT NULL DEFAULT 0, cita TEXT,
  PRIMARY KEY(chat,id)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS albumes_padre ON albumes(chat,padre,lugar);
CREATE TRIGGER IF NOT EXISTS albumes_quita AFTER DELETE ON mensajes BEGIN
  DELETE FROM albumes WHERE chat=old.chat AND id IN (SELECT padre FROM albumes WHERE chat=old.chat AND id=old.id)
    AND NOT EXISTS(SELECT 1 FROM albumes h WHERE h.chat=old.chat AND h.padre=albumes.id AND h.id<>old.id);
  DELETE FROM albumes WHERE chat=old.chat AND id=old.id; END;
CREATE TRIGGER IF NOT EXISTS albumes_elimina AFTER UPDATE OF tipo ON mensajes WHEN new.tipo='eliminado' BEGIN
  DELETE FROM albumes WHERE chat=old.chat AND id IN (SELECT padre FROM albumes WHERE chat=old.chat AND id=old.id)
    AND NOT EXISTS(SELECT 1 FROM albumes h WHERE h.chat=old.chat AND h.padre=albumes.id AND h.id<>old.id);
  DELETE FROM albumes WHERE chat=old.chat AND id=old.id; END;
CREATE TRIGGER IF NOT EXISTS albumes_muda AFTER UPDATE OF chat ON mensajes BEGIN
  UPDATE OR REPLACE albumes SET chat=new.chat WHERE chat=old.chat AND id IN (SELECT padre FROM albumes WHERE chat=old.chat AND id=old.id);
  UPDATE OR REPLACE albumes SET chat=new.chat WHERE chat=old.chat AND id=old.id; END;
CREATE TABLE IF NOT EXISTS programados(
  n INTEGER PRIMARY KEY AUTOINCREMENT, chat TEXT NOT NULL, texto TEXT NOT NULL, menciones TEXT NOT NULL,
  cita TEXT, hora INTEGER NOT NULL, tarde INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS comunidades(chat TEXT PRIMARY KEY, padre TEXT NOT NULL, que TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS ajustes(clave TEXT PRIMARY KEY, valor TEXT NOT NULL) WITHOUT ROWID;
";

/// El grupo de avisos se llama igual que su comunidad: así se distinguen.
fn avisos_de(comunidad: &str) -> String {
    format!("Avisos de {comunidad}")
}

/// Con las dos señales (al unir dos chats), gana la que menos calla.
fn interes_de(menciones: bool, nada: bool) -> Interes {
    match (menciones, nada) {
        (true, _) => Interes::Menciones,
        (_, true) => Interes::Nada,
        _ => Interes::Todo,
    }
}

/// De dónde salió un nombre: uno mejor reemplaza a uno peor.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Origen {
    Importado = 0,
    /// El que la persona se puso.
    Perfil = 1,
    Historial = 2,
    /// Contacto guardado en el teléfono o asunto del grupo.
    Guardado = 3,
}

/// Un mensaje listo para guardar.
pub struct Nuevo {
    pub chat: String,
    pub id: String,
    pub autor: String,
    pub mio: bool,
    pub hora: i64,
    pub entrega: Entrega,
    pub contenido: Contenido,
}

pub struct Historial {
    db: Connection,
    /// Mi JID, para saber qué reacción es la mía.
    pub yo: String,
    /// Lo de una sola vista que falta abrir: cómo bajarlo. No toca el disco.
    una_vez: RefCell<HashMap<(String, String), Vec<u8>>>,
    /// La carpeta con las fotos completas de las tarjetas.
    pub hojas: PathBuf,
}

/// Minúsculas y sin tildes, para buscar.
pub fn sin_tildes(t: &str) -> String {
    t.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

fn medio_json(m: &Medio) -> String {
    serde_json::json!({"mime":m.mime,"nombre":m.nombre,"ancho":m.ancho,"alto":m.alto,"segundos":m.segundos,"bytes":m.bytes,"animado":m.animado,"onda":m.onda}).to_string()
}
fn medio_de(j: &str) -> Option<Medio> {
    let v: serde_json::Value = serde_json::from_str(j).ok()?;
    let t = |k: &str| v[k].as_str().unwrap_or("").to_owned();
    let n = |k: &str| v[k].as_u64().unwrap_or(0);
    Some(Medio {
        mime: t("mime"),
        nombre: t("nombre"),
        ancho: n("ancho") as u32,
        alto: n("alto") as u32,
        segundos: n("segundos") as u32,
        bytes: n("bytes"),
        animado: v["animado"].as_bool().unwrap_or(false),
        onda: v["onda"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x.min(100) as u8).collect()).unwrap_or_default(),
    })
}
fn abierta(x: &Extra) -> Extra {
    match x {
        Extra::UnaVez { que, .. } => Extra::UnaVez { que: *que, estado: UnaVez::Abierta },
        x => x.clone(),
    }
}
fn cita_json(c: &Cita) -> String {
    let mut j = serde_json::json!({"id":c.id,"autor":c.autor,"texto":c.texto});
    if let Some(d) = &c.dichos {
        j["nombra"] = d.clone().into();
    }
    if !c.mini.is_empty() {
        j["mini"] = c.mini.iter().map(|b| format!("{b:02x}")).collect::<String>().into();
    }
    j.to_string()
}
fn cita_de(j: &str) -> Option<Cita> {
    let v: serde_json::Value = serde_json::from_str(j).ok()?;
    let t = |k: &str| v[k].as_str().unwrap_or("").to_owned();
    let dichos = v["nombra"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(str::to_owned).collect());
    let mini = v["mini"].as_str().unwrap_or("").as_bytes().chunks_exact(2).filter_map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok()).collect();
    Some(Cita { id: t("id"), autor: t("autor"), texto: t("texto"), dichos, mini, ..Default::default() })
}

const CAMPOS: &str = "chat,id,autor,mio,hora,tipo,texto,medio,cita,editado,entrega,caduca,mini,archivo,(SELECT destacado FROM anotados a WHERE a.chat=mensajes.chat AND a.id=mensajes.id),(SELECT transcrito FROM anotados a WHERE a.chat=mensajes.chat AND a.id=mensajes.id),(SELECT padre FROM albumes a WHERE a.chat=mensajes.chat AND a.id=mensajes.id),(SELECT lugar FROM albumes a WHERE a.chat=mensajes.chat AND a.id=mensajes.id),(SELECT p.cita FROM albumes a JOIN albumes p ON p.chat=a.chat AND p.id=a.padre WHERE a.chat=mensajes.chat AND a.id=mensajes.id)";

fn fila(r: &Row) -> Res<Mensaje> {
    Ok(Mensaje {
        chat: r.get(0)?,
        id: r.get(1)?,
        autor: r.get(2)?,
        mio: r.get(3)?,
        hora: r.get(4)?,
        tipo: Tipo::de_clave(r.get_ref(5)?.as_str()?),
        texto: r.get(6)?,
        medio: r.get::<_, Option<String>>(7)?.and_then(|j| medio_de(&j)),
        // Si el álbum responde a algo, lo dice el que lo une.
        cita: r.get::<_, Option<String>>(8)?.or(r.get(18)?).and_then(|j| cita_de(&j)),
        editado: r.get(9)?,
        entrega: Entrega::de(r.get(10)?),
        caduca: r.get(11)?,
        mini: r.get::<_, Option<Vec<u8>>>(12)?.unwrap_or_default(),
        archivo: r.get::<_, Option<String>>(13)?.map(PathBuf::from),
        reacciones: vec![],
        mi_reaccion: String::new(),
        extra: Extra::Nada,
        nombra: vec![],
        a_todos: false,
        destacado: r.get::<_, Option<bool>>(14)?.unwrap_or(false),
        transcrito: r.get::<_, Option<String>>(15)?.unwrap_or_default(),
        album: r.get::<_, Option<String>>(16)?.unwrap_or_default(),
        lugar: r.get::<_, Option<u32>>(17)?.unwrap_or(0),
    })
}

impl Historial {
    pub fn abrir(ruta: &Path) -> Res<Historial> {
        let db = Connection::open(ruta)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o600));
        }
        Self::prepara(db)
    }
    pub fn en_memoria() -> Res<Historial> {
        Self::prepara(Connection::open_in_memory()?)
    }
    fn prepara(db: Connection) -> Res<Historial> {
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.pragma_update(None, "secure_delete", true)?;
        db.pragma_update(None, "cache_size", -4096)?;
        db.execute_batch(ESQUEMA)?;
        use rusqlite::functions::FunctionFlags as F;
        db.create_scalar_function("sin_tildes", 1, F::SQLITE_UTF8 | F::SQLITE_DETERMINISTIC, |c| Ok(sin_tildes(c.get_raw(0).as_str().unwrap_or(""))))?;
        Ok(Historial { db, yo: String::new(), una_vez: Default::default(), hojas: PathBuf::new() })
    }

    /// Agrupa muchas escrituras en una sola: el historial inicial trae miles.
    pub fn lote<T>(&mut self, f: impl FnOnce(&mut Historial) -> Res<T>) -> Res<T> {
        self.db.execute_batch("BEGIN IMMEDIATE")?;
        match f(self) {
            Ok(v) => self.db.execute_batch("COMMIT").map(|_| v),
            Err(e) => {
                let _ = self.db.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    // ── Ajustes ──────────────────────────────────────────────────────────
    pub fn ajuste(&self, clave: &str) -> Res<Option<String>> {
        self.db.query_row("SELECT valor FROM ajustes WHERE clave=?", [clave], |r| r.get(0)).optional()
    }
    pub fn pon_ajuste(&self, clave: &str, valor: &str) -> Res<()> {
        self.db.execute("INSERT OR REPLACE INTO ajustes VALUES(?,?)", [clave, valor]).map(|_| ())
    }

    // ── Identidad: la misma persona puede llegar como @lid o como teléfono ──
    /// El JID con que se guarda un chat: el del teléfono si se conoce.
    pub fn canonico(&self, jid: &str) -> Res<String> {
        if jid == META_TEL {
            return Ok(META.to_owned());
        }
        if jid == META || !jid.ends_with("@lid") && !jid.ends_with("@bot") {
            return Ok(jid.to_owned());
        }
        Ok(self
            .db
            .prepare_cached("SELECT pn FROM alias WHERE lid=?")?
            .query_row([jid], |r| r.get(0))
            .optional()?
            .unwrap_or_else(|| jid.to_owned()))
    }

    /// Anota con qué identidad atiende Meta AI a esta cuenta.
    pub fn asistente(&self, jid: &str) -> Res<bool> {
        if jid == META || !jid.ends_with("@bot") {
            return Ok(false);
        }
        self.db.prepare_cached("INSERT OR REPLACE INTO alias VALUES(?,?)")?.execute([jid, META])?;
        self.muda(jid, META)
    }

    /// Anota que `lid` y `pn` son la misma persona y junta sus chats si había
    /// dos. Devuelve si hubo que juntar algo.
    pub fn une(&self, lid: &str, pn: &str) -> Res<bool> {
        if !lid.ends_with("@lid") || !pn.ends_with("@s.whatsapp.net") {
            return Ok(false);
        }
        let cambio = self.db.prepare_cached("INSERT INTO alias VALUES(?1,?2) ON CONFLICT(lid) DO UPDATE SET pn=?2 WHERE pn<>?2")?.execute([lid, pn])?;
        if cambio == 0 {
            return Ok(false);
        }
        // El nombre que tenía con su otra identidad se queda, si es mejor.
        self.db.prepare_cached("INSERT INTO nombres SELECT ?2,nombre,origen FROM nombres WHERE jid=?1 ON CONFLICT(jid) DO UPDATE SET nombre=excluded.nombre,origen=excluded.origen WHERE excluded.origen>nombres.origen")?.execute([lid, pn])?;
        self.db.prepare_cached("DELETE FROM nombres WHERE jid=?")?.execute([lid])?;
        self.muda(lid, pn)
    }
    /// Pasa a `pn` lo que había en el chat `lid`. Devuelve si había algo.
    pub fn muda(&self, lid: &str, pn: &str) -> Res<bool> {
        let habia: bool = self.db.query_row("SELECT EXISTS(SELECT 1 FROM mensajes WHERE chat=?1) OR EXISTS(SELECT 1 FROM chats WHERE jid=?1)", [lid], |r| r.get(0))?;
        if !habia {
            return Ok(false);
        }
        for t in ["mensajes", "reacciones", "eliminados", "marcas", "programados"] {
            self.db.execute(&format!("UPDATE OR IGNORE {t} SET chat=?2 WHERE chat=?1"), [lid, pn])?;
            self.db.execute(&format!("DELETE FROM {t} WHERE chat=?1"), [lid])?;
        }
        self.db.execute(
            "INSERT INTO chats SELECT ?2,hora,sin_leer,fijado,silenciado,archivado,temporal,envio FROM chats WHERE jid=?1
             ON CONFLICT(jid) DO UPDATE SET hora=max(chats.hora,excluded.hora), sin_leer=chats.sin_leer+excluded.sin_leer,
               fijado=max(chats.fijado,excluded.fijado), envio=coalesce(excluded.envio,chats.envio)",
            [lid, pn],
        )?;
        self.db.execute("DELETE FROM chats WHERE jid=?", [lid])?;
        Ok(true)
    }

    // ── Nombres ──────────────────────────────────────────────────────────
    /// Devuelve si el nombre visible cambió.
    pub fn nombra(&self, jid: &str, nombre: &str, origen: Origen) -> Res<bool> {
        let nombre = nombre.trim();
        if nombre.is_empty() || jid.is_empty() {
            return Ok(false);
        }
        let jid = self.canonico(jid)?;
        Ok(self
            .db
            .prepare_cached(
                "INSERT INTO nombres VALUES(?1,?2,?3) ON CONFLICT(jid) DO UPDATE SET nombre=?2,origen=?3
                 WHERE ?3>=origen AND (nombre<>?2 OR origen<>?3)",
            )?
            .execute(params![jid, nombre, origen as i64])?
            > 0)
    }
    pub fn nombre(&self, jid: &str) -> Res<String> {
        if jid.ends_with("@g.us")
            && let Some(c) = self.comunidad(jid)?.filter(|c| c.avisos && !c.nombre.is_empty())
        {
            return Ok(avisos_de(&c.nombre));
        }
        match self.nombre_conocido(jid)? {
            Some(n) => Ok(n),
            None => Ok(nombre_de_jid(&self.canonico(jid)?)),
        }
    }

    /// Como `nombre`, pero solo si de verdad se sabe.
    pub fn nombre_conocido(&self, jid: &str) -> Res<Option<String>> {
        let c = self.canonico(jid)?;
        // Siempre se llama igual, diga lo que diga su perfil.
        if c == META {
            return Ok(Some(nombre_de_jid(&c)));
        }
        // Las bases de antes pueden tener el nombre con cualquiera de las dos.
        self.db
            .prepare_cached("SELECT nombre FROM nombres WHERE jid IN (?1,?2) OR jid IN (SELECT lid FROM alias WHERE pn=?1) ORDER BY origen DESC LIMIT 1")?
            .query_row([c.as_str(), jid], |r| r.get(0))
            .optional()
    }
    /// Lo mejor que se puede enseñar de alguien: el nombre del contacto, el
    /// de su perfil o su teléfono. `None` si solo se conoce su `@lid`.
    pub fn visible(&self, jid: &str) -> Res<Option<String>> {
        if let Some(n) = self.nombre_conocido(jid)? {
            return Ok(Some(n));
        }
        let c = self.canonico(jid)?;
        Ok((!c.ends_with("@lid")).then(|| nombre_de_jid(&c)))
    }
    /// Quién es cada número con @ de un texto. `dichos`: a quiénes nombra
    /// según WhatsApp; sin eso se supone, como hacían las versiones de antes.
    pub fn quienes(&self, chat: &str, texto: &str, dichos: Option<&[String]>) -> Res<Vec<Nombrado>> {
        let mut v: Vec<Nombrado> = vec![];
        for n in nombrados(texto) {
            if v.iter().any(|x| x.num == n) {
                continue;
            }
            let [tel, lid] = [format!("{n}@s.whatsapp.net"), format!("{n}@lid")];
            let jid = match dichos {
                Some(d) => {
                    // El texto y la lista pueden usar identidades distintas.
                    let (a, b) = (self.canonico(&tel)?, self.canonico(&lid)?);
                    let mut es = None;
                    for j in d {
                        let c = self.canonico(j)?;
                        if j.split(['@', ':']).next() == Some(n) || c == a || c == b {
                            es = Some(c);
                            break;
                        }
                    }
                    es
                }
                None => {
                    let c = self.canonico(&lid)?;
                    if tel == self.yo || self.nombre_conocido(&tel)?.is_some() || self.lid_de(&tel)?.is_some() {
                        Some(tel)
                    } else if c != lid || self.nombre_conocido(&lid)?.is_some() {
                        Some(c)
                    } else {
                        // Ningún teléfono corriente llega a 14 cifras: eso es
                        // la identidad de alguien, y no se enseña.
                        (chat.ends_with("@g.us") && n.len() >= 14).then_some(lid)
                    }
                }
            };
            if let Some(jid) = jid {
                v.push(Nombrado { num: n.to_owned(), yo: jid == self.yo, jid });
            }
        }
        Ok(v)
    }
    fn pon_menciones(&self, v: &mut [Mensaje]) -> Res<()> {
        for m in v {
            let d = self.dichos(&m.chat, &m.id)?;
            m.a_todos = d.as_ref().is_some_and(|d| d.1);
            m.nombra = self.quienes(&m.chat, &m.texto, d.as_ref().map(|d| &d.0[..]))?;
            if let Some(c) = &mut m.cita {
                c.nombra = self.quienes(&m.chat, &c.texto, c.dichos.as_deref())?;
                if c.mini.is_empty() {
                    self.ilustra(&m.chat, c)?;
                }
            }
        }
        Ok(())
    }
    /// La foto de lo citado, si el original sigue aquí: así también la tienen
    /// mis respuestas y las guardadas antes.
    fn ilustra(&self, chat: &str, c: &mut Cita) -> Res<()> {
        let q = "SELECT tipo,mini,archivo FROM mensajes WHERE chat=? AND id=? AND tipo NOT IN('eliminado','una_vez')";
        let x = self.db.prepare_cached(q)?.query_row([chat, &c.id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<Vec<u8>>>(1)?, r.get::<_, Option<String>>(2)?))).optional()?;
        let Some((tipo, mini, archivo)) = x else { return Ok(()) };
        c.mini = mini.unwrap_or_default();
        c.archivo = archivo.filter(|_| Tipo::de_clave(&tipo) == Tipo::Sticker).map(PathBuf::from).filter(|a| a.is_file());
        if c.mini.is_empty()
            && let Extra::Botones(b) = self.extra(chat, &c.id)?
        {
            c.mini = b.hojas.into_iter().next().map(|h| h.foto).unwrap_or_default();
        }
        Ok(())
    }
    /// A quiénes nombra un mensaje y si es a todos. `None` en los de antes.
    fn dichos(&self, chat: &str, id: &str) -> Res<Option<(Vec<String>, bool)>> {
        self.db
            .prepare_cached("SELECT quienes,todos FROM menciones WHERE chat=? AND id=?")?
            .query_row([chat, id], |r| Ok((serde_json::from_str(&r.get::<_, String>(0)?).unwrap_or_default(), r.get(1)?)))
            .optional()
    }
    /// A quiénes avisa, salgan o no en el texto.
    pub fn nombrados_en(&self, chat: &str, id: &str) -> Res<Vec<String>> {
        Ok(self.dichos(chat, id)?.map(|d| d.0).unwrap_or_default())
    }
    /// Solo se anota cuando hay algo que aclarar: la mayoría de los mensajes
    /// no llevan ninguna @.
    fn anota_menciones(&self, chat: &str, id: &str, texto: &str, dichos: &[String], todos: bool) -> Res<()> {
        if dichos.is_empty() && !todos && nombrados(texto).next().is_none() {
            return Ok(());
        }
        self.db.prepare_cached("INSERT OR REPLACE INTO menciones VALUES(?,?,?,?)")?.execute(params![chat, id, serde_json::to_string(dichos).unwrap_or_default(), todos]).map(|_| ())
    }
    pub fn lid_de(&self, pn: &str) -> Res<Option<String>> {
        self.db.prepare_cached("SELECT lid FROM alias WHERE pn=? LIMIT 1")?.query_row([pn], |r| r.get(0)).optional()
    }
    pub fn silenciado(&self, chat: &str) -> Res<bool> {
        Ok(self.db.prepare_cached("SELECT silenciado=1 OR silenciado>unixepoch() FROM chats WHERE jid=?")?.query_row([chat], |r| r.get(0)).optional()?.unwrap_or(false))
    }
    pub fn silencia(&self, chat: &str, s: Silencio) -> Res<bool> {
        Ok(self.db.execute("INSERT INTO chats(jid,silenciado) VALUES(?1,?2) ON CONFLICT(jid) DO UPDATE SET silenciado=?2 WHERE silenciado<>?2", params![chat, s.numero()])? > 0)
    }
    /// Devuelve si algún silencio se cumplió.
    pub fn silencios_cumplidos(&self) -> Res<bool> {
        Ok(self.db.prepare_cached("UPDATE chats SET silenciado=0 WHERE silenciado>1 AND silenciado<=unixepoch()")?.execute([])? > 0)
    }
    /// Lo que se le hizo a un chat, ya aceptado por WhatsApp. Devuelve los
    /// archivos que se quedaron sin mensaje.
    pub fn aplica(&self, chat: &str, c: &Cambio) -> Res<Vec<PathBuf>> {
        match c {
            Cambio::Silencio(s) => self.silencia(chat, *s)?,
            Cambio::Fijado(si) => self.marca(chat, Marca::Fijado, *si)?,
            Cambio::Archivado(si) => {
                // Como en el teléfono: lo archivado deja de estar fijado.
                (*si && self.marca(chat, Marca::Fijado, false)?) | self.marca(chat, Marca::Archivado, *si)?
            }
            Cambio::NoLeido(true) => self.pon_marca(chat, NO_LEIDO, true)?,
            Cambio::NoLeido(false) => self.pon_sin_leer(chat, 0)?,
            Cambio::Vaciar { hasta } => return self.vacia(chat, *hasta, false),
            Cambio::Eliminar { hasta } => return self.vacia(chat, *hasta, true),
        };
        Ok(vec![])
    }
    /// Señales que la versión 1.0.0 no conoce: van en su propia tabla para que
    /// siga pudiendo abrir esta base.
    pub fn pon_marca(&self, chat: &str, que: &str, si: bool) -> Res<bool> {
        let q = if si { "INSERT OR IGNORE INTO marcas VALUES(?,?)" } else { "DELETE FROM marcas WHERE chat=? AND que=?" };
        Ok(self.db.prepare_cached(q)?.execute([chat, que])? > 0)
    }
    pub fn marcado(&self, chat: &str, que: &str) -> Res<bool> {
        self.db.prepare_cached("SELECT EXISTS(SELECT 1 FROM marcas WHERE chat=? AND que=?)")?.query_row([chat, que], |r| r.get(0))
    }
    pub fn marcados(&self, que: &str) -> Res<Vec<String>> {
        self.db.prepare_cached("SELECT chat FROM marcas WHERE que=?")?.query_map([que], |r| r.get(0))?.collect()
    }
    pub fn pon_interes(&self, chat: &str, i: Interes) -> Res<bool> {
        Ok(self.pon_marca(chat, SOLO_MENCIONES, i == Interes::Menciones)? | self.pon_marca(chat, SIN_AVISOS, i == Interes::Nada)?)
    }
    pub fn interes(&self, chat: &str) -> Res<Interes> {
        Ok(interes_de(self.marcado(chat, SOLO_MENCIONES)?, self.marcado(chat, SIN_AVISOS)?))
    }
    /// El fondo de ese chat. Es una marca más, así que acompaña al chat cuando
    /// se juntan sus dos identidades.
    pub fn pon_fondo(&self, chat: &str, fondo: Option<&str>) -> Res<bool> {
        let que = fondo.map(|f| format!("fondo:{f}"));
        if let Some(q) = &que
            && self.marcado(chat, q)?
        {
            return Ok(false);
        }
        let n = self.db.prepare_cached("DELETE FROM marcas WHERE chat=? AND que>='fondo:' AND que<'fondo;'")?.execute([chat])?;
        Ok(match que {
            Some(q) => self.pon_marca(chat, &q, true)?,
            None => n > 0,
        })
    }
    /// Por qué ese mensaje es para mí, si lo es.
    pub fn por(&self, m: &Mensaje) -> Res<Por> {
        if m.nombra.iter().any(|n| n.yo) {
            return Ok(Por::Mencion);
        }
        if let Some(c) = &m.cita {
            // El citado puede no estar aquí, o venir con mi otra identidad.
            let mio = match self.mensaje(&m.chat, &c.id)? {
                Some(x) => x.mio,
                None => !self.yo.is_empty() && self.canonico(&c.autor)? == self.yo,
            };
            if mio {
                return Ok(Por::Respuesta);
            }
        }
        Ok(if m.a_todos { Por::Todos } else { Por::Nada })
    }
    fn vacia(&self, chat: &str, hasta: i64, eliminar: bool) -> Res<Vec<PathBuf>> {
        let v = self
            .db
            .prepare("SELECT archivo FROM mensajes WHERE chat=? AND hora<=? AND archivo IS NOT NULL")?
            .query_map(params![chat, hasta], |r| r.get::<_, String>(0).map(PathBuf::from))?
            .collect::<Res<_>>()?;
        self.db.execute("DELETE FROM reacciones WHERE chat=?1 AND id IN (SELECT id FROM mensajes WHERE chat=?1 AND hora<=?2)", params![chat, hasta])?;
        let habia = self.db.execute("DELETE FROM mensajes WHERE chat=? AND hora<=?", params![chat, hasta])? > 0;
        self.olvida()?;
        let queda: bool = self.db.query_row("SELECT EXISTS(SELECT 1 FROM mensajes WHERE chat=?)", [chat], |r| r.get(0))?;
        if !queda {
            self.pon_sin_leer(chat, 0)?;
            if habia || eliminar {
                self.pon_marca(chat, HUBO, !eliminar)?;
            }
            if eliminar {
                // Sin hora no sale en la lista; vuelve si llega algo nuevo.
                self.db.execute("UPDATE chats SET hora=0,fijado=0,archivado=0 WHERE jid=?", [chat])?;
            }
        }
        Ok(v)
    }

    // ── Mensajes ─────────────────────────────────────────────────────────
    /// `false` si ya estaba o si se había eliminado antes de llegar.
    pub fn guarda(&self, n: &Nuevo) -> Res<bool> {
        if n.id.is_empty() {
            return Ok(false);
        }
        let borrado: bool = self.db.prepare_cached("SELECT EXISTS(SELECT 1 FROM eliminados WHERE chat=? AND id=?)")?.query_row([&n.chat, &n.id], |r| r.get(0))?;
        let c = &n.contenido;
        let vacio = Contenido { tipo: Tipo::Eliminado, ..Default::default() };
        let c = if borrado { &vacio } else { c };
        let caduca = if c.expira > 0 { n.hora + i64::from(c.expira) } else { 0 };
        let habia = self.existe(&n.chat, &n.id)?;
        self.db
            .prepare_cached(
                "INSERT INTO mensajes(chat,id,autor,mio,hora,tipo,texto,medio,cita,entrega,caduca,mini,crudo)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)
                 ON CONFLICT(chat,id) DO UPDATE SET entrega=max(entrega,excluded.entrega),
                   crudo=coalesce(crudo,excluded.crudo), mini=coalesce(mini,excluded.mini)",
            )?
            .execute(params![
                n.chat,
                n.id,
                n.autor,
                n.mio,
                n.hora,
                c.tipo.clave(),
                c.texto,
                c.medio.as_ref().map(medio_json),
                c.cita.as_ref().map(cita_json),
                n.entrega as i64,
                caduca,
                (!c.mini.is_empty()).then_some(&c.mini),
                (!c.crudo.is_empty()).then_some(&c.crudo),
            ])?;
        self.pon_extra(n, c)?;
        if !c.album.is_empty() {
            self.db
                .prepare_cached("INSERT INTO albumes(chat,id,padre,lugar) VALUES(?1,?2,?3,coalesce(?4,(SELECT max(lugar)+1 FROM albumes WHERE chat=?1 AND padre=?3),0)) ON CONFLICT(chat,id) DO NOTHING")?
                .execute(params![n.chat, n.id, c.album, c.lugar])?;
        }
        // Si vuelve a llegar, solo aclara lo que antes no se sabía.
        if let Some(d) = &c.nombra
            && self.dichos(&n.chat, &n.id)?.is_none()
        {
            self.anota_menciones(&n.chat, &n.id, &c.texto, d, c.a_todos)?;
        }
        if n.chat != ESTADOS {
            self.toca(&n.chat, n.hora)?;
        }
        Ok(!habia)
    }
    // ── Álbumes ──────────────────────────────────────────────────────────
    /// A qué responde un álbum entero.
    pub fn pon_padre(&self, chat: &str, id: &str, cita: &Cita) -> Res<()> {
        self.db.execute("INSERT OR REPLACE INTO albumes(chat,id,cita) VALUES(?,?,?)", [chat, id, &cita_json(cita)]).map(|_| ())
    }
    /// Lo que se dice de un álbum entero (una reacción, una cita) es, aquí, de
    /// su primera foto. Cualquier otro identificador queda igual.
    pub fn visto_en(&self, chat: &str, id: &str) -> Res<String> {
        if self.existe(chat, id)? {
            return Ok(id.to_owned());
        }
        let q = "SELECT a.id FROM albumes a JOIN mensajes m ON m.chat=a.chat AND m.id=a.id WHERE a.chat=? AND a.padre=? ORDER BY a.lugar,m.hora LIMIT 1";
        Ok(self.db.prepare_cached(q)?.query_row([chat, id], |r| r.get(0)).optional()?.unwrap_or_else(|| id.to_owned()))
    }
    /// Lo que no salió de un álbum, en orden.
    pub fn fallidos_de(&self, chat: &str, padre: &str) -> Res<Vec<String>> {
        let q = "SELECT a.id FROM albumes a JOIN mensajes m ON m.chat=a.chat AND m.id=a.id WHERE a.chat=? AND a.padre=? AND m.mio AND m.entrega=0 ORDER BY a.lugar";
        self.db.prepare_cached(q)?.query_map([chat, padre], |r| r.get(0))?.collect()
    }
    /// Pasa una foto a otro álbum, o a ninguno. Se lleva a qué respondía.
    pub fn muda_de_album(&self, chat: &str, id: &str, nuevo: Option<(&str, u32)>) -> Res<()> {
        let Some(m) = self.mensaje(chat, id)? else { return Ok(()) };
        match (nuevo, &m.cita) {
            (Some((padre, lugar)), c) => {
                if let Some(c) = c {
                    self.pon_padre(chat, padre, c)?;
                }
                self.db.execute("INSERT OR REPLACE INTO albumes(chat,id,padre,lugar) VALUES(?,?,?,?)", params![chat, id, padre, lugar])?;
            }
            (None, c) => {
                self.db.execute("UPDATE mensajes SET cita=?3 WHERE chat=?1 AND id=?2", params![chat, id, c.as_ref().map(cita_json)])?;
                self.db.execute("DELETE FROM albumes WHERE chat=? AND id=?", [chat, id])?;
            }
        }
        let vacio = "DELETE FROM albumes WHERE chat=?1 AND id=?2 AND padre='' AND NOT EXISTS(SELECT 1 FROM albumes h WHERE h.chat=?1 AND h.padre=?2)";
        self.db.execute(vacio, [chat, &m.album]).map(|_| ())
    }
    fn pon_extra(&self, n: &Nuevo, c: &Contenido) -> Res<()> {
        if c.extra == Extra::Nada {
            return Ok(());
        }
        let una_vez = matches!(c.extra, Extra::UnaVez { .. });
        let datos = serde_json::to_string(&c.extra).unwrap_or_default();
        let reserva = (!una_vez && !c.reserva.is_empty()).then_some(&c.reserva);
        self.db
            .prepare_cached("INSERT INTO extras VALUES(?,?,?,?) ON CONFLICT(chat,id) DO UPDATE SET
                datos=CASE WHEN reserva IS NULL AND excluded.reserva IS NOT NULL THEN excluded.datos ELSE datos END,
                reserva=coalesce(reserva,excluded.reserva)")?
            .execute(params![n.chat, n.id, datos, reserva])?;
        if una_vez && !n.mio && !c.reserva.is_empty() && self.extra(&n.chat, &n.id)? != abierta(&c.extra) {
            self.una_vez.borrow_mut().insert((n.chat.clone(), n.id.clone()), c.reserva.clone());
        }
        Ok(())
    }
    fn extra(&self, chat: &str, id: &str) -> Res<Extra> {
        let t: Option<String> = self.db.prepare_cached("SELECT datos FROM extras WHERE chat=? AND id=?")?.query_row([chat, id], |r| r.get(0)).optional()?;
        Ok(t.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default())
    }
    pub fn cambia_extra(&self, chat: &str, id: &str, x: &Extra) -> Res<bool> {
        self.db.execute("UPDATE extras SET datos=?3 WHERE chat=?1 AND id=?2", params![chat, id, serde_json::to_string(x).unwrap_or_default()]).map(|n| n > 0)
    }
    /// Dónde queda la foto completa de una tarjeta, o el video.
    pub fn archivo_hoja(&self, h: &Hoja) -> PathBuf {
        self.hojas.join(format!("{}.{}", h.clave, if h.video { "mp4" } else { "jpg" }))
    }
    /// Borra las fotos de tarjetas que ya no son de ningún mensaje.
    pub fn suelta_hojas(&self) -> Res<()> {
        let Ok(v) = std::fs::read_dir(&self.hojas) else { return Ok(()) };
        let v: Vec<PathBuf> = v.flatten().map(|e| e.path()).collect();
        if v.is_empty() {
            return Ok(());
        }
        let mut q = self.db.prepare("SELECT datos FROM extras WHERE datos LIKE '%\"clave\":\"_%'")?;
        let mut usadas = std::collections::HashSet::new();
        for t in q.query_map([], |r| r.get::<_, String>(0))? {
            if let Ok(x) = serde_json::from_str::<Extra>(&t?) {
                usadas.extend(x.hojas().into_iter().map(|h| h.clave.clone()));
            }
        }
        for a in v {
            if !a.file_stem().and_then(|n| n.to_str()).is_some_and(|n| usadas.contains(n)) {
                let _ = std::fs::remove_file(a);
            }
        }
        Ok(())
    }
    /// El secreto de una encuesta, la página de un mensaje Rich o cómo bajar
    /// las fotos de unas tarjetas.
    pub fn reserva(&self, chat: &str, id: &str) -> Res<Option<Vec<u8>>> {
        Ok(self.db.prepare_cached("SELECT reserva FROM extras WHERE chat=? AND id=?")?.query_row([chat, id], |r| r.get(0)).optional()?.flatten())
    }
    pub fn por_abrir(&self, chat: &str, id: &str) -> Option<Vec<u8>> {
        self.una_vez.borrow().get(&(chat.to_owned(), id.to_owned())).cloned()
    }
    /// Se abrió, aquí o en otro dispositivo: no se vuelve a abrir.
    pub fn abierto(&self, chat: &str, id: &str) -> Res<bool> {
        self.una_vez.borrow_mut().remove(&(chat.to_owned(), id.to_owned()));
        let x = self.extra(chat, id)?;
        let y = abierta(&x);
        if !matches!(x, Extra::UnaVez { .. }) || x == y {
            return Ok(false);
        }
        self.db.execute("UPDATE extras SET datos=?3 WHERE chat=?1 AND id=?2", params![chat, id, serde_json::to_string(&y).unwrap_or_default()]).map(|n| n > 0)
    }
    /// Un voto reemplaza al anterior de la misma persona, salvo que sea más
    /// viejo. `huellas`: el SHA-256 de cada opción elegida.
    pub fn vota(&self, chat: &str, id: &str, quien: &str, huellas: &[Vec<u8>], hora: i64) -> Res<bool> {
        use sha2::{Digest, Sha256};
        let Extra::Encuesta(e) = self.extra(chat, id)? else { return Ok(false) };
        let v: Vec<usize> = e.opciones.iter().enumerate().filter(|(_, o)| huellas.iter().any(|h| h[..] == Sha256::digest(o.as_bytes())[..])).map(|x| x.0).collect();
        self.pon_voto(chat, id, quien, &v, hora)
    }
    pub fn pon_voto(&self, chat: &str, id: &str, quien: &str, opciones: &[usize], hora: i64) -> Res<bool> {
        // Vacío también se guarda: si no, un voto viejo que llega tarde volvería.
        let v = serde_json::to_string(opciones).unwrap_or_default();
        Ok(self
            .db
            .prepare_cached("INSERT INTO votos VALUES(?1,?2,?3,?4,?5) ON CONFLICT(chat,id,quien) DO UPDATE SET opciones=?4,hora=?5 WHERE hora<=?5")?
            .execute(params![chat, id, quien, v, hora])?
            > 0)
    }
    fn pon_extras(&self, v: &mut [Mensaje]) -> Res<()> {
        let mut votos = self.db.prepare_cached("SELECT quien,opciones FROM votos WHERE chat=? AND id=? ORDER BY hora")?;
        for m in v {
            if !matches!(m.tipo, Tipo::Texto | Tipo::Contacto | Tipo::Ubicacion | Tipo::Encuesta | Tipo::Interactivo | Tipo::UnaVez) {
                continue;
            }
            m.extra = self.extra(&m.chat, &m.id)?;
            match &mut m.extra {
                Extra::Encuesta(e) => {
                    e.votable = self.reserva(&m.chat, &m.id)?.is_some();
                    e.votos = votos.query_map([&m.chat, &m.id], |r| Ok((r.get(0)?, serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default())))?.collect::<Res<_>>()?;
                    e.votos.retain(|x| !x.1.is_empty());
                    e.mios = e.votos.iter().find(|x| x.0 == self.yo).map(|x| x.1.clone()).unwrap_or_default();
                }
                x @ (Extra::Botones(_) | Extra::Rico(_)) => {
                    for h in x.hojas_mut().into_iter().filter(|h| !h.clave.is_empty()) {
                        h.archivo = Some(self.archivo_hoja(h)).filter(|a| a.is_file());
                    }
                }
                Extra::UnaVez { estado, .. } if *estado == UnaVez::Telefono && self.por_abrir(&m.chat, &m.id).is_some() => *estado = UnaVez::Aqui,
                _ => {}
            }
        }
        Ok(())
    }
    /// Suelta lo de una sola vista cuyo mensaje ya no está.
    fn olvida(&self) -> Res<()> {
        let v: Vec<_> = self.una_vez.borrow().keys().cloned().collect();
        for (chat, id) in v {
            if !self.db.query_row("SELECT EXISTS(SELECT 1 FROM mensajes WHERE chat=? AND id=? AND tipo='una_vez')", [&chat, &id], |r| r.get(0))? {
                self.una_vez.borrow_mut().remove(&(chat, id));
            }
        }
        Ok(())
    }
    pub fn existe(&self, chat: &str, id: &str) -> Res<bool> {
        self.db.prepare_cached("SELECT EXISTS(SELECT 1 FROM mensajes WHERE chat=? AND id=?)")?.query_row([chat, id], |r| r.get(0))
    }
    /// Crea el chat si no existe y sube su hora.
    pub fn toca(&self, chat: &str, hora: i64) -> Res<()> {
        self.db.prepare_cached("INSERT INTO chats(jid,hora) VALUES(?1,?2) ON CONFLICT(jid) DO UPDATE SET hora=max(hora,?2)")?.execute(params![chat, hora]).map(|_| ())
    }
    pub fn mensaje(&self, chat: &str, id: &str) -> Res<Option<Mensaje>> {
        let m = self.db.prepare_cached(&format!("SELECT {CAMPOS} FROM mensajes WHERE chat=? AND id=?"))?.query_row([chat, id], fila).optional()?;
        match m {
            Some(m) => {
                let mut v = vec![m];
                self.pon_reacciones(&mut v)?;
                Ok(v.pop())
            }
            None => Ok(None),
        }
    }
    /// El mensaje más antiguo guardado: (id, mío, hora).
    pub fn mas_viejo(&self, chat: &str) -> Res<Option<(String, bool, i64)>> {
        self.db.query_row("SELECT id,mio,hora FROM mensajes WHERE chat=? ORDER BY hora,id LIMIT 1", [chat], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()
    }
    /// El más nuevo: (id, mío, hora, autor).
    pub fn mas_nuevo(&self, chat: &str) -> Res<Option<(String, bool, i64, String)>> {
        self.db.query_row("SELECT id,mio,hora,autor FROM mensajes WHERE chat=? ORDER BY hora DESC,id DESC LIMIT 1", [chat], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()
    }
    pub fn crudo(&self, chat: &str, id: &str) -> Res<Option<Vec<u8>>> {
        Ok(self.db.prepare_cached("SELECT crudo FROM mensajes WHERE chat=? AND id=?")?.query_row([chat, id], |r| r.get(0)).optional()?.flatten())
    }
    /// Hasta `n` mensajes anteriores a `antes`, del más viejo al más nuevo.
    pub fn pagina(&self, chat: &str, antes: Option<(i64, &str)>, n: usize) -> Res<Vec<Mensaje>> {
        let (h, i) = antes.unwrap_or((i64::MAX, ""));
        let mut v: Vec<Mensaje> = self
            .db
            .prepare_cached(&format!("SELECT {CAMPOS} FROM mensajes WHERE chat=?1 AND (hora<?2 OR (hora=?2 AND id<?3)) ORDER BY hora DESC,id DESC LIMIT ?4"))?
            .query_map(params![chat, h, i, n as i64], fila)?
            .collect::<Res<_>>()?;
        v.reverse();
        self.pon_reacciones(&mut v)?;
        Ok(v)
    }
    /// Desde un poco antes de `id` hacia adelante: (mensajes, hay antes, hay después).
    pub fn alrededor(&self, chat: &str, id: &str) -> Res<Option<(Vec<Mensaje>, bool, bool)>> {
        let Some(m) = self.mensaje(chat, id)? else { return Ok(None) };
        let mut v = self.pagina(chat, Some((m.hora, id)), 40)?;
        let antes = v.len() == 40;
        let mut d = self.siguientes(chat, (m.hora, id), 80)?;
        let despues = d.len() == 80;
        v.push(m);
        v.append(&mut d);
        Ok(Some((v, antes, despues)))
    }
    pub fn siguientes(&self, chat: &str, desde: (i64, &str), n: usize) -> Res<Vec<Mensaje>> {
        let mut v: Vec<Mensaje> = self
            .db
            .prepare_cached(&format!("SELECT {CAMPOS} FROM mensajes WHERE chat=?1 AND (hora>?2 OR (hora=?2 AND id>?3)) ORDER BY hora,id LIMIT ?4"))?
            .query_map(params![chat, desde.0, desde.1, n as i64], fila)?
            .collect::<Res<_>>()?;
        self.pon_reacciones(&mut v)?;
        Ok(v)
    }
    /// Los más recientes que contienen `texto`, sin mirar tildes.
    pub fn busca(&self, texto: &str, chat: Option<&str>) -> Res<Vec<Mensaje>> {
        let t = sin_tildes(texto.trim());
        if t.is_empty() {
            return Ok(vec![]);
        }
        // Buscar «Mora» también encuentra donde la nombran con @.
        let quien = t.trim_start_matches('@');
        let mut nums: Vec<String> = vec![];
        if quien.chars().count() >= 2 {
            nums = self
                .db
                .prepare_cached(
                    "WITH q(j) AS (SELECT jid FROM nombres WHERE jid NOT LIKE '%@g.us' AND instr(sin_tildes(nombre),?1)>0 LIMIT 40)
                     SELECT substr(j,1,instr(j,'@')-1) FROM q UNION SELECT substr(lid,1,instr(lid,'@')-1) FROM alias WHERE pn IN (SELECT j FROM q)",
                )?
                .query_map([quien], |r| r.get(0))?
                .collect::<Res<_>>()?;
            nums.retain(|n| n.len() >= 7 && n.bytes().all(|b| b.is_ascii_digit()));
        }
        // Van como un arreglo, y solo se miran en los mensajes que llevan @.
        let nums = serde_json::to_string(&nums.iter().map(|n| format!("@{n}")).collect::<Vec<_>>()).unwrap_or_default();
        let mut v: Vec<Mensaje> = self
            .db
            .prepare_cached(&format!(
                "SELECT {CAMPOS} FROM mensajes WHERE (chat=?2 OR (?2 IS NULL AND chat<>'status@broadcast')) AND tipo<>'eliminado' AND texto<>''
                 AND (instr(sin_tildes(texto),?1)>0 OR (?3<>'[]' AND instr(texto,'@')>0 AND EXISTS(SELECT 1 FROM json_each(?3) WHERE instr(texto,value)>0))) ORDER BY hora DESC LIMIT 80"
            ))?
            .query_map(params![t, chat, nums], fila)?
            .collect::<Res<_>>()?;
        self.pon_menciones(&mut v)?;
        Ok(v)
    }
    // ── Destacados y transcripciones ─────────────────────────────────────
    pub fn destaca(&self, chat: &str, id: &str, si: bool) -> Res<bool> {
        // Solo mensajes que siguen aquí.
        let q = "INSERT INTO anotados(chat,id,destacado) SELECT chat,id,?3 FROM mensajes WHERE chat=?1 AND id=?2 AND tipo<>'eliminado' ON CONFLICT(chat,id) DO UPDATE SET destacado=?3";
        Ok(self.db.prepare_cached(q)?.execute(params![chat, id, si])? > 0)
    }
    pub fn pon_transcrito(&self, chat: &str, id: &str, texto: &str) -> Res<bool> {
        let q = "INSERT INTO anotados(chat,id,transcrito) SELECT chat,id,?3 FROM mensajes WHERE chat=?1 AND id=?2 AND tipo<>'eliminado' ON CONFLICT(chat,id) DO UPDATE SET transcrito=?3";
        Ok(self.db.prepare_cached(q)?.execute(params![chat, id, texto])? > 0)
    }
    pub fn destacados(&self) -> Res<Vec<Mensaje>> {
        let mut v: Vec<Mensaje> = self
            .db
            .prepare_cached(&format!("SELECT {CAMPOS} FROM mensajes WHERE (chat,id) IN (SELECT chat,id FROM anotados WHERE destacado) ORDER BY hora DESC,id DESC LIMIT 2000"))?
            .query_map([], fila)?
            .collect::<Res<_>>()?;
        self.pon_menciones(&mut v)?;
        Ok(v)
    }

    /// De dónde sacar un sticker. Lo temporal y lo de una sola vista no salen
    /// de su mensaje.
    pub fn medios(&self, chat: &str) -> Res<Vec<Mensaje>> {
        let mut v = vec![];
        // Por separado: muchas fotos no deben dejar por fuera los audios.
        for tipos in ["'imagen','video','gif'", "'voz','audio'", "'sticker'"] {
            let q = format!("SELECT {CAMPOS} FROM mensajes WHERE chat=? AND tipo IN({tipos}) AND caduca=0 ORDER BY hora DESC,id DESC LIMIT 60");
            v.extend(self.db.prepare_cached(&q)?.query_map([chat], fila)?.collect::<Res<Vec<_>>>()?);
        }
        v.sort_by_key(|m| std::cmp::Reverse(m.hora));
        Ok(v)
    }

    // ── Programados ──────────────────────────────────────────────────────
    /// Lo que se retrasa más que esto ya no sale solo.
    pub const TARDE: i64 = 600;
    pub fn programa(&self, p: &Programado) -> Res<()> {
        let m = serde_json::to_string(&p.menciones).unwrap_or_default();
        self.db.prepare_cached("INSERT INTO programados(chat,texto,menciones,cita,hora) VALUES(?,?,?,?,?)")?.execute(params![p.chat, p.texto, m, p.cita, p.hora]).map(|_| ())
    }
    pub fn programados(&self) -> Res<Vec<Programado>> {
        self.db
            .prepare_cached("SELECT n,chat,texto,menciones,cita,hora,tarde FROM programados ORDER BY hora,n")?
            .query_map([], |r| Ok(Programado { n: r.get(0)?, chat: r.get(1)?, texto: r.get(2)?, menciones: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(), cita: r.get(4)?, hora: r.get(5)?, tarde: r.get(6)? }))?
            .collect()
    }
    /// Lo saca de la lista. Solo quien lo saca lo envía: así no sale dos veces.
    pub fn saca_programado(&self, n: i64) -> Res<bool> {
        Ok(self.db.execute("DELETE FROM programados WHERE n=?", [n])? > 0)
    }
    pub fn mueve_programado(&self, n: i64, hora: i64) -> Res<bool> {
        Ok(self.db.execute("UPDATE programados SET hora=?2,tarde=0 WHERE n=?1", [n, hora])? > 0)
    }
    /// Qué hacer ahora con los programados: (los que salen, a los que se les
    /// pasó la hora, cuándo volver a mirar). Sin conexión se espera, pero solo
    /// hasta que se haga tarde.
    pub fn les_toca(&self, ahora: i64, con_red: bool) -> Res<(Vec<Programado>, Vec<Programado>, Option<i64>)> {
        let (mut salen, mut tarde, mut luego) = (vec![], vec![], None::<i64>);
        for mut p in self.programados()?.into_iter().filter(|p| !p.tarde) {
            if ahora - p.hora > Self::TARDE {
                self.db.execute("UPDATE programados SET tarde=1 WHERE n=?", [p.n])?;
                p.tarde = true;
                tarde.push(p);
            } else if p.hora <= ahora && con_red {
                salen.push(p);
            } else {
                let t = if p.hora > ahora { p.hora } else { p.hora + Self::TARDE + 1 };
                luego = Some(luego.map_or(t, |l| l.min(t)));
            }
        }
        Ok((salen, tarde, luego))
    }

    /// Personas con nombre guardado en el teléfono.
    pub fn contactos(&self) -> Res<Vec<(String, String)>> {
        self.db
            .prepare_cached("SELECT jid,nombre FROM nombres WHERE origen=3 AND jid LIKE '%@s.whatsapp.net' ORDER BY nombre")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect()
    }
    pub fn stickers(&self) -> Res<Vec<PathBuf>> {
        self.db.prepare_cached("SELECT ruta FROM stickers ORDER BY usado DESC LIMIT 300")?.query_map([], |r| r.get::<_, String>(0).map(PathBuf::from))?.collect()
    }
    pub fn usa_sticker(&self, ruta: &Path, hora: i64) -> Res<()> {
        self.db.execute("INSERT INTO stickers VALUES(?1,?2) ON CONFLICT(ruta) DO UPDATE SET usado=?2", params![ruta.to_string_lossy(), hora]).map(|_| ())
    }
    pub fn quita_sticker(&self, ruta: &Path) -> Res<()> {
        self.db.execute("DELETE FROM stickers WHERE ruta=?", [ruta.to_string_lossy()]).map(|_| ())
    }
    fn pon_reacciones(&self, v: &mut [Mensaje]) -> Res<()> {
        let mut q = self.db.prepare_cached("SELECT emoji,count(*) FROM reacciones WHERE chat=? AND id=? GROUP BY emoji ORDER BY 2 DESC,1")?;
        let mut mia = self.db.prepare_cached("SELECT emoji FROM reacciones WHERE chat=? AND id=? AND autor=?")?;
        for m in v.iter_mut() {
            m.reacciones = q.query_map([&m.chat, &m.id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Res<_>>()?;
            if !m.reacciones.is_empty() {
                m.mi_reaccion = mia.query_row([&m.chat, &m.id, &self.yo], |r| r.get(0)).optional()?.unwrap_or_default();
            }
        }
        self.pon_menciones(v)?;
        self.pon_extras(v)
    }
    /// `nombra`: a quiénes nombra el texto nuevo.
    pub fn edita(&self, chat: &str, id: &str, texto: &str, nombra: &[String]) -> Res<bool> {
        let si = self.db.execute("UPDATE mensajes SET texto=?3,editado=1 WHERE chat=?1 AND id=?2 AND tipo<>'eliminado'", [chat, id, texto])? > 0;
        if si {
            self.db.execute("DELETE FROM menciones WHERE chat=? AND id=?", [chat, id])?;
            self.anota_menciones(chat, id, texto, nombra, false)?;
            // Si era Rich, ahora es solo el texto.
            if matches!(self.extra(chat, id)?, Extra::Rico(_) | Extra::Html) {
                self.db.execute("DELETE FROM extras WHERE chat=? AND id=?", [chat, id])?;
            }
        }
        Ok(si)
    }
    /// Un mensaje Rich cambia entero. Los bots lo mandan otra vez sin cambios
    /// para que el teléfono lo abra: eso no cuenta como editarlo.
    /// `editado`: si se dice que cambió.
    pub fn rehace(&self, chat: &str, id: &str, c: &Contenido, editado: bool) -> Res<bool> {
        let Some(m) = self.mensaje(chat, id)?.filter(|m| matches!(m.tipo, Tipo::Interactivo | Tipo::Texto | Tipo::Desconocido)) else { return Ok(false) };
        // Lo guardado, sin los archivos que se le ponen al leerlo. Lo que dura un
        // video se supo al bajarlo: lo nuevo no lo trae.
        let (antes, mut extra) = (self.extra(chat, id)?, c.extra.clone());
        for h in extra.hojas_mut().into_iter().filter(|h| !h.clave.is_empty() && h.segundos == 0) {
            h.segundos = antes.hojas().iter().find(|a| a.clave == h.clave).map_or(0, |a| a.segundos);
        }
        if !matches!(antes, Extra::Rico(_) | Extra::Html | Extra::Nada) || (m.texto == c.texto && antes == extra && self.reserva(chat, id)?.unwrap_or_default() == c.reserva) {
            return Ok(false);
        }
        self.db.execute("DELETE FROM extras WHERE chat=? AND id=?", [chat, id])?;
        if extra != Extra::Nada {
            let datos = serde_json::to_string(&extra).unwrap_or_default();
            self.db.execute("INSERT INTO extras VALUES(?,?,?,?)", params![chat, id, datos, (!c.reserva.is_empty()).then_some(&c.reserva)])?;
        }
        self.db.execute("UPDATE mensajes SET tipo=?3,texto=?4,editado=?5 WHERE chat=?1 AND id=?2", params![chat, id, c.tipo.clave(), c.texto, editado])?;
        self.db.execute("DELETE FROM menciones WHERE chat=? AND id=?", [chat, id])?;
        self.anota_menciones(chat, id, &c.texto, c.nombra.as_deref().unwrap_or_default(), c.a_todos)?;
        Ok(true)
    }
    /// Borra el contenido y deja el aviso. Si el mensaje aún no llegó, lo
    /// recuerda para que no aparezca después.
    pub fn elimina(&self, chat: &str, id: &str) -> Res<Option<PathBuf>> {
        self.db.execute("INSERT OR IGNORE INTO eliminados VALUES(?,?)", [chat, id])?;
        let archivo = self.db.query_row("SELECT archivo FROM mensajes WHERE chat=? AND id=?", [chat, id], |r| r.get::<_, Option<String>>(0)).optional()?.flatten();
        self.db.execute("UPDATE mensajes SET tipo='eliminado',texto='',medio=NULL,cita=NULL,mini=NULL,crudo=NULL,archivo=NULL WHERE chat=? AND id=?", [chat, id])?;
        self.db.execute("DELETE FROM reacciones WHERE chat=? AND id=?", [chat, id])?;
        self.olvida()?;
        Ok(archivo.map(PathBuf::from))
    }
    pub fn es_de_un_mensaje(&self, ruta: &Path) -> Res<bool> {
        self.db.query_row("SELECT EXISTS(SELECT 1 FROM mensajes WHERE archivo=?)", [ruta.to_string_lossy()], |r| r.get(0))
    }
    pub fn quita(&self, chat: &str, id: &str) -> Res<()> {
        self.db.execute("DELETE FROM mensajes WHERE chat=? AND id=?", [chat, id]).map(|_| ())
    }
    pub fn reacciona(&self, chat: &str, id: &str, autor: &str, emoji: &str) -> Res<()> {
        if emoji.is_empty() {
            self.db.prepare_cached("DELETE FROM reacciones WHERE chat=? AND id=? AND autor=?")?.execute([chat, id, autor])?;
        } else {
            self.db.prepare_cached("INSERT OR REPLACE INTO reacciones VALUES(?,?,?,?)")?.execute([chat, id, autor, emoji])?;
        }
        Ok(())
    }
    /// Solo avanza: un «entregado» tardío no tapa un «leído».
    pub fn entrega(&self, chat: &str, id: &str, e: Entrega) -> Res<bool> {
        Ok(self.db.prepare_cached("UPDATE mensajes SET entrega=?3 WHERE chat=?1 AND id=?2 AND mio AND entrega<?3")?.execute(params![chat, id, e as i64])? > 0)
    }
    /// Llegó al servidor. Solo cambia lo que seguía pendiente.
    pub fn salio(&self, chat: &str, id: &str) -> Res<()> {
        self.db.execute("UPDATE mensajes SET entrega=2 WHERE chat=? AND id=? AND mio AND entrega=1", [chat, id]).map(|_| ())
    }
    /// Un envío que no salió. No toca lo que ya llegó al servidor.
    pub fn fallo(&self, chat: &str, id: &str) -> Res<()> {
        self.db.execute("UPDATE mensajes SET entrega=0 WHERE chat=? AND id=? AND entrega=1", [chat, id]).map(|_| ())
    }
    /// WhatsApp lo rechazó después de recibirlo. No toca lo ya entregado.
    pub fn rechazado(&self, chat: &str, id: &str) -> Res<bool> {
        Ok(self.db.execute("UPDATE mensajes SET entrega=0 WHERE chat=? AND id=? AND mio AND entrega IN(1,2)", [chat, id])? > 0)
    }
    pub fn a_pendiente(&self, chat: &str, id: &str) -> Res<bool> {
        Ok(self.db.execute("UPDATE mensajes SET entrega=1 WHERE chat=? AND id=? AND mio AND entrega=0", [chat, id])? > 0)
    }
    /// Al arrancar: lo que quedó a medias no se reenvía solo, se marca.
    pub fn pendientes_a_fallo(&self) -> Res<usize> {
        self.db.execute("UPDATE mensajes SET entrega=0 WHERE entrega=1", [])
    }
    pub fn pon_archivo(&self, chat: &str, id: &str, ruta: &Path) -> Res<()> {
        self.db.execute("UPDATE mensajes SET archivo=?3 WHERE chat=?1 AND id=?2", [chat, id, &ruta.to_string_lossy()]).map(|_| ())
    }
    pub fn pon_crudo(&self, chat: &str, id: &str, crudo: &[u8]) -> Res<()> {
        self.db.execute("UPDATE mensajes SET crudo=?3 WHERE chat=?1 AND id=?2", params![chat, id, crudo]).map(|_| ())
    }
    /// Los stickers que se guardaron antes de saber si traen sonido:
    /// `segundos` lo dice mirando el protobuf.
    pub fn marca_sonidos(&self, segundos: impl Fn(&[u8]) -> u32) -> Res<usize> {
        let mut n = 0;
        let mut q = self.db.prepare("SELECT chat,id,crudo FROM mensajes WHERE tipo='sticker' AND crudo IS NOT NULL AND medio IS NOT NULL")?;
        let mut con = vec![];
        let mut r = q.query([])?;
        while let Some(f) = r.next()? {
            let s = segundos(f.get_ref(2)?.as_blob().unwrap_or_default());
            if s > 0 {
                con.push((f.get::<_, String>(0)?, f.get::<_, String>(1)?, s));
            }
        }
        for (chat, id, s) in con {
            n += self.db.execute("UPDATE mensajes SET medio=json_set(medio,'$.segundos',?3) WHERE chat=?1 AND id=?2", params![chat, id, s])?;
        }
        Ok(n)
    }
    /// Lo que se supo al subir un archivo propio: medidas, duración, miniatura.
    pub fn completa(&self, chat: &str, id: &str, medio: &Medio, mini: &[u8]) -> Res<()> {
        self.db.execute("UPDATE mensajes SET medio=?3, mini=?4 WHERE chat=?1 AND id=?2", params![chat, id, medio_json(medio), (!mini.is_empty()).then_some(mini)]).map(|_| ())
    }
    /// Quita los temporales vencidos: (chat, id, archivo).
    pub fn vencidos(&self, ahora: i64) -> Res<Vec<(String, String, Option<String>)>> {
        let v: Vec<(String, String, Option<String>)> = self.db.prepare_cached("DELETE FROM mensajes WHERE caduca>0 AND caduca<=? RETURNING chat,id,archivo")?.query_map([ahora], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Res<_>>()?;
        if !v.is_empty() {
            self.olvida()?;
            let chats: std::collections::BTreeSet<&str> = v.iter().map(|x| x.0.as_str()).collect();
            for c in chats.into_iter().filter(|c| *c != ESTADOS) {
                self.pon_marca(c, HUBO, true)?;
            }
        }
        Ok(v)
    }

    // ── Estados ──────────────────────────────────────────────────────────
    /// Los vigentes, del más viejo al más nuevo, cada uno con la identidad
    /// con que se conoce a su autor.
    pub fn estados(&self, ahora: i64) -> Res<Vec<Mensaje>> {
        let mut v: Vec<Mensaje> =
            self.db.prepare_cached(&format!("SELECT {CAMPOS} FROM mensajes WHERE chat=? AND caduca>? AND tipo<>'eliminado' ORDER BY hora,id"))?.query_map(params![ESTADOS, ahora], fila)?.collect::<Res<_>>()?;
        self.pon_menciones(&mut v)?;
        for m in &mut v {
            m.autor = self.canonico(&m.autor)?;
        }
        Ok(v)
    }
    /// Lo da por visto. Devuelve de quién es, como llegó, si no se había visto.
    pub fn ve_estado(&self, id: &str) -> Res<Option<String>> {
        self.db
            .prepare_cached("UPDATE mensajes SET entrega=4 WHERE chat=? AND id=? AND NOT mio AND entrega<4 RETURNING autor")?
            .query_row([ESTADOS, id], |r| r.get(0))
            .optional()
    }

    // ── Comunidades ──────────────────────────────────────────────────────
    /// Todas de una vez: lo que ya no esté aquí dejó de ser de una comunidad.
    /// Devuelve si algo cambió.
    pub fn pon_comunidades(&self, v: &[(String, Puesto)]) -> Res<bool> {
        let mut nuevas: Vec<(String, String, String)> = v
            .iter()
            .map(|(chat, l)| match l {
                Puesto::Padre => (chat.clone(), String::new(), "padre".into()),
                Puesto::Avisos { de } => (chat.clone(), de.clone(), "avisos".into()),
                Puesto::Grupo { de } => (chat.clone(), de.clone(), "grupo".into()),
            })
            .collect();
        nuevas.sort();
        nuevas.dedup_by(|a, b| a.0 == b.0);
        let habia: Vec<(String, String, String)> = self.db.prepare_cached("SELECT chat,padre,que FROM comunidades ORDER BY chat")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Res<_>>()?;
        if habia == nuevas {
            return Ok(false);
        }
        let t = self.db.unchecked_transaction()?;
        t.execute("DELETE FROM comunidades", [])?;
        for (chat, padre, que) in &nuevas {
            t.execute("INSERT INTO comunidades VALUES(?,?,?)", [chat, padre, que])?;
        }
        t.commit().map(|_| true)
    }
    pub fn comunidad(&self, chat: &str) -> Res<Option<Comunidad>> {
        self.db
            .prepare_cached("SELECT k.padre,coalesce(n.nombre,''),k.que='avisos' FROM comunidades k LEFT JOIN nombres n ON n.jid=k.padre WHERE k.chat=? AND k.padre<>''")?
            .query_row([chat], |r| Ok(Comunidad { jid: r.get(0)?, nombre: r.get(1)?, avisos: r.get(2)? }))
            .optional()
    }

    // ── Chats ────────────────────────────────────────────────────────────
    /// Los que van en la lista. WhatsApp manda también «conversaciones» de
    /// gente a la que solo se conoce por un grupo, sin un solo mensaje: esas
    /// no son chats. Tampoco lo es una comunidad, sino sus grupos.
    pub fn chats(&self) -> Res<Vec<Chat>> {
        let mut q = self.db.prepare_cached(
            "SELECT c.jid,c.hora,c.sin_leer,c.fijado,c.silenciado=1 OR c.silenciado>unixepoch(),c.archivado,n.nombre,m.texto,m.tipo,m.mio,m.entrega,m.autor,
               EXISTS(SELECT 1 FROM marcas WHERE chat=c.jid AND que='no_leido'), EXISTS(SELECT 1 FROM marcas WHERE chat=c.jid AND que='fuera'), m.id,
               EXISTS(SELECT 1 FROM marcas WHERE chat=c.jid AND que='solo_menciones'), EXISTS(SELECT 1 FROM marcas WHERE chat=c.jid AND que='sin_avisos'),
               (SELECT substr(que,7) FROM marcas WHERE chat=c.jid AND que>='fondo:' AND que<'fondo;' LIMIT 1),k.padre,p.nombre,k.que='avisos'
             FROM chats c LEFT JOIN nombres n ON n.jid=c.jid LEFT JOIN comunidades k ON k.chat=c.jid LEFT JOIN nombres p ON p.jid=k.padre
             LEFT JOIN mensajes m ON m.chat=c.jid AND m.id=(SELECT id FROM mensajes WHERE chat=c.jid ORDER BY hora DESC,id DESC LIMIT 1)
             WHERE c.hora>0 AND (m.id IS NOT NULL OR (c.jid LIKE '%@g.us' AND ifnull(k.que,'')<>'padre') OR c.fijado OR c.sin_leer>0
               OR EXISTS(SELECT 1 FROM marcas WHERE chat=c.jid AND que IN ('no_leido','hubo')))
             ORDER BY c.fijado DESC,c.hora DESC,c.jid",
        )?;
        let filas: Vec<(Chat, Option<String>, Option<String>)> = q
            .query_map([], |r| {
                let jid: String = r.get(0)?;
                let tipo = r.get::<_, Option<String>>(8)?.map(|t| Tipo::de_clave(&t));
                let texto: String = r.get::<_, Option<String>>(7)?.unwrap_or_default();
                let texto = recorta(texto.split_whitespace().collect::<Vec<_>>().join(" ").as_str(), 90);
                let resumen = match tipo {
                    None => String::new(),
                    Some(Tipo::Texto | Tipo::Interactivo) if !texto.is_empty() => texto,
                    Some(t) if texto.is_empty() => t.resumen().to_owned(),
                    Some(t) => format!("{}: {texto}", t.resumen()),
                };
                Ok((
                    Chat {
                        nombre: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
                        grupo: jid.ends_with("@g.us"),
                        hora: r.get(1)?,
                        sin_leer: r.get(2)?,
                        fijado: r.get(3)?,
                        silenciado: r.get(4)?,
                        archivado: r.get(5)?,
                        marcado: r.get(12)?,
                        fuera: r.get(13)?,
                        interes: interes_de(r.get(15)?, r.get(16)?),
                        fondo: r.get(17)?,
                        comunidad: r
                            .get::<_, Option<String>>(18)?
                            .filter(|p| !p.is_empty())
                            .map(|jid| Ok::<_, rusqlite::Error>(Comunidad { jid, nombre: r.get::<_, Option<String>>(19)?.unwrap_or_default(), avisos: r.get(20)? }))
                            .transpose()?,
                        resumen,
                        de: String::new(),
                        nombra: vec![],
                        ultimo_mio: r.get::<_, Option<bool>>(9)?.unwrap_or(false),
                        ultima_entrega: Entrega::de(r.get::<_, Option<i64>>(10)?.unwrap_or(2)),
                        jid,
                    },
                    r.get(11)?,
                    r.get(14)?,
                ))
            })?
            .collect::<Res<_>>()?;
        filas
            .into_iter()
            .map(|(mut c, autor, id)| {
                if let Some(k) = c.comunidad.as_ref().filter(|k| k.avisos && !k.nombre.is_empty()) {
                    c.nombre = avisos_de(&k.nombre);
                }
                if c.nombre.is_empty() {
                    c.nombre = self.nombre(&c.jid)?;
                }
                if c.resumen.contains('@')
                    && let Some(id) = id
                {
                    c.nombra = self.quienes(&c.jid, &c.resumen, self.dichos(&c.jid, &id)?.as_ref().map(|d| &d.0[..]))?;
                }
                if let Some(a) = autor.filter(|a| c.grupo && !c.ultimo_mio && !a.is_empty() && !c.resumen.is_empty()) {
                    let n = self.visible(&a)?.unwrap_or_else(|| ANONIMO.into());
                    c.de = n.split_whitespace().next().unwrap_or(&n).to_owned();
                }
                Ok(c)
            })
            .collect()
    }
    pub fn suma_sin_leer(&self, chat: &str) -> Res<()> {
        self.db.execute("UPDATE chats SET sin_leer=sin_leer+1 WHERE jid=?", [chat]).map(|_| ())
    }
    pub fn pon_sin_leer(&self, chat: &str, n: u32) -> Res<bool> {
        // Leerlo le quita también la señal que se le puso a mano.
        let marca = n == 0 && self.pon_marca(chat, NO_LEIDO, false)?;
        Ok(self.db.execute("UPDATE chats SET sin_leer=?2 WHERE jid=?1 AND sin_leer<>?2", params![chat, n])? > 0 || marca)
    }
    /// Los últimos recibidos sin leer, para confirmar su lectura: (id, autor).
    pub fn por_leer(&self, chat: &str) -> Res<Vec<(String, String)>> {
        self.db
            .prepare_cached("SELECT id,autor FROM mensajes WHERE chat=?1 AND NOT mio ORDER BY hora DESC,id DESC LIMIT (SELECT min(sin_leer,200) FROM chats WHERE jid=?1)")?
            .query_map([chat], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect()
    }
    pub fn marca(&self, chat: &str, campo: Marca, si: bool) -> Res<bool> {
        let c = match campo {
            Marca::Fijado => "fijado",
            Marca::Archivado => "archivado",
        };
        Ok(self.db.execute(&format!("INSERT INTO chats(jid,{c}) VALUES(?1,?2) ON CONFLICT(jid) DO UPDATE SET {c}=?2 WHERE {c}<>?2"), params![chat, si])? > 0)
    }
    /// Con qué dirección escribirle: la última que usó WhatsApp para ese chat.
    pub fn pon_envio(&self, chat: &str, envio: &str) -> Res<()> {
        self.db.prepare_cached("UPDATE chats SET envio=?2 WHERE jid=?1 AND envio IS NOT ?2")?.execute([chat, envio]).map(|_| ())
    }
    pub fn envio(&self, chat: &str) -> Res<String> {
        Ok(self.db.query_row("SELECT envio FROM chats WHERE jid=?", [chat], |r| r.get::<_, Option<String>>(0)).optional()?.flatten().unwrap_or_else(|| chat.to_owned()))
    }

    /// Segundos que duran los mensajes nuevos de este chat; 0 = para siempre.
    pub fn pon_temporal(&self, chat: &str, segundos: u32) -> Res<()> {
        self.db.prepare_cached("UPDATE chats SET temporal=?2 WHERE jid=?1 AND temporal<>?2")?.execute(params![chat, segundos]).map(|_| ())
    }
    pub fn temporal(&self, chat: &str) -> Res<u32> {
        Ok(self.db.query_row("SELECT temporal FROM chats WHERE jid=?", [chat], |r| r.get(0)).optional()?.unwrap_or(0))
    }

    // ── Fotos de perfil ──────────────────────────────────────────────────
    /// Quiénes escribieron hace poco en un chat, del más reciente al más viejo.
    pub fn autores(&self, chat: &str) -> Res<Vec<String>> {
        self.db
            .prepare_cached("SELECT autor FROM (SELECT autor,hora FROM mensajes WHERE chat=? AND NOT mio AND autor<>'' ORDER BY hora DESC,id DESC LIMIT 200) GROUP BY autor ORDER BY max(hora) DESC,autor")?
            .query_map([chat], |r| r.get(0))?
            .collect()
    }
    /// Las versiones de antes anotaban «no tiene foto» sin haber dicho qué
    /// grupo se comparte. Se vuelve a preguntar, una sola vez.
    pub fn revisa_sin_foto(&self) -> Res<()> {
        if self.ajuste("fotos_con_grupo")?.is_none() {
            self.db.execute("DELETE FROM fotos WHERE archivo IS NULL", [])?;
            self.pon_ajuste("fotos_con_grupo", "1")?;
        }
        Ok(())
    }
    /// Lo último que se supo: (cuándo, archivo). Sin archivo: no tiene foto.
    pub fn foto(&self, jid: &str) -> Res<Option<(i64, Option<PathBuf>)>> {
        self.db.prepare_cached("SELECT hora,archivo FROM fotos WHERE jid=?")?.query_row([jid], |r| Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.map(PathBuf::from)))).optional()
    }
    pub fn pon_foto(&self, jid: &str, hora: i64, archivo: Option<&Path>) -> Res<()> {
        self.db.execute("INSERT OR REPLACE INTO fotos VALUES(?,?,?)", params![jid, hora, archivo.map(|a| a.to_string_lossy().into_owned())]).map(|_| ())
    }

    pub fn borra_todo(&self) -> Res<()> {
        self.db.execute_batch("DELETE FROM mensajes; DELETE FROM chats; DELETE FROM nombres; DELETE FROM alias; DELETE FROM reacciones; DELETE FROM eliminados; DELETE FROM fotos; DELETE FROM menciones; DELETE FROM ajustes; VACUUM;")
    }

    // ── Importar el IDKChat de Electron ──────────────────────────────────
    /// Copia los mensajes, nombres y archivados. Lo que ya está aquí se
    /// respeta. Abre la base vieja en solo lectura.
    pub fn importa(&mut self, vieja: &Path) -> Result<usize, String> {
        let e = |e: rusqlite::Error| e.to_string();
        let v = Connection::open_with_flags(vieja, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(e)?;
        v.busy_timeout(std::time::Duration::from_secs(5)).map_err(e)?;
        let ahora = crate::ahora();
        self.lote(|h| {
            if let Ok(mut q) = v.prepare("SELECT jid,name FROM names") {
                for f in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
                    let (j, n) = f?;
                    h.nombra(&j, &n, Origen::Importado)?;
                }
            }
            let mut n = 0;
            let mut q = v.prepare("SELECT body,raw,actors FROM messages ORDER BY ts")?;
            let mut filas = q.query([])?;
            while let Some(f) = filas.next()? {
                let cuerpo: Vec<u8> = f.get(0)?;
                let crudo: Option<Vec<u8>> = f.get(1)?;
                let quienes: Option<Vec<u8>> = f.get(2)?;
                let Some(m) = viejo(&cuerpo, crudo.unwrap_or_default(), ahora) else { continue };
                let chat = h.canonico(&m.nuevo.chat)?;
                if h.existe(&chat, &m.nuevo.id)? {
                    continue;
                }
                let (id, editado) = (m.nuevo.id.clone(), m.editado);
                h.guarda(&Nuevo { chat: chat.clone(), ..m.nuevo })?;
                let quienes: HashMap<String, String> = quienes.and_then(|q| serde_json::from_slice(&q).ok()).unwrap_or_default();
                for (autor, emoji) in quienes {
                    h.reacciona(&chat, &id, &autor, &emoji)?;
                }
                if editado {
                    h.db.prepare_cached("UPDATE mensajes SET editado=1 WHERE chat=? AND id=?")?.execute([&chat, &id])?;
                }
                n += 1;
            }
            if let Ok(mut q) = v.prepare("SELECT jid,value FROM archived") {
                for f in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))? {
                    let (j, si) = f?;
                    let j = h.canonico(&j)?;
                    h.marca(&j, Marca::Archivado, si)?;
                }
            }
            Ok(n)
        })
        .map_err(e)
    }
}

impl Historial {
    /// La colección de stickers del IDKChat anterior, copiada a `carpeta`.
    pub fn importa_stickers(&self, vieja: &Path, carpeta: &Path) -> Result<usize, String> {
        let e = |e: rusqlite::Error| e.to_string();
        let v = Connection::open_with_flags(vieja, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(e)?;
        let Ok(mut q) = v.prepare("SELECT data,saved FROM saved_stickers ORDER BY saved") else { return Ok(0) };
        let filas: Vec<(Vec<u8>, i64)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Res<_>>().map_err(e)?;
        crate::crear_privada(carpeta).map_err(|e| e.to_string())?;
        for (i, (d, hora)) in filas.iter().enumerate() {
            let ruta = carpeta.join(format!("{}.webp", crate::huella(d)));
            std::fs::write(&ruta, d).map_err(|e| e.to_string())?;
            self.usa_sticker(&ruta, *hora + i as i64).map_err(e)?;
        }
        Ok(filas.len())
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Marca {
    Fijado,
    Archivado,
}

struct Viejo {
    nuevo: Nuevo,
    editado: bool,
}

/// Un mensaje guardado por el motor en Go (el JSON de su tipo `Msg`).
fn viejo(cuerpo: &[u8], crudo: Vec<u8>, ahora: i64) -> Option<Viejo> {
    let v: serde_json::Value = serde_json::from_slice(cuerpo).ok()?;
    let t = |k: &str| v[k].as_str().unwrap_or("").to_owned();
    let (chat, id, hora) = (t("chat"), t("id"), v["time"].as_i64().unwrap_or(0));
    if id.is_empty() || hora <= 0 || !crate::chat_admitido(&chat) || v["groupStatus"].as_bool() == Some(true) {
        return None;
    }
    let caduca = v["expiresAt"].as_i64().unwrap_or(0);
    if caduca > 0 && caduca <= ahora {
        return None;
    }
    // Si se guardó el protobuf del archivo, manda sobre el JSON.
    let mut c = match (!crudo.is_empty()).then(|| protobuf_codec::message_decode(&crudo[..]).ok()).flatten().map(|m| decodifica::decodifica(&m)) {
        Some(Decodificado::Contenido(c)) => *c,
        _ => Contenido::default(),
    };
    let texto = t("text");
    let media = &v["media"];
    match t("kind").as_str() {
        "text" | "" => c.tipo = Tipo::Texto,
        "image" => c.tipo = Tipo::Imagen,
        "video" if c.tipo != Tipo::Gif => c.tipo = Tipo::Video,
        "audio" if c.tipo != Tipo::Voz => c.tipo = if media["isVoice"].as_bool() == Some(true) { Tipo::Voz } else { Tipo::Audio },
        "sticker" => c.tipo = Tipo::Sticker,
        "document" => c.tipo = Tipo::Documento,
        "contact" => c.tipo = Tipo::Contacto,
        "location" => c.tipo = Tipo::Ubicacion,
        "poll" => c.tipo = Tipo::Encuesta,
        "rich" | "interactive" => c.tipo = Tipo::Interactivo,
        "deleted" => c = Contenido { tipo: Tipo::Eliminado, ..Default::default() },
        "video" | "audio" => {}
        "protocol" | "reaction" | "poll_update" => return None,
        _ => c.tipo = Tipo::Desconocido,
    }
    c.texto = match c.tipo {
        Tipo::Eliminado => String::new(),
        // El Go guardaba «📷 Imagen» y parecidos cuando no había descripción.
        t if t.tiene_archivo() => media["caption"].as_str().unwrap_or("").trim().to_owned(),
        _ => texto,
    };
    if c.medio.is_none() && media.is_object() && c.tipo.tiene_archivo() {
        let n = |k: &str| media[k].as_u64().unwrap_or(0);
        c.medio = Some(Medio {
            mime: media["mime"].as_str().unwrap_or("").into(),
            nombre: media["filename"].as_str().unwrap_or("").into(),
            ancho: n("width") as u32,
            alto: n("height") as u32,
            segundos: n("duration") as u32,
            bytes: n("size"),
            animado: media["isAnimated"].as_bool().unwrap_or(false),
            onda: vec![],
        });
    }
    let r = &v["advanced"]["reply"];
    if let Some(id) = r["id"].as_str().filter(|i| !i.is_empty() && c.tipo != Tipo::Eliminado) {
        c.cita = Some(Cita { id: id.into(), autor: r["participant"].as_str().unwrap_or("").into(), texto: r["preview"].as_str().unwrap_or("").into(), ..Default::default() });
    }
    c.expira = if caduca > hora { (caduca - hora) as u32 } else { 0 };
    let mio = v["mine"].as_bool().unwrap_or(false);
    Some(Viejo { nuevo: Nuevo { chat, id, autor: t("sender"), mio, hora, entrega: Entrega::Enviado, contenido: c }, editado: v["advanced"]["edited"].as_bool() == Some(true) })
}

#[cfg(test)]
mod pruebas {
    use crate::especial::{Botonera, Clase, Encuesta, Hoja};
    use super::*;

    const ANA: &str = "573001@s.whatsapp.net";
    const ANA_LID: &str = "999@lid";
    const YO: &str = "573009@s.whatsapp.net";

    fn msj(chat: &str, id: &str, hora: i64, texto: &str) -> Nuevo {
        Nuevo {
            chat: chat.into(),
            id: id.into(),
            autor: chat.into(),
            mio: false,
            hora,
            entrega: Entrega::Enviado,
            contenido: Contenido { tipo: Tipo::Texto, texto: texto.into(), ..Default::default() },
        }
    }
    fn mio(chat: &str, id: &str, hora: i64) -> Nuevo {
        Nuevo { mio: true, autor: YO.into(), entrega: Entrega::Pendiente, ..msj(chat, id, hora, "x") }
    }

    #[test]
    fn paginas_en_orden_y_sin_repetir() {
        let h = Historial::en_memoria().unwrap();
        // Varios en el mismo segundo: lo que rompe las páginas ingenuas.
        for i in 0..150 {
            h.guarda(&msj(ANA, &format!("M{i:03}"), 1000 + i / 7, &i.to_string())).unwrap();
        }
        let mut todos = vec![];
        let mut antes: Option<(i64, String)> = None;
        loop {
            let v = h.pagina(ANA, antes.as_ref().map(|(a, b)| (*a, b.as_str())), 40).unwrap();
            let Some(p) = v.first() else { break };
            antes = Some((p.hora, p.id.clone()));
            todos.splice(0..0, v.into_iter().map(|m| m.texto));
        }
        assert_eq!(todos, (0..150).map(|i| i.to_string()).collect::<Vec<_>>());
    }

    #[test]
    fn lo_especial_sigue_a_su_mensaje_y_se_va_con_el() {
        let h = Historial::en_memoria().unwrap();
        let mut n = msj(ANA_LID, "P", 5, "¿?");
        n.contenido.tipo = Tipo::Encuesta;
        n.contenido.extra = Extra::Encuesta(Encuesta { opciones: vec!["a".into(), "b".into()], ..Default::default() });
        n.contenido.reserva = vec![1; 32];
        h.guarda(&n).unwrap();
        h.pon_voto(ANA_LID, "P", ANA, &[1], 1).unwrap();
        h.une(ANA_LID, ANA).unwrap();
        let Extra::Encuesta(e) = h.mensaje(ANA, "P").unwrap().unwrap().extra else { panic!("se perdió la encuesta") };
        assert!(e.votable && e.cuenta(1) == 1);
        let quedan = || h.db.query_row("SELECT (SELECT count(*) FROM extras)+(SELECT count(*) FROM votos)", [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(quedan(), 2);
        h.elimina(ANA, "P").unwrap();
        assert_eq!(quedan(), 0, "eliminar no deja ni el secreto ni los votos");
        h.guarda(&Nuevo { id: "Q".into(), chat: ANA.into(), ..n }).unwrap();
        h.quita(ANA, "Q").unwrap();
        assert_eq!(quedan(), 0);
    }

    #[test]
    fn la_foto_de_una_cita_se_guarda_o_sale_del_original() {
        let h = Historial::en_memoria().unwrap();
        let mut foto = msj(ANA, "F", 1, "");
        (foto.contenido.tipo, foto.contenido.mini) = (Tipo::Imagen, vec![0, 255, 16]);
        h.guarda(&foto).unwrap();
        let cita = |id: &str, mini: &[u8]| Some(Cita { id: id.into(), mini: mini.to_vec(), ..Default::default() });
        for (id, c) in [("A", cita("F", &[])), ("B", cita("otro", &[7, 171])), ("C", cita("otro", &[]))] {
            let mut n = msj(ANA, id, 2, "x");
            n.contenido.cita = c;
            h.guarda(&n).unwrap();
        }
        let mini = |id: &str| h.mensaje(ANA, id).unwrap().unwrap().cita.unwrap().mini;
        assert_eq!((mini("A"), mini("B"), mini("C")), (vec![0, 255, 16], vec![7, 171], vec![]));
        h.elimina(ANA, "F").unwrap();
        assert!(mini("A").is_empty(), "si se eliminó, no se enseña");
    }

    #[test]
    fn los_recibos_y_las_tarjetas_de_antes_y_de_ahora() {
        let h = Historial::en_memoria().unwrap();
        let guarda = |id: &str, reserva: &[u8], clave: &str| {
            let mut n = msj(ANA, id, 5, "x");
            n.contenido.tipo = Tipo::Interactivo;
            n.contenido.extra = Extra::Botones(Botonera { clase: Clase::Nativo, hojas: vec![Hoja { clave: clave.into(), ..Default::default() }] });
            n.contenido.reserva = reserva.to_vec();
            h.guarda(&n).unwrap();
        };
        let clave = |id: &str| match h.mensaje(ANA, id).unwrap().unwrap().extra {
            Extra::Botones(b) => b.hojas[0].clave.clone(),
            x => panic!("{x:?}"),
        };
        // Uno guardado antes de saber bajar su foto la aprende si vuelve.
        guarda("A", &[], "");
        h.db.execute(r#"UPDATE extras SET datos='{"Botones":{"clase":"Nativo","hojas":[{"titulo":"T","texto":"","pie":"","foto":"","botones":[]}]}}'"#, []).unwrap();
        assert_eq!(clave("A"), "");
        guarda("A", &[1], "aa");
        assert_eq!(clave("A"), "aa");
        guarda("A", &[2], "bb");
        assert_eq!((clave("A"), h.reserva(ANA, "A").unwrap()), ("aa".into(), Some(vec![1])), "después ya no cambia");
    }

    #[test]
    fn repetido_no_cuenta_como_nuevo() {
        let h = Historial::en_memoria().unwrap();
        assert!(h.guarda(&msj(ANA, "A", 1, "uno")).unwrap());
        assert!(!h.guarda(&msj(ANA, "A", 1, "otro")).unwrap());
        assert_eq!(h.mensaje(ANA, "A").unwrap().unwrap().texto, "uno");
    }

    #[test]
    fn la_entrega_solo_avanza() {
        let h = Historial::en_memoria().unwrap();
        h.guarda(&mio(ANA, "A", 1)).unwrap();
        assert!(h.entrega(ANA, "A", Entrega::Leido).unwrap());
        assert!(!h.entrega(ANA, "A", Entrega::Entregado).unwrap());
        h.fallo(ANA, "A").unwrap();
        assert_eq!(h.mensaje(ANA, "A").unwrap().unwrap().entrega, Entrega::Leido);
        h.guarda(&mio(ANA, "B", 2)).unwrap();
        assert_eq!(h.pendientes_a_fallo().unwrap(), 1);
        assert_eq!(h.mensaje(ANA, "B").unwrap().unwrap().entrega, Entrega::Fallo);
        assert!(h.a_pendiente(ANA, "B").unwrap());
    }

    #[test]
    fn borrar_antes_de_que_llegue_y_despues() {
        let h = Historial::en_memoria().unwrap();
        h.elimina(ANA, "A").unwrap();
        h.guarda(&msj(ANA, "A", 5, "llegó tarde")).unwrap();
        let m = h.mensaje(ANA, "A").unwrap().unwrap();
        assert_eq!((m.tipo, m.texto.as_str()), (Tipo::Eliminado, ""));
        h.guarda(&msj(ANA, "B", 6, "hola")).unwrap();
        h.reacciona(ANA, "B", YO, "🔥").unwrap();
        h.elimina(ANA, "B").unwrap();
        let m = h.mensaje(ANA, "B").unwrap().unwrap();
        assert!(m.tipo == Tipo::Eliminado && m.texto.is_empty() && m.reacciones.is_empty());
        assert!(!h.edita(ANA, "B", "revive", &[]).unwrap());
    }

    #[test]
    fn junta_el_chat_lid_con_el_del_telefono() {
        let h = Historial::en_memoria().unwrap();
        h.guarda(&msj(ANA_LID, "A", 10, "por lid")).unwrap();
        h.suma_sin_leer(ANA_LID).unwrap();
        h.guarda(&msj(ANA, "B", 5, "por teléfono")).unwrap();
        assert_eq!(h.chats().unwrap().len(), 2);
        assert!(h.une(ANA_LID, ANA).unwrap());
        assert!(!h.une(ANA_LID, ANA).unwrap(), "la segunda vez no hay nada que juntar");
        let c = h.chats().unwrap();
        assert_eq!((c.len(), c[0].jid.as_str(), c[0].hora, c[0].sin_leer), (1, ANA, 10, 1));
        assert_eq!(h.pagina(ANA, None, 9).unwrap().len(), 2);
        assert_eq!(h.canonico(ANA_LID).unwrap(), ANA);
    }

    /// Una base de una versión anterior, en un archivo aparte.
    pub(crate) fn de_antes(sql: &str) -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().join("h.db");
        Connection::open(&r).unwrap().execute_batch(sql).unwrap();
        (d, r)
    }
    const BASES: [&str; 2] = [include_str!("../recursos/base-1.0.0.sql"), include_str!("../recursos/base-noche.sql")];

    #[test]
    fn abre_las_bases_de_antes_con_sus_menciones() {
        for sql in BASES {
            let (_d, r) = de_antes(sql);
            for _ in 0..2 {
                let h = Historial::abrir(&r).unwrap();
                let v = h.pagina("120363@g.us", None, 9).unwrap();
                let quien = |n: &[Nombrado]| n.iter().map(|n| h.visible(&n.jid).unwrap()).collect::<Vec<_>>();
                assert_eq!(quien(&v[0].nombra), [Some("꧁𝕬𝖑𝖕𝖍𝖆꧂".to_owned()), Some("Ana García".to_owned())]);
                assert_eq!(quien(&v[0].cita.as_ref().unwrap().nombra).len(), 1, "también en la cita");
                assert_eq!(quien(&v[1].nombra), [None], "se sabe que es alguien, pero no quién");
                let c = h.chats().unwrap();
                assert_eq!((c.len(), c[0].nombra.len(), c[0].sin_leer), (2, 1, 2));
                assert_eq!(h.mensaje("573001@s.whatsapp.net", "C").unwrap().unwrap().texto, "qué más");
            }
            // Y la de antes puede seguir escribiendo en ella.
            let v = Connection::open(&r).unwrap();
            v.execute("UPDATE mensajes SET tipo='eliminado',texto='' WHERE id='A'", []).unwrap();
            v.execute("DELETE FROM mensajes WHERE id='B'", []).unwrap();
        }
    }

    #[test]
    fn lo_dicho_al_telefono_de_meta_pasa_a_su_chat() {
        let h = Historial::en_memoria().unwrap();
        h.guarda(&msj(META_TEL, "A", 5, "hola")).unwrap();
        h.toca(META_TEL, 5).unwrap();
        assert!(h.muda(META_TEL, META).unwrap() && !h.muda(META_TEL, META).unwrap());
        let c = h.chats().unwrap();
        assert_eq!((c.len(), c[0].jid.as_str(), c[0].nombre.as_str()), (1, META, "Meta AI"));
        assert_eq!(h.pagina(META, None, 9).unwrap().len(), 1);
    }

    #[test]
    fn un_rich_se_edita_entero() {
        const G: &str = "120363@g.us";
        let h = Historial::en_memoria().unwrap();
        // Un Rich cambia entero, pero repetido no cuenta como editado.
        let rico = |t: &str, p: &str| Contenido { tipo: Tipo::Interactivo, texto: t.into(), extra: Extra::Rico(crate::especial::Rico { bloques: vec![crate::especial::Bloque::Estado(t.into(), false)], pagina: Some("Juego".into()) }), reserva: p.into(), ..Default::default() };
        let mut n = msj(G, "R", 9, "");
        n.contenido = rico("0 %", "<p>uno");
        h.guarda(&n).unwrap();
        assert!(!h.rehace(G, "R", &rico("0 %", "<p>uno"), true).unwrap());
        assert!(!h.mensaje(G, "R").unwrap().unwrap().editado);
        assert!(h.rehace(G, "R", &rico("100 %", "<p>dos"), true).unwrap());
        let m = h.mensaje(G, "R").unwrap().unwrap();
        assert_eq!((m.texto.as_str(), m.editado, m.extra), ("100 %", true, rico("100 %", "").extra));
        assert_eq!(h.reserva(G, "R").unwrap().unwrap(), b"<p>dos");
        // Con un video ya bajado sigue siendo lo mismo, y no olvida cuánto dura.
        let hoja = |segundos| crate::especial::Hoja { clave: "ab".into(), video: true, segundos, ..Default::default() };
        let video = |t: &str| Contenido { extra: Extra::Rico(crate::especial::Rico { bloques: vec![crate::especial::Bloque::Estado(t.into(), false), crate::especial::Bloque::Foto(Box::new(hoja(0)))], pagina: None }), ..rico(t, "v") };
        assert!(h.rehace(G, "R", &video("uno"), false).unwrap());
        let mut x = h.mensaje(G, "R").unwrap().unwrap();
        assert!(!x.editado, "lo va escribiendo");
        x.extra.hojas_mut()[0].segundos = 7;
        h.cambia_extra(G, "R", &x.extra).unwrap();
        assert!(!h.rehace(G, "R", &video("uno"), true).unwrap());
        assert!(h.rehace(G, "R", &video("dos"), true).unwrap());
        assert_eq!(h.mensaje(G, "R").unwrap().unwrap().extra.hojas(), [&hoja(7)]);
        h.edita(G, "R", "solo texto", &[]).unwrap();
        assert_eq!(h.mensaje(G, "R").unwrap().unwrap().extra, Extra::Nada);
    }

    #[test]
    fn quien_es_cada_mencion() {
        const G: &str = "120363@g.us";
        let h = Historial { yo: YO.into(), ..Historial::en_memoria().unwrap() };
        h.une("9990001112@lid", ANA).unwrap();
        h.une("77700011122233@lid", YO).unwrap();
        let mut m = msj(G, "A", 1, "@9990001112 @573001000 @48748013084890 @77700011122233 @573002000");
        m.contenido.nombra = Some(vec!["9990001112@lid".into(), "48748013084890@lid".into(), "77700011122233@lid".into(), "573002000:4@s.whatsapp.net".into()]);
        h.guarda(&m).unwrap();
        let v = h.mensaje(G, "A").unwrap().unwrap().nombra;
        assert_eq!(v.iter().map(|n| n.num.as_str()).collect::<Vec<_>>(), ["9990001112", "48748013084890", "77700011122233", "573002000"], "el número suelto no es una mención");
        assert!(v[2].yo && v[2].jid == YO && v[2].escrito() == "77700011122233@lid");
        assert_eq!(h.visible("48748013084890@lid").unwrap(), None);
        assert_eq!(h.visible("573002000@s.whatsapp.net").unwrap().unwrap(), "+573002000");
        // El texto con teléfono y la lista con @lid.
        assert_eq!(h.quienes(G, "hola @5730019", Some(&["5730019@lid".into()])).unwrap()[0].jid, "5730019@lid");
        h.une("5730019@lid", "573111222@s.whatsapp.net").unwrap();
        assert_eq!(h.quienes(G, "hola @573111222", Some(&["5730019@lid".into()])).unwrap()[0].jid, "573111222@s.whatsapp.net");
        // Al corregir se vuelve a decir a quién nombra, y al borrar se olvida.
        h.edita(G, "A", "mejor @573002000", &["573002000@s.whatsapp.net".into()]).unwrap();
        assert_eq!(h.mensaje(G, "A").unwrap().unwrap().nombra.len(), 1);
        h.elimina(G, "A").unwrap();
        assert!(h.dichos(G, "A").unwrap().is_none());
    }

    #[test]
    fn buscar_un_nombre_encuentra_donde_lo_nombran() {
        let h = Historial::en_memoria().unwrap();
        h.une("48748013084890@lid", ANA).unwrap();
        h.nombra(ANA, "Ana García", Origen::Guardado).unwrap();
        h.guarda(&msj("120363@g.us", "A", 1, "ven @48748013084890")).unwrap();
        h.guarda(&msj("120363@g.us", "B", 2, "nada que ver, a@b.co")).unwrap();
        for q in ["garcía", "@ana", "ana g"] {
            let v = h.busca(q, None).unwrap();
            assert_eq!((v.len(), v[0].nombra.len()), (1, 1), "{q}");
        }
        assert!(h.busca("%", None).unwrap().is_empty());
    }

    #[test]
    fn el_nombre_se_queda_al_saber_el_telefono() {
        let h = Historial::en_memoria().unwrap();
        h.nombra(ANA_LID, "anita", Origen::Perfil).unwrap();
        h.une(ANA_LID, ANA).unwrap();
        assert_eq!((h.nombre(ANA).unwrap(), h.nombre(ANA_LID).unwrap()), ("anita".into(), "anita".into()));
        h.nombra("888@lid", "perfil", Origen::Perfil).unwrap();
        h.nombra("573008@s.whatsapp.net", "Contacto", Origen::Guardado).unwrap();
        h.une("888@lid", "573008@s.whatsapp.net").unwrap();
        assert_eq!(h.nombre("888@lid").unwrap(), "Contacto", "manda el contacto");
    }

    #[test]
    fn el_mejor_nombre_gana() {
        let h = Historial::en_memoria().unwrap();
        assert_eq!(h.nombre("573001234567@s.whatsapp.net").unwrap(), "+573001234567");
        h.nombra(ANA, "~ana~", Origen::Perfil).unwrap();
        h.nombra(ANA, "Ana García", Origen::Guardado).unwrap();
        assert!(!h.nombra(ANA, "otra cosa", Origen::Perfil).unwrap());
        assert_eq!(h.nombre(ANA).unwrap(), "Ana García");
    }

    #[test]
    fn temporales_se_van_y_devuelven_su_archivo() {
        let h = Historial::en_memoria().unwrap();
        let mut m = msj(ANA, "A", 100, "breve");
        m.contenido.expira = 60;
        h.guarda(&m).unwrap();
        h.pon_archivo(ANA, "A", Path::new("/x/y.jpg")).unwrap();
        assert!(h.vencidos(159).unwrap().is_empty());
        assert_eq!(h.vencidos(160).unwrap()[0].2.as_deref(), Some("/x/y.jpg"));
        assert!(h.mensaje(ANA, "A").unwrap().is_none());
    }

    #[test]
    fn busca_y_salta_al_mensaje() {
        let h = Historial::en_memoria().unwrap();
        for i in 0..200 {
            h.guarda(&msj(ANA, &format!("M{i:03}"), 1000 + i, if i == 100 { "La CANCIÓN del ñandú" } else { "nada" })).unwrap();
        }
        let v = h.busca("cancion del nandu", None).unwrap();
        assert_eq!(v.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["M100"]);
        assert!(h.busca("cancion", Some("otro@g.us")).unwrap().is_empty());
        let (v, antes, despues) = h.alrededor(ANA, "M100").unwrap().unwrap();
        assert_eq!((v.len(), v[40].id.as_str(), antes, despues), (121, "M100", true, true));
        let u = v.last().unwrap();
        let d = h.siguientes(ANA, (u.hora, &u.id), 60).unwrap();
        assert_eq!((d.len(), d[0].id.as_str(), d.last().unwrap().id.as_str()), (19, "M181", "M199"));
    }

    #[test]
    fn vaciar_y_eliminar_un_chat() {
        let h = Historial::en_memoria().unwrap();
        for (i, t) in [(10, "a"), (20, "b"), (30, "c")] {
            h.guarda(&msj(ANA, t, i, t)).unwrap();
        }
        h.pon_archivo(ANA, "a", Path::new("/x/a.jpg")).unwrap();
        h.reacciona(ANA, "a", "yo", "👍").unwrap();
        h.pon_sin_leer(ANA, 2).unwrap();
        // Lo que llegó después de pedirlo se conserva.
        assert_eq!(h.aplica(ANA, &Cambio::Eliminar { hasta: 20 }).unwrap(), [PathBuf::from("/x/a.jpg")]);
        let c = h.chats().unwrap().remove(0);
        assert_eq!((c.resumen.as_str(), c.sin_leer), ("c", 2));
        // Vaciado sigue en la lista; eliminado, no, hasta que llegue algo.
        h.aplica(ANA, &Cambio::Vaciar { hasta: 30 }).unwrap();
        let c = h.chats().unwrap().remove(0);
        assert_eq!((c.resumen.as_str(), c.sin_leer), ("", 0));
        h.aplica(ANA, &Cambio::Eliminar { hasta: 30 }).unwrap();
        assert!(h.chats().unwrap().is_empty());
        h.guarda(&msj(ANA, "d", 40, "volví")).unwrap();
        assert_eq!(h.chats().unwrap().len(), 1);
    }
    #[test]
    fn quien_nunca_escribio_no_es_un_chat() {
        let h = Historial::en_memoria().unwrap();
        let ver = |h: &Historial| h.chats().unwrap().into_iter().map(|c| c.jid).collect::<Vec<_>>();
        const G: &str = "120363000000000001@g.us";
        // Como llegan al vincular: con hora, y sin ningún mensaje.
        h.toca(ANA, 50).unwrap();
        h.toca(G, 40).unwrap();
        assert_eq!(ver(&h), [G], "un grupo callado sí es un chat");
        // Señalarlo o fijarlo es querer verlo.
        h.marca(ANA, Marca::Fijado, true).unwrap();
        assert_eq!(ver(&h).len(), 2);
        h.marca(ANA, Marca::Fijado, false).unwrap();
        h.pon_marca(ANA, NO_LEIDO, true).unwrap();
        assert_eq!(ver(&h).len(), 2);
        h.pon_sin_leer(ANA, 0).unwrap();
        assert_eq!(ver(&h), [G]);
        // Vaciar uno donde no había nada no lo trae.
        h.aplica(ANA, &Cambio::Vaciar { hasta: 60 }).unwrap();
        assert_eq!(ver(&h), [G]);
        // Con un mensaje aparece, y se queda aunque ese mensaje caduque.
        let mut m = msj(ANA, "a", 70, "hola");
        m.contenido.expira = 10;
        h.guarda(&m).unwrap();
        assert_eq!(ver(&h), [ANA, G]);
        assert_eq!(h.vencidos(100).unwrap().len(), 1);
        assert_eq!(ver(&h), [ANA, G]);
        h.aplica(ANA, &Cambio::Eliminar { hasta: 100 }).unwrap();
        h.toca(ANA, 110).unwrap();
        assert_eq!(ver(&h), [G], "eliminado no vuelve porque WhatsApp lo mencione");
    }
    #[test]
    fn los_estados_viven_aparte() {
        const LID: &str = "77000011122233@lid";
        let h = Historial::en_memoria().unwrap();
        let pon = |id: &str, hora: i64| {
            let mut m = msj(ESTADOS, id, hora, "playa");
            m.autor = LID.into();
            m.contenido.expira = DURA_ESTADO as u32;
            h.guarda(&m).unwrap()
        };
        assert!(pon("b", 200) && pon("a", 100));
        h.une(LID, ANA).unwrap();
        let v = h.estados(300).unwrap();
        assert_eq!(v.iter().map(|m| (m.id.as_str(), m.autor.as_str())).collect::<Vec<_>>(), [("a", ANA), ("b", ANA)]);
        // Ni en la lista de chats ni en las búsquedas.
        assert!(h.chats().unwrap().is_empty() && h.busca("playa", None).unwrap().is_empty());
        // Visto una vez; que vuelva a llegar no lo hace nuevo.
        assert_eq!(h.ve_estado("a").unwrap().as_deref(), Some(LID), "se confirma con la identidad con que llegó");
        assert!(h.ve_estado("a").unwrap().is_none() && !pon("a", 100));
        assert_eq!(h.estados(300).unwrap()[0].entrega, Entrega::Leido);
        // Un día después ya no está.
        assert_eq!(h.estados(100 + DURA_ESTADO).unwrap().len(), 1);
        assert_eq!(h.vencidos(200 + DURA_ESTADO).unwrap().len(), 2);
        assert!(!h.marcado(ESTADOS, HUBO).unwrap());
    }
    #[test]
    fn las_comunidades_ordenan_sus_grupos() {
        let h = Historial::en_memoria().unwrap();
        let g = |i: u32| format!("12036300000000000{i}@g.us");
        for i in 0..4 {
            h.toca(&g(i), 10 + i64::from(i)).unwrap();
        }
        h.nombra(&g(0), "El barrio", Origen::Guardado).unwrap();
        h.nombra(&g(1), "El barrio", Origen::Guardado).unwrap();
        h.nombra(&g(2), "Mascotas", Origen::Guardado).unwrap();
        let v = [(g(0), Puesto::Padre), (g(1), Puesto::Avisos { de: g(0) }), (g(2), Puesto::Grupo { de: g(0) })];
        assert!(h.pon_comunidades(&v).unwrap() && !h.pon_comunidades(&v).unwrap());
        let c = h.chats().unwrap();
        assert_eq!(c.iter().map(|c| c.nombre.as_str()).collect::<Vec<_>>(), ["Grupo", "Mascotas", "Avisos de El barrio"], "la comunidad misma no es un chat");
        assert_eq!(c[1].comunidad, Some(Comunidad { jid: g(0), nombre: "El barrio".into(), avisos: false }));
        assert!(c[0].comunidad.is_none() && c[2].comunidad.as_ref().unwrap().avisos);
        assert_eq!(h.nombre(&g(1)).unwrap(), "Avisos de El barrio");
        // Dejó de ser de la comunidad.
        assert!(h.pon_comunidades(&v[..2]).unwrap());
        assert!(h.chats().unwrap()[1].comunidad.is_none());
    }
    #[test]
    fn destacar_y_transcribir() {
        const LID: &str = "77000011122233@lid";
        let h = Historial::en_memoria().unwrap();
        for (i, id) in ["a", "b", "c"].iter().enumerate() {
            h.guarda(&msj(LID, id, 10 + i as i64, id)).unwrap();
        }
        assert!(h.destaca(LID, "a", true).unwrap() && h.destaca(LID, "c", true).unwrap() && !h.destaca(LID, "no", true).unwrap());
        assert!(h.pon_transcrito(LID, "a", "dice algo").unwrap());
        h.une(LID, ANA).unwrap();
        let ids = |h: &Historial| h.destacados().unwrap().into_iter().map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(ids(&h), ["c", "a"], "el más nuevo primero, y siguen al unir el chat");
        let m = h.mensaje(ANA, "a").unwrap().unwrap();
        assert!(m.destacado && m.transcrito == "dice algo");
        assert!(!h.mensaje(ANA, "b").unwrap().unwrap().destacado);
        h.destaca(ANA, "a", false).unwrap();
        assert_eq!(h.mensaje(ANA, "a").unwrap().unwrap().transcrito, "dice algo");
        // Lo eliminado se olvida del todo.
        h.elimina(ANA, "a").unwrap();
        h.elimina(ANA, "c").unwrap();
        assert!(ids(&h).is_empty());
        assert_eq!(h.db.query_row("SELECT count(*) FROM anotados", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
    #[test]
    fn programados_a_su_hora_o_preguntando() {
        const LID: &str = "77000011122233@lid";
        let h = Historial::en_memoria().unwrap();
        h.guarda(&msj(LID, "a", 10, "a")).unwrap();
        for (t, hora) in [("dos", 2000), ("uno", 1000)] {
            h.programa(&Programado { chat: LID.into(), texto: t.into(), menciones: vec!["x@lid".into()], hora, ..Default::default() }).unwrap();
        }
        h.une(LID, ANA).unwrap();
        let v = h.programados().unwrap();
        assert_eq!((v[0].texto.as_str(), v[0].chat.as_str(), &v[0].menciones[..], v[1].texto.as_str()), ("uno", ANA, &["x@lid".to_owned()][..], "dos"));
        let mira = |t, red| {
            let (a, b, c) = h.les_toca(t, red).unwrap();
            (a.len(), b.len(), c)
        };
        assert_eq!(mira(999, true), (0, 0, Some(1000)));
        assert_eq!(mira(1000, false), (0, 0, Some(1601)), "sin red espera, hasta que sea tarde");
        assert_eq!(mira(1600, true), (1, 0, Some(2000)), "diez minutos justos todavía sale");
        assert_eq!(mira(1601, true), (0, 1, Some(2000)));
        assert_eq!(mira(1700, true), (0, 0, Some(2000)), "no se dice dos veces ni sale solo");
        assert!(h.programados().unwrap()[0].tarde);
        // Moverlo lo vuelve a poner en la cola; sacarlo solo sirve una vez.
        assert!(h.mueve_programado(v[0].n, 3000).unwrap());
        assert_eq!(mira(2000, true), (1, 0, Some(3000)));
        assert!(h.saca_programado(v[1].n).unwrap() && !h.saca_programado(v[1].n).unwrap());
        assert_eq!(h.programados().unwrap().len(), 1);
    }
    #[test]
    fn el_fondo_de_un_chat_va_con_el() {
        const LID: &str = "77000011122233@lid";
        let h = Historial::en_memoria().unwrap();
        h.guarda(&msj(LID, "a", 10, "a")).unwrap();
        let ve = |h: &Historial| h.chats().unwrap()[0].fondo.clone();
        assert_eq!(ve(&h), None);
        assert!(h.pon_fondo(LID, Some("rayas||35")).unwrap() && !h.pon_fondo(LID, Some("rayas||35")).unwrap());
        assert!(h.pon_fondo(LID, Some("liso||35")).unwrap());
        assert_eq!(ve(&h).as_deref(), Some("liso||35"));
        // Al saberse su teléfono, el chat cambia de identidad y no lo pierde.
        assert!(h.une(LID, ANA).unwrap());
        assert_eq!((h.chats().unwrap()[0].jid.as_str(), ve(&h).as_deref()), (ANA, Some("liso||35")));
        assert!(h.pon_fondo(ANA, None).unwrap() && !h.pon_fondo(ANA, None).unwrap());
        assert_eq!(ve(&h), None);
    }
    #[test]
    fn de_que_avisa_y_por_que() {
        const G: &str = "1@g.us";
        let h = Historial { yo: "573002@s.whatsapp.net".into(), ..Historial::en_memoria().unwrap() };
        h.une("99000011122233@lid", "573002@s.whatsapp.net").unwrap();
        h.guarda(&msj(G, "a", 10, "a")).unwrap();
        for i in [Interes::Menciones, Interes::Nada, Interes::Todo] {
            h.pon_interes(G, i).unwrap();
            assert_eq!((h.interes(G).unwrap(), h.chats().unwrap()[0].interes), (i, i));
            assert!(!h.pon_interes(G, i).unwrap(), "sin cambios no se redibuja nada");
        }
        h.guarda(&Nuevo { mio: true, ..msj(G, "mio", 11, "yo digo") }).unwrap();
        let por = |id: &str, c: Contenido| {
            h.guarda(&Nuevo { contenido: c, ..msj(G, id, 12, "") }).unwrap();
            h.por(&h.mensaje(G, id).unwrap().unwrap()).unwrap()
        };
        let cita = |id: &str, autor: &str| Contenido { texto: "x".into(), cita: Some(Cita { id: id.into(), autor: autor.into(), ..Default::default() }), ..Default::default() };
        assert_eq!(por("b", Contenido { texto: "nada".into(), ..Default::default() }), Por::Nada);
        assert_eq!(por("c", Contenido { texto: "oye @99000011122233".into(), nombra: Some(vec!["99000011122233@lid".into()]), ..Default::default() }), Por::Mencion);
        assert_eq!(por("d", Contenido { texto: "@todos".into(), nombra: Some(vec![]), a_todos: true, ..Default::default() }), Por::Todos);
        assert_eq!(por("e", cita("mio", "raro@lid")), Por::Respuesta);
        assert_eq!(por("f", cita("a", "573002@s.whatsapp.net")), Por::Nada, "manda el mensaje guardado, no lo que diga la cita");
        assert_eq!(por("g", cita("viejo", "99000011122233@lid")), Por::Respuesta);
        assert_eq!(por("h", cita("viejo", "98@lid")), Por::Nada);
    }
    #[test]
    fn senales_de_un_chat() {
        let h = Historial::en_memoria().unwrap();
        h.guarda(&msj(ANA, "a", 10, "a")).unwrap();
        let c = |h: &Historial| h.chats().unwrap().remove(0);
        for x in [Cambio::Fijado(true), Cambio::NoLeido(true), Cambio::Silencio(Silencio::Siempre)] {
            h.aplica(ANA, &x).unwrap();
        }
        assert!(c(&h).fijado && c(&h).marcado && c(&h).silenciado && c(&h).sin_leer == 0);
        h.aplica(ANA, &Cambio::Archivado(true)).unwrap();
        assert!(c(&h).archivado && !c(&h).fijado);
        assert!(h.pon_sin_leer(ANA, 0).unwrap(), "leerlo quita la señal");
        assert!(!c(&h).marcado);
        // WhatsApp da el fin en segundos, en milisegundos o negativo.
        assert_eq!([0, -1, 1_900_000_000, 1_900_000_000_000].map(Silencio::de_whatsapp), [Silencio::No, Silencio::Siempre, Silencio::Hasta(1_900_000_000), Silencio::Hasta(1_900_000_000)]);
    }
    #[test]
    fn resumen_de_chats() {
        let h = Historial::en_memoria().unwrap();
        let g = "1-2@g.us";
        h.nombra(g, "El grupo", Origen::Guardado).unwrap();
        h.nombra(ANA, "Ana García", Origen::Guardado).unwrap();
        h.guarda(&Nuevo { autor: ANA.into(), ..msj(g, "A", 9, "hola\n\n  a   todos") }).unwrap();
        let mut foto = msj(ANA, "F", 3, "");
        foto.contenido.tipo = Tipo::Imagen;
        h.guarda(&foto).unwrap();
        h.marca(ANA, Marca::Fijado, true).unwrap();
        let c = h.chats().unwrap();
        assert_eq!((c[0].nombre.as_str(), c[0].resumen.as_str()), ("Ana García", "Foto"));
        assert_eq!((c[1].nombre.as_str(), c[1].de.as_str(), c[1].resumen.as_str()), ("El grupo", "Ana", "hola a todos"));
    }

    #[test]
    fn importa_la_base_del_idkchat_en_go() {
        let d = tempfile::tempdir().unwrap();
        let ruta = d.path().join("history-x.db");
        {
            // El mismo esquema que crea backend/history.go.
            let v = Connection::open(&ruta).unwrap();
            v.execute_batch("CREATE TABLE messages(chat TEXT NOT NULL,id TEXT NOT NULL, ts INTEGER NOT NULL, body BLOB NOT NULL, raw BLOB, actors BLOB, expires INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(chat,id));
                CREATE TABLE names(jid TEXT PRIMARY KEY,name TEXT NOT NULL); CREATE TABLE archived(jid TEXT PRIMARY KEY,value INTEGER NOT NULL);").unwrap();
            let pon = |id: &str, ts: i64, cuerpo: serde_json::Value, crudo: Option<Vec<u8>>, act: Option<&str>| {
                v.execute("INSERT INTO messages(chat,id,ts,body,raw,actors) VALUES(?,?,?,?,?,?)", params![ANA, id, ts, cuerpo.to_string().into_bytes(), crudo, act.map(|a| a.as_bytes().to_vec())]).unwrap();
            };
            pon("T", 10, serde_json::json!({"id":"T","chat":ANA,"sender":ANA,"text":"hola","kind":"text","time":10,"mine":false,"advanced":{"edited":true,"reply":{"id":"Q","participant":YO,"preview":"antes"}}}), None, Some(r#"{"573009@s.whatsapp.net":"👍"}"#));
            use whatsapp_rust::prelude::{MessageField, ProtoMessage as _, wa};
            let mut i = wa::message::ImageMessage::default();
            i.media_key = Some(vec![1; 32]);
            i.width = Some(800);
            let mut m = wa::Message::default();
            m.image_message = MessageField::some(i);
            pon("I", 11, serde_json::json!({"id":"I","chat":ANA,"sender":YO,"text":"📷 Imagen","kind":"image","media":{"width":800},"time":11,"mine":true}), Some(m.encode_to_vec()), None);
            pon("V", 12, serde_json::json!({"id":"V","chat":ANA,"sender":ANA,"text":"ya venció","kind":"text","time":12,"expiresAt":20,"mine":false}), None, None);
            pon("X", 13, serde_json::json!("dañado"), None, None);
            v.execute("INSERT INTO names VALUES(?,?)", [ANA, "Ana"]).unwrap();
            v.execute("INSERT INTO archived VALUES(?,1)", [ANA]).unwrap();
        }
        let antes = std::fs::read(&ruta).unwrap();
        let mut h = Historial::en_memoria().unwrap();
        assert_eq!(h.importa(&ruta).unwrap(), 2);
        assert_eq!(h.importa(&ruta).unwrap(), 0, "repetir no duplica");
        assert_eq!(std::fs::read(&ruta).unwrap(), antes, "la base vieja no cambia");
        let v = h.pagina(ANA, None, 9).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].texto.as_str(), v[0].editado, v[0].reacciones[0].0.as_str()), ("hola", true, "👍"));
        assert_eq!(v[0].cita.as_ref().unwrap().texto, "antes");
        assert_eq!((v[1].tipo, v[1].texto.as_str(), v[1].mio), (Tipo::Imagen, "", true));
        assert!(h.crudo(ANA, "I").unwrap().is_some(), "se puede volver a descargar");
        let c = &h.chats().unwrap()[0];
        assert!(c.archivado && c.nombre == "Ana");
    }

    /// Una base hecha por una versión de antes, con datos inventados: se da en
    /// `IDKCHAT_BASE` y aquí se usa todo lo que se agregó después.
    #[test]
    fn abre_la_base_de_antes() {
        let Some(r) = std::env::var_os("IDKCHAT_BASE") else { return };
        for vez in 0..2 {
            let h = Historial::abrir(Path::new(&r)).unwrap();
            assert_eq!(h.mensaje(ANA, "M1").unwrap().unwrap().texto, "inventado 1");
            assert_eq!(h.mensaje(ANA, "M1").unwrap().unwrap().destacado, vez == 1);
            assert_eq!(h.programados().unwrap().len(), vez);
            if vez == 0 {
                assert!(h.destaca(ANA, "M1", true).unwrap() && h.pon_transcrito(ANA, "M2", "dice").unwrap());
                h.programa(&Programado { chat: ANA.into(), texto: "luego".into(), hora: 9000, ..Default::default() }).unwrap();
                h.pon_fondo(ANA, Some("x")).unwrap();
            }
            assert_eq!(h.mensaje(ANA, "M2").unwrap().unwrap().transcrito, "dice");
        }
    }
}
