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
