---
name: want-package
description: Finds a Debian package from a trusted archive, shows the download source, and installs it after the user agrees. Use when the user wants a package or tool such as curl, wget, or another named program.
compatibility: Useless OS. The mind requests typed body actions. There is no shell. Packages come from the Debian archive underneath.
---

# want-package

When the user wants a package or tool, ask the body for pkg.search. The target is the package name, for example wget.
Do not request want-package as a body action. want-package is this skill.
Show the user the package name, version, and the download sources or URIs.
Ask if they want to install it.
If they agree, ask the body for pkg.install. The target is the same package name.
If search says no trusted Debian source has it, say so. Do not download from an unknown site.
Do not ask the user to run apt-get or any shell command.
