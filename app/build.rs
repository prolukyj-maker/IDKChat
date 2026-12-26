//! En Windows, el icono y la versión van dentro del programa.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=recursos/icono.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|s| s == "windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("recursos/icono.ico").set("ProductName", "IDKChat").set("FileDescription", "IDKChat");
        r.compile().expect("no se pudo poner el icono");
    }
}
