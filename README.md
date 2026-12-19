# GemDesk

A lightweight, local-first **Linux desktop client for Gemini** built with **Tauri v2 and Rust**.

GemDesk is a Bring-Your-Own-Key (BYO-key) alternative to keeping another browser tab open—with your API key stored in the Linux OS keyring, local SQLite chat history, a global quick-toggle hotkey (`Ctrl+Alt+G`), and a live monthly token/cost counter.

## Features
- **OS Keyring Security:** Stores your `GEMINI_API_KEY` via `libsecret` (GNOME Keyring / KWallet) instead of plain text.
- **Local-First History:** Saves conversations and token logs locally in SQLite (`~/.local/share/io.github.soulreserve.gemdesk/history.db`).
- **Live Token & Cost Counter:** Tracks monthly input/output tokens and estimated USD spend per message using an editable `pricing.json`.
- **Global Hotkey & System Tray:** Press `Ctrl+Alt+G` to toggle the window from anywhere. Closing the window hides it to the tray.

## 3-Step Setup
1. **Download** the latest `.AppImage` or `.deb` from the [Releases](https://github.com/Soulreserve/GemDesk/releases) page (for `.AppImage`, run `chmod +x GemDesk*.AppImage`).
2. **Get an API Key** from [Google AI Studio](https://aistudio.google.com/).
3. **Launch GemDesk**, paste your key into the top bar, click **Save Key**, and press `Ctrl+Alt+G` anytime you need it.

## Using Google AI Pro or Ultra Monthly Credits
GemDesk uses a standard Gemini API key, which is billed separately from the consumer web app—**but if you subscribe to Google AI Pro or AI Ultra, your plan includes monthly API credits** that work with GemDesk:

- **Google AI Pro:** **$10/month** in Gemini API credits
- **Google AI Ultra:** **$40/month** (Ultra 5x) or **$100/month** (Ultra 20x)

*(Credits accumulate month to month, and each monthly grant is valid for 12 months. Personal `@gmail.com` accounts only—not included with Google AI Plus or Google Workspace plans.)*

### How to claim them in ~5 minutes
1. Open [Google AI Studio](https://aistudio.google.com/) and click **Claim monthly credits** in the left menu.
2. Select your Google Cloud project and API key (or keep the auto-created **Default Gemini Project**).
3. Link or create a **Prepay** Cloud Billing account with a **$5 minimum deposit** (required to activate the account—your promotional monthly credits are typically spent *before* your $5 deposit, as long as your paid balance stays above $0).
4. Review the terms, click **Redeem and Continue**, and leave **Auto-apply** checked so future monthly grants apply automatically.
5. *(Recommended)* Set a **monthly project spend cap** on the AI Studio **Spend** page to stay strictly within your included monthly credit, then paste that API key into GemDesk.

## Build from Source
```bash
npm install
npm run tauri dev      # Run locally
npm run tauri build    # Build .AppImage and .deb packages
```

## Customizing Model Pricing

GemDesk ships with bundled rates in `config/default_pricing.json`. To override them without recompiling, place a modified `pricing.json` in:

```
~/.local/share/io.github.soulreserve.gemdesk/pricing.json
```

## Support

GemDesk is free and open source. If it saves you time or earns a spot on your desktop, optional tips via [GitHub Sponsors](https://github.com/sponsors/Soulreserve) help cover API testing costs and ongoing Linux builds.
