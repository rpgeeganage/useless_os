---
name: run-code
description: Writes and runs a Python 3 or JavaScript program in the workspace. Use when no skill covers a real job and the user wants the device to build that missing work.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# run-code

When no skill covers a real job, write a Python 3 or JavaScript file in the workspace.
Ask the body for code.write. The target is a `.py` or `.js` file. The text is the program.
Then ask the body for code.run with that file in target.
The program stays in user land. It cannot change the system.
Do not write a shell script for this path.
