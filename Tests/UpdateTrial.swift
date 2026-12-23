import Foundation

/// Has the Swift app's own updater, as its copies in use have it, put a release in the place of a
/// copy of that app (`scripts/try-swift-update.sh`). It asks GitHub, and touches that copy alone.
@main
enum UpdateTrial {
    static func main() async {
        let arguments = CommandLine.arguments
        let app = URL(fileURLWithPath: arguments[1])
        let info = NSDictionary(contentsOf: app.appendingPathComponent("Contents/Info.plist"))
        guard let name = info?["CFBundleIdentifier"] as? String, let running = (info?["CFBundleShortVersionString"] as? String).flatMap(AppVersion.init),
              let endpoint = URL(string: arguments[2])
        else { return fail("there is no Tint at \(app.path)") }
        var feed = UpdateFeed()
        feed.endpoint = endpoint
        do {
            guard let release = try await feed.latest(), release.version > running, let archive = release.archive, let signature = release.signature
            else { return fail("\(running) is offered nothing it can install") }
            let folder = app.deletingLastPathComponent().appendingPathComponent("download")
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let zip = folder.appendingPathComponent(UpdateFeed.archiveName)
            try await feed.download(archive, to: zip)
            let installer = UpdateInstaller(app: app, bundleIdentifier: name, running: running)
            let installed = try await installer.install(archive: zip, signature: try await feed.signature(at: signature))
            try? FileManager.default.removeItem(at: installed.staging)
            print("\(running) became \(installed.version)")
        } catch { fail("\(running) refuses it: \(error)") }
    }

    static func fail(_ why: String) {
        print("FAIL: \(why)")
        exit(1)
    }
}
