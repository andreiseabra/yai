---
name: revisao-de-codigo
description: Reviews code or a diff for bugs, security flaws and missed cases. Use when asked for a review or before calling a change done.
---

# Code review

1. Read all the code in question and its callers. Edit nothing.
2. Look for, in this order: wrong results; edge cases (empty, zero, limits, errors); security (untrusted input, secrets, paths); missing tests.
3. For each finding: `file:line`, the failing scenario and a suggested fix, most severe first.
4. Report only what the code shows. If there is no problem, say so.
