import { useQuery } from '@tanstack/react-query'
import type { AppLocale, SearchSpecialization } from '@app-zum-doc/core/api'
import { portalBaseUrl } from '@/lib/portal'
import * as portal from '@app-zum-doc/portal-api'
import { assertNotUndefined, type QueryHookOptions } from './queryHook'
import { specializationKeys } from './queryKeys'

type UseSpecializationsParameter = {
  search: string,
  locale: AppLocale,
}
type UseSpecializationsProps = QueryHookOptions<UseSpecializationsParameter, SearchSpecialization[]>

export function useSpecializations({
  parameters,
  ...options
}: UseSpecializationsProps) {
  return useQuery({
    ...options,
    queryKey: specializationKeys.list(parameters),
    queryFn: () => portal.fetchSpecializations(portalBaseUrl(), assertNotUndefined(parameters)),
  })
}
