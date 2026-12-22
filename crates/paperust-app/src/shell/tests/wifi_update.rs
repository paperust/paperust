//! The update over Wi-Fi as the platform sees it: the services asked for, the news shown, and
//! the image handed to the update from the card.

use super::*;
use crate::{FirmwareResult, ReleaseFailure, ReleaseStatus, ScannedNetwork};

/// The shell on the update screen with a network joined.
fn joined(name: &str, renderer: &mut Renderer) -> (Shell, std::path::PathBuf) {
    let root = card(name);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.start(renderer, clock());
    press(&mut shell, renderer, UP);
    focus_in_settings(&mut shell, renderer, SettingsAction::WifiUpdate);
    press(&mut shell, renderer, POWER);
    press(&mut shell, renderer, POWER);
    let networks = vec![ScannedNetwork { ssid: b"Cafe".to_vec(), rssi: -40, secured: false }];
    shell.net_event(renderer, NetEvent::ScanDone(networks));
    press(&mut shell, renderer, POWER);
    assert_eq!(shell.service(), None);
    connect(&mut shell, renderer);
    assert_eq!(shell.service(), Some(Service::ReleaseCheck));
    (shell, root)
}

fn connect(shell: &mut Shell, renderer: &mut Renderer) {
    shell.net_event(renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
}

fn news(shell: &mut Shell, renderer: &mut Renderer, status: ReleaseStatus) -> Action {
    shell.net_event(renderer, NetEvent::Release(status))
}

fn found() -> ReleaseStatus {
    ReleaseStatus::Found { running: "0.1.0".into(), version: "0.2.0".into(), size: 1000 }
}

#[test]
fn a_release_is_downloaded_after_power_and_installed() {
    let mut renderer = renderer();
    let (mut shell, root) = joined("wifi-update", &mut renderer);
    news(&mut shell, &mut renderer, found());
    assert_eq!(shell.service(), None, "nothing is downloaded before Power");
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.service(), Some(Service::ReleaseDownload));
    let receiving = |received| ReleaseStatus::Receiving { received, total: 1000 };
    assert_eq!(news(&mut shell, &mut renderer, receiving(10)), Action::None);
    assert_eq!(news(&mut shell, &mut renderer, receiving(60)), Action::Refresh(RefreshMode::Fast));
    // A lost link stops the download; it starts again with the link.
    shell.net_event(&mut renderer, NetEvent::Lost);
    assert_eq!(shell.service(), None);
    connect(&mut shell, &mut renderer);
    assert_eq!(shell.service(), Some(Service::ReleaseDownload));

    for result in [FirmwareResult::BadSignature, FirmwareResult::UnsignedForeign] {
        let image = root.join("update.bin");
        std::fs::write(&image, b"image").unwrap();
        news(&mut shell, &mut renderer, ReleaseStatus::Ready { image: image.clone() });
        let request = crate::UpdateRequest { image: image.clone(), unsigned_confirmed: false };
        assert_eq!(shell.take_firmware_update(), Some(request));
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop), "the radio goes off");
        assert_eq!(shell.service(), None);
        press(&mut shell, &mut renderer, DOWN);
        assert!(shell.top() == Kind::Page, "held while it writes");
        // Refused: the image goes, nothing asks to install it anyway, and any button leaves.
        shell.firmware_finished(&mut renderer, result);
        assert!(!image.exists());
        press(&mut shell, &mut renderer, POWER);
        assert!(shell.top() == Kind::Settings);
        assert_eq!(shell.take_firmware_update(), None);
        if result == FirmwareResult::BadSignature {
            drop(shell);
            let again = joined("wifi-update", &mut renderer);
            shell = again.0;
            news(&mut shell, &mut renderer, found());
            press(&mut shell, &mut renderer, POWER);
            shell.take_net_request();
        }
    }
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_check_that_failed_is_made_again_and_the_latest_version_leaves() {
    let mut renderer = renderer();
    let (mut shell, root) = joined("wifi-update-check", &mut renderer);
    for failure in [ReleaseFailure::Network, ReleaseFailure::NotTrusted, ReleaseFailure::Card] {
        news(&mut shell, &mut renderer, ReleaseStatus::Failed(failure));
        assert_eq!(shell.service(), None);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.service(), Some(Service::ReleaseCheck));
    }
    // News of a download nobody asked for changes nothing.
    let ready = ReleaseStatus::Ready { image: root.join("update.bin") };
    assert_eq!(news(&mut shell, &mut renderer, ready), Action::None);
    assert_eq!(shell.take_firmware_update(), None);
    news(&mut shell, &mut renderer, ReleaseStatus::Current { running: "0.2.0".into() });
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Settings);
    std::fs::remove_dir_all(&root).unwrap();
}
