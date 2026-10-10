// Throwaway probe: what does a real NSTextView do for word motion, word delete,
// double-click word selection and Backspace? Offsets are UTF-16 (NSString).
import AppKit

let samples: [(String, String)] = [
    ("en", "Hello, world! It's e.g. foo_bar 3.14 well-known"),
    ("md", "**bold** `code` [link](http://x.com/a)"),
    ("ja", "日本語のテキストを編集します"),
    ("zh", "我们今天去北京大学"),
    ("th", "ภาษาไทยง่ายนิดเดียว"),
    ("hi", "नमस्ते दुनिया"),
    ("he", "שלום עולם"),
    ("emoji", "a e\u{301} 👨‍👩‍👧 🇯🇵🇺🇸 b"),
]

func pieces(_ s: NSString, _ stops: [Int]) -> String {
    var out: [String] = []
    var prev = 0
    for st in stops.sorted() where st != prev {
        out.append(s.substring(with: NSRange(location: prev, length: st - prev)))
        prev = st
    }
    if prev < s.length { out.append(s.substring(from: prev)) }
    return out.map { "[\($0)]" }.joined()
}

let tv = NSTextView(frame: NSRect(x: 0, y: 0, width: 4000, height: 200))
for (tag, str) in samples {
    let ns = str as NSString
    tv.string = str

    // Option-Right stops (moveWordRight:) from 0.
    var stops: [Int] = []
    tv.setSelectedRange(NSRange(location: 0, length: 0))
    for _ in 0..<64 {
        tv.moveWordRight(nil)
        let p = tv.selectedRange().location
        if stops.last == p { break }
        stops.append(p)
    }
    print("\(tag) ⌥→ : \(pieces(ns, stops))")

    // Option-Left stops (moveWordLeft:) from end.
    stops = []
    tv.setSelectedRange(NSRange(location: ns.length, length: 0))
    for _ in 0..<64 {
        tv.moveWordLeft(nil)
        let p = tv.selectedRange().location
        if stops.last == p { break }
        stops.append(p)
    }
    print("\(tag) ⌥← : \(pieces(ns, stops))")

    // Double-click: word range at each UTF-16 index (dedup).
    var words: [String] = []
    var seen = Set<Int>()
    for i in 0..<ns.length {
        let r = tv.selectionRange(forProposedRange: NSRange(location: i, length: 0), granularity: .selectByWord)
        if seen.insert(r.location * 10000 + r.length).inserted {
            words.append(ns.substring(with: r))
        }
    }
    print("\(tag) dbl: \(words.map { "[\($0)]" }.joined())")

    // NSAttributedString.doubleClick(at:) for comparison.
    let attr = NSAttributedString(string: str)
    var dc: [String] = []
    seen.removeAll()
    for i in 0..<ns.length {
        let r = attr.doubleClick(at: i)
        if seen.insert(r.location * 10000 + r.length).inserted { dc.append(ns.substring(with: r)) }
    }
    print("\(tag) attr.doubleClick: \(dc.map { "[\($0)]" }.joined())")

    // Option-Backspace from the end: what each press removes.
    tv.string = str
    var removed: [String] = []
    for _ in 0..<64 {
        let before = tv.string as NSString
        if before.length == 0 { break }
        tv.setSelectedRange(NSRange(location: before.length, length: 0))
        tv.deleteWordBackward(nil)
        let after = tv.string as NSString
        if after.length == before.length { break }
        removed.append(before.substring(from: after.length))
    }
    print("\(tag) ⌥⌫ : \(removed.map { "[\($0)]" }.joined())")

    // Backspace from the end: what each press removes.
    tv.string = str
    removed = []
    for _ in 0..<64 {
        let before = tv.string as NSString
        if before.length == 0 { break }
        tv.setSelectedRange(NSRange(location: before.length, length: 0))
        tv.deleteBackward(nil)
        let after = tv.string as NSString
        if after.length == before.length { break }
        removed.append(before.substring(from: after.length))
    }
    print("\(tag) ⌫  : \(removed.map { "[\($0)]" }.joined())")

    // Right arrow stops (moveRight:).
    stops = []
    tv.string = str
    tv.setSelectedRange(NSRange(location: 0, length: 0))
    for _ in 0..<128 {
        tv.moveRight(nil)
        let p = tv.selectedRange().location
        if stops.last == p { break }
        stops.append(p)
    }
    print("\(tag) →  : \(pieces(ns, stops))")
    print("")
}
