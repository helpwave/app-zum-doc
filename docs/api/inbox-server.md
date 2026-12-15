# Inbox server API

HTTP service. Source: `services/inbox-server`. Callers address an inbox by its id. The server stores ciphertext and does not read it. Request bodies and return values are CBOR.

| Method | Authorization | Path | Function | Body | Return |
| --- | --- | --- | --- | --- | --- |
| GET | Public | `/health` | Reports that the inbox process is up. | — | `Health` |
| POST | Public | `/v1/inboxes/{inbox}/messages` | Stores one sealed message for that inbox and notifies live subscribers. The app and the browser frame use this path. | `InboxPost` | `InboxMessage` |
| GET | Portal | `/v1/inboxes/{inbox}/messages` | Lists messages in that inbox. `fromId` skips already seen ids. `pageSize` limits the page. | — | `MessagePage` |
| GET | Portal | `/v1/inboxes/{inbox}/messages/{id}` | Returns one stored message by id. | — | `InboxMessage` |
| POST | Portal | `/v1/inboxes/{inbox}/read` | Marks messages in that inbox up to the given id as read. | `InboxRead` | `ReadReceipt` |
| GET | Portal | `/v1/inboxes/{inbox}/subscribe` | Opens a stream of messages for that inbox. `fromId` replays messages after that id first. | — | `InboxMessage` |

## Types

### Health

### InboxPost

### InboxMessage

### MessagePage

### InboxRead

### ReadReceipt

When `APP_ENV` is `development`, every response also allows any origin, the methods GET, POST, and OPTIONS, and the `content-type` header.
