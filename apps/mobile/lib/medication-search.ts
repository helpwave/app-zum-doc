import { searchMedicationByPzn, searchMedications } from "@app-zum-doc/medication-search-api"

export function medicationSearchUrl(): string {
  const value = process.env.EXPO_PUBLIC_MEDICAL_PRODUCT_SEARCH_URL
  if (typeof value === "string" && value.trim().length > 0) {
    return value.trim()
  }
  return "http://127.0.0.1:8080"
}

export function searchMedicationCatalog(params: { search?: string, page?: number }) {
  return searchMedications(medicationSearchUrl(), params)
}

export function searchMedicationCatalogByPzn(pzn: string) {
  return searchMedicationByPzn(medicationSearchUrl(), pzn)
}

export function isMedicationSearchUnavailable(error: unknown): boolean {
  return error instanceof Error && error.message === "Medikamentensuche ist nicht erreichbar."
}
