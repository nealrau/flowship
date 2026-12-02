// Renders text with macOS CoreText from a built Inkstep TTF, with
// antialiasing and font smoothing off, so the real font file can be checked
// pixel for pixel against the source bitmaps.
//
// Build (Command Line Tools are enough):
//   swiftc -O scripts/render-coretext.swift -o .cache/render-coretext
// Usage:
//   render-coretext <font.ttf> <px[,px...]> <out.png> [--scale N] <line> [<line>...]
//   render-coretext <font.ttf> <px> --ascii <line>
// --ascii prints the first line as rows of '#' and '.', one row per pixel from
// the top of the ascent to the bottom of the descent, with no padding.
import CoreGraphics
import CoreText
import Foundation
import ImageIO

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

func rgb(_ hex: UInt32) -> CGColor {
    CGColor(
        srgbRed: CGFloat((hex >> 16) & 0xff) / 255,
        green: CGFloat((hex >> 8) & 0xff) / 255,
        blue: CGFloat(hex & 0xff) / 255,
        alpha: 1)
}

// FlowShip paper and ink (docs/design/color.md)
let paper = rgb(0xF5F0E6)
let ink = rgb(0x1D1A16)

func loadFont(path: String, size: CGFloat) -> CTFont {
    guard let data = FileManager.default.contents(atPath: path) else { fail("cannot read \(path)") }
    // CTFontManager builds the descriptor straight from the file's bytes, so an
    // installed font with the same name can never stand in for the one under test.
    guard let descriptor = CTFontManagerCreateFontDescriptorFromData(data as CFData) else {
        fail("CoreText rejected \(path)")
    }
    return CTFontCreateWithFontDescriptor(descriptor, size, nil)
}

func makeLine(_ text: String, font: CTFont) -> CTLine {
    let attributes = [
        kCTFontAttributeName as String: font,
        kCTForegroundColorAttributeName as String: ink,
    ] as CFDictionary
    guard let string = CFAttributedStringCreate(nil, text as CFString, attributes) else { fail("bad string") }
    return CTLineCreateWithAttributedString(string)
}

func pixelContext(width: Int, height: Int) -> CGContext {
    guard let ctx = CGContext(
        data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else { fail("cannot create bitmap context") }
    ctx.setFillColor(paper)
    ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
    ctx.setAllowsAntialiasing(false)
    ctx.setShouldAntialias(false)
    ctx.setAllowsFontSmoothing(false)
    ctx.setShouldSmoothFonts(false)
    ctx.setAllowsFontSubpixelPositioning(false)
    ctx.setShouldSubpixelPositionFonts(false)
    ctx.setAllowsFontSubpixelQuantization(false)
    ctx.setShouldSubpixelQuantizeFonts(false)
    ctx.interpolationQuality = .none
    ctx.textMatrix = .identity
    return ctx
}

struct Metrics {
    let ascent: Int
    let descent: Int
    var lineHeight: Int { ascent + descent }
}

func metrics(_ font: CTFont) -> Metrics {
    Metrics(ascent: Int(CTFontGetAscent(font).rounded()), descent: Int(CTFontGetDescent(font).rounded()))
}

func lineWidth(_ line: CTLine) -> Int {
    Int(CTLineGetTypographicBounds(line, nil, nil, nil).rounded(.up))
}

func writePNG(_ image: CGImage, to path: String, scale: Int) {
    var output = image
    if scale > 1 {
        let ctx = pixelContext(width: image.width * scale, height: image.height * scale)
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width * scale, height: image.height * scale))
        output = ctx.makeImage()!
    }
    let url = URL(fileURLWithPath: path) as CFURL
    guard let dest = CGImageDestinationCreateWithURL(url, "public.png" as CFString, 1, nil) else {
        fail("cannot write \(path)")
    }
    CGImageDestinationAddImage(dest, output, nil)
    if !CGImageDestinationFinalize(dest) { fail("cannot finalize \(path)") }
}

// ---------------------------------------------------------------- main

var args = Array(CommandLine.arguments.dropFirst())
var scale = 1
if let i = args.firstIndex(of: "--scale"), i + 1 < args.count {
    scale = Int(args[i + 1]) ?? 1
    args.removeSubrange(i...(i + 1))
}
let ascii = args.contains("--ascii")
args.removeAll { $0 == "--ascii" }
let minimum = ascii ? 3 : 4
if args.count < minimum {
    fail("usage: render-coretext <font.ttf> <px[,px...]> <out.png> [--scale N] <line>...\n       render-coretext <font.ttf> <px> --ascii <line>")
}
let fontPath = args[0]
let sizes = args[1].split(separator: ",").compactMap { Double($0) }.map { CGFloat($0) }
if sizes.isEmpty { fail("bad size list \(args[1])") }

if ascii {
    let font = loadFont(path: fontPath, size: sizes[0])
    let m = metrics(font)
    let line = makeLine(args[2], font: font)
    let width = max(1, lineWidth(line))
    let ctx = pixelContext(width: width, height: m.lineHeight)
    ctx.textPosition = CGPoint(x: 0, y: m.descent)
    CTLineDraw(line, ctx)
    guard let data = ctx.data else { fail("no pixels") }
    let bytes = data.bindMemory(to: UInt8.self, capacity: width * m.lineHeight * 4)
    var rows: [String] = []
    for row in 0..<m.lineHeight {
        var text = ""
        for x in 0..<width {
            let red = bytes[(row * width + x) * 4]
            text += red < 0x80 ? "#" : "."
        }
        rows.append(text)
    }
    let family = CTFontCopyFamilyName(font) as String
    FileHandle.standardError.write(Data("\(family) \(sizes[0])px ascent \(m.ascent) descent \(m.descent) width \(width)\n".utf8))
    print(rows.joined(separator: "\n"))
} else {
    let outPath = args[2]
    let lines = Array(args[3...])
    let padding = 8
    var blocks: [(font: CTFont, metrics: Metrics, lines: [CTLine])] = []
    for size in sizes {
        let font = loadFont(path: fontPath, size: size)
        blocks.append((font, metrics(font), lines.map { makeLine($0, font: font) }))
    }
    let width = blocks.flatMap { $0.lines.map(lineWidth) }.max()! + padding * 2
    let height = blocks.reduce(padding * 2) { $0 + $1.metrics.lineHeight * $1.lines.count + padding } - padding
    let ctx = pixelContext(width: width, height: height)
    var top = padding
    for block in blocks {
        for line in block.lines {
            // CoreGraphics counts y from the bottom edge.
            ctx.textPosition = CGPoint(x: padding, y: height - top - block.metrics.ascent)
            CTLineDraw(line, ctx)
            top += block.metrics.lineHeight
        }
        top += padding
    }
    writePNG(ctx.makeImage()!, to: outPath, scale: scale)
    let family = CTFontCopyFamilyName(blocks[0].font) as String
    print("\(outPath): \(family) at \(sizes.map { "\(Int($0))px" }.joined(separator: ", ")), \(width * scale)x\(height * scale)")
}
