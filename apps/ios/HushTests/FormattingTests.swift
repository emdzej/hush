import XCTest

final class FormattingTests: XCTestCase {
    func testBytes() {
        XCTAssertEqual(Fmt.bytes(0), "0 B")
        XCTAssertEqual(Fmt.bytes(1023), "1023 B")
        XCTAssertEqual(Fmt.bytes(1536), "1.5 KB")
        XCTAssertEqual(Fmt.bytes(5 * 1_048_576), "5.0 MB")
    }

    func testAge() {
        let now = Date(timeIntervalSince1970: 1_000_000)
        func ms(_ ago: Int) -> UInt64 { UInt64((1_000_000 - ago) * 1000) }
        XCTAssertEqual(Fmt.age(ms: ms(3), now: now), "now")
        XCTAssertEqual(Fmt.age(ms: ms(45), now: now), "45 s")
        XCTAssertEqual(Fmt.age(ms: ms(300), now: now), "5 m")
        XCTAssertEqual(Fmt.age(ms: ms(7200), now: now), "2 h")
        XCTAssertEqual(Fmt.age(ms: ms(3 * 86400), now: now), "3 d")
    }

    func testRecoveryPhraseIsNumberedFrom1() {
        let w = Fmt.numberedWords("hour  fatal\nemotion")
        XCTAssertEqual(w.map(\.0), [1, 2, 3])
        XCTAssertEqual(w.map(\.1), ["hour", "fatal", "emotion"])
    }

    func testRecoveryFileHasWarningThenNumberedWords() {
        let f = Fmt.recoveryFile("hour fatal emotion")
        XCTAssertTrue(f.hasPrefix("Hush recovery phrase\n"))
        XCTAssertTrue(f.contains("Keep this file offline."))
        XCTAssertTrue(f.hasSuffix("1. hour\n2. fatal\n3. emotion\n"))
    }

    func testJoinCodesCompareIgnoringSpaces() {
        XCTAssertEqual(Fmt.digits("109 991"), "109991")
        XCTAssertEqual(Fmt.digits("109-991 "), "109991")
    }

    func testClipTitlePrefersNameThenSnippet() {
        XCTAssertEqual(Fmt.clipTitle(name: "a.pdf", snippet: "x", mime: "application/pdf", size: 10), "a.pdf")
        XCTAssertEqual(Fmt.clipTitle(name: nil, snippet: "two\nlines", mime: "text/plain", size: 9), "two lines")
        XCTAssertEqual(Fmt.clipTitle(name: nil, snippet: nil, mime: "image/png", size: 2048), "image/png · 2.0 KB")
        XCTAssertEqual(Fmt.clipTitle(name: "", snippet: "", mime: "text/plain", size: 0), "text/plain · 0 B", "empty strings count as absent")
    }

    func testHostNormalisation() {
        XCTAssertEqual(Fmt.host("https://www.GitHub.com/login"), "github.com")
        XCTAssertEqual(Fmt.host("github.com"), "github.com")
        XCTAssertEqual(Fmt.host("www.example.org/path"), "example.org")
        XCTAssertEqual(Fmt.host(""), "")
    }

    func testAutoFillMatchingSameSiteAndSubdomains() {
        XCTAssertTrue(Fmt.matches(entryURL: "https://github.com", service: "github.com"))
        XCTAssertTrue(Fmt.matches(entryURL: "https://gist.github.com", service: "github.com"))
        XCTAssertTrue(Fmt.matches(entryURL: "https://github.com", service: "api.github.com"))
        XCTAssertFalse(Fmt.matches(entryURL: "https://github.com", service: "notgithub.com"), "a suffix is not a subdomain")
        XCTAssertFalse(Fmt.matches(entryURL: "https://evil-github.com", service: "github.com"))
        XCTAssertFalse(Fmt.matches(entryURL: "", service: "github.com"))
    }
}
