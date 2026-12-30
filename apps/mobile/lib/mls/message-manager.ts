import { inboxEncryptedMessageToJson, inboxMessageCrypto } from "@app-zum-doc/inbox-react-native"
import {
  createMessageManager,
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

async function openManager(): Promise<MessageManager> {
  await loadPatientMls()
  const manager = createMessageManager(
    createSqliteMessageStorage(),
    new SocketRelayProvider(relayHost, relayHttpPort),
    createDataStore(),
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
    manager.userId(),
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
  userId: Uint8Array,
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
    userId: encodeBase64(userId),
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
