//! Only inspect client error records. Never forward messages, URLs or headers.
use super::Value;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Issue {
    pub category: Category,
    pub status: Option<u16>,
    pub retrying: bool,
    pub attempt: Option<u16>,
    pub limit: Option<u16>,
}

fn number(v: &Value) -> Option<u16> {
    v.as_u64()
        .and_then(|n| n.try_into().ok())
        .or_else(|| v.as_str()?.parse().ok())
}

fn status(v: &Value) -> Option<u16> {
    [
        "http_status_code",
        "httpStatusCode",
        "apiErrorStatus",
        "status_code",
        "statusCode",
        "httpStatus",
        "status",
        "code",
        "error_code",
    ]
    .iter()
    .filter_map(|key| number(&v[*key]))
    .find(|n| (400..600).contains(n))
}

// Some clients only write "request failed (code 429)" or "API Error: 403".
// Do not mistake ports, token counts, request IDs or arbitrary numbers for HTTP.
fn message_status(text: &str) -> Option<u16> {
    let mut prev = "";
    for word in text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .take(80)
    {
        if word.len() == 3
            && (prev.is_empty()
                || ["status", "code", "http", "error", "statuscode"]
                    .iter()
                    .any(|s| prev.eq_ignore_ascii_case(s)))
        {
            if let Some(n) = word.parse().ok().filter(|n| (400..600).contains(n)) {
                return Some(n);
            }
        }
        prev = word;
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) enum Category {
    Limit,
    Server,
    Auth,
    Other,
}
pub(super) fn issue(v: &Value) -> Issue {
    let error = &v["error"];
    let category = match error.as_str() {
        Some("rate_limit") => Category::Limit,
        Some("server_error") => Category::Server,
        Some("authentication_failed") => Category::Auth,
        _ => Category::Other,
    };
    let code = status(v)
        .or_else(|| status(error))
        .or_else(|| status(&v["error_details"]))
        .or_else(|| {
            [
                v["error_details"].as_str(),
                error["message"].as_str(),
                error.as_str(),
            ]
            .into_iter()
            .flatten()
            .find_map(message_status)
        });
    Issue {
        status: code,
        category,
        retrying: v["willRetry"] == true || v["will_retry"] == true,
        attempt: number(&v["attempt"]).filter(|n| *n > 0),
        limit: number(&v["maxRetries"]).filter(|n| *n > 0),
    }
}
