//! Las páginas que llegan dentro de un mensaje (HTML Rich).
//!
//! Se abren en el navegador, dentro de un marco sin origen propio: pueden
//! correr y verse bien, pero no leer archivos, ni salir a la red, ni abrir
//! ventanas, ni tocar otras páginas. De IDKChat no les llega nada.

/// Todo cerrado salvo lo que la página trae escrito dentro.
const REGLAS: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; media-src data: blob:; font-src data:; form-action 'none'; base-uri 'none'";

/// Sin origen propio, tocar `localStorage` es un error y muchos juegos no
/// arrancan. Se les da uno de mentira, que se olvida al cerrar la página.
const GUARDA: &str = "<script>for(const n of ['localStorage','sessionStorage']){const m=new Map;Object.defineProperty(window,n,{configurable:true,value:{getItem:k=>m.has(k+'')?m.get(k+''):null,setItem(k,v){m.set(k+'',v+'')},removeItem(k){m.delete(k+'')},clear(){m.clear()},key:i=>[...m.keys()][i]??null,get length(){return m.size}}})}</script>";

pub fn envuelve(html: &str) -> String {
    // Dentro de un atributo entre comillas solo esos dos caracteres pesan.
    let dentro = format!("{GUARDA}{html}").replace('&', "&amp;").replace('"', "&quot;");
    format!(
        r#"<!doctype html>
<html lang="es"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="{REGLAS}">
<meta http-equiv="x-dns-prefetch-control" content="off">
<meta name="referrer" content="no-referrer">
<meta name="viewport" content="width=device-width">
<title>Página de un mensaje, aislada</title>
<style>html,body{{height:100%;margin:0}}body{{display:flex;flex-direction:column;background:#0e0e10;color:#f4f2ec;font:14px sans-serif}}p{{margin:0;padding:10px 16px}}iframe{{flex:1;border:0;background:#fff}}</style>
</head><body><p>Esta página llegó en un mensaje de WhatsApp. Está aislada: no ve tus archivos ni tu cuenta y no tiene Internet. No escribas contraseñas aquí.</p>
<iframe sandbox="allow-scripts" srcdoc="{dentro}"></iframe></body></html>
"#
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_pagina_no_se_sale_del_marco() {
        let p = envuelve(r#"<p title="x">&quot;</p>"></iframe><script>malo()</script>"#);
        let (_, r) = p.split_once("srcdoc=\"").unwrap();
        let (dentro, fuera) = r.split_once('"').unwrap();
        assert_eq!(fuera, "></iframe></body></html>\n", "nada de la página queda fuera del atributo");
        assert_eq!(dentro.replace("&quot;", "\"").replace("&amp;", "&").strip_prefix(GUARDA).unwrap(), r#"<p title="x">&quot;</p>"></iframe><script>malo()</script>"#);
        assert!(p.contains(r#"sandbox="allow-scripts" "#), "ni mismo origen, ni ventanas, ni navegar la de arriba");
        assert!(p.find("Content-Security-Policy").unwrap() < p.find("<style").unwrap());
    }
}
