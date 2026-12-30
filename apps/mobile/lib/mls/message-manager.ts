import { inboxEncryptedMessageToJson, inboxMessageCrypto } from "@app-zum-doc/inbox-react-native"
import {
  createMessageManager,
  createPlatformStores,
  loadPatientMls,
  SocketRelayProvider,
  type MessageManager,
  type OfficePractice,
} from "@app-zum-doc/message-layer-security-react-native"
import { identificationFromProfile, hasPersonalInformation, type Identification } from "@app-zum-doc/core/api"
import { recordCommunicationRequest } from "@/lib/database/communication-requests"
import { createDataStore } from "@/lib/database/data-store"
import { createSqliteMessageStorage } from "@/lib/messages/sqlite-storage"
import { fetchDirectoryPractice, practiceAddressLine } from "@/lib/directory"

const inboxUrl = process.env.EXPO_PUBLIC_INBOX_URL ?? "http://127.0.0.1:7404"
const relayHost = process.env.EXPO_PUBLIC_RELAY_HOST ?? "127.0.0.1"
const relayHttpPort = Number(process.env.EXPO_PUBLIC_RELAY_HTTP_PORT ?? "7405")
const communicationRequestText = "Please allow me to communicate. This request includes my key for that conversation."

let managerPromise: Promise<MessageManager> | null = null

function hex(value: Uint8Array): string {
  return [...value].map((byte) => byte.toString(16).padStart(2, "0")).join("")
}

function randomBytes(size: number): Uint8Array {
  const bytes = new Uint8Array(size)
  crypto.getRandomValues(bytes)
  return bytes
}

async function openManager(): Promise<MessageManager> {
  await loadPatientMls()
  const stores = createPlatformStores(createDataStore())
  const stored = await stores.secrets.get("device")
  let device = randomBytes(16)
  let member = randomBytes(16)
  if (stored !== null) {
    const secret = JSON.parse(new TextDecoder().decode(stored), (_key, item: unknown) => {
      if (Array.isArray(item) && item.every((byte) => typeof byte === "number")) {
        return Uint8Array.from(item)
      }
      return item
    }) as { device?: Uint8Array, member?: Uint8Array }
    if (secret.device !== undefined) {
      device = secret.device
    }
    if (secret.member !== undefined) {
      member = secret.member
    }
  }
  const manager = createMessageManager(
    device,
    member,
    createSqliteMessageStorage(hex(device)),
    new SocketRelayProvider(relayHost, relayHttpPort),
    stores,
  )
  await manager.restore()
  await manager.start()
  return manager
}

export async function getMessageManager(): Promise<MessageManager> {
  managerPromise ??= openManager()
  return managerPromise
}

export async function practiceGroupId(doctorId: string, name: string): Promise<string | null> {
  const manager = await getMessageManager()
  return manager.practiceGroupId(doctorId, name)
}

export async function requestCommunicationPermission(
  doctorId: string,
  name: string,
  patientCode?: string,
): Promise<void> {
  const manager = await getMessageManager()
  const practice = await fetchDirectoryPractice(doctorId)
  if (practice.name !== name && practice.id !== doctorId) {
    throw new Error("practice was not found")
  }
  if (practice.inbox.keyId.length === 0) {
    throw new Error("practice key was not found")
  }
  const { readPatientProfile } = await import("@/lib/database/records")
  const profile = await readPatientProfile()
  const identification = identificationFromProfile(profile, patientCode)
  if (!hasPersonalInformation(identification.personalInformation)) {
    throw new Error("profile name is required")
  }
  const target: OfficePractice = {
    id: practice.id,
    name: practice.name,
    address: practiceAddressLine(practice),
  }
  const keyPackage = await manager.prepareCommunicationRequest(target, communicationRequestText)
  const plain = communicationRequest(
    manager.deviceId(),
    keyPackage,
    communicationRequestText,
    identification,
  )
  const encrypted = await inboxMessageCrypto.encrypt({
    message: plain,
    publicKey: publicKeyBytes(practice.inbox.publicKey),
    keyId: practice.inbox.keyId,
  })
  const response = await fetch(`${inboxUrl}/v1/inboxes/${encodeURIComponent(practice.id)}/messages`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(inboxEncryptedMessageToJson(encrypted)),
  })
  if (!response.ok) {
    throw new Error("the inbox did not accept the request")
  }
  await recordCommunicationRequest(doctorId, new Date())
}

function communicationRequest(
  device: Uint8Array,
  keyPackage: Uint8Array,
  text: string,
  identification: Identification,
): Uint8Array {
  const id = new Uint8Array(16)
  crypto.getRandomValues(id)
  const body = {
    t: "pair",
    id: encodeBase64(id),
    ts: Math.floor(Date.now() / 1000),
    device: encodeBase64(device),
    kp: encodeBase64(keyPackage),
    text,
    identification: {
      personalInformation: identification.personalInformation == null
        ? undefined
        : {
          firstName: identification.personalInformation.firstName,
          lastName: identification.personalInformation.lastName,
          birthDate: identification.personalInformation.birthDate.toISOString(),
        },
      patientCode: identification.patientCode,
    },
  }
  return new TextEncoder().encode(JSON.stringify(body))
}

function encodeBase64(value: Uint8Array): string {
  let text = ""
  for (const byte of value) {
    text += String.fromCharCode(byte)
  }
  return btoa(text)
}

function publicKeyBytes(value: number[]): Uint8Array {
  if (value.length !== 32 || value.some((byte) => !Number.isInteger(byte) || byte < 0 || byte > 255)) {
    throw new Error("inbox key must be 32 bytes")
  }
  return Uint8Array.from(value)
}
