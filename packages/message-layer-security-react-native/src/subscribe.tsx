import type { RelayItemMeta, Welcome } from "@app-zum-doc/message-layer-security-core"

export async function openSubscribe(
  _host: string,
  _port: number,
  _deviceId: Uint8Array,
  _onItem: (item: RelayItemMeta) => void,
  _onWelcome: (welcome: Welcome) => void,
): Promise<{ onClose(listener: () => void): void }> {
  throw new Error("relay subscribe is not available")
}
