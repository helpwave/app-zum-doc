import { mlsCall } from "./mls"

type MlsResponse = {
  snapshot: Uint8Array
  key_package: Uint8Array
  group: Uint8Array
  epoch: number
  message: Uint8Array
  text: string
  error: string
}

type DeviceRecord = {
  device: Uint8Array
  userId: Uint8Array
  credential: Uint8Array
  keyPackage: Uint8Array
  mls?: Uint8Array
}

type GroupRecord = {
  welcome: Uint8Array
  epoch: number
}

export class DeviceSession {
  private device = randomBytes(16)
  private userId = randomBytes(16)
  private credential = new Uint8Array()
  private snapshot = new Uint8Array()
  private packageBytes = new Uint8Array()
  private groups = new Set<string>()

  isJoined(groupId: Uint8Array): boolean {
    const group = bytes(groupId)
    if (group.length !== 16) {
      return false
    }
    if (this.snapshot.length === 0) {
      return this.groups.has(hex(group))
    }
    const joined = this.call({ op: "isJoined", snapshot: this.snapshot, group })
    this.snapshot = bytes(joined.snapshot)
    return joined.text === "1"
  }

  deviceId(): Uint8Array {
    return this.device
  }

  memberId(): Uint8Array {
    return this.userId
  }

  setCredential(userId: Uint8Array, credential: Uint8Array): void {
    this.userId = bytes(userId)
    this.credential = bytes(credential)
  }

  keyPackage(): Uint8Array {
    if (this.packageBytes.length === 0) {
      const created = this.call({
        op: "create",
        device: this.device,
        userId: this.userId,
        credential: this.credential,
      })
      this.snapshot = bytes(created.snapshot)
      this.packageBytes = bytes(created.key_package)
    }
    return this.packageBytes
  }

  createKeyPackage(): Uint8Array {
    if (this.snapshot.length === 0) {
      return this.keyPackage()
    }
    const created = this.call({ op: "createKeyPackage", snapshot: this.snapshot })
    this.snapshot = bytes(created.snapshot)
    this.packageBytes = bytes(created.key_package)
    return this.packageBytes
  }

  join(welcome: Uint8Array, group?: Uint8Array): { group: Uint8Array, epoch: number } {
    if (this.snapshot.length === 0) {
      this.keyPackage()
    }
    const joined = this.call({ op: "join", snapshot: this.snapshot, welcome: bytes(welcome) })
    this.snapshot = bytes(joined.snapshot)
    this.packageBytes = bytes(joined.key_package)
    const joinedGroup = bytes(joined.group)
    this.groups.add(hex(joinedGroup))
    if (group !== undefined && !sameBytes(joinedGroup, bytes(group))) {
      throw new Error("welcome belongs to another group")
    }
    return { group: joinedGroup, epoch: joined.epoch }
  }

  encrypt(group: Uint8Array, text: string): { epoch: number, message: Uint8Array } {
    const sealed = this.call({ op: "encrypt", snapshot: this.snapshot, group: bytes(group), text })
    this.snapshot = bytes(sealed.snapshot)
    return { epoch: sealed.epoch, message: bytes(sealed.message) }
  }

  encryptPayload(group: Uint8Array, payload: string): { epoch: number, message: Uint8Array } {
    const sealed = this.call({
      op: "encryptPayload",
      snapshot: this.snapshot,
      group: bytes(group),
      payload,
    })
    this.snapshot = bytes(sealed.snapshot)
    return { epoch: sealed.epoch, message: bytes(sealed.message) }
  }

  decrypt(group: Uint8Array, message: Uint8Array): string {
    const opened = this.call({ op: "decrypt", snapshot: this.snapshot, group: bytes(group), message: bytes(message) })
    this.snapshot = bytes(opened.snapshot)
    return opened.text
  }

  exportState(): Uint8Array {
    return this.snapshot
  }

  importDevice(secret: DeviceRecord): void {
    this.device = bytes(secret.device)
    this.userId = bytes(secret.userId)
    this.credential = bytes(secret.credential)
    this.packageBytes = bytes(secret.keyPackage)
    this.snapshot = bytes(secret.mls ?? new Uint8Array())
    this.groups = groupsOfSnapshot(this.snapshot)
  }

  importGroup(group: Uint8Array, secret: GroupRecord): void {
    const groupId = bytes(group)
    if (this.isJoined(groupId)) {
      return
    }
    if (this.snapshot.length === 0) {
      return
    }
    this.join(bytes(secret.welcome), groupId)
  }

  private call(request: Record<string, unknown>): MlsResponse {
    const encoded = encodeJson(request)
    const decoded = decodeJson(mlsCall(encoded))
    if (decoded.error.length > 0) {
      throw new Error(decoded.error)
    }
    return decoded
  }
}

function randomBytes(size: number): Uint8Array {
  const bytes = new Uint8Array(size)
  crypto.getRandomValues(bytes)
  return bytes
}

function bytes(value: Uint8Array): Uint8Array<ArrayBuffer> {
  const copy = new Uint8Array(value.byteLength)
  copy.set(value)
  return copy
}

function encodeJson(value: unknown): Uint8Array {
  const text = JSON.stringify(value, (_key, item: unknown) => {
    if (item instanceof Uint8Array) {
      return Array.from(item)
    }
    return item
  })
  return new TextEncoder().encode(text)
}

function decodeJson(value: Uint8Array): MlsResponse {
  return reviveBytes(JSON.parse(new TextDecoder().decode(value))) as MlsResponse
}

function reviveBytes(value: unknown): unknown {
  if (Array.isArray(value)) {
    if (value.every((item) => typeof item === "number" && Number.isInteger(item) && item >= 0 && item <= 255)) {
      return Uint8Array.from(value)
    }
    return value.map((item) => reviveBytes(item))
  }
  if (value !== null && typeof value === "object") {
    const revived: Record<string, unknown> = {}
    for (const [key, item] of Object.entries(value as Record<string, unknown>)) {
      revived[key] = reviveBytes(item)
    }
    return revived
  }
  return value
}

function groupsOfSnapshot(snapshot: Uint8Array): Set<string> {
  const groups = new Set<string>()
  if (snapshot.length === 0) {
    return groups
  }
  try {
    const parsed = JSON.parse(new TextDecoder().decode(snapshot)) as { group?: unknown, groups?: unknown }
    const listed = Array.isArray(parsed.groups) ? parsed.groups : []
    for (const group of listed) {
      const bytesGroup = asGroup(group)
      if (bytesGroup !== null) {
        groups.add(hex(bytesGroup))
      }
    }
    const single = asGroup(parsed.group)
    if (single !== null) {
      groups.add(hex(single))
    }
  } catch {
    return groups
  }
  return groups
}

function asGroup(value: unknown): Uint8Array | null {
  if (!Array.isArray(value) || value.length !== 16) {
    return null
  }
  if (!value.every((item) => typeof item === "number" && Number.isInteger(item) && item >= 0 && item <= 255)) {
    return null
  }
  return Uint8Array.from(value)
}

function sameBytes(left: Uint8Array, right: Uint8Array): boolean {
  if (left.length !== right.length) {
    return false
  }
  return left.every((byte, index) => byte === right[index])
}

function hex(value: Uint8Array): string {
  return [...value].map((byte) => byte.toString(16).padStart(2, "0")).join("")
}
