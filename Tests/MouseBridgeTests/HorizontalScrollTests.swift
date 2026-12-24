// SPDX-License-Identifier: GPL-3.0-or-later

import ApplicationServices
import XCTest
@testable import MouseBridge

final class HorizontalScrollTests: XCTestCase {
    func testOldSettingsKeepNativeHorizontalScrollingAndRoundTripNewBindings() throws {
        let legacy = try JSONDecoder().decode(AppConfig.self, from: Data(#"{"schemaVersion":3,"middleAction":"cmd+left click","primaryDPI":2150}"#.utf8))
        XCTAssertEqual(legacy.horizontalLeftAction, "")
        XCTAssertEqual(legacy.horizontalRightAction, "")
        XCTAssertEqual(legacy.middleAction, "cmd+left click")
        XCTAssertEqual(legacy.primaryDPI, 2150)
        XCTAssertEqual(legacy.schemaVersion, AppConfig.currentSchemaVersion)
        let configured = AppConfig(horizontalLeftAction: " CTRL+SHIFT+TAB ", horizontalRightAction: " CTRL+TAB ")
        XCTAssertEqual(configured.horizontalLeftAction, "ctrl+shift+tab")
        XCTAssertEqual(try JSONDecoder().decode(AppConfig.self, from: configured.prettyJSONData()), configured)
    }

    func testDirectionsHaveIndependentCooldownsWithoutDelayedBacklog() {
        var mapper = HorizontalScrollMapper()
        let config = AppConfig(horizontalLeftAction: "ctrl+shift+tab", horizontalRightAction: "ctrl+tab")
        XCTAssertEqual(mapper.process(delta: 0.1, config: config, now: 10)?.action, "ctrl+shift+tab")
        XCTAssertEqual(mapper.process(delta: -0.1, config: config, now: 10)?.action, "ctrl+tab")
        for index in 1...19 {
            let decision = mapper.process(delta: index % 2 == 0 ? 1 : -1, config: config, now: 10 + Double(index) / 100)
            XCTAssertNotNil(decision)
            XCTAssertNil(decision?.action)
        }
        XCTAssertEqual(mapper.process(delta: -0.1, config: config, now: 10.25)?.action, "ctrl+tab")
        XCTAssertNil(mapper.process(delta: 0, config: config, now: 11))
        XCTAssertEqual(mapper.process(delta: 1, config: config, now: 12)?.action, "ctrl+shift+tab")
    }

    func testPairPresetsRecognizeOnlyExactPairs() {
        for preset in HorizontalWheelPreset.allCases {
            XCTAssertEqual(HorizontalWheelPreset.recognize(left: preset.pair.left, right: preset.pair.right), preset)
            XCTAssertTrue(HorizontalScrollMapper.isValidAction(preset.pair.left))
            XCTAssertTrue(HorizontalScrollMapper.isValidAction(preset.pair.right))
        }
        XCTAssertNil(HorizontalWheelPreset.recognize(left: "ctrl+tab", right: "ctrl+shift+tab"))
        XCTAssertNil(HorizontalWheelPreset.recognize(left: "cmd+r", right: "cmd+w"))
    }

    func testDefaultsDisableInvalidAndSettingsChange() {
        var mapper = HorizontalScrollMapper()
        var config = AppConfig(horizontalLeftAction: "none")
        XCTAssertNotNil(mapper.process(delta: 1, config: config, now: 1))
        XCTAssertNil(mapper.process(delta: -1, config: config, now: 1))
        config.horizontalLeftAction = "not-a-shortcut"
        XCTAssertNil(mapper.process(delta: 1, config: config, now: 1))
        config.horizontalLeftAction = "cmd+r"
        XCTAssertEqual(mapper.process(delta: 1, config: config, now: 1)?.action, "cmd+r")
        config.horizontalLeftAction = "cmd+w"
        XCTAssertEqual(mapper.process(delta: 1, config: config, now: 1.01)?.action, "cmd+w")
        mapper.reset()
        XCTAssertEqual(mapper.process(delta: 1, config: config, now: 1.02)?.action, "cmd+w")
    }

    func testMappedAxisIsRemovedWhileVerticalScrollAndReversalSurvive() throws {
        var actions: [String] = []
        let controller = EventTapController(
            configProvider: { AppConfig(horizontalLeftAction: "cmd+[", reverseVerticalScroll: true, reverseHorizontalScroll: true) },
            enabledProvider: { true }, actionExecutor: { action, _ in actions.append(action) }
        )
        let event = try wheel(x: 1, y: 2)
        let result = try XCTUnwrap(controller.handle(type: .scrollWheel, event: event))
        XCTAssertTrue(result.takeUnretainedValue() === event)
        XCTAssertEqual(actions, ["cmd+["])
        XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventDeltaAxis1), -2)
        XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventDeltaAxis2), 0)
        XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventPointDeltaAxis2), 0)
        XCTAssertEqual(event.getDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2), 0)
    }

    func testHighResolutionDirectionLocationAndRateLimitThroughEventHandler() throws {
        var actions: [String] = []
        var locations: [CGPoint] = []
        var time = 10.0
        let controller = EventTapController(
            configProvider: { AppConfig(horizontalLeftAction: "cmd+left click", horizontalRightAction: "cmd+]") },
            enabledProvider: { true },
            actionExecutor: { actions.append($0); locations.append($1) }, uptime: { time }
        )
        for index in 0..<3 {
            let event = try wheel(x: 0)
            event.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2, value: index == 2 ? -0.25 : 0.25)
            event.location = CGPoint(x: -100, y: 400)
            time = index == 2 ? 10.5 : 10 + Double(index) * 0.01
            XCTAssertNil(controller.handle(type: .scrollWheel, event: event))
        }
        XCTAssertEqual(actions, ["cmd+left click", "cmd+]"])
        XCTAssertEqual(locations, [CGPoint(x: -100, y: 400), CGPoint(x: -100, y: 400)])
    }

    func testUnmappedTrackpadInjectedAndPausedEventsPassThrough() throws {
        var enabled = true
        var calls = 0
        let controller = EventTapController(
            configProvider: { AppConfig(horizontalLeftAction: "cmd+[") }, enabledProvider: { enabled },
            actionExecutor: { _, _ in calls += 1 }
        )
        let right = try wheel(x: -1)
        XCTAssertNotNil(controller.handle(type: .scrollWheel, event: right))
        XCTAssertEqual(right.getIntegerValueField(.scrollWheelEventDeltaAxis2), -1)
        let trackpad = try wheel(x: 1)
        trackpad.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
        XCTAssertNotNil(controller.handle(type: .scrollWheel, event: trackpad))
        let injected = try wheel(x: 1)
        injected.setIntegerValueField(.eventSourceUserData, value: ShortcutExecutor.injectedMarker)
        XCTAssertNotNil(controller.handle(type: .scrollWheel, event: injected))
        enabled = false
        let paused = try wheel(x: 1)
        XCTAssertTrue(controller.handle(type: .scrollWheel, event: paused) != nil)
        XCTAssertEqual(calls, 0)
        enabled = true
        let resumed = try wheel(x: 1)
        XCTAssertNil(controller.handle(type: .scrollWheel, event: resumed))
        XCTAssertEqual(calls, 1)
    }

    func testDisabledHorizontalDirectionConsumesWithoutExecuting() throws {
        var calls = 0
        let controller = EventTapController(
            configProvider: { AppConfig(horizontalRightAction: "none") }, enabledProvider: { true },
            actionExecutor: { _, _ in calls += 1 }
        )
        let disabled = try wheel(x: -1)
        XCTAssertNil(controller.handle(type: .scrollWheel, event: disabled))
        XCTAssertEqual(calls, 0)
    }

    func testVerticalPresetRoundTripsAndDoesNotThrottleScroll() throws {
        let pair = HorizontalWheelPreset.vertical.pair
        let config = AppConfig(horizontalLeftAction: pair.left, horizontalRightAction: pair.right)
        XCTAssertEqual(try JSONDecoder().decode(AppConfig.self, from: config.prettyJSONData()), config)
        XCTAssertEqual(HorizontalWheelPreset.recognize(left: pair.right, right: pair.left), .verticalReversed)
        var mapper = HorizontalScrollMapper()
        for index in 0..<30 {
            let direction = index.isMultiple(of: 2) ? 1 : -1
            let decision = mapper.process(delta: Double(direction), config: config, now: 10)
            XCTAssertEqual(decision?.verticalDirection, direction)
            XCTAssertNil(decision?.action)
        }
        XCTAssertFalse(ShortcutExecutor.isValid("scroll up")) // Wheel-specific, not a keyboard action.
        XCTAssertFalse(HorizontalScrollMapper.isValidAction("cmd+scroll up"))
        XCTAssertFalse(HorizontalScrollMapper.isValidAction("scroll sideways"))
    }

    func testSideWheelScrollsVerticallyWithOriginalMagnitudeEveryPacket() throws {
        var calls = 0
        let controller = EventTapController(
            configProvider: { AppConfig(horizontalLeftAction: "scroll up", horizontalRightAction: "scroll down") },
            enabledProvider: { true }, actionExecutor: { _, _ in calls += 1 }, uptime: { 10 }
        )
        for x: Int32 in [1, 3, -2, -5, 1] {
            let event = try wheel(x: x, y: 2)
            let expectedPoint = event.getIntegerValueField(.scrollWheelEventPointDeltaAxis1)
                + event.getIntegerValueField(.scrollWheelEventPointDeltaAxis2)
            let expectedFixed = event.getDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1)
                + event.getDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2)
            event.location = CGPoint(x: 130, y: 240)
            XCTAssertNotNil(controller.handle(type: .scrollWheel, event: event))
            XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventDeltaAxis1), Int64(2 + x))
            XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventPointDeltaAxis1), expectedPoint)
            XCTAssertEqual(event.getDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1), expectedFixed, accuracy: 0.0001)
            XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventDeltaAxis2), 0)
            XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventPointDeltaAxis2), 0)
            XCTAssertEqual(event.getDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2), 0)
            XCTAssertEqual(event.location, CGPoint(x: 130, y: 240))
            XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventIsContinuous), 0)
        }
        XCTAssertEqual(calls, 0)
    }

    func testVerticalScrollRespectsDirectionSwapAndMainWheelSettings() throws {
        for swapped in [false, true] {
            for reversed in [false, true] {
                let pair = (swapped ? HorizontalWheelPreset.verticalReversed : .vertical).pair
                let controller = EventTapController(
                    configProvider: { AppConfig(horizontalLeftAction: pair.left, horizontalRightAction: pair.right,
                                                reverseVerticalScroll: reversed, reverseHorizontalScroll: true, scrollLines: 4) },
                    enabledProvider: { true }
                )
                for x: Int32 in [1, -1] {
                    let event = try wheel(x: x)
                    XCTAssertNotNil(controller.handle(type: .scrollWheel, event: event))
                    let sign: Int64 = (swapped ? -1 : 1) * (reversed ? -1 : 1)
                    XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventDeltaAxis1), Int64(x) * 4 * sign)
                    XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventDeltaAxis2), 0)
                }
            }
        }
    }

    func testThumbWheelLinesOverrideMainWheelSettingIndependently() throws {
        // 0 inherits the main-wheel setting; 1-20 overrides it for redirected packets.
        for override in [0, 6] {
            let controller = EventTapController(
                configProvider: {
                    AppConfig(horizontalLeftAction: "scroll up", horizontalRightAction: "scroll down",
                              scrollLines: 4, horizontalScrollLines: override)
                },
                enabledProvider: { true }
            )
            for x: Int32 in [1, -1] {
                let event = try wheel(x: x)
                XCTAssertNotNil(controller.handle(type: .scrollWheel, event: event))
                XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventDeltaAxis1), Int64(x) * Int64(override > 0 ? override : 4))
                XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventDeltaAxis2), 0)
            }
        }
    }

    func testThumbWheelLinesOverrideAppliesToCustomScrollBindings() throws {
        let controller = EventTapController(
            configProvider: {
                AppConfig(horizontalLeftAction: "scroll up", horizontalRightAction: "cmd+]",
                          horizontalScrollLines: 6)
            },
            enabledProvider: { true }
        )
        let event = try wheel(x: 1)
        XCTAssertNotNil(controller.handle(type: .scrollWheel, event: event))
        XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventDeltaAxis1), 6)
        XCTAssertEqual(event.getIntegerValueField(.scrollWheelEventDeltaAxis2), 0)
    }

    func testFractionalAndContinuousDistancesRetainTheirUnits() throws {
        let fractional = try wheel(x: 0)
        fractional.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2, value: 0.25)
        let controller = EventTapController(
            configProvider: { AppConfig(horizontalLeftAction: "scroll up") }, enabledProvider: { true }
        )
        XCTAssertNotNil(controller.handle(type: .scrollWheel, event: fractional))
        XCTAssertEqual(fractional.getDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1), 0.25, accuracy: 0.0001)
        XCTAssertEqual(fractional.getDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2), 0)

        // Exercise the transform directly: trackpad classification is tested separately.
        let pixels = try XCTUnwrap(CGEvent(scrollWheelEvent2Source: nil, units: .pixel,
                                           wheelCount: 3, wheel1: 2, wheel2: -3, wheel3: 1))
        pixels.flags = .maskShift
        let z = pixels.getIntegerValueField(.scrollWheelEventPointDeltaAxis3)
        let expectedY = pixels.getIntegerValueField(.scrollWheelEventPointDeltaAxis1)
            - pixels.getIntegerValueField(.scrollWheelEventPointDeltaAxis2)
        let continuous = pixels.getIntegerValueField(.scrollWheelEventIsContinuous)
        EventTapController.redirectHorizontalScrollToVertical(pixels, multiplier: -1)
        XCTAssertEqual(pixels.getIntegerValueField(.scrollWheelEventPointDeltaAxis1), expectedY)
        XCTAssertEqual(pixels.getIntegerValueField(.scrollWheelEventPointDeltaAxis2), 0)
        XCTAssertEqual(pixels.getIntegerValueField(.scrollWheelEventPointDeltaAxis3), z)
        XCTAssertEqual(pixels.getIntegerValueField(.scrollWheelEventIsContinuous), continuous)
        XCTAssertEqual(pixels.flags, .maskShift)
    }

    func testVerticalModeLeavesUnboundDirectionsAndPausedInputAlone() throws {
        var enabled = true
        let controller = EventTapController(
            configProvider: { AppConfig(horizontalLeftAction: "scroll up") }, enabledProvider: { enabled }
        )
        let right = try wheel(x: -2)
        XCTAssertNotNil(controller.handle(type: .scrollWheel, event: right))
        XCTAssertEqual(right.getIntegerValueField(.scrollWheelEventDeltaAxis1), 0)
        XCTAssertEqual(right.getIntegerValueField(.scrollWheelEventDeltaAxis2), -2)
        enabled = false
        let left = try wheel(x: 3)
        XCTAssertNotNil(controller.handle(type: .scrollWheel, event: left))
        XCTAssertEqual(left.getIntegerValueField(.scrollWheelEventDeltaAxis2), 3)
        enabled = true
        let trackpad = try wheel(x: 3)
        trackpad.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
        XCTAssertNotNil(controller.handle(type: .scrollWheel, event: trackpad))
        XCTAssertEqual(trackpad.getIntegerValueField(.scrollWheelEventDeltaAxis2), 3)
    }

    private func wheel(x: Int32, y: Int32 = 0) throws -> CGEvent {
        try XCTUnwrap(CGEvent(scrollWheelEvent2Source: nil, units: .line, wheelCount: 2, wheel1: y, wheel2: x, wheel3: 0))
    }
}
