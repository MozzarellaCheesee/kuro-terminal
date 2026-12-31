import AppKit
import ImageIO
import SwiftTerm

let modes = ["Acrylic", "Mica", "Tabbed", "Solid"]
let swatches = [0x2b5cff, 0xd13862, 0xcba6f7, 0xf38ba8, 0x00e5a0, 0xff6b3d]
struct Look {
  var mode = 0, cursor = 0, accent: Int?
  var opacity: CGFloat = 0.88, imageOpacity: CGFloat = 0.22, paddingY: CGFloat = 14
  var spacing: CGFloat = 1.0, profile = false
  var blink = true, glow = true, suggest = true
  var image = "", font = ""
  var style: CursorStyle {
    (blink
      ? [CursorStyle.blinkBar, .blinkBlock, .blinkUnderline]
      : [.steadyBar, .steadyBlock, .steadyUnderline])[cursor]
  }
}

@MainActor final class Backdrop {
  let blur = NSVisualEffectView()
  let tint = NSView(), wallpaper = NSView()
  var path = ""
  var ticket = 0
  func mount(_ win: NSWindow) {
    win.isOpaque = false
    win.backgroundColor = .clear
    blur.blendingMode = .behindWindow
    blur.state = .active
    let v = win.contentView!
    for layer in [blur, tint, wallpaper] {
      layer.frame = v.bounds
      layer.autoresizingMask = [.width, .height]
      layer.wantsLayer = true
      v.addSubview(layer)
    }
    wallpaper.layer?.contentsGravity = .resizeAspectFill
    wallpaper.layer?.masksToBounds = true
  }
  func update(_ look: Look, _ theme: Theme) {
    blur.isHidden = look.mode == 3 || look.opacity >= 1
    blur.material =
      [NSVisualEffectView.Material.hudWindow, .underWindowBackground, .sidebar, .windowBackground][
        look.mode]
    tint.layer?.backgroundColor =
      theme[0].withAlphaComponent(look.mode == 3 ? 1 : look.opacity).cgColor
    wallpaper.alphaValue = look.imageOpacity
    guard look.image != path else { return }
    path = look.image
    ticket += 1
    wallpaper.layer?.contents = nil
    guard !path.isEmpty else { return }
    let url = URL(fileURLWithPath: (path as NSString).expandingTildeInPath)
    let id = ticket
    DispatchQueue.global(qos: .userInitiated).async {
      guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
        let image = CGImageSourceCreateThumbnailAtIndex(
          source, 0,
          [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 3072,
            kCGImageSourceShouldCacheImmediately: true,
          ] as CFDictionary)
      else { return }
      DispatchQueue.main.async { [weak self = self] in
        guard let self, self.ticket == id else { return }
        self.wallpaper.layer?.contents = image
      }
    }
  }
}

@MainActor final class SettingsFile {
  let url: URL
  var last = ""
  var baseline = [String: String]()
  var watchers = [DispatchSourceFileSystemObject]()
  var pending: DispatchWorkItem?
  init(test: Bool) {
    let dir =
      test
      ? FileManager.default.temporaryDirectory.appendingPathComponent(
        "kuro-tests-" + UUID().uuidString)
      : FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".config/kuro")
    url = dir.appendingPathComponent("config.toml")
  }
  func watch(_ callback: @escaping () -> Void) {
    watchers.forEach { $0.cancel() }
    watchers.removeAll()
    for path in [url.deletingLastPathComponent().path, url.path] {
      let fd = open(path, O_EVTONLY)
      guard fd >= 0 else { continue }
      let s = DispatchSource.makeFileSystemObjectSource(
        fileDescriptor: fd, eventMask: [.write, .rename, .delete], queue: .main)
      s.setCancelHandler { Darwin.close(fd) }
      s.setEventHandler { [weak self] in
        guard let self else { return }
        self.pending?.cancel()
        let work = DispatchWorkItem { [weak self] in
          guard let self else { return }
          self.watch(callback)
          callback()
        }
        self.pending = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.12, execute: work)
      }
      watchers.append(s)
      s.resume()
    }
  }
  // Edit top-level scalar fields only. Leave unrelated keys and tables in place.
  func fields(_ raw: String) -> [String: String] {
    var values = [String: String]()
    for row in raw.components(separatedBy: "\n") {
      let line = row.trimmingCharacters(in: .whitespaces)
      if line.hasPrefix("[") { break }
      if line.hasPrefix("#") { continue }
      guard let eq = line.firstIndex(of: "=") else { continue }
      let key = line[..<eq].trimmingCharacters(in: .whitespaces)
      let val = line[line.index(after: eq)...].trimmingCharacters(in: .whitespaces)
      if val.first == "\"" {
        if let end = val.lastIndex(of: "\""), end != val.startIndex,
          let str = try? JSONDecoder().decode(String.self, from: Data(val[...end].utf8))
        {
          values[key] = str
        }
      } else if val.first == "'", let end = val.lastIndex(of: "'"), end != val.startIndex {
        values[key] = String(val[val.index(after: val.startIndex)..<end])
      } else {
        values[key] = val.prefix(while: { $0 != "#" }).trimmingCharacters(in: .whitespaces)
      }
    }
    return values
  }
  func save(_ pairs: [(String, String)]) throws {
    let dir = url.deletingLastPathComponent()
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let raw =
      FileManager.default.fileExists(atPath: url.path)
      ? try String(contentsOf: url, encoding: .utf8) : ""
    guard raw == last else { return }
    var lines = raw.isEmpty ? ["# Kuro · macOS"] : raw.components(separatedBy: "\n")
    var end =
      lines.firstIndex(where: { $0.trimmingCharacters(in: .whitespaces).hasPrefix("[") })
      ?? lines.count
    // Never normalize unrelated fields, including malformed values, on a UI edit.
    for (key, value) in pairs where baseline[key] != value {
      let row = key + " = " + value
      if let n = lines[..<end].firstIndex(where: {
        $0.prefix(while: { $0 != "=" }).trimmingCharacters(in: .whitespaces) == key
      }) {
        lines[n] = row
      } else {
        lines.insert(row, at: end)
        end += 1
      }
    }
    let text = lines.joined(separator: "\n")
    if text != raw {
      try text.write(to: url, atomically: true, encoding: .utf8)
      last = text
    }
    baseline = Dictionary(uniqueKeysWithValues: pairs)
  }
}

extension Kuro {
  private func parseHexColor(_ hex: String) -> Int? {
    guard hex.utf8.count == 7, hex.first == "#",
      hex.dropFirst().allSatisfy({ $0.isHexDigit && $0.isASCII }) else { return nil }
    return Int(hex.dropFirst(), radix: 16)
  }
  func customTheme(_ raw: String, base: Theme) -> Theme? {
    guard let table = raw.range(of: "[custom_palette]") else { return nil }
    let block = String(raw[table.upperBound...]).components(separatedBy: "\n[").first ?? ""
    let fields = config.fields(block)
    var colors = base.values
    let keys = [
      "background", "surface", "surface_hover", "foreground", "muted", "accent", "accent_bright",
      "cursor", "selection", "border",
    ]
    for (i, key) in keys.enumerated() {
      if let text = fields[key], let c = parseHexColor(text) { colors[i] = c }
    }
    if let a = block.range(of: "ansi"), let b = block[a.upperBound...].firstIndex(of: "["),
      let end = block[b...].firstIndex(of: "]")
    {
      let values = block[b...end].split(separator: "\"").compactMap { parseHexColor(String($0)) }
      if values.count == 16 { colors.replaceSubrange(10..., with: values) }
    }
    return Theme(fields["name"] ?? "Custom", colors)
  }
  func settingsPairs() -> [(String, String)] {
    let encoder = JSONEncoder()
    encoder.outputFormatting = .withoutEscapingSlashes
    func q(_ s: String) -> String { String(decoding: try! encoder.encode(s), as: UTF8.self) }
    let accent = look.accent.map { String(format: "#%06x", $0) } ?? ""
    return [
        ("theme", q(palettes[themeIndex].name)), ("use_custom_palette", String(customEnabled)),
        ("accent_override", q(accent)), ("backdrop", q(modes[look.mode].lowercased())),
        ("opacity", String(Double(look.opacity))), ("font_size", String(Double(size))),
        ("font_family", q(look.font)),
        ("line_height", String(Double(look.spacing))), ("kuro_profile", String(look.profile)),
        ("padding_x", String(Double(padding))), ("padding_y", String(Double(look.paddingY))),
        ("cursor_style", q(["beam", "block", "underline"][look.cursor])),
        ("cursor_blink", String(look.blink)),
        ("cursor_glow", String(look.glow)), ("background_image", q(look.image)),
        ("background_image_opacity", String(Double(look.imageOpacity))),
        ("default_profile", q((shells[preferred] as NSString).lastPathComponent)),
        ("autosuggestions", String(look.suggest)),
    ]
  }
  func saveConfig() {
    do {
      try config.save(settingsPairs())
    } catch { NSLog("Kuro config: %@", error.localizedDescription) }
  }
  func loadConfig() {
    guard let raw = try? String(contentsOf: config.url, encoding: .utf8), raw != config.last else {
      return
    }
    config.last = raw
    let v = config.fields(raw)
    func number(_ k: String, _ old: CGFloat, _ lo: CGFloat, _ hi: CGFloat) -> CGFloat {
      guard let value = Double(v[k] ?? ""), value.isFinite else { return old }
      return min(hi, max(lo, CGFloat(value)))
    }
    themeIndex = palettes.firstIndex(where: { $0.name == v["theme"] }) ?? themeIndex
    custom = customTheme(raw, base: palettes[themeIndex])
    customEnabled = v["use_custom_palette"].flatMap(Bool.init) ?? true
    if let hex = v["accent_override"] {
      look.accent = parseHexColor(hex)
    }
    look.mode =
      modes.firstIndex(where: { $0.lowercased() == v["backdrop"]?.lowercased() }) ?? look.mode
    look.opacity = number("opacity", look.opacity, 0.35, 1)
    size = number("font_size", size, 8, 40)
    look.spacing = number("line_height", look.spacing, 1, 1.8)
    look.profile = v["kuro_profile"].flatMap(Bool.init) ?? look.profile
    look.font = v["font_family"] ?? look.font
    padding = number("padding_x", padding, 0, 40)
    look.paddingY = number("padding_y", look.paddingY, 0, 40)
    look.image = v["background_image"] ?? look.image
    look.imageOpacity = number("background_image_opacity", look.imageOpacity, 0, 1)
    look.cursor =
      ["beam", "block", "underline"].firstIndex(of: v["cursor_style"] ?? "") ?? look.cursor
    look.blink = v["cursor_blink"].flatMap(Bool.init) ?? look.blink
    look.glow = v["cursor_glow"].flatMap(Bool.init) ?? look.glow
    look.suggest = v["autosuggestions"].flatMap(Bool.init) ?? look.suggest
    preferred =
      shells.firstIndex(where: { ($0 as NSString).lastPathComponent == v["default_profile"] })
      ?? preferred
    config.baseline = Dictionary(uniqueKeysWithValues: settingsPairs())
    if current != nil {
      apply(save: false)
      if drawer != nil { buildDrawer() }
    }
  }
  func setupConfig() {
    look.paddingY = padding
    if FileManager.default.fileExists(atPath: config.url.path) {
      loadConfig()
    } else {
      saveConfig()
    }
    config.watch { [weak self] in self?.loadConfig() }
  }
}
