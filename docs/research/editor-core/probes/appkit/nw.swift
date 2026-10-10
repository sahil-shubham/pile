import AppKit
let samples = ["Hello, world! It's e.g. foo_bar", "日本語のテキストを編集します", "我们今天去北京大学", "ภาษาไทยง่ายนิดเดียว"]
for s in samples {
    let a = NSAttributedString(string: s)
    var i = 0; var f: [Int] = []
    for _ in 0..<64 { let n = a.nextWord(from: i, forward: true); if n == i { break }; f.append(n); i = n }
    let tv = NSTextView(usingTextLayoutManager: true); tv.string = s
    tv.setSelectedRange(NSRange(location: 0, length: 0))
    var m: [Int] = []
    for _ in 0..<64 { tv.moveWordForward(nil); let p = tv.selectedRange().location; if m.last == p { break }; m.append(p) }
    // CFStringTokenizer word boundaries
    let cf = s as CFString
    let tok = CFStringTokenizerCreate(nil, cf, CFRangeMake(0, CFStringGetLength(cf)), kCFStringTokenizerUnitWordBoundary, nil)
    var t: [Int] = []
    while CFStringTokenizerAdvanceToNextToken(tok) != [] { let r = CFStringTokenizerGetCurrentTokenRange(tok); t.append(r.location + r.length) }
    let tok2 = CFStringTokenizerCreate(nil, cf, CFRangeMake(0, CFStringGetLength(cf)), kCFStringTokenizerUnitWord, nil)
    var t2: [Int] = []
    while CFStringTokenizerAdvanceToNextToken(tok2) != [] { let r = CFStringTokenizerGetCurrentTokenRange(tok2); t2.append(r.location + r.length) }
    print("\(s)\n  nextWord(forward) : \(f)\n  moveWordForward   : \(m)\n  CFTokenizer WordBoundary ends: \(t)\n  CFTokenizer Word ends: \(t2)")
}
