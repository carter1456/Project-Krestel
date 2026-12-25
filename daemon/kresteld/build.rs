// Link the system SQLite runtime library by its exact file name. This works even when
// the unversioned libsqlite3.so symlink (shipped only by -dev packages) is absent.
// Override with KRESTELD_SQLITE_LIB if a cross sysroot uses a different name.
fn main() {
    println!("cargo:rerun-if-env-changed=KRESTELD_SQLITE_LIB");
    let lib = std::env::var("KRESTELD_SQLITE_LIB").unwrap_or_else(|_| "libsqlite3.so.0".to_string());
    if lib == "sqlite3" {
        println!("cargo:rustc-link-lib=dylib=sqlite3");
    } else {
        println!("cargo:rustc-link-lib=dylib:+verbatim={}", lib);
    }
    if let Ok(dir) = std::env::var("KRESTELD_SQLITE_LIB_DIR") {
        println!("cargo:rustc-link-search=native={}", dir);
    }
    println!("cargo:rerun-if-env-changed=KRESTELD_SQLITE_LIB_DIR");
}
