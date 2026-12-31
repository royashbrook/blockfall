// What villagers say: content/dialogue/village_npcs.json, for the Mac and the iPad. The engine
// owns the quests; this only picks the words that fit how far they are (#82, #364).
import Foundation

struct DialogueChoice: Codable {
    let label: String
    let target: Int
    enum CodingKeys: String, CodingKey { case label; case target = "goto" }
}
struct DialogueNode: Codable {
    let id: Int
    let text: String
    /// Instead of it while the player is on the quest, and when they come back with all of it.
    let doing: String?
    let ready: String?
    let gives_quest: Int?
    let choices: [DialogueChoice]
}
struct DialogueRoot: Codable { let tier: Int, node: Int }
struct DialogueNPC: Codable {
    let npc_id: Int
    let name: String
    let root: Int?
    let roots: [DialogueRoot]?
    let nodes: [DialogueNode]
}

struct Dialogue {
    private(set) var npcs: [DialogueNPC] = []
    /// bf_side_quest_state: 0 nobody asked yet, 1 on it, 2 has all of it, 3 done.
    var questState: (Int) -> Int = { _ in 0 }
    /// How far the village has grown: 0 to 3, and 4 for a fortress.
    var villageTier: () -> Int = { 0 }

    mutating func load() {
        guard let url = Bundle.main.resourceURL?.appendingPathComponent("content/dialogue/village_npcs.json"),
              let data = try? Data(contentsOf: url),
              let list = try? JSONDecoder().decode([DialogueNPC].self, from: data) else {
            NSLog("Blockfall: dialogue load failed")
            return
        }
        npcs = list
    }

    /// An id nobody knows gets the first one, so a villager always says something.
    func npc(_ id: Int) -> DialogueNPC? { npcs.first { $0.npc_id == id } ?? npcs.first }

    func start(_ npc: DialogueNPC) -> Int {
        let tier = villageTier()
        return npc.roots?.last { $0.tier <= tier }?.node ?? npc.root ?? 0
    }

    func node(_ id: Int, of npc: DialogueNPC) -> DialogueNode? { npc.nodes.first { $0.id == id } }

    func text(_ node: DialogueNode) -> String {
        switch node.gives_quest.map(questState) {
        case 1: return node.doing ?? node.text
        case 2: return node.ready ?? node.text
        default: return node.text
        }
    }

    /// Nobody asks for something that is done.
    func choices(_ node: DialogueNode, of npc: DialogueNPC) -> [DialogueChoice] {
        let open = node.choices.filter { choice in
            guard let quest = self.node(choice.target, of: npc)?.gives_quest else { return true }
            return questState(quest) != 3
        }
        return open.isEmpty ? [DialogueChoice(label: "Bye!", target: -1)] : open
    }
}

/// What the player has to press next while a village is to be woken (#364).
enum TorchStep: Equatable {
    case place, hold(slot: Int), make

    /// From the items of the hotbar and the slot in hand.
    init(hotbar: [UInt16], selected: Int) {
        let torch = { (id: UInt16) in itemName(id) == "Torch" }
        if hotbar.indices.contains(selected), torch(hotbar[selected]) { self = .place }
        else if let slot = hotbar.firstIndex(where: torch) { self = .hold(slot: slot) }
        else { self = .make }
    }
}
