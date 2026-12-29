import AppKit
import SwiftTerm

extension Kuro: NSSearchFieldDelegate {
  func run(_ value: Int) {
    let item = NSMenuItem()
    item.tag = value
    action(item)
  }
  func dismissPalette() {
    guard let palette else { return }
    palette.removeFromSuperview()
    self.palette = nil
    search = nil
    _ = win.makeFirstResponder(active.console)
  }
  func togglePalette() {
    if palette != nil {
      dismissPalette()
      return
    }
    if drawer != nil { settings() }
    let height = min(390, body.bounds.height - 24)
    let v = SheetContent(
      frame: NSRect(
        x: (body.bounds.width - 500) / 2, y: body.bounds.height - height - 12, width: 500,
        height: height))
    v.autoresizingMask = [.minXMargin, .maxXMargin, .minYMargin]
    v.wantsLayer = true
    v.layer?.cornerRadius = 13
    v.layer?.backgroundColor = theme[1].cgColor
    v.layer?.borderWidth = 1
    v.layer?.borderColor = theme[6].cgColor
    let field = NSSearchField(frame: NSRect(x: 14, y: 14, width: 472, height: 28))
    field.placeholderString = "Команда, тема или оболочка…"
    field.delegate = self
    v.addSubview(field)
    win.contentView!.addSubview(v)
    palette = v
    search = field
    selected = 0
    filterPalette()
    _ = win.makeFirstResponder(field)
  }
  func controlTextDidChange(_ obj: Notification) {
    selected = 0
    filterPalette()
  }
  func filterPalette() {
    guard let palette else { return }
    var all = [
      ("Новая вкладка    ⌘T", 1), ("Разделить справа    ⌘D", 3), ("Разделить снизу    ⇧⌘D", 4),
      ("Поиск по выводу    ⌘F", 16), ("Настройки    ⌘,", 9), ("Переименовать вкладку", 7),
      ("Очистить экран", 32), ("Увеличить шрифт", 20), ("Уменьшить шрифт", 21),
      ("Сбросить размер шрифта", 22), ("Открыть config.toml", 31),
      ("Kuro · Anta Cobalt — Fastfetch + Starship", 33),
    ]
    for (i, shell) in shells.enumerated() {
      all.append(("Запустить " + (shell as NSString).lastPathComponent, 10 + i))
    }
    for (i, t) in palettes.enumerated() { all.append(("Тема   ·   " + t.name, 40 + i)) }
    for (i, m) in modes.enumerated() { all.append(("Фон   ·   " + m, 50 + i)) }
    let query = search?.stringValue ?? ""
    choices = all.filter { query.isEmpty || $0.0.localizedCaseInsensitiveContains(query) }
    palette.subviews.filter { $0 !== search }.forEach { $0.removeFromSuperview() }
    let count = max(1, Int((palette.bounds.height - 54) / 32))
    let start = max(0, selected - count + 1)
    for (i, opt) in choices.dropFirst(start).prefix(count).enumerated() {
      let b = NSButton(title: "    " + opt.0, target: self, action: #selector(pick(_:)))
      b.frame = NSRect(x: 14, y: 48 + i * 32, width: 472, height: 30)
      b.tag = opt.1
      b.isBordered = false
      b.alignment = .left
      b.wantsLayer = true
      b.layer?.cornerRadius = 6
      b.contentTintColor = theme[3]
      if i + start == selected { b.layer?.backgroundColor = theme[8].cgColor }
      palette.addSubview(b)
    }
    if choices.isEmpty {
      let l = NSTextField(labelWithString: "Ничего не найдено")
      l.frame = NSRect(x: 20, y: 60, width: 400, height: 20)
      palette.addSubview(l)
    }
  }
  @objc func pick(_ sender: NSButton) {
    dismissPalette()
    run(sender.tag)
  }
  func direction(_ key: UInt16) {
    func center(_ p: Pane) -> CGPoint {
      p.convert(NSPoint(x: p.bounds.midX, y: p.bounds.midY), to: nil)
    }
    let start = center(active)
    let options = current.panes.compactMap { p -> (Pane, CGFloat)? in
      let x = center(p).x - start.x
      let y = center(p).y - start.y
      let forward = key == 123 ? -x : key == 124 ? x : key == 125 ? -y : y
      return forward > 1 ? (p, forward + 2 * abs(key <= 124 ? y : x)) : nil
    }
    if let target = options.min(by: { $0.1 < $1.1 }) {
      _ = win.makeFirstResponder(target.0.console)
    }
  }
  func handle(_ e: NSEvent) -> Bool {
    guard e.window === win, win.attachedSheet == nil, current != nil else { return false }
    let flags = e.modifierFlags.intersection([.command, .option, .control, .shift])
    if e.type != .keyDown {
      if let palette, !palette.frame.contains(e.locationInWindow) {
        dismissPalette()
        return true
      }
      guard
        let p = current.panes.first(where: {
          $0.console.bounds.contains($0.console.convert(e.locationInWindow, from: nil))
        }),
        drawer?.frame.contains(e.locationInWindow) != true, palette == nil
      else { return false }
      if e.type == .rightMouseDown && flags.isEmpty && p.atShell() {
        _ = win.makeFirstResponder(p.console)
        if p.console.selectionActive { p.console.copy(self) } else { p.console.paste(self) }
        return true
      }
      if flags == .control { return openTarget(p, e.locationInWindow) }
      return false
    }
    let k = e.keyCode
    if palette != nil {
      switch k {
      case 53: dismissPalette()
      case 125, 126:
        if !choices.isEmpty {
          selected = (selected + choices.count + (k == 125 ? 1 : -1)) % choices.count
          filterPalette()
        }
      case 36, 76:
        if choices.indices.contains(selected) {
          let n = choices[selected].1
          dismissPalette()
          run(n)
        }
      default: return false
      }
      return true
    }
    if let field = titleEditor {
      if k == 53 {
        titleEditor = nil
        field.removeFromSuperview()
        _ = win.makeFirstResponder(active.console)
        return true
      }
      if k == 36 || k == 76 {
        commitTitle(field)
        return true
      }
      return false
    }
    if k == 53 && drawer != nil {
      settings()
      return true
    }
    guard win.firstResponder === active.console else { return false }
    let p = active
    if flags == [.control, .shift] {
      switch k {
      case 8: p.console.copy(self)
      case 9: p.console.paste(self)
      case 35: togglePalette()
      case 3: run(16)
      case 17: newTab()
      case 13: close(p)
      default: return false
      }
      return true
    }
    if flags == .control {
      if k == 8 && p.console.selectionActive {
        p.console.copy(self)
        return true
      }
      if k == 43 {
        settings()
        return true
      }
      if let i = [18, 19, 20, 21, 23, 22, 26, 28, 25].firstIndex(of: Int(k)) {
        run(1000 + i)
        return true
      }
      if let i = [24, 27, 29].firstIndex(of: Int(k)) {
        run(20 + i)
        return true
      }
    }
    if flags == [.option, .shift] && [1, 2].contains(k) {
      split(vertical: k == 2)
      return true
    }
    if flags == .option && (123...126).contains(k) {
      direction(k)
      return true
    }
    if !p.console.hasMarkedText() {
      if (flags.isEmpty && [48, 124, 119].contains(k)) || (flags == .control && k == 124) {
        if p.accept(k, word: flags == .control) { return true }
      }
      if [36, 76].contains(k), flags.isEmpty, look.suggest, let cmd = p.commandLine()?.0 {
        history[p.shellName, default: Suggestions()].record(cmd)
      }
    }
    p.suggestion = nil
    p.decoration.clear()
    p.schedule()
    return false
  }
  func openTarget(_ p: Pane, _ point: NSPoint) -> Bool {
    let c = p.console
    let r = c.caretFrame
    let pos = c.convert(point, from: nil)
    guard r.height > 0, r.width > 0 else { return false }
    let row = Int((c.bounds.height - pos.y) / r.height)
    let col = Int(pos.x / r.width)
    guard let line = c.visibleRowsText(row..<(row + 1)).first, col >= 0, col < line.count else {
      return false
    }
    let a = line.prefix(col).reversed().prefix(while: { !$0.isWhitespace }).reversed()
    let b = line.dropFirst(col).prefix(while: { !$0.isWhitespace })
    let token = (String(a) + String(b)).trimmingCharacters(
      in: CharacterSet(charactersIn: "<>()[]'\",;"))
    if let url = URL(string: token), ["http", "https"].contains(url.scheme?.lowercased() ?? "") {
      return NSWorkspace.shared.open(url)
    }
    guard !token.isEmpty else { return false }
    let file = URL(
      fileURLWithPath: (token as NSString).expandingTildeInPath,
      relativeTo: URL(fileURLWithPath: p.folder, isDirectory: true))
    guard FileManager.default.fileExists(atPath: file.path) else { return false }
    NSWorkspace.shared.activateFileViewerSelecting([file])
    return true
  }
}
