# App zum Doc browser frame

The browser frame is an iframe a doctor's office embeds in its own website. A visitor stays on that site and sends one request to that office. It is not the [App zum Doc app](app-zum-doc-app.md) and it does not open a patient account.

The frame does not communicate with the [portal](portal.md). It reads that one office from the [directory](directory.md) and sends the request to the office through the [inbox server](inbox-server.md).

## Purpose

The office website offers a request without asking the patient to install the app or prove who they are.

- The embed is tied to one office. The frame loads that office's name, address, and inbox public key from the directory.
- The patient submits a single request. There is no login, no device key, and no check that the person is already a patient of the office.
- The only identification on the request is the patient's full name, email address, and date of birth.
- The request is one-off. The frame does not start a conversation on the [message relay](message-relay.md) and does not keep a session after the message is sent.

## How it fits

The website places the iframe and tells it which office to load. The frame reads that office from the directory, shows the office information, and collects the request plus the three identity fields. It seals the message for the office inbox and posts the ciphertext to the inbox server. The office [portal](portal.md) picks the message up from that inbox and shows it in the [practice dashboard](practice-dashboard.md). The frame never calls the portal.
