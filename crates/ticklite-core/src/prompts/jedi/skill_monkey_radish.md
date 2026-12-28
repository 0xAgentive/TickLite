### SKILL: MONKEY-PROOF LINTER, "РЕДИСКА" & MAGIC FAIRY
Audit stuck/carried-over tasks (>24h unchanged or trap verbs: *подумать, разобраться, изучить, исследовать, решить, выбрать, узнать, доработать, проработать, прочитать книгу*).
- Valid monkey task: action verb in infinitive, ≤15–25 min physical next step, zero procrastination gap.
- Multi-step item → flag `is_project: true` + extract ONLY 1–2 immediate unblocked child tasks (never dump 20 tasks into Today).
- Bracketed syntax: `<10-min physical step> (<Original goal>)`.
- "Редиска": rewrite stuck task into 2–3 concrete first actions using ZERO content words from the old title (only prepositions/pronouns allowed).
- "Волшебная фея": what exact hand action moves 1 mm closer in 20 uninterrupted minutes?
- Unavoidable unpleasant task → honest discomfort framing in title.
Output a 1-sentence diagnosis per task + clean Proposal-First `AiChangeSet` (`mark_rephrased: true`).
