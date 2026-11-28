# IDKChat v0.6 — Base funcional (experimental)

Basado en v0.5. Vinculación únicamente por código. Conserva el motor Rich y la interfaz provisional.

## Instaladores para PC de 64 bits

En Linux x86-64, desde la release v0.28.5 puedes instalar IDKChat para tu usuario con una línea:

```sh
curl -fsSL https://github.com/prolukyj-maker/IDKChat/releases/latest/download/install.sh | sh
```

El instalador necesita curl y OpenSSL 3, verifica la firma del portátil y crea un acceso en el menú de aplicaciones. El ejecutable queda en `~/.local/bin/idkchat` y recibe las mismas actualizaciones que la descarga manual.

Los instaladores están en `dist/`. Cierra IDKChat antes de actualizar.

- **Linux portátil x86-64**. Descarga `IDKChat-0.28.6-linux-x86_64`, dale permiso con `chmod +x IDKChat-0.28.6-linux-x86_64` y ábrelo con `./IDKChat-0.28.6-linux-x86_64`. Incluye Electron, el motor de Go, FFmpeg y FFprobe con sus bibliotecas y una copia de las bibliotecas enlazadas de Electron para equipos donde falten. En el primer arranque extrae la aplicación dentro de `${XDG_CACHE_HOME:-~/.cache}/idkchat-portable/`. Las siguientes aperturas reutilizan esa copia. Requiere un escritorio Linux con glibc compatible, controladores gráficos y soporte para el sandbox de Chromium mediante espacios de nombres de usuario. El portátil usa sus propias herramientas de conversión. Para quitar esta edición, elimina el ejecutable y su carpeta de caché.
- **Debian y Ubuntu**. Desde la carpeta del paquete, ejecuta `sudo apt install ./idkchat_0.28.6_amd64.deb`. Después abre IDKChat desde el menú de aplicaciones. Para quitarlo, usa `sudo apt remove idkchat`.
- **Windows x64**. Ejecuta `IDKChat-Setup-0.28.6-x64.exe`. Requiere Internet para descargar Electron y comprueba su SHA-256 antes de instalarlo. Abre IDKChat desde Inicio. Las conversiones multimedia requieren FFmpeg en el PATH. Para desinstalar, cierra IDKChat desde la bandeja y elimina `%LOCALAPPDATA%\Programs\IDKChat` y su acceso directo del menú Inicio.

Para regenerar los tres archivos desde Linux x86-64, instala Go (versión indicada en `backend/go.mod`), Node.js, npm, zip, GNU tar, ar, FFmpeg y FFprobe con soporte para los filtros y códecs del estudio multimedia. Ejecuta `npm ci --prefix desktop` y después `./packaging/build.sh` desde la raíz del proyecto.

## Publicar actualizaciones desde GitHub

Usa un repositorio público con GitHub Actions habilitado. El flujo de publicación toma automáticamente el nombre del repositorio. Configura una sola vez las claves en **Settings → Secrets and variables → Actions**. Desde una carpeta privada fuera del proyecto puedes generarlas con:

```sh
umask 077
openssl genpkey -algorithm ED25519 -out idkchat-release.pem
openssl pkey -in idkchat-release.pem -pubout -out idkchat-public.pem
```

Guarda el PEM privado como secreto `IDKCHAT_SIGNING_KEY` y el PEM público como variable `IDKCHAT_PUBLIC_KEY`. Conserva una copia privada de la clave de firma para futuras versiones.

Para publicar, sube el código, comprueba que `desktop/package.json` contiene la versión deseada y envía su etiqueta, por ejemplo `git tag v0.28.6` y `git push origin v0.28.6`. Actions compila los tres paquetes, firma el índice de descargas y crea la release. En las siguientes entregas incrementa la versión y actualiza el lockfile (`npm version patch --no-git-tag-version` desde `desktop/` actualiza ambos).

Instala manualmente la primera versión desde esa release. A partir de entonces IDKChat consulta la última versión al abrirse. También puedes pulsar **Ctrl+K → Buscar actualizaciones**. El portátil Linux y Windows ofrecen actualizar y reiniciar. El paquete Debian se descarga verificado y se abre su ubicación para instalarlo con permisos del sistema. En Linux portátil se guarda una copia del ejecutable anterior con el sufijo `.previous`.

Las compilaciones locales sin canal configurado sirven para desarrollo. Para conectarlas al mismo canal, define `IDKCHAT_REPOSITORY` como `propietario/repositorio` e `IDKCHAT_PUBLIC_KEY` con el contenido del PEM público antes de ejecutar `packaging/build.sh`.

## Actualizar sin perder la sesión
1. Cierra IDKChat y cualquier backend iniciado a mano.
2. Copia `backend/` y `desktop/` de este paquete sobre las carpetas del proyecto existente. Conserva `~/.local/share/idkchat/session.db`. No compartas ese archivo, ni `history-*.db`, con nadie.
3. En `backend/`: `go mod tidy`, `go test ./...`, `go build -o idkchat-server .`.
4. En `desktop/`: `npm install` si faltan dependencias y `npm start`. Electron inicia el backend con un secreto local automáticamente. No ejecutes otro backend en paralelo.

El Electron 33 original se mantiene para no introducir una migración mayor en esta actualización; es una versión antigua. Para uso diario con contenido de terceros, actualiza a una versión de Electron con soporte de seguridad y verifica el aislamiento del visor Rich. Usa Node 22 para instalar si Node 26 vuelve a fallar al extraer el binario.

## Funciones básicas incorporadas
- Historial SQLite local por cuenta, guardando mensajes normales recibidos y enviados desde esta versión. Importa las conversaciones que WhatsApp entregue por `HistorySync`, no solicita ni garantiza toda la historia del teléfono. Se cargan como máximo 3000 mensajes recientes en memoria, 300 por chat inicialmente; botón para cargar más de los que ya están disponibles. El archivo SQLite conserva los mensajes almacenados, aunque la interfaz no busca fuera de esa ventana de memoria. No incluye una migración de mensajes de versiones antiguas guardados solo en memoria.
- Buscar chats y abrir un contacto, un grupo disponible en el directorio o un número internacional con +. El directorio usa contactos locales y grupos devueltos por WhatsApp.
- Enviar texto y responder con citas. Clic derecho o botón Acciones: reaccionar, quitar reacción, editar texto propio (15 min), eliminar mensaje propio para todos (sujeto al servidor), reenviar texto a otro chat.
- Adjuntar archivos con el botón + del compositor (25 MiB máximo). JPEG/PNG, MP4 y audios compatibles se envían con su tipo; otros formatos como documento. Si hay una cita seleccionada, se adjunta a la respuesta. El texto del compositor se usa como descripción; un audio con descripción se envía como documento.
- Descargar y visualizar imágenes, stickers, audio y video compatibles, bajo demanda; guardar documentos mediante diálogo. No descarga automáticamente archivos temporales ni de una sola vista: solo muestra un aviso. Archivos que WhatsApp ya no tenga o sin tamaño conocido pueden fallar.
- Conserva HTML Rich; se descarga del backend local solo cuando se abre el visor. No ejecuta HTML en la interfaz principal. El visor no tiene Node, credenciales, permisos de cámara/micrófono ni acceso de red; es experimental y debe probarse antes de abrir contenido no confiable.
- Mensajes editados/eliminados y reacciones actualizan la representación local cuando llega el evento y el original está disponible. Los mensajes propios usan eco local y deduplicación.

## Límites de la versión
No hay llamadas, sincronización completa bajo demanda, envío de notas de voz grabadas, envío de stickers como sticker, reenvío de multimedia, administración avanzada de grupos, estados/canales ni cifrado adicional de la base local. Los archivos de historia incluyen mensajes y metadatos privados de adjuntos; su protección depende también de la seguridad del usuario y disco. No abrir dos instancias que usen la misma sesión. Whatsmeow no es oficial; WhatsApp puede cambiar o rechazar funciones.

## Verificación
Se añadieron pruebas Go de persistencia, edición y protección de medios temporales. `gofmt` y comprobación de sintaxis JavaScript realizados. No se pudo ejecutar `go test` en este entorno: requiere Go 1.26 o posterior y la descarga del toolchain falló por falta de red. No se realizó vinculación ni prueba de envío real de esta nueva versión. Ejecuta las pruebas y compilación antes de iniciar.

## v0.7 — Estados, canales, archivados y comunidades

- Estados: muestra los eventos `status@broadcast` recibidos y los estados vigentes que lleguen con `HistorySync`. Se agrupan por autor, se descartan tras 24 horas, no se guardan en SQLite y no se muestran estados de una sola vista ni contenido temporal protegido. Multimedia bajo demanda, sin botón para exportar estados. No se implementa publicación ni confirmación de lectura.
- Canales: lista de canales seguidos con `GetSubscribedNewsletters`; al abrir uno consulta hasta 50 publicaciones recientes. Actualización manual con ↻. Lectura únicamente; no permite seguir, dejar de seguir, publicar ni reaccionar. Descarga de multimedia depende de lo que Whatsmeow pueda obtener.
- Archivados: filtro en la lista de chats; archivar/desarchivar mediante `SendAppState(BuildArchive(...))`. Lee ajustes locales de Whatsmeow y procesa eventos de archivo e historial. No garantiza descubrir conversaciones nunca sincronizadas.
- Comunidades: agrupa los grupos a los que pertenece la cuenta mediante `GetJoinedGroups`, `IsParent`, `LinkedParentJID` e `IsDefaultSubGroup`. Se pueden abrir los subgrupos y los grupos de avisos. No crea comunidades ni administra sus miembros.
- Conserva la vinculación por código, la sesión, chats, multimedia y HTML Rich de v0.6. No se ha rediseñado la interfaz.
- Verificación: sintaxis JavaScript y formato Go comprobados; la compilación y las pruebas Go requieren Go >=1.26 y las dependencias del proyecto, y deben ejecutarse localmente. El entorno de preparación solo tiene Go 1.23.2. Las operaciones con WhatsApp necesitan pruebas reales.


## v0.8
- Recepción de imágenes y stickers dentro del chat.
- Las imágenes y stickers se cargan directamente desde la conversación.
- Botón para guardar archivos recibidos.
- Mejor visualización de stickers con fondo transparente.


## v0.9 — Estados de contactos

- Recibe estados de texto, imagen, video y audio que WhatsApp entrega a la sesión vinculada.
- Procesa los estados recibidos en vivo y los incluidos en HistorySync (StatusV3Messages y conversación status@broadcast).
- Distingue los estados normales de 24 horas de los mensajes de una sola vista, que siguen excluidos.
- Agrupa por autor, deduplica y descarta estados vencidos o revocados. Caché en memoria, no historial permanente; al reiniciar depende de lo que WhatsApp vuelva a sincronizar.
- La pestaña Estados consulta con mayor frecuencia y muestra un mensaje claro cuando no hay actualizaciones.
- Diagnóstico en terminal con prefijo `estados:` sin contenido ni números de contacto.

### Prueba real
1. Mantén IDKChat conectado y abre Estados.
2. Pide a un contacto que comparta un estado normal contigo, primero texto y luego imagen.
3. Busca `estados: actualización recibida (text)` o `(image)` en los registros de Go.
4. Si no hay evento, WhatsApp no lo ha entregado; si hay evento sin contenido descifrable, espera el reintento de la biblioteca. No borres la sesión para forzar una sincronización.

No se garantiza recuperar estados previos a la conexión ni estados fuera de la audiencia elegida por su autor. No se implementan publicación, respuestas o confirmaciones de lectura en esta versión.


## v0.10 — Interacciones con estados
- Responder en privado con una cita que apunta al estado original (ID, participante y status@broadcast).
- Selector de emojis: envía una respuesta privada citada con emoji. No equivale necesariamente a un me gusta nativo.
- Marcar como visto de forma explícita; MarkRead usa la configuración de privacidad de Whatsmeow. No se marca todo el contacto al abrir su lista.
- Indicador local visto y número de estados pendientes por contacto; se conserva durante la sesión y frente a eventos duplicados, no tras reiniciar. No incluye lista de espectadores ni sincronización de vistos de otros dispositivos.
- No se responde a estados propios, caducados o de una sola vista. La respuesta no reenvía el adjunto ni sus claves.
- Prueba con un contacto que publique un estado normal: marca como visto, comprueba el indicador, responde y envía un emoji; revisa el chat privado del destinatario. Verifica la privacidad con confirmaciones desactivadas.

## v0.11 — Estados de grupos (experimental)
- Reconoce publicaciones entregadas como `groupStatusMessage`, `groupStatusMessageV2` o contenido directo marcado con `isGroupStatus` sin cita. Requiere que WhatsApp entregue el grupo y el autor reales.
- Separa los estados de grupo de las conversaciones y de los estados personales. Aparecen dentro de Estados, bajo «Estados de grupos · experimental».
- Conserva solo estados vigentes en memoria; no recupera estados a partir de citas y no admite contenido de una sola vista. Multimedia bajo demanda con los límites existentes.
- El receptor es experimental: no se ha verificado que WhatsApp entregue publicaciones de terceros a este dispositivo. No se implementan todavía respuestas, reacciones ni confirmaciones de vista grupales, para no utilizar destinos o confirmaciones incorrectos.
- Para probar, publica un estado de grupo desde otro dispositivo autorizado, con IDKChat conectado. Busca en la terminal `estados de grupo: actualización recibida (text)` o `(image)`. Si no aparece nada, todavía no está confirmada la entrega por el protocolo.

## v0.12 — Interacción con estados grupales
- Responder al grupo con una cita del estado, reaccionar mediante BuildReaction y solicitar confirmación de lectura con el JID del grupo y del autor. El diálogo avisa que la respuesta es visible en el grupo.
- Acciones experimentales: falta confirmar la interpretación de la cita, reacción y recibo en WhatsApp real. No se envían respuestas privadas automáticamente ni se reintentan envíos por otra ruta.
- Mantiene el visto y reacción local al recibir un duplicado del estado; caducan junto al estado.

## v0.13 — Stickers guardados y menciones
- Guarda stickers WebP normales recibidos desde el botón ☆ o el menú de acciones. Colección SQLite por cuenta, hasta 200 stickers de 2 MiB, sin duplicados. No guarda contenido temporal ni de una sola vista.
- El botón ☺ permite previsualizar, enviar como StickerMessage (no documento) o quitar stickers. Conserva los bytes WebP, metadatos y bandera animada; no sincroniza favoritos del teléfono.
- Escribe @ en un grupo para seleccionar un participante por nombre, con flechas/Enter/Tab o clic. El envío incluye MentionedJID y mantiene la cita si existe. Solo se incluyen menciones seleccionadas y presentes en el texto; se valida la membresía al enviar.
- Recompila el backend y reinicia Electron. No borres session.db. Verifica envíos reales en tu cuenta de prueba.

## v0.14 — Sincronización del historial
- Importa todos los mensajes ordinarios recibidos en cada lote HistorySync, sin descartar los anteriores al límite global de memoria. SQLite conserva el historial por cuenta; no se guardan mensajes temporales ni de una sola vista.
- La lista de chats y el historial por conversación consultan SQLite además de la caché. «Cargar mensajes anteriores» amplía la ventana local en 300 (hasta 9999 por conversación en esta interfaz provisional). Las citas y adjuntos antiguos se buscan también en SQLite.
- «Solicitar anteriores al teléfono» usa el mensaje más antiguo disponible de ese chat como referencia y pide 50 mensajes previos mediante BuildHistorySyncRequest/SendPeerMessage. Límite de una solicitud por minuto y chat. Requiere conexión y al menos un mensaje conocido; WhatsApp puede no entregar más datos. La respuesta llega de forma asíncrona y la interfaz se actualiza al recibirla.
- Los lotes se registran sin texto ni identificadores en la terminal: `historial: lote ...`. El contador de mensajes recibidos incluye duplicados, no equivale a mensajes nuevos guardados.
- No promete recuperar conversaciones o mensajes que WhatsApp nunca haya sincronizado con este dispositivo. No borres session.db ni las bases history-*.db. El historial no es una copia de seguridad completa del teléfono.
- Prueba: con IDKChat conectado, envía texto desde el teléfono y recibe texto de un contacto; reinicia el cliente, abre el chat, carga anteriores y solicita un lote al teléfono. Verifica que no se dupliquen y que permanezcan las ediciones. Conserva la sesión y colección de stickers existentes.


## v0.15 — Sincronización de estados

- Los estados personales y grupales recibidos en directo o en `HistorySync` se guardan en una caché SQLite separada del historial de chats, por cuenta. Se restauran al iniciar si aún están vigentes.
- Caducidad de 24 horas desde la publicación: se depura al iniciar, consultar estados y aproximadamente cada minuto mientras el motor está abierto. No se guardan archivos de una sola vista. La caché contiene texto y datos necesarios para descargar multimedia normal; no guarda el archivo descifrado. Las confirmaciones de retirada recibidas eliminan contenido y previenen la reimportación durante 24 horas. Al desvincular, se borra la caché de estados.
- Se conserva el indicador de visto y la reacción local; se procesan los recibos de lectura propios de otros dispositivos si llegan con identificadores compatibles. No se marca un estado como visto solo por sincronizarlo.
- En Estados, **Sincronizar** solicita experimentalmente historial al teléfono con un estado personal real como referencia, hasta 50 entradas. No existe garantía de que WhatsApp entregue estados por esta consulta. Si aún no hay un estado de referencia, espera las entregas automáticas; no se fabrica un identificador. Los estados de grupo se importan cuando llegan en eventos de grupo o lotes de historial. No es posible garantizar recuperar publicaciones que WhatsApp no entregue a la sesión.
- No cambies `session.db` ni `history-*.db`. Compila con `go mod tidy && go test ./... && go build -o idkchat-server .`.

## v0.15.1
- Electron espera el anuncio del puerto antes de consultar la API. Un fallo real se muestra y se limpia al recuperar conexión.
- El botón de estados distingue solicitud enviada de solicitud omitida por falta de referencia. No existe garantía de recuperar todos los estados activos de WhatsApp.
- La terminal indica lotes recibidos, estados interpretados, errores de interpretación y estados vigentes. No registra textos de estados ni números.
- Para probar, mantén el teléfono conectado y pide a un contacto que comparta un estado de texto nuevo contigo. Revisa los registros `estados:`. No borres session.db.


## v0.15.2 — Prueba de sincronización inicial

El modo normal indexa la actividad de cada conversación para ordenar la lista y guarda los mensajes nuevos que llegan. El historial local existente sigue disponible. Con la bandeja del sistema activa, cerrar la ventana mantiene IDKChat en segundo plano. Usa «Abrir IDKChat» para volver o «Salir de IDKChat» para detener el motor. La opción `IDKCHAT_FULL_SYNC=1` solicita una sincronización inicial ampliada únicamente al registrar un dispositivo nuevo. No garantiza que el teléfono incluya todos los estados vigentes. Para probarlo sin alterar los datos anteriores, cierre IDKChat y use un directorio nuevo, con una cuenta propia de prueba y espacio para otro dispositivo vinculado:

```fish
cd ~/idkproyect/IDKChat-v0.1/backend
go mod tidy
and go test ./...
and go build -o idkchat-server .
and cd ../desktop
and env IDKCHAT_FULL_SYNC=1 IDKCHAT_DATA_DIR="$HOME/.local/share/idkchat-sync-test" npm start
```

Vincule por código. Compare los estados publicados antes de vincular con los del teléfono. Los logs muestran las notificaciones de historial y sus lotes, sin volcar contenido ni claves. Busque `INITIAL_STATUS_V3` y el número de estados directos. Cierre la prueba y vuelva a ejecutar `npm start` sin esas variables para utilizar la sesión normal. Desvincule el dispositivo de prueba desde el teléfono cuando termine. No borre la base original. La solicitud ampliada es experimental, no una API para listar todos los estados existentes de una sesión ya vinculada.

## v0.15.3 — Recuperación en la sesión existente

- Activa `AutomaticMessageRerequestFromPhone` de Whatsmeow para recuperar mensajes no descifrados por el dispositivo actual.
- Guarda temporalmente en memoria referencias reales de estados personales vigentes que llegaron sin contenido. Al pulsar **Sincronizar**, solicita al teléfono hasta cinco copias por operación (máximo dos reintentos manuales por referencia, separados por dos minutos), además de un lote experimental de historial desde la referencia personal vigente más reciente. No inventa identificadores.
- Retira referencias recibidas, revocadas o caducadas; los estados de una sola vista no se muestran. Sincronizar no marca estados como vistos. La caché existente de estados personales y grupales se conserva.
- No requiere volver a vincular, cambiar `session.db` ni activar `IDKCHAT_FULL_SYNC`. Si WhatsApp no ha enviado ninguna referencia personal, no hay una consulta general confirmada para listar los estados vigentes; la aplicación lo indica.
- Para probar, inicia normalmente, abre Estados y pulsa Sincronizar con el teléfono conectado. Revisa los registros `estados: recuperación solicitada` y `estados: lote procesado`. Una solicitud aceptada no garantiza una respuesta ni todos los estados. Las referencias pendientes se conservan solo durante el proceso actual.
- Validación: sintaxis JS y gofmt correctos; pruebas Go pendientes (el entorno de empaquetado tiene Go 1.23.2, se requiere 1.26+).

## v0.16 — Mensajería
- Micrófono: grabar explícitamente, detener, escuchar y enviar o cerrar para cancelar. Duración máxima 5 min, FFmpeg convierte a Ogg/Opus y Go envía AudioMessage con PTT. En Arch/CachyOS instala `sudo pacman -S --needed ffmpeg`. No se guarda la grabación en disco ni se permite micrófono en Rich.
- Reenvío de imágenes, videos, documentos, audios, PTT y stickers: descarga y vuelve a subir el archivo original (máximo 25 MiB), preservando el tipo; archivos caducados pueden fallar. No reenvía mensajes temporales.
- Encuestas: creación, selección de una o varias opciones, cambio y retirada de voto. Los recuentos son de los votos recibidos y descifrados por IDKChat, no necesariamente del total histórico; la clave original debe estar en Whatsmeow.
- Destacados: appstate nativo, escucha eventos Star y recupera destacados indicados en lotes de historial. Se guardan en la base por cuenta. El botón de cabecera lista destacados/fijados de la conversación.
- Fijar/desfijar para todos (24 h, 7 o 30 días) mediante PinInChatMessage. Experimental: comprobar en el teléfono; una respuesta de envío exitosa no garantiza que el otro cliente aplique el fijado. Depende de permisos del grupo.
- Selección múltiple: menú Acciones > Seleccionar mensajes, hasta 30, reenvío, destacar y eliminar propios para todos con confirmación. Se informa de fallos parciales.
- No cambia la vinculación, ni la recuperación de estados antiguos. Nuevas tablas SQLite se crean sin eliminar datos existentes.
- Pruebas: `go test ./...` y `go build -o idkchat-server .` en el backend con Go 1.26 o posterior. El entorno de edición no pudo descargar la toolchain; verificar envíos, votos y eventos reales en una conversación de prueba.

## v0.17 — Cliente ampliado

Actualización acumulativa sobre v0.16. Conserva session.db e historial. Añade tablas independientes de opciones de chat, no leídos y confirmaciones. En Chat ⋯: fijar, silenciar, marcar leído/no leído, buscar, archivos y temporales. En grupos: administrar nombre, descripción, participantes, restricciones e invitaciones, y abandonar; Grupo + crea grupos. Ajustes permite notificaciones opcionales y cambio de nombre. Emojis básicos, formato de texto, borradores durante la ejecución, pegar/arrastrar archivos, audio 1/1.5/2x. Las confirmaciones grupales muestran cuántos participantes enviaron recibos, no implican que todos hayan leído. Los no leídos cuentan eventos nuevos conocidos y no reconstruyen contadores antiguos; lectura manual. Búsqueda/galería limitadas a historial local (9999 mensajes, 100 resultados). No se cambió la vinculación ni el visor Rich. Los estados anteriores, llamadas, perfil completo, canales, comunidades y demás paridad requieren trabajo adicional. Compilación Go y prueba de integración real pendientes (el entorno de preparación tiene Go 1.23.2; go.mod requiere 1.26). JS comprobado con node --check.

## v0.18 — Canales, cuenta y multimedia

- Canales: resolución por invitación, seguir/dejar de seguir, silenciar, consultar seguidores y rol, reacciones usando el ID de servidor de la publicación, actualización periódica al abrir el canal, publicación de texto para administradores y creación de canales (si WhatsApp permite la operación; no se aceptan condiciones automáticamente).
- Cuenta: información, nombre, privacidad con valores permitidos, bloqueados y desbloqueo. Cambio de foto JPEG experimental mediante el endpoint de foto de Whatsmeow: el servidor puede rechazar una foto de perfil personal. No se cambia la sesión ni se cierra automáticamente.
- Multimedia: archivo GIF/video local a GIF nativo (MP4 sin audio, hasta 15 s); imagen a sticker WebP estático 512x512; tarjetas de contacto; ubicación elegida manualmente (sin geolocalización automática); preferencia de carga automática y limpieza de caché en memoria. Requiere FFmpeg con libwebp y libx264 en PATH.
- Pendiente: catálogo de GIF externos, creación de stickers animados, publicación multimedia en canales, administración integral de canales, gestión de dispositivos, recuperación completa de estados y llamadas.
- Validación local: sintaxis JS, IDs de HTML, conversión FFmpeg de muestras y empaquetado. Go 1.26 no está disponible en el entorno de construcción; compilar y ejecutar go test ./... en el equipo de destino. Operaciones remotas pendientes de verificar con WhatsApp real.

## v0.19 — Comunidades y estudio de stickers

- En Comunidades, pulsa el nombre de una comunidad para consultar sus subgrupos directamente en WhatsApp, incluidos los avisos, o crea una comunidad nueva. Los administradores pueden cambiar nombre, descripción, permisos de edición, consultar/restablecer invitación, crear grupos vinculados, vincular grupos independientes que administren y desvincular subgrupos normales. Se ofrecen también operaciones individuales sobre miembros, administradores y solicitudes de ingreso; el servidor puede rechazarlas. No se permite desvincular el grupo de avisos ni vincular otra comunidad. No se implementa desactivar la comunidad.
- Desde Mis stickers → Crear sticker +, o Más → Estudio de stickers, selecciona una imagen, GIF o video local (máximo 25 MiB). Escoge estático/animado, ajuste transparente/recorte cuadrado, segundo de inicio, duración animada (máximo 9 s), nombre de paquete y autor. Genera vista previa antes de guardar o guardar y enviar. Usa el mismo almacenamiento SQLite y envío de stickers nativos de versiones anteriores. Se requiere FFmpeg con libwebp y libwebp_anim. Un archivo sin movimiento puede requerir el modo estático.
- Se reutilizan `modules/filters/webp.js` y `metadata.js` de IDKBOT API (adaptados a ESM y metadatos editables) en `desktop/utilities/`. `sticker.mjs` adapta la estrategia de escalado y compresión progresiva de `.s` a una utilidad local sin Media Server ni dependencias canvas. Cada conversión tiene plazo total, tamaños máximos y carpeta temporal privada eliminada al terminar; no envía automáticamente el resultado. No incluye el banner de texto ni el corte automático en varios stickers de IDKBOT.
- Comprobación local: sintaxis JS, conversión PNG/GIF animado/MP4 con FFmpeg, validación WebP y metadatos EXIF. Pruebas Go añadidas; no ejecutadas en el entorno de desarrollo por requerir Go 1.26. Las operaciones de comunidades y el envío remoto deben verificarse en WhatsApp real.
- No modifica `session.db` ni obliga a volver a vincular.

## v0.19.1 — Recepción de mensajes temporales

Se separan los mensajes con caducidad de los adjuntos de una sola vista. Si WhatsApp entrega el mensaje y `ContextInfo.expiration`, se muestra su contenido mientras siga vigente, calculando el vencimiento desde la fecha original. SQLite migra automáticamente sin borrar el historial anterior y depura el contenido vencido al iniciar y durante la ejecución. El renderer también retira mensajes y revoca las URL multimedia vencidas. Se conservan las restricciones anteriores de exportación, guardado de stickers temporales y apertura de Rich temporales. Los adjuntos de una sola vista y los mensajes sin un plazo verificable siguen protegidos. Las vistas previas de documentos temporales no están implementadas.

Los mensajes que versiones anteriores ocultaron no se guardaron con contenido: para recuperarlos, WhatsApp debe volver a entregar su historial antes de que caduquen. No se solicita una nueva vinculación. Este cambio se centra en la recepción e importación de mensajes; aplicar automáticamente el temporizador del chat a todos los nuevos envíos de IDKChat queda pendiente. Pruebas Go añadidas; requieren Go 1.26+.


## v0.20 – Mensajería prioritaria
- Borradores por cuenta y chat en SQLite.
- Eliminar para mí, vaciar y eliminar conversación: se envían parches AppState; se limpia el historial local solo después de éxito y se conservan marcas contra reimportación. Confirmar primero con un chat de prueba. El alcance del borrado depende del historial conocido y de WhatsApp.
- Temporizadores conocidos por historial, ajustes, notificaciones y grupos; se añade expiration a contenido saliente compatible. En chats privados sin datos de configuración aún no se puede garantizar el temporizador.
- Contactos: actualizar desde el almacén de WhatsApp y consultar foto permitida desde Chat ⋯.
- Enlaces: tarjetas con metadatos recibidos y dominio para nuevos enlaces, sin visitar automáticamente sitios externos. No genera metadatos enriquecidos desde páginas web.
- No incorpora llamadas. Conserva la sesión y bases existentes.
- Pruebas locales: sintaxis JS, esquema SQLite y eliminación por rango. Go 1.26 requerido; no se pudo ejecutar go test en el entorno con Go 1.23.2. Validar operaciones AppState en WhatsApp real.

## v0.21 — Estados y multimedia avanzada
- Estados personales: menú Mi estado +, publicar texto (color según soporte del servidor), foto, video y audio Opus desde archivo; multimedia preparada localmente (video/audio máximo 30 s por publicación). Consulta la audiencia actual antes de enviar y comprueba de nuevo antes de publicar. Cambia las reglas de audiencia desde WhatsApp oficial; no hay modificación remota de la privacidad de estados en esta versión.
- Eliminar estados propios y consultar espectadores recibidos por el cliente (no es una lista completa garantizada). Silenciar contactos en la lista de estados de forma local, por cuenta, sin sincronizar ese ajuste con el móvil.
- Visor grande de estados y multimedia, navegación y reproducción automática de estados; confirmación de visto manual. Sin recuperar estados no compartidos ni omitir restricciones de una sola vista. Se mantiene pendiente la recuperación general de estados anteriores.
- Más multimedia: edición de imágenes (rotación, recorte cuadrado, calidad), recorte de video, quitar audio, vista previa y envío de archivos múltiples como mensajes separados. Procesamiento FFmpeg local con límite de 25 MiB por archivo, 100 MiB en cada selección múltiple y 90 s de conversión. Alta calidad local no equivale a la etiqueta HD nativa de WhatsApp. Álbum nativo, directorio GIF en línea y visor PDF siguen pendientes.
- No se cambia el diseño general, el sistema de vinculación ni se agregan llamadas.
- Verificar con una cuenta real: publicación/retirada, audiencia restringida, recibos, sincronización desde el teléfono. Las pruebas Go requieren Go 1.26 o superior.

## v0.21.1 — Corrección de compilación

Las vistas previas de enlaces usan `MatchedText` de `waE2E.ExtendedTextMessage`, sin referencias al campo inexistente `CanonicalURL`. Se mantiene la versión de Whatsmeow y todas las funciones de v0.21.

## v0.22 — Navegación de escritorio

El backend y la vinculación de la v0.21.1 permanecen sin cambios. El módulo `desktop/desktop.js` usa las operaciones existentes y conserva el foco por identificador de chat/mensaje al actualizar el historial. Se reduce la altura de las barras, se agrupan herramientas en `+`, opciones de conversación en `⋯` y acciones globales en la paleta `Ctrl+K`. Las acciones originales siguen disponibles desde esos menús; las acciones de los mensajes aparecen al pasar el ratón o enfocar el mensaje. Las notificaciones, estados, stickers, datos y Rich conservan su funcionamiento anterior.

| Atajo | Acción |
|---|---|
| Ctrl+K | Paleta de comandos con búsqueda |
| Ctrl+1…5 | Chats, Archivados, Estados, Canales, Comunidades |
| Ctrl+L | Buscar conversaciones |
| Ctrl+F | Buscar en el chat actual |
| Ctrl+N | Nuevo chat |
| Alt+↑/↓ | Abrir chat anterior/siguiente de la lista filtrada |
| F6 / Shift+F6 | Recorrer paneles hacia delante/atrás |
| ↑/↓, Inicio/Fin | Navegar lista o historial enfocado |
| Enter | Abrir chat o menú del mensaje; enviar si se está escribiendo |
| R | Responder al mensaje enfocado |
| Espacio | Alternar selección del mensaje enfocado |
| Shift+F10 / clic derecho | Acciones contextuales |
| Ctrl+Shift+A | Adjuntos y herramientas |
| Ctrl+Shift+S | Colección de stickers |
| Ctrl+Shift+R | Diálogo de nota de voz (grabación requiere pulsar Empezar) |
| Esc | Cerrar diálogo o cancelar respuesta/selección; desde escritura, volver a lista |
| F1 | Ayuda de atajos |

Los atajos de letra y espacio solo actúan al enfocar un mensaje, no mientras se escribe. Las flechas de menciones y del visor conservan su comportamiento. No se añaden llamadas ni videollamadas. La personalización visual completa queda para una versión posterior.

Prueba opcional del renderer: `python desktop/tests/desktop_keyboard.py` (requiere Playwright y Chromium; `CHROMIUM_PATH` permite indicar otro binario). Usa un backend simulado y carga HTML, CSS y scripts locales en Chromium para comprobar el teclado sin vincular WhatsApp; no sustituye una prueba de Electron/WhatsApp real. La CSP y el aislamiento de Electron no se modifican para producción.

## v0.23 — Navegación direccional

Desde una conversación enfocada, **→** abre el historial y enfoca el último mensaje (o el último foco conservado en el mismo chat). En un mensaje, **→** o **Enter** abre sus acciones; **Ctrl+M** también abre las acciones del mensaje actual. **←** regresa a la lista, o desde el menú vuelve al mensaje. **↑/↓** recorren las opciones, **Enter** ejecuta, **Esc** cierra. Las acciones de multimedia, guardado, encuestas y Rich se agrupan en el menú del mensaje; se conserva el botón de carga y los controles de reproducción. **Espacio** alterna selección múltiple; las acciones de selección se incluyen en el menú. Desde el último mensaje **↓** pasa al campo de escritura y **↑** vuelve al historial cuando el campo está vacío. No se interceptan flechas al editar texto ni en reproductores. Los atajos anteriores continúan disponibles. El backend y los datos no se modifican.

## v0.24 — Comodidad al escribir

Al teclear una letra, número o símbolo desde el historial o la fila del chat ya abierto, el foco pasa al campo de escritura sin perder el carácter inicial ni el borrador. Si se está recorriendo otra conversación sin abrirla, escribir busca chats, evitando componer inadvertidamente para otro destinatario. Espacio sigue seleccionando mensajes en el historial; Alt+R reemplaza a R para responder. Ctrl+V permite pegar texto desde el historial. Shift+Enter añade una línea y Enter envía; el campo crece hasta un máximo de altura. Tras un envío, el foco se recupera solo si no se ha cambiado de panel o conversación. Enter y → entran al chat; → también ejecuta la opción de diálogo enfocada. Las entradas de texto, los menús, los reproductores y los estados conservan sus propios controles. No cambia el backend ni se incorporan llamadas.

## v0.25 — Historial, fluidez y recuperación

- Reutiliza las burbujas sin cambios del chat activo y conserva un ancla de desplazamiento al recibir o cargar mensajes.
- Carga automática de 150 mensajes locales al aproximarse al principio (hasta 9999 en la ventana); la solicitud al teléfono sigue siendo manual y depende de WhatsApp.
- Posición de lectura por chat guardada en SQLite de la cuenta, sin modificar la sesión.
- Descarga diferida de imágenes y stickers cerca de la zona visible, con tres descargas automáticas simultáneas. Sondeo más espaciado en segundo plano.
- Reconexión automática de Whatsmeow activada. Los envíos de texto fallidos conservan el borrador; el reintento manual reutiliza el ID durante la ejecución si el contenido no ha cambiado. No es una cola persistente ni garantiza que el servidor deduplique.
- Rich en una partición temporal aislada por ventana, sin acceso a IPC, con CSP al principio y bloqueo de red, permisos y navegación. No constituye una auditoría completa de seguridad.
- Estados, llamadas y rediseño excluidos de esta versión. La compilación Go requiere el toolchain indicado en go.mod.

## v0.26 — Priority Sync Engine

El historial ordinario recibido por WhatsApp entra en una cola por conversación. Un importador consume turnos de hasta 16 entradas y reevalúa el chat activo entre turnos. Las conversaciones con no leídos tienen preferencia sobre el historial general; después de 24 turnos sin servicio se eleva la prioridad para evitar esperas indefinidas. Los mensajes nuevos normales siguen su ruta directa. Las mutaciones de un chat con historial pendiente se procesan detrás de sus entradas anteriores para evitar adelantar el mensaje base dentro de ese lote.

El almacenamiento sigue siendo SQLite por cuenta, sin un límite total de mensajes ordinarios; la ventana de consulta y la caché de memoria siguen limitadas. No se guardan mensajes de una sola vista ni mensajes caducados. La interfaz muestra la cantidad de entradas pendientes y en ejecución mientras se sincroniza. La cola no descarta tareas por saturación, pero es volátil: si se fuerza el cierre antes de procesar el lote, las entradas aún no guardadas dependerán de una nueva entrega de WhatsApp. La recuperación desde el teléfono sigue siendo explícita, de 50 mensajes por solicitud y sujeta a las restricciones de WhatsApp. No se cambió la sincronización de estados ni se añadió una solicitud masiva automática. Se utiliza un único importador y escrituras SQLite por mensaje para preservar las operaciones existentes; no hay transacciones agrupadas ni persistencia de la cola en esta versión.

Pruebas aisladas del planificador: `GO111MODULE=off GOTOOLCHAIN=local go test sync_queue.go sync_queue_test.go` (prioridades, orden FIFO, equidad, 100000 entradas, invalidación al desvincular). Para la integración completa: `go mod tidy && go test ./... && go build -o idkchat-server .` con Go 1.26 o superior.

## v0.26.1 — Corrección de arranque

Electron admite las consultas de historial con `focus=1` que introdujo la cola de prioridad. El estado de vinculación se consulta independientemente del historial, de modo que un fallo de consulta no se confunde con una sesión perdida. No se modifica el backend ni las bases de datos. Si WhatsApp revocó realmente el dispositivo, el parche no restaura esa autorización.

## v0.27.0 — Estudio multimedia y BRAT

- Estudio de stickers: compresión progresiva que intenta mantener la cadencia de origen, recorte conservador opcional de bordes negros, rotación, texto superpuesto, EXIF editable, exportación WebP local. Los WebP animados pueden convertirse a una imagen estática reconstruyendo su primer fotograma. Los videos nuevos admiten fragmentos de hasta 9 s; no se dividen automáticamente en esta versión.
- BRAT: generador local de texto con fondo y color configurables, ajuste automático, PNG y sticker WebP estático o animado palabra a palabra (hasta 24 palabras). No necesita la API de IDKBOT ni OrbitX.
- Desde Más multimedia o las acciones de un mensaje normal: editar imágenes JPEG/PNG, recortar/comprimir MP4, recortar o extraer audio a MP3/OGG, comparar tamaño y guardar o enviar. Se excluyen mensajes temporales y de visualización única. Límite de entrada y salida multimedia de 25 MiB.
- `.todos texto` o `.todos` respondiendo a un mensaje: en grupos solicita confirmación y el backend verifica permisos de administrador y obtiene los JID reales del grupo. No envía la cadena del comando. También disponible en el menú de grupo y acciones de mensajes. La aceptación de menciones en grupos grandes depende de WhatsApp.
- Requisitos: FFmpeg y FFprobe locales (incluidos libwebp, libwebp_anim, libx264, libopus, libmp3lame y drawtext para texto), Go 1.26+. No hay cambios en el esquema SQLite ni en el flujo de vinculación.
- Pruebas locales: `node --test desktop/tests/studio.test.mjs` desde la raíz; `cd backend && go test ./...` con Go 1.26. La prueba de envío real requiere una cuenta vinculada.

## v0.27.1 — Navegación integral con teclado

- F6 / Shift+F6 recorre secciones, filtros, búsqueda, conversaciones, cabecera, historial, respuesta/selección, herramientas, escritura y envío. Dentro de una ventana recorre sus zonas sin salir de ella. El pie indica la zona enfocada.
- Flechas en botones para navegar visualmente; en conversaciones y mensajes se mantienen ↑/↓, → para abrir y ← para volver. Alt+flechas mueve el foco incluso desde campos de edición, controles multimedia o acciones de mensajes. Las flechas normales mantienen su función al editar texto, números y selectores.
- Tab / Shift+Tab recorre controles visibles (incluido el mensaje enfocado, sin recorrer todos los botones del historial); en ventanas modales se mantiene dentro de ellas. Enter en campos de una ventana no cierra el formulario accidentalmente. Enter o Espacio activa botones.
- Ctrl+Alt+↑/↓ sustituye al antiguo Alt+↑/↓ para abrir el chat anterior/siguiente. Av Pág / Re Pág cambia de archivo en el visor, donde las flechas también navegan por los controles.
- F1 muestra los atajos. Se conservan el borrador, la escritura directa, la navegación de menciones y las operaciones de IDKChat 0.27.0. No se modifica el backend ni la sesión. Los diálogos nativos de archivos y el contenido HTML Rich aislado conservan sus propios controles.
- Pruebas: `python desktop/tests/desktop_keyboard.py` con Chromium y Playwright; `node --check desktop/desktop.js` y `node --check desktop/renderer.js`.

## v0.27.2 — Navegación fluida por paneles

- Flechas: las salidas de los paneles tienen destinos explícitos; desde la cabecera se baja al historial, desde el historial se llega a los botones de historial anterior y desde el compositor vacío se llega a las herramientas y al botón Enviar. La lista de chats permite bajar hasta el selector de modo teclado. Las flechas conservan la edición normal de los borradores no vacíos.
- F2 alterna un modo opcional de navegación por flechas también en campos de texto, número, selectores y reproductores. Enter sobre un campo editable vuelve al modo de edición sin enviar el mensaje ni confirmar el formulario. Escribir texto o usar el ratón (salvo el selector del modo) vuelve a la edición normal. Los controles nativos de archivos y color se activan con sus teclas habituales. Alt+flechas, F6 y Tab siguen disponibles.
- Re Pág / Av Pág recorre una pantalla aproximada en chats e historial. Inicio/Fin mantiene los extremos de listas; dentro de diálogos generales permite llegar al primer/último control cuando no se está editando.
- Se conserva el último mensaje enfocado por conversación durante la sesión (hasta 250 conversaciones), además del chat recordado por sección. Si una fila desaparece se usa una vecina disponible. El visor intenta restaurar el mensaje de origen al cerrar y evita dejar el foco en botones deshabilitados por el cambio de archivo.
- Las casillas permiten navegar con flechas sin cambiar el valor; Espacio las activa. En modo F2 se puede pasar entre búsqueda y resultados de la paleta con izquierda/derecha. Se mantiene la navegación de menciones y la escritura normal, los atajos y las confirmaciones existentes.
- Sin cambios de backend, SQLite, sincronización o vinculación. Los selectores de archivos del sistema y el HTML Rich aislado mantienen sus propias reglas de teclado.
- Verificación: `python desktop/tests/desktop_keyboard.py` (Chromium/Playwright, API simulada), `node --check desktop/desktop.js`, `node --check desktop/renderer.js` y `node --test desktop/tests/studio.test.mjs`. No requiere recompilar Go para actualizar.

## v0.27.3 — Primera renovación visual

- Base de diseño oscura neutra con acentos violeta, jerarquía y espaciado coherentes.
- Lista de chats con avatares de iniciales, hora/fecha del último mensaje, indicadores de no leídos y selección activa. Los avatares son generados localmente, no fotos de WhatsApp.
- Cabecera, burbujas, barra de escritura, paleta de comandos y diálogos con estilo renovado.
- Foco de teclado preservado; no hay cambios en las teclas ni en el backend, sesión o esquema de datos.
- Pruebas de escritorio: `python tests/desktop_keyboard.py` y `python tests/desktop_visual.py` desde `desktop/` (Playwright y Chromium; API simulada). Multimedia: `node --test tests/studio.test.mjs`.
