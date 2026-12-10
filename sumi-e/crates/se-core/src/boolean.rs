//! UNION, SUBTRACT, INTERSECT of closed solids (`Cmd.DoBoolean`, engine in `sumi_geom::meshbool`).

use serde_json::{json, Value};
use sumi_cad::{Change, History};
use sumi_file::Entity;
use sumi_geom::meshbool::{combine, Op, Solid};

use crate::Design;

/// What a boolean did: entities modified and deleted (indices before the deletion).
#[derive(Debug, Default, PartialEq)]
pub struct Done {
    pub modified: Vec<usize>,
    pub deleted: Vec<usize>,
}

pub(crate) fn solid_of(e: &Entity) -> Solid {
    let (faces, looks) = sumi_geom::imprint::mesh_of(e);
    Solid { faces, looks }
}

pub(crate) fn texture_of(e: &Entity) -> String {
    e.extra.get("texture").and_then(Value::as_str).unwrap_or("").to_string()
}

pub(crate) fn with_solid(e: &Entity, s: &Solid) -> Entity {
    let mut x = e.clone();
    x.extra.insert("faces".into(), json!(s.faces.iter().map(|f| f.iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()).collect::<Vec<_>>()));
    for (k, pick) in [("face_finishes", 0), ("face_textures", 1)] {
        let names: Vec<&str> = s.looks.iter().map(|l| if pick == 0 { l.0.as_str() } else { l.1.as_str() }).collect();
        if names.iter().any(|n| !n.is_empty()) {
            x.extra.insert(k.into(), json!(names));
        } else {
            x.extra.shift_remove(k);
        }
    }
    x
}

impl Design {
    /// Each of `bodies` combined with every one of `tools` (union/intersect: the first body with the rest as tools;
    /// subtract: each body loses each tool). The tools are deleted unless `keep`. Done on copies first: if anything
    /// fails nothing changes. One Undo step.
    pub fn boolean(&mut self, hist: &mut History, bodies: &[usize], tools: &[usize], op: Op, keep: bool) -> Result<Done, String> {
        let mi = self.model_index().ok_or("No model")?;
        if bodies.is_empty() || tools.is_empty() {
            return Err(if op == Op::Subtract { "SUBTRACT needs a solid in ids and another in tools".into() } else { "It needs two solids or more".into() });
        }
        let ents = &self.project.models[mi].entities;
        let get = |i: usize| ents.get(i).ok_or_else(|| format!("No entity {i}"));
        let mut results = Vec::new();
        for &b in bodies {
            let eb = get(b)?;
            let mut solid = solid_of(eb);
            for &t in tools {
                let et = get(t)?;
                solid = combine(&solid, &texture_of(eb), &solid_of(et), &texture_of(et), op)?;
            }
            results.push((b, with_solid(eb, &solid)));
        }
        let mut step = Vec::new();
        let mut done = Done::default();
        for (b, n) in results {
            step.push(Change::Set { at: b, old: Box::new(self.project.models[mi].entities[b].clone()), new: Box::new(n.clone()) });
            self.project.models[mi].entities[b] = n;
            done.modified.push(b);
        }
        if !keep {
            let mut del: Vec<usize> = tools.to_vec();
            del.sort_unstable();
            del.dedup();
            for &i in del.iter().rev() {
                let e = self.project.models[mi].entities.remove(i);
                step.push(Change::Remove { at: i, e: Box::new(e) });
            }
            done.deleted = del;
        }
        hist.push(step);
        self.dirty = true;
        self.rebuild = true;
        Ok(done)
    }
}

/// Splits a selection for the operation: subtract takes the last `tools` count as tools; union/intersect take the
/// first as the body and the rest as tools.
pub fn split(which: &[usize], op: Op, tools: &[usize]) -> (Vec<usize>, Vec<usize>) {
    if op == Op::Subtract {
        (which.iter().copied().filter(|i| !tools.contains(i)).collect(), tools.to_vec())
    } else {
        (which.iter().copied().take(1).collect(), which.iter().copied().skip(1).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sumi_geom::meshbool::volume;

    fn cube(lo: f64, hi: f64) -> Entity {
        let p = |x: bool, y: bool, z: bool| [if x { hi } else { lo }, if y { hi } else { lo }, if z { hi } else { lo }];
        let f = |q: [[f64; 3]; 4]| q.iter().flatten().copied().collect::<Vec<_>>();
        let faces = vec![
            f([p(false, false, false), p(false, true, false), p(true, true, false), p(true, false, false)]),
            f([p(false, false, true), p(true, false, true), p(true, true, true), p(false, true, true)]),
            f([p(false, false, false), p(true, false, false), p(true, false, true), p(false, false, true)]),
            f([p(false, true, false), p(false, true, true), p(true, true, true), p(true, true, false)]),
            f([p(false, false, false), p(false, false, true), p(false, true, true), p(false, true, false)]),
            f([p(true, false, false), p(true, true, false), p(true, true, true), p(true, false, true)]),
        ];
        serde_json::from_value(json!({"entity": "MESH", "id": "x", "faces": faces})).unwrap()
    }

    #[test]
    fn subtract_deletes_the_tool_and_undo_brings_it_back() {
        let text = json!({"format": "sumi-e", "version": 30, "Models": [{"name": "Model", "entities": [{"entity": "LINE", "id": "L", "layer": "0", "pts": [0,0,0, 1,1,1]}]}]});
        let mut d = Design::load_bytes(text.to_string().as_bytes(), &sumi_file::library::defaults()).unwrap();
        let mi = d.model_index().unwrap();
        d.project.models[mi].entities = vec![cube(0.0, 2.0), cube(1.0, 3.0)];
        let mut h = History::default();
        let r = d.boolean(&mut h, &[0], &[1], Op::Subtract, false).unwrap();
        assert_eq!(r, Done { modified: vec![0], deleted: vec![1] });
        assert_eq!(d.entities().len(), 1);
        assert!((volume(&solid_of(&d.entities()[0])) - 7.0).abs() < 1e-6);
        assert!(h.undo(&mut d));
        assert_eq!(d.entities().len(), 2);
        assert!((volume(&solid_of(&d.entities()[0])) - 8.0).abs() < 1e-6);
    }
}
