# Code map

A live picture of the code. Every code file is a box, as big as its number of lines on `origin/main`,
grouped by crate and folder. When an agent changes a file in any work folder (git worktree) of this
repo on the PC, its box lights up, and the list beside the map shows the branch, the file and the time.
Files that git writes itself (checkouts, merges, rebases, nearly every stash) stay dark.

The map also draws the path of every agent at work: a light runs from file to file, with a color and a line
of its own for reading, searching, editing and testing. The paths come from the step logs that Claude Code,
Codex and Antigravity (Gemini) keep on the PC. Claude's steps show up within seconds, Gemini's up to a
minute later, and Codex reports a command only when it is done. Other programs show up only when they
change a file.

Nothing moves while no agent reads or changes the code. Agents that only talk, plan or work on another
project do not show up. The number at the top right says how many agents are in the code now.

## On the PC with the work folders (Windows)

1. Double-click `tools\code-map\start.cmd`. A small window opens, then the map in the browser:
   <http://127.0.0.1:7270>.
2. Leave the small window open. Closing it stops the map.

It needs Node.js and git, nothing else. The map shows `origin/main` as this PC last fetched it; it never
fetches by itself.

## Let a friend in (once)

This uses [Tailscale](https://tailscale.com), a private network between your computer and theirs. There is
no public link. Never use `tailscale funnel`: that is the public one.

1. Install Tailscale from <https://tailscale.com/download/windows>. Right-click its icon beside the clock
   and choose **Log in**.
2. Open [Machines](https://console.tailscale.com/admin/machines). In the `...` menu of your PC choose
   **Edit machine name**, untick the automatic name and type `code-map`. This name ends up in a public
   list of web certificates, so it should not say anything about you.
3. Open [Access controls](https://console.tailscale.com/admin/acls), replace everything there with this
   and save:

   ```json
   {
     "grants": [
       { "src": ["autogroup:member"], "dst": ["*"], "ip": ["*"] },
       { "src": ["autogroup:shared"], "dst": ["*"], "ip": ["tcp:443"] }
     ]
   }
   ```

   Do not skip this. Without it, a friend can reach every open port of your PC, such as Windows file
   sharing. With it, they reach only what step 4 shows them. If you already have Tailscale rules of your
   own, keep them, and put these two lines in place of the one that lets everybody reach everything.
4. Open a terminal and run `tailscale serve --bg 7270`. The first time it prints a link: open it and
   allow HTTPS. Then it prints the address for your friend, like `https://code-map.tail1234.ts.net`.
   It stays on after a restart.
5. Back in **Machines**, choose **Share** in the `...` menu of your PC, then **Copy invite link**. Leave
   **Reusable link** off, choose **Copy share link**, and send it to your friend in a private message,
   together with the address from step 4.

## Your friend (Arch Linux)

1. `sudo pacman -S tailscale`
2. `sudo systemctl enable --now tailscaled`
3. `sudo tailscale up` prints a link. Open it and log in with your own account.
4. Open the invite link and accept it.
5. Open the address in the browser. The first visit can take a few seconds.

It works while the PC is on and the small window from `start.cmd` is open.

## Stop sharing

- One friend: **Machines**, `...` menu of your PC, **Share**, then **Revoke invite**.
- Everyone: run `tailscale serve reset`. This turns the map off for all of them. Revoke the invites as well
  if you do not want to share this PC again.

## Audit colors

Put a file `audit.json` into this folder and the map colors the files with findings:

```json
{ "findings": [{ "file": "crates/dawsu-audio/src/mixer.rs", "severity": "big" }] }
```

`severity` is `big`, `medium` or `small`. The words `critical`, `high`, `important`, `low` and `nit` work
too. Other fields are allowed and stay on the PC. Git ignores the file. To use another place, start the
map with `node tools/code-map/server.mjs --audit <file>`.

## What leaves the PC

Only this: file paths inside the repo, line counts, branch names and times, whether a file is app, test or
tool, how many audit findings it has, and the steps of the agents: the file or folder, and whether they read,
search, edit or test there. Each agent is only a number. Never code, commands, conversations, commit texts,
names of people or folders of the PC.

The server only reads. It writes nothing into a work folder or into git, listens only on `127.0.0.1`, and
answers only for that address and for names of Tailscale (`.ts.net`). The step logs of the agents also hold
private conversations. The server takes nothing from them but the kind of step and a path that is on the map.

## Test

`node --test tests/tools/code-map/activity.test.mjs tests/tools/code-map/server.test.mjs` (under a minute; not part of `tools/verify-handoff.mjs` or GitHub's checks)
