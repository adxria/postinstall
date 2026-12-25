//! Everything postinstall offers. Edit this file to change its opinions.

use crate::audio;
use crate::setting::Setting::{self, Custom, Dword, System, Text};
use crate::setting::{
    Hive::{Machine, User},
    Pass::{Pointer, UiParam},
    classic_menu, dark_wallpaper, no_minimize_animation, no_sticky_shortcut, raw_mouse,
};
use anyhow::{Result, ensure};
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Tweak {
    pub id: &'static str,
    pub section: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    /// Ticked from the start. The others are a matter of taste.
    pub recommended: bool,
    pub admin: bool,
    pub effective: Effective,
    /// The Windows page for doing this by hand, see [`crate::shell::open`].
    pub page: Option<&'static str>,
    pub settings: &'static [Setting],
}

#[derive(Clone, Copy, PartialEq)]
pub enum Effective {
    Now,
    AfterExplorerRestart,
    AfterSignIn,
}

impl Tweak {
    pub fn is_on(&self) -> Result<bool> {
        for setting in self.settings {
            if !setting.is_on()? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Applies the tweak or restores the Windows defaults, then reads it back to be sure.
    pub fn set(&self, enable: bool) -> Result<()> {
        // One refused value must not keep the others from being tried.
        let settings = self.settings.iter();
        settings
            .map(|setting| setting.set(enable))
            .fold(Ok(()), Result::and)?;
        ensure!(
            self.is_on()? == enable,
            "Windows did not keep this change. Use Open to do it by hand."
        );
        Ok(())
    }
}

/// A step that needs a human decision.
pub struct Manual {
    pub title: &'static str,
    pub detail: &'static str,
    pub page: &'static str,
}

pub struct App {
    pub section: &'static str,
    pub name: &'static str,
    pub detail: &'static str,
    pub id: &'static str,
}

const BASE: Tweak = Tweak {
    id: "",
    section: "",
    title: "",
    detail: "",
    recommended: true,
    admin: false,
    effective: Effective::Now,
    page: None,
    settings: &[],
};

const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const CONTENT: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const COLORS: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const LANGUAGE_KEYS: &str = r"Keyboard Layout\Toggle";

const fn user(key: &'static str, name: &'static str, on: u32, off: u32) -> Setting {
    Dword {
        hive: User,
        key,
        name,
        on,
        off,
    }
}

/// A visual effect that is on by default.
const fn effect(get: SYSTEM_PARAMETERS_INFO_ACTION, set: SYSTEM_PARAMETERS_INFO_ACTION) -> Setting {
    System {
        get,
        set,
        pass: Pointer,
        on: 0,
        off: 1,
    }
}

pub static TWEAKS: &[Tweak] = &[
    Tweak {
        id: "dark-theme",
        section: "Look and feel",
        title: "Dark theme",
        detail: "Dark Windows and apps. The stock light wallpaper becomes the dark one; your own wallpaper stays.",
        page: Some("ms-settings:personalization-colors"),
        settings: &[
            user(COLORS, "AppsUseLightTheme", 0, 1),
            user(COLORS, "SystemUsesLightTheme", 0, 1),
            Custom {
                is_on: dark_wallpaper::is_on,
                set: dark_wallpaper::set,
            },
        ],
        ..BASE
    },
    Tweak {
        id: "no-animations",
        section: "Look and feel",
        title: "No animations",
        detail: "Keeps only smooth fonts, thumbnails, Peek and window contents while dragging.",
        effective: Effective::AfterExplorerRestart,
        page: Some("SystemPropertiesPerformance.exe"),
        settings: &[
            effect(SPI_GETCLIENTAREAANIMATION, SPI_SETCLIENTAREAANIMATION),
            effect(SPI_GETMENUANIMATION, SPI_SETMENUANIMATION),
            effect(SPI_GETCOMBOBOXANIMATION, SPI_SETCOMBOBOXANIMATION),
            effect(SPI_GETLISTBOXSMOOTHSCROLLING, SPI_SETLISTBOXSMOOTHSCROLLING),
            effect(SPI_GETSELECTIONFADE, SPI_SETSELECTIONFADE),
            effect(SPI_GETTOOLTIPANIMATION, SPI_SETTOOLTIPANIMATION),
            effect(SPI_GETDROPSHADOW, SPI_SETDROPSHADOW),
            Custom {
                is_on: no_minimize_animation::is_on,
                set: no_minimize_animation::set,
            },
            System {
                get: SPI_GETDRAGFULLWINDOWS,
                set: SPI_SETDRAGFULLWINDOWS,
                pass: UiParam,
                on: 1,
                off: 1,
            },
            System {
                get: SPI_GETFONTSMOOTHING,
                set: SPI_SETFONTSMOOTHING,
                pass: UiParam,
                on: 1,
                off: 1,
            },
            user(EXPLORER, "TaskbarAnimations", 0, 1),
            user(EXPLORER, "ListviewAlphaSelect", 0, 1),
            user(EXPLORER, "ListviewShadow", 0, 1),
            user(EXPLORER, "IconsOnly", 0, 0),
            user(r"Software\Microsoft\Windows\DWM", "EnableAeroPeek", 1, 1),
            // Selects "Custom" in Performance Options, so Windows keeps this mix.
            user(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects",
                "VisualFXSetting",
                3,
                0,
            ),
        ],
        ..BASE
    },
    Tweak {
        id: "instant-menus",
        section: "Look and feel",
        title: "Instant menus",
        detail: "Submenus open right away instead of after 0.4 seconds.",
        settings: &[System {
            get: SPI_GETMENUSHOWDELAY,
            set: SPI_SETMENUSHOWDELAY,
            pass: UiParam,
            on: 1,
            off: 400,
        }],
        ..BASE
    },
    Tweak {
        id: "show-files",
        section: "File Explorer",
        title: "Show file extensions and hidden files",
        detail: "Protected system files stay hidden.",
        effective: Effective::AfterExplorerRestart,
        page: Some("control.exe folders"),
        settings: &[
            user(EXPLORER, "HideFileExt", 0, 1),
            user(EXPLORER, "Hidden", 1, 2),
        ],
        ..BASE
    },
    Tweak {
        id: "this-pc",
        section: "File Explorer",
        title: "Open File Explorer to This PC",
        detail: "Starts at your drives instead of Home.",
        page: Some("control.exe folders"),
        settings: &[user(EXPLORER, "LaunchTo", 1, 2)],
        ..BASE
    },
    Tweak {
        id: "classic-menu",
        section: "File Explorer",
        title: "Classic right-click menu",
        detail: "The full menu at once, without Show more options.",
        effective: Effective::AfterExplorerRestart,
        settings: &[Custom {
            is_on: classic_menu::is_on,
            set: classic_menu::set,
        }],
        ..BASE
    },
    Tweak {
        id: "clean-taskbar",
        section: "Taskbar and desktop",
        title: "Hide the search box and Task View button",
        detail: "Win+S and Win+Tab still work.",
        effective: Effective::AfterExplorerRestart,
        page: Some("ms-settings:taskbar"),
        settings: &[
            user(
                r"Software\Microsoft\Windows\CurrentVersion\Search",
                "SearchboxTaskbarMode",
                0,
                2,
            ),
            user(EXPLORER, "ShowTaskViewButton", 0, 1),
        ],
        ..BASE
    },
    Tweak {
        id: "end-task",
        section: "Taskbar and desktop",
        title: "End task in the taskbar menu",
        detail: "Right-click a frozen app on the taskbar to close it, without Task Manager.",
        effective: Effective::AfterExplorerRestart,
        page: Some("ms-settings:developers"),
        settings: &[user(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings",
            "TaskbarEndTask",
            1,
            0,
        )],
        ..BASE
    },
    Tweak {
        id: "clock-seconds",
        section: "Taskbar and desktop",
        title: "Seconds in the clock",
        detail: "Uses slightly more power on a laptop.",
        recommended: false,
        effective: Effective::AfterExplorerRestart,
        page: Some("ms-settings:taskbar"),
        settings: &[user(EXPLORER, "ShowSecondsInSystemClock", 1, 0)],
        ..BASE
    },
    Tweak {
        id: "empty-desktop",
        section: "Taskbar and desktop",
        title: "Hide desktop icons",
        detail: "The files stay in the Desktop folder.",
        recommended: false,
        effective: Effective::AfterExplorerRestart,
        settings: &[user(EXPLORER, "HideIcons", 1, 0)],
        ..BASE
    },
    Tweak {
        id: "raw-mouse",
        section: "Mouse and keyboard",
        title: "No mouse acceleration",
        detail: "Turns off Enhance pointer precision. Pointer speed stays as it is.",
        page: Some("control.exe main.cpl,,2"),
        settings: &[Custom {
            is_on: raw_mouse::is_on,
            set: raw_mouse::set,
        }],
        ..BASE
    },
    Tweak {
        id: "fast-keyboard",
        section: "Mouse and keyboard",
        title: "Fast key repeat",
        detail: "Shortest delay and highest speed when you hold a key.",
        page: Some("control.exe keyboard"),
        settings: &[
            System {
                get: SPI_GETKEYBOARDDELAY,
                set: SPI_SETKEYBOARDDELAY,
                pass: UiParam,
                on: 0,
                off: 1,
            },
            System {
                get: SPI_GETKEYBOARDSPEED,
                set: SPI_SETKEYBOARDSPEED,
                pass: UiParam,
                on: 31,
                off: 31,
            },
        ],
        ..BASE
    },
    Tweak {
        id: "no-sticky-keys",
        section: "Mouse and keyboard",
        title: "No Sticky Keys popup",
        detail: "Pressing Shift five times does nothing.",
        page: Some("ms-settings:easeofaccess-keyboard"),
        settings: &[Custom {
            is_on: no_sticky_shortcut::is_on,
            set: no_sticky_shortcut::set,
        }],
        ..BASE
    },
    Tweak {
        id: "access-keys",
        section: "Mouse and keyboard",
        title: "Underline access keys",
        detail: "Always shows which letter activates a menu item or button.",
        page: Some("ms-settings:easeofaccess-keyboard"),
        settings: &[System {
            get: SPI_GETKEYBOARDCUES,
            set: SPI_SETKEYBOARDCUES,
            pass: Pointer,
            on: 1,
            off: 0,
        }],
        ..BASE
    },
    Tweak {
        id: "print-screen",
        section: "Mouse and keyboard",
        title: "Free the Print Screen key",
        detail: "Stops Windows from opening its snipping tool, so ShareX can use the key.",
        effective: Effective::AfterSignIn,
        page: Some("ms-settings:easeofaccess-keyboard"),
        settings: &[user(
            r"Control Panel\Keyboard",
            "PrintScreenKeyForSnippingEnabled",
            0,
            1,
        )],
        ..BASE
    },
    Tweak {
        id: "language-keys",
        section: "Mouse and keyboard",
        title: "Switch layouts only with Win+Space",
        detail: "Turns off Alt+Shift and Ctrl+Shift, which are easy to hit by accident.",
        effective: Effective::AfterSignIn,
        page: Some(
            "rundll32.exe Shell32.dll,Control_RunDLL input.dll,,{C07337D3-DB2C-4D0B-9A93-B722A6C106E2}{HOTKEYS}",
        ),
        settings: &[
            Text {
                key: LANGUAGE_KEYS,
                name: "Hotkey",
                on: "3",
                off: "1",
            },
            Text {
                key: LANGUAGE_KEYS,
                name: "Language Hotkey",
                on: "3",
                off: "1",
            },
            Text {
                key: LANGUAGE_KEYS,
                name: "Layout Hotkey",
                on: "3",
                off: "2",
            },
        ],
        ..BASE
    },
    Tweak {
        id: "microphone",
        section: "Sound",
        title: "Keep apps from taking over the microphone",
        detail: "Turns off exclusive control for every connected microphone.",
        page: Some("control.exe mmsys.cpl,,1"),
        settings: &[Custom {
            is_on: audio::is_on,
            set: audio::set,
        }],
        ..BASE
    },
    Tweak {
        id: "no-ducking",
        section: "Sound",
        title: "Keep the volume up during calls",
        detail: "Windows otherwise lowers all other sound by 80% when a call starts.",
        page: Some("control.exe mmsys.cpl,,3"),
        settings: &[user(
            r"Software\Microsoft\Multimedia\Audio",
            "UserDuckingPreference",
            3,
            1,
        )],
        ..BASE
    },
    Tweak {
        id: "no-ads",
        section: "Privacy",
        title: "No ads, tips and suggestions",
        detail: "In Start, Settings, File Explorer and notifications. Also turns off the advertising ID.",
        page: Some("ms-settings:privacy-general"),
        settings: &[
            user(
                r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
                "Enabled",
                0,
                1,
            ),
            user(
                r"Software\Microsoft\Windows\CurrentVersion\Privacy",
                "TailoredExperiencesWithDiagnosticDataEnabled",
                0,
                1,
            ),
            user(
                r"Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement",
                "ScoobeSystemSettingEnabled",
                0,
                1,
            ),
            user(EXPLORER, "ShowSyncProviderNotifications", 0, 1),
            user(EXPLORER, "Start_IrisRecommendations", 0, 1),
            user(CONTENT, "SilentInstalledAppsEnabled", 0, 1),
            user(CONTENT, "SoftLandingEnabled", 0, 1),
            user(CONTENT, "SystemPaneSuggestionsEnabled", 0, 1),
            user(CONTENT, "SubscribedContent-310093Enabled", 0, 1),
            user(CONTENT, "SubscribedContent-338388Enabled", 0, 1),
            user(CONTENT, "SubscribedContent-338389Enabled", 0, 1),
            user(CONTENT, "SubscribedContent-353694Enabled", 0, 1),
            user(CONTENT, "SubscribedContent-353696Enabled", 0, 1),
        ],
        ..BASE
    },
    Tweak {
        id: "local-search",
        section: "Privacy",
        title: "No web results in Start",
        detail: "Search finds only what is on this PC.",
        admin: true,
        effective: Effective::AfterExplorerRestart,
        settings: &[user(
            r"Software\Policies\Microsoft\Windows\Explorer",
            "DisableSearchBoxSuggestions",
            1,
            0,
        )],
        ..BASE
    },
    Tweak {
        id: "full-shutdown",
        section: "Power",
        title: "Shut down completely",
        detail: "Turns off Fast Startup, which otherwise keeps drivers and problems across a shutdown.",
        admin: true,
        page: Some("control.exe /name Microsoft.PowerOptions /page pageGlobalSettings"),
        settings: &[Dword {
            hive: Machine,
            key: r"SYSTEM\CurrentControlSet\Control\Session Manager\Power",
            name: "HiberbootEnabled",
            on: 0,
            off: 1,
        }],
        ..BASE
    },
];

pub static MANUAL: &[Manual] = &[
    Manual {
        title: "Windows Update",
        detail: "Install updates first. They also bring most of the missing drivers.",
        page: "ms-settings:windowsupdate",
    },
    Manual {
        title: "Refresh rate",
        detail: "A fast monitor often starts at 60 Hz.",
        page: "ms-settings:display-advanced",
    },
    Manual {
        title: "Languages and keyboards",
        detail: "Keep only the ones you use, with your preferred language on top.",
        page: "ms-settings:regionlanguage",
    },
    Manual {
        title: "Date and time",
        detail: "Check the time zone and that the time is set automatically.",
        page: "ms-settings:dateandtime",
    },
    Manual {
        title: "Computer name",
        detail: "Something short you will recognize on the network. Needs a restart.",
        page: "SystemPropertiesComputerName.exe",
    },
    Manual {
        title: "Screen and sleep",
        detail: "Choose when the screen turns off and when the PC sleeps.",
        page: "ms-settings:powersleep",
    },
    Manual {
        title: "Default apps",
        detail: "Choose your browser, video player and image viewer after installing them.",
        page: "ms-settings:defaultapps",
    },
];

const fn app(
    section: &'static str,
    name: &'static str,
    detail: &'static str,
    id: &'static str,
) -> App {
    App {
        section,
        name,
        detail,
        id,
    }
}

pub static APPS: &[App] = &[
    app(
        "Everyday",
        "Zen Browser",
        "Web browser",
        "Zen-Team.Zen-Browser",
    ),
    app(
        "Everyday",
        "7-Zip",
        "Opens and creates archives",
        "7zip.7zip",
    ),
    app(
        "Everyday",
        "Everything",
        "Finds files instantly",
        "voidtools.Everything",
    ),
    app(
        "Everyday",
        "ShareX",
        "Screenshots and screen recording",
        "ShareX.ShareX",
    ),
    app(
        "Everyday",
        "File Pilot",
        "Fast file manager",
        "Voidstar.FilePilot",
    ),
    app(
        "Everyday",
        "Obsidian",
        "Notes in plain Markdown files",
        "Obsidian.Obsidian",
    ),
    app("Media and games", "mpv", "Video player", "shinchiro.mpv"),
    app(
        "Media and games",
        "JPEGView",
        "Image viewer",
        "sylikc.JPEGView",
    ),
    app(
        "Media and games",
        "OBS Studio",
        "Recording and streaming",
        "OBSProject.OBSStudio",
    ),
    app(
        "Media and games",
        "Discord",
        "Voice and text chat",
        "Discord.Discord",
    ),
    app("Media and games", "Spotify", "Music", "Spotify.Spotify"),
    app("Media and games", "Steam", "Games", "Valve.Steam"),
    app(
        "Tools",
        "Windows Terminal",
        "Modern terminal with tabs",
        "Microsoft.WindowsTerminal",
    ),
    app("Tools", "Git", "Version control", "Git.Git"),
    app(
        "Tools",
        "GitHub CLI",
        "GitHub from the terminal",
        "GitHub.cli",
    ),
    app("Tools", "Zed", "Code editor", "ZedIndustries.Zed"),
    app(
        "Tools",
        "WizTree",
        "Shows what fills up a drive",
        "AntibodySoftware.WizTree",
    ),
    app(
        "Tools",
        "BCUninstaller",
        "Removes many apps at once",
        "Klocman.BulkCrapUninstaller",
    ),
    app(
        "Tools",
        "qBittorrent",
        "Torrent client",
        "qBittorrent.qBittorrent",
    ),
];
