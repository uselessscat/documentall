//! Human-readable renderers for node and reference views.

use serde_json::Value;

pub(super) fn human_print_node(data: &Value) {
    let Some(node) = data.get("node") else {
        println!("{}", data);
        return;
    };
    println!(
        "{} ({})  nid={}  hash={}",
        node["id"].as_str().unwrap_or(""),
        node["kind"].as_str().unwrap_or(""),
        node["nid"].as_str().unwrap_or(""),
        node["hash"].as_str().unwrap_or("")
    );
    println!(
        "subtree_hash: {}  ack: {}  ack_status: {}  needs_ack: {}",
        node["subtree_hash"].as_str().unwrap_or("-"),
        node["ack"].as_str().unwrap_or("-"),
        node["ack_status"].as_str().unwrap_or("-"),
        node["needs_ack"]
    );
    println!(
        "file: {}  span: {}..{}",
        node["file"].as_str().unwrap_or(""),
        node["span"]["start"],
        node["span"]["end"]
    );
    if let Some(parent) = node["parent"].as_str() {
        println!("parent: {parent}");
    }
    if let Some(fields) = node["fields"].as_array() {
        for field in fields {
            println!(
                "  {} ({}): {}",
                field["key"].as_str().unwrap_or(""),
                field["value_kind"].as_str().unwrap_or(""),
                field["value"].as_str().unwrap_or("")
            );
        }
    }
    if let Some(children) = node["children"].as_array() {
        if !children.is_empty() {
            let ids: Vec<&str> = children.iter().filter_map(|c| c.as_str()).collect();
            println!("children: {}", ids.join(", "));
        }
    }
    if let Some(sources) = data["sources"].as_array() {
        for source in sources {
            println!(
                "source: {} ({})",
                source["id"].as_str().unwrap_or(""),
                source["status"].as_str().unwrap_or("")
            );
        }
    }
}

pub(super) fn human_print_refs(data: &Value) {
    if let Some(outgoing) = data["outgoing"].as_array() {
        if !outgoing.is_empty() {
            println!("outgoing:");
            for item in outgoing {
                let role = item["role"]
                    .as_str()
                    .map(|r| format!(" as {r}"))
                    .unwrap_or_default();
                println!(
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
            println!("incoming:");
            for item in incoming {
                let role = item["role"]
                    .as_str()
                    .map(|r| format!(" as {r}"))
                    .unwrap_or_default();
                println!(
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
            println!("mentions:");
            for item in mentions {
                println!(
                    "  {} .{}: @{}",
                    item["node"].as_str().unwrap_or(""),
                    item["field"].as_str().unwrap_or(""),
                    item["target"].as_str().unwrap_or("")
                );
            }
        }
    }
    if let Some(sources) = data["sources"].as_array() {
        if !sources.is_empty() {
            println!("sources:");
            for item in sources {
                println!(
                    "  {} ({})",
                    item["id"].as_str().unwrap_or(""),
                    item["status"].as_str().unwrap_or("")
                );
            }
        }
    }
}
