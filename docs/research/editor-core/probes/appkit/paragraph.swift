// ⌥↑ ⌥↓ (`[moveBackward:, moveToBeginningOfParagraph:]`, `[moveForward:, moveToEndOfParagraph:]`) and
// ⌥⇧↑ ⌥⇧↓ (`moveParagraph{Backward,Forward}AndModifySelection:`) on a real NSTextView.
// `swiftc paragraph.swift -o /tmp/paragraph && /tmp/paragraph`. macOS 27.0.1 output:
//   "ab\ncd\nef" 4..4 ⌥↑ ×3: 3..3 → 0..0 → 0..0       ⌥↓ ×3: 5..5 → 8..8 → 8..8
//   "ab\ncd\nef" 5..5 ⌥↑ ×3: 3..3 → 0..0 → 0..0       0..0 ⌥↓ ×3: 2..2 → 5..5 → 8..8
//   "ab\ncd\nef" 4..5 ⌥↑: 3..3   ⌥↓: 5..5
//   "ab\ncd\nef" 4..4 ⌥⇧↑ ×3: 3..4 → 0..4 → 0..4      ⌥⇧↓ ×3: 4..6 → 4..8 → 4..8
//   "ab\ncd\nef" 5..5 ⌥⇧↓: 5..6     "ab\n\ncd" 3..3 ⌥⇧↓ ×3: 3..4 → 3..6 → 3..6
//   "ab\ncd\nef\ngh" 4..4 ⌥⇧↓ ⌥⇧↓ ⌥⇧↑ ⌥⇧↑ ⌥⇧↑: 4..6 → 4..9 → 4..6 → 4..4 → 3..4
//   "ab\ncd\nef\ngh" 7..7 ⌥⇧↑ ⌥⇧↑ ⌥⇧↓ ⌥⇧↓ ⌥⇧↓: 6..7 → 3..7 → 6..7 → 7..7 → 7..9
// So ⌥⇧↑ goes where ⌥↑ goes, ⌥⇧↓ goes to the next paragraph's start (not its end), and a head that would cross
// the anchor stops on it first.
import AppKit
_ = NSApplication.shared
let tv = NSTextView(usingTextLayoutManager: false)
tv.frame = NSRect(x: 0, y: 0, width: 400, height: 400)
func run(_ s: String, _ loc: Int, _ len: Int, _ name: String, _ fs: [(NSTextView) -> Void]) {
    tv.string = s; tv.setSelectedRange(NSRange(location: loc, length: len))
    var out: [String] = []
    for f in fs { f(tv); let r = tv.selectedRange(); out.append("\(r.location)..\(r.location + r.length)") }
    print("\(s.debugDescription) \(loc)..\(loc + len) \(name): \(out.joined(separator: " → "))")
}
let up: (NSTextView) -> Void = { $0.moveBackward(nil); $0.moveToBeginningOfParagraph(nil) }
let down: (NSTextView) -> Void = { $0.moveForward(nil); $0.moveToEndOfParagraph(nil) }
let sup: (NSTextView) -> Void = { $0.moveParagraphBackwardAndModifySelection(nil) }
let sdown: (NSTextView) -> Void = { $0.moveParagraphForwardAndModifySelection(nil) }
let s = "ab\ncd\nef"
for p in [0, 3, 4, 5, 8] { run(s, p, 0, "⌥↑ ×3", [up, up, up]) }
for p in [0, 3, 4, 5, 8] { run(s, p, 0, "⌥↓ ×3", [down, down, down]) }
run(s, 4, 1, "⌥↑", [up]); run(s, 4, 1, "⌥↓", [down])
for p in [0, 3, 4, 5, 8] { run(s, p, 0, "⌥⇧↑ ×3", [sup, sup, sup]) }
for p in [0, 3, 4, 5, 8] { run(s, p, 0, "⌥⇧↓ ×3", [sdown, sdown, sdown]) }
run("ab\n\ncd", 3, 0, "⌥⇧↓ ×3", [sdown, sdown, sdown])
run("ab\ncd\nef\ngh", 4, 0, "⌥⇧↓ ⌥⇧↓ ⌥⇧↑ ⌥⇧↑ ⌥⇧↑", [sdown, sdown, sup, sup, sup])
run("ab\ncd\nef\ngh", 7, 0, "⌥⇧↑ ⌥⇧↑ ⌥⇧↓ ⌥⇧↓ ⌥⇧↓", [sup, sup, sdown, sdown, sdown])
