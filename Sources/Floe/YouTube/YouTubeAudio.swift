import CoreAudio
import Foundation

enum YouTubeAudio {
    struct Monitor {
        enum Action: Equatable { case wait, listen(pid_t), hold, active, equalize(pid_t), unavailable }

        private var pid: pid_t?
        private var deliveries = 0
        private var turns = 0
        private var missing = 0
        private var silent = 0
        private var stalled = 0
        private(set) var eqFailed = false

        mutating func giveBackOutput() {
            eqFailed = true
            pid = nil
        }

        mutating func listening(after baseline: Int) {
            deliveries = baseline
            silent = 0
            stalled = 0
        }

        mutating func step(output: pid_t?, heard: Int, reads: Int, takingOver: Bool, wantsEQ: Bool) -> Action {
            guard let output else {
                pid = nil
                missing += 1
                return missing >= 12 ? .unavailable : .wait
            }
            missing = 0
            defer { deliveries = heard; turns = reads }
            if pid != output {
                pid = output
                silent = 0
                stalled = 0
                return .listen(output)
            }
            silent = deliveries == heard ? silent + 1 : 0
            stalled = takingOver && reads == turns ? stalled + 1 : 0
            if takingOver, silent >= 4 || stalled >= 2 {
                eqFailed = true
                return .listen(output)
            }
            if silent >= 10 { return .unavailable }
            guard silent == 0 else { return .hold }
            return wantsEQ && !eqFailed && !takingOver ? .equalize(output) : .active
        }
    }

    struct Output {
        let pid: pid_t
        let bundle: String
        let owner: pid_t
    }

    static func select(_ outputs: [Output], host: pid_t) -> pid_t? {
        let owned = outputs.filter {
            $0.pid > 0 && $0.pid != host && $0.owner == host &&
            ($0.bundle == "com.apple.WebKit.GPU" || $0.bundle == "com.apple.WebKit.WebContent")
        }
        return owned.count == 1 ? owned[0].pid : nil
    }

    private typealias ResponsiblePID = @convention(c) (pid_t) -> pid_t
    private static let responsible: ResponsiblePID? = {
        guard let handle = dlopen(nil, RTLD_LAZY) else { return nil }
        defer { dlclose(handle) }
        guard let symbol = dlsym(handle, "responsibility_get_pid_responsible_for_pid") else { return nil }
        return unsafeBitCast(symbol, to: ResponsiblePID.self)
    }()

    static func playerPID() -> pid_t? {
        guard let responsible, responsible(getpid()) == getpid(),
              let processes = try? AudioHardwareSystem.shared.processes else { return nil }
        let outputs = processes.compactMap { process -> Output? in
            guard let bundle = try? process.bundleID, bundle.hasPrefix("com.apple.WebKit."),
                  let pid = try? process.pid, (try? process.isRunningOutput) == true else { return nil }
            return Output(pid: pid, bundle: bundle, owner: responsible(pid))
        }
        return select(outputs, host: getpid())
    }
}
