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

    @Test(arguments: ["", "not a url", "ftp://example.org", "https://", "/only/a/path"])
    func refusesAnUnusableOverride(_ value: String) {
        #expect(throws: AppEnvironment.ConfigurationError.invalidServerURL(value)) {
            try AppEnvironment(variables: ["OM_SERVER_URL": value])
        }
    }
}
