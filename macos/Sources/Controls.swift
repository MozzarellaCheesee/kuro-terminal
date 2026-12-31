import AppKit
import SwiftTerm

final class Pill: NSButton {
  private var hoverArea: NSTrackingArea?
  override func updateTrackingAreas() {
    super.updateTrackingAreas()
    if let hoverArea { removeTrackingArea(hoverArea) }
    let area = NSTrackingArea(
      rect: bounds, options: [.activeInKeyWindow, .mouseEnteredAndExited, .inVisibleRect],
      owner: self)
    addTrackingArea(area)
    hoverArea = area
  }
  override func mouseEntered(with event: NSEvent) {
    layer?.borderWidth = 1
    layer?.opacity = 0.85
  }
  override func mouseExited(with event: NSEvent) {
    layer?.borderWidth = state == .on ? 1 : 0
    layer?.opacity = 1
  }
}
extension Kuro {
  func refresh() {
    let t = theme
    bar.layer?.backgroundColor = t[0].cgColor
    active.schedule()
    bar.subviews.forEach { $0.removeFromSuperview() }
    for p in current.panes {
      if p !== active { p.decoration.clear() }
      p.layer?.borderWidth = current.panes.count > 1 && p === active ? 1 : 0
      p.layer?.borderColor = t[6].cgColor
    }
    let w = bar.bounds.width
    func button(
      _ title: String, _ x: CGFloat, _ width: CGFloat, _ tag: Int, _ on: Bool = false,
      _ icon: String? = nil
    ) {
      let b = Pill(title: title, target: self, action: #selector(action(_:)))
      b.frame = NSRect(x: x, y: 6, width: width, height: 30)
      b.tag = tag
      b.state = on ? .on : .off
      b.isBordered = false
      b.focusRingType = .none
      b.font = .systemFont(ofSize: 13, weight: .medium)
      b.wantsLayer = true
      b.layer?.cornerRadius = 8
      b.layer?.backgroundColor = (on ? t[2] : t[1]).cgColor
      b.layer?.borderWidth = on ? 1 : 0
      b.layer?.borderColor = t[5].cgColor
      b.contentTintColor = on ? t[3] : t[6]
      b.toolTip = title
      b.cell?.lineBreakMode = .byTruncatingTail
      if let icon {
        b.image = NSImage(systemSymbolName: icon, accessibilityDescription: title)
        b.imagePosition = .imageOnly
      }
      bar.addSubview(b)
    }
    let capacity = max(1, Int((w - 355) / 108))
    let index = tabs.firstIndex(where: { $0 === current }) ?? 0
    let first = max(0, index - capacity + 1)
    let end = min(first + capacity, tabs.count)
    let width = min(158, floor((w - 355) / CGFloat(max(1, end - first))))
    button("Kuro · Anta Cobalt", 10, 31, 33, false, "terminal")
    var x: CGFloat = 49
    for i in first..<end {
      let tab = tabs[i]
      button(
        tab.name ?? (tab.active.kuroProfile && tab.active.shellName == "zsh" ? "●  Kuro" : "●  " + tab.active.shellName), x,
        width - 32, 1000 + i, tab === current)
      button("Закрыть панель", x + width - 30, 24, 100000 + i, false, "xmark")
      if tab === current {
        let line = NSView(frame: NSRect(x: x + 9, y: 5, width: width - 48, height: 2))
        line.wantsLayer = true
        line.layer?.backgroundColor = t[6].cgColor
        bar.addSubview(line)
        if lastActiveTab != ObjectIdentifier(tab),
          !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        {
          let effect = CABasicAnimation(keyPath: "transform.scale.x")
          effect.fromValue = 0.1
          effect.toValue = 1
          effect.duration = 0.18
          effect.timingFunction = CAMediaTimingFunction(name: .easeOut)
          line.layer?.add(effect, forKey: "select")
        }
        lastActiveTab = ObjectIdentifier(tab)
      }
      x += width
    }
    button("Новая вкладка", x, 30, 1, false, "plus")
    button("zsh", w - 271, 54, 10, active.shellName == "zsh")
    button("bash", w - 213, 54, 11, active.shellName == "bash")
    button("Разделить справа", w - 126, 34, 3, false, "rectangle.split.2x1")
    button("Разделить снизу", w - 88, 34, 4, false, "rectangle.split.1x2")
    button("Настройки", w - 50, 36, 9, false, "gearshape")
  }
  func menus() {
    let root = NSMenu()
    func menu(_ title: String) -> NSMenu {
      let m = NSMenu(title: title)
      root.addItem(withTitle: title, action: nil, keyEquivalent: "").submenu = m
      return m
    }
    func add(
      _ m: NSMenu, _ title: String, _ key: String, _ tag: Int,
      _ flags: NSEvent.ModifierFlags = .command
    ) {
      let item = m.addItem(withTitle: title, action: #selector(action(_:)), keyEquivalent: key)
      item.keyEquivalentModifierMask = flags
      item.target = self
      item.tag = tag
    }
    let main = menu("Kuro")
    add(main, "Палитра команд…", "p", 30, [.command, .shift])
    add(main, "Открыть config.toml", "", 31)
    add(main, "Настройки…", ",", 9)
    main.addItem(
      withTitle: "Скрыть Kuro", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
    main.addItem(
      withTitle: "Завершить Kuro", action: #selector(NSApplication.terminate(_:)),
      keyEquivalent: "q")
    let m = menu("Сессия")
    add(m, "Новая вкладка", "t", 1)
    add(m, "Kuro · Anta Cobalt", "t", 33, [.command, .shift])
    for i in shells.indices {
      add(m, "Открыть " + (shells[i] as NSString).lastPathComponent, "", 10 + i)
    }
    add(m, "Закрыть панель", "w", 2)
    add(m, "Разделить справа", "d", 3)
    add(m, "Разделить снизу", "d", 4, [.command, .shift])
    add(m, "Следующая панель", "]", 5)
    add(m, "Предыдущая панель", "[", 6)
    add(m, "Переименовать вкладку…", "r", 7, [.command, .shift])
    add(m, "Следующая вкладка", "\t", 8, .control)
    add(m, "Предыдущая вкладка", "\t", 15, [.control, .shift])
    for i in 1...9 { add(m, "Вкладка \(i)", String(i), 999 + i) }
    let e = menu("Правка")
    for (s, key, sel) in [
      ("Копировать", "c", "copy:"), ("Вставить", "v", "paste:"),
      ("Выделить всё", "a", "selectAll:"), ("Вырезать", "x", "cut:"),
    ] {
      e.addItem(withTitle: s, action: NSSelectorFromString(sel), keyEquivalent: key)
    }
    add(e, "Найти…", "f", 16)
    add(e, "Очистить историю прокрутки", "k", 17)
    let v = menu("Вид")
    add(v, "Увеличить", "=", 20)
    add(v, "Уменьшить", "-", 21)
    add(v, "Исходный размер", "0", 22)
    let full = v.addItem(
      withTitle: "На весь экран", action: #selector(NSWindow.toggleFullScreen(_:)),
      keyEquivalent: "f")
    full.keyEquivalentModifierMask = [.control, .command]
    v.addItem(
      withTitle: "Свернуть", action: #selector(NSWindow.miniaturize(_:)), keyEquivalent: "m")
    let help = menu("Справка")
    NSApp.helpMenu = help
    NSApp.mainMenu = root
  }
  @objc func action(_ sender: AnyObject) {
    let tag = (sender as? NSButton)?.tag ?? (sender as? NSMenuItem)?.tag ?? -1
    switch tag {
    case 30: togglePalette()
    case 31: editConfig()
    case 33: newTab(0, profile: true)
    case 32: active.console.send([12])
    case 40...45:
      customEnabled = false
      themeIndex = tag - 40
      apply()
    case 50...53:
      look.mode = tag - 50
      apply()
    case 1: newTab()
    case 2: close(active)
    case 3, 4: split(vertical: tag == 3)
    case 5, 6:
      let list = current.panes
      let i = list.firstIndex(of: active) ?? 0
      _ = win.makeFirstResponder(list[(i + list.count + (tag == 5 ? 1 : -1)) % list.count].console)
    case 7: rename()
    case 8, 15:
      let i = tabs.firstIndex(where: { $0 === current }) ?? 0
      select(tabs[(i + tabs.count + (tag == 8 ? 1 : -1)) % tabs.count])
    case 9: settings()
    case 10...13: newTab(tag - 10)
    case 16:
      let item = NSMenuItem()
      item.tag = Int(NSFindPanelAction.showFindPanel.rawValue)
      active.console.performFindPanelAction(item)
    case 17: active.console.clearScrollback()
    case 20...22:
      size = tag == 22 ? 15 : min(40, max(9, size + (tag == 20 ? 1 : -1)))
      apply()
    case 100000...:
      if tabs.indices.contains(tag - 100000) { close(tabs[tag - 100000].active) }
    case 1000...:
      if tabs.indices.contains(tag - 1000) {
        select(tabs[tag - 1000])
        if sender is NSButton && NSApp.currentEvent?.clickCount == 2 { rename() }
      }
    default: break
    }
  }
  func rename() {
    guard let i = tabs.firstIndex(where: { $0 === current }),
      let b = bar.subviews.first(where: { ($0 as? NSButton)?.tag == 1000 + i })
    else { return }
    let field = NSTextField(string: current.name ?? active.shellName)
    field.frame = b.frame.insetBy(dx: 2, dy: 3)
    field.target = self
    field.action = #selector(commitTitle(_:))
    field.delegate = self
    bar.addSubview(field)
    titleEditor = field
    editingTab = current
    _ = win.makeFirstResponder(field)
  }
  @objc func commitTitle(_ sender: NSTextField) {
    guard sender === titleEditor else { return }
    let title = sender.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
    editingTab?.name = title.isEmpty ? nil : String(title.prefix(40))
    titleEditor = nil
    sender.removeFromSuperview()
    _ = win.makeFirstResponder(active.console)
    refresh()
  }
  func controlTextDidEndEditing(_ note: Notification) {
    guard let field = note.object as? NSTextField, field === titleEditor else { return }
    titleEditor = nil
    field.removeFromSuperview()
  }
  func apply(save: Bool = true) {
    if save { saveConfig() }
    background.update(look, theme)
    if !look.suggest {
      history.removeAll()
      historyLoading.removeAll()
    } else {
      for p in panes { loadHistory(p.shellName) }
    }
    if !test {
      defaults.set(themeIndex, forKey: "theme")
      defaults.set(size, forKey: "size")
      defaults.set(padding, forKey: "padding")
      defaults.set(shells[preferred], forKey: "shell")
    }
    panes.forEach { $0.apply(theme, size: size, padding: padding) }
    refresh()
  }
}
