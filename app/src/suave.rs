//! Cómo entran y salen las cosas: un gesto corto que dice de dónde vienen.
//! Solo se redibuja mientras algo se mueve; quieta, la ventana no gasta nada.

use eframe::egui::{self, Context, Frame, Id, LayerId, Order, Rect, Vec2, emath::TSTransform, epaint::ClippedShape, vec2};
use std::collections::HashMap;

/// Lo que tarda en entrar y en irse, en segundos.
const ENTRA: f64 = 0.18;
const SALE: f64 = 0.11;

#[derive(Clone, Default)]
struct Cosa {
    desde: f64,
    /// El último cuadro en que se dibujó.
    visto: u64,
    /// Cómo se veía entonces: es lo que se desvanece al cerrarse.
    dejo: Vec<ClippedShape>,
    se_va: Option<f64>,
}
type Cosas = HashMap<Id, Cosa>;

fn con<R>(ctx: &Context, f: impl FnOnce(&mut Cosas) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Cosas>(Id::unique("lo que se mueve"))))
}

/// Sale rápido y frena al llegar.
pub fn frena(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Cuánto ha entrado, de 0 a 1. Empieza la primera vez que se pregunta, o al
/// volver después de no verse. Hay que llamarla en cada cuadro en que se ve.
pub fn va(ctx: &Context, id: Id) -> f32 {
    let (ya, n) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let desde = con(ctx, |c| {
        let x = c.entry(id).or_insert_with(|| Cosa { desde: ya, visto: n, ..Default::default() });
        if x.visto + 1 < n || x.se_va.take().is_some() {
            x.desde = ya;
        }
        x.visto = n;
        x.desde
    });
    let t = ((ya - desde) / ENTRA) as f32;
    if t < 1.0 {
        ctx.request_repaint();
    }
    frena(t)
}

/// Una ventanita en el centro: sube un poco mientras aparece, y al cerrarse se
/// desvanece.
pub fn ventanita<T>(ctx: &Context, id: Id, margen: i8, dentro: impl FnOnce(&mut egui::Ui) -> T) -> egui::ModalResponse<T> {
    muestra(ctx, id, egui::Modal::new(id), margen, vec2(0.0, 14.0), 0.97, dentro)
}

/// Lo mismo para una que está pegada a un lado: entra desde `de`.
pub fn muestra<T>(ctx: &Context, id: Id, m: egui::Modal, margen: i8, de: Vec2, chica: f32, dentro: impl FnOnce(&mut egui::Ui) -> T) -> egui::ModalResponse<T> {
    let t = va(ctx, id);
    let marco = Frame::popup(&ctx.global_style()).inner_margin(margen);
    // Se mueve la ventanita y no lo que oscurece detrás, que va en la misma capa.
    let r = m.frame(Frame::NONE).show(ctx, |ui| {
        let capa = ui.layer_id();
        let a = ctx.graphics_mut(|g| g.entry(capa).next_idx());
        let x = marco.show(ui, dentro);
        if t < 1.0 {
            let tr = crece(x.response.rect, chica + (1.0 - chica) * t, de * (1.0 - t));
            ctx.graphics_mut(|g| {
                let g = g.entry(capa);
                let b = g.next_idx();
                g.transform_after_rounding_range(a, b, tr);
            });
        }
        x.inner
    });
    deja(ctx, r.response.layer_id, true);
    r
}

/// De tamaño `k` alrededor de su centro, y corrida.
fn crece(r: Rect, k: f32, corre: Vec2) -> TSTransform {
    TSTransform::new(r.center().to_vec2() * (1.0 - k) + corre, k)
}

/// Una capa entera, ya dibujada, que entra desde `de`.
pub fn asoma(ctx: &Context, capa: LayerId, de: Vec2) {
    let t = va(ctx, capa.id);
    if t < 1.0 {
        ctx.transform_layer_shapes_after_rounding(capa, TSTransform::from_translation(de * (1.0 - t)));
    }
}

/// Recuerda cómo se ve esa capa, para desvanecerla cuando se cierre. Con `si`
/// en falso lo olvida: hay cosas que al cerrarse no deben quedar ni un momento.
pub fn deja(ctx: &Context, capa: LayerId, si: bool) {
    let v = if si { ctx.graphics(|g| g.get(capa).map(|g| g.all_entries().cloned().collect())).unwrap_or_default() } else { vec![] };
    con(ctx, |c| {
        if let Some(x) = c.get_mut(&capa.id) {
            x.dejo = v;
        }
    });
}

/// Al terminar el cuadro: los menús bajan un poco al abrirse y lo que se cerró
/// se desvanece.
pub fn termina(ctx: &Context) {
    let n = ctx.cumulative_frame_nr();
    let capas: Vec<LayerId> = ctx.memory(|m| m.areas().visible_layer_ids().into_iter().filter(|l| l.order == Order::Foreground).collect());
    for l in capas {
        // Lo que ya se movió por su cuenta tiene su propio gesto.
        let suyo = con(ctx, |c| c.get(&l.id).is_some_and(|x| x.visto == n));
        if !suyo && ctx.graphics(|g| g.get(l).is_some_and(|g| !g.is_empty())) {
            asoma(ctx, l, vec2(0.0, -7.0));
        }
    }
    let ya = ctx.input(|i| i.time);
    let mut quedan = vec![];
    con(ctx, |c| {
        c.retain(|id, x| {
            if x.visto == n {
                return true;
            }
            let t = ((ya - *x.se_va.get_or_insert(ya)) / SALE) as f32;
            if x.dejo.is_empty() || t >= 1.0 {
                return false;
            }
            quedan.push((*id, 1.0 - t, x.dejo.clone()));
            true
        });
    });
    for (id, queda, v) in quedan {
        let mut p = ctx.layer_painter(LayerId::new(Order::Foreground, id.with("se va")));
        p.set_opacity(queda * queda);
        for s in v {
            p.set_clip_rect(s.clip_rect);
            p.add(s.shape);
        }
        ctx.request_repaint();
    }
}

/// Al bloquear: nada de lo que se veía puede seguir ahí.
pub fn olvida(ctx: &Context) {
    con(ctx, Cosas::clear);
}

#[cfg(test)]
pub fn cuantas_se_van(ctx: &Context) -> usize {
    con(ctx, |c| c.values().filter(|x| x.se_va.is_some()).count())
}
