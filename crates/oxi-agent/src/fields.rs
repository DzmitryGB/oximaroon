//! Reading a JSON object strictly: every field has to be understood, so a misspelt one is an
//! error instead of silently doing nothing.

use oxi_doc::ObjId;
use serde_json::{Map, Value};

pub(crate) struct Fields {
    map: Map<String, Value>,
    what: String,
}

impl Fields {
    pub fn new(value: Value, what: impl Into<String>) -> Result<Self, String> {
        let what = what.into();
        match value {
            Value::Object(map) => Ok(Self { map, what }),
            _ => Err(format!("{what} has to be a JSON object")),
        }
    }

    pub fn take(&mut self, key: &str) -> Option<Value> {
        self.map.remove(key)
    }

    pub fn has(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    fn typed<T>(
        &mut self,
        key: &str,
        kind: &str,
        read: impl FnOnce(Value) -> Option<T>,
    ) -> Result<Option<T>, String> {
        match self.take(key) {
            None => Ok(None),
            Some(v) => read(v)
                .map(Some)
                .ok_or_else(|| format!("\"{key}\" in {} has to be {kind}", self.what)),
        }
    }

    pub fn string(&mut self, key: &str) -> Result<Option<String>, String> {
        self.typed(key, "a string", |v| match v {
            Value::String(s) => Some(s),
            _ => None,
        })
    }

    pub fn number(&mut self, key: &str) -> Result<Option<f64>, String> {
        self.typed(key, "a number (up to ten million either way)", |v| {
            v.as_f64().filter(|x| x.is_finite() && x.abs() <= 1e7)
        })
    }

    /// A number above zero.
    pub fn size(&mut self, key: &str) -> Result<Option<f64>, String> {
        match self.number(key)? {
            Some(x) if x <= 0.0 => Err(format!("\"{key}\" in {} has to be above 0", self.what)),
            x => Ok(x),
        }
    }

    pub fn boolean(&mut self, key: &str) -> Result<Option<bool>, String> {
        self.typed(key, "true or false", |v| v.as_bool())
    }

    pub fn array(&mut self, key: &str) -> Result<Option<Vec<Value>>, String> {
        self.typed(key, "a list", |v| match v {
            Value::Array(a) => Some(a),
            _ => None,
        })
    }

    /// An object's id, where references made by earlier operations are not available.
    pub fn id(&mut self, key: &str) -> Result<Option<ObjId>, String> {
        self.typed(key, "an object id", |v| v.as_u64().map(ObjId))
    }

    pub fn ids(&mut self, key: &str) -> Result<Option<Vec<ObjId>>, String> {
        self.typed(key, "a list of object ids", |v| {
            v.as_array()?
                .iter()
                .map(|i| i.as_u64().map(ObjId))
                .collect()
        })
    }

    pub fn what(&self) -> &str {
        &self.what
    }

    /// Fail if anything was not taken.
    pub fn finish(self) -> Result<(), String> {
        match self.map.keys().next() {
            None => Ok(()),
            Some(key) => Err(format!("{} has an unknown field \"{key}\"", self.what)),
        }
    }
}
