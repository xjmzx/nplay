import Tauri
import UIKit
import WebKit

/// What the window can ask of the phone (src/lib/tauri.ts), as PlayerPlugin.kt is
/// on Android.
class PlayerPlugin: Plugin {
  /// Keep the window clear of the clock and of the screen's edges.
  @objc override func load(webview: WKWebView) {
    DispatchQueue.main.async {
      guard let all = webview.superview else { return }
      all.backgroundColor = .black
      webview.translatesAutoresizingMaskIntoConstraints = false
      let clear = all.safeAreaLayoutGuide
      NSLayoutConstraint.activate([
        webview.topAnchor.constraint(equalTo: clear.topAnchor),
        webview.bottomAnchor.constraint(equalTo: clear.bottomAnchor),
        webview.leadingAnchor.constraint(equalTo: clear.leadingAnchor),
        webview.trailingAnchor.constraint(equalTo: clear.trailingAnchor),
      ])
    }
  }

  /// The folder a computer reaches (store.rs), and what the phone is called.
  @objc func shared(_ invoke: Invoke) {
    let own = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("uk.fizx.nplay/Android/media/uk.fizx.nplay")
    var music = own.appendingPathComponent("Music")
    do {
      try FileManager.default.createDirectory(at: music, withIntermediateDirectories: true)
      // The computer has all of it, so it needn't fill the phone's backup.
      var no = URLResourceValues()
      no.isExcludedFromBackup = true
      try music.setResourceValues(no)
    } catch {
      return invoke.reject("the phone's storage isn't there: \(error.localizedDescription)")
    }
    DispatchQueue.main.async { invoke.resolve(["path": own.path, "name": UIDevice.current.name]) }
  }

  struct On: Decodable { let on: Bool }

  /// Keep the screen on: iOS cuts the Wi-Fi line of an app that is out of sight.
  @objc func awake(_ invoke: Invoke) throws {
    let on = try invoke.parseArgs(On.self).on
    DispatchQueue.main.async {
      UIApplication.shared.isIdleTimerDisabled = on
      invoke.resolve()
    }
  }

  private struct Status: Encodable {
    let positionMs, durationMs: Int
    let playing: Bool
    // The player goes on by itself: the window only follows.
    let finished = false, error = false
    let gen: Int64
    let row: Int
  }

  @objc func status(_ invoke: Invoke) {
    DispatchQueue.main.async {
      let p = Player.shared
      invoke.resolve(Status(
        positionMs: Int(p.position * 1000), durationMs: Int(p.duration * 1000), playing: p.playing, gen: p.gen, row: p.row))
    }
  }

  private func run(_ invoke: Invoke, _ work: @escaping (Player) -> Void) {
    DispatchQueue.main.async {
      work(Player.shared)
      invoke.resolve()
    }
  }

  struct Order: Decodable {
    let gen: Int64
    let items: [Item]
    let at: Int
    let `repeat`: String
    let play: Bool
  }

  @objc func load(_ invoke: Invoke) throws {
    let o = try invoke.parseArgs(Order.self)
    run(invoke) { $0.load(o.gen, o.items, o.at, o.repeat, o.play) }
  }

  struct Jump: Decodable { let seconds: Double }

  @objc func seek(_ invoke: Invoke) throws {
    let to = try invoke.parseArgs(Jump.self).seconds
    run(invoke) { $0.seek(to) }
  }

  @objc func restart(_ invoke: Invoke) { run(invoke) { $0.seek(0); $0.resume() } }
  @objc func resume(_ invoke: Invoke) { run(invoke) { $0.resume() } }
  @objc func pause(_ invoke: Invoke) { run(invoke) { $0.pause() } }
  @objc func stop(_ invoke: Invoke) { run(invoke) { $0.stop() } }

  // MARK: files the person picks

  /// A fresh, empty folder of nplay's own for a file on its way in or out.
  private func folder(_ name: String) throws -> URL {
    let files = FileManager.default
    let dir = files.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent(name)
    try? files.removeItem(at: dir)
    try files.createDirectory(at: dir, withIntermediateDirectories: true)
    return dir
  }

  struct Picked: Decodable { let uri: String }

  /// iOS hands over a copy of a picked file, and may clear it away: keep it here.
  @objc func fetch(_ invoke: Invoke) throws {
    let uri = try invoke.parseArgs(Picked.self).uri
    guard let from = URL(string: uri), from.isFileURL else { return invoke.reject("couldn't read that file") }
    DispatchQueue.global(qos: .userInitiated).async {
      do {
        let to = try self.folder("picked").appendingPathComponent(from.lastPathComponent)
        // The picker's own copy, which nothing else would clear away.
        let spare = from.resolvingSymlinksInPath().path.hasPrefix(
          FileManager.default.temporaryDirectory.resolvingSymlinksInPath().path)
        if spare { try FileManager.default.moveItem(at: from, to: to) } else { try FileManager.default.copyItem(at: from, to: to) }
        invoke.resolve(["path": to.path])
      } catch { invoke.reject("couldn't read that file: \(error.localizedDescription)") }
    }
  }

  struct Named: Decodable { let name: String }

  /// Where to write a file that `deliver` then lets the person put somewhere.
  @objc func outgoing(_ invoke: Invoke) throws {
    let name = try invoke.parseArgs(Named.self).name
    leaving = try folder("outgoing").appendingPathComponent(name)
    invoke.resolve(["path": leaving!.path])
  }

  private var leaving: URL?
  private var asked: Asked?

  /// Gives its name there, or none if the person thought better of it.
  @objc func deliver(_ invoke: Invoke) {
    guard let file = leaving else { return invoke.reject("there is no file to save") }
    DispatchQueue.main.async {
      let picker = UIDocumentPickerViewController(forExporting: [file], asCopy: true)
      self.asked = Asked { to in
        self.asked = nil
        try? FileManager.default.removeItem(at: file)
        struct Gone: Encodable {
          let name: String?
        }
        invoke.resolve(Gone(name: to?.lastPathComponent))
      }
      picker.delegate = self.asked
      guard let window = self.manager.viewController else { return invoke.reject("couldn't open Files") }
      window.present(picker, animated: true)
    }
  }
}

private final class Asked: NSObject, UIDocumentPickerDelegate {
  private let done: (URL?) -> Void
  init(_ done: @escaping (URL?) -> Void) { self.done = done }
  func documentPicker(_ p: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) { done(urls.first) }
  func documentPickerWasCancelled(_ p: UIDocumentPickerViewController) { done(nil) }
}

@_cdecl("init_plugin_player")
func initPlugin() -> Plugin { PlayerPlugin() }
