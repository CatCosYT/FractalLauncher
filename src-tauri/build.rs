fn main() {
    if let Ok(content) = std::fs::read_to_string("../.env") {
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let val = v.trim().trim_matches('"').trim_matches('\'');
                println!("cargo:rustc-env={}={}", k.trim(), val);
            }
        }
    }
    println!("cargo:rerun-if-changed=../.env");
    tauri_build::build()
}
