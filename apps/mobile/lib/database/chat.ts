import { desc, eq } from "drizzle-orm"
import type { ConversationPreview, TextMessage } from "@app-zum-doc/core/api"
import { getDatabase } from "@/lib/database/client"
import { decodeJson, encodeJson } from "@/lib/database/json"
import { conversationMessages, conversations } from "@/lib/database/schema"

export async function saveConversationPreview(preview: ConversationPreview): Promise<void> {
  const database = await getDatabase()
  const position = preview.lastMessage.time.getTime()
  await database
    .insert(conversations)
    .values({ id: preview.id, position, body: encodeJson(preview) })
    .onConflictDoUpdate({
      target: conversations.id,
      set: { position, body: encodeJson(preview) },
    })
}

export async function saveConversation(
  preview: ConversationPreview,
  messages: TextMessage[],
): Promise<void> {
  await saveConversationPreview(preview)
  const database = await getDatabase()
  await database
    .insert(conversationMessages)
    .values({ conversationId: preview.id, body: encodeJson(messages) })
    .onConflictDoUpdate({
      target: conversationMessages.conversationId,
      set: { body: encodeJson(messages) },
    })
}

export async function readConversations(): Promise<ConversationPreview[]> {
  const database = await getDatabase()
  const rows = await database.select().from(conversations).orderBy(desc(conversations.position))
  return rows.map((row) => decodeJson<ConversationPreview>(row.body))
}

export async function readConversationMessages(conversationId: string): Promise<TextMessage[]> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(conversationMessages)
    .where(eq(conversationMessages.conversationId, conversationId))
    .limit(1)
  const row = rows[0]
  return row === undefined ? [] : decodeJson<TextMessage[]>(row.body)
}
