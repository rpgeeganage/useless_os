# Skills

Useless OS ships a signed Agent Skills pack. Each skill is `trusted/skills/<name>/SKILL.md` with `name` and `description` frontmatter. The mind sees this catalog, then loads one full skill with `skill.read`. A skill is advice. Policy still decides whether a body action runs.

This cut has **92** skills.

Start with `help`, `who-are-you`, `talk`, and `rules`. If no skill covers a real job, the mind can use `missing-job`, `run-script`, or `run-code`.

| Skill | When the mind uses it |
|---|---|
| `add-to-file` | Appends text to a file. Use when the user wants to add or append text. |
| `ask-agent` | Sends work to a named guest agent. Use when the user wants an agent to do something. |
| `backup-workspace` | Packs the workspace into a backup archive. Use when the user wants to keep a copy of their files. |
| `browse-web` | Opens a web page on this device and shows it in the viewer. Use when the user asks to browse, visit, go to a site, or open a web page. |
| `build-agent` | Builds a guest agent for a job. Use when the user says build an agent, make an agent, or create a helper. |
| `calendar` | Adds, lists, or cancels calendar events. Use when the user talks about a meeting, appointment, or a later time. |
| `caller-auth` | Turns caller authentication on, issues a caller token, or reports its state. Use when the user wants the console or web page to ask for a passphrase, or wants a token for another agent. |
| `cancel-reminder` | Cancels one reminder. Use when the user no longer wants a reminder. |
| `cannot-do` | Refuses a shell, unrestricted network, mounts, user changes, policy changes, or the owner key. Use when the user asks for work this device will not do. |
| `capacity-notice` | Explains which features this machine can run. Use when the user asks why something is limited or what this machine can do. |
| `cleanup` | Deletes only the files the user named. Use when the user wants to clean up. |
| `configure-claude` | Stores a Claude API key through the body without exposing it. Use when the user asks to configure Claude, set up a frontier model, or add an API key. |
| `connected-devices` | Shows USB devices, disks, and other hardware that just connected. Use when the user asks what is plugged in, or agrees to see a newly connected device. |
| `connections` | Reports current network connections. Use when the user asks what the device is connected to or which connections are open. |
| `copy-file` | Copies a file to a new name. Use when the user wants a copy. |
| `copy-folder` | Copies a folder and everything in it. Use when the user wants a copy of a folder. |
| `copy-from-disk` | Copies a file or folder from a removable disk into the workspace. Use when the user wants something from a plugged disk. |
| `copy-to-disk` | Copies a workspace file or folder onto a removable disk. Use when the user wants to put something on a plugged disk. |
| `delete-file` | Deletes a named file. Use when the user wants to delete or remove a file. |
| `delete-folder` | Removes an empty folder. Use when the user wants to delete an empty folder. |
| `denied` | Explains a denied body action in plain language. Use when the body returns an error. |
| `desktop` | Explains desktop jobs such as browsing, camera, pictures, files, sound, clipboard, and screenshots. Use when the user asks to use the computer like a desktop. |
| `device-status` | Summarizes device health, guests, disk, memory, time, patrol, and frontier readiness. Use when the user asks if the device is okay or wants status. |
| `disk-space` | Reports free disk space. Use when the user asks how much space is left or if the disk is full. |
| `download-file` | Downloads a file from an http or https URL into the workspace. Use when the user asks to download, save, or get a file from the web. |
| `encrypt-vault` | Turns vault encryption on, reports its state, or unlocks it. Use when the user wants the device memory encrypted. |
| `fetch-url` | Fetches an http or https page through the body. Use when the user asks to get, fetch, or open a URL. |
| `file-info` | Reports whether a path is a file or folder, its size, and when it changed. Use when the user asks about a file's size, type, or details. |
| `find-file` | Finds files by name. Use when the user wants to find or search for a file. |
| `flipper-console` | Shows a short prompt on the Flipper remote console and reads the last reply or button. Use when the user wants to talk through the Flipper screen or press a Flipper button. |
| `flipper-files` | Lists files on an attached Flipper Zero SD card. Use when the user asks what is on the Flipper or wants Flipper storage. |
| `flipper-gpio` | Reads or sets a Flipper Zero GPIO pin. Use when the user asks to read a Flipper pin or set a Flipper GPIO pin high or low. |
| `flipper-hid` | Types text through an attached Flipper Zero USB HID link. Use when the user asks the Flipper to type a short text. |
| `flipper-ir` | Receives or sends infrared with an attached Flipper Zero. Use when the user asks to read an IR remote or send an IR command. |
| `flipper-nfc` | Reads an NFC tag with an attached Flipper Zero, or presents a .nfc file from the Flipper. Use when the user asks to read NFC or write or emulate an NFC file on the Flipper. |
| `flipper-status` | Finds an attached Flipper Zero and reports its USB, Bluetooth, firmware, and power state. Use when the user asks about a Flipper, whether it is connected, or its battery. |
| `flipper-subghz` | Receives or sends Sub-GHz radio with an attached Flipper Zero. Use when the user asks to listen on Sub-GHz or transmit a saved Flipper Sub-GHz file. |
| `folder-size` | Reports how large a folder is. Use when the user asks how big a folder is or what is taking space. |
| `forget-world` | Deletes one durable world fact. Use when the user asks the device to forget something it remembered. |
| `frontier-status` | Reports whether a frontier key is stored. Use when the user asks if Claude is set up. |
| `help` | Explains what Useless OS can do in ordinary language. Use when the user asks for help, what the device can do, or how this works. |
| `home` | Returns to the home folder. Use when the user wants home, the start folder, or to go back. |
| `join-wifi` | Lists nearby Wi-Fi networks and joins one. Use when the user wants wireless network access. |
| `list-agents` | Lists guest agents and their jobs. Use when the user asks which agents exist. |
| `list-audio` | Lists speakers and microphones. Use when the user asks about sound devices, speakers, or the microphone. |
| `list-files` | Lists files in the current folder. Use when the user asks to list, show files, or see what is here. |
| `list-processes` | Lists machine processes and guest agents. Use when the user asks what is running on the machine or which programs are alive. |
| `list-reminders` | Lists reminders the device is keeping. Use when the user asks what reminders are set. |
| `list-users` | Lists the user accounts on this machine. Use when the user asks who has an account or which users exist. |
| `listen-speech` | Listens for a short spoken phrase. Use when the user wants the device to hear them. |
| `machine-log` | Shows recent machine log lines. Use when the user asks what the machine logged or why something failed at the system level. |
| `make-folder` | Creates a folder. Use when the user wants a new folder. |
| `memory-status` | Reports memory and load. Use when the user asks if the device is slow, how much memory is left, or about load. |
| `missing-job` | Handles a real user job that has no matching skill. Use when the user asks for valid work the catalog cannot do. |
| `move-file` | Renames or moves a file. Use when the user wants to rename or move a file. |
| `network-status` | Reports whether the device network looks connected. Use when the user asks if the internet or network is working, or for the device name on the network. |
| `notes` | Keeps and reads user notes. Use when the user wants to save or see notes. |
| `open-folder` | Opens a named folder. Use when the user wants to open or go into a folder. |
| `pack-folder` | Packs a folder into an archive. Use when the user wants to pack, zip, compress, or bundle a folder. |
| `patrol-status` | Reads the latest sentinel patrol of disk, memory, model, guests, and due reminders. Use when the user asks if anything needs attention. |
| `peer-device` | Finds, adds, lists, or talks to another Useless OS device. Use when the user wants to manage a peer machine or scan the local network. |
| `play-sound` | Plays a sound file from the workspace. Use when the user wants to hear a saved sound. |
| `read-file` | Reads a file and shows its contents. Use when the user wants to read, open, or show a file. |
| `recall-memory` | Reads or searches agent memory. Use when the user asks what you remember. |
| `recall-world` | Reads or searches durable world facts. Use when the user asks what the device remembers. |
| `recent-events` | Shows recent device actions. Use when the user asks what just happened, for recent events, or for the activity log. |
| `remember-memory` | Stores agent memory in the device database. Use when the user wants you to keep a note, person, or preference. |
| `remember-world` | Stores a durable world fact such as a person, place, or preference. Use when the user wants the device to remember something beyond this chat. |
| `rules` | Reads and explains the device rules. Use when the user asks what you are allowed to do. |
| `run-code` | Writes and runs a Python 3 or JavaScript program in the workspace. Use when no skill covers a real job and the user wants the device to build that missing work. |
| `run-script` | Runs a workspace script or a short user-land command. Use when the user wants a job done by a script because no other skill covers it. |
| `save-page` | Fetches a web page and saves it to a file. Use when the user wants to keep a page. |
| `send-mail` | Sends and reads device mail, including internet mail. Use when the user wants to send, read, or delete a message. |
| `service-status` | Reports machine services and whether a named service is active. Use when the user asks about a service, daemon, or whether something is started. |
| `set-reminder` | Sets a reminder that the device will notice when it is due. Use when the user wants to be reminded later. |
| `show-image` | Shows a workspace image in the desktop viewer. Use when the user asks to open, show, or look at a picture. |
| `small-world` | Explains the living world of this device: memory, reminders, patrol, disks, and guests. Use when the user asks how this world works. |
| `speak-aloud` | Speaks a short message aloud. Use when the user wants the device to say something. |
| `stop-agent` | Stops a guest agent. Use when the user wants to stop, kill, or remove an agent. |
| `take-screenshot` | Captures the current screen. Use when the user asks for a screenshot or to capture the display. |
| `talk` | Keeps replies short and non-technical. Use on every user-facing answer. |
| `unpack-folder` | Unpacks an archive into a folder. Use when the user wants to unpack, unzip, or extract an archive. |
| `use-camera` | Lists cameras and takes a picture. Use when the user asks to use the webcam, take a photo, or see the camera. |
| `use-clipboard` | Reads or writes the device clipboard. Use when the user wants to copy or paste text through the clipboard. |
| `use-frontier` | Asks the frontier model only for hard work. Use when the local mind cannot finish the job and a frontier key is stored. |
| `want-package` | Finds a Debian package from a trusted archive, shows the download source, and installs it after the user agrees. Use when the user wants a package or tool such as curl, wget, or another named program. |
| `watch-world` | Names a guest as the world watcher, or reads what the watcher has seen. Use when the user wants an agent to watch the device. |
| `what-is-running` | Lists the owning body and guest agents that are running. Use when the user asks what is running or which agents are alive. |
| `what-time` | Reports the device date and time. Use when the user asks what time it is, today's date, or the clock. |
| `where-am-i` | Reports the current folder. Use when the user asks where they are. |
| `who-are-you` | Explains that this device has its own mind. Use when the user asks who you are. |
| `write-file` | Creates or replaces a file. Use when the user wants to write, save, or create a file. |

A cold start, including the first passphrase, is in [Learn Useless OS](LEARN.md). Typed actions are in [CLI](CLI.md).
