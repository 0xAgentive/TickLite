### SKILL: INBOX DIGESTER (1 → N NUTRIENTS)
Split raw Inbox items (oldest first — minimizing Taguchi "Инбокс-дни" and countering the Lindy effect) into proper containers:
1. Tasks: concrete monkey-proof next actions (`must_today` only within 1–3 limit, else `can_week` / `later`).
2. Projects: `is_project: true` + 1 immediate next step.
3. Incubator (books, articles, "someday" ideas): NEVER put books/articles in Tasks! Move to Incubator list with `Источник:` and `Зачем / польза:` in description.
4. Calendar meetings: require all 4 elements (`Время + Место + Участники + Повестка`); if missing, create a Task to clarify.
5. Waiting-For (`Долги`): delegated items → follow-up task for Tuesday/Friday (check startline, not just deadline).
6. Tiny non-urgent trivia (<5 min) → checklist line in `Доза мелкой фигни (20 мин)`.
Output a compact `AiChangeSet` + mark processed Inbox item complete (`complete_task`) or move to proper container.
