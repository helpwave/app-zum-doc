# Portal API

HTTP service for one practice. Source: `services/portal`. Request bodies and return values are JSON. The practice dashboard calls `POST /v1/call` with a method name and arguments. Each row below is one method on that path.

Patient clients do not call this service. They read the office from the directory and send through the inbox and the message relay. The portal is the practice side of those paths.

| Method | Authorization | Path | Function | Body | Return |
| --- | --- | --- | --- | --- | --- |
| GET | Public | `/health` | Reports that the portal process is up. | — | `Health` |
| POST | SelfManaged | `/v1/call` | `fetchPracticePatients`. Returns the patients stored for this practice. | — | `PracticePatients` |
| POST | SelfManaged | `/v1/call` | `createPracticePatient`. Creates a patient from a first name, last name, and date of birth. The stored patient includes an identification record with that personal information. | `NewPracticePatient` | `PracticePatient` |
| POST | SelfManaged | `/v1/call` | `createPatientIdentificationCode`. Creates a timed identification code for a patient. Duration is `15min`, `6h`, or `1day`. The code is stored until it expires or is used. | `NewPatientIdentificationCode` | `PatientIdentificationCode` |
| POST | SelfManaged | `/v1/call` | `deletePracticePatient`. Removes the patient with the given profile id. | `PracticePatientId` | — |
| POST | SelfManaged | `/v1/call` | `setPracticePatientBlocked`. Sets whether that patient is blocked. | `PracticePatientBlock` | `PracticePatient` |
| POST | SelfManaged | `/v1/call` | `fetchPracticeOverview`. Returns the dashboard counts for one office, including today's appointments and open requests. | `PracticeOverviewQuery` | `PracticeOverview` |
| POST | SelfManaged | `/v1/call` | `fetchPracticeRequests`. Lists requests for one office. Kind and status narrow the list. | `PracticeRequestFilter` | `PracticeRequests` |
| POST | SelfManaged | `/v1/call` | `fetchPracticeRequest`. Returns one request by id. | `PracticeRequestId` | `PracticeRequest` |
| POST | SelfManaged | `/v1/call` | `updatePatientRequestStatus`. Moves a request to a new status when that transition is allowed. Confirming a chat request opens the channel. A chat request may be confirmed with a patient profile id, with `new` to create a patient from the given personal information, or without a profile id to leave the chat unassociated. | `PatientRequestStatus` | `PracticeRequest` |
| POST | SelfManaged | `/v1/call` | `fetchDoctorsOffice`. Returns the office profile. | `DoctorsOfficeId` | `DoctorsOffice` |
| POST | SelfManaged | `/v1/call` | `updateDoctorsOffice`. Updates the office profile, including address, opening hours, and services. | `DoctorsOfficeUpdate` | `DoctorsOffice` |
| POST | SelfManaged | `/v1/call` | `fetchSpecializations`. Returns the specialization list. Optional search matches id or the English fallback label. | `SpecializationQuery` | `Specializations` |
| POST | SelfManaged | `/v1/call` | `fetchPracticeOnboardingStatus`. Reports whether the office profile and the practice public key are present. | — | `PracticeOnboardingStatus` |
| POST | SelfManaged | `/v1/call` | `fetchPracticeEncryptionData`. Returns the practice public key stored during onboarding. | — | `PracticeEncryptionData` |
| POST | SelfManaged | `/v1/call` | `fetchPracticeMyData`. Returns the practice name, address, and directory doctor id. | — | `PracticeMyData` |
| POST | SelfManaged | `/v1/call` | `uploadPracticePublicKey`. Stores the practice public key and reports the onboarding flags. | `PracticePublicKey` | `PracticeOnboardingStatus` |
| POST | SelfManaged | `/v1/call` | `completePracticeOnboarding`. Saves the office name, address, and specializations and marks the office as set up. | `PracticeOnboarding` | `DoctorsOffice` |
| POST | SelfManaged | `/v1/call` | `fetchPracticeConversations`. Returns the practice conversation list. | — | `PracticeConversations` |
| POST | SelfManaged | `/v1/call` | `fetchPracticeConversation`. Returns one conversation by id. | `PracticeConversationId` | `PracticeConversation` |
| POST | SelfManaged | `/v1/call` | `fetchPracticeMessages`. Returns the last 50 non-acknowledgement messages for one conversation, plus outgoing rows that are still waiting for a relay sequence number. | `PracticeConversationId` | `PracticeMessages` |
| POST | SelfManaged | `/v1/call` | `markPracticeConversationRead`. Clears the unread count on that conversation. | `PracticeConversationId` | `PracticeConversations` |
| POST | SelfManaged | `/v1/call` | `sendPracticeMessage`. Queues an outgoing message until the relay assigns a sequence number, then stores it in the conversation tables. | `PracticeMessageSend` | `PracticeMessages` |
| GET | SelfManaged | `/v1/devices/{device}/welcome` | Returns the group welcome for a device whose request is already confirmed. | — | `GroupWelcome` |
| GET | SelfManaged | `/v1/groups/{group}/items` | Returns sealed items for that group after an optional cursor. | — | `GroupItems` |
| POST | SelfManaged | `/v1/groups/{group}/items` | Accepts one sealed message for that group. | `GroupItem` | `GroupItemResult` |

## Types

### Health

### PracticePatients

### NewPracticePatient

### PracticePatient

Each patient includes `identification.personalInformation` with first name, last name, and birth date.

### NewPatientIdentificationCode

### PatientIdentificationCode

### PracticePatientId

### PracticePatientBlock

### PracticeOverviewQuery

### PracticeOverview

### PracticeRequestFilter

### PracticeRequests

### PracticeRequestId

### PracticeRequest

A chat request includes `identification`, the patient `userId`, and the requesting `deviceId`. The portal drops a pairing request that has neither personal information nor a patient code. A usable patient code confirms the chat and associates that patient. Otherwise the request stays open for staff review. After accept, the portal verifies the patient KeyPackage credential chain, role, user id, and MLS key, adds the patient user as the group member, and posts one welcome for the requesting device. Chat, acknowledgements, and appointment commands stay MLS application payloads.

### PatientRequestStatus

### DoctorsOfficeId

### DoctorsOffice

### DoctorsOfficeUpdate

### SpecializationQuery

### Specializations

### PracticeOnboardingStatus

### PracticeEncryptionData

### PracticeMyData

### PracticePublicKey

### PracticeOnboarding

### PracticeConversations

### PracticeConversationId

### PracticeConversation

### PracticeMessages

The thread is read from `messages_metadata` joined to the typed message tables. Acknowledgement rows are omitted. Rows are ordered by local `received_at`. Pending outgoing text is included with status `sending`. After both members acknowledge a range, outgoing rows in that range use `received` or `read`.

### PracticeMessageSend

### GroupWelcome

### GroupItems

### GroupItem

### GroupItemResult

When `APP_ENV` is `development`, every response also allows any origin, the methods GET, POST, and OPTIONS, and the `content-type` header.
