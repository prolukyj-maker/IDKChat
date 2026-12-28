# Librerías con cambios nuestros

`whatsapp-rust/` es la 0.9.0 de crates.io (licencia MIT, dentro) sin sus
ejemplos ni pruebas, y con un solo cambio en `src/send/mod.rs`, marcado con
«IDKChat»: deja añadir `device-identity` a un mensaje de grupo y se asegura de
que vaya una sola vez. Sin eso, Meta AI no puede abrir lo que se le dice en un
grupo.

Al subir de versión hay que volver a copiarla y repetir el cambio, o quitar
`[patch.crates-io]` del `Cargo.toml` si la librería ya lo trae.
