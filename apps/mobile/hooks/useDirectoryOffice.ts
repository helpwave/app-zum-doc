import { fetchDirectoryOffice } from "@/lib/directory"
import type { DoctorsOffice } from "@app-zum-doc/core/api"
import { useMyDoctors } from "@/hooks/useLocalRecords"
import { useQuery } from "@tanstack/react-query"

export function useDirectoryOffice(id: string | null) {
  return useQuery({
    queryKey: ["directory", "practice", id],
    enabled: id !== null && id.length > 0,
    queryFn: () => fetchDirectoryOffice(id ?? ""),
  })
}

export function useSavedDirectoryOffices() {
  const myDoctors = useMyDoctors()
  const ids = myDoctors.data?.doctorIds ?? []
  const offices = useQuery({
    queryKey: ["directory", "saved", ids],
    enabled: myDoctors.isSuccess,
    queryFn: async (): Promise<DoctorsOffice[]> => {
      const loaded = await Promise.all(ids.map((id) => fetchDirectoryOffice(id).catch(() => null)))
      return loaded.filter((office): office is DoctorsOffice => office !== null)
    },
  })
  return {
    ...offices,
    isPending: myDoctors.isPending || offices.isPending,
    isError: myDoctors.isError || offices.isError,
    error: myDoctors.error ?? offices.error,
    refetch: async () => {
      await myDoctors.refetch()
      await offices.refetch()
    },
  }
}
