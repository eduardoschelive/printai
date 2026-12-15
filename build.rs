//! Embeds the app icon (assets/icon/printai.ico) into the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/printai.rc");
    println!("cargo:rerun-if-changed=assets/icon/printai.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if let Err(e) =
        embed_resource::compile("assets/icon/printai.rc", embed_resource::NONE).manifest_required()
    {
        // A build without its icon is a broken build: fail loudly.
        panic!("embedding the app icon: {e}");
    }
}
