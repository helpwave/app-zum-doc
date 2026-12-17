package expo.modules.inboxcrypto

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.PublicKey
import java.security.spec.NamedParameterSpec
import java.security.spec.PKCS8EncodedKeySpec
import java.security.spec.XECPublicKeySpec
import javax.crypto.Cipher
import javax.crypto.KeyAgreement
import javax.crypto.KeyGenerator
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
private const val KEY_NAME = "inbox-keypair"
private const val PREFS = "inbox-keypair"
private const val WRAPPED = "wrapped"

class InboxCryptoModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("InboxCrypto")

    AsyncFunction("createKeyPair") {
      val generator = KeyPairGenerator.getInstance("X25519")
      generator.initialize(NamedParameterSpec("X25519"))
      val pair = generator.generateKeyPair()
      val publicKey = rawPublic(pair.public)
      savePrivate(pair.private.encoded)
      Base64.encodeToString(publicKey, Base64.NO_WRAP)
    }

    AsyncFunction("getPublicKey") {
      val encoded = loadPrivate() ?: return@AsyncFunction null
      val privateKey = KeyFactory.getInstance("X25519").generatePrivate(PKCS8EncodedKeySpec(encoded))
      Base64.encodeToString(rawPublic(publicFromPrivate(privateKey)), Base64.NO_WRAP)
    }

    AsyncFunction("deleteKeyPair") {
      val existed = context().getSharedPreferences(PREFS, Context.MODE_PRIVATE).contains(WRAPPED)
      context().getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().remove(WRAPPED).apply()
      val store = KeyStore.getInstance("AndroidKeyStore")
      store.load(null)
      if (store.containsAlias(KEY_NAME)) {
        store.deleteEntry(KEY_NAME)
      }
      existed
    }

    AsyncFunction("encrypt") { message: String, publicKey: String ->
      val plaintext = Base64.decode(message, Base64.DEFAULT)
      val recipient = Base64.decode(publicKey, Base64.DEFAULT)
      if (recipient.size != 32) {
        throw IllegalArgumentException("inbox public key must be 32 bytes")
      }
      val generator = KeyPairGenerator.getInstance("X25519")
      generator.initialize(NamedParameterSpec("X25519"))
      val ephemeral = generator.generateKeyPair()
      val encapsulated = rawPublic(ephemeral.public)
      val shared = sharedSecret(ephemeral.private, recipient, encapsulated, recipient)
      val scheduled = keySchedule(shared)
      val cipherText = aesGcm(scheduled.first, scheduled.second, plaintext, true)
      mapOf(
        "encapsulatedKey" to Base64.encodeToString(encapsulated, Base64.NO_WRAP),
        "cipherText" to Base64.encodeToString(cipherText, Base64.NO_WRAP),
      )
    }

    AsyncFunction("decrypt") { encapsulatedKey: String, cipherText: String ->
      val encoded = loadPrivate() ?: throw IllegalStateException("inbox key pair was not found")
      val privateKey = KeyFactory.getInstance("X25519").generatePrivate(PKCS8EncodedKeySpec(encoded))
      val recipient = rawPublic(publicFromPrivate(privateKey))
      val encapsulated = Base64.decode(encapsulatedKey, Base64.DEFAULT)
      val cipher = Base64.decode(cipherText, Base64.DEFAULT)
      val shared = sharedSecret(privateKey, encapsulated, encapsulated, recipient)
      val scheduled = keySchedule(shared)
      val plain = aesGcm(scheduled.first, scheduled.second, cipher, false)
      String(plain, Charsets.UTF_8)
    }
  }

  private fun context(): Context {
    return appContext.reactContext ?: throw IllegalStateException("inbox key storage is unavailable")
  }

  private fun savePrivate(encoded: ByteArray) {
    val wrapped = wrap(encoded)
    context().getSharedPreferences(PREFS, Context.MODE_PRIVATE)
      .edit()
      .putString(WRAPPED, Base64.encodeToString(wrapped, Base64.NO_WRAP))
      .apply()
  }

  private fun loadPrivate(): ByteArray? {
    val stored = context().getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(WRAPPED, null) ?: return null
    return unwrap(Base64.decode(stored, Base64.DEFAULT))
  }

  private fun keystoreKey(): javax.crypto.SecretKey {
    val store = KeyStore.getInstance("AndroidKeyStore")
    store.load(null)
    val existing = store.getKey(KEY_NAME, null) as? javax.crypto.SecretKey
    if (existing != null) {
      return existing
    }
    val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
    val spec = KeyGenParameterSpec.Builder(KEY_NAME, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
      .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
      .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
      .setKeySize(256)
      .build()
    generator.init(spec)
    return generator.generateKey()
  }

  private fun wrap(data: ByteArray): ByteArray {
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.ENCRYPT_MODE, keystoreKey())
    return cipher.iv + cipher.doFinal(data)
  }

  private fun unwrap(data: ByteArray): ByteArray {
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.DECRYPT_MODE, keystoreKey(), GCMParameterSpec(128, data.copyOfRange(0, 12)))
    return cipher.doFinal(data.copyOfRange(12, data.size))
  }
}

private fun publicFromPrivate(privateKey: PrivateKey): PublicKey {
  val agreement = KeyAgreement.getInstance("X25519")
  agreement.init(privateKey)
  val base = ByteArray(32)
  base[0] = 9
  agreement.doPhase(rawToPublic(base), true)
  return rawToPublic(agreement.generateSecret())
}

private fun rawPublic(key: PublicKey): ByteArray {
  val encoded = key.encoded
  return encoded.copyOfRange(encoded.size - 32, encoded.size)
}

private fun rawToPublic(raw: ByteArray): PublicKey {
  val reversed = raw.reversedArray()
  val unsigned = if (reversed[0] < 0) byteArrayOf(0) + reversed else reversed
  val spec = XECPublicKeySpec(NamedParameterSpec("X25519"), BigInteger(unsigned))
  return KeyFactory.getInstance("X25519").generatePublic(spec)
}

private fun sharedSecret(privateKey: PrivateKey, remote: ByteArray, encapsulated: ByteArray, recipient: ByteArray): ByteArray {
  val agreement = KeyAgreement.getInstance("X25519")
  agreement.init(privateKey)
  agreement.doPhase(rawToPublic(remote), true)
  val dh = agreement.generateSecret()
  val suite = suiteId("KEM", intArrayOf(0x0020))
  val extracted = labeledExtract(suite, ByteArray(0), "eae_prk", dh)
  return labeledExpand(suite, extracted, "shared_secret", encapsulated + recipient, 32)
}

private fun keySchedule(shared: ByteArray): Pair<ByteArray, ByteArray> {
  val suite = suiteId("HPKE", intArrayOf(0x0020, 0x0001, 0x0002))
  val pskIdHash = labeledExtract(suite, ByteArray(0), "psk_id_hash", ByteArray(0))
  val infoHash = labeledExtract(suite, ByteArray(0), "info_hash", ByteArray(0))
  val context = byteArrayOf(0) + pskIdHash + infoHash
  val secret = labeledExtract(suite, shared, "secret", ByteArray(0))
  return Pair(
    labeledExpand(suite, secret, "key", context, 32),
    labeledExpand(suite, secret, "base_nonce", context, 12),
  )
}

private fun labeledExtract(suite: ByteArray, salt: ByteArray, label: String, ikm: ByteArray): ByteArray {
  val used = if (salt.isEmpty()) ByteArray(32) else salt
  return hmac(used, "HPKE-v1".toByteArray() + suite + label.toByteArray() + ikm)
}

private fun labeledExpand(suite: ByteArray, prk: ByteArray, label: String, info: ByteArray, length: Int): ByteArray {
  val labeled = byteArrayOf((length shr 8).toByte(), length.toByte()) + "HPKE-v1".toByteArray() + suite + label.toByteArray() + info
  var previous = ByteArray(0)
  var output = ByteArray(0)
  var counter = 1
  while (output.size < length) {
    previous = hmac(prk, previous + labeled + byteArrayOf(counter.toByte()))
    output += previous
    counter += 1
  }
  return output.copyOf(length)
}

private fun hmac(key: ByteArray, data: ByteArray): ByteArray {
  val mac = Mac.getInstance("HmacSHA256")
  mac.init(SecretKeySpec(key, "HmacSHA256"))
  return mac.doFinal(data)
}

private fun aesGcm(key: ByteArray, nonce: ByteArray, data: ByteArray, encrypting: Boolean): ByteArray {
  val cipher = Cipher.getInstance("AES/GCM/NoPadding")
  val mode = if (encrypting) Cipher.ENCRYPT_MODE else Cipher.DECRYPT_MODE
  cipher.init(mode, SecretKeySpec(key, "AES"), GCMParameterSpec(128, nonce))
  return cipher.doFinal(data)
}

private fun suiteId(label: String, ids: IntArray): ByteArray {
  var data = label.toByteArray()
  for (id in ids) {
    data += byteArrayOf((id shr 8).toByte(), (id and 0xff).toByte())
  }
  return data
}
