//! Lo que se le pide a FFmpeg: medidas, miniaturas y conversiones. Si no está
//! instalado, los archivos se envían igual, solo que sin esos detalles.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// Corre un programa con límite de tiempo y devuelve lo que escribió.
async fn corre(prog: &str, args: &[&str], ruta: Option<&Path>, despues: &[&str], tope: u64) -> Option<Vec<u8>> {
    let mut c = Command::new(prog);
    c.args(args);
    if let Some(r) = ruta {
        c.arg(r);
    }
    c.args(despues).stdin(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    let s = tokio::time::timeout(Duration::from_secs(tope), c.output()).await.ok()?.ok()?;
    (s.status.success() && !s.stdout.is_empty()).then_some(s.stdout)
}

/// Solo archivos locales: un video malicioso no puede hacer que FFmpeg abra
/// direcciones de internet.
const SEGURO: [&str; 2] = ["-protocol_whitelist", "file,pipe"];

#[derive(Default, Debug, PartialEq)]
pub struct Ficha {
    pub ancho: u32,
    pub alto: u32,
    pub segundos: u32,
}

pub async fn ficha(ruta: &Path) -> Option<Ficha> {
    let s = corre(
        "ffprobe",
        &["-v", "error", SEGURO[0], SEGURO[1], "-show_entries", "stream=codec_type,width,height:stream_side_data=rotation:format=duration", "-of", "json", "-i"],
        Some(ruta),
        &[],
        10,
    )
    .await?;
    lee_ficha(&s)
}

fn lee_ficha(json: &[u8]) -> Option<Ficha> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let mut f = Ficha { segundos: v["format"]["duration"].as_str().and_then(|d| d.parse::<f64>().ok()).unwrap_or(0.0).round() as u32, ..Default::default() };
    if let Some(s) = v["streams"].as_array()?.iter().find(|s| s["codec_type"] == "video") {
        f.ancho = s["width"].as_u64().unwrap_or(0) as u32;
        f.alto = s["height"].as_u64().unwrap_or(0) as u32;
        // Los videos de celular suelen venir acostados con una marca de giro.
        let giro = s["side_data_list"].as_array().and_then(|l| l.iter().find_map(|x| x["rotation"].as_i64())).unwrap_or(0);
        if giro.rem_euclid(180) == 90 {
            std::mem::swap(&mut f.ancho, &mut f.alto);
        }
    }
    Some(f)
}

pub async fn miniatura_de_video(ruta: &Path) -> Option<Vec<u8>> {
    corre(
        "ffmpeg",
        &["-v", "error", "-nostdin", SEGURO[0], SEGURO[1], "-i"],
        Some(ruta),
        &["-frames:v", "1", "-vf", "scale=96:96:force_original_aspect_ratio=decrease", "-q:v", "7", "-f", "mjpeg", "pipe:1"],
        15,
    )
    .await
}

/// WhatsApp no manda GIF: los manda como video corto sin sonido.
pub async fn gif_a_video(ruta: &Path, destino: &Path) -> bool {
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "error", "-nostdin", "-y", SEGURO[0], SEGURO[1], "-i"])
        .arg(ruta)
        .args(["-t", "30", "-an", "-vf", "scale=trunc(min(iw\\,640)/2)*2:-2", "-c:v", "libx264", "-preset", "veryfast", "-crf", "26", "-pix_fmt", "yuv420p", "-movflags", "+faststart"])
        .arg(destino)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    matches!(tokio::time::timeout(Duration::from_secs(90), c.status()).await, Ok(Ok(s)) if s.success()) && destino.is_file()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_video_de_celular_va_derecho() {
        let j = br#"{"streams":[{"codec_type":"audio"},{"codec_type":"video","width":1920,"height":1080,"side_data_list":[{"rotation":-90}]}],"format":{"duration":"12.6"}}"#;
        assert_eq!(lee_ficha(j), Some(Ficha { ancho: 1080, alto: 1920, segundos: 13 }));
        assert!(lee_ficha(b"nada").is_none());
    }
}
