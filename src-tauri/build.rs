use tauri_build::{Attributes, DefaultPermissionRule, InlinedPlugin};

/// The phone's player on iOS, written in Swift (ios/). tauri-plugin does the same
/// for a plugin that is a crate of its own.
#[cfg(target_os = "macos")]
fn link_swift() {
    use std::{env, fs, path::Path};
    fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
        fs::create_dir_all(to)?;
        for e in fs::read_dir(from)? {
            let (e, name) = { let e = e?; let n = e.file_name(); (e, n) };
            if [".build", "Package.resolved", "Tests"].iter().any(|x| name == *x) {
                continue;
            }
            if e.file_type()?.is_dir() {
                copy(&e.path(), &to.join(&name))?;
            } else {
                fs::copy(e.path(), to.join(&name))?;
            }
        }
        Ok(())
    }
    let here = env::var("CARGO_MANIFEST_DIR").expect("set by cargo");
    let tauri = env::var("DEP_TAURI_IOS_LIBRARY_PATH").expect("set by tauri");
    copy(Path::new(&tauri), &Path::new(&here).join(".tauri/tauri-api")).expect("failed to copy Tauri's Swift");
    println!("cargo:rerun-if-changed=ios/Package.swift");
    println!("cargo:rerun-if-changed=ios/Sources");
    tauri_utils::build::link_apple_library("nplay-player", Path::new(&here).join("ios"));
}

fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios") {
        link_swift();
    }
    // rodio's Android output (oboe) is C++. nplay doesn't play through it there,
    // but the app doesn't start without the library.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rustc-link-arg-cdylib=-lc++_static");
        println!("cargo:rustc-link-arg-cdylib=-lc++abi");
    }
    // The phone's player, written in Kotlin (gen/android) and in Swift (ios).
    let player = InlinedPlugin::new()
        .commands(&["load", "restart", "pause", "resume", "stop", "seek", "status", "fetch", "outgoing", "deliver", "shared", "awake"])
        .default_permission(DefaultPermissionRule::AllowAllCommands);
    tauri_build::try_build(Attributes::new().plugin("player", player)).expect("failed to run tauri-build");
}
