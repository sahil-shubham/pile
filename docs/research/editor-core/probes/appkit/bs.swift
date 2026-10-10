import AppKit
let samples: [(String, String)] = [
    ("latin e+dot+circ", "xe\u{323}\u{302}"), ("arabic ba+fatha", "xب\u{64E}"), ("hebrew niqqud", "xשָׁ"),
    ("tamil", "xகொ"), ("bengali", "xক্ষ"), ("khmer", "xក្ស"), ("lao", "xກີ"), ("myanmar", "xကို"),
    ("devanagari ki", "xकि"), ("thai", "xกี่"), ("emoji skin", "x👍🏽"), ("keycap", "x1\u{FE0F}\u{20E3}"), ("cyrillic й decomposed", "xи\u{306}"),
]
let tv = NSTextView(usingTextLayoutManager: true)
for (tag, s) in samples {
    tv.string = s
    var removed: [String] = []
    for _ in 0..<8 {
        let before = (tv.string as NSString).copy() as! NSString
        if before.length <= 1 { break }
        tv.setSelectedRange(NSRange(location: before.length, length: 0))
        tv.deleteBackward(nil)
        let after = tv.string as NSString
        removed.append(before.substring(from: after.length).unicodeScalars.map { String(format: "U+%04X", $0.value) }.joined(separator: " "))
    }
    print("\(tag): " + removed.map { "[\($0)]" }.joined())
}
