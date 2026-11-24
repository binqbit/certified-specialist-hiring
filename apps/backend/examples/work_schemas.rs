//! Refresh the browser fixture after an intentional work-contract ABI change.
#[path = "../src/work_schemas.rs"]
mod work_schemas;
fn main() {
    println!(
        "{}",
        serde_json::to_string_pretty(&work_schemas::parameters()).unwrap()
    );
}
