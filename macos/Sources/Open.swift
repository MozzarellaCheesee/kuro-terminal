import AppKit

struct LaunchRequest {
  let arguments: [String]
  let folder: String
  let label: String
  static func parse(_ url: URL) -> LaunchRequest? {
    if url.isFileURL {
      let path = url.path
      guard (try? url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true,
        path.rangeOfCharacter(from: .controlCharacters) == nil
      else { return nil }
      let ext = url.pathExtension.lowercased()
      let args: [String]
      if FileManager.default.isExecutableFile(atPath: path) {
        args = [path]
      } else if ["sh", "command", "tool", "zsh", "bash"].contains(ext) {
        args = [ext == "zsh" ? "/bin/zsh" : ext == "bash" ? "/bin/bash" : "/bin/sh", path]
      } else {
        return nil
      }
      return LaunchRequest(
        arguments: args, folder: url.deletingLastPathComponent().path, label: path)
    }
    guard url.scheme?.lowercased() == "ssh", var host = url.host, url.password == nil,
      url.query == nil,
      url.fragment == nil, url.path.isEmpty || url.path == "/"
    else { return nil }
    if host.hasPrefix("[") && host.hasSuffix("]") { host = String(host.dropFirst().dropLast()) }
    func valid(_ value: String, _ extra: String) -> Bool {
      !value.isEmpty && !value.hasPrefix("-") && value.utf8.count <= 255
        && value.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || extra.contains($0)) }
    }
    guard valid(host, ".-_:") else { return nil }
    var args = ["/usr/bin/ssh"]
    if let user = url.user {
      guard valid(user, "._-") else { return nil }
      args += ["-l", user]
    }
    if let port = url.port {
      guard (1...65535).contains(port) else { return nil }
      args += ["-p", String(port)]
    }
    args += ["--", host]
    return LaunchRequest(
      arguments: args, folder: NSHomeDirectory(), label: args.joined(separator: " "))
  }
}

extension Kuro {
  func openItems(_ items: [URL]) {
    for url in items {
      if url.scheme == "kuro-folder" {
        guard url.host == "open",
              let path = URLComponents(url:url,resolvingAgainstBaseURL:false)?.queryItems?.first(where:{$0.name=="path"})?.value,
              path.hasPrefix("/"), !path.hasPrefix("//"), !path.utf8.contains(0) else { continue }
        let folderURL = URL(fileURLWithPath:path,isDirectory:true)
        guard (try? folderURL.resourceValues(forKeys:[.isDirectoryKey]).isDirectory) == true else {continue}
        newTab(directory:path)
        continue
      }
      if url.isFileURL, (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true {
        newTab(directory: url.path)
        continue
      }
      guard let job = LaunchRequest.parse(url) else {
        NSSound.beep()
        continue
      }
      let dialog = NSAlert()
      dialog.messageText = url.isFileURL ? "Запустить файл в Kuro?" : "Открыть SSH-соединение?"
      dialog.informativeText = job.label
      dialog.addButton(withTitle: "Отмена")
      dialog.addButton(withTitle: url.isFileURL ? "Запустить" : "Подключиться")
      guard dialog.runModal() == .alertSecondButtonReturn else { continue }
      newTab(0, directory: job.folder, job: job)
    }
    if current != nil {
      win.deminiaturize(nil)
      win.makeKeyAndOrderFront(nil)
      NSApp.activate(ignoringOtherApps: true)
    }
  }
}
