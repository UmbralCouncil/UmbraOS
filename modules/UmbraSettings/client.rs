#[path = "common.rs"]
mod common;

use serde_json::{json, Map, Value};

fn parse_scalar(text: &str) -> Value {
    match text {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => text
            .parse::<i64>()
            .map(|n| json!(n))
            .unwrap_or_else(|_| Value::String(text.to_string())),
    }
}

fn build_values(pairs: &[&str]) -> Result<Map<String, Value>, String> {
    let mut values = Map::new();
    for pair in pairs {
        let (id, raw) = pair
            .split_once('=')
            .ok_or_else(|| format!("expected key=value, got {pair}"))?;
        values.insert(id.to_string(), parse_scalar(raw));
    }
    Ok(values)
}

fn print(reply: &Value) {
    println!("{}", serde_json::to_string_pretty(reply).unwrap());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let result: Result<Value, String> = match refs.as_slice() {
        [] | ["status"] => common::call("GET_STATUS", json!({})),
        ["schema"] => common::call("GET_SCHEMA", json!({})),
        ["apply"] => common::call("APPLY_SETTINGS", json!({})),
        ["reset"] => common::call("RESET_SETTINGS", json!({})),
        ["get", id] => common::call("GET_SCHEMA", json!({})).and_then(|reply| {
            let effective = reply.get("effective").cloned().unwrap_or(json!({}));
            match effective.get(*id) {
                Some(value) => Ok(json!({"id": id, "value": value})),
                None => Err(format!("unknown setting: {id}")),
            }
        }),
        ["set", pairs @ ..] if !pairs.is_empty() => build_values(pairs)
            .and_then(|values| common::call("SET_SETTINGS", json!({"values": values}))),
        _ => {
            eprintln!(
                "usage: umbra-settingsctl status|schema|get ID|set ID=VALUE [ID=VALUE...]|apply|reset"
            );
            std::process::exit(2);
        }
    };
    match result {
        Ok(reply) => print(&reply),
        Err(error) => {
            eprintln!("umbra-settingsctl: {error}");
            std::process::exit(1);
        }
    }
}
