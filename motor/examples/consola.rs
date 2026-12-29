//! Motor sin ventana, para ver qué pasa por debajo:
//!   cargo run --release -p idkchat-motor --example consola -- /tmp/prueba [57300…]
use idkchat_motor::{Motor, Orden};
use std::time::{Duration, Instant};

fn main() {
    let mut a = std::env::args().skip(1);
    let carpeta = a.next().expect("falta la carpeta");
    let m = Motor::iniciar(carpeta.into(), false).unwrap();
    if let Some(n) = a.next() {
        m.manda(Orden::PedirCodigo(n));
    }
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(40) {
        if let Some(e) = m.espera(Duration::from_secs(1)) {
            println!("{:>6} ms  {}", t.elapsed().as_millis(), format!("{e:?}").chars().take(200).collect::<String>());
        }
    }
}
