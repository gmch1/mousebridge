import AppKit
import ApplicationServices
import XCTest
@testable import MouseBridge

final class ReviewSecondPassTests: XCTestCase {
    func testMovingOutAndBackIsNotATap() {
        let recognizer = MultitouchGestureRecognizer(settings: .init(
            enabled: true, fingerCount: 3, tapEnabled: true, allowMoreFingers: false,
            maximumTapDuration: 0.3, maximumTapMovement: 0.05))
        for (time, x) in [(10.0, 0.2), (10.08, 0.5), (10.16, 0.2)] {
            XCTAssertFalse(recognizer.processFrame(
                points: Array(repeating: TrackpadTouchPoint(x: x, y: 0.3), count: 3), timestamp: time))
        }
        XCTAssertFalse(recognizer.processFrame(points: [], timestamp: 10.20),
            "Exceeding the movement limit must disqualify the whole contact, even after returning to its origin.")
    }

    func testReversedLineOverrideKeepsAllVerticalFieldsInSameDirection() throws {
        for sideWheel in [false, true] {
            let controller = EventTapController(configProvider: {
                AppConfig(horizontalLeftAction: "scroll up", reverseVerticalScroll: true, scrollLines: 4)
            }, enabledProvider: { true }, actionExecutor: { _, _ in })
            let event = try XCTUnwrap(CGEvent(scrollWheelEvent2Source: nil, units: .line,
                wheelCount: 2, wheel1: sideWheel ? 0 : 1, wheel2: sideWheel ? 1 : 0, wheel3: 0))
            // Give the original packet explicit nonzero line, fixed-point and pixel distances.
            event.setDoubleValueField(sideWheel ? .scrollWheelEventFixedPtDeltaAxis2 : .scrollWheelEventFixedPtDeltaAxis1, value: 1.25)
            event.setIntegerValueField(sideWheel ? .scrollWheelEventPointDeltaAxis2 : .scrollWheelEventPointDeltaAxis1, value: 13)
            XCTAssertNotNil(controller.handle(type: .scrollWheel, event: event))
            XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventDeltaAxis1), -4)
            XCTAssertLessThan(event.getIntegerValueField(.scrollWheelEventPointDeltaAxis1), 0,
                "A pixel-reading app must see the same reversed direction; sideWheel=\(sideWheel)")
            XCTAssertLessThan(event.getDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1), 0,
                "A fixed-point-reading app must see the same reversed direction; sideWheel=\(sideWheel)")
        }
    }

    func testReadableConfigSurvivesFailureToRewriteAtStartup() async throws {
        try await MainActor.run {
            let store = ConfigStore.shared
            let original = store.config
            let permissions = try FileManager.default.attributesOfItem(atPath: store.directoryURL.path)[.posixPermissions]!
            defer {
                try? FileManager.default.setAttributes([.posixPermissions: permissions], ofItemAtPath: store.directoryURL.path)
                try? store.save(original)
            }
            try store.save(AppConfig(middleAction: "cmd+left click", primaryDPI: 2150))
            try FileManager.default.setAttributes([.posixPermissions: 0o555], ofItemAtPath: store.directoryURL.path)
            let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            let process = Process()
            process.executableURL = root.appendingPathComponent(".build/debug/MouseBridge")
            process.arguments = ["config", "get"]
            let output = Pipe()
            process.standardOutput = output
            process.standardError = Pipe()
            try process.run()
            let data = output.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            XCTAssertEqual(process.terminationStatus, 0)
            let loaded = try JSONDecoder().decode(AppConfig.self, from: data)
            XCTAssertEqual(loaded.middleAction, "cmd+left click", "A failed canonical rewrite must not discard a successfully read configuration.")
            XCTAssertEqual(loaded.primaryDPI, 2150)
        }
    }
}
