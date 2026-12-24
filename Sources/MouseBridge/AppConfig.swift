// SPDX-License-Identifier: GPL-3.0-or-later

import Darwin
import Foundation

struct AppConfig: Codable, Equatable, Sendable {
    static let currentSchemaVersion = 5

    var schemaVersion = Self.currentSchemaVersion
    var middleAction = ""
    var backAction = "cmd+r"
    var forwardAction = "cmd+w"
    var horizontalLeftAction = ""
    var horizontalRightAction = ""
    var reverseVerticalScroll = false
    var reverseHorizontalScroll = false
    var scrollLines = 0
    var horizontalScrollLines = 0
    var primaryDPI = 1000
    var trackpadGestureEnabled = false
    var trackpadFingerCount = 3
    var trackpadAction = "cmd+w"
    var trackpadTapEnabled = false
    var trackpadAllowMoreFingers = false
    var trackpadTapMaxMilliseconds = 300
    var trackpadTapMaxMovement = 0.05

    init(
        middleAction: String = "",
        backAction: String = "cmd+r",
        forwardAction: String = "cmd+w",
        horizontalLeftAction: String = "",
        horizontalRightAction: String = "",
        reverseVerticalScroll: Bool = false,
        reverseHorizontalScroll: Bool = false,
        scrollLines: Int = 0,
        horizontalScrollLines: Int = 0,
        primaryDPI: Int = 1000,
        trackpadGestureEnabled: Bool = false,
        trackpadFingerCount: Int = 3,
        trackpadAction: String = "cmd+w",
        trackpadTapEnabled: Bool = false,
        trackpadAllowMoreFingers: Bool = false,
        trackpadTapMaxMilliseconds: Int = 300,
        trackpadTapMaxMovement: Double = 0.05
    ) {
        self.middleAction = middleAction
        self.backAction = backAction
        self.forwardAction = forwardAction
        self.horizontalLeftAction = horizontalLeftAction
        self.horizontalRightAction = horizontalRightAction
        self.reverseVerticalScroll = reverseVerticalScroll
        self.reverseHorizontalScroll = reverseHorizontalScroll
        self.scrollLines = scrollLines
        self.horizontalScrollLines = horizontalScrollLines
        self.primaryDPI = primaryDPI
        self.trackpadGestureEnabled = trackpadGestureEnabled
        self.trackpadFingerCount = trackpadFingerCount
        self.trackpadAction = trackpadAction
        self.trackpadTapEnabled = trackpadTapEnabled
        self.trackpadAllowMoreFingers = trackpadAllowMoreFingers
        self.trackpadTapMaxMilliseconds = trackpadTapMaxMilliseconds
        self.trackpadTapMaxMovement = trackpadTapMaxMovement
        normalize()
    }

    mutating func normalize() {
        schemaVersion = Self.currentSchemaVersion
        primaryDPI = Self.clampDPI(primaryDPI)
        scrollLines = min(20, max(0, scrollLines))
        horizontalScrollLines = min(20, max(0, horizontalScrollLines))
        trackpadFingerCount = min(5, max(2, trackpadFingerCount))
        trackpadTapMaxMilliseconds = min(1_000, max(50, trackpadTapMaxMilliseconds))
        trackpadTapMaxMovement = min(0.5, max(0.001, trackpadTapMaxMovement))
        horizontalLeftAction = Self.normalizeAction(horizontalLeftAction)
        horizontalRightAction = Self.normalizeAction(horizontalRightAction)
        middleAction = Self.normalizeAction(middleAction)
        backAction = Self.normalizeAction(backAction)
        forwardAction = Self.normalizeAction(forwardAction)
        trackpadAction = Self.normalizeAction(trackpadAction)
    }

    // Configuration spans all supported profiles. The HID controller selects
    // the nearest value actually supported by the connected mouse.
    static func clampDPI(_ value: Int) -> Int { min(8000, max(100, value)) }

    private static func normalizeAction(_ action: String) -> String {
        action.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    private enum CodingKeys: String, CodingKey {
        case schemaVersion
        case middleAction, backAction, forwardAction
        case horizontalLeftAction, horizontalRightAction
        case reverseVerticalScroll, reverseHorizontalScroll, scrollLines, horizontalScrollLines
        case primaryDPI
        case trackpadGestureEnabled, trackpadFingerCount, trackpadAction
        case trackpadTapEnabled, trackpadAllowMoreFingers
        case trackpadTapMaxMilliseconds, trackpadTapMaxMovement
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        schemaVersion = try values.decodeIfPresent(Int.self, forKey: .schemaVersion) ?? 1
        middleAction = try values.decodeIfPresent(String.self, forKey: .middleAction) ?? ""
        backAction = try values.decodeIfPresent(String.self, forKey: .backAction) ?? "cmd+r"
        forwardAction = try values.decodeIfPresent(String.self, forKey: .forwardAction) ?? "cmd+w"
        horizontalLeftAction = try values.decodeIfPresent(String.self, forKey: .horizontalLeftAction) ?? ""
        horizontalRightAction = try values.decodeIfPresent(String.self, forKey: .horizontalRightAction) ?? ""
        reverseVerticalScroll = try values.decodeIfPresent(Bool.self, forKey: .reverseVerticalScroll) ?? false
        reverseHorizontalScroll = try values.decodeIfPresent(Bool.self, forKey: .reverseHorizontalScroll) ?? false
        scrollLines = try values.decodeIfPresent(Int.self, forKey: .scrollLines) ?? 0
        horizontalScrollLines = try values.decodeIfPresent(Int.self, forKey: .horizontalScrollLines) ?? 0
        primaryDPI = try values.decodeIfPresent(Int.self, forKey: .primaryDPI) ?? 1000
        trackpadGestureEnabled = try values.decodeIfPresent(Bool.self, forKey: .trackpadGestureEnabled) ?? false
        trackpadFingerCount = try values.decodeIfPresent(Int.self, forKey: .trackpadFingerCount) ?? 3
        trackpadAction = try values.decodeIfPresent(String.self, forKey: .trackpadAction) ?? "cmd+w"
        trackpadTapEnabled = try values.decodeIfPresent(Bool.self, forKey: .trackpadTapEnabled) ?? false
        trackpadAllowMoreFingers = try values.decodeIfPresent(Bool.self, forKey: .trackpadAllowMoreFingers) ?? false
        trackpadTapMaxMilliseconds = try values.decodeIfPresent(Int.self, forKey: .trackpadTapMaxMilliseconds) ?? 300
        trackpadTapMaxMovement = try values.decodeIfPresent(Double.self, forKey: .trackpadTapMaxMovement) ?? 0.05
        normalize()
    }

    func prettyJSONData() throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        return try encoder.encode(self)
    }
}

enum ConfigStoreError: LocalizedError {
    case createDirectory(Error)
    case read(Error)
    case decode(Error)
    case write(Error)

    var errorDescription: String? {
        switch self {
        case .createDirectory(let error): return "无法创建配置目录：\(error.localizedDescription)"
        case .read(let error): return "无法读取配置：\(error.localizedDescription)"
        case .decode(let error): return "配置格式无效：\(error.localizedDescription)"
        case .write(let error): return "无法写入配置：\(error.localizedDescription)"
        }
    }
}

@MainActor
final class ConfigStore {
    static let shared = ConfigStore()
    static let changed = Notification.Name("MouseBridgeConfigChanged")

    private(set) var config = AppConfig()
    private(set) var lastError: Error?
    let directoryURL: URL
    let fileURL: URL

    private var watcher: DispatchSourceFileSystemObject?
    private var reloadWorkItem: DispatchWorkItem?

    private convenience init() {
        let applicationSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        self.init(
            directoryURL: applicationSupport.appendingPathComponent("MouseBridge", isDirectory: true),
            legacyURL: applicationSupport.appendingPathComponent("LogiLite", isDirectory: true).appendingPathComponent("config.json")
        )
    }

    init(directoryURL: URL, legacyURL: URL? = nil) {
        self.directoryURL = directoryURL
        fileURL = directoryURL.appendingPathComponent("config.json")
        do {
            try FileManager.default.createDirectory(at: directoryURL, withIntermediateDirectories: true)
        } catch {
            lastError = ConfigStoreError.createDirectory(error)
            return
        }

        do {
            if !FileManager.default.fileExists(atPath: fileURL.path),
               let legacyURL,
               FileManager.default.fileExists(atPath: legacyURL.path) {
                try FileManager.default.copyItem(at: legacyURL, to: fileURL)
            }
        } catch {
            lastError = ConfigStoreError.write(error)
            return
        }

        var existingData: Data?
        if FileManager.default.fileExists(atPath: fileURL.path) {
            do {
                let (data, decoded) = try Self.readConfigWithData(at: fileURL)
                existingData = data
                config = decoded
            } catch {
                lastError = error
                // Only a decoding failure proves the file is malformed. An I/O
                // error must not rename a potentially valid configuration.
                if let storeError = error as? ConfigStoreError, case .decode = storeError {
                    preserveCorruptConfigIfNeeded()
                }
                return
            }
        }

        do {
            // A canonical rewrite is best effort: skip writing when the file on
            // disk already matches the canonical JSON, and keep decoded settings
            // if the directory is read-only, full, or temporarily unavailable.
            let canonicalData = try config.prettyJSONData()
            if existingData != canonicalData {
                try canonicalData.write(to: fileURL, options: .atomic)
            }
        } catch {
            lastError = ConfigStoreError.write(error)
        }
    }

    func save(_ newConfig: AppConfig) throws {
        var normalized = newConfig
        normalized.normalize()
        let canonicalData: Data
        do {
            canonicalData = try normalized.prettyJSONData()
        } catch {
            let wrapped = ConfigStoreError.write(error)
            lastError = wrapped
            throw wrapped
        }
        let diskMatches = (try? Data(contentsOf: fileURL)) == canonicalData
        if !diskMatches {
            do {
                try canonicalData.write(to: fileURL, options: .atomic)
            } catch {
                let wrapped = ConfigStoreError.write(error)
                lastError = wrapped
                throw wrapped
            }
        }
        lastError = nil
        if config != normalized {
            config = normalized
            NotificationCenter.default.post(name: Self.changed, object: normalized)
        }
    }

    func reloadFromDisk() {
        do {
            let loaded = try Self.readConfig(at: fileURL)
            lastError = nil
            if loaded != config {
                config = loaded
                NotificationCenter.default.post(name: Self.changed, object: loaded)
                DiagnosticLog.shared.write("configuration reloaded from disk")
            }
        } catch {
            lastError = error
            DiagnosticLog.shared.write("configuration reload FAILED: \(error.localizedDescription)")
        }
    }

    func startWatching() {
        guard watcher == nil else { return }
        let descriptor = open(directoryURL.path, O_EVTONLY)
        guard descriptor >= 0 else {
            DiagnosticLog.shared.write("configuration watcher open FAILED errno=\(errno)")
            return
        }
        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: descriptor,
            eventMask: [.write, .rename, .delete],
            queue: .main
        )
        source.setEventHandler { [weak self] in
            guard let self else { return }
            reloadWorkItem?.cancel()
            let work = DispatchWorkItem { [weak self] in self?.reloadFromDisk() }
            reloadWorkItem = work
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.15, execute: work)
        }
        source.setCancelHandler { close(descriptor) }
        watcher = source
        source.resume()
    }

    func stopWatching() {
        reloadWorkItem?.cancel()
        reloadWorkItem = nil
        watcher?.cancel()
        watcher = nil
    }

    private static func readConfig(at url: URL) throws -> AppConfig {
        try readConfigWithData(at: url).1
    }

    private static func readConfigWithData(at url: URL) throws -> (Data, AppConfig) {
        let data: Data
        do { data = try Data(contentsOf: url) }
        catch { throw ConfigStoreError.read(error) }
        do { return (data, try JSONDecoder().decode(AppConfig.self, from: data)) }
        catch { throw ConfigStoreError.decode(error) }
    }

    private func preserveCorruptConfigIfNeeded() {
        guard FileManager.default.fileExists(atPath: fileURL.path) else { return }
        let timestamp = Int(Date().timeIntervalSince1970)
        let backup = directoryURL.appendingPathComponent("config.corrupt-\(timestamp).json")
        try? FileManager.default.moveItem(at: fileURL, to: backup)
    }
}
