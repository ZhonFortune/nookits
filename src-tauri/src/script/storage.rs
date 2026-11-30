use std::{collections::BTreeMap, path::Path, sync::Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Default)]
pub(crate) struct Storage(Mutex<()>);

#[derive(Default, Deserialize, Serialize)]
struct Document {
    revision: u64,
    values: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase")]
pub(crate) enum Request {
    Get { key: String },
    Set { key: String, value: Value },
    CompareAndSet { key: String, value: Value, revision: String },
}

impl Storage {
    pub(crate) fn execute(&self, data: &Path, script: &str, request: Request) -> crate::Result<Value> {
        if !super::valid_script_id(script) {
            return Err("This script path cannot be used for persistent storage.".into());
        }
        let key = match &request {
            Request::Get { key } | Request::Set { key, .. } | Request::CompareAndSet { key, .. } => key,
        }.clone();
        if key.is_empty() || key.len() > 256 {
            return Err("Storage keys must be 1–256 UTF-8 bytes.".into());
        }
        let _guard = self.0.lock().unwrap();
        let path = data.join("scriptData").join(script).join("storage.json");
        let mut document: Document = super::read_json(&path)?;
        let value = match request {
            Request::Get { key } => {
                let value = document.values.get(&key);
                return Ok(json!({ "found": value.is_some(), "value": value, "revision": document.revision.to_string() }));
            }
            Request::Set { value, .. } => value,
            Request::CompareAndSet { value, revision, .. } => {
                if revision != document.revision.to_string() {
                    return Ok(Value::Bool(false));
                }
                value
            }
        };
        document.values.insert(key, value);
        document.revision = document.revision.checked_add(1).ok_or("Storage revision overflow")?;
        super::write_json(&path, &document)?;
        Ok(Value::Bool(true))
    }
}
