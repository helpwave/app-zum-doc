import { createPortalApiClient } from '@app-zum-doc/utils/api'
import { setApiClient } from '@app-zum-doc/utils/hooks'

function portalBaseUrl(): string {
  if (typeof window === 'undefined') {
    return process.env.PORTAL_URL
      ?? process.env.NEXT_PUBLIC_PORTAL_URL
      ?? 'http://127.0.0.1:7401'
  }
  return process.env.NEXT_PUBLIC_PORTAL_URL ?? 'http://127.0.0.1:7401'
}

setApiClient(createPortalApiClient(portalBaseUrl()))
