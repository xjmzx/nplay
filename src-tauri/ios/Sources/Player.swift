import AVFoundation
import ImageIO
import MediaPlayer
import UIKit

/// A track to play. `row` is its place in the window's playlist.
struct Item: Decodable {
  let row: Int
  let path, title, artist, album: String
  let cover: String?
}

/// The phone's player: iOS's own, with the whole play order, because the window
/// sleeps when the screen is off and can't say what comes next. It follows the
/// same rules as Player.kt does on Android.
/// Everything here runs on the main thread.
final class Player {
  static let shared = Player()

  /// Which play order this is, as numbered by the window.
  private(set) var gen: Int64 = 0

  private var queue: [Item] = []
  private var at = -1
  private var repeats = "off"

  private var q = AVQueuePlayer()
  private var now: Item?
  private var open: AVPlayerItem?
  /// The next track, made ready while this one plays.
  private var ahead: (item: AVPlayerItem, at: Int, path: String)?
  private var playerWatch: [NSKeyValueObservation] = []
  private var openWatch: NSKeyValueObservation?
  private var aheadWatch: NSKeyValueObservation?

  private(set) var playing = false
  private var ended = false
  /// Where to go on from when nothing is open.
  private var left = 0.0
  /// Where a jump is going that isn't there yet.
  private var going: (id: Int, to: Double)?
  private var jumps = 0
  private var failures = 0
  private var resumeAfter = false
  private var art: (path: String, image: MPMediaItemArtwork?)?

  private init() {
    setUp()
    listen()
    buttons()
  }

  private func setUp() {
    do {
      try AVAudioSession.sharedInstance().setCategory(.playback, mode: .default, policy: .longFormAudio)
    } catch { log("session: \(error)") }
    q = AVQueuePlayer()
    playerWatch = [
      q.observe(\.currentItem) { [weak self] _, _ in DispatchQueue.main.async { self?.moved() } },
      q.observe(\.timeControlStatus) { [weak self] _, _ in DispatchQueue.main.async { self?.turned() } },
    ]
  }

  // MARK: what the window asks

  var position: Double {
    if let going { return going.to }
    return open.map { seconds($0.currentTime()) } ?? left
  }
  var duration: Double { open.map { seconds($0.duration) } ?? 0 }
  var row: Int { queue.indices.contains(at) ? queue[at].row : -1 }

  /// A new play order; with `play`, start its track `start`.
  func load(_ number: Int64, _ items: [Item], _ start: Int, _ again: String, _ play: Bool) {
    // They can arrive out of turn.
    guard number > gen else { return }
    gen = number
    queue = items
    repeats = again
    if play {
      failures = 0
      at = start
      if items.indices.contains(start) { begin() }
      return
    }
    // The player may have moved on since the window last looked.
    let path = now?.path
    if path == nil || (items.indices.contains(start) && items[start].path == path) {
      at = start
    } else {
      at = items.firstIndex { $0.path == path } ?? -1
    }
    prepareNext()
  }

  func resume() {
    guard open != nil else {
      if queue.indices.contains(at) { begin(from: ended ? 0 : left) }
      return
    }
    do { try AVAudioSession.sharedInstance().setActive(true) } catch {
      // Something else has the sound, such as a call.
      log("can't start: \(error)")
      playing = false
      return show()
    }
    resumeAfter = false
    playing = true
    q.play()
    show()
  }

  func pause() {
    resumeAfter = false
    playing = false
    q.pause()
    show()
  }

  func stop() {
    close()
    now = nil
    left = 0
    ended = false
    playing = false
    resumeAfter = false
    MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
    try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
  }

  func seek(_ s: Double) {
    guard let item = open else {
      left = s
      ended = false
      return
    }
    jumps += 1
    let id = jumps
    going = (id, s)
    item.seek(to: CMTime(seconds: s, preferredTimescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero) { _ in
      DispatchQueue.main.async {
        guard self.going?.id == id else { return }
        self.going = nil
        self.show()
      }
    }
    show()
  }

  func next() { _ = step(1) }

  func previous() {
    if position > 3 || !step(-1) { seek(0) }
  }

  // MARK: from track to track

  private func target(_ by: Int) -> Int? {
    if queue.isEmpty { return nil }
    let to = at < 0 ? 0 : at + by
    if queue.indices.contains(to) { return to }
    return repeats == "all" ? (to + queue.count) % queue.count : nil
  }

  /// To the next or previous track, if there is one.
  private func step(_ by: Int) -> Bool {
    guard let to = target(by) else { return false }
    if let a = ahead, a.at == to, open != nil, a.item.status != .failed {
      q.advanceToNextItem()
      tookNext()
      resume()
    } else {
      at = to
      begin()
    }
    return true
  }

  private func make(_ path: String) -> AVPlayerItem {
    // Exact, or a jump in an MP3 lands beside its mark.
    AVPlayerItem(asset: AVURLAsset(url: URL(fileURLWithPath: path), options: [AVURLAssetPreferPreciseDurationAndTimingKey: true]))
  }

  private func close() {
    open = nil
    openWatch = nil
    ahead = nil
    aheadWatch = nil
    going = nil
    q.pause()
    q.removeAllItems()
  }

  private func begin(from: Double = 0) {
    close()
    let track = queue[at]
    let item = make(track.path)
    now = track
    open = item
    ended = false
    left = 0
    q.insert(item, after: nil)
    watchOpen()
    if from > 0 { seek(from) }
    resume()
    prepareNext()
  }

  private func watchOpen() {
    guard let item = open else { return }
    openWatch = item.observe(\.status, options: [.initial, .new]) { [weak self] item, _ in
      DispatchQueue.main.async {
        guard let self, self.open === item else { return }
        switch item.status {
        case .readyToPlay:
          self.failures = 0
          self.show()
        case .failed: self.skipBroken(item.error)
        default: break
        }
      }
    }
  }

  /// Have the track that follows by itself ready behind this one.
  private func prepareNext() {
    guard let item = open else { return }
    let to = repeats == "one" && queue.indices.contains(at) ? at : target(1)
    if let a = ahead, let to, queue[to].path == a.path {
      ahead!.at = to
      return
    }
    if let a = ahead { q.remove(a.item) }
    ahead = nil
    aheadWatch = nil
    guard let to else { return }
    let next = make(queue[to].path)
    guard q.canInsert(next, after: item) else { return }
    q.insert(next, after: item)
    ahead = (next, to, queue[to].path)
    aheadWatch = next.observe(\.status) { [weak self] next, _ in
      guard next.status == .failed else { return }
      // Out of the way; it is tried again, and skipped, when its turn comes.
      DispatchQueue.main.async {
        guard let self, self.ahead?.item === next else { return }
        self.q.remove(next)
        self.ahead = nil
      }
    }
  }

  private func tookNext() {
    guard let a = ahead, queue.indices.contains(a.at) else { return }
    at = a.at
    now = queue[at]
    open = a.item
    ahead = nil
    aheadWatch = nil
    going = nil
    ended = false
    watchOpen()
    prepareNext()
  }

  /// The player went to another track, or ran out.
  private func moved() {
    guard open != nil else { return }
    if let a = ahead, q.currentItem === a.item {
      tookNext()
      show()
    } else if q.currentItem == nil {
      let end = duration
      if let to = repeats == "one" && queue.indices.contains(at) ? at : target(1) {
        at = to
        begin()
      } else {
        close()
        left = end
        ended = true
        playing = false
        show()
      }
    }
  }

  private func skipBroken(_ why: Error?) {
    log("can't play \(now?.title ?? "?"): \(why?.localizedDescription ?? "?")")
    failures += 1
    if failures >= queue.count || !step(1) { stop() }
  }

  // MARK: what iOS says

  private func turned() {
    show()
    guard stoodStill else { return }
    // It also says so for a moment between tracks. Believe it if it lasts.
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
      guard self.stoodStill else { return }
      self.playing = false
      self.show()
    }
  }
  /// Paused without being asked.
  private var stoodStill: Bool { playing && open != nil && q.timeControlStatus == .paused }

  private func listen() {
    func on(_ name: Notification.Name, _ work: @escaping (Notification) -> Void) {
      NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main, using: work)
    }
    on(AVAudioSession.interruptionNotification) { [weak self] n in
      guard let self, let kind = n.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt else { return }
      if kind == AVAudioSession.InterruptionType.began.rawValue {
        let was = self.playing
        self.pause()
        self.resumeAfter = was
      } else {
        let may = AVAudioSession.InterruptionOptions(rawValue: n.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
        if self.resumeAfter && may.contains(.shouldResume) { self.resume() }
      }
    }
    on(AVAudioSession.routeChangeNotification) { [weak self] n in
      let why = n.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
      // The headphones are gone: don't go on out loud.
      if why == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue { self?.pause() }
    }
    on(AVPlayerItem.failedToPlayToEndTimeNotification) { [weak self] n in
      guard let self, let item = n.object as? AVPlayerItem, item === self.open else { return }
      self.skipBroken(n.userInfo?[AVPlayerItemFailedToPlayToEndTimeErrorKey] as? Error)
    }
    on(AVAudioSession.mediaServicesWereResetNotification) { [weak self] _ in
      guard let self else { return }
      // iOS's sound system restarted: every player from before is dead.
      let from = self.position
      self.close()
      self.setUp()
      self.left = from
      self.playing = false
      self.show()
    }
  }

  private func buttons() {
    let c = MPRemoteCommandCenter.shared()
    func on(_ button: MPRemoteCommand, _ work: @escaping (Player) -> Void) {
      button.addTarget { [weak self] _ in
        DispatchQueue.main.async { if let self { work(self) } }
        return .success
      }
    }
    on(c.playCommand) { $0.resume() }
    on(c.pauseCommand) { $0.pause() }
    on(c.togglePlayPauseCommand) { $0.playing ? $0.pause() : $0.resume() }
    on(c.nextTrackCommand) { $0.next() }
    on(c.previousTrackCommand) { $0.previous() }
    c.changePlaybackPositionCommand.addTarget { [weak self] e in
      guard let to = (e as? MPChangePlaybackPositionCommandEvent)?.positionTime else { return .commandFailed }
      DispatchQueue.main.async { self?.seek(to) }
      return .success
    }
  }

  /// Tell the lock screen and the headphones.
  private func show() {
    guard let now else { return }
    var i: [String: Any] = [
      MPMediaItemPropertyTitle: now.title,
      MPMediaItemPropertyArtist: now.artist,
      MPMediaItemPropertyAlbumTitle: now.album,
      MPNowPlayingInfoPropertyElapsedPlaybackTime: position,
      MPNowPlayingInfoPropertyPlaybackRate: playing ? 1.0 : 0.0,
    ]
    if duration > 0 { i[MPMediaItemPropertyPlaybackDuration] = duration }
    if let path = now.cover {
      if art?.path != path { fetchArt(path) }
      if let image = art?.image { i[MPMediaItemPropertyArtwork] = image }
    }
    MPNowPlayingInfoCenter.default().nowPlayingInfo = i
    log("\(playing ? "playing" : ended ? "ended" : "paused") row \(row) at \(Int(position * 1000)) ms")
  }

  /// A cover can be thousands of pixels wide; the lock screen needs far fewer.
  private func fetchArt(_ path: String) {
    art = (path, nil)
    DispatchQueue.global(qos: .userInitiated).async {
      guard let file = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil),
        let small = CGImageSourceCreateThumbnailAtIndex(file, 0, [
          kCGImageSourceCreateThumbnailFromImageAlways: true,
          kCGImageSourceCreateThumbnailWithTransform: true,
          kCGImageSourceThumbnailMaxPixelSize: 800,
        ] as [CFString: Any] as CFDictionary)
      else { return }
      let image = UIImage(cgImage: small)
      let made = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
      DispatchQueue.main.async {
        guard self.art?.path == path else { return }
        self.art = (path, made)
        self.show()
      }
    }
  }

  private func seconds(_ t: CMTime) -> Double { t.isNumeric ? max(0, t.seconds) : 0 }

  private func log(_ s: String) { NSLog("nplay: %@", s) }
}
