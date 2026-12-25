fn main() {
    println!("cargo:rerun-if-changed=seaview.manifest");
    println!("cargo:rerun-if-changed=assets/seaview.ico");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let folder = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{folder}/seaview.manifest");
        // The icon gets the ID 1. The version comes from Cargo.toml.
        winresource::WindowsResource::new()
            .set_icon("assets/seaview.ico")
            .set("ProductName", "SeaView")
            .set("FileDescription", "SeaView")
            .compile()
            .unwrap();
    }
}
