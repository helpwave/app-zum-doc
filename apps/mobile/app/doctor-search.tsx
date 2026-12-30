import { AppBar } from "@/components/app-bar"
import { DoctorCard } from "@/components/doctor-card"
import { FilterChip } from "@/components/filter-chip"
import { FilterSearchSheet } from "@/components/filter-search-sheet"
import { QueryState } from "@/components/query-state"
import { VirtualList } from "@/components/virtual-list"
import { useAppTranslation } from "@/hooks/useAppTranslation"
import { useAzdTheme } from "@/hooks/useAzdTheme"
import { searchDirectoryOffices } from "@/lib/directory"
import { specializations, toAppLocale } from "@app-zum-doc/core/api"
import { useQuery } from "@tanstack/react-query"
import { IconButton, SearchBar, ThemedText } from "@helpwave/hightide-native/components"
import { useLocalization } from "@helpwave/hightide-native/global-contexts"
import { useDebouncer } from "@helpwave/hightide-utils/hooks"
import { useRouter, type Href } from "expo-router"
import { BriefcaseMedical, MapPin, QrCode } from "lucide-react-native"
import { useMemo, useState } from "react"
import { View } from "react-native"

export default function DoctorSearchScreen() {
  const t = useAppTranslation()
  const { theme } = useAzdTheme()
  const { locale: localizationLocale } = useLocalization()
  const locale = toAppLocale(localizationLocale)
  const router = useRouter()
  const debounceQuery = useDebouncer()
  const debounceCity = useDebouncer()
  const debounceSpecialization = useDebouncer()

  const [query, setQuery] = useState("")
  const [debouncedQuery, setDebouncedQuery] = useState("")
  const [city, setCity] = useState<{ id: string, label: string } | null>(null)
  const [specialization, setSpecialization] = useState<{
    id: string
    label: string
  } | null>(null)
  const [openSheet, setOpenSheet] = useState<"city" | "specialization" | null>(null)
  const [citySearch, setCitySearch] = useState("")
  const [debouncedCitySearch, setDebouncedCitySearch] = useState("")
  const [specializationSearch, setSpecializationSearch] = useState("")
  const [debouncedSpecializationSearch, setDebouncedSpecializationSearch] =
    useState("")

  const doctorsQuery = useQuery({
    queryKey: ["directory", "search", debouncedQuery, specialization?.id, city?.label],
    queryFn: () => searchDirectoryOffices({
      query: debouncedQuery,
      specializationId: specialization?.id,
      city: city?.label,
    }),
  })

  const doctors = doctorsQuery.data ?? []
  const cityItems = useMemo(() => {
    const label = debouncedCitySearch.trim()
    return label.length === 0 ? [] : [{ id: label, label }]
  }, [debouncedCitySearch])
  const specializationItems = useMemo(
    () => specializations(locale, debouncedSpecializationSearch),
    [debouncedSpecializationSearch, locale],
  )

  return (
    <View
      style={{
        flex: 1,
        backgroundColor: theme.colors.background.color,
      }}
    >
      <AppBar
        title={t("searchDoctor")}
        trailing={
          <IconButton
            icon={QrCode}
            size="sm"
            variant="foreground"
            color={theme.colors.surfaceInverse}
            accessibilityLabel={t("scanIdentificationCode")}
            onPress={() => {
              router.push("/scan-identification" as Href)
            }}
          />
        }
      />

      <View
        style={{
          paddingHorizontal: theme.spacing.lg,
          paddingTop: theme.spacing.lg,
          paddingBottom: theme.spacing.lg,
          gap: theme.spacing.lg,
        }}
      >
        <SearchBar
          value={query}
          placeholder={t("searchDoctorPlaceholder")}
          onValueChange={(value) => {
            const nextValue = value ?? ""
            setQuery(nextValue)
            debounceQuery(() => {
              setDebouncedQuery(nextValue)
            })
          }}
          onSearch={(value) => {
            setQuery(value)
            setDebouncedQuery(value)
          }}
        />

        <View style={{ gap: theme.spacing.md }}>
          <ThemedText
            style={{
              ...theme.typography.heading.sm,
              fontWeight: theme.fontWeights.bold,
            }}
          >
            {t("filter")}
          </ThemedText>
          <View
            style={{
              flexDirection: "row",
              flexWrap: "wrap",
              gap: theme.spacing.md,
            }}
          >
            <FilterChip
              label={city?.label ?? t("filterCity")}
              selected={city != null}
              onPress={() => {
                setOpenSheet("city")
              }}
            />
            <FilterChip
              label={specialization?.label ?? t("filterSpecialization")}
              selected={specialization != null}
              onPress={() => {
                setOpenSheet("specialization")
              }}
            />
          </View>
        </View>
      </View>

      <View style={{flex: 1}}>
        <QueryState
          isPending={doctorsQuery.isPending}
          isError={doctorsQuery.isError}
          error={doctorsQuery.error}
          onRetry={() => {
            void doctorsQuery.refetch()
          }}
          loadingLabel={t("loadingDoctorSearch")}
        >
          {doctors.length === 0 ? (
            <ThemedText
              appearance="description"
              style={{
                ...theme.typography.body.md,
                textAlign: "center",
                paddingTop: theme.spacing.xl,
              }}
            >
              {t("noSearchResults")}
            </ThemedText>
          ) : (
            <VirtualList
              data={doctors}
              keyExtractor={(item) => item.id}
              style={{ flex: 1 }}
              contentContainerStyle={{
                gap: theme.spacing.md,
                paddingHorizontal: theme.spacing.lg,
                paddingBottom: theme.spacing.md,
                alignItems: "stretch",
                justifyContent: "flex-start",
              }}
              renderItem={({ item }) => (
                <DoctorCard
                  doctor={item}
                  onPress={() => {
                    router.push({
                      pathname: "/doctor/[id]",
                      params: { id: item.id },
                    })
                  }}
                />
              )}
            />
          )}
        </QueryState>
      </View>

      <FilterSearchSheet
        visible={openSheet === "city"}
        title={t("selectCity")}
        placeholder={t("searchCity")}
        search={citySearch}
        onSearchChange={(value) => {
          setCitySearch(value)
          debounceCity(() => {
            setDebouncedCitySearch(value)
          })
        }}
        items={cityItems}
        isPending={false}
        selectedId={city?.id}
        leadingIcon={MapPin}
        onSelect={(id) => {
          const selected = cityItems.find((item) => item.id === id)
          if (selected) {
            setCity(selected)
          }
        }}
        onClear={() => {
          setCity(null)
        }}
        onClose={() => {
          setOpenSheet(null)
        }}
      />

      <FilterSearchSheet
        visible={openSheet === "specialization"}
        title={t("selectSpecialization")}
        placeholder={t("searchSpecialization")}
        search={specializationSearch}
        onSearchChange={(value) => {
          setSpecializationSearch(value)
          debounceSpecialization(() => {
            setDebouncedSpecializationSearch(value)
          })
        }}
        items={specializationItems}
        isPending={false}
        selectedId={specialization?.id}
        leadingIcon={BriefcaseMedical}
        onSelect={(id) => {
          const selected = specializationItems.find((item) => item.id === id)
          if (selected) {
            setSpecialization(selected)
          }
        }}
        onClear={() => {
          setSpecialization(null)
        }}
        onClose={() => {
          setOpenSheet(null)
        }}
      />
    </View>
  )
}
