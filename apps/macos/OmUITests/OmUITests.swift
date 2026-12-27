import XCTest

/// End-to-end tests: they start the real app and use it through its window,
/// the way a person would.
final class OmUITests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func testOpensWithAnEmptyTimeline() {
        let app = XCUIApplication()
        // A local address nothing listens on: the tests must never reach the
        // real server.
        app.launchEnvironment["OM_SERVER_URL"] = "http://127.0.0.1:9"
        app.launch()

        XCTAssertTrue(app.windows.firstMatch.waitForExistence(timeout: 15))
        XCTAssertTrue(element("timeline.empty", in: app).waitForExistence(timeout: 5))
        XCTAssertTrue(element("detail.placeholder", in: app).exists)
        XCTAssertFalse(element("configuration.invalid", in: app).exists)
    }

    @MainActor
    func testRefusesAnInvalidServerAddress() {
        let app = XCUIApplication()
        app.launchEnvironment["OM_SERVER_URL"] = "not a url"
        app.launch()

        XCTAssertTrue(element("configuration.invalid", in: app).waitForExistence(timeout: 15))
        XCTAssertFalse(element("timeline.empty", in: app).exists)
    }

    /// Finds anything on screen by the identifier the app gave it.
    @MainActor
    private func element(_ identifier: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any)[identifier].firstMatch
    }
}
