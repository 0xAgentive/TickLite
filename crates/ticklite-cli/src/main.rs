use anyhow::{bail, Result};
use chrono::Utc;
use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;
use ticklite_core::{
    mcp::{build_overview_json, format_overview_md, handle_jsonrpc_message, parse_smart_view_str},
    recurrence::{next_occurrence, RecurrenceEvalRequest},
    smart_date::parse_quick_add,
    stats::{compute_statistics_bundle, render_statistics_markdown},
    Database,
};

fn resolve_db_path(args: &[String]) -> PathBuf {
    if let Some(p) = flag_value(args, "--db") {
        return PathBuf::from(p);
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let candidate = PathBuf::from(local).join("app.ticklite.client").join("ticklite.db");
        if candidate.is_file() {
            return candidate;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let candidate = PathBuf::from(home).join(".local/share/app.ticklite.client/ticklite.db");
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("./ticklite.db")
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(|s| s.as_str()) else {
        print_help();
        return Ok(());
    };
    let db_path = resolve_db_path(&args);
    let fmt = flag_value(&args, "--format").unwrap_or("json");

    match cmd {
        "mcp-stdio" => {
            let allow_write = args.iter().any(|a| a == "--read-write" || a == "--allow-write");
            let mut db = Database::open(&db_path, "mcp-stdio")?;
            let stdin = io::stdin();
            let stdout = io::stdout();
            let mut out = io::BufWriter::new(stdout.lock());
            for line_res in stdin.lock().lines() {
                let line = line_res?;
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let val: serde_json::Value = match serde_json::from_str(trimmed) {
                    Ok(v) => v,
                    Err(e) => {
                        let err = serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": serde_json::Value::Null,
                            "error": { "code": -32700, "message": format!("Parse error: {e}") }
                        });
                        serde_json::to_writer(&mut out, &err)?;
                        out.write_all(b"\n")?;
                        out.flush()?;
                        continue;
                    }
                };
                let res = handle_jsonrpc_message(&mut db, allow_write, val);
                if let Some(resp) = res.response {
                    serde_json::to_writer(&mut out, &resp)?;
                    out.write_all(b"\n")?;
                    out.flush()?;
                }
            }
        }
        "overview" => {
            let db = Database::open(&db_path, "cli")?;
            let val = build_overview_json(&db)?;
            if fmt == "md" {
                println!("{}", format_overview_md(&val));
            } else {
                println!("{}", serde_json::to_string_pretty(&val)?);
            }
        }
        "view" => {
            let kind = args.get(1).ok_or_else(|| anyhow::anyhow!("missing <kind>"))?;
            let uid_opt = flag_value(&args, "--uid");
            let limit = flag_value(&args, "--limit")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(200);
            let sv = parse_smart_view_str(kind, uid_opt)?;
            let db = Database::open(&db_path, "cli")?;
            if fmt == "md" {
                println!("{}", db.format_view_markdown(&sv, kind, Some("Europe/Moscow"))?);
            } else {
                let items = db.query_smart_view(&sv, limit, 0, Some("Europe/Moscow"))?;
                println!("{}", serde_json::to_string_pretty(&items)?);
            }
        }
        "lists" => {
            let db = Database::open(&db_path, "cli")?;
            let sb = db.get_sidebar_counts(Some("Europe/Moscow"))?;
            let sections = db.list_sections(None)?;
            if fmt == "md" {
                for l in &sb.lists {
                    println!("- `{}` **{}** ({}) — {}", l.uid, l.name, l.kind, l.open_count);
                }
            } else {
                println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "lists": sb.lists, "sections": sections }))?);
            }
        }
        "tags" => {
            let db = Database::open(&db_path, "cli")?;
            let sb = db.get_sidebar_counts(Some("Europe/Moscow"))?;
            if fmt == "md" {
                for tg in &sb.tags {
                    println!("- #{} (`{}`) — {}", tg.label, tg.uid, tg.open_count);
                }
            } else {
                println!("{}", serde_json::to_string_pretty(&sb.tags)?);
            }
        }
        "item" => {
            let uid = args.get(1).ok_or_else(|| anyhow::anyhow!("missing <uid>"))?;
            let db = Database::open(&db_path, "cli")?;
            if fmt == "md" {
                println!("{}", db.format_item_markdown(uid)?);
            } else {
                let det = db.get_item_detail(uid)?;
                println!("{}", serde_json::to_string_pretty(&det)?);
            }
        }
        "calendar" => {
            let now = Utc::now();
            let from_ms = flag_value(&args, "--from")
                .and_then(ticklite_core::db::parse_rfc3339_ms)
                .unwrap_or_else(|| (now - chrono::Duration::days(7)).timestamp_millis());
            let to_ms = flag_value(&args, "--to")
                .and_then(ticklite_core::db::parse_rfc3339_ms)
                .unwrap_or_else(|| (now + chrono::Duration::days(30)).timestamp_millis());
            let db = Database::open(&db_path, "cli")?;
            let items = db.query_calendar_range(from_ms, to_ms, true)?;
            println!("{}", serde_json::to_string_pretty(&items)?);
        }
        "habits" => {
            let db = Database::open(&db_path, "cli")?;
            let habits = db.list_habits()?;
            println!("{}", serde_json::to_string_pretty(&habits)?);
        }
        "focus" => {
            let db = Database::open(&db_path, "cli")?;
            let cfg = db.load_focus_config()?;
            let totals = db.get_focus_totals()?;
            let log = db.list_focus_log(50)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "config": cfg,
                    "totals": { "total_sessions": totals.0, "total_minutes": totals.1, "today_sessions": totals.2, "today_minutes": totals.3 },
                    "log": log,
                }))?
            );
        }
        "import" => {
            let ndjson = args.get(1).ok_or_else(|| anyhow::anyhow!("missing <entities.ndjson>"))?;
            let mut db = Database::open(&db_path, "cli")?;
            let summary = db.import_portable_ndjson(ndjson)?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
        }
        "import-desktop-db" => {
            let tt_db = args.get(1).ok_or_else(|| anyhow::anyhow!("missing <TickTick.db>"))?;
            let mut db = Database::open(&db_path, "cli")?;
            db.ensure_default_inbox()?;
            let summary = db.import_ticktick_desktop_db(tt_db)?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
        }
        "export" => {
            let out_ndjson = args.get(1).ok_or_else(|| anyhow::anyhow!("missing <out.ndjson>"))?;
            let db = Database::open(&db_path, "cli")?;
            let count = db.export_portable_ndjson(out_ndjson)?;
            println!("{}", serde_json::json!({ "exported_entities": count, "out": out_ndjson }));
        }
        "export-vault" => {
            let out_dir = args.get(1).ok_or_else(|| anyhow::anyhow!("missing <out_dir>"))?;
            let db = Database::open(&db_path, "cli")?;
            let count = db.export_markdown_vault(out_dir)?;
            println!("{}", serde_json::json!({ "exported_markdown_files": count, "out_dir": out_dir }));
        }
        "search" => {
            let query = args.get(1).ok_or_else(|| anyhow::anyhow!("missing <query>"))?;
            let include_completed = args.iter().any(|a| a == "--all");
            let db = Database::open(&db_path, "cli")?;
            let res = db.search_fts(query, include_completed, 25)?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        "eval-recurrence" => {
            let mut stdin_str = String::new();
            io::stdin().read_to_string(&mut stdin_str)?;
            let req: RecurrenceEvalRequest = serde_json::from_str(&stdin_str)?;
            let out = next_occurrence(
                &req.rule,
                &req.current_rfc3339,
                req.all_day,
                req.timezone.as_deref(),
            )
            .map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string(&out)?);
        }
        "eval-smart-date" => {
            let mut stdin_str = String::new();
            io::stdin().read_to_string(&mut stdin_str)?;
            let parsed = parse_quick_add(stdin_str.trim(), Utc::now(), Some("Europe/Moscow"));
            println!("{}", serde_json::to_string(&parsed)?);
        }
        "export-snapshot-gz" => {
            let out_gz = args.get(1).ok_or_else(|| anyhow::anyhow!("missing <out.json.gz>"))?;
            let db = Database::open(&db_path, "cli")?;
            let (gz_bytes, stats) = db.export_sync_snapshot_gz()?;
            std::fs::write(out_gz, &gz_bytes)?;
            println!("{}", serde_json::to_string(&stats)?);
        }
        "import-snapshot-gz" => {
            let in_gz = args.get(1).ok_or_else(|| anyhow::anyhow!("missing <in.json.gz>"))?;
            let gz_bytes = std::fs::read(in_gz)?;
            let mut db = Database::open(&db_path, "auto")?;
            let stats = db.import_sync_snapshot_gz(&gz_bytes)?;
            println!("{}", serde_json::to_string(&stats)?);
        }
        "import-focus-json" => {
            let json_path = args.get(1).ok_or_else(|| anyhow::anyhow!("missing <focus_history.json>"))?;
            let raw = std::fs::read_to_string(json_path)?;
            let mut db = Database::open(&db_path, "auto")?;
            let summary = db.import_focus_history_json(&raw)?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
        }
        "stats" => {
            let period = flag_value(&args, "--period").unwrap_or("month");
            let from_opt = flag_value(&args, "--from");
            let to_opt = flag_value(&args, "--to");
            let db = Database::open(&db_path, "cli")?;
            let bundle = compute_statistics_bundle(&db, period, from_opt, to_opt, Some("Europe/Moscow"), true)?;
            if fmt == "md" {
                println!("{}", render_statistics_markdown(&bundle));
            } else {
                println!("{}", serde_json::to_string_pretty(&bundle)?);
            }
        }
        _ => {
            print_help();
            bail!("unknown command: {cmd}");
        }
    }

    Ok(())
}

fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].as_str())
}

fn print_help() {
    eprintln!(
        "ticklite-cli commands (defaults to live AppData ticklite.db if --db omitted):
  mcp-stdio [--db <path>] [--read-write | --allow-write]
  overview [--db <path>] [--format json|md]
  view <kind> [--uid <id>] [--limit N] [--db <path>] [--format json|md]
  lists [--db <path>] [--format json|md]
  tags [--db <path>] [--format json|md]
  item <uid> [--db <path>] [--format json|md]
  calendar [--from RFC3339] [--to RFC3339] [--db <path>]
  habits [--db <path>]
  focus [--db <path>]
  stats [--period day|week|month|year|all] [--from YYYY-MM-DD] [--to YYYY-MM-DD] [--format json|md] [--db <path>]
  import-focus-json <focus.json> [--db <path>]
  search <query> [--db <path>] [--all]
  import <entities.ndjson> --db <sqlite_path>
  import-desktop-db <TickTick.db> --db <sqlite_path>
  export <out.ndjson> --db <sqlite_path>
  export-vault <out_dir> --db <sqlite_path>
  eval-recurrence | eval-smart-date"
    );
}
