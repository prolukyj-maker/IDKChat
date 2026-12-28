//! Elegir 256 colores para unos cuadros, y pasarlos a ellos.

use eframe::egui::{Color32, ColorImage};
use std::collections::HashMap;

type Color = [u8; 4];

/// Los colores que más se ven quedan exactos; los demás, al más parecido. El
/// último es el transparente.
pub struct Colores {
    colores: Vec<Color>,
    parecido: Option<color_quant::NeuQuant>,
    /// Los que ya se buscaron.
    vistos: HashMap<Color, u8>,
}
impl Colores {
    const NADA: u8 = 255;
    const EXACTOS: usize = 96;

    /// Los que mejor les van a esos cuadros. De cada uno mira parte de los puntos.
    pub fn de(v: &[ColorImage]) -> Colores {
        let mut cuantos: HashMap<Color, u32> = HashMap::new();
        for p in v.iter().flat_map(|i| i.pixels().iter().step_by(3)).filter(|p| p.a() > 0) {
            *cuantos.entry(p.to_array()).or_default() += 1;
        }
        let mut v: Vec<_> = cuantos.into_iter().collect();
        v.sort_unstable_by_key(|(c, n)| (std::cmp::Reverse(*n), *c));
        let mut colores: Vec<Color> = v.iter().take(Self::EXACTOS).map(|c| c.0).collect();
        let resto: Vec<u8> = v.iter().skip(Self::EXACTOS).flat_map(|c| c.0).collect();
        // Con pocos puntos no puede aprender; entonces caben todos.
        let quedan = usize::from(Self::NADA) - Self::EXACTOS;
        // Si son pocos, que los mire todos: si no, casi no aprende.
        let salta = if resto.len() / 4 < 20_000 { 1 } else { 3 };
        let parecido = (resto.len() / 4 > quedan).then(|| color_quant::NeuQuant::new(salta, quedan, &resto));
        match &parecido {
            Some(q) => colores.extend(q.color_map_rgba().as_chunks::<4>().0),
            None => colores.extend(resto.as_chunks::<4>().0),
        }
        let vistos = colores.iter().enumerate().rev().map(|(i, c)| (*c, i as u8)).collect();
        Colores { colores, parecido, vistos }
    }
    /// En qué lugar está el que le toca a ese.
    pub fn cual(&mut self, c: Color32) -> u8 {
        if c.a() == 0 {
            return Self::NADA;
        }
        let c = c.to_array();
        *self.vistos.entry(c).or_insert_with(|| match &self.parecido {
            Some(q) => (Self::EXACTOS + q.index_of(&c)) as u8,
            None => (0..self.colores.len()).min_by_key(|i| (0..4).map(|k| (i32::from(self.colores[*i][k]) - i32::from(c[k])).pow(2)).sum::<i32>()).unwrap_or(0) as u8,
        })
    }
    /// Siempre 256.
    pub fn termina(self) -> Vec<Color32> {
        let mut v: Vec<Color32> = self.colores.iter().map(|c| Color32::from_rgba_premultiplied(c[0].min(c[3]), c[1].min(c[3]), c[2].min(c[3]), c[3])).collect();
        v.resize(256, Color32::TRANSPARENT);
        v
    }
}
