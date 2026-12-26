//! Human-readable renderers for node and reference views.

use serde_json::Value;

pub(super) fn human_print_node(data: &Value) {
    let Some(node) = data.get("node") else {
        outln!("{}", data);
        return;
    };
    outln!(
        "{} ({})  nid={}  hash={}",
        node["id"].as_str().unwrap_or(""),
        node["type"].as_str().unwrap_or(""),
        node["nid"].as_str().unwrap_or(""),
        node["hash"].as_str().unwrap_or("")
    );
    outln!(
        "subtree_hash: {}  ack: {}  ack_status: {}  needs_ack: {}",
        node["subtree_hash"].as_str().unwrap_or("-"),
        node["ack"].as_str().unwrap_or("-"),
        node["ack_status"].as_str().unwrap_or("-"),
        node["needs_ack"]
    );
    outln!(
        "file: {}  span: {}..{}",
        node["file"].as_str().unwrap_or(""),
        node["span"]["start"],
        node["span"]["end"]
    );
    if let Some(parent) = node["parent"].as_str() {
        outln!("parent: {parent}");
    }
    if let Some(fields) = node["fields"].as_array() {
        for field in fields {
            let value = &field["value"];
            let text = match (value["id"].as_str(), value["role"].as_str()) {
                (Some(id), Some(role)) => format!("@{id} as {role}"),
                (Some(id), None) => format!("@{id}"),
                _ => value["value"].as_str().unwrap_or("").to_string(),
            };
            outln!(
                "  {} ({}): {text}",
                field["field"].as_str().unwrap_or(""),
                value["kind"].as_str().unwrap_or("")
            );
        }
    }
    if let Some(children) = node["children"].as_array() {
        if !children.is_empty() {
            let ids: Vec<&str> = children.iter().filter_map(|c| c.as_str()).collect();
            outln!("children: {}", ids.join(", "));
        }
    }
}

pub(super) fn human_print_refs(data: &Value) {
    if let Some(outgoing) = data["outgoing"].as_array() {
        if !outgoing.is_empty() {
            outln!("outgoing:");
            for item in outgoing {
                let role = item["role"]
                    .as_str()
                    .map(|r| format!(" as {r}"))
                    .unwrap_or_default();
                outln!(
                    "  {}: @{}{}",
                    item["field"].as_str().unwrap_or(""),
                    item["target"].as_str().unwrap_or(""),
                    role
                );
            }
        }
    }
    if let Some(incoming) = data["incoming"].as_array() {
        if !incoming.is_empty() {
            outln!("incoming:");
            for item in incoming {
                let role = item["role"]
                    .as_str()
                    .map(|r| format!(" as {r}"))
                    .unwrap_or_default();
                outln!(
                    "  {} .{}{}",
                    item["from"].as_str().unwrap_or(""),
                    item["field"].as_str().unwrap_or(""),
                    role
                );
            }
        }
    }
    if let Some(mentions) = data["mentions"].as_array() {
        if !mentions.is_empty() {
            outln!("mentions:");
            for item in mentions {
                outln!(
                    "  {} .{}: @{}",
                    item["node"].as_str().unwrap_or(""),
                    item["field"].as_str().unwrap_or(""),
                    item["target"].as_str().unwrap_or("")
                );
            }
        }
    }
}

pub(super) fn human_print_search(data: &Value) {
    let results = data["results"].as_array().map(Vec::as_slice).unwrap_or_default();
    for item in results {
        let level = item["match"].as_str().filter(|level| *level != "exact");
        outln!(
            "{} ({}) {}{}",
            item["id"].as_str().unwrap_or(""),
            item["type"].as_str().unwrap_or(""),
            item["file"].as_str().unwrap_or(""),
            level.map(|level| format!(" [{level}]")).unwrap_or_default()
        );
        if let Some(title) = item["title"].as_str() {
            outln!("  {title}");
        }
        if let (Some(field), Some(snippet)) = (item["field"].as_str(), item["snippet"].as_str()) {
            if field != "title" {
                outln!("  {field}: {snippet}");
            }
        }
    }
    let total = data["total"].as_u64().unwrap_or(0);
    if total == 0 {
        outln!("no matches");
    } else if data["truncated"].as_bool().unwrap_or(false) {
        outln!("{} of {total} matches (--limit N shows more)", results.len());
    }
    let every: u64 = ["exact", "fuzzy", "related"].iter().filter_map(|level| data["counts"][level].as_u64()).sum();
    if every > total {
        outln!("{} more have only some of the words (--match related)", every - total);
    }
}
