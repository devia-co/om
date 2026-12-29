// swift-tools-version: 6.2
import PackageDescription

// OmCore holds the app's logic (models, state, networking) with no user
// interface in it. Keeping it apart from the views lets it be tested quickly
// and held to 100% coverage, while the views are covered by end-to-end tests.
let package = Package(
    name: "OmCore",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "OmCore", targets: ["OmCore"]),
        .library(name: "OmStandIn", targets: ["OmStandIn"]),
    ],
    targets: [
        .target(name: "OmCore"),
        // A stand-in for the om server, for tests only: the app's end-to-end
        // tests talk to it, and OmCore's tests check that it answers as the
        // API description says (ADR 0032). Never part of the app.
        .target(name: "OmStandIn"),
        .testTarget(name: "OmCoreTests", dependencies: ["OmCore", "OmStandIn"]),
    ]
)
