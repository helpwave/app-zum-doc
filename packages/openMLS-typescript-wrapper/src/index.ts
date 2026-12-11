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
  join(welcome: Uint8Array): { group: Uint8Array; epoch: number };
  encryptNote(text: string): { group: Uint8Array; epoch: number; message: Uint8Array };
  decrypt(group: Uint8Array, message: Uint8Array): string;
};

export type ByteStream = {
  write(bytes: Uint8Array): void;
  onBytes(listener: (chunk: Uint8Array) => void): void;
  onEnd(listener: () => void): void;
};

export type Reply = {
  text: string;
};

export type PracticeHit = {
  practice: string;
  name: string;
  address: string;
  inboxPk: string;
};

export type OfficeStatus = {
  joined: boolean;
  group: string | null;
  saved: string | null;
  practice: string | null;
  name: string | null;
};

export type Welcome = {
  group: Uint8Array;
  epoch: number;
  welcome: Uint8Array;
};

type StoredGroup = {
  device: Uint8Array;
  member: Uint8Array;
  group: Uint8Array;
  welcome: Uint8Array;
  epoch: number;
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
  private replies: Reply[] = [];
  private saved: string | null = null;
  private practice: string | null = null;
  private practiceName: string | null = null;
  private welcomeQueued: Welcome | null = null;
  private welcomeNext: ((welcome: Welcome) => void) | null = null;

  constructor(
    private readonly session: MlsSession,
    private readonly directoryUrl: string,
    private readonly openRelay: (
      deviceId: Uint8Array,
      onItem: (group: Uint8Array, message: Uint8Array) => void,
      onWelcome: (welcome: Welcome) => void,
    ) => Promise<Relay>,
    private readonly persist: (bytes: Uint8Array) => Promise<string>,
  ) {}

  status(): OfficeStatus {
    const group = this.session.groupId();
    return {
      joined: this.session.isJoined(),
      group: group.length === 16 ? hex(group) : null,
      saved: this.saved,
      practice: this.practice,
      name: this.practiceName,
    };
  }

  listReplies(): Reply[] {
    return this.replies.slice();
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

  async selectPractice(hit: PracticeHit, text: string): Promise<OfficeStatus> {
    const message = text.trim();
    if (message.length === 0 || [...message].length > 4000) {
      throw new OfficeError("message must be 1 to 4000 characters");
    }
    if (this.session.isJoined() && this.relay !== null) {
      return this.status();
    }
    const sealed = this.session.sealRequest(hit.practice, fromHex(hit.inboxPk), message);
    if (this.relay === null) {
      await this.connectDevice();
    }
    const welcome = this.waitForWelcome();
    await this.relay?.postInbox(hit.practice, sealed);
    const granted = await withTimeout(welcome, "the practice did not open a group");
    const stored: StoredGroup = {
      device: this.session.deviceId(),
      member: this.session.memberId(),
      group: bytes(granted.group),
      welcome: bytes(granted.welcome),
      epoch: granted.epoch,
    };
    this.saved = await this.persist(new Uint8Array(cbor.encode(stored)));
    this.session.join(bytes(granted.welcome));
    this.practice = hit.practice;
    this.practiceName = hit.name;
    return this.status();
  }

  async send(text: string): Promise<void> {
    const message = text.trim();
    if (message.length === 0 || [...message].length > 4000) {
      throw new OfficeError("message must be 1 to 4000 characters");
    }
    if (!this.session.isJoined() || this.relay === null) {
      throw new OfficeError("the practice has not opened a group yet");
    }
    const sealed = this.session.encryptNote(message);
    await this.relay.send(sealed.group, sealed.epoch, sealed.message);
  }

  private async connectDevice(): Promise<void> {
    this.relay = await this.openRelay(
      this.session.deviceId(),
      (group, message) => {
        try {
          this.replies.push({ text: this.session.decrypt(group, message) });
        } catch (err) {
          const detail = err instanceof Error ? err.message : "could not decrypt the reply";
          console.error(`patient decrypt: ${detail}`);
        }
      },
      (welcome) => {
        if (this.welcomeNext !== null) {
          const resolve = this.welcomeNext;
          this.welcomeNext = null;
          resolve(welcome);
          return;
        }
        this.welcomeQueued = welcome;
      },
    );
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

function hex(value: Uint8Array): string {
  return [...value].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

function fromHex(value: string): Uint8Array {
  if (value.length !== 64) {
    throw new OfficeError("inbox key must be 32 bytes");
  }
  const out = new Uint8Array(32);
  for (let index = 0; index < out.length; index += 1) {
    const byte = Number.parseInt(value.slice(index * 2, index * 2 + 2), 16);
    if (Number.isNaN(byte)) {
      throw new OfficeError("inbox key must be hex");
    }
    out[index] = byte;
  }
  return out;
}
