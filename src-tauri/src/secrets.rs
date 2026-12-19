use keyring::Entry;

/// One keyring service for everything GemDesk stores (matches the Tauri bundle identifier).
const SERVICE_NAME: &str = "io.github.soulreserve.gemdesk";
const API_KEY_USER: &str = "gemini_api_key";
const SLACK_WEBHOOK_USER: &str = "slack_webhook_url";

fn load_secret(user: &str) -> Result<Option<String>, String> {
    let entry =
        Entry::new(SERVICE_NAME, user).map_err(|e| format!("Keyring init failed: {e}"))?;
    match entry.get_password() {
        Ok(pw) if !pw.trim().is_empty() => Ok(Some(pw)),
        Ok(_) => Ok(None),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Failed to read from OS keyring: {e}")),
    }
}

fn save_secret(user: &str, value: &str) -> Result<(), String> {
    let entry =
        Entry::new(SERVICE_NAME, user).map_err(|e| format!("Keyring init failed: {e}"))?;
    entry
        .set_password(value.trim())
        .map_err(|e| format!("Failed to save to OS keyring: {e}"))
}

fn delete_secret(user: &str) -> Result<(), String> {
    let entry =
        Entry::new(SERVICE_NAME, user).map_err(|e| format!("Keyring init failed: {e}"))?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("Failed to delete from OS keyring: {e}")),
    }
}

// ---- Gemini API key ----

pub fn save_api_key(key: &str) -> Result<(), String> {
    save_secret(API_KEY_USER, key).map_err(|e| format!("Failed to save API key: {e}"))
}

pub fn load_api_key() -> Result<Option<String>, String> {
    load_secret(API_KEY_USER).map_err(|e| format!("Failed to read API key: {e}"))
}

// ---- Slack incoming webhook (#ai-handoff) ----

/// Only allow genuine Slack incoming-webhook URLs, so a typo (or a pasted
/// non-Slack URL) can never make GemDesk post chat text somewhere else.
pub fn validate_slack_webhook(url: &str) -> Result<String, String> {
    let url = url.trim();
    let parsed = reqwest::Url::parse(url).map_err(|_| "That doesn't look like a valid URL.".to_string())?;
    let host_ok = matches!(parsed.host_str(), Some("hooks.slack.com") | Some("hooks.slack-gov.com"));
    if parsed.scheme() != "https" || !host_ok || !parsed.path().starts_with("/services/") {
        return Err(
            "Please paste a Slack incoming webhook URL (https://hooks.slack.com/services/...)."
                .to_string(),
        );
    }
    Ok(url.to_string())
}

pub fn save_slack_webhook(url: &str) -> Result<(), String> {
    if url.trim().is_empty() {
        // Empty input clears the saved webhook.
        return delete_secret(SLACK_WEBHOOK_USER);
    }
    let url = validate_slack_webhook(url)?;
    save_secret(SLACK_WEBHOOK_USER, &url)
        .map_err(|e| format!("Failed to save Slack webhook: {e}"))
}

pub fn load_slack_webhook() -> Result<Option<String>, String> {
    load_secret(SLACK_WEBHOOK_USER).map_err(|e| format!("Failed to read Slack webhook: {e}"))
}

#[cfg(test)]
mod tests {
    use super::validate_slack_webhook;

    #[test]
    fn accepts_real_slack_webhooks() {
        assert!(validate_slack_webhook("https://hooks.slack.com/services/T000/B000/xyz").is_ok());
        assert!(validate_slack_webhook("  https://hooks.slack.com/services/T000/B000/xyz ").is_ok());
    }

    #[test]
    fn rejects_other_urls() {
        assert!(validate_slack_webhook("http://hooks.slack.com/services/T000/B000/xyz").is_err());
        assert!(validate_slack_webhook("https://example.com/services/T000/B000/xyz").is_err());
        assert!(validate_slack_webhook("https://hooks.slack.com.evil.test/services/x").is_err());
        assert!(validate_slack_webhook("not a url").is_err());
    }
}
