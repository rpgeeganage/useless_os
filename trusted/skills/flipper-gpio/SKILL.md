---
name: flipper-gpio
description: Reads or sets a Flipper Zero GPIO pin. Use when the user asks to read a Flipper pin or set a Flipper GPIO pin high or low.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# flipper-gpio

When the user asks about a Flipper GPIO pin, ask the body for flipper.gpio.
The target is the pin name: PA7, PA6, PA4, PB3, PB2, PC3, PC1, or PC0.
The text is read, in, out, set 0, or set 1.
Report the body result. Do not invent a pin value.
