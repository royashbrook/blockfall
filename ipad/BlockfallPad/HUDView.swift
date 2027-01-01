import QuartzCore
import UIKit
import CBlockcore

/// Safe-area-aware iPad HUD and touch-control layer.
final class HUDView: UIView {
    struct QuestRow {
        let title: String
        let objective: String
        let state: UInt8
        let progress: Float
    }

    struct PeerMarker {
        let onScreen: Bool
        let screenPt: CGPoint
        let edgeDir: CGVector
        let distM: Int
        let color: UIColor
        let label: String
    }

    struct VillagerMarker {
        let key: UInt32
        let screenPt: CGPoint
        let worldPos: SIMD3<Float>
        let dist: Float
    }

    weak var input: GameView? {
        didSet { input?.onRunning = { [weak self] in self?.speedButton.show(running: $0) } }
    }
    var onPause: (() -> Void)?
    var onMap: (() -> Void)?
    var onChestTake: ((Int) -> Void)?
    var onChestClose: (() -> Void)?

    private let lookPad = LookPad()
    private let joystick = VirtualJoystick()
    private let jumpButton = TouchActionButton(
        title: "JUMP",
        tint: UIColor(red: 0.24, green: 0.50, blue: 0.86, alpha: 1)
    )
    private let downButton = TouchActionButton(
        title: "▼",
        tint: UIColor(red: 0.42, green: 0.38, blue: 0.62, alpha: 1)
    )
    private let speedButton = SpeedButton()
    private let statusLabel = HUDView.makeLabel(size: 15, alignment: .left, padded: true)
    private let questLabel = HUDView.makeLabel(size: 15, alignment: .center, padded: true)
    private let targetLabel = HUDView.makeLabel(size: 14, alignment: .center, padded: true)
    private let villageLabel = HUDView.makeLabel(size: 14, alignment: .left, padded: true)
    /// What the engine has to tell, for a few seconds, and togetherNote as long as it is so.
    private let messageLabel = HUDView.makeLabel(size: 15, alignment: .left, padded: true)
    /// #359 how playing together stands, while there is something to wait for.
    var togetherNote = ""
    /// Friends and what to do next, where they are in the world.
    private let markerView = MarkerView()
    private var wakingVillage = false   // #364 there is a village to wake
    private let crosshair = UILabel()
    private let pauseButton = HUDView.makeTopButton(title: "Ⅱ")
    private let inventoryButton = HUDView.makeTopButton(title: "PACK")
    private let modeButton = HUDView.makeTopButton(title: "MODE")
    private let mapButton = HUDView.makeTopButton(title: "MAP")
    private let minimap = IPadMinimapView()
    private let hotbar = UIStackView()
    private var hotbarButtons: [UIButton] = []
    private var hotbarSlots: [bf_hud_slot] = []
    private var touchControlSize = TouchControlSize.saved
    private let hotbarRows = [UIStackView(), UIStackView()]
    private let topButtons = UIStackView()
    /// Map, mode, pack and pause: 284 or 226 wide with the gaps between them.
    private static let topButtonSizes: [(wide: CGFloat, narrow: CGFloat)] = [(64, 44), (70, 56), (72, 58), (54, 44)]
    private var topButtonWidths: [NSLayoutConstraint] = []
    /// Status and town, and in a narrow window the quest under them.
    private let notes = UIStackView()
    private var minimapWanted = true
    private var fitted: (CGRect, TouchControlSize, CGSize)?
    private var smallTexts = false
    /// So narrow that a long message needs the room of the texts under it.
    private var narrowTexts = false
    /// Sizes that follow the window; fitWindow() sets them.
    private lazy var joystickSide = joystick.widthAnchor.constraint(equalToConstant: 160)
    private lazy var jumpWidth = jumpButton.widthAnchor.constraint(equalToConstant: 104)
    private lazy var jumpHeight = jumpButton.heightAnchor.constraint(equalToConstant: 92)
    private lazy var speedWidth = speedButton.widthAnchor.constraint(equalToConstant: 104)
    private lazy var speedHeight = speedButton.heightAnchor.constraint(equalToConstant: 52)
    private lazy var downWidth = downButton.widthAnchor.constraint(equalToConstant: 86)
    private lazy var downHeight = downButton.heightAnchor.constraint(equalToConstant: 76)
    private lazy var hotbarWidth = hotbar.widthAnchor.constraint(equalToConstant: 510)
    private lazy var hotbarHeight = hotbar.heightAnchor.constraint(equalToConstant: 66)
    private lazy var minimapSide = minimap.widthAnchor.constraint(equalToConstant: 150)
    private lazy var notesWidth = notes.widthAnchor.constraint(equalToConstant: 330)
    private lazy var joystickAtBottom = joystick.bottomAnchor.constraint(
        equalTo: safeAreaLayoutGuide.bottomAnchor, constant: -22)
    private lazy var joystickOnHotbar = joystick.bottomAnchor.constraint(equalTo: hotbar.topAnchor, constant: -12)
    private lazy var notesAtTop = notes.topAnchor.constraint(equalTo: safeAreaLayoutGuide.topAnchor, constant: 10)
    private lazy var notesLeading = notes.leadingAnchor.constraint(
        equalTo: safeAreaLayoutGuide.leadingAnchor, constant: 12)
    private lazy var topButtonsTop = topButtons.topAnchor.constraint(
        equalTo: safeAreaLayoutGuide.topAnchor, constant: 10)
    private lazy var notesUnderButtons = notes.topAnchor.constraint(equalTo: topButtons.bottomAnchor, constant: 8)
    private lazy var questInMiddle = [
        questLabel.centerXAnchor.constraint(equalTo: centerXAnchor),
        questLabel.topAnchor.constraint(equalTo: safeAreaLayoutGuide.topAnchor, constant: 10),
        questLabel.widthAnchor.constraint(lessThanOrEqualToConstant: 390),
    ]

    let inventoryPanel = UIView()
    private let inventoryGrid = SlotGrid()
    private lazy var inventoryGridHeight = inventoryGrid.heightAnchor.constraint(equalToConstant: 0)
    private var inventoryButtons: [UIButton] = []
    private var craftButtons: [UIButton] = []
    private let craftTitleLabel = HUDView.makeLabel(size: 14, alignment: .left)
    private var inventoryVisible = false

    let chestPanel = UIView()
    private let chestGrid = SlotGrid()
    private lazy var chestGridHeight = chestGrid.heightAnchor.constraint(equalToConstant: 0)
    private var chestButtons: [UIButton] = []

    private var playerX: Float = 0
    private var playerY: Float = 0
    private var playerZ: Float = 0
    private var playerFacing: Float = 0
    private var timeOfDay: Float = 0.5
    private var lastState = bf_hud_state()

    var isQuestLogOpen: Bool { false }

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isMultipleTouchEnabled = true
        buildControls()
        buildInventoryPanel()
        buildChestPanel()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func update(from state: bf_hud_state) {
        var copy = state
        let hotbar = slots(from: &copy.hotbar, count: Int(BF_HOTBAR_SLOTS))
        let inventory = slots(from: &copy.inventory, count: Int(BF_INVENTORY_SLOTS))
        let craftable = slots(from: &copy.craftable, count: Int(copy.craftable_count))
        let questTitle = cString(from: &copy.quest_title)
        let questObjective = cString(from: &copy.quest_objective)
        let lookName = cString(from: &copy.look_name)
        let message = cString(from: &copy.achievement_toast)
        let biome = cString(from: &copy.biome_name)

        onMain { [weak self] in
            guard let self else { return }
            self.lastState = state
            self.hotbarSlots = hotbar
            self.refreshHotbar(selected: Int(state.selected_slot))
            self.refreshInventory(inventory, craftable: craftable)

            let mode = state.mode == BF_MODE_CREATIVE ? "Creative" : "Survival"
            let heart = Int(max(0, min(20, state.health)).rounded())
            let hunger = Int(max(0, min(20, state.hunger)).rounded())
            let compass = compassName(self.playerFacing)
            let phase = self.timePhase(self.timeOfDay)
            self.statusLabel.text =
                "♥\u{A0}\(heart)/20   ◆\u{A0}\(hunger)/20   \(mode)\n"
                + "\(biome.isEmpty ? "Unknown biome" : biome) · \(phase)   "
                + "\(Int(self.playerX.rounded())), \(Int(self.playerY.rounded())), "
                + "\(Int(self.playerZ.rounded())) \(compass)"
            let news = [message, self.togetherNote].filter { !$0.isEmpty }.joined(separator: "\n")
            Self.say(news, in: self.messageLabel)
            self.villageLabel.alpha = self.narrowTexts && !news.isEmpty ? 0 : 1
            // While a village is to be woken, how to do that matters more than what it is called.
            let hint = self.hint(hotbar.map(\.item), Int(state.selected_slot))
            let quest = !hint.isEmpty ? "\(questObjective)\n\(hint)"
                : self.smallTexts ? questObjective : "\(questTitle)\n\(questObjective)"
            // In the smallest windows there is room for one of them.
            Self.say(questTitle.isEmpty || ((self.smallTexts || self.narrowTexts) && !news.isEmpty) ? "" : quest, in: self.questLabel)
            Self.say(lookName, in: self.targetLabel)
            self.inventoryVisible = state.inventory_open != 0
            self.inventoryPanel.isHidden = !self.inventoryVisible
            self.inventoryButton.configuration?.title = self.inventoryVisible ? "CLOSE" : "PACK"
            self.refreshWorldTouchAvailability()
        }
    }

    func setPlayerInfo(x: Float, y: Float, z: Float, facing: Float) {
        playerX = x
        playerY = y
        playerZ = z
        playerFacing = facing
    }

    func setTimeOfDay(_ time: Float) {
        timeOfDay = time
    }

    func setQuests(_ rows: [QuestRow]) {}
    func setPeers(_ markers: [PeerMarker]) {
        onMain { [weak self] in self?.markerView.markers = markers }
    }
    func setVillagers(_ markers: [VillagerMarker], now: CFTimeInterval) {}
    func flashScreenshot() {}

    func setChestOpen(pos: bf_ivec3, view: bf_chest_view) {
        var copy = view
        let slots = slots(from: &copy.slots, count: Int(BF_CHEST_SLOTS))
        onMain { [weak self] in
            guard let self else { return }
            self.chestPanel.isHidden = false
            self.refreshWorldTouchAvailability()
            for (index, button) in self.chestButtons.enumerated() {
                self.configure(button, slot: slots[index], prefix: "\(index + 1)")
            }
        }
    }

    func setChestClosed() {
        onMain { [weak self] in
            self?.chestPanel.isHidden = true
            self?.refreshWorldTouchAvailability()
        }
    }

    func setVillage(_ village: bf_village_view?) {
        wakingVillage = village?.present == 2
        guard var village, village.present == 1 else {
            onMain { [weak self] in self.map { Self.say("", in: $0.villageLabel) } }
            return
        }
        let wanted = cString(from: &village.want)
        let text: String
        let name = ["Village", "Village with a wall", "Town", "City"][min(3, Int(village.tier))]
        let help = ["wood": "Bring the woodcutter logs", "stone": "Bring the stone mason stone", "iron": "Bring the blacksmith iron",
                    "garrison": "Bring the blacksmith 32 iron"][wanted] ?? "Your castle!"
        if village.ward_active != 0 {
            text = "\(name) · \(help)"
        } else {
            text = "\(name) · \(village.lights) of 8 torches"
        }
        onMain { [weak self] in self.map { Self.say(text, in: $0.villageLabel) } }
    }

    /// Which button it takes (#364).
    private func hint(_ hotbar: [UInt16], _ selected: Int) -> String {
        guard wakingVillage, !inventoryVisible else { return "" }
        switch TorchStep(hotbar: hotbar, selected: selected) {
        case .place: return "Tap the ground to put down a torch"
        case .hold: return "Tap your torches at the bottom"
        case .make: return "Open PACK and make more torches"
        }
    }

    func resetTouchControls() {
        joystick.reset()
        lookPad.reset()
        input?.setJumping(false)
        input?.setDescending(false)
        input?.endMine()
    }

    func toggleInventoryFromExternalControl() {
        inventoryTapped()
    }

    func setTouchControlSize(_ size: TouchControlSize) {
        touchControlSize = size
        size.save()
        UIView.animate(withDuration: 0.2) {
            self.fitWindow()
            self.layoutIfNeeded()
        }
    }

    override func layoutSubviews() {
        fitWindow()
        super.layoutSubviews()
        // Where there is no room for both, the quest makes way for the stick.
        let quest = questLabel.convert(questLabel.bounds, to: self)
        questLabel.alpha = quest.insetBy(dx: 0, dy: -2).intersects(joystick.frame) ? 0 : 1
    }

    /// Fit everything to the window. It can be any size from a third of an 11 inch iPad to a
    /// whole 13 inch, and it can change during play.
    private func fitWindow() {
        let safe = safeAreaLayoutGuide.layoutFrame, taken = windowButtons
        guard safe.width > 0, fitted.map({ $0 != (safe, touchControlSize, taken) }) ?? true else { return }
        fitted = (safe, touchControlSize, taken)
        let width = safe.width, height = safe.height

        // Below: the hotbar, in two rows when nine slots in one would be too small to tap.
        let bar = min(510, width - 24)
        let twoRows = bar < 9 * 44 + 8 * 5
        // The stick, the down button and the jump button share a row, so they shrink together.
        let scale = min(touchControlSize.scale, (width - 60) / 350, max(0.55, (height - 260) / 240))
        for (index, button) in hotbarButtons.enumerated() {
            let row = hotbarRows[twoRows && index >= 5 ? 1 : 0]
            if button.superview !== row { row.addArrangedSubview(button) }
        }
        if !twoRows { hotbarButtons.forEach { hotbarRows[0].addArrangedSubview($0) } }
        hotbarRows[1].isHidden = !twoRows
        hotbarWidth.constant = bar
        hotbarHeight.constant = twoRows ? 101 : max(48, 66 * scale)
        joystickSide.constant = 160 * scale
        jumpWidth.constant = 104 * scale
        jumpHeight.constant = 92 * scale
        speedWidth.constant = max(88, 104 * scale)
        speedHeight.constant = max(44, 52 * scale)
        downWidth.constant = 86 * scale
        downHeight.constant = 76 * scale
        // The stick goes above the hotbar when it does not fit beside it.
        let beside = (width - bar) / 2 >= 24 + 160 * scale + 12
        joystickOnHotbar.isActive = false
        joystickAtBottom.isActive = false
        (beside ? joystickAtBottom : joystickOnHotbar).isActive = true

        // Above: one line when it all fits, or else the texts under the buttons.
        let wide = width >= 1100
        let map: CGFloat = width >= 560 && height >= 560 ? 150 : 100
        let mapFits = width >= 340 && height >= 420
        minimapSide.constant = map
        minimap.isHidden = !minimapWanted || !mapFits
        // Beside the window's own buttons, a little narrower if it has to be, or else under them.
        let row = width - taken.width - 10 - 8, narrow = row < 284 && row >= 226
        for (constraint, sizes) in zip(topButtonWidths, Self.topButtonSizes) {
            constraint.constant = narrow ? sizes.narrow : sizes.wide
        }
        topButtonsTop.constant = row >= 226 ? 10 : max(10, taken.height + 4)
        // In one line the quest is in the middle, 390 wide, and the texts end before it.
        notesLeading.constant = 12 + (wide ? taken.width : 0)
        notesWidth.constant = min(330, wide ? width / 2 - 195 - 8 - notesLeading.constant
                                            : width - 24 - (mapFits ? map + 10 : 0))
        notesAtTop.isActive = false
        notesUnderButtons.isActive = false
        (wide ? notesAtTop : notesUnderButtons).isActive = true
        // In the smallest windows the texts shrink a little, and the name of the quest and of
        // what you look at make way for the controls.
        let small = height < 560 && !wide
        smallTexts = small
        narrowTexts = !wide && width < 500
        notes.spacing = small ? 3 : 6
        notesUnderButtons.constant = small ? 4 : 8
        for (label, room) in [(statusLabel, notesWidth.constant), (villageLabel, notesWidth.constant),
                              (messageLabel, notesWidth.constant),
                              (questLabel, wide ? 390 : notesWidth.constant)] {
            label.font = .boldSystemFont(ofSize: small ? 12 : label === villageLabel ? 14 : 15)
            label.preferredMaxLayoutWidth = room - 20
        }
        let stickTop = safe.maxY - 12 - hotbarHeight.constant - 12 - joystickSide.constant
        targetLabel.alpha = width < 560 && !beside && bounds.midY + 64 > stickTop ? 0 : 1
        if wide {
            if questLabel.superview !== self { insertSubview(questLabel, aboveSubview: notes) }
            NSLayoutConstraint.activate(questInMiddle)
        } else {
            NSLayoutConstraint.deactivate(questInMiddle)
            notes.addArrangedSubview(questLabel)
        }

        // The panels: as big as they like, or as the window allows, and then they scroll.
        let inside = min(680, width - 16) - 36
        inventoryGridHeight.constant = inventoryGrid.height(forWidth: inside)
        chestGridHeight.constant = chestGrid.height(forWidth: inside)
    }

    private static func say(_ text: String, in label: UILabel) {
        label.text = text
        label.isHidden = text.isEmpty
    }

    func setMapRenderer(_ renderer: Renderer) {
        minimap.renderer = renderer
        minimap.start()
        setMinimapVisible(UserDefaults.standard.object(forKey: "minimap") as? Bool ?? true)
    }

    func setMinimapVisible(_ visible: Bool) {
        UserDefaults.standard.set(visible, forKey: "minimap")
        minimapWanted = visible
        fitted = nil
        setNeedsLayout()
    }

    private func buildControls() {
        lookPad.translatesAutoresizingMaskIntoConstraints = false
        lookPad.onLook = { [weak self] dx, dy in self?.input?.addTouchLook(dx: dx, dy: dy) }
        lookPad.onTap = { [weak self, weak lookPad] point in
            guard let lookPad else { return }
            self?.input?.interact(at: point, in: lookPad.bounds.size)
        }
        lookPad.onHoldChanged = { [weak self, weak lookPad] held, point in
            guard let lookPad else { return }
            if held {
                self?.input?.beginMine(at: point, in: lookPad.bounds.size)
            } else {
                self?.input?.endMine(clearTouchAim: true)
            }
        }
        addSubview(lookPad)

        minimap.translatesAutoresizingMaskIntoConstraints = false
        minimap.isUserInteractionEnabled = false
        insertSubview(minimap, aboveSubview: lookPad)

        markerView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(markerView)
        for label in [statusLabel, questLabel, targetLabel, villageLabel, messageLabel] {
            label.numberOfLines = 0
            label.backgroundColor = UIColor(white: 0.04, alpha: 0.56)
            label.layer.cornerRadius = 10
            label.clipsToBounds = true
            label.translatesAutoresizingMaskIntoConstraints = false
            label.isHidden = true
        }

        statusLabel.isHidden = false
        addSubview(targetLabel)
        notes.axis = .vertical
        notes.alignment = .leading
        notes.spacing = 6
        notes.isUserInteractionEnabled = false
        notes.translatesAutoresizingMaskIntoConstraints = false
        messageLabel.textColor = .systemYellow
        notes.addArrangedSubview(statusLabel)
        notes.addArrangedSubview(messageLabel)
        notes.addArrangedSubview(villageLabel)
        addSubview(notes)

        crosshair.text = "+"
        crosshair.textAlignment = .center
        crosshair.textColor = .white
        crosshair.font = .boldSystemFont(ofSize: 28)
        crosshair.layer.shadowColor = UIColor.black.cgColor
        crosshair.layer.shadowOpacity = 0.9
        crosshair.layer.shadowRadius = 2
        crosshair.translatesAutoresizingMaskIntoConstraints = false
        addSubview(crosshair)

        joystick.translatesAutoresizingMaskIntoConstraints = false
        joystick.onChange = { [weak self] strafe, forward in
            self?.input?.setTouchMovement(strafe: strafe, forward: forward)
        }
        addSubview(joystick)

        jumpButton.translatesAutoresizingMaskIntoConstraints = false
        jumpButton.onHoldChanged = { [weak self] held in self?.input?.setJumping(held) }
        addSubview(jumpButton)

        speedButton.translatesAutoresizingMaskIntoConstraints = false
        speedButton.addTarget(self, action: #selector(speedTapped), for: .touchUpInside)
        addSubview(speedButton)

        downButton.translatesAutoresizingMaskIntoConstraints = false
        downButton.onHoldChanged = { [weak self] held in self?.input?.setDescending(held) }
        addSubview(downButton)

        pauseButton.addTarget(self, action: #selector(pauseTapped), for: .touchUpInside)
        inventoryButton.addTarget(self, action: #selector(inventoryTapped), for: .touchUpInside)
        modeButton.addTarget(self, action: #selector(modeTapped), for: .touchUpInside)
        mapButton.addTarget(self, action: #selector(mapTapped), for: .touchUpInside)
        topButtons.spacing = 8
        topButtons.translatesAutoresizingMaskIntoConstraints = false
        [mapButton, modeButton, inventoryButton, pauseButton].forEach(topButtons.addArrangedSubview)
        topButtonWidths = topButtons.arrangedSubviews.map { $0.widthAnchor.constraint(equalToConstant: 64) }
        NSLayoutConstraint.activate(topButtonWidths)
        addSubview(topButtons)

        hotbar.axis = .vertical
        hotbar.spacing = 5
        hotbar.distribution = .fillEqually
        for row in hotbarRows {
            row.spacing = 5
            row.distribution = .fillEqually
            hotbar.addArrangedSubview(row)
        }
        hotbar.translatesAutoresizingMaskIntoConstraints = false
        addSubview(hotbar)
        for index in 0..<Int(BF_HOTBAR_SLOTS) {
            let button = UIButton(type: .system)
            button.tag = index
            var config = UIButton.Configuration.filled()
            config.contentInsets = NSDirectionalEdgeInsets(top: 2, leading: 1, bottom: 2, trailing: 1)
            config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
                var outgoing = incoming
                outgoing.font = .boldSystemFont(ofSize: 9)
                return outgoing
            }
            button.configuration = config
            button.titleLabel?.numberOfLines = 2
            button.titleLabel?.textAlignment = .center
            button.titleLabel?.lineBreakMode = .byClipping
            button.layer.cornerRadius = 9
            button.layer.borderWidth = 2
            button.addTarget(self, action: #selector(hotbarTapped(_:)), for: .touchUpInside)
            hotbarButtons.append(button)
        }

        let safe = safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            lookPad.leadingAnchor.constraint(equalTo: leadingAnchor),
            lookPad.trailingAnchor.constraint(equalTo: trailingAnchor),
            lookPad.topAnchor.constraint(equalTo: topAnchor),
            lookPad.bottomAnchor.constraint(equalTo: bottomAnchor),

            notesLeading,
            notesWidth,
            statusLabel.widthAnchor.constraint(equalTo: notes.widthAnchor),
            statusLabel.heightAnchor.constraint(greaterThanOrEqualToConstant: 54),
            villageLabel.widthAnchor.constraint(lessThanOrEqualTo: notes.widthAnchor),
            messageLabel.widthAnchor.constraint(lessThanOrEqualTo: notes.widthAnchor),

            topButtons.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -10),
            topButtonsTop,
            topButtons.heightAnchor.constraint(equalToConstant: 44),

            minimap.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -14),
            minimap.topAnchor.constraint(equalTo: topButtons.bottomAnchor, constant: 12),
            minimapSide,
            minimap.heightAnchor.constraint(equalTo: minimap.widthAnchor),

            crosshair.centerXAnchor.constraint(equalTo: centerXAnchor),
            crosshair.centerYAnchor.constraint(equalTo: centerYAnchor),
            crosshair.widthAnchor.constraint(equalToConstant: 36),
            crosshair.heightAnchor.constraint(equalToConstant: 36),
            targetLabel.centerXAnchor.constraint(equalTo: centerXAnchor),
            targetLabel.topAnchor.constraint(equalTo: crosshair.bottomAnchor, constant: 10),
            targetLabel.widthAnchor.constraint(lessThanOrEqualToConstant: 260),
            targetLabel.widthAnchor.constraint(lessThanOrEqualTo: safe.widthAnchor, constant: -24),

            joystick.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 24),
            joystickSide,
            joystick.heightAnchor.constraint(equalTo: joystick.widthAnchor),

            jumpButton.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -26),
            jumpButton.bottomAnchor.constraint(equalTo: hotbar.topAnchor, constant: -16),
            jumpWidth,
            jumpHeight,
            speedButton.trailingAnchor.constraint(equalTo: jumpButton.trailingAnchor),
            speedButton.bottomAnchor.constraint(equalTo: jumpButton.topAnchor, constant: -8),
            speedWidth,
            speedHeight,
            downButton.trailingAnchor.constraint(equalTo: jumpButton.leadingAnchor, constant: -10),
            downButton.centerYAnchor.constraint(equalTo: jumpButton.centerYAnchor),
            downWidth,
            downHeight,

            markerView.leadingAnchor.constraint(equalTo: leadingAnchor),
            markerView.trailingAnchor.constraint(equalTo: trailingAnchor),
            markerView.topAnchor.constraint(equalTo: topAnchor),
            markerView.bottomAnchor.constraint(equalTo: bottomAnchor),

            hotbar.centerXAnchor.constraint(equalTo: centerXAnchor),
            hotbar.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -12),
            hotbarWidth,
            hotbarHeight,
        ])
    }

    private func buildInventoryPanel() {
        stylePanel(inventoryPanel)
        inventoryPanel.isHidden = true
        inventoryPanel.translatesAutoresizingMaskIntoConstraints = false
        addSubview(inventoryPanel)

        let title = HUDView.makeLabel(size: 22, alignment: .center)
        title.text = "Backpack"
        title.translatesAutoresizingMaskIntoConstraints = false
        inventoryPanel.addSubview(title)
        let close = HUDView.makeTopButton(title: "DONE")
        close.translatesAutoresizingMaskIntoConstraints = false
        close.addTarget(self, action: #selector(inventoryTapped), for: .touchUpInside)
        inventoryPanel.addSubview(close)

        inventoryGrid.translatesAutoresizingMaskIntoConstraints = false
        inventoryPanel.addSubview(inventoryGrid)
        for index in 0..<Int(BF_INVENTORY_SLOTS) {
            let button = inventorySlotButton(tag: index)
            button.addTarget(self, action: #selector(inventorySlotTapped(_:)), for: .touchUpInside)
            inventoryButtons.append(button)
        }
        inventoryGrid.slots = inventoryButtons

        craftTitleLabel.text = "Craft now"
        craftTitleLabel.translatesAutoresizingMaskIntoConstraints = false
        inventoryPanel.addSubview(craftTitleLabel)
        let craftScroll = UIScrollView()
        craftScroll.alwaysBounceHorizontal = true
        craftScroll.showsHorizontalScrollIndicator = true
        craftScroll.translatesAutoresizingMaskIntoConstraints = false
        inventoryPanel.addSubview(craftScroll)
        let craftRow = UIStackView()
        craftRow.axis = .horizontal
        craftRow.spacing = 6
        craftRow.distribution = .fill
        craftRow.translatesAutoresizingMaskIntoConstraints = false
        craftScroll.addSubview(craftRow)
        for index in 0..<24 {
            let button = inventorySlotButton(tag: index)
            button.addTarget(self, action: #selector(craftTapped(_:)), for: .touchUpInside)
            button.widthAnchor.constraint(equalToConstant: 98).isActive = true
            craftRow.addArrangedSubview(button)
            craftButtons.append(button)
        }

        NSLayoutConstraint.activate([
            inventoryPanel.centerXAnchor.constraint(equalTo: centerXAnchor),
            inventoryPanel.centerYAnchor.constraint(equalTo: safeAreaLayoutGuide.centerYAnchor),
            title.topAnchor.constraint(equalTo: inventoryPanel.topAnchor, constant: 14),
            title.centerXAnchor.constraint(equalTo: inventoryPanel.centerXAnchor),
            close.trailingAnchor.constraint(equalTo: inventoryPanel.trailingAnchor, constant: -14),
            close.centerYAnchor.constraint(equalTo: title.centerYAnchor),
            close.widthAnchor.constraint(equalToConstant: 76),
            close.heightAnchor.constraint(equalToConstant: 44),
            inventoryGrid.leadingAnchor.constraint(equalTo: inventoryPanel.leadingAnchor, constant: 18),
            inventoryGrid.trailingAnchor.constraint(equalTo: inventoryPanel.trailingAnchor, constant: -18),
            inventoryGrid.topAnchor.constraint(equalTo: title.bottomAnchor, constant: 12),
            craftTitleLabel.leadingAnchor.constraint(equalTo: inventoryGrid.leadingAnchor),
            craftTitleLabel.trailingAnchor.constraint(equalTo: inventoryGrid.trailingAnchor),
            craftTitleLabel.topAnchor.constraint(equalTo: inventoryGrid.bottomAnchor, constant: 9),
            craftScroll.leadingAnchor.constraint(equalTo: inventoryGrid.leadingAnchor),
            craftScroll.trailingAnchor.constraint(equalTo: inventoryGrid.trailingAnchor),
            craftScroll.topAnchor.constraint(equalTo: craftTitleLabel.bottomAnchor, constant: 4),
            craftScroll.heightAnchor.constraint(equalToConstant: 68),
            craftScroll.bottomAnchor.constraint(equalTo: inventoryPanel.bottomAnchor, constant: -16),
            craftRow.leadingAnchor.constraint(equalTo: craftScroll.contentLayoutGuide.leadingAnchor),
            craftRow.trailingAnchor.constraint(equalTo: craftScroll.contentLayoutGuide.trailingAnchor),
            craftRow.topAnchor.constraint(equalTo: craftScroll.contentLayoutGuide.topAnchor),
            craftRow.bottomAnchor.constraint(equalTo: craftScroll.contentLayoutGuide.bottomAnchor),
            craftRow.heightAnchor.constraint(equalTo: craftScroll.frameLayoutGuide.heightAnchor),
        ])
        fitPanel(inventoryPanel, gridHeight: inventoryGridHeight)
    }

    private func buildChestPanel() {
        stylePanel(chestPanel)
        chestPanel.isHidden = true
        chestPanel.translatesAutoresizingMaskIntoConstraints = false
        addSubview(chestPanel)
        let title = HUDView.makeLabel(size: 22, alignment: .center)
        title.text = "Loot Barrel"
        title.translatesAutoresizingMaskIntoConstraints = false
        chestPanel.addSubview(title)
        chestGrid.translatesAutoresizingMaskIntoConstraints = false
        chestPanel.addSubview(chestGrid)
        for index in 0..<Int(BF_CHEST_SLOTS) {
            let button = inventorySlotButton(tag: index)
            button.addTarget(self, action: #selector(chestSlotTapped(_:)), for: .touchUpInside)
            chestButtons.append(button)
        }
        chestGrid.slots = chestButtons
        let close = HUDView.makeTopButton(title: "DONE")
        close.translatesAutoresizingMaskIntoConstraints = false
        close.addTarget(self, action: #selector(chestCloseTapped), for: .touchUpInside)
        chestPanel.addSubview(close)

        NSLayoutConstraint.activate([
            chestPanel.centerXAnchor.constraint(equalTo: centerXAnchor),
            chestPanel.centerYAnchor.constraint(equalTo: safeAreaLayoutGuide.centerYAnchor),
            title.topAnchor.constraint(equalTo: chestPanel.topAnchor, constant: 16),
            title.centerXAnchor.constraint(equalTo: chestPanel.centerXAnchor),
            chestGrid.leadingAnchor.constraint(equalTo: chestPanel.leadingAnchor, constant: 18),
            chestGrid.trailingAnchor.constraint(equalTo: chestPanel.trailingAnchor, constant: -18),
            chestGrid.topAnchor.constraint(equalTo: title.bottomAnchor, constant: 14),
            close.centerXAnchor.constraint(equalTo: chestPanel.centerXAnchor),
            close.topAnchor.constraint(equalTo: chestGrid.bottomAnchor, constant: 10),
            close.widthAnchor.constraint(equalToConstant: 100),
            close.heightAnchor.constraint(equalToConstant: 44),
            close.bottomAnchor.constraint(equalTo: chestPanel.bottomAnchor, constant: -16),
        ])
        fitPanel(chestPanel, gridHeight: chestGridHeight)
    }

    /// As wide as 680 points and as high as its slots ask for, but never past the window.
    private func fitPanel(_ panel: UIView, gridHeight: NSLayoutConstraint) {
        let width = panel.widthAnchor.constraint(equalToConstant: 680)
        width.priority = .defaultHigh
        gridHeight.priority = .init(700)   // the slots scroll before a text is squashed
        let safe = safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            width, gridHeight,
            panel.widthAnchor.constraint(lessThanOrEqualTo: safe.widthAnchor, constant: -16),
            panel.heightAnchor.constraint(lessThanOrEqualTo: safe.heightAnchor, constant: -16),
        ])
    }

    private func refreshHotbar(selected: Int) {
        for (index, button) in hotbarButtons.enumerated() {
            let slot = index < hotbarSlots.count ? hotbarSlots[index] : bf_hud_slot()
            configure(button, slot: slot, prefix: "\(index + 1)")
            button.layer.borderColor = (
                index == selected ? UIColor.systemYellow : UIColor.white.withAlphaComponent(0.5)
            ).cgColor
            button.layer.borderWidth = index == selected ? 4 : 2
        }
    }

    private func refreshInventory(_ inventory: [bf_hud_slot], craftable: [bf_hud_slot]) {
        for (index, button) in inventoryButtons.enumerated() {
            configure(button, slot: inventory[index], prefix: "\(index + 1)")
        }
        for (index, button) in craftButtons.enumerated() {
            if index < craftable.count {
                button.isHidden = false
                configure(button, slot: craftable[index], prefix: "CRAFT")
                button.isEnabled = true
                button.accessibilityLabel = "Craft \(itemName(craftable[index].item))"
            } else {
                button.isHidden = true
                button.isEnabled = false
            }
        }
        craftTitleLabel.text = craftable.isEmpty
            ? "Nothing craftable yet — gather wood and stone"
            : "Craft now — swipe sideways to see all \(craftable.count)"
    }

    private func configure(_ button: UIButton, slot: bf_hud_slot, prefix: String) {
        var config = button.configuration ?? .filled()
        if slot.item == 0 {
            config.title = "\(prefix)\n—"
            config.baseBackgroundColor = UIColor(white: 0.16, alpha: 0.88)
        } else {
            let shortName = itemName(slot.item).split(separator: " ").first.map(String.init) ?? "Item"
            let count = slot.count > 1 ? "×\(slot.count)" : ""
            config.title = "\(prefix)\n\(shortName) \(count)"
            config.baseBackgroundColor = itemChipColor(slot.item).withAlphaComponent(0.84)
        }
        button.configuration = config
    }

    private func inventorySlotButton(tag: Int) -> UIButton {
        let button = UIButton(type: .system)
        button.tag = tag
        var config = UIButton.Configuration.filled()
        config.baseForegroundColor = .white
        config.baseBackgroundColor = UIColor(white: 0.16, alpha: 0.9)
        config.contentInsets = NSDirectionalEdgeInsets(top: 2, leading: 2, bottom: 2, trailing: 2)
        config.cornerStyle = .medium
        config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
            var outgoing = incoming
            outgoing.font = .boldSystemFont(ofSize: 10)
            return outgoing
        }
        button.configuration = config
        button.titleLabel?.numberOfLines = 2
        button.titleLabel?.textAlignment = .center
        return button
    }

    private func stylePanel(_ panel: UIView) {
        panel.backgroundColor = UIColor(red: 0.08, green: 0.09, blue: 0.13, alpha: 0.96)
        panel.layer.cornerRadius = 22
        panel.layer.borderWidth = 3
        panel.layer.borderColor = UIColor(red: 0.96, green: 0.72, blue: 0.28, alpha: 1).cgColor
        panel.layer.shadowColor = UIColor.black.cgColor
        panel.layer.shadowOpacity = 0.65
        panel.layer.shadowRadius = 18
    }

    @objc private func pauseTapped() { onPause?() }
    @objc private func mapTapped() { onMap?() }
    @objc private func speedTapped() { input?.switchSpeed() }
    @objc private func modeTapped() { input?.toggleMode() }
    @objc private func hotbarTapped(_ sender: UIButton) { input?.selectHotbar(sender.tag) }

    @objc private func inventoryTapped() {
        let open = !inventoryVisible
        inventoryVisible = open
        inventoryPanel.isHidden = !open
        inventoryButton.configuration?.title = open ? "CLOSE" : "PACK"
        input?.toggleInventory(open: open)
        refreshWorldTouchAvailability()
    }

    @objc private func inventorySlotTapped(_ sender: UIButton) {
        if sender.tag < 9 {
            input?.selectHotbar(sender.tag)
        } else if sender.tag < inventoryButtons.count {
            var copy = lastState
            let inventory = slots(from: &copy.inventory, count: Int(BF_INVENTORY_SLOTS))
            let item = inventory[sender.tag].item
            if (104...109).contains(item) { input?.equip(sender.tag) }
        }
    }

    @objc private func craftTapped(_ sender: UIButton) { input?.craft(sender.tag) }
    @objc private func chestSlotTapped(_ sender: UIButton) { onChestTake?(sender.tag) }
    @objc private func chestCloseTapped() { onChestClose?() }

    private func refreshWorldTouchAvailability() {
        lookPad.isUserInteractionEnabled = !inventoryVisible && chestPanel.isHidden
    }

    private func timePhase(_ time: Float) -> String {
        switch time {
        case 0.23..<0.30: return "Dawn"
        case 0.30..<0.70: return "Day"
        case 0.70..<0.77: return "Dusk"
        default: return "Night"
        }
    }

    private func slots<T>(from tuple: inout T, count: Int) -> [bf_hud_slot] {
        withUnsafeBytes(of: &tuple) { raw in
            Array(raw.bindMemory(to: bf_hud_slot.self).prefix(count))
        }
    }

    private func cString<T>(from tuple: inout T) -> String {
        withUnsafeBytes(of: &tuple) { raw in
            String(cString: raw.bindMemory(to: CChar.self).baseAddress!)
        }
    }

    private func onMain(_ work: @escaping () -> Void) {
        if Thread.isMainThread { work() } else { DispatchQueue.main.async(execute: work) }
    }

    private static func makeLabel(
        size: CGFloat,
        alignment: NSTextAlignment,
        padded: Bool = false
    ) -> UILabel {
        let label = InsetLabel()
        if padded { label.textInsets = UIEdgeInsets(top: 7, left: 10, bottom: 7, right: 10) }
        label.font = .boldSystemFont(ofSize: size)
        label.textColor = .white
        label.textAlignment = alignment
        label.numberOfLines = 0
        label.lineBreakMode = .byTruncatingTail
        return label
    }

    private static func makeTopButton(title: String) -> UIButton {
        let button = UIButton(type: .system)
        var config = UIButton.Configuration.filled()
        config.title = title
        config.baseBackgroundColor = UIColor(white: 0.08, alpha: 0.82)
        config.contentInsets = NSDirectionalEdgeInsets(top: 4, leading: 4, bottom: 4, trailing: 4)
        config.titleLineBreakMode = .byClipping
        config.baseForegroundColor = .white
        config.cornerStyle = .capsule
        config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
            var outgoing = incoming
            outgoing.font = .boldSystemFont(ofSize: 14)
            return outgoing
        }
        button.configuration = config
        button.layer.borderWidth = 2
        button.layer.borderColor = UIColor.white.withAlphaComponent(0.55).cgColor
        return button
    }
}

/// A gold pin where something is, or an arrow at the edge that points to it.
private final class MarkerView: UIView {
    var markers: [HUDView.PeerMarker] = [] {
        didSet { if !markers.isEmpty || !oldValue.isEmpty { setNeedsDisplay() } }
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isOpaque = false
        isUserInteractionEnabled = false
        contentMode = .redraw
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func draw(_ rect: CGRect) {
        // The renderer counts from the bottom, like the Mac. Clear of the controls all around.
        let room = bounds.inset(by: UIEdgeInsets(top: 190, left: 70, bottom: 230, right: 70))
        guard room.width > 40, room.height > 40 else { return }
        for marker in markers {
            let shape = UIBezierPath(), at: CGPoint
            if marker.onScreen {
                at = CGPoint(x: min(max(marker.screenPt.x, 24), bounds.width - 24),
                             y: min(max(bounds.height - marker.screenPt.y - 30, 40), bounds.height - 24))
                shape.move(to: CGPoint(x: at.x, y: at.y - 12))
                shape.addLine(to: CGPoint(x: at.x + 11, y: at.y))
                shape.addLine(to: CGPoint(x: at.x, y: at.y + 16))
                shape.addLine(to: CGPoint(x: at.x - 11, y: at.y))
            } else {
                let d = CGVector(dx: marker.edgeDir.dx, dy: -marker.edgeDir.dy)
                let far = min(room.width / 2 / max(abs(d.dx), 0.001), room.height / 2 / max(abs(d.dy), 0.001))
                at = CGPoint(x: room.midX + d.dx * far, y: room.midY + d.dy * far)
                shape.move(to: CGPoint(x: at.x + d.dx * 24, y: at.y + d.dy * 24))
                shape.addLine(to: CGPoint(x: at.x - d.dx * 10 - d.dy * 16, y: at.y - d.dy * 10 + d.dx * 16))
                shape.addLine(to: CGPoint(x: at.x - d.dx * 10 + d.dy * 16, y: at.y - d.dy * 10 - d.dx * 16))
            }
            shape.close()
            marker.color.setFill()
            shape.fill()
            UIColor.black.withAlphaComponent(0.85).setStroke()
            shape.lineWidth = 2.5
            shape.stroke()
            let text = NSAttributedString(string: "\(marker.label)  \(marker.distM)m", attributes: [
                .font: UIFont.boldSystemFont(ofSize: 15), .foregroundColor: UIColor.white,
                .strokeColor: UIColor.black, .strokeWidth: -3])
            let size = text.size()
            text.draw(at: CGPoint(x: min(max(at.x - size.width / 2, 6), bounds.width - size.width - 6), y: at.y - 34 - size.height / 2))
        }
    }
}

extension UIView {
    /// The top left corner inside the safe area that iPadOS 26 and later use for a window's own
    /// buttons (close, minimise, arrange). Nothing to read or tap may be in there.
    var windowButtons: CGSize {
        #if DEBUG
        if let standIn = PadChecks.windowButtons { return standIn }
        #endif
        guard #available(iOS 26, *) else { return .zero }
        // How far content has to move in to be beside them, and down to be under them.
        let beside = edgeInsets(for: .safeArea(cornerAdaptation: .horizontal)).left - safeAreaInsets.left
        let under = edgeInsets(for: .safeArea(cornerAdaptation: .vertical)).top - safeAreaInsets.top
        return beside > 0 && under > 0 ? CGSize(width: beside, height: under) : .zero
    }
}

/// Item slots in as many columns as fit at a size a finger can hit. Scrolls when there is
/// no room for every row.
private final class SlotGrid: UIScrollView {
    var slots: [UIButton] = [] {
        didSet { slots.forEach(addSubview) }
    }
    private let gap: CGFloat = 5, slotHeight: CGFloat = 58, narrowest: CGFloat = 50

    /// Nine across like the hotbar, or six or four, which still fill whole rows of the backpack.
    private func columns(_ width: CGFloat) -> Int {
        [9, 6].first { CGFloat($0) * (narrowest + gap) - gap <= width } ?? 4
    }

    func height(forWidth width: CGFloat) -> CGFloat {
        let across = columns(width)
        return CGFloat((slots.count + across - 1) / across) * (slotHeight + gap) - gap
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let across = columns(bounds.width)
        let side = (bounds.width - CGFloat(across - 1) * gap) / CGFloat(across)
        for (index, slot) in slots.enumerated() {
            slot.frame = CGRect(x: CGFloat(index % across) * (side + gap),
                                y: CGFloat(index / across) * (slotHeight + gap),
                                width: side, height: slotHeight)
        }
        contentSize = CGSize(width: bounds.width, height: height(forWidth: bounds.width))
    }
}

/// UILabel does not include interior margins in its drawing or intrinsic size.
private final class InsetLabel: UILabel {
    var textInsets = UIEdgeInsets.zero {
        didSet { invalidateIntrinsicContentSize() }
    }

    override func drawText(in rect: CGRect) {
        super.drawText(in: rect.inset(by: textInsets))
    }

    override var intrinsicContentSize: CGSize {
        let size = super.intrinsicContentSize
        return CGSize(
            width: size.width + textInsets.left + textInsets.right,
            height: size.height + textInsets.top + textInsets.bottom
        )
    }

    override func sizeThatFits(_ size: CGSize) -> CGSize {
        let inner = CGSize(
            width: max(0, size.width - textInsets.left - textInsets.right),
            height: max(0, size.height - textInsets.top - textInsets.bottom)
        )
        let fitted = super.sizeThatFits(inner)
        return CGSize(
            width: fitted.width + textInsets.left + textInsets.right,
            height: fitted.height + textInsets.top + textInsets.bottom
        )
    }
}

enum MapView {
    struct Marker {
        let x: Int32
        let z: Int32
        let kind: UInt32
        let id: UInt32
        let name: String
    }
}

enum TradeView {
    struct Offer {
        let giveItem: UInt16
        let giveCount: UInt16
        let getItem: UInt16
        let getCount: UInt16
    }
}

/// Lightweight, display-only navigation chart for iPad play.
final class IPadMinimapView: UIView {
    weak var renderer: Renderer?

    private var markers: [MapView.Marker] = []
    private var period = 32768
    private var playerX: Float = 0
    private var playerZ: Float = 0
    private var facing: Float = 0
    private var timer: Timer?
    private var markerTick = 0
    private let worldRadius: Float = 1_400

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isOpaque = false
        contentMode = .redraw
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func start() {
        refreshMarkers()
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 1.0 / 15.0, repeats: true) { [weak self] _ in
            guard let self, !self.isHidden, let renderer = self.renderer else { return }
            self.playerX = renderer.playerWorldX
            self.playerZ = renderer.playerWorldZ
            self.facing = renderer.playerWorldFacing
            self.markerTick += 1
            if self.markerTick >= 30 {
                self.markerTick = 0
                self.refreshMarkers()
            }
            self.setNeedsDisplay()
        }
    }

    deinit { timer?.invalidate() }

    /// Draw this instead of asking the renderer.
    func show(markers: [MapView.Marker], x: Float, z: Float, facing: Float, period: Int) {
        (self.markers, playerX, playerZ, self.facing, self.period) = (markers, x, z, facing, period)
        setNeedsDisplay()
    }

    private func refreshMarkers() {
        guard let snapshot = renderer?.mapQuery() else { return }
        markers = snapshot.markers
        period = snapshot.period
    }

    private func wrapSigned(_ value: Int) -> Int {
        ((value + period / 2) % period + period) % period - period / 2
    }

    override func draw(_ rect: CGRect) {
        guard let context = UIGraphicsGetCurrentContext() else { return }
        let center = CGPoint(x: bounds.midX, y: bounds.midY)
        let radius = min(bounds.width, bounds.height) / 2 - 10
        let disc = UIBezierPath(ovalIn: CGRect(
            x: center.x - radius,
            y: center.y - radius,
            width: radius * 2,
            height: radius * 2
        ))
        UIColor(red: 0.07, green: 0.09, blue: 0.14, alpha: 0.80).setFill()
        disc.fill()

        context.saveGState()
        disc.addClip()
        UIColor.white.withAlphaComponent(0.10).setStroke()
        let middleRing = UIBezierPath(ovalIn: CGRect(
            x: center.x - radius / 2,
            y: center.y - radius / 2,
            width: radius,
            height: radius
        ))
        middleRing.lineWidth = 1
        middleRing.stroke()

        let scale = radius / CGFloat(worldRadius)
        for marker in markers {
            let dx = CGFloat(wrapSigned(Int(marker.x) - Int(playerX.rounded()))) * scale
            let dz = CGFloat(wrapSigned(Int(marker.z) - Int(playerZ.rounded()))) * scale
            let point = CGPoint(x: center.x + dx, y: center.y + dz)
            guard hypot(point.x - center.x, point.y - center.y) < radius - 3 else { continue }
            markerColor(marker.kind).setFill()
            UIColor.black.withAlphaComponent(0.75).setStroke()
            let size: CGFloat = marker.kind == 5 ? 12 : 9
            let dot = UIBezierPath(ovalIn: CGRect(
                x: point.x - size / 2,
                y: point.y - size / 2,
                width: size,
                height: size
            ))
            dot.lineWidth = 1.5
            dot.fill()
            dot.stroke()
        }
        context.restoreGState()

        UIColor(red: 0.75, green: 0.58, blue: 0.28, alpha: 0.95).setStroke()
        disc.lineWidth = 4
        disc.stroke()

        drawText("N", at: CGPoint(x: center.x, y: center.y - radius - 1), color: .systemRed)
        drawText("E", at: CGPoint(x: center.x + radius + 2, y: center.y), color: .white)
        drawText("S", at: CGPoint(x: center.x, y: center.y + radius + 1), color: .white)
        drawText("W", at: CGPoint(x: center.x - radius - 2, y: center.y), color: .white)

        context.saveGState()
        context.translateBy(x: center.x, y: center.y)
        context.rotate(by: mapAngle(facing))
        let arrow = UIBezierPath()
        arrow.move(to: CGPoint(x: 0, y: -11))
        arrow.addLine(to: CGPoint(x: 8, y: 9))
        arrow.addLine(to: CGPoint(x: 0, y: 4))
        arrow.addLine(to: CGPoint(x: -8, y: 9))
        arrow.close()
        UIColor.white.setFill()
        UIColor.black.setStroke()
        arrow.lineWidth = 2
        arrow.fill()
        arrow.stroke()
        context.restoreGState()
    }

    private func markerColor(_ kind: UInt32) -> UIColor {
        switch kind {
        case 0: .systemRed
        case 1: UIColor(red: 0.74, green: 0.55, blue: 0.25, alpha: 1)
        case 3: .systemGray
        case 4: .systemOrange
        case 5: .systemYellow
        default: .systemPurple
        }
    }

    private func drawText(_ text: String, at point: CGPoint, color: UIColor) {
        let attributes: [NSAttributedString.Key: Any] = [
            .font: UIFont.systemFont(ofSize: 13, weight: .black),
            .foregroundColor: color,
            .strokeColor: UIColor.black,
            .strokeWidth: -3,
        ]
        let size = (text as NSString).size(withAttributes: attributes)
        (text as NSString).draw(
            at: CGPoint(x: point.x - size.width / 2, y: point.y - size.height / 2),
            withAttributes: attributes
        )
    }
}

/// Full explored-world map. The renderer supplies one immutable snapshot while
/// the game is paused; zooming and marker selection stay entirely in UIKit.
final class IPadWorldMapView: UIView {
    var snapshot: Renderer.MapSnapshot? {
        didSet {
            viewSpan = max(minSpan, min(viewSpan, snapshot?.period ?? viewSpan))
            rebuildImage()
        }
    }
    var biomes: [UInt8] = [] { didSet { rebuildImage() } }
    var onMarkerTapped: ((MapView.Marker) -> Void)?

    private(set) var viewSpan = UserDefaults.standard.object(forKey: "mapViewSpan") as? Int ?? 4096
    private var mapImage: UIImage?
    private var markerPoints: [(CGPoint, MapView.Marker)] = []
    private let minSpan = 1024

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isOpaque = false
        contentMode = .redraw
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func zoomIn() {
        viewSpan = max(minSpan, viewSpan / 2)
        saveZoomAndRebuild()
    }

    func zoomOut() {
        guard let snapshot else { return }
        viewSpan = min(snapshot.period, viewSpan * 2)
        saveZoomAndRebuild()
    }

    private func saveZoomAndRebuild() {
        UserDefaults.standard.set(viewSpan, forKey: "mapViewSpan")
        rebuildImage()
    }

    private var chartRect: CGRect { bounds.insetBy(dx: 16, dy: 16) }

    private var anchored: Bool {
        guard let snapshot else { return false }
        return viewSpan >= snapshot.period
    }

    private func anchor(for snapshot: Renderer.MapSnapshot) -> (Int, Int) {
        if anchored, let home = snapshot.markers.first(where: { $0.kind == 0 }) {
            return (Int(home.x), Int(home.z))
        }
        return (Int(snapshot.playerX.rounded()), Int(snapshot.playerZ.rounded()))
    }

    private func wrapSigned(_ value: Int, period: Int) -> Int {
        ((value + period / 2) % period + period) % period - period / 2
    }

    private func mapPoint(x: Int32, z: Int32, snapshot: Renderer.MapSnapshot) -> CGPoint {
        let chart = chartRect
        let (anchorX, anchorZ) = anchor(for: snapshot)
        let scale = chart.width / CGFloat(viewSpan)
        let dx = CGFloat(wrapSigned(Int(x) - anchorX, period: snapshot.period))
        let dz = CGFloat(wrapSigned(Int(z) - anchorZ, period: snapshot.period))
        return CGPoint(x: chart.midX + dx * scale, y: chart.midY + dz * scale)   // y grows down, to the south
    }

    private func rebuildImage() {
        guard let snapshot else { mapImage = nil; setNeedsDisplay(); return }
        let total = snapshot.cells
        let count = max(2, min(total, viewSpan / snapshot.cellSize))
        guard total > 0, snapshot.explored.count >= total * total / 8 else {
            mapImage = nil
            setNeedsDisplay()
            return
        }
        let (anchorX, anchorZ) = anchor(for: snapshot)
        let pcx = ((anchorX % snapshot.period) + snapshot.period) % snapshot.period / snapshot.cellSize
        let pcz = ((anchorZ % snapshot.period) + snapshot.period) % snapshot.period / snapshot.cellSize
        var pixels = [UInt8](repeating: 0, count: count * count * 4)
        for row in 0..<count {
            let cz = ((pcz - count / 2 + row) % total + total) % total
            for column in 0..<count {
                let cx = ((pcx - count / 2 + column) % total + total) % total
                let bit = cz * total + cx
                let explored = snapshot.explored[bit >> 3] & (1 << (bit & 7)) != 0
                let checker = (cx ^ cz) & 1 == 0
                let offset = (row * count + column) * 4
                let color = explored ? biomeColor(bit: bit, checker: checker) : (
                    checker ? (UInt8(24), UInt8(27), UInt8(38)) : (UInt8(20), UInt8(23), UInt8(34))
                )
                pixels[offset] = color.0
                pixels[offset + 1] = color.1
                pixels[offset + 2] = color.2
                pixels[offset + 3] = 255
            }
        }
        let data = Data(pixels) as CFData
        let provider = CGDataProvider(data: data)
        let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!
        if let provider, let image = CGImage(
            width: count,
            height: count,
            bitsPerComponent: 8,
            bitsPerPixel: 32,
            bytesPerRow: count * 4,
            space: colorSpace,
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
            provider: provider,
            decode: nil,
            shouldInterpolate: false,
            intent: .defaultIntent
        ) {
            mapImage = UIImage(cgImage: image)
        }
        setNeedsDisplay()
    }

    private func biomeColor(bit: Int, checker: Bool) -> (UInt8, UInt8, UInt8) {
        let base: (UInt8, UInt8, UInt8)
        switch bit < biomes.count ? biomes[bit] : 0 {
        case 1: base = (96, 168, 88)
        case 2: base = (150, 148, 152)
        case 3: base = (232, 204, 130)
        case 4: base = (236, 240, 246)
        case 5: base = (110, 142, 110)
        case 6: base = (238, 222, 170)
        default: base = (150, 196, 110)
        }
        guard !checker else { return base }
        return (
            UInt8(Float(base.0) * 0.93),
            UInt8(Float(base.1) * 0.93),
            UInt8(Float(base.2) * 0.93)
        )
    }

    override func draw(_ rect: CGRect) {
        guard let snapshot else { return }
        let chart = chartRect
        let frame = UIBezierPath(roundedRect: chart.insetBy(dx: -10, dy: -10), cornerRadius: 16)
        UIColor(red: 0.36, green: 0.27, blue: 0.16, alpha: 1).setFill()
        frame.fill()
        UIColor(red: 0.08, green: 0.10, blue: 0.15, alpha: 1).setFill()
        UIRectFill(chart)
        mapImage?.draw(in: chart, blendMode: .normal, alpha: 1)

        markerPoints.removeAll(keepingCapacity: true)
        for marker in snapshot.markers {
            let point = mapPoint(x: marker.x, z: marker.z, snapshot: snapshot)
            guard chart.insetBy(dx: -5, dy: -5).contains(point) else { continue }
            markerPoints.append((point, marker))
            drawMarker(marker, at: point)
        }

        let playerPoint = anchored
            ? mapPoint(x: Int32(snapshot.playerX.rounded()), z: Int32(snapshot.playerZ.rounded()), snapshot: snapshot)
            : CGPoint(x: chart.midX, y: chart.midY)
        drawPlayer(at: playerPoint, facing: snapshot.facing)
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        guard let point = touches.first?.location(in: self) else { return }
        guard let hit = markerPoints.min(by: {
            hypot($0.0.x - point.x, $0.0.y - point.y) < hypot($1.0.x - point.x, $1.0.y - point.y)
        }), hypot(hit.0.x - point.x, hit.0.y - point.y) <= 34 else { return }
        onMarkerTapped?(hit.1)
    }

    private func drawMarker(_ marker: MapView.Marker, at point: CGPoint) {
        let color: UIColor
        let glyph: String
        switch marker.kind {
        case 0: color = .systemRed; glyph = "⌂"
        case 1: color = UIColor(red: 0.72, green: 0.51, blue: 0.23, alpha: 1); glyph = "⌂"
        case 3: color = .systemGray; glyph = "♜"
        case 4: color = .systemOrange; glyph = "⌂"
        case 5: color = .systemYellow; glyph = "⚔"
        default: color = .systemPurple; glyph = "◆"
        }
        color.setFill()
        UIColor.black.withAlphaComponent(0.8).setStroke()
        let icon = UIBezierPath(ovalIn: CGRect(x: point.x - 14, y: point.y - 14, width: 28, height: 28))
        icon.lineWidth = 2
        icon.fill()
        icon.stroke()
        drawLabel(glyph, at: point, size: 15, color: .white)
        drawLabel(marker.name, at: CGPoint(x: point.x, y: point.y + 23), size: 11, color: .white)
    }

    private func drawPlayer(at point: CGPoint, facing: Float) {
        guard let context = UIGraphicsGetCurrentContext() else { return }
        context.saveGState()
        context.translateBy(x: point.x, y: point.y)
        context.rotate(by: mapAngle(facing))
        let arrow = UIBezierPath()
        arrow.move(to: CGPoint(x: 0, y: -15))
        arrow.addLine(to: CGPoint(x: 10, y: 11))
        arrow.addLine(to: CGPoint(x: 0, y: 5))
        arrow.addLine(to: CGPoint(x: -10, y: 11))
        arrow.close()
        UIColor.white.setFill()
        UIColor.black.setStroke()
        arrow.lineWidth = 3
        arrow.fill()
        arrow.stroke()
        context.restoreGState()
    }

    private func drawLabel(_ text: String, at point: CGPoint, size: CGFloat, color: UIColor) {
        let attributes: [NSAttributedString.Key: Any] = [
            .font: UIFont.systemFont(ofSize: size, weight: .black),
            .foregroundColor: color,
            .strokeColor: UIColor.black.withAlphaComponent(0.9),
            .strokeWidth: -3,
        ]
        let dimensions = (text as NSString).size(withAttributes: attributes)
        (text as NSString).draw(
            at: CGPoint(x: point.x - dimensions.width / 2, y: point.y - dimensions.height / 2),
            withAttributes: attributes
        )
    }
}
