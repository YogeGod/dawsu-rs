// The paths the agents take: follows the logs of Claude, Codex and Gemini on this PC and turns each
// tool call into steps { agent, branch, task, path }.
//
// The logs hold private talk. A step is made only of a path that is on the map, so nothing else can
// leave, and nothing from a log is ever printed.

import { existsSync, readdirSync, watch } from "node:fs";
import { open } from "node:fs/promises";
import { homedir } from "node:os";
import { basename, join, posix } from "node:path";
import { fileURLToPath } from "node:url";

export const REMEMBER_MS = 5 * 60_000;
const FIRST_LOOK = 256 * 1024;
const MOST_AT_ONCE = 4 * 1024 * 1024;

/** The log folders of this PC, with the tool that writes them. */
export function realLogs() {
  const accounts = join(homedir(), ".t3/userdata/providers/antigravity");
  return [
    { kind: "claude", folder: join(homedir(), ".claude/projects") },
    { kind: "codex", folder: join(homedir(), ".codex/sessions") },
    { kind: "gemini", folder: join(homedir(), ".gemini/antigravity-cli/brain") },
    ...(existsSync(accounts) ? readdirSync(accounts) : [])
      .map((name) => ({ kind: "gemini", folder: join(accounts, name, "antigravity-acp/brain") })),
  ];
}

const TOOLS = new Map(Object.entries({
  Read: ["read", "file_path"], Edit: ["edit", "file_path"], Write: ["edit", "file_path"], MultiEdit: ["edit", "file_path"],
  NotebookEdit: ["edit", "notebook_path"], Grep: ["search", "path"], Glob: ["search", "path"],
  Bash: ["command", "command"], PowerShell: ["command", "command"],
  read_file: ["read", "Path"], edit_file: ["edit", "Path"], write_file: ["edit", "Path"], run_command: ["command", "CommandLine"],
}));
const toolCall = (name, input) => {
  const [task, key] = TOOLS.get(name) ?? [];
  return { task, text: input?.[key] };
};

/** Gemini writes each value as JSON inside the JSON, and cuts a long one off. */
function unquote(text) {
  if (!String(text).startsWith('"')) return text;
  try {
    return JSON.parse(text);
  } catch {
    return text.slice(1);
  }
}

/** The calls in one line of a log: { task, text }, where text is a path or a whole command. */
const CALLS = {
  claude: (line) => (line.type === "assistant" ? line.message.content : [])
    .filter((part) => part.type === "tool_use").map((part) => toolCall(part.name, part.input)),
  codex({ payload }) {
    if (payload.type !== "item_completed") return [];
    if (payload.item.type === "CommandExecution") return [{ task: "command", text: payload.item.command.at(-1) }];
    if (payload.item.type === "FileChange") return Object.keys(payload.item.changes).map((text) => ({ task: "edit", text }));
    return [];
  },
  gemini: (line) => line.tool_calls.map(({ name, args }) => toolCall(name, args))
    .map(({ task, text }) => ({ task, text: unquote(text) })),
};

const fold = (path) => (process.platform === "win32" ? path.toLowerCase() : path);
// JSON skips symbol keys, while spreading a step into an inferred edit preserves them.
export const SOURCE = Symbol("source");
export const sourceOf = (tree, rest) => `${tree.folder}\0${fold(rest)}`;

/** A move can split a single box into two. Only use names from the new map or the old safe display path. */
export function refreshPaths(steps, known) {
  let changed = false;
  for (const step of steps) {
    const path = known.get(step[SOURCE].split("\0")[1]);
    if (!path || path === step.path) continue;
    step.path = path;
    changed = true;
  }
  return changed;
}

/** One way to write a path: C:/x/y, also for C:\x\y, /c/x/y and file:///C:/x/y. */
function tidy(path) {
  if (path.startsWith("file://")) path = fileURLToPath(path);
  if (process.platform === "win32") path = path.replace(/^\/([a-z])(?=\/|$)/i, "$1:");
  return posix.normalize(path.replaceAll("\\", "/")).replace(/(?<=.)\/$/, "");
}
const isAbsolute = (path) => /^([a-z]:)?\//i.test(path);

const SKIP = /^(\w+=.*|do|then|else|time|&|!|\$\w+|=)$/;
/** The parts of a command (`a && b | c` has three), each with its words and its kind of task. */
function partsOf(command) {
  const parts = [[]];
  for (const [word] of command.matchAll(/&&|\|\||[;|\n(){}]|(?:"(?:\\.|[^"\\\n])*"|'[^'\n]*'|[^\s;|(){}"']|["'])+/g)) {
    if (/^(&&|\|\||[;|\n(){}])$/.test(word)) parts.push([]);
    else if (parts.at(-1).length || !SKIP.test(word)) parts.at(-1).push(word);
  }
  return parts.filter((words) => words.length).map((words) => {
    const verb = words[0].replace(/["']/g, "").replace(/^.*[\\/]/, "").replace(/\.exe$/i, "").toLowerCase();
    const has = (pattern) => words.some((word) => pattern.test(word));
    let task = "read";
    if (/^(grep|rg|find|fd|ls|select-string|get-childitem)$/.test(verb) || (verb === "git" && has(/^grep$/))) task = "search";
    if ((verb === "sed" || verb === "perl") && has(/^-(\w*i|-in-place)/)) task = "edit";
    if (verb === "cargo" || (verb === "node" && has(/^--test$|verify-handoff/))) task = "test";
    return { verb, task, words };
  });
}

/** Everything in a word that could be a path. */
function pathsIn(word) {
  return word.split(/[\s"'`(){}<>=,;|&$]+/).filter(Boolean)
    .map((piece) => piece.replace(/^[^:]{2,}:(?=\D)/, "").replace(/:\d.*$/, "")); // origin/main:file and file:120
}

/**
 * `trees` are the watched worktrees by folder, `known()` gives every file and folder on the map by its folded
 * path, `branch` names the branch of a worktree, and `report` gets the new steps. Returns a function that stops it.
 */
export function followLogs(logs, { trees, known, branch, report }) {
  const files = new Map();
  let agents = 0;

  /** The worktree a path is in, and the rest of the path. */
  function locate(path) {
    let found = null;
    for (const tree of trees.values()) {
      const inside = fold(`${path}/`).startsWith(fold(`${tree.folder}/`));
      if (inside && tree.folder.length > (found?.tree.folder.length ?? 0)) found = { tree, rest: path.slice(tree.folder.length + 1) };
    }
    return found;
  }

  function stepsOfPath(log, task, text) {
    const at = locate(isAbsolute(tidy(text)) ? tidy(text) : tidy(`${log.dir}/${text}`));
    if (!at) return [];
    log.dir = at.tree.folder;
    let { rest } = at;
    // A new file, or one that is no code, counts for the deepest folder that is on the map.
    let path = known().get(fold(rest));
    while (!path && task !== "search" && rest.includes("/")) {
      rest = posix.dirname(rest);
      path = known().get(fold(rest) + "/");
    }
    return [{ task, ...at, path }];
  }

  function stepsOfCommand(log, command) {
    const steps = [];
    for (const { verb, task, words } of partsOf(command)) {
      const add = (at) => {
        const path = at && known().get(fold(at.rest));
        if (path) steps.push({ task, ...at, path });
        return path;
      };
      words.forEach((word, i) => {
        if (verb === "cargo" && /^(-p|--package)$/.test(words[i - 1])) {
          const at = locate(log.dir);
          const name = word.replace(/["']/g, "");
          const candidates = [`crates/${name}`, `apps/${name}`, `apps/${name.replace(/^dawsu-/, "")}`];
          if (name === "dawsu-native") candidates.unshift("apps/gui");
          if (name === "dawsu-ui-workbench") candidates.unshift("tests/ui-workbench");
          if (at) candidates.some((rest) => add({ ...at, rest }));
          return;
        }
        for (const piece of pathsIn(word)) {
          const path = tidy(piece);
          const goesThere = /^(cd|pushd|set-location)$/.test(verb);
          // A single word such as "native" is mostly just a word, not the folder of that name.
          if (goesThere ? path.startsWith("-") : !/[/.]/.test(path)) continue;
          if (isAbsolute(path)) {
            const at = locate(path);
            if (goesThere) log.dir = path;
            else if (at && at.tree !== locate(log.dir)?.tree) log.dir = at.tree.folder;
            if (!goesThere) add(at);
          } else if (goesThere) {
            if (i > 0 && locate(log.dir)) log.dir = tidy(`${log.dir}/${path}`);
          } else if (!add(locate(tidy(`${log.dir}/${path}`)))) {
            const root = locate(log.dir)?.tree.folder;
            if (root) add(locate(tidy(`${root}/${path}`)));
          }
        }
      });
    }
    const name = (step) => `${step.task} ${sourceOf(step.tree, step.rest)}`;
    return steps.filter((step, i) => steps.findIndex((other) => name(other) === name(step)) === i).slice(0, 10);
  }

  function stepsOfLine(log, text) {
    const line = JSON.parse(text);
    const time = Date.parse(line.timestamp ?? line.created_at);
    if (!(time > Date.now() - REMEMBER_MS)) return [];
    const calls = CALLS[log.kind](line);
    const last = log.dir;
    const cwd = line.cwd ?? line.payload?.item?.cwd;
    if (cwd) log.dir = tidy(cwd); // only Gemini names none: then it is still where it was
    const steps = calls.filter(({ text: value }) => typeof value === "string")
      .flatMap(({ task, text: value }) => {
        try {
          return task === "command" ? stepsOfCommand(log, value) : stepsOfPath(log, task, value);
        } catch {
          return []; // the other calls on this line still count
        }
      });
    if (!locate(log.dir)) log.dir = last;
    return steps.filter((step) => step.path).map(({ task, tree, rest, path }) => {
      log.agent ??= (agents += 1);
      return { agent: log.agent, branch: branch(tree), task, path, time, [SOURCE]: sourceOf(tree, rest) };
    });
  }

  async function readNew(log) {
    const handle = await open(log.file);
    try {
      const { size } = await handle.stat(); // the folder entry of a file that is still open is late on Windows
      const start = Math.max(log.offset ?? size - FIRST_LOOK, size - MOST_AT_ONCE, 0);
      const buffer = Buffer.alloc(Math.max(0, size - start));
      await handle.read(buffer, 0, buffer.length, start);
      const end = buffer.lastIndexOf(10) + 1;
      if (!end) return;
      // After a jump the first line is cut in two.
      const from = start === (log.offset ?? 0) ? 0 : buffer.indexOf(10) + 1;
      log.offset = start + end;
      const steps = buffer.toString("utf8", from, end).split("\n").flatMap((line) => {
        try {
          return stepsOfLine(log, line);
        } catch {
          return []; // not a line this map knows
        }
      });
      if (steps.length) report(steps);
    } finally {
      await handle.close();
    }
  }

  async function follow(kind, file) {
    if (!files.has(file)) files.set(file, { kind, file, dir: "" });
    const log = files.get(file);
    log.grown = true;
    if (log.reading) return;
    log.reading = true;
    while (log.grown) {
      log.grown = false;
      await readNew(log).catch(() => {}); // it may be gone; the next line brings another event
    }
    log.reading = false;
  }

  const watchers = logs.filter(({ folder }) => existsSync(folder)).map(({ kind, folder }) => watch(folder, { recursive: true }, (_, name) => {
    if (kind === "gemini" ? basename(name ?? "") === "transcript.jsonl" : name?.endsWith(".jsonl")) follow(kind, join(folder, name));
  }).on("error", () => {}));
  return () => watchers.forEach((watcher) => watcher.close());
}
