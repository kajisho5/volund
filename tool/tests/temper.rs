//! Reading what the official checkers say (docs/spec.md, chapter 15). Running them is checked by tests/temper.rs

use crate::host::{Answer, Doubt};
use crate::temper::au_failures;

/// The form in which auval writes, cut short
fn auval(parts: &[(&str, &str)], end: &str) -> String {
    const LINE: &str = "--------------------------------------------------\n";
    let parts: String = parts.iter().map(|(title, text)| format!("{LINE}{title}\n{text}\n")).collect();
    format!("\n    AU Validation Tool\n    Version: 1.10.0\n\n{parts}{LINE}{end}")
}
const HEAD: (&str, &str) = ("VALIDATING AUDIO UNIT: 'aufx' - 'McAJ' - 'Exmp'", "Manufacturer String: Example Audio\nComponent Version: 0.1.0 (0x100)\n\n* * PASS");

#[test]
fn what_auval_says() {
    let good = auval(&[HEAD, ("RENDER TESTS:", "Input Format: AudioStreamBasicDescription:  2 ch,  44100 Hz\nWARNING: slow\n  PASS")], "AU VALIDATION SUCCEEDED.\n");
    assert_eq!(au_failures(&good), Some(Vec::new()));

    let bad = [HEAD, ("RENDER TESTS:", "Render Test at 512 frames\nERROR: -10863 IN CALL AudioUnitRender\nERROR: the second\n\n* * FAIL"), ("PARAMETERS:", "* * PASS")];
    let found = [("RENDER TESTS".to_string(), "-10863 IN CALL AudioUnitRender".to_string())];
    assert_eq!(au_failures(&auval(&bad, "AU VALIDATION FAILED: CORRECT THE ERRORS ABOVE.\n")).unwrap(), found);

    let lost = [HEAD, ("TESTING OPEN TIMES:", "FATAL ERROR: didn't find the component")];
    assert_eq!(au_failures(&auval(&lost, "")).unwrap(), [("TESTING OPEN TIMES".to_string(), "didn't find the component".to_string())]);

    // What it really wrote about an AU whose function is missing
    let closed = [HEAD, ("TESTING OPEN TIMES:", "COLD:\nFATAL ERROR: OpenAComponent: result: -1,0xFFFFFFFF")];
    assert_eq!(au_failures(&auval(&closed, "")).unwrap(), [("TESTING OPEN TIMES".to_string(), "OpenAComponent: result: -1,0xFFFFFFFF".to_string())]);

    // It failed, whatever the reason. And if it stopped halfway, that is not a pass
    assert_eq!(au_failures(&auval(&[HEAD], "AU VALIDATION FAILED: CORRECT THE ERRORS ABOVE.\n")).map(|all| all.len()), Some(1));
    assert_eq!(au_failures(&auval(&[HEAD], "")), None);
    assert_eq!(au_failures(""), None);
}

/// Goes on until there is an answer (S07 and S11). `ratio` is what has been measured by the second that is passed. Returns the answer and when it came
fn weighed(limit: f64, round: f64, ratio: impl Fn(f64) -> f64) -> (Answer, f64) {
    let mut doubt = Doubt::new(limit);
    for n in 1.. {
        let now = n as f64 * round;
        match doubt.next(ratio(now), now) {
            Answer::Again => assert!(now < 60.0, "it never ends"),
            answer => return (answer, now),
        }
    }
    unreachable!()
}

#[test]
fn a_busy_computer_is_waited_out() {
    // One round of a very light product is over in about a millisecond, and a compiler next to it keeps the computer busy for longer than that
    for round in [0.001, 0.01, 0.1, 0.5] {
        let (answer, now) = weighed(2.0, round, |now| if now < 1.5 { 2.1 } else { 1.1 });
        assert_eq!(answer, Answer::Within, "rounds of {round} s, given up after {now:.3} s");
        // It is still coming down, however slowly
        let (answer, now) = weighed(2.0, round, |now| (3.0 - 0.1 * now).max(1.0));
        assert_eq!(answer, Answer::Within, "rounds of {round} s, given up after {now:.3} s");
    }
}

#[test]
fn what_is_really_slow_is_told_soon() {
    for round in [0.001, 0.01, 0.1, 0.5] {
        let (answer, now) = weighed(2.0, round, |now| 3.0 + 0.01 * (now * 7.0).sin());
        assert_eq!(answer, Answer::Over);
        assert!((2.0..5.0).contains(&now), "rounds of {round} s, told after {now:.3} s");
    }
    // Within the limit is told at once, but never from fewer rounds than 5
    assert_eq!(weighed(2.0, 0.001, |_| 1.1), (Answer::Within, 0.005));
    // It never goes on for much longer than 20 seconds, however slow a round is and whatever comes out
    let (answer, now) = weighed(2.0, 0.3, |now| 3.0 + (now * 7.0).sin());
    assert!(answer == Answer::Over && (20.0..21.0).contains(&now), "{answer:?} after {now:.1} s");
    assert_eq!(weighed(2.0, 6.0, |_| 3.0), (Answer::Over, 30.0));
}
