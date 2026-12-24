# Let another agent check the work

[Home](../README.md) · [Local evaluation](ONLINE_EVAL.md) · [Permissions](POLICY.md#caller-routes) · [Docker](DOCKER.md)

Give a reviewer a separate token to answer questions such as **“Which completed requests failed their file checks?”** The reviewer can read a report without permission to run a command, change a label or approve a test.

For an agent checking **its own work**, [pair the agent](AGENT_SETUP.md) with `--evaluation`. The agent generates a separate self-read and export credential locally. Collection still requires operator opt-in. Skip `eval grant` for a paired reader unless you intend to replace its credential.

The same listener serves HTTP and A2C. Collection, enrollment and evaluation grants are separate choices. They start off on a fresh home. Upgrade the running owner and web service together. Back up the home before upgrading. The first local evaluation command or capture upgrades existing records in place. Older records without ownership information are visible only with device-wide access.

## 1. Choose the running computer

Use one of the following setups. The examples assume an enrolled caller named `analyst`. Substitute the name of the agent whose work you want to review. Run these commands in Bash on the operator's machine.

### Docker

For the [bench container](DOCKER.md#enroll-bench-callers), use its published loopback port and the running container's home.

```sh
useless_device() {
    docker exec useless-bench useless --home /var/lib/useless "$@"
}
UOS_URL=http://127.0.0.1:8788
useless_device eval status
```

For the development example, replace `useless-bench` with `useless-web` and use port `8787`. Match the container's `USELESS_HOME` if you changed it. Persist the [home and trusted inputs](DOCKER.md#storage-and-cold-start) when replacing a container.

### Standalone machine

From the [operator shell](IMAGE.md) on the appliance, use the service account and installed home. Complete [caller enrollment](LEARN.md#2-initial-passphrases) first. For a source build, substitute the binary and `--home` used by its web process.

```sh
useless_device() {
    sudo -u useless /usr/local/bin/useless --home /var/lib/useless "$@"
}
UOS_URL=http://127.0.0.1:8787
useless_device eval status
```

For a reader on a different machine, use a private authenticated tunnel or a TLS endpoint you control. The built-in web listener speaks HTTP. The examples assume a local connection. You do not need to expose the database, mount a volume on the reader or give the agent shell access.

## 2. Issue the smallest useful grant

Enable [local collection](ONLINE_EVAL.md) once. If you only need a local export, skip the grant and use the next section.

```sh
useless_device eval enable
useless_device eval grant analyst
useless_device eval grants
```

The grant prints a JSON object with a **one-time display of the evaluator token**. Deliver only that token to the reviewer through a private secret store. Keep the regular enrollment token with the agent doing the work. The reviewer sends `Authorization: Bearer TOKEN` on each request. An operator cookie, normal caller token or unauthenticated loopback session cannot substitute for this credential.

| Operator choice | Permission | What it permits |
| --- | --- | --- |
| Default `--scope self` | `eval.read.self` | Status, summary and failures for work attributed to this enrollment |
| `--scope all` | `eval.read.all` | Same views for the entire device, including operator and unattributed work |
| Add `--export` | `eval.export` | Event pages and JSONL within that scope |
| Add `--cases` | `eval.cases.read` | Approved synthetic cases within that scope, including after source event expiry |

To add exports and cases for this one enrollment, issue a replacement grant. **Every grant replaces the previous evaluator token and its permissions for that enrollment.** Save the new token and restart pagination.

```sh
useless_device eval grant analyst --scope self --export --cases
```

To review the entire device, enroll a dedicated reviewer and use `eval grant reviewer --scope all --export`. Keep the reviewer's ordinary credential with the operator. The evaluator credential alone cannot perform body actions.

Ownership comes from the authenticated enrollment when the event was captured. A caller label, session ID or task ID in a payload cannot change it. Rotating an ordinary caller token preserves the enrollment. Removing the enrollment invalidates the evaluation grant even if the same name is reused.

### Local file without a reader

After some work has completed, stream the local export to a private file. Docker writes it on the host. The standalone example writes it as the operator. This local command covers the entire home.

```sh
EVAL_FILE=$(mktemp)
useless_device eval export --since 7d --format jsonl > "$EVAL_FILE"
printf 'Saved to %s\n' "$EVAL_FILE"
```

## 3. Check access from the reader

Set `UOS_URL` on the reader to the local endpoint or protected address. The helper below passes the authorization header to curl over stdin. It does not follow redirects.

```sh
read -r -s -p "Evaluator token " UOS_EVAL_TOKEN
printf '\n'
eval_get() {
    printf 'Authorization: Bearer %s\n' "$UOS_EVAL_TOKEN" |
        curl --fail --silent --show-error --header @- "$UOS_URL$1"
}
eval_get /eval/v1/status
eval_get '/eval/v1/report?since=7d'
eval_get '/eval/v1/failures?limit=20'
eval_get /a2c/tools
```

For a quick product check, ask the enrolled agent to do a normal task. Inspect `by_kind.task.completed_without_passing_check` in the report. A new enrollment can have zero visible events even when other callers have been active. See [how to interpret a report](ONLINE_EVAL.md#read-a-report).

## HTTP reference

All six resources accept `GET`. The response is JSON except for the JSONL export. Each response has `Cache-Control: no-store`. Counts and records follow the token's scope.

| Path | Optional parameters | Response |
| --- | --- | --- |
| `/eval/v1/status` | None | Collection settings, permissions, visible event count, page cap and package version. Case count needs case access. |
| `/eval/v1/report` | `since` | [Report](ONLINE_EVAL.md#read-a-report) over retained events. Narrow the time window if it exceeds 50,000 events. |
| `/eval/v1/failures` | `since`, `limit`, `cursor` | Events needing review, with the failure category and replay eligibility |
| `/eval/v1/events` | `since`, `limit`, `cursor` | [Sanitized event records](ONLINE_EVAL.md#export-and-privacy). Requires export access. |
| `/eval/v1/export` | `since`, `limit`, `cursor` | Newline-delimited JSON. Requires export access. |
| `/eval/v1/cases` | `limit`, `cursor` | Approved synthetic cases. Requires case access. |

Use a positive duration like `30m`, `24h` or `7d`. The window moves with the clock. Omit it for a continuous collector so changes to older retained events remain visible. Page size defaults to 100 and ranges from 1 to 200.

### Resume an extraction

1. Request `/eval/v1/events?limit=100`. With JSON pages, read `items`, `next_cursor` and `has_more`. With JSONL, read the body and the headers `X-Useless-Next-Cursor` and `X-Useless-Has-More`.
2. Save each event by device and `id`. A later human label returns the same ID with updated fields. For cases, use `case_id`.
3. Persist the cursor only after saving that page. On interruption, retry from the last saved cursor. Repeating a page is safe when records are updated by ID.
4. Supply `cursor` on the next request with the same credential, resource and time window. Continue while `has_more` is true. A failures page can be empty while more events remain to scan.
5. Save the last cursor even when `has_more` is false. Reuse it on the next poll. An expired local event is no longer available. The feed does not send deletion notices, so apply your own retention policy to extracted copies.

If a cursor becomes invalid after rotating the evaluator token, restart from retained records and deduplicate. Treat every exported file as private. Action names, timing and repeated identifiers can reveal usage patterns.

| HTTP status | Action |
| --- | --- |
| `400` | Check query names, window, page size, cursor and duplicate parameters. |
| `401` | Check the evaluator credential and enrollment. |
| `403` | Check the grant with the operator. |
| `404` or `405` | Check the resource name and method. |
| `413` | Reduce the report window or request size. |
| `503` | Retry later from the saved cursor. |

## A2C reference

Use the evaluator token with `GET /a2c/tools` or a `HANDSHAKE` on `POST /a2c`. Discovery lists only granted evaluation tools. Each HTTP resource has a corresponding `eval.` tool, such as `eval.status`, `eval.report` and `eval.events`. Send the same parameters under `args`. Use an integer for `limit`.

```json
{
  "type": "ACTION",
  "seq": 2,
  "session_id": "review-session",
  "tool_call_id": "page-1",
  "tool": "eval.events",
  "args": {"limit": 50}
}
```

Check the `TOOL_RESULT` status. On success, parse `output` as a JSON string. `eval.export` returns `jsonl`, `next_cursor` and `has_more` inside that string. On failure, inspect `error.code`. Evaluation reads use fresh data and bypass the ordinary action cache. Reading evidence creates no new evaluation event.

## End access

```sh
useless_device eval revoke analyst
useless_device eval grants
unset UOS_EVAL_TOKEN
```

Revoke on the operator machine and clear the token on the reader. `eval disable` stops collection but preserves access to retained evidence. To end both, revoke each grant and disable collection. Neither operation removes copies already exported.
