//! secret-guard: PreToolUse hook that replaces the two inline `python3 -c` secret guards in
//! ~/.claude/settings.json (L3-global-secret-guard).
//!
//! - Read / Edit / Write: block a tool call whose file_path (or path) is a secret file.
//! - Bash: block a command that reads or dumps secrets (cat .env, printenv, export X=...).
//!
//! Output and fail-open behaviour match the inline guards: on bad input it prints nothing and
//! exits 0, on a match it prints {"decision":"block","reason":...} and exits 0.
use regex::Regex;
use std::io::Read;

// Same patterns as the inline guards (they used `grep -E`, which matches line by line: (?m)).
const SECRET_PATH_PATTERN: &str = r"(?m)(^|/)\.env($|\.(local|dev|development|staging|prod|production|test))|encryption_key\.json|google-services\.json|GoogleService-Info\.plist|/secrets/|\.(pem|key|p12|pfx)$|credentials.*\.json|/\.git/(config|hooks|refs|objects)";
const SECRET_COMMAND_PATTERN: &str = r"(?m)(^|[ ;|&])(cat|less|more|head|tail|bat|view|od|xxd|hexdump)\s+([^[:space:]]*\.env($|\.(local|dev|development|staging|prod|production|test))|[^[:space:]]*encryption_key|[^[:space:]]*google-services\.json|[^[:space:]]*GoogleService-Info\.plist|[^[:space:]]*\.(pem|key|p12|pfx))|(^|[ ;|&])(env|printenv)([ ;|&]|$)|(^|[ ;|&])export\s+[A-Z_]+=.+";

/// Templates the path guard always allows (the inline guard's `case "$base" in ...` list).
fn is_allowed_template(base_name: &str) -> bool {
    matches!(base_name, ".env.example" | ".env.schema" | ".env.template" | ".env.sample")
        || base_name.starts_with(".env.example.")
        || base_name.starts_with(".env.schema.")
}

/// Like the shell's `basename`: the last part, ignoring trailing slashes.
fn base_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() { return if path.is_empty() { "" } else { "/" }; }
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// Python's `a or b`: the first value that is a non-empty string.
fn text_field<'input>(object: &'input serde_json::Value, names: &[&str]) -> &'input str {
    names.iter()
        .filter_map(|name| object.get(*name).and_then(|value| value.as_str()))
        .find(|value| !value.is_empty())
        .unwrap_or("")
}

fn block(reason: String) {
    let output = serde_json::json!({ "decision": "block", "reason": reason });
    println!("{output}");
}

fn check_path(path: &str) {
    if path.is_empty() || is_allowed_template(base_name(path)) { return; }
    let pattern = Regex::new(SECRET_PATH_PATTERN).expect("path pattern compiles");
    if pattern.is_match(path) {
        block(format!("[L3-global-secret-guard] Access to secret file blocked. Allowed templates only: .env.example, .env.schema, .env.template, .env.sample. Path: {path}"));
    }
}

fn check_command(command: &str) {
    if command.is_empty() { return; }
    let pattern = Regex::new(SECRET_COMMAND_PATTERN).expect("command pattern compiles");
    if pattern.is_match(command) {
        block("[L3-global-secret-guard] Bash command blocked: attempts to read or dump secrets. Use env names only, never read secret values.".to_string());
    }
}

fn main() {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() { return; }
    let Ok(payload) = serde_json::from_str::<serde_json::Value>(&input) else { return };
    let empty = serde_json::Value::Null;
    let tool_input = payload.get("tool_input").unwrap_or(&empty);
    match payload.get("tool_name").and_then(|value| value.as_str()).unwrap_or("") {
        "Read" | "Edit" | "Write" => check_path(text_field(tool_input, &["file_path", "path"])),
        "Bash" => check_command(text_field(tool_input, &["command"])),
        _ => {}
    }
}
