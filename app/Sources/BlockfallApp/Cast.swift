import CBlockcore
import Foundation
import simd

/// Gives every person and animal that has a modelled figure its part (#362). The others are still
/// built from blocks and balls in EntityRendererSpecies.
final class Cast {
    private let folk: People, animals: Animals
    /// Villagers keep their looks for good, so they are only dressed once.
    private var known: [UInt64: Person] = [:]

    /// What somebody does in a picture without an engine behind them, by their id. Only for headless pictures.
    struct Part { var role: UInt32 = 0, action: UInt32 = 0, progress: Float = 0, walks = false, moment: Float?; var looks: bf_player_appearance? }
    var parts: [UInt32: Part] = [:]
    /// For comparing: draw everyone as before.
    static var asBefore = false

    init(_ figures: Figures) {
        let start = CFAbsoluteTimeGetCurrent()
        folk = People(figures); animals = Animals(figures)
        if ProcessInfo.processInfo.environment["BF_PEOPLE_COUNT"] != nil {
            print(String(format: "CAST built in %.0f ms", (CFAbsoluteTimeGetCurrent() - start) * 1000))
        }
    }

    func play(_ e: bf_entity_draw, at pos: SIMD3<Float>, phase: Float, hash: Float, squash: SIMD3<Float>, in r: EntityRenderer) -> Bool {
        guard !Cast.asBefore, e.kind == 20 || e.kind == 100 || Animals.kinds.contains(e.kind) else { return false }
        let part = parts.isEmpty ? nil : parts[e._pad], clock = part?.moment ?? r.curAmbientPhase
        let action = Int(part?.action ?? r.curEntityAction), role = Int(part?.role ?? r.curEntityRole)
        let still = e.kind == 3 ? action == 18 : action == 3 || action >= 5
        let walk: Float = still ? 0 : part.map { $0.walks ? 1 : 0 } ?? min(1, r.curGaitSpeed / 1.3)
        let d = People.Doing(action: action, role: e.kind == 100 ? 0 : role, progress: part?.progress ?? r.curEntityActionProgress, walk: walk,
                             step: part == nil ? phase : clock * 8.5, clock: clock, hash: hash, awake: max(0, min(1, e.sat)))
        let at = SIMD4(pos.x, pos.z, e.sat, r.curFlashAmt * 0.8), away = simd_length(pos) / max(e.scale, 0.1)
        let world = EntityRenderer.trans(pos) * EntityRenderer.rotY(e.yaw) * EntityRenderer.scaleM(squash * e.scale)
        let pack = Packs.of(r.look)
        if e.kind == 1 { animals.show(d, in: pack, world: world * EntityRenderer.scaleM(SIMD3(repeating: 1.30)), at: at, away: away); return true }
        if Animals.kinds.contains(e.kind) {
            let size: [UInt32: Float] = [0: 0.95, 3: 1.08, 8: 1.05, 10: 1.08, 12: 1.16]
            animals.show(e.kind, d, species: SIMD3(e.color.x, e.color.y, e.color.z), in: pack, world: world * EntityRenderer.scaleM(SIMD3(repeating: size[e.kind] ?? 1)), at: at, away: away); return true
        }
        if e.kind == 100, let looks = part?.looks ?? r.curPlayerAppearance {
            folk.show(d, Person(player: looks), in: pack, id: UInt64(e._pad), world: world, at: at, away: away); return true
        }
        var id = UInt64(e._pad) << 32 | UInt64(role) << 28
        for c in [e.color.x, e.color.y, e.color.z] { id = (id ^ UInt64(c.bitPattern)) &* 1099511628211 }
        if known[id] == nil {
            if known.count > 400 { known.removeAll() }
            known[id] = Person(villager: e, role: role)
        }
        folk.show(d, known[id]!, in: pack, id: id ^ UInt64(Look.id(of: r.look).count) << 60, world: world, at: at, away: away)
        return true
    }
}
