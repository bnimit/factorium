//! A small Chat Completions protocol check. No user input or tool execution.
use super::{Endpoint, Feature};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

fn body(ep: &Endpoint, feature: Feature) -> Value {
    let prompt = match feature {
        Feature::Text | Feature::Stream => "Reply OK",
        Feature::Structured => "Return a JSON object with ok set to true",
        Feature::Tools => "Call confirm with an empty object",
    };
    let mut request = json!({"model":ep.model,"messages":[{"role":"user","content":prompt}],
        "max_tokens":32,"stream":feature==Feature::Stream});
    match feature {
        Feature::Text => {}
        Feature::Stream => request["stream_options"] = json!({"include_usage":true}),
        Feature::Structured => {
            request["response_format"] = json!({"type":"json_schema","json_schema":{
            "name":"check","strict":true,"schema":{"type":"object","properties":{"ok":{"type":"boolean"}},
            "required":["ok"],"additionalProperties":false}}})
        }
        Feature::Tools => {
            request["tools"] = json!([{"type":"function","function":{"name":"confirm","parameters":{
                "type":"object","properties":{},"additionalProperties":false}}}]);
            request["tool_choice"] = json!({"type":"function","function":{"name":"confirm"}});
        }
    }
    request
}
fn only(value: &Value) -> Result<&Value> {
    let [item] = value.as_array().context("array")?.as_slice() else {
        anyhow::bail!("expected one item")
    };
    Ok(item)
}
fn usage(u: &Value) -> Result<(u64, u64)> {
    let input = u["prompt_tokens"].as_u64().context("missing input")?;
    let output = u["completion_tokens"].as_u64().context("missing output")?;
    ensure!(
        (1..=512).contains(&input)
            && (1..=32).contains(&output)
            && u["total_tokens"] == input + output
    );
    ensure!(
        u.as_object().context("usage")?.len() == 3,
        "unknown metering dimension"
    );
    Ok((input, output))
}
fn envelope<'a>(value: &'a Value, ep: &Endpoint) -> Result<&'a str> {
    ensure!(value["model"] == ep.model && value.get("error").is_none());
    value["id"]
        .as_str()
        .filter(|s| crate::segment(s))
        .context("receipt")
}
fn completion(raw: &[u8], ep: &Endpoint, feature: Feature) -> Result<(u64, u64)> {
    let v: Value = serde_json::from_slice(raw)?;
    envelope(&v, ep)?;
    let c = only(&v["choices"])?;
    let msg = &c["message"];
    ensure!(
        c["index"] == 0
            && msg["role"] == "assistant"
            && msg["refusal"].is_null()
            && msg["function_call"].is_null()
    );
    if feature == Feature::Tools {
        ensure!(c["finish_reason"] == "tool_calls" && msg["content"].is_null());
        let tool = only(&msg["tool_calls"])?;
        ensure!(
            tool["type"] == "function"
                && tool["function"]["name"] == "confirm"
                && tool["id"].as_str().is_some_and(crate::segment)
                && serde_json::from_str::<Value>(
                    tool["function"]["arguments"]
                        .as_str()
                        .context("arguments")?
                )? == json!({})
        );
    } else {
        ensure!(c["finish_reason"] == "stop" && msg["tool_calls"].is_null());
        let text = msg["content"].as_str().context("content")?;
        if feature == Feature::Structured {
            ensure!(serde_json::from_str::<Value>(text)? == json!({"ok":true}));
        } else {
            ensure!(text == "OK");
        }
    }
    usage(&v["usage"])
}

// Only a text sequence, one stop, one usage frame and one terminal marker.
// Buffer at most 16 KiB so split UTF-8 and TCP frame boundaries are harmless.
fn stream(raw: &[u8], ep: &Endpoint) -> Result<(u64, u64)> {
    let mut id = None;
    let mut text = String::new();
    let mut stopped = false;
    let mut done = false;
    let mut units = None;
    let s = std::str::from_utf8(raw)?.replace("\r\n", "\n");
    ensure!(s.ends_with("\n\n"));
    for frame in s.split_terminator("\n\n") {
        ensure!(!done);
        let data = frame.strip_prefix("data:").context("frame")?.trim();
        if data == "[DONE]" {
            ensure!(units.is_some());
            done = true;
            continue;
        }
        let v: Value = serde_json::from_str(data)?;
        let current = envelope(&v, ep)?;
        ensure!(id.get_or_insert_with(|| current.to_owned()) == current);
        if stopped {
            ensure!(units.is_none() && v["choices"] == json!([]));
            units = Some(usage(&v["usage"])?);
            continue;
        }
        let c = only(&v["choices"])?;
        ensure!(c["index"] == 0 && v["usage"].is_null());
        let delta = &c["delta"];
        ensure!(
            delta
                .as_object()
                .context("delta")?
                .keys()
                .all(|k| matches!(k.as_str(), "role" | "content"))
        );
        ensure!(delta["role"].is_null() || delta["role"] == "assistant");
        if !delta["content"].is_null() {
            text.push_str(delta["content"].as_str().context("text")?)
        }
        if !c["finish_reason"].is_null() {
            ensure!(c["finish_reason"] == "stop" && text == "OK");
            stopped = true
        }
    }
    ensure!(done);
    units.context("unsettled")
}

pub(super) async fn probe(ep: &Endpoint, feature: Feature) -> Result<(u64, u64)> {
    let mut response = ep
        .client()
        .await?
        .post(format!("{}/chat/completions", ep.base))
        .json(&body(ep, feature))
        .send()
        .await?;
    ensure!(response.status() == 200);
    let mime = response
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.split(';').next())
        .context("missing content type")?;
    let expected = if feature == Feature::Stream {
        "text/event-stream"
    } else {
        "application/json"
    };
    ensure!(mime.trim().eq_ignore_ascii_case(expected));
    let mut raw = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(raw.len() + chunk.len() <= 16384);
        raw.extend_from_slice(&chunk);
    }
    if feature == Feature::Stream {
        stream(&raw, ep)
    } else {
        completion(&raw, ep, feature)
    }
}
