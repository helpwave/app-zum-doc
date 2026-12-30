import type { HighConfidentialityStore } from "@app-zum-doc/message-layer-security-core"
import { decodeBase64, encodeBase64 } from "./bytes"

export type RecordRows = {
  get(key: string): Promise<string | null>,
  put(key: string, value: string): Promise<void>,
  delete(key: string): Promise<void>,
  list(prefix: string): Promise<string[]>,
}

function exclusive(): <T>(job: () => Promise<T>) => Promise<T> {
  let chain = Promise.resolve()
  return (job) => {
    const run = chain.then(job, job)
    chain = run.then(() => undefined, () => undefined)
    return run
  }
}

export function createRecordDataStore(rows: RecordRows): HighConfidentialityStore {
  const run = exclusive()
  return {
    get(key) {
      return run(async () => {
        const value = await rows.get(key)
        return value === null ? null : decodeBase64(value)
      })
    },
    put(key, value) {
      return run(async () => {
        await rows.put(key, encodeBase64(value))
      })
    },
    delete(key) {
      return run(async () => {
        await rows.delete(key)
      })
    },
    list(prefix) {
      return run(async () => rows.list(prefix))
    },
  }
}
