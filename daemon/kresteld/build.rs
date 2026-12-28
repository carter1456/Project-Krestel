// Link SQLite either through the target's versioned runtime library or a
// deliberately bundled static archive for cross-builds.
fn main() {
    println!("cargo:rerun-if-env-changed=KRESTELD_SQLITE_LIB");
    println!("cargo:rerun-if-env-changed=KRESTELD_SQLITE_LINK_KIND");
    println!("cargo:rerun-if-env-changed=KRESTELD_SQLITE_LIB_DIR");

    let kind = std::env::var("KRESTELD_SQLITE_LINK_KIND")
        .unwrap_or_else(|_| "dylib".to_string());
    let lib = std::env::var("KRESTELD_SQLITE_LIB")
        .unwrap_or_else(|_| "libsqlite3.so.0".to_string());

    match kind.as_str() {
        "dylib" => {
            if lib == "sqlite3" {
                println!("cargo:rustc-link-lib=dylib=sqlite3");
            } else {
                println!("cargo:rustc-link-lib=dylib:+verbatim={}", lib);
            }
        }
        "static" => {
            let static_lib = if lib == "libsqlite3.so.0" { "sqlite3" } else { lib.as_str() };
            println!("cargo:rustc-link-lib=static={}", static_lib);
        }
        other => panic!(
            "unsupported KRESTELD_SQLITE_LINK_KIND '{}'; expected 'dylib' or 'static'",
            other
        ),
    }

    if let Ok(dir) = std::env::var("KRESTELD_SQLITE_LIB_DIR") {
        println!("cargo:rustc-link-search=native={}", dir);
    }
}
