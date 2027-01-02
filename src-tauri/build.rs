use tauri_build::{Attributes, DefaultPermissionRule, InlinedPlugin};

fn main() {
    // rodio's Android output (oboe) is C++. nplay doesn't play through it there,
    // but the app doesn't start without the library.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rustc-link-arg-cdylib=-lc++_static");
        println!("cargo:rustc-link-arg-cdylib=-lc++abi");
    }
    // The phone's player, written in Kotlin (gen/android).
    let player = InlinedPlugin::new()
        .commands(&["load", "restart", "pause", "resume", "stop", "seek", "status", "fetch", "outgoing", "deliver", "shared", "awake"])
        .default_permission(DefaultPermissionRule::AllowAllCommands);
    tauri_build::try_build(Attributes::new().plugin("player", player)).expect("failed to run tauri-build");
}
