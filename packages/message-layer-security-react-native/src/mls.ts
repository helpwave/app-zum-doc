import init, { type InitOutput } from "./generated/patient_mls.js"
import { patientMlsWasm } from "./generated/patient_mls_bytes"

let output: InitOutput | null = null

export async function loadPatientMls(): Promise<void> {
  if (output !== null) {
    return
  }
  output = await init({ module_or_path: decodeBase64(patientMlsWasm) })
}

export function mlsCall(request: Uint8Array): Uint8Array {
  if (output === null) {
    throw new Error("message layer security is not loaded")
  }
  const entropy = new Uint8Array(512 * 1024)
  for (let offset = 0; offset < entropy.length; offset += 65536) {
    crypto.getRandomValues(entropy.subarray(offset, offset + 65536))
  }
  const entropyPtr = output.mls_alloc(entropy.length)
  new Uint8Array(output.memory.buffer).set(entropy, entropyPtr)
  output.mls_entropy(entropyPtr, entropy.length)
  const ptr = output.mls_alloc(request.length)
  new Uint8Array(output.memory.buffer).set(request, ptr)
  const packed = output.mls_call(ptr, request.length)
  const outLen = Number(packed >> 32n)
  const outPtr = Number(packed & 0xffffffffn)
  return new Uint8Array(output.memory.buffer).slice(outPtr, outPtr + outLen)
}

function decodeBase64(value: string): Uint8Array {
  const text = atob(value)
  const bytes = new Uint8Array(text.length)
  for (let index = 0; index < text.length; index += 1) {
    bytes[index] = text.charCodeAt(index)
  }
  return bytes
}
