import { inboxEncryptedMessageToJson, inboxMessageCrypto } from "@app-zum-doc/inbox-react-native"
import {
  DeviceSession,
  Office,
  createPlatformStores,
  loadPatientMls,
  openHttpRelay,
  type OfficePractice,
} from "@app-zum-doc/message-layer-security-react-native"
import { recordCommunicationRequest } from "@/lib/database/communication-requests"
import { createDataStore } from "@/lib/database/data-store"
import { fetchDirectoryPractice, practiceAddressLine } from "@/lib/directory"
import { groupBytes } from "@/lib/mls/bytes"

const inboxUrl = process.env.EXPO_PUBLIC_INBOX_URL ?? "http://127.0.0.1:7404"
const relayHost = process.env.EXPO_PUBLIC_RELAY_HOST ?? "127.0.0.1"
const relayHttpPort = Number(process.env.EXPO_PUBLIC_RELAY_HTTP_PORT ?? "7405")
const communicationRequestText = "Please allow me to communicate. This request includes my key for that conversation."

let officePromise: Promise<{ office: Office, session: DeviceSession }> | null = null

async function openOffice(): Promise<{ office: Office, session: DeviceSession }> {
  await loadPatientMls()
  const session = new DeviceSession()
  const office = new Office(
    session,
    openHttpRelay(relayHost, relayHttpPort),
    createPlatformStores(createDataStore()),
  )
  await office.load()
  const device = await office.deviceSecret()
  if (device !== null && (device.mls?.length ?? 0) > 0) {
    session.importDevice(device)
    for (const group of await office.groups()) {
      const secret = await office.groupSecret(group.group)
      if (secret !== null) {
        session.importGroup(groupBytes(group.group), secret)
      }
    }
  }
  return { office, session }
}

export async function getOffice(): Promise<Office> {
  officePromise ??= openOffice()
  return officePromise.then((opened) => opened.office)
}

export async function practiceGroupId(doctorId: string, name: string): Promise<string | null> {
  const office = await getOffice()
  const groups = await office.groups()
  const direct = groups.find((group) => group.practice === doctorId || group.name === name)
  return direct?.group ?? null
}

export async function requestCommunicationPermission(doctorId: string, name: string): Promise<void> {
  const office = await getOffice()
  const practice = await fetchDirectoryPractice(doctorId)
  if (practice.name !== name && practice.id !== doctorId) {
    throw new Error("practice was not found")
  }
  if (practice.inbox.keyId.length === 0) {
    throw new Error("practice key was not found")
  }
  const target: OfficePractice = {
    id: practice.id,
    name: practice.name,
    address: practiceAddressLine(practice),
  }
  const plain = await office.prepareCommunicationRequest(target, communicationRequestText)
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

function publicKeyBytes(value: number[]): Uint8Array {
  if (value.length !== 32 || value.some((byte) => !Number.isInteger(byte) || byte < 0 || byte > 255)) {
    throw new Error("inbox key must be 32 bytes")
  }
  return Uint8Array.from(value)
}
