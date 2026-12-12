# Medication search API

HTTP service. Source: `services/medical-product-search`. The same handler answers the path with and without a trailing slash. Return values are CBOR.

| Method | Authorization | Path | Function | Body | Return |
| --- | --- | --- | --- | --- | --- |
| GET | Public | `/search/name` | Returns one page of products whose name matches `q`. `page` selects the page. `hasMore` is true when another page exists. | — | `NameSearch` |
| GET | Public | `/search/pzn` | Returns the product for an exact PZN. An unknown PZN comes back with no result. | — | `PznSearch` |

## Types

### NameSearch

### PznSearch

When `APP_ENV` is `development`, every response also allows any origin, the methods GET, POST, and OPTIONS, and the `content-type` header.
