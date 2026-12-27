# API overview

Edges show who calls whom. Each arrow is one direction, with no route and no method. They do not describe the message body.

The directory, the inbox server, the portal, and the message relay use JSON. Relay TCP frames and the subscribe socket are length-prefixed JSON. Browser clients carry those subscribe frames on a WebSocket.

Authorization in the service pages is one of:

- **Public** — any caller may use the path.
- **Portal** — only the portal calls the path.
- **SelfManaged** — the service decides from the resource itself, with no other service issuing a credential.

```mermaid
flowchart LR
  subgraph patient [Patient]
    direction TB
    app[App zum Doc app]
    frame[Browser frame]
  end

  subgraph infrastructure [helpwave infrastructure]
    direction TB
    medication[Medication search]
    directory[Directory]
    inbox[Inbox server]
    relay[Message relay]
  end

  subgraph practice [Practice]
    direction TB
    dashboard[Practice dashboard]
    portal[Portal]
  end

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
