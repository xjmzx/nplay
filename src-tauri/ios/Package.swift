// swift-tools-version:5.3
import PackageDescription

// nplay's own Swift, linked in by build.rs. Tauri's part is copied beside it there.
let package = Package(
  name: "nplay-player",
  platforms: [.macOS(.v10_13), .iOS(.v14)],
  products: [.library(name: "nplay-player", type: .static, targets: ["nplay-player"])],
  dependencies: [.package(name: "Tauri", path: "../.tauri/tauri-api")],
  targets: [.target(name: "nplay-player", dependencies: [.byName(name: "Tauri")], path: "Sources")]
)
