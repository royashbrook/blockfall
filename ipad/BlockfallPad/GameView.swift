import Foundation
import MetalKit
import CBlockcore

/// Touch and game-controller input source for the shared Renderer.
final class GameView: MTKView {
    private let inputLock = NSLock()
    private var touchMove = SIMD2<Float>.zero
    private var controllerMove = SIMD2<Float>.zero
    private var lookDelta = SIMD2<Float>.zero
    private var controllerLook = SIMD2<Float>.zero
    private var jumpHeld = false
    private var descendHeld = false
    private var mineHeld = false
    private var actions: [bf_action] = []
    /// Walking or running, until it is switched again (#371). Not a held button, so nothing that
    /// lets go of those touches it, and a new game starts walking.
    private var running = false
    private var gamePaused = false
    private var interfaceBlocked = false

    var onPause: (() -> Void)?
    var onRunning: ((Bool) -> Void)?
    private(set) var chestOpen = false

    var worldIsPaused: Bool {
        inputLock.performLocked { gamePaused }
    }

    /// #364: a panel to read is open, and a player who is alone may take their time.
    var isReading: Bool {
        inputLock.performLocked { interfaceBlocked || chestOpen }
    }

    func makeFrameInput() -> bf_frame_input {
        inputLock.performLocked {
            guard !gamePaused && !interfaceBlocked && !chestOpen else {
                lookDelta = .zero
                return bf_frame_input()
            }
            var move = controllerMove.lengthSquared > touchMove.lengthSquared
                ? controllerMove : touchMove
            // How far the stick is pushed goes up to the chosen speed, also in its corners.
            if move.lengthSquared > 1 { move /= move.lengthSquared.squareRoot() }
            var input = bf_frame_input()
            input.move_strafe = move.x
            input.move_forward = move.y
            input.look_yaw_delta = lookDelta.x - controllerLook.x * 0.052
            input.look_pitch_delta = lookDelta.y + controllerLook.y * 0.040
            input.jump = jumpHeld ? 1 : 0
            input.fly_ascend = jumpHeld ? 1 : 0
            input.sneak = descendHeld ? 1 : 0
            input.fly_descend = descendHeld ? 1 : 0
            input.sprint = running ? 1 : 0
            lookDelta = .zero
            return input
        }
    }

    /// From the button on the screen or the left stick of a controller.
    func switchSpeed() {
        let now: Bool? = inputLock.performLocked {
            guard !gamePaused else { return nil }
            running.toggle()
            return running
        }
        if let now { onRunning?(now) }
    }

    func drainActions() -> [bf_action] {
        inputLock.performLocked {
            let queued = actions
            actions.removeAll(keepingCapacity: true)
            return queued
        }
    }

    func setTouchMovement(strafe: Float, forward: Float) {
        inputLock.performLocked { touchMove = SIMD2(strafe, forward) }
    }

    func setControllerMovement(strafe: Float, forward: Float) {
        inputLock.performLocked { controllerMove = SIMD2(strafe, forward) }
    }

    func addTouchLook(dx: Float, dy: Float) {
        inputLock.performLocked {
            // The engine's positive yaw turns left and positive pitch looks up.
            lookDelta.x += -dx * 0.0042
            lookDelta.y += -dy * 0.0042
        }
    }

    func setControllerLook(x: Float, y: Float) {
        inputLock.performLocked { controllerLook = SIMD2(x, y) }
    }

    func setJumping(_ held: Bool) {
        inputLock.performLocked { jumpHeld = held }
    }

    func setDescending(_ held: Bool) {
        inputLock.performLocked { descendHeld = held }
    }

    func beginMine(at point: CGPoint? = nil, in viewSize: CGSize? = nil) {
        inputLock.performLocked {
            guard !mineHeld, !gamePaused, !interfaceBlocked, !chestOpen else { return }
            mineHeld = true
            if let point, let viewSize { appendTouchAim(point: point, viewSize: viewSize) }
            appendAction(BF_ACT_MINE_START)
        }
    }

    func endMine(clearTouchAim: Bool = false) {
        inputLock.performLocked {
            guard mineHeld else { return }
            mineHeld = false
            appendAction(BF_ACT_MINE_STOP)
            if clearTouchAim { appendAction(BF_ACT_TOUCH_AIM, 0) }
        }
    }

    func interact() { enqueue(BF_ACT_INTERACT) }
    func interact(at point: CGPoint, in viewSize: CGSize) {
        inputLock.performLocked {
            guard !gamePaused, !interfaceBlocked, !chestOpen else { return }
            appendTouchAim(point: point, viewSize: viewSize)
            appendAction(BF_ACT_INTERACT)
            appendAction(BF_ACT_TOUCH_AIM, 0)
        }
    }
    func selectHotbar(_ slot: Int) { enqueue(BF_ACT_HOTBAR_SELECT, Int32(slot)) }
    func scrollHotbar(_ direction: Int) { enqueue(BF_ACT_HOTBAR_SCROLL, Int32(direction)) }
    func toggleMode() { enqueue(BF_ACT_MODE_TOGGLE) }
    func craft(_ index: Int) { enqueue(BF_ACT_CRAFT, Int32(index)) }
    func equip(_ slot: Int) { enqueue(BF_ACT_EQUIP, Int32(slot)) }
    func requestDonate() { enqueue(BF_ACT_INTERACT, 1) }
    func requestDialogueEnd() { enqueue(BF_ACT_INTERACT, 2) }

    func toggleInventory(open: Bool) {
        enqueue(open ? BF_ACT_INV_OPEN : BF_ACT_INV_CLOSE)
        setInterfaceBlocked(open)
    }

    func setPaused(_ value: Bool) {
        inputLock.performLocked {
            gamePaused = value
            if value { cancelContinuousInput() }
        }
    }

    func setInterfaceBlocked(_ value: Bool) {
        inputLock.performLocked {
            interfaceBlocked = value
            if value { cancelContinuousInput() }
        }
    }

    func clearInput() {
        inputLock.performLocked { cancelContinuousInput() }
    }

    func setChestPanel(open: Bool) {
        inputLock.performLocked {
            chestOpen = open
            if open { cancelContinuousInput() }
        }
    }

    func consumeScreenshotRequest() -> Bool { false }

    private func enqueue(
        _ kind: bf_action_kind,
        _ i: Int32 = 0,
        _ j: Int32 = 0,
        _ k: Int32 = 0
    ) {
        inputLock.performLocked { appendAction(kind, i, j, k) }
    }

    private func appendAction(
        _ kind: bf_action_kind,
        _ i: Int32 = 0,
        _ j: Int32 = 0,
        _ k: Int32 = 0
    ) {
        var action = bf_action()
        action.kind = kind
        action.arg_i = i
        action.arg_j = j
        action.arg_k = k
        actions.append(action)
    }

    private func appendTouchAim(point: CGPoint, viewSize: CGSize) {
        guard viewSize.width > 0, viewSize.height > 0 else { return }
        let ndcX = Float(point.x / viewSize.width * 2 - 1)
        let ndcY = Float(1 - point.y / viewSize.height * 2)
        let tanHalfFov = tan(Float(1.20) * 0.5)
        let aspect = Float(viewSize.width / viewSize.height)
        let rightOffset = ndcX * tanHalfFov * aspect
        let upOffset = ndcY * tanHalfFov
        appendAction(
            BF_ACT_TOUCH_AIM,
            1,
            Int32((rightOffset * 1_000_000).rounded()),
            Int32((upOffset * 1_000_000).rounded())
        )
    }

    private func cancelContinuousInput() {
        touchMove = .zero
        controllerMove = .zero
        controllerLook = .zero
        lookDelta = .zero
        jumpHeld = false
        descendHeld = false
        if mineHeld {
            mineHeld = false
            appendAction(BF_ACT_MINE_STOP)
        }
    }
}

private extension NSLock {
    func performLocked<T>(_ body: () -> T) -> T {
        lock()
        defer { unlock() }
        return body()
    }
}

private extension SIMD2 where Scalar == Float {
    var lengthSquared: Float { x * x + y * y }
}
