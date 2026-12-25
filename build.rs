fn main() {
    println!("cargo:rerun-if-changed=assets/plume.ico");
    println!("cargo:rerun-if-changed=assets/plume.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Le manifeste est indispensable : les boîtes de dialogue en dépendent.
        winresource::WindowsResource::new()
            .set_icon("assets/plume.ico")
            .set_manifest_file("assets/plume.manifest")
            .compile()
            .expect("ressources Windows");
    }
}
