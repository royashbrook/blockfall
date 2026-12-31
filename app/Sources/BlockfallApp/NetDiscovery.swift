// ============================================================================
// Blockfall — finding each other on the home network (Track H, Swift side)
// Tells others about our game with Bonjour ("_blockfall._udp"), or looks for one
// and gives its IPv4 address to the engine's bf_net_client_connect.
// ============================================================================
import CBlockcore
import QuartzCore
#if os(iOS)
import UIKit
#endif

final class NetDiscovery: NSObject, NetServiceBrowserDelegate, NetServiceDelegate {
    static let serviceType = "_blockfall._udp."
    /// This copy of the game, while it runs. A random number, so it says nothing about anyone.
    static let me = UUID().uuidString
    /// For the checks: tell nobody, and look for nobody.
    static var silent = false
    var isBrowsing: Bool { browser != nil }
    private var service: NetService?
    private var browser: NetServiceBrowser?
    private var resolving: [NetService] = []
    private var only: String?
    /// Which copy of the game was found last.
    private(set) var found: String?
    var onHostFound: ((String, UInt16) -> Void)?
    /// There is a game, but of version 0.1.0, which can't play with this one.
    var onOlderFound: (() -> Void)?
    /// The system does not let us tell others, or look.
    var onRefused: (() -> Void)?

    func publish(port: Int32) {
        #if os(iOS)
        let name = UIDevice.current.name.isEmpty ? "Blockfall iPad" : UIDevice.current.name
        #else
        let name = Host.current().localizedName ?? "Blockfall Host"
        #endif
        service?.stop()
        let s = NetService(domain: "local.", type: NetDiscovery.serviceType, name: name, port: port)
        s.setTXTRecord(NetService.data(fromTXTRecord: ["id": Data(NetDiscovery.me.utf8)]))
        s.delegate = self
        if !NetDiscovery.silent { s.publish() }
        service = s
        NSLog("Blockfall: hosting, published \(NetDiscovery.serviceType) on :\(port)")
    }

    func stopPublishing() {
        service?.stop()
        service = nil
    }

    /// Look for a game until there is one, or stopBrowsing. `only` waits for a copy found before.
    func browse(with b: NetServiceBrowser = NetServiceBrowser(), only: String? = nil) {
        stopBrowsing()
        self.only = only
        b.delegate = self
        if !NetDiscovery.silent { b.searchForServices(ofType: NetDiscovery.serviceType, inDomain: "local.") }
        browser = b
        NSLog("Blockfall: browsing for a host…")
    }

    func stopBrowsing() {
        browser?.stop()
        browser = nil
        resolving.forEach { $0.stop() }
        resolving = []
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didFind service: NetService, moreComing: Bool) {
        service.delegate = self
        resolving.append(service)
        service.resolve(withTimeout: 5)
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didRemove service: NetService, moreComing: Bool) {
        resolving.removeAll { $0 == service }
    }

    /// The wifi was busy, or their Mac just woke up. It is still there, so ask again.
    func netService(_ sender: NetService, didNotResolve errorDict: [String: NSNumber]) {
        NSLog("Blockfall: a game did not say where it is: \(errorDict)")
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self, weak sender] in
            guard let self, let sender, self.resolving.contains(where: { $0 === sender }) else { return }
            sender.resolve(withTimeout: 5)
        }
    }

    func netServiceDidResolveAddress(_ sender: NetService) {
        // Bonjour goes on telling about a game, also when we are in one.
        guard browser != nil,
              let ip = sender.addresses?.lazy.compactMap(NetDiscovery.ipv4(from:)).first else { return }
        let note = sender.txtRecordData().map(NetService.dictionary(fromTXTRecord:)) ?? [:]
        guard let id = note["id"].map({ String(decoding: $0, as: UTF8.self) }) else {
            onOlderFound?()
            return
        }
        guard id != NetDiscovery.me, only == nil || id == only else { return }
        found = id
        stopBrowsing()
        onHostFound?(ip, UInt16(clamping: sender.port))
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didNotSearch errorDict: [String: NSNumber]) {
        NSLog("Blockfall: could not look for a game: \(errorDict)")
        onRefused?()
    }

    func netService(_ sender: NetService, didNotPublish errorDict: [String: NSNumber]) {
        NSLog("Blockfall: could not tell others about our game: \(errorDict)")
        onRefused?()
    }

    private static func ipv4(from data: Data) -> String? {
        return data.withUnsafeBytes { raw -> String? in
            guard raw.count >= MemoryLayout<sockaddr_in>.size else { return nil }
            let addr = raw.loadUnaligned(as: sockaddr_in.self)
            guard addr.sin_family == sa_family_t(AF_INET) else { return nil }
            var ip = addr.sin_addr
            var buf = [CChar](repeating: 0, count: Int(INET_ADDRSTRLEN))
            inet_ntop(AF_INET, &ip, &buf, socklen_t(INET_ADDRSTRLEN))
            return String(cString: buf)
        }
    }
}

/// Letting a friend in, or going to one: what the player can choose and what the screen says,
/// the same in both apps. The engine does the rest.
final class PlayTogether {
    struct Choice { let title: String; let act: () -> Void }

    private let engine: bf_engine
    let discovery = NetDiscovery()
    private var lookingSince: CFTimeInterval?
    private var lostSince: CFTimeInterval?
    /// Why the last try came to nothing, when the engine does not know.
    private var problem: String?
    /// They went to a friend. This stays a friend's world, also when the friend has gone.
    private(set) var visiting = false
    private(set) var port: UInt16 = 0
    private var before = BF_NET_OFF
    private var said = ""
    /// There are other words to say now, or other things to choose.
    var onChange: (() -> Void)?
    var onJoined: (() -> Void)?
    /// They are alone in the friend's world now, and it is not saved any more.
    var onFriendGone: (() -> Void)?
    /// Back into their own world, in one step.
    var onGoHome: (() -> Void)?

    init(engine: bf_engine) {
        self.engine = engine
        discovery.onHostFound = { [weak self] ip, port in self?.found(ip, port) }
        discovery.onOlderFound = { [weak self] in
            guard let self, self.lookingSince != nil else { return }
            self.problem = "Your friend has an older Blockfall. Update it there, then try again."
            self.tick()
        }
        discovery.onRefused = { [weak self] in
            guard let self else { return }
            self.lookingSince = nil
            self.discovery.stopBrowsing()
            #if os(iOS)
            let place = "Settings, Apps, Blockfall"
            #else
            let place = "System Settings, Privacy & Security"
            #endif
            self.problem = "Blockfall can't use your network. Ask a grown-up to allow Local Network in \(place)."
            self.tick()
        }
    }

    var status: bf_net_status {
        var status = bf_net_status()
        bf_net_status_get(engine, &status)
        return status
    }
    private var inAFriendsWorld: Bool { [BF_NET_JOINED, BF_NET_LOST].contains(status.state) }

    // ---- what the player can do ----------------------------------------------

    var choices: [Choice] {
        let status = status
        let goHome = visiting ? [Choice(title: "Go Home", act: { [weak self] in self?.onGoHome?() })] : []
        if inAFriendsWorld { return goHome }
        if lookingSince != nil { return [Choice(title: "Stop Looking", act: stop)] }
        if status.state == BF_NET_ASKING { return [Choice(title: "Stop", act: stop)] }
        if status.state == BF_NET_HOSTING { return [Choice(title: "Stop Letting Friends In", act: stop)] }
        let join = Choice(title: "Join a Friend", act: joinAFriend)
        return visiting ? goHome + [join] : [Choice(title: "Let a Friend Join", act: letAFriendJoin), join]
    }

    func letAFriendJoin() {
        guard !inAFriendsWorld, status.state != BF_NET_HOSTING else { return }
        stop()
        // Another copy of the game on this Mac may have the first one.
        if !visiting, let free = (27355...27364).first(where: { bf_net_host_start(engine, $0) == BF_OK }) {
            port = free
            discovery.publish(port: Int32(port))
        } else {
            problem = visiting ? "This is your friend's world. To let a friend into yours, go home first."
                : "That did not work. Quit Blockfall, open it again, and try once more."
        }
        tick()
    }

    func joinAFriend() {
        guard !inAFriendsWorld, lookingSince == nil, status.others == 0 else { return }
        stop()
        lookingSince = CACurrentMediaTime()
        discovery.browse()
        tick()
    }

    func stop() {
        discovery.stopPublishing()
        discovery.stopBrowsing()
        lookingSince = nil
        problem = nil
        _ = bf_net_stop(engine)
        tick()
    }

    /// The iPad stops telling others about our game while the app is in the background.
    func backFromTheBackground() {
        if status.state == BF_NET_HOSTING { discovery.publish(port: Int32(port)) }
    }

    /// For the checks.
    func pretendItTakesLong() { lookingSince = CACurrentMediaTime() - 60; tick() }

    private func found(_ ip: String, _ port: UInt16) {
        lookingSince = nil
        lostSince = nil
        problem = nil
        _ = ip.withCString { bf_net_client_connect(engine, $0, port) }
        NSLog("Blockfall: joining \(ip):\(port)")
        tick()
    }

    /// Every frame.
    func tick() {
        let status = status
        // Their Mac may have another address since it slept.
        if status.state != BF_NET_LOST {
            if before == BF_NET_LOST { discovery.stopBrowsing() }
            lostSince = nil
        } else if lostSince == nil {
            lostSince = CACurrentMediaTime()
        } else if CACurrentMediaTime() - lostSince! > 5, !discovery.isBrowsing {
            discovery.browse(only: discovery.found)
        }
        if status.state != BF_NET_HOSTING, before == BF_NET_HOSTING { discovery.stopPublishing() }
        if status.others > 0 { problem = nil }   // whatever it was, somebody got in
        let joined = status.state == BF_NET_JOINED && before == BF_NET_ASKING
        let alone = [BF_NET_HOST_LEFT, BF_NET_OTHER_WORLD].contains(status.state) && status.state != before
        before = status.state
        if joined { visiting = true; onJoined?() }
        if alone { onFriendGone?() }
        let now = words + short
        if now != said { said = now; onChange?() }
    }

    // ---- what the screen says ------------------------------------------------

    /// How it stands, for the Play Together screen.
    var words: String {
        if let problem { return problem }
        if let since = lookingSince {
            return CACurrentMediaTime() - since < 8 ? "Looking for a friend's game..."
                : "Still looking. On the other Mac or iPad, choose Play Together, then Let a Friend Join. "
                    + "Both must be on the same wi-fi."
        }
        let status = status
        switch status.state {
        case BF_NET_HOSTING where status.others == 1: return "1 friend is in your world."
        case BF_NET_HOSTING where status.others > 1: return "\(status.others) friends are in your world."
        case BF_NET_HOSTING where status.other_version != 0:
            return "A friend tried to join with a different Blockfall. Update both, then try again."
        case BF_NET_HOSTING:
            return "Waiting for a friend. On the other Mac or iPad, choose Play Together, then Join a Friend."
        case BF_NET_ASKING: return "Found a game! Joining..."
        case BF_NET_JOINED where status.arrived < 1:
            return "You are in your friend's world. It is still arriving: \(Int(status.arrived * 100))%."
        case BF_NET_JOINED:
            return "You are in your friend's world. What you build here is saved in their game. "
                + "Your own world is safe at home."
        case BF_NET_LOST: return "Can't hear your friend. Trying to get back to them..."
        case BF_NET_HOST_LEFT:
            return "Your friend stopped the game. You can look around, but nothing you build here is saved now. "
                + "Your own world is safe at home."
        case BF_NET_NO_ANSWER: return "Could not join. The other game did not answer. Try again."
        case BF_NET_STAYED_HOME:
            return "Could not join, because your own world could not be saved first. Ask a grown-up to help."
        case BF_NET_OTHER_WORLD:
            return "Your friend is in another world now, and nothing you build here is saved. "
                + "Go home, or join them again."
        case BF_NET_OTHER_VERSION: return "Your friend has a different Blockfall. Update both, then try again."
        default:
            return visiting ? "This is your friend's world, and nothing you build here is saved now. Your own world is safe at home."
                : "Play in one world with someone on the same wi-fi."
        }
    }

    /// The same in a few words, to see while playing. Empty when all is well.
    var short: String {
        #if os(iOS)
        let home = "Tap Ⅱ to go home."
        #else
        let home = "Press Esc to go home."
        #endif
        // Alone in a friend's world this stays, so that nobody builds for an hour and loses it.
        let alone = visiting ? "Nothing you build here is saved now. " + home : ""
        if problem != nil { return alone }
        if lookingSince != nil { return "Looking for a friend's game..." }
        let status = status
        switch status.state {
        case BF_NET_HOSTING where status.others == 0: return "Waiting for a friend to join"
        case BF_NET_ASKING: return "Found a game! Joining..."
        case BF_NET_JOINED where status.arrived < 1: return "Their world is arriving: \(Int(status.arrived * 100))%"
        case BF_NET_LOST: return "Trying to get back to your friend..."
        case BF_NET_JOINED, BF_NET_HOSTING: return ""
        default: return alone
        }
    }
}
