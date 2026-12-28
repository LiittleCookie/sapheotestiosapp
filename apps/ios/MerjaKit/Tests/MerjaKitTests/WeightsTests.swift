import Foundation
import Testing
@testable import MerjaKit

private func item(_ name: String, tokens: Int? = 500, off: Bool = false, canCut: Bool = true, used: Int? = nil, advice: WeightAdvice? = nil) -> WeightItem {
  WeightItem(advice: advice, amount: tokens.map { WeightAmount(source: .measured, tokens: $0) }, canCut: canCut, name: name, off: off, used: used)
}
private func part(_ kind: WeightKind, _ tokens: Int?, _ items: [WeightItem] = []) -> WeightPart {
  WeightPart(amount: tokens.map { WeightAmount(source: .estimated, tokens: $0) }, items: items, kind: kind)
}
private func weight(_ parts: [WeightPart], state: WeightState = .ready) -> Weight { Weight(accountId: "claude", parts: parts, sessions: 12, state: state, tool: "claude") }

@Suite struct WeightsTests {
  @Test func aCutKeepsAllTheOthers() {
    let known = weight([part(.mcp, 900, [item("figma"), item("notes", off: true)]), part(.skills, 500, [item("figma", off: true)])])
    let cut = known.cuts(.mcp, "figma", off: true)
    #expect((cut.mcp, cut.skills) == (["notes", "figma"], ["figma"]))
    #expect((cut.tool, cut.accountId) == ("claude", "claude"))
    let back = known.cuts(.mcp, "notes", off: false)
    #expect((back.mcp, back.skills) == ([], ["figma"]))
  }

  @Test func whatIsUnknownOrEstimatedSaysSo() {
    #expect(WeightWords.amount(nil) == "inconnu")
    #expect(WeightWords.amount(WeightAmount(source: .measured, tokens: 3900)) == "3,9\u{a0}k")
    #expect(WeightWords.total(WeightAmount(source: .estimated, tokens: 3900)) == "Environ 3,9\u{a0}k tokens avant tout travail")
  }

  @Test func anEmptyPartIsNotShownUnlessItsContentIsCut() {
    let parts = weight([part(.system, 0), part(.tools, nil), part(.other, 90), part(.instructions, 40), part(.skills, 0, [item("a", off: true)]), part(.mcp, nil, [item("b", tokens: nil)])]).shown
    #expect(Set(parts.map(\.kind)) == [.instructions, .skills, .mcp, .other])
    #expect(parts.last?.kind == .other)
  }

  @Test func onlyWhatCanStillBeCutIsAdvised() {
    let known = weight([part(.mcp, 900, [
      item("a", used: 0, advice: .neverUsed), item("b", off: true, used: 0, advice: .neverUsed),
      item("c", canCut: false, used: 0, advice: .neverUsed), item("d", tokens: 4000, used: 0, advice: .neverUsed), item("e"),
    ])])
    #expect(known.unused.map(\.item.name) == ["d", "a"])
    #expect(WeightWords.note(item("a", used: 0), 12, in: .mcp) == "Jamais utilisé en 12\u{a0}sessions")
    #expect(WeightWords.note(item("a", canCut: false, used: 0), 12, in: .mcp) == nil)
    #expect(WeightWords.missing(weight([], state: .needsSession), "Mistral Vibe").hasPrefix("Mistral Vibe ne donne"))
  }

  @Test func theVisitMeasuresCutsAndRestores() async throws {
    var demo = DemoWeight()
    #expect(demo.read(0).state == .missing)
    demo.measured = 0
    #expect(demo.read(0).state == .measuring)
    let before = demo.read(9000)
    demo.cut(before.cuts(.mcp, "figma", off: true), 10_000)
    let after = demo.read(20_000)
    #expect(try #require(after.total).tokens == (try #require(before.total).tokens) - 3400)
    demo.cut(after.cuts(.mcp, "figma", off: false), 30_000)
    #expect(demo.read(40_000).total == before.total)
  }
}
