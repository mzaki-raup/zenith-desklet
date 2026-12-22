//! Embeds the app icon and manifest (`zenith.rc`) when building for Windows.

fn main() {
    println!("cargo:rerun-if-changed=zenith.rc");
    println!("cargo:rerun-if-changed=zenith.manifest");
    println!("cargo:rerun-if-changed=../../assets/icon/ZenithDesklet.ico");
    // Build scripts run on the host, so ask about the target.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if let Err(e) = embed_resource::compile("zenith.rc", embed_resource::NONE).manifest_required() {
        // The tray needs the icon; a build without it must fail, not ship.
        panic!("could not embed the app icon: {e}");
    }
}
