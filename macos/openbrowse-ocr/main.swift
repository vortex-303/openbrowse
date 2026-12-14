import Foundation
import ImageIO
import Vision
import CoreGraphics

struct Bounds: Codable {
    let x: Double
    let y: Double
    let w: Double
    let h: Double
}

struct Candidate: Codable {
    let text: String
    let confidence: Double
}

struct Line: Codable {
    let text: String
    let confidence: Double
    let margin: Double
    let alternatives: [Candidate]
    let bbox: Bounds
    let pixel_bbox: Bounds
}

struct Output: Codable {
    let text: String
    let lines: [Line]
    let image_width: Int
    let image_height: Int
    let languages: [String]
    let revision: Int
    let duration_ms: Double
}

func fail(_ message: String) -> Never {
    FileHandle.standardError.write((message + "\n").data(using: .utf8)!)
    exit(1)
}

var path: String?
var languages = ["en-US", "es-ES"]
var correction = true
var minHeight: Float = 0.0
var scale: CGFloat = 1.0
var arguments = Array(CommandLine.arguments.dropFirst())
var index = 0
while index < arguments.count {
    let arg = arguments[index]
    switch arg {
    case "--languages":
        index += 1
        if index < arguments.count {
            languages = arguments[index].split(separator: ",").map { String($0).trimmingCharacters(in: .whitespaces) }
        }
    case "--min-height":
        index += 1
        if index < arguments.count, let value = Float(arguments[index]) {
            minHeight = value
        }
    case "--no-correction":
        correction = false
    case "--scale":
        index += 1
        if index < arguments.count, let value = Double(arguments[index]), value > 0 {
            scale = CGFloat(value)
        }
    default:
        if !arg.hasPrefix("--") {
            path = arg
        }
    }
    index += 1
}

guard let path else {
    fail("usage: parity-ocr <image> [--languages en-US,es-ES] [--no-correction] [--min-height 0.0]")
}

let url = URL(fileURLWithPath: path)
guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else {
    fail("cannot open image: \(path)")
}
guard let sourceImage = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
    fail("cannot decode image: \(path)")
}

func scaledImage(_ image: CGImage, factor: CGFloat) -> CGImage {
    if factor == 1.0 {
        return image
    }
    let width = Int(CGFloat(image.width) * factor)
    let height = Int(CGFloat(image.height) * factor)
    guard let color = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(
            data: nil,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: color,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
          )
    else {
        return image
    }
    context.interpolationQuality = .high
    context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
    return context.makeImage() ?? image
}

let image = scaledImage(sourceImage, factor: scale)
let started = Date()
let request = VNRecognizeTextRequest()
request.recognitionLevel = .accurate
request.usesLanguageCorrection = correction
request.recognitionLanguages = languages
request.minimumTextHeight = minHeight
request.revision = VNRecognizeTextRequestRevision3
if #available(macOS 13.0, *) {
    request.automaticallyDetectsLanguage = false
}

let handler = VNImageRequestHandler(cgImage: image, orientation: .up, options: [:])
do {
    try handler.perform([request])
} catch {
    fail("vision failed: \(error.localizedDescription)")
}

let width = image.width
let height = image.height
var lines: [Line] = []
for observation in request.results ?? [] {
    let candidates = observation.topCandidates(3).map {
        Candidate(text: $0.string, confidence: Double($0.confidence))
    }
    guard let candidate = candidates.first else { continue }
    let margin = if candidates.count > 1 {
        candidate.confidence - candidates[1].confidence
    } else {
        candidate.confidence
    }
    let box = observation.boundingBox
    let x = Double(box.origin.x)
    let y = Double(1.0 - box.origin.y - box.height)
    let w = Double(box.width)
    let h = Double(box.height)
    lines.append(
        Line(
            text: candidate.text,
            confidence: candidate.confidence,
            margin: margin,
            alternatives: candidates,
            bbox: Bounds(x: x, y: y, w: w, h: h),
            pixel_bbox: Bounds(
                x: x * Double(width),
                y: y * Double(height),
                w: w * Double(width),
                h: h * Double(height)
            )
        )
    )
}

let output = Output(
    text: lines.map(\.text).joined(separator: "\n"),
    lines: lines,
    image_width: width,
    image_height: height,
    languages: languages,
    revision: VNRecognizeTextRequestRevision3,
    duration_ms: Date().timeIntervalSince(started) * 1000.0
)
let encoder = JSONEncoder()
encoder.outputFormatting = [.sortedKeys]
do {
    let data = try encoder.encode(output)
    FileHandle.standardOutput.write(data)
    FileHandle.standardOutput.write("\n".data(using: .utf8)!)
} catch {
    fail("json encode failed: \(error.localizedDescription)")
}
