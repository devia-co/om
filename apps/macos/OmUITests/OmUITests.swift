import OmStandIn
import XCTest

/// End-to-end tests: they start the real app and use it through its window,
/// the way a person would. The app talks to a stand-in server on this
/// machine (`StubServer`), never to the real one.
final class OmUITests: XCTestCase {
    private var server: StubServer!

    override func setUpWithError() throws {
        continueAfterFailure = false
        server = try StubServer()
    }

    override func tearDown() {
        server = nil
    }

    @MainActor
    func testSignsInReadsTheTimelineAndSignsOut() {
        server.show(pages: [
            [
                StubServer.entry(3, at: "2026-12-28T18:30:00Z", seconds: 62, transcription: "waiting"),
                StubServer.entry(
                    2, at: "2026-12-28T09:15:00Z", seconds: 41, transcription: "done",
                    text: "This morning I was thinking about the project. The server is in Germany."),
            ],
            [
                StubServer.entry(
                    1, at: "2026-12-27T21:05:00Z", seconds: 12, transcription: "done",
                    text: "Remember to buy coffee.")
            ],
        ])
        let app = launch()

        // Signed out: the timeline is not shown.
        XCTAssertTrue(element("signin.code", in: app).waitForExistence(timeout: 15))
        XCTAssertFalse(element("timeline.list", in: app).exists)
        XCTAssertFalse(element("signin.submit", in: app).isEnabled)

        // A wrong code is refused, and says so.
        enter(code: "111111", in: app)
        XCTAssertTrue(element("signin.problem", in: app).waitForExistence(timeout: 5))
        XCTAssertFalse(element("timeline.list", in: app).exists)

        // The right code opens the timeline, newest first.
        enter(code: StubServer.rightCode, in: app)
        XCTAssertTrue(element("timeline.list", in: app).waitForExistence(timeout: 5))
        let rows = app.descendants(matching: .any).matching(identifier: "timeline.entry")
        XCTAssertEqual(rows.count, 2)
        XCTAssertTrue(text(of: rows.element(boundBy: 0)).contains("Transcribing"))
        XCTAssertTrue(text(of: rows.element(boundBy: 1)).contains("thinking about the project"))
        XCTAssertTrue(element("detail.placeholder", in: app).exists)

        // Selecting an entry shows its whole text and what produced it.
        rows.element(boundBy: 1).click()
        XCTAssertTrue(element("detail.transcript", in: app).waitForExistence(timeout: 5))
        XCTAssertEqual(
            text(of: element("detail.transcript", in: app)),
            "This morning I was thinking about the project. The server is in Germany.")
        XCTAssertTrue(text(of: element("detail.model", in: app)).contains("ggml-medium-q5_0"))
        XCTAssertEqual(text(of: element("detail.language", in: app)), "Language heard: English")
        XCTAssertTrue(text(of: element("detail.arrived", in: app)).hasPrefix("Reached the server on "))

        // An entry still being transcribed says so, and gets its text by
        // itself once the server has it.
        rows.element(boundBy: 0).click()
        XCTAssertTrue(element("detail.status", in: app).waitForExistence(timeout: 5))
        server.show(pages: [
            [
                StubServer.entry(
                    3, at: "2026-12-28T18:30:00Z", seconds: 62, transcription: "done",
                    text: "The transcript arrived without asking."),
                StubServer.entry(
                    2, at: "2026-12-28T09:15:00Z", seconds: 41, transcription: "done",
                    text: "This morning I was thinking about the project. The server is in Germany."),
            ],
            [
                StubServer.entry(
                    1, at: "2026-12-27T21:05:00Z", seconds: 12, transcription: "done",
                    text: "Remember to buy coffee.")
            ],
        ])
        XCTAssertTrue(element("detail.transcript", in: app).waitForExistence(timeout: 10))
        XCTAssertEqual(
            text(of: element("detail.transcript", in: app)), "The transcript arrived without asking.")

        // Older entries come on request.
        element("timeline.more", in: app).click()
        XCTAssertTrue(rows.element(boundBy: 2).waitForExistence(timeout: 5))
        XCTAssertTrue(text(of: rows.element(boundBy: 2)).contains("Remember to buy coffee"))
        XCTAssertFalse(element("timeline.more", in: app).exists)

        // Signing out ends the session on the server and hides everything.
        element("toolbar.signout", in: app).click()
        XCTAssertTrue(element("signin.code", in: app).waitForExistence(timeout: 5))
        XCTAssertFalse(element("timeline.list", in: app).exists)
        XCTAssertEqual(server.signOutCount, 1)
    }

    @MainActor
    func testShowsAnEmptyTimelineAndALockedSignIn() {
        let app = launch()
        XCTAssertTrue(element("signin.code", in: app).waitForExistence(timeout: 15))

        // Too many wrong codes: sign-in says it is closed, and for how long.
        enter(code: StubServer.lockedCode, in: app)
        XCTAssertTrue(element("signin.problem", in: app).waitForExistence(timeout: 5))
        XCTAssertTrue(text(of: element("signin.problem", in: app)).contains("60 minutes"))

        // With nothing recorded yet, the timeline says so.
        enter(code: StubServer.rightCode, in: app)
        XCTAssertTrue(element("timeline.empty", in: app).waitForExistence(timeout: 5))
        XCTAssertTrue(element("detail.placeholder", in: app).exists)
    }

    @MainActor
    func testSaysWhenTheServerCannotBeReached() {
        // A local address nothing listens on.
        let app = launch(serverURL: "http://127.0.0.1:9")
        XCTAssertTrue(element("signin.code", in: app).waitForExistence(timeout: 15))

        enter(code: StubServer.rightCode, in: app)

        XCTAssertTrue(element("signin.problem", in: app).waitForExistence(timeout: 10))
        XCTAssertTrue(text(of: element("signin.problem", in: app)).contains("cannot be reached"))
    }

    @MainActor
    func testRefusesAnInvalidServerAddress() {
        let app = launch(serverURL: "not a url")

        XCTAssertTrue(element("configuration.invalid", in: app).waitForExistence(timeout: 15))
        XCTAssertFalse(element("signin.code", in: app).exists)
    }

    // MARK: Searching

    @MainActor
    func testSearchesTheTimeline() {
        server.show(pages: [
            [
                StubServer.entry(
                    3, at: "2026-12-28T18:30:00Z", seconds: 62, transcription: "done",
                    text: "The server is in Germany."),
                StubServer.entry(
                    2, at: "2026-12-28T09:15:00Z", seconds: 41, transcription: "done",
                    text: "This morning I was thinking about the project."),
            ],
            [
                StubServer.entry(
                    1, at: "2026-12-27T21:05:00Z", seconds: 12, transcription: "done",
                    text: "Remember to buy coffee.")
            ],
        ])
        let app = launch()
        signIn(to: app)
        let rows = app.descendants(matching: .any).matching(identifier: "timeline.entry")
        XCTAssertTrue(rows.element(boundBy: 1).waitForExistence(timeout: 5))
        XCTAssertEqual(rows.count, 2)

        // Typing finds an entry, here one that was not even loaded yet.
        let field = app.searchFields.firstMatch
        field.click()
        field.typeText("coffee")
        XCTAssertTrue(eventually { rows.count == 1 })
        XCTAssertTrue(text(of: rows.element(boundBy: 0)).contains("buy coffee"))

        // Words found nowhere say so.
        field.typeText(" unicorn")
        XCTAssertTrue(element("timeline.noresults", in: app).waitForExistence(timeout: 5))
        XCTAssertEqual(rows.count, 0)

        // Emptying the field brings the timeline back.
        field.typeKey("a", modifierFlags: .command)
        field.typeKey(.delete, modifierFlags: [])
        XCTAssertTrue(eventually { rows.count == 2 })
        XCTAssertFalse(element("timeline.noresults", in: app).exists)
    }

    // MARK: Recording

    @MainActor
    func testRecordsAVoiceNoteSendsItAndListensToIt() {
        let app = launch()
        signIn(to: app)
        XCTAssertTrue(element("timeline.empty", in: app).waitForExistence(timeout: 5))

        // Recording shows the clock, and a second recording cannot start.
        element("toolbar.record", in: app).click()
        XCTAssertTrue(element("recording.elapsed", in: app).waitForExistence(timeout: 5))
        XCTAssertTrue(element("recording.level", in: app).exists)
        XCTAssertFalse(element("toolbar.record", in: app).isEnabled)

        // Stop: the note is sent and appears at once, awaiting its text.
        stopAndAdd(in: app)
        let rows = app.descendants(matching: .any).matching(identifier: "timeline.entry")
        XCTAssertTrue(rows.element(boundBy: 0).waitForExistence(timeout: 10))
        XCTAssertEqual(rows.count, 1)
        XCTAssertTrue(text(of: rows.element(boundBy: 0)).contains("Transcribing"))
        XCTAssertFalse(element("recording.elapsed", in: app).exists)
        XCTAssertFalse(element("unsent.status", in: app).exists)
        XCTAssertTrue(element("toolbar.record", in: app).isEnabled)

        // The server received one whole FLAC file and one entry for it.
        XCTAssertEqual(server.storedRecordings.count, 1)
        XCTAssertTrue(server.storedRecordings[0].starts(with: Data("fLaC".utf8)))
        XCTAssertGreaterThan(server.storedRecordings[0].count, 10_000)
        XCTAssertEqual(server.createdEntryCount, 1)

        // It is selected, and its text replaces "transcribing" by itself.
        XCTAssertTrue(element("detail.status", in: app).waitForExistence(timeout: 5))
        server.finishTranscriptions(with: "This is a test recording.")
        XCTAssertTrue(element("detail.transcript", in: app).waitForExistence(timeout: 10))
        XCTAssertEqual(text(of: element("detail.transcript", in: app)), "This is a test recording.")

        // Listening fetches the recording, and ends by itself.
        element("detail.play", in: app).click()
        XCTAssertTrue(element("detail.stop", in: app).waitForExistence(timeout: 5))
        XCTAssertTrue(element("detail.play", in: app).waitForExistence(timeout: 10))
        XCTAssertEqual(server.recordingFetches, 1)
        XCTAssertFalse(element("detail.playproblem", in: app).exists)

        // It can also be stopped.
        element("detail.play", in: app).click()
        XCTAssertTrue(element("detail.stop", in: app).waitForExistence(timeout: 5))
        element("detail.stop", in: app).click()
        XCTAssertTrue(element("detail.play", in: app).waitForExistence(timeout: 2))
    }

    @MainActor
    func testAddsAPictureAndShowsItNextToVoiceNotes() {
        let app = launch()
        signIn(to: app)

        element("toolbar.addpictures", in: app).click()
        XCTAssertTrue(element("offered.add", in: app).waitForExistence(timeout: 5), "the pictures are shown first")
        element("offered.add", in: app).click()

        // It joins the timeline as a picture, selected and on screen.
        let rows = app.descendants(matching: .any).matching(identifier: "timeline.entry")
        XCTAssertTrue(rows.element(boundBy: 0).waitForExistence(timeout: 10))
        XCTAssertTrue(text(of: rows.element(boundBy: 0)).contains("Picture"))
        XCTAssertTrue(element("detail.picture", in: app).waitForExistence(timeout: 5))
        // It was added without being described: nothing reads it, and the
        // screen offers to.
        XCTAssertTrue(element("detail.describe", in: app).waitForExistence(timeout: 5))
        XCTAssertFalse(element("detail.reading", in: app).exists)
        XCTAssertFalse(element("picture.problem", in: app).exists)
        XCTAssertFalse(element("unsent.status", in: app).exists)
        // A picture is looked at, not played, and has no transcript.
        XCTAssertFalse(element("detail.play", in: app).exists)
        XCTAssertFalse(element("detail.status", in: app).exists)
        // The server received a PNG and an image entry for it.
        XCTAssertEqual(server.storedTypes, ["image/png"])
        XCTAssertEqual(server.createdKinds, ["image"])

        XCTAssertEqual(server.readingCount, 0)

        // Asked to describe it, the app has it read by its own reader (a
        // stand-in here, which takes a few seconds) and tells the server;
        // what the picture shows then appears under it, in words.
        element("detail.describe", in: app).click()
        XCTAssertTrue(element("detail.reading", in: app).waitForExistence(timeout: 5))
        // The words are folded away until asked for.
        XCTAssertTrue(element("detail.showdescription", in: app).waitForExistence(timeout: 20))
        XCTAssertFalse(element("detail.description", in: app).exists)
        element("detail.showdescription", in: app).click()
        XCTAssertTrue(element("detail.description", in: app).waitForExistence(timeout: 5))
        XCTAssertTrue(text(of: element("detail.description", in: app)).contains("the kettle fills the teapot"))
        // The app drew the diagram from the description and had it compared
        // with the picture, without being asked.
        XCTAssertTrue(text(of: element("detail.check", in: app)).contains("matches"))
        XCTAssertTrue(text(of: element("detail.doubt", in: app)).contains("a word under the teapot"))
        XCTAssertFalse(element("detail.reading", in: app).exists)
        // The diagram is drawn again from the description only on request,
        // to check one against the other.
        XCTAssertFalse(element("detail.diagram", in: app).exists)
        element("detail.compare", in: app).click()
        XCTAssertTrue(element("detail.diagram", in: app).waitForExistence(timeout: 5))

        // Asked to, the app has it read once more, and tells the server
        // again.
        XCTAssertEqual(server.readingCount, 1)
        element("detail.readagain", in: app).click()
        // The stand-in reader takes six seconds, as the first time.
        XCTAssertTrue(
            eventually(within: 20) { server.readingCount >= 2 },
            "the server was told what the picture shows \(server.readingCount) time(s)")
        XCTAssertTrue(element("detail.readagain", in: app).waitForExistence(timeout: 20))
        // Once more and no oftener: the button and the timeline's own turn
        // do not both read it.
        XCTAssertEqual(server.readingCount, 2)
        XCTAssertTrue(element("detail.diagram", in: app).exists)

        // A voice note recorded afterwards sits above it; going back to the
        // picture shows it again.
        element("toolbar.record", in: app).click()
        XCTAssertTrue(element("recording.stop", in: app).waitForExistence(timeout: 5))
        stopAndAdd(in: app)
        XCTAssertTrue(element("detail.status", in: app).waitForExistence(timeout: 10))
        XCTAssertEqual(rows.count, 2)
        XCTAssertEqual(server.createdKinds, ["voice", "image"])
        rows.element(boundBy: 1).click()
        XCTAssertTrue(element("detail.picture", in: app).waitForExistence(timeout: 5))
    }

    @MainActor
    func testPastesAPictureAndTypesWhatItSays() {
        let app = launch()
        signIn(to: app)

        // Pasted, the picture is shown and not yet added.
        element("toolbar.paste", in: app).click()
        XCTAssertTrue(element("paste.picture", in: app).waitForExistence(timeout: 5))
        XCTAssertEqual(server.createdEntryCount, 0)

        // Let go of, nothing is added.
        element("paste.cancel", in: app).click()
        XCTAssertTrue(eventually { !self.element("paste.picture", in: app).exists })
        XCTAssertEqual(server.createdEntryCount, 0)

        // Pasted again, with what it says typed: it joins the timeline as a
        // picture with those words, selected and on screen.
        element("toolbar.paste", in: app).click()
        let words = element("paste.words", in: app)
        XCTAssertTrue(words.waitForExistence(timeout: 5))
        words.click()
        words.typeText("Invoice 2041, due in March")
        element("paste.add", in: app).click()

        let rows = app.descendants(matching: .any).matching(identifier: "timeline.entry")
        XCTAssertTrue(rows.element(boundBy: 0).waitForExistence(timeout: 10))
        XCTAssertTrue(text(of: rows.element(boundBy: 0)).contains("Invoice 2041, due in March"))
        XCTAssertTrue(element("detail.picture", in: app).waitForExistence(timeout: 5))
        XCTAssertFalse(element("paste.picture", in: app).exists)
        XCTAssertFalse(element("picture.problem", in: app).exists)
        XCTAssertEqual(server.storedTypes, ["image/png"])
        XCTAssertEqual(server.createdKinds, ["image"])
        XCTAssertEqual(server.createdBodies, ["Invoice 2041, due in March"])
    }

    @MainActor
    func testAnnotatesAPictureByTextAndByVoice() {
        // Added to be described, with no reader on this Mac: it waits, and
        // nothing arrives to push the notes down while they are clicked.
        let app = launch(readsPictures: false)
        signIn(to: app)
        element("toolbar.addpictures", in: app).click()
        XCTAssertTrue(
            element("offered.adddescribed", in: app).waitForExistence(timeout: 5), "the pictures are shown first")
        element("offered.adddescribed", in: app).click()
        XCTAssertTrue(element("detail.picture", in: app).waitForExistence(timeout: 10))
        XCTAssertTrue(element("detail.reading", in: app).waitForExistence(timeout: 5))

        // A typed note about the picture appears under it, and the picture
        // stays on screen.
        let field = element("note.field", in: app)
        XCTAssertFalse(element("note.save", in: app).isEnabled)
        field.click()
        field.typeText("The error shows after login.")
        element("note.save", in: app).click()
        let annotations = app.descendants(matching: .any).matching(identifier: "detail.annotation")
        XCTAssertTrue(annotations.element(boundBy: 0).waitForExistence(timeout: 10))
        XCTAssertTrue(text(of: annotations.element(boundBy: 0)).contains("The error shows after login."))
        XCTAssertTrue(element("detail.picture", in: app).exists)
        XCTAssertFalse(element("note.problem", in: app).exists)
        XCTAssertEqual(server.createdKinds, ["text", "image"])

        // So does a spoken one, whose words arrive once it is transcribed.
        XCTAssertTrue(element("detail.recordabout", in: app).isEnabled)
        element("detail.recordabout", in: app).click()
        XCTAssertTrue(element("recording.stop", in: app).waitForExistence(timeout: 5), "the recording starts")
        stopAndAdd(in: app)
        XCTAssertTrue(annotations.element(boundBy: 1).waitForExistence(timeout: 10))
        XCTAssertTrue(element("detail.picture", in: app).exists)
        XCTAssertEqual(server.createdKinds, ["voice", "text", "image"])
        XCTAssertEqual(server.createdAnnotationCount, 2)
        server.finishTranscriptions(with: "This is a test recording.")
        XCTAssertTrue(eventually { self.text(of: annotations.element(boundBy: 1)).contains("This is a test recording.") })

        // They are with the picture, and are not rows of the timeline.
        let rows = app.descendants(matching: .any).matching(identifier: "timeline.entry")
        XCTAssertEqual(rows.count, 1)
        XCTAssertFalse(text(of: rows.element(boundBy: 0)).contains("The error shows after login."))

        // Searched for, a note is found like any other entry.
        let search = app.searchFields.firstMatch
        search.click()
        search.typeText("login")
        XCTAssertTrue(eventually { self.text(of: rows.element(boundBy: 0)).contains("The error shows after login.") })
        XCTAssertEqual(rows.count, 1)
    }

    @MainActor
    func testWritesANoteOfItsOwn() {
        let app = launch()
        signIn(to: app)

        // A note of its own is written in an editor, which takes the
        // keyboard once its page is ready. Nothing is saved before
        // something is written.
        element("toolbar.write", in: app).click()
        XCTAssertTrue(element("note.editor", in: app).waitForExistence(timeout: 15))
        XCTAssertFalse(element("note.save", in: app).isEnabled)
        app.typeText("Call the landlord tomorrow.")
        XCTAssertTrue(eventually { self.element("note.save", in: app).isEnabled })
        element("note.save", in: app).click()

        let rows = app.descendants(matching: .any).matching(identifier: "timeline.entry")
        XCTAssertTrue(rows.element(boundBy: 0).waitForExistence(timeout: 10))
        XCTAssertTrue(text(of: rows.element(boundBy: 0)).contains("Call the landlord tomorrow."))
        XCTAssertTrue(element("detail.body", in: app).waitForExistence(timeout: 5))
        XCTAssertEqual(text(of: element("detail.body", in: app)), "Call the landlord tomorrow.")
        // Typed text is neither played nor transcribed.
        XCTAssertFalse(element("detail.play", in: app).exists)
        XCTAssertFalse(element("detail.status", in: app).exists)
        XCTAssertEqual(server.createdKinds, ["text"])
        XCTAssertEqual(server.createdAnnotationCount, 0)
    }

    @MainActor
    func testWritesADocumentThatSavesItselfAndIsFormattedWithTheButtons() {
        let app = launch()
        signIn(to: app)

        // A document is started from the toolbar and is written where it
        // is shown. It has no title until it says something.
        element("toolbar.document", in: app).click()
        // The buttons over the text work once it can be typed in. The web
        // view itself is not found by its name in this part of the window,
        // as the first run of this journey on main showed.
        XCTAssertTrue(element("format.heading2", in: app).waitForExistence(timeout: 15))
        XCTAssertTrue(eventually(within: 15) { self.element("format.heading2", in: app).isEnabled })
        let rows = app.descendants(matching: .any).matching(identifier: "timeline.entry")
        XCTAssertTrue(rows.element(boundBy: 0).waitForExistence(timeout: 10))
        XCTAssertTrue(text(of: rows.element(boundBy: 0)).contains("(untitled)"))

        // The first line is made a heading with a button, and the next an
        // item of a list. It saves itself: there is no button for that.
        element("format.heading2", in: app).click()
        app.typeText("Harbour plan\n")
        element("format.bullets", in: app).click()
        app.typeText("buy rope")
        XCTAssertTrue(eventually(within: 15) { self.server.documents == ["## Harbour plan\n\n* buy rope\n"] })
        XCTAssertTrue(eventually { self.text(of: self.element("document.status", in: app)) == "Saved" })
        // It is called by its first words, in its row and over the text.
        XCTAssertTrue(eventually { self.text(of: rows.element(boundBy: 0)).contains("Harbour plan") })
        XCTAssertEqual(text(of: element("document.title", in: app)), "Harbour plan")

        // A table is put in with a button too.
        element("format.table", in: app).click()
        XCTAssertTrue(eventually(within: 15) { self.server.documents.first?.contains("| :- | :- |") == true })
        // And taken away with another, whole.
        element("format.deleteTable", in: app).click()
        XCTAssertTrue(eventually(within: 15) { self.server.documents.first?.contains("| :- | :- |") == false })
        XCTAssertEqual(server.createdKinds, ["document"])

        // ⌘F looks for words in the document: some that are not there,
        // and then some that are.
        app.typeKey("f", modifierFlags: .command)
        let find = element("find.field", in: app)
        XCTAssertTrue(find.waitForExistence(timeout: 5))
        find.typeText("anchor\r")
        XCTAssertTrue(element("find.missing", in: app).waitForExistence(timeout: 5))
        find.typeKey("a", modifierFlags: .command)
        find.typeText("rope\r")
        XCTAssertTrue(eventually { !self.element("find.missing", in: app).exists })
        element("find.done", in: app).click()
        XCTAssertTrue(eventually { !find.exists })

        // With the timeline out of the way the document is alone: no title
        // line, no buttons in the toolbar, only the text and its format row.
        let sidebar = app.toolbars.buttons.matching(
            NSPredicate(format: "identifier CONTAINS[c] 'sidebar' OR label CONTAINS[c] 'sidebar'")
        ).firstMatch
        XCTAssertTrue(sidebar.waitForExistence(timeout: 5))
        sidebar.click()
        XCTAssertTrue(eventually { !self.element("document.title", in: app).exists })
        XCTAssertFalse(element("toolbar.record", in: app).exists)
        XCTAssertTrue(element("format.heading2", in: app).exists)
        XCTAssertTrue(element("document.status", in: app).exists)
        // The timeline back, everything is back.
        sidebar.click()
        XCTAssertTrue(element("document.title", in: app).waitForExistence(timeout: 5))
        XCTAssertTrue(element("toolbar.record", in: app).exists)
    }

    @MainActor
    func testKeepsAVideoPlaysItAndWritesANoteAboutAStretchOfIt() {
        let app = launch()
        signIn(to: app)

        // A video is kept by its address, which is not taken until it is
        // one on the web.
        element("toolbar.link", in: app).click()
        let address = element("link.address", in: app)
        XCTAssertTrue(address.waitForExistence(timeout: 5))
        address.click()
        address.typeText("youtu.be/aqz-KE-bpKQ")
        XCTAssertFalse(element("link.add", in: app).isEnabled)
        address.typeKey("a", modifierFlags: .command)
        address.typeText("https://youtu.be/aqz-KE-bpKQ")
        let why = element("link.words", in: app)
        why.click()
        why.typeText("Watch again")
        element("link.add", in: app).click()

        // The row says what the video is called, which was looked up.
        let rows = app.descendants(matching: .any).matching(identifier: "timeline.entry")
        XCTAssertTrue(rows.element(boundBy: 0).waitForExistence(timeout: 10))
        XCTAssertTrue(eventually { self.text(of: rows.element(boundBy: 0)).contains("How a harbour works") })
        XCTAssertTrue(text(of: rows.element(boundBy: 0)).contains("Watch again"))
        XCTAssertEqual(server.createdKinds, ["link"])

        // It plays in the window, with om's own controls. Under test a
        // stand-in two minutes long plays, and nothing is asked of YouTube.
        let clock = element("player.clock", in: app)
        XCTAssertTrue(clock.waitForExistence(timeout: 15))
        XCTAssertEqual(text(of: clock), "0:00 / 2:00")
        XCTAssertFalse(element("player.end", in: app).isEnabled)
        element("player.toggle", in: app).click()
        XCTAssertTrue(eventually(within: 10) { self.text(of: clock) != "0:00 / 2:00" })

        // A stretch is marked with two buttons while it plays.
        element("player.start", in: app).click()
        XCTAssertTrue(eventually(within: 10) { self.element("player.end", in: app).isEnabled })
        element("player.end", in: app).click()
        let marked = element("player.marked", in: app)
        XCTAssertTrue(marked.waitForExistence(timeout: 5))
        let stretch = text(of: marked)
        XCTAssertTrue(stretch.contains(" – "))
        element("player.toggle", in: app).click()

        // Ten seconds on, and ten back: the start is as far back as it goes.
        element("player.forward", in: app).click()
        XCTAssertTrue(eventually { self.text(of: clock).hasPrefix("0:1") })
        element("player.back", in: app).click()
        element("player.back", in: app).click()
        XCTAssertTrue(eventually { self.text(of: clock) == "0:00 / 2:00" })

        // The window is given to the video: the timeline goes away, and
        // comes back when the window is taken back.
        // Captions are off until asked for, and can be put away again.
        let captions = element("player.captions", in: app)
        XCTAssertTrue(captions.exists)
        captions.click()
        captions.click()

        // The button says what pressing it does.
        let wide = element("player.wide", in: app)
        XCTAssertEqual(wide.label, "Larger Video")
        wide.click()
        XCTAssertTrue(eventually { !rows.element(boundBy: 0).isHittable })
        XCTAssertTrue(clock.exists)
        XCTAssertTrue(eventually { wide.label == "Smaller Video" })
        wide.click()
        XCTAssertTrue(eventually { rows.element(boundBy: 0).isHittable })

        // The button at the top of the window hides the timeline and
        // brings it back, whatever was done with the video before.
        let sidebar = app.toolbars.buttons.matching(
            NSPredicate(format: "identifier CONTAINS[c] 'sidebar' OR label CONTAINS[c] 'sidebar'")
        ).firstMatch
        XCTAssertTrue(sidebar.waitForExistence(timeout: 5))
        sidebar.click()
        XCTAssertTrue(eventually { !rows.element(boundBy: 0).isHittable })
        sidebar.click()
        XCTAssertTrue(eventually { rows.element(boundBy: 0).isHittable })

        // The note written then is about that stretch, and says so. The
        // video stays at the top; what is under it is scrolled to.
        let field = element("note.field", in: app)
        reveal(field, in: app)
        // The notes about a video come right under it, before the rest
        // that is known of the entry (issue 165).
        XCTAssertLessThan(field.frame.minY, element("detail.date", in: app).frame.minY)
        field.click()
        field.typeText("The crane is explained here.")
        element("note.save", in: app).click()
        let span = element("detail.annotation.span", in: app)
        XCTAssertTrue(span.waitForExistence(timeout: 10))
        reveal(span, in: app)
        XCTAssertEqual(text(of: span), stretch)
        XCTAssertEqual(text(of: element("detail.annotation", in: app)), "The crane is explained here.")
        // The marks are gone once used.
        XCTAssertFalse(marked.exists)
        XCTAssertEqual(server.createdAnnotationCount, 1)

        // Clicking the note's stretch plays the video from where it starts.
        let before = text(of: clock)
        span.click()
        XCTAssertTrue(eventually(within: 10) { self.text(of: clock) != before })
    }

    @MainActor
    func testPutsANoteInAScopeAndTakesItOut() {
        let app = launch()
        signIn(to: app)
        element("toolbar.write", in: app).click()
        XCTAssertTrue(element("note.editor", in: app).waitForExistence(timeout: 15))
        app.typeText("Prune the roses.")
        XCTAssertTrue(eventually { self.element("note.save", in: app).isEnabled })
        element("note.save", in: app).click()
        let rows = app.descendants(matching: .any).matching(identifier: "timeline.entry")
        XCTAssertTrue(rows.element(boundBy: 0).waitForExistence(timeout: 10))

        // Typing a name and pressing Return puts the entry in that scope,
        // and the timeline says so.
        let scope = element("detail.scope", in: app)
        XCTAssertTrue(scope.waitForExistence(timeout: 5))
        scope.click()
        scope.typeText("garden\r")
        XCTAssertTrue(eventually { server.scopesInUse == ["garden"] })
        XCTAssertTrue(eventually { self.text(of: rows.element(boundBy: 0)).contains("garden") })
        // The mark is not a row of its own.
        XCTAssertEqual(rows.count, 1)
        XCTAssertEqual(server.createdKinds, ["text"])

        // Over the timeline, that scope can be the only one shown: the
        // server is asked for it alone. Then all of them again.
        let shown = element("timeline.scope", in: app)
        XCTAssertTrue(shown.waitForExistence(timeout: 5))
        shown.click()
        XCTAssertTrue(app.menuItems["garden"].waitForExistence(timeout: 5))
        app.menuItems["garden"].click()
        XCTAssertTrue(eventually { self.server.exchanges.contains { $0.path == "/entries" && $0.query.contains("scope") } })
        XCTAssertEqual(rows.count, 1)
        shown.click()
        XCTAssertTrue(app.menuItems["All Scopes"].waitForExistence(timeout: 5))
        app.menuItems["All Scopes"].click()
        XCTAssertTrue(eventually { !(self.server.exchanges.last { $0.path == "/entries" }?.query.contains("scope") ?? true) })

        // Emptying the field takes it out again.
        scope.click()
        scope.typeKey("a", modifierFlags: .command)
        scope.typeText(XCUIKeyboardKey.delete.rawValue + "\r")
        XCTAssertTrue(eventually { server.scopesInUse.isEmpty })
        XCTAssertTrue(eventually { !self.text(of: rows.element(boundBy: 0)).contains("garden") })
    }

    @MainActor
    func testKeepsAPictureThatCouldNotBeSentAndSendsItOnTryAgain() {
        server.refusesUploads = true
        let app = launch()
        signIn(to: app)

        element("toolbar.addpictures", in: app).click()
        XCTAssertTrue(element("offered.add", in: app).waitForExistence(timeout: 5), "the pictures are shown first")
        element("offered.add", in: app).click()

        XCTAssertTrue(element("unsent.retry", in: app).waitForExistence(timeout: 10))
        XCTAssertTrue(text(of: element("unsent.status", in: app)).contains("Not sent"))
        XCTAssertTrue(element("timeline.empty", in: app).exists)

        server.refusesUploads = false
        element("unsent.retry", in: app).click()

        XCTAssertTrue(element("detail.picture", in: app).waitForExistence(timeout: 10))
        XCTAssertFalse(element("unsent.status", in: app).exists)
        XCTAssertEqual(server.createdKinds, ["image"])
    }

    @MainActor
    func testListensToAVoiceNoteAndThrowsItAwayBeforeAddingAnother() {
        let app = launch()
        signIn(to: app)

        element("toolbar.record", in: app).click()
        XCTAssertTrue(element("recording.stop", in: app).waitForExistence(timeout: 5))
        element("recording.stop", in: app).click()

        // Stopped, it is not in the log: it waits, to be listened to.
        XCTAssertTrue(element("stopped.add", in: app).waitForExistence(timeout: 5))
        XCTAssertTrue(element("stopped.length", in: app).exists)
        XCTAssertFalse(element("toolbar.record", in: app).isEnabled, "nothing else is recorded meanwhile")
        XCTAssertEqual(server.uploadAttempts, 0)
        element("stopped.play", in: app).click()

        // Thrown away: nothing was sent, and nothing is in the timeline.
        element("stopped.discard", in: app).click()
        XCTAssertTrue(eventually { !element("stopped.add", in: app).exists })
        XCTAssertTrue(element("timeline.empty", in: app).exists)
        XCTAssertEqual(server.uploadAttempts, 0)
        XCTAssertEqual(server.createdEntryCount, 0)

        // Recorded again, and added this time.
        XCTAssertTrue(eventually { element("toolbar.record", in: app).isEnabled })
        element("toolbar.record", in: app).click()
        XCTAssertTrue(element("recording.stop", in: app).waitForExistence(timeout: 5))
        stopAndAdd(in: app)
        XCTAssertTrue(eventually { server.createdKinds == ["voice"] })
        XCTAssertFalse(element("stopped.add", in: app).exists)
    }

    @MainActor
    func testShowsAPictureBeforeAddingItAndLetsGoOfIt() {
        let app = launch()
        signIn(to: app)

        element("toolbar.addpictures", in: app).click()

        // Shown first; nothing is sent yet.
        XCTAssertTrue(element("offered.picture", in: app).waitForExistence(timeout: 5))
        XCTAssertEqual(server.uploadAttempts, 0)
        element("offered.discard", in: app).click()

        XCTAssertTrue(eventually { !element("offered.add", in: app).exists })
        XCTAssertTrue(element("timeline.empty", in: app).exists)
        XCTAssertEqual(server.uploadAttempts, 0)
        XCTAssertEqual(server.createdEntryCount, 0)
    }

    @MainActor
    func testRecordsFromTheMenuBarAndWithTheKeyCombination() {
        let app = launch()
        signIn(to: app)

        // From the item in the menu bar: record, stop, add.
        let item = app.statusItems.firstMatch
        XCTAssertTrue(item.waitForExistence(timeout: 5), "om has an item in the menu bar")
        item.click()
        app.menuItems["Record"].click()
        XCTAssertTrue(element("recording.stop", in: app).waitForExistence(timeout: 5), "the recording starts")
        item.click()
        app.menuItems["Stop"].click()
        XCTAssertTrue(element("stopped.add", in: app).waitForExistence(timeout: 5), "stopped, it waits")
        item.click()
        app.menuItems["Add"].click()
        XCTAssertTrue(eventually { server.createdKinds == ["voice"] })

        // With the key combination: once to start, once more to stop.
        XCTAssertTrue(eventually { element("toolbar.record", in: app).isEnabled })
        app.typeKey("r", modifierFlags: [.control, .option, .command])
        XCTAssertTrue(element("recording.stop", in: app).waitForExistence(timeout: 5), "the keys start a recording")
        app.typeKey("r", modifierFlags: [.control, .option, .command])
        XCTAssertTrue(element("stopped.add", in: app).waitForExistence(timeout: 5), "and stop it")
        element("stopped.discard", in: app).click()
        XCTAssertTrue(eventually { server.createdKinds == ["voice"] && !element("stopped.add", in: app).exists })
    }

    @MainActor
    func testCancellingARecordingSendsNothing() {
        let app = launch()
        signIn(to: app)

        element("toolbar.record", in: app).click()
        XCTAssertTrue(element("recording.cancel", in: app).waitForExistence(timeout: 5))
        element("recording.cancel", in: app).click()

        XCTAssertTrue(element("toolbar.record", in: app).waitForExistence(timeout: 5))
        XCTAssertFalse(element("recording.elapsed", in: app).exists)
        XCTAssertTrue(element("toolbar.record", in: app).isEnabled)
        XCTAssertTrue(element("timeline.empty", in: app).exists)
        XCTAssertFalse(element("unsent.status", in: app).exists)
        XCTAssertEqual(server.uploadAttempts, 0)
        XCTAssertEqual(server.createdEntryCount, 0)
    }

    @MainActor
    func testKeepsARecordingWhoseUploadFailedAndSendsItOnTryAgain() {
        server.refusesUploads = true
        let app = launch()
        signIn(to: app)

        element("toolbar.record", in: app).click()
        XCTAssertTrue(element("recording.stop", in: app).waitForExistence(timeout: 5))
        stopAndAdd(in: app)

        // Not in the timeline, but not lost: it waits, and says why.
        XCTAssertTrue(element("unsent.retry", in: app).waitForExistence(timeout: 10))
        XCTAssertTrue(text(of: element("unsent.status", in: app)).contains("Not sent"))
        XCTAssertTrue(element("timeline.empty", in: app).exists)
        XCTAssertEqual(server.createdEntryCount, 0)

        // Still failing: it stays.
        element("unsent.retry", in: app).click()
        XCTAssertTrue(element("unsent.retry", in: app).waitForExistence(timeout: 10))
        XCTAssertEqual(server.uploadAttempts, 2)

        // Once the server is well, trying again delivers it, once.
        server.refusesUploads = false
        element("unsent.retry", in: app).click()
        let rows = app.descendants(matching: .any).matching(identifier: "timeline.entry")
        XCTAssertTrue(rows.element(boundBy: 0).waitForExistence(timeout: 10))
        XCTAssertEqual(rows.count, 1)
        XCTAssertFalse(element("unsent.status", in: app).exists)
        XCTAssertEqual(server.storedRecordings.count, 1)
        XCTAssertEqual(server.createdEntryCount, 1)
    }

    @MainActor
    func testSaysWhyARecordingWasRefusedAndDiscardsIt() {
        // The server takes nothing as large as the test recording.
        server.largestUpload = 1000
        let app = launch()
        signIn(to: app)

        element("toolbar.record", in: app).click()
        XCTAssertTrue(element("recording.stop", in: app).waitForExistence(timeout: 5))
        stopAndAdd(in: app)

        // It waits, and says why trying again is no use.
        XCTAssertTrue(element("unsent.discard", in: app).waitForExistence(timeout: 10))
        let status = text(of: element("unsent.status", in: app))
        XCTAssertTrue(status.contains("the server accepts up to 64 MB"), status)

        // Discarding asks first, and saying no keeps it.
        element("unsent.discard", in: app).click()
        let confirm = app.descendants(matching: .button)
            .matching(NSPredicate(format: "identifier == %@ OR label == %@", "unsent.discard.confirm", "Discard Recording"))
            .firstMatch
        XCTAssertTrue(confirm.waitForExistence(timeout: 5))
        app.typeKey(.escape, modifierFlags: [])
        XCTAssertTrue(element("unsent.status", in: app).waitForExistence(timeout: 5))

        // Saying yes removes it, and the server never had it.
        element("unsent.discard", in: app).click()
        XCTAssertTrue(confirm.waitForExistence(timeout: 5))
        confirm.click()
        XCTAssertTrue(eventually { !self.element("unsent.status", in: app).exists })
        XCTAssertTrue(element("timeline.empty", in: app).exists)
        XCTAssertEqual(server.storedRecordings.count, 0)
        XCTAssertEqual(server.createdEntryCount, 0)
    }

    @MainActor
    func testSaysWhenTheMicrophoneIsRefused() {
        let app = launch(audio: "refused")
        signIn(to: app)

        element("toolbar.record", in: app).click()

        XCTAssertTrue(element("recording.problem", in: app).waitForExistence(timeout: 5))
        XCTAssertTrue(text(of: element("recording.problem", in: app)).contains("microphone"))
        XCTAssertFalse(element("recording.elapsed", in: app).exists)
        XCTAssertTrue(element("toolbar.record", in: app).isEnabled)
        XCTAssertEqual(server.uploadAttempts, 0)
    }

    // MARK: Helpers

    @MainActor
    /// Stops the recording under way and adds it to the log without
    /// listening to it first.
    private func stopAndAdd(in app: XCUIApplication) {
        element("recording.stop", in: app).click()
        XCTAssertTrue(element("stopped.add", in: app).waitForExistence(timeout: 5), "the stopped recording waits")
        element("stopped.add", in: app).click()
    }

    @MainActor
    private func signIn(to app: XCUIApplication) {
        XCTAssertTrue(element("signin.code", in: app).waitForExistence(timeout: 15))
        enter(code: StubServer.rightCode, in: app)
        XCTAssertTrue(element("toolbar.record", in: app).waitForExistence(timeout: 5))
    }

    /// Starts the app pointed at the stand-in server (or at `serverURL`),
    /// signed out, and never at the real server, the person's Keychain or
    /// the microphone: recording gives a prepared file (or, with
    /// `audio: "refused"`, behaves as if the microphone had been refused).
    @MainActor
    private func launch(
        serverURL: String? = nil, audio: String = "fixture", readsPictures: Bool = true
    ) -> XCUIApplication {
        let app = XCUIApplication()
        if !readsPictures {
            app.launchEnvironment["OM_READER"] = "none"
        }
        app.launchEnvironment["OM_SERVER_URL"] = serverURL ?? server.url.absoluteString
        app.launchEnvironment["OM_SESSION"] = "memory"
        app.launchEnvironment["OM_REFRESH_SECONDS"] = "1"
        app.launchEnvironment["OM_AUDIO"] = audio
        // "Add Pictures" adds a prepared picture: no system file panel.
        app.launchEnvironment["OM_PICTURES"] = "fixture"
        // In English whatever the machine's language, so that the tests can
        // look for words.
        app.launchArguments += ["-AppleLanguages", "(en)", "-AppleLocale", "en_GB"]
        app.launch()
        return app
    }

    @MainActor
    private func enter(code: String, in app: XCUIApplication) {
        let field = element("signin.code", in: app)
        field.click()
        field.typeText(code + "\n")
    }

    /// Waits up to five seconds, or as many as said, for something to
    /// become true.
    @MainActor
    private func eventually(within seconds: TimeInterval = 5, _ condition: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            Thread.sleep(forTimeInterval: 0.2)
        }
        return condition()
    }

    /// Scrolls what is about an entry until something in it can be clicked.
    @MainActor
    private func reveal(_ element: XCUIElement, in app: XCUIApplication) {
        let about = app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.7, dy: 0.85))
        for _ in 0..<8 where !element.isHittable {
            about.scroll(byDeltaX: 0, deltaY: -120)
        }
    }

    /// The words an element shows. Depending on its kind they are exposed as
    /// its label or as its value.
    @MainActor
    private func text(of element: XCUIElement) -> String {
        let value = element.value as? String ?? ""
        return value.isEmpty ? element.label : value
    }

    /// Finds anything on screen by the identifier the app gave it.
    @MainActor
    private func element(_ identifier: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any)[identifier].firstMatch
    }
}
