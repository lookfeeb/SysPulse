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
    &t.items[&(tool, "s".into())]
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
fn only_classification_and_counters_leave_the_hook() {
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
    assert_eq!(t.items[&(Tool::Codex, "another".into())].state, "waiting");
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
