# Medication search API

HTTP service. Source: `services/medical-product-search`. The same handler answers the path with and without a trailing slash.

| Method | Header | Authorization | Path | Function |
| --- | --- | --- | --- | --- |
| GET | `Content-Type: application/json` | Public | `/search/name` | Returns one page of products whose name matches `q`. `page` selects the page. `hasMore` is true when another page exists. |
| GET | `Content-Type: application/json` | Public | `/search/pzn` | Returns the product for an exact PZN. An unknown PZN comes back with no result. |

When `APP_ENV` is `development`, every response also includes these headers. Each header is sent on its own.

| Method | Header |
| --- | --- |
| OPTIONS | `Access-Control-Allow-Origin: *` |
| OPTIONS | `Access-Control-Allow-Methods: GET, POST, OPTIONS` |
| OPTIONS | `Access-Control-Allow-Headers: content-type` |
