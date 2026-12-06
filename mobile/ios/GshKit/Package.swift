// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "GshKit",
    platforms: [.iOS(.v17)],
    products: [.library(name: "GshKit", targets: ["GshKit"])],
    targets: [
        .target(name: "GshKit"),
        .testTarget(name: "GshKitTests", dependencies: ["GshKit"])
    ]
)
