# IDKChat

Cliente no oficial de WhatsApp para escritorio, hecho en Rust. Un solo programa,
sin navegador adentro, en tinta y papel.

## Instalar

Se pega un comando en la terminal. No pide administrador, y el mismo comando
sirve para actualizar.

**Linux** (64 bits, desde Ubuntu 22.04, Debian 12 o parecidos):

```sh
curl -fsSL https://raw.githubusercontent.com/prolukyj-maker/IDKChat/main/instalar.sh | bash
```

**Windows** (10 u 11 de 64 bits), en PowerShell:

```powershell
irm https://raw.githubusercontent.com/prolukyj-maker/IDKChat/main/instalar.ps1 | iex
```

Para oír audios y ver videos hace falta FFmpeg: en Windows se instala solo; en
Linux, si falta, el instalador ofrece instalarlo y pregunta antes. En Windows todavía no se
graban notas de voz.

Al cerrar la ventana sigue recibiendo mensajes, con su icono junto al reloj. Para
que arranque con el equipo, en el menú: «Iniciar con el sistema». Viene apagado.

Para quitarlo, en Windows está en Configuración → Aplicaciones, y en Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/prolukyj-maker/IDKChat/main/instalar.sh | bash -s -- --quitar
```

Los datos se conservan siempre.

## Desde el código

```sh
./instalar.sh                    # compila e instala (la primera vez tarda)
cargo run --release -- --demo    # chats inventados, sin cuenta
```

Hace falta Rust 1.95 o más nuevo y un compilador de C (`base-devel` en Arch,
`build-essential` en Debian).

Una etiqueta `v1.2.3` igual a la versión de `Cargo.toml` hace que GitHub
compile, pruebe y publique los dos sistemas (`.github/workflows/publicar.yml`).

Se vincula como un dispositivo más. Guarda la sesión y el historial en
`~/.local/share/idkchat-rs` (`%LOCALAPPDATA%\idkchat-rs` en Windows); «Cerrar
sesión», en el menú, desvincula el equipo y conserva el historial; para borrarlo
todo se elimina esa carpeta.

## Partes

- `motor/`: WhatsApp e historial (SQLite). La ventana le manda `Orden` y
  recibe `Evento`; no sabe qué librería hay debajo.
  - `conexion.rs` y `decodifica.rs` son los únicos que usan `whatsapp-rust`.
  - `historial.rs`, la base y la importación. `demo.rs`, el motor de mentira.
- `app/`: la ventana (egui). `tema.rs` tinta, papel y
  tramas, `aspecto.rs` lo que se personaliza, `burbuja.rs` los
  mensajes, `formato.rs` sus estilos, `imagenes.rs` fotos y stickers
  (`premium.rs`, los premium; `was.rs`, en el motor, los abre),
  `sonido.rs` audio, video y grabación, `atajos.rs` las teclas, `portapapeles.rs` y `arrastre.rs`
  copiar, pegar y soltar. `ventana.rs` y su carpeta, lo demás: `teclado.rs`
  las zonas, la paleta y la ayuda; `gusto.rs` el panel de personalizar,
  `galeria.rs` la de fondos (`nebula.rs` los busca y los baja) y
  `ambiente.rs` la bienvenida, lo que se mueve y la música; `punto.rs` los comandos
  con punto, `hechura.rs` los stickers que se hacen en el chat (`pega.rs`, en el
  motor, los arma) y `solicitudes.rs` quién quiere entrar. `suave.rs`, las
  animaciones. `fondo.rs` guarda lo que sigue vivo sin
  ventana, con `bandeja.rs` e `instancia.rs`; `ajustes.rs`, lo que se elige.

Para usar un fork propio de `whatsapp-rust`, está el `[patch.crates-io]` listo
en `Cargo.toml`. La versión va fijada a propósito.

## Qué hace

Vincular por QR o código, chats y grupos, textos con *formato* y menciones,
respuestas, reacciones con cualquier emoji, editar, reenviar, borrar para
todos, mensajes temporales, confirmaciones de lectura y «escribiendo».

- **Adjuntar:** arrastra archivos o capturas a la ventana, pégalos con Ctrl+V
  o usa el `+`. Varios a la vez, hasta 64 MB cada uno.
  Si un video no lo abriría un teléfono (pasa con grabaciones de pantalla), se
  convierte solo al enviarlo; los normales van tal cual. Si algo pasa
  de 64 MB sale un botón para comprimirlo (o Ctrl+Mayús+O): sirve con videos,
  audios e imágenes, y el original no se toca. Las dos cosas necesitan FFmpeg.
- **Audio y video:** se oyen y se ven aquí. Notas de voz: el micrófono aparece
  cuando no hay nada escrito.
- **Álbumes:** las fotos y videos que llegan juntos se ven en una sola burbuja, y
  dos o más que envíes a la vez salen como álbum. Cada foto se abre, se reacciona
  y se cita por su cuenta; con clic derecho también se reenvía, se guarda o se
  elimina el álbum entero.
- **Fotos de perfil:** guardadas en el equipo; se muestran al instante y se
  consultan de nuevo cada tres días. Las de la gente de los grupos se traen por
  detrás, de a una y con pausa; si una falla, se vuelve a intentar sola.
- **Buscar:** arriba a la izquierda, en chats, contactos y mensajes; Ctrl+F
  dentro de un chat. Escribe un número con código de país para un chat nuevo.
- **Stickers:** clic derecho en uno para guardarlo. Los que traen sonido llevan
  un altavoz: un toque los hace sonar y otro los calla. Nunca suenan solos, y
  se guardan y se reenvían con su sonido. Los premium de WhatsApp se ven
  moverse, y se guardan, se mandan y se reenvían como los demás; hacer unos
  propios no se puede, porque van firmados por WhatsApp.
- **Comandos con punto:** escribe `.` y sale la lista. Los hace el programa, no
  un bot: `.todos hola` (o `@todos`) avisa a todo el grupo sin llenar el mensaje
  de nombres, `.s` y `.sa` hacen stickers sin y con sonido con lo que hay en el
  chat o en tu equipo (necesitan FFmpeg), `.brat hola` hace uno con ese texto o
  con el del mensaje que respondes, `.pfp` te enseña en grande la foto del
  chat o de quien respondas, y en un grupo saca la lista de participantes con su
  miniatura para elegir, sin enviar nada, `.solicitudes` abre quién quiere
  entrar, y para quien administra están `.kick`, `.promote`, `.demote`, `.open`,
  `.close`, `.link` y `.gpfp`. `.del` elimina lo que respondes. Si en un grupo hay
  un bot con los mismos comandos, `..todos` se lo envía a él, o se apagan en las
  opciones de ese chat.
- **Notificaciones** del escritorio; al tocar una se abre su chat. «Responder»
  abre una ventanita para contestar sin abrir todo, y «Marcar leído» hace eso.
  En el menú se elige si enseñan el mensaje, solo de quién es o nada.
- **Avisos sin spam:** un grupo avisa una vez, calla 5 minutos y al final dice
  cuántos llegaron. Si te nombran o te responden avisa igual, con un límite para
  que nadie abuse. En el menú, «Pausa, horario y contenido» cambia la pausa y
  pone un horario para no molestar; Ctrl+Mayús+D o la bandeja callan una hora.
  Al terminar hay un solo resumen. Leer el chat, aquí o en el teléfono, quita su
  aviso. En las opciones de cada chat, «De qué avisa»: todo, menciones o nada.
- **Contraseña** (en el menú): se pide al mostrar la ventana, sea cada vez, tras
  5, 15 o 60 minutos sin usarla, o al bloquear el equipo; suspenderlo la pide
  siempre y Ctrl+Mayús+L bloquea ya. Bloqueada sigue recibiendo, pero no enseña
  nada, tampoco en los avisos. Si la olvidas, vuelves a vincular el mismo número
  y se quita sin perder el historial. Protege la ventana, no cifra los archivos.
- **Silenciar** un chat por 8 horas, una semana o siempre: clic derecho en la
  lista, los tres puntos del chat o Ctrl+M.
- **Chats:** en ese mismo menú se fijan, archivan, marcan como no leídos, vacían
  y eliminan. Lo que borra pregunta antes, y vale también en el teléfono.
- **Grupos:** toca su nombre o pulsa Ctrl+I para ver quién está, agregar o sacar
  gente, nombrar administradores, cambiar nombre, foto y descripción, copiar el
  enlace o salir. También se elige quién escribe, quién cambia los datos, quién
  agrega gente y si hay que aprobar a quien entra, y se acepta o rechaza a quienes
  esperan. Ctrl+Mayús+N crea uno.
- **Lista ordenada:** solo salen personas con las que hubo conversación; a las
  demás se llega buscando. En el filtro «Grupos» los de una misma comunidad van
  juntos, y su grupo de avisos dice de cuál es.
- **Comunidades:** si un grupo es de una, al lado de los tres puntos sale un
  botón (o Ctrl+G) que abre a la derecha su nombre y todos sus grupos: primero los
  tuyos y luego en los que no estás, con cuántos son y un botón para entrar, que
  pregunta antes. Si entras o sales de uno, se actualiza solo.
- **Estados** (Ctrl+5): por persona, con los que no has visto primero. ← y → pasan
  de uno a otro, Espacio pausa el video, R responde en el chat y Esc sale. Se
  descargan al abrirlos y se borran a las 24 horas. Al verlos se le avisa a su
  autor, salvo que tengas quitadas las confirmaciones de lectura en WhatsApp.
- **Privacidad** (en el menú): quién ve tu última vez, si estás en línea y si
  leíste. Es de la cuenta, así que cambia también en el teléfono. Para que nadie
  te vea en línea, pon «Nadie» en la última vez y «Los mismos de arriba» en línea.
- **Menciones:** con el nombre del contacto, el de su perfil o su teléfono; de
  quien no se sabe nada dice «Participante» hasta averiguarlo. Tócalas para ver
  la foto o escribirle. Si te nombran a ti, el mensaje lleva una banda al lado.
- **Respuestas rápidas:** guarda textos en el menú y escribe `/` y su atajo: el
  primer Enter lo cambia por el texto y el segundo lo envía.
- **Destacados:** D con un mensaje elegido, o clic derecho; Ctrl+Mayús+S abre la
  lista. Son solo de este equipo, no se ven en el teléfono.
- **Programar** (Ctrl+Mayús+P o clic derecho en enviar): «mañana 8:30», «en 2
  horas», «lunes 9». Sale si IDKChat está abierto, aunque sea sin ventana. Si se
  pasó por más de 10 minutos, pregunta antes. En el menú se cambian y cancelan.
- **Notas de voz a texto:** T con una nota elegida. Usa el `whisper-cli` de
  whisper.cpp y un modelo que ya tengas; se eligen en la paleta («Notas de voz a
  texto»). No descarga nada y el audio no sale del equipo.
- **Mensajes especiales:** botones, listas y carruseles se pueden usar, con sus
  fotos completas; en las
  encuestas se vota y se ve quién eligió qué; las ubicaciones se abren en el mapa
  y a los contactos se les escribe.
- **Mensajes Rich:** los que mandan los bots con el formato de Meta AI se ven por
  partes: títulos, tablas, código (se copia desde el menú), estados y enlaces. Si
  el bot los edita, cambian ahí mismo. Sus páginas y juegos se abren en el
  navegador, aislados: sin archivos, sin cuenta y sin Internet, así que lo que
  guarde un juego se pierde al cerrarlo.
- **Meta AI:** busca «Meta AI» para hablarle en privado. En un grupo, escribe @ y
  elígela, o responde a algo que haya dicho: ella recibe solo ese mensaje, no el
  resto del grupo. Por ahora, solo se le manda texto. Las imágenes y los videos
  que hace se ven en el chat, y se abren en grande al tocarlos.
- **Mensajes de bots:** solicitudes y comprobantes de pago, pedidos, productos,
  eventos, llamadas, cuentas divididas e invitaciones se leen como un recibo (lo
  que lleva un monto, como un tiquete), y
  de un anuncio o un enlace se ve a qué sitio lleva de verdad. A un grupo se entra
  desde su invitación. Pagar se hace en el teléfono.
- **Enlaces de WhatsApp:** los de grupos y los `wa.me` se abren aquí, vengan de un
  chat o del navegador. De un grupo enseña el nombre y cuántos son, y pregunta antes
  de entrar; si ya estás, lo abre. Un texto que traiga el enlace queda escrito sin
  enviarse. El instalador deja a IDKChat como la app para esos enlaces, y se cambia
  en el menú, «Seguridad y arranque». Los de canales todavía no.
- **Copiar imágenes:** Ctrl+C con una foto o un sticker elegido, o viéndola en
  grande; también con clic derecho.
- **Una sola vista:** se abre una vez, le avisa a quien lo mandó y no se guarda.
  WhatsApp solo entrega esas fotos, videos y audios a un teléfono, así que
  IDKChat se conecta como un Android. En «Seguridad y arranque» se puede apagar,
  y entonces dice que lo veas en el teléfono. Para mandar así fotos, videos, una
  nota de voz o un texto, enciende el ① junto a enviar, o Ctrl+Mayús+U: en tu chat no
  queda lo que era. Con el texto, WhatsApp lo está estrenando, y en un teléfono
  que aún no lo tenga puede salir como un mensaje normal.
- **Segundo plano:** al cerrar la ventana sigue recibiendo, con su icono en la
  bandeja. Abrirlo otra vez muestra el que ya estaba. En el menú se cambia eso y
  se elige si inicia con el sistema. Ctrl+Q lo cierra del todo.

- **Versiones nuevas:** un par de veces al día le pregunta a GitHub cuál es la
  última, sin mandar nada tuyo. Si salió otra lo dice encima de los chats, y solo
  si aceptas la baja, comprueba que llegó bien, la instala y se vuelve a abrir. Se
  puede omitir una, apagar el aviso o buscar a mano desde el menú. Una copia que
  no puso el instalador solo da el enlace.
- **Tutorial:** la primera vez, IDK enseña lo básico señalando la ventana:
  los chats, los comandos con punto, el tema y los fondos. Se salta con Esc y se
  repite desde el menú.
- **Personalizar** (Ctrl+,): un panel con seis secciones y búsqueda. Un tema se
  pone al tocarlo. Los tuyos se hacen a mano con cuatro colores, o salen del fondo
  de pantalla o de una imagen. Al cambiar un color, abajo se elige si guardarlo en
  el mismo tema, en otro, o descartarlo.
  Si unos colores no se leen, la letra se ajusta. También la letra, tamaños,
  densidad, forma de los globos y fondo, para todos los chats o solo para uno.
  El fondo puede ser una foto, un GIF o un video de hasta 64 MB, con la opacidad
  que quieras. «Elegir de tu equipo» y «Buscar en internet» son dos botones. Lo que se
  mueve se guarda encogido y dura 10 segundos como mucho, en bucle.
  También cada chat puede llevar su propio fondo, y su imagen o GIF detrás de su
  fila en la lista: clic derecho en él, «Fondo del chat» o «Imagen en la lista»,
  y un toque en la que quieras. Solo lo ves tú.
  Se guarda encogida a lo que ocupa ahí; el original no se toca.
  Ctrl+Z y Ctrl+Mayús+Z deshacen y rehacen mientras el panel está abierto.
  «Exportar» guarda lo que usas en un archivo con los atajos, el fondo y el
  personaje, para llevarlo a otro equipo; la letra, la música y lo que pese más
  de 24 MB no van.
- **Galería de fondos:** para elegir lo que va detrás de los mensajes, de un chat en
  la lista o en lugar de IDK. Enseña una carpeta tuya, la que quieras, o busca en
  internet: fotos y arte de Wallhaven, anime de Wallhaven, Konachan y Safebooru,
  videos de anime de MotionBGs y otros videos de Pixabay, que pide una clave gratis. Solo contenido apto para todo público, y lo que bajas queda
  en esa misma carpeta. Sale a internet solo si entras a buscar, y a esos sitios no
  les dice qué programa es. Viene de Nébula, el buscador de fondos para Serpantinum.
- **Personaje:** en ese panel, IDK se cambia por una imagen, un GIF o nadie, con
  su tamaño y lo que dice la bienvenida, que también puede no decir nada. Al vincular y con la ventana bloqueada
  sigue IDK. Lo que se mueve se queda quieto si hay otra ventana delante.
- **Icono:** en ese panel, en «Más», IDK se cambia por una imagen tuya junto al
  reloj, en los avisos y en el menú. En Windows, el acceso directo sigue con IDK.
- **Música de fondo:** una canción que se repite mientras la ventana está abierta,
  con su volumen. Se calla sola con las notas de voz, los videos, al grabar y con
  la ventana bloqueada; también puede sonar solo con la ventana delante.

## Lo que usa del sistema

- `ffmpeg`, y `pacat`/`parec` (vienen con `libpulse`) o `pw-cat`: audio, video
  y notas de voz.
- `whisper-cli`, opcional, para pasar notas de voz a texto.
- `noto-fonts-emoji` para emojis a color y `noto-fonts`, `noto-fonts-cjk` para
  otras escrituras. Sin ellas se usa lo que haya.

## Qué falta

Publicar estados, canales, administrar comunidades y estudio de stickers. Tampoco se pueden
seleccionar trozos de un mensaje: se copia entero.

## Teclas

Todo se puede hacer sin ratón. **F1** muestra la ayuda y ahí mismo se cambian
los atajos; **Ctrl+K** abre la paleta de comandos, que también busca chats.

- **Moverse:** Ctrl+L va a los chats, Ctrl+↑ a los mensajes y Ctrl+↓ a escribir;
  F6 pasa de una zona a otra. Con ↑ ↓ se elige y con Enter se abre.
- **Con un mensaje elegido:** R responde, X reacciona (1 a 6, las de siempre),
  E edita, F reenvía, C copia, G guarda, Q va a lo citado, D destaca,
  T pasa a texto, Supr elimina y M enseña todo lo que se puede hacer.
- **Escribir:** Enter envía, Mayús+Enter baja de línea, ↑ corrige lo último,
  Ctrl+O adjunta, Ctrl+Mayús+O comprime lo que pesa demasiado,
  Ctrl+E emojis, Ctrl+Mayús+E stickers, Ctrl+R graba,
  Ctrl+Mayús+P programa y `/atajo` pone una respuesta rápida.
- **Chats:** Alt+↑/↓ cambia de chat, Alt+Mayús+↓ va al siguiente sin leer,
  Ctrl+F busca en el chat y Ctrl+Mayús+F en todos.
- **De todo:** Ctrl+, personaliza, Ctrl+Mayús+S abre los destacados, Ctrl+Mayús+D
  calla los avisos una hora y Ctrl+Mayús+L bloquea la ventana.
- **Tamaño:** Ctrl++ y Ctrl+- agrandan y achican todo; Ctrl+0 lo deja normal.
- **Esc** siempre vuelve un paso atrás.

## Pruebas y registro

`cargo test --release`. Con `RUST_LOG=info` se ve lo que pasa; ese texto puede
incluir números de teléfono, no lo compartas.

No es un cliente oficial: WhatsApp podría restringir la cuenta que lo use.
