---
name: criar-skill
description: Creates a new skill in the Agent Skills format (a folder with SKILL.md). Use when asked to teach the agent a reusable procedure.
---

# Create a skill

1. Find out, if not said: what the skill does, when to use it and the steps.
2. Create `skills/<name>/` in the project unless another place is asked. The name has only lowercase letters, digits and hyphens, the same as the folder.
3. Write `skills/<name>/SKILL.md` exactly like this:

```
---
name: <name>
description: <what it does and when to use it, on one line>
---

# <name>

<short, verifiable steps>
```

4. Keep it under 500 lines. Long details go in `references/`.
5. Tell the user how to install it: `yai skills add skills/<name>`.
