// Draws pile's app icon: a short pile of pages on the macOS icon grid, in pile's palette.
// Regenerate bundle/pile.icns with `scripts/bundle.sh --icon`.
//
//   swift bundle/icon.swift out.png

import AppKit

let size: CGFloat = 1024
let out = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "icon.png"

func color(_ hex: UInt32, _ alpha: CGFloat = 1) -> NSColor {
    NSColor(
        srgbRed: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
        blue: CGFloat(hex & 0xFF) / 255, alpha: alpha)
}

let image = NSImage(size: NSSize(width: size, height: size))
image.lockFocus()

// The icon body: macOS's 824 pt rounded square, centred, with a soft shadow.
let body = NSRect(x: 100, y: 100, width: 824, height: 824)
let shadow = NSShadow()
shadow.shadowColor = NSColor.black.withAlphaComponent(0.28)
shadow.shadowOffset = NSSize(width: 0, height: -12)
shadow.shadowBlurRadius = 28
NSGraphicsContext.saveGraphicsState()
shadow.set()
color(0x2F6AA3).setFill()
NSBezierPath(roundedRect: body, xRadius: 185, yRadius: 185).fill()
NSGraphicsContext.restoreGraphicsState()

// Three pages, each a little askew, the top one with lines of writing and a caret.
func page(_ rect: NSRect, angle: CGFloat, fill: NSColor) {
    NSGraphicsContext.saveGraphicsState()
    let t = NSAffineTransform()
    t.translateX(by: rect.midX, yBy: rect.midY)
    t.rotate(byDegrees: angle)
    t.translateX(by: -rect.midX, yBy: -rect.midY)
    t.concat()
    let s = NSShadow()
    s.shadowColor = NSColor.black.withAlphaComponent(0.18)
    s.shadowOffset = NSSize(width: 0, height: -6)
    s.shadowBlurRadius = 14
    s.set()
    fill.setFill()
    NSBezierPath(roundedRect: rect, xRadius: 28, yRadius: 28).fill()
    NSGraphicsContext.restoreGraphicsState()
}

let sheet = NSRect(x: 262, y: 230, width: 500, height: 590)
page(sheet.offsetBy(dx: 18, dy: -40), angle: -7, fill: color(0xE4E0D8))
page(sheet.offsetBy(dx: -10, dy: -20), angle: 4, fill: color(0xEFECE6))
page(sheet, angle: 0, fill: color(0xFBFAF7))

let ink = color(0x1F1D1A, 0.78)
let faint = color(0xB4AFA6)
let left = sheet.minX + 70
var y = sheet.maxY - 120
for (i, width) in [300.0, 360, 250, 330, 180].enumerated() {
    (i == 0 ? ink : faint).setFill()
    NSBezierPath(roundedRect: NSRect(x: left, y: y, width: width, height: 26), xRadius: 13, yRadius: 13).fill()
    y -= 74
}
// The steady caret after the last line.
color(0x2F6AA3).setFill()
NSBezierPath(rect: NSRect(x: left + 200, y: y + 74 - 22, width: 12, height: 70)).fill()

image.unlockFocus()
let rep = NSBitmapImageRep(data: image.tiffRepresentation!)!
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: out))
