// swift-tools-version: 6.2
import PackageDescription

let package = Package(
  name: "Kuro", platforms: [.macOS(.v14)],
  dependencies: [
    .package(
      url: "https://github.com/migueldeicaza/SwiftTerm.git",
      revision: "7d7fc0aed2c2b0ded4f3c8fdc446fbc56c18605d")
  ],
  targets: [.executableTarget(name: "Kuro", dependencies: ["SwiftTerm"], path: "Sources")],
  swiftLanguageModes: [.v5])
