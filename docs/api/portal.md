# Portal API

HTTP service for one practice. Source: `services/portal`. The practice dashboard calls `POST /v1/call` with a method name and arguments. Each row below is one method on that path.

Patient clients do not call this service. They read the office from the directory and send through the inbox and the message relay. The portal is the practice side of those paths.

| Method | Header | Authorization | Path | Function |
| --- | --- | --- | --- | --- |
| GET | `Content-Type: text/plain` | Public | `/health` | Reports that the portal process is up. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `fetchPracticePatients`. Returns the patients stored for this practice. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `createPracticePatient`. Creates a patient from a first name, last name, and date of birth. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `deletePracticePatient`. Removes the patient with the given profile id. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `setPracticePatientBlocked`. Sets whether that patient is blocked. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `fetchPracticeOverview`. Returns the dashboard counts for one office, including today's appointments and open requests. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `fetchPracticeRequests`. Lists requests for one office. Kind and status narrow the list. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `fetchPracticeRequest`. Returns one request by id. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `updatePatientRequestStatus`. Moves a request to a new status when that transition is allowed. Confirming a chat request opens the channel. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `fetchDoctorsOffice`. Returns the office profile for a locale. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `updateDoctorsOffice`. Updates the office profile, including address, opening hours, and services. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `fetchSpecializations`. Returns the specialization list for a locale. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `fetchPracticeOnboardingStatus`. Reports whether the office profile and the practice public key are present. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `fetchPracticeEncryptionData`. Returns the practice public key stored during onboarding. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `fetchPracticeMyData`. Returns the practice name and address. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `uploadPracticePublicKey`. Stores the practice public key and reports the onboarding flags. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `completePracticeOnboarding`. Saves the office name, address, and specializations and marks the office as set up. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `fetchPracticeConversations`. Returns the practice conversation list. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `fetchPracticeConversation`. Returns one conversation by id. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `fetchPracticeMessages`. Returns the messages stored for one conversation. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `markPracticeConversationRead`. Clears the unread count on that conversation. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/call` | `sendPracticeMessage`. Appends an outgoing message to a conversation and queues it for the patient. |
| GET | `Content-Type: application/json` | SelfManaged | `/v1/devices/{device}/welcome` | Returns the group welcome for a device whose request is already confirmed. |
| GET | `Content-Type: application/json` | SelfManaged | `/v1/groups/{group}/items` | Returns sealed items for that group after an optional cursor. |
| POST | `Content-Type: application/json` | SelfManaged | `/v1/groups/{group}/items` | Accepts one sealed message for that group. |

When `APP_ENV` is `development`, every response also includes these headers. Each header is sent on its own.

| Method | Header |
| --- | --- |
| OPTIONS | `Access-Control-Allow-Origin: *` |
| OPTIONS | `Access-Control-Allow-Methods: GET, POST, OPTIONS` |
| OPTIONS | `Access-Control-Allow-Headers: content-type` |
