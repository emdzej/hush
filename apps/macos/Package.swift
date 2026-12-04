// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "HushMac",
    platforms: [.macOS(.v13)],
    products: [.executable(name: "HushMac", targets: ["HushMac"])],
    targets: [
        // Everything that can be tested without a window server: models, IPC client, geometry, filtering.
        .target(name: "HushKit"),
        .executableTarget(name: "HushMac", dependencies: ["HushKit"]),
        .testTarget(name: "HushKitTests", dependencies: ["HushKit"]),
    ]
)
