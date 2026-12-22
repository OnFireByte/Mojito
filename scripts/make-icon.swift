// make-icon.swift — builds every shipped Mojito icon from the art in docs/icon.
//
// Usage: swift scripts/make-icon.swift
//
// Sources:
//   mojito-appicon.png   1024px master, on Apple's icon grid (824px tile)
//   mojito-small.svg     simplified art for 32px and below, where the master blurs
//   mojito-menubar.svg   single-color menu-bar glyph on an 18pt canvas
//
// Outputs: docs/icon/AppIcon.iconset and Mojito.icns, app/mojito.ico, the
// menu-bar and Windows tray images in app/assets, and the settings window logo.

import AppKit

let root = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent()
    .deletingLastPathComponent()
let iconDir = root.appendingPathComponent("docs/icon")
let assetsDir = root.appendingPathComponent("app/assets")
let iconsetPath = iconDir.appendingPathComponent("AppIcon.iconset")
let icnsPath = iconDir.appendingPathComponent("Mojito.icns")

func load(_ name: String) -> NSImage {
    guard let image = NSImage(contentsOf: iconDir.appendingPathComponent(name)), image.isValid else {
        fatalError("cannot read docs/icon/\(name)")
    }
    return image
}

let master = load("mojito-appicon.png")
let small = load("mojito-small.svg")
let menubar = load("mojito-menubar.svg")

/// PNG of `image` at `size` px. `crop` trims that fraction off every side.
func png(_ image: NSImage, _ size: Int, crop: CGFloat = 0) -> Data {
    let context = CGContext(
        data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.interpolationQuality = .high
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
    let full = CGFloat(size) / (1 - 2 * crop)
    image.draw(in: NSRect(x: -full * crop, y: -full * crop, width: full, height: full))
    return NSBitmapImageRep(cgImage: context.makeImage()!).representation(using: .png, properties: [:])!
}

func appIcon(_ size: Int, crop: CGFloat = 0) -> Data {
    size <= 32 ? png(small, size) : png(master, size, crop: crop)
}

// Windows and the settings window have no icon grid, so drop the master's margin.
let tileMargin: CGFloat = 92.0 / 1024.0

/// An .ico holding PNG-compressed images, one per size.
func ico(_ sizes: [Int]) -> Data {
    let images = sizes.map { appIcon($0, crop: tileMargin) }
    var file = Data()
    func u16(_ value: Int) { withUnsafeBytes(of: UInt16(value).littleEndian) { file.append(contentsOf: $0) } }
    func u32(_ value: Int) { withUnsafeBytes(of: UInt32(value).littleEndian) { file.append(contentsOf: $0) } }
    u16(0) // reserved
    u16(1) // type: icon
    u16(sizes.count)
    var offset = 6 + 16 * sizes.count
    for (size, image) in zip(sizes, images) {
        let side = UInt8(size >= 256 ? 0 : size) // 0 means 256
        file.append(contentsOf: [side, side, 0, 0]) // width, height, palette, reserved
        u16(1) // planes
        u16(32) // bits per pixel
        u32(image.count)
        u32(offset)
        offset += image.count
    }
    images.forEach { file.append($0) }
    return file
}

// iconset members: (pixel size, filename)
let members: [(Int, String)] = [
    (16, "icon_16x16.png"), (32, "icon_16x16@2x.png"),
    (32, "icon_32x32.png"), (64, "icon_32x32@2x.png"),
    (128, "icon_128x128.png"), (256, "icon_128x128@2x.png"),
    (256, "icon_256x256.png"), (512, "icon_256x256@2x.png"),
    (512, "icon_512x512.png"), (1024, "icon_512x512@2x.png"),
]

try? FileManager.default.removeItem(at: iconsetPath)
try! FileManager.default.createDirectory(at: iconsetPath, withIntermediateDirectories: true)
for (size, name) in members {
    try! appIcon(size).write(to: iconsetPath.appendingPathComponent(name))
}

try! FileManager.default.createDirectory(at: assetsDir, withIntermediateDirectories: true)
try! png(menubar, 18).write(to: assetsDir.appendingPathComponent("mojito-menubar-18.png"))
try! png(menubar, 36).write(to: assetsDir.appendingPathComponent("mojito-menubar-36.png"))
try! png(small, 32).write(to: assetsDir.appendingPathComponent("mojito-tray-32.png"))
try! ico([16, 24, 32, 48, 64, 128, 256]).write(to: root.appendingPathComponent("app/mojito.ico"))
try! appIcon(64, crop: tileMargin)
    .write(to: root.appendingPathComponent("crates/mojito-settings/ui/mojito.png"))

let util = Process()
util.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
util.arguments = ["-c", "icns", iconsetPath.path, "-o", icnsPath.path]
try! util.run()
util.waitUntilExit()
guard util.terminationStatus == 0 else {
    fatalError("iconutil failed with status \(util.terminationStatus)")
}

print("wrote \(icnsPath.path) from \(members.count) sizes")
