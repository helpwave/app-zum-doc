type Bytes = Uint8Array<ArrayBufferLike>

const KEM_ID = 0x0020
const KDF_ID = 0x0001
const HASH_LENGTH = 32

export type HpkeSeal = {
  encapsulatedKey: Bytes
  cipherText: Bytes
  sharedSecret: Bytes
  key: Bytes
  nonce: Bytes
}

export async function sealMessage(message: Bytes, publicKey: Bytes): Promise<HpkeSeal> {
  const ephemeral = keyPair(await crypto.subtle.generateKey({ name: "X25519" }, false, ["deriveBits"]))
  const encapsulatedKey = new Uint8Array(await crypto.subtle.exportKey("raw", ephemeral.publicKey))
  const shared = await sharedSecret(ephemeral.privateKey, publicKey, encapsulatedKey, publicKey)
  const scheduled = await keySchedule(shared, new Uint8Array(), 0x0002, 32)
  const cipherText = await aesGcm(scheduled.key, scheduled.nonce, message, true)
  return { encapsulatedKey, cipherText, sharedSecret: shared, key: scheduled.key, nonce: scheduled.nonce }
}

export async function openMessage(privateKey: CryptoKey, recipientPublic: Bytes, encapsulatedKey: Bytes, cipherText: Bytes): Promise<Bytes> {
  const shared = await sharedSecret(privateKey, encapsulatedKey, encapsulatedKey, recipientPublic)
  const scheduled = await keySchedule(shared, new Uint8Array(), 0x0002, 32)
  return aesGcm(scheduled.key, scheduled.nonce, cipherText, false)
}

export async function importPrivateKey(secret: Bytes, publicKey: Bytes): Promise<CryptoKey> {
  return crypto.subtle.importKey("jwk", {
    kty: "OKP",
    crv: "X25519",
    d: encodeBase64Url(secret),
    x: encodeBase64Url(publicKey),
  }, { name: "X25519" }, false, ["deriveBits"])
}

export async function sealWithEphemeral(
  message: Bytes,
  publicKey: Bytes,
  ephemeralSecret: Bytes,
  ephemeralPublic: Bytes,
  info: Bytes,
  aad: Bytes,
  keyLength: number,
  aeadId: number,
): Promise<HpkeSeal> {
  const privateKey = await importPrivateKey(ephemeralSecret, ephemeralPublic)
  const encapsulatedKey = ephemeralPublic
  const shared = await sharedSecret(privateKey, publicKey, encapsulatedKey, publicKey)
  const scheduled = await keySchedule(shared, info, aeadId, keyLength)
  const cipherText = await aesGcm(scheduled.key, scheduled.nonce, message, true, aad)
  return { encapsulatedKey, cipherText, sharedSecret: shared, key: scheduled.key, nonce: scheduled.nonce }
}

function keyPair(value: CryptoKey | CryptoKeyPair): CryptoKeyPair {
  if ("privateKey" in value && "publicKey" in value) {
    return value
  }
  throw new Error("inbox key pair is invalid")
}

async function sharedSecret(privateKey: CryptoKey, remotePublic: Bytes, encapsulated: Bytes, recipientPublic: Bytes): Promise<Bytes> {
  const remote = await crypto.subtle.importKey("raw", copyBytes(remotePublic), { name: "X25519" }, false, [])
  const dh = new Uint8Array(await crypto.subtle.deriveBits({ name: "X25519", public: remote }, privateKey, 256))
  const suite = suiteId("KEM", [KEM_ID])
  const extracted = await labeledExtract(suite, new Uint8Array(), "eae_prk", dh)
  return labeledExpand(suite, extracted, "shared_secret", concat([encapsulated, recipientPublic]), HASH_LENGTH)
}

async function keySchedule(shared: Bytes, info: Bytes, aeadId: number, keyLength: number): Promise<{ key: Bytes, nonce: Bytes }> {
  const suite = suiteId("HPKE", [KEM_ID, KDF_ID, aeadId])
  const pskIdHash = await labeledExtract(suite, new Uint8Array(), "psk_id_hash", new Uint8Array())
  const infoHash = await labeledExtract(suite, new Uint8Array(), "info_hash", info)
  const context = concat([new Uint8Array([0]), pskIdHash, infoHash])
  const secret = await labeledExtract(suite, shared, "secret", new Uint8Array())
  return {
    key: await labeledExpand(suite, secret, "key", context, keyLength),
    nonce: await labeledExpand(suite, secret, "base_nonce", context, 12),
  }
}

async function labeledExtract(suite: Bytes, salt: Bytes, label: string, ikm: Bytes): Promise<Bytes> {
  const usedSalt = salt.length === 0 ? new Uint8Array(HASH_LENGTH) : salt
  return hmacSha256(usedSalt, concat([utf8("HPKE-v1"), suite, utf8(label), ikm]))
}

async function labeledExpand(suite: Bytes, prk: Bytes, label: string, info: Bytes, length: number): Promise<Bytes> {
  const labeled = concat([u16(length), utf8("HPKE-v1"), suite, utf8(label), info])
  const blocks: Bytes[] = []
  let previous: Bytes = new Uint8Array()
  let produced = 0
  let counter = 1
  while (produced < length) {
    previous = await hmacSha256(prk, concat([previous, labeled, new Uint8Array([counter])]))
    blocks.push(previous)
    produced += previous.length
    counter += 1
  }
  return copyBytes(concat(blocks).slice(0, length))
}

async function hmacSha256(key: Bytes, data: Bytes): Promise<Bytes> {
  const cryptoKey = await crypto.subtle.importKey("raw", copyBytes(key), { name: "HMAC", hash: "SHA-256" }, false, ["sign"])
  return new Uint8Array(await crypto.subtle.sign("HMAC", cryptoKey, copyBytes(data)))
}

async function aesGcm(key: Bytes, nonce: Bytes, data: Bytes, encrypt: boolean, aad: Bytes = new Uint8Array()): Promise<Bytes> {
  const cryptoKey = await crypto.subtle.importKey("raw", copyBytes(key), { name: "AES-GCM" }, false, [encrypt ? "encrypt" : "decrypt"])
  const parameters: AesGcmParams = { name: "AES-GCM", iv: copyBytes(nonce), additionalData: copyBytes(aad) }
  const input = copyBytes(data)
  const result = encrypt
    ? await crypto.subtle.encrypt(parameters, cryptoKey, input)
    : await crypto.subtle.decrypt(parameters, cryptoKey, input)
  return new Uint8Array(result)
}

function copyBytes(value: Bytes): Uint8Array<ArrayBuffer> {
  const copy = new Uint8Array(new ArrayBuffer(value.byteLength))
  copy.set(value)
  return copy
}

function suiteId(label: string, ids: number[]): Bytes {
  return concat([utf8(label), ...ids.map(u16)])
}

function u16(value: number): Bytes {
  return new Uint8Array([(value >> 8) & 0xff, value & 0xff])
}

function utf8(value: string): Bytes {
  return new TextEncoder().encode(value)
}

function concat(parts: Bytes[]): Bytes {
  const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0))
  let offset = 0
  for (const part of parts) {
    out.set(part, offset)
    offset += part.length
  }
  return out
}

function encodeBase64Url(bytes: Bytes): string {
  let binary = ""
  for (const byte of bytes) {
    binary += String.fromCharCode(byte)
  }
  return btoa(binary).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "")
}
