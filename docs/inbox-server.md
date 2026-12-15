# Inbox server

The inbox server is the mailbox for sealed messages addressed to a practice. Source lives in `services/inbox-server`. It is a service with its own Postgres database.

## Purpose

A patient can reach a practice before an approved way of communication exists. The server stores the ciphertext and tells the practice that something arrived.

- A message is posted to an inbox id as opaque ciphertext.
- The practice can list messages, read one by id, and mark messages read.
- A subscriber on that inbox is notified when a new message is stored.
- The server records when it received the message. It does not decrypt it.

## How it fits

The [App zum Doc app](app-zum-doc-app.md) posts its first sealed contact here. The [browser frame](app-zum-doc-browser-frame.md) posts its one-off website request here. Both use the practice id and inbox public key from the [directory](directory.md). The [portal](portal.md) watches its own inbox, opens the message with the practice key, and turns it into patients, requests, and chat the [practice dashboard](practice-dashboard.md) can show. Later conversation from the app uses the [message relay](message-relay.md) instead of this mailbox. The frame does not continue into that conversation.
