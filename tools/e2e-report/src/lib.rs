//! Turns the output of an end-to-end run of the Mac app into one video and a
//! short report (ADR 0008).
//!
//! The input directory holds what the macOS CI job exported from the Xcode
//! result bundle:
//!
//! - `manifest.json`: which recording belongs to which test
//!   (`xcresulttool export attachments`);
//! - `tests.json`: which tests passed or failed
//!   (`xcresulttool get test-results tests`);
//! - one `.mp4` screen recording per test.
//!
//! The video shows every test in the order it ran, each with a caption saying
//! which test it is and whether it passed. It is how the owner reviews a
//! change to the app, so a test without a recording is an error.

use std::{fmt, fs, io, path::Path, process::Command};

use serde_json::Value;

/// Width of the video in pixels: enough to read the app, small enough to load
/// quickly.
const WIDTH: u32 = 1280;

#[derive(Debug)]
pub enum Error {
    /// A file could not be read or written, or ffmpeg could not be started.
    Io(io::Error),
    /// An input file is not valid JSON.
    Json(serde_json::Error),
    /// The run contains no end-to-end tests.
    NoTests,
    /// These tests have no screen recording.
    MissingRecordings(Vec<String>),
    /// ffmpeg ran and reported a failure.
    Ffmpeg,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(error) => write!(f, "{error}"),
            Error::Json(error) => write!(f, "invalid JSON: {error}"),
            Error::NoTests => write!(f, "no end-to-end tests ran"),
            Error::MissingRecordings(tests) => {
                write!(f, "tests without a screen recording: {}", tests.join(", "))
            }
            Error::Ffmpeg => write!(f, "ffmpeg failed"),
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Error::Io(error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Error::Json(error)
    }
}

/// One end-to-end test and how it ended.
#[derive(Debug, PartialEq)]
pub struct TestResult {
    /// For example `OmUITests/testOpensWithAnEmptyTimeline()`.
    pub identifier: String,
    pub passed: bool,
}

/// One screen recording.
#[derive(Debug, PartialEq)]
pub struct Clip {
    /// When the recording started, in seconds. Used only for ordering.
    pub timestamp: f64,
    /// Identifier of the test it shows.
    pub test: String,
    /// File name inside the input directory.
    pub file: String,
}

/// Reads the tests and their results out of `tests.json`, in the order they
/// appear. The file is a tree (plan, bundle, suite, test); only the tests
/// themselves are returned.
pub fn test_results(tests: &Value) -> Vec<TestResult> {
    let mut found = Vec::new();
    collect_tests(tests, &mut found);
    found
}

fn collect_tests(node: &Value, found: &mut Vec<TestResult>) {
    if node["nodeType"] == "Test Case" {
        found.push(TestResult {
            identifier: node["nodeIdentifier"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            passed: node["result"] == "Passed",
        });
    }
    for key in ["testNodes", "children"] {
        for child in node[key].as_array().into_iter().flatten() {
            collect_tests(child, found);
        }
    }
}

/// Reads the screen recordings out of `manifest.json`, oldest first.
pub fn clips(manifest: &Value) -> Vec<Clip> {
    let mut clips = Vec::new();
    for entry in manifest.as_array().into_iter().flatten() {
        for attachment in entry["attachments"].as_array().into_iter().flatten() {
            let file = attachment["exportedFileName"].as_str().unwrap_or_default();
            if file.ends_with(".mp4") {
                clips.push(Clip {
                    timestamp: attachment["timestamp"].as_f64().unwrap_or_default(),
                    test: entry["testIdentifier"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    file: file.to_string(),
                });
            }
        }
    }
    clips.sort_by(|a, b| a.timestamp.total_cmp(&b.timestamp));
    clips
}

/// Turns a test identifier into a sentence:
/// `OmUITests/testOpensWithAnEmptyTimeline()` becomes
/// `Opens with an empty timeline`.
pub fn humanize(identifier: &str) -> String {
    let name = identifier.rsplit('/').next().unwrap_or_default();
    let name = name.strip_suffix("()").unwrap_or(name);
    let name = name.strip_prefix("test").unwrap_or(name);

    // A new word starts at a capital that follows a lowercase letter or digit
    // ("emptyTimeline"), or that is followed by a lowercase letter after
    // another capital ("ANote" is "A" then "Note").
    let characters: Vec<char> = name.chars().collect();
    let mut sentence = String::new();
    for (index, &character) in characters.iter().enumerate() {
        let previous = index.checked_sub(1).map(|before| characters[before]);
        let next_is_lowercase = characters
            .get(index + 1)
            .is_some_and(|next| next.is_lowercase());
        let starts_word = character.is_uppercase()
            && previous.is_some_and(|previous| {
                previous.is_lowercase()
                    || previous.is_ascii_digit()
                    || (previous.is_uppercase() && next_is_lowercase)
            });
        if starts_word {
            sentence.push(' ');
        }
        if sentence.is_empty() {
            sentence.extend(character.to_uppercase());
        } else {
            sentence.extend(character.to_lowercase());
        }
    }
    if sentence.is_empty() {
        identifier.to_string()
    } else {
        sentence
    }
}

fn has_recording(test: &TestResult, clips: &[Clip]) -> bool {
    clips.iter().any(|clip| clip.test == test.identifier)
}

/// The Markdown summary that goes into the pull request comment.
pub fn report(results: &[TestResult], clips: &[Clip]) -> String {
    let passed = results.iter().filter(|test| test.passed).count();
    let mut text = format!(
        "**{passed} of {} end-to-end tests passed.**\n\n",
        results.len()
    );
    for test in results {
        let mark = if test.passed { "✅" } else { "❌" };
        let note = if has_recording(test, clips) {
            ""
        } else {
            " (no recording)"
        };
        text.push_str(&format!("- {mark} {}{note}\n", humanize(&test.identifier)));
    }
    text
}

fn ffmpeg(arguments: &[String]) -> Result<(), Error> {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(arguments)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::Ffmpeg)
    }
}

/// Writes the report to `report_path` and the video to `video`.
///
/// The report is written first, so it exists even when the video cannot be
/// made. Intermediate files are left in a directory next to the video, named
/// after it with the extension `work`.
///
/// `font` is the font file used for the captions.
pub fn run(input: &Path, video: &Path, report_path: &Path, font: &str) -> Result<(), Error> {
    let tests: Value = serde_json::from_str(&fs::read_to_string(input.join("tests.json"))?)?;
    let manifest: Value = serde_json::from_str(&fs::read_to_string(input.join("manifest.json"))?)?;
    let results = test_results(&tests);
    let clips = clips(&manifest);

    fs::write(report_path, report(&results, &clips))?;

    if results.is_empty() {
        return Err(Error::NoTests);
    }
    let missing: Vec<String> = results
        .iter()
        .filter(|test| !has_recording(test, &clips))
        .map(|test| test.identifier.clone())
        .collect();
    if !missing.is_empty() {
        return Err(Error::MissingRecordings(missing));
    }

    let work = video.with_extension("work");
    fs::create_dir_all(&work)?;
    let mut playlist = String::new();
    for (index, clip) in clips.iter().enumerate() {
        let passed = results
            .iter()
            .any(|test| test.identifier == clip.test && test.passed);
        let (outcome, colour) = if passed {
            ("passed", "0x1B5E20")
        } else {
            ("failed", "0xB71C1C")
        };
        let caption = work.join(format!("{index}.txt"));
        fs::write(
            &caption,
            format!(
                "{}/{}  {}  ({outcome})",
                index + 1,
                clips.len(),
                humanize(&clip.test)
            ),
        )?;
        let part = format!("{index}.mp4");
        // Shrinks the recording and draws the caption in a coloured box at the
        // bottom left.
        let filter = format!(
            "scale={WIDTH}:-2,drawtext=fontfile={font}:textfile={}:x=16:y=h-th-16:\
             fontsize=24:fontcolor=white:box=1:boxcolor={colour}@0.9:boxborderw=10,\
             fps=30,format=yuv420p",
            caption.display()
        );
        ffmpeg(&[
            "-i".to_string(),
            input.join(&clip.file).display().to_string(),
            "-vf".to_string(),
            filter,
            "-an".to_string(),
            "-c:v".to_string(),
            "libx264".to_string(),
            "-preset".to_string(),
            "veryfast".to_string(),
            "-crf".to_string(),
            "28".to_string(),
            work.join(&part).display().to_string(),
        ])?;
        playlist.push_str(&format!("file '{part}'\n"));
    }

    // Joins the captioned parts, in order, without encoding them again.
    let playlist_path = work.join("playlist.txt");
    fs::write(&playlist_path, playlist)?;
    ffmpeg(&[
        "-f".to_string(),
        "concat".to_string(),
        "-safe".to_string(),
        "0".to_string(),
        "-i".to_string(),
        playlist_path.display().to_string(),
        "-c".to_string(),
        "copy".to_string(),
        "-movflags".to_string(),
        "+faststart".to_string(),
        video.display().to_string(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn humanize_turns_a_test_name_into_a_sentence() {
        assert_eq!(
            humanize("OmUITests/testOpensWithAnEmptyTimeline()"),
            "Opens with an empty timeline"
        );
        assert_eq!(humanize("testShows2Entries()"), "Shows2 entries");
        assert_eq!(humanize("plainName"), "Plain name");
        assert_eq!(humanize("testSavesANote()"), "Saves a note");
        assert_eq!(humanize("testShowsTheURLBar()"), "Shows the url bar");
    }

    #[test]
    fn humanize_keeps_an_identifier_it_cannot_improve() {
        assert_eq!(humanize("Suite/test()"), "Suite/test()");
        assert_eq!(humanize(""), "");
    }

    #[test]
    fn test_results_finds_tests_at_any_depth_in_order() {
        let tests = json!({
            "testNodes": [{
                "nodeType": "Test Plan",
                "result": "Failed",
                "children": [{
                    "nodeType": "Test Suite",
                    "children": [
                        { "nodeType": "Test Case", "nodeIdentifier": "S/testA()", "result": "Passed" },
                        { "nodeType": "Test Case", "nodeIdentifier": "S/testB()", "result": "Failed",
                          "children": [{ "nodeType": "Failure Message", "name": "boom" }] },
                        { "nodeType": "Test Case", "nodeIdentifier": "S/testC()", "result": "Skipped" }
                    ]
                }]
            }]
        });

        assert_eq!(
            test_results(&tests),
            [
                TestResult {
                    identifier: "S/testA()".into(),
                    passed: true
                },
                TestResult {
                    identifier: "S/testB()".into(),
                    passed: false
                },
                TestResult {
                    identifier: "S/testC()".into(),
                    passed: false
                },
            ]
        );
    }

    #[test]
    fn test_results_is_empty_for_a_run_without_tests() {
        assert_eq!(test_results(&json!({ "testNodes": [] })), []);
        assert_eq!(test_results(&json!({})), []);
    }

    #[test]
    fn clips_keeps_only_videos_oldest_first() {
        let manifest = json!([
            { "testIdentifier": "S/testB()", "attachments": [
                { "exportedFileName": "b.mp4", "timestamp": 20.5 },
                { "exportedFileName": "screenshot.png", "timestamp": 21.0 }
            ]},
            { "testIdentifier": "S/testA()", "attachments": [
                { "exportedFileName": "a.mp4", "timestamp": 10.0 }
            ]},
            { "testIdentifier": "S/testC()" }
        ]);

        assert_eq!(
            clips(&manifest),
            [
                Clip {
                    timestamp: 10.0,
                    test: "S/testA()".into(),
                    file: "a.mp4".into()
                },
                Clip {
                    timestamp: 20.5,
                    test: "S/testB()".into(),
                    file: "b.mp4".into()
                },
            ]
        );
    }

    #[test]
    fn clips_is_empty_when_nothing_was_recorded() {
        assert_eq!(clips(&json!([])), []);
        assert_eq!(clips(&json!({})), []);
    }

    #[test]
    fn report_counts_passes_and_flags_missing_recordings() {
        let results = [
            TestResult {
                identifier: "S/testOpens()".into(),
                passed: true,
            },
            TestResult {
                identifier: "S/testSaves()".into(),
                passed: false,
            },
        ];
        let clips = [Clip {
            timestamp: 1.0,
            test: "S/testOpens()".into(),
            file: "a.mp4".into(),
        }];

        assert_eq!(
            report(&results, &clips),
            "**1 of 2 end-to-end tests passed.**\n\n- ✅ Opens\n- ❌ Saves (no recording)\n"
        );
    }
}
