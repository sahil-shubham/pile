// Throwaway: Backspace / Option-Backspace / Ctrl-Backspace behaviour of a real NSTextView.
import AppKit
_ = NSApplication.shared
let samples: [(String, String)] = [
    ("en", "Hello, world! It's e.g. foo_bar"),
    ("ja", "日本語のテキストを編集します"),
    ("th", "ภาษาไทยง่ายนิดเดียว"),
    ("hi", "नमस्ते दुनिया"),
    ("he", "שלום עולם"),
    ("emoji", "a e\u{301} 👨‍👩‍👧 🇯🇵🇺🇸"),
    ("decomp", "cafe\u{301}"),
    ("hangul", "\u{1112}\u{1161}\u{11AB}"),
]
let tv = NSTextView(usingTextLayoutManager: CommandLine.arguments.count < 2)
tv.frame = NSRect(x: 0, y: 0, width: 800, height: 200)
tv.isEditable = true
func run(_ str: String, _ op: (NSTextView) -> Void) -> String {
    tv.string = str
    var removed: [String] = []
    for _ in 0..<64 {
        let before = (tv.string as NSString).copy() as! NSString
        if before.length == 0 { break }
        tv.setSelectedRange(NSRange(location: before.length, length: 0))
        op(tv)
        let after = tv.string as NSString
        if after.length == before.length { break }
        removed.append(before.substring(from: after.length))
    }
    return removed.map { "[\($0.unicodeScalars.map { $0.value < 0x80 ? String($0) : String($0) }.joined())]" }.joined()
}
func stops(_ str: String, from: Int, _ op: (NSTextView) -> Void) -> [Int] {
    tv.string = str
    tv.setSelectedRange(NSRange(location: from, length: 0))
    var s: [Int] = []
    for _ in 0..<64 { op(tv); let p = tv.selectedRange().location; if s.last == p { break }; s.append(p) }
    return s
}
for (tag, s) in samples {
    print("\(tag) ⌫ : \(run(s) { $0.deleteBackward(nil) })")
    print("\(tag) ⌃⌫: \(run(s) { $0.deleteBackwardByDecomposingPreviousCharacter(nil) })")
    print("\(tag) ⌥⌫: \(run(s) { $0.deleteWordBackward(nil) })")
    let ns = s as NSString
    print("\(tag) moveWordForward stops (utf16): \(stops(s, from: 0) { $0.moveWordForward(nil) }) len=\(ns.length)")
    print("\(tag) moveWordBackward stops (utf16): \(stops(s, from: ns.length) { $0.moveWordBackward(nil) })")
}
