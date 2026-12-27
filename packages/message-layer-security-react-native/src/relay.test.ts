import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { fileURLToPath } from "node:url"
import { PollingRelayProvider } from "./polling-relay.ts"

const root = dirname(fileURLToPath(import.meta.url))
const nativeSubscribe = readFileSync(join(root, "subscribe.native.tsx"), "utf8")
const webSubscribe = readFileSync(join(root, "subscribe.web.tsx"), "utf8")
assert.match(nativeSubscribe, /react-native-tcp-socket/)
assert.match(webSubscribe, /WebSocket/)
assert.doesNotMatch(nativeSubscribe, /new WebSocket/)
assert.doesNotMatch(webSubscribe, /react-native-tcp-socket/)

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

const relay = new PollingRelayProvider("127.0.0.1", 7405, 1)
await relay.start(Uint8Array.from({ length: 16 }, () => 7), (item) => {
  items.push(item.sequenceNumber)
}, () => undefined)
await new Promise((resolve) => setTimeout(resolve, 1200))
await relay.stop()
globalThis.fetch = originalFetch

assert.ok(pulls.some((url) => url.includes("/messages?after=")))
assert.ok(items.includes(1))
assert.ok(pulls.length >= 4)
