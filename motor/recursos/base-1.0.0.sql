-- La base como la creaba esa versión, con datos inventados.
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
CREATE TABLE IF NOT EXISTS fotos(jid TEXT PRIMARY KEY, hora INTEGER NOT NULL, archivo TEXT) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS stickers(ruta TEXT PRIMARY KEY, usado INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS ajustes(clave TEXT PRIMARY KEY, valor TEXT NOT NULL) WITHOUT ROWID;

INSERT INTO chats(jid,hora,sin_leer) VALUES('120363@g.us',300,2),('573001@s.whatsapp.net',200,0);
INSERT INTO nombres VALUES('120363@g.us','Los Panas',3),('573001@s.whatsapp.net','Ana García',3),('48748013084890@lid','꧁𝕬𝖑𝖕𝖍𝖆꧂',1);
INSERT INTO alias VALUES('99900011122233@lid','573001@s.whatsapp.net');
INSERT INTO mensajes(chat,id,autor,mio,hora,tipo,texto,cita) VALUES
 ('120363@g.us','A','573001@s.whatsapp.net',0,100,'texto','hola @48748013084890 y @99900011122233','{"id":"Z","autor":"573001@s.whatsapp.net","texto":"@48748013084890 ven"}'),
 ('120363@g.us','B','573001@s.whatsapp.net',0,300,'texto','falta @11122233344455, el pedido 573009998877',NULL),
 ('573001@s.whatsapp.net','C','573001@s.whatsapp.net',0,200,'texto','qué más',NULL);
