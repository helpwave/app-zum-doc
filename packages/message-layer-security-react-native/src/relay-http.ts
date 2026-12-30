import type {
  PostedRelayMessage,
  PulledRelayMessage,
  Welcome,
} from "@app-zum-doc/message-layer-security-core"

export async function postMessage(
  host: string,
  port: number,
  path: string,
  body: unknown,
): Promise<PostedRelayMessage> {
  const response = await fetch(`http://${host}:${port}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  })
  if (!response.ok) {
    throw new Error("the relay did not accept the message")
  }
  const parsed = await response.json() as {
    sequenceNumber?: number
    epoch?: number
    sender?: string
    serverReceivedAt?: number
  }
  return {
    sequenceNumber: parsed.sequenceNumber ?? 0,
    epoch: parsed.epoch ?? 0,
    sender: parsed.sender === undefined ? new Uint8Array() : fromHex(parsed.sender),
    serverReceivedAt: parsed.serverReceivedAt ?? 0,
  }
}

export async function pullWelcomes(host: string, port: number, device: string): Promise<Welcome[]> {
  let response: Response
  try {
    response = await fetch(`http://${host}:${port}/devices/${device}/welcomes`)
  } catch (error: unknown) {
    const detail = error instanceof Error ? error.message : "could not fetch welcomes"
    console.error("relay welcome fetch", detail)
    throw error instanceof Error ? error : new Error(detail)
  }
  if (!response.ok) {
    const error = new Error("the relay did not return welcomes")
    console.error("relay welcome fetch", error.message, response.status)
    throw error
  }
  const body = await response.json() as { items?: Array<{ group: string, epoch: number, welcome: string }> }
  const items = body.items ?? []
  for (const item of items) {
    console.log("relay welcome fetch", item.group, item.epoch, item.welcome.length)
  }
  return items.map((item) => ({
    group: fromHex(item.group),
    epoch: item.epoch,
    welcome: decodeBase64(item.welcome),
  }))
}

export async function deleteWelcome(host: string, port: number, device: string, group: string): Promise<void> {
  const response = await fetch(`http://${host}:${port}/devices/${device}/welcomes/${group}`, {
    method: "DELETE",
  })
  if (!response.ok) {
    throw new Error("the relay did not remove the welcome")
  }
}

export async function pullMessages(host: string, port: number, device: string, after: string): Promise<PulledRelayMessage[]> {
  const response = await fetch(`http://${host}:${port}/devices/${device}/messages?after=${encodeURIComponent(after)}`)
  if (!response.ok) {
    throw new Error("the relay did not return messages")
  }
  const body = await response.json() as {
    items?: Array<{
      id: number
      group: string
      epoch: number
      message: string
      sequenceNumber?: number
      sender?: string
      serverReceivedAt?: number
    }>
  }
  const items = body.items ?? []
  return items.map((item) => ({
    id: String(item.id),
    group: fromHex(item.group),
    epoch: item.epoch,
    message: decodeBase64(item.message),
    sequenceNumber: item.sequenceNumber ?? 0,
    sender: item.sender === undefined ? new Uint8Array() : fromHex(item.sender),
    serverReceivedAt: item.serverReceivedAt ?? 0,
  }))
}

export async function registerUser(
  host: string,
  port: number,
  userPublicKey: Uint8Array,
  devicePublicKey: Uint8Array,
): Promise<{ userId: Uint8Array, deviceId: Uint8Array } | "conflict"> {
  const response = await fetch(`http://${host}:${port}/users`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      userPublicKey: encodeBase64(userPublicKey),
      devicePublicKey: encodeBase64(devicePublicKey),
    }),
  })
  if (response.status === 409) {
    return "conflict"
  }
  if (!response.ok) {
    throw new Error("the relay did not register the user")
  }
  const body = await response.json() as { userId?: string, deviceId?: string }
  if (body.userId === undefined || body.deviceId === undefined) {
    throw new Error("the relay did not register the user")
  }
  return {
    userId: fromHex(body.userId),
    deviceId: fromHex(body.deviceId),
  }
}

export async function deviceKnown(host: string, port: number, deviceId: Uint8Array): Promise<boolean> {
  const response = await fetch(`http://${host}:${port}/devices/${hex(deviceId)}/messages?after=0`)
  return response.ok
}

export async function issueCredential(
  host: string,
  port: number,
  userId: Uint8Array,
  mlsPublicKey: Uint8Array,
  userSignature: Uint8Array,
): Promise<{ leaf: Uint8Array, ca: Uint8Array }> {
  const response = await fetch(`http://${host}:${port}/credentials`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      userId: hex(userId),
      mlsPublicKey: encodeBase64(mlsPublicKey),
      userSignature: encodeBase64(userSignature),
    }),
  })
  if (!response.ok) {
    throw new Error("the relay did not issue a credential")
  }
  const body = await response.json() as { leaf?: string, ca?: string }
  if (body.leaf === undefined || body.ca === undefined) {
    throw new Error("the relay did not issue a credential")
  }
  return {
    leaf: decodeBase64(body.leaf),
    ca: decodeBase64(body.ca),
  }
}

export function hex(value: Uint8Array): string {
  return [...value].map((byte) => byte.toString(16).padStart(2, "0")).join("")
}

export function fromHex(value: string): Uint8Array {
  const out = new Uint8Array(value.length / 2)
  for (let index = 0; index < out.length; index += 1) {
    out[index] = Number.parseInt(value.slice(index * 2, index * 2 + 2), 16)
  }
  return out
}

export function encodeBase64(value: Uint8Array): string {
  let text = ""
  for (const byte of value) {
    text += String.fromCharCode(byte)
  }
  return btoa(text)
}

export function decodeBase64(value: string): Uint8Array {
  const text = atob(value)
  const bytes = new Uint8Array(text.length)
  for (let index = 0; index < text.length; index += 1) {
    bytes[index] = text.charCodeAt(index)
  }
  return bytes
}
