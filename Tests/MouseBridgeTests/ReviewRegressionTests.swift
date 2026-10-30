// Review-only reproduction cases. Not part of the release branch.
import AppKit
import ApplicationServices
import XCTest
@testable import MouseBridge

final class ReviewRegressionTests: XCTestCase {
    private static func middle(_ type: CGEventType) throws -> CGEvent {
        try XCTUnwrap(CGEvent(mouseEventSource: nil, mouseType: type,
            mouseCursorPosition: .zero, mouseButton: .center))
    }

    func testPassThroughDownKeepsMatchingUpAfterBindingChanges() throws {
        var config = AppConfig(middleAction: "")
        let controller = EventTapController(configProvider: { config },
            enabledProvider: { true }, actionExecutor: { _, _ in })
        XCTAssertNotNil(controller.handle(type: .otherMouseDown, event: try Self.middle(.otherMouseDown)))
        config.middleAction = "cmd+r"
        XCTAssertNotNil(controller.handle(type: .otherMouseUp, event: try Self.middle(.otherMouseUp)),
            "An app that received the physical down must receive its matching up.")
    }

    func testConsumedDownKeepsMatchingUpConsumedAfterPause() throws {
        var enabled = true
        let controller = EventTapController(configProvider: { AppConfig(middleAction: "cmd+r") },
            enabledProvider: { enabled }, actionExecutor: { _, _ in })
        XCTAssertNil(controller.handle(type: .otherMouseDown, event: try Self.middle(.otherMouseDown)))
        enabled = false
        XCTAssertNil(controller.handle(type: .otherMouseUp, event: try Self.middle(.otherMouseUp)),
            "Pausing must not leak an orphan physical up into the application.")
    }

    func testInvalidExternalActionDoesNotDisableMiddleButton() async throws {
        try await MainActor.run {
            let store = ConfigStore.shared
            let original = store.config
            defer { try? store.save(original) }
            try store.save(AppConfig(middleAction: ""))
            try Data(#"{"middleAction":"cmd+typo"}"#.utf8).write(to: store.fileURL, options: .atomic)
            store.reloadFromDisk()
            // A bad action may reject the reload or pass the physical input through.
            let config = store.config
            let controller = EventTapController(configProvider: { config },
                enabledProvider: { true }, actionExecutor: { _, _ in })
            XCTAssertNotNil(controller.handle(type: .otherMouseDown, event: try Self.middle(.otherMouseDown)),
                "An unexecutable action loaded from JSON must not swallow the button.")
        }
    }

    func testSavingAnotherFieldPreservesExternallyChangedBinding() async throws {
        try await MainActor.run {
            _ = NSApplication.shared
            let store = ConfigStore.shared
            let original = store.config
            defer { try? store.save(original) }
            try store.save(AppConfig(middleAction: ""))
            let controller = SettingsWindowController()
            let window = try XCTUnwrap(controller.window)
            defer { window.close() }
            let root = try XCTUnwrap(window.contentView)
            let views = Self.descendants(root)
            let mapping = try XCTUnwrap(views.compactMap { $0 as? MouseMappingView }.first)
            // User edits one field while CLI or an editor updates another.
            mapping.backField.stringValue = "cmd+t"
            var external = store.config
            external.middleAction = "cmd+left click"
            try external.prettyJSONData().write(to: store.fileURL, options: .atomic)
            store.reloadFromDisk()
            let save = try XCTUnwrap(views.compactMap { $0 as? NSButton }.first { $0.title == "保存并应用" })
            NSApp.sendAction(try XCTUnwrap(save.action), to: save.target, from: save)
            XCTAssertEqual(store.config.backAction, "cmd+t")
            XCTAssertEqual(store.config.middleAction, "cmd+left click",
                "Saving an unrelated GUI edit must not revert a newer external binding.")
        }
    }

    @MainActor private static func descendants(_ root: NSView) -> [NSView] {
        [root] + root.subviews.flatMap { descendants($0) }
    }
}
