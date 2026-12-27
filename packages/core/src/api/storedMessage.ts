import type {
  AcknowledgementStatus,
  GroupAcknowledgementStatus,
  MemberAcknowledgementStatus,
  StoredMessageType
} from './enums'

export type MessagesMetadata = {
  groupId: string,
  sequenceNumber: number,
  epoch: number,
  serverReceivedAt: number,
  receivedAt: number,
  sendAt: number,
  senderId: string,
  type: StoredMessageType,
}

export type AcknowledgementMessage = {
  groupId: string,
  sequenceNumber: number,
  acknowledgedFrom: number,
  acknowledgedUntil: number,
  userId: string,
  status: AcknowledgementStatus,
}

export type TextStoredMessage = {
  groupId: string,
  sequenceNumber: number,
  text: string,
}

export type FileStoredMessage = {
  groupId: string,
  sequenceNumber: number,
  location: string,
  size: number,
  name: string,
  mimeType: string,
}

export type ImageStoredMessage = {
  groupId: string,
  sequenceNumber: number,
  location: string,
  mimeType: string,
}

export type GroupMember = {
  groupId: string,
  epoch: number,
  userId: string,
}

export type MemberAcknowledgement = {
  groupId: string,
  epoch: number,
  memberId: string,
  status: MemberAcknowledgementStatus,
  acknowledgedFrom: number,
  acknowledgedUntil: number,
}

export type GroupAcknowledgement = {
  groupId: string,
  epoch: number,
  status: GroupAcknowledgementStatus,
  acknowledgedFrom: number,
  acknowledgedUntil: number,
}

export type OutgoingStoredMessage = {
  id: string,
  groupId: string,
  type: StoredMessageType,
  payload: string,
  cipher: string,
  createdAt: number,
  state: string,
}

export type RetrievedChatMessage = MessagesMetadata & {
  text?: string,
}
