import type { ApiClient } from '../api/client'
import { createMockApiClient } from '../api/mock/client'

let apiClient: ApiClient | undefined

export function setApiClient(client: ApiClient): void {
  apiClient = client
}

export function getApiClient(): ApiClient {
  apiClient ??= createMockApiClient()
  return apiClient
}
