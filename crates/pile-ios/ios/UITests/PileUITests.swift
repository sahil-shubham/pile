// Through the real app on a simulator, as a finger would (`scripts/ios.sh test`): tap the page,
// the keyboard comes up, and what's typed reaches today's page.

import XCTest

final class PileUITests: XCTestCase {
    func testTappingThePageBringsUpTheKeyboardAndTypes() throws {
        let app = XCUIApplication()
        app.launch()
        let window = app.windows.firstMatch
        XCTAssertTrue(window.waitForExistence(timeout: 30))
        // The first frame waits on shader compilation; give it room before touching.
        sleep(8)

        window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10), "no keyboard after a tap")

        app.typeText("typed on a phone")
        app.typeText("\n")
        app.typeText("second line")
        // Autosave runs a moment after typing stops.
        sleep(2)
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.lifetime = .keepAlways
        add(shot)
    }
}
