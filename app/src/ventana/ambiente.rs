//! Lo que acompaña: la bienvenida con su personaje, los fondos que se mueven
//! y la música.

use super::*;
use super::gusto::Seccion;
use crate::aspecto::{Franja, Personaje, Tapiz, se_mueve};
use crate::imagenes::Fuente;
use crate::sonido::Musica;
use std::path::Path;

/// Lo que ocupa el panel de personalizar a la derecha.
const ANCHO_PANEL: f32 = 398.0;

/// Un GIF o un video de adorno. Se suelta cuando deja de dibujarse.
pub(super) struct Adorno {
    video: Video,
    lado: u32,
    usado: bool,
}

#[cfg(test)]
impl Adorno {
    pub(super) fn se_ve(&self) -> bool {
        self.video.tiene_cuadro()
    }
    pub(super) fn va(&self) -> Option<f64> {
        self.video.va()
    }
}

/// La música y lo que se le pidió la última vez.
#[derive(Default)]
pub(super) struct Sonando {
    ruta: PathBuf,
    musica: Option<Musica>,
}

impl Ventana {
    // ── Lo que se mueve ──────────────────────────────────────────────────
    /// Al empezar cada cuadro: termina los que ya nadie dibuja.
    pub(super) fn cuida_adornos(&mut self) {
        self.adornos.retain(|_, a| std::mem::take(&mut a.usado));
    }
    /// Una foto, un GIF o un video de la persona, y su tamaño. `None` mientras
    /// carga o si no se puede ver.
    fn adorno(&mut self, ctx: &egui::Context, ruta: &Path, lado: f32) -> Option<(egui::TextureId, egui::Vec2)> {
        if se_mueve(&ruta.to_string_lossy()) {
            let lado = [480u32, 720, 960].into_iter().find(|l| *l as f32 >= lado).unwrap_or(crate::sonido::LADO_ADORNO);
            let a = self.adornos.entry(ruta.to_owned()).or_insert_with(|| Adorno { video: Video::adorno(ctx, ruta.to_owned(), lado), lado, usado: true });
            a.usado = true;
            if lado > a.lado {
                // La ventana creció; el cuadro de antes se queda mientras tanto.
                a.lado = lado;
                a.video.cambia_lado(lado);
            }
            if a.video.error.is_none() {
                // En segundo plano se queda quieto: nadie lo está mirando.
                return if self.foco { a.video.cuadro() } else { a.video.quieto() };
            }
        }
        // Sin FFmpeg, de un GIF queda al menos su primer cuadro.
        self.imagenes.archivo(ruta, lado).map(|i| (i.cuadro(ctx), i.tam))
    }

    /// La imagen de una fila de la lista, si tiene y ya cargó.
    pub(super) fn franja(&mut self, ctx: &egui::Context, f: &Franja, ancho: f32) -> Option<(egui::TextureId, egui::Vec2)> {
        let r = self.foto_fondo(&f.foto)?;
        self.imagenes.pide(Fuente::Franja(r, f.alto), ancho * ctx.pixels_per_point(), || None).map(|i| (i.cuadro(ctx), i.tam))
    }

    // ── Fondos ───────────────────────────────────────────────────────────
    pub(super) fn pinta_tapiz(&mut self, ui: &Ui, r: Rect, fondo: &crate::aspecto::Fondo) {
        let pal = self.pal();
        let p = ui.painter().with_clip_rect(r);
        p.rect_filled(r, 0, pal.fondo);
        match fondo.tapiz {
            Tapiz::Puntos => tema::pinta_trama(&p, &self.trama, r, 16.0, pal.trama),
            Tapiz::Rayas => {
                let t = self.rayas.get_or_insert_with(|| tema::rayas(ui.ctx()));
                tema::pinta_trama(&p, t, r, 20.0, pal.trama);
            }
            Tapiz::Liso => {}
            Tapiz::Foto => {
                let lado = r.width().max(r.height()) * ui.ctx().pixels_per_point();
                if let Some(f) = self.foto_fondo(&fondo.foto)
                    && let Some((t, tam)) = self.adorno(ui.ctx(), &f, lado)
                {
                    burbuja::pinta_foto(&p, r, t, tam, 0, false);
                    // Un velo del color del fondo, para que los mensajes manden.
                    p.rect_filled(r, 0, pal.fondo.gamma_multiply(1.0 - f32::from(fondo.nota) / 100.0));
                }
            }
        }
    }

    // ── Bienvenida ───────────────────────────────────────────────────────
    pub(super) fn vacio(&mut self, ui: &mut Ui, r: Rect) {
        let pal = self.pal();
        let p = ui.painter().with_clip_rect(r);
        // El panel tapa la derecha: lo que se cambia va en lo que queda.
        let v = if self.gusto.is_some() && r.width() > ANCHO_PANEL + 320.0 { r.with_max_x(r.right() - ANCHO_PANEL) } else { r };
        let fondo = self.aj.aspecto.fondo();
        let foto = fondo.tapiz == Tapiz::Foto;
        if foto {
            self.pinta_tapiz(ui, r, &fondo);
        } else {
            p.rect_filled(r, 0, pal.fondo);
            rayos(&p, r, pos2(v.center().x, v.bottom() - v.height() * 0.30), pal);
        }
        if self.tutorial.is_some() {
            // IDK está ocupado enseñando: no puede estar en dos partes.
            return;
        }

        let hace = |t: &str, f: egui::FontId, c: Color32| {
            let mut j = egui::text::LayoutJob::simple(t.to_owned(), f, c, v.width() - 60.0);
            j.halign = egui::Align::Center;
            ui.fonts_mut(|f| f.layout_job(j))
        };
        let [titulo, frase] = self.aj.aspecto.dice();
        let (titulo, frase) = (hace(titulo, tema::titulo(34.0), pal.texto), hace(frase, tema::normal(14.5), pal.tenue));
        // Sin texto, el personaje se queda con su sitio.
        let habla = self.aj.aspecto.con_saludo;
        let alto = if habla { titulo.size().y.max(48.0) + frase.size().y } else { 0.0 };
        let aire = if habla { 28.0 } else { 0.0 };

        let k = f32::from(self.aj.aspecto.figura_tam) / 100.0;
        let entero = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let propio = (self.aj.aspecto.personaje == Personaje::Propio).then(|| self.foto_fondo(&self.aj.aspecto.figura)).flatten().filter(|f| f.is_file());
        let y = match (self.aj.aspecto.personaje, propio) {
            (Personaje::Nadie, _) => v.center().y - alto / 2.0,
            (_, Some(f)) => {
                // Centrado con el texto: un GIF suele ser un cuadro entero, y
                // pegado abajo parecería cortado.
                let cabe = vec2(v.width() - 60.0, v.height() - alto - 90.0).max(vec2(40.0, 40.0));
                let h = ((v.height() * 0.5).min(420.0) * k).min(cabe.y);
                let lado = h * 1.8 * ui.ctx().pixels_per_point();
                let i = self.adorno(ui.ctx(), &f, lado);
                let tam = i.map_or(vec2(h, h), |(_, t)| t * (h / t.y.max(1.0)).min(cabe.x / t.x.max(1.0)));
                let y = v.center().y - (alto + aire + tam.y) / 2.0;
                if let Some((t, _)) = i {
                    p.image(t, Rect::from_min_size(pos2(v.center().x - tam.x / 2.0, y + alto + aire), tam), entero, Color32::WHITE);
                }
                y
            }
            _ => {
                let h = ((v.height() * 0.62).min(520.0) * k).min(v.height() - alto - 50.0).min((v.width() - 24.0) * 678.0 / 560.0).max(40.0);
                let tam = vec2(h * 560.0 / 678.0, h);
                let caja = Rect::from_min_size(pos2((v.center().x - tam.x * 0.45).min(v.right() - tam.x - 8.0), v.bottom() - h), tam);
                p.image(self.idk.id(), caja, entero, Color32::WHITE);
                (caja.top() - alto - 29.0).max(v.top() + 26.0)
            }
        };
        if !habla {
            return;
        }
        if foto {
            // Sobre una foto cualquiera, el texto necesita su propio fondo.
            let w = titulo.size().x.max(frase.size().x);
            p.rect_filled(Rect::from_center_size(pos2(v.center().x, y + alto / 2.0), vec2(w + 44.0, alto + 22.0)), 8, pal.fondo.gamma_multiply(0.82));
        }
        let abajo = y + titulo.size().y.max(48.0);
        p.galley(pos2(v.center().x, y), titulo, pal.texto);
        p.galley(pos2(v.center().x, abajo), frase, pal.tenue);
    }

    // ── Música ───────────────────────────────────────────────────────────
    /// Si ahora toca que suene. Calla con cualquier otra cosa que se oiga, al
    /// grabar y con la ventana bloqueada.
    pub(super) fn toca_musica(&self) -> bool {
        let m = &self.aj.musica;
        let otra = self.audio.as_ref().is_some_and(|a| a.sonando()) || self.visor.as_ref().is_some_and(|v| v.se_oye()) || self.mirando.as_ref().is_some_and(|v| v.se_oye()) || self.grabacion.is_some();
        m.si && m.ruta.is_some() && (self.foco || !m.delante) && !otra && !self.cerrada()
    }
    pub(super) fn cuida_musica(&mut self, ctx: &egui::Context) {
        let Some(ruta) = self.aj.musica.ruta.clone().filter(|_| self.aj.musica.si) else {
            self.sonando = Sonando::default();
            return;
        };
        if self.sonando.ruta != ruta {
            self.sonando = Sonando { ruta: ruta.clone(), musica: None };
        }
        let toca = self.toca_musica();
        // Las pruebas no le ponen música a nadie.
        if toca && self.sonando.musica.is_none() && !cfg!(test) {
            self.sonando.musica = Some(Musica::nueva(ruta, self.aj.musica.volumen, ctx.clone()));
        }
        let Some(m) = &self.sonando.musica else { return };
        m.pon(self.aj.musica.volumen, !toca);
        if let Some(e) = m.fallo() {
            // Apagada, para no insistir ni avisar en cada cuadro.
            self.sonando = Sonando::default();
            self.aj.musica.si = false;
            self.guarda_ajustes();
            self.avisa(e);
        }
    }
    /// Lo que elige la persona en el diálogo.
    pub(super) fn pon_cancion(&mut self, r: PathBuf) {
        if r.to_str().is_none() {
            return self.avisa("Cámbiale el nombre a ese archivo: tiene caracteres que no se pueden guardar");
        }
        // Aunque sea la misma: pudo cambiar por dentro.
        self.sonando = Sonando::default();
        (self.aj.musica.ruta, self.aj.musica.si) = (Some(r), true);
        self.guarda_ajustes();
    }
    /// Desde un atajo, la paleta o el menú.
    pub(super) fn alterna_musica(&mut self) {
        if self.aj.musica.ruta.is_none() {
            return self.abre_gusto_en(Seccion::Musica, false);
        }
        self.aj.musica.si = !self.aj.musica.si;
        self.guarda_ajustes();
    }
}
