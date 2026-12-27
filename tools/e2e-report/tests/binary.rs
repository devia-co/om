//! Runs the real program against a directory shaped like the one the macOS
//! job exports, with a stand-in for ffmpeg found through `PATH`.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use tempfile::TempDir;

const TESTS: &str = r#"{ "testNodes": [ { "nodeType": "Test Plan", "children": [
    { "nodeType": "Test Case", "nodeIdentifier": "S/testOpensTheWindow()", "result": "Passed" },
    { "nodeType": "Test Case", "nodeIdentifier": "S/testSavesANote()", "result": "Failed" }
] } ] }"#;

/// The second test was recorded first, to prove ordering follows the clock.
const MANIFEST: &str = r#"[
    { "testIdentifier": "S/testSavesANote()",
      "attachments": [ { "exportedFileName": "saves.mp4", "timestamp": 20.0 } ] },
    { "testIdentifier": "S/testOpensTheWindow()",
      "attachments": [ { "exportedFileName": "opens.mp4", "timestamp": 10.0 } ] }
]"#;

struct Run {
    directory: TempDir,
    output: Output,
}

impl Run {
    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    fn error(&self) -> String {
        String::from_utf8_lossy(&self.output.stderr).into_owned()
    }
}

/// Writes the given input files and runs the program with `ffmpeg_directory`
/// as the only place to find programs.
fn run(tests: Option<&str>, manifest: Option<&str>, ffmpeg_directory: &str) -> Run {
    let directory = TempDir::new().unwrap();
    let input = directory.path().join("input");
    fs::create_dir(&input).unwrap();
    if let Some(tests) = tests {
        fs::write(input.join("tests.json"), tests).unwrap();
    }
    if let Some(manifest) = manifest {
        fs::write(input.join("manifest.json"), manifest).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_om-e2e-report"))
        .arg(&input)
        .arg(directory.path().join("video.mp4"))
        .arg(directory.path().join("report.md"))
        .arg("/fonts/Caption.ttf")
        .env(
            "PATH",
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join(ffmpeg_directory),
        )
        .output()
        .unwrap();
    Run { directory, output }
}

#[test]
fn makes_a_captioned_video_and_a_report() {
    let run = run(Some(TESTS), Some(MANIFEST), "fake-ffmpeg");

    assert!(run.output.status.success(), "{}", run.error());
    assert_eq!(
        run.read("report.md"),
        "**1 of 2 end-to-end tests passed.**\n\n- ✅ Opens the window\n- ❌ Saves a note\n"
    );

    // Captions: position in the video, readable name, outcome.
    assert_eq!(
        run.read("video.work/0.txt"),
        "1/2  Opens the window  (passed)"
    );
    assert_eq!(run.read("video.work/1.txt"), "2/2  Saves a note  (failed)");

    // Each part is made from the right recording, with its caption and font,
    // green for a pass and red for a failure. The stand-in ffmpeg wrote its
    // arguments into the files it was asked to produce.
    let first = run.read("video.work/0.mp4");
    assert!(
        first.contains(&format!("-i {}", run.path("input/opens.mp4").display())),
        "{first}"
    );
    assert!(first.contains("fontfile=/fonts/Caption.ttf"), "{first}");
    assert!(
        first.contains(&format!(
            "textfile={}",
            run.path("video.work/0.txt").display()
        )),
        "{first}"
    );
    assert!(first.contains("boxcolor=0x1B5E20"), "{first}");
    let second = run.read("video.work/1.mp4");
    assert!(
        second.contains(&format!("-i {}", run.path("input/saves.mp4").display())),
        "{second}"
    );
    assert!(second.contains("boxcolor=0xB71C1C"), "{second}");

    // The parts are joined in the order the tests ran.
    assert_eq!(
        run.read("video.work/playlist.txt"),
        "file '0.mp4'\nfile '1.mp4'\n"
    );
    let video = run.read("video.mp4");
    assert!(video.contains("-f concat"), "{video}");
    assert!(
        video.contains(&format!(
            "-i {}",
            run.path("video.work/playlist.txt").display()
        )),
        "{video}"
    );
}

#[test]
fn fails_when_a_test_has_no_recording_but_still_writes_the_report() {
    let manifest = r#"[ { "testIdentifier": "S/testOpensTheWindow()",
        "attachments": [ { "exportedFileName": "opens.mp4", "timestamp": 10.0 } ] } ]"#;
    let run = run(Some(TESTS), Some(manifest), "fake-ffmpeg");

    assert!(!run.output.status.success());
    assert!(
        run.error()
            .contains("tests without a screen recording: S/testSavesANote()"),
        "{}",
        run.error()
    );
    assert!(
        run.read("report.md")
            .contains("- ❌ Saves a note (no recording)")
    );
    assert!(!run.path("video.mp4").exists());
}

#[test]
fn fails_when_no_tests_ran() {
    let run = run(Some(r#"{ "testNodes": [] }"#), Some("[]"), "fake-ffmpeg");

    assert!(!run.output.status.success());
    assert!(
        run.error().contains("no end-to-end tests ran"),
        "{}",
        run.error()
    );
    assert_eq!(
        run.read("report.md"),
        "**0 of 0 end-to-end tests passed.**\n\n"
    );
}

#[test]
fn fails_when_the_results_are_missing() {
    let run = run(None, Some(MANIFEST), "fake-ffmpeg");

    assert!(!run.output.status.success());
    assert!(!run.error().is_empty());
    assert!(!run.path("report.md").exists());
}

#[test]
fn fails_when_the_manifest_is_not_json() {
    let run = run(Some(TESTS), Some("not json"), "fake-ffmpeg");

    assert!(!run.output.status.success());
    assert!(run.error().contains("invalid JSON"), "{}", run.error());
}

#[test]
fn fails_when_ffmpeg_fails() {
    let run = run(Some(TESTS), Some(MANIFEST), "failing-ffmpeg");

    assert!(!run.output.status.success());
    assert!(run.error().contains("ffmpeg failed"), "{}", run.error());
    assert!(!run.path("video.mp4").exists());
}

#[test]
fn explains_how_to_call_it_when_arguments_are_missing() {
    let output = Command::new(env!("CARGO_BIN_EXE_om-e2e-report"))
        .arg("only-one")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("usage:"));
}
