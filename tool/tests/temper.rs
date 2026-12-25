//! Reading what the official checkers say (docs/spec.md, chapter 15). Running them is checked by tests/temper.rs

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
