import Foundation
import os

enum YouTubeError: LocalizedError, Equatable {
    /// The helper's Python environment hasn't been installed.
    case notSetUp
    /// No sign-in, or YouTube no longer accepts the saved one.
    case signInNeeded(String)
    case missing(String)
    case network(String)
    case failed(String)
    /// The helper stopped while a request waited; the next request starts it again.
    case helperStopped

    var errorDescription: String? {
        switch self {
        case .notSetUp: L10n.string("YouTube Music isn't set up yet.")
        case .helperStopped: L10n.string("Tint's YouTube Music helper stopped. Try again.")
        case let .signInNeeded(message), let .missing(message), let .network(message), let .failed(message): message
        }
    }
}

/// Where answers about YouTube Music come from: Tint's helper process, or
/// recorded answers in the offline tests.
protocol YouTubeTransport: Sendable {
    /// `arguments` is a JSON object, or nil for none. Returns the answer's `result` as JSON.
    func call(_ operation: String, arguments: Data?) async throws -> Data
    /// Grows each time the helper starts, so a caller knows when its sign-in has to be sent again.
    var launches: Int { get async }
}

/// What the helper needs on this Mac, and where it keeps its things:
/// `~/Library/Application Support/Floe/YouTube` holds a Python environment
/// (`venv`, with ytmusicapi and yt-dlp) and the cookie file yt-dlp reads.
struct YouTubeEnvironment: Sendable {
    var root: URL
    var script: URL?

    static let standard = YouTubeEnvironment(
        root: .applicationSupportDirectory.appending(path: "Floe/YouTube", directoryHint: .isDirectory),
        // FLOE_YOUTUBE_HELPER points a development build at the script in the checkout.
        script: ProcessInfo.processInfo.environment["FLOE_YOUTUBE_HELPER"].map(URL.init(fileURLWithPath:))
            ?? Bundle.main.url(forResource: "tint_youtube", withExtension: "py")
    )

    var python: URL { root.appending(path: "venv/bin/python3") }
    /// Written when an install finished, so a half-made environment isn't used.
    private var marker: URL { root.appending(path: "venv/.tint-ready") }

    var isInstalled: Bool {
        FileManager.default.isExecutableFile(atPath: python.path) && FileManager.default.fileExists(atPath: marker.path)
    }

    /// A Python new enough for ytmusicapi (3.10). The one in the Command Line
    /// Tools is 3.9, so python.org's and Homebrew's are looked for first.
    static func systemPython() -> URL? {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let candidates = [
            "/Library/Frameworks/Python.framework/Versions/Current/bin/python3",
            "/opt/homebrew/bin/python3", "/usr/local/bin/python3",
            "\(home)/.local/bin/python3", "/usr/bin/python3",
        ]
        return candidates.lazy.map(URL.init(fileURLWithPath:)).first { url in
            guard FileManager.default.isExecutableFile(atPath: url.path) else { return false }
            let answer = try? run(url, ["-c", "import sys; print(int(sys.version_info >= (3, 10)))"])
            return answer?.trimmingCharacters(in: .whitespacesAndNewlines) == "1"
        }
    }

    /// yt-dlp solves YouTube's player challenges in a JavaScript runtime. An app
    /// started from the Dock has no shell PATH, so the usual places are looked in.
    static func javaScriptRuntime() -> (name: String, path: String)? {
        let files = FileManager.default
        let home = files.homeDirectoryForCurrentUser.path
        var candidates: [(String, String)] = [
            ("deno", "/opt/homebrew/bin/deno"), ("deno", "\(home)/.deno/bin/deno"), ("deno", "/usr/local/bin/deno"),
            ("node", "/opt/homebrew/bin/node"), ("node", "/usr/local/bin/node"),
        ]
        let nvm = "\(home)/.nvm/versions/node"
        if let versions = try? files.contentsOfDirectory(atPath: nvm) {
            let newest = versions.sorted { $0.compare($1, options: .numeric) == .orderedDescending }
            candidates += newest.map { ("node", "\(nvm)/\($0)/bin/node") }
        }
        candidates += [("bun", "/opt/homebrew/bin/bun"), ("bun", "\(home)/.bun/bin/bun")]
        return candidates.first { files.isExecutableFile(atPath: $0.1) }.map { (name: $0.0, path: $0.1) }
    }

    /// What the helper runs on, as found on this Mac, for the sign-in card to say.
    struct Tools: Equatable, Sendable {
        var python: Bool
        /// "node", "deno" or "bun"; nil when none was found.
        var javaScript: String?
        var ready: Bool { python && javaScript != nil }
    }

    /// Starts a Python to ask its version (tens of milliseconds), so not on the
    /// main thread. An installed environment has its own Python.
    func tools() -> Tools {
        Tools(python: isInstalled || Self.systemPython() != nil, javaScript: Self.javaScriptRuntime()?.name)
    }

    /// Makes the environment and installs (or updates) the two packages. Takes
    /// about half a minute; call it off the main thread.
    func install() throws {
        guard let system = Self.systemPython() else {
            throw YouTubeError.failed(L10n.string("YouTube Music needs Python 3.10 or newer. Install it from python.org or with Homebrew, then try again."))
        }
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        try? FileManager.default.removeItem(at: marker)
        if !FileManager.default.isExecutableFile(atPath: python.path) {
            _ = try Self.run(system, ["-m", "venv", root.appending(path: "venv").path])
        }
        _ = try Self.run(python, ["-m", "pip", "install", "--quiet", "--disable-pip-version-check", "--upgrade",
                                  "yt-dlp[default]", "ytmusicapi"])
        try Data().write(to: marker)
    }

    /// The output of a short command; throws with the end of what it printed if it fails.
    @discardableResult
    static func run(_ executable: URL, _ arguments: [String]) throws -> String {
        let process = Process()
        process.executableURL = executable
        process.arguments = arguments
        let output = Pipe()
        process.standardOutput = output
        process.standardError = output
        process.standardInput = FileHandle.nullDevice
        try process.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        let text = String(decoding: data, as: UTF8.self)
        guard process.terminationStatus == 0 else {
            throw YouTubeError.failed(String(text.suffix(400)).trimmingCharacters(in: .whitespacesAndNewlines))
        }
        return text
    }
}

/// Tint's YouTube Music helper (`Support/YouTube/tint_youtube.py`): a Python
/// process that asks YouTube Music through ytmusicapi and fetches songs with
/// yt-dlp. Both follow YouTube's changes upstream, which Tint couldn't keep up
/// with in Swift. It starts with the first request and ends with Tint (its
/// stdin closes). It is a process of its own beside Tint's memory: 40-53 MB
/// once started, 100-130 MB after it has fetched a few songs (yt-dlp loaded,
/// two or three of its downloaders kept between songs), measured with `ps` on
/// Python 3.14. It isn't started unless YouTube Music is used.
actor YouTubeHelper: YouTubeTransport {
    private let environment: YouTubeEnvironment
    private var process: Process?
    private var input: FileHandle?
    private var reader: Task<Void, Never>?
    private var pending: [Int: CheckedContinuation<Data, Error>] = [:]
    private var sequence = 0
    private var buffer = Data()
    private(set) var launches = 0
    private let log = Logger(subsystem: "com.antonchurchyn.floe", category: "youtube")

    init(environment: YouTubeEnvironment = .standard) {
        self.environment = environment
    }

    func call(_ operation: String, arguments: Data?) async throws -> Data {
        try start()
        sequence += 1
        let number = sequence
        var line = Data("{\"seq\":\(number),\"op\":\"\(operation)\"".utf8)
        if let arguments {
            line.append(Data(",\"args\":".utf8))
            line.append(arguments)
        }
        line.append(Data("}\n".utf8))
        return try await withCheckedThrowingContinuation { continuation in
            pending[number] = continuation
            do {
                try input?.write(contentsOf: line)
            } catch {
                pending[number] = nil
                continuation.resume(throwing: YouTubeError.helperStopped)
            }
        }
    }

    /// Ends the helper; the next request starts a fresh one.
    func stop() {
        process?.terminate()
        stopped()
    }

    private func start() throws {
        if process?.isRunning == true { return }
        guard environment.isInstalled, let script = environment.script else { throw YouTubeError.notSetUp }
        let process = Process()
        process.executableURL = environment.python
        var arguments = [script.path, "--state", environment.root.path]
        if let runtime = YouTubeEnvironment.javaScriptRuntime() {
            arguments += ["--js", "\(runtime.name)=\(runtime.path)"]
        }
        process.arguments = arguments
        let stdin = Pipe(), stdout = Pipe()
        process.standardInput = stdin
        process.standardOutput = stdout
        // yt-dlp's remarks; nothing reads them, and a full pipe would stall the helper.
        process.standardError = FileHandle.nullDevice
        let (chunks, feed) = AsyncStream.makeStream(of: Data.self)
        stdout.fileHandleForReading.readabilityHandler = { handle in
            let data = handle.availableData
            if data.isEmpty {
                handle.readabilityHandler = nil
                feed.finish()
            } else {
                feed.yield(data)
            }
        }
        // Writing to a helper that has died raises SIGPIPE, which would end Tint;
        // ignored, the write throws instead.
        signal(SIGPIPE, SIG_IGN)
        do {
            try process.run()
        } catch {
            stdout.fileHandleForReading.readabilityHandler = nil
            throw YouTubeError.failed(error.localizedDescription)
        }
        self.process = process
        input = stdin.fileHandleForWriting
        buffer.removeAll()
        launches += 1
        log.notice("YouTube helper started (\(self.launches))")
        // One task reads the chunks in the order they came; a task per chunk could swap two.
        reader = Task { [weak self] in
            for await chunk in chunks { await self?.receive(chunk) }
            await self?.stopped(process)
        }
    }

    private func receive(_ chunk: Data) {
        buffer.append(chunk)
        while let end = buffer.firstIndex(of: 0x0A) {
            let line = buffer[buffer.startIndex..<end]
            buffer.removeSubrange(buffer.startIndex...end)
            deliver(Data(line))
        }
    }

    private func deliver(_ line: Data) {
        guard let object = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
              let number = object["seq"] as? Int, let continuation = pending.removeValue(forKey: number)
        else { return }
        if object["ok"] as? Bool == true {
            let result = object["result"] ?? NSNull()
            if let data = try? JSONSerialization.data(withJSONObject: result, options: .fragmentsAllowed) {
                continuation.resume(returning: data)
            } else {
                continuation.resume(throwing: YouTubeError.failed("Unreadable answer"))
            }
            return
        }
        let message = object["error"] as? String ?? ""
        switch object["kind"] as? String {
        case "auth": continuation.resume(throwing: YouTubeError.signInNeeded(message))
        case "missing": continuation.resume(throwing: YouTubeError.missing(message))
        case "network": continuation.resume(throwing: YouTubeError.network(message))
        default: continuation.resume(throwing: YouTubeError.failed(message))
        }
    }

    /// `ended` is the process whose output closed; a newer one is left alone.
    private func stopped(_ ended: Process? = nil) {
        if let ended, ended !== process { return }
        reader?.cancel()
        reader = nil
        try? input?.close()
        input = nil
        process = nil
        let waiting = pending
        pending.removeAll()
        for continuation in waiting.values { continuation.resume(throwing: YouTubeError.helperStopped) }
    }
}
