import AppKit
import SwiftTerm

struct Theme {
  let name: String
  let values: [Int]
  init(_ name: String, _ values: [Int]) {
    self.name = name
    self.values = values
  }
  subscript(_ index: Int) -> NSColor {
    let c = values[index]
    return NSColor(
      srgbRed: CGFloat(c >> 16) / 255, green: CGFloat(c >> 8 & 255) / 255,
      blue: CGFloat(c & 255) / 255, alpha: 1)
  }
  var ansi: [SwiftTerm.Color] {
    values.dropFirst(10).map {
      SwiftTerm.Color(
        red8: UInt16($0 >> 16), green8: UInt16($0 >> 8 & 255), blue8: UInt16($0 & 255))
    }
  }
}

final class Console: LocalProcessTerminalView {
  override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation { .copy }
  override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
    guard
      let urls = sender.draggingPasteboard.readObjects(
        forClasses: [NSURL.self],
        options: [.urlReadingFileURLsOnly: true]) as? [URL], !urls.isEmpty,
      urls.allSatisfy({ $0.path.rangeOfCharacter(from: .controlCharacters) == nil })
    else { return false }
    window?.makeFirstResponder(self)
    send(
      txt: urls.map { "'" + $0.path.replacingOccurrences(of: "'", with: "'\\''") + "'" }.joined(
        separator: " ") + " ")
    return true
  }
}

@MainActor final class Pane: NSView {
  weak var host: Kuro?
  let decoration = Decoration(frame: .zero)
  var scheduled = false
  var suggestion: (String, String)?
  var yInset: CGFloat = 14
  var appliedTheme: [Int] = []
  let console = Console(
    frame: NSRect(x: 0, y: 0, width: 750, height: 460), font: nil, options: .default)
  var kuroProfile = false
  let shell: String
  var folder: String
  var inset: CGFloat = 12
  override func viewDidMoveToWindow() {
    super.viewDidMoveToWindow()
    console.suspendsRenderingWhenNotVisible = window?.isKeyWindow != true
  }
  var shellName: String { (shell as NSString).lastPathComponent }

  init(shell: String, folder: String) {
    self.shell = shell
    self.folder = folder
    super.init(frame: console.frame)
    wantsLayer = true
    autoresizingMask = [.width, .height]
    addSubview(console)
    addSubview(decoration)
    console.resolvesLinksAgainstShellDirectory = true
    console.terminalDelegate = self
    console.notifyUpdateChanges = true
    console.registerForDraggedTypes([.fileURL])
    console.changeScrollback(10000)
    console.collapseBrightColorsToBase = false
    console.setCursorStyle(.steadyBar)
  }
  required init?(coder: NSCoder) { fatalError() }
  override func layout() {
    super.layout()
    let rect = bounds.insetBy(dx: inset, dy: yInset)
    if rect.width > 40 && rect.height > 30 && console.frame != rect {
      console.frame = rect
      decoration.frame = rect
      schedule()
    }
  }
  func apply(_ t: Theme, size: CGFloat, padding: CGFloat) {
    inset = padding
    needsLayout = true
    guard let host else { return }
    yInset = host.look.paddingY
    let family = host.look.font.isEmpty && kuroProfile ? "JetBrainsMonoNFM-Regular" : host.look.font
    let requested = NSFont(name: family, size: size)
    if console.lineSpacing != host.look.spacing { console.lineSpacing = host.look.spacing }
    let font =
      (requested?.isFixedPitch == true ? requested : nil)
      ?? NSFont.monospacedSystemFont(ofSize: size, weight: .regular)
    if console.font != font { console.font = font }
    if appliedTheme != t.values {
      appliedTheme = t.values
      console.nativeBackgroundColor = t[0].withAlphaComponent(0)
      console.nativeForegroundColor = t[3]
      console.installColors(t.ansi)
      console.selectedTextBackgroundColor = t[8]
      console.caretColor = t[7]
      console.linkColor = t[6]
    }
    console.setCursorStyle(host.look.style)
    schedule()
  }
  func stop() {
    let process = console.process!
    guard process.running else { return }
    // Interactive shells may ignore SIGTERM. Hang up the PTY session.
    let pid = process.shellPid
    if pid > 1 && process.childfd >= 0 && getsid(pid) == pid {
      _ = kill(pid, SIGHUP)
    }
    process.terminate()
  }
  func start(test: Bool, job: LaunchRequest? = nil) {
    observe()
    try? console.setUseMetal(true)
    console.suspendsRenderingWhenNotVisible = window?.isKeyWindow != true
    var env = ProcessInfo.processInfo.environment
    for key in ["TERM_SESSION_ID", "TMUX", "STY", "PWD", "OLDPWD", "SHLVL", "TERM_PROGRAM_VERSION"]
    { env[key] = nil }
    env["TERM"] = "xterm-256color"
    env["TERM_PROGRAM"] = "Kuro"
    env["COLORTERM"] = "truecolor"
    env["SHELL"] = shell
    if env["LANG"]?.contains("UTF-8") != true { env["LANG"] = "en_US.UTF-8" }
    if test {
      env["PATH"] = "/usr/bin:/bin:/usr/sbin:/sbin"
      env["HISTFILE"] = "/dev/null"
      env["PS1"] = "kuro $ "
      env["BASH_ENV"] = nil
    }
    if shellName == "zsh", kuroProfile, let root = Bundle.main.resourceURL?.appendingPathComponent("Profile"),
      FileManager.default.fileExists(atPath: root.appendingPathComponent(".zshrc").path)
    {
      env["ZDOTDIR"] = root.path
    }
    var args =
      test
      ? (shellName == "bash" ? ["--noprofile", "--norc", "-i"] : ["-f", "-i"])
      : (shellName == "pwsh" ? ["-NoLogo"] : ["-l"])
    if shellName == "bash" {
      env["BASH_SILENCE_DEPRECATION_WARNING"] = "1"
      if !test, kuroProfile, let rc = Bundle.main.path(forResource: "bashrc", ofType: nil, inDirectory: "Profile") {
        args = ["--noprofile", "--rcfile", rc, "-i"]
      }
    }
    if let job {
      // Only a constant script is parsed. The target and all arguments are positional parameters.
      args =
        [
          "-f", "-c",
          #"export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"; "$@"; result=$?; printf '\n[exit %d]\n' "$result"; exec /bin/zsh -l"#,
          "kuro",
        ] + job.arguments
    }
    console.startProcess(
      executable: shell, args: args, environment: env.map { "\($0.key)=\($0.value)" },
      currentDirectory: folder)
  }
}

@MainActor final class Tab {
  var root: NSView
  var active: Pane
  var panes: [Pane]
  var name: String?
  init(_ p: Pane) {
    root = p
    active = p
    panes = [p]
  }
}

// Let only explicit user actions access the system pasteboard.
extension Pane: TerminalViewDelegate {
  func clipboardCopy(source: TerminalView, content: Data) {}
  func clipboardRead(source: TerminalView) -> Data? { nil }
  func send(source: TerminalView, data: ArraySlice<UInt8>) {
    console.send(source: source, data: data)
  }
  func sizeChanged(source: TerminalView, newCols: Int, newRows: Int) {
    console.sizeChanged(source: source, newCols: newCols, newRows: newRows)
  }
  func setTerminalTitle(source: TerminalView, title: String) {
    console.setTerminalTitle(source: source, title: title)
  }
  func hostCurrentDirectoryUpdate(source: TerminalView, directory: String?) {
    console.hostCurrentDirectoryUpdate(source: source, directory: directory)
  }
  func scrolled(source: TerminalView, position: Double) {
    decoration.clear()
    suggestion = nil
    if position >= 1 || !console.canScroll { schedule() }
  }
  func rangeChanged(source: TerminalView, startY: Int, endY: Int) {
    // SwiftTerm applies the visible rows and cursor after processing PTY output.
    schedule()
  }
  func requestOpenLink(source: TerminalView, request: TerminalLinkRequest) {
    console.requestOpenLink(source: source, request: request)
  }
}
