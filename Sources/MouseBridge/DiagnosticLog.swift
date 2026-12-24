// SPDX-License-Identifier: GPL-3.0-or-later

import Foundation

final class DiagnosticLog: @unchecked Sendable {
    static let shared = DiagnosticLog()
    static let verboseEvents = ProcessInfo.processInfo.environment["MOUSEBRIDGE_DEBUG_EVENTS"] == "1"
    static let defaultMaxFileSizeBytes: UInt64 = 2 * 1024 * 1024

    let fileURL: URL
    private let maxFileSizeBytes: UInt64
    private let queue = DispatchQueue(label: "mousebridge.diagnostic-log")
    private var handle: FileHandle?
    private var currentSize: UInt64 = 0
    private let formatter = ISO8601DateFormatter()

    private convenience init() {
        let logs = FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("Logs", isDirectory: true)
        try? FileManager.default.createDirectory(at: logs, withIntermediateDirectories: true)
        self.init(fileURL: logs.appendingPathComponent("MouseBridge.log"))
    }

    init(fileURL: URL, maxFileSizeBytes: UInt64 = defaultMaxFileSizeBytes) {
        self.fileURL = fileURL
        self.maxFileSizeBytes = max(1024, maxFileSizeBytes)
    }

    func resetForLaunch() {
        queue.sync {
            try? handle?.close()
            handle = nil
            currentSize = 0
            FileManager.default.createFile(atPath: fileURL.path, contents: nil)
            handle = try? FileHandle(forWritingTo: fileURL)
            writeUnlocked("=== MouseBridge diagnostic session started ===")
        }
    }

    func write(_ message: String) {
        queue.async { [weak self] in self?.writeUnlocked(message) }
    }

    func writeEvent(_ message: @autoclosure () -> String) {
        guard Self.verboseEvents else { return }
        write(message())
    }

    func flushForTesting() {
        queue.sync {}
    }

    private func openHandleIfNeeded() throws {
        if handle != nil { return }
        let directory = fileURL.deletingLastPathComponent()
        if !FileManager.default.fileExists(atPath: directory.path) {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        }
        if !FileManager.default.fileExists(atPath: fileURL.path) {
            FileManager.default.createFile(atPath: fileURL.path, contents: nil)
        }
        let opened = try FileHandle(forWritingTo: fileURL)
        currentSize = try opened.seekToEnd()
        handle = opened
    }

    private func rotateIfNeeded(adding incomingBytes: UInt64) throws {
        guard currentSize + incomingBytes > maxFileSizeBytes else { return }
        try? handle?.close()
        handle = nil
        let backupURL = fileURL.appendingPathExtension("1")
        try? FileManager.default.removeItem(at: backupURL)
        if FileManager.default.fileExists(atPath: fileURL.path) {
            try? FileManager.default.moveItem(at: fileURL, to: backupURL)
        }
        FileManager.default.createFile(atPath: fileURL.path, contents: nil)
        handle = try FileHandle(forWritingTo: fileURL)
        currentSize = 0
    }

    private func writeUnlocked(_ message: String) {
        guard let data = "\(formatter.string(from: Date())) \(message)\n".data(using: .utf8) else { return }
        do {
            try openHandleIfNeeded()
            try rotateIfNeeded(adding: UInt64(data.count))
            try handle?.write(contentsOf: data)
            currentSize += UInt64(data.count)
        } catch {
            // Diagnostics must never interfere with input handling.
        }
    }
}
