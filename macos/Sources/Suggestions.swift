import AppKit
import CoreText
import SwiftTerm

struct Suggestions {
  static let builtins = [
    "git status", "git diff", "git add .", "git commit -m \"\"", "git push", "git pull",
    "git log --oneline -n 10", "cargo build --release", "cargo test", "cargo run", "ls -la", "ll",
    "lt", "fastfetch", "yazi", "yy", "btm", "rg ", "fd ", "z ", "clear", "code .", "npm run dev",
    "python3 ",
  ]
  private(set) var commands: [String]
  private var folded: [String]
  init(commands: [String] = Suggestions.builtins) {
    self.commands = commands
    folded = commands.map { $0.lowercased() }
  }
  static func safe(_ line: String) -> Bool {
    guard (2...240).contains(line.utf8.count), line.first != "#", line.first != " ",
      line.rangeOfCharacter(from: .controlCharacters) == nil,
      line.rangeOfCharacter(from: .illegalCharacters) == nil, !line.hasSuffix("\\")
    else { return false }
    let s = line.lowercased()
    return ![
      "password", "passwd", "secret", "token", "api_key", "api-key", "authorization", "bearer ",
      "private_key", "sk-", "ghp_", "://",
    ].contains(where: s.contains)
  }
  static func read(_ url: URL) -> [String] {
    guard let file = try? FileHandle(forReadingFrom: url) else { return [] }
    defer { try? file.close() }
    guard let size = try? file.seekToEnd() else { return [] }
    let offset = size > 1_048_576 ? size - 1_048_576 : 0
    try? file.seek(toOffset: offset)
    guard let data = try? file.read(upToCount: 1_048_576) else { return [] }
    var result = [String]()
    var seen = Set<String>()
    for part in data.split(separator: 10).dropFirst(offset == 0 ? 0 : 1).reversed() {
      guard var s = String(data: part, encoding: .utf8) else { continue }
      if s.hasPrefix(": "), let sep = s.firstIndex(of: ";") {
        s = String(s[s.index(after: sep)...])
      }
      if safe(s), seen.insert(s).inserted { result.append(s) }
      if result.count >= 3500 { break }
    }
    return result
  }
  mutating func record(_ command: String) {
    guard Self.safe(command) else { return }
    if let i = commands.firstIndex(of: command) {
      commands.remove(at: i)
      folded.remove(at: i)
    }
    folded.insert(command.lowercased(), at: 0)
    commands.insert(command, at: 0)
    if commands.count > 4000 {
      commands.removeLast(commands.count - 4000)
      folded.removeLast(folded.count - 4000)
    }
  }
  func suffix(_ prefix: String) -> String? {
    guard !prefix.isEmpty, prefix.first != " ", prefix.utf8.count <= 200 else { return nil }
    let n = prefix.utf8.count
    let lower = prefix.lowercased()
    func match(_ values: [String], _ key: String) -> Int? {
      values.firstIndex { $0.utf8.count > n && $0.utf8.starts(with: key.utf8) }
    }
    guard let idx = match(commands, prefix) ?? match(folded, lower) else { return nil }
    let candidate = commands[idx]
    let tail = String(candidate.dropFirst(prefix.count))
    return tail.isEmpty ? nil : tail
  }
  static func part(_ text: String) -> String {
    let n = text.prefix(while: { $0 == " " }).count
    return String(text.prefix(n) + text.dropFirst(n).prefix(while: { $0 != " " }))
  }
  static func prefix(_ line: String) -> String? {
    for mark in ["❯ ", "➜ ", "% ", "$ ", "# ", "> ", "❱ ", "➤ "] {
      if let end = line.range(of: mark)?.upperBound {
        let cmd = String(line[end...])
        if !cmd.isEmpty && cmd.first != " " { return cmd }
        return nil
      }
    }
    return nil
  }
}

// Render one baseline in terminal coordinates. CATextLayer lays out a paragraph
// and can clip the first line when fallback fonts change its line metrics.
final class HintView: NSView {
  private var line: CTLine?
  private var baseline: CGFloat = 0

  func show(_ suffix: String, in cell: NSRect, width: CGFloat, font: NSFont, color: NSColor) {
    let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
    let full = CTLineCreateWithAttributedString(
      NSAttributedString(string: suffix, attributes: attributes))
    let token = CTLineCreateWithAttributedString(
      NSAttributedString(string: "…", attributes: attributes))
    line = CTLineCreateTruncatedLine(full, width, .end, token)
    // Keep the baseline consistent with SwiftTerm CellGeometry.baselineOffset.
    let bottom = CTFontGetDescent(font) + CTFontGetLeading(font)
    let extra = max(0, cell.height - ceil(CTFontGetAscent(font) + bottom))
    let pad = ceil(font.pointSize * 0.3)
    baseline = pad + ceil(bottom) + floor(extra / 2)
    frame = NSRect(x: cell.minX, y: cell.minY - pad, width: width, height: cell.height + 2 * pad)
    isHidden = line == nil
    needsDisplay = true
  }
  override func draw(_ dirtyRect: NSRect) {
    guard let ctx = NSGraphicsContext.current?.cgContext else { return }
    ctx.clear(dirtyRect)
    guard let line else { return }
    ctx.textMatrix = .identity
    ctx.textPosition = CGPoint(x: 0, y: baseline)
    CTLineDraw(line, ctx)
  }
}

final class Decoration: NSView {
  override func hitTest(_ point: NSPoint) -> NSView? { nil }
  let glow = CALayer()
  let ghost = HintView(frame: .zero)
  override init(frame: NSRect) {
    super.init(frame: frame)
    wantsLayer = true
    layer?.masksToBounds = true
    layer?.addSublayer(glow)
    addSubview(ghost)
    glow.shadowOpacity = 1
    glow.shadowRadius = 5
    glow.shadowOffset = .zero
    glow.cornerRadius = 1.5
    ghost.isHidden = true
  }
  required init?(coder: NSCoder) { fatalError() }
  func clear() {
    ghost.isHidden = true
    glow.isHidden = true
  }
}

extension Pane {
  func observe() {
    console.setProcessOutputHandler { [weak self] in
      DispatchQueue.main.async { self?.schedule() }
    }
  }
  func schedule() {
    guard !scheduled, window != nil else { return }
    scheduled = true
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.012) { [weak self] in
      guard let self else { return }
      self.scheduled = false
      self.decorate()
    }
  }
  func atShell() -> Bool {
    let proc = console.process!
    return proc.running && proc.shellPid > 1 && tcgetpgrp(proc.childfd) == proc.shellPid
      && console.terminalInputStateSnapshot()?.isAlternateBuffer == false
      && (!console.canScroll || console.scrollPosition >= 1)
  }
  func commandLine() -> (String, Int)? {
    let r = console.caretFrame
    guard r.height > 0, r.width > 0, atShell() else { return nil }
    let row = Int(((console.bounds.height - r.maxY) / r.height).rounded())
    let col = Int((r.minX / r.width).rounded())
    guard row >= 0, col > 0, let text = console.visibleRowsText(row..<(row + 1)).first else {
      return nil
    }
    var used = 0
    var before = ""
    var gap = 0
    var hasFollowingText = false
    for ch in text {
      if used < col {
        before.append(ch)
        used += max(1, Int(wcwidth(Int32(ch.unicodeScalars.first!.value))))
      } else if ch == " " {
        gap += 1
      } else {
        if gap < 3 { return nil }
        hasFollowingText = true
        break
      }
    }
    if used < col { before += String(repeating: " ", count: col - used) }
    guard let prefix = Suggestions.prefix(before) else { return nil }
    return (prefix, hasFollowingText ? gap : Int.max)
  }
  func decorate() {
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    decoration.clear()
    suggestion = nil
    guard let host, host.look.suggest || host.look.glow, window?.firstResponder === console,
      host.test || window?.isKeyWindow == true,
      !console.selectionActive, atShell()
    else { return }
    let r = console.caretFrame
    guard r.height > 0 && r.width > 0 else { return }
    if host.look.glow {
      let c = host.theme[7]
      var frame = r
      if host.look.cursor == 0 { frame.size.width = 2 }
      if host.look.cursor == 2 { frame.size.height = 2 }
      let gl = decoration.glow
      gl.frame = frame
      gl.backgroundColor = c.withAlphaComponent(0.23).cgColor
      gl.shadowColor = c.cgColor
      gl.shadowPath = CGPath(rect: gl.bounds, transform: nil)
      gl.isHidden = false
    }
    guard host.look.suggest, let (prefix, gap) = commandLine(),
      let tail = host.history[shellName]?.suffix(prefix)
    else { return }
    let width = min(r.width * CGFloat(gap), console.bounds.width - r.minX - 5)
    guard width > r.width else { return }
    suggestion = (prefix, tail)
    decoration.ghost.show(
      tail, in: r, width: width, font: console.font, color: host.theme[4].withAlphaComponent(0.88))
  }
  func accept(_ key: UInt16, word: Bool) -> Bool {
    guard let (prefix, tail) = suggestion, let host, host.look.suggest,
      commandLine()?.0 == prefix, !console.selectionActive
    else { return false }
    if key == 48 && (prefix.hasSuffix(" ") || prefix.hasSuffix("/") || prefix.hasSuffix("\\")) {
      return false
    }
    decoration.clear()
    suggestion = nil
    console.send(txt: word ? Suggestions.part(tail) : tail)
    return true
  }
}
