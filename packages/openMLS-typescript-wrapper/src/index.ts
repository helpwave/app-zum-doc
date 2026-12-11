import { Encoder } from "cbor-x";

const cbor = new Encoder({
  useRecords: false,
  mapsAsObjects: true,
  tagUint8Array: false,
});

export type MlsSession = {
  isJoined(): boolean;
  deviceId(): Uint8Array;
  memberId(): Uint8Array;
  groupId(): Uint8Array;
  keyPackage(): Uint8Array;
  sealRequest(practice: string, inboxPk: Uint8Array, text: string): Uint8Array;
  join(welcome: Uint8Array, group?: Uint8Array): { group: Uint8Array; epoch: number };
  encrypt?(group: Uint8Array, text: string): { epoch: number; message: Uint8Array };
  encryptNote?(text: string): { group: Uint8Array; epoch: number; message: Uint8Array };
  decrypt(group: Uint8Array, message: Uint8Array): string;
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

export type PracticeHit = {
  practice: string;
  name: string;
  address: string;
  inboxPk: string;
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
  private pendingHit: PracticeHit | null = null;
  private pendingRequestText: string | null = null;
  private syncing: Promise<void> | null = null;

  constructor(
    private readonly session: MlsSession,
    private readonly directoryUrl: string,
    private readonly openRelay: (
      deviceId: Uint8Array,
      onItem: (group: Uint8Array, message: Uint8Array) => void,
      onWelcome: (welcome: Welcome) => void,
    ) => Promise<Relay>,
    private readonly stores: OfficeStores,
    private readonly portalUrl = "",
  ) {}

  async load(): Promise<void> {
    await this.ensureReady();
  }

  status(): OfficeStatus {
    return { groups: this.groupSummaries() };
  }

  async groups(): Promise<GroupSummary[]> {
    await this.ensureReady();
    return this.groupSummaries();
  }

  async search(query: string): Promise<PracticeHit[]> {
    const url = new URL("/v1/search", this.directoryUrl);
    url.searchParams.set("q", query.trim());
    const response = await fetch(url);
    const body = (await response.json()) as { hits?: PracticeHit[]; error?: string };
    if (!response.ok) {
      throw new OfficeError(body.error ?? `directory returned ${response.status}`);
    }
    return body.hits ?? [];
  }

  async prepareCommunicationRequest(hit: PracticeHit, text: string): Promise<Uint8Array> {
    const message = checkedMessage(text);
    return this.enqueue(async () => {
      if (this.relay === null) {
        await this.connectDevice().catch(() => undefined);
      }
      const sealed = this.session.sealRequest(hit.practice, fromHex(hit.inboxPk), message);
      await this.saveDeviceSecret();
      this.pendingHit = hit;
      this.pendingRequestText = message;
      const queued = this.welcomeQueued;
      if (queued !== null) {
        this.welcomeQueued = null;
        await this.rememberGranted(hit, message, queued);
      }
      return sealed;
    });
  }

  async selectPractice(hit: PracticeHit, text: string): Promise<GroupSummary> {
    const message = checkedMessage(text);
    return this.enqueue(async () => {
      const existing = [...this.profiles.values()].find((profile) => profile.practice === hit.practice);
      if (existing !== undefined) {
        return summaryOf(existing);
      }
      const sealed = this.session.sealRequest(hit.practice, fromHex(hit.inboxPk), message);
      if (this.relay === null) {
        await this.connectDevice();
      }
      const welcome = this.waitForWelcome();
      await this.relay?.postInbox(hit.practice, sealed);
      const granted = await withTimeout(welcome, "the practice did not open a group");
      const group = bytes(granted.group);
      if (group.length !== 16) {
        throw new OfficeError("group id must be 16 bytes");
      }
      this.session.join(groupWelcome(granted.welcome), group);
      const profile: StoredProfile = {
        group,
        practice: hit.practice,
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
        cipher: sealed,
      });
      return summaryOf(profile);
    });
  }

  async syncPortal(): Promise<void> {
    if (this.portalUrl === "") {
      return;
    }
    if (this.syncing !== null) {
      return this.syncing;
    }
    this.syncing = this.pullPortal().finally(() => {
      this.syncing = null;
    });
    return this.syncing;
  }

  private async pullPortal(): Promise<void> {
    await this.ensureReady();
    await this.pullWelcome();
    for (const profile of [...this.profiles.values()]) {
      await this.pullItems(profile);
    }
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
      if (this.relay !== null) {
        try {
          await this.relay.send(sealed.group, sealed.epoch, sealed.message);
        } catch (error) {
          if (this.portalUrl === "") {
            throw error;
          }
          await this.postToPortal(sealed.group, sealed.message);
        }
      } else {
        await this.postToPortal(sealed.group, sealed.message);
      }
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
    return this.enqueue(async () => {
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

  private async pullWelcome(): Promise<void> {
    const device = hex(bytes(this.session.deviceId()));
    const response = await fetch(`${this.portalUrl}/v1/devices/${device}/welcome`);
    if (!response.ok) {
      return;
    }
    const body = (await response.json()) as {
      group: string;
      epoch: number;
      welcome: string;
      practice: string;
      name: string;
      address: string;
    };
    if ([...this.profiles.values()].some((profile) => profile.practice === body.practice)) {
      return;
    }
    const hit: PracticeHit = {
      practice: body.practice,
      name: body.name,
      address: body.address,
      inboxPk: "",
    };
    const welcome: Welcome = {
      group: fromHexBytes(body.group, 16, "group id must be 16 bytes"),
      epoch: body.epoch,
      welcome: decodeBase64(body.welcome),
    };
    const text = this.pendingRequestText ?? "";
    this.pendingHit = null;
    this.pendingRequestText = null;
    await this.enqueue(async () => {
      await this.rememberGranted(hit, text, welcome);
    });
  }

  private async pullItems(profile: StoredProfile): Promise<void> {
    const group = hex(bytes(profile.group));
    const after = profile.portalCursor ?? "";
    const url = new URL(`/v1/groups/${group}/items`, this.portalUrl);
    if (after.length > 0) {
      url.searchParams.set("after", after);
    }
    const response = await fetch(url);
    if (!response.ok) {
      return;
    }
    const body = (await response.json()) as { items?: Array<{ id: string; cipher: string }> };
    let cursor = after;
    for (const item of body.items ?? []) {
      await this.decrypt(profile.group, decodeBase64(item.cipher));
      cursor = item.id;
    }
    if (cursor !== after) {
      profile.portalCursor = cursor;
      await this.saveProfile(profile);
    }
  }

  private async postToPortal(group: Uint8Array, message: Uint8Array): Promise<void> {
    if (this.portalUrl === "") {
      throw new OfficeError("the practice relay is not connected");
    }
    const response = await fetch(`${this.portalUrl}/v1/groups/${hex(group)}/items`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ message: encodeBase64(message) }),
    });
    if (!response.ok) {
      throw new OfficeError("the practice did not accept the message");
    }
  }

  private async connectDevice(): Promise<void> {
    this.relay = await this.openRelay(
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
        const hit = this.pendingHit;
        const text = this.pendingRequestText;
        if (hit !== null && text !== null) {
          this.pendingHit = null;
          this.pendingRequestText = null;
          void this.enqueue(async () => {
            await this.rememberGranted(hit, text, welcome);
          });
          return;
        }
        this.welcomeQueued = welcome;
      },
    );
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
  }

  private async rememberGranted(hit: PracticeHit, text: string, granted: Welcome): Promise<void> {
    const group = bytes(granted.group);
    if (group.length !== 16) {
      throw new OfficeError("group id must be 16 bytes");
    }
    const existing = [...this.profiles.values()].find((profile) => profile.practice === hit.practice);
    if (existing !== undefined) {
      return;
    }
    this.session.join(groupWelcome(granted.welcome), group);
    const profile: StoredProfile = {
      group,
      practice: hit.practice,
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

export type Relay = {
  send(group: Uint8Array, epoch: number, message: Uint8Array): Promise<void>;
  postInbox(practice: string, sealed: Uint8Array): Promise<void>;
};

export function attachRelay(
  stream: ByteStream,
  deviceId: Uint8Array,
  onItem: (group: Uint8Array, message: Uint8Array) => void,
  onWelcome: (welcome: Welcome) => void,
): Promise<Relay> {
  const reader = new FrameReader();
  const waiters: Array<(result: void | OfficeError) => void> = [];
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
  });
  const relay: Relay = {
    async send(group, epoch, message) {
      await request(stream, waiters, { t: "message", group, epoch, msg: message });
    },
    async postInbox(practice, sealed) {
      await request(stream, waiters, { t: "inbox", practice, sealed });
    },
  };
  return request(stream, waiters, { t: "hello", role: "device", id: deviceId }).then(() => relay);
}

function request(stream: ByteStream, waiters: Array<(result: void | OfficeError) => void>, frame: Frame): Promise<void> {
  const body = new Uint8Array(cbor.encode(frame));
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
    return cbor.decode(body) as Frame;
  }
}

function bytes(value: Uint8Array): Uint8Array {
  return value instanceof Uint8Array ? value : new Uint8Array(value);
}

const DEVICE_SECRET_KEY = "device";
const PROFILE_PREFIX = "profile/";
const MESSAGE_PREFIX = "messages/";
const SECRET_PREFIX = "group/";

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
  };
}

function encodeRecord(value: unknown): Uint8Array {
  return new Uint8Array(cbor.encode(value));
}

function decodeRecord<T>(value: Uint8Array): T {
  return cbor.decode(value) as T;
}

function encodeBase64(value: Uint8Array): string {
  let text = "";
  for (const byte of value) {
    text += String.fromCharCode(byte);
  }
  return btoa(text);
}

function decodeBase64(value: string): Uint8Array {
  const text = atob(value);
  const bytes = new Uint8Array(text.length);
  for (let index = 0; index < text.length; index += 1) {
    bytes[index] = text.charCodeAt(index);
  }
  return bytes;
}

function hex(value: Uint8Array): string {
  return [...value].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

function fromHex(value: string): Uint8Array {
  return fromHexBytes(value, 32, "inbox key must be 32 bytes");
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
