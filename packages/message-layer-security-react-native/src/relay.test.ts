import { readFileSync } from "node:fs"
import { join } from "node:path"
import { PollingRelayProvider } from "./polling-relay"

describe("relay", () => {
  it("uses TCP on native and WebSocket on web", () => {
    const nativeSubscribe = readFileSync(join(__dirname, "subscribe.native.tsx"), "utf8")
    const webSubscribe = readFileSync(join(__dirname, "subscribe.web.tsx"), "utf8")

    expect(nativeSubscribe).toMatch(/react-native-tcp-socket/)
    expect(webSubscribe).toMatch(/WebSocket/)
    expect(nativeSubscribe).not.toMatch(/new WebSocket/)
    expect(webSubscribe).not.toMatch(/react-native-tcp-socket/)
  })

  it("polls the relay and delivers pulled messages", async () => {
    const pulls: string[] = []
    const items: number[] = []
    const originalFetch = globalThis.fetch

    globalThis.fetch = (async (input: string | URL) => {
      const url = String(input)
      pulls.push(url)
      if (url.includes("/welcomes")) {
        return new Response(JSON.stringify({ items: [] }), { status: 200 })
      }
      return new Response(JSON.stringify({
        items: [{
          id: 1,
          group: "03".repeat(16),
          epoch: 1,
          message: "YQ==",
          sequenceNumber: 1,
          sender: "01".repeat(16),
          serverReceivedAt: 5,
        }],
      }), { status: 200 })
    }) as typeof fetch

    const identity = {
      userId: Uint8Array.from({ length: 16 }, () => 1),
      deviceId: Uint8Array.from({ length: 16 }, () => 7),
    }
    const relay = new PollingRelayProvider("127.0.0.1", 7405, 1)
    relay.setIdentity(identity)
    await relay.start(Uint8Array.from({ length: 16 }, () => 7), (item) => {
      items.push(item.sequenceNumber)
    }, () => undefined)
    await new Promise((resolve) => setTimeout(resolve, 1200))
    await relay.stop()
    globalThis.fetch = originalFetch

    expect(pulls.some((url) => url.includes("/messages?after="))).toBe(true)
    expect(items).toContain(1)
    expect(pulls.length).toBeGreaterThanOrEqual(4)
  })
})
