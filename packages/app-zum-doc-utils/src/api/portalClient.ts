import type { ApiClient } from './client'
import { parsePortalJson, serializePortalJson } from './portalJson'

type PortalSuccess<T> = {
  data: T,
}

type PortalFailure = {
  error: string,
}

function withTrailingSlash(baseUrl: string): string {
  return baseUrl.endsWith('/') ? baseUrl : `${baseUrl}/`
}

function isSuccess<T>(body: PortalSuccess<T> | PortalFailure): body is PortalSuccess<T> {
  return !('error' in body)
}

async function callPortal<T>(
  endpoint: URL,
  method: string,
  args: unknown[]
): Promise<T> {
  let response: Response
  try {
    response = await fetch(endpoint, {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
      },
      body: serializePortalJson({ method, args }),
    })
  } catch {
    throw new Error('Praxisportal ist nicht erreichbar.')
  }
  let body: PortalSuccess<T> | PortalFailure
  try {
    body = parsePortalJson<PortalSuccess<T> | PortalFailure>(await response.text())
  } catch {
    throw new Error('Praxisportal-Anfrage fehlgeschlagen.')
  }
  if (!response.ok || !isSuccess(body)) {
    const message = 'error' in body ? body.error : 'Praxisportal-Anfrage fehlgeschlagen.'
    throw new Error(message)
  }
  return body.data
}

export function createPortalApiClient(baseUrl: string): ApiClient {
  const endpoint = new URL('/v1/call', withTrailingSlash(baseUrl))
  return new Proxy({} as ApiClient, {
    get(_target, property: string | symbol) {
      if (typeof property !== 'string' || property === 'then') {
        return undefined
      }
      return (...args: unknown[]) => callPortal(endpoint, property, args)
    },
  })
}
