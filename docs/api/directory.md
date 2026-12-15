# Directory API

HTTP service. Source: `services/directory`. Request bodies and return values are CBOR.

| Method | Authorization | Path | Function | Body | Return |
| --- | --- | --- | --- | --- | --- |
| GET | Public | `/health` | Reports that the directory process is up. | — | `Health` |
| POST | Portal | `/v1/practices` | Registers or updates one practice. | `Practice` | `Practice` |
| GET | Public | `/v1/practices/{id}` | Returns that practice. The browser frame uses this to load the one office embedded on a website. | — | `Practice` |
| GET | Public | `/v1/search` | Searches practices by name. `q` is required. `page` and `pageSize` select the page. | — | `SearchPage` |

## Types

### Health

### Practice

### SearchPage

When `APP_ENV` is `development`, every response also allows any origin, the methods GET, POST, and OPTIONS, and the `content-type` header.
