fn main() {
    // Only the Windows build gets the icon, manifest and version info.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("res/borderless.rc", embed_resource::NONE)
            .manifest_required()
            .expect("couldn't embed the Windows resources");
    }
}
