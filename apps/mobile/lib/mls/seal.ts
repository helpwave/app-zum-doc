import { chacha20poly1305 } from "@noble/ciphers/chacha.js"
import { x25519 } from "@noble/curves/ed25519.js"
import { expand } from "@noble/hashes/hkdf.js"
import { hmac } from "@noble/hashes/hmac.js"
import { sha256 } from "@noble/hashes/sha2.js"
import { randomBytes, utf8ToBytes } from "@noble/hashes/utils.js"
import { encode } from "cbor-x"
import { concat } from "@/lib/mls/bytes"

const KEM_SUITE = new Uint8Array([0x4b, 0x45, 0x4d, 0x00, 0x20])
const HPKE_SUITE = new Uint8Array([0x48, 0x50, 0x4b, 0x45, 0x00, 0x20, 0x00, 0x01, 0x00, 0x03])
const INBOX_KID = 1

function labeledExtract(suite: Uint8Array, salt: Uint8Array, label: string, ikm: Uint8Array): Uint8Array {
  const usedSalt = salt.length === 0 ? new Uint8Array(32) : salt
  return hmac(sha256, usedSalt, concat([utf8ToBytes("HPKE-v1"), suite, utf8ToBytes(label), ikm]))
}

function labeledExpand(suite: Uint8Array, prk: Uint8Array, label: string, info: Uint8Array, length: number): Uint8Array {
  const lengthBytes = new Uint8Array([(length >> 8) & 0xff, length & 0xff])
  const labeled = concat([lengthBytes, utf8ToBytes("HPKE-v1"), suite, utf8ToBytes(label), info])
  return expand(sha256, prk, labeled, length)
}

function inboxInfo(practice: string, kid: number): Uint8Array {
  return concat([
    utf8ToBytes("AZD/1 inbox"),
    new Uint8Array([0]),
    utf8ToBytes(practice),
    new Uint8Array([0]),
    utf8ToBytes(String(kid)),
  ])
}

function sharedSecret(dh: Uint8Array, enc: Uint8Array, recipient: Uint8Array): Uint8Array {
  const eae = labeledExtract(KEM_SUITE, new Uint8Array(), "eae_prk", dh)
  return labeledExpand(KEM_SUITE, eae, "shared_secret", concat([enc, recipient]), 32)
}

function keySchedule(secret: Uint8Array, info: Uint8Array): { key: Uint8Array, nonce: Uint8Array } {
  const pskIdHash = labeledExtract(HPKE_SUITE, new Uint8Array(), "psk_id_hash", new Uint8Array())
  const infoHash = labeledExtract(HPKE_SUITE, new Uint8Array(), "info_hash", info)
  const context = concat([new Uint8Array([0]), pskIdHash, infoHash])
  const extracted = labeledExtract(HPKE_SUITE, secret, "secret", new Uint8Array())
  return {
    key: labeledExpand(HPKE_SUITE, extracted, "key", context, 32),
    nonce: labeledExpand(HPKE_SUITE, extracted, "base_nonce", context, 12),
  }
}

function validPractice(practice: string): boolean {
  if (practice.length < 3 || practice.length > 40 || practice.startsWith("-") || practice.endsWith("-")) {
    return false
  }
  return /^[a-z0-9-]+$/.test(practice)
}

export function sealPairRequest(
  practice: string,
  inboxPk: Uint8Array,
  device: Uint8Array,
  keyPackage: Uint8Array,
  text: string,
): Uint8Array {
  if (!validPractice(practice)) {
    throw new Error("practice id is invalid")
  }
  if (inboxPk.length !== 32 || device.length !== 16 || keyPackage.length === 0) {
    throw new Error("sealed request is invalid")
  }
  const plain = encode({
    t: "pair",
    id: randomBytes(16),
    ts: Math.floor(Date.now() / 1000),
    device,
    kp: keyPackage,
    text,
  })
  const secretKey = x25519.utils.randomSecretKey()
  const enc = x25519.getPublicKey(secretKey)
  const dh = x25519.getSharedSecret(secretKey, inboxPk)
  const secret = sharedSecret(dh, enc, inboxPk)
  const scheduled = keySchedule(secret, inboxInfo(practice, INBOX_KID))
  const ct = chacha20poly1305(scheduled.key, scheduled.nonce).encrypt(plain)
  return encode({ kid: INBOX_KID, enc, ct })
}
