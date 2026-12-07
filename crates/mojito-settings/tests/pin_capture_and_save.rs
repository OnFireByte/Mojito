mod common;

use common::{app, key, open, pinned};
use mojito_settings::KeyCode;

#[test]
fn pins_an_app_from_the_catalog_takes_a_key_from_another_row_and_saves() {
    let session = open(
        "pin-capture-save",
        vec![pinned("Ghostty", "com.mitchellh.ghostty", KeyCode::KeyK)],
        vec![
            app("Slack", "com.tinyspeck.slackmacgap"),
            app("Spotify", "com.spotify.client"),
        ],
    );

    session.activate("Add app");
    session.wait();
    session.type_text("spot");
    session.press_return();

    session.activate("Spotify");
    session.app.press_key(KeyCode::Tab, false);
    assert_eq!(
        session.status(),
        "That key is reserved (Caps Lock, Esc, Return, E, Tab)"
    );

    session.app.press_key(KeyCode::KeyK, false);

    assert_eq!(
        session.status(),
        "Saved · 1 app(s) still need a trigger key"
    );
    let saved = session.saved();
    assert_eq!(saved.pinned.len(), 1);
    assert_eq!(saved.pinned[0].bundle_id, "com.spotify.client");
    assert_eq!(saved.pinned[0].key, key(KeyCode::KeyK));
}
