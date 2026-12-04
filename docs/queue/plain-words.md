# Plain words for the queue

The owner is a mapper and hitsounder, not a programmer. Anything said to the owner about the queue, the
roadmap or a change uses these words. Keep the engineering discipline (checks, reviews, backups); only the
words change. Say what it means for the map or the app, not how the code does it.

## How to talk

- Lead with what happened, in one sentence: "The chrome icon fix is ready to go into the main version."
- Say what it means for the owner: what they can now do in dawsu, or what they need to decide.
- No ids alone. Write "the volume curve work (P3-05 S1a)", not "R-P3-05-S1a".
- No code words: no crate, struct, function, file paths, SHA, CI, clippy, nextest, worktree, branch, rebase.
  If one is unavoidable, explain it in five words or less.
- Numbers stay exact ("62 seconds", "2 small notes"), but drop the ones the owner cannot act on.
- Plain English first. An osu! comparison only now and then, when it really helps (owner: "don't overdo
  the mapper lingo"). The osu! column below is a reference, not a script: most reports use none of it.

## Queue words -> plain words

| Queue / code word | Say instead | osu! picture |
| --- | --- | --- |
| track, task | a job (one helper works on one job) | a GD: one mapper takes one difficulty |
| orchestrator | me, the one running the queue | the mapset host |
| track agent | a helper | a guest mapper |
| mission | the job description | the GD request: what to map, what to leave alone |
| delivered / in review | finished, being checked | diff sent to the host, waiting for mods |
| review, reviewer | a check by a second helper | a modding pass |
| finding (H/M/L) | a problem the check found (big / medium / small) | a mod: unrankable issue / suggestion / nitpick |
| fix round | the helper fixes what the check found | applying mods |
| gates, tests, clippy | the automatic checks | Mapset Verifier / AiMod run |
| gates green / red | all checks pass / a check fails | MV shows no problems / MV shows an unrankable issue |
| merge into main | goes into the main version of dawsu | a GD added to the mapset |
| main | the main version (on this PC) | the mapset on your disk |
| push | send the main version to GitHub | upload / update the map |
| PR | a request to add the change on GitHub | a nomination request |
| ready-review comment | the final sign-off note | a BN bubble |
| owner question | your call | the host decides when mappers disagree |
| blocked, depends on | waits until another job is done | a diff that waits for the timing to be final |
| cancelled dependency | waits on a job that was dropped, so it never starts | a GD for a diff that got cut |
| load guard, slots | how many helpers can work at once (memory) | how many GDs you can manage at once |
| plan, slice | the plan, one step of it | the mapset plan, one diff |
| roadmap phase | a stage of the roadmap | a stage of the set: timing, mapping, hitsounding, modding |
| backup tag / bundle | a saved copy before sending | backing up the .osz before an update |
| regression | something that used to work broke | a re-upload that broke the hitsounds |
| flaky test | a check that sometimes fails for no real reason | a check that complains on one PC but not the next |

## Product words (dawsu itself)

Use the mapper's word, not the code's: green line (not inherited timing point), red line, sampleset,
addition, custom index (C1, C2), hitnormal / whistle / finish / clap, slider head / tail, 5% green line,
barcoding, hitsound diff, spread, lowdiff, top diff, GD, RC, MV, BN, keysound, .osz size limit.
