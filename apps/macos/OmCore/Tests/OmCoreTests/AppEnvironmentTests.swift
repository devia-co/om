import Foundation
import Testing

@testable import OmCore

@Suite struct AppEnvironmentTests {
    @Test func usesTheRealServerWhenNothingIsSet() throws {
        let environment = try AppEnvironment(variables: [:])

        #expect(environment.serverURL == URL(string: "https://om.devia.co"))
    }

    @Test func usesTheOverrideWhenSet() throws {
        let environment = try AppEnvironment(variables: ["OM_SERVER_URL": "http://127.0.0.1:8080"])

        #expect(environment.serverURL == URL(string: "http://127.0.0.1:8080"))
    }

    @Test func keepsTheSessionInTheKeychainUnlessToldOtherwise() throws {
        #expect(try !AppEnvironment(variables: [:]).keepsSessionInMemory)
        #expect(try !AppEnvironment(variables: ["OM_SESSION": "keychain"]).keepsSessionInMemory)
        #expect(try AppEnvironment(variables: ["OM_SESSION": "memory"]).keepsSessionInMemory)
    }

    @Test func recordsFromTheMicrophoneUnlessToldOtherwise() throws {
        #expect(try AppEnvironment(variables: [:]).audio == .microphone)
        #expect(try AppEnvironment(variables: ["OM_AUDIO": "anything"]).audio == .microphone)
        #expect(try AppEnvironment(variables: ["OM_AUDIO": "fixture"]).audio == .fixture)
        #expect(try AppEnvironment(variables: ["OM_AUDIO": "refused"]).audio == .refused)
    }

    @Test func readsPicturesUnlessToldNotTo() throws {
        #expect(try AppEnvironment(variables: [:]).readsPictures)
        #expect(try AppEnvironment(variables: ["OM_READER": "anything"]).readsPictures)
        #expect(try !AppEnvironment(variables: ["OM_READER": "none"]).readsPictures)
    }

    @Test func opensTheFilePanelForPicturesUnlessToldOtherwise() throws {
        #expect(try !AppEnvironment(variables: [:]).addsPreparedPicture)
        #expect(try !AppEnvironment(variables: ["OM_PICTURES": "anything"]).addsPreparedPicture)
        #expect(try AppEnvironment(variables: ["OM_PICTURES": "fixture"]).addsPreparedPicture)
    }

    @Test(arguments: [(nil, 10), ("3", 3), ("0", 1), ("-5", 1), ("soon", 10)] as [(String?, Int)])
    func looksForTranscriptsEveryFewSeconds(value: String?, seconds: Int) throws {
        let variables = value.map { ["OM_REFRESH_SECONDS": $0] } ?? [:]

        #expect(try AppEnvironment(variables: variables).refreshInterval == .seconds(seconds))
    }

    @Test(arguments: ["", "not a url", "ftp://example.org", "https://", "/only/a/path"])
    func refusesAnUnusableOverride(_ value: String) {
        #expect(throws: AppEnvironment.ConfigurationError.invalidServerURL(value)) {
            try AppEnvironment(variables: ["OM_SERVER_URL": value])
        }
    }
}
