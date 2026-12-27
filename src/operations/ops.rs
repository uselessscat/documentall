//! The operations of `dall apply` and `dall schema apply`, as JSON has them.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value as Json};

use crate::domain::format::{canonical_prose_content, is_bare_token, is_id_token};
use crate::domain::model::{Diagnostic, OperationRef, Value};
use crate::operations::filter::Filter;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum MovePosition {
    Start,
    End,
}

/// `expect_hash` is the hash of the node that the caller read: its own content
/// (`h1_`), or also what it holds and points to (`h2_`).
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Op {
    Set {
        id: String,
        expect_hash: Option<String>,
        field: String,
        value: RawValue,
    },
    Add {
        id: String,
        expect_hash: Option<String>,
        field: String,
        value: RawValue,
    },
    Remove {
        id: String,
        expect_hash: Option<String>,
        field: String,
        value: Option<RawValue>,
    },
    /// Change a piece of a text, or the whole value of what is not a text.
    Replace {
        id: String,
        expect_hash: Option<String>,
        field: String,
        old: String,
        new: String,
        /// Also when a text has the piece several times.
        #[serde(default)]
        all: bool,
    },
    Create {
        parent: Option<String>,
        #[serde(rename = "type")]
        kind: String,
        id: String,
        #[serde(default, deserialize_with = "fields")]
        fields: BTreeMap<String, Vec<RawValue>>,
        #[serde(default)]
        children: Vec<String>,
        after: Option<String>,
        position: Option<MovePosition>,
        file: Option<String>,
    },
    Move {
        id: String,
        expect_hash: Option<String>,
        parent: Option<String>,
        /// Physical file that will hold it as a root.
        file: Option<String>,
        #[serde(default)]
        external: bool,
        after: Option<String>,
        position: Option<MovePosition>,
    },
    Rename {
        id: String,
        expect_hash: Option<String>,
        new_id: String,
    },
    /// Change the type of a document, which stays the same one.
    Retype {
        id: String,
        expect_hash: Option<String>,
        #[serde(rename = "type")]
        kind: String,
        /// New name of its fields; without one, the field goes away.
        #[serde(default)]
        fields: BTreeMap<String, Option<String>>,
    },
    /// Review annotation (`_flag`). `flag` must be present: a value sets it and
    /// an explicit `null` clears it.
    Flag {
        id: String,
        expect_hash: Option<String>,
        #[serde(deserialize_with = "required_nullable")]
        flag: Option<String>,
    },
    /// Delete the logical subtree and any files left without roots.
    Delete {
        id: String,
        expect_hash: Option<String>,
    },
}

/// Accept `null` but not an absent key, so a forgotten `flag` never clears one.
fn required_nullable<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer)
}

/// A field with several values has a list of them.
fn fields<'de, D>(deserializer: D) -> Result<BTreeMap<String, Vec<RawValue>>, D::Error>
where
    D: Deserializer<'de>,
{
    let read = |key: &str, value| {
        serde_json::from_value(value).map_err(|err| serde::de::Error::custom(format!("field '{key}': {err}")))
    };
    BTreeMap::<String, Json>::deserialize(deserializer)?
        .into_iter()
        .map(|(key, value)| {
            let values = match value {
                Json::Array(values) => values.into_iter().map(|value| read(&key, value)).collect::<Result<_, _>>()?,
                value => vec![read(&key, value)?],
            };
            Ok((key, values))
        })
        .collect()
}

impl Op {
    /// The node that it is about.
    pub fn id(&self) -> &str {
        match self {
            Op::Create { id, .. }
            | Op::Set { id, .. }
            | Op::Add { id, .. }
            | Op::Remove { id, .. }
            | Op::Replace { id, .. }
            | Op::Move { id, .. }
            | Op::Rename { id, .. }
            | Op::Retype { id, .. }
            | Op::Flag { id, .. }
            | Op::Delete { id, .. } => id,
        }
    }

    /// The same operation on another node.
    fn on(&self, node: &str) -> Self {
        let mut op = self.clone();
        match &mut op {
            Op::Create { id, .. }
            | Op::Set { id, .. }
            | Op::Add { id, .. }
            | Op::Remove { id, .. }
            | Op::Replace { id, .. }
            | Op::Move { id, .. }
            | Op::Rename { id, .. }
            | Op::Retype { id, .. }
            | Op::Flag { id, .. }
            | Op::Delete { id, .. } => *id = node.to_string(),
        }
        op
    }

    /// The same operation on each of these nodes. Those that go to the same
    /// place keep their order.
    pub fn on_each<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> Vec<Self> {
        let mut previous: Option<&str> = None;
        ids.into_iter()
            .map(|id| {
                let mut op = self.on(id);
                if let (Op::Move { after, position, .. }, Some(previous)) = (&mut op, previous) {
                    if after.is_some() || matches!(position, Some(MovePosition::Start)) {
                        *after = Some(previous.to_string());
                        *position = None;
                    }
                }
                previous = Some(id);
                op
            })
            .collect()
    }

    /// Node that must still be as the caller read it, with its hash.
    pub fn expectation(&self) -> Option<(&str, &str)> {
        match self {
            Op::Create { .. } => None,
            Op::Set { id, expect_hash, .. }
            | Op::Add { id, expect_hash, .. }
            | Op::Remove { id, expect_hash, .. }
            | Op::Replace { id, expect_hash, .. }
            | Op::Move { id, expect_hash, .. }
            | Op::Rename { id, expect_hash, .. }
            | Op::Retype { id, expect_hash, .. }
            | Op::Flag { id, expect_hash, .. }
            | Op::Delete { id, expect_hash } => Some((id, expect_hash.as_deref()?)),
        }
    }

    pub fn impact_ids(&self) -> Vec<String> {
        match self {
            Op::Create { parent, .. } => parent.iter().cloned().collect(),
            Op::Move { id, parent, .. } => std::iter::once(id).chain(parent).cloned().collect(),
            // A review annotation changes neither content nor relationships.
            Op::Flag { .. } => Vec::new(),
            _ => vec![self.id().to_string()],
        }
    }
}

/// An operation as it is asked for: on one node, or on all those of `filter`.
#[derive(Debug)]
pub(super) struct Request {
    /// Its name in JSON.
    pub name: String,
    /// Without an ID, if there is a filter.
    pub op: Op,
    pub filter: Option<Filter>,
}

impl Request {
    fn read(mut json: Map<String, Json>) -> Result<Self, String> {
        let name = json.get("op").and_then(Json::as_str).unwrap_or_default().to_string();
        let filter = match json.remove("where") {
            None => None,
            Some(_) if name == "create" || name == "rename" => {
                return Err("it is about one document, so it takes an 'id' and not 'where'".to_string())
            }
            Some(_) if json.contains_key("id") => return Err("it takes 'id' or 'where', not both".to_string()),
            Some(_) if json.contains_key("expect_hash") => {
                return Err("'expect_hash' is of one document: with 'where', use 'expect_revision'".to_string())
            }
            Some(_) if name == "move" && json.contains_key("file") => {
                return Err("a move to 'file' takes an explicit 'id'".to_string())
            }
            Some(filter) => {
                let filter: Filter = serde_json::from_value(filter).map_err(|err| format!("'where': {err}"))?;
                if filter.is_empty() {
                    return Err("'where' is empty; for every document, use {\"id\":\"*\"}".to_string());
                }
                json.insert("id".to_string(), Json::String(String::new()));
                Some(filter)
            }
        };
        // As `schema apply` leaves what somebody has to decide.
        let value = json.get("value").and_then(Json::as_object);
        let holders = [("", Some(&json), &["type", "new"][..]), ("value.", value, &["value", "id", "role"][..])];
        for (prefix, holder, keys) in holders {
            if let Some(key) = keys.iter().find(|key| holder.is_some_and(|holder| holder.get(**key) == Some(&Json::Null))) {
                return Err(format!("'{prefix}{key}' is null: write its value"));
            }
        }
        let op: Op = serde_json::from_value(Json::Object(json)).map_err(|err| match err.to_string() {
            message if message == "missing field `id`" => "missing field `id` or `where`".to_string(),
            message => message,
        })?;
        Ok(Self { name, op, filter })
    }
}

#[derive(Debug)]
pub(super) struct Batch {
    pub requests: Vec<Request>,
    pub expect_revision: Option<String>,
}

impl Batch {
    pub fn read(json: &str) -> Result<Self, Diagnostic> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct OpsFile {
            ops: Vec<Map<String, Json>>,
            expect_revision: Option<String>,
        }
        let file: OpsFile = serde_json::from_str(json)
            .map_err(|err| Diagnostic::error("E-APPLY", format!("Invalid JSON operations: {err}"), ""))?;
        let requests = file
            .ops
            .into_iter()
            .enumerate()
            .map(|(index, op)| {
                let name = op.get("op").and_then(Json::as_str).unwrap_or("?").to_string();
                let id = op.get("id").and_then(Json::as_str).map(str::to_owned);
                Request::read(op).map_err(|message| {
                    let mut error = Diagnostic::error(
                        "E-APPLY",
                        format!("Invalid operation {} ({name}): {message}", index + 1),
                        "",
                    );
                    error.operation = Some(OperationRef::for_id(index + 1, &name, id.as_deref()));
                    error
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { requests, expect_revision: file.expect_revision })
    }
}

/// A value as reads give it: what `get` and `export` say can be written back.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum RawValue {
    String { value: String },
    Bare { value: String },
    Prose { value: String },
    Ref { id: String, role: Option<String> },
}

impl RawValue {
    pub fn parse(self) -> Result<Value, String> {
        match self {
            RawValue::String { value } if value.contains(['\n', '\r']) => {
                Err("string value cannot contain line breaks".to_string())
            }
            RawValue::String { value } => Ok(Value::String { value }),
            RawValue::Bare { value } if !is_bare_token(&value) => Err(format!(
                "invalid bare value '{value}': expected [A-Za-z0-9_.+-]+ segments joined by '::'"
            )),
            RawValue::Bare { value } => Ok(Value::Bare { value }),
            RawValue::Prose { value } => Ok(Value::Prose { value: canonical_prose_content(&value) }),
            RawValue::Ref { id, .. } if !is_id_token(&id) => Err(format!("invalid reference ID '{id}'")),
            RawValue::Ref { role: Some(role), .. } if !is_id_token(&role) => {
                Err(format!("invalid reference role '{role}'"))
            }
            RawValue::Ref { id, role } => Ok(Value::Ref { id, role }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Batch, Op};

    fn error(op: &str) -> String {
        Batch::read(&format!(r#"{{"ops":[{{"op":"delete","id":"A"}},{op}]}}"#)).unwrap_err().message
    }

    #[test]
    fn a_wrong_operation_is_named_with_what_is_wrong() {
        for (op, expected) in [
            (r#"{"op":"set","field":"a","value":{"kind":"bare","value":"b"}}"#, "operation 2 (set): missing field `id` or `where`"),
            (r#"{"op":"set","id":"A","field":"a","value":{"kind":"prose","text":"b"}}"#, "unknown field `text`, expected `value`"),
            (r#"{"op":"set","id":"A","field":"a","value":{"kind":"bare","value":null}}"#, "'value.value' is null: write its value"),
            (r#"{"op":"retype","where":{"id":"B"},"type":null}"#, "'type' is null: write its value"),
            (r#"{"op":"set","id":"A","where":{"id":"B"},"field":"a"}"#, "'id' or 'where', not both"),
            (r#"{"op":"delete","where":{}}"#, "'where' is empty"),
            (r#"{"op":"delete","where":{"kind":"t"}}"#, "'where': unknown field `kind`"),
            (r#"{"op":"delete","where":{"id":"B"},"expect_hash":"h1_"}"#, "use 'expect_revision'"),
            (r#"{"op":"rename","where":{"id":"B"},"new_id":"C"}"#, "it is about one document"),
            (r#"{"op":"move","where":{"id":"B"},"file":"C"}"#, "takes an explicit 'id'"),
            (r#"{"op":"create","type":"t","id":"B","file":"B","fields":{"a":[{"kind":"x"}]}}"#, "field 'a': unknown variant `x`"),
            (r#"{"op":"flag","id":"A"}"#, "missing field `flag`"),
            (r#"{"op":"nope","id":"A"}"#, "unknown variant `nope`"),
        ] {
            let found = error(op);
            assert!(found.contains(expected), "{op}: {found}");
        }
    }

    #[test]
    fn what_goes_to_the_same_place_keeps_its_order() {
        let batch = Batch::read(r#"{"ops":[{"op":"move","where":{"id":"*"},"parent":"P","position":"start"}]}"#).unwrap();
        let ops = batch.requests[0].op.on_each(["A", "B", "C"]);
        let places: Vec<_> = ops
            .iter()
            .map(|op| match op {
                Op::Move { id, after, position, .. } => (id.as_str(), after.as_deref(), position.is_some()),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(places, [("A", None, true), ("B", Some("A"), false), ("C", Some("B"), false)]);
    }
}
