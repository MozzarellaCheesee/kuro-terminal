import AppKit
import SwiftTerm

final class KuroWindow: NSWindow {
  var focus: ((Pane) -> Void)?
  override func makeFirstResponder(_ responder: NSResponder?) -> Bool {
    let ok = super.makeFirstResponder(responder)
    if ok, let c = responder as? Console, let p = c.superview as? Pane { focus?(p) }
    return ok
  }
}
final class Divider: NSSplitView {
  override var dividerColor: NSColor { NSColor.white.withAlphaComponent(0.22) }
  override var dividerThickness: CGFloat { 2 }
}
@MainActor
final class Kuro: NSObject, NSApplicationDelegate, NSWindowDelegate,
  LocalProcessTerminalViewDelegate
{
  let test =
    CommandLine.arguments.contains("--self-test")
    || CommandLine.arguments.contains("--bench-startup")
  let started = ProcessInfo.processInfo.systemUptime
  func option(_ names: [String], _ args: [String] = CommandLine.arguments) -> String? {
    guard let i = args.firstIndex(where: names.contains), args.indices.contains(i + 1) else {
      return nil
    }
    return args[i + 1]
  }
  let defaults = UserDefaults.standard
  let win = KuroWindow(
    contentRect: NSRect(x: 0, y: 0, width: 1060, height: 660),
    styleMask: [.titled, .resizable, .closable, .miniaturizable, .fullSizeContentView],
    backing: .buffered, defer: false)
  let bar = NSView(), body = NSView()
  var tabs = [Tab]()
  var current: Tab!
  var themeIndex = 0
  var custom: Theme?
  var customEnabled = true
  weak var titleEditor: NSTextField?
  weak var editingTab: Tab?
  var look = Look()
  var theme: Theme {
    let t = (customEnabled ? custom : nil) ?? palettes[themeIndex]
    guard let color = look.accent else { return t }
    var v = t.values
    for i in [5, 6, 7] { v[i] = color }
    return Theme(t.name, v)
  }
  let background = Backdrop()
  lazy var config = SettingsFile(test: test)
  var history = [String: Suggestions]()
  var lastActiveTab: ObjectIdentifier?
  var drawer: NSView?
  var palette: NSView?
  var search: NSSearchField?
  var choices: [(String, Int)] = []
  var selected = 0
  var monitor: Any?
  lazy var fonts =
    [""] + (NSFontManager.shared.availableFontNames(with: .fixedPitchFontMask) ?? []).sorted()
  var historyLoading = Set<String>()
  func loadHistory(_ shell: String) {
    guard !test, look.suggest, !historyLoading.contains(shell),
      ["zsh", "bash", "pwsh"].contains(shell)
    else { return }
    historyLoading.insert(shell)
    let path =
      shell == "pwsh"
      ? ".local/share/powershell/PSReadLine/ConsoleHost_history.txt" : "." + shell + "_history"
    let url = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(path)
    DispatchQueue.global(qos: .utility).async {
      let saved = Suggestions.read(url)
      let prepared = Suggestions(
        commands: saved + Suggestions.builtins.filter { !saved.contains($0) })
      DispatchQueue.main.async { [weak self = self] in
        guard let self, self.look.suggest else { return }
        let entries = (self.history[shell]?.commands ?? []).filter {
          !Suggestions.builtins.contains($0)
        }
        var result = prepared
        for item in entries.reversed() { result.record(item) }
        self.history[shell] = result
        self.active.schedule()
      }
    }
  }
  var size: CGFloat = 15
  var padding: CGFloat = 14
  let shells = [
    "/bin/zsh", "/bin/bash", "/opt/homebrew/bin/fish", "/usr/local/bin/fish",
    "/opt/homebrew/bin/pwsh", "/usr/local/bin/pwsh",
  ].filter(
    FileManager.default.isExecutableFile
  ).reduce(into: [String]()) { list, path in
    if !list.contains(where: {
      ($0 as NSString).lastPathComponent == (path as NSString).lastPathComponent
    }) {
      list.append(path)
    }
  }
  var preferred = 0
  var queuedURLs = [URL]()
  var ready = false
  var folder = NSHomeDirectory()
  var panes: [Pane] { tabs.flatMap(\.panes) }
  var active: Pane { current.active }

  func applicationDidFinishLaunching(_ notification: Notification) {
    NSWindow.allowsAutomaticWindowTabbing = false
    if !test {
      defaults.register(defaults: ["size": 15, "padding": 14])
      themeIndex = max(0, min(palettes.count - 1, defaults.integer(forKey: "theme")))
      size = max(9, min(40, defaults.double(forKey: "size")))
      padding = max(4, min(32, defaults.double(forKey: "padding")))
      preferred = shells.firstIndex(of: defaults.string(forKey: "shell") ?? "") ?? 0
      if let path = option(["--cwd", "-d"]) ?? CommandLine.arguments.dropFirst().first,
        !path.hasPrefix("-"),
        (try? URL(fileURLWithPath: path).resourceValues(forKeys: [.isDirectoryKey]).isDirectory)
          == true
      {
        folder = URL(fileURLWithPath: path).standardizedFileURL.path
      }
    }
    win.title = "Kuro"
    win.isReleasedWhenClosed = false
    win.minSize = NSSize(width: 620, height: 340)
    win.titleVisibility = .hidden
    win.titlebarAppearsTransparent = true
    win.appearance = NSAppearance(named: .darkAqua)
    win.center()
    if !test { win.setFrameAutosaveName("KuroMain") }
    win.delegate = self
    win.focus = { [weak self] pane in
      guard let self, let tab = self.current, tab.panes.contains(pane), tab.active !== pane else {
        return
      }
      tab.active = pane
      self.refresh()
    }
    setupConfig()
    let name = option(["--profile", "-p"])
    let kuro = !test && (CommandLine.arguments.contains("--kuro-profile") || name == "kuro")
    let initial =
      test
      ? 0
      : (kuro
        ? 0 : shells.firstIndex(where: { ($0 as NSString).lastPathComponent == name }) ?? preferred)
    background.mount(win)
    background.update(look, theme)
    bar.wantsLayer = true
    let v = win.contentView!
    for item in [bar, body] {
      item.translatesAutoresizingMaskIntoConstraints = false
      v.addSubview(item)
      item.leadingAnchor.constraint(equalTo: v.leadingAnchor).isActive = true
      item.trailingAnchor.constraint(equalTo: v.trailingAnchor).isActive = true
    }
    NSLayoutConstraint.activate([
      bar.topAnchor.constraint(equalTo: v.topAnchor),
      bar.heightAnchor.constraint(equalToConstant: 70),
      body.topAnchor.constraint(equalTo: bar.bottomAnchor),
      body.bottomAnchor.constraint(equalTo: v.bottomAnchor),
    ])
    v.layoutSubtreeIfNeeded()
    menus()
    monitor = NSEvent.addLocalMonitorForEvents(matching: [
      .keyDown, .rightMouseDown, .leftMouseDown,
    ]) { [weak self] e in
      guard let self else { return e }
      return self.handle(e) ? nil : e
    }
    ready = true
    let items = queuedURLs
    queuedURLs.removeAll()
    if !items.isEmpty { openItems(items) }
    if current == nil { newTab(initial, profile: kuro ? true : nil) }
    win.makeKeyAndOrderFront(nil)
    NSApp.activate(ignoringOtherApps: true)
    if !test && CommandLine.arguments.contains("--settings") { settings() }
    if CommandLine.arguments.contains("--bench-startup") {
      Task {
        for _ in 0..<500 {
          if active.console.visibleRowsText(0..<2).joined().contains("kuro $") {
            print("startup_ms", Int((ProcessInfo.processInfo.systemUptime - started) * 1000))
            NSApp.terminate(nil)
            return
          }
          try? await Task.sleep(nanoseconds: 10_000_000)
        }
        applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification))
        exit(1)
      }
    } else if test {
      Task { await runChecks() }
    }
  }
  func makePane(_ shell: Int, profile: Bool? = nil, directory: String? = nil) -> Pane {
    let p = Pane(shell: shells[shell], folder: directory ?? current?.active.folder ?? folder)
    p.kuroProfile = ["zsh", "bash"].contains(p.shellName) && (profile ?? look.profile)
    p.host = self
    if history[p.shellName] == nil { history[p.shellName] = Suggestions() }
    loadHistory(p.shellName)
    p.console.processDelegate = self
    p.apply(theme, size: size, padding: padding)
    return p
  }
  func newTab(
    _ shell: Int? = nil, profile: Bool? = nil, directory: String? = nil, job: LaunchRequest? = nil
  ) {
    let p = makePane(shell ?? preferred, profile: profile, directory: directory)
    let tab = Tab(p)
    tabs.append(tab)
    select(tab)
    p.start(test: test, job: job)
  }
  func select(_ tab: Tab) {
    if current !== tab {
      // End an uncommitted rename before transferring keyboard focus.
      let editor = titleEditor
      titleEditor = nil
      editingTab = nil
      editor?.removeFromSuperview()
      current?.root.removeFromSuperview()
      current = tab
      tab.root.frame = body.bounds
      body.addSubview(tab.root)
    }
    win.title = "Kuro — " + (tab.name ?? tab.active.shellName)
    body.layoutSubtreeIfNeeded()
    _ = win.makeFirstResponder(tab.active.console)
    refresh()
  }
  func split(vertical: Bool) {
    let old = active
    let span = vertical ? old.bounds.width : old.bounds.height
    guard span >= (vertical ? 320 : 180) else {
      NSSound.beep()
      return
    }
    let p = makePane(shells.firstIndex(of: old.shell) ?? preferred, profile: old.kuroProfile)
    let d = Divider(frame: old.frame)
    d.isVertical = vertical
    d.dividerStyle = .thin
    d.autoresizingMask = [.width, .height]
    old.superview?.replaceSubview(old, with: d)
    if current.root === old { current.root = d }
    d.addArrangedSubview(old)
    d.addArrangedSubview(p)
    d.adjustSubviews()
    d.setPosition((span - d.dividerThickness) / 2, ofDividerAt: 0)
    current.panes.append(p)
    current.active = p
    select(current)
    p.start(test: test)
  }
  func busy(_ p: Pane) -> Bool {
    let proc = p.console.process!
    let group = tcgetpgrp(proc.childfd)
    return group > 0 && group != proc.shellPid
  }
  func confirm(_ list: [Pane]) -> Bool {
    guard !test && list.contains(where: busy) else { return true }
    let a = NSAlert()
    a.messageText = "Завершить работающие процессы?"
    a.informativeText = "Несохранённые данные могут быть потеряны."
    a.addButton(withTitle: "Отмена")
    a.addButton(withTitle: "Завершить")
    return a.runModal() == .alertSecondButtonReturn
  }
  func close(_ p: Pane) {
    guard let i = tabs.firstIndex(where: { $0.panes.contains(p) }), confirm([p]) else { return }
    let tab = tabs[i]
    p.console.processDelegate = nil
    p.stop()
    tab.panes.removeAll { $0 === p }
    if let d = p.superview as? Divider, let sibling = d.subviews.first(where: { $0 !== p }) {
      sibling.removeFromSuperview()
      sibling.frame = d.frame
      d.superview?.replaceSubview(d, with: sibling)
      if tab.root === d { tab.root = sibling }
      if tab.active === p { tab.active = tab.panes.last! }
    } else {
      tab.root.removeFromSuperview()
      tabs.remove(at: i)
      if tabs.isEmpty {
        NSApp.terminate(nil)
        return
      }
      if tab === current {
        select(tabs[min(i, tabs.count - 1)])
        return
      }
    }
    if tab === current { select(tab) } else { refresh() }
  }
  func application(_ application: NSApplication, open urls: [URL]) {
    if !ready {
      queuedURLs.append(contentsOf: urls)
      return
    }
    openItems(urls)
  }
  func applicationDockMenu(_ sender: NSApplication) -> NSMenu? {
    let list = NSMenu()
    for (name, tag) in [
      ("Новая вкладка", 1), ("Kuro · Anta Cobalt", 33), ("zsh", 10), ("bash", 11),
      ("Настройки…", 9),
    ] {
      let item = list.addItem(withTitle: name, action: #selector(action(_:)), keyEquivalent: "")
      item.target = self
      item.tag = tag
    }
    return list
  }
  func windowShouldClose(_ sender: NSWindow) -> Bool {
    NSApp.terminate(nil)
    return false
  }
  func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
    confirm(panes) ? .terminateNow : .terminateCancel
  }
  func applicationWillTerminate(_ notification: Notification) {
    if let monitor { NSEvent.removeMonitor(monitor) }
    if test { try? FileManager.default.removeItem(at: config.url.deletingLastPathComponent()) }
    for p in panes {
      p.console.processDelegate = nil
      p.stop()
    }
  }
  func windowDidBecomeKey(_ n: Notification) {
    current?.panes.forEach { $0.console.suspendsRenderingWhenNotVisible = false }
    current?.active.schedule()
  }
  func windowDidResignKey(_ n: Notification) {
    current?.panes.forEach { $0.console.suspendsRenderingWhenNotVisible = true }
    current?.active.decoration.clear()
  }
  var resizeScheduled = false
  func windowDidResize(_ notification: Notification) {
    guard current != nil, !resizeScheduled else { return }
    resizeScheduled = true
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in
      guard let self else { return }
      self.resizeScheduled = false
      self.refresh()
    }
  }
  func sizeChanged(source: LocalProcessTerminalView, newCols: Int, newRows: Int) {}
  func setTerminalTitle(source: LocalProcessTerminalView, title: String) {
    if source === current?.active.console { win.title = "Kuro — " + String(title.prefix(100)) }
  }
  func hostCurrentDirectoryUpdate(source: TerminalView, directory: String?) {
    if let s = directory, let url = URL(string: s), url.isFileURL,
      ["", "localhost", ProcessInfo.processInfo.hostName].contains(url.host ?? ""),
      (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true
    {
      (source.superview as? Pane)?.folder = url.path
    }
  }
  func processTerminated(source: TerminalView, exitCode: Int32?) {
    if let p = source.superview as? Pane { close(p) }
  }
  func processFailedToStart(source: TerminalView, error: LocalProcessError) {
    source.feed(text: "Не удалось открыть сессию. \(error)\r\n")
  }
}
MainActor.assumeIsolated {
  let app = NSApplication.shared
  let controller = Kuro()
  app.setActivationPolicy(.regular)
  app.delegate = controller
  app.run()
  withExtendedLifetime(controller) {}
}
