//! What a player does before the first server. Where the service holds the
//! player, `service.rs` tests the rest.

use std::fs;
use std::path::Path;

#[cfg(not(windows))]
use opentrack_launcher_engine::PlayerState;
use opentrack_launcher_engine::{Code, Engine, Settings};
use serde_json::json;

#[cfg(not(windows))]
const PHRASE_WORDS: usize = 24;

fn engine(directory: &Path, network: Option<&str>) -> Engine {
    let brand = json!({
        "name": "Example", "id": "com.example.launcher", "network": network,
        "game": { "id": "org.example.game", "start": { "kind": "program", "program": "game" } },
    });
    fs::write(directory.join("brand.json"), brand.to_string()).unwrap();
    Engine::open(directory, directory, &directory.join("data")).unwrap()
}

#[cfg(not(windows))]
#[tokio::test]
async fn the_phrase_brings_the_player_to_another_computer() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let network = Some("0011223344556677");
    let engine_old = engine(old.path(), network);
    engine_old.create_player().await.unwrap();
    assert!(!engine_old.player().await.unwrap().settings.phrase_saved);
    let phrase = engine_old.phrase().await.unwrap();
    assert_eq!(phrase.split(' ').count(), PHRASE_WORDS);

    let engine_new = engine(new.path(), network);
    let wrong = engine_new.restore_player("not the words").await;
    assert_eq!(wrong.unwrap_err().code, Code::WrongPhrase);
    // As people type it.
    let typed = format!("  {}\n", phrase.to_uppercase().replace(' ', "  "));
    engine_new.restore_player(&typed).await.unwrap();
    assert_eq!(*engine_new.phrase().await.unwrap(), *phrase);
    assert!(engine_new.player().await.unwrap().settings.phrase_saved);

    // A second click must not replace the first player.
    let again = engine_new.create_player().await;
    assert_eq!(again.unwrap_err().code, Code::PlayerExists);
    assert_eq!(*engine_new.phrase().await.unwrap(), *phrase);
}

#[cfg(not(windows))]
#[tokio::test]
async fn a_damaged_player_is_not_replaced() {
    let directory = tempfile::tempdir().unwrap();
    let engine = engine(directory.path(), Some("0011223344556677"));
    let folder = directory.path().join("data/com.example.launcher");
    fs::write(folder.join("player.profile"), "damaged").unwrap();
    let player = engine.player().await.unwrap();
    assert_eq!(
        (player.state, player.in_service),
        (PlayerState::Ready, false)
    );
    let error = engine.phrase().await.unwrap_err();
    assert_eq!(error.code, Code::PlayerUnreadable);
    let error = engine.create_player().await.unwrap_err();
    assert_eq!(error.code, Code::PlayerExists);
}

#[cfg(not(windows))]
#[tokio::test]
async fn a_launcher_without_a_network_says_so() {
    let directory = tempfile::tempdir().unwrap();
    let engine = engine(directory.path(), None);
    assert!(!engine.look().is_configured);
    assert_eq!(
        engine.servers().await.unwrap_err().code,
        Code::NotConfigured
    );
    let error = engine.create_player().await.unwrap_err();
    assert_eq!(error.code, Code::NotConfigured);
}

#[tokio::test]
async fn settings_are_kept_and_checked() {
    let directory = tempfile::tempdir().unwrap();
    let engine = engine(directory.path(), None);
    let mut settings = Settings {
        nickname: "Alex Rivers".into(),
        ..Settings::default()
    };
    let error = engine.change_settings(&settings).await.unwrap_err();
    assert_eq!(error.code, Code::WrongNickname);
    settings.nickname = "Alex_Rivers".into();
    engine.change_settings(&settings).await.unwrap();
    assert_eq!(engine.player().await.unwrap().settings, settings);
}
