fn main() {
    // Icone, manifesto e informacoes de versao do .exe no Windows.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=res/app.rc");
        println!("cargo:rerun-if-changed=res/icon.ico");
        println!("cargo:rerun-if-changed=res/app.manifest");
        embed_resource::compile("res/app.rc", embed_resource::NONE).manifest_required().unwrap();
    }
}
