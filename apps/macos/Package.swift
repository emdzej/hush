// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "HushMac",
    platforms: [.macOS(.v14)],
    products: [
        .executable(name: "HushMac", targets: ["HushMac"]),
        // Linked by the Xcode project (apps/macos/project.yml): the app bundle and its extensions.
        .library(name: "HushKit", targets: ["HushKit"]),
    ],
    targets: [
        // Everything that can be tested without a window server: models, IPC client, geometry, filtering.
        .target(name: "HushKit"),
        .executableTarget(name: "HushMac", dependencies: ["HushKit"]),
        .testTarget(name: "HushKitTests", dependencies: ["HushKit"]),
        // Renders the real views offscreen (a window that is never shown, an app that never activates).
        .testTarget(name: "HushMacTests", dependencies: ["HushMac", "HushKit"]),
    ]
)
