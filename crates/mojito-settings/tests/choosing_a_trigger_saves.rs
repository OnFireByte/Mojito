mod common;

use common::open;
use mojito_core::SwitcherTrigger;

#[test]
fn choosing_a_trigger_saves_it() {
    let session = open("trigger", Vec::new(), Vec::new());

    session.activate("Behavior");
    session.activate("Caps Lock + E");

    assert_eq!(session.saved().switcher_trigger, SwitcherTrigger::CapsE);
    assert_eq!(session.status(), "Saved");
}
