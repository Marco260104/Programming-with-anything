# Privacy policy

Effective date: 10 December 2026

## Scope

This policy covers the Programming with anything desktop app. The app runs locally and does not require a Programming with anything account.

## Data stored on your device

Programming with anything does not collect, sell, share, or receive your personal data through its own services. The app never sends anything to an AI provider: prompts and project content leave your computer only when you copy them and paste them into a service yourself, and that service's own policies then apply.

Programming with anything stores projects, chats, settings and imported skills in a local workspace file on your computer. That file is not encrypted and can contain paths and conversation content; review it before sharing.

The maintainers do not receive local chats, files, credentials, or diagnostics through a Programming with anything telemetry or analytics service. Local data remains until you delete it or remove the app's data directory; uninstalling may not remove that directory automatically.

## Information you share with other services

When you paste a prompt — which can include your request, the project tree, file contents, command output and a summary of earlier messages — into an AI chat, that service receives it under its own privacy policy, retention settings and terms. Review what you paste.

## Network requests

The app checks GitHub's public release API for updates on startup and periodically while it is open. If a newer release is available, it downloads the appropriate package from GitHub, verifies its SHA-256 against the release metadata, and installs it when the app closes. GitHub receives ordinary network information such as your IP address and the app's user agent; project files and chats are not sent. Opening the GitHub or Telegram links starts your web browser.

Mobile access is off until you press "Generate mobile link". Then the app may download `cloudflared` once from Cloudflare's GitHub releases, and runs it to open a temporary Cloudflare quick tunnel to a server on your computer. While it is on, your project and chat content travels through Cloudflare to the phone you sign in with, under Cloudflare's terms. That content is end-to-end encrypted with a key derived from your access key on the phone and on your computer, so Cloudflare or anyone intercepting the connection sees only ciphertext; the site's code is not encrypted the same way. Anyone with both the link and the access key can control your projects with the access level you chose, so keep the key private. Stopping mobile access or closing the app ends the tunnel and every session.

## Your choices

Use only providers and endpoints you trust. Do not submit confidential, regulated, or third-party information unless your provider account and organization allow it. You can delete chats in the app and remove the local data folder from your computer.

## Children

Programming with anything is not designed for children under 13.

## Changes and contact

If this policy changes, the repository copy and the in-app copy in Settings → General → Legal are updated together. Report privacy or security concerns through GitHub's private vulnerability reporting. Do not include credentials, private conversation text, or personal file paths.
