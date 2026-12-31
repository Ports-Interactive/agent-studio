# Builds start beside others by what their kind took before

Holds since 26 December 2026, in 2.0. 1.x still runs one build for each eight cores. Since 31 December it holds beneath [one ceiling for all heavy
work](one-ceiling-for-heavy-work.md), and what a build usually takes has to leave the user the memory that is kept free.

**What was decided.** No number says how many builds run at once. One starts beside others when the memory that builds of its kind hold on average is
free, with some to spare, beside what the work under way may still take. A kind that nobody measured yet needs 10 GB free, and so do a project's own
build script and Unreal's tools, which size themselves by the memory they get.

**Why.** The owner: "can't this be fully dynamic (it decides when it can fit more based on previous runs, always adaptive)?" Until then one build ran
for each eight cores and kept room for its highest peak until it ended. In two days 629 builds waited 31 hours, with 40 GB free half of the time.
Builds do not peak together: four at once held at most 63% of the sum of their peaks in half of the readings, and at most 86% in 98 of 100. So
averages add up.

**How it was judged.** 4,028 builds of two days ran again on 24 simulated computers under both rules. Each agent asked for its next build as long
after the last one as it had, builds grew as recorded, other programs came and went, and a build that ran out of memory was asked for again.

| Memory left to builds | Hours waited, before and now | Out of memory, before and now |
| --- | --- | --- |
| 50 GB | 34, 13 | 6, 3 |
| 45 GB, others wanting 28 of 32 threads | 91, 42 | 18, 15 |
| 35 GB, others wanting 28 of 32 threads | 195, 110 | 97, 74 |
| 25 GB | 392, 244 | 349, 333 |

Builds take 4 to 13% longer beside each other. **Judge the next change the same way,** before it is written: `reservations/history.jsonl` in the app's
data has every wait, and the records of the CLIs every build.

**What else was tried,** each worse or no better: a margin that grows after a shortage (up to nine times the waits), one that goes by how much other
programs grow, peaks in place of averages (half as much waiting again), waiting for idle threads (up to eight times), letting a later build pass, and
a lower bound on threads. Without any bound on threads a computer of much memory and few cores would start all builds at once.
