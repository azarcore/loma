//! Commands reach the MQTT publisher in the order the Switcher made them.

use loma_hub::mqtt::command_queue;
use loma_hub::switcher::Command;

#[test]
fn commands_leave_in_the_order_given() {
    let (send, mut out) = command_queue();
    for (i, on) in [false, true, false, true].into_iter().enumerate() {
        send(Command {
            device: format!("d{i}"),
            on,
            auto_off_s: None,
        });
    }
    let got: Vec<(String, bool)> = std::iter::from_fn(|| out.try_recv().ok())
        .map(|c| (c.device, c.on))
        .collect();
    assert_eq!(
        got,
        vec![
            ("d0".into(), false),
            ("d1".into(), true),
            ("d2".into(), false),
            ("d3".into(), true)
        ]
    );
}
