import { AppStack } from "@/components/app-stack"
import { useOfficeConversations } from "@/hooks/useOfficeChat"
import { HightideGate } from "@/components/hightide-gate"
import { queryClient } from "@/lib/query-client"
import "@/styles/web-font"
import { azdSupportedThemes } from "@/theme/azd-theme"
import { appZumDocTranslation } from "@app-zum-doc/core/i18n"
import { HightideProvider } from "@helpwave/hightide-native/global-contexts"
import { QueryClientProvider } from "@tanstack/react-query"
import { SafeAreaProvider } from "react-native-safe-area-context"

function RelayMessagePoll() {
  useOfficeConversations()
  return null
}

export default function RootLayout() {
  return (
    <QueryClientProvider client={queryClient}>
      <RelayMessagePoll />
      <HightideProvider
        theme={{
          supportedThemes: azdSupportedThemes,
          fallbackTheme: "light",
        }}
        translation={{ translation: appZumDocTranslation }}
      >
        <SafeAreaProvider>
          <HightideGate>
            <AppStack />
          </HightideGate>
        </SafeAreaProvider>
      </HightideProvider>
    </QueryClientProvider>
  )
}
