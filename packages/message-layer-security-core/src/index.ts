export type MlsSession = {
  isJoined(groupId: Uint8Array): boolean;
  deviceId(): Uint8Array;
  memberId(): Uint8Array;
  keyPackage(): Uint8Array;
  createKeyPackage(): Uint8Array;
  join(welcome: Uint8Array, group?: Uint8Array): { group: Uint8Array; epoch: number };
  encrypt(group: Uint8Array, text: string): { epoch: number; message: Uint8Array };
  encryptPayload(group: Uint8Array, payload: string): { epoch: number; message: Uint8Array };
  decrypt(group: Uint8Array, message: Uint8Array): string;
  exportState(): Uint8Array;
};

export type StorageProvider = {
  get(key: string): Promise<Uint8Array | null>;
  put(key: string, value: Uint8Array): Promise<void>;
  delete(key: string): Promise<void>;
  list(prefix: string): Promise<string[]>;
};

export type HighConfidentialityStore = StorageProvider;

export function createMemoryStore(): StorageProvider {
  const records = new Map<string, Uint8Array>();
  return {
    async get(key) {
      const value = records.get(key);
      return value === undefined ? null : value.slice();
    },
    async put(key, value) {
      records.set(key, value.slice());
    },
    async delete(key) {
      records.delete(key);
    },
    async list(prefix) {
      return [...records.keys()].filter((key) => key.startsWith(prefix)).sort();
    },
  };
}

export type ByteStream = {
  write(bytes: Uint8Array): void;
  onBytes(listener: (chunk: Uint8Array) => void): void;
  onEnd(listener: () => void): void;
};

export type OfficePractice = {
  id: string;
  name: string;
  address: string;
};

export type GroupSummary = {
  group: string;
  practice: string;
  name: string;
  address: string;
  epoch: number;
};

export type ApplicationPayload =
  | { type: "text"; text: string; sendAt: number }
  | {
    type: "acknowledgement";
    acknowledgedFrom: number;
    acknowledgedUntil: number;
    status: string;
    sendAt: number;
  }
  | {
    type: "request";
    requestType: string;
    requestId: string;
    requestSequenceNumber: number;
    command: unknown;
    sendAt: number;
  };

export type IncomingApplication = {
  groupId: string;
  sequenceNumber: number;
  epoch: number;
  serverReceivedAt: number;
  receivedAt: number;
  sendAt: number;
  senderId: string;
  payload: ApplicationPayload;
};

export type FailedApplication = {
  groupId: string;
  sequenceNumber: number;
  epoch: number;
  serverReceivedAt: number;
  receivedAt: number;
  sendAt: number;
  senderId: string;
};

export type OutgoingApplication = {
  id: string;
  groupId: string;
  type: "text" | "acknowledgement" | "request";
  payload: string;
  createdAt: number;
};

export type ChatMessage = {
  id: string;
  groupId: string;
  sequenceNumber: number;
  epoch: number;
  sendAt: number;
  receivedAt: number;
  senderId: string;
  type: string;
  text: string;
  direction: "incoming" | "outgoing";
  status: "sending" | "sent" | "received" | "read";
  requestId?: string;
  requestType?: string;
  requestSequenceNumber?: number;
  command?: unknown;
};

export type MissingMessages = {
  sequences: number[];
  failed: number[];
};

export type UnackedRange = {
  from: number;
  until: number;
  status: string;
};

export type ConversationSummary = {
  group: string;
  practice: string;
  name: string;
  address: string;
  lastMessage: ChatMessage | null;
  unreadCount: number;
  receivedAt: number;
};

export type ReadRange = {
  from: number;
  until: number;
  epoch: number;
};

export type StoredConversation = {
  groupId: string;
  lastMessage: ChatMessage | null;
  unreadCount: number;
};

export type StoredProfile = {
  group: string;
  practice: string;
  name: string;
  address: string;
  epoch: number;
};

export type StoredPendingRequest = {
  practice: OfficePractice;
  text: string;
};

export type MessageStorageProvider = {
  setUserId(userId: string): Promise<void>;
  getUserId(): Promise<string | null>;
  listProfiles(): Promise<StoredProfile[]>;
  putProfile(profile: StoredProfile): Promise<void>;
  getCursor(): Promise<string | null>;
  setCursor(cursor: string): Promise<void>;
  getPendingRequest(): Promise<StoredPendingRequest | null>;
  putPendingRequest(request: StoredPendingRequest): Promise<void>;
  deletePendingRequest(): Promise<void>;
  getLastMessages(groupId: string): Promise<ChatMessage[]>;
  getConversationSummaries(): Promise<StoredConversation[]>;
  getOutgoing(groupId?: string): Promise<OutgoingApplication[]>;
  storeIncoming(message: IncomingApplication): Promise<void>;
  storeAcknowledgement(message: IncomingApplication): Promise<void>;
  storeFailed(message: FailedApplication): Promise<void>;
  storeOutgoing(pending: OutgoingApplication): Promise<void>;
  completeOutgoing(pending: OutgoingApplication, sequenced: IncomingApplication): Promise<void>;
  getLastProcessed(groupId: string): Promise<number>;
  getMissing(groupId: string): Promise<MissingMessages>;
  unackedRange(groupId: string): Promise<UnackedRange | null>;
  rememberMembers(groupId: string, epoch: number, members: string[]): Promise<void>;
  markRead(groupId: string): Promise<ReadRange | null>;
};

export type Welcome = {
  group: Uint8Array;
  epoch: number;
  welcome: Uint8Array;
};

export type RelayItemMeta = {
  group: Uint8Array;
  message: Uint8Array;
  epoch: number;
  sequenceNumber: number;
  sender: Uint8Array;
  serverReceivedAt: number;
};

export type PulledRelayMessage = {
  id: string;
  group: Uint8Array;
  epoch: number;
  message: Uint8Array;
  sequenceNumber: number;
  sender: Uint8Array;
  serverReceivedAt: number;
};

export type PostedRelayMessage = {
  sequenceNumber: number;
  epoch: number;
  sender: Uint8Array;
  serverReceivedAt: number;
};

export type RelayIdentity = {
  userId: Uint8Array;
  deviceId: Uint8Array;
};

export type RelayProvider = {
  setIdentity(identity: RelayIdentity): void;
  deviceKnown(deviceId: Uint8Array): Promise<boolean>;
  registerUser(
    userPublicKey: Uint8Array,
    devicePublicKey: Uint8Array,
  ): Promise<{ userId: Uint8Array, deviceId: Uint8Array } | "conflict">;
  issueCredential(
    userId: Uint8Array,
    mlsPublicKey: Uint8Array,
    userSignature: Uint8Array,
  ): Promise<{ leaf: Uint8Array, ca: Uint8Array }>;
  start(
    deviceId: Uint8Array,
    onItem: (item: RelayItemMeta) => void,
    onWelcome: (welcome: Welcome) => void,
  ): Promise<void>;
  stop(): Promise<void>;
  send(
    group: Uint8Array,
    epoch: number,
    message: Uint8Array,
    userSignature: Uint8Array,
    deviceSignature: Uint8Array,
  ): Promise<PostedRelayMessage>;
  pull(after: string): Promise<PulledRelayMessage[]>;
  pullWelcomes(): Promise<Welcome[]>;
  removeWelcome(group: Uint8Array): Promise<void>;
  onClose(listener: () => void): void;
};

export type Relay = {
  send(group: Uint8Array, epoch: number, message: Uint8Array): Promise<PostedRelayMessage>;
  postInbox(practice: string, sealed: Uint8Array): Promise<void>;
  onClose(listener: () => void): void;
  pull?(after: string): Promise<PulledRelayMessage[]>;
  pullWelcomes?(): Promise<Welcome[]>;
  removeWelcome?(group: Uint8Array): Promise<void>;
};

type Frame =
  | { t: "hello"; role: "device"; id: Uint8Array }
  | { t: "inbox"; practice: string; sealed: Uint8Array }
  | { t: "message"; group: Uint8Array; epoch: number; msg: Uint8Array }
  | { t: "ack" }
  | { t: "err"; code: string }
  | {
    t: "item";
    group: Uint8Array;
    msg: Uint8Array;
    epoch?: number;
    sequence_number?: number;
    sender?: Uint8Array;
    server_received_at?: number;
  }
  | { t: "grant"; device: Uint8Array; group: Uint8Array; epoch: number; welcome: Uint8Array };

export class OfficeError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "OfficeError";
  }
}

export class MessageStorageError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "MessageStorageError";
  }
}

export function attachFrameStream(
  stream: ByteStream,
  onItem: (item: RelayItemMeta) => void,
  onWelcome: (welcome: Welcome) => void,
): Relay {
  return bindFrames(stream, onItem, onWelcome) as Relay;
}

export function attachRelay(
  stream: ByteStream,
  deviceId: Uint8Array,
  onItem: (item: RelayItemMeta) => void,
  onWelcome: (welcome: Welcome) => void,
): Promise<Relay> {
  return Promise.resolve(bindFrames(stream, onItem, onWelcome, deviceId));
}

function bindFrames(
  stream: ByteStream,
  onItem: (item: RelayItemMeta) => void,
  onWelcome: (welcome: Welcome) => void,
  deviceId?: Uint8Array,
): Relay | Promise<Relay> {
  const reader = new FrameReader();
  const waiters: Array<(result: void | OfficeError) => void> = [];
  const closeListeners: Array<() => void> = [];
  stream.onBytes((chunk) => {
    reader.push(chunk);
    let frame = reader.next();
    while (frame !== null) {
      if (frame.t === "item") {
        onItem({
          group: bytes(frame.group),
          message: bytes(frame.msg),
          epoch: frame.epoch ?? 0,
          sequenceNumber: frame.sequence_number ?? 0,
          sender: bytes(frame.sender ?? new Uint8Array()),
          serverReceivedAt: frame.server_received_at ?? 0,
        });
      } else if (frame.t === "grant") {
        onWelcome({
          group: bytes(frame.group),
          epoch: frame.epoch,
          welcome: bytes(frame.welcome),
        });
      } else if (frame.t === "ack") {
        waiters.shift()?.();
      } else if (frame.t === "err") {
        waiters.shift()?.(new OfficeError(frame.code));
      }
      frame = reader.next();
    }
  });
  stream.onEnd(() => {
    const closed = new OfficeError("relay closed");
    while (waiters.length > 0) {
      waiters.shift()?.(closed);
    }
    while (closeListeners.length > 0) {
      closeListeners.shift()?.();
    }
  });
  const relay: Relay = {
    async send(group, epoch, message) {
      await request(stream, waiters, { t: "message", group, epoch, msg: message });
      return {
        sequenceNumber: 0,
        epoch,
        sender: new Uint8Array(),
        serverReceivedAt: Date.now(),
      };
    },
    async postInbox(practice, sealed) {
      await request(stream, waiters, { t: "inbox", practice, sealed });
    },
    onClose(listener) {
      closeListeners.push(listener);
    },
  };
  if (deviceId === undefined) {
    return relay;
  }
  return request(stream, waiters, { t: "hello", role: "device", id: deviceId }).then(() => relay);
}

function request(stream: ByteStream, waiters: Array<(result: void | OfficeError) => void>, frame: Frame): Promise<void> {
  const body = encodeJson(frame);
  const packet = new Uint8Array(4 + body.length);
  new DataView(packet.buffer).setUint32(0, body.length);
  packet.set(body, 4);
  return new Promise((resolve, reject) => {
    waiters.push((result) => {
      if (result instanceof OfficeError) {
        reject(result);
        return;
      }
      resolve();
    });
    stream.write(packet);
  });
}

class FrameReader {
  private buffer = new Uint8Array(0);

  push(chunk: Uint8Array): void {
    const next = new Uint8Array(this.buffer.length + chunk.length);
    next.set(this.buffer);
    next.set(chunk, this.buffer.length);
    this.buffer = next;
  }

  next(): Frame | null {
    if (this.buffer.length < 4) {
      return null;
    }
    const length = new DataView(this.buffer.buffer, this.buffer.byteOffset, 4).getUint32(0);
    if (length > 1_048_576) {
      throw new OfficeError("frame too large");
    }
    if (this.buffer.length < 4 + length) {
      return null;
    }
    const body = this.buffer.slice(4, 4 + length);
    this.buffer = this.buffer.slice(4 + length);
    return decodeJson<Frame>(body);
  }
}

function bytes(value: Uint8Array): Uint8Array {
  return value instanceof Uint8Array ? value : new Uint8Array(value);
}

function encodeJson(value: unknown): Uint8Array {
  const text = JSON.stringify(value, (_key, item: unknown) => {
    if (item instanceof Uint8Array) {
      return Array.from(item);
    }
    return item;
  });
  return new TextEncoder().encode(text);
}

function decodeJson<T>(value: Uint8Array): T {
  return reviveBytes(JSON.parse(new TextDecoder().decode(value))) as T;
}

function reviveBytes(value: unknown): unknown {
  if (Array.isArray(value)) {
    if (value.every((item) => typeof item === "number" && Number.isInteger(item) && item >= 0 && item <= 255)) {
      return Uint8Array.from(value);
    }
    return value.map((item) => reviveBytes(item));
  }
  if (value !== null && typeof value === "object") {
    const revived: Record<string, unknown> = {};
    for (const [key, item] of Object.entries(value as Record<string, unknown>)) {
      revived[key] = reviveBytes(item);
    }
    return revived;
  }
  return value;
}
