import { useQuery } from '@tanstack/react-query'
import type { AppLocale, DoctorsOffice } from '@app-zum-doc/core/api'
import { portalBaseUrl } from '@/lib/portal'
import * as portal from '@app-zum-doc/portal-api'
import { assertNotUndefined, type QueryHookOptions, withEnabled } from './queryHook'
import { doctorsOfficeKeys } from './queryKeys'

type UseDoctorsOfficeParameters = {
  id: string,
  locale: AppLocale,
}
export type UseDoctorsOfficeProps = QueryHookOptions<UseDoctorsOfficeParameters, DoctorsOffice>

export function useDoctorsOffice({
  parameters,
  enabled,
  ...options
}: UseDoctorsOfficeProps) {
  return useQuery({
    ...options,
    queryKey: doctorsOfficeKeys.detail(parameters),
    queryFn: () => portal.fetchDoctorsOffice(portalBaseUrl(), assertNotUndefined(parameters)),
    enabled: withEnabled(
      parameters !== undefined,
      enabled
    ),
  })
}
