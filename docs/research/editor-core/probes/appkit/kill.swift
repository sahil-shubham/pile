import AppKit
_ = NSApplication.shared
let pb = NSPasteboard.general
let saved = pb.string(forType: .string)
pb.clearContents(); pb.setString("CLIPBOARD", forType: .string)
let tv = NSTextView(usingTextLayoutManager: true)
tv.string = "one two three"
tv.setSelectedRange(NSRange(location: 4, length: 0))
tv.deleteToEndOfParagraph(nil)
print("after ⌃K: \(tv.string.debugDescription); clipboard: \(pb.string(forType: .string) ?? "nil")")
tv.setSelectedRange(NSRange(location: 0, length: 0))
tv.yank(nil)
print("after ⌃Y at 0: \(tv.string.debugDescription)")
tv.string = "abc"; tv.setSelectedRange(NSRange(location: 1, length: 0)); tv.transpose(nil)
print("⌃T at 1 in abc: \(tv.string.debugDescription)")
tv.string = "abc"; tv.setSelectedRange(NSRange(location: 1, length: 0)); tv.insertNewlineIgnoringFieldEditor(nil); tv.moveBackward(nil)
print("⌃O at 1 in abc: \(tv.string.debugDescription) caret \(tv.selectedRange().location)")
pb.clearContents(); if let s = saved { pb.setString(s, forType: .string) }
