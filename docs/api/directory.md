# Directory API

HTTP service. Source: `services/directory`.

| Method | Header | Authorization | Path | Function |
| --- | --- | --- | --- | --- |
| GET | `Content-Type: text/plain` | Public | `/health` | Reports that the directory process is up. |
| POST | `Content-Type: application/json` | Portal | `/v1/practices` | Registers or updates one practice. The body is the practice id, name, address, and inbox public key. |
| GET | `Content-Type: application/json` | Public | `/v1/practices/{id}` | Returns that practice. The browser frame uses this to load the one office embedded on a website. |
| GET | `Content-Type: application/json` | Public | `/v1/search` | Searches practices by name. `q` is required. `page` and `pageSize` select the page. |

When `APP_ENV` is `development`, every response also includes these headers. Each header is sent on its own.

| Method | Header |
| --- | --- |
| OPTIONS | `Access-Control-Allow-Origin: *` |
| OPTIONS | `Access-Control-Allow-Methods: GET, POST, OPTIONS` |
| OPTIONS | `Access-Control-Allow-Headers: content-type` |
