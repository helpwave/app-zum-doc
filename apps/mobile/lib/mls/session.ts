import { gcm } from "@noble/ciphers/aes.js"
import { bytesToUtf8, utf8ToBytes } from "@noble/ciphers/utils.js"
import { sha256 } from "@noble/hashes/sha2.js"
import { randomBytes } from "@noble/hashes/utils.js"
import type { MlsSession } from "@app-zum-doc/openmls-typescript-wrapper"
import { concat, hex } from "@/lib/mls/bytes"
import { sealPairRequest } from "@/lib/mls/seal"

type GroupKey = {
  key: Uint8Array
  epoch: number
}

export class DeviceSession implements MlsSession {
  private device: Uint8Array
  private member: Uint8Array
  private keyPackageBytes: Uint8Array
  private readonly groups = new Map<string, GroupKey>()
  private activeGroup = new Uint8Array()

  constructor() {
    this.device = randomBytes(16)
    this.member = randomBytes(16)
    this.keyPackageBytes = randomBytes(32)
  }

  importDevice(secret: { device: Uint8Array, member: Uint8Array, keyPackage: Uint8Array }): void {
    this.device = new Uint8Array(secret.device)
    this.member = new Uint8Array(secret.member)
    this.keyPackageBytes = new Uint8Array(secret.keyPackage)
  }

  importGroup(group: Uint8Array, secret: { welcome: Uint8Array, epoch: number }): void {
    const id = hex(group)
    this.groups.set(id, { key: sha256(secret.welcome), epoch: secret.epoch })
    this.activeGroup = new Uint8Array(group)
  }

  isJoined(): boolean {
    return this.groups.size > 0
  }

  deviceId(): Uint8Array {
    return this.device
  }

  memberId(): Uint8Array {
    return this.member
  }

  groupId(): Uint8Array {
    return this.activeGroup.length === 16 ? this.activeGroup : this.device
  }

  keyPackage(): Uint8Array {
    return this.keyPackageBytes
  }

  sealRequest(practice: string, inboxPk: Uint8Array, text: string): Uint8Array {
    return sealPairRequest(practice, inboxPk, this.device, this.keyPackageBytes, text)
  }

  join(welcome: Uint8Array, group?: Uint8Array): { group: Uint8Array, epoch: number } {
    if (group === undefined || group.length !== 16) {
      throw new Error("group id must be 16 bytes")
    }
    const id = hex(group)
    const existing = this.groups.get(id)
    this.groups.set(id, { key: sha256(welcome), epoch: existing?.epoch ?? 0 })
    this.activeGroup = new Uint8Array(group)
    return { group, epoch: this.groups.get(id)?.epoch ?? 0 }
  }

  encrypt(group: Uint8Array, text: string): { epoch: number, message: Uint8Array } {
    const state = this.groups.get(hex(group))
    if (state === undefined) {
      throw new Error("the session is joined to a different group")
    }
    const nonce = randomBytes(12)
    const message = concat([nonce, gcm(state.key, nonce).encrypt(utf8ToBytes(text))])
    const epoch = state.epoch
    state.epoch += 1
    return { epoch, message }
  }

  decrypt(group: Uint8Array, message: Uint8Array): string {
    const state = this.groups.get(hex(group))
    if (state === undefined || message.length < 13) {
      throw new Error("the message could not be decrypted")
    }
    const nonce = message.subarray(0, 12)
    const body = message.subarray(12)
    return bytesToUtf8(gcm(state.key, nonce).decrypt(body))
  }
}
