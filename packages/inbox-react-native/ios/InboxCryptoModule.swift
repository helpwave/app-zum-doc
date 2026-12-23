import CryptoKit
import ExpoModulesCore
import Foundation
import Security

public class InboxCryptoModule: Module {
  public func definition() -> ModuleDefinition {
    Name("InboxCrypto")

    AsyncFunction("createKeyPair") { () -> String in
      let privateKey = Curve25519.KeyAgreement.PrivateKey()
      try store(secret: privateKey.rawRepresentation)
      return privateKey.publicKey.rawRepresentation.base64EncodedString()
    }

    AsyncFunction("getPublicKey") { () -> String? in
      guard let secret = try loadSecret() else {
        return nil
      }
      return try Curve25519.KeyAgreement.PrivateKey(rawRepresentation: secret).publicKey.rawRepresentation.base64EncodedString()
    }

    AsyncFunction("deleteKeyPair") { () -> Bool in
      try deleteSecret()
    }

    AsyncFunction("encrypt") { (message: String, publicKey: String) -> [String: String] in
      guard let plaintext = Data(base64Encoded: message), let recipient = Data(base64Encoded: publicKey), recipient.count == 32 else {
        throw InvalidKeyException()
      }
      let ephemeral = Curve25519.KeyAgreement.PrivateKey()
      let encapsulated = ephemeral.publicKey.rawRepresentation
      let shared = try sharedSecret(privateKey: ephemeral, remote: recipient, encapsulated: encapsulated, recipient: recipient)
      let scheduled = keySchedule(shared: shared, info: Data(), aeadLength: 32)
      let cipherText = try aesGcm(key: scheduled.key, nonce: scheduled.nonce, data: plaintext, encrypting: true, aad: Data())
      return [
        "encapsulatedKey": encapsulated.base64EncodedString(),
        "cipherText": cipherText.base64EncodedString(),
      ]
    }

    AsyncFunction("decrypt") { (encapsulatedKey: String, cipherText: String) -> String in
      guard let secret = try loadSecret(),
            let encapsulated = Data(base64Encoded: encapsulatedKey),
            let cipher = Data(base64Encoded: cipherText),
            encapsulated.count == 32 else {
        throw InvalidKeyException()
      }
      let privateKey = try Curve25519.KeyAgreement.PrivateKey(rawRepresentation: secret)
      let recipient = privateKey.publicKey.rawRepresentation
      let shared = try sharedSecret(privateKey: privateKey, remote: encapsulated, encapsulated: encapsulated, recipient: recipient)
      let scheduled = keySchedule(shared: shared, info: Data(), aeadLength: 32)
      let plain = try aesGcm(key: scheduled.key, nonce: scheduled.nonce, data: cipher, encrypting: false, aad: Data())
      guard let text = String(data: plain, encoding: .utf8) else {
        throw InvalidKeyException()
      }
      return text
    }
  }
}

private let keyName = "inbox-keypair"

private func store(secret: Data) throws {
  let query = baseQuery()
  SecItemDelete(query as CFDictionary)
  var insert = query
  insert[kSecValueData as String] = secret
  insert[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
  let status = SecItemAdd(insert as CFDictionary, nil)
  if status != errSecSuccess {
    throw KeychainException(status)
  }
}

private func loadSecret() throws -> Data? {
  var query = baseQuery()
  query[kSecReturnData as String] = true
  query[kSecMatchLimit as String] = kSecMatchLimitOne
  var item: CFTypeRef?
  let status = SecItemCopyMatching(query as CFDictionary, &item)
  if status == errSecItemNotFound {
    return nil
  }
  if status != errSecSuccess {
    throw KeychainException(status)
  }
  return item as? Data
}

private func deleteSecret() throws -> Bool {
  let status = SecItemDelete(baseQuery() as CFDictionary)
  if status == errSecItemNotFound {
    return false
  }
  if status != errSecSuccess {
    throw KeychainException(status)
  }
  return true
}

private func baseQuery() -> [String: Any] {
  [
    kSecClass as String: kSecClassGenericPassword,
    kSecAttrService as String: keyName,
    kSecAttrAccount as String: keyName,
  ]
}

private func sharedSecret(privateKey: Curve25519.KeyAgreement.PrivateKey, remote: Data, encapsulated: Data, recipient: Data) throws -> Data {
  let remoteKey = try Curve25519.KeyAgreement.PublicKey(rawRepresentation: remote)
  let dh = try privateKey.sharedSecretFromKeyAgreement(with: remoteKey)
  let dhBytes = dh.withUnsafeBytes { Data($0) }
  let suite = suiteId("KEM", [0x0020])
  let extracted = labeledExtract(suite: suite, salt: Data(), label: "eae_prk", ikm: dhBytes)
  return labeledExpand(suite: suite, prk: extracted, label: "shared_secret", info: encapsulated + recipient, length: 32)
}

private func keySchedule(shared: Data, info: Data, aeadLength: Int) -> (key: Data, nonce: Data) {
  let suite = suiteId("HPKE", [0x0020, 0x0001, 0x0002])
  let pskIdHash = labeledExtract(suite: suite, salt: Data(), label: "psk_id_hash", ikm: Data())
  let infoHash = labeledExtract(suite: suite, salt: Data(), label: "info_hash", ikm: info)
  let context = Data([0]) + pskIdHash + infoHash
  let secret = labeledExtract(suite: suite, salt: shared, label: "secret", ikm: Data())
  return (
    labeledExpand(suite: suite, prk: secret, label: "key", info: context, length: aeadLength),
    labeledExpand(suite: suite, prk: secret, label: "base_nonce", info: context, length: 12)
  )
}

private func labeledExtract(suite: Data, salt: Data, label: String, ikm: Data) -> Data {
  let used = salt.isEmpty ? Data(repeating: 0, count: 32) : salt
  return hmac(key: used, data: Data("HPKE-v1".utf8) + suite + Data(label.utf8) + ikm)
}

private func labeledExpand(suite: Data, prk: Data, label: String, info: Data, length: Int) -> Data {
  var labeled = Data([(UInt8((length >> 8) & 0xff)), UInt8(length & 0xff)])
  labeled.append(Data("HPKE-v1".utf8))
  labeled.append(suite)
  labeled.append(Data(label.utf8))
  labeled.append(info)
  var previous = Data()
  var output = Data()
  var counter: UInt8 = 1
  while output.count < length {
    previous = hmac(key: prk, data: previous + labeled + Data([counter]))
    output.append(previous)
    counter += 1
  }
  return output.prefix(length)
}

private func hmac(key: Data, data: Data) -> Data {
  Data(HMAC<SHA256>.authenticationCode(for: data, using: SymmetricKey(data: key)))
}

private func aesGcm(key: Data, nonce: Data, data: Data, encrypting: Bool, aad: Data) throws -> Data {
  let symmetric = SymmetricKey(data: key)
  let gcmNonce = try AES.GCM.Nonce(data: nonce)
  if encrypting {
    let sealed = try AES.GCM.seal(data, using: symmetric, nonce: gcmNonce, authenticating: aad)
    return sealed.ciphertext + sealed.tag
  }
  guard data.count >= 16 else {
    throw InvalidKeyException()
  }
  let tag = data.suffix(16)
  let cipher = data.prefix(data.count - 16)
  let box = try AES.GCM.SealedBox(nonce: gcmNonce, ciphertext: cipher, tag: tag)
  return try AES.GCM.open(box, using: symmetric, authenticating: aad)
}

private func suiteId(_ label: String, _ ids: [UInt16]) -> Data {
  var data = Data(label.utf8)
  for id in ids {
    data.append(UInt8((id >> 8) & 0xff))
    data.append(UInt8(id & 0xff))
  }
  return data
}

internal class InvalidKeyException: Exception {
  override var reason: String {
    "inbox key is invalid"
  }
}

internal class KeychainException: Exception {
  private let status: OSStatus
  init(_ status: OSStatus) {
    self.status = status
  }
  override var reason: String {
    "inbox key storage failed \(status)"
  }
}
