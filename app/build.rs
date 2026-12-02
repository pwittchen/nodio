fn main() {
    // The app icon is embedded by `tauri::generate_context!`; rebuild when it changes.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build();
}
