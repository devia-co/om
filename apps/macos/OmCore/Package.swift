// swift-tools-version: 6.2
import PackageDescription

// OmCore holds the app's logic (models, state, networking) with no user
// interface in it. Keeping it apart from the views lets it be tested quickly
// and held to 100% coverage, while the views are covered by end-to-end tests.
let package = Package(
    name: "OmCore",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "OmCore", targets: ["OmCore"])
    ],
    targets: [
        .target(name: "OmCore"),
        .testTarget(name: "OmCoreTests", dependencies: ["OmCore"]),
    ]
)
