use super::*;
use panda_core::Call;

const FIXTURE: &str = include_str!("../../../../cli/tests/fixtures/pi-v3.jsonl");

fn export(disk: &mut Disk) -> Result<Vec<Value>> {
    let mut file = Vec::new();
    disk.export_pi(&mut file)?;
    std::str::from_utf8(&file)?
        .lines()
        .map(|s| Ok(serde_json::from_str(s)?))
        .collect()
}

#[test]
fn malformed_imports_roll_back_every_session_and_tree_row() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Disk::open(dir.path(), dir.path(), None)?;
    for extra in [
        "bad JSON",
        r#"{"type":"custom","id":"root","parentId":null}"#,
        r#"{"type":"custom","id":"bad","parentId":"missing"}"#,
        r#"{"type":"compaction","id":"bad","parentId":"b-answer","firstKeptEntryId":"keep","summary":"foreign"}"#,
    ] {
        let input = format!("{FIXTURE}{extra}\n");
        assert!(Disk::import_pi(dir.path(), dir.path(), input.as_bytes()).is_err());
        assert_eq!(db.list(dir.path())?, [db.id()]);
    }
    Ok(())
}

#[test]
fn switching_branches_restores_only_their_own_edits_and_compaction() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let edit = json!({"type":"context_edit","id":"edit","parentId":"a-answer","targetId":"result","replacement":{"content":"replacement"},"timestamp":"2026-01-02T00:00:00Z"});
    let input = format!("{FIXTURE}{edit}\n");
    let mut db = Disk::import_pi(dir.path(), dir.path(), input.as_bytes())?;
    let state = db.load()?;
    assert!(
        state
            .projected()
            .iter()
            .any(|m| matches!(m,Message::Result{text,..} if text=="replacement"))
    );
    let tree = db.tree()?;
    let sibling = tree.iter().find(|e| e.text == "sibling answer").unwrap().id;
    let current = tree.iter().find(|e| e.current).unwrap().id;
    db.navigate(sibling)?;
    let b = db.load()?;
    assert!(b.checkpoint.is_none() && b.context_edits.is_empty());
    assert_eq!(b.history.len(), 3);
    let records = export(&mut db)?;
    let marker = records.last().unwrap();
    assert_eq!(marker["parentId"], "b-answer");
    assert_eq!(marker["type"], "custom");
    db.navigate(current)?;
    assert_eq!(db.load()?.projected(), state.projected());
    Ok(())
}

#[test]
fn pi_round_trip_preserves_the_responder_on_each_branch() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut db = Disk::open(root, root, None)?;
    let append = |db: &mut Disk, text: &str, provider: &str, model: &str| -> Result<i64> {
        let mut s = db.load()?;
        s.history.push(Message::User(format!("ask {text}")));
        s.responders.insert(
            s.history.len(),
            panda_core::ModelId {
                provider: provider.into(),
                model: model.into(),
            },
        );
        s.history.push(Message::Assistant {
            text: text.into(),
            calls: vec![],
        });
        db.save(&mut s)?;
        Ok(db.tree()?.into_iter().find(|e| e.current).unwrap().id)
    };
    let common = append(&mut db, "common", "anthropic", "first")?;
    append(&mut db, "left", "openai", "second")?;
    db.navigate(common)?;
    append(&mut db, "right", "google", "third")?;

    let mut input = Vec::new();
    db.export_pi(&mut input)?;
    let mut copy = Disk::import_pi(root, root, input.as_slice())?;
    assert!(copy.tree()?.iter().any(|e| e.current && e.text == "right"));
    for (text, provider, model) in [("left", "openai", "second"), ("right", "google", "third")] {
        let target = copy.tree()?.into_iter().find(|e| e.text == text).unwrap();
        copy.navigate(target.id)?;
        let s = copy.load()?;
        assert_eq!(
            s.responders
                .iter()
                .map(|(&index, id)| (index, id.provider.as_str(), id.model.as_str()))
                .collect::<Vec<_>>(),
            [(1, "anthropic", "first"), (3, provider, model)]
        );
    }
    Ok(())
}

#[test]
fn labels_from_existing_imports_are_migrated_by_session_and_original_target() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let import = |label: &str| {
        let event = json!({"type":"label","id":"label","parentId":"a-answer","targetId":"sibling","label":label});
        Disk::import_pi(root, root, format!("{FIXTURE}{event}\n").as_bytes())
    };
    let a = import("first")?.id();
    let b = import("second")?.id();
    let conn = Connection::open(root.join("sessions.sqlite3"))?;
    conn.execute_batch(
        "DROP TABLE tree_labels; DROP TABLE session_id_floor; PRAGMA user_version=1;",
    )?;
    for (id, label) in [(a, "first"), (b, "second")] {
        let mut db = Disk::open(root, root, Some(id))?;
        let labeled: Vec<_> = db
            .tree()?
            .into_iter()
            .filter(|e| e.label.is_some())
            .collect();
        assert_eq!(labeled.len(), 1);
        assert_eq!(labeled[0].label.as_deref(), Some(label));
        assert_eq!(labeled[0].text, "sibling only");
        assert_eq!(
            export(&mut db)?
                .iter()
                .filter(|e| e["type"] == "label")
                .count(),
            1
        );
    }
    Ok(())
}

#[test]
fn exports_native_checkpoint_images_and_matching_tool_name() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Disk::open(dir.path(), dir.path(), None)?;
    let mut s = db.load()?;
    s.name = "Review".into();
    s.history = vec![
        Message::User("root".into()),
        Message::Reasoning("think".into()),
        Message::Assistant {
            text: String::new(),
            calls: vec![Call {
                id: "call".into(),
                name: "read".into(),
                args: json!({"path":"image"}),
            }],
        },
        Message::Result {
            details: None,
            id: "call".into(),
            text: "image".into(),
            images: vec!["data:image/png;base64,YQ==".into()],
            is_error: false,
            nested_reads: vec![],
            nested_writes: vec![],
        },
        Message::Assistant {
            text: "done".into(),
            calls: vec![],
        },
    ];
    s.checkpoint = Some(Checkpoint {
        through: 1,
        summary: "summary".into(),
        ..Default::default()
    });
    db.save(&mut s)?;
    let records = export(&mut db)?;
    std::thread::sleep(std::time::Duration::from_millis(3));
    let again = export(&mut db)?;
    // The synthetic session name is attached to the active leaf at export.
    assert_eq!(records[..records.len() - 1], again[..again.len() - 1]);
    assert_eq!(records[3]["message"]["toolName"], "read");
    assert_eq!(records[5]["firstKeptEntryId"], records[2]["id"]);
    let input = records
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let copy = Disk::import_pi(dir.path(), dir.path(), input.as_bytes())?.load()?;
    assert_eq!(copy.name, s.name);
    assert_eq!(copy.projected(), s.projected());
    let prompt = db.tree()?.into_iter().find(|e| e.is_prompt).unwrap();
    db.set_tree_label(prompt.id, "native")?;
    let labeled = export(&mut db)?;
    let edit = labeled.iter().find(|e| e["type"] == "label").unwrap();
    assert_eq!(edit["targetId"], labeled[1]["id"]);
    assert_eq!(edit["label"], "native");
    Ok(())
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(32))]
    #[test]
    fn opaque_payloads_survive_without_entering_context(
        values in proptest::collection::vec((proptest::prelude::any::<i64>(), ".{0,48}"), 0..12)
    ) {
        let root=tempfile::tempdir().unwrap();
        let opaque=json!({"type":"custom","customType":"example.future","id":"panda-10",
            "parentId":"a-answer","timestamp":"2026-01-02T00:00:00Z","data":values});
        let mut db=Disk::import_pi(root.path(),root.path(),format!("{FIXTURE}{opaque}\n").as_bytes()).unwrap();
        let before=db.load().unwrap().projected();
        proptest::prop_assert_eq!(before.len(),5);
        let records=export(&mut db).unwrap();
        proptest::prop_assert_eq!(records.last(),Some(&opaque));
    }
}

#[test]
fn unfinished_tool_calls_are_archived_without_execution() -> Result<()> {
    let root = tempfile::tempdir()?;
    let partial = FIXTURE
        .lines()
        .take_while(|line| !line.contains("\"id\": \"result\""))
        .collect::<Vec<_>>()
        .join("\n");
    let mut db = Disk::import_pi(root.path(), root.path(), partial.as_bytes())?;
    assert!(db.load()?.active);
    assert_eq!(export(&mut db)?.last().unwrap()["id"], "call");
    panda_core::acknowledge(&mut db)?;
    assert!(!db.load()?.active);
    assert_eq!(export(&mut db)?.last().unwrap()["message"]["isError"], true);
    Ok(())
}

#[test]
fn import_tracks_branch_preferences_and_rejects_foreign_context_edit_in_memory() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let lines = [
        json!({"type":"session","version":3,"id":"branch-prefs","cwd":"/tmp","timestamp":"2026-01-01T00:00:00Z"}),
        json!({"type":"model_change","id":"m0","parentId":null,"provider":"anthropic","modelId":"claude-a","timestamp":"2026-01-01T00:00:01Z"}),
        json!({"type":"thinking_level_change","id":"t0","parentId":"m0","thinkingLevel":"high","timestamp":"2026-01-01T00:00:02Z"}),
        json!({"type":"message","id":"u0","parentId":"t0","message":{"role":"user","content":"root"},"timestamp":"2026-01-01T00:00:03Z"}),
        // Branch A overrides model and clears thinking.
        json!({"type":"model_change","id":"ma","parentId":"u0","provider":"openai","modelId":"gpt-a","timestamp":"2026-01-01T00:00:04Z"}),
        json!({"type":"thinking_level_change","id":"ta","parentId":"ma","thinkingLevel":"off","timestamp":"2026-01-01T00:00:05Z"}),
        json!({"type":"message","id":"aa","parentId":"ta","message":{"role":"assistant","provider":"openai","model":"gpt-a","content":[{"type":"text","text":"answer-a"}]},"timestamp":"2026-01-01T00:00:06Z"}),
        // Branch B inherits m0/t0 from u0 without seeing branch A's changes.
        json!({"type":"message","id":"ab","parentId":"u0","message":{"role":"assistant","provider":"anthropic","model":"claude-a","content":[{"type":"text","text":"answer-b"}]},"timestamp":"2026-01-01T00:00:07Z"}),
    ];
    let base: String = lines.iter().map(|v| format!("{v}\n")).collect();
    let mut db = Disk::import_pi(dir.path(), dir.path(), base.as_bytes())?;

    // Active tip is branch B.
    let state_b = db.load()?;
    assert_eq!(
        state_b
            .model
            .as_ref()
            .map(|m| (m.provider.as_str(), m.model.as_str())),
        Some(("anthropic", "claude-a"))
    );
    assert_eq!(state_b.reasoning.as_deref(), Some("high"));

    // Navigate to branch A.
    let node_a = db
        .tree()?
        .into_iter()
        .find(|e| e.text == "answer-a")
        .unwrap()
        .id;
    db.navigate(node_a)?;
    let state_a = db.load()?;
    assert_eq!(
        state_a
            .model
            .as_ref()
            .map(|m| (m.provider.as_str(), m.model.as_str())),
        Some(("openai", "gpt-a"))
    );
    assert_eq!(state_a.reasoning, None);

    // A context_edit on branch B targeting an entry on branch A must still be rejected.
    let cross_edit = json!({"type":"context_edit","id":"bad-edit","parentId":"ab","targetId":"aa","replacement":{"content":"nope"},"timestamp":"2026-01-01T00:00:08Z"});
    let bad = format!("{base}{cross_edit}\n");
    assert!(Disk::import_pi(dir.path(), dir.path(), bad.as_bytes()).is_err());
    Ok(())
}
