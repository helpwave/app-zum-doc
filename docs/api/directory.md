# Directory API

HTTP service. Source: `services/directory`. Request bodies and return values are JSON.

| Method | Authorization | Path | Function | Body | Return |
| --- | --- | --- | --- | --- | --- |
| GET | Public | `/health` | Reports that the directory process is up. | — | `Health` |
| POST | Portal | `/v1/practices` | Registers a new practice. | `Practice` | `Practice` |
| PUT     | Portal       | `/v1/practices/{id}/rollover`                | Updates an existing practice                                   | `Practice`           | `Practice`           |
| GET | Public | `/v1/practices/{id}` | Returns that practice. The browser frame uses this to load the one office embedded on a website. | — | `Practice` |
| GET | Public | `/v1/search` | Searches practices by name. `q` is required. `page` and `pageSize` select the page. | — | `SearchPage` |

## Types

### Health

### Practice

`inboxPk` is the 32-byte X25519 public key as 64 hex characters. `inboxKeyId` is the id of that key. Registration rejects an empty id.

### SearchPage

When `APP_ENV` is `development`, every response also allows any origin, the methods GET, POST, and OPTIONS, and the `content-type` header.
