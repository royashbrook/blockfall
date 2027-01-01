import UIKit

/// Side by side when there is room, under each other when there is not.
final class FittingRow: UIStackView {
    private let widthForOneLine: CGFloat

    init(_ views: [UIView], widthForOneLine: CGFloat, spacing: CGFloat) {
        self.widthForOneLine = widthForOneLine
        super.init(frame: .zero)
        views.forEach(addArrangedSubview)
        self.spacing = spacing
        alignment = .center
    }

    required init(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func layoutSubviews() {
        let wanted: NSLayoutConstraint.Axis = bounds.width >= widthForOneLine ? .horizontal : .vertical
        if axis != wanted {
            axis = wanted
            alignment = wanted == .horizontal ? .center : .fill
        }
        super.layoutSubviews()
    }
}

/// The system draws a switch less than 44 points high. This one answers a finger that far around.
final class RoomySwitch: UISwitch {
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        bounds.insetBy(dx: min(0, (bounds.width - 44) / 2), dy: min(0, (bounds.height - 44) / 2)).contains(point)
    }
}

/// A card in the middle of a darkened game. It is as big as it likes or as the window allows,
/// and then it scrolls.
class CardOverlay: UIView {
    let stack = UIStackView()
    private var top = NSLayoutConstraint()

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = UIColor(white: 0.02, alpha: 0.74)

        let card = UIView()
        card.translatesAutoresizingMaskIntoConstraints = false
        card.backgroundColor = UIColor(red: 0.10, green: 0.11, blue: 0.16, alpha: 0.98)
        card.layer.cornerRadius = 24
        card.layer.borderWidth = 3
        card.layer.borderColor = UIColor(red: 0.96, green: 0.72, blue: 0.28, alpha: 1).cgColor
        addSubview(card)

        stack.axis = .vertical
        stack.alignment = .fill
        stack.spacing = 12
        stack.translatesAutoresizingMaskIntoConstraints = false
        let scroll = UIScrollView()
        scroll.translatesAutoresizingMaskIntoConstraints = false
        card.addSubview(scroll)
        scroll.addSubview(stack)
        let wanted = [
            card.widthAnchor.constraint(equalToConstant: 480),
            scroll.heightAnchor.constraint(equalTo: stack.heightAnchor, constant: 52),
        ]
        // Below what the texts insist on (750), or they would be squashed instead of scrolling.
        for constraint in wanted { constraint.priority = .init(700) }
        let safe = safeAreaLayoutGuide
        let middle = card.centerYAnchor.constraint(equalTo: safe.centerYAnchor)
        middle.priority = .init(700)
        top = card.topAnchor.constraint(greaterThanOrEqualTo: safe.topAnchor, constant: 8)

        NSLayoutConstraint.activate(wanted + [
            card.centerXAnchor.constraint(equalTo: safe.centerXAnchor),
            middle,
            top,
            card.bottomAnchor.constraint(lessThanOrEqualTo: safe.bottomAnchor, constant: -8),
            card.widthAnchor.constraint(lessThanOrEqualTo: safe.widthAnchor, constant: -16),
            scroll.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: card.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: card.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: card.bottomAnchor),
            stack.centerXAnchor.constraint(equalTo: scroll.frameLayoutGuide.centerXAnchor),
            stack.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor, constant: -44),
            stack.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor, constant: 26),
            stack.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor, constant: -26),
        ])
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func layoutSubviews() {
        top.constant = max(8, windowButtons.height + 4)
        super.layoutSubviews()
    }

    func makeButton(_ title: String, color: UIColor, size: CGFloat = 17, height: CGFloat = 48) -> UIButton {
        let button = UIButton(type: .system)
        var config = UIButton.Configuration.filled()
        config.title = title
        config.baseBackgroundColor = color
        config.baseForegroundColor = .white
        config.cornerStyle = .large
        config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
            var outgoing = incoming
            outgoing.font = .boldSystemFont(ofSize: size)
            return outgoing
        }
        button.configuration = config
        button.heightAnchor.constraint(equalToConstant: height).isActive = true
        return button
    }
}

/// Play Together (#359): big plain words that say how it stands, and the one or two things to
/// do now. What they are comes from PlayTogether, which the Mac shares.
final class TogetherOverlay: CardOverlay {
    var onClose: (() -> Void)?
    var together: PlayTogether?
    private let words = UILabel()
    private var buttons: [UIButton] = []
    private var shown = ""

    override init(frame: CGRect) {
        super.init(frame: frame)
        let title = UILabel()
        title.text = "Play Together"
        title.textColor = UIColor(red: 1, green: 0.78, blue: 0.30, alpha: 1)
        title.font = .boldSystemFont(ofSize: 30)
        title.textAlignment = .center
        words.textColor = .white
        words.font = .systemFont(ofSize: 20, weight: .medium)
        words.textAlignment = .center
        words.numberOfLines = 0
        stack.addArrangedSubview(title)
        stack.addArrangedSubview(words)
        stack.setCustomSpacing(20, after: words)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func refresh() {
        guard let together else { return }
        let choices = together.choices
        let now = together.words + choices.map(\.title).joined()
        guard now != shown else { return }
        shown = now
        words.text = together.words
        buttons.forEach { $0.removeFromSuperview() }
        buttons = choices.map { choice in
            let button = makeButton(choice.title, color: UIColor(red: 0.10, green: 0.42, blue: 0.23, alpha: 1), size: 22, height: 64)
            button.addAction(UIAction { _ in choice.act() }, for: .touchUpInside)
            return button
        }
        let back = makeButton("Back", color: UIColor(red: 0.32, green: 0.35, blue: 0.43, alpha: 1))
        back.addAction(UIAction { [weak self] _ in self?.onClose?() }, for: .touchUpInside)
        buttons.append(back)
        buttons.forEach(stack.addArrangedSubview)
    }
}

final class PauseOverlay: CardOverlay {
    var onResume: (() -> Void)?
    var onMode: (() -> Void)?
    var onTogether: (() -> Void)?
    var onTerminal: (() -> Void)?
    var onTouchSize: ((TouchControlSize) -> Void)?
    var onWorlds: (() -> Void)?
    var onGraphics: (() -> Void)?

    private let status = UILabel()
    /// "3 numbers changed", with a button that resets them (#368). Only there when it is so.
    private let numbers = UILabel()
    private lazy var numbersButton = makeButton("Reset", color: UIColor(red: 0.32, green: 0.35, blue: 0.43, alpha: 1), size: 15, height: 44)
    private lazy var numbersRow = FittingRow([numbers, numbersButton], widthForOneLine: 300, spacing: 12)
    private var numbersAct: () -> Void = {}
    private let touchSize = UISegmentedControl(items: TouchControlSize.allCases.map(\.title))
    private lazy var worlds = makeButton("Save & Choose World", color: UIColor(red: 0.42, green: 0.45, blue: 0.54, alpha: 1))
    /// A friend's world is not saved here, and home is one step away.
    var visiting = false {
        didSet { worlds.configuration?.title = visiting ? "Go Home" : "Save & Choose World" }
    }

    override init(frame: CGRect) {
        super.init(frame: frame)

        let title = UILabel()
        title.text = "Blockfall is paused"
        title.textColor = .white
        title.font = .boldSystemFont(ofSize: 30)
        title.textAlignment = .center
        title.numberOfLines = 0

        let instructions = UILabel()
        instructions.text =
            "Left thumb: move · Drag the world: look\n"
            + "Tap the world: use · Hold the world: mine or attack"
        instructions.textColor = UIColor.white.withAlphaComponent(0.78)
        instructions.font = .systemFont(ofSize: 16, weight: .semibold)
        instructions.textAlignment = .center
        instructions.numberOfLines = 0

        let touchSizeLabel = UILabel()
        touchSizeLabel.text = "Touch control size"
        touchSizeLabel.textColor = .white
        touchSizeLabel.font = .boldSystemFont(ofSize: 16)
        touchSize.setTitleTextAttributes([.foregroundColor: UIColor.white], for: .normal)
        touchSize.setTitleTextAttributes([.foregroundColor: UIColor.black], for: .selected)
        touchSize.selectedSegmentIndex = TouchControlSize.saved.rawValue
        touchSize.addTarget(self, action: #selector(touchSizeChanged), for: .valueChanged)
        let touchSizeRow = FittingRow([touchSizeLabel, touchSize], widthForOneLine: 400, spacing: 16)
        let touchWidth = touchSize.widthAnchor.constraint(equalToConstant: 230)
        touchWidth.priority = .init(600)
        touchWidth.isActive = true
        touchSize.heightAnchor.constraint(equalToConstant: 44).isActive = true

        status.textColor = UIColor.systemYellow
        status.font = .boldSystemFont(ofSize: 15)
        status.textAlignment = .center
        status.numberOfLines = 0

        let resume = makeButton("Resume", color: UIColor(red: 0.20, green: 0.64, blue: 0.42, alpha: 1), height: 52)
        resume.addTarget(self, action: #selector(resumeTapped), for: .touchUpInside)
        let mode = makeButton("Toggle Creative / Survival", color: UIColor(red: 0.25, green: 0.50, blue: 0.84, alpha: 1))
        mode.addTarget(self, action: #selector(modeTapped), for: .touchUpInside)
        let together = makeButton("Play Together", color: UIColor(red: 0.56, green: 0.36, blue: 0.76, alpha: 1), height: 52)
        together.addTarget(self, action: #selector(togetherTapped), for: .touchUpInside)
        let terminal = makeButton("Terminal", color: UIColor(red: 0.08, green: 0.32, blue: 0.24, alpha: 1))
        terminal.addAction(UIAction { [weak self] _ in self?.onTerminal?() }, for: .touchUpInside)
        numbers.textColor = UIColor.white.withAlphaComponent(0.82)
        numbers.font = .systemFont(ofSize: 15, weight: .medium)
        numbers.numberOfLines = 0
        numbersButton.addAction(UIAction { [weak self] _ in self?.numbersAct() }, for: .touchUpInside)
        // Below the width that the card wants (700), or under the text it would make the card narrow.
        numbersButton.setContentHuggingPriority(.init(600), for: .horizontal)
        numbersRow.isHidden = true
        let graphics = makeButton("Visual Settings", color: UIColor(red: 0.20, green: 0.56, blue: 0.64, alpha: 1))
        graphics.addTarget(self, action: #selector(graphicsTapped), for: .touchUpInside)
        worlds.addTarget(self, action: #selector(worldsTapped), for: .touchUpInside)

        [title, instructions, touchSizeRow, resume, together, terminal, numbersRow, mode, graphics, worlds, status]
            .forEach(stack.addArrangedSubview)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func showNumbers(_ note: (text: String, button: String, act: () -> Void)?) {
        numbersRow.isHidden = note == nil
        guard let note else { return }
        numbers.text = note.text
        numbersButton.configuration?.title = note.button
        numbersAct = note.act
    }

    func showStatus(_ message: String) {
        status.text = message
    }

    @objc private func resumeTapped() { onResume?() }
    @objc private func modeTapped() { onMode?() }
    @objc private func togetherTapped() { onTogether?() }
    @objc private func graphicsTapped() { onGraphics?() }
    @objc private func worldsTapped() { onWorlds?() }
    @objc private func touchSizeChanged() {
        guard let size = TouchControlSize(rawValue: touchSize.selectedSegmentIndex) else { return }
        onTouchSize?(size)
    }
}

/// Live iPad graphics controls backed by the same preferences as the Mac app.
final class GraphicsSettingsViewController: UIViewController {
    private weak var renderer: Renderer?
    private let onMinimapChanged: (Bool) -> Void
    /// Switches that only Classic listens to. The other looks hide them.
    private var classicOnly: [UIView] = []
    private var lookControl: UISegmentedControl?
    private let packButton = UIButton(type: .system), packNote = UILabel()
    private var headerTop = NSLayoutConstraint()

    init(renderer: Renderer, onMinimapChanged: @escaping (Bool) -> Void) {
        self.renderer = renderer
        self.onMinimapChanged = onMinimapChanged
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .fullScreen
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(red: 0.055, green: 0.07, blue: 0.11, alpha: 1)

        let title = UILabel()
        title.text = "Visual Settings"
        title.textColor = .white
        title.font = .systemFont(ofSize: 32, weight: .black)
        title.textAlignment = .center

        let subtitle = UILabel()
        subtitle.text = "Changes apply immediately and stay saved. Turn off heavier effects if the iPad gets warm."
        subtitle.textColor = UIColor.white.withAlphaComponent(0.72)
        subtitle.font = .systemFont(ofSize: 15, weight: .semibold)
        subtitle.textAlignment = .center
        subtitle.numberOfLines = 0

        let done = UIButton(type: .system)
        var doneConfig = UIButton.Configuration.filled()
        doneConfig.title = "Done"
        doneConfig.baseBackgroundColor = .systemGreen
        doneConfig.baseForegroundColor = .white
        doneConfig.cornerStyle = .large
        done.configuration = doneConfig
        done.addTarget(self, action: #selector(doneTapped), for: .touchUpInside)
        done.widthAnchor.constraint(equalToConstant: 110).isActive = true
        done.heightAnchor.constraint(equalToConstant: 46).isActive = true

        let header = UIStackView(arrangedSubviews: [title, subtitle, done])
        header.axis = .vertical
        header.alignment = .center
        header.spacing = 8
        header.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(header)

        let scroll = UIScrollView()
        scroll.translatesAutoresizingMaskIntoConstraints = false
        scroll.alwaysBounceVertical = true
        scroll.showsVerticalScrollIndicator = true
        view.addSubview(scroll)

        let content = UIStackView()
        content.axis = .vertical
        content.spacing = 10
        content.translatesAutoresizingMaskIntoConstraints = false
        scroll.addSubview(content)

        guard let renderer else { return }
        Packs.onListChanged = { [weak self] in self?.showPacks() }
        Packs.refresh()
        let now = Look.id(of: renderer.look), four = Packs.all.filter { !$0.isOwn }
        lookControl = addChoice(to: content, title: "Look", detail: "How the world is painted", options: four.map(\.info.name),
                                chosen: four.firstIndex { $0.id == now } ?? UISegmentedControl.noSegment) { [weak self] in
            self?.choose(four[$0])
        }.control
        // ---- Packs of one's own (#369) ----
        var packs = UIButton.Configuration.gray()
        packs.baseForegroundColor = .white; packs.cornerStyle = .medium
        packButton.configuration = packs
        packButton.showsMenuAsPrimaryAction = true
        packButton.heightAnchor.constraint(equalToConstant: 44).isActive = true
        content.addArrangedSubview(settingsRow([settingsLabel(title: "My packs", detail: "Copy a look and change it"), packButton], widthForOneLine: 600))
        packNote.font = .preferredFont(forTextStyle: .footnote); packNote.textColor = .systemYellow; packNote.numberOfLines = 0
        content.addArrangedSubview(packNote)
        showPacks()
        renderer.onPackChanged = { [weak self] in self?.showPacks() }
        addToggle(to: content, title: "Waving foliage", detail: "Animated leaves and grass", key: "gfxFoliage", initial: renderer.gfxFoliage) {
            renderer.gfxFoliage = $0
        }
        addToggle(to: content, title: "Animated water", detail: "Ripples and flowing surfaces", key: "gfxWater", initial: renderer.gfxWater) {
            renderer.gfxWater = $0
        }
        addToggle(to: content, title: "God rays", detail: "Sunbeams through the world (heavier)", key: "gfxGodRays", initial: renderer.gfxGodRays) {
            renderer.gfxGodRays = $0
        }
        addToggle(to: content, title: "Pollen and motes", detail: "Tiny particles in the air", key: "gfxPollen", initial: renderer.gfxPollen) {
            renderer.gfxPollen = $0
        }
        addToggle(to: content, title: "World shadows", detail: "Terrain and building shadows", key: "gfxShadows", initial: renderer.gfxShadows) {
            renderer.gfxShadows = $0
        }
        classicOnly.append(addToggle(to: content, title: "Soft shadows", detail: "Softer edges (heavier)", key: "gfxSoftShadows", initial: renderer.gfxSoftShadows) {
            renderer.gfxSoftShadows = $0
        })
        addToggle(to: content, title: "Character shadows", detail: "Shadows below people and creatures", key: "gfxCharShadows", initial: renderer.gfxCharShadows) {
            renderer.gfxCharShadows = $0
        }
        addToggle(to: content, title: "Cel shading", detail: "Bold inked edges", key: "gfxCelShade", initial: renderer.gfxCelShade) {
            renderer.gfxCelShade = $0
        }
        addToggle(to: content, title: "Bloom", detail: "Glow around bright objects", key: "gfxBloom", initial: renderer.gfxBloom) {
            renderer.gfxBloom = $0
        }
        addToggle(to: content, title: "Lens flare", detail: "Cartoon flare near the sun", key: "gfxLensFlare", initial: renderer.gfxLensFlare) {
            renderer.gfxLensFlare = $0
        }
        addToggle(to: content, title: "Volumetric clouds", detail: "Full fluffy clouds (heavier)", key: "gfxClouds", initial: renderer.gfxClouds) {
            renderer.gfxClouds = $0
        }
        let minimapVisible = UserDefaults.standard.object(forKey: "minimap") as? Bool ?? true
        addToggle(to: content, title: "Minimap", detail: "Nearby places and your heading", key: "minimap", initial: minimapVisible) { [weak self] visible in
            self?.onMinimapChanged(visible)
        }

        let savedDistance = UserDefaults.standard.object(forKey: "gfxRenderDist") as? Int ?? 16
        addSlider(to: content, title: "Render distance", value: Float(savedDistance), range: 8...32, step: 1, suffix: " chunks") { value in
            let chunks = Int(value.rounded())
            UserDefaults.standard.set(chunks, forKey: "gfxRenderDist")
            renderer.setRenderDistance(chunks)
        }
        addSlider(to: content, title: "God-ray strength", value: renderer.gfxGodRayStr, range: 0...1, step: 0.05, suffix: "") { value in
            renderer.gfxGodRayStr = value
            UserDefaults.standard.set(Double(value), forKey: "gfxGodRayStr")
        }
        addSlider(to: content, title: "Bloom strength", value: renderer.gfxBloomStr, range: 0...1, step: 0.05, suffix: "") { value in
            renderer.gfxBloomStr = value
            UserDefaults.standard.set(Double(value), forKey: "gfxBloomStr")
        }
        addSlider(to: content, title: "Cel outline strength", value: renderer.gfxCelOutlineStr, range: 0...1, step: 0.05, suffix: "") { value in
            renderer.gfxCelOutlineStr = value
            UserDefaults.standard.set(Double(value), forKey: "gfxCelOutlineStr")
        }
        classicOnly.append(addSlider(to: content, title: "Material shine", value: renderer.gfxPBRStr, range: 0...1, step: 0.05, suffix: "") { value in
            renderer.gfxPBRStr = value
            UserDefaults.standard.set(Double(value), forKey: "gfxPBRStr")
        })
        hideWhatDoesNothing()

        let safe = view.safeAreaLayoutGuide
        let width = scroll.widthAnchor.constraint(equalToConstant: 720)
        width.priority = .defaultHigh
        headerTop = header.topAnchor.constraint(equalTo: safe.topAnchor, constant: 12)
        NSLayoutConstraint.activate([
            headerTop,
            header.centerXAnchor.constraint(equalTo: safe.centerXAnchor),
            header.widthAnchor.constraint(equalTo: scroll.widthAnchor),
            scroll.topAnchor.constraint(equalTo: header.bottomAnchor, constant: 12),
            scroll.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -12),
            scroll.centerXAnchor.constraint(equalTo: safe.centerXAnchor),
            width,
            scroll.widthAnchor.constraint(lessThanOrEqualTo: safe.widthAnchor, constant: -24),
            content.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
            content.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor),
            content.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
            content.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
            content.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor),
        ])
    }

    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        headerTop.constant = max(12, view.windowButtons.height + 4)
    }

    private func hideWhatDoesNothing() {
        classicOnly.forEach { $0.isHidden = renderer?.look != nil }
    }

    @discardableResult
    private func addToggle(
        to stack: UIStackView,
        title: String,
        detail: String,
        key: String,
        initial: Bool,
        apply: @escaping (Bool) -> Void
    ) -> UIView {
        let label = settingsLabel(title: title, detail: detail)
        let control = RoomySwitch()
        control.isOn = initial
        control.addAction(UIAction { [weak control] _ in
            guard let toggle = control else { return }
            UserDefaults.standard.set(toggle.isOn, forKey: key)
            apply(toggle.isOn)
        }, for: .valueChanged)
        let row = settingsRow([label, control])
        stack.addArrangedSubview(row)
        return row
    }

    @discardableResult
    private func addChoice(
        to stack: UIStackView,
        title: String,
        detail: String,
        options: [String],
        chosen: Int,
        apply: @escaping (Int) -> Void
    ) -> (label: UIView, control: UISegmentedControl) {
        let control = UISegmentedControl(items: options)
        control.selectedSegmentIndex = chosen
        control.apportionsSegmentWidthsByContent = true
        control.setTitleTextAttributes([.foregroundColor: UIColor.white], for: .normal)
        control.setTitleTextAttributes([.foregroundColor: UIColor.black], for: .selected)
        control.heightAnchor.constraint(equalToConstant: 44).isActive = true
        control.addAction(UIAction { [weak control] _ in
            guard let control else { return }
            apply(control.selectedSegmentIndex)
        }, for: .valueChanged)
        let label = settingsLabel(title: title, detail: detail)
        stack.addArrangedSubview(settingsRow([label, control], widthForOneLine: 600))
        label.isUserInteractionEnabled = true
        return (label, control)
    }

    private func choose(_ pack: Pack) {
        UserDefaults.standard.set(pack.id, forKey: Look.key)
        Packs.gone = nil
        renderer?.look = pack.look
        hideWhatDoesNothing()
        showPacks()
    }

    /// The button with the player's packs, and what is wrong with the one that is on.
    private func showPacks() {
        let now = Look.id(of: renderer?.look), own = Packs.all.filter(\.isOwn)
        lookControl?.selectedSegmentIndex = Packs.all.filter { !$0.isOwn }.firstIndex { $0.id == now } ?? UISegmentedControl.noSegment
        packButton.configuration?.title = own.first { $0.id == now }?.info.name ?? (own.isEmpty ? "Make My Own…" : "Choose…")
        var items: [UIMenuElement] = own.map { pack in UIAction(title: pack.info.name, state: pack.id == now ? .on : .off) { [weak self] _ in self?.choose(pack) } }
        items.append(UIAction(title: "Make My Own…", image: UIImage(systemName: "plus")) { [weak self] _ in self?.askForName() })
        if !own.isEmpty {
            items.append(UIAction(title: "Show My Packs", image: UIImage(systemName: "folder")) { _ in
                if let files = URL(string: "shareddocuments://" + (Packs.ownHome.path.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? "")) { UIApplication.shared.open(files) }
            })
        }
        packButton.menu = UIMenu(children: items)
        let wrong = Packs.told(now)
        packNote.text = wrong.joined(separator: "\n")
        packNote.isHidden = wrong.isEmpty
    }

    /// A copy of the look that is on, under a name of its own. It is on right away, so the first change shows.
    private func askForName() {
        let now = Packs.of(renderer?.look)
        let ask = UIAlertController(title: "Make your own pack", message: "It starts as a copy of \(now.info.name). Give it a name. You find it in the Files app, under On My iPad, Blockfall, Packs.", preferredStyle: .alert)
        ask.addTextField { $0.text = "My \(now.info.name)"; $0.clearButtonMode = .whileEditing }
        ask.addAction(UIAlertAction(title: "Cancel", style: .cancel))
        ask.addAction(UIAlertAction(title: "Make It", style: .default) { [weak self, weak ask] _ in
            do { self?.choose(try Packs.copy(now, named: ask?.textFields?.first?.text ?? "")) } catch {
                let sorry = UIAlertController(title: "The pack could not be made", message: error.localizedDescription, preferredStyle: .alert)
                sorry.addAction(UIAlertAction(title: "OK", style: .default))
                self?.present(sorry, animated: true)
            }
        })
        present(ask, animated: true)
    }

    @discardableResult
    private func addSlider(
        to stack: UIStackView,
        title: String,
        value: Float,
        range: ClosedRange<Float>,
        step: Float,
        suffix: String,
        apply: @escaping (Float) -> Void
    ) -> UIView {
        let valueLabel = UILabel()
        valueLabel.textColor = UIColor.systemYellow
        valueLabel.font = .monospacedDigitSystemFont(ofSize: 16, weight: .bold)
        valueLabel.textAlignment = .right
        valueLabel.widthAnchor.constraint(greaterThanOrEqualToConstant: 105).isActive = true

        let slider = UISlider()
        slider.heightAnchor.constraint(equalToConstant: 44).isActive = true
        slider.minimumValue = range.lowerBound
        slider.maximumValue = range.upperBound
        slider.value = value
        let sliderWidth = slider.widthAnchor.constraint(equalToConstant: 300)
        sliderWidth.priority = .init(600)   // the width of the whole list goes first
        sliderWidth.isActive = true
        let update: (Float) -> Void = { raw in
            let stepped = (raw / step).rounded() * step
            valueLabel.text = step >= 1 ? "\(Int(stepped))\(suffix)" : "\(Int((stepped * 100).rounded()))%"
            apply(stepped)
        }
        update(value)
        slider.addAction(UIAction { [weak slider] _ in
            guard let slider else { return }
            update(slider.value)
        }, for: .valueChanged)

        let label = settingsLabel(title: title, detail: "")
        let row = settingsRow([label, slider, valueLabel], widthForOneLine: 600)
        stack.addArrangedSubview(row)
        return row
    }

    private func settingsLabel(title: String, detail: String) -> UILabel {
        let label = UILabel()
        label.text = detail.isEmpty ? title : "\(title)\n\(detail)"
        label.textColor = .white
        label.font = .systemFont(ofSize: 17, weight: .bold)
        label.numberOfLines = 0
        if !detail.isEmpty {
            let text = NSMutableAttributedString(string: title, attributes: [
                .font: UIFont.systemFont(ofSize: 17, weight: .bold),
                .foregroundColor: UIColor.white,
            ])
            text.append(NSAttributedString(string: "\n\(detail)", attributes: [
                .font: UIFont.systemFont(ofSize: 13, weight: .medium),
                .foregroundColor: UIColor.white.withAlphaComponent(0.62),
            ]))
            label.attributedText = text
        }
        return label
    }

    private func settingsRow(_ views: [UIView], widthForOneLine: CGFloat = 0) -> UIView {
        let row = FittingRow(views, widthForOneLine: widthForOneLine, spacing: 14)
        row.isLayoutMarginsRelativeArrangement = true
        row.layoutMargins = UIEdgeInsets(top: 10, left: 16, bottom: 10, right: 16)
        row.backgroundColor = UIColor(red: 0.10, green: 0.12, blue: 0.18, alpha: 0.98)
        row.layer.cornerRadius = 14
        row.heightAnchor.constraint(greaterThanOrEqualToConstant: 62).isActive = true
        views.first?.setContentHuggingPriority(.defaultLow, for: .horizontal)
        views.first?.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)   // it wraps
        return row
    }

    @objc private func doneTapped() { dismiss(animated: true) }
}

final class IPadWorldMapViewController: UIViewController {
    var onClose: (() -> Void)?

    private weak var renderer: Renderer?
    private let mapView = IPadWorldMapView()
    private let zoomStack = UIStackView()
    /// The zoom buttons go beside the map in a wide window and under it in a tall one.
    private var beside: [NSLayoutConstraint] = []
    private var under: [NSLayoutConstraint] = []
    private var closeLeading = NSLayoutConstraint()

    init(renderer: Renderer, snapshot: Renderer.MapSnapshot, biomes: [UInt8]) {
        self.renderer = renderer
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .fullScreen
        mapView.snapshot = snapshot
        mapView.biomes = biomes
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(red: 0.045, green: 0.055, blue: 0.09, alpha: 1)

        let title = UILabel()
        title.text = "World Map"
        title.textColor = .white
        title.font = .systemFont(ofSize: 32, weight: .black)
        title.textAlignment = .center
        title.adjustsFontSizeToFitWidth = true
        title.minimumScaleFactor = 0.5
        title.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(title)

        let close = mapButton("Done", color: .systemGreen)
        close.addTarget(self, action: #selector(closeTapped), for: .touchUpInside)
        close.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(close)

        mapView.translatesAutoresizingMaskIntoConstraints = false
        mapView.onMarkerTapped = { [weak self] marker in self?.confirmTravel(to: marker) }
        view.addSubview(mapView)

        let zoomIn = mapButton("＋", color: .systemBlue)
        zoomIn.addTarget(self, action: #selector(zoomInTapped), for: .touchUpInside)
        let zoomOut = mapButton("−", color: .systemBlue)
        zoomOut.addTarget(self, action: #selector(zoomOutTapped), for: .touchUpInside)
        zoomStack.addArrangedSubview(zoomIn)
        zoomStack.addArrangedSubview(zoomOut)
        zoomStack.spacing = 14
        zoomStack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(zoomStack)
        [zoomIn, zoomOut].forEach {
            $0.widthAnchor.constraint(equalToConstant: 58).isActive = true
            $0.heightAnchor.constraint(equalToConstant: 58).isActive = true
        }

        let hint = UILabel()
        hint.text = "Tap a place to travel · explored land is colored · dark land is still unknown"
        hint.textColor = UIColor.white.withAlphaComponent(0.72)
        hint.font = .systemFont(ofSize: 14, weight: .semibold)
        hint.textAlignment = .center
        hint.numberOfLines = 0
        hint.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(hint)

        let safe = view.safeAreaLayoutGuide
        // As big as the window allows, in the middle of what the texts leave free.
        let room = UILayoutGuide()
        view.addLayoutGuide(room)
        let size = mapView.widthAnchor.constraint(equalToConstant: 2000)
        size.priority = .init(700)   // the texts keep their height first
        let titleMiddle = title.centerXAnchor.constraint(equalTo: safe.centerXAnchor)
        titleMiddle.priority = .defaultHigh
        closeLeading = close.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 14)
        beside = [
            room.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 88),
            room.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -88),
            room.bottomAnchor.constraint(equalTo: hint.topAnchor, constant: -4),
            zoomStack.leadingAnchor.constraint(equalTo: mapView.trailingAnchor, constant: 14),
            zoomStack.centerYAnchor.constraint(equalTo: mapView.centerYAnchor),
        ]
        under = [
            room.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 8),
            room.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -8),
            room.bottomAnchor.constraint(equalTo: zoomStack.topAnchor, constant: -8),
            zoomStack.centerXAnchor.constraint(equalTo: safe.centerXAnchor),
            zoomStack.bottomAnchor.constraint(equalTo: hint.topAnchor, constant: -8),
        ]
        NSLayoutConstraint.activate([
            title.topAnchor.constraint(equalTo: safe.topAnchor, constant: 12),
            titleMiddle,
            title.leadingAnchor.constraint(greaterThanOrEqualTo: close.trailingAnchor, constant: 10),
            title.trailingAnchor.constraint(lessThanOrEqualTo: safe.trailingAnchor, constant: -10),
            closeLeading,
            close.centerYAnchor.constraint(equalTo: title.centerYAnchor),
            close.widthAnchor.constraint(equalToConstant: 92),
            close.heightAnchor.constraint(equalToConstant: 46),

            room.topAnchor.constraint(equalTo: title.bottomAnchor, constant: 8),
            size,
            mapView.heightAnchor.constraint(equalTo: mapView.widthAnchor),
            mapView.widthAnchor.constraint(lessThanOrEqualTo: room.widthAnchor),
            mapView.heightAnchor.constraint(lessThanOrEqualTo: room.heightAnchor),
            mapView.centerXAnchor.constraint(equalTo: room.centerXAnchor),
            mapView.centerYAnchor.constraint(equalTo: room.centerYAnchor),

            hint.bottomAnchor.constraint(equalTo: safe.bottomAnchor, constant: -8),
            hint.centerXAnchor.constraint(equalTo: safe.centerXAnchor),
            hint.widthAnchor.constraint(lessThanOrEqualTo: safe.widthAnchor, constant: -24),
        ])
    }

    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        closeLeading.constant = 14 + view.windowButtons.width
        let wide = view.bounds.width > view.bounds.height
        zoomStack.axis = wide ? .vertical : .horizontal
        NSLayoutConstraint.deactivate(wide ? under : beside)
        NSLayoutConstraint.activate(wide ? beside : under)
    }

    private func mapButton(_ title: String, color: UIColor) -> UIButton {
        let button = UIButton(type: .system)
        var config = UIButton.Configuration.filled()
        config.title = title
        config.baseForegroundColor = .white
        config.baseBackgroundColor = color
        config.cornerStyle = .capsule
        config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
            var outgoing = incoming
            outgoing.font = .systemFont(ofSize: 18, weight: .black)
            return outgoing
        }
        button.configuration = config
        return button
    }

    private func confirmTravel(to marker: MapView.Marker) {
        let alert = UIAlertController(
            title: marker.name,
            message: "Travel here now?",
            preferredStyle: .alert
        )
        alert.addAction(UIAlertAction(title: "Stay Here", style: .cancel))
        alert.addAction(UIAlertAction(title: "Travel", style: .default) { [weak self] _ in
            guard let self else { return }
            if self.renderer?.mapTeleport(marker.id) == true {
                self.onClose?()
            } else {
                let error = UIAlertController(
                    title: "Could not travel",
                    message: "Try this marker again in a moment.",
                    preferredStyle: .alert
                )
                error.addAction(UIAlertAction(title: "OK", style: .default))
                self.present(error, animated: true)
            }
        })
        present(alert, animated: true)
    }

    @objc private func closeTapped() { onClose?() }
    @objc private func zoomInTapped() { mapView.zoomIn() }
    @objc private func zoomOutTapped() { mapView.zoomOut() }
}
