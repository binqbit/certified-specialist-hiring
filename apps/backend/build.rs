fn main() {
    // Rebuild the embedded migrator when a migration file is added or removed.
    println!("cargo:rerun-if-changed=migrations");
}
