import {
  AzdAvatarImage,
  contactAvatarImage,
} from "@/components/azd-avatar-image"
import { ChatMessageItem } from "@/components/chat-message-item"
import { Composer } from "@/components/composer"
import { QueryState } from "@/components/query-state"
import { useAzdTheme } from "@/hooks/useAzdTheme"
import { useConversationList } from "@/hooks/useConversationList"
import { resolveDirectoryDoctorId } from "@/lib/directory"
import { useGroupChat } from "@/hooks/useGroupChat"
import { useKeyBoard } from "@/hooks/useKeyBoardIsVisible"
import {
  ChatMessageList,
  ChatThreadHeader,
  IconButton
} from "@helpwave/hightide-native/components"
import { useLocalSearchParams, useRouter } from "expo-router"
import { ChevronLeft, Phone } from "lucide-react-native"
import { useState } from "react"
import { KeyboardAvoidingView, Platform, View } from "react-native"
import { useSafeAreaInsets } from "react-native-safe-area-context"
import { useAppTranslation } from "../../hooks/useAppTranslation"

export default function ChatThreadScreen() {
  const t = useAppTranslation()
  const { theme } = useAzdTheme()
  const { id } = useLocalSearchParams<{ id: string }>()
  const conversationId = typeof id === "string" ? id : ""
  const insets = useSafeAreaInsets()
  const router = useRouter()
  const [isSending, setIsSending] = useState(false)
  const [sendError, setSendError] = useState<string | null>(null)
  const conversationList = useConversationList()
  const groupChat = useGroupChat(conversationId)

  const refetch = () => {
    void groupChat.reload()
    void conversationList.reload()
  }

  const user = conversationList.conversations.find((item) => item.id === conversationId)?.user
  const doctorId = user?.id ?? ""
  const { isVisible: isKeyboardVisible } = useKeyBoard()

  return (
    <KeyboardAvoidingView
      style={{
        flex: 1,
      }}
      behavior={Platform.OS === "ios" ? "padding" : isKeyboardVisible ? "height" : undefined}
    >
      <View
        style={{
          paddingTop: insets.top,
          backgroundColor: theme.colors.surface.color,
        }}
      >
        <ChatThreadHeader
          leftActions={
            <IconButton
              accessibilityLabel={t("back")}
              icon={ChevronLeft}
              size="md"
              variant="foreground"
              color={theme.colors.surfaceInverse}
              onPress={() => router.back()}
            />
          }
          avatar={
            user ? ({
              name: user.name,
              image: contactAvatarImage(user.imageUri, user.name),
              ImageComponent: AzdAvatarImage,
            }) : undefined
          }
          title={user?.name ?? t("tabChats")}
          subtitle={user ? t("practice") : undefined}
          disabled={user == null}
          onPress={() => {
            if (user == null) {
              return
            }
            void resolveDirectoryDoctorId(doctorId, user.name).then((id) => {
              if (id == null) {
                return
              }
              router.push({
                pathname: "/doctor/[id]",
                params: { id },
              })
            })
          }}
          rightActions={
            <IconButton
              accessibilityLabel={t("call")}
              icon={Phone}
              size="md"
              variant="foreground"
            />
          }
        />
      </View>

      <QueryState
        isPending={groupChat.isPending}
        isError={groupChat.isError}
        error={groupChat.error}
        onRetry={refetch}
        loadingLabel={t("loadingMessages")}
      >
        <ChatMessageList style={{ flex: 1 }}>
          {groupChat.messages.map((item) => (
            <ChatMessageItem
              key={item.id}
              message={item}
            />
          ))}
        </ChatMessageList>
        <Composer
          placeholder={t("messagePlaceholder")}
          onSend={(text) => {
            setIsSending(true)
            setSendError(null)
            void groupChat.send(text).then(
              () => {
                setIsSending(false)
              },
              (caught: unknown) => {
                setIsSending(false)
                setSendError(caught instanceof Error ? caught.message : t("errorUnknown"))
              },
            )
          }}
          isSending={isSending}
          errorMessage={sendError}
          style={{paddingBottom: isKeyboardVisible ? theme.padding.xl : insets.bottom + theme.padding.md }}
        />
      </QueryState>
    </KeyboardAvoidingView>
  )
}
