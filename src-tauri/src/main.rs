#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod db;
mod gemini;
mod pricing;
mod secrets;

use db::{Conversation, Database, Message, UsageSummary};
use pricing::PricingTable;
use reqwest::Client;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Manager, State, WindowEvent,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

struct AppState {
    db: Database,
    pricing: PricingTable,
    http: Client,
}

fn toggle_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let is_visible = window.is_visible().unwrap_or(false);
        let is_focused = window.is_focused().unwrap_or(false);
        if is_visible && is_focused {
            let _ = window.hide();
        } else {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

#[tauri::command]
fn has_api_key() -> Result<bool, String> {
    Ok(secrets::load_api_key()?.is_some())
}

#[tauri::command]
fn set_api_key(key: String) -> Result<(), String> {
    secrets::save_api_key(&key)
}

#[tauri::command]
fn create_conversation(
    state: State<'_, AppState>,
    title: String,
    model: String,
) -> Result<Conversation, String> {
    state
        .db
        .create_conversation(&title, &model)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_messages(state: State<'_, AppState>, conversation_id: String) -> Result<Vec<Message>, String> {
    state
        .db
        .list_messages(&conversation_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_monthly_usage(state: State<'_, AppState>) -> Result<UsageSummary, String> {
    state.db.monthly_usage_summary().map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_prompt(
    app: AppHandle,
    state: State<'_, AppState>,
    conversation_id: String,
    model: String,
    prompt: String,
) -> Result<String, String> {
    let api_key = secrets::load_api_key()?
        .ok_or_else(|| "No GEMINI_API_KEY saved yet. Open Settings to add your key.".to_string())?;

    gemini::send_message_stream(
        &app,
        &state.http,
        &state.db,
        &state.pricing,
        &api_key,
        &conversation_id,
        &model,
        &prompt,
    )
    .await
}

#[tauri::command]
fn has_slack_webhook() -> Result<bool, String> {
    Ok(secrets::load_slack_webhook()?.is_some())
}

/// Save the #ai-handoff incoming webhook in the OS keyring. An empty string clears it.
#[tauri::command]
fn save_slack_webhook(url: String) -> Result<(), String> {
    secrets::save_slack_webhook(&url)
}

/// Post a message (e.g. a Gemini reply) to the saved Slack incoming webhook.
#[tauri::command]
async fn send_to_slack(state: State<'_, AppState>, message: String) -> Result<(), String> {
    if message.trim().is_empty() {
        return Err("Nothing to send to Slack.".to_string());
    }
    let webhook_url = secrets::load_slack_webhook()?
        .ok_or_else(|| "No Slack webhook saved yet. Add your #ai-handoff webhook under Slack settings.".to_string())?;

    let res = state
        .http
        .post(&webhook_url)
        .json(&serde_json::json!({ "text": message }))
        .send()
        .await
        .map_err(|e| format!("Could not reach Slack: {e}"))?;

    if res.status().is_success() {
        Ok(())
    } else {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        Err(format!("Slack returned HTTP {status}: {}", body.trim()))
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle_main_window(app);
                    }
                })
                .build(),
        )
        .setup(|app| {
            // Store SQLite DB & optional custom pricing.json in XDG data dir
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("failed to resolve app data dir");
            let db = Database::open(&data_dir.join("history.db"))
                .expect("failed to initialize SQLite database");

            let custom_pricing = data_dir.join("pricing.json");
            let pricing = PricingTable::load(if custom_pricing.exists() {
                Some(&custom_pricing)
            } else {
                None
            });

            app.manage(AppState {
                db,
                pricing,
                http: Client::new(),
            });

            // Register global hotkey: Ctrl + Alt + G
            let shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyG);
            if let Err(e) = app.global_shortcut().register(shortcut) {
                eprintln!("Could not register global shortcut Ctrl+Alt+G: {e}");
            }

            // Build system tray icon & menu
            let toggle_item = MenuItem::with_id(app, "toggle", "Show / Hide", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&toggle_item, &quit_item])?;

            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "toggle" => toggle_main_window(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            // Clicking the window close button hides to tray instead of quitting
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            has_api_key,
            set_api_key,
            create_conversation,
            list_messages,
            get_monthly_usage,
            send_prompt,
            has_slack_webhook,
            save_slack_webhook,
            send_to_slack
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

