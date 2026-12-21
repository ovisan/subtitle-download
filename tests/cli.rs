use std::process::Command;

fn command() -> Command {
    Command::new(env!("CARGO_BIN_EXE_subtitle-download"))
}

#[test]
fn help_lists_the_safety_flags() {
    let output = command().arg("--help").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    for flag in [
        "--allow-other-languages",
        "--allow-fps-mismatch",
        "--force",
        "--interactive",
    ] {
        assert!(stdout.contains(flag), "help did not mention {flag}");
    }
}

#[test]
fn ambiguous_second_positional_is_rejected_by_clap() {
    let output = command()
        .args(["movie.mkv", "Movie Name"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Usage:"));
    assert!(!stderr.contains("Movie file not found"));
}

#[test]
fn name_only_list_reaches_application_validation() {
    let output = command()
        .args(["--movie-name", "Inception", "--list", "--language", "xx"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Unsupported language 'xx'"));
    assert!(!stderr.contains("A movie file is required"));
}
