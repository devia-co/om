// swift-tools-version: 6.2
import PackageDescription

// OmCore holds the app's logic (models, state, networking) with no user
// interface in it. It is moving, in steps, onto the core shared with the
// Android app (ADR 0048). Keeping it apart from the views lets it be tested quickly
// and held to 100% coverage, while the views are covered by end-to-end tests.
let package = Package(
    name: "OmCore",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "OmCore", targets: ["OmCore"]),
        .library(name: "OmStandIn", targets: ["OmStandIn"]),
    ],
    targets: [
        // The shared core, in Rust (ADR 0039, ADR 0048). `build-core.sh`,
        // one folder up, compiles it and writes the Swift that calls it;
        // neither is kept in the repository, so run it first.
        .binaryTarget(name: "OmCoreFFI", path: "Rust/OmCoreFFI.xcframework"),
        .target(
            name: "OmRust",
            dependencies: ["OmCoreFFI"],
            // Written by a tool, in the Swift it writes.
            swiftSettings: [.swiftLanguageMode(.v5)],
            // What the core's networking asks of macOS.
            linkerSettings: [.linkedFramework("SystemConfiguration"), .linkedFramework("Security")]
        ),
        .target(name: "OmCore", dependencies: ["OmRust"]),
        // A stand-in for the om server, for tests only: the app's end-to-end
        // tests talk to it, and OmCore's tests check that it answers as the
        // API description says (ADR 0032). Never part of the app.
        .target(name: "OmStandIn"),
        .testTarget(name: "OmCoreTests", dependencies: ["OmCore", "OmStandIn"]),
    ]
)
