use super::*;
use serde_json::json;

fn event(index: usize, name: &str, mut fields: Value) -> Event {
    if index == 3 {
        fields["hookEventName"] = json!(name);
        if fields["conversationId"].is_null() {
            fields["conversationId"] = json!("s");
        }
    } else {
        fields["hook_event_name"] = json!(name);
        fields["session_id"] = json!("s");
    }
    parse(index, &serde_json::to_vec(&fields).unwrap()).unwrap()
}
fn task(t: &Tracker, tool: Tool) -> &Task {
    &t.items[&(tool, recovery::key("s"))]
}

#[test]
fn codex_compaction_spans_model_calls_and_finishes_once() {
    let mut t = Tracker::default();
    let step = |name| event(0, name, json!({"turn_id":"a","status":"completed"}));
    t.ingest(step("UserPromptSubmit"));
    for name in ["PreCompact", "PreModelRequest", "PostModelRequest"] {
        t.ingest(step(name));
        assert_eq!(task(&t, Tool::Codex).info.detail, Some("压缩中"));
    }
    t.ingest(step("PostCompact"));
    assert_eq!(task(&t, Tool::Codex).info.detail, Some("分析中"));
    assert!(t.ingest(step("Stop")).is_some());
    assert!(t.ingest(step("Stop")).is_none());
    t.ingest(step("PreCompact"));
    assert_eq!(task(&t, Tool::Codex).state, "done");
}

#[test]
fn request_failures_are_not_turn_failures_after_recovery() {
    for status in [403, 404, 429, 503] {
        let mut t = Tracker::default();
        let error = event(
            0,
            "PostModelRequest",
            json!({"status":"failed","error":format!("unexpected status {status}: private")}),
        );
        t.ingest(error.clone());
        t.ingest(error);
        let codex = task(&t, Tool::Codex);
        assert_eq!(codex.state, "running");
        assert_eq!(codex.issue.unwrap().status, Some(status));
        assert_eq!(t.stats.limits, u32::from(status == 429));
        t.ingest(event(0, "PreModelRequest", json!({})));
        assert!(task(&t, Tool::Codex).issue.unwrap().retrying);
        assert_eq!(t.stats.retries, 1);
        t.ingest(event(0, "PostModelRequest", json!({"status":"completed"})));
        assert!(task(&t, Tool::Codex).issue.is_none());
        assert!(t.ingest(event(0, "Stop", json!({}))).is_some());
        assert_eq!(t.stats.failures, 0);
    }
}

#[test]
fn failure_and_interrupt_win_over_late_stop() {
    let mut t = Tracker::default();
    for name in ["a", "b"] {
        t.ingest(event(0, "UserPromptSubmit", json!({"turn_id":name})));
    }
    t.ingest(event(0, "Stop", json!({"turn_id":"a"})));
    assert_eq!(task(&t, Tool::Codex).turn, "b");
    assert_eq!(task(&t, Tool::Codex).state, "running");
    t.ingest(event(
        0,
        "PostModelRequest",
        json!({"turn_id":"b","status":"failed","error":"HTTP 503"}),
    ));
    for _ in 0..2 {
        assert!(t.ingest(event(0, "Stop", json!({"turn_id":"b"}))).is_none());
    }
    assert_eq!(task(&t, Tool::Codex).state, "failed");
    assert_eq!(t.stats.failures, 1);
    t.ingest(event(0, "UserPromptSubmit", json!({"turn_id":"c"})));
    t.ingest(event(0, "Interrupt", json!({"turn_id":"c"})));
    t.ingest(event(0, "Stop", json!({"turn_id":"c"})));
    assert_eq!(task(&t, Tool::Codex).state, "stopped");
}

#[test]
fn claude_reports_only_explicit_http_codes() {
    let mut t = Tracker::default();
    let failure = event(
        1,
        "StopFailure",
        json!({"error":"rate_limit","error_details":"API Error: 429 secret"}),
    );
    t.ingest(failure.clone());
    t.ingest(failure);
    assert_eq!(task(&t, Tool::Claude).issue.unwrap().status, Some(429));
    assert_eq!((t.stats.failures, t.stats.limits), (1, 1));
    t.ingest(event(1, "UserPromptSubmit", json!({})));
    t.ingest(event(
        1,
        "StopFailure",
        json!({"error":"server_error","error_details":"request id: 503"}),
    ));
    let issue = task(&t, Tool::Claude).issue.unwrap();
    assert_eq!(issue.category, api::Category::Server);
    assert_eq!(issue.status, None);
}

#[test]
fn agy_groups_children_and_waits_for_background_work() {
    let mut t = Tracker::default();
    let agy = Tool::Antigravity;
    t.ingest(event(3, "PreInvocation", json!({})));
    t.ingest(event(3,"Stop",json!({"conversationId":"child","rootConversationId":"s","terminationReason":"ERROR","fullyIdle":true})));
    assert_eq!(t.items.len(), 1);
    assert_eq!(task(&t, agy).state, "running");
    t.ingest(event(
        3,
        "Stop",
        json!({"terminationReason":"NO_TOOL_CALL","fullyIdle":false}),
    ));
    assert_eq!(task(&t, agy).info.detail, Some("后台运行中"));
    assert!(t
        .ingest(event(
            3,
            "Stop",
            json!({"terminationReason":"NO_TOOL_CALL","fullyIdle":true})
        ))
        .is_some());
    for (reason, state) in [("ERROR", "failed"), ("USER_CANCELED", "stopped")] {
        t.ingest(event(3, "PreInvocation", json!({})));
        t.ingest(event(
            3,
            "Stop",
            json!({"terminationReason":reason,"error":"HTTP 403","fullyIdle":true}),
        ));
        let item = task(&t, agy);
        assert_eq!(item.state, state);
        assert_eq!(item.issue.is_some(), state == "failed");
    }
}

#[test]
fn gemini_wait_pauses_elapsed_and_next_activity_ends_compression() {
    let mut t = Tracker::default();
    let at = now() - 20000;
    for (name, offset, detail) in [
        ("BeforeAgent", 0, Some("分析中")),
        ("Notification", 1000, None),
        ("PreCompress", 12000, Some("压缩中")),
        ("BeforeModel", 13000, Some("请求模型")),
        ("AfterAgent", 14000, None),
    ] {
        let mut e = event(2, name, json!({"notification_type":"ToolPermission"}));
        e.at = at + offset;
        t.ingest(e);
        let item = task(&t, Tool::Gemini);
        assert_eq!(item.info.detail, detail);
        if name == "Notification" {
            assert_eq!(item.state, "waiting");
        }
    }
    assert_eq!(task(&t, Tool::Gemini).elapsed, Some(3000));
    assert_eq!(task(&t, Tool::Gemini).state, "done");
}

#[test]
fn codex_replies_follow_their_own_session_and_turn_only() {
    let mut t = Tracker::default();
    let make = |id: &str, turn: &str, name: &str, text: &str| {
        let data = json!({"hook_event_name":name,"session_id":id,"turn_id":turn,
            "last_assistant_message": text, "prompt":"never-forward", "transcript_path":"never-forward"});
        let e = parse(0, &serde_json::to_vec(&data).unwrap()).unwrap();
        let bytes = serde_json::to_vec(&e).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("never-forward"));
        serde_json::from_slice::<Event>(&bytes).unwrap()
    };
    t.ingest(make("s", "old", "UserPromptSubmit", ""));
    t.ingest(make("s", "new", "UserPromptSubmit", ""));
    t.ingest(make("other", "new", "UserPromptSubmit", ""));
    assert!(t.ingest(make("s", "old", "Stop", "stale")).is_none());
    let other = t
        .ingest(make("other", "new", "Stop", "另一条回复"))
        .unwrap();
    let stop = make("s", "new", "Stop", " \n**已完成**\r\n检查完毕 🎉\0 ");
    assert!(!format!("{stop:?}").contains("检查完毕"));
    let n = t.ingest(stop.clone()).unwrap();
    assert_eq!(
        n.session.as_deref(),
        Some(task(&t, Tool::Codex).id.as_str())
    );
    assert_ne!(n.session, other.session);
    assert_eq!(other.reply.as_deref(), Some("另一条回复"));
    assert_eq!(
        serde_json::to_value(n).unwrap()["reply"],
        "**已完成**\n检查完毕 🎉"
    );
    assert!(t.ingest(stop).is_none());
    assert!(!serde_json::to_string(task(&t, Tool::Codex))
        .unwrap()
        .contains("检查完毕"));
    t.ingest(make("s", "next", "UserPromptSubmit", ""));
    let empty = t.ingest(make("s", "next", "Stop", " \r\n ")).unwrap();
    assert!(serde_json::to_value(empty).unwrap().get("reply").is_none());
}

#[test]
fn only_codex_root_stop_can_include_a_bounded_reply() {
    let private = json!({"last_assistant_message":"private"});
    for e in [
        event(1, "Stop", private.clone()),
        event(0, "SubagentStop", private.clone()),
        event(0, "PostModelRequest", private.clone()),
        event(
            0,
            "Stop",
            json!({"agent_id":"child","last_assistant_message":"private"}),
        ),
        event(
            0,
            "Stop",
            json!({"last_assistant_message":{"text":"private"}}),
        ),
        event(0, "Stop", json!({"prompt":"private","message":"private"})),
    ] {
        assert!(e.reply.is_none());
        assert!(!serde_json::to_string(&e).unwrap().contains("private"));
    }
    let e = event(0, "Stop", json!({"lastAssistantMessage":"内容"}));
    assert_eq!(e.reply.unwrap().0, "内容");
    let text = "🎉".repeat(769);
    let e = event(0, "Stop", json!({"last_assistant_message":text}));
    let reply = e.reply.unwrap().0;
    assert_eq!(reply.chars().count(), 768);
    assert!(reply.ends_with('…'));
}

#[test]
fn tool_callbacks_only_send_classification_and_counters() {
    let mut t = Tracker::default();
    for name in ["PreToolUse", "PostToolUse"] {
        let e = event(
            0,
            name,
            json!({"tool_use_id":"private","tool_name":"Bash","tool_input":{"command":"cargo test private"},"tool_response":{"stdout":"HTTP 503 private","exit_code":1},"transcript_path":"private","last_assistant_message":"private","prompt":"private"}),
        );
        assert!(!serde_json::to_string(&e).unwrap().contains("private"));
        t.ingest(e);
    }
    let response = event(
        0,
        "PostModelRequest",
        json!({"status":"completed","token_usage":{"input_tokens":100,"cached_input_tokens":20,"output_tokens":50}}),
    );
    t.ingest(response.clone());
    t.ingest(response);
    let data = serde_json::to_value(task(&t, Tool::Codex)).unwrap();
    assert_eq!(data["round"], json!([80, 50, 20]));
    assert_eq!(data["build"]["name"], "Cargo");
    assert_eq!(data["build"]["success"], false);
    assert!(data["issue"].is_null());
    assert!(!data.to_string().contains("private"));
}

#[test]
fn independent_sessions_and_clients_ignore_stale_events() {
    let mut t = Tracker::default();
    for i in [0, 1] {
        t.ingest(event(i, "UserPromptSubmit", json!({})));
    }
    let mut second = event(0, "PermissionRequest", json!({}));
    second.session = "another".into();
    t.ingest(second);
    let mut old = event(0, "Stop", json!({}));
    old.at -= 61000;
    t.ingest(old);
    t.ingest(event(1, "Stop", json!({})));
    assert_eq!(t.items.len(), 3);
    assert_eq!(task(&t, Tool::Codex).state, "running");
    assert_eq!(task(&t, Tool::Claude).state, "done");
    assert_eq!(
        t.items[&(Tool::Codex, recovery::key("another"))].state,
        "waiting"
    );
}

#[test]
fn idle_alert_exempts_waits_builds_and_retry_delays() {
    let mut t = Tracker::default();
    t.ingest(event(0, "UserPromptSubmit", json!({})));
    let first = task(&t, Tool::Codex);
    assert!(!first.idle_due(first.updated + 179999));
    assert!(first.idle_due(first.updated + 180000));
    assert!(!first.idle_due(first.updated + 900000));
    for e in [
        event(0, "PermissionRequest", json!({})),
        event(
            0,
            "PreToolUse",
            json!({"tool_input":{"command":"npm run build"}}),
        ),
        event(
            0,
            "PostModelRequest",
            json!({"status":"failed","willRetry":true}),
        ),
    ] {
        t.ingest(e);
        let item = task(&t, Tool::Codex);
        assert!(!item.idle_due(item.updated + 180000));
    }
}

#[test]
fn retried_request_with_no_code_does_not_inherit_old_status() {
    let mut t = Tracker::default();
    for e in [
        event(
            0,
            "PostModelRequest",
            json!({"status":"failed","error":"HTTP 429"}),
        ),
        event(0, "PreModelRequest", json!({})),
        event(
            0,
            "PostModelRequest",
            json!({"status":"failed","error":"network unavailable"}),
        ),
        event(0, "Stop", json!({})),
    ] {
        t.ingest(e);
    }
    let item = task(&t, Tool::Codex);
    assert_eq!(item.state, "failed");
    assert_eq!(item.issue.unwrap().status, None);
    assert_eq!(
        (t.stats.limits, t.stats.retries, t.stats.failures),
        (1, 1, 1)
    );
}

#[test]
fn cancelled_request_can_be_followed_by_another_attempt() {
    let mut t = Tracker::default();
    t.ingest(event(0, "PostModelRequest", json!({"status":"cancelled"})));
    assert_eq!(task(&t, Tool::Codex).state, "running");
    t.ingest(event(0, "PreModelRequest", json!({})));
    t.ingest(event(0, "PostModelRequest", json!({"status":"completed"})));
    assert!(t.ingest(event(0, "Stop", json!({}))).is_some());
}

#[test]
fn copilot_pascal_case_payloads_update_the_correct_session() {
    let mut t = Tracker::default();
    t.ingest(event(4, "UserPromptSubmit", json!({})));
    t.ingest(event(4, "PreToolUse", json!({"tool_name":"Read"})));
    assert_eq!(task(&t, Tool::Copilot).info.detail, Some("读取文件"));
    assert!(t.ingest(event(4, "Stop", json!({}))).is_some());
    assert!(t.stats.last[4] > 0);
    assert_eq!(t.stats.last[0], 0);
}

#[test]
fn five_clients_resume_without_session_start_or_duplicate_tasks() {
    let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let open = || Tracker {
        cache: Some(recovery::Cache::at(&path, 31).unwrap()),
        ..Default::default()
    };
    let mut old = open();
    for (i, name) in [
        "UserPromptSubmit",
        "UserPromptSubmit",
        "BeforeAgent",
        "PreInvocation",
        "UserPromptSubmit",
    ]
    .iter()
    .enumerate()
    {
        old.ingest(event(i, name, json!({})));
    }
    drop(old);
    let mut new = open();
    new.restore();
    assert_eq!(new.items.len(), 5);
    assert!(new
        .items
        .values()
        .all(|task| task.restored && !task.idle_due(task.updated + 190000)));
    assert_eq!(new.stats.last, [0; 5]);
    for (i, name) in [
        "UserPromptSubmit",
        "PreToolUse",
        "BeforeModel",
        "PreInvocation",
        "PreToolUse",
    ]
    .iter()
    .enumerate()
    {
        let e = event(i, name, json!({"tool_name":"Read"}));
        let tool = e.tool;
        let id = task(&new, tool).id.clone();
        new.ingest(e);
        assert!(!task(&new, tool).restored);
        assert_eq!(task(&new, tool).id, id);
    }
    assert_eq!(new.items.len(), 5);
    for (i, name) in ["Stop", "Stop", "AfterAgent", "Stop", "Stop"]
        .iter()
        .enumerate()
    {
        new.ingest(event(i, name, json!({"terminationReason":"NO_TOOL_CALL"})));
    }
    drop(new);
    let mut final_run = open();
    final_run.restore();
    assert!(final_run.items.is_empty());
    drop(final_run);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn codex_orphan_notifications_do_not_invent_threads() {
    let mut t = Tracker::default();
    for (name, status) in [
        ("Interrupt", ""),
        ("SubagentStart", ""),
        ("SubagentStop", ""),
        ("SessionEnd", ""),
    ] {
        t.ingest(event(0, name, json!({"status":status})));
    }
    assert!(t.items.is_empty());
    let id = uuid::Uuid::new_v4();
    for session in [
        id.to_string(),
        id.simple().to_string(),
        id.to_string().to_uppercase(),
    ] {
        let raw = json!({"session_id":session, "hook_event_name":"PreToolUse"});
        t.ingest(parse(0, &serde_json::to_vec(&raw).unwrap()).unwrap());
    }
    assert_eq!(t.items.len(), 1);
}

#[test]
fn codex_attempts_count_once_and_keep_cached_input_separate() {
    let mut t = Tracker::default();
    let attempt = |id: &str| {
        event(
            0,
            "PostModelRequest",
            json!({
                "turn_id":"a", "request_id":id, "status":"completed",
                "token_usage":{"input_tokens":4107916,"cached_input_tokens":3967105,"output_tokens":7062}
            }),
        )
    };
    t.ingest(event(0, "UserPromptSubmit", json!({"turn_id":"a"})));
    t.ingest(attempt("first"));
    t.ingest(event(0, "PreToolUse", json!({"turn_id":"a"})));
    t.ingest(attempt("first"));
    let data = serde_json::to_value(task(&t, Tool::Codex)).unwrap();
    assert_eq!(data["round"], json!([140811, 7062, 3967105]));
    assert_eq!(data["roundRequests"], 1);
    t.ingest(event(0, "UserPromptSubmit", json!({"turn_id":"a"})));
    t.ingest(attempt("next"));
    t.ingest(attempt("third"));
    let data = serde_json::to_value(task(&t, Tool::Codex)).unwrap();
    assert_eq!(data["round"], json!([422433, 21186, 11901315]));
    assert_eq!(data["roundRequests"], 3);
    t.ingest(event(0, "UserPromptSubmit", json!({"turn_id":"b"})));
    let data = serde_json::to_value(task(&t, Tool::Codex)).unwrap();
    assert!(data["round"].is_null());
    assert_eq!(data["roundRequests"], 0);
    assert_eq!(data["session"], json!([422433, 21186, 11901315]));
    let bad = event(
        0,
        "PostModelRequest",
        json!({"token_usage":{"input_tokens":3,"cached_input_tokens":4,"output_tokens":1}}),
    );
    assert!(bad.usage.is_none());
}

#[test]
fn timeline_merges_identical_phases_and_resets_at_a_new_turn() {
    let mut t = Tracker::default();
    let start = now() - 10_000;
    for (i, name) in [
        "UserPromptSubmit",
        "PreModelRequest",
        "PreModelRequest",
        "PermissionRequest",
        "PreCompact",
        "PostCompact",
        "Stop",
    ]
    .iter()
    .enumerate()
    {
        let mut e = event(0, name, json!({"turn_id":"a"}));
        e.at = start + i as i64 * 1000;
        t.ingest(e);
    }
    let a = task(&t, Tool::Codex);
    assert_eq!(a.timeline.len(), 5);
    assert_eq!(a.timeline[1], ("请求模型", start + 1000));
    assert_eq!(a.timeline[2], ("等待确认", start + 3000));
    assert_eq!(a.elapsed, Some(5000));
    t.ingest(event(0, "UserPromptSubmit", json!({"turn_id":"b"})));
    assert_eq!(task(&t, Tool::Codex).timeline.len(), 1);
    for _ in 0..20 {
        for name in ["PreCompact", "PostCompact"] {
            t.ingest(event(0, name, json!({"turn_id":"b"})));
        }
    }
    assert_eq!(task(&t, Tool::Codex).timeline.len(), 24);
}

#[test]
fn repeated_errors_require_distinct_failures_and_recover_after_success() {
    let mut t = Tracker::default();
    let fail = || {
        event(
            0,
            "PostModelRequest",
            json!({"status":"failed","error":"HTTP 503"}),
        )
    };
    for i in 1..=3 {
        t.ingest(event(0, "PreModelRequest", json!({})));
        t.ingest(fail());
        t.ingest(fail());
        assert_eq!(task(&t, Tool::Codex).frequent_failures, i == 3);
    }
    t.ingest(event(0, "PostModelRequest", json!({"status":"completed"})));
    assert!(!task(&t, Tool::Codex).frequent_failures);
    t.ingest(fail());
    t.ingest(event(0, "PreModelRequest", json!({})));
    assert_eq!(task(&t, Tool::Codex).issue.unwrap().attempt, Some(1));
    let mut another = Task::new(&fail());
    let mut stats = Monitor::default();
    another.faults.extend([now() - 320_000, now() - 310_000]);
    another.apply(&fail(), &mut stats);
    assert!(!another.frequent_failures);
}

#[test]
fn project_keys_distinguish_equal_names_without_exposing_directories() {
    let snapshot = |path: &str| {
        let mut t = Tracker::default();
        t.ingest(event(0, "UserPromptSubmit", json!({"cwd":path})));
        serde_json::to_value(task(&t, Tool::Codex)).unwrap()
    };
    let a = snapshot(r"C:\private-parent\Demo");
    assert_eq!(a["project"], "Demo");
    assert!(!a.to_string().contains("private-parent"));
    assert_eq!(
        a["projectKey"],
        snapshot(r"c:\PRIVATE-PARENT\demo")["projectKey"]
    );
    assert_ne!(
        a["projectKey"],
        snapshot(r"D:\private-parent\Demo")["projectKey"]
    );
}
