//! El recorrido de bienvenida: IDK señala las partes de la ventana de verdad.
//! Sale una vez, y desde el menú cuando se quiera.

use super::*;
use crate::atajos::Cosa;

const ANCHO: f32 = 430.0;
/// Lo que asoma IDK por encima de la tarjeta.
const ASOMA: f32 = 150.0;

/// Dónde quedaron en este cuadro las partes que se señalan.
#[derive(Default)]
pub(super) struct Partes {
    pub(super) lista: Option<Rect>,
    pub(super) buscar: Option<Rect>,
    pub(super) menu: Option<Rect>,
    pub(super) chat: Option<Rect>,
}

struct Paso {
    titulo: &'static str,
    texto: String,
    /// Las teclas que ayudan ahí, con las que la persona tenga puestas.
    teclas: &'static [(Cosa, &'static str)],
    donde: Option<Rect>,
}
pub(super) const PASOS: usize = 9;
/// El paso en el que se elige el tema ahí mismo.
pub(super) const TEMA: usize = 5;

impl Ventana {
    fn paso(&self, i: usize) -> Paso {
        let p = &self.partes;
        let (titulo, texto, teclas, donde): (_, String, &'static [_], _) = match i {
            0 => (
                "Hola, soy IDK",
                if self.sincronizando.is_some() { "Mientras llegan tus conversaciones, te enseño lo básico. Es un minuto." } else { "Te enseño lo básico. Es un minuto, y si no quieres, te lo saltas." }.into(),
                &[],
                None,
            ),
            1 => (
                "Tus chats",
                "Están todos aquí, con sus filtros arriba. Con clic derecho en uno lo fijas, lo silencias, lo archivas o le cambias el fondo.".into(),
                &[(Cosa::SiguienteChat, "chat siguiente"), (Cosa::SinLeer, "el que no has leído")],
                p.lista,
            ),
            2 => ("Busca lo que sea", "Personas, grupos o algo que se dijo. Para escribirle a alguien que no tienes guardado, pon su número.".into(), &[(Cosa::BuscarChats, "buscar")], p.buscar),
            3 => (
                "Aquí se habla",
                "Escribe abajo y Enter lo envía. Los archivos se arrastran hasta aquí. Con clic derecho en un mensaje respondes, reaccionas, reenvías y lo demás.".into(),
                &[(Cosa::Adjuntar, "adjuntar"), (Cosa::Emojis, "emojis")],
                p.chat,
            ),
            4 => (
                "Escribe un punto",
                "Si empiezas con un punto salen los comandos: «.s» hace un sticker, «.brat» hace uno con tu texto y «.pfp» enseña una foto de perfil en grande.".into(),
                &[],
                p.chat,
            ),
            TEMA => ("Hazlo tuyo", "Empieza por el tema. En este menú, «Personalizar» tiene además la letra, la música y el personaje: hasta me puedes cambiar a mí.".into(), &[(Cosa::Aspecto, "personalizar")], p.menu),
            6 => (
                "Ponle un fondo",
                "En «Personalizar», entra en «Fondos». Elige una imagen, un GIF o un video de tu equipo, o búscalo en internet. Con «Opacidad» decides cuánto se ve, y puede ser para todos los chats o solo para uno.".into(),
                &[(Cosa::Aspecto, "personalizar")],
                p.menu,
            ),
            7 => ("El ratón es opcional", "Todo se puede hacer con el teclado. Con estas dos llegas a lo demás.".into(), &[(Cosa::Comandos, "hacer cualquier cosa"), (Cosa::Ayuda, "ver las teclas y cambiarlas")], None),
            _ => (
                "Eso es todo",
                if crate::fondo::SE_PUEDE && self.aj.segundo_plano {
                    "Al cerrar la ventana sigo recibiendo mensajes, para avisarte. Este menú tiene lo demás, también «Salir» y este tutorial."
                } else {
                    "Este menú tiene lo demás, también este tutorial."
                }
                .into(),
                &[(Cosa::Salir, "cerrar del todo")],
                p.menu,
            ),
        };
        Paso { titulo, texto, teclas, donde }
    }

    /// La primera vez que se ve la lista, si nada más pide atención.
    pub(super) fn quiza_tutorial(&mut self) {
        if self.ensena && !self.tapado() {
            self.ensena = false;
            self.tutorial = Some(0);
        }
    }

    fn acaba_tutorial(&mut self) {
        (self.tutorial, self.ensena) = (None, false);
        if !self.aj.tutorial {
            self.aj.tutorial = true;
            self.guarda_ajustes();
        }
    }

    pub(super) fn pinta_tutorial(&mut self, ctx: &egui::Context, r: Rect) {
        let Some(i) = self.tutorial else { return };
        let pal = self.pal();
        let paso = self.paso(i);
        let id = egui::Id::unique("tutorial");
        // Las flechas también pasan. Enter y Espacio son del botón con el foco.
        let (mut va, mut acaba) = (0i32, false);
        let sin_foco = ctx.memory(|m| m.focused().is_none());
        ctx.input_mut(|e| {
            // Un clic en otra parte le quita el foco al botón.
            va += i32::from(sin_foco && e.consume_key(Modifiers::NONE, Key::Enter));
            va += i32::from(e.consume_key(Modifiers::NONE, Key::ArrowRight));
            va -= i32::from(e.consume_key(Modifiers::NONE, Key::ArrowLeft));
        });

        let hueco = paso.donde.map(|d| d.intersect(r.shrink(3.0))).filter(|d| d.is_positive());
        let ancho = ANCHO.min(r.width() - 24.0);
        // El alto se sabe después de dibujarla: se recuerda el de cada paso.
        let clave = id.with((i, ancho as u32));
        let sabido: Option<f32> = ctx.data(|d| d.get_temp(clave));
        let alto = sabido.unwrap_or(220.0);
        let con_el = pon(r.shrink(12.0), hueco, vec2(ancho, alto + ASOMA));
        // Si no cabe, o si taparía lo que señala, va la tarjeta sola.
        let tapa = hueco.is_some_and(|h| h.intersects(con_el) && !h.contains_rect(con_el));
        let con_idk = r.height() > alto + ASOMA + 24.0 && !tapa;
        let encima = if con_idk { ASOMA } else { 0.0 };
        let caja = if con_idk { con_el } else { pon(r.shrink(12.0), hueco, vec2(ancho, alto)) };
        let caja = caja.with_min_y(caja.top() + encima);

        // Oscurece todo: se desvanece, pero no se corre.
        crate::suave::va(ctx, id);
        // Sin este orden, Tab se iría a lo que hay debajo.
        let area = egui::Area::new(id).kind(egui::UiKind::Modal).sense(Sense::hover()).order(egui::Order::Foreground).fixed_pos(r.min);
        let m = egui::Modal::new(id).area(area).backdrop_color(Color32::TRANSPARENT).frame(egui::Frame::NONE).show(ctx, |ui| {
            let p = ui.painter().with_clip_rect(r);
            oscurece(&p, r, hueco, pal);
            if con_idk {
                // De medio cuerpo, como si estuviera detrás de la tarjeta.
                let w = 178.0;
                let ve = ASOMA / (w * 678.0 / 560.0);
                let f = Rect::from_min_size(pos2(caja.left() + 14.0, caja.top() - ASOMA + 1.0), vec2(w, ASOMA));
                p.image(self.idk.id(), f, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, ve)), Color32::WHITE);
            }
            let mut u = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(caja.min, vec2(ancho, r.bottom() - caja.top()))));
            u.set_clip_rect(r);
            let hecha = egui::Frame::new().fill(pal.panel).stroke(Stroke::new(2.0, pal.texto)).corner_radius(6).inner_margin(20).show(&mut u, |ui| {
                ui.set_width(ancho - 44.0);
                ui.label(egui::RichText::new(paso.titulo).font(tema::titulo(25.0)));
                ui.add_space(4.0);
                ui.label(egui::RichText::new(&paso.texto).font(tema::normal(14.5)));
                if i == TEMA {
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        let propio = self.aj.aspecto.propio.is_some().then_some((Modo::Propio, "Mi tema"));
                        for (m, t) in [(Modo::Tinta, "Tinta"), (Modo::Papel, "Papel")].into_iter().chain(propio) {
                            if ui.selectable_label(self.aj.modo == m, t).clicked() {
                                self.cambia_modo(ui.ctx(), m);
                            }
                        }
                    });
                }
                let teclas: Vec<_> = paso.teclas.iter().filter_map(|(c, t)| Some((self.aj.atajos.de_cosa(*c).first()?.visto(), *t))).collect();
                if !teclas.is_empty() {
                    ui.add_space(10.0);
                    for (k, t) in teclas {
                        ui.horizontal(|ui| {
                            egui::Frame::new().stroke(Stroke::new(1.2, pal.texto)).corner_radius(4).inner_margin(egui::Margin::symmetric(7, 2)).show(ui, |ui| ui.label(egui::RichText::new(k).font(tema::fuerte(12.5))));
                            ui.label(egui::RichText::new(t).color(pal.tenue));
                        });
                    }
                }
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let ultimo = i + 1 == PASOS;
                    if !ultimo && ui.button("Saltar").clicked() {
                        acaba = true;
                    }
                    // Por dónde va.
                    let (g, _) = ui.allocate_exact_size(vec2(PASOS as f32 * 10.0, 31.0), Sense::hover());
                    for k in 0..PASOS {
                        let c = pos2(g.left() + 5.0 + k as f32 * 10.0, g.center().y);
                        if k == i { ui.painter().circle_filled(c, 4.0, pal.texto) } else { ui.painter().circle_stroke(c, 3.0, Stroke::new(1.2, pal.tenue)) };
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let b = ui.button(if ultimo { "Listo" } else if i == 0 { "Empezar" } else { "Siguiente" });
                        if b.clicked() {
                            va = 1;
                        }
                        // Al cambiar de paso, Enter sigue adelante.
                        if self.tutorial_foco != Some(i) {
                            self.tutorial_foco = Some(i);
                            b.request_focus();
                        }
                        if i > 0 && ui.button("Atrás").clicked() {
                            va = -1;
                        }
                    });
                });
            });
            let h = hecha.response.rect.height();
            if sabido.is_none_or(|s| (s - h).abs() > 0.5) {
                ui.ctx().data_mut(|d| d.insert_temp(clave, h));
                ui.ctx().request_discard("el alto de la tarjeta");
            }
        });
        // Un clic fuera no lo cierra: sería fácil perderlo sin querer.
        let esc = m.should_close() && !m.backdrop_response.clicked();
        if acaba || esc || (va > 0 && i + 1 == PASOS) {
            self.acaba_tutorial();
        } else if va != 0 {
            self.tutorial = Some(i.saturating_add_signed(va.signum() as isize).min(PASOS - 1));
            ctx.request_repaint();
        }
    }
}

/// Dónde va algo de ese tamaño: al lado de lo que señala, si cabe; si no,
/// debajo o encima; y si tampoco, en el centro.
fn pon(r: Rect, hueco: Option<Rect>, tam: egui::Vec2) -> Rect {
    const AIRE: f32 = 18.0;
    let centro = hueco.filter(|h| h.width() > tam.x + 40.0 && h.height() > tam.y + 40.0).map_or(r.center(), |h| h.center());
    let min = match hueco {
        Some(h) if h.right() + AIRE + tam.x <= r.right() => pos2(h.right() + AIRE, h.center().y - tam.y / 2.0),
        Some(h) if h.bottom() + AIRE + tam.y <= r.bottom() => pos2(h.center().x - tam.x / 2.0, h.bottom() + AIRE),
        _ => centro - tam / 2.0,
    };
    let tope = (r.max - tam).max(r.min);
    Rect::from_min_size(min.clamp(r.min, tope), tam)
}

/// Todo menos el hueco.
fn oscurece(p: &egui::Painter, r: Rect, hueco: Option<Rect>, pal: Paleta) {
    let velo = pal.fondo.gamma_multiply(0.80);
    let Some(h) = hueco else {
        p.rect_filled(r, 0, velo);
        return;
    };
    for x in [
        Rect::from_min_max(r.min, pos2(r.right(), h.top())),
        Rect::from_min_max(pos2(r.left(), h.bottom()), r.max),
        Rect::from_min_max(pos2(r.left(), h.top()), pos2(h.left(), h.bottom())),
        Rect::from_min_max(pos2(h.right(), h.top()), pos2(r.right(), h.bottom())),
    ] {
        p.rect_filled(x, 0, velo);
    }
    p.rect_stroke(h, 4, Stroke::new(2.5, pal.texto), StrokeKind::Outside);
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_tarjeta_siempre_cabe() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0));
        let t = vec2(400.0, 300.0);
        let lista = Rect::from_min_size(r.min, vec2(336.0, 700.0));
        assert!(pon(r, Some(lista), t).left() > lista.right());
        for h in [None, Some(lista), Some(r), Some(Rect::from_min_size(pos2(290.0, 15.0), vec2(32.0, 32.0))), Some(Rect::from_min_max(pos2(336.0, 0.0), r.max))] {
            assert!(r.contains_rect(pon(r, h, t)), "{h:?}");
        }
        // En una ventana chiquita, al menos empieza dentro.
        assert_eq!(pon(Rect::from_min_size(r.min, vec2(300.0, 200.0)), None, t).min, r.min);
    }
}
