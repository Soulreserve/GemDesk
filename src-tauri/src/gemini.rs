use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::db::{Database, UsageSummary};
use crate::pricing::{CostBreakdown, PricingTable};

const GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models";

#[derive(Debug, Serialize)]
struct GenerateRequest {
    contents: Vec<ContentPayload>,
}

#[derive(Debug, Serialize)]
struct ContentPayload {
    role: String,
    parts: Vec<PartPayload>,
}

#[derive(Debug, Serialize)]
struct PartPayload {
    text: String,
}

#[derive(Debug, Deserialize)]
struct SseChunk {
    candidates: Option<Vec<Candidate>>,
    #[serde(rename = "usageMetadata")]
    usage_metadata: Option<UsageMetadata>,
}

#[derive(Debug, Deserialize)]
struct Candidate {
    content: Option<CandidateContent>,
}

#[derive(Debug, Deserialize)]
struct CandidateContent {
    parts: Option<Vec<CandidatePart>>,
}

#[derive(Debug, Deserialize)]
struct CandidatePart {
    text: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UsageMetadata {
    #[serde(rename = "promptTokenCount", default)]
    prompt_token_count: i64,
    #[serde(rename = "cachedContentTokenCount", default)]
    cached_content_token_count: i64,
    #[serde(rename = "candidatesTokenCount", default)]
    candidates_token_count: i64,
    #[serde(rename = "thoughtsTokenCount", default)]
    thoughts_token_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct StreamChunkEvent {
    pub conversation_id: String,
    pub delta: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageUpdatedEvent {
    pub conversation_id: String,
    pub message_id: i64,
    pub turn_cost: CostBreakdown,
    pub monthly_summary: UsageSummary,
}

/// Parse one SSE line; emit text deltas to the frontend and remember the latest usage metadata.
fn handle_sse_line(
    app: &AppHandle,
    conversation_id: &str,
    line: &str,
    full_reply: &mut String,
    last_usage: &mut Option<UsageMetadata>,
) {
    let line = line.trim();
    let Some(json_str) = line.strip_prefix("data:") else {
        return;
    };
    let json_str = json_str.trim();
    if json_str.is_empty() || json_str == "[DONE]" {
        return;
    }

    if let Ok(parsed) = serde_json::from_str::<SseChunk>(json_str) {
        if let Some(candidates) = parsed.candidates {
            for cand in candidates {
                if let Some(content) = cand.content {
                    if let Some(parts) = content.parts {
                        for part in parts {
                            if let Some(delta) = part.text {
                                if !delta.is_empty() {
                                    full_reply.push_str(&delta);
                                    let _ = app.emit(
                                        "gemini://chunk",
                                        StreamChunkEvent {
                                            conversation_id: conversation_id.to_string(),
                                            delta,
                                        },
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(usage) = parsed.usage_metadata {
            *last_usage = Some(usage);
        }
    }
}

/// Streams a prompt turn from Gemini SSE, emits `gemini://chunk` and `gemini://usage`
/// events to the frontend, and saves both turns into SQLite.
pub async fn send_message_stream(
    app: &AppHandle,
    client: &Client,
    db: &Database,
    pricing: &PricingTable,
    api_key: &str,
    conversation_id: &str,
    model: &str,
    user_prompt: &str,
) -> Result<String, String> {
    // 1. Load existing thread history and save the new user message immediately
    let history = db
        .list_messages(conversation_id)
        .map_err(|e| format!("DB read failed: {e}"))?;

    db.save_message(conversation_id, "user", user_prompt, model, None)
        .map_err(|e| format!("DB save user message failed: {e}"))?;

    let mut contents: Vec<ContentPayload> = history
        .into_iter()
        .filter(|m| m.role == "user" || m.role == "model")
        .map(|m| ContentPayload {
            role: m.role,
            parts: vec![PartPayload { text: m.content }],
        })
        .collect();

    contents.push(ContentPayload {
        role: "user".to_string(),
        parts: vec![PartPayload {
            text: user_prompt.to_string(),
        }],
    });

    // 2. Call the Gemini SSE endpoint
    let clean_model = model.trim().trim_start_matches("models/");
    let url = format!("{GEMINI_BASE_URL}/{clean_model}:streamGenerateContent?alt=sse");

    let response = client
        .post(&url)
        .header("x-goog-api-key", api_key)
        .json(&GenerateRequest { contents })
        .send()
        .await
        .map_err(|e| format!("HTTP request failed: {e}"))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("Gemini API error ({status}): {body}"));
    }

    // 3. Stream bytes, split SSE lines on byte boundaries (so a multi-byte UTF-8
    //    character split across network chunks is never corrupted), and parse each
    //    `data: {...}` payload.
    let mut byte_stream = response.bytes_stream();
    let mut line_buffer: Vec<u8> = Vec::new();
    let mut full_reply = String::new();
    let mut last_usage: Option<UsageMetadata> = None;

    while let Some(chunk_res) = byte_stream.next().await {
        let bytes = chunk_res.map_err(|e| format!("Stream read error: {e}"))?;
        line_buffer.extend_from_slice(&bytes);

        while let Some(newline_idx) = line_buffer.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = line_buffer.drain(..=newline_idx).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            handle_sse_line(app, conversation_id, &line, &mut full_reply, &mut last_usage);
        }
    }

    // Flush a trailing line that arrived without a final newline.
    if !line_buffer.is_empty() {
        let line = String::from_utf8_lossy(&line_buffer);
        handle_sse_line(app, conversation_id, &line, &mut full_reply, &mut last_usage);
        line_buffer.clear();
    }

    // 4. Calculate token cost (include thinking tokens in billable output)
    let cost_breakdown = last_usage.map(|u| {
        let billable_output = u.candidates_token_count + u.thoughts_token_count;
        pricing.calculate(
            clean_model,
            u.prompt_token_count,
            u.cached_content_token_count,
            billable_output,
        )
    });

    // 5. Persist model reply + usage metadata to SQLite and notify the CostBadge UI
    let message_id = db
        .save_message(
            conversation_id,
            "model",
            &full_reply,
            clean_model,
            cost_breakdown.as_ref(),
        )
        .map_err(|e| format!("DB save model message failed: {e}"))?;

    if let Some(turn_cost) = cost_breakdown {
        let monthly_summary = db
            .monthly_usage_summary()
            .map_err(|e| format!("DB summary failed: {e}"))?;

        let _ = app.emit(
            "gemini://usage",
            UsageUpdatedEvent {
                conversation_id: conversation_id.to_string(),
                message_id,
                turn_cost,
                monthly_summary,
            },
        );
    }

    Ok(full_reply)
}

