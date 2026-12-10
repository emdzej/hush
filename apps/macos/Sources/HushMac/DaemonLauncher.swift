import Foundation
import HushKit

/// Makes sure hushd is there. The app is a thin client; the daemon does the work and keeps running without it.
enum DaemonLauncher {
    /// The `hushd` inside Hush.app. Only a development build (not a bundle) also looks on PATH and in the usual
    /// install folders: the installed app never starts some other `hushd` it happens to find (L13).
    static func locate() -> URL? {
        let fm = FileManager.default
        var dirs: [URL] = []
        if let exe = Bundle.main.executableURL { dirs.append(exe.deletingLastPathComponent()) }
        if let res = Bundle.main.resourceURL { dirs.append(res) }
        #if DEBUG
        if Bundle.main.bundleURL.pathExtension != "app" {
            for p in (ProcessInfo.processInfo.environment["PATH"] ?? "").split(separator: ":") { dirs.append(URL(fileURLWithPath: String(p))) }
            dirs += ["/opt/homebrew/bin", "/usr/local/bin", NSString("~/.cargo/bin").expandingTildeInPath].map { URL(fileURLWithPath: $0) }
        }
        #endif
        return dirs.map { $0.appendingPathComponent("hushd") }.first { fm.isExecutableFile(atPath: $0.path) }
    }

    /// Extra `hushd` arguments for tests; ignored in release builds.
    static var extraArgs: [String] {
        #if DEBUG
        let env = ProcessInfo.processInfo.environment
        // HUSHMAC_HUSHD_NAME: a device name with spaces, which the space-separated list cannot carry.
        return (env["HUSHMAC_HUSHD_ARGS"]?.split(separator: " ").map(String.init) ?? [])
            + (env["HUSHMAC_HUSHD_NAME"].map { ["--name", $0] } ?? [])
        #else
        return []
        #endif
    }

    /// The control socket in the App Group, for the extensions. A test run can leave it out (another Hush on this Mac
    /// may own it).
    static var groupSocket: String? {
        #if DEBUG
        if ProcessInfo.processInfo.environment["HUSHMAC_NO_GROUP_SOCKET"] != nil { return nil }
        #endif
        return HushPaths.groupSocketPath()
    }

    @discardableResult
    static func start() -> Process? {
        guard let exe = locate() else { return nil }
        let dir = HushPaths.dataDir()
        try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        let p = Process()
        p.executableURL = exe
        p.arguments = ["--data-dir", dir] + (groupSocket.map { ["--extra-socket", $0] } ?? [])
            + extraArgs
        let log = FileHandle(forWritingAtPath: dir + "/hushd.log") ?? {
            FileManager.default.createFile(atPath: dir + "/hushd.log", contents: nil)
            return FileHandle(forWritingAtPath: dir + "/hushd.log")
        }()
        p.standardOutput = log
        p.standardError = log
        do { try p.run() } catch { return nil }
        return p
    }

    /// Wait for the control socket to answer, starting hushd once if it is absent.
    static func ensureRunning(_ client: HushClient) async -> Bool {
        if (try? await client.status()) != nil {
            // A hushd started before the extensions existed has no socket in the App Group: restart it once.
            guard let g = groupSocket, !FileManager.default.fileExists(atPath: g) else { return true }
            _ = try? await client.quit()
            for _ in 0..<20 where (try? await client.status()) != nil { try? await Task.sleep(nanoseconds: 150_000_000) }
        }
        // A hushd that was just stopped (an update, a restart) may still hold its port for a moment, and the new one
        // then exits at once: try a few times before giving up.
        for _ in 0..<4 {
            guard let p = start() else { return false }
            for _ in 0..<40 {
                try? await Task.sleep(nanoseconds: 150_000_000)
                if (try? await client.status()) != nil { return true }
                if !p.isRunning { break }
            }
            try? await Task.sleep(nanoseconds: 1_000_000_000)
        }
        return false
    }
}
