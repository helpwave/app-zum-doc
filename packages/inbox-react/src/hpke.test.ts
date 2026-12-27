import { importPrivateKey, openMessage, sealMessage, sealWithEphemeral } from "./hpke"

function hex(value: string): Uint8Array {
  const bytes = new Uint8Array(value.length / 2)
  for (let index = 0; index < bytes.length; index += 1) {
    bytes[index] = Number.parseInt(value.slice(index * 2, index * 2 + 2), 16)
  }
  return bytes
}

function toHex(bytes: Uint8Array): string {
  return [...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("")
}

describe("hpke", () => {
  it("seals with the expected ephemeral vectors", async () => {
    const sealed = await sealWithEphemeral(
      hex("4265617574792069732074727574682c20747275746820626561757479"),
      hex("3948cfe0ad1ddb695d780e59077195da6c56506b027329794ab02bca80815c4d"),
      hex("52c4a758a802cd8b936eceea314432798d5baf2d7e9235dc084ab1b9cfa2f736"),
      hex("37fda3567bdbd628e88668c3c8d7e97d1d1253b6d4ea6d44c150f741f1bf4431"),
      hex("4f6465206f6e2061204772656369616e2055726e"),
      hex("436f756e742d30"),
      16,
      1,
    )

    expect(toHex(sealed.encapsulatedKey)).toBe("37fda3567bdbd628e88668c3c8d7e97d1d1253b6d4ea6d44c150f741f1bf4431")
    expect(toHex(sealed.sharedSecret)).toBe("fe0e18c9f024ce43799ae393c7e8fe8fce9d218875e8227b0187c04e7d2ea1fc")
    expect(toHex(sealed.key)).toBe("4531685d41d65f03dc48f6b8302c05b0")
    expect(toHex(sealed.nonce)).toBe("56d890e5accaaf011cff4b7d")
    expect(toHex(sealed.cipherText)).toBe("f938558b5d72f1a23810b4be2ab4f84331acc02fc97babc53a52ae8218a355a96d8770ac83d07bea87e13c512a")
  })

  it("opens a sealed message with the recipient key", async () => {
    const recipient = hex("3948cfe0ad1ddb695d780e59077195da6c56506b027329794ab02bca80815c4d")
    const privateKey = await importPrivateKey(hex("4612c550263fc8ad58375df3f557aac531d26850903e55a9f23f21d8534e8ac8"), recipient)
    const round = await sealMessage(hex("68656c6c6f"), recipient)
    const opened = await openMessage(privateKey, recipient, round.encapsulatedKey, round.cipherText)

    expect(toHex(opened)).toBe("68656c6c6f")
  })
})
