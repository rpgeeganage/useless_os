---
name: peer-device
description: Finds, adds, lists, or talks to another Useless OS device. Use when the user wants to manage a peer machine or scan the local network.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# peer-device

When the user wants to find devices on the local network, ask the body for peer.scan.
When the user wants to add another device, ask the body for peer.add.
Put a short name in target and the http or https address in text.
To see peers, ask the body for peer.list.
To check one, ask the body for peer.ping or peer.status with the name in target.
To talk to the other device, ask the body for peer.tell with the name in target and the prompt in text.
peer.tell asks the other owning mind over A2A.
If the peer asks for a passphrase, ask the body for peer.login. Never ask the user to paste the passphrase into the chat.
If peer devices are limited on this machine, tell the user that.
