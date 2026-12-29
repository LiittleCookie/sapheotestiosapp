// swift-tools-version: 6.2
import PackageDescription

// À part de MerjaKit : seule l'app ouvre un tunnel. Ni la montre ni les extensions n'embarquent SSH.
let package = Package(
  name: "MerjaSSH",
  platforms: [.iOS("26.1"), .macOS("26.0")],
  products: [.library(name: "MerjaSSH", targets: ["MerjaSSH"])],
  dependencies: [
    .package(url: "https://github.com/apple/swift-nio-ssh", exact: "0.9.1"),
    .package(url: "https://github.com/apple/swift-nio", from: "2.81.0"),
    .package(url: "https://github.com/apple/swift-crypto", "3.0.0"..<"5.0.0"),
  ],
  targets: [
    .target(
      name: "MerjaSSH",
      dependencies: [
        .product(name: "NIOSSH", package: "swift-nio-ssh"),
        .product(name: "NIOCore", package: "swift-nio"),
        .product(name: "NIOPosix", package: "swift-nio"),
        .product(name: "Crypto", package: "swift-crypto"),
      ]
    ),
    .testTarget(name: "MerjaSSHTests", dependencies: ["MerjaSSH"]),
  ]
)
