// Through the real app on a simulator, as a finger would (`scripts/ios.sh test`): tap the page and
// the keyboard comes up and typing reaches today's page; Return continues a list; a swipe from the
// left edge brings out the panel; pulling the page down from its top brings up the picker, ready
// to type in. GPUI draws everything itself and shows UIKit no elements, so what's checked is what
// UIKit does see (the keyboard) and the page on disk; screenshots record the rest.

import XCTest

final class PileUITests: XCTestCase {
    private var app: XCUIApplication!
    private var window: XCUIElement!

    override func setUpWithError() throws {
        continueAfterFailure = false
        app = XCUIApplication()
        // The test that reads today's page runs on a fresh pile, so nothing an earlier run typed
        // is on it; the others need the shared pile's folders and files to tap on.
        if name.contains("testReturnContinuesAList") {
            app.launchEnvironment["PILE_FRESH_PILE"] = "UITestPile"
        }
        app.launch()
        window = app.windows.firstMatch
        XCTAssertTrue(window.waitForExistence(timeout: 30))
        // The first frame waits on shader compilation; give it room before touching.
        sleep(8)
    }

    func testTappingThePageBringsUpTheKeyboardAndTypes() throws {
        at(0.5, 0.5).tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "no keyboard after a tap")

        app.typeText("typed on a phone")
        app.typeText("\n")
        app.typeText("second line")
        // Autosave runs a moment after typing stops.
        sleep(2)
        screenshot("typed")
    }

    func testReturnContinuesAList() throws {
        // Below the text: the caret goes to the page's end.
        at(0.5, 0.92).tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "no keyboard after a tap")

        // A blank line first, so the list starts on its own whatever the page ended with (a second
        // Return on an empty item ends a list).
        let stamp = Int(Date().timeIntervalSince1970)
        app.typeText("\n\n- one \(stamp)\ntwo \(stamp)")
        sleep(2)
        screenshot("list")
        let page = try todaysPage()
        XCTAssertTrue(
            page.contains("- one \(stamp)\n- two \(stamp)"),
            "Return didn't continue the list:\n\(page)")
    }

    func testSwipingFromTheLeftEdgeBringsOutThePanel() throws {
        at(0.5, 0.92).tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "no keyboard after a tap")

        at(0.005, 0.3).press(forDuration: 0.05, thenDragTo: at(0.7, 0.3))
        // The panel takes the keys from the page, so the keyboard goes.
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 5), "the panel didn't come out")
        screenshot("panel")

        // Its rows, under the tabs, below the status bar (an iPhone 17's 62 points): agent/,
        // days/ (open, since today's page is in it) and today's page, which a tap opens, putting
        // the panel away.
        point(60, 62 + 44 + 2 * 44 + 22).tap()
        sleep(1)
        screenshot("page chosen")

        // The page is back under the finger: a tap brings the keyboard up again.
        at(0.5, 0.92).tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "the panel is still out")
    }

    func testTheTopBarsLeftButtonBringsOutThePanel() throws {
        at(0.5, 0.92).tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "no keyboard after a tap")

        // The sidebar button: a 44-point square 4 points in from the left, on the title bar's
        // middle (40 points tall, under the status bar's 62).
        point(4 + 22, 62 + 20).tap()
        // The panel takes the keys from the page, so the keyboard goes.
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 5), "the panel didn't come out")
        screenshot("panel from the button")
    }

    func testSettingsOpensFromThePanelAndDoneClosesIt() throws {
        at(0.005, 0.3).press(forDuration: 0.05, thenDragTo: at(0.7, 0.3))
        sleep(1)
        // Settings is the panel's last row, above the home indicator.
        at(0.15, 1).withOffset(CGVector(dx: 0, dy: -34 - 22)).tap()
        sleep(1)
        screenshot("settings")
        // A field takes a tap and the keyboard: the link another device copied goes here.
        point(120, 337).tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "no keyboard in Settings")
        screenshot("settings typing")
        // Done, top right, closes it; the page is back under the finger.
        at(1, 0).withOffset(CGVector(dx: -50, dy: 62 + 26)).tap()
        sleep(1)
        screenshot("settings closed")
    }

    func testPullingDownFromTheTopBringsUpThePickerWithTheKeyboard() throws {
        XCTAssertFalse(keyboard.exists)
        // A long page opens at its end: pulls scroll it back to the top before one opens the picker.
        for _ in 0..<8 {
            at(0.5, 0.25).press(
                forDuration: 0.05, thenDragTo: at(0.5, 0.6), withVelocity: .slow,
                thenHoldForDuration: 0.2)
            if keyboard.waitForExistence(timeout: 3) {
                break
            }
        }
        XCTAssertTrue(keyboard.exists, "no picker, ready to type in, after pulling the page down")
        screenshot("picker")

        // Return opens the first file listed; the keyboard goes with the picker.
        app.typeText("\n")
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 5), "the picker didn't close")
        screenshot("picked")
    }

    private var keyboard: XCUIElement { app.keyboards.firstMatch }

    /// A point in the window, as fractions of its width and height.
    private func at(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
        window.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y))
    }

    /// A point in the window, in points from its top-left corner.
    private func point(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
        at(0, 0).withOffset(CGVector(dx: x, dy: y))
    }

    private func screenshot(_ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// Today's page as pile saved it. In the simulator the app's container sits beside this test
    /// runner's.
    private func todaysPage() throws -> String {
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = "yyyy-MM-dd"
        let name = "Documents/UITestPile/days/\(format.string(from: Date())).md"
        let containers = URL(fileURLWithPath: NSHomeDirectory()).deletingLastPathComponent()
        let files = FileManager.default
        let pages = try files.contentsOfDirectory(
            at: containers, includingPropertiesForKeys: nil
        )
        .map { $0.appendingPathComponent(name) }
        .filter { files.fileExists(atPath: $0.path) }
        let modified = { (url: URL) -> Date in
            (try? files.attributesOfItem(atPath: url.path)[.modificationDate] as? Date)
                ?? .distantPast
        }
        let page = try XCTUnwrap(
            pages.max { modified($0) < modified($1) }, "no \(name) in \(containers.path)")
        return try String(contentsOf: page, encoding: .utf8)
    }
}

// The new editor (pile-editor, PLAN-editor E4 item 4) on its test page (`PILE_EDITOR_DEMO=1`,
// `crates/pile-ios/src/editor_demo.rs`): typing reaches it through the keyboard's mirrored view
// (gpui-mobile's `ime_mirror`), Return continues a list, a long press selects a word. The demo
// writes its document and selection to `Documents/editor-demo.txt` after every change, which is
// what's checked. Coordinates are an iPhone 17's (402 × 874 points; `scripts/ios.sh test` makes
// that simulator). The rest of the device test (`docs/research/editor-core/e4/device-test.md`)
// needs a phone.
final class EditorDemoUITests: XCTestCase {
    private var app: XCUIApplication!
    private var window: XCUIElement!
    /// This launch's id; the demo writes it at the top of every dump, so a dump an earlier run left can't pass.
    private var run = UUID().uuidString

    override func setUpWithError() throws {
        continueAfterFailure = false
        app = XCUIApplication()
        app.launchEnvironment["PILE_EDITOR_DEMO"] = "1"
        app.launchEnvironment["PILE_EDITOR_DEMO_RUN"] = run
        app.launch()
        window = app.windows.firstMatch
        XCTAssertTrue(window.waitForExistence(timeout: 30))
        sleep(8)
        // The demo writes its state as it opens.
        XCTAssertTrue(try demoState().contains("sel 0..0"), "no dump from this launch")
    }

    func testTypingReachesTheEditorThroughTheMirror() throws {
        // Right of "Type here: ": the caret goes to the line's end (byte 241).
        point(250, 438).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10), "no keyboard after a tap")
        app.typeText("hello wor")
        sleep(1)
        let state = try demoState()
        XCTAssertTrue(state.contains("Type here: hello wor\n"), "typing didn't reach the page:\n\(state)")
        XCTAssertTrue(state.contains("sel 250..250"), "the caret isn't after the typing:\n\(state)")
        screenshot("typed")
    }

    func testReturnContinuesAListInTheEditor() throws {
        // Right of "- two".
        point(250, 386).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10), "no keyboard after a tap")
        app.typeText("\nthree")
        sleep(1)
        let state = try demoState()
        XCTAssertTrue(state.contains("- two\n- three\n"), "Return didn't continue the list:\n\(state)")
    }

    func testLongPressSelectsTheWord() throws {
        // On "select" in "quick select value" (bytes 28..34).
        point(97, 178).press(forDuration: 1.0)
        sleep(1)
        let state = try demoState()
        XCTAssertTrue(state.contains("sel 28..34"), "the long press didn't select \"select\":\n\(state)")
        screenshot("long press")
    }

    func testDraggingTheEndHandleExtendsTheSelection() throws {
        point(97, 178).press(forDuration: 1.0)
        sleep(1)
        XCTAssertTrue(try demoState().contains("sel 28..34"))
        screenshot("handles")
        // The end knob hangs below the line at the end of "select"; drag it to the end of "value".
        point(124, 197).press(forDuration: 0.2, thenDragTo: point(162, 197))
        sleep(1)
        let state = try demoState()
        XCTAssertTrue(state.contains("sel 28..40"), "the end handle didn't extend to \"value\":\n\(state)")
        screenshot("dragged")
    }

    private func point(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
        window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0)).withOffset(CGVector(dx: x, dy: y))
    }

    private func screenshot(_ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// This launch's last dump, without its run line. In the simulator the app's container sits beside this test
    /// runner's; only a dump that starts with this launch's id counts.
    private func demoState() throws -> String {
        let containers = URL(fileURLWithPath: NSHomeDirectory()).deletingLastPathComponent()
        let files = FileManager.default
        let header = "\u{1}run \(run)\n"
        let dumps = try files.contentsOfDirectory(at: containers, includingPropertiesForKeys: nil)
            .map { $0.appendingPathComponent("Documents/editor-demo.txt") }
            .compactMap { try? String(contentsOf: $0, encoding: .utf8) }
            .filter { $0.hasPrefix(header) }
        let dump = try XCTUnwrap(dumps.first, "no editor-demo.txt from this launch (\(run))")
        return String(dump.dropFirst(header.count))
    }
}
