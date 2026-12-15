# RWhatsapp

Lightweight native Rust desktop WhatsApp client for Windows, featuring:
- **Full Hebrew (RTL) + English (LTR) + mixed bidi support** (DirectWrite shaping, top-to-bottom multi-line RTL wrapping, accurate caret/selection, and auto-RTL composer/search/quotes)
- **WhatsApp Desktop 2026 UI** (WDS Dark & Light themes, 64px nav rail, floating pill composer, tailed bubbles, `Segoe UI` typography, ~130 MB total RAM)
- **Built-in One-Click Auto-Updater** (circle-with-arrow-up button in the left nav rail that checks GitHub Releases and updates automatically on every device)

## Install
Download the latest `RWhatsapp-windows-x86_64.zip` from [Releases](https://github.com/hhh-MBL/RWhatsapp/releases/latest), extract it, and run `RWhatsapp.exe`.

## Publishing a New Update
```powershell
.\scripts\publish-release.ps1 -Version 0.2.0
```
Every installed copy of `RWhatsapp` will automatically detect the new release and highlight the circle-with-arrow-up button in green.
