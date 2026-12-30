import { useAzdTheme } from "@/hooks/useAzdTheme"
import { Divider, ThemedIcon, ThemedText } from "@helpwave/hightide-native/components"
import { TriangleAlert } from "lucide-react-native"
import { View } from "react-native"

export type KeyValueRow = {
  key: string
  value: string
  missing?: boolean
}

export function KeyValueTable({
  rows,
}: {
  rows: KeyValueRow[]
}) {
  const { theme } = useAzdTheme()

  return (
    <View>
      {rows.map((row, index) => (
        <View key={row.key}>
          {index > 0 ? <Divider /> : null}
          <View
            style={{
              flexDirection: "row",
              justifyContent: "space-between",
              alignItems: "center",
              paddingVertical: theme.spacing.md,
              gap: theme.spacing.md,
            }}
          >
            <ThemedText
              appearance="description"
              style={theme.typography.body.md}
            >
              {row.key}
            </ThemedText>
            {row.missing ? (
              <View
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  gap: theme.spacing.sm,
                  flexShrink: 1,
                }}
              >
                <ThemedIcon
                  icon={TriangleAlert}
                  color={theme.colors.negative.color}
                />
                <ThemedText
                  style={{
                    ...theme.typography.body.md,
                    fontWeight: theme.fontWeights.semibold,
                    color: theme.colors.negative.color,
                  }}
                >
                  {row.value}
                </ThemedText>
              </View>
            ) : (
              <ThemedText
                style={{
                  ...theme.typography.body.md,
                  fontWeight: theme.fontWeights.semibold,
                  flexShrink: 1,
                  textAlign: "right",
                }}
              >
                {row.value}
              </ThemedText>
            )}
          </View>
        </View>
      ))}
    </View>
  )
}
