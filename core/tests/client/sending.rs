//! What a person adds: kept on disk, sent, shown, and tried again or thrown
//! away when the server will not have it. Against the real server program.

use std::fs;

use om_core::{
    api::{LARGEST_FILE, hash},
    app::{Phase, Problem, State},
    outbox::Outbox,
    picture::picture_type,
};

use crate::{
    answers::{listening, nowhere},
    app::{app_in, folder},
    server::{ONE_SECOND, Running, THEN},
};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\na whiteboard";
const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0a photograph";

fn now() -> i64 {
    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
}

/// What is on disk, waiting.
fn on_disk(folder: &str) -> usize {
    Outbox::new(folder.to_string()).all().len()
}

fn problems(state: &State) -> Vec<Option<Problem>> {
    let unsent = state.unsent.iter();
    unsent.map(|unsent| unsent.problem.clone()).collect()
}

#[test]
fn a_picture_is_known_by_how_its_file_begins() {
    let kind = |file: &[u8]| picture_type(file);
    assert_eq!(kind(JPEG).as_deref(), Some("image/jpeg"));
    assert_eq!(kind(PNG).as_deref(), Some("image/png"));
    assert_eq!(
        kind(b"RIFF\x10\0\0\0WEBPVP8 ").as_deref(),
        Some("image/webp")
    );
    for brand in ["heic", "heix", "hevc", "heim", "heis", "mif1"] {
        let file = format!("\0\0\0\x18ftyp{brand}\0\0\0\0");
        assert_eq!(kind(file.as_bytes()).as_deref(), Some("image/heic"));
    }
    // A film, a sound, something cut short, nothing at all.
    assert_eq!(kind(b"\0\0\0\x18ftypisom\0\0\0\0"), None);
    assert_eq!(kind(b"RIFF\x10\0\0\0WAVEfmt "), None);
    assert_eq!(kind(b"RIFF\x10\0\0\0WEB"), None);
    assert_eq!(kind(b"\0\0\0\x18ftyphei"), None);
    assert_eq!(kind(b"fLaC\0\0\0\x22"), None);
    assert_eq!(kind(b""), None);
}

#[tokio::test]
async fn what_a_person_adds_is_kept_sent_and_shown() {
    let server = Running::start().await;
    let folder = folder();
    let (app, kept, seen) = app_in(&server.address, None, &folder);

    // Nothing is added before signing in.
    app.start().await;
    app.add_note("Too early".to_string(), None).await;
    assert!(
        !app.add_link("https://videos.example/early".into(), None)
            .await
    );
    assert_eq!(app.state().unsent, []);
    assert_eq!(on_disk(&folder), 0);
    assert_eq!(app.file(hash(PNG)).await, None);
    app.sign_in(server.code()).await;
    let token = kept.token().unwrap();

    // A typed note, tidied. Only spaces is no note.
    app.add_note("  Comprar pão \n".to_string(), None).await;
    app.add_note(" \n ".to_string(), None).await;
    let state = app.state();
    assert_eq!(state.entries.len(), 1);
    let note = state.entries[0].clone();
    assert_eq!(
        (note.kind.as_str(), note.body.as_deref()),
        ("text", Some("Comprar pão"))
    );
    assert!((now() - 60_000..=now()).contains(&note.occurred_at));
    assert_eq!((state.unsent.len(), on_disk(&folder)), (0, 0));
    // On its way, it was shown as waiting.
    let shown = seen.all();
    let waiting = shown.iter().find(|state| !state.unsent.is_empty()).unwrap();
    assert_eq!(waiting.unsent[0].id, note.id);
    assert!(
        shown
            .iter()
            .any(|state| state.unsent.iter().any(|unsent| unsent.sending))
    );

    // A picture with words, taken at a moment the phone knows.
    app.add_picture(
        PNG.to_vec(),
        Some(THEN),
        Some(" Quadro da reunião ".to_string()),
    )
    .await;
    let picture = app.state().entries[0].clone();
    assert_eq!(
        (picture.kind.as_str(), picture.occurred_at),
        ("image", THEN)
    );
    assert_eq!(picture.body.as_deref(), Some("Quadro da reunião"));
    let stored = picture.blob.clone().unwrap();
    assert_eq!(
        (stored.hash.as_str(), stored.mime.as_str()),
        (hash(PNG).as_str(), "image/png")
    );
    assert_eq!(app.file(stored.hash.clone()).await.as_deref(), Some(PNG));
    // One without words, taken nobody knows when: now.
    app.add_picture(JPEG.to_vec(), None, Some("  ".to_string()))
        .await;
    let photograph = app.state().entries[0].clone();
    assert_eq!(photograph.body, None);
    assert!((now() - 60_000..=now()).contains(&photograph.occurred_at));

    // Not a picture: not kept, and said. The next thing added clears that.
    app.add_picture(b"a letter".to_vec(), None, None).await;
    let state = app.state();
    assert_eq!(state.adding_problem, Some(Problem::NotAPicture));
    assert_eq!(
        (state.entries.len(), state.unsent.len(), on_disk(&folder)),
        (3, 0, 0)
    );

    // Something said about the picture.
    app.add_recording(ONE_SECOND.to_vec(), THEN + 5, Some(picture.id.clone()))
        .await;
    let state = app.state();
    assert_eq!(state.adding_problem, None);
    let spoken = state.entries[0].clone();
    assert_eq!(
        (spoken.kind.as_str(), spoken.occurred_at),
        ("voice", THEN + 5)
    );
    assert_eq!(spoken.parent_id, Some(picture.id.clone()));
    assert_eq!(spoken.blob.unwrap().mime, "audio/flac");

    // What the server will not have stays, with the reason, until thrown away.
    app.add_recording(b"not a recording".to_vec(), THEN, None)
        .await;
    app.add_note("About nothing".to_string(), Some(crate::server::id(999)))
        .await;
    let state = app.state();
    assert_eq!(state.entries.len(), 4);
    assert_eq!(
        problems(&state),
        [
            Some(Problem::NotARecording),
            Some(Problem::Refused { status: 422 })
        ]
    );
    assert!(state.unsent.iter().all(|unsent| !unsent.sending));
    assert_eq!(on_disk(&folder), 2);
    let refused = state.unsent[0].id.clone();
    assert_eq!(
        app.unsent_file(refused.clone()).as_deref(),
        Some(b"not a recording".as_slice())
    );
    // Trying again changes nothing; nor does throwing away what is not there.
    app.send(refused.clone()).await;
    assert_eq!(problems(&app.state())[0], Some(Problem::NotARecording));
    let before = seen.count();
    app.discard(crate::server::id(1));
    app.send(crate::server::id(1)).await;
    assert_eq!(seen.count(), before);
    for unsent in state.unsent {
        app.discard(unsent.id);
    }
    assert_eq!((app.state().unsent.len(), on_disk(&folder)), (0, 0));
    assert_eq!(app.unsent_file(refused), None);

    // Larger than the server accepts: not even sent.
    let mut huge = PNG.to_vec();
    huge.resize(LARGEST_FILE + 1, 0);
    app.add_picture(huge, None, None).await;
    let state = app.state();
    assert_eq!(
        problems(&state),
        [Some(Problem::TooLarge { megabytes: 65 })]
    );
    app.discard(state.unsent[0].id.clone());

    // Something added while searching might not match: the search is left.
    app.search("quadro".to_string()).await;
    assert_eq!(app.state().entries.len(), 1);
    app.add_note("Outra coisa".to_string(), None).await;
    let state = app.state();
    assert_eq!(state.search, "");
    assert_eq!(state.entries.len(), 5);
    assert_eq!(state.entries[0].body.as_deref(), Some("Outra coisa"));

    // A file the server does not have is simply not there.
    assert_eq!(app.file("0".repeat(64)).await, None);
    assert_eq!(app.state().phase, Phase::SignedIn);

    // While something is on its way it cannot be thrown away.
    let (slow, _, watched) = app_in(&nowhere().await, Some(&token), &folder);
    slow.start().await;
    slow.add_note("Fica".to_string(), None).await;
    let stuck = slow.state().unsent[0].id.clone();
    assert_eq!(problems(&slow.state()), [Some(Problem::Unreachable)]);
    let before = watched.count();
    tokio::join!(slow.send(stuck.clone()), async {
        slow.discard(stuck.clone());
    });
    assert_eq!(slow.state().unsent.len(), 1);
    assert_eq!(watched.count(), before + 2, "on its way, then stopped");

    // The session is ended elsewhere. Asking for a file finds out.
    let (second, kept_too, _) = crate::app::app(&server.address, Some(&token));
    second.start().await;
    server.client.sign_out(token.clone()).await.unwrap();
    assert_eq!(second.file(stored.hash).await, None);
    assert_eq!(
        (second.state().phase, kept_too.token()),
        (Phase::SignedOut, None)
    );
    // So does sending, and what was being sent stays on disk for next time.
    app.add_note("Para depois".to_string(), None).await;
    let state = app.state();
    assert_eq!(
        (state.phase, state.unsent.len(), kept.token()),
        (Phase::SignedOut, 0, None)
    );
    assert_eq!(on_disk(&folder), 2);
}

#[tokio::test]
async fn what_could_not_be_sent_waits_on_disk_for_another_day() {
    let folder = folder();
    let (offline, _, _) = app_in(&nowhere().await, Some("a session"), &folder);
    offline.start().await;
    offline
        .add_note("Escrito no comboio".to_string(), None)
        .await;
    offline
        .add_picture(PNG.to_vec(), Some(THEN), Some("Da janela".to_string()))
        .await;
    offline
        .add_picture(JPEG.to_vec(), Some(THEN - 1), None)
        .await;
    let state = offline.state();
    assert_eq!(state.entries, []);
    assert_eq!(problems(&state), vec![Some(Problem::Unreachable); 3]);
    assert_eq!(on_disk(&folder), 3);

    // Things that are not ours, or are broken, are passed over.
    let lost = state.unsent[2].id.clone();
    fs::remove_file(format!("{folder}/{lost}.file")).unwrap();
    fs::write(format!("{folder}/notes.txt"), "not ours").unwrap();
    fs::write(format!("{folder}/broken.json"), "{").unwrap();
    assert_eq!(on_disk(&folder), 2);
    // The one whose file went missing says so when tried.
    offline.send(lost.clone()).await;
    assert_eq!(problems(&offline.state())[2], Some(Problem::Missing));
    offline.discard(lost);

    // Another day, with a network: there they are, oldest first, and they go.
    let server = Running::start().await;
    let (app, _, _) = app_in(&server.address, None, &folder);
    app.start().await;
    assert_eq!(app.state().unsent, []);
    app.sign_in(server.code()).await;
    let state = app.state();
    let waiting: Vec<_> = state
        .unsent
        .iter()
        .map(|unsent| unsent.kind.as_str())
        .collect();
    assert_eq!(waiting, ["image", "text"]);
    assert_eq!(problems(&state), [None, None]);
    for unsent in state.unsent {
        app.send(unsent.id).await;
    }
    let state = app.state();
    assert_eq!((state.unsent.len(), on_disk(&folder)), (0, 0));
    let bodies: Vec<_> = state
        .entries
        .iter()
        .map(|entry| entry.body.as_deref())
        .collect();
    assert_eq!(bodies, [Some("Escrito no comboio"), Some("Da janela")]);

    // Kept from last time, they are there as soon as the app starts.
    let folder = self::folder();
    let (offline, _, _) = app_in(&nowhere().await, Some("a session"), &folder);
    offline.start().await;
    offline.add_note("Um".to_string(), None).await;
    let (again, _, _) = app_in(&nowhere().await, Some("a session"), &folder);
    again.start().await;
    assert_eq!(again.state().unsent.len(), 1);
}

#[tokio::test]
async fn what_cannot_be_written_to_disk_is_said_and_not_shown_as_waiting() {
    // The folder cannot be made: something else has its name.
    let folder = folder();
    fs::write(&folder, "in the way").unwrap();
    let (app, _, _) = app_in(&nowhere().await, Some("a session"), &folder);
    app.start().await;
    app.add_note("Perdida".to_string(), None).await;
    let state = app.state();
    assert_eq!(state.adding_problem, Some(Problem::CouldNotKeep));
    assert_eq!(state.unsent, []);
}

#[test]
fn an_address_says_which_video_it_leads_to() {
    use om_core::entry::{Video, video, web_address};
    let at = |address: &str| video(address.to_string());
    let named = |start_ms| {
        Some(Video {
            id: "aqz-KE-bpKQ".to_string(),
            start_ms,
        })
    };

    // The forms an address to a video takes.
    assert_eq!(at("https://www.youtube.com/watch?v=aqz-KE-bpKQ"), named(0));
    assert_eq!(
        at("  http://youtube.com/watch?feature=share&v=aqz-KE-bpKQ#top "),
        named(0)
    );
    assert_eq!(
        at("https://m.youtube.com/watch?v=aqz-KE-bpKQ&t=90"),
        named(90_000)
    );
    assert_eq!(at("https://youtu.be/aqz-KE-bpKQ?t=1m30s"), named(90_000));
    assert_eq!(
        at("https://youtu.be/aqz-KE-bpKQ?t=1h2m3s"),
        named(3_723_000)
    );
    assert_eq!(
        at("https://music.youtube.com/watch?v=aqz-KE-bpKQ&t=45s"),
        named(45_000)
    );
    assert_eq!(at("https://WWW.YouTube.com/shorts/aqz-KE-bpKQ"), named(0));
    assert_eq!(
        at("https://www.youtube.com/embed/aqz-KE-bpKQ?start=12"),
        named(12_000)
    );
    assert_eq!(
        at("https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ/"),
        named(0)
    );
    assert_eq!(
        at("https://www.youtube.com/live/aqz-KE-bpKQ?t=soon"),
        named(0)
    );
    assert_eq!(
        at("https://youtu.be/aqz-KE-bpKQ?t=99999999999"),
        named(u32::MAX)
    );

    // What leads to no video: another site, a channel, a name that is not
    // one, a search, and what is no address at all.
    assert_eq!(at("https://videos.example/watch?v=aqz-KE-bpKQ"), None);
    assert_eq!(at("https://www.youtube.com/@somebody"), None);
    assert_eq!(at("https://www.youtube.com/channel/aqz-KE-bpKQ"), None);
    assert_eq!(at("https://www.youtube.com"), None);
    assert_eq!(at("https://www.youtube.com/watch?list=abc"), None);
    // Named the way a video is, on a page that plays none.
    assert_eq!(at("https://www.youtube.com/playlist?v=aqz-KE-bpKQ"), None);
    assert_eq!(at("https://www.youtube.com/watch"), None);
    assert_eq!(at("https://youtu.be/short"), None);
    assert_eq!(at("https://youtu.be/aqz-KE-bpK!"), None);
    assert_eq!(at("youtu.be/aqz-KE-bpKQ"), None);

    // An address on the web, tidied; anything else is none.
    assert_eq!(
        web_address(" https://a.example/b ".into()).as_deref(),
        Some("https://a.example/b")
    );
    assert_eq!(
        web_address("http://a.example".into()).as_deref(),
        Some("http://a.example")
    );
    for not_one in [
        "",
        "https://",
        "http://",
        "ftp://a.example",
        "a.example",
        "https://a.example/a b",
    ] {
        assert_eq!(web_address(not_one.to_string()), None);
    }
}

#[tokio::test]
async fn a_link_is_added_and_notes_say_which_stretch_of_it_they_are_about() {
    use om_core::entry::{Span, WebLink};
    let server = Running::start().await;
    let folder = folder();
    let (app, kept, _seen) = app_in(&server.address, None, &folder);
    app.start().await;
    app.sign_in(server.code()).await;

    // What is no address on the web is not added.
    assert!(!app.add_link("videos.example/roses".into(), None).await);
    assert_eq!(app.state().entries, []);

    // A link that is no video is kept as it is, with the words, tidied.
    // Nobody is asked what it is called.
    app.look_up_videos_at(nowhere().await);
    let added = app
        .add_link(
            " https://videos.example/watch?v=roses ".into(),
            Some(" Watch again. ".into()),
        )
        .await;
    assert!(added);
    let link = app.state().entries[0].clone();
    assert_eq!(link.kind, "link");
    assert_eq!(link.body.as_deref(), Some("Watch again."));
    assert_eq!(
        link.link,
        Some(WebLink {
            url: "https://videos.example/watch?v=roses".into(),
            title: None,
            author: None,
        })
    );
    assert_eq!(link.span, None);

    // A video: what it is called and who made it are asked for, the way a
    // page that embeds it asks, and kept with it.
    let video = "https://youtu.be/aqz-KE-bpKQ?t=90";
    let (place, asked) = listening(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 61\r\n\r\n{\"title\":\"Pruning climbing roses\",\"author_name\":\"A gardener\"}",
    )
    .await;
    app.look_up_videos_at(place);
    assert!(app.add_link(video.into(), None).await);
    assert_eq!(
        asked.await.unwrap(),
        "GET /oembed?url=https%3A%2F%2Fyoutu.be%2Faqz-KE-bpKQ%3Ft%3D90&format=json HTTP/1.1"
    );
    // The same is said before it is kept, for the app to show: what is
    // shared is sometimes not the video that was meant.
    let (place, _) = listening(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 44\r\n\r\n{\"title\":\"An advert\",\"author_name\":\"A shop\"}",
    )
    .await;
    app.look_up_videos_at(place);
    assert_eq!(
        app.about_link(video.into()).await,
        Some(WebLink {
            url: video.into(),
            title: Some("An advert".into()),
            author: Some("A shop".into()),
        })
    );
    // Nothing for what is no address, what is no video, and a video that
    // nothing is said about.
    assert_eq!(app.about_link("not an address".into()).await, None);
    assert_eq!(
        app.about_link("https://example.org/page".into()).await,
        None
    );
    app.look_up_videos_at(nowhere().await);
    assert_eq!(app.about_link(video.into()).await, None);
    assert_eq!(
        app.state().entries[0].link,
        Some(WebLink {
            url: video.into(),
            title: Some("Pruning climbing roses".into()),
            author: Some("A gardener".into()),
        })
    );
    // Called something but made by nobody named; and an answer that says
    // neither. The video is kept all the same.
    let (place, _) = listening(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 17\r\n\r\n{\"title\":\"Roses\"}",
    )
    .await;
    app.look_up_videos_at(place);
    assert!(app.add_link(video.into(), None).await);
    let kept_link = app.state().entries[0].link.clone().unwrap();
    assert_eq!(
        (kept_link.title.as_deref(), kept_link.author),
        (Some("Roses"), None)
    );
    for answer in [
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\n\r\n{}",
        "HTTP/1.1 404 Not Found\r\ncontent-length: 9\r\n\r\nNot Found",
    ] {
        let (place, _) = listening(answer).await;
        app.look_up_videos_at(place);
        assert!(app.add_link(video.into(), None).await);
        assert_eq!(app.state().entries[0].link.clone().unwrap().title, None);
    }
    app.look_up_videos_at(nowhere().await);
    assert!(app.add_link(video.into(), None).await);
    assert_eq!(app.state().entries[0].link.clone().unwrap().title, None);

    // Notes about a stretch of it, a moment of it, and all of it.
    let about = |from_ms, to_ms| Some(Span { from_ms, to_ms });
    let note =
        |words: &str, span| app.add_note_about(words.to_string(), Some(link.id.clone()), span);
    note("The cut", about(83_000, Some(125_500))).await;
    note("The tool", about(9_000, None)).await;
    note("All of it", None).await;
    // A stretch that ends before it starts is left out, as is one of no entry.
    note("Backwards", about(9_000, Some(9_000))).await;
    app.add_note_about("Alone".into(), None, about(1, None))
        .await;
    let spans: Vec<(String, Option<Span>)> = app
        .state()
        .entries
        .iter()
        .filter(|entry| entry.kind == "text")
        .map(|entry| (entry.body.clone().unwrap(), entry.span))
        .collect();
    assert_eq!(
        spans,
        [
            ("Alone".to_string(), None),
            ("Backwards".to_string(), None),
            ("All of it".to_string(), None),
            ("The tool".to_string(), about(9_000, None)),
            ("The cut".to_string(), about(83_000, Some(125_500))),
        ]
    );
    // Only spaces is no note.
    app.add_note_about("  ".into(), Some(link.id.clone()), None)
        .await;
    assert_eq!(app.notes_about(link.id.clone()).len(), 4);

    // Read again from the server, they are the same.
    let (again, _, _) = app_in(&server.address, Some(&kept.token().unwrap()), &folder);
    again.start().await;
    let read = again.state().entries;
    assert_eq!(
        read.iter().find(|entry| entry.id == link.id).unwrap().link,
        link.link
    );
    assert_eq!(read.iter().filter(|entry| entry.span.is_some()).count(), 2);

    // Waiting to be sent, a link and a stretch are kept and shown.
    let (offline, _, _) = app_in(&nowhere().await, Some("a session"), &folder);
    offline.start().await;
    assert!(
        offline
            .add_link("https://videos.example/tulips".into(), None)
            .await
    );
    offline
        .add_note_about("Later".into(), Some(link.id.clone()), about(5, None))
        .await;
    let waiting = offline.state().unsent;
    assert_eq!(waiting.len(), 2);
    let links: Vec<String> = waiting
        .iter()
        .filter_map(|unsent| unsent.link.clone())
        .map(|link| link.url)
        .collect();
    assert_eq!(links, ["https://videos.example/tulips"]);
    let spans: Vec<Span> = waiting.iter().filter_map(|unsent| unsent.span).collect();
    assert_eq!(spans, [about(5, None).unwrap()]);
}

#[test]
fn a_player_is_a_page_and_what_it_says_and_is_asked() {
    use om_core::{
        entry::Video,
        player::{
            PlayerAsk, PlayerSaid, clock, player_ask, player_origin, player_page, player_said,
            stand_in_player_page,
        },
    };
    let video = || Video {
        id: "aqz-KE-bpKQ".to_string(),
        start_ms: 90_500,
    };

    // The page names the video and where to start, in whole seconds, and
    // nothing is left to fill in.
    let page = player_page(video());
    assert!(page.contains(r#"videoId: "aqz-KE-bpKQ""#));
    assert!(page.contains("start: 90,"));
    assert!(page.contains("https://www.youtube.com/iframe_api"));
    // Until it plays it is behind a cover with the video's own picture.
    assert!(page.contains(r#"var poster = "https://i.ytimg.com/vi/aqz-KE-bpKQ/hqdefault.jpg";"#));
    assert!(!page.contains("/*"));
    assert_eq!(player_origin(), "https://co.devia.om");
    // The stand-in asks nothing of the network.
    let stand_in = stand_in_player_page(video(), 120_000);
    assert!(stand_in.contains("var length = 120000 / 1000;"));
    assert!(stand_in.contains("var at = 90;"));
    assert!(!stand_in.contains("/*") && !stand_in.contains("youtube"));
    assert!(stand_in.contains(r#"var poster = "";"#) && !stand_in.contains("ytimg"));

    // What the page says.
    let said = |text: &str| player_said(text.to_string());
    assert_eq!(
        said(r#"{"kind":"ready","length_ms":634000}"#),
        Some(PlayerSaid::Ready { length_ms: 634_000 })
    );
    assert_eq!(
        said(r#"{"kind":"at","at_ms":1250,"playing":true}"#),
        Some(PlayerSaid::At {
            at_ms: 1250,
            playing: true
        })
    );
    assert_eq!(
        said(r#"{"kind":"refused","code":150}"#),
        Some(PlayerSaid::Refused { code: 150 })
    );
    assert_eq!(said(r#"{"kind":"something else"}"#), None);
    assert_eq!(said("not JSON"), None);

    // What it is asked.
    assert_eq!(player_ask(PlayerAsk::Play), "om.play()");
    assert_eq!(player_ask(PlayerAsk::Pause), "om.pause()");
    assert_eq!(
        player_ask(PlayerAsk::Captions { shown: true }),
        "om.captions(true)"
    );
    assert_eq!(
        player_ask(PlayerAsk::Captions { shown: false }),
        "om.captions(false)"
    );
    assert_eq!(
        player_ask(PlayerAsk::Seek { to_ms: 83_000 }),
        "om.seek(83000)"
    );
    assert_eq!(
        player_ask(PlayerAsk::Skip { by_ms: -10_000 }),
        "om.skip(-10000)"
    );
    assert_eq!(
        player_ask(PlayerAsk::Skip { by_ms: 10_000 }),
        "om.skip(10000)"
    );

    // A moment as people write it.
    assert_eq!(clock(0), "0:00");
    assert_eq!(clock(65_999), "1:05");
    assert_eq!(clock(3_723_000), "1:02:03");
}

#[test]
fn a_document_is_called_by_its_first_words() {
    use om_core::entry::{document_save_delay_ms, document_title};

    let title = |text: &str| document_title(text.to_string());
    // The first line, without Markdown's signs.
    assert_eq!(
        title("\n\n## Harbour plan\n\nThe tide decides."),
        Some("Harbour plan".into())
    );
    // Only the first line: emptied, which the editor writes as a break, or
    // saying nothing, the document is untitled again whatever follows.
    assert_eq!(title("<br />\n\n## Harbour plan"), None);
    assert_eq!(title("<br>\n\nThe tide decides."), None);
    assert_eq!(title("---\n\nThe tide decides."), None);
    assert_eq!(title("- [ ] buy rope\n- [ ] tar"), Some("buy rope".into()));
    // While it says nothing it has no title: the app says it is untitled.
    assert_eq!(title(""), None);
    assert_eq!(title("  \n---\n```\n"), None);
    // A long first line is cut between words, and says so.
    let long = "The harbour at low tide is where the whole town walks out to see what the sea left";
    assert_eq!(
        title(long),
        Some("The harbour at low tide is where the whole town walks out…".into())
    );
    // One word with no end is cut where the room ends.
    let cut = title(&"é".repeat(80)).unwrap();
    assert_eq!(cut.chars().count(), 61);
    // Saved a moment after the typing stops, not at every letter.
    assert_eq!(document_save_delay_ms(), 1_500);
}

#[test]
fn the_editor_is_asked_to_format_where_the_cursor_is() {
    use om_core::editor::{EditorAsk, editor_ask, editor_page};

    let asked = |ask| editor_ask(ask);
    assert_eq!(
        asked(EditorAsk::Heading { level: 2 }),
        r#"om.format("heading", 2)"#
    );
    // Three sizes of heading are offered; anything else is the nearest.
    assert_eq!(
        asked(EditorAsk::Heading { level: 0 }),
        r#"om.format("heading", 1)"#
    );
    assert_eq!(
        asked(EditorAsk::Heading { level: 9 }),
        r#"om.format("heading", 3)"#
    );
    assert_eq!(asked(EditorAsk::Bullets), r#"om.format("bullets")"#);
    assert_eq!(asked(EditorAsk::Numbers), r#"om.format("numbers")"#);
    assert_eq!(asked(EditorAsk::Text), r#"om.format("text")"#);
    assert_eq!(asked(EditorAsk::Bold), r#"om.format("bold")"#);
    assert_eq!(
        asked(EditorAsk::Table),
        r#"om.format("table", { row: 2, col: 2 })"#
    );
    assert_eq!(asked(EditorAsk::Row), r#"om.format("row")"#);
    assert_eq!(asked(EditorAsk::Column), r#"om.format("column")"#);
    // A row, a column or the whole table the cursor is in is taken away.
    assert_eq!(asked(EditorAsk::DeleteRow), r#"om.format("delete", "row")"#);
    assert_eq!(
        asked(EditorAsk::DeleteColumn),
        r#"om.format("delete", "column")"#
    );
    assert_eq!(
        asked(EditorAsk::DeleteTable),
        r#"om.format("delete", "table")"#
    );

    // The page has the function that is asked, and every command it names.
    let page = editor_page(String::new(), true, false);
    assert!(page.contains("format: function (name, how)"));
    assert!(page.contains("tables:{row:"));
    // Nothing is wider than the page: long words and wide tables fold.
    assert!(page.contains("overflow-wrap: anywhere"));
    assert!(page.contains("table { border-collapse: collapse; margin: 0 0 0.7em; width: 100%;"));
    // The width of a column is dragged, and kept in a line Markdown hides.
    assert!(page.contains(".use(M.columnResizing)"));
    assert!(page.contains(r#""<!-- widths: " + shares.join(" ") + " -->""#));
    assert!(page.contains(r#"window.matchMedia("(pointer: coarse)")"#));
    // The cursor goes into a table that was just put in.
    assert!(page.contains(r#"if (name === "table") { intoTable(); }"#));
    // The first row of a table is never the one taken away.
    assert!(page.contains(r#"type.name === "table_header_row") { return; }"#));
    // It is written in Cormorant, which the page carries itself.
    assert!(page.contains("font-family: Cormorant;"));
    assert!(page.contains("20px/1.45 Cormorant"));
    assert!(!page.contains("/*FONT*/"));
    for name in [
        "heading:", "bullets:", "numbers:", "text:", "bold:", "table:", "row:", "column:", "lift:",
    ] {
        assert!(page.contains(name), "{name}");
    }
}

#[test]
fn an_editor_is_a_page_holding_the_text_and_what_it_says_is_read() {
    use om_core::editor::{EditorSaid, editor_page, editor_said};

    // The page holds the editor and the text, to be written in or only read.
    let writing = editor_page("# Tea\n\n- [ ] kettle".to_string(), true, false);
    assert!(writing.contains(r##"var TEXT = "# Tea\n\n- [ ] kettle";"##));
    assert!(writing.contains("var EDITABLE = true;"));
    assert!(writing.contains("window.Milkdown"));
    assert!(writing.contains("if (false) {"));
    // On something dark, the app says so and the ink is light.
    let reading = editor_page(String::new(), false, true);
    assert!(reading.contains("if (true) {"));
    assert!(reading.contains(r#"var TEXT = "";"#));
    assert!(reading.contains("var EDITABLE = false;"));
    for page in [&writing, &reading] {
        for place in ["/*TEXT*/", "/*EDITABLE*/", "/*DARK*/", "/*MILKDOWN*/"] {
            assert!(!page.contains(place), "{place} was left unfilled");
        }
    }

    // Nothing written in a note ends the script it is carried in, is taken
    // for a place to fill, or breaks the line it is on.
    let sly = "</script><script>alert(1)</script> /*EDITABLE*/ \"quoted\" \u{2028}\u{2029}";
    let page = editor_page(sly.to_string(), true, false);
    assert_eq!(
        page.matches("</script>").count(),
        writing.matches("</script>").count()
    );
    assert!(page.contains(
        r#"var TEXT = "\u003c/script>\u003cscript>alert(1)\u003c/script> /*EDITABLE*/ \"quoted\" \u2028\u2029";"#
    ));

    // What the page says.
    let said = |text: &str| editor_said(text.to_string());
    assert_eq!(said(r#"{"kind":"ready"}"#), Some(EditorSaid::Ready));
    assert_eq!(
        said(r##"{"kind":"changed","text":"# Tea"}"##),
        Some(EditorSaid::Changed {
            text: "# Tea".to_string()
        })
    );
    assert_eq!(
        said(r#"{"kind":"height","px":240}"#),
        Some(EditorSaid::Height { px: 240 })
    );
    assert_eq!(said(r#"{"kind":"at","at_ms":1,"playing":true}"#), None);
    assert_eq!(said("nonsense"), None);
}

#[test]
fn what_another_app_shares_is_searched_for_its_address() {
    use om_core::entry::shared_address;

    let shared = |text: &str| shared_address(text.to_string());
    // Alone, as most apps share it.
    assert_eq!(
        shared("https://youtu.be/aqz-KE-bpKQ?si=abc").as_deref(),
        Some("https://youtu.be/aqz-KE-bpKQ?si=abc")
    );
    // Among other words and lines: the first address is the one.
    assert_eq!(
        shared("Watch this\nhttps://a.example/one and http://b.example/two").as_deref(),
        Some("https://a.example/one")
    );
    // Nothing on the web in it.
    assert_eq!(shared("no address here, not even www.a.example"), None);
    assert_eq!(shared(""), None);
}

#[test]
fn a_note_reads_on_one_line_without_the_signs_markdown_starts_lines_with() {
    let one_line = |text: &str| om_core::entry::on_one_line(text.to_string());
    // Lines that say something, one after the other.
    assert_eq!(
        one_line("Well, hello.\n\nThis is the real deal.\n"),
        "Well, hello. This is the real deal."
    );
    assert_eq!(one_line("This\n\nIs\n\nA\n\nList"), "This Is A List");
    assert_eq!(one_line(""), "");
    assert_eq!(one_line("  \n\n"), "");
    // A heading, a quote, lists, numbered lists and boxes to tick.
    assert_eq!(
        one_line("# Roses\n\nPrune in March."),
        "Roses Prune in March."
    );
    assert_eq!(one_line("### Deep\n#"), "Deep");
    assert_eq!(
        one_line("> Said once\n>\n> - and again"),
        "Said once and again"
    );
    assert_eq!(one_line("- milk\n* eggs\n+ tea"), "milk eggs tea");
    assert_eq!(
        one_line("- [ ] call\n- [x] write\n* [X] post"),
        "call write post"
    );
    assert_eq!(
        one_line("1. first\n2) second\n10. tenth"),
        "first second tenth"
    );
    // A fence around code and a rule across the page say nothing.
    assert_eq!(
        one_line("Before\n\n---\n\n```rust\nlet x = 1;\n```\n***\n___"),
        "Before let x = 1;"
    );
    // What only looks like a sign is kept: a tag, a dash in a word, a
    // number that starts a sentence, emphasis.
    assert_eq!(one_line("#tag and more"), "#tag and more");
    assert_eq!(one_line("-5 degrees"), "-5 degrees");
    assert_eq!(
        one_line("2027 is here\n3.5 litres"),
        "2027 is here 3.5 litres"
    );
    assert_eq!(one_line("**Bold** start"), "**Bold** start");
    assert_eq!(one_line("--"), "--");
}
