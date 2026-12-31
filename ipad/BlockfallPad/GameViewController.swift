import AVFoundation
import GameController
import MetalKit
import UIKit

final class GameViewController: UIViewController {
    var onExitToWorlds: (() -> Void)?

    private let saveDir: URL
    private let freshWorld: Bool
    private let worldSeed: UInt64
    private(set) var gameView: GameView!
    private(set) var renderer: Renderer?
    private var audio: GameAudio?
    let hud = HUDView()
    private let loadingLabel = UILabel()
    let pauseOverlay = PauseOverlay()
    private var controllerObservers: [NSObjectProtocol] = []
    private var dialoguePresented = false
    private var sceneIsActive = false
    private var loadFailure: String?
    private var lostNote: String?
    private var askingPlayer = false   // the game waits behind a message

    init(saveDir: URL, freshWorld: Bool = false, worldSeed: UInt64 = 0) {
        self.saveDir = saveDir
        self.freshWorld = freshWorld
        self.worldSeed = worldSeed
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override var prefersHomeIndicatorAutoHidden: Bool { true }
    override var preferredScreenEdgesDeferringSystemGestures: UIRectEdge { [.left, .right] }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black

        guard let device = MTLCreateSystemDefaultDevice() else {
            showFatal("This iPad does not support Metal.")
            return
        }

        let metalView = GameView(frame: view.bounds, device: device)
        metalView.translatesAutoresizingMaskIntoConstraints = false
        metalView.colorPixelFormat = .bgra8Unorm
        metalView.preferredFramesPerSecond = 60
        metalView.enableSetNeedsDisplay = false
        metalView.isPaused = false
        // Keep UIKit controls composited above the asynchronously rendered Metal
        // layer. Without the transaction, portions of labels/buttons can be
        // overwritten by a late drawable present on iPad.
        metalView.presentsWithTransaction = true
        view.addSubview(metalView)

        hud.translatesAutoresizingMaskIntoConstraints = false
        hud.isUserInteractionEnabled = true
        hud.backgroundColor = .clear
        hud.input = metalView
        hud.onPause = { [weak self] in self?.setPaused(true) }
        hud.onMap = { [weak self] in self?.showWorldMap() }
        view.addSubview(hud)

        loadingLabel.translatesAutoresizingMaskIntoConstraints = false
        loadingLabel.text = "Growing your world…"
        loadingLabel.textColor = .white
        loadingLabel.font = .boldSystemFont(ofSize: 24)
        loadingLabel.backgroundColor = UIColor(white: 0.05, alpha: 0.78)
        loadingLabel.textAlignment = .center
        loadingLabel.layer.cornerRadius = 18
        loadingLabel.clipsToBounds = true
        view.addSubview(loadingLabel)

        pauseOverlay.translatesAutoresizingMaskIntoConstraints = false
        pauseOverlay.isHidden = true
        pauseOverlay.onResume = { [weak self] in self?.setPaused(false) }
        pauseOverlay.onMode = { [weak self] in
            self?.gameView.toggleMode()
            self?.pauseOverlay.showStatus("Mode toggled.")
        }
        pauseOverlay.onHost = { [weak self] in
            self?.renderer?.startHost()
            self?.pauseOverlay.showStatus("Hosting on this local network.")
        }
        pauseOverlay.onJoin = { [weak self] in
            self?.renderer?.joinLAN()
            self?.pauseOverlay.showStatus("Looking for a nearby Blockfall game…")
        }
        pauseOverlay.onTouchSize = { [weak self] size in
            self?.hud.setTouchControlSize(size)
            self?.pauseOverlay.showStatus("Touch controls: \(size.title)")
        }
        pauseOverlay.onWorlds = { [weak self] in self?.exitToWorlds() }
        pauseOverlay.onGraphics = { [weak self] in self?.showGraphicsSettings() }
        view.addSubview(pauseOverlay)

        NSLayoutConstraint.activate([
            metalView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            metalView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            metalView.topAnchor.constraint(equalTo: view.topAnchor),
            metalView.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            hud.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            hud.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            hud.topAnchor.constraint(equalTo: view.topAnchor),
            hud.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            loadingLabel.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            loadingLabel.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            loadingLabel.widthAnchor.constraint(equalToConstant: 290),
            loadingLabel.heightAnchor.constraint(equalToConstant: 76),
            pauseOverlay.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            pauseOverlay.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            pauseOverlay.topAnchor.constraint(equalTo: view.topAnchor),
            pauseOverlay.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])

        gameView = metalView
        do {
            try Self.prepareSaveDirectory(saveDir)
            let audio = GameAudio()
            let renderer = Renderer(
                view: metalView,
                device: device,
                saveDir: saveDir.path,
                audio: audio,
                fresh: freshWorld,
                seed: worldSeed
            )
            if let why = renderer.loadFailure {
                renderer.shutdown()
                loadingLabel.isHidden = true
                loadFailure = why   // shown in viewDidAppear, then back to the worlds
                return
            }
            lostNote = renderer.lostNote   // shown in viewDidAppear too
            renderer.hud = hud
            hud.setMapRenderer(renderer)
            hud.onChestTake = { [weak renderer] slot in renderer?.enqueueChestTake(slot) }
            hud.onChestClose = { [weak renderer] in renderer?.closeChest() }
            renderer.onDialogue = { [weak self] npcId in
                DispatchQueue.main.async { self?.showDialogue(npcId: npcId) }
            }
            renderer.onReady = { [weak self] in
                UIView.animate(withDuration: 0.25) {
                    self?.loadingLabel.alpha = 0
                }
            }
            metalView.delegate = renderer
            self.audio = audio
            self.renderer = renderer
            installControllerSupport()
            installAudioInterruptionSupport()
        } catch {
            showFatal("Could not create the Blockfall save: \(error.localizedDescription)")
        }
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if let why = loadFailure {
            loadFailure = nil
            tell(Renderer.loadFailureTitle, why) { [weak self] in self?.onExitToWorlds?() }
        } else if let lost = lostNote {
            lostNote = nil
            askingPlayer = true
            gameView.setPaused(true)
            tell(Renderer.lostTitle, lost) { [weak self] in
                self?.askingPlayer = false
                self?.gameView.setPaused(false)
            }
        }
    }

    private func tell(_ title: String, _ text: String, then done: @escaping () -> Void) {
        let alert = UIAlertController(title: title, message: text, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default) { _ in done() })
        present(alert, animated: true)
    }

    deinit {
        for observer in controllerObservers {
            NotificationCenter.default.removeObserver(observer)
        }
        audio?.stop()
        deactivateAudioSession()
        gameView?.delegate = nil
        renderer?.shutdown()
    }

    func handleSceneDidBecomeActive() {
        sceneIsActive = true
        gameView?.isPaused = false
        if let renderer, !renderer.takeWorldBack() {
            presentedViewController?.dismiss(animated: false)
            gameView?.setPaused(true)
            tell(Renderer.loadFailureTitle, Renderer.takenNote) { [weak self] in self?.leave() }
            return
        }
        let modalPause = presentedViewController is IPadWorldMapViewController
        gameView?.setPaused(!pauseOverlay.isHidden || modalPause || askingPlayer)
        activateAudioSession()
    }

    func handleSceneWillResignActive() {
        sceneIsActive = false
        suspendForSystem()
    }

    func handleSceneDidEnterBackground() {
        // Resigning active normally checkpointed already. Save again here so
        // unusual scene transitions still have a durable boundary.
        _ = renderer?.saveWorld()
        // iPadOS may end an app that is suspended while it holds a file lock.
        renderer?.letGoOfWorld()
    }

    func handleSceneDidDisconnect() {
        suspendForSystem()
        gameView?.delegate = nil
        renderer?.shutdown()
        renderer = nil
    }

    override func didReceiveMemoryWarning() {
        super.didReceiveMemoryWarning()
        // Shed future chunk pressure immediately, then preserve the current
        // world in case iPadOS subsequently reclaims the process.
        renderer?.setRenderDistance(8)
        _ = renderer?.saveWorld()
        NSLog("Blockfall: memory warning; render distance reduced to 8 chunks")
    }

    func setPaused(_ paused: Bool) {
        hud.resetTouchControls()
        gameView.setPaused(paused)
        pauseOverlay.showStatus("")
        pauseOverlay.isHidden = !paused
        if paused { view.bringSubviewToFront(pauseOverlay) }
    }

    private func suspendForSystem() {
        hud.resetTouchControls()
        gameView?.setPaused(true)
        _ = renderer?.saveWorld()
        gameView?.isPaused = true
        audio?.stop()
        deactivateAudioSession()
    }

    /// The save on the way out. When it fails the player can try again or leave anyway.
    private func exitToWorlds() {
        hud.resetTouchControls()
        gameView?.setPaused(true)
        if let renderer, !renderer.saveWorld() {
            let alert = UIAlertController(title: Renderer.saveFailureTitle, message: renderer.saveFailureNote, preferredStyle: .alert)
            alert.addAction(UIAlertAction(title: "Try Again", style: .default) { [weak self] _ in self?.exitToWorlds() })
            alert.addAction(UIAlertAction(title: "Leave Anyway", style: .destructive) { [weak self] _ in self?.leave() })
            present(alert, animated: true)
            return
        }
        leave()
    }

    private func leave() {
        gameView?.isPaused = true
        gameView?.delegate = nil
        renderer?.shutdown()
        renderer = nil
        audio?.stop()
        deactivateAudioSession()
        onExitToWorlds?()
    }

    func showGraphicsSettings() {
        guard let renderer, presentedViewController == nil else { return }
        hud.resetTouchControls()
        present(GraphicsSettingsViewController(renderer: renderer, onMinimapChanged: { [weak self] visible in
            self?.hud.setMinimapVisible(visible)
        }, onTimeLooks: { [weak self] in self?.timeLooks() }), animated: true)
    }

    /// Lets the looks take turns, frame by frame, over what is on the screen now, and shows how
    /// long the graphics chip needs for the slowest look. One number to read out (#362).
    func timeLooks(rounds: Int = 150) {
        guard let renderer else { return }
        let mine = renderer.look, looks = Look.choices
        var ms = [[Double]](repeating: [], count: looks.count), frame = 0
        pauseOverlay.isHidden = true
        renderer.look = looks[0].look
        renderer.frameDrawn = { [weak self, weak renderer] cmd, _ in
            let i = frame % looks.count, counts = frame >= 20 * looks.count
            let last = frame == (20 + rounds) * looks.count - 1
            frame += 1
            renderer?.look = last ? mine : looks[frame % looks.count].look
            if last { renderer?.frameDrawn = nil }
            cmd.addCompletedHandler { cmd in
                let took = (cmd.gpuEndTime - cmd.gpuStartTime) * 1000
                DispatchQueue.main.async {
                    if counts { ms[i].append(took) }
                    if last { self?.showLookTimes(looks.map(\.name), ms) }
                }
            }
        }
    }

    private func showLookTimes(_ names: [String], _ ms: [[Double]]) {
        pauseOverlay.isHidden = !gameView.worldIsPaused
        func at(_ v: [Double], _ p: Double) -> Double { v.isEmpty ? 0 : v.sorted()[Int(Double(v.count - 1) * p)] }
        let slowest = ms.map { at($0, 0.95) }.max() ?? 0
        let each = zip(names, ms).map { String(format: "%@ %.1f", $0, at($1, 0.5)) }.joined(separator: "\n")
        let alert = UIAlertController(
            title: String(format: "%.1f", slowest),
            message: "Milliseconds for a frame in the slowest look. Below 14 is smooth.\n\n\(each)", preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        present(alert, animated: true)
    }

    func showWorldMap() {
        guard let renderer, let snapshot = renderer.mapQuery(), presentedViewController == nil else { return }
        hud.resetTouchControls()
        gameView.setPaused(true)
        let map = IPadWorldMapViewController(
            renderer: renderer,
            snapshot: snapshot,
            biomes: renderer.mapBiomes(cells: snapshot.cells) ?? []
        )
        map.onClose = { [weak self] in
            self?.dismiss(animated: true) {
                guard let self, self.sceneIsActive else { return }
                self.gameView.setPaused(false)
            }
        }
        present(map, animated: true)
    }

    private func installAudioInterruptionSupport() {
        let observer = NotificationCenter.default.addObserver(
            forName: AVAudioSession.interruptionNotification,
            object: AVAudioSession.sharedInstance(),
            queue: .main
        ) { [weak self] note in
            guard let self,
                  let raw = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt,
                  let type = AVAudioSession.InterruptionType(rawValue: raw) else { return }
            if type == .began {
                self.audio?.stop()
            } else if self.sceneIsActive {
                self.activateAudioSession()
            }
        }
        controllerObservers.append(observer)
    }

    private func activateAudioSession() {
        #if DEBUG
        if PadChecks.active { return }
        #endif
        guard sceneIsActive else { return }
        let session = AVAudioSession.sharedInstance()
        do {
            try session.setCategory(.ambient, mode: .default, options: [.mixWithOthers])
            try session.setActive(true)
            audio?.start()
        } catch {
            // Audio is optional; a route/session failure must never stop play.
            NSLog("Blockfall: audio session unavailable: %@", "\(error)")
        }
    }

    private func deactivateAudioSession() {
        try? AVAudioSession.sharedInstance().setActive(
            false,
            options: [.notifyOthersOnDeactivation]
        )
    }

    private func installControllerSupport() {
        let center = NotificationCenter.default
        controllerObservers.append(center.addObserver(
            forName: .GCControllerDidConnect,
            object: nil,
            queue: .main
        ) { [weak self] note in
            guard let controller = note.object as? GCController else { return }
            self?.configure(controller)
        })
        controllerObservers.append(center.addObserver(
            forName: .GCControllerDidDisconnect,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            self?.gameView.setControllerMovement(strafe: 0, forward: 0)
            self?.gameView.setControllerLook(x: 0, y: 0)
            self?.gameView.endMine()
        })
        GCController.controllers().forEach(configure)
        GCController.startWirelessControllerDiscovery()
    }

    private func configure(_ controller: GCController) {
        guard let pad = controller.extendedGamepad else { return }
        controller.playerIndex = .index1
        pad.leftThumbstick.valueChangedHandler = { [weak gameView] _, x, y in
            gameView?.setControllerMovement(strafe: x, forward: y)
        }
        pad.rightThumbstick.valueChangedHandler = { [weak gameView] _, x, y in
            gameView?.setControllerLook(x: x, y: y)
        }
        pad.buttonA.valueChangedHandler = { [weak gameView] _, _, pressed in
            gameView?.setJumping(pressed)
        }
        pad.buttonB.valueChangedHandler = { [weak gameView] _, _, pressed in
            gameView?.setDescending(pressed)
        }
        pad.leftTrigger.valueChangedHandler = { [weak gameView] _, _, pressed in
            if pressed { gameView?.beginMine() } else { gameView?.endMine() }
        }
        pad.rightTrigger.valueChangedHandler = { [weak gameView] _, _, pressed in
            if pressed { gameView?.interact() }
        }
        pad.buttonX.valueChangedHandler = { [weak gameView] _, _, pressed in
            if pressed { gameView?.interact() }
        }
        pad.buttonY.valueChangedHandler = { [weak self] _, _, pressed in
            if pressed { self?.hud.toggleInventoryFromExternalControl() }
        }
        pad.dpad.left.valueChangedHandler = { [weak gameView] _, _, pressed in
            if pressed { gameView?.scrollHotbar(-1) }
        }
        pad.dpad.right.valueChangedHandler = { [weak gameView] _, _, pressed in
            if pressed { gameView?.scrollHotbar(1) }
        }
        pad.buttonMenu.valueChangedHandler = { [weak self] _, _, pressed in
            if pressed, let self { self.setPaused(self.pauseOverlay.isHidden) }
        }
    }

    private func showDialogue(npcId: Int) {
        guard !dialoguePresented, presentedViewController == nil else { return }
        dialoguePresented = true
        hud.resetTouchControls()
        gameView.setInterfaceBlocked(true)

        let lookedName = renderer?.lookName ?? ""
        let name = lookedName.isEmpty ? "Villager" : lookedName
        let alert = UIAlertController(
            title: name,
            message: "How can we help this town?",
            preferredStyle: .alert
        )
        alert.addAction(UIAlertAction(title: "Donate what is needed", style: .default) {
            [weak self] _ in
            self?.gameView.requestDonate()
            self?.finishDialogue()
        })
        if let offers = renderer?.tradeOffers(npcId: Int32(npcId)) {
            for (index, offer) in offers.prefix(4).enumerated() {
                let title = "\(offer.giveCount) \(itemName(offer.giveItem)) → "
                    + "\(offer.getCount) \(itemName(offer.getItem))"
                alert.addAction(UIAlertAction(title: title, style: .default) { [weak self] _ in
                    _ = self?.renderer?.tradeExecute(npcId: Int32(npcId), index: UInt32(index))
                    self?.finishDialogue()
                })
            }
        }
        alert.addAction(UIAlertAction(title: "Done", style: .cancel) { [weak self] _ in
            self?.finishDialogue()
        })
        present(alert, animated: true)
    }

    private func finishDialogue() {
        gameView.requestDialogueEnd()
        gameView.setInterfaceBlocked(false)
        dialoguePresented = false
    }

    private static func prepareSaveDirectory(_ save: URL) throws {
        try FileManager.default.createDirectory(at: save, withIntermediateDirectories: true)
        try FileManager.default.setAttributes(
            [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication],
            ofItemAtPath: save.path
        )
    }

    private func showFatal(_ message: String) {
        let label = UILabel(frame: view.bounds.insetBy(dx: 40, dy: 40))
        label.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        label.numberOfLines = 0
        label.textAlignment = .center
        label.textColor = .white
        label.font = .preferredFont(forTextStyle: .title2)
        label.text = message
        view.addSubview(label)
    }
}
