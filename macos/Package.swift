// swift-tools-version:5.9
// Hermes Quota Bar : indicateur de quotas IA pour la barre des menus macOS.
// QuotaCore est pur (Foundation seulement) et se teste aussi sous Linux.
import PackageDescription

let package = Package(
    name: "HermesQuotaBar",
    platforms: [.macOS(.v13)],
    targets: [
        .target(name: "QuotaCore", path: "Sources/QuotaCore"),
        .executableTarget(
            name: "HermesQuotaBar",
            dependencies: ["QuotaCore"],
            path: "Sources/HermesQuotaBar"
        ),
        .testTarget(
            name: "QuotaCoreTests",
            dependencies: ["QuotaCore"],
            path: "Tests/QuotaCoreTests",
            resources: [.copy("Fixtures")]
        ),
    ]
)
