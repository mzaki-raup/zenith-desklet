//! Embeds the app icon and manifest (`zenith.rc`) when building for Windows.

fn main() {
    // The forge a release build updates from (DESIGN §10, ADR-017), with
    // the marker scripts/verify-release.ps1 looks for in the exe. A build
    // without it is a copy that does not update itself.
    println!("cargo:rerun-if-env-changed=ZENITH_RELEASE_REPO");
    let repo = std::env::var("ZENITH_RELEASE_REPO").unwrap_or_default();
    println!(
        "cargo:rustc-env=ZENITH_UPDATE_MARKER=[zenith-update-source={}]",
        repo.trim()
    );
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
