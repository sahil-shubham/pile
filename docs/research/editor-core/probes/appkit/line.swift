import AppKit
_ = NSApplication.shared
let s = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma"
let tv = NSTextView(usingTextLayoutManager: false)
tv.frame = NSRect(x: 0, y: 0, width: 160, height: 400)
tv.textContainer!.widthTracksTextView = true
tv.string = s
tv.layoutManager!.ensureLayout(for: tv.textContainer!)
let ns = s as NSString
let mid = ns.range(of: "kappa").location + 2
func at(_ f: (NSTextView) -> Void) -> NSRange { tv.string = s; tv.setSelectedRange(NSRange(location: mid, length: 0)); f(tv); return tv.selectedRange() }
print("caret at \(mid) (inside 'kappa'); text len \(ns.length)")
print("moveToLeftEndOfLine (⌘←):        \(at { $0.moveToLeftEndOfLine(nil) })")
print("moveToBeginningOfParagraph (⌃A): \(at { $0.moveToBeginningOfParagraph(nil) })")
print("moveToRightEndOfLine (⌘→):       \(at { $0.moveToRightEndOfLine(nil) })")
print("moveToEndOfParagraph (⌃E):       \(at { $0.moveToEndOfParagraph(nil) })")
tv.string = s; tv.setSelectedRange(NSRange(location: mid, length: 0)); tv.deleteToBeginningOfLine(nil)
print("deleteToBeginningOfLine (⌘⌫) removed \(ns.length - (tv.string as NSString).length) chars")
tv.string = s; tv.setSelectedRange(NSRange(location: mid, length: 0)); tv.deleteToEndOfParagraph(nil)
print("deleteToEndOfParagraph (⌃K) removed \(ns.length - (tv.string as NSString).length) chars")
