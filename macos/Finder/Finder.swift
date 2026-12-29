import Cocoa
import FinderSync
@objc(KuroFinderSync)
class KuroFinderSync:FIFinderSync {
    var latest = [URL]()
    override init() {
        super.init()
        FIFinderSyncController.default().directoryURLs = [URL(fileURLWithPath:"/")]
    }
    override func menu(for menuKind:FIMenuKind)->NSMenu? {
        guard menuKind == .contextualMenuForItems || menuKind == .contextualMenuForContainer || menuKind == .contextualMenuForSidebar else {return nil}
        let c = FIFinderSyncController.default()
        var urls: [URL] = c.selectedItemURLs() ?? []
        if menuKind != .contextualMenuForItems, let target = c.targetedURL() {urls = [target]}
        guard !urls.isEmpty, urls.allSatisfy({ $0.hasDirectoryPath }) else {return nil}
        let menu = NSMenu()
        let item = menu.addItem(withTitle:"Открыть в Kuro",action:#selector(run(_:)),keyEquivalent:"")
        item.target = self
        latest = urls
        return menu
    }
    @objc func run(_ sender:NSMenuItem){
        let urls = latest
        let links = urls.compactMap { folder -> URL? in
            var parts = URLComponents()
            parts.scheme = "kuro-folder"
            parts.host = "open"
            parts.queryItems = [URLQueryItem(name:"path",value:folder.path)]
            return parts.url
        }
        guard !links.isEmpty else {return}
        let appURL = Bundle(for: KuroFinderSync.self).bundleURL
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        guard appURL.pathExtension == "app" else { return }
        NSWorkspace.shared.open(links, withApplicationAt: appURL, configuration: NSWorkspace.OpenConfiguration(), completionHandler: nil)
    }
}
