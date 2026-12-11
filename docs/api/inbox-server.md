# Inbox server API

HTTP service. Source: `services/inbox-server`. Callers address an inbox by its id. The server stores ciphertext and does not read it.

| Method | Header | Authorization | Path | Function |
| --- | --- | --- | --- | --- |
| GET | `Content-Type: text/plain` | Public | `/health` | Reports that the inbox process is up. |
| POST | `Content-Type: application/json` | Public | `/v1/inboxes/{inbox}/messages` | Stores one sealed message for that inbox and notifies live subscribers. The app and the browser frame use this path. |
| GET | `Content-Type: application/json` | Portal | `/v1/inboxes/{inbox}/messages` | Lists messages in that inbox. `fromId` skips already seen ids. `pageSize` limits the page. |
| GET | `Content-Type: application/json` | Portal | `/v1/inboxes/{inbox}/messages/{id}` | Returns one stored message by id. |
| POST | `Content-Type: application/json` | Portal | `/v1/inboxes/{inbox}/read` | Marks messages in that inbox up to the given id as read. |
| GET | `Content-Type: text/event-stream` | Portal | `/v1/inboxes/{inbox}/subscribe` | Opens a server-sent event stream of messages for that inbox. `fromId` replays messages after that id first. |

When `APP_ENV` is `development`, every response also includes these headers. Each header is sent on its own.

| Method | Header |
| --- | --- |
| OPTIONS | `Access-Control-Allow-Origin: *` |
| OPTIONS | `Access-Control-Allow-Methods: GET, POST, OPTIONS` |
| OPTIONS | `Access-Control-Allow-Headers: content-type` |
