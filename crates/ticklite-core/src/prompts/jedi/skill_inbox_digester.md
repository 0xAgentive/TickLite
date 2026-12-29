### SKILL: INBOX PROCESSING (1 → N)
Split raw Inbox items (oldest first — so old items stop piling up and losing relevance) into proper containers:
1. Tasks: concrete, easy-to-start next actions (`must_today` only within the 1–3 focus limit, otherwise `can_week` / `later`).
2. Projects: `is_project: true` + 1 immediate unblocked next step.
3. Incubator (books, articles, "someday" ideas): NEVER put books/articles in Tasks! Move to the Incubator list with `Источник:` and `Зачем / польза:` in the description.
4. Calendar meetings: require all 4 elements (`Время + Место + Участники + Повестка`); if any are missing, create a Task to clarify them.
5. Waiting-For (`Долги`): delegated items → create a follow-up task for Tuesday/Friday (check early, not just on the deadline).
6. Tiny non-urgent trivia (<5 min) → checklist line in `Список мелких дел (20 мин)`.
Output a compact `AiChangeSet` + mark processed Inbox items complete (`complete_task`) or move them to the proper container.
