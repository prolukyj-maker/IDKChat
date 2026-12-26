//! Base local (SQLite). Es de esta app: la del IDKChat de Electron solo se
//! lee, para importarla, y nunca se modifica.

use crate::decodifica::{self, Contenido, Decodificado, recorta};
use crate::especial::{Extra, UnaVez};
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
CREATE TABLE IF NOT EXISTS ajustes(clave TEXT PRIMARY KEY, valor TEXT NOT NULL) WITHOUT ROWID;
";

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
    serde_json::json!({"id":c.id,"autor":c.autor,"texto":c.texto}).to_string()
}
fn cita_de(j: &str) -> Option<Cita> {
    let v: serde_json::Value = serde_json::from_str(j).ok()?;
    let t = |k: &str| v[k].as_str().unwrap_or("").to_owned();
    Some(Cita { id: t("id"), autor: t("autor"), texto: t("texto") })
}

const CAMPOS: &str = "chat,id,autor,mio,hora,tipo,texto,medio,cita,editado,entrega,caduca,mini,archivo";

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
        cita: r.get::<_, Option<String>>(8)?.and_then(|j| cita_de(&j)),
        editado: r.get(9)?,
        entrega: Entrega::de(r.get(10)?),
        caduca: r.get(11)?,
        mini: r.get::<_, Option<Vec<u8>>>(12)?.unwrap_or_default(),
        archivo: r.get::<_, Option<String>>(13)?.map(PathBuf::from),
        reacciones: vec![],
        mi_reaccion: String::new(),
        extra: Extra::Nada,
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
        Ok(Historial { db, yo: String::new(), una_vez: Default::default() })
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
        if !jid.ends_with("@lid") {
            return Ok(jid.to_owned());
        }
        Ok(self
            .db
            .prepare_cached("SELECT pn FROM alias WHERE lid=?")?
            .query_row([jid], |r| r.get(0))
            .optional()?
            .unwrap_or_else(|| jid.to_owned()))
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
        let habia: bool = self.db.query_row("SELECT EXISTS(SELECT 1 FROM mensajes WHERE chat=?1) OR EXISTS(SELECT 1 FROM chats WHERE jid=?1)", [lid], |r| r.get(0))?;
        if !habia {
            return Ok(false);
        }
        for t in ["mensajes", "reacciones", "eliminados", "marcas"] {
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
        let canon = self.canonico(jid)?;
        let mut q = self.db.prepare_cached("SELECT nombre FROM nombres WHERE jid=?")?;
        for j in [canon.as_str(), jid] {
            if let Some(n) = q.query_row([j], |r| r.get(0)).optional()? {
                return Ok(n);
            }
        }
        Ok(nombre_de_jid(&canon))
    }

    /// Como `nombre`, pero solo si de verdad se sabe.
    pub fn nombre_conocido(&self, jid: &str) -> Res<Option<String>> {
        let c = self.canonico(jid)?;
        self.db.prepare_cached("SELECT nombre FROM nombres WHERE jid=?1 OR jid=?2 LIMIT 1")?.query_row([c.as_str(), jid], |r| r.get(0)).optional()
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
    fn vacia(&self, chat: &str, hasta: i64, eliminar: bool) -> Res<Vec<PathBuf>> {
        let v = self
            .db
            .prepare("SELECT archivo FROM mensajes WHERE chat=? AND hora<=? AND archivo IS NOT NULL")?
            .query_map(params![chat, hasta], |r| r.get::<_, String>(0).map(PathBuf::from))?
            .collect::<Res<_>>()?;
        self.db.execute("DELETE FROM reacciones WHERE chat=?1 AND id IN (SELECT id FROM mensajes WHERE chat=?1 AND hora<=?2)", params![chat, hasta])?;
        self.db.execute("DELETE FROM mensajes WHERE chat=? AND hora<=?", params![chat, hasta])?;
        self.olvida()?;
        let queda: bool = self.db.query_row("SELECT EXISTS(SELECT 1 FROM mensajes WHERE chat=?)", [chat], |r| r.get(0))?;
        if !queda {
            self.pon_sin_leer(chat, 0)?;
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
        self.toca(&n.chat, n.hora)?;
        Ok(!habia)
    }
    fn pon_extra(&self, n: &Nuevo, c: &Contenido) -> Res<()> {
        if c.extra == Extra::Nada {
            return Ok(());
        }
        let una_vez = matches!(c.extra, Extra::UnaVez { .. });
        let datos = serde_json::to_string(&c.extra).unwrap_or_default();
        let reserva = (!una_vez && !c.reserva.is_empty()).then_some(&c.reserva);
        self.db
            .prepare_cached("INSERT INTO extras VALUES(?,?,?,?) ON CONFLICT(chat,id) DO UPDATE SET reserva=coalesce(reserva,excluded.reserva)")?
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
    /// El secreto de una encuesta o la página de un mensaje Rich.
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
            if !matches!(m.tipo, Tipo::Contacto | Tipo::Ubicacion | Tipo::Encuesta | Tipo::Interactivo | Tipo::UnaVez) {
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
        self.db
            .prepare_cached(&format!("SELECT {CAMPOS} FROM mensajes WHERE (?2 IS NULL OR chat=?2) AND tipo<>'eliminado' AND texto<>'' AND instr(sin_tildes(texto),?1)>0 ORDER BY hora DESC LIMIT 80"))?
            .query_map(params![t, chat], fila)?
            .collect()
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
        self.pon_extras(v)
    }
    pub fn edita(&self, chat: &str, id: &str, texto: &str) -> Res<bool> {
        Ok(self.db.execute("UPDATE mensajes SET texto=?3,editado=1 WHERE chat=?1 AND id=?2 AND tipo<>'eliminado'", [chat, id, texto])? > 0)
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
    /// Un envío que no salió. No toca lo que ya llegó al servidor.
    pub fn fallo(&self, chat: &str, id: &str) -> Res<()> {
        self.db.execute("UPDATE mensajes SET entrega=0 WHERE chat=? AND id=? AND entrega=1", [chat, id]).map(|_| ())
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
    /// Lo que se supo al subir un archivo propio: medidas, duración, miniatura.
    pub fn completa(&self, chat: &str, id: &str, medio: &Medio, mini: &[u8]) -> Res<()> {
        self.db.execute("UPDATE mensajes SET medio=?3, mini=?4 WHERE chat=?1 AND id=?2", params![chat, id, medio_json(medio), (!mini.is_empty()).then_some(mini)]).map(|_| ())
    }
    /// Quita los temporales vencidos: (chat, id, archivo).
    pub fn vencidos(&self, ahora: i64) -> Res<Vec<(String, String, Option<String>)>> {
        let v: Vec<_> = self.db.prepare_cached("DELETE FROM mensajes WHERE caduca>0 AND caduca<=? RETURNING chat,id,archivo")?.query_map([ahora], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Res<_>>()?;
        if !v.is_empty() {
            self.olvida()?;
        }
        Ok(v)
    }

    // ── Chats ────────────────────────────────────────────────────────────
    pub fn chats(&self) -> Res<Vec<Chat>> {
        let mut q = self.db.prepare_cached(
            "SELECT c.jid,c.hora,c.sin_leer,c.fijado,c.silenciado=1 OR c.silenciado>unixepoch(),c.archivado,n.nombre,m.texto,m.tipo,m.mio,m.entrega,m.autor,
               EXISTS(SELECT 1 FROM marcas WHERE chat=c.jid AND que='no_leido'), EXISTS(SELECT 1 FROM marcas WHERE chat=c.jid AND que='fuera')
             FROM chats c LEFT JOIN nombres n ON n.jid=c.jid
             LEFT JOIN mensajes m ON m.chat=c.jid AND m.id=(SELECT id FROM mensajes WHERE chat=c.jid ORDER BY hora DESC,id DESC LIMIT 1)
             WHERE c.hora>0 ORDER BY c.fijado DESC,c.hora DESC,c.jid",
        )?;
        let filas: Vec<(Chat, Option<String>)> = q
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
                        resumen,
                        ultimo_mio: r.get::<_, Option<bool>>(9)?.unwrap_or(false),
                        ultima_entrega: Entrega::de(r.get::<_, Option<i64>>(10)?.unwrap_or(2)),
                        jid,
                    },
                    r.get(11)?,
                ))
            })?
            .collect::<Res<_>>()?;
        filas
            .into_iter()
            .map(|(mut c, autor)| {
                if c.nombre.is_empty() {
                    c.nombre = nombre_de_jid(&c.jid);
                }
                if let Some(a) = autor.filter(|a| c.grupo && !c.ultimo_mio && !a.is_empty() && !c.resumen.is_empty()) {
                    let n = self.nombre(&a)?;
                    c.resumen = format!("{}: {}", n.split_whitespace().next().unwrap_or(&n), c.resumen);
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
    /// Lo último que se supo: (cuándo, archivo). Sin archivo: no tiene foto.
    pub fn foto(&self, jid: &str) -> Res<Option<(i64, Option<PathBuf>)>> {
        self.db.prepare_cached("SELECT hora,archivo FROM fotos WHERE jid=?")?.query_row([jid], |r| Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.map(PathBuf::from)))).optional()
    }
    pub fn pon_foto(&self, jid: &str, hora: i64, archivo: Option<&Path>) -> Res<()> {
        self.db.execute("INSERT OR REPLACE INTO fotos VALUES(?,?,?)", params![jid, hora, archivo.map(|a| a.to_string_lossy().into_owned())]).map(|_| ())
    }

    pub fn borra_todo(&self) -> Res<()> {
        self.db.execute_batch("DELETE FROM mensajes; DELETE FROM chats; DELETE FROM nombres; DELETE FROM alias; DELETE FROM reacciones; DELETE FROM eliminados; DELETE FROM fotos; DELETE FROM ajustes; VACUUM;")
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
        c.cita = Some(Cita { id: id.into(), autor: r["participant"].as_str().unwrap_or("").into(), texto: r["preview"].as_str().unwrap_or("").into() });
    }
    c.expira = if caduca > hora { (caduca - hora) as u32 } else { 0 };
    let mio = v["mine"].as_bool().unwrap_or(false);
    Some(Viejo { nuevo: Nuevo { chat, id, autor: t("sender"), mio, hora, entrega: Entrega::Enviado, contenido: c }, editado: v["advanced"]["edited"].as_bool() == Some(true) })
}

#[cfg(test)]
mod pruebas {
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
        use crate::especial::Encuesta;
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
        assert!(!h.edita(ANA, "B", "revive").unwrap());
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
        assert_eq!((c[1].nombre.as_str(), c[1].resumen.as_str()), ("El grupo", "Ana: hola a todos"));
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
}
