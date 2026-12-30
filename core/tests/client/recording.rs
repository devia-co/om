//! A voice recording: what the microphone hears becomes a FLAC file as it
//! is heard, and is added to the log like anything else.

use om_core::{
    app::{Phase, Recording},
    recording::Recorder,
};

use crate::{
    app::{app, app_in, folder},
    server::Running,
};

const RATE: u32 = 48_000;

fn now() -> i64 {
    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
}

/// A sound that rises and falls, loud enough to tell from silence.
fn sound(samples: usize) -> Vec<i16> {
    let wave = |moment: usize| ((moment as f32 * 0.06).sin() * 12_000.0) as i16;
    (0..samples).map(wave).collect()
}

/// What a FLAC file holds: its rate, its channels, its bits, the number of
/// samples it says it has, and the samples themselves.
fn played(file: &[u8]) -> (u32, u32, u32, Option<u64>, Vec<i16>) {
    let mut reader = claxon::FlacReader::new(file).unwrap();
    let about = reader.streaminfo();
    let samples = reader.samples().map(|sample| sample.unwrap() as i16);
    (
        about.sample_rate,
        about.channels,
        about.bits_per_sample,
        about.samples,
        samples.collect(),
    )
}

#[test]
fn what_is_heard_comes_back_from_the_file_sample_for_sample() {
    // A second and a bit, so that the last block is a short one.
    let heard = sound(RATE as usize + 1234);
    let mut recorder = Recorder::new(RATE).unwrap();
    assert_eq!((recorder.seconds(), recorder.level()), (0, 0.0));

    // In pieces of uneven size, as a microphone gives them: smaller than a
    // block, larger than one, and nothing at all.
    let (first, rest) = heard.split_at(1000);
    let (second, third) = rest.split_at(20_000);
    recorder.hear(first);
    assert_eq!(recorder.seconds(), 0);
    recorder.hear(second);
    recorder.hear(&[]);
    assert_eq!(recorder.level(), 0.0);
    recorder.hear(third);
    assert_eq!(recorder.seconds(), 1);
    let loudest = third.iter().map(|sample| sample.unsigned_abs()).max();
    assert_eq!(recorder.level(), f32::from(loudest.unwrap()) / 32768.0);
    assert!(
        (0.3..0.4).contains(&recorder.level()),
        "{}",
        recorder.level()
    );

    let file = recorder.finish().unwrap();

    // As the server reads it: FLAC, with how much there is said up front.
    assert_eq!(&file[..4], b"fLaC");
    let (rate, channels, bits, samples, sound) = played(&file);
    assert_eq!((rate, channels, bits), (RATE, 1, 16));
    assert_eq!(samples, Some(heard.len() as u64));
    assert_eq!(sound, heard);
    // Smaller than the samples as they are.
    assert!(file.len() < heard.len() * 2, "{}", file.len());

    // The file says its blocks are all one size, the short last one aside:
    // bytes 8 to 11, the smallest and the largest block. Players that go by
    // the book refuse a file that says otherwise.
    assert_eq!(file[8..12], [0x10, 0x00, 0x10, 0x00]);
}

#[test]
fn a_recording_of_whole_blocks_and_the_loudest_sound_there_is() {
    let mut heard = sound(4096 * 3);
    heard[5] = i16::MIN;
    heard[6] = i16::MAX;
    let mut recorder = Recorder::new(16_000).unwrap();

    recorder.hear(&heard);

    assert_eq!(recorder.level(), 1.0);
    let (rate, _, _, samples, sound) = played(&recorder.finish().unwrap());
    assert_eq!((rate, samples), (16_000, Some(4096 * 3)));
    assert_eq!(sound, heard);
}

#[test]
fn nothing_heard_is_no_recording_and_some_rates_cannot_be() {
    assert_eq!(Recorder::new(RATE).unwrap().finish(), None);
    assert!(Recorder::new(0).is_none());
    assert!(Recorder::new(1_000_000).is_none());
}

#[tokio::test]
async fn a_person_records_a_voice_note() {
    let server = Running::start().await;
    let folder = folder();
    let (app, _, seen) = app_in(&server.address, None, &folder);
    app.start().await;

    // Not before signing in.
    app.start_recording(RATE, None);
    assert_eq!(app.state().recording, None);
    app.sign_in(server.code()).await;

    // Nothing is under way: hearing, stopping and cancelling do nothing.
    let told = seen.count();
    app.heard(sound(100));
    app.stop_recording().await;
    app.cancel_recording();
    assert_eq!(seen.count(), told);
    // No recording can have this rate.
    app.start_recording(0, None);
    assert_eq!((app.state().recording, seen.count()), (None, told));

    let before = now();
    app.start_recording(RATE, None);
    let silent = Recording {
        seconds: 0,
        level: 0.0,
        about: None,
    };
    assert_eq!(app.state().recording, Some(silent));
    // A second one cannot start while this one is under way.
    app.start_recording(RATE, Some("another".to_string()));
    assert_eq!(app.state().recording.unwrap().about, None);

    // The screen is told how long it has been and how loud it is.
    let heard = sound(RATE as usize * 2 + 500);
    for piece in heard.chunks(9600) {
        app.heard(piece.to_vec());
    }
    let shown = app.state().recording.unwrap();
    assert_eq!(shown.seconds, 2);
    assert!(shown.level > 0.1, "{}", shown.level);
    let seconds = |state: &om_core::app::State| state.recording.as_ref().map(|it| it.seconds);
    assert!(seen.all().iter().any(|state| seconds(state) == Some(1)));

    app.stop_recording().await;

    // It is in the log, at the moment it began, and nothing is left behind.
    let state = app.state();
    assert_eq!((state.recording.clone(), state.unsent.len()), (None, 0));
    assert_eq!(state.adding_problem, None);
    let note = state.entries[0].clone();
    assert_eq!(
        (note.kind.as_str(), note.parent_id.clone()),
        ("voice", None)
    );
    let after = now();
    assert!((before..=after).contains(&note.occurred_at));
    let stored = note.blob.clone().unwrap();
    assert_eq!(stored.mime, "audio/flac");
    // The server read how long it plays from the file.
    assert_eq!(stored.duration_ms, Some(2010));
    // What the server keeps is what was heard.
    let file = app.file(stored.hash).await.unwrap();
    assert_eq!(played(&file).4, heard);

    // Said about that note: an annotation.
    app.start_recording(RATE, Some(note.id.clone()));
    assert_eq!(app.state().recording.unwrap().about, Some(note.id.clone()));
    app.heard(sound(4800));
    app.stop_recording().await;
    let about = app.state().entries[0].clone();
    assert_eq!(
        (about.kind.as_str(), about.parent_id),
        ("voice", Some(note.id.clone()))
    );
    assert_eq!(app.state().entries.len(), 2);

    // What is about an entry is found by it, oldest first, typed or said.
    app.add_note("E mais isto".to_string(), Some(note.id.clone()))
        .await;
    app.add_note("Outra coisa".to_string(), None).await;
    let notes = app.notes_about(note.id.clone());
    let kinds: Vec<&str> = notes.iter().map(|note| note.kind.as_str()).collect();
    assert_eq!(kinds, ["voice", "text"]);
    assert_eq!(notes[1].body.as_deref(), Some("E mais isto"));
    assert_eq!(app.notes_about(notes[1].id.clone()), []);
}

#[tokio::test]
async fn a_recording_is_cancelled_dropped_when_silent_and_ended_by_signing_out() {
    let server = Running::start().await;
    let (app, _, _) = app(&server.address, None);
    app.start().await;
    app.sign_in(server.code()).await;

    // Cancelled: thrown away.
    app.start_recording(RATE, None);
    app.heard(sound(RATE as usize));
    app.cancel_recording();
    assert_eq!(app.state().recording, None);

    // Stopped before the microphone gave anything: there is no recording.
    app.start_recording(RATE, None);
    app.stop_recording().await;
    let state = app.state();
    assert_eq!((state.recording.clone(), state.entries.len()), (None, 0));
    assert_eq!(
        (state.unsent.len(), state.adding_problem.clone()),
        (0, None)
    );

    // Signing out ends one under way, and what it heard is not added.
    app.start_recording(RATE, None);
    app.heard(sound(4800));
    app.sign_out().await;
    assert_eq!(app.state().phase, Phase::SignedOut);
    assert_eq!(app.state().recording, None);
    app.heard(sound(4800));
    app.stop_recording().await;
    assert_eq!(app.state().recording, None);
}
