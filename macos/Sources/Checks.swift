import AppKit
import SwiftTerm

extension Kuro {
  func runChecks() async {
    func log(_ msg: String) {
      print(msg)
      fflush(stdout)
    }
    func check(_ ok: Bool, _ what: String) {
      log((ok ? "PASS " : "FAIL ") + what)
      if !ok {
        applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification))
        exit(1)
      }
    }
    func wait(_ condition: () -> Bool) async -> Bool {
      for _ in 0..<250 {
        if condition() { return true }
        try? await Task.sleep(nanoseconds: 20_000_000)
      }
      return false
    }
    func buffer(_ p: Pane) -> String {
      String(decoding: p.console.getBufferAsData(), as: UTF8.self)
    }
    let p = active
    log("Metal=\(p.console.isUsingMetalRenderer)")
    check(win.firstResponder === p.console, "initial focus")
    p.console.send(txt: "printf '\\033[32mПривет-%s\\033[0m\\n' 42; test -t 0 && echo PTY-$TERM\r")
    check(
      await wait { buffer(p).contains("Привет-42") && buffer(p).contains("PTY-xterm-256color") },
      "zsh UTF-8 ANSI PTY")
    log("READY")
    try? await Task.sleep(nanoseconds: 2_000_000_000)
    var engine = Suggestions()
    engine.record("echo one")
    engine.record("echo two")
    check(engine.suffix("ECHO") == " two", "case insensitive history")
    engine.record("echo one")
    check(engine.suffix("echo") == " one", "promote repeated entry")
    engine.record("echo пароль=SECRET")
    check(engine.suffix("echo") == " one", "exclude secrets")
    engine.record("print Здравствуй")
    check(engine.suffix("print Зд") == "равствуй", "Unicode suggestion")
    check(
      customTheme("[custom_palette]\nforeground = \"#123456\"", base: theme)?.values[3] == 0x123456,
      "custom palette")
    check(
      option(["--cwd", "-d"], ["Kuro", "-d", "/tmp"]) == "/tmp"
        && option(["--profile", "-p"], ["Kuro", "--profile", "bash"]) == "bash",
      "CLI folder and profile")
    let dock = applicationDockMenu(NSApp)
    check(dock?.items.count == 5, "Dock menu")
    rename()
    if let editor = titleEditor {
      editor.stringValue = "Задача"
      commitTitle(editor)
    }
    check(current.name == "Задача", "inline tab rename")
    current.name = nil
    refresh()
    let temp = config.url.deletingLastPathComponent()
    let dir = temp.appendingPathComponent("Новая папка")
    try! FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    application(NSApp, open: [dir])
    let inFolder = active
    inFolder.console.send(txt: "basename \"$PWD\"\r")
    check(await wait { buffer(inFolder).contains("Новая папка") }, "Finder folder handoff")
    close(inFolder)
    let script = dir.appendingPathComponent("echo $HOME & тест.command")
    try! "printf 'KURO_%s\\n' SCRIPT_OK".write(to: script, atomically: true, encoding: .utf8)
    let request = LaunchRequest.parse(script)
    check(request?.arguments == ["/bin/sh", script.path], "literal script path")
    check(
      LaunchRequest.parse(URL(string: "ssh://user@example.com:2222")!)?.arguments == [
        "/usr/bin/ssh", "-l", "user", "-p", "2222", "--", "example.com",
      ], "SSH argument parsing")
    check(
      LaunchRequest.parse(URL(string: "ssh://-option")!) == nil
        && LaunchRequest.parse(URL(string: "ssh://example.com/command")!) == nil,
      "reject SSH options and remote commands")
    newTab(0, directory: dir.path, job: request)
    let runner = active
    check(await wait { buffer(runner).contains("KURO_SCRIPT_OK") }, "script execution in PTY")
    close(runner)
    let hist = temp.appendingPathComponent("history")
    try!
      ": 100:0;git show recent\ngit show recent\npassword=abc\n# skip\nexport TOKEN=abc\nls -la\n"
      .write(to: hist, atomically: true, encoding: .utf8)
    check(
      Suggestions.read(hist) == ["ls -la", "git show recent"],
      "zsh extended history, filtering and dedup")
    check(Suggestions.part("  status --short") == "  status", "word boundary")
    check(Suggestions.prefix("~ > git") == "git", "right prompt marker")
    p.console.send(txt: "gi")
    try? await Task.sleep(nanoseconds: 150_000_000)
    check(await wait { p.suggestion?.1 == "t status" }, "zsh inline prediction")
    check(p.accept(124, word: true), "accept word")
    check(
      await wait { p.commandLine()?.0 == "git" && p.suggestion?.1 == " status" },
      "live suffix update")
    check(p.accept(48, word: false), "Tab accept")
    check(await wait { p.commandLine()?.0 == "git status" }, "completion does not execute")
    p.console.send([21])
    p.console.send(txt: "git ")
    check(await wait { p.commandLine()?.0 == "git " && p.suggestion != nil }, "space after command")
    check(!p.accept(48, word: false), "Tab retained for shell")
    check(p.accept(119, word: false), "End accepts suffix")
    check(await wait { p.commandLine()?.0 == "git status" }, "accepted text in zsh")
    p.console.send([1])
    check(await wait { p.commandLine() == nil }, "suppress suggestion in middle of line")
    p.console.send([5])
    p.console.send([21])
    p.console.send(txt: "echo ready\r")
    check(await wait { buffer(p).contains("ready") }, "line reset")
    settings()
    check(drawer != nil, "open drawer")
    func adjustTag(_ tag: Int) {
      let b = NSButton()
      b.tag = tag
      adjust(b)
    }
    adjustTag(139)
    check(abs(p.console.lineSpacing - 1.05) < 0.001, "live line spacing")
    adjustTag(138)
    adjustTag(171)
    check(look.profile, "Kuro profile toggle")
    adjustTag(171)
    adjustTag(111)
    check(theme.values[7] == swatches[1], "cursor and accent")
    adjustTag(116)
    for i in 0..<4 {
      adjustTag(120 + i)
      check(look.mode == i && background.blur.isHidden == (i == 3), "material " + modes[i])
    }
    adjustTag(120)
    adjustTag(130)
    check(
      abs(look.opacity - 0.87) < 0.001 && p.console.backgroundOpacity < 0.01, "opacity behind text")
    for i in 1...3 {
      adjustTag(150)
      check(look.cursor == i % 3, "cursor style")
    }
    adjustTag(151)
    adjustTag(152)
    check(!look.blink && !look.glow, "blink and glow off")
    adjustTag(151)
    adjustTag(152)
    adjustTag(153)
    check(!look.suggest && history.isEmpty, "disable history")
    adjustTag(153)
    settings()
    togglePalette()
    search?.stringValue = "tokyo"
    filterPalette()
    check(choices.count == 1 && choices.first?.1 == 44, "palette filter")
    dismissPalette()
    run(44)
    check(theme.name == "Tokyo Night", "palette action")
    let testImage = temp.appendingPathComponent("sample.tiff")
    try! NSImage(size: NSSize(width: 30, height: 20), flipped: false) { r in
      NSColor.red.setFill()
      r.fill()
      return true
    }.tiffRepresentation!.write(to: testImage)
    look.image = testImage.path
    apply()
    check(config.last.contains(testImage.path), "portable TOML wallpaper path")
    check(await wait { background.wallpaper.layer?.contents != nil }, "async wallpaper decode")
    check(background.wallpaper.layer?.contentsGravity == .resizeAspectFill, "aspect fill")
    let raw =
      config.last.replacingOccurrences(of: "Tokyo Night", with: "Teto Rose")
      + "\nunknown_field = 7\n"
    try! raw.write(to: config.url, atomically: true, encoding: .utf8)
    check(await wait { theme.name == "Teto Rose" }, "atomic config reload")
    let otherText = raw.replacingOccurrences(of: "Teto Rose", with: "Anta Cobalt")
    try! otherText.write(to: config.url, atomically: false, encoding: .utf8)
    check(await wait { theme.name == "Anta Cobalt" }, "in-place config reload")
    look.image = ""
    look.opacity = 0.88
    apply()
    check(
      config.last.contains("unknown_field = 7") && background.wallpaper.layer?.contents == nil,
      "preserve extra settings and remove wallpaper")
    check(config.fields("theme = \"A#B\" # comment")["theme"] == "A#B", "quoted TOML")
    p.console.send(txt: "/usr/bin/vim -Nu NONE -i NONE -n -X -c 'set noswapfile'\r")
    check(await wait { busy(p) && buffer(p).contains("VIM - Vi IMproved") }, "Vim full screen")
    check(!p.atShell() && p.commandLine() == nil, "no predictions in Vim")
    p.console.send(txt: "iКириллица-123\u{1b}")
    check(await wait { buffer(p).contains("Кириллица-123") }, "Vim UTF-8 input")
    p.console.send(txt: ":q!\r")
    check(
      await wait {
        !busy(p) && buffer(p).contains("Привет-42") && !buffer(p).contains("Кириллица-123")
      }, "restore primary screen")
    let disk = SettingsFile(test: true)
    let values = disk.fields(try! String(contentsOf: config.url, encoding: .utf8))
    check(
      values["theme"] == "Anta Cobalt" && values["cursor_glow"] == "true"
        && values["kuro_profile"] == "false", "saved settings readback")
    let before = p.console.getWindowSize()
    split(vertical: true)
    let right = active
    split(vertical: false)
    let lower = active
    direction(126)
    check(active === right, "spatial navigation up")
    direction(123)
    check(active === p, "spatial navigation left")
    _ = win.makeFirstResponder(lower.console)
    let after = p.console.getWindowSize()
    log("cols \(before.ws_col) -> \(after.ws_col)")
    check(
      current.panes.count == 3 && after.ws_col < before.ws_col && after.ws_col > 10, "nested split")
    p.console.send(txt: "printf 'SIZE-'; stty size\r")
    check(await wait { buffer(p).contains("SIZE-\(after.ws_row) \(after.ws_col)") }, "PTY resize")
    _ = win.makeFirstResponder(right.console)
    check(active === right, "pane focus")
    newTab()
    let other = active
    lower.console.send(txt: "exit\r")
    check(await wait { tabs.first?.panes.count == 2 && active === other }, "background pane exit")
    close(other)
    check(active === right, "return to split")
    close(right)
    check(active === p && p.console.getWindowSize().ws_col == before.ws_col, "restore")
    newTab(1)
    let b = active
    b.console.send(txt: "printf 'BASH-%s\\n' 123\r")
    check(await wait { buffer(b).contains("BASH-123") }, "bash")
    check(!buffer(p).contains("BASH-123"), "isolation")
    history["bash"] = Suggestions()
    b.console.send(txt: "gi")
    check(await wait { b.suggestion?.1 == "t status" }, "bash inline prediction")
    b.console.send([21])
    b.console.send(txt: "sleep 15\r")
    check(await wait { busy(b) }, "foreground job")
    b.console.send([3])
    check(await wait { !busy(b) }, "SIGINT")
    b.console.send(txt: "exit\r")
    check(await wait { tabs.count == 1 && active === p }, "exit and focus")
    for i in palettes.indices {
      themeIndex = i
      size = CGFloat(13 + i)
      apply()
    }
    check(p.console.font.pointSize == 18, "6 themes and zoom")
    let oldFrame = win.frame
    win.setContentSize(NSSize(width: 800, height: 480))
    win.layoutIfNeeded()
    check(await wait { p.console.getWindowSize().ws_col < before.ws_col }, "window resize")
    win.setFrame(oldFrame, display: true)
    try? await Task.sleep(nanoseconds: 150_000_000)
    let begin = Date()
    p.console.send(txt: "jot 20000; echo END-$((20+22))\r")
    check(
      await wait {
        p.console.visibleRowsText(0..<Int(p.console.getWindowSize().ws_row)).joined().contains(
          "END-42")
      }, "20k output")
    log("elapsed_ms=\(Int(-begin.timeIntervalSinceNow*1000))")
    check(buffer(p).contains("19999") && !buffer(p).contains("Привет-42"), "bounded scrollback")
    check(
      await wait { !lower.console.process.running && !right.console.process.running },
      "child cleanup")
    log("DONE")
    NSApp.terminate(nil)
  }
}
