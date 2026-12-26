// pixdiff a.png b.png: bounding box (in image pixels) of the pixels that differ, to find what an idle window redraws.
import AppKit
func load(_ p: String) -> NSBitmapImageRep { NSBitmapImageRep(data: try! Data(contentsOf: URL(fileURLWithPath: p)))! }
let a = load(CommandLine.arguments[1]), b = load(CommandLine.arguments[2])
var minX = Int.max, minY = Int.max, maxX = -1, maxY = -1, n = 0
for y in 0..<min(a.pixelsHigh, b.pixelsHigh) {
    for x in 0..<min(a.pixelsWide, b.pixelsWide) where a.colorAt(x: x, y: y) != b.colorAt(x: x, y: y) {
        n += 1; minX = min(minX, x); minY = min(minY, y); maxX = max(maxX, x); maxY = max(maxY, y)
    }
}
print(n == 0 ? "identical" : "\(n) px differ in x \(minX)...\(maxX), y \(minY)...\(maxY)")
