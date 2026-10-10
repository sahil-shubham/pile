import AppKit
_ = NSApplication.shared
for tk2 in [true, false] {
    let tv = NSTextView(usingTextLayoutManager: tk2)
    tv.frame = NSRect(x: 0, y: 0, width: 800, height: 200)
    tv.isEditable = true
    tv.string = "cafe\u{301} 👨‍👩‍👧 x"
    let n = (tv.string as NSString).length
    tv.setSelectedRange(NSRange(location: n, length: 0))
    tv.deleteBackward(nil)
    print("tk2=\(tk2) after deleteBackward: \(tv.string.debugDescription) sel=\(tv.selectedRange())")
}
