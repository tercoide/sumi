//! Gambas writes an empty string as `null` (a Null String) and leaves some texts out; both read as "".

use serde::{Deserialize, Deserializer};

pub fn nstr<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

pub fn nstrs<'de, D: Deserializer<'de>, T: From<Vec<String>>>(d: D) -> Result<T, D::Error> {
    Ok(Option::<Vec<Option<String>>>::deserialize(d)?
        .unwrap_or_default()
        .into_iter()
        .map(Option::unwrap_or_default)
        .collect::<Vec<_>>()
        .into())
}

/// A number list, as Gambas' `JsonFile.ToFloats`: null items are 0.
pub fn floats<'de, D: Deserializer<'de>, T: From<Vec<f64>>>(d: D) -> Result<T, D::Error> {
    Ok(Option::<Vec<Option<f64>>>::deserialize(d)?
        .unwrap_or_default()
        .into_iter()
        .map(|v| v.unwrap_or(0.0))
        .collect::<Vec<_>>()
        .into())
}

/// Integers stored by Gambas; a float there (never seen) is truncated as CInt would.
pub fn ints<'de, D: Deserializer<'de>, T: From<Vec<i64>>>(d: D) -> Result<T, D::Error> {
    Ok(Option::<Vec<Option<f64>>>::deserialize(d)?
        .unwrap_or_default()
        .into_iter()
        .map(|v| v.unwrap_or(0.0) as i64)
        .collect::<Vec<_>>()
        .into())
}

pub fn is_empty(s: &str) -> bool {
    s.is_empty()
}
