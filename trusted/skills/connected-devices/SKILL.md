---
name: connected-devices
description: Shows USB devices, disks, and other hardware that just connected. Use when the user asks what is plugged in, or agrees to see a newly connected device.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# connected-devices

When the console says a device is connected and the user wants to see it, ask the body for usb.list, media.list, and event.list.
When the user asks what is plugged in, ask the body for usb.list and media.list.
If a Flipper is listed, you may also ask the body for flipper.list.
If they want a file from that disk, use the copy-from-disk skill.
Summarize the devices in ordinary language.
