---
name: flipper-nfc
description: Reads an NFC tag with an attached Flipper Zero, or presents a .nfc file from the Flipper. Use when the user asks to read NFC or write or emulate an NFC file on the Flipper.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# flipper-nfc

When the user asks to read an NFC tag, ask the body for flipper.nfc.read.
When the user asks to write or present an NFC file, ask the body for flipper.nfc.write.
The target is a Flipper path that ends with .nfc, such as /ext/nfc/card.nfc.
The text is emulate or write. Both present that file on the Flipper field.
Report the body result.
