fn main() {
    if std::env::var_os("CARGO_FEATURE_MUJOCO").is_some() {
        println!("cargo:rerun-if-env-changed=MUJOCO_DYNAMIC_LINK_DIR");
        if let Some(dir) = std::env::var_os("MUJOCO_DYNAMIC_LINK_DIR") {
            println!(
                "cargo:rustc-link-search=native={}",
                std::path::Path::new(&dir).display()
            );
        }
        println!("cargo:rustc-link-lib=dylib=mujoco");
    }
}
