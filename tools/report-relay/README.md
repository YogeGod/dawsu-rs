# dawsu! report relay

A small Cloudflare Worker that puts public beta bug reports and ideas on GitHub for testers
**without** a GitHub account. The test helper in dawsu! sends the report here when the tester
clicks **Send without an account**. The relay makes the issue in
[YogeGod/dawsu-rs](https://github.com/YogeGod/dawsu-rs/issues) with the labels `bug` or `idea`,
`from-helper` and `anonymous`.

Testers **with** a GitHub account do not use the relay for the issue. They click **Sign in with
GitHub** (a GitHub App with device flow), and the app makes the issue in their name. That route never
uploads the screenshot: it stays in the tester's zip file, and they can drag it onto the issue page.

The screenshot goes up only with **Send without an account**, and only when the tester ticks
**Upload my screenshot publicly (it may show private info)**, which is off by default. The relay
then puts it in the public media repository and links it in the issue.

## What it does

| Request | Answer |
|---|---|
| `POST /report` `{kind, title, body, screenshot}` | `201 {url, number, upload_ticket?}`: a new issue, label `anonymous`. `upload_ticket` only when `screenshot` is `true` |
| `POST /media` `{ticket, png}` (base64) | `201 {url}`: the picture in the media repository, added to that issue as a comment |

- **Upload tickets:** `/media` takes a picture only with the ticket `/report` gave for the same report. A ticket works once and ends after 10 minutes. Without one, `/media` answers `403`, so a stranger cannot fill the media repository.
- **Rate limit:** 3 requests per minute per IP address and per route (the `REPORT_LIMIT` binding). More gives `429`.
- **Daily totals:** at most `REPORTS_PER_DAY` reports (300) and `MEDIA_PER_DAY` pictures (100) per day from all testers together (the `RELAY_STATE` KV binding). More gives `429` until the next day (UTC). The count is approximate: two requests at the same moment can both pass.
- **Size caps:** title 200 characters, body 65,000 characters, PNG 4 MiB, request 6 MiB. More gives `413`.
- **Request shape:** `Content-Length` is needed (else `411`) and `Content-Type` must be `application/json` (else `415`).
- **Mentions:** an `@name` in the title or body gets a zero-width space after the `@`, so a report pings nobody. E-mail addresses stay.
- **User names:** `C:\Users\<name>`, `/Users/<name>` and `/home/<name>` become `<user>`. The app has already taken the Windows user name out; this is a second net.
- **Tokens:** two fine-grained GitHub tokens are kept as Worker secrets. They are never in the app and never in this repository.
  - `ISSUES_TOKEN`: only **Issues: read and write**, only on `dawsu-rs`.
  - `MEDIA_TOKEN`: only **Contents: read and write**, only on `dawsu-report-media`.
- **Never:** it does not read or change code, releases or settings.

## Tests

```powershell
node --test tests/tools/report-relay/relay.test.mjs
```

The tests stub `fetch`, so they never reach GitHub.

## Owner setup (about 10 minutes)

You need your own GitHub account and a free Cloudflare account. Do the steps in this order.

### A. The GitHub App (for "Sign in with GitHub")

1. Open <https://github.com/settings/apps/new>.
2. Fill in:
   - **GitHub App name:** `dawsu test helper` (any free name).
   - **Homepage URL:** `https://github.com/YogeGod/dawsu-rs`.
   - **Callback URL:** leave it empty.
   - **Expire user authorization tokens:** untick it. Testers then stay signed in.
   - **Enable Device Flow:** tick it.
   - **Webhook → Active:** untick it.
   - **Repository permissions → Issues:** `Read and write`. Leave every other permission at `No access`.
   - **Where can this GitHub App be installed?** `Only on this account`.
3. Click **Create GitHub App**.
4. Copy the **Client ID** (it starts with `Iv`). It is public, not a secret. Do **not** make a client secret: the app does not need one.
5. Click **Install App** → your account → **Only select repositories** → `dawsu-rs` → **Install**.

### B. The media repository (for screenshots)

1. Create a new **public** repository `YogeGod/dawsu-report-media`. Tick **Add a README file**, so the `main` branch exists.

### C. The two tokens

1. Open <https://github.com/settings/personal-access-tokens/new> (fine-grained).
2. Token 1: name `dawsu relay issues`, expiration 1 year, **Only select repositories** → `dawsu-rs`, **Repository permissions → Issues: Read and write**. Generate and copy it.
3. Token 2: name `dawsu relay media`, expiration 1 year, **Only select repositories** → `dawsu-report-media`, **Repository permissions → Contents: Read and write**. Generate and copy it.

### D. Deploy the relay

Run these in PowerShell from the repository root:

```powershell
cd tools/report-relay
```

```powershell
npx wrangler login
```

```powershell
npx wrangler secret put ISSUES_TOKEN
```

Paste token 1 when it asks.

```powershell
npx wrangler secret put MEDIA_TOKEN
```

Paste token 2 when it asks.

```powershell
npx wrangler kv namespace create RELAY_STATE
```

Copy the `id` it prints into `wrangler.toml`, in place of `PUT-THE-KV-ID-HERE`. The id is not a secret.

```powershell
npx wrangler deploy
```

Copy the address it prints, for example `https://dawsu-report-relay.<you>.workers.dev`.

If `wrangler deploy` does not know `[[ratelimits]]`, update wrangler (`npm i -D wrangler@latest`) and deploy again. Do not remove the rate limit or the KV namespace: without either one the relay answers `503`.

### E. Build the helper with both values

Both values are public. They go into the exe at build time:

```powershell
$env:DAWSU_GITHUB_CLIENT_ID = "Iv23li..."; $env:DAWSU_REPORT_RELAY = "https://dawsu-report-relay.<you>.workers.dev"; cargo build --release -p dawsu-native --features beta-helper
```

A build without them still works: the form then says sending is not set up, and testers save a
zip file and use **Open GitHub issue**.

### F. Try it

1. **Dry run first:** start the exe with `$env:DAWSU_HELPER_DRY_RUN = "1"`. Both send buttons show, nothing is sent, and the calls are listed in `%LOCALAPPDATA%\dawsu-rs\reports\dry-run.log`.
2. Then send one real report with **Send without an account** and one with **Sign in with GitHub**. Check that both issues appear, then close them.

## Labels

The relay asks for `bug`/`idea`, `from-helper` and `anonymous`; its token may set them. Issues made
by signed-in testers keep only labels the tester may set (usually none). The workflow
`.github/workflows/label-helper-reports.yml` adds `bug`/`idea` and `from-helper` from the hidden
marker line `<!-- dawsu-helper:bug -->` at the end of every helper issue.

## If it is abused

- Turn the relay off at once: `npx wrangler delete`, or revoke token 1 on GitHub. The app then shows a plain error, and testers can still save the zip file.
- Lower `limit` in `wrangler.toml` and deploy again.
