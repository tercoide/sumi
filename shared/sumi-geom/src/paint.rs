//! Finishes on a mesh's faces (`Coats.CanPaint`, `DoPaint`): a MESH keeps each face's finish name in `"face_finishes"`
//! (one per face; the key is left out when no face has one).

use serde_json::{json, Value};
use sumi_file::Entity;

/// Whether faces of the entity can have a finish: a MESH with faces (`Coats.CanPaint`).
pub fn can_paint(e: &Entity) -> bool {
    e.entity == "MESH" && e.extra.get("faces").and_then(Value::as_array).is_some_and(|f| !f.is_empty())
}

/// How many faces it has.
pub fn face_count(e: &Entity) -> usize {
    e.extra.get("faces").and_then(Value::as_array).map_or(0, Vec::len)
}

/// Each face's finish ("" = none).
pub fn finishes_of(e: &Entity) -> Vec<String> {
    (0..face_count(e)).map(|k| e.extra.get("face_finishes").and_then(|a| a.get(k)).and_then(Value::as_str).unwrap_or("").to_string()).collect()
}

/// The entity with faces `which` given `finish` ("" takes it away); None if nothing changes.
pub fn painted(e: &Entity, which: &[usize], finish: &str) -> Option<Entity> {
    let mut names = finishes_of(e);
    for &k in which {
        if let Some(n) = names.get_mut(k) {
            *n = finish.to_string();
        }
    }
    let mut x = e.clone();
    if names.iter().any(|s| !s.is_empty()) {
        x.extra.insert("face_finishes".into(), json!(names));
    } else {
        x.extra.shift_remove("face_finishes");
    }
    (x != *e).then_some(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesh() -> Entity {
        serde_json::from_value(json!({"entity": "MESH", "id": "1", "faces": [[0,0,0,1,0,0,0,1,0], [0,0,0,0,1,0,0,0,1]]})).unwrap()
    }

    #[test]
    fn faces_take_a_finish_and_lose_it() {
        let e = mesh();
        assert!(can_paint(&e));
        let p = painted(&e, &[1], "Painted").unwrap();
        assert_eq!(p.extra["face_finishes"], json!(["", "Painted"]));
        // the same again changes nothing; taking it away leaves no key
        assert!(painted(&p, &[1], "Painted").is_none());
        let q = painted(&p, &[1], "").unwrap();
        assert!(q.extra.get("face_finishes").is_none());
        let line: Entity = serde_json::from_value(json!({"entity": "LINE", "id": "2", "pts": [0,0,0,1,1,1]})).unwrap();
        assert!(!can_paint(&line));
    }
}
