---
name: send-mail
description: Sends and reads device mail, including internet mail. Use when the user wants to send, read, or delete a message.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# send-mail

When the user wants to send a message, ask the body for mail.send.
Put the recipient in target, such as owner, a guest name, or an email address. Put the subject and body in text.
A recipient with @ is internet mail. Ask mail.status first. Set the SMTP host with mail.setup if it is not ready.
If a password is needed, ask the body for secret.ask with target smtp. Never ask the user to paste the password into the chat. Never call secret.store.
To read mail, ask the body for mail.list or mail.read.
To delete, ask the body for mail.delete.
