use chrono::Utc;
use ticklite_core::{db::UpsertItemInput, smart_date::parse_quick_add, Database, SmartView};

#[test]
fn test_fts5_search_and_nested_tags_and_recurrence_rollover() {
    let mut db = Database::open_in_memory("test-pc").unwrap();
    db.ensure_default_inbox().unwrap();

    // Create parent and child tags
    db.conn()
        .execute(
            "INSERT INTO tags(uid, name, label, parent_uid) VALUES ('health', 'health', 'Health', NULL), ('анализы', 'анализы', 'Анализы', 'health')",
            [],
        )
        .unwrap();

    let parsed = parse_quick_add(
        "Сдать липидный профиль завтра в 09:00 #анализы !high",
        Utc::now(),
        Some("Europe/Moscow"),
    );

    let item = db
        .upsert_item(UpsertItemInput {
            uid: None,
            kind: Some("task".into()),
            title: parsed.clean_title,
            desc: Some("Подготовка натощак".into()),
            content: Some("Проверить ApoB и Lp(a)".into()),
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: Some(parsed.priority),
            pinned: Some(true),
            tags: parsed.tags,
            start_at: parsed.due_at.clone(),
            due_at: parsed.due_at,
            all_day: Some(parsed.all_day),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: Some("RRULE:FREQ=DAILY;INTERVAL=1".into()),
            reminders: Some(vec!["TRIGGER:PT0S".into()]),
        })
        .unwrap();

    // FTS5 Russian prefix search
    let fts = db.search_fts("липид ApoB", false, 10).unwrap();
    assert_eq!(fts.items.len(), 1);
    assert_eq!(fts.items[0].uid, item.uid);

    // Recursive tag query via parent tag 'health' should find child tag 'анализы'
    let by_parent = db
        .query_smart_view(&SmartView::Tag { uid: "health".into() }, 50, 0, Some("Europe/Moscow"))
        .unwrap();
    assert_eq!(by_parent.len(), 1);

    // Toggle complete on recurring task -> advances due_at instead of closing
    let orig_due = item.due_at.clone().unwrap();
    let rolled = db.toggle_complete(&item.uid).unwrap().unwrap();
    assert_eq!(rolled.status, "open");
    assert_ne!(rolled.due_at.unwrap(), orig_due);
}
