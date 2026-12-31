//! A voice recording: what the microphone hears becomes a FLAC file as it
//! is heard, and is added to the log like anything else.

use std::{fs, path::Path};

use om_core::{
    app::{Phase, Recording, Review},
    recording::Recorder,
    take::{self, Begun, Journal},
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

    // The timeline lists what is not about another entry, newest first.
    let rows = app.rows();
    assert_eq!(app.state().entries.len(), 4);
    assert_eq!(
        rows.iter().map(|row| row.id.clone()).collect::<Vec<_>>(),
        [app.state().entries[0].id.clone(), note.id.clone()]
    );
    assert_eq!(rows[0].body.as_deref(), Some("Outra coisa"));
    // Searched for, a note about another entry is a result like any other.
    app.search("mais isto".to_string()).await;
    let found = app.rows();
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].body.as_deref(), found[0].parent_id.clone()),
        (Some("E mais isto"), Some(note.id))
    );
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

/// Whether anything of a recording under way is written down in `folder`.
fn written_down(folder: &str) -> bool {
    let folder = Path::new(folder);
    folder.join("take.begun").exists() || folder.join("take.heard").exists()
}

#[tokio::test]
async fn a_recording_the_app_was_closed_during_is_found_when_it_opens_again() {
    let server = Running::start().await;
    let folder = folder();
    let (first, session, _) = app_in(&server.address, None, &folder);
    first.start().await;
    first.sign_in(server.code()).await;
    first.add_note("Sobre isto".to_string(), None).await;
    let about = first.state().entries[0].id.clone();

    // Recording a note about that entry when the app is closed: neither
    // stopped nor cancelled.
    let before = now();
    first.start_recording(RATE, Some(about.clone()));
    let heard = sound(RATE as usize + 777);
    let (one, other) = heard.split_at(30_000);
    first.heard(one.to_vec());
    first.heard(other.to_vec());
    let after = now();
    assert!(written_down(&folder));
    drop(first);

    // Opened again, with the session it had: the recording is waiting to
    // be sent, dated when it was started and about the same entry.
    let session = session.token();
    let (again, _, _) = app_in(&server.address, session.as_deref(), &folder);
    again.start().await;
    let state = again.state();
    assert_eq!(state.unsent.len(), 1);
    let waiting = state.unsent[0].clone();
    assert_eq!(waiting.kind, "voice");
    assert_eq!(waiting.parent_id, Some(about.clone()));
    assert!((before..=after).contains(&waiting.occurred_at));
    // Found once: it is a recording like any other now.
    assert!(!written_down(&folder));

    // Sent, it holds what was heard, sample for sample.
    again.send(waiting.id).await;
    let state = again.state();
    assert_eq!(state.unsent, []);
    let note = state.entries[0].clone();
    assert_eq!((note.kind.as_str(), note.parent_id), ("voice", Some(about)));
    let file = again.file(note.blob.unwrap().hash).await.unwrap();
    let (rate, channels, bits, samples, sound) = played(&file);
    assert_eq!((rate, channels, bits), (RATE, 1, 16));
    assert_eq!(samples, Some(heard.len() as u64));
    assert_eq!(sound, heard);

    // And it is not found a second time.
    let (third, _, _) = app_in(&server.address, session.as_deref(), &folder);
    third.start().await;
    assert_eq!(third.state().unsent, []);
}

#[tokio::test]
async fn a_recording_that_ended_leaves_nothing_written_down() {
    let server = Running::start().await;
    let folder = folder();
    let (app, session, _) = app_in(&server.address, None, &folder);
    app.start().await;
    app.sign_in(server.code()).await;

    // Stopped: it is in the log, and only there.
    app.start_recording(RATE, None);
    app.heard(sound(4800));
    assert!(written_down(&folder));
    app.stop_recording().await;
    assert!(!written_down(&folder));
    assert_eq!(app.state().entries.len(), 1);

    // Stopped with nothing heard.
    app.start_recording(RATE, None);
    assert!(written_down(&folder));
    app.stop_recording().await;
    assert!(!written_down(&folder));

    // Cancelled.
    app.start_recording(RATE, None);
    app.heard(sound(4800));
    app.cancel_recording();
    assert!(!written_down(&folder));

    // Opened again, nothing is found.
    let session = session.token();
    let (again, _, _) = app_in(&server.address, session.as_deref(), &folder);
    again.start().await;
    assert_eq!(again.state().unsent, []);
    assert_eq!(again.state().entries.len(), 1);

    // Ended by signing out: thrown away, so that whoever signs in next
    // does not find it.
    again.start_recording(RATE, None);
    again.heard(sound(4800));
    assert!(written_down(&folder));
    again.sign_out().await;
    assert_eq!(again.state().phase, Phase::SignedOut);
    assert!(!written_down(&folder));
}

#[tokio::test]
async fn what_was_written_down_and_cannot_be_a_recording_is_dropped() {
    let server = Running::start().await;
    let folder = folder();
    let place = Path::new(&folder);
    let begun = |sample_rate: u32| Begun {
        sample_rate,
        started_at: 1_800_000_000_000,
        about: None,
    };
    let opened = |folder: &str| {
        let (app, _, _) = app_in(&server.address, Some("a session"), folder);
        app
    };

    // Closed before the microphone gave anything.
    Journal::begin(place, &begun(RATE));
    let app = opened(&folder);
    app.start().await;
    assert_eq!(app.state().unsent, []);
    assert!(!written_down(&folder));

    // A rate no recording can have.
    Journal::begin(place, &begun(1)).write(&sound(100));
    let app = opened(&folder);
    app.start().await;
    assert_eq!(app.state().unsent, []);
    assert!(!written_down(&folder));

    // Something else where the description should be.
    Journal::begin(place, &begun(RATE)).write(&sound(100));
    fs::write(place.join("take.begun"), "not a description").unwrap();
    let app = opened(&folder);
    app.start().await;
    assert_eq!(app.state().unsent, []);
    assert!(!written_down(&folder));
}

#[test]
fn what_is_written_down_is_read_back_whole_samples_only() {
    let folder = folder();
    let place = Path::new(&folder);
    assert_eq!(take::found(place), None);

    let begun = Begun {
        sample_rate: RATE,
        started_at: 1_800_000_000_000,
        about: Some("an entry".to_string()),
    };
    let mut journal = Journal::begin(place, &begun);
    journal.write(&[1, -2, 300]);
    journal.write(&[]);
    journal.write(&[i16::MIN, i16::MAX]);
    drop(journal);
    // The app was closed in the middle of writing a sample.
    let mut all = fs::read(place.join("take.heard")).unwrap();
    all.push(7);
    fs::write(place.join("take.heard"), all).unwrap();

    let expected = vec![1, -2, 300, i16::MIN, i16::MAX];
    assert_eq!(take::found(place), Some((begun.clone(), expected)));
    assert_eq!(take::found(place), None);

    // A new one takes the place of one left there.
    Journal::begin(place, &begun).write(&[5; 10]);
    Journal::begin(place, &begun).write(&[9]);
    assert_eq!(take::found(place), Some((begun.clone(), vec![9])));

    // The samples gone and the description left: a recording of nothing.
    Journal::begin(place, &begun);
    fs::remove_file(place.join("take.heard")).unwrap();
    assert_eq!(take::found(place), Some((begun, Vec::new())));
}

#[tokio::test]
async fn a_recording_goes_on_when_it_cannot_be_written_down() {
    let server = Running::start().await;
    // The folder cannot be made: something else has its name.
    let folder = folder();
    fs::write(&folder, "in the way").unwrap();
    let (app, _, _) = app_in(&server.address, None, &folder);
    app.start().await;
    app.sign_in(server.code()).await;

    app.start_recording(RATE, None);
    app.heard(sound(RATE as usize));
    assert_eq!(
        app.state().recording.map(|recording| recording.seconds),
        Some(1)
    );
    app.cancel_recording();
    assert_eq!(app.state().recording, None);
}

#[tokio::test]
async fn a_stopped_recording_waits_to_be_listened_to_and_is_added_or_thrown_away() {
    let server = Running::start().await;
    let folder = folder();
    let (app, _, seen) = app_in(&server.address, None, &folder);
    app.start().await;
    app.sign_in(server.code()).await;
    app.add_note("Sobre isto".to_string(), None).await;
    let about = app.state().entries[0].id.clone();

    // Nothing is waiting: there is nothing to play, add or throw away.
    let told = seen.count();
    app.finish_recording();
    app.keep_reviewed().await;
    app.discard_reviewed();
    assert_eq!((app.reviewed(), seen.count()), (None, told));

    // Stopped, it is not in the log: it waits, and says how long it is.
    let before = now();
    app.start_recording(RATE, Some(about.clone()));
    let heard = sound(RATE as usize * 3 + 100);
    app.heard(heard.clone());
    let after = now();
    app.finish_recording();
    let state = app.state();
    let waiting = Review {
        seconds: 3,
        about: Some(about.clone()),
    };
    assert_eq!(
        (state.recording.clone(), state.review.clone()),
        (None, Some(waiting))
    );
    assert_eq!((state.entries.len(), state.unsent.len()), (1, 0));
    // It can be listened to: it is what was heard.
    assert_eq!(played(&app.reviewed().unwrap()).4, heard);
    // Still written down: closing the app now would not lose it.
    assert!(written_down(&folder));

    // Nothing else is recorded until it is settled.
    app.start_recording(RATE, None);
    assert_eq!(app.state().recording, None);

    // Added: it is in the log as any recording, dated when it began.
    app.keep_reviewed().await;
    let state = app.state();
    assert_eq!((state.review.clone(), state.unsent.len()), (None, 0));
    assert_eq!(app.reviewed(), None);
    let note = state.entries[0].clone();
    assert_eq!(
        (note.kind.as_str(), note.parent_id.clone()),
        ("voice", Some(about))
    );
    assert!((before..=after).contains(&note.occurred_at));
    let file = app.file(note.blob.unwrap().hash).await.unwrap();
    assert_eq!(played(&file).4, heard);
    assert!(!written_down(&folder));

    // Thrown away: nothing is added, and nothing is left written down.
    app.start_recording(RATE, None);
    app.heard(sound(4800));
    app.finish_recording();
    assert_eq!(
        app.state()
            .review
            .map(|review| (review.seconds, review.about)),
        Some((0, None))
    );
    app.discard_reviewed();
    assert_eq!((app.state().review, app.reviewed()), (None, None));
    assert_eq!(app.state().entries.len(), 2);
    assert!(!written_down(&folder));

    // One can be recorded again, and one with nothing heard does not wait.
    app.start_recording(RATE, None);
    assert!(app.state().recording.is_some());
    app.finish_recording();
    assert_eq!((app.state().recording, app.state().review), (None, None));
    assert!(!written_down(&folder));
}

#[tokio::test]
async fn a_recording_waiting_to_be_added_ends_with_the_session_or_is_found_after_closing() {
    let server = Running::start().await;
    let folder = folder();
    let (app, session, _) = app_in(&server.address, None, &folder);
    app.start().await;
    app.sign_in(server.code()).await;

    // The app is closed while a recording waits: opened again, it is among
    // what is waiting to be sent.
    app.start_recording(RATE, None);
    let heard = sound(RATE as usize);
    app.heard(heard.clone());
    app.finish_recording();
    let session = session.token();
    drop(app);
    let (again, _, _) = app_in(&server.address, session.as_deref(), &folder);
    again.start().await;
    assert_eq!(again.state().review, None);
    let found: Vec<String> = again
        .state()
        .unsent
        .iter()
        .map(|unsent| unsent.kind.clone())
        .collect();
    assert_eq!(found, ["voice"]);

    // Signing out throws away one that waits.
    again.start_recording(RATE, None);
    again.heard(heard);
    again.finish_recording();
    assert!(again.state().review.is_some());
    again.sign_out().await;
    assert_eq!((again.state().review, again.reviewed()), (None, None));
    assert!(!written_down(&folder));
    again.keep_reviewed().await;
    assert_eq!(again.state().phase, Phase::SignedOut);
}
