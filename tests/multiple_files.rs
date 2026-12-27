use std::process::Command;

const PLAIN: &str = "tests/fixtures/plain.json";
const TEMPLATE: &str = "tests/fixtures/options.json.tera";

#[test]
fn preserves_file_order_and_only_renders_templates() {
    let output = Command::new(env!("CARGO_BIN_EXE_config2args"))
        .args([PLAIN, TEMPLATE, PLAIN])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "-a 1 -b {{ 2 + 2 }} -c 3 -a 4 -a 1 -b {{ 2 + 2 }}\n"
    );
}

#[test]
fn later_error_does_not_print_partial_arguments() {
    let missing = "tests/fixtures/missing.json";
    let output = Command::new(env!("CARGO_BIN_EXE_config2args"))
        .args([PLAIN, missing])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains(missing));
}
