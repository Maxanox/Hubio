//! JSON Patch (RFC 6902), réduit à ce dont le protocole a besoin.
//!
//! [`diff`] calcule les opérations qui mènent d'un état à l'autre :
//! `add`, `remove` et `replace`, en descendant dans les objets ; un tableau
//! qui change est remplacé en entier (les états d'une tâche n'ont que des
//! tableaux courts). [`apply`] applique n'importe quelle suite de ces trois
//! opérations, tableaux compris (index ou `-` pour ajouter à la fin).
//!
//! Les chemins sont des JSON Pointer (RFC 6901) : `/limits/actions`, avec
//! `~0` pour `~` et `~1` pour `/`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Une opération de patch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum PatchOp {
    Add { path: String, value: Value },
    Remove { path: String },
    Replace { path: String, value: Value },
}

/// Un patch qui ne s'applique pas à ce document.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatchError {
    #[error("chemin introuvable : {0}")]
    NotFound(String),
    #[error("chemin invalide : {0}")]
    BadPath(String),
}

/// Les opérations qui transforment `from` en `to`.
pub fn diff(from: &Value, to: &Value) -> Vec<PatchOp> {
    let mut ops = Vec::new();
    diff_at(String::new(), from, to, &mut ops);
    ops
}

fn diff_at(path: String, from: &Value, to: &Value, ops: &mut Vec<PatchOp>) {
    match (from, to) {
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().filter(|k| !b.contains_key(*k)) {
                ops.push(PatchOp::Remove {
                    path: child(&path, key),
                });
            }
            for (key, value) in b {
                match a.get(key) {
                    None => ops.push(PatchOp::Add {
                        path: child(&path, key),
                        value: value.clone(),
                    }),
                    Some(old) => diff_at(child(&path, key), old, value, ops),
                }
            }
        }
        _ if from == to => {}
        _ => ops.push(PatchOp::Replace {
            path,
            value: to.clone(),
        }),
    }
}

fn child(path: &str, key: &str) -> String {
    format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"))
}

fn tokens(path: &str) -> Result<Vec<String>, PatchError> {
    if path.is_empty() {
        return Ok(Vec::new());
    }
    let rest = path
        .strip_prefix('/')
        .ok_or_else(|| PatchError::BadPath(path.into()))?;
    Ok(rest
        .split('/')
        .map(|t| t.replace("~1", "/").replace("~0", "~"))
        .collect())
}

/// Applique les opérations dans l'ordre. En cas d'erreur, le document peut
/// être à moitié modifié : repartir d'un instantané.
pub fn apply(doc: &mut Value, ops: &[PatchOp]) -> Result<(), PatchError> {
    for op in ops {
        let (path, value) = match op {
            PatchOp::Add { path, value } | PatchOp::Replace { path, value } => {
                (path, Some(value.clone()))
            }
            PatchOp::Remove { path } => (path, None),
        };
        let mut tokens = tokens(path)?;
        let Some(last) = tokens.pop() else {
            // Chemin vide : tout le document.
            match value {
                Some(v) => *doc = v,
                None => *doc = Value::Null,
            }
            continue;
        };
        let mut parent = &mut *doc;
        for t in &tokens {
            parent = match parent {
                Value::Object(map) => map.get_mut(t),
                Value::Array(items) => t.parse::<usize>().ok().and_then(|i| items.get_mut(i)),
                _ => None,
            }
            .ok_or_else(|| PatchError::NotFound(path.clone()))?;
        }
        let missing = || PatchError::NotFound(path.clone());
        match (parent, op) {
            (Value::Object(map), PatchOp::Remove { .. }) => {
                map.remove(&last).ok_or_else(missing)?;
            }
            (Value::Object(map), PatchOp::Replace { .. }) => {
                let slot = map.get_mut(&last).ok_or_else(missing)?;
                *slot = value.unwrap_or(Value::Null);
            }
            (Value::Object(map), PatchOp::Add { .. }) => {
                map.insert(last, value.unwrap_or(Value::Null));
            }
            (Value::Array(items), op) => {
                let index = if last == "-" {
                    items.len()
                } else {
                    last.parse::<usize>()
                        .map_err(|_| PatchError::BadPath(path.clone()))?
                };
                match op {
                    PatchOp::Add { .. } if index <= items.len() => {
                        items.insert(index, value.unwrap_or(Value::Null))
                    }
                    PatchOp::Remove { .. } if index < items.len() => {
                        items.remove(index);
                    }
                    PatchOp::Replace { .. } if index < items.len() => {
                        items[index] = value.unwrap_or(Value::Null)
                    }
                    _ => return Err(missing()),
                }
            }
            _ => return Err(missing()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn diff_then_apply_gives_the_target() {
        let a =
            json!({"status": "running", "limits": {"actions": 3}, "pending": [1], "gone": true});
        let b = json!({"status": "suspended", "limits": {"actions": 5}, "pending": [1, 2], "new/key~": 1});
        let ops = diff(&a, &b);
        assert!(ops.contains(&PatchOp::Replace {
            path: "/limits/actions".into(),
            value: json!(5)
        }));
        assert!(ops.contains(&PatchOp::Add {
            path: "/new~1key~0".into(),
            value: json!(1)
        }));
        let mut doc = a.clone();
        apply(&mut doc, &ops).unwrap();
        assert_eq!(doc, b);
    }

    #[test]
    fn identical_documents_give_no_operation() {
        let a = json!({"x": [1, 2], "y": {"z": null}});
        assert!(diff(&a, &a).is_empty());
    }

    #[test]
    fn arrays_accept_indexes_and_dash() {
        let mut doc = json!({"a": [1, 3]});
        let ops: Vec<PatchOp> = serde_json::from_value(json!([
            {"op": "add", "path": "/a/1", "value": 2},
            {"op": "add", "path": "/a/-", "value": 4},
            {"op": "remove", "path": "/a/0"},
            {"op": "replace", "path": "/a/0", "value": 20}
        ]))
        .unwrap();
        apply(&mut doc, &ops).unwrap();
        assert_eq!(doc, json!({"a": [20, 3, 4]}));
    }

    #[test]
    fn a_missing_path_is_an_error() {
        let mut doc = json!({"a": 1});
        let op = PatchOp::Remove { path: "/b".into() };
        assert_eq!(
            apply(&mut doc, &[op]),
            Err(PatchError::NotFound("/b".into()))
        );
    }
}
