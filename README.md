# IDKChat

Cliente no oficial de WhatsApp para escritorio, hecho en Rust. Un solo programa,
sin navegador adentro, en tinta y papel.

```sh
./instalar.sh                    # compila e instala (la primera vez tarda)
cargo run --release -- --demo    # chats inventados, sin cuenta
```

Hace falta Rust 1.95 o más nuevo y un compilador de C (`base-devel` en Arch,
`build-essential` en Debian). Por ahora se prueba en Linux.

Se vincula como un dispositivo más. Guarda la sesión y el historial en
`~/.local/share/idkchat-rs`; desvincular conserva el historial, y para borrarlo
todo se elimina esa carpeta.

## Partes

- `motor/`: WhatsApp e historial (SQLite). La ventana le manda `Orden` y
  recibe `Evento`; no sabe qué librería hay debajo.
  - `conexion.rs` y `decodifica.rs` son los únicos que usan `whatsapp-rust`.
  - `historial.rs`, la base y la importación. `demo.rs`, el motor de mentira.
- `app/`: la ventana (egui). `tema.rs` colores y tramas, `burbuja.rs` los
  mensajes, `formato.rs` sus estilos, `imagenes.rs` fotos y stickers,
  `sonido.rs` audio, video y grabación, `portapapeles.rs` y `arrastre.rs`
  copiar, pegar y soltar, `ventana.rs` y `ventana/extras.rs` lo demás.

Para usar un fork propio de `whatsapp-rust`, está el `[patch.crates-io]` listo
en `Cargo.toml`. La versión va fijada a propósito.

## Qué hace

Vincular por QR o código, chats y grupos, textos con *formato* y menciones,
respuestas, reacciones con cualquier emoji, editar, reenviar, borrar para
todos, mensajes temporales, confirmaciones de lectura y «escribiendo».

- **Adjuntar:** arrastra archivos o capturas a la ventana, pégalos con Ctrl+V
  o usa el `+`. Varios a la vez, hasta 64 MB cada uno.
- **Audio y video:** se oyen y se ven aquí. Notas de voz: el micrófono aparece
  cuando no hay nada escrito.
- **Fotos de perfil:** guardadas en el equipo; se muestran al instante y se
  consultan de nuevo cada tres días.
- **Buscar:** arriba a la izquierda, en chats, contactos y mensajes; Ctrl+F
  dentro de un chat. Escribe un número con código de país para un chat nuevo.
- **Stickers:** clic derecho en uno para guardarlo.
- **Notificaciones** del escritorio; al tocar una se abre su chat.

## Lo que usa del sistema

- `ffmpeg`, y `pacat`/`parec` (vienen con `libpulse`) o `pw-cat`: audio, video
  y notas de voz.
- `noto-fonts-emoji` para emojis a color y `noto-fonts`, `noto-fonts-cjk` para
  otras escrituras. Sin ellas se usa lo que haya.

## Qué falta

Bandeja, estados, canales, comunidades, votar en encuestas, HTML Rich, estudio
de stickers y administrar grupos. Tampoco se pueden seleccionar trozos de un
mensaje: se copia entero.

## Teclas

Enter envía, Mayús+Enter baja de línea, ↑ corrige el último mensaje, Ctrl+K
busca, Ctrl+F busca en el chat, Ctrl+E abre los emojis, Alt+↑/↓ cambia de chat,
doble clic responde, ←/→ pasa las fotos, Esc cancela.

## Pruebas y registro

`cargo test --release`. Con `RUST_LOG=info` se ve lo que pasa; ese texto puede
incluir números de teléfono, no lo compartas.

No es un cliente oficial: WhatsApp podría restringir la cuenta que lo use.
