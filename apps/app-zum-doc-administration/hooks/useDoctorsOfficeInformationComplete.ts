import { isDoctorsOfficeInformationComplete } from '@app-zum-doc/core/api'
import { useDoctorsOffice, type UseDoctorsOfficeProps } from './useDoctorsOffice'

export function useDoctorsOfficeInformationComplete(props: UseDoctorsOfficeProps) {
  const query = useDoctorsOffice(props)
  const isComplete = query.data != null
    && isDoctorsOfficeInformationComplete(query.data)
  const isIncomplete = query.data != null && !isComplete

  return {
    ...query,
    isComplete,
    isIncomplete,
  }
}
