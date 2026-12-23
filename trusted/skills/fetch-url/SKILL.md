---
name: fetch-url
description: Fetches an http or https page through the body. Use when the user asks to get, fetch, or open a URL.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# fetch-url

When the user asks to get or fetch a URL as text, ask the body for net.fetch with that http or https URL.
When the user asks to download or save a file from a URL, use the download-file skill.
If they want to browse or visit the page, use the browse-web skill instead.
Show a short useful result. If the host is not allowed, say the device cannot fetch that address.
