# postinstall

Sets up a fresh Windows 11 LTSC the way I like it. One portable `.exe`, no installer, no runtime.

![postinstall](docs/window.png)

Built for Windows 11 IoT Enterprise LTSC 2024 (x64). Most of it also works on regular Windows 11.

## What it does

1. **Settings.** It looks at your PC and shows what is already set. Everything recommended and still missing is ticked. Untick what you don't want and press **Apply**.
2. **Apps.** It installs WinGet, which LTSC does not include, and then the apps you tick. No app is ticked for you. Installing an app accepts its license terms.
3. **By hand.** Shortcuts to the few steps that need your decision, such as languages and the computer name.

Every change is read back from Windows after it is made. If a Windows update breaks one, its row says so, and **Open** takes you to the matching Windows page where there is one. **Undo** restores the Windows default.

Run it from the account you are setting up, without **Run as administrator**. Windows asks for approval once for the two settings that need it and once for WinGet. Some app installers ask on their own.

## The microphone setting

It turns off **Allow applications to take exclusive control of this device** for every microphone that is connected at that moment. After you plug in a new one, run postinstall again.

This does not cover apps that move the normal volume slider. In Discord, also turn off **Automatic Gain Control** under Voice & Video.

## Change what it offers

All settings, apps and manual steps are plain data in [`src/catalog.rs`](src/catalog.rs).

## Build

You need Rust and the MSVC Build Tools.

```powershell
cargo build --release
```

Or let GitHub do it: every push builds `postinstall.exe` as a download on the Actions page, and pushing a tag such as `v0.2.0` publishes a release.

`cargo test` is safe to run anywhere. The ignored tests change the computer they run on. CI runs them on throwaway Windows machines, where it applies and undoes every setting, installs WinGet from nothing, and presses **Apply** in the real window from a brand-new account.

The interface is made with [Slint](https://slint.dev).
