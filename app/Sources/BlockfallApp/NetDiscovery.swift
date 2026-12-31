// ============================================================================
// Blockfall — finding each other on the home network (Track H, Swift side)
// Tells others about our game with Bonjour ("_blockfall._udp"), or looks for one
// and gives its IPv4 address to the engine's bf_net_client_connect.
// ============================================================================
import Foundation
#if os(iOS)
import UIKit
#endif

final class NetDiscovery: NSObject, NetServiceBrowserDelegate, NetServiceDelegate {
    static let serviceType = "_blockfall._udp."
    /// This copy of the game, while it runs. A random number, so it says nothing about anyone.
    static let me = UUID().uuidString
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
        s.publish()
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
        b.searchForServices(ofType: NetDiscovery.serviceType, inDomain: "local.")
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
