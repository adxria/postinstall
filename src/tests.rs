use crate::catalog::{APPS, TWEAKS, Tweak};
use crate::setting::{Hive, Setting};
use crate::winget;
use std::collections::HashSet;

/// The elevated helper finds tweaks by id, so a duplicate would change the wrong setting.
#[test]
fn tweak_ids_are_unique() {
    let ids: HashSet<_> = TWEAKS.iter().map(|tweak| tweak.id).collect();
    assert_eq!(ids.len(), TWEAKS.len());
}

/// Windows only lets administrators write here. A missing flag means the tweak always fails.
#[test]
fn protected_settings_ask_for_elevation() {
    for tweak in TWEAKS {
        let protected = tweak.settings.iter().any(|setting| match setting {
            Setting::Dword { hive, key, .. } => {
                *hive == Hive::Machine || key.starts_with(r"Software\Policies")
            }
            _ => false,
        });
        assert_eq!(tweak.admin, protected, "{}", tweak.id);
    }
}

// The tests below change the computer they run on. CI runs them on a throwaway machine with
// `cargo test -- --ignored`. Do not run them on your own.

fn round_trip(tweak: &Tweak, set: impl Fn(bool) -> anyhow::Result<()>) -> Result<(), String> {
    for enable in [true, false, true] {
        set(enable).map_err(|error| format!("{} -> {enable}: {error:#}", tweak.id))?;
        if tweak.is_on().map_err(|error| error.to_string())? != enable {
            return Err(format!("{} did not stay {enable}", tweak.id));
        }
    }
    Ok(())
}

#[test]
#[ignore = "changes this computer"]
fn live_every_tweak_applies_and_undoes() {
    let failures: Vec<_> = TWEAKS
        .iter()
        .filter_map(|tweak| round_trip(tweak, |enable| tweak.set(enable)).err())
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
#[ignore = "changes this computer"]
fn live_winget_installs_from_nothing_and_installs_an_app() {
    assert!(winget::version().is_err(), "remove WinGet first");
    let version = winget::install(|_| ()).unwrap();
    assert!(version.starts_with('v'), "{version}");
    // Updating an up-to-date WinGet must not fail.
    assert_eq!(winget::install(|_| ()).unwrap(), version);

    let app = APPS.iter().find(|app| app.name == "WizTree").unwrap();
    assert!(!winget::installed_apps().unwrap().contains(app.id));
    winget::install_app(app.id).unwrap();
    assert!(winget::installed_apps().unwrap().contains(app.id));
    assert!(winget::install_app("No.Such.App").is_err());
}
