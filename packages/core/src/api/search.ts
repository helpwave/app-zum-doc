import type { AppLocale } from './enums'

export type SearchCity = {
  id: string,
  label: string,
}

export type SearchSpecialization = {
  id: string,
  label: string,
}

export type DoctorSearchFilters = {
  query?: string,
  cityId?: string,
  specializationId?: string,
  locale: AppLocale,
}
