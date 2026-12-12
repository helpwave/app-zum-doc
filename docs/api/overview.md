# API overview

Edges show who calls whom. Each arrow is one direction, with no route and no method. They do not describe the message body.

Every request body and return value is CBOR.

Authorization in the service pages is one of:

- **Public** — any caller may use the path.
- **Portal** — only the portal calls the path.
- **SelfManaged** — the service decides from the resource itself, with no other service issuing a credential.

```mermaid
flowchart LR
  app[App zum Doc app]
  frame[Browser frame]
  dashboard[Practice dashboard]
  directory[Directory]
  inbox[Inbox server]
  relay[Message relay]
  medication[Medication search]
  portal[Portal]

  app --> directory
  app --> inbox
  app --> relay
  relay --> app
  app --> medication

  frame --> directory
  frame --> inbox

  dashboard --> portal

  portal --> directory
  portal --> inbox
  portal --> relay
  relay --> portal
```

## Services

- [Directory](directory.md)
- [Inbox server](inbox-server.md)
- [Message relay](message-relay.md)
- [Medication search](medication-search.md)
- [Portal](portal.md)
