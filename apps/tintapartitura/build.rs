fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if let Err(error) = craft_i18n_build::Catalogs::new("tintapartitura").write("craft_i18n.rs") {
        println!("cargo::error={error}");
    }
}
