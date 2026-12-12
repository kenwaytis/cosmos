fn main() {
    println!("cargo:rerun-if-changed=assets/cosmos.rc");
    println!("cargo:rerun-if-changed=assets/cosmos.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var_os("CARGO_FEATURE_DESKTOP").is_some()
    {
        embed_resource::compile_for("assets/cosmos.rc", ["cosmos-desktop"], embed_resource::NONE)
            .manifest_optional()
            .expect("compile Cosmos application icon");
    }
}
