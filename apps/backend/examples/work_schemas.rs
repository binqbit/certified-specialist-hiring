//! Refresh the browser fixture after an intentional work-contract ABI change.
#[path = "../src/booking/work/schemas.rs"]
mod work_schemas;
fn main() {
    println!(
        "{}",
        serde_json::to_string_pretty(&work_schemas::parameters()).unwrap()
    );
}
