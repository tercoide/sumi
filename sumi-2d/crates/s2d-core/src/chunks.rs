//! El dibujo de una hoja guardado en pequeños chunks de entidades, para que los dibujos grandes sigan siendo ágiles:
//! - una edición reconstruye sólo los chunks de las entidades que tocó (sus formas y sus puntos de snap), no todo el
//!   dibujo;
//! - la pantalla sube sólo los chunks cuya versión cambió (cada chunk con sus propios buffers de vértices);
//! - un chunk lejos de la vista, del ratón o de una ventana de selección se salta entero (por su caja).
//!
//! Un chunk toma entidades en el orden del bloque hasta tener `CHUNK_VERTICES` vértices o `CHUNK_ENTITIES`
//! entidades, así se conserva el orden de dibujo. Una entidad se queda en su chunk para siempre (borrada, no dibuja
//! nada ahí; un deshacer la devuelve al mismo lugar); las nuevas van al último chunk, o a uno nuevo si está lleno.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};

use glam::DVec2;

use crate::geometry::{self, Shapes};
use crate::snap::{self, SnapPoint};
use crate::{Drawing, Handle};

/// Los vértices máximos que toma un chunk (una entidad más grande que esto tiene un chunk propio). Los chunks
/// pequeños hacen ágiles las ediciones y las vistas con zoom sin costo para la vista completa: en una Intel HD 4000
/// con un dibujo de 20 M de vértices (102 k entidades), 4096 / 64 dieron 1.7 ms para mover una entidad y 10 ms por
/// cuadro a 1/100 del dibujo, contra 10 ms y 54 ms con 65536 / 1024; más pequeños sólo retrasaban la primera subida.
pub const CHUNK_VERTICES: usize = 4_096;
/// Las entidades máximas que toma un chunk
pub const CHUNK_ENTITIES: usize = 64;

/// Las versiones son únicas entre todos los chunks que se hayan armado: un chunk armado de nuevo nunca parece uno ya
/// subido
static VERSIONS: AtomicU64 = AtomicU64::new(1);

fn next_version() -> u64 {
    VERSIONS.fetch_add(1, Ordering::Relaxed)
}

/// Los vértices que ocupan unas formas en la pantalla
// dos vértices por segmento de línea, tres por triángulo, uno por punto y seis por imagen
pub fn vertices(s: &Shapes) -> usize {
    s.strokes.iter().map(|st| st.points.len().saturating_sub(1) * 2).sum::<usize>()
        + s.fills.iter().map(|f| f.triangles.len() * 3).sum::<usize>()
        + s.dots.len()
        + s.pictures.len() * 6
}

// Un chunk: sus entidades, lo que dibujan y los puntos de snap que ofrecen.
#[derive(Debug, Clone)]
pub struct Chunk {
    /// Sus entidades, en el orden del bloque (algunas pueden ya no estar en el dibujo)
    pub handles: Vec<Handle>,
    pub shapes: Shapes,
    /// Puntos de snap fijos (sólo para los chunks propios de la hoja, no los de un viewport con capas congeladas)
    pub snaps: Vec<SnapPoint>,
    /// La caja alrededor de todo punto dibujado (vacía: lo > hi)
    pub lo: DVec2,
    pub hi: DVec2,
    /// Sus extensiones para el zoom extensión: como `geometry::bounds`, sin los puntos absurdos
    pub extent: Option<(DVec2, DVec2)>,
    /// Cambia cada vez que se arma
    pub version: u64,
}

impl Chunk {
    fn empty() -> Chunk {
        Chunk { handles: Vec::new(), shapes: Shapes::default(), snaps: Vec::new(), lo: DVec2::INFINITY, hi: DVec2::NEG_INFINITY, extent: None, version: next_version() }
    }

    /// Si su caja toca la caja `lo`-`hi`
    pub fn touches(&self, lo: DVec2, hi: DVec2) -> bool {
        self.lo.x <= hi.x && self.hi.x >= lo.x && self.lo.y <= hi.y && self.hi.y >= lo.y
    }

    /// Si algo suyo puede estar a menos de `d` de `p`
    pub fn near(&self, p: DVec2, d: f64) -> bool {
        self.touches(p - DVec2::splat(d), p + DVec2::splat(d))
    }

    // un chunk se llena por entidades o por vértices, lo que ocurra primero
    fn full(&self) -> bool {
        self.handles.len() >= CHUNK_ENTITIES || vertices(&self.shapes) >= CHUNK_VERTICES
    }

    /// Su caja, extensiones y una versión nueva, a partir de sus formas
    fn finish(&mut self) {
        // todos los puntos dibujados (trazos, rellenos, puntos e imágenes), sin los que no son números
        let s = &self.shapes;
        let pts = s
            .strokes
            .iter()
            .flat_map(|st| st.points.iter())
            .chain(s.fills.iter().flat_map(|f| f.triangles.iter().flatten()))
            .chain(s.dots.iter().map(|d| &d.at))
            .chain(s.pictures.iter().flat_map(|p| p.corners.iter()))
            .filter(|p| p.is_finite());
        let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
        let mut extent: Option<(DVec2, DVec2)> = None;
        for p in pts {
            lo = lo.min(*p);
            hi = hi.max(*p);
            // los puntos absurdamente lejanos no cuentan para la extensión
            if p.abs().max_element() < 1e9 {
                extent = Some(extent.map_or((*p, *p), |(a, b)| (a.min(*p), b.max(*p))));
            }
        }
        (self.lo, self.hi, self.extent) = (lo, hi, extent);
        self.version = next_version();
    }
}

/// Un bloque (el de una hoja) en chunks, opcionalmente sin algunas capas (las congeladas de un viewport)
#[derive(Debug, Clone, Default)]
pub struct Chunked {
    pub chunks: Vec<Chunk>,
    /// El chunk de cada entidad
    of: HashMap<Handle, usize>,
    block: String,
    hidden: Vec<String>,
}

impl Chunked {
    /// Las entidades del bloque en chunks
    pub fn build(drw: &Drawing, block: &str, hidden: &[String]) -> Chunked {
        let mut out = Chunked { block: block.to_string(), hidden: hidden.to_vec(), ..Default::default() };
        let Some(b) = drw.blocks.get(block) else { return out };
        let mut cur = Chunk::empty();
        // se recorren las entidades en orden; al llenarse un chunk se cierra y se empieza otro
        for e in b.entities.values() {
            if cur.full() {
                cur.finish();
                out.chunks.push(std::mem::replace(&mut cur, Chunk::empty()));
            }
            geometry::entity_shapes_hiding(drw, e, hidden, &mut cur.shapes);
            // los puntos de snap sólo con todas las capas visibles
            if hidden.is_empty() {
                snap::entity_points(drw, e, &mut cur.snaps);
            }
            cur.handles.push(e.handle);
            out.of.insert(e.handle, out.chunks.len());
        }
        if !cur.handles.is_empty() {
            cur.finish();
            out.chunks.push(cur);
        }
        out
    }

    /// Estas entidades cambiaron (agregadas, quitadas o alteradas): sus chunks se arman de nuevo.
    pub fn update(&mut self, drw: &Drawing, changed: &[Handle]) {
        let mut dirty = BTreeSet::new();
        for h in changed {
            // la entidad ya tiene chunk: se marca para rehacerlo
            if let Some(&i) = self.of.get(h) {
                dirty.insert(i);
                continue;
            }
            // nueva: al final, como está en el bloque
            if self.chunks.last().is_none_or(|c| c.full()) {
                self.chunks.push(Chunk::empty());
            }
            let i = self.chunks.len() - 1;
            self.chunks[i].handles.push(*h);
            self.of.insert(*h, i);
            dirty.insert(i);
        }
        // cada chunk afectado se rehace una sola vez
        for i in dirty {
            self.rebuild(drw, i);
        }
    }

    // Rehace un chunk: ordena sus entidades como están en el bloque, y vuelve a sacar formas y puntos de snap.
    fn rebuild(&mut self, drw: &Drawing, i: usize) {
        let block = drw.blocks.get(&self.block);
        let c = &mut self.chunks[i];
        c.handles.sort_by_key(|h| block.and_then(|b| b.entities.get_index_of(h)).unwrap_or(usize::MAX));
        c.handles.dedup();
        c.shapes = Shapes::default();
        c.snaps.clear();
        if let Some(b) = block {
            for h in &c.handles {
                let Some(e) = b.entities.get(h) else { continue };
                geometry::entity_shapes_hiding(drw, e, &self.hidden, &mut c.shapes);
                if self.hidden.is_empty() {
                    snap::entity_points(drw, e, &mut c.snaps);
                }
            }
        }
        c.finish();
    }

    /// El chunk en que está una entidad
    pub fn chunk_of(&self, h: &Handle) -> Option<usize> {
        self.of.get(h).copied()
    }

    /// La caja alrededor de lo dibujado (como `geometry::bounds`)
    pub fn bounds(&self) -> Option<(DVec2, DVec2)> {
        self.chunks.iter().filter_map(|c| c.extent).reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
    }

    /// Todo en un solo `Shapes` (para bloques pequeños y pruebas)
    pub fn merged(&self) -> Shapes {
        let mut out = Shapes::default();
        for c in &self.chunks {
            out.strokes.extend(c.shapes.strokes.iter().cloned());
            out.fills.extend(c.shapes.fills.iter().cloned());
            out.dots.extend(c.shapes.dots.iter().cloned());
            out.pictures.extend(c.shapes.pictures.iter().cloned());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Entity, EntityKind, Line};
    use glam::DVec3;

    fn line(h: u64, x: f64) -> Entity {
        Entity {
            handle: Handle(h),
            layer: "0".into(),
            color: 256,
            line_width: -1,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind: EntityKind::Line(Line { start: DVec3::new(x, 0.0, 0.0), end: DVec3::new(x, 1.0, 0.0) }),
        }
    }

    fn drawing(n: u64) -> (Drawing, String) {
        let mut d = Drawing::blank();
        let block = d.sheets.iter().find(|s| s.is_model).unwrap().block.clone();
        let b = d.blocks.get_mut(&block).unwrap();
        for h in 1..=n {
            b.entities.insert(Handle(1000 + h), line(1000 + h, h as f64));
        }
        (d, block)
    }

    #[test]
    fn chunks_hold_the_block_in_order_and_match_the_whole() {
        let (d, block) = drawing(1000);
        let c = Chunked::build(&d, &block, &[]);
        assert_eq!(c.chunks.len(), 1000usize.div_ceil(CHUNK_ENTITIES));
        let whole = geometry::shapes(&d, &block);
        let merged = c.merged();
        assert_eq!(merged.strokes.len(), whole.strokes.len());
        assert!(merged.strokes.iter().zip(&whole.strokes).all(|(a, b)| a.owner == b.owner && a.points == b.points));
        assert_eq!(c.bounds(), geometry::bounds(&whole.strokes));
        assert_eq!(c.chunks[0].snaps.len(), CHUNK_ENTITIES * 3);
        // cajas: el primer chunk son las primeras líneas, x = 1, 2...
        assert!(c.chunks[0].near(DVec2::new(10.0, 0.5), 0.1) && !c.chunks[0].near(DVec2::new(900.0, 0.5), 0.1));
    }

    #[test]
    fn an_edit_rebuilds_only_its_chunk() {
        let (mut d, block) = drawing(1000);
        let mut c = Chunked::build(&d, &block, &[]);
        let before: Vec<u64> = c.chunks.iter().map(|k| k.version).collect();
        // se mueve una línea de un chunk del medio
        let h = Handle(1000 + 300);
        d.blocks.get_mut(&block).unwrap().entities.insert(h, line(1300, 5000.0));
        c.update(&d, &[h]);
        let after: Vec<u64> = c.chunks.iter().map(|k| k.version).collect();
        let changed: Vec<usize> = (0..before.len()).filter(|&i| before[i] != after[i]).collect();
        let k = 299 / CHUNK_ENTITIES;
        assert_eq!(changed, vec![k]);
        assert_eq!(c.chunks[k].hi.x, 5000.0);
        // se borra: sigue en su chunk sin dibujar nada; el deshacer la devuelve ahí
        let e = d.blocks.get_mut(&block).unwrap().entities.shift_remove(&h).unwrap();
        c.update(&d, &[h]);
        assert!(c.chunks[k].shapes.strokes.iter().all(|s| s.owner != h));
        d.blocks.get_mut(&block).unwrap().entities.shift_insert(299, h, e);
        c.update(&d, &[h]);
        assert_eq!(c.chunk_of(&h), Some(k));
        assert!(c.chunks[k].shapes.strokes.iter().any(|s| s.owner == h));
        // una nueva va al último chunk
        let n = Handle(5000);
        d.blocks.get_mut(&block).unwrap().entities.insert(n, line(5000, -3.0));
        c.update(&d, &[n]);
        assert_eq!(c.chunk_of(&n), Some(c.chunks.len() - 1));
        assert_eq!(c.merged().strokes.len(), 1001);
    }
}
