// Иконки и манифест вшиваются в оба .exe (см. res/cryguard.rc).
fn main() {
    println!("cargo:rerun-if-changed=res");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("res/cryguard.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
