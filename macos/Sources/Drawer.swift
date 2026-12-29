import AppKit
import UniformTypeIdentifiers

final class SheetContent: NSView { override var isFlipped: Bool { true } }
extension Kuro {
  func settings() {
    dismissPalette()
    if let drawer {
      drawer.removeFromSuperview()
      self.drawer = nil
      _ = win.makeFirstResponder(active.console)
      return
    }
    let v = NSScrollView(
      frame: NSRect(x: body.bounds.width - 315, y: 0, width: 315, height: body.bounds.height))
    v.hasVerticalScroller = true
    v.autohidesScrollers = true
    v.scrollerStyle = .overlay
    v.autoresizingMask = [.minXMargin, .height]
    v.wantsLayer = true
    drawer = v
    win.contentView!.addSubview(v)
    buildDrawer()
    if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
      let slide = CABasicAnimation(keyPath: "transform.translation.x")
      slide.fromValue = 315
      slide.toValue = 0
      slide.timingFunction = CAMediaTimingFunction(name: .easeOut)
      slide.duration = 0.18
      v.layer?.add(slide, forKey: "slide")
    }
  }
  func buildDrawer() {
    guard let scroll = drawer as? NSScrollView else { return }
    let offset = scroll.contentView.bounds.origin
    let t = theme
    scroll.backgroundColor = t[1]
    scroll.layer?.borderColor = t[9].cgColor
    scroll.layer?.borderWidth = 1
    let v = SheetContent(frame: NSRect(x: 0, y: 0, width: 315, height: 660))
    func label(_ name: String, _ y: Int, _ header: Bool = false) {
      let l = NSTextField(labelWithString: name)
      l.frame = NSRect(x: 16, y: y, width: 275, height: 21)
      l.textColor = header ? t[3] : t[4].blended(withFraction: 0.36, of: t[3])
      l.font = .systemFont(ofSize: header ? 15 : 12, weight: header ? .semibold : .medium)
      v.addSubview(l)
    }
    @discardableResult func btn(
      _ text: String, _ tag: Int, _ x: Int, _ y: Int, _ w: Int, _ on: Bool = false
    ) -> NSButton {
      let b = NSButton(title: text, target: self, action: #selector(adjust(_:)))
      b.frame = NSRect(x: x, y: y, width: w, height: 24)
      b.tag = tag
      b.isBordered = false
      b.wantsLayer = true
      b.layer?.cornerRadius = 6
      b.layer?.backgroundColor = (on ? t[5].blended(withFraction: 0.57, of: t[1])! : t[0]).cgColor
      b.layer?.borderColor = t[6].cgColor
      b.layer?.borderWidth = on ? 1 : 0
      b.contentTintColor = t[3]
      b.font = .systemFont(ofSize: 12, weight: .medium)
      b.cell?.lineBreakMode = .byTruncatingMiddle
      v.addSubview(b)
      return b
    }
    label("Kuro   /   Настройки", 15, true)
    btn("×", 99, 270, 11, 26)
    label("ТЕМА", 45)
    for (i, p) in palettes.enumerated() {
      let y = 64 + i * 27
      let b = btn("        " + p.name, 100 + i, 16, y, 282, i == themeIndex)
      b.alignment = .left
      let dot = CALayer()
      dot.frame = CGRect(x: 10, y: 7, width: 10, height: 10)
      dot.cornerRadius = 5
      dot.backgroundColor = p[5].cgColor
      b.layer?.addSublayer(dot)
    }
    label("АКЦЕНТ", 234)
    for (i, color) in swatches.enumerated() {
      let b = btn("", 110 + i, 83 + 27 * i, 229, 24)
      b.layer?.cornerRadius = 12
      b.layer?.backgroundColor = Theme("", [color])[0].cgColor
      b.layer?.borderWidth = look.accent == color ? 2 : 0
      b.layer?.borderColor = t[3].cgColor
      b.setAccessibilityLabel(String(format: "#%06x", color))
    }
    btn("Авто", 116, 248, 229, 50, look.accent == nil)
    label("ФОН", 264)
    for (i, name) in modes.enumerated() { btn(name, 120 + i, 16 + 72 * i, 283, 66, i == look.mode) }
    func step(_ s: String, _ y: Int, _ val: String, _ n: Int) {
      label(s, y + 4)
      btn("−", n, 164, y, 27)
      let l = NSTextField(labelWithString: val)
      l.frame = NSRect(x: 192, y: y + 3, width: 76, height: 20)
      l.alignment = .center
      l.textColor = t[3]
      l.font = .monospacedDigitSystemFont(ofSize: 13, weight: .medium)
      v.addSubview(l)
      btn("+", n + 1, 271, y, 27)
    }
    step("Непрозрачность", 316, "\(Int((look.opacity*100).rounded()))%", 130)
    step("Кегль", 346, String(format: "%.1f pt", size), 132)
    step("Отступы", 376, "\(Int(padding)) pt", 134)
    label("Шрифт", 410)
    let font = NSPopUpButton(frame: NSRect(x: 92, y: 404, width: 208, height: 28))
    font.addItems(withTitles: ["Системный моно"] + Array(fonts.dropFirst()))
    font.selectItem(at: fonts.firstIndex(of: look.font) ?? 0)
    font.target = self
    font.action = #selector(selectFont(_:))
    v.addSubview(font)
    label("ОБОИ", 439)
    let image = btn(
      look.image.isEmpty ? "Выбрать изображение…" : (look.image as NSString).lastPathComponent, 140,
      16, 458, 210)
    image.toolTip = look.image
    btn("Убрать", 141, 230, 458, 68)
    step("Видимость обоев", 488, "\(Int((look.imageOpacity*100).rounded()))%", 136)
    label("КУРСОР", 521)
    btn(["Линия", "Блок", "Черта"][look.cursor], 150, 16, 540, 84)
    btn("Мигание", 151, 105, 540, 90, look.blink)
    btn("Свечение", 152, 200, 540, 98, look.glow)
    btn("Автоподсказки  ·  " + (look.suggest ? "вкл" : "выкл"), 153, 16, 571, 282, look.suggest)
    label("ОБОЛОЧКА ПО УМОЛЧАНИЮ", 604)
    let w = 288 / shells.count
    for (i, shell) in shells.enumerated() {
      btn((shell as NSString).lastPathComponent, 160 + i, 16 + i * w, 624, w - 6, i == preferred)
    }
    btn("Профиль Kuro при запуске zsh", 171, 16, 655, 282, look.profile)
    step("Интерлиньяж", 686, String(format: "%.2f", look.spacing), 138)
    btn("Открыть config.toml", 170, 16, 719, 282)
    v.frame.size.height = max(scroll.bounds.height, 755)
    scroll.documentView = v
    scroll.contentView.scroll(to: offset)
    scroll.reflectScrolledClipView(scroll.contentView)
  }
  @objc func selectFont(_ sender: NSPopUpButton) {
    guard fonts.indices.contains(sender.indexOfSelectedItem) else { return }
    look.font = fonts[sender.indexOfSelectedItem]
    apply()
  }
  func editConfig() {
    if !FileManager.default.fileExists(atPath: config.url.path) {
      config.last = ""
      saveConfig()
    }
    NSWorkspace.shared.open(
      [config.url], withApplicationAt: URL(fileURLWithPath: "/System/Applications/TextEdit.app"),
      configuration: NSWorkspace.OpenConfiguration(), completionHandler: nil)
  }
  @objc func adjust(_ sender: NSButton) {
    let n = sender.tag
    let d: CGFloat = n % 2 == 0 ? -1 : 1
    switch n {
    case 99:
      settings()
      return
    case 100...105:
      customEnabled = false
      themeIndex = n - 100
    case 110...115: look.accent = swatches[n - 110]
    case 116: look.accent = nil
    case 120...123: look.mode = n - 120
    case 130, 131: look.opacity = min(1, max(0.35, look.opacity + d * 0.01))
    case 132, 133: size = min(40, max(8, size + d * 0.5))
    case 134, 135:
      padding = min(40, max(0, padding + d))
      look.paddingY = padding
    case 136, 137: look.imageOpacity = min(1, max(0, look.imageOpacity + d * 0.01))
    case 138, 139: look.spacing = min(1.8, max(1, look.spacing + 0.05 * d))
    case 140:
      let panel = NSOpenPanel()
      panel.allowedContentTypes = [.png, .jpeg, .heic, .tiff, .webP, .gif]
      panel.beginSheetModal(for: win) { [weak self] result in
        guard let self, result == .OK, let url = panel.url else { return }
        self.look.image = url.path
        self.background.path = ""
        self.apply()
        self.buildDrawer()
      }
      return
    case 141: look.image = ""
    case 150: look.cursor = (look.cursor + 1) % 3
    case 151: look.blink.toggle()
    case 152: look.glow.toggle()
    case 153: look.suggest.toggle()
    case 160...163: preferred = n - 160
    case 171: look.profile.toggle()
    case 170:
      editConfig()
      return
    default: return
    }
    apply()
    buildDrawer()
  }
}
