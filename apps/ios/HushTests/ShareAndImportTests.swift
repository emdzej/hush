import XCTest
import AuthenticationServices

final class OutboxTests: XCTestCase {
    private var root: URL!
    override func setUp() { root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString) }
    override func tearDown() { try? FileManager.default.removeItem(at: root) }

    func testItemsDrainOldestFirstAndAreRemovedOnlyWhenSent() throws {
        let box = Outbox(root: root)
        try box.enqueue(data: Data("second".utf8), meta: .init(mime: "text/plain", name: nil, concealed: false, createdMs: 2))
        try box.enqueue(data: Data("first".utf8), meta: .init(mime: "text/plain", name: nil, concealed: true, createdMs: 1))
        XCTAssertEqual(box.pending().map(\.meta.createdMs), [1, 2])

        var sent: [String] = []
        struct Offline: Error {}
        // The first send fails: nothing is removed and order is kept for the next try.
        XCTAssertEqual(box.drain { _ in throw Offline() }, 0)
        XCTAssertEqual(box.pending().count, 2)
        XCTAssertEqual(box.drain { sent.append(String(decoding: try Data(contentsOf: $0.data), as: UTF8.self)) }, 2)
        XCTAssertEqual(sent, ["first", "second"])
        XCTAssertTrue(box.pending().isEmpty)
    }

    func testFilesAreCopiedNotReadAndHalfWrittenItemsAreIgnored() throws {
        let box = Outbox(root: root)
        let src = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".png")
        try Data(repeating: 7, count: 4096).write(to: src)
        try box.enqueue(file: src, meta: .init(mime: "image/png", name: "shot.png", concealed: false, createdMs: 5))
        try FileManager.default.createDirectory(at: root.appendingPathComponent(".tmp-partial"), withIntermediateDirectories: true)
        let items = box.pending()
        XCTAssertEqual(items.count, 1)
        XCTAssertEqual(items[0].meta.name, "shot.png")
        XCTAssertEqual(try Data(contentsOf: items[0].data).count, 4096)
    }
}

final class CredentialImportTests: XCTestCase {
    func testOtpauthURIIsBase32AndCarriesTheParameters() {
        XCTAssertEqual(OTPAuth.base32(Data("Hello!".utf8)), "JBSWY3DPEE")
        let uri = OTPAuth.uri(secret: Data("Hello!".utf8), issuer: "Example", account: "alex", digits: 6, period: 30, algorithm: "sha1")
        XCTAssertTrue(uri.hasPrefix("otpauth://totp/Example:alex?secret=JBSWY3DPEE"), uri)
        XCTAssertTrue(uri.contains("algorithm=SHA1") && uri.contains("digits=6") && uri.contains("period=30"), uri)
    }

    func testExportBecomesLoginsAndSkipsWhatHushDoesNotStore() throws {
        guard #available(iOS 26.0, *) else { throw XCTSkip("Credential Exchange needs iOS 26") }
        func field(_ v: String, _ t: ASImportableEditableField.FieldType = .string) -> ASImportableEditableField {
            ASImportableEditableField(id: nil, fieldType: t, value: v)
        }
        let login = ASImportableItem(
            id: Data([1]), created: Date(), lastModified: Date(), title: "Example",
            scope: ASImportableCredentialScope(urls: [URL(string: "https://example.com/login")!]),
            credentials: [
                .basicAuthentication(.init(userName: field("alex@example.com"), password: field("pw", .concealedString))),
                .totp(.init(secret: Data("Hello!".utf8), period: 30, digits: 6, userName: nil, algorithm: .sha1, issuer: "Example")),
                .note(.init(content: field("recovery codes in the safe"))),
            ])
        let untitled = ASImportableItem(
            id: Data([2]), created: Date(), lastModified: Date(), title: "",
            scope: ASImportableCredentialScope(urls: [URL(string: "https://bank.example")!]),
            credentials: [.basicAuthentication(.init(userName: field("alex-4821"), password: field("x")))])
        let noteOnly = ASImportableItem(id: Data([3]), created: Date(), lastModified: Date(), title: "Wi-Fi notes",
                                        credentials: [.note(.init(content: field("just a note")))])
        let export = ASExportedCredentialData(
            accounts: [ASImportableAccount(id: Data([9]), userName: "", email: "", collections: [], items: [login, untitled, noteOnly])],
            formatVersion: .v1, exporterRelyingPartyIdentifier: "apple.com", exporterDisplayName: "Passwords", timestamp: Date())

        let (logins, skipped) = CredentialExchange.logins(from: export)
        XCTAssertEqual(skipped, 1, "the note-only item has nothing Hush stores")
        XCTAssertEqual(logins.count, 2)
        XCTAssertEqual(logins[0].title, "Example")
        XCTAssertEqual(logins[0].url, "https://example.com/login")
        XCTAssertEqual(logins[0].username, "alex@example.com")
        XCTAssertEqual(logins[0].password, "pw")
        XCTAssertTrue(logins[0].otp.hasPrefix("otpauth://totp/Example:alex@example.com?secret=JBSWY3DPEE"), logins[0].otp)
        XCTAssertFalse(logins[0].notes.contains("otpauth"), "the code setup is its own field, not a note")
        XCTAssertTrue(logins[0].notes.contains("recovery codes in the safe"))
        XCTAssertEqual(logins[1].title, "bank.example", "an untitled item is named after its site")
    }
}
