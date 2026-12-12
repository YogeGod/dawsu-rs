// dawsu! report relay: a Cloudflare Worker that puts public beta reports on GitHub for testers
// without a GitHub account (owner, 2026-12-12: "everything on the GitHub").
//
// POST /report  {kind, title, body, screenshot?}  -> 201 {url, number}   (issue, label "anonymous")
// POST /media   {png}                             -> 201 {url}           (screenshot for signed-in testers)
//
// The GitHub tokens live in Worker secrets (ISSUES_TOKEN, MEDIA_TOKEN), never in the app or this
// repository. Every request is rate-limited per IP address (REPORT_LIMIT binding), size-capped, and
// Windows, macOS and Linux user names in paths are replaced by <user>.

export const LIMITS = {
  title: 200,
  // GitHub takes 65,536 characters; the app caps its text at 60,000 and adds a footer.
  body: 65_000,
  // 4 MiB of PNG as base64.
  screenshot: Math.ceil((4 * 1024 * 1024) / 3) * 4,
  request: 6 * 1024 * 1024,
};

const PNG_BASE64_START = "iVBORw0KGgo";
const KIND_LABEL = { bug: "bug", idea: "idea" };

/** Replaces the user name in Windows, macOS and Linux home paths with <user>. */
export function stripUserNames(text) {
  return String(text)
    .replace(/([A-Za-z]:[\\/]+(?:Users|Documents and Settings)[\\/]+)[^\\/\s"'<>`|]+/gi, "$1<user>")
    .replace(/(\/(?:Users|home)\/)[^/\s"'<>`|]+/g, "$1<user>");
}

function json(status, value) {
  return new Response(JSON.stringify(value), { status, headers: { "content-type": "application/json" } });
}

function github(fetchImpl, token, url, method, body) {
  return fetchImpl(url, {
    method,
    headers: {
      authorization: `Bearer ${token}`,
      accept: "application/vnd.github+json",
      "x-github-api-version": "2022-11-28",
      "content-type": "application/json",
      "user-agent": "dawsu-report-relay",
    },
    body: JSON.stringify(body),
  });
}

function isPng(b64) {
  return typeof b64 === "string" && b64.length <= LIMITS.screenshot && b64.startsWith(PNG_BASE64_START) && /^[A-Za-z0-9+/]+={0,2}$/.test(b64);
}

/** Puts one PNG in the media repository; returns its web address. */
async function uploadPng(env, fetchImpl, b64, now) {
  const month = now.toISOString().slice(0, 7);
  const name = `${now.toISOString().replace(/[:.]/g, "-")}-${crypto.randomUUID().slice(0, 8)}.png`;
  const path = `reports/${month}/${name}`;
  const res = await github(fetchImpl, env.MEDIA_TOKEN, `https://api.github.com/repos/${env.MEDIA_REPO}/contents/${path}`, "PUT", {
    message: `Screenshot for a dawsu! report (${name})`,
    content: b64,
  });
  if (res.status !== 201 && res.status !== 200) throw new Error(`media upload: ${res.status}`);
  const out = await res.json();
  return out?.content?.download_url ?? `https://raw.githubusercontent.com/${env.MEDIA_REPO}/main/${path}`;
}

async function readJson(request) {
  const size = Number(request.headers.get("content-length") ?? 0);
  if (size > LIMITS.request) return { tooBig: true };
  const text = await request.text();
  if (text.length > LIMITS.request) return { tooBig: true };
  try {
    return { value: JSON.parse(text) };
  } catch {
    return { bad: true };
  }
}

/**
 * Handles one request. `deps.fetch` is the outgoing fetch (stubbed in tests), `deps.now` the clock.
 */
export async function handle(request, env, deps = {}) {
  const fetchImpl = deps.fetch ?? fetch;
  const now = deps.now ? deps.now() : new Date();
  const { pathname } = new URL(request.url);
  if (request.method !== "POST") return json(405, { error: "POST only" });
  if (pathname !== "/report" && pathname !== "/media") return json(404, { error: "not found" });
  if (!env.ISSUES_TOKEN || !env.ISSUE_REPO || !env.MEDIA_TOKEN || !env.MEDIA_REPO) return json(503, { error: "relay not set up" });

  // No rate limit binding: refuse rather than run without a per-IP limit.
  if (!env.REPORT_LIMIT) return json(503, { error: "relay not set up" });
  const ip = request.headers.get("cf-connecting-ip") ?? "unknown";
  const { success } = await env.REPORT_LIMIT.limit({ key: `${pathname}:${ip}` });
  if (!success) return json(429, { error: "too many reports, wait a minute" });

  const { value, tooBig, bad } = await readJson(request);
  if (tooBig) return json(413, { error: "too big" });
  if (bad || typeof value !== "object" || value === null) return json(400, { error: "not JSON" });

  try {
    if (pathname === "/media") {
      if (!isPng(value.png)) return json(400, { error: "not a PNG" });
      return json(201, { url: await uploadPng(env, fetchImpl, value.png, now) });
    }

    const label = KIND_LABEL[value.kind];
    const title = typeof value.title === "string" ? value.title.trim() : "";
    const body = typeof value.body === "string" ? value.body : "";
    if (!label || !title) return json(400, { error: "kind and title are needed" });
    // Counted in characters (code points), as the app and GitHub count them.
    if ([...title].length > LIMITS.title || [...body].length > LIMITS.body) return json(413, { error: "too big" });
    if (value.screenshot != null && !isPng(value.screenshot)) return json(400, { error: "the screenshot is not a PNG" });

    let text = stripUserNames(body);
    if (value.screenshot) {
      try {
        const url = await uploadPng(env, fetchImpl, value.screenshot, now);
        text += `\n### Screenshot\n\n![Screenshot of the dawsu! window](${url})\n`;
      } catch {
        text += "\nThe screenshot could not be uploaded.\n";
      }
    }
    const res = await github(fetchImpl, env.ISSUES_TOKEN, `https://api.github.com/repos/${env.ISSUE_REPO}/issues`, "POST", {
      title: stripUserNames(title),
      body: text,
      labels: [label, "from-helper", "anonymous"],
    });
    if (res.status !== 201) return json(502, { error: `GitHub said ${res.status}` });
    const issue = await res.json();
    return json(201, { url: issue.html_url, number: issue.number });
  } catch {
    return json(502, { error: "GitHub could not be reached" });
  }
}

export default {
  fetch(request, env) {
    return handle(request, env);
  },
};
