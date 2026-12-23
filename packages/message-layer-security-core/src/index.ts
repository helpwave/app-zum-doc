export type MlsSession = {
  isJoined(): boolean;
  deviceId(): Uint8Array;
  memberId(): Uint8Array;
  groupId(): Uint8Array;
  keyPackage(): Uint8Array;
  join(welcome: Uint8Array, group?: Uint8Array): { group: Uint8Array; epoch: number };
  encrypt?(group: Uint8Array, text: string): { epoch: number; message: Uint8Array };
  encryptNote?(text: string): { group: Uint8Array; epoch: number; message: Uint8Array };
  decrypt(group: Uint8Array, message: Uint8Array): string;
  exportState?(): Uint8Array;
};

export type StorageProvider = {
  get(key: string): Promise<Uint8Array | null>;
  put(key: string, value: Uint8Array): Promise<void>;
  delete(key: string): Promise<void>;
  list(prefix: string): Promise<string[]>;
};

export type DataStore = StorageProvider;
export type HighConfidentialityStore = StorageProvider;

export type OfficeStores = {
  data: DataStore;
  secrets: HighConfidentialityStore;
};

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

export type OfficeStatus = {
  groups: GroupSummary[];
};

export type GroupSummary = {
  group: string;
  practice: string;
  name: string;
  address: string;
  epoch: number;
};

export type GroupMessage = {
  id: number;
  direction: "in" | "out";
  text: string;
  at: number;
  cipher: string;
};

type StoredProfile = {
  group: Uint8Array;
  practice: string;
  name: string;
  address: string;
  epoch: number;
  nextMessageId: number;
  portalCursor?: string;
};

type StoredGroupSecret = {
  welcome: Uint8Array;
  epoch: number;
};

type StoredDeviceSecret = {
  device: Uint8Array;
  member: Uint8Array;
  keyPackage: Uint8Array;
  mls?: Uint8Array;
};

type PendingRequest = {
  practice: OfficePractice;
  text: string;
};

type StoredMessage = {
  id: number;
  direction: "in" | "out";
  text: string;
  at: number;
  cipher: Uint8Array;
};

export type Welcome = {
  group: Uint8Array;
  epoch: number;
  welcome: Uint8Array;
};

type Frame =
  | { t: "hello"; role: "device"; id: Uint8Array }
  | { t: "inbox"; practice: string; sealed: Uint8Array }
  | { t: "message"; group: Uint8Array; epoch: number; msg: Uint8Array }
  | { t: "ack" }
  | { t: "err"; code: string }
  | { t: "item"; group: Uint8Array; msg: Uint8Array }
  | { t: "grant"; device: Uint8Array; group: Uint8Array; epoch: number; welcome: Uint8Array };

export class OfficeError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "OfficeError";
  }
}

export class Office {
  private relay: Relay | null = null;
  private profiles = new Map<string, StoredProfile>();
  private ready: Promise<void> | null = null;
  private queue: Promise<void> = Promise.resolve();
  private welcomeQueued: Welcome | null = null;
  private welcomeNext: ((welcome: Welcome) => void) | null = null;
  private pendingHit: OfficePractice | null = null;
  private pendingRequestText: string | null = null;
  private relayCursor = "0";

  constructor(
    private readonly session: MlsSession,
    private readonly openRelay: (
      deviceId: Uint8Array,
      onItem: (group: Uint8Array, message: Uint8Array) => void,
      onWelcome: (welcome: Welcome) => void,
    ) => Promise<Relay>,
    private readonly stores: OfficeStores,
  ) {}

  async load(): Promise<void> {
    await this.ensureReady();
  }

  async receive(): Promise<void> {
    await this.enqueue(async () => {
      if (this.relay === null) {
        await this.connectDevice();
      }
      await this.pullWelcomes();
      await this.pullStored();
    });
  }

  status(): OfficeStatus {
    return { groups: this.groupSummaries() };
  }

  async groups(): Promise<GroupSummary[]> {
    await this.ensureReady();
    return this.groupSummaries();
  }

  async prepareCommunicationRequest(hit: OfficePractice, text: string): Promise<Uint8Array> {
    const message = checkedMessage(text);
    return this.enqueue(async () => {
      if (this.relay === null) {
        await this.connectDevice().catch(() => undefined);
      }
      const plain = communicationRequest(this.session, message);
      await this.saveDeviceSecret();
      this.pendingHit = hit;
      this.pendingRequestText = message;
      await this.savePending(hit, message);
      const queued = this.welcomeQueued;
      if (queued !== null) {
        this.welcomeQueued = null;
        await this.finishWelcome(queued);
      }
      return plain;
    });
  }

  async selectPractice(hit: OfficePractice, text: string, encrypted: Uint8Array): Promise<GroupSummary> {
    const message = checkedMessage(text);
    return this.enqueue(async () => {
      const existing = [...this.profiles.values()].find((profile) => profile.practice === hit.id);
      if (existing !== undefined) {
        return summaryOf(existing);
      }
      if (this.relay === null) {
        await this.connectDevice();
      }
      const welcome = this.waitForWelcome();
      await this.relay?.postInbox(hit.id, encrypted);
      const granted = await withTimeout(welcome, "the practice did not open a group");
      const group = bytes(granted.group);
      if (group.length !== 16) {
        throw new OfficeError("group id must be 16 bytes");
      }
      this.session.join(groupWelcome(granted.welcome), group);
      const profile: StoredProfile = {
        group,
        practice: hit.id,
        name: hit.name,
        address: hit.address,
        epoch: granted.epoch,
        nextMessageId: 1,
      };
      await this.saveDeviceSecret();
      await this.saveGroupSecret(profile.group, { welcome: groupWelcome(granted.welcome), epoch: granted.epoch });
      await this.saveProfile(profile);
      await this.appendMessage(profile, {
        direction: "out",
        text: message,
        at: Date.now(),
        cipher: encrypted,
      });
      return summaryOf(profile);
    });
  }

  async encrypt(group: Uint8Array | string, text: string): Promise<GroupMessage> {
    const message = checkedMessage(text);
    const groupId = parseGroup(group);
    return this.enqueue(async () => {
      const profile = this.profile(groupId);
      if (this.relay === null) {
        await this.connectDevice().catch(() => undefined);
      }
      const sealed = sealForGroup(this.session, groupId, message);
      if (!sameBytes(sealed.group, groupId)) {
        throw new OfficeError("encrypted message belongs to another group");
      }
      if (this.relay === null) {
        throw new OfficeError("the practice relay is not connected");
      }
      await this.relay.send(sealed.group, sealed.epoch, sealed.message);
      profile.epoch = sealed.epoch;
      await this.saveProfile(profile);
      const secret = await this.groupSecret(hex(groupId));
      if (secret !== null) {
        await this.saveGroupSecret(groupId, { welcome: groupWelcome(secret.welcome), epoch: sealed.epoch });
      }
      return this.appendMessage(profile, {
        direction: "out",
        text: message,
        at: Date.now(),
        cipher: sealed.message,
      });
    });
  }

  async decrypt(group: Uint8Array | string, message: Uint8Array): Promise<GroupMessage> {
    const groupId = parseGroup(group);
    const cipher = bytes(message);
    return this.enqueue(async () => this.ingestCipher(groupId, cipher));
  }

  private async ingestCipher(groupId: Uint8Array, cipher: Uint8Array): Promise<GroupMessage> {
    if (await this.hasCipher(groupId, cipher)) {
      const existing = await this.messageWithCipher(groupId, cipher);
      if (existing !== null) {
        return existing;
      }
    }
    const text = this.session.decrypt(groupId, cipher);
    const profile = this.profiles.get(hex(groupId)) ?? {
      group: groupId,
      practice: "",
      name: "",
      address: "",
      epoch: 0,
      nextMessageId: 1,
    };
    if (!this.profiles.has(hex(groupId))) {
      await this.saveProfile(profile);
    }
    return this.appendMessage(profile, {
      direction: "in",
      text,
      at: Date.now(),
      cipher,
    });
  }

  async loadMessages(group: Uint8Array | string): Promise<GroupMessage[]> {
    const groupId = parseGroup(group);
    await this.ensureReady();
    const prefix = messagePrefix(hex(groupId));
    const keys = await this.stores.data.list(prefix);
    const messages: GroupMessage[] = [];
    let previousCipher: Uint8Array | null = null;
    for (const key of keys) {
      const stored = await this.readData<StoredMessage>(key);
      if (stored === null) {
        continue;
      }
      const cipher = bytes(stored.cipher);
      if (previousCipher !== null && sameBytes(previousCipher, cipher) && cipher.length > 0) {
        continue;
      }
      previousCipher = cipher;
      messages.push(visibleMessage(stored));
    }
    messages.sort((left, right) => left.id - right.id);
    return messages;
  }

  async deviceSecret(): Promise<StoredDeviceSecret | null> {
    await this.ensureReady();
    return this.readSecret<StoredDeviceSecret>(DEVICE_SECRET_KEY);
  }

  async groupSecret(group: Uint8Array | string): Promise<StoredGroupSecret | null> {
    const groupId = parseGroup(group);
    await this.ensureReady();
    return this.readSecret<StoredGroupSecret>(secretKey(hex(groupId)));
  }

  private async connectDevice(): Promise<void> {
    const relay = await this.openRelay(
      this.session.deviceId(),
      (group, message) => {
        void this.decrypt(group, message).catch((err: unknown) => {
          const detail = err instanceof Error ? err.message : "could not decrypt the reply";
          console.error(`patient decrypt: ${detail}`);
        });
      },
      (welcome) => {
        if (this.welcomeNext !== null) {
          const resolve = this.welcomeNext;
          this.welcomeNext = null;
          resolve(welcome);
          return;
        }
        void this.enqueue(async () => {
          await this.finishWelcome(welcome);
        });
      },
    );
    relay.onClose(() => {
      if (this.relay === relay) {
        this.relay = null;
      }
    });
    this.relay = relay;
    await this.saveDeviceSecret();
  }

  private enqueue<T>(job: () => Promise<T>): Promise<T> {
    const run = this.queue.then(async () => {
      await this.ensureReady();
      return job();
    });
    this.queue = run.then(
      () => undefined,
      () => undefined,
    );
    return run;
  }

  private ensureReady(): Promise<void> {
    if (this.ready === null) {
      this.ready = this.restore();
    }
    return this.ready;
  }

  private async restore(): Promise<void> {
    const keys = await this.stores.data.list(PROFILE_PREFIX);
    for (const key of keys) {
      const profile = await this.readData<StoredProfile>(key);
      if (profile !== null && bytes(profile.group).length === 16) {
        profile.group = bytes(profile.group);
        this.profiles.set(hex(profile.group), profile);
      }
    }
    const cursor = await this.stores.data.get(CURSOR_KEY);
    if (cursor !== null && cursor.length > 0) {
      this.relayCursor = new TextDecoder().decode(cursor);
    }
    const pending = await this.readData<PendingRequest>(PENDING_KEY);
    if (pending !== null && pending.practice.id.length > 0 && pending.text.length > 0) {
      this.pendingHit = pending.practice;
      this.pendingRequestText = pending.text;
    }
  }

  private async pullWelcomes(): Promise<void> {
    if (this.relay?.pullWelcomes === undefined) {
      return;
    }
    const welcomes = await this.relay.pullWelcomes();
    for (const welcome of welcomes) {
      await this.finishWelcome(welcome);
    }
  }

  private async finishWelcome(welcome: Welcome): Promise<void> {
    const group = bytes(welcome.group);
    if (group.length !== 16) {
      console.error("patient welcome", "group id must be 16 bytes");
      return;
    }
    if (this.profiles.has(hex(group))) {
      await this.removeStoredWelcome(group);
      return;
    }
    if (this.pendingHit === null || this.pendingRequestText === null) {
      this.welcomeQueued = welcome;
      return;
    }
    let saved = false;
    try {
      saved = await this.rememberGranted(this.pendingHit, this.pendingRequestText, welcome);
    } catch (err: unknown) {
      const detail = err instanceof Error ? err.message : "could not join the group";
      console.error("patient welcome", detail);
      return;
    }
    if (!saved) {
      return;
    }
    this.pendingHit = null;
    this.pendingRequestText = null;
    await this.stores.data.delete(PENDING_KEY);
    await this.removeStoredWelcome(group);
  }

  private async removeStoredWelcome(group: Uint8Array): Promise<void> {
    if (this.relay?.removeWelcome === undefined) {
      return;
    }
    try {
      await this.relay.removeWelcome(group);
    } catch (err: unknown) {
      const detail = err instanceof Error ? err.message : "could not remove the welcome";
      console.error("relay welcome delete", detail);
    }
  }

  private async savePending(practice: OfficePractice, text: string): Promise<void> {
    await this.stores.data.put(PENDING_KEY, encodeRecord({ practice, text }));
  }

  private async pullStored(): Promise<void> {
    if (this.relay?.pull === undefined) {
      return;
    }
    const items = await this.relay.pull(this.relayCursor);
    for (const item of items) {
      const group = bytes(item.group);
      if (!this.profiles.has(hex(group))) {
        break;
      }
      try {
        await this.ingestCipher(group, bytes(item.message));
      } catch (err: unknown) {
        const detail = err instanceof Error ? err.message : "could not decrypt the message";
        console.error(`patient decrypt: ${detail}`);
      }
      this.relayCursor = item.id;
    }
    if (items.length > 0) {
      await this.stores.data.put(CURSOR_KEY, new TextEncoder().encode(this.relayCursor));
      await this.saveDeviceSecret();
    }
  }

  private async hasCipher(group: Uint8Array, cipher: Uint8Array): Promise<boolean> {
    return (await this.messageWithCipher(group, cipher)) !== null;
  }

  private async messageWithCipher(group: Uint8Array, cipher: Uint8Array): Promise<GroupMessage | null> {
    const keys = await this.stores.data.list(messagePrefix(hex(group)));
    for (const key of keys) {
      const stored = await this.readData<StoredMessage>(key);
      if (stored !== null && sameBytes(bytes(stored.cipher), cipher)) {
        return visibleMessage(stored);
      }
    }
    return null;
  }

  private async rememberGranted(hit: OfficePractice, text: string, granted: Welcome): Promise<boolean> {
    const group = bytes(granted.group);
    if (group.length !== 16) {
      throw new OfficeError("group id must be 16 bytes");
    }
    const existing = [...this.profiles.values()].find((profile) => profile.practice === hit.id);
    if (existing !== undefined) {
      return sameBytes(bytes(existing.group), group);
    }
    this.session.join(groupWelcome(granted.welcome), group);
    const profile: StoredProfile = {
      group,
      practice: hit.id,
      name: hit.name,
      address: hit.address,
      epoch: granted.epoch,
      nextMessageId: 1,
    };
    await this.saveDeviceSecret();
    await this.saveGroupSecret(profile.group, { welcome: groupWelcome(granted.welcome), epoch: granted.epoch });
    await this.saveProfile(profile);
    await this.appendMessage(profile, {
      direction: "out",
      text,
      at: Date.now(),
      cipher: new Uint8Array(),
    });
    return true;
  }

  private profile(group: Uint8Array): StoredProfile {
    const profile = this.profiles.get(hex(group));
    if (profile === undefined) {
      throw new OfficeError("group was not found");
    }
    return profile;
  }

  private groupSummaries(): GroupSummary[] {
    return [...this.profiles.values()]
      .map(summaryOf)
      .sort((left, right) => left.name.localeCompare(right.name) || left.group.localeCompare(right.group));
  }

  private async saveDeviceSecret(): Promise<void> {
    const secret: StoredDeviceSecret = {
      device: bytes(this.session.deviceId()),
      member: bytes(this.session.memberId()),
      keyPackage: bytes(this.session.keyPackage()),
      mls: this.session.exportState === undefined ? new Uint8Array() : bytes(this.session.exportState()),
    };
    await this.stores.secrets.put(DEVICE_SECRET_KEY, encodeRecord(secret));
  }

  private async saveGroupSecret(group: Uint8Array, secret: StoredGroupSecret): Promise<void> {
    await this.stores.secrets.put(secretKey(hex(group)), encodeRecord(secret));
  }

  private async saveProfile(profile: StoredProfile): Promise<void> {
    this.profiles.set(hex(profile.group), profile);
    await this.stores.data.put(profileKey(hex(profile.group)), encodeRecord(profile));
  }

  private async appendMessage(profile: StoredProfile, message: Omit<StoredMessage, "id">): Promise<GroupMessage> {
    const stored: StoredMessage = { id: profile.nextMessageId, ...message };
    profile.nextMessageId += 1;
    await this.stores.data.put(messageKey(hex(profile.group), stored.id), encodeRecord(stored));
    await this.saveProfile(profile);
    return visibleMessage(stored);
  }

  private async readData<T>(key: string): Promise<T | null> {
    const value = await this.stores.data.get(key);
    return value === null ? null : decodeRecord<T>(value);
  }

  private async readSecret<T>(key: string): Promise<T | null> {
    const value = await this.stores.secrets.get(key);
    return value === null ? null : decodeRecord<T>(value);
  }

  private waitForWelcome(): Promise<Welcome> {
    if (this.welcomeQueued !== null) {
      const welcome = this.welcomeQueued;
      this.welcomeQueued = null;
      return Promise.resolve(welcome);
    }
    return new Promise((resolve) => {
      this.welcomeNext = resolve;
    });
  }
}

export type PulledRelayMessage = {
  id: string;
  group: Uint8Array;
  epoch: number;
  message: Uint8Array;
};

export type Relay = {
  send(group: Uint8Array, epoch: number, message: Uint8Array): Promise<void>;
  postInbox(practice: string, sealed: Uint8Array): Promise<void>;
  onClose(listener: () => void): void;
  pull?(after: string): Promise<PulledRelayMessage[]>;
  pullWelcomes?(): Promise<Welcome[]>;
  removeWelcome?(group: Uint8Array): Promise<void>;
};

export function attachFrameStream(
  stream: ByteStream,
  onItem: (group: Uint8Array, message: Uint8Array) => void,
  onWelcome: (welcome: Welcome) => void,
): Relay {
  return bindFrames(stream, onItem, onWelcome) as Relay;
}

export function attachRelay(
  stream: ByteStream,
  deviceId: Uint8Array,
  onItem: (group: Uint8Array, message: Uint8Array) => void,
  onWelcome: (welcome: Welcome) => void,
): Promise<Relay> {
  return Promise.resolve(bindFrames(stream, onItem, onWelcome, deviceId));
}

function bindFrames(
  stream: ByteStream,
  onItem: (group: Uint8Array, message: Uint8Array) => void,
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
        onItem(bytes(frame.group), bytes(frame.msg));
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

function withTimeout(welcome: Promise<Welcome>, message: string): Promise<Welcome> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new OfficeError(message)), 10_000);
    welcome.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (err: unknown) => {
        clearTimeout(timer);
        reject(err);
      },
    );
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

const DEVICE_SECRET_KEY = "device";
const CURSOR_KEY = "relay-cursor";
const PENDING_KEY = "pending-request";
const PROFILE_PREFIX = "profile/";
const MESSAGE_PREFIX = "messages/";
const SECRET_PREFIX = "group/";

function communicationRequest(session: MlsSession, text: string): Uint8Array {
  const id = new Uint8Array(16);
  crypto.getRandomValues(id);
  const body = {
    t: "pair",
    id: encodeBase64(id),
    ts: Math.floor(Date.now() / 1000),
    device: encodeBase64(bytes(session.deviceId())),
    kp: encodeBase64(bytes(session.keyPackage())),
    text,
  };
  return new TextEncoder().encode(JSON.stringify(body));
}

function checkedMessage(text: string): string {
  const message = text.trim();
  if (message.length === 0 || [...message].length > 4000) {
    throw new OfficeError("message must be 1 to 4000 characters");
  }
  return message;
}

function summaryOf(profile: StoredProfile): GroupSummary {
  return {
    group: hex(profile.group),
    practice: profile.practice,
    name: profile.name,
    address: profile.address,
    epoch: profile.epoch,
  };
}

function groupWelcome(welcome: Uint8Array): Uint8Array {
  return bytes(welcome);
}

function sealForGroup(session: MlsSession, group: Uint8Array, text: string): { group: Uint8Array; epoch: number; message: Uint8Array } {
  if (session.encrypt !== undefined) {
    const sealed = session.encrypt(group, text);
    return { group, epoch: sealed.epoch, message: sealed.message };
  }
  if (session.encryptNote === undefined) {
    throw new OfficeError("the session cannot encrypt");
  }
  if (!sameBytes(bytes(session.groupId()), group)) {
    throw new OfficeError("the session is joined to a different group");
  }
  return session.encryptNote(text);
}

function sameBytes(left: Uint8Array, right: Uint8Array): boolean {
  if (left.length !== right.length) {
    return false;
  }
  return left.every((byte, index) => byte === right[index]);
}

function parseGroup(group: Uint8Array | string): Uint8Array {
  if (typeof group === "string") {
    return fromHexBytes(group, 16);
  }
  const value = bytes(group);
  if (value.length !== 16) {
    throw new OfficeError("group id must be 16 bytes");
  }
  return value;
}

function profileKey(group: string): string {
  return `${PROFILE_PREFIX}${group}`;
}

function messagePrefix(group: string): string {
  return `${MESSAGE_PREFIX}${group}/`;
}

function messageKey(group: string, id: number): string {
  return `${messagePrefix(group)}${id.toString().padStart(8, "0")}`;
}

function secretKey(group: string): string {
  return `${SECRET_PREFIX}${group}`;
}

function visibleMessage(message: StoredMessage): GroupMessage {
  return {
    id: message.id,
    direction: message.direction,
    text: message.text,
    at: message.at,
    cipher: encodeBase64(bytes(message.cipher)),
  };
}

function encodeRecord(value: unknown): Uint8Array {
  return encodeJson(value);
}

function decodeRecord<T>(value: Uint8Array): T {
  return decodeJson<T>(value);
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

function encodeBase64(value: Uint8Array): string {
  let text = "";
  for (const byte of value) {
    text += String.fromCharCode(byte);
  }
  return btoa(text);
}

function hex(value: Uint8Array): string {
  return [...value].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

function fromHexBytes(value: string, size: number, message = "group id must be 16 bytes"): Uint8Array {
  if (value.length !== size * 2) {
    throw new OfficeError(message);
  }
  const out = new Uint8Array(size);
  for (let index = 0; index < out.length; index += 1) {
    const byte = Number.parseInt(value.slice(index * 2, index * 2 + 2), 16);
    if (Number.isNaN(byte)) {
      throw new OfficeError(message);
    }
    out[index] = byte;
  }
  return out;
}
