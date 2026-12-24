---
name: upgrade
description: Plan and verify an operator-authorized Useless OS upgrade with a separate test device and a reversible cutover.
---

# Stage an upgrade

Record the old image ID, home, trusted inputs, current profile, port and a known file to verify. Ask the operator to stop writers and keep a [consistent private backup](../../docs/STATE.md#backup-and-restore) before any migration. Never attach the live volumes to two devices.

For a compatibility check, use [installation](../installation/SKILL.md) from the reviewed new revision with a fresh profile and port, then [connect](../connection/SKILL.md) and check the required tools. A fresh workspace tests only that build. To test migration have the operator restore matching copies in isolation and verify identity, prior data, owner and web versions, evaluation settings and a known file.

Leave cutover to the operator. If verification fails, keep the original image and pre-upgrade state together. Follow [recovery](../recovery/SKILL.md) against the original device. Never point an older binary at migrated live state or run `init` or `sign` as a repair.
