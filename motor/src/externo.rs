//! Lo que se le pide a FFmpeg: medidas, miniaturas y conversiones. Si no está
//! instalado, los archivos se envían igual, solo que sin esos detalles.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// En Windows, sin esto cada llamada abriría una ventana negra.
fn programa(nombre: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(nombre);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    c
}

/// Corre un programa con límite de tiempo y devuelve lo que escribió.
async fn corre(prog: &str, args: &[&str], ruta: Option<&Path>, despues: &[&str], tope: u64) -> Option<Vec<u8>> {
    let mut c = programa(prog);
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
pub(crate) const SEGURO: [&str; 2] = ["-protocol_whitelist", "file,pipe"];

/// Lo que se le pregunta a ffprobe para `lee_ficha`. El giro va con el nombre
/// largo: `stream_side_data` no existe en FFmpeg 4.4 y ahí fallaba todo.
pub(crate) const MEDIDAS: &str = "stream=codec_type,width,height:stream_side_data_list:format=duration";

#[derive(Default, Debug, PartialEq)]
pub struct Ficha {
    pub ancho: u32,
    pub alto: u32,
    pub segundos: u32,
}

pub async fn ficha(ruta: &Path) -> Option<Ficha> {
    let s = corre(
        "ffprobe",
        &["-v", "error", SEGURO[0], SEGURO[1], "-show_entries", MEDIDAS, "-of", "json", "-i"],
        Some(ruta),
        &[],
        10,
    )
    .await?;
    lee_ficha(&s)
}

pub(crate) fn lee_ficha(json: &[u8]) -> Option<Ficha> {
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

/// El primer cuadro, en JPEG. `lado`: lo más que mide.
pub async fn miniatura_de_video(ruta: &Path, lado: u32) -> Option<Vec<u8>> {
    let mide = format!("scale='min({lado},iw)':'min({lado},ih)':force_original_aspect_ratio=decrease");
    corre(
        "ffmpeg",
        &["-v", "error", "-nostdin", SEGURO[0], SEGURO[1], "-i"],
        Some(ruta),
        &["-frames:v", "1", "-vf", &mide, "-q:v", "7", "-f", "mjpeg", "pipe:1"],
        15,
    )
    .await
}

/// WhatsApp no manda GIF: los manda como video corto sin sonido.
pub async fn gif_a_video(ruta: &Path, destino: &Path) -> bool {
    let args = ["-t", "30", "-an", "-vf", "scale=trunc(min(iw\\,640)/2)*2:-2", "-c:v", "libx264", "-preset", "veryfast", "-crf", "26", "-pix_fmt", "yuv420p", "-movflags", "+faststart"];
    convierte(ruta, &args, destino, 90).await
}

async fn convierte(ruta: &Path, args: &[&str], destino: &Path, tope: u64) -> bool {
    let mut c = programa("ffmpeg");
    c.args(["-v", "error", "-nostdin", "-y", SEGURO[0], SEGURO[1], "-i"])
        .arg(ruta)
        .args(args)
        .arg(destino)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    matches!(tokio::time::timeout(Duration::from_secs(tope), c.status()).await, Ok(Ok(s)) if s.success()) && destino.is_file()
}

/// WhatsApp no convierte lo que recibe: si el teléfono no puede con el video,
/// dice que no es compatible. Pasa sobre todo con grabaciones de pantalla.
pub async fn video_dudoso(ruta: &Path) -> bool {
    let s = corre(
        "ffprobe",
        &["-v", "error", SEGURO[0], SEGURO[1], "-show_entries", "stream=codec_type,codec_name,pix_fmt,level,time_base:format=format_name", "-of", "json", "-i"],
        Some(ruta),
        &[],
        10,
    )
    .await;
    s.is_some_and(|s| es_dudoso(&s))
}

fn es_dudoso(json: &[u8]) -> bool {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(json) else { return false };
    let Some(pistas) = v["streams"].as_array() else { return false };
    let de = |t: &'static str| pistas.iter().filter(move |s| s["codec_type"] == t);
    let Some(video) = de("video").next() else { return false };
    video["codec_name"] != "h264"
        || !matches!(video["pix_fmt"].as_str(), Some("yuv420p" | "yuvj420p"))
        || video["level"].as_i64().unwrap_or(0) > 42
        // Tiempos en microsegundos: así escribe gpu-screen-recorder.
        || video["time_base"] == "1/1000000"
        || de("audio").count() > 1
        || de("audio").any(|a| a["codec_name"] != "aac")
        || !v["format"]["format_name"].as_str().unwrap_or("").contains("mp4")
}

/// H.264 y AAC de lo más común, hasta 1080p y a 30 cuadros parejos: lo abre
/// cualquier teléfono. Nunca agranda.
pub async fn video_compatible(ruta: &Path, destino: &Path) -> bool {
    let args = [
        "-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn", "-map_metadata", "-1",
        "-vf", "scale=w='min(iw,if(gt(iw,ih),1920,1080))':h='min(ih,if(gt(iw,ih),1080,1920))':force_original_aspect_ratio=decrease:force_divisible_by=2,setsar=1,fps=30",
        "-c:v", "libx264", "-preset", "veryfast", "-crf", "21", "-maxrate", "8M", "-bufsize", "16M",
        "-profile:v", "high", "-level:v", "4.0", "-pix_fmt", "yuv420p", "-video_track_timescale", "30000",
        "-c:a", "aac", "-b:a", "128k", "-ar", "48000", "-ac", "2", "-af", "aresample=async=1:first_pts=0",
        "-movflags", "+faststart",
    ];
    convierte(ruta, &args, destino, 420).await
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

    #[test]
    fn solo_se_convierte_lo_que_el_celular_no_abre() {
        let j = |codec: &str, pix: &str, nivel: u32, base: &str, audio: &str| {
            es_dudoso(format!(r#"{{"streams":[{{"codec_type":"video","codec_name":"{codec}","pix_fmt":"{pix}","level":{nivel},"time_base":"{base}"}},{{"codec_type":"audio","codec_name":"{audio}"}}],"format":{{"format_name":"mov,mp4,m4a"}}}}"#).as_bytes())
        };
        assert!(!j("h264", "yuv420p", 40, "1/90000", "aac"), "uno normal va tal cual");
        assert!(j("h264", "yuv420p", 50, "1/15360", "aac"));
        assert!(j("h264", "yuv420p", 42, "1/1000000", "aac"));
        assert!(j("h264", "yuv444p", 40, "1/15360", "aac"));
        assert!(j("hevc", "yuv420p", 40, "1/15360", "aac"));
        assert!(j("h264", "yuv420p", 40, "1/15360", "opus"));
        assert!(!es_dudoso(b"nada"));
    }

    /// Una grabación de pantalla de mentira: 1920x1200 a 60, en microsegundos.
    #[tokio::test]
    async fn una_grabacion_de_pantalla_queda_compatible() {
        let base = std::env::temp_dir().join(format!("idkchat-prueba-video-{}", std::process::id()));
        let (de, a) = (base.with_extension("de.mp4"), base.with_extension("a.mp4"));
        let hecho = std::process::Command::new("ffmpeg")
            .args(["-v", "quiet", "-nostdin", "-y", "-f", "lavfi", "-i", "testsrc2=s=1920x1200:r=60:d=1", "-f", "lavfi", "-i", "sine=d=1"])
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-level:v", "5.0", "-video_track_timescale", "1000000", "-c:a", "aac"])
            .arg(&de)
            .status()
            .is_ok_and(|s| s.success());
        if !hecho {
            return; // Sin ffmpeg no se convierte nada.
        }
        assert!(video_dudoso(&de).await);
        assert!(video_compatible(&de, &a).await);
        assert!(!video_dudoso(&a).await);
        assert_eq!(ficha(&a).await, Some(Ficha { ancho: 1728, alto: 1080, segundos: 1 }));
        let _ = (std::fs::remove_file(de), std::fs::remove_file(a));
    }
}
